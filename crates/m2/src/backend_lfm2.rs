//! Lfm2Compat M2 后端监听（RunGate → M2 `w_a=12` 口令握手 + `w_a=5` 业务上行）。
//!
//! 证据与帧布局见 `docs/protocol/m2.md` §5 与 `openm2_proto::compat`。
//! 仅监听/拆包与口令裁决，具体 `ident` 业务语义由调用方回调处理（未实机互证前不臆造分发）。

use std::io;
use std::sync::Arc;

use openm2_proto::{
    BackendFrameDecoder, Lfm2CompatM2Peer, M2Action, SessionMessageFrame,
    parse_session_message_frame,
};
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream};

/// 后端监听配置（口令值只来自外部配置，不内置出厂值）。
#[derive(Debug, Clone)]
pub struct Lfm2BackendConfig {
    pub gate_password: Option<String>,
}

impl Lfm2BackendConfig {
    pub fn new(gate_password: Option<String>) -> Self {
        Self { gate_password }
    }

    fn peer(&self) -> Lfm2CompatM2Peer {
        Lfm2CompatM2Peer::new(openm2_proto::CompatConfig {
            min_gate_version: 0,
            gate_password: self.gate_password.clone(),
        })
    }
}

fn invalid_data(e: openm2_proto::ProtoError) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e.to_string())
}

/// 启动后端监听，返回本地监听地址；每条连接独立任务处理。
pub async fn serve<F>(
    cfg: Lfm2BackendConfig,
    bind: &str,
    on_message: F,
) -> io::Result<std::net::SocketAddr>
where
    F: Fn(SessionMessageFrame) + Send + Sync + 'static,
{
    let listener = TcpListener::bind(bind).await?;
    let local = listener.local_addr()?;
    let peer = Arc::new(cfg.peer());
    let cb = Arc::new(on_message);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let p = peer.clone();
            let cb = cb.clone();
            tokio::spawn(async move {
                let _ = handle_conn(stream, p, cb).await;
            });
        }
    });
    Ok(local)
}

async fn handle_conn<F>(
    mut stream: TcpStream,
    peer: Arc<Lfm2CompatM2Peer>,
    on_message: Arc<F>,
) -> io::Result<()>
where
    F: Fn(SessionMessageFrame) + Send + Sync + 'static,
{
    let mut dec = BackendFrameDecoder::default();
    let mut authed = peer
        .config()
        .gate_password
        .as_deref()
        .unwrap_or("")
        .is_empty();
    let mut buf = [0u8; 8192];
    loop {
        let n = stream.read(&mut buf).await?;
        if n == 0 {
            return Ok(());
        }
        dec.push(&buf[..n]);
        while let Some(frame) = dec.next_frame().map_err(invalid_data)? {
            if let Some(sm) = parse_session_message_frame(&frame).map_err(invalid_data)? {
                if authed {
                    on_message(sm);
                }
                continue;
            }
            match peer.on_password_frame(&frame).map_err(invalid_data)? {
                M2Action::Accept => authed = true,
                M2Action::RejectPassword | M2Action::RejectGateVersion { .. } => return Ok(()),
            }
        }
    }
}
