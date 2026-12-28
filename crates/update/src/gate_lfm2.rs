//! LFM2 `MirUpdateGate`（默认 `:7008`）与 `UpdateServer_x64` 探活协议净室兼容模块。
//!
//! 证据地址与字节偏移详见 `docs/protocol/update.md` §7；本模块仅含纯逻辑状态机，
//! 不依赖 QQWry 版权库（地区字符串由调用方/配置注入），也不含任何原版二进制素材。
//!
//! 要点：
//! - 登录器 → 网关：裸 TCP 连上即分配；网关回 `host|advertised_port`（竖线分隔、无换行、无长度头），
//!   随后立即主动关闭连接；无可用线路时直接断开、不发任何字节。
//! - `!serverinfo.txt`：GBK 编码，格式 `IP或域名:探活端口 关键字\t类型号`，`;` 起首为注释；
//!   类型号 `1` 表示高防组线路，缺省 `0`。
//! - 网关 → 资源服探活：网关主动与每条线路建立长连接，每 30s 发送 12 字节探活请求
//!   （`magic=0xad62c1c3`、`cmd(+4)=100`）；资源服回 12 字节 `cmd(+4)=500` 包，
//!   其中 `+8 u16` 为下发给登录器的业务端口，`+6 u16` 为运行 tick 低 16 位（负载参考）。

/// 探活包魔数（小端 `u32`）。
pub const PROBE_MAGIC: u32 = 0xad62_c1c3;
/// 探活包长度（字节）。
pub const PROBE_LEN: usize = 12;
/// 网关 → 资源服探活请求命令字（`+4 u16`）。
pub const PROBE_CMD_REQ: u16 = 100;
/// 资源服 → 网关探活应答命令字（`+4 u16`）。
pub const PROBE_CMD_REPLY: u16 = 500;
/// 网关在探活长连接上的心跳发送周期（毫秒，`0x7530`）。
pub const PROBE_INTERVAL_MS: u64 = 30_000;
/// 触发高防切换所需的「持续离线 ≥5 秒」线路数阈值（`0x1388`、`0x4aa874`）。
pub const HD_FAULT_MIN_LINES: usize = 2;
/// 判定「持续离线」的毫秒数（`0x1388`）。
pub const HD_OFFLINE_MIN_MS: u64 = 5_000;
/// 高防模式持续窗口毫秒数（`0x493e0`）。
pub const HD_WINDOW_MS: u64 = 300_000;
/// 离线故障统计周期毫秒数（`0x927c0` = 600000）。
pub const HD_FAULT_CYCLE_MS: u64 = 600_000;

/// 构造网关 → 资源服的 12 字节探活请求。
pub fn build_probe_request() -> [u8; PROBE_LEN] {
    let mut out = [0u8; PROBE_LEN];
    out[0..4].copy_from_slice(&PROBE_MAGIC.to_le_bytes());
    out[4..6].copy_from_slice(&PROBE_CMD_REQ.to_le_bytes());
    out
}

/// 构造资源服 → 网关的 12 字节探活应答（对应 `UpdateServer_x64` `0x7da5e0` 分支）。
pub fn build_probe_reply(tick16: u16, advertise_port: u16) -> [u8; PROBE_LEN] {
    let mut out = [0u8; PROBE_LEN];
    out[0..4].copy_from_slice(&PROBE_MAGIC.to_le_bytes());
    out[4..6].copy_from_slice(&PROBE_CMD_REPLY.to_le_bytes());
    out[6..8].copy_from_slice(&tick16.to_le_bytes());
    out[8..10].copy_from_slice(&advertise_port.to_le_bytes());
    out
}

/// 解析出的探活应答内容。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProbeReply {
    /// `+6 u16`（原版写入运行 tick 低 16 位）。
    pub tick16: u16,
    /// `+8 u16`：写入线路下发端口 `[line+0x20]`，分配要求 `>0`。
    pub advertise_port: u16,
}

