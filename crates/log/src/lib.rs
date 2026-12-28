//! openm2-log：结构化日志服务（P3-T04，F8；docs/protocol/log.md）。
//!
//! 原生链路：TCP :10000 JSON-lines 接收 → SQLite(WAL) 分类存储 → 多条件查询/导出。
//! LFM2 `.nlf` 落盘二进制格式解析/导入见 `nlf` 模块（docs/protocol/log.md §1.2）。

pub mod lfm2_udp;
pub mod nlf;
pub mod receiver;
pub mod record;
pub mod store;

pub use lfm2_udp::{Lfm2UdpError, Lfm2UdpReceiver, Lfm2UdpStats, parse_lfm2_datagram};
pub use nlf::NlfRecord;

pub use receiver::{Receiver, ReceiverStats};
pub use record::{CATEGORIES, LEVELS, LogRecord, MAX_LINE_BYTES, RecordError};
pub use store::{DEFAULT_LIMIT, LogError, LogQuery, LogStore, MAX_LIMIT, RetentionPolicy};
