//! RunGate ↔ LFM2 M2 兼容桥接（`0xaa55aa55` 外层 + `w_a=12` 口令 + `w_a=5` 业务帧）。
//!
//! 线格式证据见 `docs/protocol/m2.md` §5：
//! - 上行外层 `arg0(+4)` = 会话句柄，`arg2(+0xc)` = 1-based 槽号，正文 = 16B 原始小端
//!   `MessageHeader` + 负载；RunGate 下行侧使用外层 `word1(+8)` 作为 `<1000` 的网关会话槽索引
//!   （`0x49f1c2`/`0x49f214..0x49f234`）。
//! - 客户端侧仍沿用 `#` + 22 字符 6-bit 头 + 负载 + `!`（`ClientFrame`）。未做实机互通前，
//!   本模块只负责透明字节桥接，不臆造 `ident` 业务语义。

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex};

use openm2_proto::{
    BackendFrameDecoder, BackendOuterHeader, ClientFrame, FrameScanner, GateCompatAction,
    Lfm2CompatGatePeer, MIN_LFM2_GATE_VERSION, W_A_SLOT_FIELD_WRITE, config_sync_request_frame,
    down_frame_gate_slot, gate_version_report_frame, heartbeat_frame, keepalive_frame,
    parse_session_message_frame, password_frame, session_close_frame, session_open_frame,
    session_up_frame,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// RunGate 侧槽索引上限（`0x49f21c cmp $0x3e8`）。
pub const GATE_SLOT_CAP: u16 = 1000;

/// 多客户端共享的槽号/句柄分配表；纯内存、无 I/O，便于独立验证。
#[derive(Debug, Default)]
pub struct SlotTable {
    next_handle: i32,
    by_slot: HashMap<u16, i32>,
}

impl SlotTable {
    pub fn new() -> Self {
        Self {
            next_handle: 1,
            by_slot: HashMap::new(),
        }
    }

    pub fn allocate(&mut self) -> Option<(u16, i32)> {
        let slot = (0..GATE_SLOT_CAP).find(|s| !self.by_slot.contains_key(s))?;
        let handle = self.next_handle;
        self.next_handle = self.next_handle.saturating_add(1);
        self.by_slot.insert(slot, handle);
        Some((slot, handle))
    }

    pub fn release(&mut self, slot: u16) {
        self.by_slot.remove(&slot);
    }

    pub fn handle_of(&self, slot: u16) -> Option<i32> {
        self.by_slot.get(&slot).copied()
    }
}

/// 校验并构造上行 `w_a=5` 帧；槽号超出 RunGate 范围时返回 `None`。
/// `m2_session_slot` 为 M2 经 `w_a=6` 分配的 1-based 槽号；`None`（尚未收到应答）时回退为 `gate_slot + 1`。
pub fn build_upstream_with_slot(
    gate_slot: u16,
    session_handle: i32,
    m2_session_slot: Option<i32>,
    client_wire: &[u8],
) -> Result<Option<Vec<u8>>, openm2_proto::ProtoError> {
    if gate_slot >= GATE_SLOT_CAP {
        return Ok(None);
    }
    let slot_arg = m2_session_slot.unwrap_or(i32::from(gate_slot) + 1);
    let cf = ClientFrame::from_wire(client_wire)?;
    Ok(Some(session_up_frame(
        gate_slot,
        session_handle,
        slot_arg,
        &cf.header,
        &cf.body,
    )))
}

/// 兼容原签名的上行构造（未收到 `w_a=6` 前的默认槽号回退）。
pub fn build_upstream(
    gate_slot: u16,
    session_handle: i32,
    client_wire: &[u8],
) -> Result<Option<Vec<u8>>, openm2_proto::ProtoError> {
    build_upstream_with_slot(gate_slot, session_handle, None, client_wire)
}

/// 从 `w_a=6` 会话登记应答中提取本槽位的 M2 会话槽号；其它帧或槽号不匹配返回 `None`。
pub fn parse_m2_session_slot_for(
    frame: &[u8],
    gate_slot: u16,
    handle: i32,
) -> Result<Option<i32>, openm2_proto::ProtoError> {
    let hdr = BackendOuterHeader::from_bytes(frame)?;
    if hdr.w_a == W_A_SLOT_FIELD_WRITE
        && hdr.word1 == gate_slot
        && hdr.arg0 == handle
        && hdr.body_len == 0
        && hdr.arg2 > 0
    {
        Ok(Some(hdr.arg2))
    } else {
        Ok(None)
    }
}

/// 将下行后端帧还原为发往客户端的 `#…!` 字节；非 `w_a=5` 或槽号越界时返回 `Ok(None)`。
pub fn build_downstream_client_wire(
    backend_frame: &[u8],
) -> Result<Option<(u16, Vec<u8>)>, openm2_proto::ProtoError> {
    let Some(slot) = down_frame_gate_slot(backend_frame)? else {
        return Ok(None);
    };
    if slot >= GATE_SLOT_CAP {
        return Ok(None);
    }
    let Some(msg) = parse_session_message_frame(backend_frame)? else {
        return Ok(None);
    };
    let wire = ClientFrame::new(msg.header, msg.payload).to_wire();
    Ok(Some((slot, wire)))
}

fn invalid_data(e: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e.to_string())
}

