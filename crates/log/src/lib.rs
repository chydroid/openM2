//! openm2-log：结构化日志服务（P3-T04，F8；docs/protocol/log.md）。
//!
//! 原生链路：TCP :10000 JSON-lines 接收 → SQLite(WAL) 分类存储 → 多条件查询/导出。
//! LFM2 .nlf 二进制兼容接收延后（log.md §1.2，待 REA 布局证据）。

pub mod receiver;
pub mod record;
pub mod store;

pub use receiver::{Receiver, ReceiverStats};
pub use record::{CATEGORIES, LEVELS, LogRecord, MAX_LINE_BYTES, RecordError};
pub use store::{DEFAULT_LIMIT, LogError, LogQuery, LogStore, MAX_LIMIT, RetentionPolicy};
