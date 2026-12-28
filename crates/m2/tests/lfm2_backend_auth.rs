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
async fn wa7_heartbeat_answered_only_after_auth() {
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

    stream.write_all(&password_frame("hb-pw")).await.unwrap();
    stream
        .write_all(&openm2_proto::heartbeat_frame())
        .await
        .unwrap();
    let n = time::timeout(Duration::from_secs(2), stream.read(&mut probe))
        .await
        .expect("heartbeat reply timeout")
        .expect("read heartbeat reply");
    assert_eq!(n, openm2_proto::BACKEND_HEADER_LEN);
    assert_eq!(probe[10..12], openm2_proto::W_A_HEARTBEAT.to_le_bytes());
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
