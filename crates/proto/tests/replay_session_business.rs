//! 黄金回放测试：tests/replay/run/session_business.jsonl（RunGate ↔ M2 业务与心跳帧）。
//! 覆盖 `w_a=12/16` 认证配置同步、`w_a=5` 双向业务帧与 `w_a=7` 双向心跳应答。

use openm2_proto::{
    BackendFrameDecoder, BackendOuterHeader, CompatConfig, GateCompatAction, Lfm2CompatGatePeer,
    Lfm2CompatM2Peer, M2Action, W_A_CONFIG_SYNC, W_A_HEARTBEAT, W_A_PASSWORD_CHECK,
    W_A_SESSION_MESSAGE, down_frame_gate_slot, heartbeat_frame, parse_session_message_frame,
    session_message_frame,
};

fn hex_decode(s: &str) -> Vec<u8> {
    assert_eq!(s.len() % 2, 0);
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn replay_run_session_business() {
    let path = format!(
        "{}/../../tests/replay/run/session_business.jsonl",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(path).unwrap();
    let m2 = Lfm2CompatM2Peer::new(CompatConfig {
        min_gate_version: 0,
        gate_password: Some("cfg-test-pw".to_string()),
    });
    let gate = Lfm2CompatGatePeer::new(20100705);
    let mut dec = BackendFrameDecoder::default();
    let mut authed = false;
    let mut count = 0usize;
    for line in text.lines() {
        let v: serde_json::Value = serde_json::from_str(line).unwrap();
        if v["type"] != "frame" {
            continue;
        }
        let dir = v["dir"].as_str().unwrap().to_string();
        let bytes = hex_decode(v["hex"].as_str().unwrap());
        let hdr = BackendOuterHeader::from_bytes(&bytes).unwrap();
        count += 1;
        match (dir.as_str(), hdr.w_a) {
            ("c2s", x) if x == W_A_PASSWORD_CHECK => {
                assert_eq!(m2.on_password_frame(&bytes).unwrap(), M2Action::Accept);
                authed = true;
            }
            ("s2c", x) if x == W_A_CONFIG_SYNC => {
                assert!(matches!(
                    gate.on_m2_frame(&bytes).unwrap(),
                    GateCompatAction::ConfigSync(_)
                ));
            }
            ("c2s", x) if x == W_A_SESSION_MESSAGE && authed => {
                let sm = parse_session_message_frame(&bytes).unwrap().unwrap();
                assert_eq!(sm.session_handle, 12345);
                assert_eq!(sm.session_slot, 3);
                assert_eq!(sm.header.ident, 2005);
                assert_eq!(sm.payload, b"hello-up");
                assert_eq!(
                    session_message_frame(
                        sm.session_handle,
                        sm.session_slot,
                        &sm.header,
                        &sm.payload
                    ),
                    bytes
                );
            }
            ("s2c", x) if x == W_A_SESSION_MESSAGE => {
                assert_eq!(down_frame_gate_slot(&bytes).unwrap(), Some(2));
                let sm = parse_session_message_frame(&bytes).unwrap().unwrap();
                assert_eq!(sm.session_handle, 12345);
                assert_eq!(sm.header.recog, 77);
                assert_eq!(sm.header.ident, 1005);
                assert_eq!(sm.header.w_b, 4);
                assert_eq!(sm.payload, b"hello-down");
            }
            ("c2s", x) if x == W_A_HEARTBEAT => {
                assert_eq!(
                    gate.on_m2_frame(&heartbeat_frame()).unwrap(),
                    GateCompatAction::Heartbeat
                );
            }
            ("s2c", x) if x == W_A_HEARTBEAT => {
                assert_eq!(hdr.body_len, 0);
            }
            other => panic!("unexpected replay frame: {other:?}"),
        }
        dec.push(&bytes);
        assert_eq!(dec.next_frame().unwrap(), Some(bytes));
    }
    assert_eq!(count, 6);
}
