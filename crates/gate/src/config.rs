//! gate 配置（P1-T06；LoginGate Config.ini [Switch] 语义，login.md §6.1）。

/// 网关配置（P1 login 模式）。
#[derive(Debug, Clone)]
pub struct GateConfig {
    pub listen: String,
    /// 总连接上限（0=不限）。
    pub max_connections: usize,
    /// 每 IP 连接上限（MaxConnectOfIP，0=不限）。
    pub max_per_ip: usize,
    /// CC 防护：每连接封包突发上限（0=不限速）。
    pub cc_burst: u32,
    /// CC 防护：每秒补充令牌数。
    pub cc_per_sec: u32,
    /// greeting 波动选择子（LoginWaveValue=8 / OtherWaveValue=4）。
    pub wave: u8,
    /// 版本校验最低客户端版本（2000 → 501/502）。
    pub min_client_version: i32,
    /// 单帧线上尺寸上限（KickOverPacketSize，selgate.md §2；0=不限）。
    pub max_packet_size: usize,
    /// 空会话超时毫秒（CheckNullSession；0=不检测）。
    pub null_session_ms: u64,
    /// 每 IP 在 10s 窗口内允许的新建会话数上限（CheckNewIDOfIP；0=不检测）。
    pub new_id_rate_per_ip: usize,
    /// 违规处置方式（BlockIPMethod：0=仅断开，1=加入黑名单后断开）。
    pub block_ip_method: BlockIpMethod,
}

impl Default for GateConfig {
    fn default() -> Self {
        Self {
            listen: "0.0.0.0:7000".to_string(),
            max_connections: 0,
            max_per_ip: 0,
            cc_burst: 20,
            cc_per_sec: 10,
            wave: 8,
            min_client_version: 0,
            max_packet_size: 0,
            null_session_ms: 0,
            new_id_rate_per_ip: 0,
            block_ip_method: BlockIpMethod::Disconnect,
        }
    }
}

// ---- F4.3/F4.4/F5.10：Config.ini 映射（P2-T03；selgate.md §2）----

/// [Switch] 组六开关（LoginGate/SelGate/RunGate 同构；F5.10 逐项映射）。
/// 默认值取真实样本出厂态（SelGate/Config.ini）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateSwitches {
    /// 每 IP 新会话速率检查（配合 [Integer] CheckNewIDOfIP）。
    pub check_new_id_of_ip: bool,
    /// 空会话检测（配合 ClientTimeOutTime）。
    pub check_null_session: bool,
    /// 超速回退包（引擎侧联动，m2 speed）。
    pub over_speed_send_back: bool,
    /// CC 封包防护（配合 MaxClientPacketCount）。
    pub defence_cc_packet: bool,
    /// 超速踢线。
    pub kick_over_speed: bool,
    /// 超尺寸包踢线（配合 NomClientPacketSize）。
    pub kick_over_packet_size: bool,
}

impl Default for GateSwitches {
    fn default() -> Self {
        Self {
            check_new_id_of_ip: true,
            check_null_session: true,
            over_speed_send_back: false,
            defence_cc_packet: false,
            kick_over_speed: false,
            kick_over_packet_size: true,
        }
    }
}

/// [Method] BlockIPMethod（UI 单选 rdDisConnect/rdAddBlockList，selgate.md §2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockIpMethod {
    /// 0：仅断开连接。
    Disconnect,
    /// 1：加入黑名单。
    Blocklist,
}

/// F4.3：SelGates_iocp 多实例分组（Count + ServerAddr{i}/ServerPort{i}/GatePort{i}）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelGateGroup {
    pub server_addr: String,
    pub server_port: u16,
    pub gate_port: u16,
}

/// Config.ini 解析结果（sel/run 模式；F4.4 [sel] 开关组 + F5.10 [Switch] 矩阵）。
#[derive(Debug, Clone)]
pub struct GateIniConfig {
    pub switches: GateSwitches,
    pub block_ip_method: BlockIpMethod,
    /// [Integer] MaxConnectOfIP（0=不限）。
    pub max_connect_of_ip: usize,
    /// [Integer] CheckNewIDOfIP 速率阈值。
    pub new_id_rate_per_ip: usize,
    /// [Integer] NomClientPacketSize2（尾数字为 RTTI 长度字节，前缀匹配）。
    pub nom_client_packet_size: usize,
    /// [Integer] MaxClientPacketCount2（CC 判定）。
    pub max_client_packet_count: u32,
    /// [Integer] ClientTimeOutTime2/3（空会话超时毫秒）。
    pub client_timeout_ms: u64,
    /// 分组列表：基础组（[SelGate]/[RunGate]/[LoginGate]）+ Count 个编号组。
    pub groups: Vec<SelGateGroup>,
}

