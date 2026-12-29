//! fuzz-net：网络层确定性模糊测试（BK-01，扩展 fuzz 覆盖到 net 入口）。
//!
//! 用法：cargo run -p xtask -- fuzz-net [--cases N] [--seed S]
//!
//! 覆盖 `openm2-net` 的限流入口：`TokenBucket::{new,unlimited,try_acquire}`、
//! `IpLimiter::{new,acquire,release,count}`。不变量：任意容量/速率/时间序列
//! 不得 panic；`unlimited` 恒放行；有限桶放行数不超过容量 + 补充量；
//! `IpLimiter` 计数不超过上限且 release 后不 panic。
//! 确定性：xorshift64 PRNG（固定种子），同 seed 输出逐位可复现。

use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use openm2_net::{IpLimiter, TokenBucket};

const DEFAULT_CASES: usize = 20_000;
const DEFAULT_SEED: u64 = 0x5eed_6e65_7400_0001;

/// 确定性 xorshift64 PRNG。
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn pick(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next_u64() % n as u64) as usize
        }
    }
}

#[derive(Default, Debug)]
struct Stats {
    inputs: usize,
    bucket_allowed: usize,
    bucket_denied: usize,
    limiter_acquired: usize,
    limiter_rejected: usize,
}

/// 令牌桶：随机容量/速率/时间步，验证不 panic 与放行上界。
fn exercise_bucket(rng: &mut Rng, stats: &mut Stats) {
    let capacity = rng.pick(65) as u32;
    let refill = rng.pick(65) as u32;
    let t0 = Instant::now();
    let mut tb = TokenBucket::new(capacity, refill, t0);
    let mut now = t0;
    let mut allowed = 0usize;
    let mut elapsed_ms = 0u64;
    for _ in 0..rng.pick(64) {
        let step = rng.pick(500) as u64;
        now += Duration::from_millis(step);
        elapsed_ms += step;
        if tb.try_acquire(now) {
            allowed += 1;
            stats.bucket_allowed += 1;
        } else {
            stats.bucket_denied += 1;
        }
    }
    // 上界：初始容量 + 累计补充量（tokens 恒被 min(capacity) 截断，故补充量不会超此值）
    let bound = capacity as f64 + (elapsed_ms as f64 / 1000.0) * refill as f64;
    assert!(
        allowed as f64 <= bound + 1e-9,
        "令牌桶放行超上界: allowed={allowed} bound={bound}"
    );
    // unlimited 恒放行
    let mut un = TokenBucket::unlimited();
    for _ in 0..8 {
        assert!(un.try_acquire(now));
    }
}

/// 每 IP 限流：随机上限/IP 池/acquire-release 序列。
fn exercise_limiter(rng: &mut Rng, stats: &mut Stats) {
    let cap = rng.pick(9);
    let mut lim = IpLimiter::new(cap);
    let pool: Vec<IpAddr> = (0..4)
        .map(|i| IpAddr::V4(Ipv4Addr::new(10, 0, 0, i as u8)))
        .collect();
    for _ in 0..rng.pick(64) {
        let ip = pool[rng.pick(pool.len())];
        if rng.pick(3) == 0 {
            lim.release(ip);
        } else if lim.acquire(ip) {
            stats.limiter_acquired += 1;
        } else {
            stats.limiter_rejected += 1;
        }
        if cap > 0 {
            assert!(
                lim.count(ip) <= cap,
                "IpLimiter 计数超上限: {}",
                lim.count(ip)
            );
        } else {
            // cap==0 表示不限制：每 IP 计数单调不减。
            assert!(lim.acquire(ip));
            let c = lim.count(ip);
            lim.release(ip);
            assert_eq!(lim.count(ip), c - 1);
        }
    }
    // 释放不存在的 IP 不 panic
    lim.release(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 1)));
}

fn run(cases: usize, seed: u64) -> Stats {
    let mut rng = Rng::new(seed);
    let mut stats = Stats::default();
    for _ in 0..cases {
        stats.inputs += 1;
        exercise_bucket(&mut rng, &mut stats);
        exercise_limiter(&mut rng, &mut stats);
    }
    stats
}

pub fn run_main(args: &[String]) -> Result<(), String> {
    let cases = args
        .iter()
        .position(|a| a == "--cases")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_CASES);
    let seed = args
        .iter()
        .position(|a| a == "--seed")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_SEED);

    let stats = std::panic::catch_unwind(|| run(cases, seed))
        .map_err(|_| "fuzz-net: 检测到 panic（限流器缺陷）".to_string())?;

    println!("fuzz-net: cases={cases} seed={seed}");
    println!(
        "fuzz-net: inputs={} bucket_allowed={} bucket_denied={} limiter_acquired={} limiter_rejected={}",
        stats.inputs,
        stats.bucket_allowed,
        stats.bucket_denied,
        stats.limiter_acquired,
        stats.limiter_rejected
    );
    println!("fuzz-net: OK（无 panic、放行上界与计数上限不变量成立）");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_run_no_panic_and_deterministic() {
        let a = run(200, 42);
        let b = run(200, 42);
        assert_eq!(a.inputs, 200);
        assert_eq!(a.bucket_allowed, b.bucket_allowed);
        assert_eq!(a.bucket_denied, b.bucket_denied);
        assert_eq!(a.limiter_acquired, b.limiter_acquired);
        assert_eq!(a.limiter_rejected, b.limiter_rejected);
    }
}
