//! openm2-m2 入口（P2-T04 骨架：加载地图目录 + 消息泵自检）。
//!
//! 用法：openm2-m2 [--maps <dir>] [--ids <addr>] [--server <名>]
//! 网关接线（gate --mode run → m2）在 P2-T03/T05 完成；当前启动即自检退出码 0。
//! --ids：IDS 链路（F2.14，IDSocketConnect 语义）——主动连 LoginSrv :5600，
//! 上报在线人数（SendOnlineHumCountMsg）后退出；连不上仅告警不阻断自检。

use openm2_login::IdsClient;
use openm2_m2::{Engine, EngineMsg, Map, MapSet};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let dir = args
        .iter()
        .position(|a| a == "--maps")
        .and_then(|i| args.get(i + 1))
        .cloned();
    let mut maps = MapSet::default();
    if let Some(dir) = dir {
        let rd = match std::fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(e) => {
                eprintln!("read maps dir {dir} failed: {e}");
                std::process::exit(1);
            }
        };
        for ent in rd.flatten() {
            let path = ent.path();
            if path.extension().and_then(|e| e.to_str()) != Some("map") {
                continue;
            }
            let name = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let text = match std::fs::read_to_string(&path) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("read {} failed: {e}", path.display());
                    continue;
                }
            };
            match Map::parse(&name, &text) {
                Ok(m) => {
                    println!("loaded map {} ({}x{})", m.name, m.width, m.height);
                    maps.insert(m);
                }
                Err(e) => eprintln!("parse {} failed: {e}", path.display()),
            }
        }
    }
    if maps.is_empty() {
        // 无地图目录：内置自检地图（8x8 全可走），验证消息泵可用。
        maps.insert(Map::parse("0", "OPENM2MAP 8 8\n........\n........\n........\n........\n........\n........\n........\n........\n").expect("builtin map"));
        println!("no maps dir; using builtin self-test map 0");
    }
    let mut engine = Engine::new(maps.clone());
    let id = engine.alloc_entity();
    let ev = engine.handle(EngineMsg::Enter {
        id,
        map: "0".into(),
        at: openm2_core::MapPoint::new(0, 0),
    });
    println!("self-test enter events: {}", ev.len());
    let ev = engine.handle(EngineMsg::Leave { id });
    println!("self-test leave events: {}", ev.len());
    // IDS 链路（可选）：上报本区在线数（自检后引擎已空 → 0）
    if let Some(addr) = args
        .iter()
        .position(|a| a == "--ids")
        .and_then(|i| args.get(i + 1))
    {
        let server = args
            .iter()
            .position(|a| a == "--server")
            .and_then(|i| args.get(i + 1))
            .cloned()
            .unwrap_or_else(|| "z0".to_string());
        match IdsClient::connect(addr).await {
            Ok(mut client) => match client.send_online_count(&server, 0).await {
                Ok(r) if r["ok"] == true => {
                    println!("ids: online_count server={server} count=0 ok")
                }
                Ok(r) => eprintln!("ids: online_count rejected: {r}"),
                Err(e) => eprintln!("ids: online_count failed: {e}"),
            },
            Err(e) => eprintln!("ids: connect {addr} failed: {e}"),
        }
    }
    if let Some(bind) = args
        .iter()
        .position(|a| a == "--lfm2-backend")
        .and_then(|i| args.get(i + 1))
    {
        let pw = args
            .iter()
            .position(|a| a == "--gate-password")
            .and_then(|i| args.get(i + 1))
            .cloned();
        let mut cfg = openm2_m2::backend_lfm2::Lfm2BackendConfig::new(pw);
        if let Some(v) = args
            .iter()
            .position(|a| a == "--min-gate-version")
            .and_then(|i| args.get(i + 1))
            .and_then(|v| v.parse().ok())
        {
            cfg = cfg.with_min_gate_version(v);
        }
        // 常驻引擎 actor：事件输出交由下方任务消费，Kicked 事件联动下发 w_a=2 踢线，
        // 同时避免 out_tx 满/订阅者断开导致 actor 提前退出。
        let (eng_handle, mut eng_rx, _eng_task) =
            openm2_m2::spawn(Engine::new(maps.clone()), 256, 256);
        let bridge = std::sync::Arc::new(openm2_m2::cm::CmSessionBridge::new(eng_handle));
        // IDS 在线人数上报：--lfm2-backend --ids <addr> [--server <名>] 启用常驻周期上报与重连。
        let ids_addr = args
            .iter()
            .position(|a| a == "--ids")
            .and_then(|i| args.get(i + 1))
            .cloned();
        let ids_server = args
            .iter()
            .position(|a| a == "--server")
            .and_then(|i| args.get(i + 1))
            .cloned()
            .unwrap_or_else(|| "z0".to_string());
        let online = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        if let Some(addr) = ids_addr {
            // 丢弃 JoinHandle 仅分离任务，tokio 后台任务会持续运行至进程退出（Ctrl-C）。
            drop(openm2_m2::ids_link::spawn_online_reporter(
                addr,
                ids_server,
                online.clone(),
                std::time::Duration::from_secs(10),
                std::time::Duration::from_secs(5),
            ));
        }
        let online_ev = online.clone();
        let msg_bridge = bridge.clone();
        let disc_bridge = bridge.clone();
        let open_bridge = bridge.clone();
        let open_maps = maps.clone();
        let (addr, hub) = openm2_m2::backend_lfm2::serve_with_all(
            cfg,
            bind,
            move |_hub, m| {
                if !msg_bridge.on_message(&m) {
                    eprintln!(
                        "lfm2-backend: slot={} handle={} ident={} payload_len={}",
                        m.session_slot,
                        m.session_handle,
                        m.header.ident,
                        m.payload.len()
                    );
                }
            },
            move |handles| {
                disc_bridge.on_disconnect(handles);
            },
            move |session_handle, _gate_slot| {
                // w_a=1 会话登记：自动绑定实体并按默认落点入图，让 CM_SAY 等业务立即闭环。
                if let Some((map, at)) = open_maps.default_spawn()
                    && let Some(id) = open_bridge.bind_session_open(session_handle, &map, at)
                {
                    println!(
                        "lfm2-backend: session {} bound entity {} at {} ({},{})",
                        session_handle, id.0, map, at.x, at.y
                    );
                }
            },
        )
        .await
        .expect("bind lfm2 backend");
        tokio::spawn(async move {
            let mut tracker = openm2_m2::ids_link::OnlineTracker::new();
            while let Some(ev) = eng_rx.recv().await {
                bridge.on_engine_event(&hub, &ev);
                let count = tracker.apply(&ev);
                online_ev.store(count, std::sync::atomic::Ordering::Relaxed);
            }
        });
        println!("lfm2-backend listening on {addr}");
        if let Some(sel_bind) = args
            .iter()
            .position(|a| a == "--sel-backend")
            .and_then(|i| args.get(i + 1))
        {
            let cfg = openm2_m2::SelBackendConfig {
                listen: sel_bind.clone(),
                ..Default::default()
            };
            println!("sel-backend listening on {sel_bind}");
            tokio::spawn(async move {
                if let Err(e) = openm2_m2::serve_sel_backend(cfg).await {
                    eprintln!("sel-backend exited: {e}");
                }
            });
        }
        let _ = tokio::signal::ctrl_c().await;
        return;
    }
    if args.iter().any(|a| a == "--sel-backend") {
        let bind = args
            .iter()
            .position(|a| a == "--sel-backend")
            .and_then(|i| args.get(i + 1))
            .cloned()
            .unwrap_or_else(|| "0.0.0.0:5100".to_string());
        let bind = if bind.bytes().all(|b| b.is_ascii_digit()) {
            format!("0.0.0.0:{bind}")
        } else {
            bind
        };
        let cfg = openm2_m2::SelBackendConfig {
            listen: bind.clone(),
            ..Default::default()
        };
        println!("sel-backend listening on {bind}");
        if let Err(e) = openm2_m2::serve_sel_backend(cfg).await {
            eprintln!("sel-backend exited: {e}");
        }
        return;
    }
    println!("openm2-m2 skeleton OK");
}