/// LFM2 桥接服务配置。
#[derive(Debug, Clone)]
pub struct Lfm2BridgeConfig {
    pub listen: String,
    pub upstream: String,
    pub gate_password: Option<String>,
    /// 启动时向 M2 上报的网关日期版本（`w_a=15, word1=10`），默认 [`MIN_LFM2_GATE_VERSION`] 以通过原版 M2 版本门。
    pub gate_version: i32,
    /// 周期保活帧 `w_a=4` 的发送间隔毫秒数（原版 RunGate 为 5000ms，`0x49bd42`），默认 5000。
    pub keepalive_interval_ms: u64,
}

impl Lfm2BridgeConfig {
    /// 创建带原版 RunGate 默认控制面参数的桥接配置（版本上报 `20250624`、5s `w_a=4` 保活）。
    pub fn new(listen: String, upstream: String, gate_password: Option<String>) -> Self {
        Self {
            listen,
            upstream,
            gate_password,
            gate_version: MIN_LFM2_GATE_VERSION,
            keepalive_interval_ms: 5000,
        }
    }
}

/// 启动桥接服务，返回监听地址；每个客户端连接对应一条到 M2 上游的连接。
pub async fn serve(
    config: Lfm2BridgeConfig,
    slots: Arc<Mutex<SlotTable>>,
) -> io::Result<std::net::SocketAddr> {
    let listener = TcpListener::bind(&config.listen).await?;
    let local = listener.local_addr()?;
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let cfg = config.clone();
            let slots = slots.clone();
            tokio::spawn(async move {
                let _ = handle_client(stream, &cfg, &slots).await;
            });
        }
    });
    Ok(local)
}

async fn handle_client(
    stream: TcpStream,
    cfg: &Lfm2BridgeConfig,
    slots: &Arc<Mutex<SlotTable>>,
) -> io::Result<()> {
    let up = TcpStream::connect(&cfg.upstream).await?;
    let (slot, handle) = slots
        .lock()
        .unwrap()
        .allocate()
        .ok_or_else(|| io::Error::new(io::ErrorKind::ResourceBusy, "no free gate slot"))?;
    let result = run_pipe(stream, up, slot, handle, cfg).await;
    slots.lock().unwrap().release(slot);
    result
}

