//! TCP 接收器（P3-T04，F8.1 原生链路；log.md §2）。
//!
//! JSON-lines：每行一条 UTF-8 JSON；非法/超长行丢弃计数，不断连接。
//! 单连接读缓冲上限 2×MAX_LINE_BYTES（防无换行洪水）；超限断开该连接。

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use crate::record::{LogRecord, MAX_LINE_BYTES};
use crate::store::LogStore;

/// 接收统计（监控/测试断言）。
#[derive(Debug, Default)]
pub struct ReceiverStats {
    pub accepted: AtomicU64,
    pub dropped: AtomicU64,
    pub connections: AtomicU64,
}

/// 接收器句柄：绑定后可取实际地址（测试用 :0）。
pub struct Receiver {
    listener: TcpListener,
    store: LogStore,
    stats: Arc<ReceiverStats>,
}

impl Receiver {
    pub async fn bind(addr: &str, store: LogStore) -> std::io::Result<Self> {
        Ok(Self {
            listener: TcpListener::bind(addr).await?,
            store,
            stats: Arc::new(ReceiverStats::default()),
        })
    }

    pub fn local_addr(&self) -> std::io::Result<std::net::SocketAddr> {
        self.listener.local_addr()
    }

    pub fn stats(&self) -> Arc<ReceiverStats> {
        self.stats.clone()
    }

    /// 服务循环（调用方 spawn；shutdown 由 abort 控制，与 center supervisor 一致）。
    pub async fn serve(self) -> std::io::Result<()> {
        loop {
            let (stream, _) = self.listener.accept().await?;
            self.stats.connections.fetch_add(1, Ordering::Relaxed);
            let store = self.store.clone();
            let stats = self.stats.clone();
            tokio::spawn(async move {
                let _ = handle_conn(stream, store, stats).await;
            });
        }
    }
}

/// 处理单连接：按行解析入库；坏行丢弃计数；无换行洪水断开。
async fn handle_conn(
    stream: TcpStream,
    store: LogStore,
    stats: Arc<ReceiverStats>,
) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    loop {
        line.clear();
        // 限长读取：read_line 无上限，用 take 防单行洪水
        let n = (&mut reader)
            .take((MAX_LINE_BYTES * 2) as u64)
            .read_line(&mut line)
            .await?;
        if n == 0 {
            return Ok(()); // EOF
        }
        if !line.ends_with('\n') && line.len() >= MAX_LINE_BYTES * 2 {
            return Ok(()); // 无换行洪水：断开该连接
        }
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            continue;
        }
        match LogRecord::parse_line(trimmed) {
            Ok(rec) => match store.insert(&rec).await {
                Ok(_) => {
                    stats.accepted.fetch_add(1, Ordering::Relaxed);
                }
                Err(_) => {
                    stats.dropped.fetch_add(1, Ordering::Relaxed);
                }
            },
            Err(_) => {
                stats.dropped.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::LogQuery;
    use tokio::io::AsyncWriteExt;

    /// F8.1 端到端：TCP 发送 JSON-lines → 入库可查；坏行丢弃不断连接。
    #[tokio::test]
    async fn end_to_end_receive_store_query() {
        let store = LogStore::open_memory().await.unwrap();
        let rx = Receiver::bind("127.0.0.1:0", store.clone()).await.unwrap();
        let addr = rx.local_addr().unwrap();
        let stats = rx.stats();
        let task = tokio::spawn(rx.serve());

        let mut s = TcpStream::connect(addr).await.unwrap();
        let payload = concat!(
            "{\"ts\":100,\"category\":\"login\",\"account\":\"a1\",\"message\":\"ok\"}\n",
            "this is not json\n",
            "{\"ts\":200,\"category\":\"chat\",\"char\":\"Hero\",\"message\":\"hi\"}\n",
            "{\"ts\":300,\"category\":\"hack\"}\n",
            "\n",
            "{\"ts\":400,\"category\":\"trade\",\"account\":\"a1\",\"extra\":{\"gold\":50}}\n",
        );
        s.write_all(payload.as_bytes()).await.unwrap();
        s.shutdown().await.unwrap();
        // 等接收完成（轮询计数，预算 5s）
        for _ in 0..100 {
            if stats.accepted.load(Ordering::Relaxed) >= 3 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert_eq!(stats.accepted.load(Ordering::Relaxed), 3);
        assert_eq!(stats.dropped.load(Ordering::Relaxed), 2);
        assert_eq!(stats.connections.load(Ordering::Relaxed), 1);
        let got = store.query(&LogQuery::default()).await.unwrap();
        assert_eq!(
            got.iter().map(|r| r.ts).collect::<Vec<_>>(),
            vec![100, 200, 400]
        );
        assert_eq!(got[2].extra["gold"], 50);
        task.abort();
    }

    /// 多连接并发 + 无换行洪水断开（不影响其他连接）。
    #[tokio::test]
    async fn concurrent_connections_and_flood_cut() {
        let store = LogStore::open_memory().await.unwrap();
        let rx = Receiver::bind("127.0.0.1:0", store.clone()).await.unwrap();
        let addr = rx.local_addr().unwrap();
        let stats = rx.stats();
        let task = tokio::spawn(rx.serve());

        // 洪水连接：无换行超长数据 → 被断开
        let flood = tokio::spawn(async move {
            let mut s = TcpStream::connect(addr).await.unwrap();
            let junk = vec![b'x'; MAX_LINE_BYTES * 3];
            let _ = s.write_all(&junk).await; // 对端断开后写失败，忽略
            let _ = s.shutdown().await;
        });
        // 正常连接：洪水期间仍能入库
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(b"{\"ts\":9,\"category\":\"other\",\"message\":\"alive\"}\n")
            .await
            .unwrap();
        s.shutdown().await.unwrap();
        flood.await.unwrap();
        for _ in 0..100 {
            if stats.accepted.load(Ordering::Relaxed) >= 1 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert_eq!(store.count().await.unwrap(), 1);
        assert!(stats.connections.load(Ordering::Relaxed) >= 2);
        task.abort();
    }
}
