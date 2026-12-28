//! 网关↔后端连接池与重连（F5.11，P2-T03；selgate.md §1）。
//!
//! 证据：`TGameServerManager`（+0x78a8d）、`TIOCPServer`（+0x789d9）、
//! `Connection GS`（+0x77738）、`Connect To Server Error`（+0x7749c）。
//! 净室语义：池维护 N 条上游连接（默认 1，与 LFM2 单上游一致）；
//! 已建立的连接断开后按指数退避自动重连（上限封顶），重连期间该槽不可写；
//! 断开事件回调通知上层（ForwardGate 据此关闭旧路由——上游会话状态不可迁移）。
//! 初次连接失败立即返回错误（CLI 启动语义与旧版一致）。

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use openm2_proto::{GatewayDownstream, gateway_parse_downstream, gateway_unwrap};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::Mutex as AsyncMutex;

use crate::forward::feed_gateway;

type Writer = Arc<AsyncMutex<tokio::net::tcp::OwnedWriteHalf>>;

/// 池统计（审计/监控用）。
#[derive(Debug, Default)]
pub struct PoolStats {
    /// 初次建立连接数。
    pub connects: AtomicU64,
    /// 断线后重连成功数。
    pub reconnects: AtomicU64,
    /// 上游断开事件数。
    pub drop_events: AtomicU64,
}

/// 上游连接池：N 槽，每槽独立读 task + 重连循环。
pub struct BackendPool {
    upstream: String,
    size: usize,
    backoff_ms: u64,
    max_backoff_ms: u64,
    slots: Arc<Mutex<Vec<Option<Writer>>>>,
    next: AtomicUsize,
    pub stats: Arc<PoolStats>,
}

impl BackendPool {
    pub fn new(upstream: String, size: usize) -> Self {
        let size = size.max(1);
        Self {
            upstream,
            size,
            backoff_ms: 50,
            max_backoff_ms: 1000,
            slots: Arc::new(Mutex::new((0..size).map(|_| None).collect())),
            next: AtomicUsize::new(0),
            stats: Arc::new(PoolStats::default()),
        }
    }

    /// 重连退避参数（初始/封顶毫秒；测试用短退避）。
    pub fn with_backoff(mut self, initial_ms: u64, max_ms: u64) -> Self {
        self.backoff_ms = initial_ms.max(1);
        self.max_backoff_ms = max_ms.max(self.backoff_ms);
        self
    }

    /// 启动：同步建立全部 N 条连接（任一失败即 Err），随后每槽进入
    /// 读循环 + 断线重连。on_frame(conn_id, inner) 路由上游回包；
    /// on_drop() 在任一连接断开时调用（上层清理旧会话）。
    pub async fn start<F, D>(&self, on_frame: F, on_drop: D) -> std::io::Result<()>
    where
        F: Fn(u32, Vec<u8>) + Send + Sync + 'static,
        D: Fn() + Send + Sync + 'static,
    {
        self.start_with_kick(on_frame, |_cid| {}, on_drop).await
    }

