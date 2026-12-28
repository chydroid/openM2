//! openm2-update-gate：线路分配入口（默认 :7008，规格 docs/protocol/update.md §2）。
//! 用法：openm2-update-gate [serverinfo.txt] [listen_addr] [hd_window_ms]
//! 协议：客户端连上即分配，回单行 `ip:port\n` 后关闭；断开即掉线重分配。
//! `--lfm2`：切换为原版 `MirUpdateGate` 兼容协议（`docs/protocol/update.md` §7）：
//! - `!serverinfo.txt` 按 GBK 解析 `IP:探活端口 关键字\t类型`；
//! - 每条线路后台探活线程每 30s 发 12 字节 `0xad62c1c3`/`cmd=100` 探活帧并接收 `cmd=500`；
//! - 登录器裸 TCP 连上即分配，回 `host|advertised_port`（无换行）后立即主动关闭；无线路可分配时不发字节直接断开。
//! 附加参数：`--region <地区关键字>`（或环境变量 `OPENM2_GATE_REGION`，默认 `默认`）、`--probe-interval-ms <ms>`。
//! 也可传 `--config <微端网关Config.ini>`：按 GBK 解析 `[Setup]` 的 `GateAddr`/`GatePort` 作为监听地址，
//! 默认线路文件取该 `Config.ini` 同目录下的 `!serverinfo.txt`（位置参数显式指定 `serverinfo`/`listen` 时优先）。

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openm2_update::gate_lfm2::{
    GateEngine, PROBE_INTERVAL_MS, PROBE_LEN, ProbeReplyDecoder, build_probe_request,
    parse_serverinfo_gbk,
};
use openm2_update::{Allocator, DefaultRegion, parse_serverinfo};

fn run_probe_worker(
    index: usize,
    engine: Arc<Mutex<GateEngine>>,
    interval_ms: u64,
    epoch: Instant,
) {
    let (host, port) = {
        let g = engine.lock().unwrap();
        (
            g.lines[index].line.host.clone(),
            g.lines[index].line.probe_port,
        )
    };
    let addr = format!("{host}:{port}");
    let req = build_probe_request();
    loop {
        // 域名或 IP：用 ToSocketAddrs 解析首地址。
        let target = std::net::ToSocketAddrs::to_socket_addrs(addr.as_str())
            .ok()
            .and_then(|mut it| it.next());
        let Some(target) = target else {
            std::thread::sleep(Duration::from_secs(2));
            continue;
        };
        match TcpStream::connect_timeout(&target, Duration::from_secs(3)) {
            Ok(sock) => {
                engine.lock().unwrap().on_probe_connected(index);
                if probe_session(sock, &req, &engine, index, interval_ms, epoch).is_err() {
                    let now = epoch.elapsed().as_millis() as u64;
                    engine.lock().unwrap().on_probe_disconnected(index, now);
                }
            }
            Err(_) => {
                let now = epoch.elapsed().as_millis() as u64;
                engine.lock().unwrap().on_probe_disconnected(index, now);
            }
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

fn probe_session(
    mut sock: TcpStream,
    req: &[u8; PROBE_LEN],
    engine: &Arc<Mutex<GateEngine>>,
    index: usize,
    interval_ms: u64,
    _epoch: Instant,
) -> std::io::Result<()> {
    sock.set_read_timeout(Some(Duration::from_millis(200)))?;
    sock.set_write_timeout(Some(Duration::from_secs(2)))?;
    sock.write_all(req)?;
    let mut last_send = Instant::now();
    let mut dec = ProbeReplyDecoder::default();
    let mut buf = [0u8; 512];
    loop {
        if last_send.elapsed() >= Duration::from_millis(interval_ms) {
            sock.write_all(req)?;
            last_send = Instant::now();
        }
        match sock.read(&mut buf) {
            Ok(0) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "closed",
                ));
            }
            Ok(n) => {
                dec.push(&buf[..n]);
                while let Some(reply) = dec.next_reply() {
                    engine.lock().unwrap().on_probe_reply(index, reply);
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(e) => return Err(e),
        }
    }
}

fn read_config_listen(path: &str) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let (text, _, _) = encoding_rs::GBK.decode(&bytes);
    let mut in_setup = false;
    let mut addr = String::from("0.0.0.0");
    let mut port: u16 = 7008;
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            in_setup = line.eq_ignore_ascii_case("[Setup]");
            continue;
        }
        if !in_setup || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("GateAddr") && !val.is_empty() {
                addr = val.to_string();
            } else if key.eq_ignore_ascii_case("GatePort") {
                if let Ok(p) = val.parse::<u16>() {
                    port = p;
                }
            }
        }
    }
    Some(format!("{addr}:{port}"))
}

