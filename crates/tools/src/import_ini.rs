//! import-ini v1（P1-T10，F12；详细规划 §12.2 配置映射）。
//!
//! LFM2 INI（GBK）→ OpenM2 TOML（UTF-8）。GBK↔UTF-8 转换仅发生在本边界（§2.5）。
//! 映射规则：
//! - LoginGate/Config.ini → gate.toml：[LoginGate]→[gate]、[Integer]/[Switch]/[Method] 逐项小写；
//! - LoginSrv/Logsrv.ini → login.toml：[Server]→[login]、[DB]→[db]；ControlPassword 不导入（净室）；
//! - DBServer/Dbsrc.ini → db.toml：[Setup]→[db]；
//! - Mir200/!Setup.txt → m2.toml：[Server]→[m2]，其余段保留；附端口自检
//!   （F12.6：非零/不重复/IDSPort 与 LoginSrv ServerPort 一致/日志口 10000）；
//! - 微端网关 Config.ini → update_gate.toml：[Setup]→[update_gate]（F11.6）；
//!   !serverinfo.txt → 线路 TOML（import_serverinfo，复用 update.md §2 分组）。
//!
//! 值类型推断：纯整数 → integer；其余 → string。未知键保留（前缀注释标记来源）。

use std::collections::BTreeMap;

/// 解析后的 INI：section → (key → value)，键保持原大小写。
pub type Ini = BTreeMap<String, BTreeMap<String, String>>;

/// GBK 字节 → UTF-8 文本（encoding_rs 边界；非法序列按替换字符处理）。
pub fn decode_gbk(bytes: &[u8]) -> String {
    let (text, _, _) = encoding_rs::GBK.decode(bytes);
    text.into_owned()
}

/// 解析 INI 文本（`;`/`#` 注释；[Section]；key=value；无 section 键归入 ""）。
pub fn parse_ini(text: &str) -> Ini {
    let mut ini: Ini = BTreeMap::new();
    let mut section = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = name.trim().to_string();
            ini.entry(section.clone()).or_default();
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            ini.entry(section.clone())
                .or_default()
                .insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    ini
}

/// 敏感键（不导入默认值，净室约束；大小写不敏感匹配）。
const SENSITIVE_KEYS: &[&str] = &[
    "controlpassword",
    "clientpassword",
    "password",
    "datasavedbpassword",
];

/// 目标文件类型（决定 section 改名规则）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IniKind {
    /// LoginGate/Config.ini → gate.toml
    Gate,
    /// LoginSrv/Logsrv.ini → login.toml
    Login,
    /// DBServer/Dbsrc.ini → db.toml
    Db,
    /// Mir200/!Setup.txt → m2.toml（F12.6，附端口自检）
    M2,
    /// 微端网关 Config.ini → update_gate.toml（F11.6）
    UpdateGate,
}

impl IniKind {
    pub fn from_arg(s: &str) -> Option<Self> {
        match s {
            "gate" => Some(Self::Gate),
            "login" => Some(Self::Login),
            "db" => Some(Self::Db),
            "m2" => Some(Self::M2),
            "update-gate" | "updategate" => Some(Self::UpdateGate),
            _ => None,
        }
    }

    fn section_name(&self, src: &str) -> String {
        let lower = src.to_ascii_lowercase();
        match self {
            Self::Gate => match lower.as_str() {
                "logingate" | "selgate" | "rungate" => "gate".into(),
                other => other.into(),
            },
            Self::Login => match lower.as_str() {
                "server" => "login".into(),
                other => other.into(),
            },
            Self::Db => match lower.as_str() {
                "setup" => "db".into(),
                other => other.into(),
            },
            Self::M2 => match lower.as_str() {
                "server" => "m2".into(),
                other => other.into(),
            },
            Self::UpdateGate => match lower.as_str() {
                "setup" => "update_gate".into(),
                other => other.into(),
            },
        }
    }
}

/// 大小写不敏感取端口键（parse_ini 保留原键大小写）。
fn port_of(ini: &Ini, section: &str, key: &str) -> Option<u16> {
    ini.get(section)?.iter().find_map(|(k, v)| {
        if k.eq_ignore_ascii_case(key) {
            v.parse::<u16>().ok()
        } else {
            None
        }
    })
}

