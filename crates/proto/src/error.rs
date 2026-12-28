//! 协议域错误（thiserror，详细规划 §2.3）。

use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ProtoError {
    /// 6-bit 字母表越界字符（整帧丢弃语义，login.md §4）。
    #[error("invalid 6-bit character in header")]
    InvalidSixbit,
    /// 帧内长度不足 22 字符头（login.md §2：剩余长度须 >0x16 才派发）。
    #[error("frame too short: {0} bytes inner")]
    FrameTooShort(usize),
    /// 帧超过网关上限（FUN_004864b0：len < 0x2001）。
    #[error("frame too large: {0} bytes")]
    FrameTooLarge(usize),
    /// 头解码长度不是 16 字节。
    #[error("bad header length: {0}")]
    BadHeaderLen(usize),
    /// 正文含帧终止符 `!`（真实线路正文经编码不含定界符；Q3 正文编码确认前
    /// 按原始字节承载时必须拒绝，否则扫描器会在正文内截断）。
    #[error("body contains frame delimiter")]
    BodyContainsDelimiter,
    /// greeting 结构非法（长度/零尾/波动选择子，login.md §3.4）。
    #[error("bad greeting")]
    BadGreeting,
    /// 握手状态机非法迁移。
    #[error("invalid handshake transition")]
    InvalidHandshakeTransition,
    /// Lfm2Compat 配置同步载荷长度不符（规格要求 44B，RunGate VA 0x49eef7）。
    #[error("bad compat config sync length: {0}")]
    BadCompatSyncLen(usize),
    /// 后端外层帧首 dword 不是魔数 `0xaa55aa55`（RunGate VA 0x49e11f）。
    #[error("invalid backend outer frame magic: {0:#x}")]
    InvalidBackendMagic(u32),
}
