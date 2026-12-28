//! Lfm2Compat M2 后端监听（RunGate → M2 `w_a=12` 口令握手 + `w_a=5` 业务上行）。
//!
//! 证据与帧布局见 `docs/protocol/m2.md` §5 与 `openm2_proto::compat`。
//! 仅监听/拆包与口令裁决，具体 `ident` 业务语义由调用方回调处理（未实机互证前不臆造分发）。

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex};

use openm2_proto::{
    BackendFrameDecoder, BackendOuterHeader, CONFIG_SYNC_LEN, Lfm2CompatM2Peer, M2Action,
    MessageHeader, SessionMessageFrame, W_A_CONFIG_SYNC, W_A_GATE_VERSION_REPORT_WORD1,
    W_A_HEARTBEAT, W_A_KEEPALIVE, W_A_PASSWORD_CHECK, W_A_VERSION_MISMATCH, config_sync_frame,
    parse_session_message_frame, session_down_frame, sync_flag_reset_frame,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

/// 后端监听配置（口令值只来自外部配置，不内置出厂值）。
#[derive(Debug, Clone)]
pub struct Lfm2BackendConfig {
    pub gate_password: Option<String>,
    /// 口令认证通过后下发给 RunGate 的可选 44 字节配置同步块（`w_a=16`）；默认关闭。
    pub config_sync_block: Option<[u8; CONFIG_SYNC_LEN]>,
    /// `w_a=15` 版本上报（`word1=10`）要求的最低网关日期版本；默认 0 表示不额外限制。
    pub min_gate_version: i32,
}

impl Lfm2BackendConfig {
    pub fn new(gate_password: Option<String>) -> Self {
        Self {
            gate_password,
            config_sync_block: None,
            min_gate_version: 0,
        }
    }

    pub fn with_config_sync_block(mut self, block: [u8; CONFIG_SYNC_LEN]) -> Self {
        self.config_sync_block = Some(block);
        self
    }

    pub fn with_min_gate_version(mut self, min_gate_version: i32) -> Self {
        self.min_gate_version = min_gate_version;
        self
    }

    fn peer(&self) -> Lfm2CompatM2Peer {
        Lfm2CompatM2Peer::new(openm2_proto::CompatConfig {
            min_gate_version: self.min_gate_version,
            gate_password: self.gate_password.clone(),
        })
    }
}

fn invalid_data(e: openm2_proto::ProtoError) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e.to_string())
}

fn remove_owned_route(
    routes: &mut HashMap<i32, SessionRoute>,
    handle: i32,
    tx: &mpsc::UnboundedSender<Vec<u8>>,
) {
    if routes.get(&handle).is_some_and(|r| r.tx.same_channel(tx)) {
        routes.remove(&handle);
    }
}

struct SessionRoute {
    gate_slot: u16,
    tx: mpsc::UnboundedSender<Vec<u8>>,
}

/// M2 侧已认证会话的回写路由表：键为会话句柄，槽号取自上行 `session_slot - 1`。
#[derive(Clone, Default)]
pub struct BackendHub {
    routes: Arc<Mutex<HashMap<i32, SessionRoute>>>,
}

impl BackendHub {
    pub fn session_count(&self) -> usize {
        self.routes.lock().unwrap().len()
    }

    /// 向指定会话句柄下发 `w_a=5` 帧；未登记或通道已断开时返回 `false`。
    pub fn send_to_session(
        &self,
        session_handle: i32,
        header: &MessageHeader,
        payload: &[u8],
    ) -> bool {
        let route = self
            .routes
            .lock()
            .unwrap()
            .get(&session_handle)
            .map(|r| (r.gate_slot, r.tx.clone()));
        if let Some((gate_slot, tx)) = route {
            let frame = session_down_frame(gate_slot, session_handle, header, payload);
            return tx.send(frame).is_ok();
        }
        false
    }
}

/// 启动后端监听，返回本地监听地址；每条连接独立任务处理，回调可通过 [`BackendHub`] 下发回包。
pub async fn serve<F>(
    cfg: Lfm2BackendConfig,
    bind: &str,
    on_message: F,
) -> io::Result<(std::net::SocketAddr, BackendHub)>
where
    F: Fn(&BackendHub, SessionMessageFrame) + Send + Sync + 'static,
{
    serve_with_disconnect(cfg, bind, on_message, |_| {}).await
}

/// 同 [`serve`]，并在连接结束（含版本/口令拒绝提前断开）时回调 `on_disconnect` 通知本连接绑定过的会话句柄。
pub async fn serve_with_disconnect<F, D>(
    cfg: Lfm2BackendConfig,
    bind: &str,
    on_message: F,
    on_disconnect: D,
) -> io::Result<(std::net::SocketAddr, BackendHub)>
where
    F: Fn(&BackendHub, SessionMessageFrame) + Send + Sync + 'static,
    D: Fn(&[i32]) + Send + Sync + 'static,
{
    let listener = TcpListener::bind(bind).await?;
    let local = listener.local_addr()?;
    let peer = Arc::new(cfg.peer());
    let sync_block = Arc::new(cfg.config_sync_block);
    let hub = BackendHub::default();
    let cb = Arc::new(on_message);
    let dc = Arc::new(on_disconnect);
    let accept_hub = hub.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let p = peer.clone();
            let cb = cb.clone();
            let dc = dc.clone();
            let h = accept_hub.clone();
            let sb = sync_block.clone();
            tokio::spawn(async move {
                let _ = handle_conn(stream, p, h, cb, dc, sb).await;
            });
        }
    });
    Ok((local, hub))
}

