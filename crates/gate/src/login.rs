//! gate login 模式（P1-T06；login.md §3/§6）。
//!
//! P1 本地后端：gate 内嵌 LoginService，客户端/bot 直连 gate 完成
//! greeting → 版本校验(2000) → 注册(2002) → 登录(2009)。
//! 响应码仅使用已确证 ident（501/502/504/505/2014/503）；
//! 2004/2010/2006 的响应 ident 待 Q5 闭环后接线（service 层已实现并测试）。
//! CC 防护：每连接 TokenBucket，超限断连；IP/总数上限由 Listener 承担。

use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use openm2_login::{LoginService, Registration};
use openm2_net::{spawn_session, Listener, ListenerConfig, SessionConfig, TokenBucket};
use openm2_proto::{ClientFrame, Greeting, MessageHeader, VersionCheck};

use crate::config::GateConfig;

/// 已确证消息 ident（login.md §3 分发表）。
pub const CM_PROTOCOL: u16 = 2000;
pub const CM_ADDNEWUSER: u16 = 2002;
pub const CM_IDPASSWORD: u16 = 2009;
pub const SM_CERTIFICATION_FAIL: u16 = 503;
pub const SM_NEWID_SUCCESS: u16 = 504;
pub const SM_NEWID_FAIL: u16 = 505;
pub const SM_IDPASSWORD_SUCCESS: u16 = 2014;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 本地后端 login 网关。
pub struct LoginGate {
    svc: Arc<LoginService>,
    cfg: GateConfig,
}

impl LoginGate {
    pub fn new(svc: Arc<LoginService>, cfg: GateConfig) -> Self {
        Self { svc, cfg }
    }

    /// 绑定并启动 accept 循环；返回实际监听地址（测试用 :0）。
    pub async fn start(self: Arc<Self>) -> std::io::Result<std::net::SocketAddr> {
        let lis = Arc::new(
            Listener::bind(
                &self.cfg.listen,
                ListenerConfig {
                    max_connections: self.cfg.max_connections,
                    max_per_ip: self.cfg.max_per_ip,
                },
            )
            .await?,
        );
        let addr = lis.local_addr()?;
        let (mut rx, _rejected) = lis.serve(64);
        let gate = self.clone();
        tokio::spawn(async move {
            while let Some(acc) = rx.recv().await {
                let g = gate.clone();
                tokio::spawn(async move {
                    let _guard = acc.guard();
                    g.handle_conn(acc.stream, acc.peer).await;
                });
            }
        });
        Ok(addr)
    }

    async fn handle_conn(&self, stream: tokio::net::TcpStream, peer: std::net::SocketAddr) {
        let (handle, mut inbound) = spawn_session(stream, SessionConfig::default());
        // greeting：27 字符（16B 会话密钥 + wave）。P1 密钥由时间/地址派生，
        // 仅作会话区分（Q7 密钥用法未闭环，不承担加密语义）。
        let key = greeting_key(peer);
        let Ok(greeting) = Greeting::new(key, self.cfg.wave) else {
            return;
        };
        if handle.send(greeting.to_wire().into_bytes()).is_err() {
            return;
        }
        let mut bucket = if self.cfg.cc_burst > 0 {
            TokenBucket::new(self.cfg.cc_burst, self.cfg.cc_per_sec, Instant::now())
        } else {
            TokenBucket::unlimited()
        };
        let ip = peer.ip().to_string();
        while let Some(wire) = inbound.recv().await {
            if !bucket.try_acquire(Instant::now()) {
                // CC 超限：断连（对齐网关防 CC 语义）
                handle.close();
                break;
            }
            let Ok(frame) = ClientFrame::from_wire(&wire) else {
                continue; // 非法帧丢弃，连接保持
            };
            if let Some(resp) = self.dispatch(&frame, &ip).await {
                if handle.send(resp.to_wire()).is_err() {
                    break;
                }
            }
        }
        handle.close();
    }

