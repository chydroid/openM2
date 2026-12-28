//! Lfm2Compat：RunGate ↔ M2 后端双向版本校验与网关口令握手（P2-T02，F5.1）。
//!
//! 规格：`docs/protocol/m2.md`「RunGate↔M2 兼容握手」一节。
//! 证据（`.sinocode/dump_rungate/RunGate_unpacked.exe`，ImageBase 0x400000）：
//! - **20 字节外层头**：组包函数 `0x497c44` 先写 `+0` 魔数 `0xaa55aa55`（`0x497c4f`），
//!   再依次写 `+4` i32、`+8` u16、`+0xa` u16（子类型 `w_a`）、`+0xc` i32、`+0x10` i32 载荷长度
//!   （`0x497c56..0x497c6d`），正文从 `+0x14` 拷贝（`0x497c94`），底层 socket 原样裸发无加密。
//! - **流式拆包与重同步**：接收处理函数 `0x49e0dc`（另一实例 `0x49e890` 同构）要求剩余字节
//!   `>= 0x14`（`0x49e10d`）；首 dword 非 `0xaa55aa55` 时游标后移 1 字节重同步
//!   （`0x49e11f`/`0x49e6e3`）；帧总长 `0x14 + abs(body_len)`，正文指针 `base+0x14`
//!   （`0x49e12b..0x49e147`、`0x49e6ba`）。按外层 `+0xa` 的 `w_a` 查表 `0x49e161` 分派
//!   （`0x49e14d..0x49e15a`）。
//! - **口令校验子类型** `w_a=12`（`0x49e5a1`）：要求 `body_len > 0x10`（`0x49e5a4`），
//!   口令串地址为 `正文基址 + 0x10`（`0x49e5b4`），交 `0x404728` 按 NUL 结尾串取出后调
//!   `0x4a18a8` 比对。即口令正文前 16 字节为子头，口令字节紧随其后并以 `\0` 收尾。
//! - **网关版本不配套**：表项 15 → `0x49e5cf` 提示更新网关；后端另一分发表 `0x49e8e4`
//!   的索引 15 → `0x49ee56` 取外层 `+4` 的 dword（`mov 0x4(%eax)`）作为最低版本填入
//!   「!!!!!!!网关与M2不配套，请更新网关到 %d 及以上版本!!!!!!!」（`0x49f178`）。
//! - **配置块同步子类型** `w_a=16`（`0x49e5e0`）：要求 `body_len < 0`（`0x49e5e3` 负值才继续），
//!   `abs(body_len) >= 0x2c=44`（`0x49e5f8`），正文前 44 字节复制到配置区（`rep movsl`，`ecx=0xb`），
//!   其后按每 13 字节一条附加记录解析（`0x49e62f..0x49e659`）。
//!
//! 净室纪律：不内置出厂口令（ADR-0001 D5）；口令值仅来自部署配置。

use crate::error::ProtoError;
use crate::handshake::client_password_ok;
use crate::header::{HEADER_LEN, MessageHeader};

