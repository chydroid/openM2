//! db 域错误。

use thiserror::Error;

#[derive(Debug, Error)]
pub enum DbError {
    /// 账号已存在（注册冲突）。
    #[error("account already exists: {0}")]
    AlreadyExists(String),
    /// 账号不存在。
    #[error("account not found: {0}")]
    NotFound(String),
    /// 数量上限（如每账号角色数）。
    #[error("limit reached: {0}")]
    LimitReached(String),
    /// 密码哈希/校验失败。
    #[error("password hash: {0}")]
    Hash(String),
    /// convert-db 两端校验和不一致（P3-T07）。
    #[error("convert checksum mismatch: src={0} dst={1}")]
    ChecksumMismatch(String, String),
    /// SQL/迁移错误。
    #[error("sqlx: {0}")]
    Sqlx(#[from] sqlx::Error),
    /// 迁移错误。
    #[error("migrate: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
}