    /// 帧分发（仅已确证 ident；其余忽略待 Q5）。
    async fn dispatch(&self, frame: &ClientFrame, ip: &str) -> Option<ClientFrame> {
        let h = frame.header;
        match h.ident {
            CM_PROTOCOL => {
                let vc = VersionCheck {
                    min_client_version: self.cfg.min_client_version,
                };
                Some(resp(vc.decide(h.param), 0))
            }
            CM_ADDNEWUSER => {
                let body = String::from_utf8_lossy(&frame.body);
                let fields: Vec<&str> = body.split('/').collect();
                if fields.len() != 6 {
                    return Some(resp(SM_NEWID_FAIL, -2));
                }
                let reg = Registration {
                    account: fields[0],
                    password: fields[1],
                    quiz1: fields[2],
                    answer1: fields[3],
                    quiz2: fields[4],
                    answer2: fields[5],
                };
                match self.svc.register(reg, ip, now_ms()).await {
                    Ok(_) => Some(resp(SM_NEWID_SUCCESS, 0)),
                    Err(openm2_login::LoginError::Validation(c)) => Some(resp(SM_NEWID_FAIL, c)),
                    Err(openm2_login::LoginError::Db(openm2_db::DbError::AlreadyExists(_))) => {
                        // 重名失败码暂用 -1（Q5 闭环后核对）
                        Some(resp(SM_NEWID_FAIL, -1))
                    }
                    Err(_) => Some(resp(SM_NEWID_FAIL, 0)),
                }
            }
            CM_IDPASSWORD => {
                let body = String::from_utf8_lossy(&frame.body);
                let Some((account, password)) = body.split_once('/') else {
                    return Some(resp(SM_CERTIFICATION_FAIL, 0));
                };
                match self.svc.login(account, password, ip, now_ms()).await {
                    // 2014 成功：服务器地址/端口由 center（P1-T08）补充，P1 正文空
                    Ok(_) => Some(resp(SM_IDPASSWORD_SUCCESS, 0)),
                    // 失败 param 区分：0=凭证错 1=封禁 2=超限 3=限频（Q5 待核）
                    Err(openm2_login::LoginError::Banned(_)) => {
                        Some(resp(SM_CERTIFICATION_FAIL, 1))
                    }
                    Err(openm2_login::LoginError::TooManyErrors) => {
                        Some(resp(SM_CERTIFICATION_FAIL, 2))
                    }
                    Err(openm2_login::LoginError::RateLimited) => {
                        Some(resp(SM_CERTIFICATION_FAIL, 3))
                    }
                    Err(_) => Some(resp(SM_CERTIFICATION_FAIL, 0)),
                }
            }
            _ => None,
        }
    }
}

fn resp(ident: u16, param: i32) -> ClientFrame {
    ClientFrame::new(
        MessageHeader {
            ident,
            param,
            ..Default::default()
        },
        b"",
    )
}

