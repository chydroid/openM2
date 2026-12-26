//! gate 转发模式（P1-T06；login.md §6.2 网关→LoginSrv 封包 `A%d/#1%s!`）。
//!
//! 客户端帧经 gateway_wrap 转发到上游 LoginSrv；上游回包按连接号路由回客户端。
//! P1 上游回包解析按「A<conn>/#1<帧>!」对称格式（Q1 内部格式待抓包确证，
//! 若上游为裸帧则用 raw 模式直传）。CC/IP 限速与 local 模式共用。

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use openm2_net::{
    spawn_session, Listener, ListenerConfig, SessionConfig, SessionHandle, TokenBucket,
};
use openm2_proto::gateway_wrap;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::Mutex as AsyncMutex;

use crate::config::GateConfig;
use crate::guard::{over_packet_size, IpBlocklist};

/// 网关链路扫描：封包 `A<conn>/#1<内层帧>!`，内层帧恒以 `!` 结尾，
/// 故整包以 `!!` 收尾；连接号/头/正文均不含 `!`，`!!` 是可靠终止符。
/// 不能用 FrameScanner（会在内层 `!` 处截断）。
fn feed_gateway(buf: &mut Vec<u8>, data: &[u8]) -> Vec<Vec<u8>> {
    buf.extend_from_slice(data);
    let mut out = Vec::new();
    while let Some(pos) = buf.windows(2).position(|w| w == b"!!") {
        let end = pos + 2;
        out.push(buf[..end].to_vec());
        buf.drain(..end);
    }
    out
}

/// 转发网关：客户端 ↔ 上游 LoginSrv 单条共享连接。
pub struct ForwardGate {
    cfg: GateConfig,
    upstream: String,
    next_conn: AtomicU32,
    routes: Arc<Mutex<HashMap<u32, SessionHandle>>>,
    blocklist: IpBlocklist,
}

impl ForwardGate {
    pub fn new(cfg: GateConfig, upstream: String) -> Self {
        Self {
            cfg,
            upstream,
            next_conn: AtomicU32::new(1),
            routes: Arc::new(Mutex::new(HashMap::new())),
            blocklist: IpBlocklist::default(),
        }
    }

    /// 设置 IP 黑名单（selgate.md §3）。
    pub fn with_blocklist(mut self, bl: IpBlocklist) -> Self {
        self.blocklist = bl;
        self
    }

    /// 启动：连接上游 + accept 循环。返回监听地址。
    pub async fn start(self: Arc<Self>) -> std::io::Result<std::net::SocketAddr> {
        let up = TcpStream::connect(&self.upstream).await?;
        let (up_rd, up_wr) = up.into_split();
        let up_wr = Arc::new(AsyncMutex::new(up_wr));
        // 上游读 task：按 A<conn>/ 路由回客户端
        {
            let routes = self.routes.clone();
            tokio::spawn(async move {
                let mut rd = up_rd;
                let mut gbuf: Vec<u8> = Vec::new();
                let mut buf = vec![0u8; 8192];
                loop {
                    let n = match rd.read(&mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => n,
                    };
                    for wire in feed_gateway(&mut gbuf, &buf[..n]) {
                        if let Some((conn, inner)) = openm2_proto::gateway_unwrap(&wire) {
                            let h = routes.lock().unwrap().get(&conn).cloned();
                            if let Some(h) = h {
                                let _ = h.send(inner);
                            }
                        }
                    }
                }
                // 上游断开：关闭全部客户端会话
                for (_, h) in routes.lock().unwrap().drain() {
                    h.close();
                }
            });
        }
        let lis = Arc::new(
            Listener::bind(
                &self.cfg.listen,
                ListenerConfig {
                    max_connections: self.cfg.max_connections,
                    max_per_ip: self.cfg.max_per_ip,
                },
            )
            .await?,
        );
        let addr = lis.local_addr()?;
        let (mut rx, _rej) = lis.serve(64);
        let gate = self.clone();
        tokio::spawn(async move {
            while let Some(acc) = rx.recv().await {
                let g = gate.clone();
                let wr = up_wr.clone();
                tokio::spawn(async move {
                    let _guard = acc.guard();
                    g.handle_conn(acc.stream, wr).await;
                });
            }
        });
        Ok(addr)
    }

