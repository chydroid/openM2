//! openm2-bot CLI：并发登录压测。
//!
//! 用法：openm2-bot --addr 127.0.0.1:7000 [--count 100] [--prefix loadbot]
//! 输出成功率；非 100% 退出码 1。

use std::net::SocketAddr;
use std::time::Instant;

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| -> Option<String> {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let addr: SocketAddr = match arg("--addr")
        .unwrap_or_else(|| "127.0.0.1:7000".into())
        .parse()
    {
        Ok(a) => a,
        Err(e) => {
            eprintln!("openm2-bot: bad --addr: {e}");
            std::process::exit(2);
        }
    };
    let count: u32 = arg("--count").and_then(|v| v.parse().ok()).unwrap_or(100);
    let prefix = arg("--prefix").unwrap_or_else(|| "loadbot".into());
    let t0 = Instant::now();
    let mut tasks = Vec::new();
    for i in 0..count {
        let account = format!("{prefix}{i:05}");
        tasks.push(tokio::spawn(async move {
            openm2_bot::register_and_login(addr, &account, "pw123abc").await
        }));
    }
    let mut ok = 0u32;
    let mut errs: Vec<String> = Vec::new();
    for t in tasks {
        match t.await {
            Ok(Ok(())) => ok += 1,
            Ok(Err(e)) => errs.push(e.to_string()),
            Err(e) => errs.push(format!("task: {e}")),
        }
    }
    let elapsed = t0.elapsed();
    println!(
        "openm2-bot: {ok}/{count} logins ok in {:.1}s",
        elapsed.as_secs_f64()
    );
    if !errs.is_empty() {
        for e in errs.iter().take(10) {
            eprintln!("  fail: {e}");
        }
        std::process::exit(1);
    }
}
