//! openm2-proto：协议编解码与握手（P1-T02）。
//!
//! 规格：docs/protocol/login.md（证据地址见各模块注释）。
//! 模块：sixbit（6-bit 头编码）/ header（16B 消息头）/ frame（定界/扫描/greeting/网关封包）
//! / handshake（模式与状态机）/ sel（SelGate 选角消息族）/ error。
//! P2-T02 加 Lfm2Compat 完整兼容层与 sel/run 协议。

pub mod compat;
pub mod error;
pub mod frame;
pub mod handshake;
pub mod header;
pub mod sel;
pub mod sel_backend;
pub mod sixbit;

pub use compat::{
    BACKEND_HEADER_LEN, BACKEND_MAGIC, BackendFrameDecoder, BackendOuterHeader, CONFIG_SYNC_LEN,
    CompatConfig, DELAYED_CLOSE_DELAY_MS, GateCompatAction, KICK_NOTICE_GBK, KICK_NOTICE_IDENT,
    KICK_NOTICE_W_A, KICK_NOTICE_W_C, Lfm2CompatGatePeer, Lfm2CompatM2Peer, M2Action,
    MIN_LFM2_GATE_VERSION, RUNGATE_SLOT_LIMIT, SessionMessageFrame, SessionOpenFrame,
    W_A_CONFIG_SYNC, W_A_DELAYED_CLOSE, W_A_GATE_VERSION_REPORT_WORD1, W_A_HEARTBEAT,
    W_A_KEEPALIVE, W_A_KICK_OTHER_LOGIN, W_A_PASSWORD_CHECK, W_A_SESSION_CLOSE,
    W_A_SESSION_MESSAGE, W_A_SESSION_OPEN, W_A_SLOT_FIELD_WRITE, W_A_SYNC_FLAG_RESET,
    W_A_VERSION_MISMATCH, client_wire_to_up_frame, config_sync_frame, config_sync_request_frame,
    delayed_close_frame, down_frame_gate_slot, gate_version_report_frame, heartbeat_frame,
    keepalive_frame, kick_notice_client_frame, kick_other_login_frame, parse_password_frame,
    parse_session_close_frame, parse_session_message_frame, parse_session_open_frame,
    password_frame, session_close_frame, session_down_frame, session_message_frame,
    session_open_ack_frame, session_open_frame, session_up_frame, slot_field_write_frame,
    sync_flag_reset_frame, version_mismatch_frame,
};
pub use error::ProtoError;
pub use frame::{
    ClientFrame, FRAME_END, FRAME_START, FrameScanner, GREETING_BYTES, GREETING_CHARS,
    GatewayDownstream, Greeting, MAX_FRAME_LEN, gateway_close, gateway_open,
    gateway_parse_downstream, gateway_unwrap, gateway_wrap,
};
pub use handshake::{HandshakeMode, HandshakeState, VersionCheck};
pub use header::{HEADER_CHARS, HEADER_LEN, MessageHeader};
pub use sel::{
    CM_QUERYCHR, CM_SELCHR, SM_QUERYCHR, SM_QUERYCHR_W_B, SM_SELCHR, SM_SELCHR_W_B, SelGatePeer,
    SelRequest, SelResponse,
};
pub use sel_backend::{
    GatewayEnvelopeScanner, SelBackendHub, SelBackendSession, SelUpstream, parse_gateway_upstream,
    wrap_deliver, wrap_heartbeat, wrap_kick,
};
pub use sixbit::{decode_6bit, decode_header_6bit, encode_6bit, encode_header_6bit};

#[cfg(test)]
mod compat_tests;

