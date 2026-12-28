//! openm2-login 入口：配置加载/迁移自检 CLI + IDS 链路服务（F2.14）。
//!
//! 用法：
//!   openm2-login [--ini <Logsrv.ini>] [--db <URL>]   自检（账号数/开关摘要）
//!   openm2-login serve [--ini <Logsrv.ini>] [--db <URL>] [--addr 127.0.0.1] [--port 5500] [--ids-port 5600] [--open-notice]
//!   openm2-login <port>   center 拓扑位置端口风格：登录服务监听 <port>（IDS 仍用 --ids-port，默认 5600）
//!
//! IDS 链路（LoginSrv :5600 ↔ M2）协议见 crates/login/src/ids.rs 与
//! docs/protocol/login.md §8；网关链路（proto 帧）由 gate P1-T06 接线。

use std::sync::Arc;

use openm2_db::AccountStore;
use openm2_login::{
    IdsServer, IdsService, LoginConfig, LoginServer, LoginServerConfig, LoginService,
};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| -> Option<String> {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    // serve 子命令 / center 拓扑位置端口风格（topology args=[port]）
    let sub = args.get(1).map(String::as_str).unwrap_or("");
    let positional_port = sub.parse::<u16>().ok();
    if sub == "serve" || positional_port.is_some() {
        if let Err(e) = serve_main(&args, &arg, positional_port).await {
            eprintln!("openm2-login: {e}");
            std::process::exit(1);
        }
        return;
    }
    let cfg = match arg("--ini") {
        Some(path) => match std::fs::read_to_string(&path) {
            Ok(text) => LoginConfig::from_ini_str(&text),
            Err(e) => {
                eprintln!("openm2-login: read ini failed: {e}");
                std::process::exit(1);
            }
        },
        None => LoginConfig::default(),
    };
    let db = arg("--db").unwrap_or_else(|| "sqlite://account.db".to_string());
    match AccountStore::open(&db).await {
        Ok(store) => match store.count().await {
            Ok(n) => println!(
                "openm2-login: server={} making_id={} l2={} accounts={n} db={db}",
                cfg.server_name, cfg.enable_making_id, cfg.enabled_l2_password
            ),
            Err(e) => {
                eprintln!("openm2-login: query failed: {e}");
                std::process::exit(1);
            }
        },
        Err(e) => {
            eprintln!("openm2-login: open db failed: {e}");
            std::process::exit(1);
        }
    }
}

/// 同时启动登录业务服务（5500）与 IDS 链路服务（默认 5600），共享同一 `IdsService`
/// 认证标记集合（登录成功 `certify` 后 M2 `check` 立即可见）。
/// 位置端口 / `--port` 为登录业务端口（`--port 0` 或纯 IDS 模式可用 `--ids-only`），
/// `--ids-port 0` 关闭 IDS 监听。
async fn serve_main(
    args: &[String],
    arg: &dyn Fn(&str) -> Option<String>,
    positional_port: Option<u16>,
) -> Result<(), String> {
    let _ = args;
    let cfg = match arg("--ini") {
        Some(path) => {
            let text = std::fs::read_to_string(&path).map_err(|e| format!("read ini: {e}"))?;
            LoginConfig::from_ini_str(&text)
        }
        None => LoginConfig::default(),
    };
    let db = arg("--db").unwrap_or_else(|| "sqlite://account.db".to_string());
    let addr = arg("--addr").unwrap_or_else(|| "127.0.0.1".to_string());
    let login_port: u16 = match positional_port {
        Some(p) => p,
        None => arg("--port")
            .map(|v| v.parse().map_err(|_| "invalid --port".to_string()))
            .transpose()?
            .unwrap_or(5500),
    };
    let ids_port: u16 = arg("--ids-port")
        .map(|v| v.parse().map_err(|_| "invalid --ids-port".to_string()))
        .transpose()?
        .unwrap_or(cfg.server_port);
    let store = AccountStore::open(&db).await.map_err(|e| e.to_string())?;
    let ids = IdsService::new(store.clone());

    if args.iter().any(|a| a == "--ids-only") {
        let server = IdsServer::bind(&format!("{addr}:{ids_port}"), ids)
            .await
            .map_err(|e| e.to_string())?;
        println!(
            "openm2-login serve: ids={} db={db}",
            server.local_addr().map_err(|e| e.to_string())?
        );
        return server.serve().await.map_err(|e| e.to_string());
    }

    if ids_port != 0 {
        let ids_server = IdsServer::bind(&format!("{addr}:{ids_port}"), ids.clone())
            .await
            .map_err(|e| e.to_string())?;
        println!(
            "openm2-login IDS listening on {}",
            ids_server.local_addr().map_err(|e| e.to_string())?
        );
        tokio::spawn(async move {
            let _ = ids_server.serve().await;
        });
    }

    let login_server = LoginServer::new(
        LoginServerConfig {
            listen: format!("{addr}:{login_port}"),
            // 0002 录制形态在 `%O` 后下发 2008(w_b=257) 建链通知；默认关闭以与 0003 一致。
            send_open_notice: args.iter().any(|a| a == "--open-notice"),
            ..Default::default()
        },
        Arc::new(LoginService::new(store, cfg)),
        Some(ids),
    );
    let handle = login_server.bind().await.map_err(|e| e.to_string())?;
    println!("openm2-login listening on {} db={db}", handle.local_addr);
    tokio::signal::ctrl_c().await.map_err(|e| e.to_string())
}
