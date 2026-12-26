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
        }
    }
}
