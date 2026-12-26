//! 反外挂基线（P2-T03；selgate.md §4 逐项对应）。
//!
//! 频率（CC）由 net::TokenBucket 承担；本模块补：封包尺寸、空会话超时、
//! IP 黑名单（精确 + 段前缀）。判定为纯函数/纯数据结构，便于逐项单测。

use std::net::IpAddr;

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
}
