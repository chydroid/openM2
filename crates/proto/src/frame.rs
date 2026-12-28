//! 帧定界与网关转发封包（login.md §2/§3.4/§6.2）。
//!
//! - C→S 帧：`#` + 22 字符头 + 可选正文 + `!`；
//! - S→C greeting：无定界，27 字符纯 6-bit（20 字节：16B 随机密钥 + 波动选择子 + 3 零字节）；
//! - 网关→后端数据：`%A<连接号>/#1<22字符头><正文>!$`（SelGate 格式串 `A%d/#1%s!$`@0x483c34，外层拼 `%`）；
//! - 网关→后端建链/断链：`%O<连接号>/<ip>/<ip>$`（`O%d/%s/%s$`@0x483d68）、`%X<连接号>$`（`X%d$`@0x483f88）。

use crate::error::ProtoError;
use crate::header::{HEADER_CHARS, MessageHeader};
use crate::sixbit::{decode_6bit, encode_6bit};

pub const FRAME_START: u8 = b'#';
pub const FRAME_END: u8 = b'!';
/// 网关单帧上限（FUN_004864b0：0 < len < 0x2001）。
pub const MAX_FRAME_LEN: usize = 0x2000;
/// greeting 字符数/字节数（实测确证 §3.4）。
pub const GREETING_CHARS: usize = 27;
pub const GREETING_BYTES: usize = 20;

/// 一条客户端帧（头 + 明文正文；正文编码 Q3 残余，暂按原始字节承载，
/// 因此正文不得含定界符 `!`，否则扫描器会在正文内截断）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientFrame {
    pub header: MessageHeader,
    pub body: Vec<u8>,
}

impl ClientFrame {
    pub fn new(header: MessageHeader, body: impl Into<Vec<u8>>) -> Self {
        Self {
            header,
            body: body.into(),
        }
    }

    /// 封装为 `#<22字符头><正文>!`。
    pub fn to_wire(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(2 + HEADER_CHARS + self.body.len());
        out.push(FRAME_START);
        out.extend_from_slice(self.header.encode().as_bytes());
        out.extend_from_slice(&self.body);
        out.push(FRAME_END);
        out
    }

    /// 解析完整帧（含定界符）。内部长度须 >22 才派发（§2 第 3 步）；
    /// 纯头帧（inner==22）按 greeting 请求等无正文消息接受。
    pub fn from_wire(wire: &[u8]) -> Result<Self, ProtoError> {
        if wire.len() > MAX_FRAME_LEN {
            return Err(ProtoError::FrameTooLarge(wire.len()));
        }
        if wire.len() < 2 + HEADER_CHARS
            || wire[0] != FRAME_START
            || wire[wire.len() - 1] != FRAME_END
        {
            return Err(ProtoError::FrameTooShort(wire.len()));
        }
        let inner = &wire[1..wire.len() - 1];
        let head_text =
            std::str::from_utf8(&inner[..HEADER_CHARS]).map_err(|_| ProtoError::InvalidSixbit)?;
        let header = MessageHeader::decode(head_text)?;
        let body = &inner[HEADER_CHARS..];
        if body.contains(&FRAME_END) {
            return Err(ProtoError::BodyContainsDelimiter);
        }
        Ok(Self {
            header,
            body: body.to_vec(),
        })
    }
}

/// 增量帧切分器：TCP 字节流 → 完整帧（`#…!` 定界，容忍分块/粘包）。
#[derive(Debug, Default)]
pub struct FrameScanner {
    buf: Vec<u8>,
}

impl FrameScanner {
    pub fn new() -> Self {
        Self::default()
    }

    /// 喂入字节，返回本次可切出的完整帧（含定界符原样字节）。
    /// `#` 之前的杂散字节丢弃（对齐网关按定界符提取语义）。
    pub fn feed(&mut self, data: &[u8]) -> Vec<Vec<u8>> {
        self.buf.extend_from_slice(data);
        let mut frames = Vec::new();
        loop {
            let Some(start) = self.buf.iter().position(|&b| b == FRAME_START) else {
                self.buf.clear();
                break;
            };
            if start > 0 {
                self.buf.drain(..start);
            }
            let Some(end_rel) = self.buf[1..].iter().position(|&b| b == FRAME_END) else {
                break;
            };
            let end = end_rel + 1;
            if end + 1 > MAX_FRAME_LEN {
                // 超限帧：丢弃到定界符为止，防内存膨胀
                self.buf.drain(..=end);
                continue;
            }
            frames.push(self.buf[..=end].to_vec());
            self.buf.drain(..=end);
        }
        frames
    }

    /// 当前缓冲字节数（背压/监控用）。
    pub fn buffered(&self) -> usize {
        self.buf.len()
    }
}

/// S→C greeting（§3.4）：16 字节会话密钥 + 波动选择子 + 3 零字节。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Greeting {
    pub key: [u8; 16],
    /// ∈ {0,4,8}（OtherWaveValue=4 / LoginWaveValue=8）。
    pub wave: u8,
}

