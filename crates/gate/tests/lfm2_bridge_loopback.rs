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
        Lfm2BridgeConfig::new(
            "127.0.0.1:0".into(),
            m2_addr.to_string(),
            Some("loop-pw".into()),
        ),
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
        // 启动后会先收到桥接端主动发来的 w_a=15 版本上报与 w_a=16 配置请求，跳过它们等 w_a=7 应答。
        let mut saw_version_report = false;
        let mut saw_config_request = false;
        'outer: loop {
            while let Some(frame) = dec.next_frame().unwrap() {
                let w_a = u16::from_le_bytes([frame[10], frame[11]]);
                if w_a == openm2_proto::W_A_VERSION_MISMATCH {
                    saw_version_report = true;
                    continue;
                }
                if w_a == openm2_proto::W_A_CONFIG_SYNC
                    && i32::from_le_bytes(frame[16..20].try_into().unwrap()) == 0
                {
                    saw_config_request = true;
                    continue;
                }
                assert_eq!(w_a, openm2_proto::W_A_HEARTBEAT);
                assert_eq!(frame.len(), BACKEND_HEADER_LEN);
                assert!(frame[4..10].iter().all(|b| *b == 0));
                assert!(saw_version_report, "missing startup w_a=15 version report");
                assert!(saw_config_request, "missing startup w_a=16 config request");
                break 'outer;
            }
            let n = rd.read(&mut buf).await.unwrap();
            assert!(n > 0, "gate closed without replying to w_a=7");
            dec.push(&buf[..n]);
        }
    });

    let gate_addr = serve_gate(
        Lfm2BridgeConfig::new("127.0.0.1:0".into(), upstream_addr.to_string(), None),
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
