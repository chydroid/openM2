//! openm2-listsrv：TCP 列表服务器（默认 :1923，规格 docs/protocol/listsrv.md）。
//! 用法：openm2-listsrv [列表目录] [setup.ini]
//! 默认模式：客户端连上后首行可发列表名（回车结尾，1 秒内），否则回第一个列表；
//! 服务端回原始 GBK 字节后关闭。空连接超时按 setup.ini EmptyLinkTime。
//! `--lfm2`：切换为原版 `TCP列表服务器` 二进制协议（docs/protocol/listsrv.md §5）：
//! 客户端发 `magic=0x5676cf96 | name_len u32 | GBK文件名`，服务端回 `len u32 | GBK字节`（同连接可连续请求），
//! 魔数错误、空名或列表不存在时静默断开。

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use openm2_listsrv::{Lfm2ListDecoder, ListDir, Setup, encode_lfm2_list_reply, parse_setup};

fn serve_lfm2(sock: TcpStream, ld: &Arc<Mutex<ListDir>>, setup: &Setup) {
    let _ = sock.set_write_timeout(Some(Duration::from_secs(setup.empty_link_secs.max(1))));
    let _ = sock.set_read_timeout(Some(Duration::from_secs(setup.empty_link_secs.max(1))));
    let mut writer = match sock.try_clone() {
        Ok(w) => w,
        Err(_) => return,
    };
    let mut reader = sock;
    let mut dec = Lfm2ListDecoder::default();
    let mut buf = [0u8; 1024];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => return,
            Ok(n) => {
                dec.push(&buf[..n]);
                loop {
                    match dec.next_request() {
                        Ok(Some(name)) => {
                            let payload = ld.lock().unwrap().get_lfm2(&name).map(|b| b.to_vec());
                            let Some(bytes) = payload else {
                                return;
                            };
                            if writer.write_all(&encode_lfm2_list_reply(&bytes)).is_err() {
                                return;
                            }
                        }
                        Ok(None) => break,
                        Err(_) => return,
                    }
                }
            }
            Err(_) => return,
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let lfm2_mode = args.iter().any(|a| a == "--lfm2");
    let positional: Vec<&String> = args
        .iter()
        .skip(1)
        .filter(|a| a.as_str() != "--lfm2")
        .collect();
    let dir = positional.first().map(|s| s.as_str()).unwrap_or("列表目录");
    let setup_path = positional.get(1).map(|s| s.as_str()).unwrap_or("setup.ini");
    let setup = std::fs::read(setup_path)
        .map(|b| parse_setup(&b))
        .unwrap_or_default();
    let listen = format!("0.0.0.0:{}", setup.server_port);
    let ld = Arc::new(Mutex::new(ListDir::new(dir)));
    if let Err(e) = ld.lock().unwrap().refresh() {
        eprintln!("load list dir {dir}: {e}");
    }
    let listener = TcpListener::bind(&listen).unwrap_or_else(|e| {
        eprintln!("bind {listen}: {e}");
        std::process::exit(1);
    });
    println!(
        "listsrv listening on {listen} (empty_link={}s)",
        setup.empty_link_secs
    );
    // 热加载线程（AutoReadFile 语义，20s 周期）
    {
        let ld = Arc::clone(&ld);
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(20));
                let _ = ld.lock().unwrap().refresh();
            }
        });
    }
    for conn in listener.incoming() {
        let Ok(sock) = conn else { continue };
        let ld = Arc::clone(&ld);
        let setup = setup.clone();
        std::thread::spawn(move || {
            if lfm2_mode {
                serve_lfm2(sock, &ld, &setup);
            } else {
                serve(sock, &ld, &setup);
            }
        });
    }
}

fn serve(sock: std::net::TcpStream, ld: &Arc<Mutex<ListDir>>, setup: &Setup) {
    let timeout = Duration::from_secs(setup.empty_link_secs.max(1));
    let _ = sock.set_write_timeout(Some(timeout));
    let _ = sock.set_read_timeout(Some(Duration::from_secs(1)));
    let mut writer = match sock.try_clone() {
        Ok(w) => w,
        Err(_) => return,
    };
    // 可选首行：列表名；超时/空行 → 默认第一个列表
    let mut name = String::new();
    let mut reader = BufReader::new(sock);
    let _ = reader.read_line(&mut name);
    let name = name.trim().to_string();
    let guard = ld.lock().unwrap();
    let payload = if name.is_empty() {
        guard.names().first().and_then(|n| guard.get(n))
    } else {
        guard.get(&name)
    };
    match payload {
        Some(bytes) => {
            let _ = writer.write_all(bytes);
        }
        None => {
            let _ = writer.write_all(b"ERR no list\n");
        }
    }
}
