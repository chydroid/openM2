//! openm2-net：会话/限速/背压骨架。P1-T03 实现 tokio 会话与背压策略。

/// 背压策略：写通道满时的处理（对齐 RunGate [Switch] 组语义，§3.2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BackpressurePolicy {
    /// 满则断连（默认，防慢客户端拖垮网关）。
    #[default]
    Disconnect,
    /// 丢弃最旧帧（仅适用于可丢的状态广播）。
    DropOldest,
}

/// 令牌桶限速骨架（每 IP 封包频率上限用；P1-T03 接 tokio 时钟）。
#[derive(Debug)]
pub struct RateLimiter {
    capacity: u32,
    tokens: u32,
}

impl RateLimiter {
    pub fn new(capacity: u32) -> Self {
        Self {
            capacity,
            tokens: capacity,
        }
    }

    /// 尝试取一个令牌；返回是否放行。
    pub fn try_acquire(&mut self) -> bool {
        if self.tokens > 0 {
            self.tokens -= 1;
            true
        } else {
            false
        }
    }

    /// 周期补充（由定时器调用），不超过容量。
    pub fn refill(&mut self, n: u32) {
        self.tokens = self.capacity.min(self.tokens.saturating_add(n));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_limiter_exhausts_and_refills() {
        let mut rl = RateLimiter::new(2);
        assert!(rl.try_acquire());
        assert!(rl.try_acquire());
        assert!(!rl.try_acquire());
        rl.refill(10);
        assert!(rl.try_acquire());
        assert!(rl.try_acquire());
        assert!(!rl.try_acquire()); // refill 不超容量
    }

    #[test]
    fn default_policy_disconnects() {
        assert_eq!(
            BackpressurePolicy::default(),
            BackpressurePolicy::Disconnect
        );
    }
}
