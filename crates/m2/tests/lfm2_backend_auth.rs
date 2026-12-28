//! `--lfm2-backend` 口令认证边界与 `w_a=16` 配置同步下发回归测试（纯合成数据）。

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use openm2_m2::backend_lfm2::{Lfm2BackendConfig, serve};
use openm2_proto::{
    BackendFrameDecoder, MessageHeader, W_A_CONFIG_SYNC, password_frame, session_message_frame,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time;

fn sample_header() -> MessageHeader {
    MessageHeader {
        recog: 1,
        ident: 100,
        ..MessageHeader::default()
    }
}

#[tokio::test]
async fn non_password_frame_cannot_bypass_gate_password() {
    let calls = Arc::new(AtomicUsize::new(0));
    let cb_calls = calls.clone();
    let block = [0x5au8; 44];
    let cfg = Lfm2BackendConfig::new(Some("s3cret".into())).with_config_sync_block(block);
    let (addr, hub) = serve(cfg, "127.0.0.1:0", move |_hub, _msg| {
        cb_calls.fetch_add(1, Ordering::SeqCst);
    })
    .await
    .expect("bind backend");

    let mut stream = TcpStream::connect(addr).await.expect("connect backend");
    let up = session_message_frame(11, 1, &sample_header(), b"hello");
    stream.write_all(&up).await.expect("send pre-auth w_a=5");
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "unauthenticated w_a=5 dispatched"
    );
    assert_eq!(hub.session_count(), 0, "unauthenticated session registered");

    // 发送非口令控制帧（w_a=16）也不能触发 on_password_frame 的 Accept 分支而误认证。
    let mut w16 = openm2_proto::config_sync_frame(&block);
    w16[10..12].copy_from_slice(&W_A_CONFIG_SYNC.to_le_bytes());
    stream
        .write_all(&w16)
        .await
        .expect("send non-password frame");
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    // 正确口令通过后应收到 w_a=16 配置块，随后 w_a=5 才进入回调。
    stream
        .write_all(&password_frame("s3cret"))
        .await
        .expect("send correct password");
    stream
        .write_all(&session_message_frame(
            11,
            1,
            &sample_header(),
            b"after-auth",
        ))
        .await
        .expect("send post-auth w_a=5");

    let mut dec = BackendFrameDecoder::default();
    let mut buf = [0u8; 512];
    let got_sync = time::timeout(Duration::from_secs(2), async {
        let mut found = false;
        while !found {
            let n = stream.read(&mut buf).await.expect("read backend reply");
            assert!(n > 0, "connection closed before config sync");
            dec.push(&buf[..n]);
            while let Some(f) = dec.next_frame().expect("valid frame") {
                if f.get(10..12) == Some(&W_A_CONFIG_SYNC.to_le_bytes()) {
                    assert!(f.contains(&0x5a));
                    found = true;
                    break;
                }
            }
        }
    });
    assert!(
        got_sync.await.is_ok(),
        "did not receive w_a=16 config sync block"
    );

    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "post-auth w_a=5 not dispatched once"
    );
    assert_eq!(hub.session_count(), 1);
}

#[tokio::test]
async fn wrong_password_closes_connection_without_dispatch() {
    let calls = Arc::new(AtomicUsize::new(0));
    let cb_calls = calls.clone();
    let cfg = Lfm2BackendConfig::new(Some("right-pw".into()));
    let (addr, hub) = serve(cfg, "127.0.0.1:0", move |_hub, _msg| {
        cb_calls.fetch_add(1, Ordering::SeqCst);
    })
    .await
    .expect("bind backend");

    let mut stream = TcpStream::connect(addr).await.expect("connect backend");
    let mut both = password_frame("wrong-pw");
    both.extend_from_slice(&session_message_frame(12, 2, &sample_header(), b"forged"));
    stream.write_all(&both).await.expect("send wrong password");

    let mut b = [0u8; 64];
    let n = time::timeout(Duration::from_secs(2), stream.read(&mut b))
        .await
        .expect("server closes within timeout")
        .expect("read result");
    assert_eq!(n, 0, "expected EOF after password rejection");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(hub.session_count(), 0);
}