fn run_lfm2(args: &[String], positional: Vec<String>) {
    let mut region = std::env::var("OPENM2_GATE_REGION").unwrap_or_else(|_| "默认".to_string());
    let mut probe_interval_ms = PROBE_INTERVAL_MS;
    let mut config_path: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--region" => {
                if let Some(v) = args.get(i + 1) {
                    region = v.clone();
                }
                i += 1;
            }
            "--probe-interval-ms" => {
                if let Some(v) = args.get(i + 1).and_then(|s| s.parse().ok()) {
                    probe_interval_ms = v;
                }
                i += 1;
            }
            "--config" => {
                if let Some(v) = args.get(i + 1) {
                    config_path = Some(v.clone());
                }
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    let default_info = config_path
        .as_deref()
        .and_then(|p| {
            std::path::Path::new(p)
                .parent()
                .map(|d| d.join("!serverinfo.txt"))
        })
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "!serverinfo.txt".to_string());
    let info_path = positional.first().cloned().unwrap_or(default_info);
    let cfg_listen = config_path.as_deref().and_then(read_config_listen);
    let listen_owned = positional
        .get(1)
        .cloned()
        .or(cfg_listen)
        .unwrap_or_else(|| "0.0.0.0:7008".to_string());
    let listen = listen_owned.as_str();
    let raw = std::fs::read(&info_path).unwrap_or_else(|e| {
        eprintln!("read {info_path}: {e}");
        std::process::exit(1);
    });
    let lines = parse_serverinfo_gbk(&raw);
    if lines.is_empty() {
        eprintln!("no valid lines in {info_path}");
        std::process::exit(1);
    }
    let epoch = Instant::now();
    let engine = Arc::new(Mutex::new(GateEngine::new(
        lines,
        0,
        epoch.elapsed().as_nanos() as u64 ^ u64::from(std::process::id()),
    )));
    for idx in 0..engine.lock().unwrap().lines.len() {
        let e2 = Arc::clone(&engine);
        std::thread::spawn(move || run_probe_worker(idx, e2, probe_interval_ms, epoch));
    }
    let ticker = Arc::clone(&engine);
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(250));
            let now = epoch.elapsed().as_millis() as u64;
            ticker.lock().unwrap().tick(now);
        }
    });

    let listener = TcpListener::bind(listen).unwrap_or_else(|e| {
        eprintln!("bind {listen}: {e}");
        std::process::exit(1);
    });
    println!("update-gate (lfm2 MirUpdateGate mode) listening on {listen}, region='{region}'");
    for conn in listener.incoming() {
        let Ok(mut sock) = conn else { continue };
        let now = epoch.elapsed().as_millis() as u64;
        let reply = {
            let mut g = engine.lock().unwrap();
            g.assign(&region, now).and_then(|idx| g.format_reply(idx))
        };
        // 原版行为：有可用线路发 `host|port`（无换行）后立即断开；无可用线路静默断开。
        if let Some(text) = reply {
            let _ = sock.write_all(text.as_bytes());
            let _ = sock.flush();
        }
        drop(sock);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let lfm2_mode = args.iter().any(|a| a == "--lfm2");
    let mut positional = Vec::new();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--lfm2" => {}
            "--region" | "--probe-interval-ms" | "--config" => {
                if lfm2_mode {
                    i += 1;
                    continue;
                }
            }
            p => positional.push(p.to_string()),
        }
        i += 1;
    }
    if lfm2_mode {
        run_lfm2(&args, positional);
        return;
    }
    let info_path = positional
        .first()
        .map(String::as_str)
        .unwrap_or("serverinfo.txt");
    let listen = positional
        .get(1)
        .map(String::as_str)
        .unwrap_or("0.0.0.0:7008");
    let hd_window_ms: u64 = positional
        .get(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(300_000);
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
