//! openm2-gate 入口：--mode login（P1）/ sel / run（P2-T03）。
//!
//! 用法：openm2-gate --mode login [--listen 0.0.0.0:7000] [--db sqlite://account.db]
//!       [--ini Logsrv.ini] [--upstream 127.0.0.1:5500] [--max-per-ip N] [--cc-burst N]
//!       openm2-gate --mode sel|run --upstream <addr:port> [--listen ...]
//!       [--max-packet-size N] [--null-session-ms N] [--blocklist f] [--blockarea f]
//! login：有 --upstream 走 forward 转发；否则 local 内嵌 LoginService。
//! sel/run：必须 --upstream（SelChr/DBServer 或 M2），反外挂基线见 selgate.md §4。

use std::sync::Arc;

use openm2_db::AccountStore;
use openm2_gate::{ForwardGate, GateConfig, IpBlocklist, LoginGate};
use openm2_login::{LoginConfig, LoginService};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| -> Option<String> {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let mode = arg("--mode").unwrap_or_else(|| "login".to_string());
    if !matches!(mode.as_str(), "login" | "sel" | "run") {
        eprintln!("openm2-gate: unknown mode '{mode}' (login|sel|run)");
        std::process::exit(2);
    }
    let mut cfg = GateConfig::default();
    if let Some(v) = arg("--listen") {
        cfg.listen = v;
    }
    if let Some(v) = arg("--max-per-ip").and_then(|v| v.parse().ok()) {
        cfg.max_per_ip = v;
    }
    if let Some(v) = arg("--cc-burst").and_then(|v| v.parse().ok()) {
        cfg.cc_burst = v;
    }
    if let Some(v) = arg("--max-packet-size").and_then(|v| v.parse().ok()) {
        cfg.max_packet_size = v;
    }
    if let Some(v) = arg("--null-session-ms").and_then(|v| v.parse().ok()) {
        cfg.null_session_ms = v;
    }
    if mode != "login" && arg("--upstream").is_none() {
        eprintln!("openm2-gate: mode '{mode}' requires --upstream");
        std::process::exit(2);
    }
    let result = match arg("--upstream") {
        Some(up) => {
            let read_opt = |p: Option<String>| -> String {
                p.map(|f| std::fs::read_to_string(&f).unwrap_or_default())
                    .unwrap_or_default()
            };
            let bl =
                IpBlocklist::parse(&read_opt(arg("--blocklist")), &read_opt(arg("--blockarea")));
            let gate = Arc::new(ForwardGate::new(cfg, up.clone()).with_blocklist(bl));
            gate.start()
                .await
                .map(|addr| format!("forward upstream={up} listen={addr}"))
        }
        None => {
            let login_cfg = match arg("--ini") {
                Some(p) => match std::fs::read_to_string(&p) {
                    Ok(t) => LoginConfig::from_ini_str(&t),
                    Err(e) => {
                        eprintln!("openm2-gate: read ini failed: {e}");
                        std::process::exit(1);
                    }
                },
                None => LoginConfig::default(),
            };
            let db = arg("--db").unwrap_or_else(|| "sqlite://account.db".to_string());
            let store = match AccountStore::open(&db).await {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("openm2-gate: open db failed: {e}");
                    std::process::exit(1);
                }
            };
            let svc = Arc::new(LoginService::new(store, login_cfg));
            let gate = Arc::new(LoginGate::new(svc, cfg));
            gate.start()
                .await
                .map(|addr| format!("local db={db} listen={addr}"))
        }
    };
    match result {
        Ok(desc) => {
            println!("openm2-gate[{mode}]: {desc}");
            // 常驻服务：挂起直到进程被终止
            tokio::signal::ctrl_c().await.ok();
        }
        Err(e) => {
            eprintln!("openm2-gate: start failed: {e}");
            std::process::exit(1);
        }
    }
}