impl Default for GateIniConfig {
    fn default() -> Self {
        Self {
            switches: GateSwitches::default(),
            block_ip_method: BlockIpMethod::Disconnect,
            max_connect_of_ip: 0,
            new_id_rate_per_ip: 0,
            nom_client_packet_size: 0,
            max_client_packet_count: 0,
            client_timeout_ms: 0,
            groups: Vec::new(),
        }
    }
}

impl GateIniConfig {
    /// 解析 Config.ini 文本（节/键大小写不敏感；数值键尾数字容忍）。
    pub fn from_ini_str(text: &str) -> Self {
        use std::collections::HashMap;
        let mut map: HashMap<(String, String), String> = HashMap::new();
        let mut section = String::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            if let Some(rest) = line.strip_prefix('[') {
                if let Some(name) = rest.strip_suffix(']') {
                    section = name.trim().to_lowercase();
                }
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                map.insert(
                    (section.clone(), k.trim().to_lowercase()),
                    v.trim().to_string(),
                );
            }
        }
        let get = |sec: &str, key: &str| map.get(&(sec.to_string(), key.to_string())).cloned();
        let get_bool = |sec: &str, key: &str| -> Option<bool> {
            get(sec, key).map(|v| matches!(v.to_lowercase().as_str(), "1" | "true"))
        };
        let get_int =
            |sec: &str, key: &str| -> Option<u64> { get(sec, key).and_then(|v| v.parse().ok()) };
        // 数值键带尾数字（ClientTimeOutTime2/3、NomClientPacketSize2）：前缀匹配。
        let get_int_prefix = |sec: &str, prefix: &str| -> Option<u64> {
            map.iter()
                .filter(|((s, k), _)| s == sec && k.starts_with(prefix))
                .find_map(|(_, v)| v.parse().ok())
        };

        let mut cfg = Self::default();
        let sw = &mut cfg.switches;
        sw.check_new_id_of_ip =
            get_bool("switch", "checknewidofip").unwrap_or(sw.check_new_id_of_ip);
        sw.check_null_session =
            get_bool("switch", "checknullsession").unwrap_or(sw.check_null_session);
        sw.over_speed_send_back =
            get_bool("switch", "overspeedsendback").unwrap_or(sw.over_speed_send_back);
        sw.defence_cc_packet =
            get_bool("switch", "defenceccpacket").unwrap_or(sw.defence_cc_packet);
        sw.kick_over_speed = get_bool("switch", "kickoverspeed").unwrap_or(sw.kick_over_speed);
        sw.kick_over_packet_size =
            get_bool("switch", "kickoverpacketsize").unwrap_or(sw.kick_over_packet_size);
        cfg.block_ip_method = match get_int("method", "blockipmethod").unwrap_or(0) {
            0 => BlockIpMethod::Disconnect,
            _ => BlockIpMethod::Blocklist,
        };
        cfg.max_connect_of_ip = get_int("integer", "maxconnectofip").unwrap_or(0) as usize;
        cfg.new_id_rate_per_ip = get_int("integer", "checknewidofip").unwrap_or(0) as usize;
        cfg.nom_client_packet_size =
            get_int_prefix("integer", "nomclientpacketsize").unwrap_or(0) as usize;
        cfg.max_client_packet_count =
            get_int_prefix("integer", "maxclientpacketcount").unwrap_or(0) as u32;
        cfg.client_timeout_ms = get_int_prefix("integer", "clienttimeouttime").unwrap_or(0);