/// 后端外层帧魔数（`0x497c4f` / `0x49e11f` 处小端 `u32`）。
pub const BACKEND_MAGIC: u32 = 0xaa55_aa55;
/// 后端外层头长度（`0x14` = 20 字节，`0x497c89` / `0x49e10d`）。
pub const BACKEND_HEADER_LEN: usize = 20;
/// 口令校验子类型（RunGate 分派表 `0x49e161` 索引 12 → VA `0x49e5a1`）。
pub const W_A_PASSWORD_CHECK: u16 = 12;
/// 「不配套」版本通知子类型（索引 15 → VA `0x49e5cf`；M2 分发表 `0x49e8e4` 索引 15 → `0x49ee56`）。
pub const W_A_VERSION_MISMATCH: u16 = 15;
/// 配置块同步子类型（索引 16 → VA `0x49e5e0`）。
pub const W_A_CONFIG_SYNC: u16 = 16;
/// 后端心跳子类型（RunGate 收包表索引 7 → `0x49e208`：刷新时间戳并回送 `w_a=7`；
/// 但 M2 收包树 `0xda67b9` 收到 `w_a=7` 只清零计数、**不回包**，故 M2 侧不得回包防乒乓）。
pub const W_A_HEARTBEAT: u16 = 7;
/// RunGate → M2 会话登记子类型（RunGate `0x49d31a` 客户端接入上报：`word1`=0-based 网关槽号、
/// `arg0`=会话句柄、正文为 ANSI 客户端 IP；M2 `0xda64ca` 调 `0xda5d60` 存 `[sess+0x2c]=arg0`、
/// `[sess+0x30]=word1` 并经 `0xda5ea0` 回 `w_a=6`）。
pub const W_A_SESSION_OPEN: u16 = 1;
/// RunGate → M2 周期保活子类型（`0x49bd73` 每 5s 发送空参数 `w_a=4`；M2 `0xda679f` 置标志后由主循环回 `w_a=3`）。
pub const W_A_KEEPALIVE: u16 = 4;
/// M2 侧会话断链移除子类型（数值同 `W_A_DELAYED_CLOSE`，方向语义不同）：
/// RunGate 客户端断开且已接入 M2 时发 `w_a=2`、`arg0=会话句柄`、其余字段 0（`0x49d765..0x49d77c`）；
/// M2 `0xda65ca` → `0xda5850` 按 `arg0` 句柄移除会话，**不触发断链连接关闭**。
pub const W_A_SESSION_CLOSE: u16 = W_A_DELAYED_CLOSE;
/// RunGate 主动上报的网关日期版本（`w_a=15` 且 `word1=10`，`0x49dedb`：`年*10000+月*100+日`）。
pub const W_A_GATE_VERSION_REPORT_WORD1: u16 = 10;
/// LFM2 M2 内置的最低网关日期版本（`0x1350000` = 20250624，`0xda902a`/`0xda90a1` 比较常量）。
pub const MIN_LFM2_GATE_VERSION: i32 = 0x135_0000;
/// 槽位延迟关闭子类型（分派表 `0x49e161` 索引 2 → VA `0x49e524`）。
pub const W_A_DELAYED_CLOSE: u16 = 2;
/// 清同步标志并刷新全局时间戳子类型（分派表索引 3 → VA `0x49e1a5`）。
pub const W_A_SYNC_FLAG_RESET: u16 = 3;
/// RunGate → M2 客户端业务消息上行子类型（M2 收包分派 `0xda645d..0xda6464` → `0xda6806`）。
pub const W_A_SESSION_MESSAGE: u16 = 5;
/// 写槽位 `+0x10` 字段子类型（分派表索引 6 → VA `0x49e1bf`）。
pub const W_A_SLOT_FIELD_WRITE: u16 = 6;
/// 异地登录强踢子类型（分派表索引 10 → VA `0x49e477`）。
pub const W_A_KICK_OTHER_LOGIN: u16 = 10;
/// RunGate 槽位索引上限（`0x49e1c6`/`0x49e535` `cmp $0x3e8`）。
pub const RUNGATE_SLOT_LIMIT: u16 = 1000;
/// 延迟关闭的 tick 偏移毫秒数（`0x49e57e add eax,0x64`）。
pub const DELAYED_CLOSE_DELAY_MS: u32 = 100;
/// 异地登录强踢提示消息头字段（`0x4a11c0` → `0x46f8b0`：ident=0x64、w_a=0xf9ff、w_c=1，其余 0）。
pub const KICK_NOTICE_IDENT: u16 = 0x64;
pub const KICK_NOTICE_W_A: u16 = 0xf9ff;
pub const KICK_NOTICE_W_C: u16 = 1;
/// 异地登录强踢提示 GBK 文案（串址 `0x49e758`，52 字节）：「当前登录帐号正在其它位置登录，本机已被强行离线！！！」
pub const KICK_NOTICE_GBK: [u8; 52] = [
    0xb5, 0xb1, 0xc7, 0xb0, 0xb5, 0xc7, 0xc2, 0xbc, 0xd5, 0xca, 0xba, 0xc5, 0xd5, 0xfd, 0xd4, 0xda,
    0xc6, 0xe4, 0xcb, 0xfc, 0xce, 0xbb, 0xd6, 0xc3, 0xb5, 0xc7, 0xc2, 0xbc, 0xa3, 0xac, 0xb1, 0xbe,
    0xbb, 0xfa, 0xd2, 0xd1, 0xb1, 0xbb, 0xc7, 0xbf, 0xd0, 0xd0, 0xc0, 0xeb, 0xcf, 0xdf, 0xa3, 0xa1,
    0xa3, 0xa1, 0xa3, 0xa1,
];
/// 口令串相对正文起点的固定偏移（`0x49e5b4 add edx,0x10`）。
pub const PASSWORD_BODY_OFFSET: i32 = 16;
/// 配置块同步载荷最小字节数（`0x49e5f8 cmp $0x2c`）。
pub const CONFIG_SYNC_LEN: usize = 44;
/// 拆包器单帧正文长度安全上限（防畸形 `body_len` 导致缓冲无限等待）。
const MAX_BACKEND_BODY_LEN: usize = 0x10_0000;

