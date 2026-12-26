//! login 域错误。

use thiserror::Error;

#[derive(Debug, Error)]
pub enum LoginError {
    /// 注册被配置关闭（EnableMakingID=0）。
    #[error("registration disabled")]
    RegistrationDisabled,
    /// 注册字段校验失败（负值码对齐 login.md §3.1）。
    #[error("registration validation failed: code {0}")]
    Validation(i32),
    /// 操作限频（3000ms，login.md §3）。
    #[error("rate limited, retry later")]
    RateLimited,
    /// 账号或密码错误。
    #[error("invalid credentials")]
    InvalidCredentials,
    /// 账号封禁中（到期 Unix 秒）。
    #[error("account banned until {0}")]
    Banned(i64),
    /// 拒绝列表命中（账号/IP/机器码，P3-T02 F7.10）。
    #[error("denied by list: {0}")]
    Denied(&'static str),
    /// 错误次数超限。
    #[error("too many failed attempts")]
    TooManyErrors,
    /// 二级密码功能未启用。
    #[error("l2 password feature disabled")]
    L2Disabled,
    /// 二级密码错误。
    #[error("invalid l2 password")]
    InvalidL2,
    /// 存储层错误。
    #[error("db: {0}")]
    Db(#[from] openm2_db::DbError),
}
