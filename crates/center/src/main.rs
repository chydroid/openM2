//! openm2-center 入口：加载 center.json 服务清单并监督拉活。
//!
//! 用法：openm2-center [--config center.json]
//! center.json 格式：[{"name":"gate","program":"...","args":[...],"health_addr":"127.0.0.1:7000"}]
//! 无配置文件时打印用法并退出（P1 不内置默认拓扑，避免臆造路径）。

use openm2_center::{supervise, tcp_healthy, ServiceSpec};
use std::time::Duration;

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let config = args
        .iter()
        .position(|a| a == "--config")
        .and_then(|i| args.get(i + 1))
        .cloned()
        .unwrap_or_else(|| "center.json".to_string());
    let text = match std::fs::read_to_string(&config) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("openm2-center: read {config} failed: {e}");
            eprintln!("usage: openm2-center --config center.json");
            std::process::exit(2);
        }
    };
    let specs: Vec<ServiceSpec> = match serde_json::from_str(&text) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("openm2-center: parse {config} failed: {e}");
            std::process::exit(2);
        }
    };
    if specs.is_empty() {
        eprintln!("openm2-center: no services in {config}");
        std::process::exit(2);
    }
    let mut handles = Vec::new();
    for spec in specs {
        println!("openm2-center: supervising {}", spec.name);
        // 健康巡检 task（P1：日志输出；admin-api P1-T11 暴露状态）
        if !spec.health_addr.is_empty() {
            let name = spec.name.clone();
            let addr = spec.health_addr.clone();
            tokio::spawn(async move {
                loop {
                    let ok = tcp_healthy(&addr).await;
                    if !ok {
                        eprintln!("center[{name}]: health probe FAIL {addr}");
                    }
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            });
        }
        handles.push(supervise(spec));
    }
    tokio::signal::ctrl_c().await.ok();
    for h in handles {
        h.abort();
    }
}