    async fn handle_conn(
        &self,
        stream: TcpStream,
        up_wr: Arc<AsyncMutex<tokio::net::tcp::OwnedWriteHalf>>,
    ) {
        // 黑名单：命中即拒（BlockIPMethod=disconnect 语义）
        if let Ok(peer) = stream.peer_addr() {
            if self.blocklist.is_blocked(peer.ip()) {
                return;
            }
        }
        let conn_id = self.next_conn.fetch_add(1, Ordering::SeqCst);
        let (handle, mut inbound) = spawn_session(stream, SessionConfig::default());
        self.routes.lock().unwrap().insert(conn_id, handle.clone());
        let mut bucket = if self.cfg.cc_burst > 0 {
            TokenBucket::new(self.cfg.cc_burst, self.cfg.cc_per_sec, Instant::now())
        } else {
            TokenBucket::unlimited()
        };
        // 空会话检测（CheckNullSession）：首帧前超时断开
        if self.cfg.null_session_ms > 0 {
            let first = tokio::time::timeout(
                std::time::Duration::from_millis(self.cfg.null_session_ms),
                inbound.recv(),
            )
            .await;
            match first {
                Ok(Some(wire)) => {
                    if !self
                        .forward_wire(&handle, &mut bucket, conn_id, &up_wr, &wire)
                        .await
                    {
                        self.routes.lock().unwrap().remove(&conn_id);
                        handle.close();
                        return;
                    }
                }
                _ => {
                    self.routes.lock().unwrap().remove(&conn_id);
                    handle.close();
                    return;
                }
            }
        }
        while let Some(wire) = inbound.recv().await {
            if !self
                .forward_wire(&handle, &mut bucket, conn_id, &up_wr, &wire)
                .await
            {
                break;
            }
        }
        self.routes.lock().unwrap().remove(&conn_id);
        handle.close();
    }

    /// 单帧转发：CC 频率 + 尺寸判定；返回 false = 应断开。
    async fn forward_wire(
        &self,
        handle: &SessionHandle,
        bucket: &mut TokenBucket,
        conn_id: u32,
        up_wr: &Arc<AsyncMutex<tokio::net::tcp::OwnedWriteHalf>>,
        wire: &[u8],
    ) -> bool {
        if !bucket.try_acquire(Instant::now()) {
            handle.close();
            return false;
        }
        if over_packet_size(wire.len(), self.cfg.max_packet_size) {
            handle.close();
            return false;
        }
        let wrapped = gateway_wrap(conn_id, wire);
        let mut w = up_wr.lock().await;
        if w.write_all(&wrapped).await.is_err() {
            handle.close();
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openm2_proto::{gateway_unwrap, ClientFrame, FrameScanner, MessageHeader};
    use tokio::net::TcpListener;

    /// mock 上游：收 A<conn>/#1<帧>!，把内层帧原样 wrap 回发（echo）。
    async fn mock_upstream() -> std::net::SocketAddr {
        let lis = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = lis.local_addr().unwrap();
        tokio::spawn(async move {
            let (s, _) = lis.accept().await.unwrap();
            let (mut rd, mut wr) = s.into_split();
            let mut gbuf: Vec<u8> = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                let n = match rd.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                for wire in feed_gateway(&mut gbuf, &buf[..n]) {
                    if let Some((conn, inner)) = gateway_unwrap(&wire) {
                        let back = gateway_wrap(conn, &inner);
                        if wr.write_all(&back).await.is_err() {
                            return;
                        }
                    }
                }
            }
        });
        addr
    }

    #[tokio::test]
    async fn forward_echo_roundtrip() {
        let up = mock_upstream().await;
        let cfg = GateConfig {
            listen: "127.0.0.1:0".to_string(),
            cc_burst: 0,
            ..Default::default()
        };
        let gate = Arc::new(ForwardGate::new(cfg, up.to_string()));
        let addr = gate.start().await.unwrap();
        let mut client = TcpStream::connect(addr).await.unwrap();
        let frame = ClientFrame::new(MessageHeader::new(2000), b"").to_wire();
        client.write_all(&frame).await.unwrap();
        let mut sc = FrameScanner::new();
        let mut buf = [0u8; 4096];
        let got = loop {
            let n = tokio::time::timeout(std::time::Duration::from_secs(5), client.read(&mut buf))
                .await
                .unwrap()
                .unwrap();
            assert!(n > 0);
            let fs = sc.feed(&buf[..n]);
            if let Some(f) = fs.into_iter().next() {
                break f;
            }
        };
        assert_eq!(got, frame);
    }

    /// 读直到 EOF（对端断开）；返回收到的字节。
    async fn read_to_end(s: &mut TcpStream) -> Vec<u8> {
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            let r = tokio::time::timeout(std::time::Duration::from_secs(5), s.read(&mut buf)).await;
            match r {
                Ok(Ok(0)) | Ok(Err(_)) | Err(_) => break,
                Ok(Ok(n)) => out.extend_from_slice(&buf[..n]),
            }
        }
        out
    }

