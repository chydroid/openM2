//! import-ini v1（P1-T10，F12；详细规划 §12.2 配置映射）。
//!
//! LFM2 INI（GBK）→ OpenM2 TOML（UTF-8）。GBK↔UTF-8 转换仅发生在本边界（§2.5）。
//! 映射规则：
//! - LoginGate/Config.ini → gate.toml：[LoginGate]→[gate]、[Integer]/[Switch]/[Method] 逐项小写；
//! - LoginSrv/Logsrv.ini → login.toml：[Server]→[login]、[DB]→[db]；ControlPassword 不导入（净室）；
//! - DBServer/Dbsrc.ini → db.toml：[Setup]→[db]。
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
const SENSITIVE_KEYS: &[&str] = &["controlpassword", "clientpassword", "password"];

/// 目标文件类型（决定 section 改名规则）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IniKind {
    /// LoginGate/Config.ini → gate.toml
    Gate,
    /// LoginSrv/Logsrv.ini → login.toml
    Login,
    /// DBServer/Dbsrc.ini → db.toml
    Db,
}

impl IniKind {
    pub fn from_arg(s: &str) -> Option<Self> {
        match s {
            "gate" => Some(Self::Gate),
            "login" => Some(Self::Login),
            "db" => Some(Self::Db),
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
        }
    }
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
        assert_eq!(IniKind::from_arg("nope"), None);
    }
}
