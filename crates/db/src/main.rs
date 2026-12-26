//! openm2-db 入口：P1 阶段提供迁移/自检 CLI；服务化（网络接口）P1-T08 接 center。

use openm2_db::AccountStore;

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let db_path = args
        .iter()
        .position(|a| a == "--db")
        .and_then(|i| args.get(i + 1))
        .map(String::from)
        .unwrap_or_else(|| "sqlite://account.db".to_string());
    match AccountStore::open(&db_path).await {
        Ok(store) => match store.count().await {
            Ok(n) => println!("openm2-db: migrations applied, accounts={n}, db={db_path}"),
            Err(e) => {
                eprintln!("openm2-db: query failed: {e}");
                std::process::exit(1);
            }
        },
        Err(e) => {
            eprintln!("openm2-db: open failed: {e}");
            std::process::exit(1);
        }
    }
}
