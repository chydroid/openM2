//! 日志记录 schema（P3-T04，F8.7；docs/protocol/log.md §2.1）。
//!
//! tracing 字段约定：conn_id/account/char/map；分类 login/trade/chat/item/gold/other。
//! JSON-lines 单行上限 64 KiB；非法行丢弃计数（receiver 层）。

use serde::{Deserialize, Serialize};

/// 单行 JSON 上限（log.md §2.1）。
pub const MAX_LINE_BYTES: usize = 64 * 1024;

/// 合法分类（F8.2）。
pub const CATEGORIES: [&str; 6] = ["login", "trade", "chat", "item", "gold", "other"];
/// 合法级别（F8.7）。
pub const LEVELS: [&str; 5] = ["trace", "debug", "info", "warn", "error"];

/// 结构化日志记录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogRecord {
    /// Unix 秒。
    pub ts: i64,
    pub category: String,
    #[serde(default = "default_level")]
    pub level: String,
    #[serde(default)]
    pub account: String,
    #[serde(default)]
    pub char: String,
    #[serde(default)]
    pub map: String,
    #[serde(default)]
    pub conn_id: i64,
    #[serde(default)]
    pub message: String,
    #[serde(default = "default_extra")]
    pub extra: serde_json::Value,
}

fn default_level() -> String {
    "info".into()
}

fn default_extra() -> serde_json::Value {
    serde_json::json!({})
}

/// 解析错误。
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RecordError {
    #[error("line too long: {0} bytes")]
    TooLong(usize),
    #[error("invalid json: {0}")]
    Json(String),
    #[error("unknown category: {0}")]
    Category(String),
    #[error("unknown level: {0}")]
    Level(String),
}

impl LogRecord {
    /// 校验分类/级别（ts 允许任意 i64，测试注入）。
    pub fn validate(&self) -> Result<(), RecordError> {
        if !CATEGORIES.contains(&self.category.as_str()) {
            return Err(RecordError::Category(self.category.clone()));
        }
        if !LEVELS.contains(&self.level.as_str()) {
            return Err(RecordError::Level(self.level.clone()));
        }
        Ok(())
    }

    /// 解析一行 JSON（含长度/字段校验）。
    pub fn parse_line(line: &str) -> Result<Self, RecordError> {
        if line.len() > MAX_LINE_BYTES {
            return Err(RecordError::TooLong(line.len()));
        }
        let rec: Self = serde_json::from_str(line).map_err(|e| RecordError::Json(e.to_string()))?;
        rec.validate()?;
        Ok(rec)
    }

    /// 序列化为一行 JSON（导出/回放重灌，F8.5）。
    pub fn to_line(&self) -> String {
        serde_json::to_string(self).expect("LogRecord serializable")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_defaults_and_roundtrip() {
        let r = LogRecord::parse_line(r#"{"ts":100,"category":"login"}"#).unwrap();
        assert_eq!(r.level, "info");
        assert_eq!(r.account, "");
        assert_eq!(r.conn_id, 0);
        assert_eq!(r.extra, serde_json::json!({}));
        let line = r.to_line();
        assert_eq!(LogRecord::parse_line(&line).unwrap(), r);
    }

    #[test]
    fn full_fields_and_tracing_convention() {
        let line = r#"{"ts":1700000000,"category":"chat","level":"warn","account":"a1","char":"Hero","map":"0","conn_id":42,"message":"filtered","extra":{"channel":"say"}}"#;
        let r = LogRecord::parse_line(line).unwrap();
        assert_eq!(r.account, "a1");
        assert_eq!(r.char, "Hero");
        assert_eq!(r.map, "0");
        assert_eq!(r.conn_id, 42);
        assert_eq!(r.extra["channel"], "say");
    }

    #[test]
    fn rejects_bad_category_level_json_and_length() {
        assert!(matches!(
            LogRecord::parse_line(r#"{"ts":1,"category":"hack"}"#),
            Err(RecordError::Category(_))
        ));
        assert!(matches!(
            LogRecord::parse_line(r#"{"ts":1,"category":"login","level":"fatal"}"#),
            Err(RecordError::Level(_))
        ));
        assert!(matches!(
            LogRecord::parse_line("not json"),
            Err(RecordError::Json(_))
        ));
        let long = format!(
            "{{\"ts\":1,\"category\":\"login\",\"message\":\"{}\"}}",
            "x".repeat(MAX_LINE_BYTES)
        );
        assert!(matches!(
            LogRecord::parse_line(&long),
            Err(RecordError::TooLong(_))
        ));
    }
}
