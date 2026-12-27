//! openm2-db 入口：迁移/自检 CLI + convert-db 子命令（P3-T07，F12.8；SQLite 单后端）。
//!
//! 用法：
//!   openm2-db --db <sqlite路径|URL>            迁移+自检
//!   openm2-db convert --from <sqlite路径> --to <sqlite路径>  复制（目标须为空），双端校验和一致
//!   openm2-db checksum --db <URL>              打印规范化校验和
//!   openm2-db import-accounts --old <旧库路径> --db <目标URL>  旧账号迁移（强制首登改密，ADR D4）
//!   openm2-db serve --db <URL> [--addr 127.0.0.1] [--m2-port 6000] [--login-port 16300]
//!        双链路 TCP 服务（F7.5：M2 角色链路 + LoginSrv 账号链路，共池）；
//!        --login-port 0 = 不开 Login 链路（多区部署：账号链路由共享实例提供）。
//!   openm2-db <port>   center 拓扑位置端口风格：等价 serve --m2-port <port> --login-port 0

use openm2_db::service::{DbLink, DbService, LinkServer};
use openm2_db::{AccountStore, convert};

fn arg_value(args: &[String], key: &str) -> Option<String> {
    args.iter()
        .position(|a| a == key)
        .and_then(|i| args.get(i + 1))
        .map(String::from)
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let sub = args.get(1).map(String::as_str).unwrap_or("");
    // center 拓扑位置端口风格（topology::service_specs args=[port]）：
    // 纯数字 → 仅开 M2 链路（Login 链路共享，避免多区 16300 冲突）。
    let positional_port = sub.parse::<u16>().ok();
    let result: Result<(), String> = match sub {
        "serve" => serve_main(&args, None).await,
        _ if positional_port.is_some() => serve_main(&args, positional_port).await,
        "convert" => {
            let (Some(from), Some(to)) = (arg_value(&args, "--from"), arg_value(&args, "--to"))
            else {
                eprintln!("usage: openm2-db convert --from <URL> --to <URL>");
                std::process::exit(2);
            };
            async {
                let src = convert::open_pool(&from).await.map_err(|e| e.to_string())?;
                let dst = convert::open_pool(&to).await.map_err(|e| e.to_string())?;
                let r = convert::convert(&src, &dst)
                    .await
                    .map_err(|e| e.to_string())?;
                println!(
                    "convert: accounts={} characters={} checksum={}",
                    r.accounts, r.characters, r.checksum
                );
                Ok(())
            }
            .await
        }
        "import-accounts" => {
            let (Some(old), Some(db)) = (arg_value(&args, "--old"), arg_value(&args, "--db"))
            else {
                eprintln!("usage: openm2-db import-accounts --old <旧库路径> --db <目标URL>");
                std::process::exit(2);
            };
            async {
                let store = AccountStore::open(&db).await.map_err(|e| e.to_string())?;
                let r = openm2_db::import_accounts::import_accounts(&old, &store)
                    .await
                    .map_err(|e| e.to_string())?;
                println!(
                    "import-accounts: total={} imported={} skipped(existing={} disabled={} invalid={})",
                    r.total, r.imported, r.skipped_existing, r.skipped_disabled, r.skipped_invalid
                );
                Ok(())
            }
            .await
        }
        "checksum" => {
            let db = arg_value(&args, "--db").unwrap_or_else(|| "account.db".into());
            async {
                let pool = convert::open_pool(&db).await.map_err(|e| e.to_string())?;
                let sum = convert::checksum(&pool).await.map_err(|e| e.to_string())?;
                println!("checksum: {sum}");
                Ok(())
            }
            .await
        }
        _ => {
            let db_path = arg_value(&args, "--db").unwrap_or_else(|| "sqlite://account.db".into());
            async {
                let store = AccountStore::open(&db_path)
                    .await
                    .map_err(|e| e.to_string())?;
                let n = store.count().await.map_err(|e| e.to_string())?;
                println!("openm2-db: migrations applied, accounts={n}, db={db_path}");
                Ok(())
            }
            .await
        }
    };
    if let Err(e) = result {
        eprintln!("openm2-db: {e}");
        std::process::exit(1);
    }
}

/// F7.5 双链路服务：positional_port 为 center 位置端口（仅 M2 链路）；
/// --login-port 0 关闭 Login 链路（多区共享账号链路时）。
async fn serve_main(args: &[String], positional_port: Option<u16>) -> Result<(), String> {
    let db = arg_value(args, "--db").unwrap_or_else(|| "sqlite://account.db".into());
    let addr = arg_value(args, "--addr").unwrap_or_else(|| "127.0.0.1".into());
    let m2_port: u16 = match positional_port {
        Some(p) => p,
        None => arg_value(args, "--m2-port")
            .unwrap_or_else(|| "6000".into())
            .parse()
            .map_err(|_| "invalid --m2-port".to_string())?,
    };
    let login_default = if positional_port.is_some() {
        "0"
    } else {
        "16300"
    };
    let login_port: u16 = arg_value(args, "--login-port")
        .unwrap_or_else(|| login_default.into())
        .parse()
        .map_err(|_| "invalid --login-port".to_string())?;
    let store = AccountStore::open(&db).await.map_err(|e| e.to_string())?;
    let svc = DbService::new(store);
    let m2 = LinkServer::bind(&format!("{addr}:{m2_port}"), DbLink::M2, svc.clone())
        .await
        .map_err(|e| e.to_string())?;
    let m2_addr = m2.local_addr().map_err(|e| e.to_string())?;
    let m2t = tokio::spawn(m2.serve());
    let login_t = if login_port != 0 {
        let login = LinkServer::bind(&format!("{addr}:{login_port}"), DbLink::Login, svc)
            .await
            .map_err(|e| e.to_string())?;
        println!(
            "openm2-db serve: m2={m2_addr} login={} db={db}",
            login.local_addr().map_err(|e| e.to_string())?
        );
        Some(tokio::spawn(login.serve()))
    } else {
        println!("openm2-db serve: m2={m2_addr} login=off db={db}");
        None
    };
    // 任一链路退出即报错（center supervisor 拉活）
    match login_t {
        Some(lt) => tokio::select! {
            r = m2t => r.map_err(|e| e.to_string())?.map_err(|e| e.to_string()),
            r = lt => r.map_err(|e| e.to_string())?.map_err(|e| e.to_string()),
        },
        None => m2t
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string()),
    }
}
