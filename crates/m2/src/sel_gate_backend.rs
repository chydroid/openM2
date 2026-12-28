//! 面向原版 LFM2 SelGate 的 TCP 后端服务（监听默认 `:5100`，协议 `selgate.md` §7/§8）。
//!
//! 单连接即一个 SelGate 实例；`SelBackendHub` 负责 `%…$` 流切分、会话表与选角裁决，
//! 本模块只负责 socket 读写、心跳保活（`%+<n>$`）与空闲超时清理。纯协议层测试见
//! `openm2-proto` 的 `sel_backend` 单元测试，本模块提供网络层回环测试辅助接口。

use std::time::{Duration, Instant};

use openm2_proto::sel_backend::{SelBackendHub, wrap_heartbeat};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time;

use openm2_proto::ProtoError;

/// 后端服务运行参数。
#[derive(Debug, Clone)]
pub struct SelBackendConfig {
    pub listen: String,
    /// 网关会话无上行数据的超时时间（对应 `ClientTimeOutTime2` 语义）。
    pub idle_timeout: Duration,
    /// 向空闲网关发送 `%+…$` 保活帧的间隔。
    pub heartbeat_interval: Duration,
}

impl Default for SelBackendConfig {
    fn default() -> Self {
        Self {
            listen: "127.0.0.1:5100".into(),
            idle_timeout: Duration::from_secs(180),
            heartbeat_interval: Duration::from_secs(30),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SelBackendServeError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("proto: {0}")]
    Proto(#[from] ProtoError),
}

fn now_ms(start: Instant) -> u64 {
    start.elapsed().as_millis() as u64
}

/// 服务单个原版 SelGate 连接，直到对端关闭或读取出错。
pub async fn serve_connection(
    mut stream: TcpStream,
    idle_timeout: Duration,
    heartbeat_interval: Duration,
) -> Result<usize, SelBackendServeError> {
    let start = Instant::now();
    let mut hub = SelBackendHub::new();
    let mut buf = [0u8; 8192];
    let mut tick = 0u32;
    let mut total_replies = 0usize;
    // 周期心跳与空闲会话清扫必须独立于 socket 读活动计时：
    // 否则每次心跳或任意一个活跃会话上行都会重置 `idle_timeout`，使空闲会话永不被 `expire`。
    let beat_period = heartbeat_interval.max(Duration::from_millis(10));
    let sweep_period = (idle_timeout.min(beat_period) / 2).max(Duration::from_millis(10));
    let mut beat_timer = time::interval(beat_period);
    beat_timer.set_missed_tick_behavior(time::MissedTickBehavior::Delay);
    beat_timer.tick().await;
    let mut sweep_timer = time::interval(sweep_period);
    sweep_timer.set_missed_tick_behavior(time::MissedTickBehavior::Delay);
    sweep_timer.tick().await;
    loop {
        tokio::select! {
            n = stream.read(&mut buf) => {
                let n = n?;
                if n == 0 {
                    break;
                }
                let (out, _closed) = hub.feed(&buf[..n], now_ms(start))?;
                if !out.is_empty() {
                    total_replies += 1;
                    stream.write_all(&out).await?;
                }
            }
            _ = beat_timer.tick() => {
                tick = tick.wrapping_add(1);
                stream.write_all(&wrap_heartbeat(tick)).await?;
            }
            _ = sweep_timer.tick() => {
                let kicks = hub.expire(now_ms(start), idle_timeout.as_millis() as u64);
                for k in kicks {
                    stream.write_all(&k).await?;
                }
            }
        }
    }
    Ok(total_replies)
}

/// 在 `cfg.listen` 上监听并逐连接服务原版 SelGate。
pub async fn serve(cfg: SelBackendConfig) -> Result<(), SelBackendServeError> {
    let listener = TcpListener::bind(&cfg.listen).await?;
    loop {
        let (stream, _) = listener.accept().await?;
        let (idle, beat) = (cfg.idle_timeout, cfg.heartbeat_interval);
        tokio::spawn(async move {
            let _ = serve_connection(stream, idle, beat).await;
        });
    }
}

/// 绑定并返回监听地址（便于调用方传 `"127.0.0.1:0"` 获取系统分配端口后运行 accept 循环）。
pub async fn bind_listener(addr: &str) -> std::io::Result<TcpListener> {
    TcpListener::bind(addr).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use openm2_proto::SelRequest;

    #[tokio::test]
    async fn idle_session_expires_even_while_heartbeat_ticks() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            serve_connection(
                stream,
                Duration::from_millis(120),
                Duration::from_millis(30),
            )
            .await
            .unwrap();
        });

        let mut client = TcpStream::connect(addr).await.unwrap();
        client
            .write_all(b"%O42/127.0.0.1/127.0.0.1$")
            .await
            .unwrap();

        // 持续续期约 300ms（远超 120ms 空闲阈值）：验证会话不会因服务端心跳或清扫误判过期。
        let active_until = Instant::now() + Duration::from_millis(300);
        let mut tmp = [0u8; 512];
        while Instant::now() < active_until {
            let n = time::timeout(Duration::from_millis(300), client.read(&mut tmp))
                .await
                .expect("heartbeat should arrive while active")
                .unwrap();
            assert!(n > 0);
            let q = SelRequest::QueryChr(vec![]);
            client.write_all(&q.to_gateway_wire(42)).await.unwrap();
        }

        // 停止上行后：即使服务端继续发心跳，空闲会话也应在超时后收到 `%+-42$` 踢线。
        let mut acc = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            let n = time::timeout(Duration::from_millis(500), client.read(&mut tmp))
                .await
                .expect("kick frame should arrive")
                .unwrap();
            assert!(n > 0, "connection closed before kick frame");
            acc.extend_from_slice(&tmp[..n]);
            let kick = b"%+-42$";
            if acc.windows(kick.len()).any(|w| w == kick) {
                server.abort();
                return;
            }
        }
        server.abort();
        panic!("expected %+-42$ kick after idle timeout");
    }
}
