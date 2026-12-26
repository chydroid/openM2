//! 监听器：accept 循环 + 连接数/每 IP 上限（详细规划 §3.2）。

use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

use crate::rate::IpLimiter;

/// 监听器配置（默认 0=不限）。
#[derive(Debug, Clone, Default)]
pub struct ListenerConfig {
    /// 总连接数上限（0=不限）。
    pub max_connections: usize,
    /// 每 IP 连接数上限（0=不限，对齐 MaxConnectOfIP）。
    pub max_per_ip: usize,
}

/// 已接受连接（含对端地址与释放守卫）。
#[derive(Debug)]
pub struct Accepted {
    pub stream: TcpStream,
    pub peer: SocketAddr,
    guard: Arc<ConnGuard>,
}

impl Accepted {
    /// 连接计数守卫（Drop 时释放总数与每 IP 计数）。
    pub fn guard(&self) -> Arc<ConnGuard> {
        self.guard.clone()
    }
}

/// 连接计数守卫：持有期间计入总数/每 IP；Drop 释放。
#[derive(Debug)]
pub struct ConnGuard {
    peer_ip: std::net::IpAddr,
    total: Arc<AtomicUsize>,
    ip_lim: Arc<Mutex<IpLimiter>>,
}

impl Drop for ConnGuard {
    fn drop(&mut self) {
        self.total.fetch_sub(1, Ordering::SeqCst);
        self.ip_lim
            .lock()
            .expect("ip limiter lock poisoned")
            .release(self.peer_ip);
    }
}

/// 共享监听器：accept 返回 Accepted 或拒绝原因。
pub struct Listener {
    inner: TcpListener,
    config: ListenerConfig,
    total: Arc<AtomicUsize>,
    ip_lim: Arc<Mutex<IpLimiter>>,
}

/// accept 拒绝原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reject {
    TotalCap,
    PerIpCap,
}

impl Listener {
    pub async fn bind(addr: &str, config: ListenerConfig) -> std::io::Result<Self> {
        let inner = TcpListener::bind(addr).await?;
        Ok(Self {
            inner,
            total: Arc::new(AtomicUsize::new(0)),
            ip_lim: Arc::new(Mutex::new(IpLimiter::new(config.max_per_ip))),
            config,
        })
    }

    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.inner.local_addr()
    }

    pub fn active_connections(&self) -> usize {
        self.total.load(Ordering::SeqCst)
    }

    /// 接受一条连接；超限立即关闭 socket 并返回 Reject。
    pub async fn accept(&self) -> std::io::Result<Result<Accepted, Reject>> {
        let (stream, peer) = self.inner.accept().await?;
        let total = self.total.load(Ordering::SeqCst);
        if self.config.max_connections > 0 && total >= self.config.max_connections {
            drop(stream);
            return Ok(Err(Reject::TotalCap));
        }
        if !self
            .ip_lim
            .lock()
            .expect("ip limiter lock poisoned")
            .acquire(peer.ip())
        {
            drop(stream);
            return Ok(Err(Reject::PerIpCap));
        }
        self.total.fetch_add(1, Ordering::SeqCst);
        let guard = Arc::new(ConnGuard {
            peer_ip: peer.ip(),
            total: self.total.clone(),
            ip_lim: self.ip_lim.clone(),
        });
        Ok(Ok(Accepted {
            stream,
            peer,
            guard,
        }))
    }

    /// accept 循环：每条接受的连接经 channel 交给上层；拒绝仅计数。
    /// 返回 (接收端, 拒绝计数句柄)；上层 drop 接收端即停止循环。
    pub fn serve(self: Arc<Self>, backlog: usize) -> (mpsc::Receiver<Accepted>, Arc<AtomicUsize>) {
        let (tx, rx) = mpsc::channel(backlog.max(1));
        let rejected = Arc::new(AtomicUsize::new(0));
        let rej = rejected.clone();
        tokio::spawn(async move {
            loop {
                match self.accept().await {
                    Ok(Ok(acc)) => {
                        if tx.send(acc).await.is_err() {
                            break;
                        }
                    }
                    Ok(Err(_)) => {
                        rej.fetch_add(1, Ordering::SeqCst);
                    }
                    Err(_) => break,
                }
            }
        });
        (rx, rejected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn per_ip_cap_rejects_and_releases() {
        let lis = Listener::bind(
            "127.0.0.1:0",
            ListenerConfig {
                max_connections: 0,
                max_per_ip: 2,
            },
        )
        .await
        .unwrap();
        let addr = lis.local_addr().unwrap();
        let c1 = TcpStream::connect(addr).await.unwrap();
        let a1 = lis.accept().await.unwrap().unwrap();
        let c2 = TcpStream::connect(addr).await.unwrap();
        let a2 = lis.accept().await.unwrap().unwrap();
        assert_eq!(lis.active_connections(), 2);
        let _c3 = TcpStream::connect(addr).await.unwrap();
        assert!(matches!(lis.accept().await.unwrap(), Err(Reject::PerIpCap)));
        // 释放一条后可再接
        drop(a1);
        drop(c1);
        let _c4 = TcpStream::connect(addr).await.unwrap();
        assert!(lis.accept().await.unwrap().is_ok());
        drop(a2);
        drop(c2);
    }

    #[tokio::test]
    async fn total_cap_rejects() {
        let lis = Listener::bind(
            "127.0.0.1:0",
            ListenerConfig {
                max_connections: 1,
                max_per_ip: 0,
            },
        )
        .await
        .unwrap();
        let addr = lis.local_addr().unwrap();
        let _c1 = TcpStream::connect(addr).await.unwrap();
        let a1 = lis.accept().await.unwrap().unwrap();
        let _c2 = TcpStream::connect(addr).await.unwrap();
        assert!(matches!(lis.accept().await.unwrap(), Err(Reject::TotalCap)));
        assert_eq!(lis.active_connections(), 1);
        drop(a1);
        assert_eq!(lis.active_connections(), 0);
    }
}