#[tokio::test]
async fn wa7_received_by_m2_never_replied_to_prevent_ping_pong() {
    let cfg = Lfm2BackendConfig::new(Some("hb-pw".into()));
    let (addr, _hub) = serve(cfg, "127.0.0.1:0", |_hub, _sm| {}).await.unwrap();

    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream
        .write_all(&openm2_proto::heartbeat_frame())
        .await
        .unwrap();
    let mut probe = [0u8; 64];
    let pre = time::timeout(Duration::from_millis(80), stream.read(&mut probe)).await;
    assert!(pre.is_err(), "pre-auth w_a=7 must not be answered");

    // 认证通过后 M2 收到 w_a=7 也只清零计数不回包（0xda67b9），避免与 RunGate 0x49e208 形成乒乓。
    stream.write_all(&password_frame("hb-pw")).await.unwrap();
    stream
        .write_all(&openm2_proto::heartbeat_frame())
        .await
        .unwrap();
    let post = time::timeout(Duration::from_millis(100), stream.read(&mut probe)).await;
    assert!(post.is_err(), "M2 must not reply to w_a=7 (ping-pong risk)");
}

#[tokio::test]
async fn keepalive_wa4_gets_wa3_reply_after_auth() {
    let cfg = Lfm2BackendConfig::new(Some("ka-pw".into()));
    let (addr, _hub) = serve(cfg, "127.0.0.1:0", |_hub, _sm| {}).await.unwrap();

    let mut stream = TcpStream::connect(addr).await.unwrap();
    let mut batch = openm2_proto::keepalive_frame();
    batch.extend_from_slice(&password_frame("ka-pw"));
    batch.extend_from_slice(&openm2_proto::keepalive_frame());
    stream.write_all(&batch).await.unwrap();

    let mut dec = BackendFrameDecoder::default();
    let mut buf = [0u8; 256];
    let got_wa3 = time::timeout(Duration::from_secs(2), async {
        loop {
            while let Some(f) = dec.next_frame().unwrap() {
                if f[10..12] == openm2_proto::W_A_SYNC_FLAG_RESET.to_le_bytes() {
                    assert_eq!(f.len(), openm2_proto::BACKEND_HEADER_LEN);
                    return;
                }
                assert_ne!(
                    f[10..12],
                    openm2_proto::W_A_KEEPALIVE.to_le_bytes(),
                    "keepalive must not be echoed with w_a=4"
                );
            }
            let n = stream.read(&mut buf).await.expect("read keepalive reply");
            assert!(n > 0, "unexpected EOF before w_a=3 reply");
            dec.push(&buf[..n]);
        }
    })
    .await;
    assert!(
        got_wa3.is_ok(),
        "expected w_a=3 reply after w_a=4 keepalive"
    );
}

#[tokio::test]
async fn gate_version_report_wa15_enforces_min_gate_version() {
    let cfg =
        Lfm2BackendConfig::new(None).with_min_gate_version(openm2_proto::MIN_LFM2_GATE_VERSION);
    let (addr, _hub) = serve(cfg, "127.0.0.1:0", |_hub, _sm| {}).await.unwrap();

    // 低于 20250624 的版本应收到 w_a=15 通知（arg0=最低版本）并随后 EOF。
    let mut old = TcpStream::connect(addr).await.unwrap();
    old.write_all(&openm2_proto::gate_version_report_frame(20250623))
        .await
        .unwrap();
    let mut dec = BackendFrameDecoder::default();
    let mut buf = [0u8; 256];
    let notice = time::timeout(Duration::from_secs(2), async {
        loop {
            if let Some(f) = dec.next_frame().unwrap() {
                break f;
            }
            let n = old.read(&mut buf).await.unwrap();
            assert!(n > 0, "EOF before version mismatch notice");
            dec.push(&buf[..n]);
        }
    })
    .await
    .expect("version notice timeout");
    assert_eq!(
        notice[10..12],
        openm2_proto::W_A_VERSION_MISMATCH.to_le_bytes()
    );
    assert_eq!(
        i32::from_le_bytes(notice[4..8].try_into().unwrap()),
        openm2_proto::MIN_LFM2_GATE_VERSION
    );

    // 达标版本不报不配套通知，连接保持可继续业务。
    let mut ok = TcpStream::connect(addr).await.unwrap();
    ok.write_all(&openm2_proto::gate_version_report_frame(
        openm2_proto::MIN_LFM2_GATE_VERSION,
    ))
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(60)).await;
}

