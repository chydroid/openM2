//! openm2-admin-api 入口。
//!
//! 用法：openm2-admin-api --db <account.sqlite> [--listen 127.0.0.1:8080] [--token <bearer>]
//!        [--log-db <log.sqlite>]（P3-T06：/api/logs 数据源；缺省 503）
//!        [--legacy-listen 127.0.0.1:3000]（P3-T08：远程账号管理兼容层，remote-admin.md）
//! 默认仅绑定回环地址；对外暴露必须配 --token。

use openm2_admin_api::{ApiState, BlocklistFiles, router};
use openm2_db::AccountStore;

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut db: Option<String> = None;
    let mut listen = "127.0.0.1:8080".to_string();
    let mut token: Option<String> = None;
    let mut log_db: Option<String> = None;
    let mut legacy_listen: Option<String> = None;
    let mut plugins_dir: Option<String> = None;
    let mut blocklist_file: Option<String> = None;
    let mut blockarea_file: Option<String> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--db" => {
                i += 1;
                db = args.get(i).cloned();
            }
            "--listen" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    listen = v.clone();
                }
            }
            "--token" => {
                i += 1;
                token = args.get(i).cloned();
            }
            "--log-db" => {
                i += 1;
                log_db = args.get(i).cloned();
            }
            "--legacy-listen" => {
                i += 1;
                legacy_listen = args.get(i).cloned();
            }
            "--plugins-dir" => {
                i += 1;
                plugins_dir = args.get(i).cloned();
            }
            "--blocklist" => {
                i += 1;
                blocklist_file = args.get(i).cloned();
            }
            "--blockarea" => {
                i += 1;
                blockarea_file = args.get(i).cloned();
            }
            other => {
                eprintln!("unknown arg: {other}");
                std::process::exit(2);
            }
        }
        i += 1;
    }
    let Some(db) = db else {
        eprintln!(
            "usage: openm2-admin-api --db <account.sqlite> [--listen 127.0.0.1:8080] [--token <bearer>]"
        );
        std::process::exit(2);
    };
    let store = match AccountStore::open(&db).await {
        Ok(s) => s,
        Err(e) => {
            eprintln!("open db {db} failed: {e}");
            std::process::exit(1);
        }
    };
    if token.is_none() && !is_loopback_listen(&listen) {
        eprintln!("refusing non-loopback listen without --token");
        std::process::exit(2);
    }
    let logs = match log_db {
        Some(path) => match openm2_log::LogStore::open(&format!("sqlite://{path}")).await {
            Ok(s) => Some(s),
            Err(e) => {
                eprintln!("open log db {path} failed: {e}");
                std::process::exit(1);
            }
        },
        None => None,
    };
    let app = router(ApiState {
        store: store.clone(),
        token: token.clone(),
        logs,
        services: Vec::new(), // center 巡检接入后刷新（P3 后续）
        plugins_dir: plugins_dir.map(std::path::PathBuf::from),
        blocklist_files: match (blocklist_file, blockarea_file) {
            (Some(exact), Some(area)) => Some(BlocklistFiles {
                exact: exact.into(),
                area: area.into(),
            }),
            (Some(exact), None) => {
                let area = std::path::Path::new(&exact)
                    .parent()
                    .unwrap_or_else(|| std::path::Path::new("."))
                    .join("BlockIPAreaList.txt");
                Some(BlocklistFiles {
                    exact: exact.into(),
                    area,
                })
            }
            _ => None,
        },
    });
    // P3-T08：兼容层独立监听（同库同 token；非回环同样要求 token）。
    if let Some(addr) = legacy_listen {
        if token.is_none() && !is_loopback_listen(&addr) {
            eprintln!("refusing non-loopback legacy listen without --token");
            std::process::exit(2);
        }
        match tokio::net::TcpListener::bind(&addr).await {
            Ok(l) => {
                println!("openm2-admin-api legacy control on {addr}");
                let s = store.clone();
                let t = token.clone();
                tokio::spawn(openm2_admin_api::legacy::serve_legacy(l, s, t));
            }
            Err(e) => {
                eprintln!("bind legacy {addr} failed: {e}");
                std::process::exit(1);
            }
        }
    }
    let lis = match tokio::net::TcpListener::bind(&listen).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("bind {listen} failed: {e}");
            std::process::exit(1);
        }
    };
    println!("openm2-admin-api listening on {listen}");
    if let Err(e) = axum::serve(lis, app).await {
        eprintln!("serve error: {e}");
        std::process::exit(1);
    }
}

/// 仅允许精确回环监听（P7-T04：避免 `starts_with` 被 `127.0.0.1.evil.com` 绕过）。
fn is_loopback_listen(addr: &str) -> bool {
    let host = addr.rsplit_once(':').map(|(h, _)| h).unwrap_or(addr);
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host == "localhost"
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::is_loopback_listen;

    #[test]
    fn loopback_listen_guard_rejects_spoofed_hosts() {
        for ok in [
            "127.0.0.1:8080",
            "localhost:8080",
            "[::1]:8080",
            "[127.0.0.1]:3000",
        ] {
            assert!(is_loopback_listen(ok), "should allow {ok}");
        }
        for bad in [
            "127.0.0.1.evil.com:8080",
            "localhost.evil.com:8080",
            "0.0.0.0:8080",
            "192.168.1.10:8080",
            "[::]:8080",
        ] {
            assert!(!is_loopback_listen(bad), "should reject {bad}");
        }
    }
}