        // F4.3：基础组节（三网关同构）+ [SelGates_iocp] Count 编号组。
        let base_sec = ["selgate", "rungate", "logingate"]
            .into_iter()
            .find(|s| get(s, "serveraddr").is_some());
        if let Some(sec) = base_sec {
            let base = SelGateGroup {
                server_addr: get(sec, "serveraddr").unwrap_or_else(|| "127.0.0.1".into()),
                server_port: get_int(sec, "serverport").unwrap_or(5100) as u16,
                gate_port: get_int(sec, "gateport").unwrap_or(7100) as u16,
            };
            let count = get_int("selgates_iocp", "count")
                .or_else(|| get_int(sec, "count"))
                .unwrap_or(0);
            cfg.groups.push(base.clone());
            for i in 1..=count {
                cfg.groups.push(SelGateGroup {
                    server_addr: get(sec, &format!("serveraddr{i}"))
                        .unwrap_or_else(|| base.server_addr.clone()),
                    server_port: get_int(sec, &format!("serverport{i}"))
                        .map(|v| v as u16)
                        .unwrap_or(base.server_port),
                    gate_port: get_int(sec, &format!("gateport{i}"))
                        .map(|v| v as u16)
                        .unwrap_or(base.gate_port),
                });
            }
        }
        cfg
    }

    /// 首组后端地址（sel/run --upstream 缺省来源）。
    pub fn upstream(&self) -> Option<String> {
        self.groups
            .first()
            .map(|g| format!("{}:{}", g.server_addr, g.server_port))
    }

    /// 映射到运行配置：开关决定阈值是否生效（关=0=不限/不检测）。
    pub fn to_gate_config(&self) -> GateConfig {
        let mut cfg = GateConfig::default();
        if let Some(g) = self.groups.first() {
            cfg.listen = format!("0.0.0.0:{}", g.gate_port);
        }
        cfg.max_per_ip = self.max_connect_of_ip;
        cfg.cc_burst = if self.switches.defence_cc_packet {
            self.max_client_packet_count
        } else {
            0
        };
        cfg.max_packet_size = if self.switches.kick_over_packet_size {
            self.nom_client_packet_size
        } else {
            0
        };
        cfg.null_session_ms = if self.switches.check_null_session {
            self.client_timeout_ms
        } else {
            0
        };
        cfg.new_id_rate_per_ip = if self.switches.check_new_id_of_ip {
            self.new_id_rate_per_ip
        } else {
            0
        };
        cfg.block_ip_method = self.block_ip_method;
        cfg
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真实样本 SelGate/Config.ini（出厂态）。
    const SEL_SAMPLE: &str = "\
[Strings]
Title=角色网关
[Integer]
ShowLogLevel=3
ClientTimeOutTime2=180000
MaxConnectOfIP=20
CheckNewIDOfIP=5
NomClientPacketSize2=700
MaxClientPacketCount2=20
[Switch]
CheckNewIDOfIP=1
CheckNullSession=1
OverSpeedSendBack=0
DefenceCCPacket=0
KickOverSpeed=0
KickOverPacketSize=1
[Method]
BlockIPMethod=0
[SelGates_iocp]
Count=0
[SelGate]
ServerAddr=127.0.0.1
ServerPort=5100
GatePort=7100
";

    /// F4.4 验收测试名：gate_sel_switch_tests。
    #[test]
    fn gate_sel_switch_tests() {
        let cfg = GateIniConfig::from_ini_str(SEL_SAMPLE);
        assert_eq!(cfg.switches, GateSwitches::default()); // 出厂态
        assert_eq!(cfg.block_ip_method, BlockIpMethod::Disconnect);
        assert_eq!(cfg.max_connect_of_ip, 20);
        assert_eq!(cfg.new_id_rate_per_ip, 5);
        assert_eq!(cfg.nom_client_packet_size, 700); // 尾数字 2 容忍
        assert_eq!(cfg.max_client_packet_count, 20);
        assert_eq!(cfg.client_timeout_ms, 180000);
        assert_eq!(cfg.groups.len(), 1); // Count=0 → 仅基础组
        assert_eq!(cfg.upstream().as_deref(), Some("127.0.0.1:5100"));
        let run = cfg.to_gate_config();
        assert_eq!(run.listen, "0.0.0.0:7100");
        assert_eq!(run.max_per_ip, 20);
        assert_eq!(run.max_packet_size, 700); // KickOverPacketSize=1 生效
        assert_eq!(run.null_session_ms, 180000);
        assert_eq!(run.cc_burst, 0); // DefenceCCPacket=0 → 不限速
        // 节/键大小写不敏感
        let upper = GateIniConfig::from_ini_str(&SEL_SAMPLE.to_uppercase());
        assert_eq!(upper.max_connect_of_ip, 20);
        assert_eq!(upper.groups.len(), 1);
    }

    /// F4.3 验收测试名：gate_sel_group_tests。
    #[test]
    fn gate_sel_group_tests() {
        let text = format!("{SEL_SAMPLE}\n").replace("Count=0", "Count=2")
            + "ServerAddr1=10.0.0.2\nServerPort1=5101\nGatePort1=7101\n\
               ServerAddr2=10.0.0.3\nServerPort2=5102\nGatePort2=7102\n";
        let cfg = GateIniConfig::from_ini_str(&text);
        assert_eq!(cfg.groups.len(), 3); // 基础组 + 2 编号组
        assert_eq!(cfg.groups[0].gate_port, 7100);
        assert_eq!(cfg.groups[1].server_addr, "10.0.0.2");
        assert_eq!(cfg.groups[1].server_port, 5101);
        assert_eq!(cfg.groups[1].gate_port, 7101);
        assert_eq!(cfg.groups[2].server_addr, "10.0.0.3");
        assert_eq!(cfg.groups[2].gate_port, 7102);
        // 编号组缺键 → 回落基础组值
        let partial = SEL_SAMPLE.replace("Count=0", "Count=1") + "GatePort1=7105\n";
        let cfg = GateIniConfig::from_ini_str(&partial);
        assert_eq!(cfg.groups.len(), 2);
        assert_eq!(cfg.groups[1].server_addr, "127.0.0.1");
        assert_eq!(cfg.groups[1].server_port, 5100);
        assert_eq!(cfg.groups[1].gate_port, 7105);
        // LoginGate 节同构（[LoginGate] 内嵌 Count，无 SelGates_iocp 节）
        let login = "\
[LoginGate]
ServerAddr=127.0.0.1
ServerPort=5500
GatePort=7000
Count=1
ServerAddr1=127.0.0.1
ServerPort1=5501
GatePort1=7001
";
        let cfg = GateIniConfig::from_ini_str(login);
        assert_eq!(cfg.groups.len(), 2);
        assert_eq!(cfg.upstream().as_deref(), Some("127.0.0.1:5500"));
        assert_eq!(cfg.groups[1].gate_port, 7001);
    }

    /// F5.10 验收测试名：gate_run_switch_matrix_tests。
    #[test]
    fn gate_run_switch_matrix_tests() {
        // 六开关全翻转（相对出厂态）
        let flipped = SEL_SAMPLE
            .replace("CheckNewIDOfIP=1", "CheckNewIDOfIP=0")
            .replace("CheckNullSession=1", "CheckNullSession=0")
            .replace("OverSpeedSendBack=0", "OverSpeedSendBack=1")
            .replace("DefenceCCPacket=0", "DefenceCCPacket=1")
            .replace("KickOverSpeed=0", "KickOverSpeed=1")
            .replace("KickOverPacketSize=1", "KickOverPacketSize=0")
            .replace("BlockIPMethod=0", "BlockIPMethod=1");
        let cfg = GateIniConfig::from_ini_str(&flipped);
        assert_eq!(
            cfg.switches,
            GateSwitches {
                check_new_id_of_ip: false,
                check_null_session: false,
                over_speed_send_back: true,
                defence_cc_packet: true,
                kick_over_speed: true,
                kick_over_packet_size: false,
            }
        );
        assert_eq!(cfg.block_ip_method, BlockIpMethod::Blocklist);
        assert_eq!(
            cfg.to_gate_config().block_ip_method,
            BlockIpMethod::Blocklist
        );
        // 开关门控阈值：关 → 0（不限/不检测）
        let run = cfg.to_gate_config();
        assert_eq!(run.cc_burst, 20); // DefenceCCPacket=1 → MaxClientPacketCount 生效
        assert_eq!(run.max_packet_size, 0); // KickOverPacketSize=0 → 不限尺寸
        assert_eq!(run.null_session_ms, 0); // CheckNullSession=0 → 不检测
        assert_eq!(run.new_id_rate_per_ip, 0); // CheckNewIDOfIP=0 → 不限制新会话
        assert_eq!(run.block_ip_method, BlockIpMethod::Blocklist); // flipped BlockIPMethod=1
        // 逐开关独立性：只开 CC，其余保持出厂
        let cc_only = SEL_SAMPLE.replace("DefenceCCPacket=0", "DefenceCCPacket=1");
        let run = GateIniConfig::from_ini_str(&cc_only).to_gate_config();
        assert_eq!(run.cc_burst, 20);
        assert_eq!(run.max_packet_size, 700);
        assert_eq!(run.null_session_ms, 180000);
        assert_eq!(run.new_id_rate_per_ip, 5); // CheckNewIDOfIP=1 → 5/10s
        // RunGate 节同构（[RunGate] 替代 [SelGate]）
        let run_ini = SEL_SAMPLE.replace("[SelGate]", "[RunGate]");
        let cfg = GateIniConfig::from_ini_str(&run_ini);
        assert_eq!(cfg.groups.len(), 1);
        assert_eq!(cfg.upstream().as_deref(), Some("127.0.0.1:5100"));
        // 空文本 → 全默认（无组）
        let empty = GateIniConfig::from_ini_str("");
        assert!(empty.groups.is_empty());
        assert_eq!(empty.upstream(), None);
        assert_eq!(empty.switches, GateSwitches::default());
    }
}
