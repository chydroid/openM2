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
    W_A_HEARTBEAT, W_A_KEEPALIVE, W_A_PASSWORD_CHECK, W_A_SESSION_OPEN, W_A_VERSION_MISMATCH,
    config_sync_frame, delayed_close_frame, parse_session_close_frame, parse_session_message_frame,
    parse_session_open_frame, session_down_frame, session_open_ack_frame, sync_flag_reset_frame,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

/// 后端监听配置（口令值只来自外部配置，不内置出厂值）。
#[derive(Debug, Clone)]
pub struct Lfm2BackendConfig {
    pub gate_password: Option<String>,
    /// 下发给 RunGate 的 44 字节配置同步块（`w_a=16`）。
    /// 收到显式空 `w_a=16` 请求时若为 `None` 回退全零块（原版 `N=0` 空配置，`0xda5f70`）；
    /// 口令认证通过时的主动预推送仍需 `Some`（原版口令认证本身不推送配置块）。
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
    /// M2 为会话分配的 1-based 会话槽号（对应 `w_a=6` 的 `arg2`）。
    m2_session_slot: i32,
    tx: mpsc::UnboundedSender<Vec<u8>>,
}

/// 为 `w_a=1` 会话分配 1-based M2 会话槽号：在全局路由表已占用的槽号之外递增，
/// 保证同一共享后端的跨连接槽号不冲突。
fn next_free_m2_slot(routes: &HashMap<i32, SessionRoute>) -> i32 {
    let mut n: i32 = 1;
    while routes.values().any(|r| r.m2_session_slot == n) {
        n += 1;
    }
    n
}

/// 从路由表移除本连接拥有的指定句柄（仅当路由仍指向本连接的 `tx` 通道）。
fn remove_handles_for_conn(
    routes: &mut HashMap<i32, SessionRoute>,
    handles: &[i32],
    tx: &mpsc::UnboundedSender<Vec<u8>>,
) {
    for h in handles {
        remove_owned_route(routes, *h, tx);
    }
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

    /// 仅测试用：直接登记一条会话路由（真实路径由连接处理器在认证后登记）。
    #[cfg(test)]
    pub(crate) fn register_route_for_test(
        &self,
        session_handle: i32,
        gate_slot: u16,
        tx: mpsc::UnboundedSender<Vec<u8>>,
    ) {
        self.routes.lock().unwrap().insert(
            session_handle,
            SessionRoute {
                gate_slot,
                m2_session_slot: 1,
                tx,
            },
        );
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

    /// 向指定会话句柄下发原版 `w_a=2` 槽位延迟关闭帧（`delayed_close_frame`）。
    ///
    /// 与 RunGate 分派表项 2（`0x49e524`）及 OpenM2 桥接 `DelayedClose` 对齐：
    /// `word1 = gate_slot`、`arg0 = session_handle`、空正文。路由暂保留，待客户端断开、
    /// RunGate 上行 `w_a=2` 断链上报时再移除路由并触发断连回调（与 `0xda65ca` 对称）。
    pub fn close_session(&self, session_handle: i32) -> bool {
        let route = self
            .routes
            .lock()
            .unwrap()
            .get(&session_handle)
            .map(|r| (r.gate_slot, r.tx.clone()));
        if let Some((gate_slot, tx)) = route {
            return tx
                .send(delayed_close_frame(gate_slot, session_handle))
                .is_ok();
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
    serve_with_all(cfg, bind, on_message, |_| {}, |_, _| {}).await
}

/// 同 [`serve`]，额外在 `w_a=1` 会话登记时回调 `on_session_open`（用于自动绑定引擎实体）。
pub async fn serve_with_session_open<F, O>(
    cfg: Lfm2BackendConfig,
    bind: &str,
    on_message: F,
    on_session_open: O,
) -> io::Result<(std::net::SocketAddr, BackendHub)>
where
    F: Fn(&BackendHub, SessionMessageFrame) + Send + Sync + 'static,
    O: Fn(i32, u16) + Send + Sync + 'static,
{
    serve_with_all(cfg, bind, on_message, |_| {}, on_session_open).await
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
    serve_with_all(cfg, bind, on_message, on_disconnect, |_, _| {}).await
}

/// 完整回调监听入口：`on_message` 处理 `w_a=5` 业务消息，`on_disconnect` 通知断链，
/// `on_session_open` 在 `w_a=1` 会话登记确认后回调 `(session_handle, gate_slot)`。
pub async fn serve_with_all<F, D, O>(
    cfg: Lfm2BackendConfig,
    bind: &str,
    on_message: F,
    on_disconnect: D,
    on_session_open: O,
) -> io::Result<(std::net::SocketAddr, BackendHub)>
where
    F: Fn(&BackendHub, SessionMessageFrame) + Send + Sync + 'static,
    D: Fn(&[i32]) + Send + Sync + 'static,
    O: Fn(i32, u16) + Send + Sync + 'static,
{
    let listener = TcpListener::bind(bind).await?;
    let local = listener.local_addr()?;
    let peer = Arc::new(cfg.peer());
    let sync_block = Arc::new(cfg.config_sync_block);
    let hub = BackendHub::default();
    let cb = Arc::new(on_message);
    let dc = Arc::new(on_disconnect);
    let so = Arc::new(on_session_open);
    let accept_hub = hub.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let p = peer.clone();
            let cb = cb.clone();
            let dc = dc.clone();
            let so = so.clone();
            let h = accept_hub.clone();
            let sb = sync_block.clone();
            tokio::spawn(async move {
                let _ = handle_conn(stream, p, h, cb, dc, so, sb).await;
            });
        }
    });
    Ok((local, hub))
}

