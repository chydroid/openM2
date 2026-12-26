//! openm2-login 入口：P1 阶段提供配置加载/迁移自检 CLI；
//! 网络服务化（proto 帧接线）由 gate P1-T06 / center P1-T08 完成。

use openm2_db::AccountStore;
use openm2_login::LoginConfig;

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| -> Option<String> {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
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