/// 20 字节后端外层头（字段偏移与 `0x497c44` 组包布局一致）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BackendOuterHeader {
    /// `+4` i32（版本通知分支用作最低网关版本号 `0x49ee5d`）。
    pub arg0: i32,
    /// `+8` u16（业务记录子字段，`0x49e435`）。
    pub word1: u16,
    /// `+0xa` u16 子类型 `w_a`（分派键，`0x49e14d`）。
    pub w_a: u16,
    /// `+0xc` i32（业务记录子字段，`0x49e42e`）。
    pub arg2: i32,
    /// `+0x10` i32 有符号载荷长度：帧总长 `20 + abs(body_len)`；`w_a=16` 要求负值。
    pub body_len: i32,
}

impl BackendOuterHeader {
    pub fn to_bytes(self) -> [u8; BACKEND_HEADER_LEN] {
        let mut b = [0u8; BACKEND_HEADER_LEN];
        b[0..4].copy_from_slice(&BACKEND_MAGIC.to_le_bytes());
        b[4..8].copy_from_slice(&self.arg0.to_le_bytes());
        b[8..10].copy_from_slice(&self.word1.to_le_bytes());
        b[10..12].copy_from_slice(&self.w_a.to_le_bytes());
        b[12..16].copy_from_slice(&self.arg2.to_le_bytes());
        b[16..20].copy_from_slice(&self.body_len.to_le_bytes());
        b
    }

    pub fn from_bytes(b: &[u8]) -> Result<Self, ProtoError> {
        if b.len() < BACKEND_HEADER_LEN {
            return Err(ProtoError::FrameTooShort(b.len()));
        }
        let magic = u32::from_le_bytes(b[0..4].try_into().unwrap());
        if magic != BACKEND_MAGIC {
            return Err(ProtoError::InvalidBackendMagic(magic));
        }
        Ok(Self {
            arg0: i32::from_le_bytes(b[4..8].try_into().unwrap()),
            word1: u16::from_le_bytes(b[8..10].try_into().unwrap()),
            w_a: u16::from_le_bytes(b[10..12].try_into().unwrap()),
            arg2: i32::from_le_bytes(b[12..16].try_into().unwrap()),
            body_len: i32::from_le_bytes(b[16..20].try_into().unwrap()),
        })
    }
}

/// 增量后端帧拆包器：按魔数重同步、按 `20 + abs(body_len)` 切帧，容忍半包/粘包/前缀噪声。
#[derive(Debug, Default)]
pub struct BackendFrameDecoder {
    buf: Vec<u8>,
}

impl BackendFrameDecoder {
    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>, ProtoError> {
        loop {
            if self.buf.len() < BACKEND_HEADER_LEN {
                return Ok(None);
            }
            let magic = u32::from_le_bytes(self.buf[0..4].try_into().unwrap());
            if magic != BACKEND_MAGIC {
                self.buf.drain(..1);
                continue;
            }
            let body_len = i32::from_le_bytes(self.buf[16..20].try_into().unwrap());
            let abs_len = body_len.unsigned_abs() as usize;
            if abs_len > MAX_BACKEND_BODY_LEN {
                self.buf.drain(..1);
                continue;
            }
            let total = BACKEND_HEADER_LEN + abs_len;
            if self.buf.len() < total {
                return Ok(None);
            }
            let frame: Vec<u8> = self.buf.drain(..total).collect();
            return Ok(Some(frame));
        }
    }
}

/// Lfm2Compat 后端握手配置（口令值不内置，仅由配置注入）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompatConfig {
    /// M2 要求的 RunGate 最低版本号（版本通知外层 `arg0` 与 `%d` 提示参数）。
    pub min_gate_version: i32,
    /// 配置的网关口令；`None` 或空串表示不校验（`client_password_ok` 语义）。
    pub gate_password: Option<String>,
}

/// M2 侧收到网关握手消息后的裁决动作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum M2Action {
    /// 校验通过。
    Accept,
    /// 口令不匹配：拒绝本次并通知调用方关闭/限频（对应 `0x4a18a8` 失败路径）。
    RejectPassword,
    /// 网关版本低于 `min_gate_version`：下发「不配套」通知帧。
    RejectGateVersion { notice_frame: Vec<u8> },
}

