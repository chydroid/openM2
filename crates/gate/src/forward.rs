//! gate 转发模式（P1-T06；login.md §6.2/§6.4 网关↔后端封包 `%A<cid>/#1…!$`）。
//!
//! 客户端帧经 gateway_wrap 转发到上游 LoginSrv；上游回包按连接号路由回客户端。
//! 上游下发帧格式 `%<cid>/#…!$` 与网关上行帧均以 `$` 定界。CC/IP 限速与 local 模式共用。

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use openm2_net::{
    Listener, ListenerConfig, SessionConfig, SessionHandle, TokenBucket, spawn_session,
};
use openm2_proto::{gateway_close, gateway_open, gateway_wrap};
use tokio::net::TcpStream;

use crate::backend::BackendPool;
use crate::config::{BlockIpMethod, GateConfig};
use crate::guard::{IpBlocklist, NewIdRateLimiter, over_packet_size};

/// 网关链路扫描：网关↔后端封包（`%O…$`/`%A…!$`/`%X…$`）统一以 `$` 收尾，
/// 故按 `$` 切包；不能用 FrameScanner（会在内层 `!` 处截断）。
pub(crate) fn feed_gateway(buf: &mut Vec<u8>, data: &[u8]) -> Vec<Vec<u8>> {
    buf.extend_from_slice(data);
    let mut out = Vec::new();
    while let Some(pos) = buf.iter().position(|&b| b == b'$') {
        let end = pos + 1;
        out.push(buf[..end].to_vec());
        buf.drain(..end);
    }
    out
}

/// 转发网关：客户端 ↔ 上游连接池（F5.11：断线指数退避自动重连）。
pub struct ForwardGate {
    cfg: GateConfig,
    pool: Arc<BackendPool>,
    next_conn: AtomicU32,
    routes: Arc<Mutex<HashMap<u32, SessionHandle>>>,
    /// 文件黑名单（BlockIPList.txt + BlockIPAreaList.txt，可按 mtime 热加载）。
    file_blocklist: Arc<Mutex<IpBlocklist>>,
    /// 运行期动态封禁（BlockIPMethod=1 违规封入，独立于文件热加载不被覆盖）。
    dynamic_blocklist: Arc<Mutex<IpBlocklist>>,
    blocklist_files: Option<(std::path::PathBuf, std::path::PathBuf)>,
    new_id_limiter: Mutex<NewIdRateLimiter>,
}

impl ForwardGate {
    pub fn new(cfg: GateConfig, upstream: String) -> Self {
        let new_id_rate = cfg.new_id_rate_per_ip;
        Self {
            cfg,
            pool: Arc::new(BackendPool::new(upstream, 1)),
            next_conn: AtomicU32::new(1),
            routes: Arc::new(Mutex::new(HashMap::new())),
            file_blocklist: Arc::new(Mutex::new(IpBlocklist::default())),
            dynamic_blocklist: Arc::new(Mutex::new(IpBlocklist::default())),
            blocklist_files: None,
            new_id_limiter: Mutex::new(NewIdRateLimiter::new(
                new_id_rate,
                std::time::Duration::from_secs(10),
            )),
        }
    }

    /// 设置 IP 黑名单（selgate.md §3）。
    pub fn with_blocklist(self, bl: IpBlocklist) -> Self {
        self.with_static_blocklist(bl)
    }

    fn with_static_blocklist(mut self, bl: IpBlocklist) -> Self {
        self.file_blocklist = Arc::new(Mutex::new(bl));
        self
    }

    /// 设置黑名单文件路径并立即加载；运行中文件 mtime 变化时自动热加载（不覆盖动态封禁）。
    pub fn with_blocklist_files(
        mut self,
        exact_file: std::path::PathBuf,
        area_file: std::path::PathBuf,
    ) -> Self {
        let bl = Self::read_blocklist_files(&exact_file, &area_file);
        self.file_blocklist = Arc::new(Mutex::new(bl));
        self.blocklist_files = Some((exact_file, area_file));
        self
    }

    fn read_blocklist_files(
        exact_file: &std::path::Path,
        area_file: &std::path::Path,
    ) -> IpBlocklist {
        let exact = std::fs::read_to_string(exact_file).unwrap_or_default();
        let area = std::fs::read_to_string(area_file).unwrap_or_default();
        IpBlocklist::parse(&exact, &area)
    }

    /// 立即从磁盘重读文件黑名单（替换文件黑名单表，保留动态封禁）。
    pub fn reload_blocklist_files(&self) -> bool {
        let Some((exact_file, area_file)) = &self.blocklist_files else {
            return false;
        };
        let next = Self::read_blocklist_files(exact_file, area_file);
        if let Ok(mut cur) = self.file_blocklist.lock() {
            *cur = next;
            return true;
        }
        false
    }

    fn blocklist_mtimes(
        &self,
    ) -> Option<(Option<std::time::SystemTime>, Option<std::time::SystemTime>)> {
        let (exact_file, area_file) = self.blocklist_files.as_ref()?;
        let mtime = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        Some((mtime(exact_file), mtime(area_file)))
    }

