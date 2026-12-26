//! openm2-db 入口：迁移/自检 CLI + convert-db 子命令（P3-T07，F12.8）。
//!
//! 用法：
//!   openm2-db --db <sqlite路径|URL>            迁移+自检
//!   openm2-db convert --from <URL> --to <URL>  互转（目标须为空），双端校验和一致
//!   openm2-db checksum --db <URL>              打印规范化校验和
//!   openm2-db import-accounts --old <旧库路径> --db <目标URL>  旧账号迁移（强制首登改密，ADR D4）

use openm2_db::{convert, AccountStore};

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
    let result: Result<(), String> = match sub {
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
