//! F5.1 / P2-T02：Lfm2Compat 双向版本与口令握手验收测试（`proto::compat_tests`）。

use super::*;
use crate::compat::{
    BACKEND_HEADER_LEN, BACKEND_MAGIC, BackendFrameDecoder, CONFIG_SYNC_LEN, W_A_CONFIG_SYNC,
    W_A_HEARTBEAT, W_A_PASSWORD_CHECK, config_sync_frame, heartbeat_frame, parse_password_frame,
    password_frame, version_mismatch_frame,
};
use crate::handshake::client_password_ok;
use crate::{
    MessageHeader, W_A_SESSION_MESSAGE, parse_session_message_frame, session_message_frame,
};

#[test]
fn session_message_frame_layout_and_parse() {
    let hdr = MessageHeader {
        recog: 0x11223344,
        param: 0x55667788,
        ident: 2005,
        w_a: 3,
        w_b: 4,
        w_c: 5,
    };
    let f = session_message_frame(777, 2, &hdr, b"abc");
    assert_eq!(f.len(), BACKEND_HEADER_LEN + 16 + 3);
    assert_eq!(
        u16::from_le_bytes(f[10..12].try_into().unwrap()),
        W_A_SESSION_MESSAGE
    );
    assert_eq!(i32::from_le_bytes(f[4..8].try_into().unwrap()), 777);
    assert_eq!(i32::from_le_bytes(f[12..16].try_into().unwrap()), 2);
    assert_eq!(i32::from_le_bytes(f[16..20].try_into().unwrap()), 19);
    // 正文 +0x14 起即原始 16B 小端消息头，+0x1c 处为 ident
    assert_eq!(&f[20..28], &hdr.to_bytes()[..8]);
    assert_eq!(&f[20 + 8..20 + 10], &2005u16.to_le_bytes());
    let parsed = parse_session_message_frame(&f).unwrap().unwrap();
    assert_eq!(parsed.session_handle, 777);
    assert_eq!(parsed.session_slot, 2);
    assert_eq!(parsed.header, hdr);
    assert_eq!(parsed.payload, b"abc");

    let other = password_frame("pw");
    assert!(parse_session_message_frame(&other).unwrap().is_none());
    let mut short = session_message_frame(1, 1, &MessageHeader::default(), &[0u8; 4]);
    short[16..20].copy_from_slice(&4i32.to_le_bytes());
    short.truncate(BACKEND_HEADER_LEN + 4);
    assert!(parse_session_message_frame(&short).is_err());
}

