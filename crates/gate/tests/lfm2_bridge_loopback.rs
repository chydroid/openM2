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
        let mut saw_session_open = false;
        'outer: loop {
            while let Some(frame) = dec.next_frame().unwrap() {
                let w_a = u16::from_le_bytes([frame[10], frame[11]]);
                if w_a == openm2_proto::W_A_VERSION_MISMATCH {
                    saw_version_report = true;
                    continue;
                }
                if w_a == openm2_proto::W_A_SESSION_OPEN {
                    saw_session_open = true;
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
                assert!(saw_session_open, "missing startup w_a=1 session open");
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bridge_session_lifecycle_open_ack_business_and_close() {
    use openm2_proto::{
        BackendFrameDecoder, BackendOuterHeader, W_A_SESSION_OPEN, parse_session_close_frame,
        parse_session_message_frame, session_open_ack_frame,
    };
    use tokio::net::TcpListener;

    let upstream_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_addr = upstream_listener.local_addr().unwrap();
    let up_task = tokio::spawn(async move {
        let (conn, _) = upstream_listener.accept().await.unwrap();
        let (mut rd, mut wr) = conn.into_split();
        let mut dec = BackendFrameDecoder::default();
        let mut buf = [0u8; 1024];
        let mut opened: Option<(u16, i32)> = None;
        // 1) 收齐启动帧与 w_a=1 会话登记。
        tokio::time::timeout(Duration::from_secs(3), async {
            while opened.is_none() {
                while let Some(frame) = dec.next_frame().unwrap() {
                    let hdr = BackendOuterHeader::from_bytes(&frame).unwrap();
                    if hdr.w_a == W_A_SESSION_OPEN {
                        opened = Some((hdr.word1, hdr.arg0));
                    }
                }
                if opened.is_none() {
                    let n = rd.read(&mut buf).await.unwrap();
                    assert!(n > 0);
                    dec.push(&buf[..n]);
                }
            }
        })
        .await
        .expect("w_a=1 timeout");
        let (gate_slot, handle) = opened.unwrap();

        // 2) 回 w_a=6（arg2=77 作为 M2 分配的 1-based 槽号），随后客户端上行一帧业务。
        wr.write_all(&session_open_ack_frame(gate_slot, handle, 77))
            .await
            .unwrap();
        let mut m2_slot_seen = None;
        tokio::time::timeout(Duration::from_secs(3), async {
            while m2_slot_seen.is_none() {
                while let Some(frame) = dec.next_frame().unwrap() {
                    if let Some(sm) = parse_session_message_frame(&frame).unwrap() {
                        assert_eq!(sm.session_handle, handle);
                        assert_eq!(sm.gate_slot, gate_slot);
                        m2_slot_seen = Some(sm.session_slot);
                    }
                }
                if m2_slot_seen.is_none() {
                    let n = rd.read(&mut buf).await.unwrap();
                    assert!(n > 0);
                    dec.push(&buf[..n]);
                }
            }
        })
        .await
        .expect("business frame timeout");
        assert_eq!(m2_slot_seen, Some(77), "w_a=5 arg2 should carry w_a=6 slot");

        // 3) 客户端断开：桥接应发 w_a=2 断链上报（arg0=句柄，body_len=0）。
        let mut saw_close = false;
        tokio::time::timeout(Duration::from_secs(3), async {
            while !saw_close {
                while let Some(frame) = dec.next_frame().unwrap() {
                    if let Some(h) = parse_session_close_frame(&frame).unwrap() {
                        assert_eq!(h, handle);
                        saw_close = true;
                    }
                }
                if !saw_close {
                    let n = rd.read(&mut buf).await.unwrap();
                    assert!(n > 0);
                    dec.push(&buf[..n]);
                }
            }
        })
        .await
        .expect("w_a=2 close report timeout");
    });

    let slots = std::sync::Arc::new(std::sync::Mutex::new(SlotTable::new()));
    let gate_addr = serve_gate(
        Lfm2BridgeConfig::new("127.0.0.1:0".into(), upstream_addr.to_string(), None),
        slots.clone(),
    )
    .await
    .expect("start gate bridge");

    let mut client = TcpStream::connect(gate_addr).await.unwrap();
    // 等待 mock M2 收到 w_a=1 并回 w_a=6、桥接更新 m2_session_slot=77 后再发业务帧，避免回退槽号竞争。
    tokio::time::sleep(Duration::from_millis(200)).await;
    let wire = ClientFrame::new(MessageHeader::new(2005), b"hi").to_wire();
    client.write_all(&wire).await.unwrap();
    tokio::time::sleep(Duration::from_millis(120)).await;
    client.shutdown().await.unwrap();
    drop(client);

    tokio::time::timeout(Duration::from_secs(5), up_task)
        .await
        .expect("lifecycle upstream timeout")
        .expect("lifecycle upstream ok");

    // 上游未主动关闭 TCP 时，桥接也应在客户端断开后回收槽位并关闭上游连接。
    let mut slot_released = false;
    tokio::time::timeout(Duration::from_secs(3), async {
        while !slot_released {
            slot_released = slots.lock().unwrap().handle_of(0).is_none();
            if !slot_released {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
    })
    .await
    .expect("gate slot not released after client EOF");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn m2_backend_handles_session_open_and_close_without_closing_tcp() {
    use openm2_proto::{
        BackendFrameDecoder, BackendOuterHeader, W_A_SLOT_FIELD_WRITE, password_frame,
        session_close_frame, session_open_frame,
    };
    use std::sync::{Arc, Mutex};

    let closed = Arc::new(Mutex::new(Vec::<i32>::new()));
    let closed_cb = closed.clone();
    let (addr, hub) = openm2_m2::backend_lfm2::serve_with_disconnect(
        Lfm2BackendConfig::new(Some("pw".into())),
        "127.0.0.1:0",
        |_hub, _sm| {},
        move |handles| closed_cb.lock().unwrap().extend_from_slice(handles),
    )
    .await
    .expect("start backend");

    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream.write_all(&password_frame("pw")).await.unwrap();
    stream
        .write_all(&session_open_frame(5, 9001, "127.0.0.1"))
        .await
        .unwrap();

    let mut dec = BackendFrameDecoder::default();
    let mut buf = [0u8; 1024];
    let mut ack_slot = None;
    tokio::time::timeout(Duration::from_secs(3), async {
        while ack_slot.is_none() {
            while let Some(f) = dec.next_frame().unwrap() {
                let hdr = BackendOuterHeader::from_bytes(&f).unwrap();
                if hdr.w_a == W_A_SLOT_FIELD_WRITE && hdr.arg0 == 9001 {
                    assert_eq!(hdr.word1, 5);
                    ack_slot = Some(hdr.arg2);
                }
            }
            if ack_slot.is_none() {
                let n = stream.read(&mut buf).await.unwrap();
                assert!(n > 0);
                dec.push(&buf[..n]);
            }
        }
    })
    .await
    .expect("w_a=6 ack timeout");
    let slot = ack_slot.unwrap();
    assert!(slot >= 1);
    assert_eq!(hub.session_count(), 1);

    // w_a=2 断链：移除路由并触发断连回调，但保持 TCP 连接可继续通信。
    stream.write_all(&session_close_frame(9001)).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(hub.session_count(), 0);
    assert_eq!(closed.lock().unwrap().as_slice(), &[9001]);

    // 再次登记可继续复用同一连接。
    stream
        .write_all(&session_open_frame(6, 9002, "127.0.0.1"))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(hub.session_count(), 1);
}
