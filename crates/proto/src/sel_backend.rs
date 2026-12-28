//! 原版 SelGate → 角色后端（:5100）协议的后端侧编解码与会话视图。
//!
//! 规格：`docs/protocol/selgate.md` §7（证据 `0x481f0c`/`0x483c34`/`0x483d68`/`0x483f88`）。
//! 与 `crate::sel` 的纯裁决器互补：本模块面向「OpenM2 后端服务原版 SelGate」方向，
//! 维护网关上报的 `<conn_id>` 会话集合，并把后端响应封装为网关 `0x481f0c` 可识别的 `%…$` 帧。
//! 仅使用已确证的外层封装与 `sel.rs` 已实测的 ident；不臆造角色正文布局。

use std::collections::BTreeMap;

use crate::error::ProtoError;
use crate::frame::{
    ClientFrame, FRAME_END, FRAME_START, GatewayDownstream, MAX_FRAME_LEN, gateway_parse_downstream,
};
use crate::sel::SelResponse;

/// 后端侧从网关 TCP 流解析出的事件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelUpstream {
    /// `%O<cid>/<ip>/<ip>$`：新客户端建链。
    Open { conn_id: u32, peer_ip: String },
    /// `%A<cid>/#1<内层>!$`：客户端帧（已还原 `#…!` 并解析头/正文）。
    Data { conn_id: u32, frame: ClientFrame },
    /// `%X<cid>$`：客户端断开。
    Close { conn_id: u32 },
}

/// `%…$` 增量切分器（单帧上限对齐 `MAX_FRAME_LEN`；垃圾前缀丢弃，超长段整体丢弃）。
#[derive(Debug, Default)]
pub struct GatewayEnvelopeScanner {
    buf: Vec<u8>,
    overflow: bool,
}

impl GatewayEnvelopeScanner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn feed(&mut self, data: &[u8]) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        for &b in data {
            if b == b'%' {
                self.buf.clear();
                self.buf.push(b);
                self.overflow = false;
                continue;
            }
            if self.buf.is_empty() {
                continue;
            }
            if b == b'$' {
                if !self.overflow {
                    self.buf.push(b);
                    out.push(std::mem::take(&mut self.buf));
                }
                self.buf.clear();
                self.overflow = false;
            } else if !self.overflow {
                self.buf.push(b);
                if self.buf.len() > MAX_FRAME_LEN {
                    self.buf.clear();
                    self.overflow = true;
                }
            }
        }
        out
    }

    pub fn buffered(&self) -> usize {
        self.buf.len()
    }
}

/// 解析单个 `%…$` 上行帧（输入可省 `%`/`$`）；心跳或未知形式返回 None。
pub fn parse_gateway_upstream(wire: &[u8]) -> Result<Option<SelUpstream>, ProtoError> {
    let text = std::str::from_utf8(wire).map_err(|_| ProtoError::InvalidSixbit)?;
    let mut t = text.trim();
    t = t.strip_prefix('%').unwrap_or(t);
    t = t.strip_suffix('$').unwrap_or(t);

    if let Some(rest) = t.strip_prefix('X') {
        if !rest.is_empty()
            && rest.bytes().all(|b| b.is_ascii_digit())
            && let Ok(conn_id) = rest.parse::<u32>()
        {
            return Ok(Some(SelUpstream::Close { conn_id }));
        }
        return Ok(None);
    }
    if let Some(rest) = t.strip_prefix('O') {
        let mut parts = rest.split('/');
        let (Some(cid_s), Some(ip1), Some(_ip2)) = (parts.next(), parts.next(), parts.next())
        else {
            return Ok(None);
        };
        if parts.next().is_some() || cid_s.is_empty() {
            return Ok(None);
        }
        if let Ok(conn_id) = cid_s.parse::<u32>() {
            return Ok(Some(SelUpstream::Open {
                conn_id,
                peer_ip: ip1.to_string(),
            }));
        }
        return Ok(None);
    }
    if let Some(rest) = t.strip_prefix('A') {
        let Some((cid_s, payload)) = rest.split_once("/#1") else {
            return Ok(None);
        };
        if cid_s.is_empty() || !cid_s.bytes().all(|b| b.is_ascii_digit()) {
            return Ok(None);
        }
        let Ok(conn_id) = cid_s.parse::<u32>() else {
            return Ok(None);
        };
        let core = payload.strip_suffix('!').unwrap_or(payload);
        let mut full = Vec::with_capacity(core.len() + 2);
        full.push(FRAME_START);
        full.extend_from_slice(core.as_bytes());
        full.push(FRAME_END);
        let frame = ClientFrame::from_wire(&full)?;
        return Ok(Some(SelUpstream::Data { conn_id, frame }));
    }
    Ok(None)
}

/// 后端 → 网关原样下发客户端帧（`%<cid>/<#…!>$`；网关取 `'/'` 后原样写入客户端）。
pub fn wrap_deliver(conn_id: u32, client_wire: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(client_wire.len() + 24);
    out.extend_from_slice(format!("%{conn_id}/").as_bytes());
    out.extend_from_slice(client_wire);
    out.push(b'$');
    out
}

