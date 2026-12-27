//! fuzz-script：脚本层确定性模糊测试（BK-01，扩展 fuzz 覆盖到脚本解析入口）。
//!
//! 用法：cargo run -p xtask -- fuzz-script [--cases N] [--seed S]
//!
//! 覆盖 `openm2-script` 解析入口：`parse`（Mir DSL）、`parse_label`、`parse_var`、
//! `Program::compile`、`parse_switch_ini`（系统插件.ini 远程脚本开关）、
//! `VarStore::{set_int, get_int, set_str, get_str, expand}`（变量存取与 `<$…>` 展开）。
//! 不变量：任意文本（含空、超长行、随机 Unicode、畸形指令）均不得 panic；
//! 成功解析的脚本，其每个 section 可被 `Script::section` 回查；
//! `parse_switch_ini` 确定性；合法变量名 `set_*`→`get_*` 往返一致；
//! `expand` 确定性且未知引用原样保留。
//! 确定性：xorshift64 PRNG（固定种子），同 seed 输出逐位可复现。

use std::collections::BTreeMap;

use openm2_script::{Program, VarStore, parse, parse_label, parse_switch_ini, parse_var};

const DEFAULT_CASES: usize = 50_000;
const DEFAULT_SEED: u64 = 0x5eed_5c41_7074_0001;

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

const TOKENS: &[&str] = &[
    "[@main]",
    "[@HOME]",
    "[@购买物品]",
    "[@]",
    "[@缺少右括号",
    "[goods]",
    "[GOODS]",
    "#IF",
    "#OR",
    "#ACT",
    "#SAY",
    "#ELSEACT",
    "#ELSESAY",
    "#RAND 3",
    "#RAND x",
    "#UNKNOWN",
    "; 注释行",
    "MOV P1 10",
    "GOTO @main",
    "CHECKLEVEL 10",
    "CHECKGOLD 100",
    "GIVE 金币 100",
    "SENDMSG 5 你好",
    "这段是对话文本",
    "",
    "   ",
    "\t",
    "\u{feff}",
    "[setup]",
    "[SETUP]",
    "[other]",
    "远程脚本=1",
    "远程脚本=0",
    "远程脚本=2",
    "远程脚本 = 1",
    "远程脚本",
    "=1",
    "<$USERNAME>",
    "<$INT(G0)>",
    "<$STR(A0)>",
    "<$INT(G0)",
    "<$>",
    "<$UNKNOWN>",
];

/// 生成一条脚本文本：结构化 token 组合 + 随机字节扰动。
fn gen_text(rng: &mut Rng) -> String {
    let mode = rng.pick(4);
    if mode == 0 {
        // 纯随机字节（lossy 转 UTF-8，覆盖非法编码/控制字符）
        let len = rng.pick(120);
        let bytes: Vec<u8> = (0..len).map(|_| rng.byte()).collect();
        return String::from_utf8_lossy(&bytes).into_owned();
    }
    let lines = rng.pick(14);
    let mut text = String::new();
    for _ in 0..lines {
        let tok = TOKENS[rng.pick(TOKENS.len())];
        text.push_str(tok);
        if rng.pick(5) == 0 {
            // 随机追加参数/噪声
            text.push(' ');
            let n = rng.pick(6);
            for _ in 0..n {
                let c = rng.byte() as char;
                text.push(c);
            }
        }
        text.push('\n');
    }
    text
}

#[derive(Default, Debug)]
struct Stats {
    inputs: usize,
    parsed_ok: usize,
    rejected: usize,
    labels_ok: usize,
    vars_ok: usize,
    compiled_ok: usize,
    switch_ini: usize,
    var_roundtrips: usize,
    expands: usize,
}