/// RunGate 侧收到 M2 后端消息后的动作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateCompatAction {
    /// 与本兼容握手无关的子类型。
    Ignore,
    /// 收到版本不配套通知，携带提示文案与 M2 要求的最低版本号。
    UpdateRequired { min_version: i32, message: String },
    /// 收到合法 44 字节配置同步块（`w_a=16`）。
    ConfigSync([u8; CONFIG_SYNC_LEN]),
    /// 收到 M2 心跳帧（`w_a=7`），调用方须回送 `heartbeat_frame()`。
    Heartbeat,
    /// `w_a=2`：对槽位延迟关闭（RunGate 置 `+0x89=1`、`+0x8c=now+100`）。
    DelayedClose {
        gate_slot: u16,
        handle: i32,
        delay_ms: u32,
    },
    /// `w_a=3`：清配置同步标志 `*0x4aa0f8` 并刷新 `*0x4a9ec4` 时间戳。
    SyncFlagReset,
    /// `w_a=6`：把 `arg2` 写入槽位 `+0x10` 字段（须先核对槽位句柄与 `arg0` 一致）。
    SlotFieldWrite {
        gate_slot: u16,
        handle: i32,
        value: i32,
    },
    /// `w_a=10`：先下发顶号提示（`header`+`body`），再延迟 `delay_ms` 关闭槽位。
    KickOtherLogin {
        gate_slot: u16,
        handle: i32,
        delay_ms: u32,
        header: MessageHeader,
        body: Vec<u8>,
    },
}

fn make_frame(w_a: u16, arg0: i32, body: &[u8], negative_len: bool) -> Vec<u8> {
    let signed_len = body.len() as i32;
    let body_len = if negative_len {
        -signed_len
    } else {
        signed_len
    };
    let hdr = BackendOuterHeader {
        arg0,
        w_a,
        body_len,
        ..Default::default()
    };
    let mut out = Vec::with_capacity(BACKEND_HEADER_LEN + body.len());
    out.extend_from_slice(&hdr.to_bytes());
    out.extend_from_slice(body);
    out
}

fn unpack_frame(frame: &[u8]) -> Result<(BackendOuterHeader, &[u8]), ProtoError> {
    let hdr = BackendOuterHeader::from_bytes(frame)?;
    let abs_len = hdr.body_len.unsigned_abs() as usize;
    if frame.len() < BACKEND_HEADER_LEN + abs_len {
        return Err(ProtoError::FrameTooShort(frame.len()));
    }
    Ok((
        hdr,
        &frame[BACKEND_HEADER_LEN..BACKEND_HEADER_LEN + abs_len],
    ))
}

/// 构造口令校验帧（`w_a=12`）：正文 = 16 字节子头 + 口令字节 + `\0`，外层 `arg0 = 16 + 口令长`。
pub fn password_frame(password: &str) -> Vec<u8> {
    let pw = password.as_bytes();
    let mut body = Vec::with_capacity(PASSWORD_BODY_OFFSET as usize + pw.len() + 1);
    body.resize(PASSWORD_BODY_OFFSET as usize, 0);
    body.extend_from_slice(pw);
    body.push(0);
    make_frame(
        W_A_PASSWORD_CHECK,
        PASSWORD_BODY_OFFSET + pw.len() as i32,
        &body,
        false,
    )
}

/// 构造版本不配套通知帧（`w_a=15`、`word1=10`、外层 `arg0 = min_gate_version`，
/// 对应原版 M2 `0xda5f10` 组包参数 `r9d=0xa` 与 RunGate 第二分发表 `0x49ee5d`）。
pub fn version_mismatch_frame(min_gate_version: i32) -> Vec<u8> {
    let mut frame = make_frame(W_A_VERSION_MISMATCH, min_gate_version, &[], false);
    frame[8..10].copy_from_slice(&W_A_GATE_VERSION_REPORT_WORD1.to_le_bytes());
    frame
}

/// 构造配置块同步帧（`w_a=16`）：`body_len = -44`（满足 `0x49e5e3` 负长度要求与 `0x49e5f8` 阈值）。
pub fn config_sync_frame(block: &[u8; CONFIG_SYNC_LEN]) -> Vec<u8> {
    make_frame(W_A_CONFIG_SYNC, 0, block, true)
}

/// 构造后端心跳应答帧（`w_a=7`）：与 `0x49e23d..0x49e25f` 组包一致，仅魔数与 `w_a` 非零。
/// 仅由 RunGate（或 OpenM2 桥接端）在收到 `w_a=7` 时回送；M2 收到 `w_a=7` 不应回此帧。
pub fn heartbeat_frame() -> Vec<u8> {
    make_frame(W_A_HEARTBEAT, 0, &[], false)
}

