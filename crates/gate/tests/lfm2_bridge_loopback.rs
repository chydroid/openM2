//! Gate `--lfm2` ↔ M2 `--lfm2-backend` 双向回环端到端测试（合成数据，非原版实机验证）。

use std::time::Duration;

use openm2_gate::lfm2_bridge::{Lfm2BridgeConfig, SlotTable, serve as serve_gate};
use openm2_m2::backend_lfm2::{Lfm2BackendConfig, serve as serve_m2};
use openm2_proto::{ClientFrame, MessageHeader};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bridge_roundtrip_with_password() {
    let (m2_addr, hub) = serve_m2(
        Lfm2BackendConfig::new(Some("loop-pw".into())),
        "127.0.0.1:0",
        |hub, sm| {
            assert_eq!(sm.header.ident, 2005);
            let _ = hub.send_to_session(
                sm.session_handle,
                &MessageHeader::new(2010),
                &[sm.payload.as_slice(), b":ack"].concat(),
            );
        },
    )
    .await
    .expect("start lfm2 m2 backend");

    let gate_addr = serve_gate(
        Lfm2BridgeConfig {
            listen: "127.0.0.1:0".into(),
            upstream: m2_addr.to_string(),
            gate_password: Some("loop-pw".into()),
        },
        std::sync::Arc::new(std::sync::Mutex::new(SlotTable::new())),
    )
    .await
    .expect("start lfm2 gate bridge");
    let _ = hub.session_count();

    let mut conn = TcpStream::connect(gate_addr).await.unwrap();
    let wire = ClientFrame::new(MessageHeader::new(2005), b"ping").to_wire();
    conn.write_all(&wire).await.unwrap();

    let mut buf = vec![0u8; 1024];
    let n = tokio::time::timeout(Duration::from_secs(3), conn.read(&mut buf))
        .await
        .expect("downstream timeout")
        .expect("read ok");
    let reply = ClientFrame::from_wire(&buf[..n]).expect("client frame");
    assert_eq!(reply.header.ident, 2010);
    assert_eq!(reply.body, b"ping:ack");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bridge_replies_to_backend_wa7_heartbeat() {
    use openm2_proto::{BACKEND_HEADER_LEN, BackendFrameDecoder, heartbeat_frame};
    use tokio::net::TcpListener;

    let upstream_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_addr = upstream_listener.local_addr().unwrap();
    let up_task = tokio::spawn(async move {
        let (conn, _) = upstream_listener.accept().await.unwrap();
        let (mut rd, mut wr) = conn.into_split();
        wr.write_all(&heartbeat_frame()).await.unwrap();
        let mut dec = BackendFrameDecoder::default();
        let mut buf = [0u8; 256];
        loop {
            let n = rd.read(&mut buf).await.unwrap();
            assert!(n > 0, "gate closed without replying to w_a=7");
            dec.push(&buf[..n]);
            if let Some(frame) = dec.next_frame().unwrap() {
                assert_eq!(frame.len(), BACKEND_HEADER_LEN);
                assert_eq!(frame[10..12], openm2_proto::W_A_HEARTBEAT.to_le_bytes());
                assert!(frame[4..10].iter().all(|b| *b == 0));
                break;
            }
        }
    });

    let gate_addr = serve_gate(
        Lfm2BridgeConfig {
            listen: "127.0.0.1:0".into(),
            upstream: upstream_addr.to_string(),
            gate_password: None,
        },
        std::sync::Arc::new(std::sync::Mutex::new(SlotTable::new())),
    )
    .await
    .expect("start gate bridge");

    let _client = TcpStream::connect(gate_addr).await.unwrap();
    tokio::time::timeout(Duration::from_secs(3), up_task)
        .await
        .expect("heartbeat reply timeout")
        .expect("upstream task ok");
}
