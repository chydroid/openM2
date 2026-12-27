//! fuzz-db：数据库层确定性模糊测试（BK-01，扩展 fuzz 覆盖到 db 解析入口）。
//!
//! 用法：cargo run -p xtask -- fuzz-db [--cases N] [--seed S]
//!
//! 覆盖 `openm2-db` 的纯解析入口：`NameFilter::from_lists`、
//! `DenyLists::from_lists`、`Moderation::with_muted_names` 及其判定函数、
//! `password::verify_password`（PHC 解析）。不变量：任意文本/PHC 不得 panic；
//! 空词表不命中；`verify_password` 对非法 PHC 返回 Err 而非 panic。
//! 确定性：xorshift64 PRNG（固定种子），同 seed 输出逐位可复现。

use openm2_db::moderation::{DenyLists, Moderation, ModerationSwitches, NameFilter};
use openm2_db::password::verify_password;

const DEFAULT_CASES: usize = 5_000;
const DEFAULT_SEED: u64 = 0x5eed_6462_0000_0001;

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

    fn byte(&mut self) -> u8 {
        self.next_u64() as u8
    }
}

const WORDS: &[&str] = &[
    "GM",
    "admin",
    "测试",
    "玩家",
    "10.0.",
    "127.0.0.1",
    "abc",
    "ABC",
    " ",
    "\t",
    "\u{feff}",
    "a\nb",
    "x\ry",
    "0",
    "999999999999999999999",
];

fn gen_text(rng: &mut Rng) -> String {
    if rng.pick(4) == 0 {
        let len = rng.pick(80);
        let bytes: Vec<u8> = (0..len).map(|_| rng.byte()).collect();
        return String::from_utf8_lossy(&bytes).into_owned();
    }
    let n = rng.pick(8);
    let mut out = String::new();
    for _ in 0..n {
        out.push_str(WORDS[rng.pick(WORDS.len())]);
        if rng.pick(2) == 0 {
            out.push('\n');
        }
    }
    out
}

#[derive(Default, Debug)]
struct Stats {
    inputs: usize,
    name_blocks: usize,
    deny_hits: usize,
    muted_hits: usize,
    phc_rejected: usize,
}

fn exercise(rng: &mut Rng, stats: &mut Stats) {
    stats.inputs += 1;
    let a = gen_text(rng);
    let b = gen_text(rng);
    let c = gen_text(rng);
    let d = gen_text(rng);
    let e = gen_text(rng);
    let probe = gen_text(rng);

    // NameFilter：空词表不命中；任意文本不 panic
    let nf = NameFilter::from_lists(&a, &b);
    if nf.blocks_new_human(&probe) || nf.blocks_ranking(&probe) {
        stats.name_blocks += 1;
    }
    let empty = NameFilter::from_lists("", "");
    assert!(empty.is_empty());
    assert!(!empty.blocks_new_human(&probe));
    assert!(!empty.blocks_ranking(&probe));

    // DenyLists：任意文本不 panic
    let deny = DenyLists::from_lists(&a, &b, &c, &d, &e);
    if deny.denies_account(&probe)
        || deny.denies_chr_name(&probe)
        || deny.denies_ip(&probe)
        || deny.denies_machine(&probe)
    {
        stats.deny_hits += 1;
    }

    // Moderation 门面：开关 + 词表 + 禁言名单
    let modr = Moderation::new(ModerationSwitches::default(), nf, deny).with_muted_names(&a);
    if modr.rejects_new_name(&probe)
        || modr.rejects_ranking_name(&probe)
        || modr.rejects_login(&probe, &probe, &probe)
        || modr.is_muted_name(&probe)
    {
        stats.muted_hits += 1;
    }

    // PHC 解析：非法 PHC 返回 Err（不 panic）；随机文本几乎必然非法
    if verify_password(&probe, &a).is_err() {
        stats.phc_rejected += 1;
    }
}

fn run(cases: usize, seed: u64) -> Stats {
    let mut rng = Rng::new(seed);
    let mut stats = Stats::default();
    for _ in 0..cases {
        exercise(&mut rng, &mut stats);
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
        .map_err(|_| "fuzz-db: 检测到 panic（db 解析入口缺陷）".to_string())?;

    println!("fuzz-db: cases={cases} seed={seed}");
    println!(
        "fuzz-db: inputs={} name_blocks={} deny_hits={} muted_hits={} phc_rejected={}",
        stats.inputs, stats.name_blocks, stats.deny_hits, stats.muted_hits, stats.phc_rejected
    );
    println!("fuzz-db: OK（无 panic、空词表不命中不变量成立）");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_run_no_panic_and_deterministic() {
        let a = run(100, 42);
        let b = run(100, 42);
        assert_eq!(a.inputs, 100);
        assert_eq!(a.name_blocks, b.name_blocks);
        assert_eq!(a.deny_hits, b.deny_hits);
        assert_eq!(a.muted_hits, b.muted_hits);
        assert_eq!(a.phc_rejected, b.phc_rejected);
    }
}