/// 构造 RunGate → M2 周期保活帧（`w_a=4`，全零参数，对应 `0x49bd62..0x49bd73`）。
pub fn keepalive_frame() -> Vec<u8> {
    make_frame(W_A_KEEPALIVE, 0, &[], false)
}

/// 构造 RunGate 网关日期版本上报帧：`w_a=15`、`word1=10`、`arg0=版本号`、空正文（`0x49dec9..0x49dedb`）。
pub fn gate_version_report_frame(version: i32) -> Vec<u8> {
    let mut frame = make_frame(W_A_VERSION_MISMATCH, version, &[], false);
    frame[8..10].copy_from_slice(&W_A_GATE_VERSION_REPORT_WORD1.to_le_bytes());
    frame
}

/// 构造 RunGate 启动时请求配置块的 `w_a=16` 空帧（`body_len=0`，`0x49bd88..0x49bd99`）。
pub fn config_sync_request_frame() -> Vec<u8> {
    make_frame(W_A_CONFIG_SYNC, 0, &[], false)
}

/// 构造 `w_a=2` 槽位延迟关闭帧：外层 `word1 = gate_slot`、`arg0 = session_handle`、
/// `arg2 = gate_slot`（原版 M2 封装 `0xdaaa50` 栈参与 `word1` 同源），无正文。
pub fn delayed_close_frame(gate_slot: u16, session_handle: i32) -> Vec<u8> {
    slot_ctrl_frame(
        W_A_DELAYED_CLOSE,
        gate_slot,
        session_handle,
        i32::from(gate_slot),
    )
}

/// 构造 `w_a=3` 清同步标志帧（参数与正文全零）。
pub fn sync_flag_reset_frame() -> Vec<u8> {
    make_frame(W_A_SYNC_FLAG_RESET, 0, &[], false)
}

/// 构造 `w_a=6` 写槽位 `+0x10` 字段帧：`word1 = gate_slot`、`arg0 = session_handle`、`arg2 = value`。
pub fn slot_field_write_frame(gate_slot: u16, session_handle: i32, value: i32) -> Vec<u8> {
    slot_ctrl_frame(W_A_SLOT_FIELD_WRITE, gate_slot, session_handle, value)
}

/// 构造 `w_a=10` 异地登录强踢帧：`word1 = gate_slot`、`arg0 = session_handle`、
/// `arg2 = gate_slot`（原版 M2 封装 `0xdaaac0`）。
pub fn kick_other_login_frame(gate_slot: u16, session_handle: i32) -> Vec<u8> {
    slot_ctrl_frame(
        W_A_KICK_OTHER_LOGIN,
        gate_slot,
        session_handle,
        i32::from(gate_slot),
    )
}

/// `w_a=10` 对应的客户端顶号提示帧（消息头与 52B GBK 文案取自 `0x49e477`/`0x4a11c0`）。
pub fn kick_notice_client_frame() -> crate::frame::ClientFrame {
    crate::frame::ClientFrame::new(
        MessageHeader {
            recog: 0,
            param: 0,
            ident: KICK_NOTICE_IDENT,
            w_a: KICK_NOTICE_W_A,
            w_b: 0,
            w_c: KICK_NOTICE_W_C,
        },
        KICK_NOTICE_GBK.to_vec(),
    )
}

fn slot_ctrl_frame(w_a: u16, gate_slot: u16, session_handle: i32, arg2: i32) -> Vec<u8> {
    let mut frame = make_frame(w_a, session_handle, &[], false);
    frame[8..10].copy_from_slice(&gate_slot.to_le_bytes());
    frame[12..16].copy_from_slice(&arg2.to_le_bytes());
    frame
}

/// 从 20 字节外层帧中提取 `w_a=12` 口令：要求 `body_len > 16` 且口令区以 NUL 结尾（或到正文末尾）。
pub fn parse_password_frame(frame: &[u8]) -> Result<String, ProtoError> {
    let (hdr, body) = unpack_frame(frame)?;
    if hdr.w_a != W_A_PASSWORD_CHECK || hdr.body_len <= PASSWORD_BODY_OFFSET {
        return Err(ProtoError::BadHeaderLen(hdr.body_len.max(0) as usize));
    }
    let tail = &body[PASSWORD_BODY_OFFSET as usize..];
    let end = tail.iter().position(|&b| b == 0).unwrap_or(tail.len());
    Ok(String::from_utf8_lossy(&tail[..end]).into_owned())
}