async fn run_pipe(
    stream: TcpStream,
    up: TcpStream,
    gate_slot: u16,
    handle: i32,
    cfg: &Lfm2BridgeConfig,
) -> io::Result<()> {
    let peer_addr = stream
        .peer_addr()
        .map(|a| a.ip().to_string())
        .unwrap_or_default();
    let (mut cr, mut cw) = stream.into_split();
    let (mut ur, mut uw) = up.into_split();
    if let Some(pw) = cfg.gate_password.as_deref().filter(|p| !p.is_empty()) {
        uw.write_all(&password_frame(pw)).await?;
    }
    // 原版 RunGate 启动/连上 M2 后主动上报日期版本（0x49dedb）并请求配置块（0x49bd99）。
    if cfg.gate_version > 0 {
        uw.write_all(&gate_version_report_frame(cfg.gate_version))
            .await?;
    }
    uw.write_all(&config_sync_request_frame()).await?;
    // 原版 RunGate 客户端接入即向 M2 发 `w_a=1` 登记（`0x49d31a`：`word1`=0-based 槽号、`arg0`=句柄、正文 IP）。
    uw.write_all(&session_open_frame(gate_slot, handle, &peer_addr))
        .await?;
    let mut m2_session_slot: Option<i32> = None;
    let keepalive_period = std::time::Duration::from_millis(cfg.keepalive_interval_ms.max(100));
    let mut keepalive = tokio::time::interval_at(
        tokio::time::Instant::now() + keepalive_period,
        keepalive_period,
    );
    keepalive.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut cbuf = [0u8; 8192];
    let mut ubuf = [0u8; 8192];
    let mut scanner = FrameScanner::new();
    let mut decoder = BackendFrameDecoder::default();
    let compat_peer = Lfm2CompatGatePeer::new(cfg.gate_version);
    let mut client_eof = false;
    let mut up_eof = false;
    loop {
        if client_eof {
            // 单客户端-单上游连接模型：客户端断开后上游 M2 只移除会话、不关闭共享/独立 TCP（`0xda65ca`），
            // 因此必须在此主动结束 run_pipe，由 handle_client 释放 gate_slot 并 drop `up` 关闭上游连接，
            // 否则 up_eof 永不到达会导致槽位与 TCP 永久挂起。
            if !up_eof {
                uw.write_all(&session_close_frame(handle)).await?;
                uw.shutdown().await?;
            }
            return Ok(());
        }
        tokio::select! {
            _ = keepalive.tick(), if !up_eof => {
                uw.write_all(&keepalive_frame()).await?;
            }
            n = cr.read(&mut cbuf), if !client_eof => {
                let n = n?;
                if n == 0 {
                    client_eof = true;
                    continue;
                }
                for wire in scanner.feed(&cbuf[..n]) {
                    if let Some(up_frame) =
                        build_upstream_with_slot(gate_slot, handle, m2_session_slot, &wire)
                            .map_err(invalid_data)?
                    {
                        uw.write_all(&up_frame).await?;
                    }
                }
            }
            n = ur.read(&mut ubuf), if !up_eof => {
                let n = n?;
                if n == 0 {
                    up_eof = true;
                    cw.shutdown().await?;
                    continue;
                }
                decoder.push(&ubuf[..n]);
                while let Some(frame) = decoder.next_frame().map_err(invalid_data)? {
                    if let Some(slot) =
                        parse_m2_session_slot_for(&frame, gate_slot, handle).map_err(invalid_data)?
                    {
                        m2_session_slot = Some(slot);
                    }
                    match compat_peer.on_m2_frame(&frame).map_err(invalid_data)? {
                        GateCompatAction::UpdateRequired { min_version, .. } => {
                            return Err(invalid_data(format!(
                                "M2 requires gate version >= {min_version}"
                            )));
                        }
                        GateCompatAction::Heartbeat if !client_eof => {
                            uw.write_all(&heartbeat_frame()).await?;
                        }
                        GateCompatAction::DelayedClose {
                            gate_slot: dst_slot,
                            handle: dst_handle,
                            ..
                        } if dst_slot == gate_slot && dst_handle == handle => {
                            // 桥接为单客户端-单槽模型（1:1 连接），RunGate 延迟关闭（+0x8c/+0x89）
                            // 在此映射为关闭本客户端连接；句柄不匹配按 0x49e56d..0x49e573 忽略。
                            return Ok(());
                        }
                        GateCompatAction::KickOtherLogin {
                            gate_slot: dst_slot,
                            handle: dst_handle,
                            header,
                            body,
                            ..
                        } if dst_slot == gate_slot => {
                            // 提示在句柄检查前下发（0x49e4a2 先于 0x49e4f3），仅对当前槽位发送。
                            if !client_eof {
                                cw.write_all(&ClientFrame::new(header, body).to_wire())
                                    .await?;
                            }
                            if dst_handle == handle {
                                return Ok(());
                            }
                        }
                        // SlotFieldWrite（槽 +0x10）与 SyncFlagReset 面向完整 RunGate 槽状态机；
                        // 桥接槽位生命周期由 SlotTable 托管，解析确认后无需改动转发字段。
                        _ => {}
                    }
                    if let Some((dst_slot, client_wire)) =
                        build_downstream_client_wire(&frame).map_err(invalid_data)?
                        && dst_slot == gate_slot
                    {
                        cw.write_all(&client_wire).await?;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openm2_proto::{MessageHeader, session_down_frame};

    #[test]
    fn slot_table_and_bridge_roundtrip() {
        let mut t = SlotTable::new();
        let (s0, h0) = t.allocate().unwrap();
        let (s1, h1) = t.allocate().unwrap();
        assert_eq!((s0, s1), (0, 1));
        assert_ne!(h0, h1);

        let wire = ClientFrame::new(MessageHeader::new(2005), b"hi").to_wire();
        let up = build_upstream(s0, h0, &wire).unwrap().unwrap();
        assert!(build_upstream(GATE_SLOT_CAP, h0, &wire).unwrap().is_none());

        let parsed = parse_session_message_frame(&up).unwrap().unwrap();
        assert_eq!(parsed.session_handle, h0);
        assert_eq!(parsed.session_slot, i32::from(s0) + 1);
        let down = session_down_frame(s0, h0, &parsed.header, &parsed.payload);
        let (dst, client_wire) = build_downstream_client_wire(&down).unwrap().unwrap();
        assert_eq!(dst, s0);
        assert_eq!(client_wire, wire);
        t.release(s0);
        assert_eq!(t.allocate().unwrap().0, s0);
    }

    #[test]
    fn m2_heartbeat_produces_gate_heartbeat_reply() {
        let peer = Lfm2CompatGatePeer::new(0);
        assert_eq!(
            peer.on_m2_frame(&heartbeat_frame()).unwrap(),
            GateCompatAction::Heartbeat
        );
        assert_eq!(heartbeat_frame().len(), openm2_proto::BACKEND_HEADER_LEN);
    }

    #[test]
    fn kick_other_login_frame_maps_to_client_notice_wire() {
        let peer = Lfm2CompatGatePeer::new(0);
        let frame = openm2_proto::kick_other_login_frame(3, 42);
        let GateCompatAction::KickOtherLogin {
            gate_slot,
            handle,
            header,
            body,
            ..
        } = peer.on_m2_frame(&frame).unwrap()
        else {
            panic!("expected KickOtherLogin");
        };
        assert_eq!((gate_slot, handle), (3, 42));
        let wire = ClientFrame::new(header, body).to_wire();
        let parsed = ClientFrame::from_wire(&wire).unwrap();
        assert_eq!(parsed.header.ident, openm2_proto::KICK_NOTICE_IDENT);
        assert_eq!(parsed.header.w_a, openm2_proto::KICK_NOTICE_W_A);
        assert_eq!(parsed.body, openm2_proto::KICK_NOTICE_GBK);
    }
}