#[tokio::test]
async fn empty_config_sync_request_gets_config_block() {
    let block = [0x33u8; 44];
    let cfg = Lfm2BackendConfig::new(None).with_config_sync_block(block);
    let (addr, _hub) = serve(cfg, "127.0.0.1:0", |_hub, _sm| {}).await.unwrap();

    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(&openm2_proto::config_sync_request_frame())
        .await
        .unwrap();
    let mut dec = BackendFrameDecoder::default();
    let mut buf = [0u8; 256];
    let got = time::timeout(Duration::from_secs(2), async {
        loop {
            if let Some(f) = dec.next_frame().unwrap() {
                break f;
            }
            let n = s.read(&mut buf).await.unwrap();
            assert!(n > 0);
            dec.push(&buf[..n]);
        }
    })
    .await
    .expect("config sync reply timeout");
    assert_eq!(got[10..12], W_A_CONFIG_SYNC.to_le_bytes());
    assert_eq!(&got[20..64], &block);
}

#[tokio::test]
async fn stale_disconnect_keeps_rebound_route() {
    let cfg = Lfm2BackendConfig::new(None);
    let (addr, hub) = serve(cfg, "127.0.0.1:0", |_hub, _sm| {}).await.unwrap();

    let mut s1 = TcpStream::connect(addr).await.unwrap();
    s1.write_all(&session_message_frame(42, 1, &sample_header(), b"a"))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!(hub.session_count(), 1);

    let mut s2 = TcpStream::connect(addr).await.unwrap();
    s2.write_all(&session_message_frame(42, 2, &sample_header(), b"b"))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(80)).await;

    drop(s1);
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(
        hub.session_count(),
        1,
        "old connection removed rebound route"
    );
    assert!(
        hub.send_to_session(42, &sample_header(), b"ping"),
        "rebound route should still deliver via second connection"
    );
}

#[tokio::test]
async fn stale_disconnect_does_not_unbind_rebound_handle() {
    use openm2_m2::backend_lfm2::serve_with_disconnect;
    use std::sync::Mutex;

    let disconnected = Arc::new(Mutex::new(Vec::<i32>::new()));
    let dc_out = disconnected.clone();
    let cfg = Lfm2BackendConfig::new(None);
    let (addr, _hub) = serve_with_disconnect(
        cfg,
        "127.0.0.1:0",
        |_hub, _sm| {},
        move |handles| dc_out.lock().unwrap().extend_from_slice(handles),
    )
    .await
    .unwrap();

    let mut s1 = TcpStream::connect(addr).await.unwrap();
    s1.write_all(&session_message_frame(42, 1, &sample_header(), b"a"))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(80)).await;

    let mut s2 = TcpStream::connect(addr).await.unwrap();
    s2.write_all(&session_message_frame(42, 2, &sample_header(), b"b"))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(80)).await;

    drop(s1);
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert!(
        disconnected.lock().unwrap().is_empty(),
        "stale connection must not report disconnect for handle rebound to another connection"
    );

    drop(s2);
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(*disconnected.lock().unwrap(), vec![42]);
}

#[tokio::test]
async fn malformed_frames_do_not_drop_shared_connection() {
    let calls = Arc::new(AtomicUsize::new(0));
    let cb_calls = calls.clone();
    let cfg = Lfm2BackendConfig::new(Some("pw-ok".into()));
    let (addr, hub) = serve(cfg, "127.0.0.1:0", move |_hub, _sm| {
        cb_calls.fetch_add(1, Ordering::SeqCst);
    })
    .await
    .unwrap();

    let mut s = TcpStream::connect(addr).await.unwrap();
    // 畸形口令帧（w_a=12 但 body_len=4，无口令区）后紧跟正确口令。
    let mut bad_pw = openm2_proto::BackendOuterHeader {
        w_a: openm2_proto::W_A_PASSWORD_CHECK,
        body_len: 4,
        ..Default::default()
    }
    .to_bytes()
    .to_vec();
    bad_pw.extend_from_slice(&[0u8; 4]);

    // 畸形 w_a=5 帧（正文不足 16B 头）：先构造再手动改小外层长度。
    let mut bad_up = session_message_frame(7, 1, &sample_header(), b"x");
    bad_up[16..20].copy_from_slice(&4i32.to_le_bytes());
    bad_up.truncate(24);

    let mut batch = bad_pw;
    batch.extend_from_slice(&bad_up);
    batch.extend_from_slice(&password_frame("pw-ok"));
    batch.extend_from_slice(&session_message_frame(7, 1, &sample_header(), b"good"));
    s.write_all(&batch).await.unwrap();

    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(hub.session_count(), 1);
}