#[test]
fn gate_control_subtypes_parse_and_bounds() {
    use crate::compat::{
        DELAYED_CLOSE_DELAY_MS, GateCompatAction, KICK_NOTICE_GBK, KICK_NOTICE_IDENT,
        KICK_NOTICE_W_A, KICK_NOTICE_W_C, RUNGATE_SLOT_LIMIT, delayed_close_frame,
        kick_notice_client_frame, kick_other_login_frame, slot_field_write_frame,
        sync_flag_reset_frame,
    };

    let peer = Lfm2CompatGatePeer::new(0);
    let close_frame = delayed_close_frame(7, 1234);
    assert_eq!(
        peer.on_m2_frame(&close_frame).unwrap(),
        GateCompatAction::DelayedClose {
            gate_slot: 7,
            handle: 1234,
            delay_ms: DELAYED_CLOSE_DELAY_MS,
        }
    );
    // 原版 M2 封装 0xdaaa50/0xdaaac0：arg0=句柄、word1=网关槽号、arg2=网关槽号、body_len=0
    let close_hdr = crate::BackendOuterHeader::from_bytes(&close_frame).unwrap();
    assert_eq!(
        (
            close_hdr.arg0,
            close_hdr.word1,
            close_hdr.arg2,
            close_hdr.body_len
        ),
        (1234, 7, 7, 0)
    );
    assert_eq!(close_frame.len(), crate::BACKEND_HEADER_LEN);
    let kick_frame = kick_other_login_frame(7, 1234);
    let kick_hdr = crate::BackendOuterHeader::from_bytes(&kick_frame).unwrap();
    assert_eq!((kick_hdr.word1, kick_hdr.arg2), (7, 7));
    assert_eq!(
        peer.on_m2_frame(&sync_flag_reset_frame()).unwrap(),
        GateCompatAction::SyncFlagReset
    );
    assert_eq!(
        peer.on_m2_frame(&slot_field_write_frame(9, 88, 0x1122_3344))
            .unwrap(),
        GateCompatAction::SlotFieldWrite {
            gate_slot: 9,
            handle: 88,
            value: 0x1122_3344,
        }
    );
    match peer.on_m2_frame(&kick_other_login_frame(10, 99)).unwrap() {
        GateCompatAction::KickOtherLogin {
            gate_slot,
            handle,
            header,
            body,
            delay_ms,
        } => {
            assert_eq!((gate_slot, handle), (10, 99));
            assert_eq!(delay_ms, DELAYED_CLOSE_DELAY_MS);
            assert_eq!(
                (
                    header.recog,
                    header.param,
                    header.ident,
                    header.w_a,
                    header.w_b,
                    header.w_c
                ),
                (0, 0, KICK_NOTICE_IDENT, KICK_NOTICE_W_A, 0, KICK_NOTICE_W_C)
            );
            assert_eq!(body, KICK_NOTICE_GBK);
            assert_eq!(kick_notice_client_frame().body, body);
        }
        other => panic!("expected KickOtherLogin, got {other:?}"),
    }

    // 槽界 >=1000 的帧按分派守卫忽略（0x49e1c6 / 0x49e535 / 0x49e4b8）
    for f in [
        delayed_close_frame(RUNGATE_SLOT_LIMIT, 1),
        slot_field_write_frame(RUNGATE_SLOT_LIMIT, 1, 1),
        kick_other_login_frame(RUNGATE_SLOT_LIMIT, 1),
    ] {
        assert_eq!(peer.on_m2_frame(&f).unwrap(), GateCompatAction::Ignore);
    }
}

fn m2_peer(pw: Option<&str>) -> Lfm2CompatM2Peer {
    Lfm2CompatM2Peer::new(CompatConfig {
        min_gate_version: 20100705,
        gate_password: pw.map(str::to_owned),
    })
}

#[test]
fn compat_password_ok_and_reject() {
    let gate = Lfm2CompatGatePeer::new(20100705);
    let peer = m2_peer(Some("cfg-secret"));
    assert_eq!(
        peer.on_password_frame(&gate.password_request("cfg-secret"))
            .unwrap(),
        M2Action::Accept
    );
    assert_eq!(
        peer.on_password_frame(&gate.password_request("wrong"))
            .unwrap(),
        M2Action::RejectPassword
    );
    // 不配置或空串口令 = 不校验；绝不内置出厂口令
    for cfg in [None, Some("")] {
        let open_pw = m2_peer(cfg);
        assert_eq!(
            open_pw
                .on_password_frame(&gate.password_request("anything"))
                .unwrap(),
            M2Action::Accept
        );
    }
}

#[test]
fn compat_password_frame_layout_and_param_guard() {
    let f = password_frame("abc");
    assert_eq!(f.len(), 20 + 16 + 4);
    assert_eq!(
        u32::from_le_bytes(f[0..4].try_into().unwrap()),
        BACKEND_MAGIC
    );
    let hdr = BackendOuterHeader::from_bytes(&f).unwrap();
    assert_eq!(hdr.w_a, W_A_PASSWORD_CHECK);
    assert_eq!(hdr.body_len, 20); // 0x10 + 3 + 1，满足 body_len > 0x10（VA 0x49e5a4）
    assert_eq!(hdr.arg0, 19); // 0x10 + 口令字节数
    assert_eq!(&f[20..36], &[0u8; 16]);
    assert_eq!(&f[36..], b"abc\0");
    assert_eq!(parse_password_frame(&f).unwrap(), "abc");

    // body_len <= 16 被 0x49e5a4 拒绝
    let mut bad = f.clone();
    bad[16..20].copy_from_slice(&16i32.to_le_bytes());
    assert!(parse_password_frame(&bad).is_err());

    // 非魔数首 dword 直接报错
    let mut bad_magic = f.clone();
    bad_magic[0] ^= 0xff;
    assert!(BackendOuterHeader::from_bytes(&bad_magic).is_err());
}