    /// 同 [`Self::start`]，额外接收后端 `%+-<cid>$` 踢线通知（SelGate `0x481f0c`）。
    pub async fn start_with_kick<F, K, D>(
        &self,
        on_frame: F,
        on_kick: K,
        on_drop: D,
    ) -> std::io::Result<()>
    where
        F: Fn(u32, Vec<u8>) + Send + Sync + 'static,
        K: Fn(u32) + Send + Sync + 'static,
        D: Fn() + Send + Sync + 'static,
    {
        let on_frame = Arc::new(on_frame);
        let on_kick = Arc::new(on_kick);
        let on_drop = Arc::new(on_drop);
        for i in 0..self.size {
            let s = TcpStream::connect(&self.upstream).await?;
            self.stats.connects.fetch_add(1, Ordering::SeqCst);
            let (rd, wr) = s.into_split();
            self.slots.lock().unwrap()[i] = Some(Arc::new(AsyncMutex::new(wr)));
            let slots = self.slots.clone();
            let stats = self.stats.clone();
            let up = self.upstream.clone();
            let f = on_frame.clone();
            let k = on_kick.clone();
            let d = on_drop.clone();
            let (b0, bmax) = (self.backoff_ms, self.max_backoff_ms);
            tokio::spawn(async move {
                let mut rd = rd;
                loop {
                    // 读循环：按 $ 切分网关帧并以 %A<cid>/#1…!$ 或 %<cid>/#…!$ 解包路由
                    let mut gbuf: Vec<u8> = Vec::new();
                    let mut buf = vec![0u8; 8192];
                    loop {
                        let n = match rd.read(&mut buf).await {
                            Ok(0) | Err(_) => break,
                            Ok(n) => n,
                        };
                        for wire in feed_gateway(&mut gbuf, &buf[..n]) {
                            if let Some(GatewayDownstream::Kick { conn_id }) =
                                gateway_parse_downstream(&wire)
                            {
                                k(conn_id);
                            } else if let Some((conn, inner)) = gateway_unwrap(&wire) {
                                f(conn, inner);
                            }
                        }
                    }
                    // 断开：槽置空 + 通知上层
                    slots.lock().unwrap()[i] = None;
                    stats.drop_events.fetch_add(1, Ordering::SeqCst);
                    d();
                    // 指数退避重连（封顶）
                    let mut backoff = b0;
                    loop {
                        tokio::time::sleep(Duration::from_millis(backoff)).await;
                        match TcpStream::connect(&up).await {
                            Ok(s) => {
                                let (r, w) = s.into_split();
                                rd = r;
                                slots.lock().unwrap()[i] = Some(Arc::new(AsyncMutex::new(w)));
                                stats.reconnects.fetch_add(1, Ordering::SeqCst);
                                break;
                            }
                            Err(_) => backoff = (backoff * 2).min(bmax),
                        }
                    }
                }
            });
        }
        Ok(())
    }

    /// 轮转选一条可用连接写出；全部不可用 → Err（调用方据此踢线）。
    pub async fn send(&self, wire: &[u8]) -> std::io::Result<()> {
        let n = self.slots.lock().unwrap().len();
        let start = self.next.fetch_add(1, Ordering::SeqCst);
        for k in 0..n {
            let idx = (start + k) % n;
            let w = self.slots.lock().unwrap()[idx].clone();
            if let Some(w) = w {
                let mut g = w.lock().await;
                if g.write_all(wire).await.is_ok() {
                    return Ok(());
                }
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::ConnectionAborted,
            "no backend connection available",
        ))
    }

