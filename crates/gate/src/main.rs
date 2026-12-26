//! openm2-gate 入口：--mode login（P1）；sel/run 待 P2/P3。
//!
//! 用法：openm2-gate --mode login [--listen 0.0.0.0:7000] [--db sqlite://account.db]
//!       [--ini Logsrv.ini] [--upstream 127.0.0.1:5500] [--max-per-ip N] [--cc-burst N]
//! 有 --upstream 走 forward 转发；否则 local 内嵌 LoginService。

use std::sync::Arc;

use openm2_db::AccountStore;
use openm2_gate::{ForwardGate, GateConfig, LoginGate};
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
    if mode != "login" {
        eprintln!("openm2-gate: mode '{mode}' not implemented yet (P2/P3)");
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
    let result = match arg("--upstream") {
        Some(up) => {
            let gate = Arc::new(ForwardGate::new(cfg, up.clone()));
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
            println!("openm2-gate[login]: {desc}");
            // 常驻服务：挂起直到进程被终止
            tokio::signal::ctrl_c().await.ok();
        }
        Err(e) => {
            eprintln!("openm2-gate: start failed: {e}");
            std::process::exit(1);
        }
    }
}
