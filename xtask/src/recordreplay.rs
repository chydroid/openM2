//! P0-T05/T07：record / replay 子命令 CLI（核心逻辑在 replay 模块，已单测验证）。
//!
//! 用法：
//!   cargo run -p xtask -- record --listen 127.0.0.1:7001 --target 127.0.0.1:7000 \
//!       --out tests/replay/login/0001_ok.jsonl --name login_0001 [--sanitize alice=USER1]... \
//!       [--mask 0:22:per-connection-random-key]...
//!   cargo run -p xtask -- replay --session tests/replay/login/0001_ok.jsonl \
//!       --target 127.0.0.1:7000 [--speed 1.0] [--quiet-ms 1000] [--timeout-secs 60]

use std::path::PathBuf;
use std::time::Duration;

use crate::replay::{Dir, Mask, RecordOptions, ReplayOptions, Session, record, replay};

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn num<T: std::str::FromStr>(args: &[String], name: &str, default: T) -> T {
    flag(args, name)
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

pub fn run_record(args: &[String]) -> Result<(), String> {
    let listen = flag(args, "--listen").ok_or("record 需要 --listen <addr>")?;
    let target = flag(args, "--target").ok_or("record 需要 --target <addr>")?;
    let out = PathBuf::from(flag(args, "--out").ok_or("record 需要 --out <file>")?);
    let name = flag(args, "--name").unwrap_or_else(|| "session".into());
    let mut sanitize = Vec::new();
    for (i, a) in args.iter().enumerate() {
        if a == "--sanitize" {
            let rule = args.get(i + 1).ok_or("--sanitize 需要 find=replace 参数")?;
            let (f, r) = rule
                .split_once('=')
                .ok_or("--sanitize 参数格式应为 find=replace")?;
            sanitize.push((f.as_bytes().to_vec(), r.as_bytes().to_vec()));
        }
    }
    let mut whitelist = Vec::new();
    for (i, a) in args.iter().enumerate() {
        if a == "--mask" {
            let spec = args.get(i + 1).ok_or("--mask 需要 off:len:reason 参数")?;
            let mut it = spec.splitn(3, ':');
            let offset: usize = it
                .next()
                .and_then(|v| v.parse().ok())
                .ok_or("--mask offset 应为整数")?;
            let len: usize = it
                .next()
                .and_then(|v| v.parse().ok())
                .ok_or("--mask len 应为整数")?;
            let reason = it.next().ok_or("--mask 需要 reason（不允许无理由掩码）")?;
            if reason.is_empty() {
                return Err("--mask reason 不能为空".into());
            }
            whitelist.push(Mask {
                offset,
                len,
                reason: reason.to_string(),
            });
        }
    }
    let opts = RecordOptions {
        listen: listen.clone(),
        target: target.clone(),
        out: out.clone(),
        name,
        sanitize,
        whitelist,
        idle_stop: Duration::from_millis(num(args, "--idle-ms", 5000u64)),
        max_duration: Duration::from_secs(num(args, "--max-secs", 300u64)),
    };
    eprintln!("recording on {listen} -> {target} ...（连接关闭/静默/超时后自动落盘）");
    let s = record(&opts).map_err(|e| e.to_string())?;
    println!(
        "saved {} frames (c2s {} bytes, s2c {} bytes) -> {}",
        s.frames.len(),
        s.stream(Dir::C2S).len(),
        s.stream(Dir::S2C).len(),
        out.display()
    );
    Ok(())
}

pub fn run_replay(args: &[String]) -> Result<(), String> {
    let session_path =
        PathBuf::from(flag(args, "--session").ok_or("replay 需要 --session <file>")?);
    let target = flag(args, "--target").ok_or("replay 需要 --target <addr>")?;
    let session = Session::load(&session_path).map_err(|e| e.to_string())?;
    if args.iter().any(|a| a == "--preflight") {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("xtask manifest dir must have a parent")
            .to_path_buf();
        crate::preflight::run(&session.meta.preflight, &target, &root)
            .map_err(|e| format!("preflight 失败: {e}"))?;
    }
    let opts = ReplayOptions {
        target,
        speed: num(args, "--speed", 1.0f64),
        quiet: Duration::from_millis(num(args, "--quiet-ms", 1000u64)),
        timeout: Duration::from_secs(num(args, "--timeout-secs", 60u64)),
    };
    let r = replay(&session, &opts).map_err(|e| e.to_string())?;
    println!(
        "replay diff: ok={} expected_len={} actual_len={} first_mismatch={:?} masked_bytes={}",
        r.ok, r.expected_len, r.actual_len, r.first_mismatch, r.masked_bytes
    );
    if r.ok {
        Ok(())
    } else {
        Err(
            "回放 diff 非零（详见上方 first_mismatch；容忍字段须在会话元数据 whitelist 声明）"
                .into(),
        )
    }
}
