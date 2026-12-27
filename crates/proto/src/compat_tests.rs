//! F5.1 / P2-T02：Lfm2Compat 双向版本与口令握手验收测试（`proto::compat_tests`）。

use super::*;
use crate::compat::{
    CONFIG_SYNC_LEN, W_A_CONFIG_SYNC, W_A_PASSWORD_CHECK, parse_password_frame, password_frame,
};
use crate::handshake::client_password_ok;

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
    assert_eq!(f.len(), 19);
    let hdr = MessageHeader::from_bytes(&f[..16]).unwrap();
    assert_eq!(hdr.w_a, W_A_PASSWORD_CHECK);
    assert_eq!(hdr.param, 19); // 0x10 + 3，满足 param > 0x10（VA 0x49e5a4）
    assert_eq!(&f[16..], b"abc");
    assert_eq!(parse_password_frame(&f).unwrap(), "abc");

    // param <= 16 被 0x49e5a4 拒绝
    let mut bad = f.clone();
    bad[4..8].copy_from_slice(&16i32.to_le_bytes());
    assert!(parse_password_frame(&bad).is_err());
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
fn compat_config_sync_len_guard() {
    let mut sync = [0u8; CONFIG_SYNC_LEN];
    sync[0] = 7;
    let hdr = MessageHeader {
        w_a: W_A_CONFIG_SYNC,
        ..Default::default()
    };
    let mut frame = hdr.to_bytes().to_vec();
    frame.extend_from_slice(&sync);
    let gate = Lfm2CompatGatePeer::new(20100705);
    assert_eq!(
        gate.on_m2_frame(&frame).unwrap(),
        GateCompatAction::ConfigSync(sync)
    );
    assert!(Lfm2CompatM2Peer::check_config_sync(&[0u8; CONFIG_SYNC_LEN - 1]).is_err());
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