/// RunGate → M2 的 `w_a=5` 客户端业务消息帧（解包后视图）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionMessageFrame {
    /// 外层 `+4` `arg0`：客户端会话句柄（与 M2 会话对象 `+0x2c` 比对，`0xda6892..0xda689c`）。
    pub session_handle: i32,
    /// 外层 `+0xc` `arg2`：原生 RunGate 填 `slot[+0x10]`，即 M2 在 `w_a=6` 应答中下发的
    /// 1-based M2 会话索引（`0x4990d3`；M2 收包侧 `sub $1` 索引并支持按 `arg0` 回退，`0xda6825`）。
    pub session_slot: i32,
    /// 外层 `+8` `word1`：0-based 网关会话槽索引（RunGate `0x4990e1` `cx=[ebp-0x8]`；
    /// M2 `0xda5d60` 存于 `[sess+0x30]`，下行 `w_a=5` 时回填外层 `word1`）。
    pub gate_slot: u16,
    /// 正文前 16 字节原始小端 `MessageHeader`（`ident@+8` 交 `0xb06920` 分派，`0xda69c4..0xda6a6c`）。
    pub header: MessageHeader,
    /// 16 字节消息头之后的原始业务负载（`body_len - 16` 字节）。
    pub payload: Vec<u8>,
}

/// 构造原生字段完整的 `w_a=5` 上行帧：`word1 = gate_slot`、`arg0 = session_handle`、
/// `arg2 = m2_session_slot`（M2 经 `w_a=6` 分配的 1-based 会话槽号），正文 = 16B 头 + 负载。
pub fn session_up_frame(
    gate_slot: u16,
    session_handle: i32,
    m2_session_slot: i32,
    header: &MessageHeader,
    payload: &[u8],
) -> Vec<u8> {
    let mut body = Vec::with_capacity(HEADER_LEN + payload.len());
    body.extend_from_slice(&header.to_bytes());
    body.extend_from_slice(payload);
    let mut frame = make_frame(W_A_SESSION_MESSAGE, session_handle, &body, false);
    frame[8..10].copy_from_slice(&gate_slot.to_le_bytes());
    frame[12..16].copy_from_slice(&m2_session_slot.to_le_bytes());
    frame
}

/// 构造 `w_a=5` 上行帧（兼容简写）：`word1 = 0`（与既有回放向量一致），`arg2 = session_slot`。
pub fn session_message_frame(
    session_handle: i32,
    session_slot: i32,
    header: &MessageHeader,
    payload: &[u8],
) -> Vec<u8> {
    session_up_frame(0, session_handle, session_slot, header, payload)
}

/// 解析 `w_a=5` 帧；非 `w_a=5` 返回 `Ok(None)`，正文不足 16 字节返回 `FrameTooShort`。
pub fn parse_session_message_frame(
    frame: &[u8],
) -> Result<Option<SessionMessageFrame>, ProtoError> {
    let (hdr, body) = unpack_frame(frame)?;
    if hdr.w_a != W_A_SESSION_MESSAGE {
        return Ok(None);
    }
    if body.len() < HEADER_LEN {
        return Err(ProtoError::FrameTooShort(body.len()));
    }
    let header = MessageHeader::from_bytes(&body[..HEADER_LEN])?;
    Ok(Some(SessionMessageFrame {
        session_handle: hdr.arg0,
        session_slot: hdr.arg2,
        gate_slot: hdr.word1,
        header,
        payload: body[HEADER_LEN..].to_vec(),
    }))
}

/// RunGate → M2 `w_a=1` 会话登记帧（解包视图）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionOpenFrame {
    pub gate_slot: u16,
    pub session_handle: i32,
    pub client_addr: String,
}

/// 构造 `w_a=1` 会话登记帧：`arg0 = session_handle`、`word1 = gate_slot`、正文为客户端地址字节
///（无 NUL 终止，`body_len = 字节长`；对应 `0x49d2dd..0x49d31a` 的字符串长度与指针参数）。
pub fn session_open_frame(gate_slot: u16, session_handle: i32, client_addr: &str) -> Vec<u8> {
    let raw = client_addr.as_bytes();
    let len = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    let body = &raw[..len];
    let mut frame = make_frame(W_A_SESSION_OPEN, session_handle, body, false);
    frame[8..10].copy_from_slice(&gate_slot.to_le_bytes());
    frame
}