    /// 违规踢线处置：按 BlockIPMethod 决定是否先把来源 IP 封入黑名单，再关闭会话。
    fn punish_violation(&self, handle: &SessionHandle, peer_ip: IpAddr) {
        if self.cfg.block_ip_method == BlockIpMethod::Blocklist
            && let Ok(mut bl) = self.dynamic_blocklist.lock()
        {
            bl.insert(peer_ip);
        }
        handle.close();
    }

    fn is_ip_blocked(&self, ip: IpAddr) -> bool {
        let in_file = self
            .file_blocklist
            .lock()
            .map(|bl| bl.is_blocked(ip))
            .unwrap_or(false);
        in_file
            || self
                .dynamic_blocklist
                .lock()
                .map(|bl| bl.is_blocked(ip))
                .unwrap_or(false)
    }

    /// 启动：连接上游（池，断线自动重连）+ accept 循环。返回监听地址。
    pub async fn start(self: Arc<Self>) -> std::io::Result<std::net::SocketAddr> {
        // 上游回包按 A<conn>/ 路由回客户端；断开时关闭旧会话（上游状态不可迁移），池自动重连
        {
            let routes = self.routes.clone();
            let routes_kick = self.routes.clone();
            let routes2 = self.routes.clone();
            self.pool
                .start_with_kick(
                    move |conn, payload| {
                        let h = routes.lock().unwrap().get(&conn).cloned();
                        if let Some(h) = h {
                            let mut framed = Vec::with_capacity(payload.len() + 2);
                            framed.push(b'#');
                            framed.extend_from_slice(&payload);
                            framed.push(b'!');
                            let _ = h.send(framed);
                        }
                    },
                    move |conn_id| {
                        if let Some(h) = routes_kick.lock().unwrap().remove(&conn_id) {
                            h.close();
                        }
                    },
                    move || {
                        for (_, h) in routes2.lock().unwrap().drain() {
                            h.close();
                        }
                    },
                )
                .await?;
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
        // 文件黑名单热加载：每 2s 检查一次 mtime（仅监听被阻塞时不影响 accept 循环）。
        if self.blocklist_files.is_some() {
            let mut last_mtimes = self.blocklist_mtimes();
            let watcher_gate = self.clone();
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    let cur = watcher_gate.blocklist_mtimes();
                    if cur != last_mtimes && watcher_gate.reload_blocklist_files() {
                        last_mtimes = cur;
                    }
                }
            });
        }
        let (mut rx, _rej) = lis.serve(64);
        let gate = self.clone();
        tokio::spawn(async move {
            while let Some(acc) = rx.recv().await {
                let g = gate.clone();
                let pool = gate.pool.clone();
                tokio::spawn(async move {
                    let _guard = acc.guard();
                    g.handle_conn(acc.stream, pool).await;
                });
            }
        });
        Ok(addr)
    }

    async fn handle_conn(&self, stream: TcpStream, pool: Arc<BackendPool>) {
        let peer_ip_addr = stream
            .peer_addr()
            .map(|a| a.ip())
            .unwrap_or(IpAddr::from([127, 0, 0, 1]));
        // 黑名单：命中即拒（文件黑名单 + BlockIPMethod=Blocklist 动态封禁）
        if self.is_ip_blocked(peer_ip_addr) {
            return;
        }
        // CheckNewIDOfIP：每 IP 单位窗口内新建会话数超限即拒绝接入
        if let Ok(peer) = stream.peer_addr()
            && !self
                .new_id_limiter
                .lock()
                .unwrap()
                .allow(peer.ip(), Instant::now())
        {
            return;
        }
        let peer_ip = peer_ip_addr.to_string();
        let conn_id = self.next_conn.fetch_add(1, Ordering::SeqCst);
        let (handle, mut inbound) = spawn_session(stream, SessionConfig::default());
        self.routes.lock().unwrap().insert(conn_id, handle.clone());
        if pool.send(&gateway_open(conn_id, &peer_ip)).await.is_err() {
            self.routes.lock().unwrap().remove(&conn_id);
            handle.close();
            return;
        }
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
                        .forward_wire(&handle, &mut bucket, conn_id, &pool, &wire, peer_ip_addr)
                        .await
                    {
                        self.routes.lock().unwrap().remove(&conn_id);
                        let _ = pool.send(&gateway_close(conn_id)).await;
                        handle.close();
                        return;
                    }
                }
                _ => {
                    self.routes.lock().unwrap().remove(&conn_id);
                    let _ = pool.send(&gateway_close(conn_id)).await;
                    handle.close();
                    return;
                }
            }
        }
        while let Some(wire) = inbound.recv().await {
            if !self
                .forward_wire(&handle, &mut bucket, conn_id, &pool, &wire, peer_ip_addr)
                .await
            {
                break;
            }
        }
        self.routes.lock().unwrap().remove(&conn_id);
        let _ = pool.send(&gateway_close(conn_id)).await;
        handle.close();
    }

    /// 单帧转发：CC 频率 + 尺寸判定；返回 false = 应断开。
    async fn forward_wire(
        &self,
        handle: &SessionHandle,
        bucket: &mut TokenBucket,
        conn_id: u32,
        pool: &BackendPool,
        wire: &[u8],
        peer_ip_addr: IpAddr,
    ) -> bool {
        if !bucket.try_acquire(Instant::now()) {
            self.punish_violation(handle, peer_ip_addr);
            return false;
        }
        if over_packet_size(wire.len(), self.cfg.max_packet_size) {
            self.punish_violation(handle, peer_ip_addr);
            return false;
        }
        let wrapped = gateway_wrap(conn_id, wire);
        if pool.send(&wrapped).await.is_err() {
            handle.close();
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openm2_proto::{ClientFrame, FrameScanner, MessageHeader, gateway_unwrap};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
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

    #[tokio::test]
    async fn new_id_rate_limits_rapid_new_connections() {
        let up = mock_upstream().await;
        let cfg = GateConfig {
            listen: "127.0.0.1:0".to_string(),
            cc_burst: 0,
            new_id_rate_per_ip: 1,
            ..Default::default()
        };
        let gate = Arc::new(ForwardGate::new(cfg, up.to_string()));
        let addr = gate.start().await.unwrap();

        // 第 1 个连接在窗口内允许建立并收到 echo
        let mut first = TcpStream::connect(addr).await.unwrap();
        let frame = ClientFrame::new(MessageHeader::new(2000), b"").to_wire();
        first.write_all(&frame).await.unwrap();
        let mut sc = FrameScanner::new();
        let mut buf = [0u8; 4096];
        let first_ok = loop {
            let n = tokio::time::timeout(std::time::Duration::from_secs(5), first.read(&mut buf))
                .await
                .unwrap()
                .unwrap();
            assert!(n > 0);
            if let Some(f) = sc.feed(&buf[..n]).into_iter().next() {
                break f == frame;
            }
        };
        assert!(first_ok);

        // 第 2 个同 IP 连接立即被拒绝（无 echo 直接 EOF）
        let mut second = TcpStream::connect(addr).await.unwrap();
        let _ = second.write_all(&frame).await;
        let got = read_to_end(&mut second).await;
        assert!(got.is_empty(), "rate-limited connection must get no echo");
    }

    #[tokio::test]
    async fn block_ip_method_blocklist_bans_offending_ip() {
        let up = mock_upstream().await;
        let cfg = GateConfig {
            listen: "127.0.0.1:0".to_string(),
            cc_burst: 0,
            max_packet_size: 30,
            block_ip_method: BlockIpMethod::Blocklist,
            ..Default::default()
        };
        let gate = Arc::new(ForwardGate::new(cfg, up.to_string()));
        let addr = gate.start().await.unwrap();

        // 首个连接发超尺寸帧被踢线，同时触发 BlockIpMethod=1 把 127.0.0.1 加入动态黑名单
        let mut offender = TcpStream::connect(addr).await.unwrap();
        let big = ClientFrame::new(MessageHeader::new(2000), vec![b'x'; 64]).to_wire();
        let _ = offender.write_all(&big).await;
        let got = read_to_end(&mut offender).await;
        assert!(got.is_empty());
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;

        // 同 IP 后续新连接应被黑名单直接拒绝，即使发送合法小帧也无回包
        let mut next = TcpStream::connect(addr).await.unwrap();
        let small = ClientFrame::new(MessageHeader::new(2000), b"").to_wire();
        let _ = next.write_all(&small).await;
        let got = read_to_end(&mut next).await;
        assert!(
            got.is_empty(),
            "dynamically blacklisted ip must be rejected"
        );
    }

    #[test]
    fn file_blocklist_reload_preserves_dynamic_entries() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("openm2-gate-bl-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exact_file = dir.join("BlockIPList.txt");
        let area_file = dir.join("BlockIPAreaList.txt");
        std::fs::write(&exact_file, "1.1.1.1\n").unwrap();
        std::fs::write(&area_file, "10.0.\n").unwrap();

        let gate = ForwardGate::new(GateConfig::default(), "127.0.0.1:1".to_string())
            .with_blocklist_files(exact_file.clone(), area_file.clone());
        assert!(gate.is_ip_blocked("1.1.1.1".parse().unwrap()));
        assert!(gate.is_ip_blocked("10.0.2.4".parse().unwrap()));
        assert!(!gate.is_ip_blocked("2.2.2.2".parse().unwrap()));

        // 动态封禁与文件黑名单相互独立
        gate.dynamic_blocklist
            .lock()
            .unwrap()
            .insert("9.9.9.9".parse().unwrap());
        std::fs::write(&exact_file, "2.2.2.2\n").unwrap();
        assert!(gate.reload_blocklist_files());
        assert!(!gate.is_ip_blocked("1.1.1.1".parse().unwrap()));
        assert!(gate.is_ip_blocked("2.2.2.2".parse().unwrap()));
        assert!(gate.is_ip_blocked("10.0.9.9".parse().unwrap()));
        assert!(gate.is_ip_blocked("9.9.9.9".parse().unwrap()));

        let _ = std::fs::remove_dir_all(dir);
    }
}
