//! openm2-log 服务入口（P3-T04）：监听 JSON-lines 日志链路并落库。
//!
//! 用法：openm2-log [listen_addr] [db_path]
//! 默认 127.0.0.1:10000（log.md §1.1 LFM2 Port=10000 对齐）+ ./openm2-log.db。

use openm2_log::{LogStore, Receiver};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let listen = args.next().unwrap_or_else(|| "127.0.0.1:10000".into());
    let db = args.next().unwrap_or_else(|| "openm2-log.db".into());
    let store = LogStore::open(&format!("sqlite://{db}")).await?;
    let rx = Receiver::bind(&listen, store).await?;
    println!("openm2-log listening on {} (db: {db})", rx.local_addr()?);
    rx.serve().await?;
    Ok(())
}