/// 解析 `w_a=1` 会话登记帧；非 `w_a=1` 返回 `Ok(None)`。
pub fn parse_session_open_frame(frame: &[u8]) -> Result<Option<SessionOpenFrame>, ProtoError> {
    let (hdr, body) = unpack_frame(frame)?;
    if hdr.w_a != W_A_SESSION_OPEN {
        return Ok(None);
    }
    let end = body.iter().position(|&b| b == 0).unwrap_or(body.len());
    Ok(Some(SessionOpenFrame {
        gate_slot: hdr.word1,
        session_handle: hdr.arg0,
        client_addr: String::from_utf8_lossy(&body[..end]).into_owned(),
    }))
}

/// 构造 `w_a=6` 会话登记应答帧：`word1 = gate_slot`、`arg0 = session_handle`、
/// `arg2 = m2_session_slot`（M2 侧为 `0xda5d60` 返回索引 `+1`，`0xda65a5..0xda65b2`），空正文。
pub fn session_open_ack_frame(
    gate_slot: u16,
    session_handle: i32,
    m2_session_slot: i32,
) -> Vec<u8> {
    slot_ctrl_frame(
        W_A_SLOT_FIELD_WRITE,
        gate_slot,
        session_handle,
        m2_session_slot,
    )
}

/// 构造 RunGate → M2 `w_a=2` 客户端断链上报帧：`arg0 = session_handle`，`word1/arg2/body_len` 全 0
///（`0x49d765..0x49d77c`）。
pub fn session_close_frame(session_handle: i32) -> Vec<u8> {
    make_frame(W_A_SESSION_CLOSE, session_handle, &[], false)
}

/// M2 后端侧解析 `w_a=2` 断链帧：要求 `w_a=2` 且 `body_len == 0`（排除其它携带正文的控制块），
/// 返回 `arg0` 会话句柄；其余情况返回 `Ok(None)`。
pub fn parse_session_close_frame(frame: &[u8]) -> Result<Option<i32>, ProtoError> {
    let (hdr, _) = unpack_frame(frame)?;
    if hdr.w_a != W_A_SESSION_CLOSE || hdr.body_len != 0 {
        return Ok(None);
    }
    Ok(Some(hdr.arg0))
}

/// 构造 M2 → RunGate 下行 `w_a=5` 帧：外层 `word1` 为网关侧 0-based 会话槽索引（`< 1000`，
/// RunGate `0x49f214..0x49f22b`），`arg0` 为会话句柄（与槽 `+0x34` 校验同源），正文同上为
/// 16B `MessageHeader` + 负载（RunGate `0x49e427..0x49e445` 与 `0x49f25e..0x49f39f`）。
pub fn session_down_frame(
    gate_slot: u16,
    session_handle: i32,
    header: &MessageHeader,
    payload: &[u8],
) -> Vec<u8> {
    let mut body = Vec::with_capacity(HEADER_LEN + payload.len());
    body.extend_from_slice(&header.to_bytes());
    body.extend_from_slice(payload);
    let mut frame = make_frame(W_A_SESSION_MESSAGE, session_handle, &body, false);
    frame[8..10].copy_from_slice(&gate_slot.to_le_bytes());
    frame
}

/// 从 `w_a=5` 下行帧提取网关侧 0-based 会话槽索引（`word1`）；非 `w_a=5` 返回 `Ok(None)`。
pub fn down_frame_gate_slot(frame: &[u8]) -> Result<Option<u16>, ProtoError> {
    let hdr = BackendOuterHeader::from_bytes(frame)?;
    if hdr.w_a != W_A_SESSION_MESSAGE {
        return Ok(None);
    }
    Ok(Some(hdr.word1))
}

/// 将客户端 `#`+22字符6-bit头+负载+`!` 帧转为 RunGate → M2 上行 `w_a=5` 帧。
pub fn client_wire_to_up_frame(
    session_handle: i32,
    session_slot: i32,
    client_wire: &[u8],
) -> Result<Vec<u8>, ProtoError> {
    let cf = crate::frame::ClientFrame::from_wire(client_wire)?;
    Ok(session_message_frame(
        session_handle,
        session_slot,
        &cf.header,
        &cf.body,
    ))
}

/// M2 侧握手裁决器：同时负责口令校验与网关最低版本校验（双向「不配套」口径）。
#[derive(Debug, Clone)]
pub struct Lfm2CompatM2Peer {
    config: CompatConfig,
}

impl Lfm2CompatM2Peer {
    pub fn new(config: CompatConfig) -> Self {
        Self { config }
    }

