//! C-T01：Open 握手 TCP 会话（login.md §3；复用 openm2-proto 帧编解码）。
//!
//! 流程：greeting → 版本校验(2000→502) → 注册(2002→504) → 登录(2009→2014)。
//! sel/run 线 ident 表延后（m2.md §4）；选角为文本级 UI（ui.rs），C-T02 起接网络。

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::time::Duration;

use openm2_proto::{ClientFrame, FrameScanner, GREETING_CHARS, Greeting, MessageHeader};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

/// 客户端会话错误。
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("timeout")]
    Timeout,
    /// 服务端响应与预期不符（期望 ident，实际 ident/param）。
    #[error("expect ident {expect}, got {got} (param {param})")]
    Unexpected { expect: u16, got: u16, param: i32 },
    #[error("bad greeting")]
    BadGreeting,
    #[error("bad frame")]
    BadFrame,
    #[error("connection closed")]
    Closed,
}

const IO_TIMEOUT: Duration = Duration::from_secs(10);

/// 单连接 Open 模式会话（双客户端路线，路线规划 §3.5）。
pub struct ClientSession {
    stream: TcpStream,
    scanner: FrameScanner,
    pending: VecDeque<Vec<u8>>,
    pub greeting: Greeting,
}

impl ClientSession {
    /// 连接并读取 greeting（27 字符，login.md §3.4）。
    pub async fn connect(addr: SocketAddr) -> Result<Self, ClientError> {
        let mut stream = timeout(IO_TIMEOUT, TcpStream::connect(addr))
            .await
            .map_err(|_| ClientError::Timeout)??;
        let mut gbuf = [0u8; GREETING_CHARS];
        timeout(IO_TIMEOUT, stream.read_exact(&mut gbuf))
            .await
            .map_err(|_| ClientError::Timeout)??;
        let text = std::str::from_utf8(&gbuf).map_err(|_| ClientError::BadGreeting)?;
        let greeting = Greeting::from_wire(text).map_err(|_| ClientError::BadGreeting)?;
        Ok(Self {
            stream,
            scanner: FrameScanner::new(),
            pending: VecDeque::new(),
            greeting,
        })
    }

    async fn send(&mut self, ident: u16, param: i32, body: &str) -> Result<(), ClientError> {
        let f = ClientFrame::new(
            MessageHeader {
                ident,
                param,
                ..Default::default()
            },
            body.as_bytes().to_vec(),
        );
        self.stream.write_all(&f.to_wire()).await?;
        Ok(())
    }

    async fn recv(&mut self) -> Result<ClientFrame, ClientError> {
        let mut buf = [0u8; 4096];
        loop {
            if let Some(wire) = self.pending.pop_front() {
                return ClientFrame::from_wire(&wire).map_err(|_| ClientError::BadFrame);
            }
            let n = timeout(IO_TIMEOUT, self.stream.read(&mut buf))
                .await
                .map_err(|_| ClientError::Timeout)??;
            if n == 0 {
                return Err(ClientError::Closed);
            }
            self.pending.extend(self.scanner.feed(&buf[..n]));
        }
    }

    async fn expect(&mut self, ident: u16) -> Result<ClientFrame, ClientError> {
        let f = self.recv().await?;
        if f.header.ident != ident {
            return Err(ClientError::Unexpected {
                expect: ident,
                got: f.header.ident,
                param: f.header.param,
            });
        }
        Ok(f)
    }

    /// 版本校验：2000(param=version) → 502。
    pub async fn version_check(&mut self, version: i32) -> Result<(), ClientError> {
        self.send(2000, version, "").await?;
        self.expect(502).await?;
        Ok(())
    }

    /// 注册：2002 → 504。
    pub async fn register(&mut self, account: &str, password: &str) -> Result<(), ClientError> {
        let body = format!("{account}/{password}/q1/a1/q2/a2");
        self.send(2002, 0, &body).await?;
        self.expect(504).await?;
        Ok(())
    }

    /// 登录：2009 → 2014；返回 2014 响应体（选角列表载荷，C-T02 解析）。
    pub async fn login(&mut self, account: &str, password: &str) -> Result<String, ClientError> {
        let body = format!("{account}/{password}");
        self.send(2009, 0, &body).await?;
        let f = self.expect(2014).await?;
        Ok(String::from_utf8_lossy(&f.body).into_owned())
    }
}

/// 完整登录流程（注册新账号 + 登录）。
/// 同账号操作限频 3000ms（login.md §3），注册后等待窗口再登录。
pub async fn register_and_login(
    addr: SocketAddr,
    account: &str,
    password: &str,
) -> Result<String, ClientError> {
    let mut s = ClientSession::connect(addr).await?;
    s.version_check(1).await?;
    s.register(account, password).await?;
    tokio::time::sleep(Duration::from_millis(3100)).await;
    s.login(account, password).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use openm2_db::AccountStore;
    use openm2_gate::{GateConfig, LoginGate};
    use openm2_login::{LoginConfig, LoginService};
    use std::sync::Arc;

    async fn start_gate() -> SocketAddr {
        let store = AccountStore::open_memory().await.unwrap();
        let svc = Arc::new(LoginService::new(store, LoginConfig::default()));
        let cfg = GateConfig {
            listen: "127.0.0.1:0".to_string(),
            cc_burst: 0,
            ..Default::default()
        };
        Arc::new(LoginGate::new(svc, cfg)).start().await.unwrap()
    }

    /// C-T01 验收：可连 OpenM2 登录（greeting→版本→注册→登录全链路）。
    /// 2014 正文 P1 为空（gate/login.rs：服务器地址由 center 补充）；
    /// 选角载荷格式 C-T02 起确证后解析。
    #[tokio::test]
    async fn session_register_and_login() {
        let addr = start_gate().await;
        let _body = register_and_login(addr, "client01", "pw123abc")
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn wrong_password_fails_with_503() {
        let addr = start_gate().await;
        let mut s = ClientSession::connect(addr).await.unwrap();
        s.version_check(1).await.unwrap();
        s.register("client02", "pw123abc").await.unwrap();
        tokio::time::sleep(Duration::from_millis(3100)).await;
        let err = s.login("client02", "wrong-pw").await.unwrap_err();
        assert!(matches!(
            err,
            ClientError::Unexpected {
                expect: 2014,
                got: 503,
                ..
            }
        ));
    }
}
