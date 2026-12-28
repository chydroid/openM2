//! openm2-update-srv：资源文件服务（默认 :7009，规格 docs/protocol/update.md §3）。
//! 用法：openm2-update-srv <root_dir> [listen_addr] [cache_ttl_ms] [--lfm2] [--password <pwd>] [--check-client] [--advertise-port <port>]
//! cache_ttl_ms=0 → Direct（无缓存版语义）；>0 → Memory TTL。
//! 默认协议：客户端发单行相对路径，服务端回 `OK <len>\n` + 原始字节，或 `ERR <msg>\n`。
//! `--lfm2`：切换为 LFM2 `UpdateServer_x64` 二进制帧协议（`0xbbddee11`），口令默认取
//! `OPENM2_UPDATE_PASSWORD`（可用 `--password` 覆盖），`--check-client` 开启 5001/1001 校验码握手。

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openm2_update::lfm2::{Lfm2Config, Lfm2FileSource, Lfm2Session, SessionOutput};
use openm2_update::{CacheMode, ResourceSrv};

struct SharedSource {
    srv: Arc<Mutex<ResourceSrv>>,
    now_ms: u64,
}

impl Lfm2FileSource for SharedSource {
    fn read(&mut self, rel: &str) -> Result<Vec<u8>, String> {
        self.srv
            .lock()
            .unwrap()
            .get(rel, self.now_ms)
            .map_err(|e| e.to_string())
    }
}

fn run_lfm2_conn(sock: TcpStream, srv: Arc<Mutex<ResourceSrv>>, epoch: Instant, cfg: Lfm2Config) {
    let mut writer = match sock.try_clone() {
        Ok(w) => w,
        Err(_) => return,
    };
    if sock
        .set_read_timeout(Some(Duration::from_millis(20)))
        .is_err()
    {
        return;
    }
    let mut session = Lfm2Session::new(
        cfg,
        epoch.elapsed().as_nanos() as u64 ^ u64::from(std::process::id()),
    );
    let mut reader = sock;
    let mut buf = [0u8; 4096];
    let mut out = SessionOutput::default();
    loop {
        let mut closed = false;
        match reader.read(&mut buf) {
            Ok(0) => closed = true,
            Ok(n) => {
                let now_ms = epoch.elapsed().as_millis() as u64;
                let now_tick = (epoch.elapsed().as_millis() & 0xffff_ffff) as u32;
                session.feed_with_tick(&buf[..n], now_ms, now_tick, &mut out);
                if !out.bytes.is_empty() && writer.write_all(&out.bytes).is_err() {
                    return;
                }
                out.bytes.clear();
                let mut files = SharedSource {
                    srv: Arc::clone(&srv),
                    now_ms,
                };
                session.tick(now_ms, now_tick, &mut files, &mut out);
                if !out.bytes.is_empty() && writer.write_all(&out.bytes).is_err() {
                    return;
                }
                out.bytes.clear();
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                let now_ms = epoch.elapsed().as_millis() as u64;
                let now_tick = (epoch.elapsed().as_millis() & 0xffff_ffff) as u32;
                let mut files = SharedSource {
                    srv: Arc::clone(&srv),
                    now_ms,
                };
                session.tick(now_ms, now_tick, &mut files, &mut out);
                if !out.bytes.is_empty() && writer.write_all(&out.bytes).is_err() {
                    return;
                }
                out.bytes.clear();
            }
            Err(_) => return,
        }
        if closed || out.close_now {
            return;
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let root = args.get(1).cloned().unwrap_or_else(|| {
        eprintln!("usage: openm2-update-srv <root_dir> [listen_addr] [cache_ttl_ms] [--lfm2] [--password <pwd>] [--check-client] [--advertise-port <port>]");
        std::process::exit(1);
    });
    let mut positional = Vec::new();
    let mut lfm2_mode = false;
    let mut password = std::env::var("OPENM2_UPDATE_PASSWORD").unwrap_or_default();
    let mut check_client = false;
    let mut advertise_port: Option<u16> = None;
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--lfm2" => lfm2_mode = true,
            "--password" => {
                i += 1;
                password = args.get(i).cloned().unwrap_or_default();
            }
            "--check-client" => {
                lfm2_mode = true;
                check_client = true;
            }
            "--advertise-port" => {
                i += 1;
                advertise_port = args.get(i).and_then(|s| s.parse().ok());
            }
            p => positional.push(p.to_string()),
        }
        i += 1;
    }
    let listen = positional
        .first()
        .map(String::as_str)
        .unwrap_or("0.0.0.0:7009");
    let default_advertise = listen
        .rsplit_once(':')
        .and_then(|(_, p)| p.parse::<u16>().ok())
        .unwrap_or(7009);
    let ttl: u64 = positional
        .get(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(60_000);
    let mode = if ttl == 0 {
        CacheMode::Direct
    } else {
        CacheMode::Memory { ttl_ms: ttl }
    };
    let lfm2_cfg = Lfm2Config {
        password,
        check_client,
        advertise_port: advertise_port.unwrap_or(default_advertise),
        ..Default::default()
    };
    let srv = Arc::new(Mutex::new(ResourceSrv::new(root, mode)));
    let epoch = Instant::now();
    let listener = TcpListener::bind(listen).unwrap_or_else(|e| {
        eprintln!("bind {listen}: {e}");
        std::process::exit(1);
    });
    println!("update-srv listening on {listen} (mode={mode:?}, lfm2={lfm2_mode})");
    for conn in listener.incoming() {
        let Ok(sock) = conn else { continue };
        let srv = Arc::clone(&srv);
        let lfm2_cfg = lfm2_cfg.clone();
        std::thread::spawn(move || {
            if lfm2_mode {
                run_lfm2_conn(sock, srv, epoch, lfm2_cfg);
                return;
            }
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
            let now = epoch.elapsed().as_millis() as u64;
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
