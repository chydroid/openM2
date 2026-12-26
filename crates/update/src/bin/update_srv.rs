//! openm2-update-srv：资源文件服务（默认 :7009，规格 docs/protocol/update.md §3）。
//! 用法：openm2-update-srv <root_dir> [listen_addr] [cache_ttl_ms]
//! cache_ttl_ms=0 → Direct（无缓存版语义）；>0 → Memory TTL。
//! 协议：客户端发单行相对路径，服务端回 `OK <len>\n` + 原始字节，或 `ERR <msg>\n`。

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use openm2_update::{CacheMode, ResourceSrv};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let root = args.get(1).cloned().unwrap_or_else(|| {
        eprintln!("usage: openm2-update-srv <root_dir> [listen_addr] [cache_ttl_ms]");
        std::process::exit(1);
    });
    let listen = args.get(2).map(String::as_str).unwrap_or("0.0.0.0:7009");
    let ttl: u64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(60_000);
    let mode = if ttl == 0 {
        CacheMode::Direct
    } else {
        CacheMode::Memory { ttl_ms: ttl }
    };
    let srv = Arc::new(Mutex::new(ResourceSrv::new(root, mode)));
    let epoch = std::time::Instant::now();
    let listener = TcpListener::bind(listen).unwrap_or_else(|e| {
        eprintln!("bind {listen}: {e}");
        std::process::exit(1);
    });
    println!("update-srv listening on {listen} (mode={mode:?})");
    for conn in listener.incoming() {
        let Ok(sock) = conn else { continue };
        let srv = Arc::clone(&srv);
        let start = epoch;
        std::thread::spawn(move || {
            let mut writer = match sock.try_clone() {
                Ok(w) => w,
                Err(_) => return,
            };
            let mut reader = BufReader::new(sock);
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() {
                return;
            }
            let rel = line.trim();
            let now = start.elapsed().as_millis() as u64;
            let result = srv.lock().unwrap().get(rel, now);
            match result {
                Ok(data) => {
                    let _ = writer.write_all(format!("OK {}\n", data.len()).as_bytes());
                    let _ = writer.write_all(&data);
                }
                Err(e) => {
                    let _ = writer.write_all(format!("ERR {e}\n").as_bytes());
                }
            }
        });
    }
}