impl Greeting {
    pub fn new(key: [u8; 16], wave: u8) -> Result<Self, ProtoError> {
        if !matches!(wave, 0 | 4 | 8) {
            return Err(ProtoError::BadGreeting);
        }
        Ok(Self { key, wave })
    }

    /// 编码为 27 字符无定界文本（末 5 字符恒 `<<<<<`）。
    pub fn to_wire(&self) -> String {
        let mut b = [0u8; GREETING_BYTES];
        b[..16].copy_from_slice(&self.key);
        b[16] = self.wave;
        encode_6bit(&b)
    }

    /// 解析 27 字符 greeting；结构非法返回 BadGreeting。
    pub fn from_wire(text: &str) -> Result<Self, ProtoError> {
        if text.len() != GREETING_CHARS {
            return Err(ProtoError::BadGreeting);
        }
        let b = decode_6bit(text).ok_or(ProtoError::InvalidSixbit)?;
        if b.len() != GREETING_BYTES || b[17..20] != [0, 0, 0] {
            return Err(ProtoError::BadGreeting);
        }
        let mut key = [0u8; 16];
        key.copy_from_slice(&b[..16]);
        Self::new(key, b[16])
    }
}

/// 网关→后端数据封包：`%A<conn>/#1<头+正文>!$`（`inner_frame` 可带 `#`/`!` 定界符，内部归一）。
pub fn gateway_wrap(conn_id: u32, inner_frame: &[u8]) -> Vec<u8> {
    let mut core = inner_frame;
    if core.first() == Some(&FRAME_START) {
        core = &core[1..];
    }
    if core.last() == Some(&FRAME_END) {
        core = &core[..core.len() - 1];
    }
    let text = String::from_utf8_lossy(core);
    format!("%A{conn_id}/#1{text}!$").into_bytes()
}

/// 网关→后端建链通知：`%O<conn>/<ip>/<ip>$`。
pub fn gateway_open(conn_id: u32, ip: &str) -> Vec<u8> {
    format!("%O{conn_id}/{ip}/{ip}$").into_bytes()
}

/// 网关→后端断链通知：`%X<conn>$`。
pub fn gateway_close(conn_id: u32) -> Vec<u8> {
    format!("%X{conn_id}$").into_bytes()
}

/// 后端→网关控制帧（SelGate 解析器 `0x481f0c` 证据）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GatewayDownstream {
    /// `%<cid>/<body>$`：`<body>` 为原始字节，由网关原样写入对应客户端连接。
    Deliver { conn_id: u32, body: Vec<u8> },
    /// `%+-<cid>$`：关闭 `<cid>` 对应的客户端会话。
    Kick { conn_id: u32 },
}

/// 解析后端→网关帧；`%+…$`（心跳/刷新活跃时间）及畸形帧返回 None。
pub fn gateway_parse_downstream(wire: &[u8]) -> Option<GatewayDownstream> {
    let mut text = std::str::from_utf8(wire).ok()?.trim();
    text = text.strip_prefix('%').unwrap_or(text);
    text = text.strip_suffix('$').unwrap_or(text);
    if let Some(rest) = text.strip_prefix("+-") {
        let digits = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits == 0 {
            return None;
        }
        let conn_id: u32 = rest[..digits].parse().ok()?;
        return Some(GatewayDownstream::Kick { conn_id });
    }
    if text.starts_with('+') {
        return None;
    }
    let (conn, body) = text.split_once('/')?;
    let key_len = conn.bytes().take_while(|b| b.is_ascii_digit()).count();
    if key_len == 0 {
        return None;
    }
    let conn_id: u32 = conn[..key_len].parse().ok()?;
    Some(GatewayDownstream::Deliver {
        conn_id,
        body: body.as_bytes().to_vec(),
    })
}