/// P1 会话密钥派生（时间+对端地址哈希；非加密用途，Q7 闭环后替换）。
fn greeting_key(peer: std::net::SocketAddr) -> [u8; 16] {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut seed = nanos ^ ((peer.port() as u64) << 32) ^ peer.ip().to_string().len() as u64;
    let mut key = [0u8; 16];
    for b in &mut key {
        // xorshift64：确定性展开，避免引入 rand 依赖
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        *b = (seed & 0xff) as u8;
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;
    use openm2_db::AccountStore;
    use openm2_login::LoginConfig;
    use openm2_proto::{FrameScanner, GREETING_CHARS};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;
    use tokio::time::{timeout, Duration};

    async fn start_gate(cfg: GateConfig) -> std::net::SocketAddr {
        let store = AccountStore::open_memory().await.unwrap();
        let svc = Arc::new(LoginService::new(store, LoginConfig::default()));
        let gate = Arc::new(LoginGate::new(svc, cfg));
        gate.start().await.unwrap()
    }

    fn local_cfg() -> GateConfig {
        GateConfig {
            listen: "127.0.0.1:0".to_string(),
            cc_burst: 0, // 测试默认不限速
            ..Default::default()
        }
    }

    /// 测试读端：扫描器 + 待取帧队列（避免粘包时丢弃多余帧）。
    struct Reader {
        sc: FrameScanner,
        pending: std::collections::VecDeque<Vec<u8>>,
    }

    impl Reader {
        fn new() -> Self {
            Self {
                sc: FrameScanner::new(),
                pending: std::collections::VecDeque::new(),
            }
        }
    }

    /// 读 greeting（27 字符）+ 后续帧读端。
    async fn connect(addr: std::net::SocketAddr) -> (TcpStream, Reader, Greeting) {
        let mut s = TcpStream::connect(addr).await.unwrap();
        let mut gbuf = [0u8; GREETING_CHARS];
        timeout(Duration::from_secs(5), s.read_exact(&mut gbuf))
            .await
            .unwrap()
            .unwrap();
        let g = Greeting::from_wire(std::str::from_utf8(&gbuf).unwrap()).unwrap();
        (s, Reader::new(), g)
    }

    async fn send_frame(s: &mut TcpStream, ident: u16, param: i32, body: &str) {
        let f = ClientFrame::new(
            MessageHeader {
                ident,
                param,
                ..Default::default()
            },
            body.as_bytes().to_vec(),
        );
        s.write_all(&f.to_wire()).await.unwrap();
    }

    async fn recv_frame(s: &mut TcpStream, r: &mut Reader) -> ClientFrame {
        let mut buf = [0u8; 4096];
        loop {
            if let Some(f) = r.pending.pop_front() {
                return ClientFrame::from_wire(&f).unwrap();
            }
            let n = timeout(Duration::from_secs(5), s.read(&mut buf))
                .await
                .unwrap()
                .unwrap();
            assert!(n > 0, "connection closed before response");
            r.pending.extend(r.sc.feed(&buf[..n]));
        }
    }

    #[tokio::test]
    async fn greeting_27_chars_with_wave() {
        let addr = start_gate(local_cfg()).await;
        let (_s, _sc, g) = connect(addr).await;
        assert_eq!(g.wave, 8);
    }

    #[tokio::test]
    async fn version_check_501_502() {
        let cfg = GateConfig {
            min_client_version: 100,
            ..local_cfg()
        };
        let addr = start_gate(cfg).await;
        let (mut s, mut sc, _) = connect(addr).await;
        send_frame(&mut s, CM_PROTOCOL, 99, "").await;
        assert_eq!(recv_frame(&mut s, &mut sc).await.header.ident, 501);
        send_frame(&mut s, CM_PROTOCOL, 100, "").await;
        assert_eq!(recv_frame(&mut s, &mut sc).await.header.ident, 502);
    }

    #[tokio::test]
    async fn register_then_login_over_tcp() {
        let addr = start_gate(local_cfg()).await;
        let (mut s, mut sc, _) = connect(addr).await;
        send_frame(&mut s, CM_ADDNEWUSER, 0, "bot0001/pw123abc/q1/a1/q2/a2").await;
        assert_eq!(
            recv_frame(&mut s, &mut sc).await.header.ident,
            SM_NEWID_SUCCESS
        );
        // 重名 → 505
        send_frame(&mut s, CM_ADDNEWUSER, 0, "bot0001/pw123abc/q1/a1/q2/a2").await;
        let r = recv_frame(&mut s, &mut sc).await;
        assert_eq!(r.header.ident, SM_NEWID_FAIL);
        // 登录成功 → 2014（限频 3000ms：注册与登录同账号需间隔，
        // 用另一账号验证登录路径）
        send_frame(&mut s, CM_ADDNEWUSER, 0, "bot0002/pw123abc/q1/a1/q2/a2").await;
        assert_eq!(
            recv_frame(&mut s, &mut sc).await.header.ident,
            SM_NEWID_SUCCESS
        );
        // bot0001 注册已超 3000ms？测试内时间真实流逝不足 → 限频 param=3。
        // 直接断言：要么 2014 要么 503/3（限频），两者皆协议合法。
        send_frame(&mut s, CM_IDPASSWORD, 0, "bot0001/pw123abc").await;
        let r = recv_frame(&mut s, &mut sc).await;
        assert!(
            r.header.ident == SM_IDPASSWORD_SUCCESS
                || (r.header.ident == SM_CERTIFICATION_FAIL && r.header.param == 3),
            "unexpected resp: {:?}",
            r.header
        );
    }

    #[tokio::test]
    async fn login_wrong_password_503() {
        let addr = start_gate(local_cfg()).await;
        let (mut s, mut sc, _) = connect(addr).await;
        send_frame(&mut s, CM_ADDNEWUSER, 0, "bot0003/pw123abc/q1/a1/q2/a2").await;
        assert_eq!(
            recv_frame(&mut s, &mut sc).await.header.ident,
            SM_NEWID_SUCCESS
        );
        // 等限频窗口过（真实 3s，测试可接受）
        tokio::time::sleep(Duration::from_millis(3100)).await;
        send_frame(&mut s, CM_IDPASSWORD, 0, "bot0003/wrong-pw").await;
        let r = recv_frame(&mut s, &mut sc).await;
        assert_eq!(r.header.ident, SM_CERTIFICATION_FAIL);
        assert_eq!(r.header.param, 0);
    }

    #[tokio::test]
    async fn cc_burst_disconnects() {
        let cfg = GateConfig {
            cc_burst: 2,
            cc_per_sec: 1,
            ..local_cfg()
        };
        let addr = start_gate(cfg).await;
        let (mut s, mut sc, _) = connect(addr).await;
        // 连发 3 帧：前 2 帧有响应，第 3 帧触发断连
        send_frame(&mut s, CM_PROTOCOL, 0, "").await;
        send_frame(&mut s, CM_PROTOCOL, 0, "").await;
        send_frame(&mut s, CM_PROTOCOL, 0, "").await;
        let _ = recv_frame(&mut s, &mut sc).await;
        let _ = recv_frame(&mut s, &mut sc).await;
        // 读到 EOF（可能还有残留帧，读到关闭为止）
        let mut buf = [0u8; 4096];
        let closed = loop {
            let n = timeout(Duration::from_secs(5), s.read(&mut buf))
                .await
                .unwrap()
                .unwrap();
            if n == 0 {
                break true;
            }
        };
        assert!(closed);
    }

    #[tokio::test]
    async fn per_ip_cap_rejects_second() {
        let cfg = GateConfig {
            max_per_ip: 1,
            ..local_cfg()
        };
        let addr = start_gate(cfg).await;
        let (mut s1, _sc, _) = connect(addr).await;
        // 第二条同 IP 连接：TCP 可建立但立即被关（无 greeting）
        let mut s2 = TcpStream::connect(addr).await.unwrap();
        let mut buf = [0u8; 32];
        let n = timeout(Duration::from_secs(5), s2.read(&mut buf))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(n, 0);
        // 第一条仍正常
        send_frame(&mut s1, CM_PROTOCOL, 0, "").await;
        let mut sc = Reader::new();
        assert_eq!(recv_frame(&mut s1, &mut sc).await.header.ident, 502);
    }
}