/// 将 16 字节消息头封装为完整登录帧 `#<22字符>!`（正文另拼，login.md §3）。
pub fn wrap_header_frame(header16: &[u8; 16]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(24);
    frame.push(FRAME_START);
    frame.extend_from_slice(encode_header_6bit(header16).as_bytes());
    frame.push(FRAME_END);
    frame
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_wrap_has_delimiters_and_22_char_header() {
        let mut header = [0u8; 16];
        // ident=2001(0x7D1) 小端 @8（login.md §6.2）
        header[8] = 0xD1;
        header[9] = 0x07;
        let frame = wrap_header_frame(&header);
        assert_eq!(frame.len(), 24);
        assert_eq!(frame[0], b'#');
        assert_eq!(frame[23], b'!');
        let parsed = ClientFrame::from_wire(&frame).unwrap();
        assert_eq!(parsed.header.ident, 2001);
        assert!(parsed.body.is_empty());
    }
}

/// 属性测试：编解码往返与扫描器分块不变性（P1-T02 验收：proptest）。
#[cfg(test)]
mod proptests {
    use super::*;
    use proptest::prelude::*;

    /// 正文字节域：排除帧终止符 `!`（真实线路正文经编码不含定界符；
    /// Q3 正文编码确认前按原始字节承载，含 `!` 的帧被 from_wire 拒绝）。
    fn body_byte() -> impl Strategy<Value = u8> {
        any::<u8>().prop_filter("no frame delimiter", |b| *b != b'!')
    }

    proptest! {
        #[test]
        fn sixbit_roundtrip_any_bytes(data in proptest::collection::vec(any::<u8>(), 0..256)) {
            let enc = encode_6bit(&data);
            prop_assert!(enc.bytes().all(|c| (0x3C..=0x7B).contains(&c)));
            prop_assert_eq!(decode_6bit(&enc).unwrap(), data);
        }

        #[test]
        fn header_roundtrip_any_fields(
            recog in any::<i32>(), param in any::<i32>(), ident in any::<u16>(),
            w_a in any::<u16>(), w_b in any::<u16>(), w_c in any::<u16>(),
        ) {
            let h = MessageHeader { recog, param, ident, w_a, w_b, w_c };
            prop_assert_eq!(MessageHeader::from_bytes(&h.to_bytes()).unwrap(), h);
            prop_assert_eq!(MessageHeader::decode(&h.encode()).unwrap(), h);
        }

        #[test]
        fn frame_roundtrip_any_body(
            ident in any::<u16>(),
            body in proptest::collection::vec(body_byte(), 0..512),
        ) {
            let f = ClientFrame::new(MessageHeader::new(ident), body);
            let wire = f.to_wire();
            prop_assert_eq!(ClientFrame::from_wire(&wire).unwrap(), f);
        }

        #[test]
        fn scanner_chunking_invariant(
            bodies in proptest::collection::vec(
                proptest::collection::vec(body_byte(), 0..64), 1..8),
            chunk_sizes in proptest::collection::vec(1usize..40, 1..64),
        ) {
            // 任意帧序列按任意分块喂入，切出的帧必须与原始序列一致
            let frames: Vec<Vec<u8>> = bodies.iter().enumerate()
                .map(|(i, b)| ClientFrame::new(MessageHeader::new(i as u16), b.clone()).to_wire())
                .collect();
            let mut blob = Vec::new();
            for f in &frames { blob.extend_from_slice(f); }
            let mut sc = FrameScanner::new();
            let mut got = Vec::new();
            let mut pos = 0;
            let mut ci = 0;
            while pos < blob.len() {
                let n = chunk_sizes[ci % chunk_sizes.len()].min(blob.len() - pos);
                got.extend(sc.feed(&blob[pos..pos + n]));
                pos += n;
                ci += 1;
            }
            prop_assert_eq!(got, frames);
            prop_assert_eq!(sc.buffered(), 0);
        }

        #[test]
        fn greeting_roundtrip_any_key(key in proptest::array::uniform16(any::<u8>()), wave in prop_oneof![Just(0u8), Just(4u8), Just(8u8)]) {
            let g = Greeting::new(key, wave).unwrap();
            let wire = g.to_wire();
            prop_assert_eq!(wire.len(), 27);
            prop_assert!(wire.ends_with("<<<<<"));
            prop_assert_eq!(Greeting::from_wire(&wire).unwrap(), g);
        }
    }
}