#[tokio::test]
async fn registered_route_slots_are_not_overwritten_by_wa5() {
    use openm2_proto::{BackendOuterHeader, session_open_frame, session_up_frame};

    let cfg = Lfm2BackendConfig::new(None);
    let (addr, hub) = serve(cfg, "127.0.0.1:0", |_hub, _sm| {}).await.unwrap();

    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(&session_open_frame(7, 99, "127.0.0.1"))
        .await
        .unwrap();

    let mut dec = BackendFrameDecoder::default();
    let mut buf = [0u8; 256];
    let m2_slot = time::timeout(Duration::from_secs(2), async {
        loop {
            if let Some(f) = dec.next_frame().unwrap() {
                let hdr = BackendOuterHeader::from_bytes(&f).unwrap();
                if hdr.w_a == openm2_proto::W_A_SLOT_FIELD_WRITE {
                    assert_eq!(hdr.word1, 7);
                    assert_eq!(hdr.arg0, 99);
                    break hdr.arg2;
                }
            }
            let n = s.read(&mut buf).await.unwrap();
            assert!(n > 0);
            dec.push(&buf[..n]);
        }
    })
    .await
    .expect("w_a=6 ack timeout");

    // 先收到一条外层 word1=999 的 w_a=5（伪造或异常槽号），已登记的 gate_slot=7 不应被覆盖。
    let spoofed = session_up_frame(999, 99, m2_slot, &sample_header(), b"x");
    s.write_all(&spoofed).await.unwrap();
    tokio::time::sleep(Duration::from_millis(80)).await;

    assert!(hub.send_to_session(99, &sample_header(), b"down"));
    time::timeout(Duration::from_secs(2), async {
        loop {
            if let Some(f) = dec.next_frame().unwrap() {
                if openm2_proto::down_frame_gate_slot(&f).unwrap() == Some(7) {
                    break;
                }
                panic!("unexpected down gate_slot in frame");
            }
            let n = s.read(&mut buf).await.unwrap();
            assert!(n > 0);
            dec.push(&buf[..n]);
        }
    })
    .await
    .expect("down frame timeout");
}

#[tokio::test]
async fn empty_wa16_request_receives_zero_config_block_by_default() {
    use openm2_proto::{BackendOuterHeader, config_sync_request_frame};

    let cfg = Lfm2BackendConfig::new(Some("pw".into()));
    let (addr, _hub) = serve(cfg, "127.0.0.1:0", |_hub, _msg| {}).await.unwrap();

    let mut s = TcpStream::connect(addr).await.unwrap();
    // 口令认证通过但未配置 config_sync_block 时，不应主动预推送配置块。
    s.write_all(&password_frame("pw")).await.unwrap();
    tokio::time::sleep(Duration::from_millis(80)).await;
    let mut peek = [0u8; 64];
    let peek_res = tokio::time::timeout(Duration::from_millis(80), s.peek(&mut peek)).await;
    assert!(
        peek_res.is_err(),
        "auth pass alone must not push default config block, got {peek_res:?}"
    );

    // 收到空 w_a=16 配置请求后，原版 0xdaa61d 无条件回配置块：默认回 44B 全零块（负 body_len=-44）。
    s.write_all(&config_sync_request_frame()).await.unwrap();
    let mut dec = BackendFrameDecoder::default();
    let mut buf = [0u8; 512];
    time::timeout(Duration::from_secs(2), async {
        loop {
            if let Some(f) = dec.next_frame().unwrap() {
                let hdr = BackendOuterHeader::from_bytes(&f).unwrap();
                if hdr.w_a == W_A_CONFIG_SYNC {
                    assert_eq!(hdr.body_len, -44);
                    assert_eq!(&f[20..], &[0u8; 44]);
                    break;
                }
            }
            let n = s.read(&mut buf).await.unwrap();
            assert!(n > 0);
            dec.push(&buf[..n]);
        }
    })
    .await
    .expect("default w_a=16 config sync timeout");
}

