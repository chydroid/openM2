//! 反外挂基线（P2-T03；selgate.md §4 逐项对应）。
//!
//! 频率（CC）由 net::TokenBucket 承担；本模块补：封包尺寸、空会话超时、
//! IP 黑名单（精确 + 段前缀）。判定为纯函数/纯数据结构，便于逐项单测。

use std::collections::HashMap;
use std::net::IpAddr;
use std::time::{Duration, Instant};

/// 封包尺寸判定（KickOverPacketSize，selgate.md §2）。
/// 返回 true = 超限应踢。limit=0 表示不限。
pub fn over_packet_size(wire_len: usize, limit: usize) -> bool {
    limit > 0 && wire_len > limit
}

/// IP 黑名单（BlockIPList.txt 精确 + BlockIPAreaList.txt 段前缀）。
#[derive(Debug, Default, Clone)]
pub struct IpBlocklist {
    exact: Vec<IpAddr>,
    /// 段前缀按字符串点分前缀匹配（如 "10.0." 匹配 10.0.*.*）。
    prefixes: Vec<String>,
}

impl IpBlocklist {
    /// 解析两个列表文本（每行一条；# 开头注释；空行忽略）。
    pub fn parse(exact_txt: &str, area_txt: &str) -> Self {
        let exact = exact_txt
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .filter_map(|l| l.parse::<IpAddr>().ok())
            .collect();
        let prefixes = area_txt
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|l| l.to_string())
            .collect();
        Self { exact, prefixes }
    }

    pub fn is_blocked(&self, ip: IpAddr) -> bool {
        if self.exact.contains(&ip) {
            return true;
        }
        let s = ip.to_string();
        self.prefixes.iter().any(|p| s.starts_with(p.as_str()))
    }

    pub fn is_empty(&self) -> bool {
        self.exact.is_empty() && self.prefixes.is_empty()
    }

    /// 动态加入精确封禁 IP（`BlockIPMethod=1` 违规封禁）。
    pub fn insert(&mut self, ip: IpAddr) {
        if !self.exact.contains(&ip) {
            self.exact.push(ip);
        }
    }
}

/// 每 IP 新建会话速率限制（`CheckNewIDOfIP`，selgate.md §2）。
///
/// 采用 10 秒滑动窗口（OpenM2 窗口取值，原版窗口长度未由字符串直接确证）；
/// `limit == 0` 表示不限制。断开连接不扣减窗口记录（防止快速重连绕过）。
#[derive(Debug)]
pub struct NewIdRateLimiter {
    limit: usize,
    window: Duration,
    hits: HashMap<IpAddr, Vec<Instant>>,
}

impl NewIdRateLimiter {
    pub fn new(limit: usize, window: Duration) -> Self {
        Self {
            limit,
            window,
            hits: HashMap::new(),
        }
    }

    /// 记录一次来自 `ip` 的新建会话尝试；返回 true 表示未超阈值允许接入。
    pub fn allow(&mut self, ip: IpAddr, now: Instant) -> bool {
        if self.limit == 0 {
            return true;
        }
        let entries = self.hits.entry(ip).or_default();
        let cutoff = now.checked_sub(self.window).unwrap_or(now);
        entries.retain(|t| *t > cutoff);
        if entries.len() >= self.limit {
            return false;
        }
        entries.push(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packet_size_limit() {
        assert!(!over_packet_size(100, 0));
        assert!(!over_packet_size(100, 100));
        assert!(over_packet_size(101, 100));
    }

    #[test]
    fn blocklist_exact_and_prefix() {
        let bl = IpBlocklist::parse("# comment\n1.2.3.4\n\nbad-line\n", "10.0.\n192.168.1.\n");
        assert!(bl.is_blocked("1.2.3.4".parse().unwrap()));
        assert!(!bl.is_blocked("1.2.3.5".parse().unwrap()));
        assert!(bl.is_blocked("10.0.9.9".parse().unwrap()));
        assert!(bl.is_blocked("192.168.1.77".parse().unwrap()));
        assert!(!bl.is_blocked("192.168.2.77".parse().unwrap()));
        assert!(IpBlocklist::default().is_empty());
    }

    #[test]
    fn new_id_rate_limiter_enforces_window_per_ip() {
        let mut lim = NewIdRateLimiter::new(2, Duration::from_secs(10));
        let t0 = Instant::now();
        let a: IpAddr = "10.0.0.1".parse().unwrap();
        let b: IpAddr = "10.0.0.2".parse().unwrap();
        assert!(lim.allow(a, t0));
        assert!(lim.allow(a, t0 + Duration::from_secs(1)));
        assert!(!lim.allow(a, t0 + Duration::from_secs(2)));
        // 不影响其它 IP；窗口滑动后恢复
        assert!(lim.allow(b, t0 + Duration::from_secs(2)));
        assert!(lim.allow(a, t0 + Duration::from_secs(10)));
        // limit=0 永不限制
        let mut unlimited = NewIdRateLimiter::new(0, Duration::from_secs(10));
        for _ in 0..100 {
            assert!(unlimited.allow(a, t0));
        }
    }
}
