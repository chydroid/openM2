//! fuzz-m2：游戏引擎层确定性模糊测试（BK-01，扩展 fuzz 覆盖到 m2 解析入口）。
//!
//! 用法：cargo run -p xtask -- fuzz-m2 [--cases N] [--seed S]
//!
//! 覆盖 `openm2-m2` 的纯解析入口：`Map::parse`（文本地图头/行宽/瓦片字符）、
//! `Deal::parse_line`（元宝流水 `seq|who|kind|amount|order_id`）。
//! 不变量：任意文本不得 panic；合法地图往返一致（tile/walkable 语义）；
//! 合法流水 `to_line`→`parse_line` 往返一致。
//! 确定性：xorshift64 PRNG（固定种子），同 seed 输出逐位可复现。

use openm2_core::MapPoint;
use openm2_m2::{Deal, Map};

const DEFAULT_CASES: usize = 5_000;
const DEFAULT_SEED: u64 = 0x5eed_6d32_0000_0001;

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

const MAP_TOKENS: &[&str] = &[
    "OPENM2MAP",
    "openm2map",
    "0",
    "-1",
    "1",
    "2",
    "64",
    "2147483647",
    "-2147483648",
    "999999999999999999999",
    ".",
    "#",
    "x",
    " ",
    "\t",
    "\r",
    "\n",
    "\u{feff}",
    "图",
];

const DEAL_TOKENS: &[&str] = &[
    "0",
    "1",
    "18446744073709551615",
    "18446744073709551616",
    "-1",
    "abc",
    "recharge-gold",
    "recharge-bound",
    "spend",
    "transfer-out",
    "transfer-in",
    "tax",
    "unknown-kind",
    "玩家",
    "|",
    "",
    " ",
    "\u{feff}",
];

fn gen_map_text(rng: &mut Rng) -> String {
    let mut s = String::new();
    let parts = rng.pick(8);
    for i in 0..parts {
        if i > 0 {
            s.push(if rng.pick(2) == 0 { ' ' } else { '\n' });
        }
        let tok = MAP_TOKENS[rng.pick(MAP_TOKENS.len())];
        s.push_str(tok);
        // 偶尔追加随机字节（含非 ASCII / 控制字符）。
        if rng.pick(4) == 0 {
            let n = rng.pick(6);
            for _ in 0..n {
                s.push(rng.byte() as char);
            }
        }
    }
    s
}

fn gen_deal_line(rng: &mut Rng) -> String {
    let fields = rng.pick(8);
    let mut parts = Vec::new();
    for _ in 0..fields {
        let tok = DEAL_TOKENS[rng.pick(DEAL_TOKENS.len())];
        parts.push(tok.to_string());
    }
    parts.join("|")
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Stats {
    inputs: usize,
    maps_ok: usize,
    maps_rejected: usize,
    deals_ok: usize,
    deals_rejected: usize,
    roundtrips: usize,
}

/// 合法地图样本：解析成功后逐格校验 tile/walkable 语义与越界拒绝。
fn verify_map(m: &Map) {
    assert!(m.width > 0 && m.height > 0);
    for y in 0..m.height {
        for x in 0..m.width {
            let p = MapPoint::new(x, y);
            assert!(m.in_bounds(p));
            let t = m.tile(p).expect("in-bounds tile");
            assert_eq!(m.walkable(p), t == openm2_m2::Tile::Walkable);
        }
    }
    assert!(!m.in_bounds(MapPoint::new(m.width, 0)));
    assert!(!m.in_bounds(MapPoint::new(0, m.height)));
    assert!(!m.in_bounds(MapPoint::new(-1, 0)));
    assert!(m.tile(MapPoint::new(m.width, m.height)).is_none());
}

fn exercise(rng: &mut Rng, stats: &mut Stats) {
    stats.inputs += 1;

    // 1) 随机地图文本：不得 panic；成功则语义校验。
    let text = gen_map_text(rng);
    match Map::parse("fuzz", &text) {
        Ok(m) => {
            stats.maps_ok += 1;
            verify_map(&m);
        }
        Err(_) => stats.maps_rejected += 1,
    }

    // 2) 构造合法地图：解析必成功且往返一致。
    let w = 1 + rng.pick(8) as i32;
    let h = 1 + rng.pick(8) as i32;
    let mut src = format!("OPENM2MAP {w} {h}\n");
    for _ in 0..h {
        for _ in 0..w {
            src.push(if rng.pick(3) == 0 { '#' } else { '.' });
        }
        src.push('\n');
    }
    let m = Map::parse("fuzz-ok", &src).expect("valid map must parse");
    verify_map(&m);
    stats.roundtrips += 1;

    // 3) 随机流水行：不得 panic。
    let line = gen_deal_line(rng);
    match Deal::parse_line(&line) {
        Some(d) => {
            stats.deals_ok += 1;
            // 4) 合法流水往返一致。
            let back = Deal::parse_line(&d.to_line()).expect("deal roundtrip");
            assert_eq!(back, d);
            stats.roundtrips += 1;
        }
        None => stats.deals_rejected += 1,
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
        .map_err(|_| "fuzz-m2: 检测到 panic（m2 解析入口缺陷）".to_string())?;

    println!("fuzz-m2: cases={cases} seed={seed}");
    println!(
        "fuzz-m2: inputs={} maps_ok={} maps_rejected={} deals_ok={} deals_rejected={} roundtrips={}",
        stats.inputs,
        stats.maps_ok,
        stats.maps_rejected,
        stats.deals_ok,
        stats.deals_rejected,
        stats.roundtrips
    );
    println!("fuzz-m2: OK（无 panic、地图/流水往返一致不变量成立）");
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
        assert_eq!(a, b);
        // 构造样本保证每 case 至少 1 次地图往返。
        assert!(a.roundtrips >= 100);
    }

    #[test]
    fn malformed_maps_rejected_not_panicked() {
        for text in [
            "",
            "OPENM2MAP",
            "OPENM2MAP 0 1\n",
            "OPENM2MAP -1 1\n",
            "OPENM2MAP 2 2\n..\n",
            "OPENM2MAP 2 1\n...\n",
            "OPENM2MAP 1 1\nx\n",
            "OTHER 1 1\n.\n",
        ] {
            assert!(Map::parse("bad", text).is_err(), "should reject: {text:?}");
        }
    }

    #[test]
    fn malformed_deals_rejected_not_panicked() {
        for line in [
            "",
            "1",
            "1|a|spend",
            "x|a|spend|1|o",
            "1|a|nope|1|o",
            "1|a|spend|y|o",
            "-1|a|spend|1|o",
        ] {
            assert!(Deal::parse_line(line).is_none(), "should reject: {line:?}");
        }
    }
}