    pub fn config(&self) -> &CompatConfig {
        &self.config
    }

    /// 处理网关口令帧：非 `w_a=12` 帧忽略（`Accept`），否则按口令比对裁决。
    pub fn on_password_frame(&self, frame: &[u8]) -> Result<M2Action, ProtoError> {
        let hdr = BackendOuterHeader::from_bytes(frame)?;
        if hdr.w_a != W_A_PASSWORD_CHECK {
            return Ok(M2Action::Accept);
        }
        let pw = parse_password_frame(frame)?;
        if client_password_ok(self.config.gate_password.as_deref(), &pw) {
            Ok(M2Action::Accept)
        } else {
            Ok(M2Action::RejectPassword)
        }
    }

    /// 校验网关版本：低于 `min_gate_version` 时返回「不配套」通知帧。
    pub fn check_gate_version(&self, gate_version: i32) -> M2Action {
        if gate_version < self.config.min_gate_version {
            M2Action::RejectGateVersion {
                notice_frame: version_mismatch_frame(self.config.min_gate_version),
            }
        } else {
            M2Action::Accept
        }
    }

    /// 处理 `w_a=16` 配置同步块；载荷不足 44 字节返回 `BadCompatSyncLen`。
    pub fn check_config_sync(body: &[u8]) -> Result<(), ProtoError> {
        if body.len() < CONFIG_SYNC_LEN {
            return Err(ProtoError::BadCompatSyncLen(body.len()));
        }
        Ok(())
    }
}

/// RunGate 侧握手对端：构造口令请求并识别 M2 回传的不配套通知与配置同步块。
#[derive(Debug, Clone)]
pub struct Lfm2CompatGatePeer {
    gate_version: i32,
}

impl Lfm2CompatGatePeer {
    pub fn new(gate_version: i32) -> Self {
        Self { gate_version }
    }

    pub fn gate_version(&self) -> i32 {
        self.gate_version
    }

    pub fn password_request(&self, password: &str) -> Vec<u8> {
        password_frame(password)
    }

    pub fn on_m2_frame(&self, frame: &[u8]) -> Result<GateCompatAction, ProtoError> {
        let (hdr, body) = unpack_frame(frame)?;
        match hdr.w_a {
            W_A_VERSION_MISMATCH => {
                let min_version = hdr.arg0;
                let message =
                    format!("!!!!!!!网关与M2不配套，请更新网关到 {min_version} 及以上版本!!!!!!!");
                Ok(GateCompatAction::UpdateRequired {
                    min_version,
                    message,
                })
            }
            W_A_CONFIG_SYNC if hdr.body_len < 0 => {
                Lfm2CompatM2Peer::check_config_sync(body)?;
                let mut buf = [0u8; CONFIG_SYNC_LEN];
                buf.copy_from_slice(&body[..CONFIG_SYNC_LEN]);
                Ok(GateCompatAction::ConfigSync(buf))
            }
            W_A_HEARTBEAT => Ok(GateCompatAction::Heartbeat),
            W_A_DELAYED_CLOSE if hdr.word1 < RUNGATE_SLOT_LIMIT => {
                Ok(GateCompatAction::DelayedClose {
                    gate_slot: hdr.word1,
                    handle: hdr.arg0,
                    delay_ms: DELAYED_CLOSE_DELAY_MS,
                })
            }
            W_A_SYNC_FLAG_RESET => Ok(GateCompatAction::SyncFlagReset),
            W_A_SLOT_FIELD_WRITE if hdr.word1 < RUNGATE_SLOT_LIMIT => {
                Ok(GateCompatAction::SlotFieldWrite {
                    gate_slot: hdr.word1,
                    handle: hdr.arg0,
                    value: hdr.arg2,
                })
            }
            W_A_KICK_OTHER_LOGIN if hdr.word1 < RUNGATE_SLOT_LIMIT => {
                // 安全差异：原版 0x49e481..0x49e494 在检查 word1<1000 前即按 word1*0xb0 索引槽数组
                // 组发提示；本实现先做槽界与句柄校验，越界槽位直接忽略，不构造提示包。
                let notice = kick_notice_client_frame();
                Ok(GateCompatAction::KickOtherLogin {
                    gate_slot: hdr.word1,
                    handle: hdr.arg0,
                    delay_ms: DELAYED_CLOSE_DELAY_MS,
                    header: notice.header,
                    body: notice.body,
                })
            }
            _ => Ok(GateCompatAction::Ignore),
        }
    }
}
