//! 共享域错误（库 crate 用 thiserror，详细规划 §2.3）。

use thiserror::Error;

/// core 层域错误。上层 crate 用 `#[from]` 包装进各自域错误。
#[derive(Debug, Error, PartialEq, Eq)]
pub enum CoreError {
    /// 名字非法（长度/字符集不合规；具体规则由各服务配置决定）。
    #[error("invalid name: {0}")]
    InvalidName(String),

    /// 坐标越界（地图边界由 m2 层校验后抛此错误）。
    #[error("point out of bounds: ({x}, {y})")]
    PointOutOfBounds { x: i32, y: i32 },

    /// 非法方向编号（协议字节 >7）。
    #[error("invalid direction byte: {0}")]
    InvalidDirection(u8),

    /// 耐久越界（dura > dura_max）。
    #[error("durability {dura} exceeds max {dura_max}")]
    DurabilityOverflow { dura: u16, dura_max: u16 },

    /// 数量非法（堆叠数 0 或超上限）。
    #[error("invalid item count: {0}")]
    InvalidCount(u32),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_messages() {
        assert_eq!(
            CoreError::InvalidName("ab".into()).to_string(),
            "invalid name: ab"
        );
        assert_eq!(
            CoreError::PointOutOfBounds { x: -1, y: 900 }.to_string(),
            "point out of bounds: (-1, 900)"
        );
        assert_eq!(
            CoreError::InvalidDirection(9).to_string(),
            "invalid direction byte: 9"
        );
    }

    #[test]
    fn usable_as_std_error() {
        let e: Box<dyn std::error::Error> = Box::new(CoreError::InvalidCount(0));
        assert!(e.to_string().contains("invalid item count"));
    }
}
