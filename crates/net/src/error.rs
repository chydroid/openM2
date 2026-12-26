//! net 域错误。

use thiserror::Error;

#[derive(Debug, Error)]
pub enum NetError {
    /// 写队列满且策略为 Disconnect（慢客户端，防拖垮网关）。
    #[error("write queue full, disconnecting slow client")]
    QueueFull,
    /// 会话已关闭。
    #[error("session closed")]
    Closed,
    /// IO 错误。
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}