#[tokio::test]
async fn close_session_and_kicked_event_drive_wa2_close_and_unbind() {
    use openm2_core::{EntityId, MapPoint};
    use openm2_m2::cm::CmSessionBridge;
    use openm2_m2::{Engine, EngineEvent, spawn};
    use openm2_proto::{
        BackendOuterHeader, W_A_DELAYED_CLOSE, session_close_frame, session_open_frame,
    };

    let (addr, hub) = serve(Lfm2BackendConfig::new(None), "127.0.0.1:0", |_hub, _msg| {})
        .await
        .unwrap();
    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(&session_open_frame(3, 777, "127.0.0.1"))
        .await
        .unwrap();

    let mut dec = BackendFrameDecoder::default();
    let mut buf = [0u8; 512];
    // 先消费 w_a=6 会话登记应答，确认路由已按 gate_slot=3 建立。
    time::timeout(Duration::from_secs(2), async {
        loop {
            if let Some(f) = dec.next_frame().unwrap() {
                let hdr = BackendOuterHeader::from_bytes(&f).unwrap();
                if hdr.w_a == openm2_proto::W_A_SLOT_FIELD_WRITE {
                    assert_eq!(hdr.word1, 3);
                    break;
                }
            }
            let n = s.read(&mut buf).await.unwrap();
            assert!(n > 0);
            dec.push(&buf[..n]);
        }
    })
    .await
    .expect("session open ack timeout");

    // 直接 close_session 下发 w_a=2 延迟关闭帧。
    assert!(hub.close_session(777));
    time::timeout(Duration::from_secs(2), async {
        loop {
            if let Some(f) = dec.next_frame().unwrap() {
                let hdr = BackendOuterHeader::from_bytes(&f).unwrap();
                if hdr.w_a == W_A_DELAYED_CLOSE {
                    assert_eq!(hdr.word1, 3);
                    assert_eq!(hdr.arg0, 777);
                    assert_eq!(hdr.body_len, 0);
                    break;
                }
            }
            let n = s.read(&mut buf).await.unwrap();
            assert!(n > 0);
            dec.push(&buf[..n]);
        }
    })
    .await
    .expect("w_a=2 delayed close timeout");

    // CmSessionBridge 对 Kicked 事件解绑并触发 close_session；路由待上行 w_a=2 后才移除。
    let mut maps = openm2_m2::map::MapSet::default();
    maps.insert(
        openm2_m2::map::Map::parse(
            "0",
            "OPENM2MAP 8 8\n........\n........\n........\n........\n........\n........\n........\n........\n",
        )
        .unwrap(),
    );
    let mut engine = Engine::new(maps);
    let entity: EntityId = engine.alloc_entity();
    engine.handle(openm2_m2::EngineMsg::Enter {
        id: entity,
        map: "0".into(),
        at: MapPoint::new(1, 1),
    });
    let (handle, out_rx, _task) = spawn(engine, 16, 16);
    let bridge = CmSessionBridge::new(handle);
    bridge.bind(777, entity);
    assert_eq!(bridge.session_for_entity(entity), Some(777));

    bridge.on_engine_event(
        &hub,
        &EngineEvent::Kicked {
            id: entity,
            reason: "over-speed",
        },
    );
    assert_eq!(bridge.bound_entity(777), None);

    // 消费 close_session 发出的 w_a=2 帧后，模拟 RunGate 上行 w_a=2 断链清理路由。
    dec = BackendFrameDecoder::default();
    time::timeout(Duration::from_secs(2), async {
        loop {
            if let Some(f) = dec.next_frame().unwrap() {
                let hdr = BackendOuterHeader::from_bytes(&f).unwrap();
                if hdr.w_a == W_A_DELAYED_CLOSE {
                    break;
                }
            }
            let n = s.read(&mut buf).await.unwrap();
            assert!(n > 0);
            dec.push(&buf[..n]);
        }
    })
    .await
    .expect("second w_a=2 timeout");

    s.write_all(&session_close_frame(777)).await.unwrap();
    time::timeout(Duration::from_secs(2), async {
        while hub.session_count() != 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("route cleanup after upstream w_a=2 timeout");
    drop(out_rx);
}