async fn handle_conn<F, D>(
    stream: TcpStream,
    peer: Arc<Lfm2CompatM2Peer>,
    hub: BackendHub,
    on_message: Arc<F>,
    on_disconnect: Arc<D>,
    sync_block: Arc<Option<[u8; CONFIG_SYNC_LEN]>>,
) -> io::Result<()>
where
    F: Fn(&BackendHub, SessionMessageFrame) + Send + Sync + 'static,
    D: Fn(&[i32]) + Send + Sync + 'static,
{
    let (mut rd, mut wr) = stream.into_split();
    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let writer = tokio::spawn(async move {
        while let Some(frame) = rx.recv().await {
            if wr.write_all(&frame).await.is_err() {
                break;
            }
        }
        let _ = wr.shutdown().await;
    });

    let mut bound_handles = Vec::new();
    let result = run_reader(
        &mut rd,
        &tx,
        &peer,
        &hub,
        &on_message,
        &sync_block,
        &mut bound_handles,
    )
    .await;
    {
        let mut routes = hub.routes.lock().unwrap();
        for h in &bound_handles {
            remove_owned_route(&mut routes, *h, &tx);
        }
    }
    on_disconnect(&bound_handles);
    writer.abort();
    result
}

async fn run_reader<F>(
    rd: &mut tokio::net::tcp::OwnedReadHalf,
    tx: &mpsc::UnboundedSender<Vec<u8>>,
    peer: &Lfm2CompatM2Peer,
    hub: &BackendHub,
    on_message: &Arc<F>,
    sync_block: &Option<[u8; CONFIG_SYNC_LEN]>,
    bound_handles: &mut Vec<i32>,
) -> io::Result<()>
where
    F: Fn(&BackendHub, SessionMessageFrame) + Send + Sync + 'static,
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
        let n = rd.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        dec.push(&buf[..n]);
        while let Some(frame) = dec.next_frame().map_err(invalid_data)? {
            if let Ok(hdr) = BackendOuterHeader::from_bytes(&frame) {
                match hdr.w_a {
                    W_A_HEARTBEAT => {
                        // 原版 M2 `0xda67b9` 收到 `w_a=7` 只清零连接计数器、不回包；
                        // 若在此回送 `w_a=7`，对方 RunGate（`0x49e208`）会再次回送 `w_a=7` 形成乒乓。
                        continue;
                    }
                    W_A_KEEPALIVE => {
                        // 原版 RunGate 每 5s 发 `w_a=4`（`0x49bd73`），M2 置连接标志后由主循环
                        // 清标志并回 `w_a=3`（`0xda679f` → `0xd9f54a..0xd9f581`）。
                        if authed {
                            let _ = tx.send(sync_flag_reset_frame());
                        }
                        continue;
                    }
                    W_A_VERSION_MISMATCH if hdr.word1 == W_A_GATE_VERSION_REPORT_WORD1 => {
                        // RunGate 启动上报日期版本 `arg0`（`0x49dedb`）；M2 `0xda9006` 校验最低版本。
                        match peer.check_gate_version(hdr.arg0) {
                            M2Action::RejectGateVersion { notice_frame } => {
                                let _ = tx.send(notice_frame);
                                // handle_conn 返回即 abort 写任务，留出短暂窗口让通知帧先发出。
                                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                                return Ok(());
                            }
                            _ => continue,
                        }
                    }
                    W_A_CONFIG_SYNC if hdr.body_len == 0 => {
                        // RunGate 启动发空 `w_a=16` 请求配置块（`0x49bd99`），M2 `0xdaa61d` 回配置块。
                        if authed && let Some(block) = sync_block {
                            let _ = tx.send(config_sync_frame(block));
                        }
                        continue;
                    }
                    _ => {}
                }
            }
            match parse_session_message_frame(&frame) {
                Ok(Some(sm)) => {
                    if authed {
                        let gate_slot = sm.session_slot.saturating_sub(1).clamp(0, 999) as u16;
                        hub.routes.lock().unwrap().insert(
                            sm.session_handle,
                            SessionRoute {
                                gate_slot,
                                tx: tx.clone(),
                            },
                        );
                        if !bound_handles.contains(&sm.session_handle) {
                            bound_handles.push(sm.session_handle);
                        }
                        on_message(hub, sm);
                    }
                    continue;
                }
                Ok(None) => {}
                Err(_) => continue,
            }
            // on_password_frame 对非 w_a=12 帧返回 Accept（表示「非口令帧忽略」），
            // 此处必须先按 w_a 过滤，避免无关帧绕过口令认证。
            let is_password = frame
                .get(10..12)
                .map(|b| u16::from_le_bytes([b[0], b[1]]) == W_A_PASSWORD_CHECK)
                .unwrap_or(false);
            if !is_password {
                continue;
            }
            let Ok(action) = peer.on_password_frame(&frame) else {
                continue;
            };
            match action {
                M2Action::Accept => {
                    if !authed && let Some(block) = sync_block {
                        let _ = tx.send(config_sync_frame(block));
                    }
                    authed = true;
                }
                M2Action::RejectGateVersion { notice_frame } => {
                    let _ = tx.send(notice_frame);
                    // handle_conn 返回即 abort 写任务，留出短暂窗口让通知帧先发出。
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    return Ok(());
                }
                M2Action::RejectPassword => return Ok(()),
            }
        }
    }
    Ok(())
}