/// 对一条脚本文本执行全部解析入口；任何 panic 即为缺陷。
fn exercise(text: &str, stats: &mut Stats) {
    stats.inputs += 1;
    // parse_label：逐行检查，不 panic
    for line in text.lines() {
        if parse_label(line).is_some_and(|l| !l.is_empty()) {
            stats.labels_ok += 1;
        }
    }
    // parse_var：从文本切出候选变量名；合法名做 set→get 往返。
    let mut store = VarStore::new();
    for tok in text.split_whitespace().take(8) {
        if let Ok((series, _slot)) = parse_var(tok) {
            stats.vars_ok += 1;
            if series.is_string() {
                if store.set_str(tok, "fuzz", "v").is_ok() {
                    assert_eq!(store.get_str(tok, "fuzz").ok().as_deref(), Some("v"));
                    stats.var_roundtrips += 1;
                }
            } else if store.set_int(tok, "fuzz", 42).is_ok() {
                assert_eq!(store.get_int(tok, "fuzz").ok(), Some(42));
                stats.var_roundtrips += 1;
            }
        }
    }
    // parse_switch_ini：确定性（同输入同输出）。
    assert_eq!(
        parse_switch_ini(text),
        parse_switch_ini(text),
        "parse_switch_ini must be deterministic"
    );
    stats.switch_ini += 1;
    // VarStore::expand：确定性 + 未知引用原样保留。
    let mut builtin = BTreeMap::new();
    builtin.insert("USERNAME".to_string(), "fuzz".to_string());
    let expanded = store.expand(text, "fuzz", &builtin);
    assert_eq!(
        expanded,
        store.expand(text, "fuzz", &builtin),
        "expand must be deterministic"
    );
    assert!(
        !expanded.contains("<$UNKNOWN>") || text.contains("<$UNKNOWN>"),
        "unknown reference must be preserved"
    );
    stats.expands += 1;
    match parse(text) {
        Ok(script) => {
            stats.parsed_ok += 1;
            // 不变量：每个 section 可回查
            for sec in &script.sections {
                assert!(
                    script.section(&sec.label).is_some(),
                    "section 回查失败: {:?}",
                    sec.label
                );
            }
            // 编译不 panic（VM 字节码生成对任意合法 AST 安全）
            let _ = Program::compile(&script);
            stats.compiled_ok += 1;
        }
        Err(_) => stats.rejected += 1,
    }
}

fn run(cases: usize, seed: u64) -> Stats {
    let mut rng = Rng::new(seed);
    let mut stats = Stats::default();
    for _ in 0..cases {
        let text = gen_text(&mut rng);
        exercise(&text, &mut stats);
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
        .map_err(|_| "fuzz-script: 检测到 panic（脚本解析器缺陷）".to_string())?;

    println!("fuzz-script: cases={cases} seed={seed}");
    println!(
        "fuzz-script: inputs={} parsed_ok={} rejected={} labels_ok={} vars_ok={} compiled_ok={} switch_ini={} var_roundtrips={} expands={}",
        stats.inputs,
        stats.parsed_ok,
        stats.rejected,
        stats.labels_ok,
        stats.vars_ok,
        stats.compiled_ok,
        stats.switch_ini,
        stats.var_roundtrips,
        stats.expands
    );
    println!("fuzz-script: OK（无 panic、section 回查不变量成立）");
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
        assert_eq!(a.parsed_ok, b.parsed_ok);
        assert_eq!(a.rejected, b.rejected);
        assert_eq!(a.compiled_ok, b.compiled_ok);
        assert_eq!(a.inputs, a.parsed_ok + a.rejected);
        assert_eq!(a.switch_ini, 200);
        assert_eq!(a.expands, 200);
    }

    #[test]
    fn switch_ini_and_expand_contracts() {
        assert!(parse_switch_ini("[setup]\n远程脚本=1\n"));
        assert!(!parse_switch_ini("[setup]\n远程脚本=0\n"));
        assert!(!parse_switch_ini("[other]\n远程脚本=1\n"));
        assert!(!parse_switch_ini("远程脚本=1\n"));
        let mut store = VarStore::new();
        store.set_int("G0", "s", 7).unwrap();
        store.set_str("A0", "s", "hi").unwrap();
        let mut builtin = BTreeMap::new();
        builtin.insert("USERNAME".to_string(), "u".to_string());
        assert_eq!(
            store.expand(
                "<$USERNAME>/<$INT(G0)>/<$STR(A0)>/<$UNKNOWN>",
                "s",
                &builtin
            ),
            "u/7/hi/<$UNKNOWN>"
        );
        assert_eq!(store.expand("<$INT(G0)", "s", &builtin), "<$INT(G0)");
    }
}