async fn handle_conn<F, D, O>(
    stream: TcpStream,
    peer: Arc<Lfm2CompatM2Peer>,
    hub: BackendHub,
    on_message: Arc<F>,
    on_disconnect: Arc<D>,
    on_session_open: Arc<O>,
    sync_block: Arc<Option<[u8; CONFIG_SYNC_LEN]>>,
) -> io::Result<()>
where
    F: Fn(&BackendHub, SessionMessageFrame) + Send + Sync + 'static,
    D: Fn(&[i32]) + Send + Sync + 'static,
    O: Fn(i32, u16) + Send + Sync + 'static,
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
        (&on_disconnect, &on_session_open, &sync_block),
        &mut bound_handles,
    )
    .await;
    let mut disconnected = Vec::new();
    {
        let mut routes = hub.routes.lock().unwrap();
        for h in &bound_handles {
            if routes.get(h).is_some_and(|r| r.tx.same_channel(&tx)) {
                routes.remove(h);
                disconnected.push(*h);
            }
        }
    }
    // 已被其它连接接管的路由不属于本连接，不能误触发其会话解绑/Leave。
    on_disconnect(&disconnected);
    writer.abort();
    result
}

async fn run_reader<F, D, O>(
    rd: &mut tokio::net::tcp::OwnedReadHalf,
    tx: &mpsc::UnboundedSender<Vec<u8>>,
    peer: &Lfm2CompatM2Peer,
    hub: &BackendHub,
    on_message: &Arc<F>,
    extra: (&Arc<D>, &Arc<O>, &Option<[u8; CONFIG_SYNC_LEN]>),
    bound_handles: &mut Vec<i32>,
) -> io::Result<()>
where
    F: Fn(&BackendHub, SessionMessageFrame) + Send + Sync + 'static,
    D: Fn(&[i32]) + Send + Sync + 'static,
    O: Fn(i32, u16) + Send + Sync + 'static,
{
    let (on_disconnect, on_session_open, sync_block) = extra;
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
                        // RunGate 启动发空 `w_a=16` 请求配置块（`0x49bd99`），M2 `0xdaa61d` 无条件回配置块。
                        // 未显式配置时回 44B 全零块（原版全局配置块计数 N=0，RunGate 0x4d6d70 初值全零）。
                        if authed {
                            let block = sync_block.unwrap_or([0u8; CONFIG_SYNC_LEN]);
                            let _ = tx.send(config_sync_frame(&block));
                        }
                        continue;
                    }
                    W_A_SESSION_OPEN if authed => {
                        // RunGate `0x49d31a` 客户端接入登记：M2 `0xda64ca` 建会话并经 `0xda5ea0` 回 `w_a=6`。
                        if let Ok(Some(op)) = parse_session_open_frame(&frame)
                            && op.gate_slot < 1000
                        {
                            let m2_slot = {
                                let mut routes = hub.routes.lock().unwrap();
                                let slot = next_free_m2_slot(&routes);
                                routes.insert(
                                    op.session_handle,
                                    SessionRoute {
                                        gate_slot: op.gate_slot,
                                        m2_session_slot: slot,
                                        tx: tx.clone(),
                                    },
                                );
                                slot
                            };
                            if !bound_handles.contains(&op.session_handle) {
                                bound_handles.push(op.session_handle);
                            }
                            let _ = tx.send(session_open_ack_frame(
                                op.gate_slot,
                                op.session_handle,
                                m2_slot,
                            ));
                            on_session_open(op.session_handle, op.gate_slot);
                        }
                        continue;
                    }
                    _ => {}
                }
            }
            if authed && let Ok(Some(close_handle)) = parse_session_close_frame(&frame) {
                // M2 `0xda65ca`（w_a=2）：只按句柄移除会话，不关闭网关共享 TCP 连接。
                // 单连接单会话模型下，把断链通知交给 CmSessionBridge 触发 Leave 清理实体绑定。
                let owned = {
                    let mut routes = hub.routes.lock().unwrap();
                    let exists = routes
                        .get(&close_handle)
                        .is_some_and(|r| r.tx.same_channel(tx));
                    if exists {
                        remove_handles_for_conn(&mut routes, &[close_handle], tx);
                    }
                    exists
                };
                if owned {
                    if let Some(pos) = bound_handles.iter().position(|h| *h == close_handle) {
                        bound_handles.remove(pos);
                    }
                    on_disconnect(std::slice::from_ref(&close_handle));
                }
                continue;
            }
            match parse_session_message_frame(&frame) {
                Ok(Some(sm)) => {
                    if authed {
                        // 原版 `0xda6892..0xda696b`：已登记会话只用 `arg0`/`arg2` 定位槽位，
                        // 会话登记的网关槽号（`gate_slot`）与 M2 槽号不会被 `w_a=5` 头字段改写。
                        // 对未走 `w_a=1` 的旧式上行 `w_a=5` 仍保留首次建回退路由兼容。
                        {
                            let mut routes = hub.routes.lock().unwrap();
                            if !routes
                                .get(&sm.session_handle)
                                .is_some_and(|r| r.tx.same_channel(tx))
                            {
                                remove_owned_route(&mut routes, sm.session_handle, tx);
                                routes.insert(
                                    sm.session_handle,
                                    SessionRoute {
                                        gate_slot: sm.gate_slot,
                                        m2_session_slot: sm.session_slot.max(1),
                                        tx: tx.clone(),
                                    },
                                );
                            }
                        }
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
