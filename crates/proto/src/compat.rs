//! Lfm2Compat：RunGate ↔ M2 后端双向版本校验与网关口令握手（P2-T02，F5.1）。
//!
//! 规格：`docs/protocol/m2.md`「RunGate↔M2 兼容握手」一节。
//! 证据（`.sinocode/dump_rungate/RunGate_unpacked.exe`，ImageBase 0x400000）：
//! - 后端消息记录布局与 16 字节 `MessageHeader` 一致：`recog@4`、`ident@8`、
//!   子类型 `w_a@0xa`（VA `0x49e435`/`0x49e14d`）；外层按 `w_a` 分派
//!   （`0x49e14d cmp eax,0x10` → 跳转表 `0x49e161`）。
//! - 口令校验子类型 `w_a=12`（表项 12 → `0x49e5a1`）：要求 `param > 0x10`
//!   （`0x49e5a4`），口令串正文自消息记录偏移 `0x10` 起（`0x49e5b4`），
//!   交 `0x4a18a8` 比对；比对失败置失败标志并做限频（`0x4a19ed`）。
//! - 网关版本不配套：子类型表项 15 → `0x49e5cf` 显示串 `0x49e798`
//!   「本网关与M2不配套，请更新网关」；M2 侧 `0x49ee56` 取 `recog`（`[rec+4]`）
//!   填入 `0x49f178`「!!!!!!!网关与M2不配套，请更新网关到 %d 及以上版本!!!!!!!」。
//! - 配置块同步子类型 `w_a=16`（表项 16 → `0x49e5e0`）：同步记录绝对长度阈值
//!   `0x2c=44` 字节（`0x49eef7 cmp eax,0x2c`）。
//!
//! 净室纪律：不内置出厂口令（ADR-0001 D5）；口令值仅来自部署配置。

use crate::error::ProtoError;
use crate::handshake::client_password_ok;
use crate::header::MessageHeader;

/// 口令校验子类型（RunGate 分派表 `0x49e161` 索引 12 → VA `0x49e5a1`）。
pub const W_A_PASSWORD_CHECK: u16 = 12;
/// 「不配套」版本通知子类型（索引 15 → VA `0x49e5cf`）。
pub const W_A_VERSION_MISMATCH: u16 = 15;
/// 配置块同步子类型（索引 16 → VA `0x49e5e0`）。
pub const W_A_CONFIG_SYNC: u16 = 16;
/// 口令帧头后固定偏移（`0x49e5b4 add edx,0x10`）。
pub const PASSWORD_BODY_OFFSET: i32 = 16;
/// 配置块同步载荷最小字节数（`0x49eef7 cmp eax,0x2c`）。
pub const CONFIG_SYNC_LEN: usize = 44;

/// Lfm2Compat 后端握手配置（口令值不内置，仅由配置注入）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompatConfig {
    /// M2 要求的 RunGate 最低版本号（版本通知 `recog` 与 `%d` 提示参数）。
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
}

fn make_frame(w_a: u16, recog: i32, param: i32, body: &[u8]) -> Vec<u8> {
    let hdr = MessageHeader {
        recog,
        param,
        ident: 0,
        w_a,
        w_b: 0,
        w_c: 0,
    };
    let mut out = Vec::with_capacity(16 + body.len());
    out.extend_from_slice(&hdr.to_bytes());
    out.extend_from_slice(body);
    out
}

fn unpack_frame(frame: &[u8]) -> Result<(MessageHeader, &[u8]), ProtoError> {
    if frame.len() < 16 {
        return Err(ProtoError::FrameTooShort(frame.len()));
    }
    let hdr = MessageHeader::from_bytes(&frame[..16])?;
    Ok((hdr, &frame[16..]))
}

/// 构造口令校验帧（`w_a=12`，`param = 16 + 口令字节数`，正文为口令字节）。
pub fn password_frame(password: &str) -> Vec<u8> {
    let body = password.as_bytes();
    make_frame(
        W_A_PASSWORD_CHECK,
        0,
        PASSWORD_BODY_OFFSET + body.len() as i32,
        body,
    )
}

/// 构造版本不配套通知帧（`w_a=15`，`recog = min_gate_version`）。
pub fn version_mismatch_frame(min_gate_version: i32) -> Vec<u8> {
    make_frame(W_A_VERSION_MISMATCH, min_gate_version, 0, &[])
}

/// 从原始后端帧（16 字节头 + 正文）提取口令并校验参数长度（`param > 16`）。
pub fn parse_password_frame(frame: &[u8]) -> Result<String, ProtoError> {
    let (hdr, body) = unpack_frame(frame)?;
    if hdr.param <= PASSWORD_BODY_OFFSET {
        return Err(ProtoError::BadHeaderLen(hdr.param.max(0) as usize));
    }
    let declared = (hdr.param - PASSWORD_BODY_OFFSET) as usize;
    let take = declared.min(body.len());
    Ok(String::from_utf8_lossy(&body[..take]).into_owned())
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

    /// 处理网关口令帧：校验 `param > 16` 与口令逐字匹配。
    pub fn on_password_frame(&self, frame: &[u8]) -> Result<M2Action, ProtoError> {
        let (hdr, _) = unpack_frame(frame)?;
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
                let min_version = hdr.recog;
                let message = format!(
                    "!!!!!!!网关与M2不配套，请更新网关到 {min_version} 及以上版本!!!!!!!"
                );
                Ok(GateCompatAction::UpdateRequired {
                    min_version,
                    message,
                })
            }
            W_A_CONFIG_SYNC => {
                Lfm2CompatM2Peer::check_config_sync(body)?;
                let mut buf = [0u8; CONFIG_SYNC_LEN];
                buf.copy_from_slice(&body[..CONFIG_SYNC_LEN]);
                Ok(GateCompatAction::ConfigSync(buf))
            }
            _ => Ok(GateCompatAction::Ignore),
        }
    }
}