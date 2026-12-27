//! openm2-update-gate：线路分配入口（默认 :7008，规格 docs/protocol/update.md §2）。
//! 用法：openm2-update-gate [serverinfo.txt] [listen_addr] [hd_window_ms]
//! 协议：客户端连上即分配，回单行 `ip:port\n` 后关闭；断开即掉线重分配。

use std::io::Write;
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use openm2_update::{Allocator, DefaultRegion, parse_serverinfo};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let info_path = args.get(1).map(String::as_str).unwrap_or("serverinfo.txt");
    let listen = args.get(2).map(String::as_str).unwrap_or("0.0.0.0:7008");
    let hd_window_ms: u64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(300_000);
    let text = std::fs::read_to_string(info_path).unwrap_or_else(|e| {
        eprintln!("read {info_path}: {e}");
        std::process::exit(1);
    });
    let lines = parse_serverinfo(&text).unwrap_or_else(|e| {
        eprintln!("parse {info_path}: {e}");
        std::process::exit(1);
    });
    let alloc = Arc::new(Mutex::new(Allocator::new(
        lines,
        DefaultRegion,
        hd_window_ms,
    )));
    let start = std::time::Instant::now();
    let listener = TcpListener::bind(listen).unwrap_or_else(|e| {
        eprintln!("bind {listen}: {e}");
        std::process::exit(1);
    });
    println!("update-gate listening on {listen}");
    for conn in listener.incoming() {
        let Ok(mut sock) = conn else { continue };
        let peer = sock.peer_addr().map(|a| a.to_string()).unwrap_or_default();
        let ip = sock
            .peer_addr()
            .map(|a| a.ip().to_string())
            .unwrap_or_default();
        let now = start.elapsed().as_millis() as u64;
        let result = alloc
            .lock()
            .unwrap()
            .assign(&peer, &ip, now)
            .map(|l| l.endpoint());
        match result {
            Ok(ep) => {
                let _ = sock.write_all(format!("{ep}\n").as_bytes());
            }
            Err(e) => {
                let _ = sock.write_all(format!("ERR {e}\n").as_bytes());
            }
        }
        drop(sock);
        alloc.lock().unwrap().disconnect(&peer);
    }
}
