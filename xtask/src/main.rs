//! xtask：项目自动化任务入口（详细规划 §2.1/§10.1）。
//! 子命令：features-check（FEATURES 矩阵校验）、portability-check（跨平台纪律扫描）、
//! record / replay（P0-T05/T07 黄金回放录制与回放）、bundle / release-pack（P7-T06 发布打包）、
//! fuzz-proto（P7-T01 proto 确定性模糊测试）、fuzz-script / fuzz-net / fuzz-db / fuzz-m2 /
//! fuzz-svc / fuzz-log（BK-01 解析入口模糊测试）、bench（P7-T03 性能基准报告）。

mod bench;
mod bundle;
mod features;
mod fuzz_db;
mod fuzz_log;
mod fuzz_m2;
mod fuzz_net;
mod fuzz_proto;
mod fuzz_script;
mod fuzz_svc;
mod portability;
mod preflight;
mod recordreplay;
mod release_gate;
mod release_pack;
mod replay;
mod script_coverage;
mod script_matrix;
mod sqlite_check;

use std::path::PathBuf;
use std::process::ExitCode;

fn usage() {
    eprintln!("用法: cargo run -p xtask -- <子命令>");
    eprintln!("子命令:");
    eprintln!("  features-check      校验 FEATURES.md 格式与「已验收必须有测试」规则");
    eprintln!("  portability-check   扫描 crates/ 与 xtask/ 的跨平台纪律违规（§2.5）");
    eprintln!("  sqlite-check        校验 SQLite-only 纪律与脱敏夹具完整性（BK-05）");
    eprintln!("  script-matrix-check 校验 docs/script/commands.md 命令矩阵（F9.1）");
    eprintln!("  script-coverage     命令长尾覆盖率报告 ≥95%（F9.6）");
    eprintln!(
        "  record              录制代理抓帧（--listen --target --out --name [--sanitize f=r]）"
    );
    eprintln!(
        "  replay              黄金回放 + 流级 diff（--session --target [--speed] [--quiet-ms]）"
    );
    eprintln!("  bundle              客户端三平台打包（C-T14；[--out <dir>] [--skip-build]）");
    eprintln!(
        "  release-pack        服务端示例开区包（P7-T06；[--out <dir>] [--bins <dir>] [--skip-build] [--sign-key <key>]）"
    );
    eprintln!("  release-verify      校验开区包完整性（BK-07；<dir> [--sign-key <key>]）");
    eprintln!(
        "  release-gate        发布门禁：指定提交 GitHub Actions CI 全绿校验（[--ref <sha/分支>] [--repo <owner/repo>] [--workflow CI] [--wait] [--interval <s>] [--timeout <s>] [--from-json <file>]）"
    );
    eprintln!(
        "  fuzz-proto          proto 确定性模糊测试（P7-T01；[--cases N] [--seed S] [--check-roundtrip]）"
    );
    eprintln!("  fuzz-script         脚本解析确定性模糊测试（BK-01；[--cases N] [--seed S]）");
    eprintln!("  fuzz-net            限流入口确定性模糊测试（BK-01；[--cases N] [--seed S]）");
    eprintln!("  fuzz-db             词表/密码解析确定性模糊测试（BK-01；[--cases N] [--seed S]）");
    eprintln!(
        "  fuzz-m2             地图/元宝流水解析确定性模糊测试（BK-01；[--cases N] [--seed S]）"
    );
    eprintln!("  fuzz-svc            周边服务解析确定性模糊测试（BK-01；[--cases N] [--seed S]）");
    eprintln!("  fuzz-log            日志解析确定性模糊测试（BK-01；[--cases N] [--seed S]）");
    eprintln!("  bench               性能基准基线（P7-T03；--json <path>）");
}

/// 定位 workspace 根：xtask 的 CARGO_MANIFEST_DIR 的上一级。
fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask manifest dir must have a parent")
        .to_path_buf()
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = workspace_root();
    let result = match args.first().map(String::as_str) {
        Some("features-check") => features::run(&root.join("FEATURES.md")),
        Some("portability-check") => portability::run(&root),
        Some("sqlite-check") => sqlite_check::run(&root),
        Some("script-matrix-check") => script_matrix::run(&root.join("docs/script/commands.md")),
        Some("script-coverage") => script_coverage::run(&root),
        Some("record") => recordreplay::run_record(&args[1..]),
        Some("replay") => recordreplay::run_replay(&args[1..]),
        Some("bundle") => bundle::run(&root, &args[1..]),
        Some("release-pack") => release_pack::run(&root, &args[1..]),
        Some("release-verify") => release_pack::verify_cmd(&args[1..]),
        Some("release-gate") => release_gate::run(&root, &args[1..]),
        Some("fuzz-proto") => fuzz_proto::run_main(&args[1..]),
        Some("fuzz-script") => fuzz_script::run_main(&args[1..]),
        Some("fuzz-net") => fuzz_net::run_main(&args[1..]),
        Some("fuzz-db") => fuzz_db::run_main(&args[1..]),
        Some("fuzz-m2") => fuzz_m2::run_main(&args[1..]),
        Some("fuzz-svc") => fuzz_svc::run_main(&args[1..]),
        Some("fuzz-log") => fuzz_log::run_main(&args[1..]),
        Some("bench") => bench::run_main(&args[1..]),
        _ => {
            usage();
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("错误: {e}");
            ExitCode::FAILURE
        }
    }
}