/// 从字节切片首 12 字节解析探活应答（要求 `magic` 与 `cmd=500` 均匹配）。
pub fn parse_probe_reply(bytes: &[u8]) -> Option<ProbeReply> {
    if bytes.len() < PROBE_LEN {
        return None;
    }
    let magic = u32::from_le_bytes(bytes[0..4].try_into().ok()?);
    let cmd = u16::from_le_bytes(bytes[4..6].try_into().ok()?);
    if magic != PROBE_MAGIC || cmd != PROBE_CMD_REPLY {
        return None;
    }
    Some(ProbeReply {
        tick16: u16::from_le_bytes(bytes[6..8].try_into().ok()?),
        advertise_port: u16::from_le_bytes(bytes[8..10].try_into().ok()?),
    })
}

/// 流式探活应答拆包：从 TCP 流中累计字节并提取下一个有效 `cmd=500` 应答（允许半包/粘包/噪声重同步）。
#[derive(Debug, Default)]
pub struct ProbeReplyDecoder {
    buf: Vec<u8>,
}

impl ProbeReplyDecoder {
    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    pub fn next_reply(&mut self) -> Option<ProbeReply> {
        loop {
            if self.buf.len() < PROBE_LEN {
                return None;
            }
            if let Some(rep) = parse_probe_reply(&self.buf[..PROBE_LEN]) {
                self.buf.drain(..PROBE_LEN);
                return Some(rep);
            }
            self.buf.drain(..1);
        }
    }
}

/// 从 `!serverinfo.txt` 解析出的线路静态配置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateLine {
    /// 原始主机串：IPv4/IPv6 字面量或域名。下发时原样拼接（原版按是否 IP 分别存 `+0x38`/`+0x3c`）。
    pub host: String,
    /// `!serverinfo.txt` 中的端口：网关探活连接目标端口。
    pub probe_port: u16,
    /// 关键字（如 `电信`、`默认`），用于与客户端地区串做子串匹配。
    pub keyword: String,
    /// 类型号（`\t` 后整数）：`1` = 高防组，其余普通。
    pub line_type: i32,
}

impl GateLine {
    /// 若 `host` 是 IP 字面量则返回解析后的 `IpAddr`。
    pub fn host_ip(&self) -> Option<std::net::IpAddr> {
        self.host.parse().ok()
    }

    /// 是否高防线路（`line_type == 1`）。
    pub fn is_high_defense(&self) -> bool {
        self.line_type == 1
    }
}

/// 解析 `!serverinfo.txt` 原始字节（GBK）。
///
/// 还原 `0x4a9e11..0x4a9f6f`：Trim 后空行或首字节 `';'` 跳过；以首个 `':'` 分隔主机与端口段，
/// 以 `':'` 后首个 `' '` 分隔端口段与尾部 `关键字[\t类型]`；缺 `\t` 时类型为 `0`。
/// 无法解析端口或缺分隔符的行安全跳过（原版在该行 `StrToInt` 抛异常路径下同样不会入库）。
pub fn parse_serverinfo_gbk(bytes: &[u8]) -> Vec<GateLine> {
    let (text, _, _) = encoding_rs::GBK.decode(bytes);
    parse_serverinfo_text(&text)
}

/// 已解码文本形式的 `!serverinfo.txt` 解析（便于 UTF-8 测试与内部复用）。
pub fn parse_serverinfo_text(text: &str) -> Vec<GateLine> {
    let mut out = Vec::new();
    for raw in text.lines() {
        // 原版 0x40b17c Trim 去除首尾 <=0x20 的字节。
        let line = raw.trim_matches(|c: char| (c as u32) <= 0x20);
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        let Some(colon) = line.find(':') else {
            continue;
        };
        let after_colon = &line[colon + 1..];
        let Some(sp_rel) = after_colon.find(' ') else {
            continue;
        };
        let port_str = after_colon[..sp_rel].trim_matches(|c: char| (c as u32) <= 0x20);
        let tail = &after_colon[sp_rel + 1..];
        let Ok(probe_port) = port_str.parse::<u16>() else {
            continue;
        };
        if line[..colon].is_empty() {
            continue;
        }
        let (kw_raw, ty_str) = match tail.find('\t') {
            Some(tp) => (&tail[..tp], &tail[tp + 1..]),
            None => (tail, "0"),
        };
        let keyword = kw_raw
            .trim_matches(|c: char| (c as u32) <= 0x20)
            .to_string();
        // 原版 StrToIntDef(type_str, 0)，仅当显式给出时取整数值。
        let line_type = ty_str.trim().parse::<i32>().unwrap_or(0);
        out.push(GateLine {
            host: line[..colon].to_string(),
            probe_port,
            keyword,
            line_type,
        });
    }
    out
}