#[test]
fn compat_bidirectional_version_mismatch_notice() {
    let m2 = m2_peer(None);
    let gate_old = Lfm2CompatGatePeer::new(20100000);
    let gate_new = Lfm2CompatGatePeer::new(20100705);

    // 低版本网关 → M2 下发不配套帧，RunGate 解析出最低版本与提示文案
    let action = m2.check_gate_version(gate_old.gate_version());
    let M2Action::RejectGateVersion { notice_frame } = action else {
        panic!("expected version reject");
    };
    assert_eq!(
        gate_old.on_m2_frame(&notice_frame).unwrap(),
        GateCompatAction::UpdateRequired {
            min_version: 20100705,
            message: "!!!!!!!网关与M2不配套，请更新网关到 20100705 及以上版本!!!!!!!".to_string(),
        }
    );

    // 达到最低版本边界：通过
    assert_eq!(
        m2.check_gate_version(gate_new.gate_version()),
        M2Action::Accept
    );
}

#[test]
fn compat_heartbeat_wa7_frame_and_dispatch() {
    let frame = heartbeat_frame();
    assert_eq!(frame.len(), BACKEND_HEADER_LEN);
    let hdr = BackendOuterHeader::from_bytes(&frame).unwrap();
    assert_eq!(hdr.w_a, W_A_HEARTBEAT);
    assert_eq!(hdr.body_len, 0);
    assert_eq!(hdr.word1, 0);
    let gate = Lfm2CompatGatePeer::new(20100705);
    assert_eq!(
        gate.on_m2_frame(&frame).unwrap(),
        GateCompatAction::Heartbeat
    );
}

#[test]
fn compat_config_sync_len_guard() {
    let mut sync = [0u8; CONFIG_SYNC_LEN];
    sync[0] = 7;
    let frame = config_sync_frame(&sync);
    let hdr = BackendOuterHeader::from_bytes(&frame).unwrap();
    assert_eq!(hdr.w_a, W_A_CONFIG_SYNC);
    assert_eq!(hdr.body_len, -(CONFIG_SYNC_LEN as i32)); // 负长度标记（0x49e5e3）
    let gate = Lfm2CompatGatePeer::new(20100705);
    assert_eq!(
        gate.on_m2_frame(&frame).unwrap(),
        GateCompatAction::ConfigSync(sync)
    );
    // 正长度（非负标记）不进入配置同步分支
    let pos_frame = make_pos_config_frame(&sync);
    assert_eq!(
        gate.on_m2_frame(&pos_frame).unwrap(),
        GateCompatAction::Ignore
    );
    assert!(Lfm2CompatM2Peer::check_config_sync(&[0u8; CONFIG_SYNC_LEN - 1]).is_err());
}

fn make_pos_config_frame(body: &[u8]) -> Vec<u8> {
    let hdr = BackendOuterHeader {
        w_a: W_A_CONFIG_SYNC,
        body_len: body.len() as i32,
        ..Default::default()
    };
    let mut v = hdr.to_bytes().to_vec();
    v.extend_from_slice(body);
    v
}

