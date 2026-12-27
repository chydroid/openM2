//! 黄金回放测试：tests/replay/sel/0001_selgate_querychr.jsonl（P2-T02，F5.1）。
//! 将录制会话中的 c2s 帧喂给 `SelGatePeer`，断言 s2c 字节流逐字节一致。

use openm2_proto::{SelGatePeer, SelRequest, SelResponse};

fn hex_decode(s: &str) -> Vec<u8> {
    assert_eq!(s.len() % 2, 0);
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn replay_selgate_querychr_diff_zero() {
    let path = format!(
        "{}/../../tests/replay/sel/0001_selgate_querychr.jsonl",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(path).unwrap();
    let peer = SelGatePeer::new();
    let mut expected_s2c = Vec::new();
    let mut actual_s2c = Vec::new();
    let mut c2s_count = 0usize;

    for line in text.lines() {
        let v: serde_json::Value = serde_json::from_str(line).unwrap();
        if v["type"] != "frame" {
            continue;
        }
        let bytes = hex_decode(v["hex"].as_str().unwrap());
        match v["dir"].as_str().unwrap() {
            "c2s" => {
                // `%O` 建链与 `%X` 断开不是 `#…!` 帧，不产生 6-bit 帧响应；
                // `%A<cid>/#1…!$` 为网关转发信封，解出内层帧后喂给 SelGatePeer。
                let inner = if bytes.starts_with(b"%A") {
                    let (_, body) =
                        openm2_proto::gateway_unwrap(&bytes[1..bytes.len() - 1]).unwrap();
                    let mut framed = vec![b'#'];
                    framed.extend_from_slice(&body);
                    framed.push(b'!');
                    framed
                } else {
                    bytes.clone()
                };
                let resp = if inner.first() == Some(&b'#') {
                    peer.on_request(&inner).unwrap()
                } else {
                    None
                };
                if let Some(resp) = resp {
                    actual_s2c.extend_from_slice(&resp);
                    c2s_count += 1;
                }
            }
            "s2c" => expected_s2c.extend_from_slice(&bytes),
            other => panic!("unexpected dir: {other}"),
        }
    }

    assert_eq!(c2s_count, 1);
    assert_eq!(actual_s2c, expected_s2c);
    assert_eq!(expected_s2c.len(), 24);
    assert_eq!(
        SelResponse::from_wire(&expected_s2c).unwrap(),
        Some(SelResponse::QueryChr {
            w_b: openm2_proto::SM_QUERYCHR_W_B
        })
    );
}

#[test]
fn replay_selgate_gateway_envelope_roundtrip() {
    let req = SelRequest::QueryChr(vec![]);
    let wire = req.to_gateway_wire(8801);
    assert_eq!(wire, b"%A8801/#1<<<<<<<<<<=`<<<<<<<<<<!$".to_vec());
    let (conn, inner) = openm2_proto::gateway_unwrap(&wire[1..wire.len() - 1]).unwrap();
    assert_eq!(conn, 8801);
    let mut framed = vec![b'#'];
    framed.extend_from_slice(&inner);
    framed.push(b'!');
    assert_eq!(SelRequest::from_wire(&framed).unwrap(), Some(req));
}
