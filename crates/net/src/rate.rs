//! 限速与连接数控制（详细规划 §3.2：封包频率/连接数/每 IP 上限）。

use std::collections::HashMap;
use std::net::IpAddr;
use std::time::Instant;

/// 时间令牌桶：burst 容量 + 每秒补充速率（封包频率上限用）。
/// `try_acquire(now)` 显式传入时钟，便于确定性测试。
#[derive(Debug, Clone)]
pub struct TokenBucket {
    capacity: f64,
    refill_per_sec: f64,
    tokens: f64,
    last: Instant,
}

impl TokenBucket {
    /// capacity=突发上限，refill_per_sec=每秒补充；0 速率表示不限速。
    pub fn new(capacity: u32, refill_per_sec: u32, now: Instant) -> Self {
        Self {
            capacity: capacity as f64,
            refill_per_sec: refill_per_sec as f64,
            tokens: capacity as f64,
            last: now,
        }
    }

    pub fn unlimited() -> Self {
        Self {
            capacity: f64::INFINITY,
            refill_per_sec: 0.0,
            tokens: f64::INFINITY,
            last: Instant::now(),
        }
    }

    /// 尝试取一个令牌；返回是否放行。
    pub fn try_acquire(&mut self, now: Instant) -> bool {
        if self.refill_per_sec > 0.0 {
            let elapsed = now.saturating_duration_since(self.last).as_secs_f64();
            self.last = now;
            self.tokens = (self.tokens + elapsed * self.refill_per_sec).min(self.capacity);
        }
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

/// 每 IP 连接数限制（对齐 LoginGate `MaxConnectOfIP` 语义，login.md §6.1）。
#[derive(Debug, Default)]
pub struct IpLimiter {
    per_ip_cap: usize,
    counts: HashMap<IpAddr, usize>,
}

impl IpLimiter {
    /// per_ip_cap=0 表示不限制。
    pub fn new(per_ip_cap: usize) -> Self {
        Self {
            per_ip_cap,
            counts: HashMap::new(),
        }
    }

    /// 登记一条新连接；超限返回 false。
    pub fn acquire(&mut self, ip: IpAddr) -> bool {
        let n = self.counts.entry(ip).or_insert(0);
        if self.per_ip_cap > 0 && *n >= self.per_ip_cap {
            return false;
        }
        *n += 1;
        true
    }

    /// 连接关闭时释放。
    pub fn release(&mut self, ip: IpAddr) {
        if let Some(n) = self.counts.get_mut(&ip) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                self.counts.remove(&ip);
            }
        }
    }

    pub fn count(&self, ip: IpAddr) -> usize {
        self.counts.get(&ip).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn token_bucket_burst_and_refill() {
        let t0 = Instant::now();
        let mut tb = TokenBucket::new(2, 10, t0); // 突发 2，每秒补 10
        assert!(tb.try_acquire(t0));
        assert!(tb.try_acquire(t0));
        assert!(!tb.try_acquire(t0)); // 突发耗尽
                                      // 100ms 后补 1 个
        assert!(tb.try_acquire(t0 + Duration::from_millis(100)));
        assert!(!tb.try_acquire(t0 + Duration::from_millis(100)));
        // 1s 后补满但不超容量
        let t1 = t0 + Duration::from_secs(1);
        assert!(tb.try_acquire(t1));
        assert!(tb.try_acquire(t1));
        assert!(!tb.try_acquire(t1));
    }

    #[test]
    fn unlimited_bucket_always_passes() {
        let mut tb = TokenBucket::unlimited();
        let now = Instant::now();
        for _ in 0..10000 {
            assert!(tb.try_acquire(now));
        }
    }

    #[test]
    fn ip_limiter_cap_and_release() {
        let ip: IpAddr = "127.0.0.1".parse().unwrap();
        let mut lim = IpLimiter::new(2);
        assert!(lim.acquire(ip));
        assert!(lim.acquire(ip));
        assert!(!lim.acquire(ip));
        assert_eq!(lim.count(ip), 2);
        lim.release(ip);
        assert!(lim.acquire(ip));
        lim.release(ip);
        lim.release(ip);
        assert_eq!(lim.count(ip), 0);
        lim.release(ip); // 多释放不 panic
    }

    #[test]
    fn ip_limiter_zero_means_unlimited() {
        let ip: IpAddr = "10.0.0.1".parse().unwrap();
        let mut lim = IpLimiter::new(0);
        for _ in 0..1000 {
            assert!(lim.acquire(ip));
        }
    }
}
