//! 黄金回放测试：tests/replay/run/handshake_*.jsonl（F5.1 / P2-T02）。
//! 将样本中的 c2s/s2c 帧依次喂给 `Lfm2CompatM2Peer` 与 `Lfm2CompatGatePeer`，
//! 断言产生确定性的握手裁决，覆盖口令接受/拒绝与网关「不配套」分支。

use openm2_proto::compat::{GateCompatAction, M2Action};
use openm2_proto::{
    BackendOuterHeader, CompatConfig, Lfm2CompatGatePeer, Lfm2CompatM2Peer,
};

fn hex_decode(s: &str) -> Vec<u8> {
    assert_eq!(s.len() % 2, 0);
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn load(name: &str) -> Vec<(String, Vec<u8>)> {
    let path = format!(
        "{}/../../tests/replay/run/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(path).unwrap();
    text.lines()
        .filter_map(|line| {
            let v: serde_json::Value = serde_json::from_str(line).unwrap();
            if v["type"] != "frame" {
                return None;
            }
            Some((
                v["dir"].as_str().unwrap().to_string(),
                hex_decode(v["hex"].as_str().unwrap()),
            ))
        })
        .collect()
}

fn run_vectors(name: &str, configured_pw: Option<&str>, min_ver: i32, gate_ver: i32) {
    let m2 = Lfm2CompatM2Peer::new(CompatConfig {
        min_gate_version: min_ver,
        gate_password: configured_pw.map(str::to_owned),
    });
    let gate = Lfm2CompatGatePeer::new(gate_ver);
    for (dir, bytes) in load(name) {
        let hdr = BackendOuterHeader::from_bytes(&bytes).unwrap();
        match (dir.as_str(), hdr.w_a) {
            ("c2s", 12) => {
                let res = m2.on_password_frame(&bytes).unwrap();
                if name == "handshake_ok.jsonl" {
                    assert_eq!(res, M2Action::Accept);
                } else {
                    assert_eq!(res, M2Action::RejectPassword);
                }
            }
            ("s2c", 16) => {
                assert!(matches!(
                    gate.on_m2_frame(&bytes).unwrap(),
                    GateCompatAction::ConfigSync(_)
                ));
            }
            ("s2c", 15) => {
                // 网关侧收到不配套通知，解析出的最低版本与提示一致
                match gate.on_m2_frame(&bytes).unwrap() {
                    GateCompatAction::UpdateRequired {
                        min_version,
                        message,
                    } => {
                        assert_eq!(min_version, min_ver);
                        assert!(message.contains(&min_ver.to_string()));
                    }
                    other => panic!("unexpected gate action: {other:?}"),
                }
            }
            other => panic!("unexpected replay frame: {other:?}"),
        }
    }
    // 双向版本检查本身亦确定性成立
    let ver_action = m2.check_gate_version(gate_ver);
    if gate_ver < min_ver {
        assert!(matches!(ver_action, M2Action::RejectGateVersion { .. }));
    } else {
        assert_eq!(ver_action, M2Action::Accept);
    }
}

#[test]
fn replay_run_handshake_ok() {
    run_vectors(
        "handshake_ok.jsonl",
        Some("cfg-test-pw"),
        20100705,
        20100705,
    );
}

#[test]
fn replay_run_handshake_mismatch() {
    run_vectors(
        "handshake_mismatch.jsonl",
        Some("cfg-test-pw"),
        20100705,
        20100000,
    );
}