/// 后端 → 网关踢线帧（`%+-<cid>$`）。
pub fn wrap_kick(conn_id: u32) -> Vec<u8> {
    format!("%+-{conn_id}$").into_bytes()
}

/// 后端 → 网关保活帧（`%+<n>$`，仅刷新后端连接活跃时间）。
pub fn wrap_heartbeat(tick: u32) -> Vec<u8> {
    format!("%+{tick}$").into_bytes()
}

/// 单连接会话摘要（只记录线路层已确证字段）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelBackendSession {
    pub conn_id: u32,
    pub peer_ip: String,
    pub last_active_ms: u64,
    /// 本连接是否已处理过 `CM_QUERYCHR`(100)：实机同连接 100 后 103 不再回包。
    pub query_chr_seen: bool,
}

/// 会话表 + 选角裁决（`SelGatePeer`）的后端侧状态机；纯内存、无 IO，便于回环与实机复用。
#[derive(Debug, Default)]
pub struct SelBackendHub {
    sessions: BTreeMap<u32, SelBackendSession>,
    scanner: GatewayEnvelopeScanner,
}

impl SelBackendHub {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active_count(&self) -> usize {
        self.sessions.len()
    }

    pub fn session(&self, conn_id: u32) -> Option<&SelBackendSession> {
        self.sessions.get(&conn_id)
    }

    /// 喂入后端 TCP 收到的字节流，返回 (该连接的下发字节, 断开后需通知外部清理的 cid 列表)。
    /// 对未知会话的 `Data`/`Close` 幂等忽略；`Open` 重复到达视为重连覆盖。
    pub fn feed(&mut self, data: &[u8], now_ms: u64) -> Result<(Vec<u8>, Vec<u32>), ProtoError> {
        let mut replies = Vec::new();
        let mut closed = Vec::new();
        for env in self.scanner.feed(data) {
            // 单客户端信封畸形只丢弃该帧，避免拖垮同一 SelGate 连接上的其他会话。
            let Ok(Some(up)) = parse_gateway_upstream(&env) else {
                continue;
            };
            match up {
                SelUpstream::Open { conn_id, peer_ip } => {
                    self.sessions.insert(
                        conn_id,
                        SelBackendSession {
                            conn_id,
                            peer_ip,
                            last_active_ms: now_ms,
                            query_chr_seen: false,
                        },
                    );
                }
                SelUpstream::Close { conn_id } => {
                    if self.sessions.remove(&conn_id).is_some() {
                        closed.push(conn_id);
                    }
                }
                SelUpstream::Data { conn_id, frame } => {
                    if let Some(s) = self.sessions.get_mut(&conn_id) {
                        s.last_active_ms = now_ms;
                        // 实机证据（selgate.md §6）：同连接发过 100 后 103 不再回包。
                        if s.query_chr_seen && frame.header.ident == super::sel::CM_SELCHR {
                            continue;
                        }
                        if frame.header.ident == super::sel::CM_QUERYCHR {
                            s.query_chr_seen = true;
                        }
                        let req_wire = frame.to_wire();
                        if let Ok(Some(resp)) = super::sel::SelGatePeer::new().on_request(&req_wire)
                        {
                            replies.extend_from_slice(&wrap_deliver(conn_id, &resp));
                        }
                    }
                }
            }
        }
        Ok((replies, closed))
    }

    /// 主动下发一条已封装响应（供外部选角编排接入时使用）。
    pub fn deliver_response(&self, conn_id: u32, resp: SelResponse) -> Option<Vec<u8>> {
        self.sessions
            .contains_key(&conn_id)
            .then(|| wrap_deliver(conn_id, &resp.to_wire()))
    }

    /// 踢下线（同时移除本地会话记录）。
    pub fn kick(&mut self, conn_id: u32) -> Vec<u8> {
        self.sessions.remove(&conn_id);
        wrap_kick(conn_id)
    }

    /// 超时清理（`timeout_ms` 无上行活跃）：返回对网关的踢线字节（供网关关闭残余客户端）。
    pub fn expire(&mut self, now_ms: u64, timeout_ms: u64) -> Vec<Vec<u8>> {
        let expired: Vec<u32> = self
            .sessions
            .iter()
            .filter(|(_, s)| now_ms.saturating_sub(s.last_active_ms) > timeout_ms)
            .map(|(&cid, _)| cid)
            .collect();
        expired.into_iter().map(|cid| self.kick(cid)).collect()
    }

