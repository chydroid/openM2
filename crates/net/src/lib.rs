//! openm2-net：TCP 会话管理、限速、背压（P1-T03，详细规划 §3.2）。
//!
//! 模块：rate（令牌桶/每 IP 限制）/ session（读写 task + bounded 写队列背压）
//! / listener（accept + 连接数上限）/ error。
//! 网关与服务共用；IO 与逻辑分离（每连接 task + mpsc，ADR-0002）。

pub mod error;
pub mod listener;
pub mod rate;
pub mod session;

pub use error::NetError;
pub use listener::{Accepted, ConnGuard, Listener, ListenerConfig, Reject};
pub use rate::{IpLimiter, TokenBucket};
pub use session::{BackpressurePolicy, SessionConfig, SessionHandle, spawn_session};

#[cfg(test)]
mod stress {
    use super::*;
    use openm2_proto::{ClientFrame, MessageHeader};
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

    /// P1-T03 验收：1k 并发连接不崩——每连接发一帧并收到 echo，全部成功。
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn thousand_connections_echo_no_crash() {
        const N: usize = 1000;
        let lis = Arc::new(
            Listener::bind("127.0.0.1:0", ListenerConfig::default())
                .await
                .unwrap(),
        );
        let addr = lis.local_addr().unwrap();
        let (mut acc_rx, rejected) = lis.clone().serve(256);

        // 服务端：每连接 spawn_session + echo
        let server = tokio::spawn(async move {
            let mut handles = Vec::new();
            while let Some(acc) = acc_rx.recv().await {
                let guard = acc.guard();
                let (h, mut inbound) = spawn_session(acc.stream, SessionConfig::default());
                handles.push(tokio::spawn(async move {
                    let _guard = guard;
                    while let Some(f) = inbound.recv().await {
                        if h.send(f).is_err() {
                            break;
                        }
                    }
                }));
            }
            for t in handles {
                let _ = t.await;
            }
        });

        // 客户端：N 条并发连接，各发一帧收一帧
        let frame = ClientFrame::new(MessageHeader::new(2001), b"").to_wire();
        let mut clients = Vec::with_capacity(N);
        for i in 0..N {
            let f = frame.clone();
            clients.push(tokio::spawn(async move {
                let mut s = TcpStream::connect(addr).await?;
                s.write_all(&f).await?;
                let mut buf = vec![0u8; 64];
                let n = s.read(&mut buf).await?;
                anyhow_ok(n == f.len() && buf[..n] == f[..], i)
            }));
        }
        let mut ok = 0usize;
        for c in clients {
            if c.await.unwrap().unwrap() {
                ok += 1;
            }
        }
        assert_eq!(ok, N, "all {N} connections must echo successfully");
        assert_eq!(rejected.load(std::sync::atomic::Ordering::SeqCst), 0);
        // 关闭服务端 accept 循环：drop listener 不够（serve 持有 Arc），
        // 直接 abort server task 前先确认计数已达标
        server.abort();
    }

    fn anyhow_ok(cond: bool, _i: usize) -> std::io::Result<bool> {
        Ok(cond)
    }
}