/// 单线路运行期探活状态（对应网关探活 socket 字段 `+0x30` 连接有效、`+0xc` 在线计数、`+0x20` 下发端口）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProbeStatus {
    /// 探活 TCP 连接当前是否存活（`+0x30`）。
    pub connected: bool,
    /// 在线标志（连接建立置位、断开清零）。
    pub online: bool,
    /// 探活应答 `+8` 学到的下发端口（`+0x20`），未学到或断开时为 0。
    pub advertised_port: u16,
    /// 最近一次探活应答 `+6` 值（tick16）。
    pub last_tick16: u16,
    /// 进入持续离线状态的起始毫秒时间戳（对应 `+0x28`，仅在有明确离线记录后非空）。
    pub offline_since_ms: Option<u64>,
}

impl ProbeStatus {
    /// 是否满足分配基础条件：在线且下发端口 `>0`。
    pub fn assignable(&self) -> bool {
        self.connected && self.online && self.advertised_port > 0
    }

    fn mark_connected(&mut self) {
        self.connected = true;
        self.online = true;
        self.offline_since_ms = None;
    }

    fn mark_disconnected(&mut self, now_ms: u64) {
        self.connected = false;
        self.online = false;
        self.advertised_port = 0;
        if self.offline_since_ms.is_none() {
            self.offline_since_ms = Some(now_ms);
        }
    }
}

/// 带运行状态的线路条目。
#[derive(Debug, Clone)]
pub struct GateLineState {
    pub line: GateLine,
    pub status: ProbeStatus,
}

/// `tick` 驱动结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HdChange {
    /// 高防模式开启（5 分钟内优先分配 `line_type=1` 线路）。
    Enabled,
    /// 5 分钟窗口结束，恢复普通模式。
    Disabled,
}

/// 网关高防状态机与线路分配器（`0x4a9840` 分配 + `0x4aa838` 定时器）。
pub struct GateEngine {
    pub lines: Vec<GateLineState>,
    hd_active: bool,
    hd_started_ms: u64,
    cycle_started_ms: u64,
    offline_fault_count: usize,
    rng: u64,
}

impl GateEngine {
    pub fn new(lines: Vec<GateLine>, now_ms: u64, seed: u64) -> Self {
        let lines = lines
            .into_iter()
            .map(|line| GateLineState {
                line,
                status: ProbeStatus::default(),
            })
            .collect();
        Self {
            lines,
            hd_active: false,
            hd_started_ms: 0,
            cycle_started_ms: now_ms,
            offline_fault_count: 0,
            rng: if seed == 0 {
                0x9e37_79b9_7f4a_7c15
            } else {
                seed
            },
        }
    }

    pub fn hd_active(&self) -> bool {
        self.hd_active
    }

    pub fn offline_fault_count(&self) -> usize {
        self.offline_fault_count
    }

    /// 探活 TCP 连接建立回调（对应 socket connect 事件置在线位）。
    pub fn on_probe_connected(&mut self, index: usize) {
        if let Some(e) = self.lines.get_mut(index) {
            e.status.mark_connected();
        }
    }

    /// 收到 12 字节探活应答（已解析）：写入下发端口 `+0x20` 并刷新在线状态。
    pub fn on_probe_reply(&mut self, index: usize, reply: ProbeReply) {
        if let Some(e) = self.lines.get_mut(index) {
            e.status.connected = true;
            e.status.online = true;
            e.status.advertised_port = reply.advertise_port;
            e.status.last_tick16 = reply.tick16;
            e.status.offline_since_ms = None;
        }
    }

    /// 探活 TCP 断开/超时回调：清零在线计数与下发端口（原版 `0x4aa3e0..0x4aa410`）。
    pub fn on_probe_disconnected(&mut self, index: usize, now_ms: u64) {
        if let Some(e) = self.lines.get_mut(index) {
            e.status.mark_disconnected(now_ms);
        }
    }