    /// 校验封包与 `frame::gateway_parse_downstream` 解析语义一致（自洽断言辅助）。
    pub fn is_valid_deliver(wire: &[u8]) -> bool {
        matches!(
            gateway_parse_downstream(wire),
            Some(GatewayDownstream::Deliver { .. })
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sel::SelRequest;

    #[test]
    fn upstream_golden_envelopes_roundtrip() {
        let q = SelRequest::QueryChr(vec![]);
        let mut scanner = GatewayEnvelopeScanner::new();
        let mut stream = b"noise".to_vec();
        stream.extend_from_slice(b"%O8801/10.0.0.7/10.0.0.7$");
        stream.extend_from_slice(&q.to_gateway_wire(8801));
        stream.extend_from_slice(b"%X8801$");
        // 分两块喂入验证跨包重组
        let mid = stream.len() / 2;
        let mut events = Vec::new();
        for env in scanner.feed(&stream[..mid]) {
            events.push(parse_gateway_upstream(&env).unwrap().unwrap());
        }
        for env in scanner.feed(&stream[mid..]) {
            events.push(parse_gateway_upstream(&env).unwrap().unwrap());
        }
        assert_eq!(events.len(), 3);
        assert_eq!(
            events[0],
            SelUpstream::Open {
                conn_id: 8801,
                peer_ip: "10.0.0.7".into()
            }
        );
        assert_eq!(
            events[1],
            SelUpstream::Data {
                conn_id: 8801,
                frame: ClientFrame::from_wire(&q.to_wire()).unwrap()
            }
        );
        assert_eq!(events[2], SelUpstream::Close { conn_id: 8801 });
    }

    #[test]
    fn hub_delivers_golden_selgate_reply_and_kick() {
        let mut hub = SelBackendHub::new();
        let (out, closed) = hub.feed(b"%O7/127.0.0.1/127.0.0.1$", 100).unwrap();
        assert!(out.is_empty() && closed.is_empty());
        let q = SelRequest::QueryChr(vec![]).to_gateway_wire(7);
        let (out, _) = hub.feed(&q, 200).unwrap();
        assert_eq!(out, b"%7/#<<<<<<<<<<<K<\\<<<L<<<<!$".to_vec());
        assert!(SelBackendHub::is_valid_deliver(&out));
        assert_eq!(hub.session(7).unwrap().last_active_ms, 200);
        let kick = hub.kick(7);
        assert_eq!(kick, b"%+-7$".to_vec());
        assert_eq!(hub.active_count(), 0);
    }

    #[test]
    fn timeout_expiry_and_overflow_recovery() {
        let mut hub = SelBackendHub::new();
        hub.feed(b"%O1/1.1.1.1/1.1.1.1$", 0).unwrap();
        let kicks = hub.expire(50_001, 50_000);
        assert_eq!(kicks, vec![b"%+-1$".to_vec()]);

        let mut sc = GatewayEnvelopeScanner::new();
        let mut junk = b"%".to_vec();
        junk.extend(std::iter::repeat_n(b'a', MAX_FRAME_LEN + 5));
        junk.extend_from_slice(b"$%X9$");
        let envs = sc.feed(&junk);
        assert_eq!(envs, vec![b"%X9$".to_vec()]);
    }

    #[test]
    fn malformed_envelope_does_not_drop_other_sessions() {
        let mut hub = SelBackendHub::new();
        hub.feed(b"%O1/1.1.1.1/1.1.1.1$%O2/2.2.2.2/2.2.2.2$", 10)
            .unwrap();
        // cid=2 的内层 `#` 帧头长不足：parse_gateway_upstream 返回 Err，应被跳过。
        let bad = b"%A2/#1xx$";
        let q = SelRequest::QueryChr(vec![]).to_gateway_wire(1);
        let mut stream = bad.to_vec();
        stream.extend_from_slice(&q);
        let (out, closed) = hub.feed(&stream, 20).unwrap();
        assert!(closed.is_empty());
        assert_eq!(
            out,
            wrap_deliver(1, &SelResponse::QueryChr { w_b: 1 }.to_wire())
        );
        assert_eq!(hub.active_count(), 2);
    }

    #[test]
    fn querychr_then_selchr_on_same_conn_is_silent_until_reopen() {
        let mut hub = SelBackendHub::new();
        let (open_out, _) = hub.feed(b"%O7/1.2.3.4/1.2.3.4$", 1).unwrap();
        assert!(open_out.is_empty());
        let q = SelRequest::QueryChr(vec![]).to_gateway_wire(7);
        let s = SelRequest::SelChr(vec![]).to_gateway_wire(7);

        let (r1, _) = hub.feed(&q, 2).unwrap();
        assert_eq!(
            r1,
            wrap_deliver(7, &SelResponse::QueryChr { w_b: 1 }.to_wire())
        );
        let (r2, _) = hub.feed(&s, 3).unwrap();
        assert!(r2.is_empty());

        // 断开重连（重新 %O）后可再次收到 103 响应。
        hub.feed(b"%X7$", 4).unwrap();
        hub.feed(b"%O7/1.2.3.4/1.2.3.4$", 5).unwrap();
        let (r3, _) = hub.feed(&s, 6).unwrap();
        assert_eq!(
            r3,
            wrap_deliver(7, &SelResponse::SelChr { w_b: 0 }.to_wire())
        );
    }
}