/// F12.6：!Setup.txt 端口差异自检（纯逻辑，输入为已解析 INI）。
///
/// 规则（LFM2 实测样本：GatePort=5000/DBPort=6000/IDSPort=5600/LogServerPort=10000；
/// LoginSrv ServerPort=5600）：
/// - M2 四个对外端口必须存在且非零；
/// - 四端口互不重复；
/// - 提供 LoginSrv INI 时，IDSPort 必须等于其 [Server] ServerPort（跨文件一致性）；
/// - LogServerPort 必须等于 OpenM2 log 接收口 10000（log.md §1.1）。
pub fn m2_port_selfcheck(setup: &Ini, login: Option<&Ini>) -> Vec<crate::doctor::Check> {
    use crate::doctor::Check;
    let mut out = Vec::new();
    let keys = ["GatePort", "DBPort", "IDSPort", "LogServerPort"];
    let mut ports: Vec<(String, u16)> = Vec::new();
    for k in keys {
        match port_of(setup, "Server", k) {
            Some(0) | None => out.push(Check {
                name: format!("m2port:{k}"),
                ok: false,
                detail: format!("{k} missing or zero in [Server]"),
            }),
            Some(p) => {
                ports.push((k.to_string(), p));
                out.push(Check {
                    name: format!("m2port:{k}"),
                    ok: true,
                    detail: format!("{p} ok"),
                });
            }
        }
    }
    out.extend(crate::doctor::check_ports(&ports));
    if let Some(login) = login {
        let ids = port_of(setup, "Server", "IDSPort");
        let srv = port_of(login, "Server", "ServerPort");
        let ok = ids.is_some() && ids == srv;
        out.push(Check {
            name: "m2port:IDSPort~LoginSrv".into(),
            ok,
            detail: format!("M2 IDSPort={:?} vs LoginSrv ServerPort={:?}", ids, srv),
        });
    }
    let logp = port_of(setup, "Server", "LogServerPort");
    out.push(Check {
        name: "m2port:LogServerPort~10000".into(),
        ok: logp == Some(10000),
        detail: format!(
            "LogServerPort={:?}, OpenM2 log receiver expects 10000",
            logp
        ),
    });
    out
}

/// 导入结果：TOML 文本 + 被剔除的敏感键列表（审计报告用）。
#[derive(Debug, Clone)]
pub struct ImportReport {
    pub toml_text: String,
    pub dropped_keys: Vec<String>,
}

/// INI → TOML（键小写；整数推断；敏感键剔除并记录）。
pub fn import_ini(ini: &Ini, kind: IniKind) -> ImportReport {
    let mut dropped = Vec::new();
    let mut doc = toml::map::Map::new();
    for (section, keys) in ini {
        let mut table = toml::map::Map::new();
        for (k, v) in keys {
            let kl = k.to_ascii_lowercase();
            if SENSITIVE_KEYS.contains(&kl.as_str()) {
                dropped.push(format!("{section}.{k}"));
                continue;
            }
            let value = match v.parse::<i64>() {
                Ok(n) => toml::Value::Integer(n),
                Err(_) => toml::Value::String(v.clone()),
            };
            table.insert(kl, value);
        }
        if !table.is_empty() {
            doc.insert(kind.section_name(section), toml::Value::Table(table));
        }
    }
    let toml_text = toml::to_string_pretty(&toml::Value::Table(doc)).expect("toml serialize");
    ImportReport {
        toml_text,
        dropped_keys: dropped,
    }
}

/// 一步导入：GBK 字节 → TOML 报告。
pub fn import_bytes(bytes: &[u8], kind: IniKind) -> ImportReport {
    let text = decode_gbk(bytes);
    let ini = parse_ini(&text);
    import_ini(&ini, kind)
}

/// F11.6：!serverinfo.txt 导入结果（TOML `[[line]]` 表 + 线路数）。
#[derive(Debug, Clone)]
pub struct ServerInfoReport {
    pub toml_text: String,
    pub line_count: usize,
}

