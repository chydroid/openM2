//! 脚本解析/变量错误（F9.2/F9.3）。

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptError {
    /// (行号, 原因)
    Parse { line: usize, why: String },
    /// 未知变量名
    UnknownVar(String),
    /// 变量槽位越界（如 P10，仅 0..=9）
    VarSlotOutOfRange(String),
}

impl fmt::Display for ScriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScriptError::Parse { line, why } => write!(f, "第 {line} 行: {why}"),
            ScriptError::UnknownVar(v) => write!(f, "未知变量: {v}"),
            ScriptError::VarSlotOutOfRange(v) => write!(f, "变量槽位越界: {v}"),
        }
    }
}

impl std::error::Error for ScriptError {}