#[test]
fn backend_stream_decoder_resync_and_partial() {
    let mut dec = BackendFrameDecoder::default();
    let f1 = password_frame("one");
    let f2 = version_mismatch_frame(20100705);
    let fh2 = BackendOuterHeader::from_bytes(&f2).unwrap();
    assert_eq!(fh2.word1, W_A_GATE_VERSION_REPORT_WORD1);
    assert_eq!(fh2.arg0, 20100705);
    let f3 = config_sync_frame(&[0u8; CONFIG_SYNC_LEN]);
    // 前缀噪声 + 半包 + 粘包
    dec.push(b"\x00\x01garbage");
    dec.push(&f1[..7]);
    assert!(dec.next_frame().unwrap().is_none());
    dec.push(&f1[7..]);
    dec.push(&f2);
    dec.push(&f3[..BACKEND_HEADER_LEN - 1]);
    assert_eq!(dec.next_frame().unwrap().unwrap(), f1);
    assert_eq!(dec.next_frame().unwrap().unwrap(), f2);
    assert!(dec.next_frame().unwrap().is_none());
    dec.push(&f3[BACKEND_HEADER_LEN - 1..]);
    assert_eq!(dec.next_frame().unwrap().unwrap(), f3);
    assert!(dec.next_frame().unwrap().is_none());
}

#[test]
fn compat_native_control_frames_layout() {
    let ka = keepalive_frame();
    let hdr = BackendOuterHeader::from_bytes(&ka).unwrap();
    assert_eq!(hdr.w_a, W_A_KEEPALIVE);
    assert_eq!((hdr.arg0, hdr.word1, hdr.arg2, hdr.body_len), (0, 0, 0, 0));
    assert_eq!(ka.len(), BACKEND_HEADER_LEN);

    let ver = gate_version_report_frame(MIN_LFM2_GATE_VERSION);
    let vh = BackendOuterHeader::from_bytes(&ver).unwrap();
    assert_eq!(vh.w_a, W_A_VERSION_MISMATCH);
    assert_eq!(vh.word1, W_A_GATE_VERSION_REPORT_WORD1);
    assert_eq!(vh.arg0, MIN_LFM2_GATE_VERSION);
    assert_eq!(MIN_LFM2_GATE_VERSION, 20_250_624);

    let req = config_sync_request_frame();
    let rh = BackendOuterHeader::from_bytes(&req).unwrap();
    assert_eq!(rh.w_a, W_A_CONFIG_SYNC);
    assert_eq!(rh.body_len, 0);

    // RunGate 收到版本上报帧（无 word1=10 限制）会按 w_a=15 版本不配套处理；M2 侧按 word1=10 区分上报。
    let gate = Lfm2CompatGatePeer::new(MIN_LFM2_GATE_VERSION);
    assert!(matches!(
        gate.on_m2_frame(&version_mismatch_frame(MIN_LFM2_GATE_VERSION)).unwrap(),
        GateCompatAction::UpdateRequired { min_version, .. } if min_version == MIN_LFM2_GATE_VERSION
    ));
}

#[test]
fn compat_client_password_helper_consistency() {
    assert!(client_password_ok(None, "x"));
    assert!(!client_password_ok(Some("a"), "b"));
}

#[cfg(test)]
mod proptests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn compat_password_roundtrip(
            pw in "[a-zA-Z0-9]{1,64}",
            configured in proptest::option::of("[a-zA-Z0-9]{1,32}")
        ) {
            let m2 = m2_peer(configured.as_deref());
            let gate = Lfm2CompatGatePeer::new(20100705);
            let expect_ok = client_password_ok(configured.as_deref(), &pw);
            let got = m2.on_password_frame(&gate.password_request(&pw)).unwrap();
            prop_assert_eq!(got == M2Action::Accept, expect_ok);
        }

        #[test]
        fn compat_version_boundary(version in any::<i32>(), min_v in 1i32..2_000_000_000) {
            let m2 = Lfm2CompatM2Peer::new(CompatConfig {
                min_gate_version: min_v,
                gate_password: None,
            });
            match m2.check_gate_version(version) {
                M2Action::Accept => prop_assert!(version >= min_v),
                M2Action::RejectGateVersion { .. } => prop_assert!(version < min_v),
                _ => prop_assert!(false),
            }
        }
    }
}
