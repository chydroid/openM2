//! openm2-log 服务入口（P3-T04）：监听 JSON-lines 日志链路并落库。
//!
//! 用法：openm2-log [listen_addr] [db_path] [--lfm2-udp [udp_listen_addr]]
//! 默认 TCP 127.0.0.1:10000（原生 JSON-lines）+ ./openm2-log.db。
//! 传 `--lfm2-udp`（未给地址时默认 127.0.0.1:10000）可同时监听原版 LFM2 UDP 日志报文
//! （TCP 与 UDP 同端口号不冲突，见 docs/protocol/log.md §1.3）。

use openm2_log::{Lfm2UdpReceiver, LogStore, Receiver};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut positional = Vec::new();
    let mut lfm2_udp: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--lfm2-udp" {
            let next = args.next();
            lfm2_udp = Some(match next {
                Some(a) if !a.starts_with("--") => a,
                Some(other) => {
                    positional.push(other);
                    "127.0.0.1:10000".into()
                }
                None => "127.0.0.1:10000".into(),
            });
        } else {
            positional.push(arg);
        }
    }
    let mut pos = positional.into_iter();
    let listen_raw = pos.next().unwrap_or_else(|| "127.0.0.1:10000".into());
    // center 拓扑裸端口（如 "10000"）补全为监听地址
    let listen = if listen_raw.bytes().all(|b| b.is_ascii_digit()) {
        format!("0.0.0.0:{listen_raw}")
    } else {
        listen_raw
    };
    let db = pos.next().unwrap_or_else(|| "openm2-log.db".into());
    let store = LogStore::open(&format!("sqlite://{db}")).await?;
    if let Some(udp_addr) = lfm2_udp {
        let udp_rx = Lfm2UdpReceiver::bind(&udp_addr, store.clone()).await?;
        println!("openm2-log LFM2 UDP listening on {}", udp_rx.local_addr()?);
        tokio::spawn(udp_rx.serve());
    }
    let rx = Receiver::bind(&listen, store).await?;
    println!("openm2-log listening on {} (db: {db})", rx.local_addr()?);
    rx.serve().await?;
    Ok(())
}