    #[tokio::test]
    async fn kick_over_packet_size() {
        let up = mock_upstream().await;
        let cfg = GateConfig {
            listen: "127.0.0.1:0".to_string(),
            cc_burst: 0,
            max_packet_size: 30,
            ..Default::default()
        };
        let gate = Arc::new(ForwardGate::new(cfg, up.to_string()));
        let addr = gate.start().await.unwrap();
        let mut client = TcpStream::connect(addr).await.unwrap();
        // 合法小帧先通过；等 echo 回来再发超尺寸帧（避免粘包同 chunk 被整体判超限）
        let small = ClientFrame::new(MessageHeader::new(2000), b"").to_wire();
        client.write_all(&small).await.unwrap();
        let mut sc = FrameScanner::new();
        let mut buf = [0u8; 4096];
        let echo = loop {
            let n = tokio::time::timeout(std::time::Duration::from_secs(5), client.read(&mut buf))
                .await
                .unwrap()
                .unwrap();
            assert!(n > 0);
            if let Some(f) = sc.feed(&buf[..n]).into_iter().next() {
                break f;
            }
        };
        assert_eq!(echo, small);
        // 超尺寸帧 → 踢线（EOF）
        let big = ClientFrame::new(MessageHeader::new(2000), vec![b'a'; 64]).to_wire();
        assert!(big.len() > 30);
        client.write_all(&big).await.unwrap();
        let got = read_to_end(&mut client).await;
        assert!(
            got.is_empty(),
            "oversize frame must be kicked, got {} bytes",
            got.len()
        );
    }

    #[tokio::test]
    async fn null_session_timeout() {
        let up = mock_upstream().await;
        let cfg = GateConfig {
            listen: "127.0.0.1:0".to_string(),
            cc_burst: 0,
            null_session_ms: 150,
            ..Default::default()
        };
        let gate = Arc::new(ForwardGate::new(cfg, up.to_string()));
        let addr = gate.start().await.unwrap();
        let mut client = TcpStream::connect(addr).await.unwrap();
        // 不发任何数据 → 超时被断开
        let got = read_to_end(&mut client).await;
        assert!(got.is_empty());
    }

    #[tokio::test]
    async fn blocklist_rejects_ip() {
        let up = mock_upstream().await;
        let cfg = GateConfig {
            listen: "127.0.0.1:0".to_string(),
            cc_burst: 0,
            ..Default::default()
        };
        let bl = IpBlocklist::parse("127.0.0.1\n", "");
        let gate = Arc::new(ForwardGate::new(cfg, up.to_string()).with_blocklist(bl));
        let addr = gate.start().await.unwrap();
        let mut client = TcpStream::connect(addr).await.unwrap();
        let frame = ClientFrame::new(MessageHeader::new(2000), b"").to_wire();
        let _ = client.write_all(&frame).await;
        let got = read_to_end(&mut client).await;
        assert!(got.is_empty(), "blocked ip must get no echo");
    }
}