    /// 周期定时器（`0x4aa838`）：更新高防开关状态，返回本拍发生的高防切换事件。
    pub fn tick(&mut self, now_ms: u64) -> Option<HdChange> {
        let mut changed = None;
        let cycle_reset = now_ms.saturating_sub(self.cycle_started_ms) >= HD_FAULT_CYCLE_MS;
        if cycle_reset {
            // 原版 0x4aa855 分支：10 分钟到点清零统计并跳过本拍触发判断。
            self.cycle_started_ms = now_ms;
            self.offline_fault_count = 0;
        } else {
            self.offline_fault_count = self.count_long_offline(now_ms);
            if self.offline_fault_count >= HD_FAULT_MIN_LINES && !self.hd_active {
                self.hd_active = true;
                self.hd_started_ms = now_ms;
                changed = Some(HdChange::Enabled);
            }
        }
        if self.hd_active && now_ms.saturating_sub(self.hd_started_ms) >= HD_WINDOW_MS {
            // 原版 0x4aa911 分支：5 分钟窗口结束，关闭高防并重置统计周期。
            self.hd_active = false;
            self.cycle_started_ms = now_ms;
            self.offline_fault_count = 0;
            changed = Some(HdChange::Disabled);
        }
        changed
    }

    /// 统计「有离线记录且持续离线 ≥5 秒、当前离线」的线路数（`0x4aa8de..0x4aa901`）。
    pub fn count_long_offline(&self, now_ms: u64) -> usize {
        self.lines
            .iter()
            .filter(|e| {
                !e.status.online
                    && e.status
                        .offline_since_ms
                        .is_some_and(|since| now_ms.saturating_sub(since) >= HD_OFFLINE_MIN_MS)
            })
            .count()
    }

    /// 为客户端分配线路索引。
    ///
    /// - 候选基础条件：探活在线且下发端口 `>0` 且关键字非空；
    /// - 第 1 级（仅高防窗口内）：`line_type==1` 且关键字为 `region` 子串；
    /// - 第 2 级：不限类型，关键字为 `region` 子串；
    /// - 第 3 级：不限类型，`"默认".contains(keyword)`（与原版 `Pos(keyword, '默认')` 一致）；
    /// - 候选内均匀随机抽取（无粘性、无连接数负载表），无候选返回 `None`。
    pub fn assign(&mut self, region: &str, _now_ms: u64) -> Option<usize> {
        let base_ok = |e: &GateLineState| e.status.assignable() && !e.line.keyword.is_empty();
        let mut cand: Vec<usize> = Vec::new();
        if self.hd_active {
            for (i, e) in self.lines.iter().enumerate() {
                if e.line.is_high_defense()
                    && base_ok(e)
                    && region.contains(e.line.keyword.as_str())
                {
                    cand.push(i);
                }
            }
        }
        if cand.is_empty() {
            for (i, e) in self.lines.iter().enumerate() {
                if base_ok(e) && region.contains(e.line.keyword.as_str()) {
                    cand.push(i);
                }
            }
        }
        if cand.is_empty() {
            for (i, e) in self.lines.iter().enumerate() {
                if base_ok(e) && "默认".contains(e.line.keyword.as_str()) {
                    cand.push(i);
                }
            }
        }
        if cand.is_empty() {
            return None;
        }
        let idx = self.next_uniform(cand.len());
        Some(cand[idx])
    }

    /// 分配成功后的下发字符串：`host|advertised_port`（竖线分隔，无换行）。
    pub fn format_reply(&self, index: usize) -> Option<String> {
        let e = self.lines.get(index)?;
        Some(format!("{}|{}", e.line.host, e.status.advertised_port))
    }

    fn next_uniform(&mut self, upper: usize) -> usize {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng % upper as u64) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_frame_roundtrip() {
        let req = build_probe_request();
        assert_eq!(req.len(), 12);
        assert_eq!(
            u32::from_le_bytes(req[0..4].try_into().unwrap()),
            0xad62_c1c3
        );
        assert_eq!(u16::from_le_bytes(req[4..6].try_into().unwrap()), 100);
        let rep = build_probe_reply(0x1234, 7009);
        assert_eq!(
            parse_probe_reply(&rep),
            Some(ProbeReply {
                tick16: 0x1234,
                advertise_port: 7009
            })
        );
        // 非 500 或错魔数忽略
        assert!(parse_probe_reply(&req).is_none());
        let mut dec = ProbeReplyDecoder::default();
        dec.push(&rep[..5]);
        assert!(dec.next_reply().is_none());
        dec.push(&rep[5..]);
        assert!(dec.next_reply().unwrap().advertise_port == 7009);
        // 完整包前的前缀噪声可在缓冲足够后重同步跳过
        dec.push(&[0xff, 0x00]);
        dec.push(&rep);
        assert!(dec.next_reply().unwrap().advertise_port == 7009);
    }

