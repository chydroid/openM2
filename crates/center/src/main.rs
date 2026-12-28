//! openm2-center 入口：加载 center.json 服务清单并监督拉活。
//!
//! 用法：openm2-center [--config center.json] [--topology topology.json] [--check]
//! center.json 格式：[{"name":"gate","program":"...","args":[...],"health_addr":"127.0.0.1:7000"}]
//! topology.json（可选，P3-T05）：{shared:{...},zones:[...]}；启动前自检+端口占用探测，
//! 违规/占用即报错退出（F1.5/F1.6）。无配置文件时打印用法并退出。
//! --check（BK-02）：只做配置解析+拓扑自检+端口探测，通过后退出 0，不拉活服务
//! （部署预检/CI 三 OS 运行时冒烟用）。

use openm2_center::{ServiceSpec, Topology, supervise_with_shutdown, tcp_healthy};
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
    // P3-T05：可选拓扑自检（F1.5 静态规则 + F1.6 端口占用），违规拒绝启动。
    if let Some(path) = args
        .iter()
        .position(|a| a == "--topology")
        .and_then(|i| args.get(i + 1))
    {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("openm2-center: read topology {path} failed: {e}");
                std::process::exit(2);
            }
        };
        let topo: Topology = match serde_json::from_str(&text) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("openm2-center: parse topology {path} failed: {e}");
                std::process::exit(2);
            }
        };
        let errs = topo.validate();
        if !errs.is_empty() {
            for e in &errs {
                eprintln!("openm2-center: topology error: {e}");
            }
            std::process::exit(2);
        }
        let busy = topo.occupied_ports().await;
        if !busy.is_empty() {
            eprintln!("openm2-center: ports already in use: {busy:?}");
            std::process::exit(2);
        }
        println!("openm2-center: topology OK ({} zones)", topo.zones.len());
    }
    // BK-02：--check 预检模式——配置与拓扑校验通过即退出，不拉活服务。
    if args.iter().any(|a| a == "--check") {
        println!("openm2-center: check OK ({} services)", specs.len());
        return;
    }
    let mut handles = Vec::new();
    let mut health_handles = Vec::new();
    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    for spec in specs {
        println!("openm2-center: supervising {}", spec.name);
        // 健康巡检 task（P1：日志输出；admin-api P1-T11 暴露状态）
        if !spec.health_addr.is_empty() {
            let name = spec.name.clone();
            let addr = spec.health_addr.clone();
            health_handles.push(tokio::spawn(async move {
                loop {
                    let ok = tcp_healthy(&addr).await;
                    if !ok {
                        eprintln!("center[{name}]: health probe FAIL {addr}");
                    }
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            }));
        }
        handles.push(supervise_with_shutdown(spec, shutdown_rx.clone()));
    }
    tokio::signal::ctrl_c().await.ok();
    println!("openm2-center: shutdown signal received, stopping services...");
    let _ = shutdown_tx.send(true);
    for h in handles {
        let _ = tokio::time::timeout(Duration::from_secs(8), h).await;
    }
    for h in health_handles {
        h.abort();
    }
}