    /// 当前可用连接数（监控用）。
    pub fn available(&self) -> usize {
        self.slots
            .lock()
            .unwrap()
            .iter()
            .filter(|s| s.is_some())
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openm2_proto::{ClientFrame, MessageHeader, gateway_wrap};
    use tokio::net::TcpListener;
    use tokio::task::JoinHandle;

    type Handles = Arc<Mutex<Vec<JoinHandle<()>>>>;
    type Frames = Arc<Mutex<Vec<(u32, Vec<u8>)>>>;

    /// 多连接 mock 上游：每连接 echo（wrap 回发）；返回 abort 句柄以便模拟断线。
    async fn mock_multi() -> (std::net::SocketAddr, Handles) {
        let lis = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = lis.local_addr().unwrap();
        let handles: Handles = Arc::new(Mutex::new(Vec::new()));
        let h2 = handles.clone();
        tokio::spawn(async move {
            loop {
                let Ok((s, _)) = lis.accept().await else {
                    break;
                };
                let h = tokio::spawn(async move {
                    let (mut rd, mut wr) = s.into_split();
                    let mut gbuf: Vec<u8> = Vec::new();
                    let mut buf = [0u8; 8192];
                    loop {
                        let n = match rd.read(&mut buf).await {
                            Ok(0) | Err(_) => break,
                            Ok(n) => n,
                        };
                        for wire in feed_gateway(&mut gbuf, &buf[..n]) {
                            if let Some((c, inner)) = gateway_unwrap(&wire)
                                && wr.write_all(&gateway_wrap(c, &inner)).await.is_err()
                            {
                                return;
                            }
                        }
                    }
                });
                h2.lock().unwrap().push(h);
            }
        });
        (addr, handles)
    }

    async fn wait_until(f: impl Fn() -> bool) {
        for _ in 0..400 {
            if f() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("wait_until timeout");
    }

    /// F5.11 验收测试名：gate_backend_pool_tests。
    #[tokio::test]
    async fn gate_backend_pool_tests() {
        let (addr, handles) = mock_multi().await;
        let pool = Arc::new(BackendPool::new(addr.to_string(), 2).with_backoff(20, 200));
        let got: Frames = Arc::new(Mutex::new(Vec::new()));
        let g2 = got.clone();
        let drops = Arc::new(AtomicU64::new(0));
        let d2 = drops.clone();
        pool.start(
            move |c, inner| g2.lock().unwrap().push((c, inner)),
            move || {
                d2.fetch_add(1, Ordering::SeqCst);
            },
        )
        .await
        .unwrap();
        assert_eq!(pool.stats.connects.load(Ordering::SeqCst), 2);
        assert_eq!(pool.available(), 2);
        // 双槽轮转写出均能 echo 回来
        let frame = ClientFrame::new(MessageHeader::new(2000), b"").to_wire();
        pool.send(&gateway_wrap(7, &frame)).await.unwrap();
        pool.send(&gateway_wrap(8, &frame)).await.unwrap();
        let inner_expected = &frame[1..frame.len() - 1];
        wait_until(|| {
            let g = got.lock().unwrap();
            g.iter()
                .any(|(c, f)| *c == 7 && f.as_slice() == inner_expected)
                && g.iter()
                    .any(|(c, f)| *c == 8 && f.as_slice() == inner_expected)
        })
        .await;
        // 上游全部断开 → 自动重连（指数退避），重连后可继续转发
        for h in handles.lock().unwrap().drain(..) {
            h.abort();
        }
        wait_until(|| pool.stats.reconnects.load(Ordering::SeqCst) >= 2).await;
        assert!(drops.load(Ordering::SeqCst) >= 2);
        assert_eq!(pool.available(), 2);
        got.lock().unwrap().clear();
        pool.send(&gateway_wrap(9, &frame)).await.unwrap();
        wait_until(|| got.lock().unwrap().iter().any(|(c, _)| *c == 9)).await;
    }

    #[tokio::test]
    async fn pool_start_fails_when_upstream_down() {
        // 占用后释放的端口：无人监听
        let lis = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = lis.local_addr().unwrap();
        drop(lis);
        let pool = BackendPool::new(addr.to_string(), 1);
        assert!(pool.start(|_, _| {}, || {}).await.is_err());
        // 无可用连接 → send 报错（调用方踢线语义）
        assert!(pool.send(b"x").await.is_err());
        assert_eq!(pool.available(), 0);
    }

    #[tokio::test]
    async fn pool_reconnect_backoff_capped() {
        let (addr, handles) = mock_multi().await;
        let pool = BackendPool::new(addr.to_string(), 1).with_backoff(10, 40);
        let got: Frames = Arc::new(Mutex::new(Vec::new()));
        let g2 = got.clone();
        pool.start(move |c, inner| g2.lock().unwrap().push((c, inner)), || {})
            .await
            .unwrap();
        let frame = ClientFrame::new(MessageHeader::new(2000), b"").to_wire();
        // start 返回仅保证 TCP 连通；等 mock accept 登记句柄，否则首轮 drain 落空
        wait_until(|| !handles.lock().unwrap().is_empty()).await;
        // 连续断线 3 轮：每轮 abort 上游 → 等重连 → 发帧等 echo（端到端确认连接就绪）
        for round in 0..3u32 {
            let before = pool.stats.reconnects.load(Ordering::SeqCst);
            for h in handles.lock().unwrap().drain(..) {
                h.abort();
            }
            wait_until(|| pool.stats.reconnects.load(Ordering::SeqCst) > before).await;
            wait_until(|| pool.available() == 1).await;
            let conn = 100 + round;
            got.lock().unwrap().clear();
            pool.send(&gateway_wrap(conn, &frame)).await.unwrap();
            wait_until(|| got.lock().unwrap().iter().any(|(c, _)| *c == conn)).await;
        }
        assert_eq!(pool.stats.drop_events.load(Ordering::SeqCst), 3);
        assert_eq!(pool.stats.reconnects.load(Ordering::SeqCst), 3);
        assert_eq!(pool.available(), 1);
    }
}
