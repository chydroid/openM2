//! 微端链路 LFM2 兼容协议端到端回环测试（默认集中测试阶段运行，覆盖网关+资源服二进制联调）：
//! 1. 启动 `openm2-update-srv --lfm2`（随机回环端口，口令 + `--check-client`）；
//! 2. 写入 GBK `!serverinfo.txt`（`127.0.0.1:<srv_port> 默认\t0`），启动 `openm2-update-gate --lfm2`；
//! 3. 登录器视角：裸 TCP 连网关，后台探活线程收到资源服 `0xad62c1c3/cmd=500` 探活应答后分配 `host|port`；
//! 4. 连分配出的资源服：1000 口令 → 5000(p2=1)+5001 → 1001 校验回复 → 1002 文件请求(`p2=0` 整文件直发) → 5003 + 5002 重组。

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use openm2_update::lfm2::{Frame, FrameDecoder, down, expected_check_reply, up};

const PASSWORD: &str = "openm2-chain-pwd";

struct Children(Vec<Child>);

impl Drop for Children {
    fn drop(&mut self) {
        for c in &mut self.0 {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn wait_port(port: u16, timeout: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if TcpStream::connect_timeout(
            &format!("127.0.0.1:{port}").parse().unwrap(),
            Duration::from_millis(200),
        )
        .is_ok()
        {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

fn send_frame(sock: &mut TcpStream, cmd: u16, p1: u32, p3: u32, payload: Vec<u8>) {
    sock.write_all(&Frame::new(cmd, p1, 0, p3, payload).to_bytes())
        .unwrap();
}

fn read_until<F>(sock: &mut TcpStream, mut done: F) -> Vec<Frame>
where
    F: FnMut(&[Frame]) -> bool,
{
    sock.set_read_timeout(Some(Duration::from_millis(300)))
        .unwrap();
    let mut dec = FrameDecoder::default();
    let mut got: Vec<Frame> = Vec::new();
    let start = Instant::now();
    let mut buf = [0u8; 4096];
    while start.elapsed() < Duration::from_secs(10) {
        if done(&got) {
            return got;
        }
        match sock.read(&mut buf) {
            Ok(0) => panic!("server closed before completion: got {} frames", got.len()),
            Ok(n) => {
                dec.push(&buf[..n]);
                while let Some(f) = dec.next_downlink().unwrap() {
                    got.push(f);
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(e) => panic!("read error: {e}"),
        }
    }
    panic!("timeout waiting frames, got {} frames", got.len());
}

#[test]
fn lfm2_gate_probe_and_srv_checked_download_chain() {
    let base = std::env::temp_dir().join(format!(
        "openm2-micro-chain-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(base.join("root/map")).unwrap();
    let _tmp = TempDir(base.clone());

    // 合成带 9 字节块头的文件验证整文件直发（`0x7cad70`）：剥头后 data = size-9、p3 = 头部字节 4..7。
    let payload: Vec<u8> = (0..70_123usize).map(|i| (i % 251) as u8).collect();
    let mut header = [0u8; 9];
    header[4..8].copy_from_slice(&0x0000_1234u32.to_le_bytes());
    let mut on_disk = header.to_vec();
    on_disk.extend_from_slice(&payload);
    std::fs::write(base.join("root/map/demo.map"), &on_disk).unwrap();

    let srv_port = free_port();
    let gate_port = free_port();

    let srv_child = Command::new(env!("CARGO_BIN_EXE_openm2-update-srv"))
        .arg(base.join("root"))
        .arg(format!("127.0.0.1:{srv_port}"))
        .arg("60000")
        .arg("--lfm2")
        .arg("--password")
        .arg(PASSWORD)
        .arg("--check-client")
        .arg("--advertise-port")
        .arg(srv_port.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    assert!(wait_port(srv_port, Duration::from_secs(10)));

    let info_raw = format!("127.0.0.1:{srv_port} 默认\t0\r\n");
    let (gbk, _, _) = encoding_rs::GBK.encode(&info_raw);
    let info_path = base.join("!serverinfo.txt");
    std::fs::write(&info_path, &gbk[..]).unwrap();

    let gate_child = Command::new(env!("CARGO_BIN_EXE_openm2-update-gate"))
        .arg(&info_path)
        .arg(format!("127.0.0.1:{gate_port}"))
        .arg("--lfm2")
        .arg("--probe-interval-ms")
        .arg("200")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let _guard = Children(vec![srv_child, gate_child]);
    assert!(wait_port(gate_port, Duration::from_secs(10)));

    // 1) 网关分配：等后台探活线程确认资源服在线并回报 advertise_port。
    let deadline = Instant::now() + Duration::from_secs(10);
    let assigned = loop {
        let mut sock = TcpStream::connect(("127.0.0.1", gate_port)).unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut text = String::new();
        let _ = sock.read_to_string(&mut text);
        if text.contains('|') {
            break text;
        }
        assert!(Instant::now() < deadline, "gate did not assign a line");
        std::thread::sleep(Duration::from_millis(200));
    };
    assert_eq!(assigned, format!("127.0.0.1|{srv_port}"));

    // 2) 资源服口令登录 + 5001/1001 校验码握手。
    let mut rsock = TcpStream::connect(("127.0.0.1", srv_port)).unwrap();
    send_frame(&mut rsock, up::PASSWORD, 0, 0, PASSWORD.as_bytes().to_vec());
    let login_frames = read_until(&mut rsock, |fs| {
        fs.iter().any(|f| f.cmd == down::LOGIN_REPLY)
            && fs.iter().any(|f| f.cmd == down::CHECK_CODE)
    });
    let reply5000 = login_frames
        .iter()
        .find(|f| f.cmd == down::LOGIN_REPLY)
        .unwrap();
    assert_eq!(reply5000.p2, 1, "password login must succeed");
    let challenge = login_frames
        .iter()
        .find(|f| f.cmd == down::CHECK_CODE)
        .unwrap();
    let (ea, eb) = expected_check_reply(challenge.p1, challenge.p3);
    send_frame(&mut rsock, up::CHECK_CODE, ea, eb, Vec::new());

    // 3) 文件请求 1002：p1 自定义回显号，负载为 GBK 相对路径。
    let (req_gbk, _, _) = encoding_rs::GBK.encode("map/demo.map");
    send_frame(&mut rsock, up::FILE_REQUEST, 77, 0, req_gbk.to_vec());
    let file_frames = read_until(&mut rsock, |fs| {
        fs.iter().any(|f| f.cmd == down::FILE_END && f.p1 == 77)
    });
    let mut parts: Vec<(u32, Vec<u8>)> = file_frames
        .iter()
        .filter(|f| f.cmd == down::FILE_DATA && f.p1 == 77)
        .map(|f| (f.p3, f.payload.clone()))
        .collect();
    assert_eq!(parts.len(), 1, "whole-file branch must send one 5003 frame");
    assert_eq!(parts[0].0, 0x0000_1234, "p3 carries header bytes 4..7");
    parts.sort_by_key(|(off, _)| *off);
    let mut assembled = Vec::new();
    for (_, p) in parts {
        assembled.extend_from_slice(&p);
    }
    assert_eq!(assembled, payload);
}
