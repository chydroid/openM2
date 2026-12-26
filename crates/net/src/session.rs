//! TCP 会话：每连接读/写 task + bounded 写队列背压（详细规划 §3.2）。
//!
//! 读路径：socket → FrameScanner → inbound mpsc（帧字节，含定界符）。
//! 写路径：`SessionHandle::send` → bounded 队列 → 写 task → socket；
//! 队列满按策略处理（Disconnect 断连 / DropOldest 丢最旧）。

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use openm2_proto::FrameScanner;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, Notify};

use crate::error::NetError;

/// 背压策略：写队列满时的处理（对齐 RunGate [Switch] 组语义，§3.2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BackpressurePolicy {
    /// 满则断连（默认，防慢客户端拖垮网关）。
    #[default]
    Disconnect,
    /// 丢弃最旧帧（仅适用于可丢的状态广播）。
    DropOldest,
}

/// 会话配置。
#[derive(Debug, Clone)]
pub struct SessionConfig {
    /// 写队列容量（帧数）。
    pub write_queue_cap: usize,
    pub policy: BackpressurePolicy,
    /// 读缓冲单次 read 字节数。
    pub read_buf_size: usize,
}

impl Default for SessionConfig {
    fn default() -> Self {
        Self {
            write_queue_cap: 64,
            policy: BackpressurePolicy::Disconnect,
            read_buf_size: 8192,
        }
    }
}

struct Shared {
    queue: Mutex<VecDeque<Vec<u8>>>,
    notify: Notify,
    closed: AtomicBool,
    cap: usize,
    policy: BackpressurePolicy,
}

impl Shared {
    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }
}

/// 会话写端句柄（可 Clone，供逻辑层持有）。
#[derive(Clone)]
pub struct SessionHandle {
    shared: Arc<Shared>,
}

impl SessionHandle {
    /// 入队一帧；队列满按策略：Disconnect → 关闭会话并返回 QueueFull；
    /// DropOldest → 丢最旧帧后入队。
    pub fn send(&self, frame: Vec<u8>) -> Result<(), NetError> {
        let s = &self.shared;
        if s.is_closed() {
            return Err(NetError::Closed);
        }
        let mut q = s.queue.lock().expect("queue lock poisoned");
        if q.len() >= s.cap {
            match s.policy {
                BackpressurePolicy::Disconnect => {
                    drop(q);
                    s.close();
                    return Err(NetError::QueueFull);
                }
                BackpressurePolicy::DropOldest => {
                    q.pop_front();
                }
            }
        }
        q.push_back(frame);
        drop(q);
        s.notify.notify_one();
        Ok(())
    }

    pub fn close(&self) {
        self.shared.close();
    }

    pub fn is_closed(&self) -> bool {
        self.shared.is_closed()
    }

    /// 当前队列深度（监控用）。
    pub fn queue_len(&self) -> usize {
        self.shared.queue.lock().expect("queue lock poisoned").len()
    }
}

/// 启动会话读写 task。返回 (写句柄, 入站帧接收端)。
/// 任一方向结束即关闭整个会话（读写 task 自行退出）。
pub fn spawn_session(
    stream: TcpStream,
    config: SessionConfig,
) -> (SessionHandle, mpsc::Receiver<Vec<u8>>) {
    let shared = Arc::new(Shared {
        queue: Mutex::new(VecDeque::new()),
        notify: Notify::new(),
        closed: AtomicBool::new(false),
        cap: config.write_queue_cap.max(1),
        policy: config.policy,
    });
    let handle = SessionHandle {
        shared: shared.clone(),
    };
    let (in_tx, in_rx) = mpsc::channel::<Vec<u8>>(config.write_queue_cap.max(1));
    let (mut rd, mut wr) = stream.into_split();

    // 写 task：队列 → socket
    {
        let shared = shared.clone();
        tokio::spawn(async move {
            loop {
                let frame = {
                    let mut q = shared.queue.lock().expect("queue lock poisoned");
                    q.pop_front()
                };
                match frame {
                    Some(f) => {
                        if wr.write_all(&f).await.is_err() {
                            break;
                        }
                    }
                    None => {
                        if shared.is_closed() {
                            break;
                        }
                        shared.notify.notified().await;
                    }
                }
            }
            shared.close();
            let _ = wr.shutdown().await;
        });
    }

    // 读 task：socket → FrameScanner → inbound
    {
        let shared = shared.clone();
        tokio::spawn(async move {
            let mut scanner = FrameScanner::new();
            let mut buf = vec![0u8; config.read_buf_size.max(1024)];
            loop {
                if shared.is_closed() {
                    break;
                }
                let n = match rd.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                for frame in scanner.feed(&buf[..n]) {
                    if in_tx.send(frame).await.is_err() {
                        shared.close();
                        return;
                    }
                }
            }
            shared.close();
        });
    }

    (handle, in_rx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use openm2_proto::{ClientFrame, MessageHeader};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn echo_roundtrip() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let (handle, mut inbound) = spawn_session(stream, SessionConfig::default());
            while let Some(f) = inbound.recv().await {
                if handle.send(f).is_err() {
                    break;
                }
            }
        });
        let mut client = TcpStream::connect(addr).await.unwrap();
        let frame = ClientFrame::new(MessageHeader::new(2001), b"").to_wire();
        client.write_all(&frame).await.unwrap();
        let mut buf = vec![0u8; 64];
        let n = client.read(&mut buf).await.unwrap();
        assert_eq!(&buf[..n], &frame[..]);
    }

    #[tokio::test]
    async fn backpressure_disconnect_on_full() {
        // 不启动写 task 的消费端：直接构造 Shared 模拟满队列
        let shared = Arc::new(Shared {
            queue: Mutex::new(VecDeque::new()),
            notify: Notify::new(),
            closed: AtomicBool::new(false),
            cap: 2,
            policy: BackpressurePolicy::Disconnect,
        });
        let h = SessionHandle {
            shared: shared.clone(),
        };
        assert!(h.send(vec![1]).is_ok());
        assert!(h.send(vec![2]).is_ok());
        assert!(matches!(h.send(vec![3]), Err(NetError::QueueFull)));
        assert!(h.is_closed());
        assert!(matches!(h.send(vec![4]), Err(NetError::Closed)));
    }

    #[tokio::test]
    async fn backpressure_drop_oldest() {
        let shared = Arc::new(Shared {
            queue: Mutex::new(VecDeque::new()),
            notify: Notify::new(),
            closed: AtomicBool::new(false),
            cap: 2,
            policy: BackpressurePolicy::DropOldest,
        });
        let h = SessionHandle {
            shared: shared.clone(),
        };
        h.send(vec![1]).unwrap();
        h.send(vec![2]).unwrap();
        h.send(vec![3]).unwrap(); // 丢 1
        assert!(!h.is_closed());
        let q = shared.queue.lock().unwrap();
        assert_eq!(*q, VecDeque::from(vec![vec![2], vec![3]]));
    }
}