    #[test]
    fn parse_gbk_serverinfo() {
        let text = ";微端IP:微端端口 关键字\r\n\
                    10.0.0.1:7009 电信\t1\r\n\
                    10.0.0.2:7010 联通\n\
                    node.example.com:7009 默认\t0\n\
                    bad-line\n\
                    10.0.0.9:bad 电信\n";
        let (gbk, _, _) = encoding_rs::GBK.encode(text);
        let lines = parse_serverinfo_gbk(&gbk);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].keyword, "电信");
        assert_eq!(lines[0].line_type, 1);
        assert_eq!(lines[1].line_type, 0);
        assert_eq!(lines[1].keyword, "联通");
        assert_eq!(lines[2].host, "node.example.com");
    }

    fn online_engine(seed: u64) -> GateEngine {
        let txt = "10.0.0.1:7009 电信\t1\n\
                   10.0.0.2:7009 电信\t0\n\
                   10.0.0.3:7009 默认\t0\n";
        let mut e = GateEngine::new(parse_serverinfo_text(txt), 0, seed);
        for i in 0..3 {
            e.on_probe_connected(i);
            e.on_probe_reply(
                i,
                ProbeReply {
                    tick16: 1,
                    advertise_port: 7009,
                },
            );
        }
        e
    }

    #[test]
    fn allocate_tiers_and_reply() {
        // 未学到端口前不可分配
        let mut cold = GateEngine::new(parse_serverinfo_text("10.0.0.1:7009 电信\n"), 0, 7);
        cold.on_probe_connected(0);
        assert_eq!(cold.assign("广东电信", 0), None);
        cold.on_probe_reply(
            0,
            ProbeReply {
                tick16: 1,
                advertise_port: 7009,
            },
        );
        let idx = cold.assign("广东电信", 0).unwrap();
        assert_eq!(cold.format_reply(idx).unwrap(), "10.0.0.1|7009");

        let mut e = online_engine(42);
        // 普通模式电信关键字命中前两条，默认线路不参与
        for _ in 0..20 {
            let i = e.assign("广东电信", 10).unwrap();
            assert!(e.lines[i].line.keyword == "电信");
        }
        // 地区无匹配 → 「默认」兜底
        let i = e.assign("未知地区", 20).unwrap();
        assert_eq!(i, 2);
        // 全部离线 → None
        for k in 0..3 {
            e.on_probe_disconnected(k, 30);
        }
        assert_eq!(e.assign("广东电信", 40), None);
    }

    #[test]
    fn high_defense_trigger_and_expiry() {
        // 3 条线路：2 条普通，1 条高防（关键字均为「电信」，由类型位区分高防）
        let txt = "10.0.0.1:7009 电信\t0\n10.0.0.2:7009 电信\t0\n10.0.0.3:7009 电信\t1\n";
        let mut e = GateEngine::new(parse_serverinfo_text(txt), 0, 99);
        for i in 0..3 {
            e.on_probe_connected(i);
            e.on_probe_reply(
                i,
                ProbeReply {
                    tick16: 1,
                    advertise_port: 7009,
                },
            );
        }
        // 断掉两条普通线路；前 5 秒不触发
        e.on_probe_disconnected(0, 1_000);
        e.on_probe_disconnected(1, 1_000);
        assert_eq!(e.tick(5_999), None);
        assert!(!e.hd_active());
        // 持续离线 ≥5000ms 且数量 ≥2 → 开启高防窗口
        assert_eq!(e.tick(6_000), Some(HdChange::Enabled));
        assert!(e.hd_active());
        // 高防窗口内只分配 line_type=1（但高防线路若关键字不匹配电信地区也会回退，此处匹配）
        for _ in 0..10 {
            assert_eq!(e.assign("深圳电信", 7_000), Some(2));
        }
        // 300_000ms 后恢复普通模式
        assert_eq!(e.tick(306_000), Some(HdChange::Disabled));
        assert!(!e.hd_active());
    }
}
