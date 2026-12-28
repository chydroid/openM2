//! openm2-gate 入口：--mode login（P1）/ sel / run（P2-T03）。
//!
//! 用法：openm2-gate --mode login [--listen 0.0.0.0:7000] [--db sqlite://account.db]
//!       [--ini Logsrv.ini] [--upstream 127.0.0.1:5500] [--max-per-ip N] [--cc-burst N]
//!       openm2-gate --mode sel|run [--ini Config.ini] [--upstream <addr:port>] [--listen ...]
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
    // F4.4/F5.10：sel/run 模式 --ini 为网关 Config.ini（login 模式 --ini 是 Logsrv.ini，见下）
    let ini_cfg = if mode != "login" {
        match arg("--ini") {
            Some(p) => match std::fs::read(&p) {
                Ok(bytes) => {
                    // LFM2 Config.ini 为 GBK；UTF-8 优先，非法序列回退 GBK（import-ini 同边界）
                    let text = match String::from_utf8(bytes.clone()) {
                        Ok(t) => t,
                        Err(_) => encoding_rs::GBK.decode(&bytes).0.into_owned(),
                    };
                    Some(openm2_gate::config::GateIniConfig::from_ini_str(&text))
                }
                Err(e) => {
                    eprintln!("openm2-gate: read ini failed: {e}");
                    std::process::exit(1);
                }
            },
            None => None,
        }
    } else {
        None
    };
    if let Some(ic) = &ini_cfg {
        cfg = ic.to_gate_config();
    }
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
    let upstream = arg("--upstream").or_else(|| ini_cfg.as_ref().and_then(|c| c.upstream()));
    if mode != "login" && upstream.is_none() {
        eprintln!(
            "openm2-gate: mode '{mode}' requires --upstream or --ini with [SelGate]/[RunGate]"
        );
        std::process::exit(2);
    }
    // --mode sel 的 LFM2 网关↔后端封包为 `%O/%A/%X`（`ForwardGate` 原生格式）；
    // `lfm2_bridge` 是 RunGate↔M2 的 `0xaa55aa55` 二进制桥，不能用于 sel。
    if mode != "sel" && args.iter().any(|a| a == "--lfm2") {
        let up = match upstream {
            Some(u) => u,
            None => {
                eprintln!("openm2-gate --lfm2 requires --upstream");
                std::process::exit(2);
            }
        };
        let mut bridge_cfg = openm2_gate::lfm2_bridge::Lfm2BridgeConfig::new(
            cfg.listen.clone(),
            up,
            arg("--gate-password"),
        );
        if let Some(v) = arg("--gate-version").and_then(|v| v.parse().ok()) {
            bridge_cfg.gate_version = v;
        }
        if let Some(v) = arg("--keepalive-ms").and_then(|v| v.parse().ok()) {
            bridge_cfg.keepalive_interval_ms = v;
        }
        match openm2_gate::lfm2_bridge::serve(
            bridge_cfg,
            std::sync::Arc::new(std::sync::Mutex::new(
                openm2_gate::lfm2_bridge::SlotTable::new(),
            )),
        )
        .await
        {
            Ok(addr) => {
                println!("openm2-gate[lfm2] listening on {addr}");
                tokio::signal::ctrl_c().await.ok();
            }
            Err(e) => {
                eprintln!("openm2-gate --lfm2 start failed: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    let result = match upstream {
        Some(up) => {
            // sel/run 模式未显式传 --blocklist/--blockarea 时，默认读取 --ini 同目录的
            // BlockIPList.txt / BlockIPAreaList.txt（对齐原版 `.\BlockIPList.txt` 约定）。
            let read_list = |flag: &str, fname: &str| -> String {
                if let Some(p) = arg(flag) {
                    return std::fs::read_to_string(p).unwrap_or_default();
                }
                if mode != "login"
                    && let Some(dir) = arg("--ini")
                        .as_deref()
                        .and_then(|p| std::path::Path::new(p).parent())
                {
                    return std::fs::read_to_string(dir.join(fname)).unwrap_or_default();
                }
                String::new()
            };
            let bl = IpBlocklist::parse(
                &read_list("--blocklist", "BlockIPList.txt"),
                &read_list("--blockarea", "BlockIPAreaList.txt"),
            );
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
