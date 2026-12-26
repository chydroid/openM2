//! openm2-bot：脚本化测试客户端（P1-T07 v1：登录流程）。
//!
//! 复用 openm2-proto 帧编解码；流程：greeting → 版本校验(2000→502)
//! → 注册(2002→504) → 登录(2009→2014)。P2 扩展选角/移动/聊天。

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::time::Duration;

#[cfg(test)]
mod castle_drill;
#[cfg(test)]
mod combat_trade;
#[cfg(test)]
mod e2e;
#[cfg(test)]
mod world;

use openm2_proto::{ClientFrame, FrameScanner, Greeting, MessageHeader, GREETING_CHARS};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

/// bot 错误。
#[derive(Debug)]
pub enum BotError {
    Io(std::io::Error),
    Timeout,
    /// 服务端响应与预期不符（期望 ident，实际 ident/param）。
    Unexpected {
        expect: u16,
        got: u16,
        param: i32,
    },
    /// greeting 结构非法。
    BadGreeting,
    /// 连接被服务端关闭。
    Closed,
}

impl std::fmt::Display for BotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "io: {e}"),
            Self::Timeout => write!(f, "timeout"),
            Self::Unexpected { expect, got, param } => {
                write!(f, "expect ident {expect}, got {got} (param {param})")
            }
            Self::BadGreeting => write!(f, "bad greeting"),
            Self::Closed => write!(f, "connection closed"),
        }
    }
}

impl std::error::Error for BotError {}

impl From<std::io::Error> for BotError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

const IO_TIMEOUT: Duration = Duration::from_secs(30);

/// 单连接 bot 客户端。
pub struct BotClient {
    stream: TcpStream,
    scanner: FrameScanner,
    pending: VecDeque<Vec<u8>>,
    pub greeting: Greeting,
}

impl BotClient {
    /// 连接并读取 greeting（27 字符）。
    pub async fn connect(addr: SocketAddr) -> Result<Self, BotError> {
        let mut stream = timeout(IO_TIMEOUT, TcpStream::connect(addr))
            .await
            .map_err(|_| BotError::Timeout)??;
        let mut gbuf = [0u8; GREETING_CHARS];
        timeout(IO_TIMEOUT, stream.read_exact(&mut gbuf))
            .await
            .map_err(|_| BotError::Timeout)??;
        let text = std::str::from_utf8(&gbuf).map_err(|_| BotError::BadGreeting)?;
        let greeting = Greeting::from_wire(text).map_err(|_| BotError::BadGreeting)?;
        Ok(Self {
            stream,
            scanner: FrameScanner::new(),
            pending: VecDeque::new(),
            greeting,
        })
    }

    async fn send(&mut self, ident: u16, param: i32, body: &str) -> Result<(), BotError> {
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

    async fn recv(&mut self) -> Result<ClientFrame, BotError> {
        let mut buf = [0u8; 4096];
        loop {
            if let Some(wire) = self.pending.pop_front() {
                return ClientFrame::from_wire(&wire).map_err(|_| BotError::BadGreeting);
            }
            let n = timeout(IO_TIMEOUT, self.stream.read(&mut buf))
                .await
                .map_err(|_| BotError::Timeout)??;
            if n == 0 {
                return Err(BotError::Closed);
            }
            self.pending.extend(self.scanner.feed(&buf[..n]));
        }
    }

    async fn expect(&mut self, ident: u16) -> Result<ClientFrame, BotError> {
        let f = self.recv().await?;
        if f.header.ident != ident {
            return Err(BotError::Unexpected {
                expect: ident,
                got: f.header.ident,
                param: f.header.param,
            });
        }
        Ok(f)
    }

    /// 版本校验：2000(param=version) → 502。
    pub async fn version_check(&mut self, version: i32) -> Result<(), BotError> {
        self.send(2000, version, "").await?;
        self.expect(502).await?;
        Ok(())
    }

    /// 注册：2002 → 504。
    pub async fn register(&mut self, account: &str, password: &str) -> Result<(), BotError> {
        let body = format!("{account}/{password}/q1/a1/q2/a2");
        self.send(2002, 0, &body).await?;
        self.expect(504).await?;
        Ok(())
    }

    /// 登录：2009 → 2014。
    pub async fn login(&mut self, account: &str, password: &str) -> Result<(), BotError> {
        let body = format!("{account}/{password}");
        self.send(2009, 0, &body).await?;
        self.expect(2014).await?;
        Ok(())
    }
}

/// 完整登录流程（注册新账号 + 登录）。
/// 同账号操作限频 3000ms（login.md §3），注册后等待窗口再登录。
pub async fn register_and_login(
    addr: SocketAddr,
    account: &str,
    password: &str,
) -> Result<(), BotError> {
    let mut bot = BotClient::connect(addr).await?;
    bot.version_check(1).await?;
    bot.register(account, password).await?;
    tokio::time::sleep(Duration::from_millis(3100)).await;
    bot.login(account, password).await?;
    Ok(())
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

    #[tokio::test]
    async fn single_bot_register_and_login() {
        let addr = start_gate().await;
        register_and_login(addr, "botcase01", "pw123abc")
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn wrong_password_fails_with_503() {
        let addr = start_gate().await;
        let mut bot = BotClient::connect(addr).await.unwrap();
        bot.version_check(1).await.unwrap();
        bot.register("botcase02", "pw123abc").await.unwrap();
        tokio::time::sleep(Duration::from_millis(3100)).await;
        let err = bot.login("botcase02", "wrong-pw").await.unwrap_err();
        assert!(matches!(
            err,
            BotError::Unexpected {
                expect: 2014,
                got: 503,
                ..
            }
        ));
    }

    /// P1-T07 验收：100 并发登录成功率 100%。
    #[tokio::test]
    async fn hundred_concurrent_logins() {
        let addr = start_gate().await;
        let mut tasks = Vec::new();
        for i in 0..100u32 {
            tasks.push(tokio::spawn(async move {
                let account = format!("loadbot{i:04}");
                register_and_login(addr, &account, "pw123abc").await
            }));
        }
        let mut ok = 0;
        let mut errs = Vec::new();
        for t in tasks {
            match t.await.unwrap() {
                Ok(()) => ok += 1,
                Err(e) => errs.push(e.to_string()),
            }
        }
        assert_eq!(ok, 100, "failures: {errs:?}");
    }
}