/// 解析网关链路数据帧（`%A<cid>/#1…!$` 或后端下发 `%<cid>/#…!$`，输入可省 `%`/`$`），
/// 返回 (conn_id, 不含 `#`/`!` 定界符的内层负载)。非数据帧（如 `%O…$`/`%X…$`/踢线）返回 None。
pub fn gateway_unwrap(wire: &[u8]) -> Option<(u32, Vec<u8>)> {
    let text = std::str::from_utf8(wire).ok()?.trim();
    let text = text.strip_prefix('%').unwrap_or(text);
    let text = text.strip_suffix('$').unwrap_or(text);
    if let Some(rest) = text.strip_prefix('A') {
        let (conn, payload) = rest.split_once("/#1")?;
        let conn_id: u32 = conn.parse().ok()?;
        let payload = payload.strip_suffix('!').unwrap_or(payload);
        return Some((conn_id, payload.as_bytes().to_vec()));
    }
    match gateway_parse_downstream(text.as_bytes())? {
        GatewayDownstream::Deliver { conn_id, body } => {
            let s = std::str::from_utf8(&body).ok()?;
            let frame = s.strip_prefix('#')?;
            let frame = frame.strip_suffix('!').unwrap_or(frame);
            Some((conn_id, frame.as_bytes().to_vec()))
        }
        GatewayDownstream::Kick { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_frame() -> ClientFrame {
        ClientFrame::new(MessageHeader::new(2001), b"")
    }

    #[test]
    fn frame_wire_roundtrip() {
        let f = ClientFrame::new(
            MessageHeader {
                recog: 42,
                param: 0,
                ident: 2000,
                w_a: 1,
                w_b: 0,
                w_c: 0,
            },
            b"body-data".to_vec(),
        );
        let wire = f.to_wire();
        assert_eq!(wire[0], b'#');
        assert_eq!(*wire.last().unwrap(), b'!');
        assert_eq!(ClientFrame::from_wire(&wire).unwrap(), f);
    }

    #[test]
    fn frame_rejects_bad_wire() {
        assert!(ClientFrame::from_wire(b"#short!").is_err());
        let mut bad = sample_frame().to_wire();
        bad[0] = b'X';
        assert!(ClientFrame::from_wire(&bad).is_err());
        let huge = vec![b'#'; MAX_FRAME_LEN + 1];
        assert_eq!(
            ClientFrame::from_wire(&huge),
            Err(ProtoError::FrameTooLarge(MAX_FRAME_LEN + 1))
        );
    }

    #[test]
    fn frame_rejects_delimiter_in_body() {
        let mut wire = sample_frame().to_wire();
        wire.insert(wire.len() - 1, b'!');
        assert_eq!(
            ClientFrame::from_wire(&wire),
            Err(ProtoError::BodyContainsDelimiter)
        );
    }

    #[test]
    fn scanner_handles_split_and_coalesced() {
        let f1 = sample_frame().to_wire();
        let f2 = ClientFrame::new(MessageHeader::new(2000), b"x").to_wire();
        let mut sc = FrameScanner::new();
        // 逐字节喂入 f1
        let mut got = Vec::new();
        for &b in &f1 {
            got.extend(sc.feed(&[b]));
        }
        assert_eq!(got, vec![f1.clone()]);
        // 粘包 + 前导杂散字节
        let mut blob = b"junk".to_vec();
        blob.extend_from_slice(&f1);
        blob.extend_from_slice(&f2);
        let frames = sc.feed(&blob);
        assert_eq!(frames, vec![f1, f2]);
        assert_eq!(sc.buffered(), 0);
    }

    #[test]
    fn scanner_partial_waits() {
        let f = sample_frame().to_wire();
        let mut sc = FrameScanner::new();
        assert!(sc.feed(&f[..10]).is_empty());
        assert_eq!(sc.buffered(), 10);
        assert_eq!(sc.feed(&f[10..]), vec![f]);
    }

    #[test]
    fn greeting_roundtrip_and_zero_tail() {
        let key: [u8; 16] = std::array::from_fn(|i| (i * 17) as u8);
        let g = Greeting::new(key, 4).unwrap();
        let wire = g.to_wire();
        assert_eq!(wire.len(), GREETING_CHARS);
        assert!(wire.ends_with("<<<<<"));
        assert_eq!(Greeting::from_wire(&wire).unwrap(), g);
    }

    #[test]
    fn greeting_rejects_bad_structure() {
        assert!(Greeting::new([0; 16], 5).is_err());
        assert!(Greeting::from_wire("<<<").is_err());
        // 非零尾
        let mut b = [0u8; GREETING_BYTES];
        b[19] = 1;
        assert!(Greeting::from_wire(&encode_6bit(&b)).is_err());
    }

    #[test]
    fn gateway_wrap_format_matches_evidence() {
        let inner = sample_frame().to_wire();
        let wrapped = gateway_wrap(7, &inner);
        let text = std::str::from_utf8(&wrapped).unwrap();
        assert!(text.starts_with("%A7/#1"));
        assert!(text.ends_with("!$"));
        let (conn, back) = gateway_unwrap(&wrapped).unwrap();
        assert_eq!(conn, 7);
        assert_eq!(back, inner[1..inner.len() - 1].to_vec());
        assert!(gateway_unwrap(b"garbage").is_none());
    }

    #[test]
    fn gateway_downstream_delivery_kick_and_heartbeat() {
        // SelGate 0x481f0c：正文跳过 '/' 后原样下发给客户端（保留 '#'/'!'）。
        assert_eq!(
            gateway_parse_downstream(b"%12/#abc!$"),
            Some(GatewayDownstream::Deliver {
                conn_id: 12,
                body: b"#abc!".to_vec(),
            })
        );
        assert_eq!(gateway_parse_downstream(b"%-3$"), None);
        assert_eq!(
            gateway_parse_downstream(b"%+-42$"),
            Some(GatewayDownstream::Kick { conn_id: 42 })
        );
        assert_eq!(gateway_unwrap(b"%+-42$"), None);
        assert_eq!(gateway_parse_downstream(b"%+123$"), None);
    }
}