/// F11.6：微端 !serverinfo.txt（GBK）→ update-gate 线路 TOML。
/// 复用 openm2-update 的 parse_serverinfo（update.md §2 关键字分组：
/// 电信→telecom、联通→unicom、高防→highdefense、其余→default）。
pub fn import_serverinfo(bytes: &[u8]) -> Result<ServerInfoReport, openm2_update::UpdateError> {
    let text = decode_gbk(bytes);
    let lines = openm2_update::parse_serverinfo(&text)?;
    let mut arr = Vec::new();
    for l in &lines {
        let mut t = toml::map::Map::new();
        t.insert("addr".into(), toml::Value::String(l.addr.clone()));
        t.insert("port".into(), toml::Value::Integer(l.port as i64));
        t.insert(
            "group".into(),
            toml::Value::String(format!("{:?}", l.group).to_ascii_lowercase()),
        );
        arr.push(toml::Value::Table(t));
    }
    let mut doc = toml::map::Map::new();
    doc.insert("line".into(), toml::Value::Array(arr));
    Ok(ServerInfoReport {
        toml_text: toml::to_string_pretty(&toml::Value::Table(doc)).expect("toml serialize"),
        line_count: lines.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gbk_decode_chinese() {
        // "登录网关" 的 GBK 编码
        let gbk: &[u8] = &[0xB5, 0xC7, 0xC2, 0xBC, 0xCD, 0xF8, 0xB9, 0xD8];
        assert_eq!(decode_gbk(gbk), "登录网关");
        // UTF-8 输入误判为 GBK 不应 panic（边界容错）
        let _ = decode_gbk("ascii-only".as_bytes());
    }

    #[test]
    fn parse_sections_comments() {
        let text = "; comment\n[LoginGate]\nTitle=登录网关\nGatePort=7000\n# c2\n[Switch]\nDefenceCCPacket=0\n";
        let ini = parse_ini(text);
        assert_eq!(ini["LoginGate"]["GatePort"], "7000");
        assert_eq!(ini["LoginGate"]["Title"], "登录网关");
        assert_eq!(ini["Switch"]["DefenceCCPacket"], "0");
        assert_eq!(ini.len(), 2);
    }

    #[test]
    fn gate_mapping_and_types() {
        let text = "[LoginGate]\nTitle=登录网关\nServerAddr=127.0.0.1\nGatePort=7000\n[Integer]\nMaxConnectOfIP=20\n[Switch]\nDefenceCCPacket=0\n";
        let report = import_ini(&parse_ini(text), IniKind::Gate);
        let doc: toml::Value = toml::from_str(&report.toml_text).unwrap();
        assert_eq!(doc["gate"]["gateport"].as_integer(), Some(7000));
        assert_eq!(doc["gate"]["title"].as_str(), Some("登录网关"));
        assert_eq!(doc["gate"]["serveraddr"].as_str(), Some("127.0.0.1"));
        assert_eq!(doc["integer"]["maxconnectofip"].as_integer(), Some(20));
        assert_eq!(doc["switch"]["defenceccpacket"].as_integer(), Some(0));
        assert!(report.dropped_keys.is_empty());
    }

    #[test]
    fn login_mapping_drops_control_password() {
        let text = "[Server]\nServerName=OpenM2Test\nEnableMakingID=1\nControlPassword=secret-value\n[DB]\nIdDir=.\\DB\\\n"; // portability:allow INI 夹具数据（LFM2 格式含反斜杠，非 OS 路径拼接）
        let report = import_ini(&parse_ini(text), IniKind::Login);
        let doc: toml::Value = toml::from_str(&report.toml_text).unwrap();
        assert_eq!(doc["login"]["servername"].as_str(), Some("OpenM2Test"));
        assert_eq!(doc["login"]["enablemakingid"].as_integer(), Some(1));
        assert!(doc["login"].get("controlpassword").is_none());
        assert_eq!(doc["db"]["iddir"].as_str(), Some(".\\DB\\")); // portability:allow INI 夹具数据（同上）
        assert_eq!(report.dropped_keys, vec!["Server.ControlPassword"]);
        assert!(!report.toml_text.contains("secret-value"));
    }

    #[test]
    fn db_mapping() {
        let text = "[Setup]\nDynamicIPMode=0\nSqliteFastSave=0\n";
        let report = import_ini(&parse_ini(text), IniKind::Db);
        let doc: toml::Value = toml::from_str(&report.toml_text).unwrap();
        assert_eq!(doc["db"]["dynamicipmode"].as_integer(), Some(0));
        assert_eq!(doc["db"]["sqlitefastsave"].as_integer(), Some(0));
    }

    #[test]
    fn import_bytes_gbk_end_to_end() {
        // 构造 GBK 字节流：[LoginGate]\nTitle=<GBK 中文>\nGatePort=7000\n
        let mut bytes = b"[LoginGate]\nTitle=".to_vec();
        bytes.extend_from_slice(&[0xB5, 0xC7, 0xC2, 0xBC, 0xCD, 0xF8, 0xB9, 0xD8]);
        bytes.extend_from_slice(b"\nGatePort=7000\n");
        let report = import_bytes(&bytes, IniKind::Gate);
        let doc: toml::Value = toml::from_str(&report.toml_text).unwrap();
        assert_eq!(doc["gate"]["title"].as_str(), Some("登录网关"));
        assert_eq!(doc["gate"]["gateport"].as_integer(), Some(7000));
    }

    #[test]
    fn kind_from_arg() {
        assert_eq!(IniKind::from_arg("gate"), Some(IniKind::Gate));
        assert_eq!(IniKind::from_arg("login"), Some(IniKind::Login));
        assert_eq!(IniKind::from_arg("db"), Some(IniKind::Db));
        assert_eq!(IniKind::from_arg("m2"), Some(IniKind::M2));
        assert_eq!(IniKind::from_arg("update-gate"), Some(IniKind::UpdateGate));
        assert_eq!(IniKind::from_arg("nope"), None);
    }

    /// F11.6：微端网关 Config.ini 真实样本键（[Setup]→[update_gate]）。
    #[test]
    fn updategate_mapping() {
        let text = "[Setup]\nGateAddr=0.0.0.0\nGatePort=7008\nShowLog=1\nCheckTime=3000\n";
        let report = import_ini(&parse_ini(text), IniKind::UpdateGate);
        let doc: toml::Value = toml::from_str(&report.toml_text).unwrap();
        assert_eq!(doc["update_gate"]["gateaddr"].as_str(), Some("0.0.0.0"));
        assert_eq!(doc["update_gate"]["gateport"].as_integer(), Some(7008));
        assert_eq!(doc["update_gate"]["showlog"].as_integer(), Some(1));
        assert_eq!(doc["update_gate"]["checktime"].as_integer(), Some(3000));
        assert!(report.dropped_keys.is_empty());
    }

    /// F11.6：!serverinfo.txt GBK 导入（真实样本行格式 + 四组关键字映射）。
    #[test]
    fn serverinfo_import_sample_and_groups() {
        let text = ";微端IP:微端端口 关键字\n127.0.0.1:7009 默认\t0\n10.0.0.1:7009 电信\n10.0.0.2:7009 联通\n10.0.0.3:7009 高防\n";
        let (gbk, _, _) = encoding_rs::GBK.encode(text);
        let report = import_serverinfo(&gbk).unwrap();
        assert_eq!(report.line_count, 4);
        let doc: toml::Value = toml::from_str(&report.toml_text).unwrap();
        let lines = doc["line"].as_array().unwrap();
        assert_eq!(lines[0]["addr"].as_str(), Some("127.0.0.1"));
        assert_eq!(lines[0]["port"].as_integer(), Some(7009));
        assert_eq!(lines[0]["group"].as_str(), Some("default"));
        assert_eq!(lines[1]["group"].as_str(), Some("telecom"));
        assert_eq!(lines[2]["group"].as_str(), Some("unicom"));
        assert_eq!(lines[3]["group"].as_str(), Some("highdefense"));
    }

    /// F11.6：非法行报错（缺 :port）；空文件/纯注释 → 0 线路。
    #[test]
    fn serverinfo_import_bad_and_empty() {
        assert!(import_serverinfo(b"no-port-here kw\n").is_err());
        let report = import_serverinfo(b"; only comment\n\n").unwrap();
        assert_eq!(report.line_count, 0);
    }

    /// F12.5：Logsrv.ini 40+ 开关全量导入（真实样本键名，值取样本语义）。
    #[test]
    fn logsrv_40plus_switches_imported() {
        let switches = [
            "ShowBlockIPLog",
            "EnableMakingID",
            "TestServer",
            "GetbackPassword",
            "GetbackPasswordCheckAll",
            "DisableIDSamePassword",
            "DisableQuizSameAnswer",
            "DisableIDSameL2Password",
            "sIdentDisableL2SamePassword",
            "DisablePasswordSameChr",
            "DisablePasswordAllNum",
            "DisablePasswordAllLetter",
            "AutoClearID",
            "UnLockAccount",
            "DynamicIPMode",
            "RandCodeLogin",
            "RandCodeLoginReg",
            "RandCodePwdGetback",
            "RandCodePwdChange",
            "EnabledL2Password",
            "ChangedMACCheckL2",
            "ChangedIPCheckL2",
            "AlwaysCheckL2",
            "OpenCertification",
        ];
        let mut text = String::from("[Server]\nServerName=LFM2\nControlPassword=secret\n");
        for (i, k) in switches.iter().enumerate() {
            text.push_str(&format!("{k}={}\n", i % 2));
        }
        text.push_str(
            "[DB]\nIdDir=./DB/\n[DataSaveDB]\nDataSaveDBType=0\nDataSaveDBPassword=secret2\n",
        );
        let report = import_ini(&parse_ini(&text), IniKind::Login);
        let doc: toml::Value = toml::from_str(&report.toml_text).unwrap();
        // 24 个开关 + ServerName 全部保留（40+ 键规模由真实样本 CLI 冒烟覆盖）
        for (i, k) in switches.iter().enumerate() {
            assert_eq!(
                doc["login"][k.to_ascii_lowercase()].as_integer(),
                Some((i % 2) as i64),
                "switch {k} lost"
            );
        }
        assert_eq!(doc["login"]["servername"].as_str(), Some("LFM2"));
        assert_eq!(doc["db"]["iddir"].as_str(), Some("./DB/"));
        assert_eq!(doc["datasavedb"]["datasavedbtype"].as_integer(), Some(0));
        // 敏感键剔除：ControlPassword 精确匹配 + DataSaveDBPassword 后缀匹配
        assert!(
            report
                .dropped_keys
                .contains(&"Server.ControlPassword".to_string())
        );
        assert!(
            report
                .dropped_keys
                .contains(&"DataSaveDB.DataSaveDBPassword".to_string())
        );
        assert!(!report.toml_text.contains("secret"));
    }

    /// F12.6：!Setup.txt → m2.toml 映射（[Server]→[m2]，其余段保留）。
    #[test]
    fn m2_setup_mapping() {
        let text = "[Server]\nServerIndex=0\nGatePort=5000\nDBPort=6000\nIDSPort=5600\nLogServerPort=10000\n[Setup]\nHomeMap=0\nHomeX=330\nHomeY=330\n";
        let report = import_ini(&parse_ini(text), IniKind::M2);
        let doc: toml::Value = toml::from_str(&report.toml_text).unwrap();
        assert_eq!(doc["m2"]["gateport"].as_integer(), Some(5000));
        assert_eq!(doc["m2"]["idsport"].as_integer(), Some(5600));
        assert_eq!(doc["setup"]["homemap"].as_integer(), Some(0));
        assert_eq!(doc["setup"]["homex"].as_integer(), Some(330));
    }

    fn setup_ini(gate: u16, db: u16, ids: u16, logp: u16) -> Ini {
        parse_ini(&format!(
            "[Server]\nGatePort={gate}\nDBPort={db}\nIDSPort={ids}\nLogServerPort={logp}\n"
        ))
    }

    /// F12.6：真实样本端口组合全绿（5000/6000/5600/10000 + LoginSrv 5600）。
    #[test]
    fn m2_selfcheck_sample_green() {
        let setup = setup_ini(5000, 6000, 5600, 10000);
        let login = parse_ini("[Server]\nServerPort=5600\n");
        let checks = m2_port_selfcheck(&setup, Some(&login));
        assert!(checks.iter().all(|c| c.ok), "{checks:?}");
    }

    /// F12.6：违规逐项报错——IDS 不一致/日志口错/端口重复/零端口。
    #[test]
    fn m2_selfcheck_violations() {
        let login = parse_ini("[Server]\nServerPort=5600\n");
        // IDSPort 与 LoginSrv 不一致
        let cs = m2_port_selfcheck(&setup_ini(5000, 6000, 5601, 10000), Some(&login));
        assert!(
            cs.iter()
                .any(|c| !c.ok && c.name.contains("IDSPort~LoginSrv"))
        );
        // 日志口非 10000
        let cs = m2_port_selfcheck(&setup_ini(5000, 6000, 5600, 9999), None);
        assert!(
            cs.iter()
                .any(|c| !c.ok && c.name.contains("LogServerPort~10000"))
        );
        // 端口重复（GatePort=DBPort）
        let cs = m2_port_selfcheck(&setup_ini(5000, 5000, 5600, 10000), None);
        assert!(
            cs.iter()
                .any(|c| !c.ok && c.detail.contains("already used"))
        );
        // 零端口
        let cs = m2_port_selfcheck(&setup_ini(0, 6000, 5600, 10000), None);
        assert!(
            cs.iter()
                .any(|c| !c.ok && c.detail.contains("missing or zero"))
        );
    }
}
