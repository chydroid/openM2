//! 握手模式与状态机（详细规划 §4.4；login.md §3.3 版本校验行为）。
//!
//! Open 模式为 OpenM2 自有客户端/bot 的开放协商；Lfm2Compat 对齐旧引擎
//! 2000→501/502 版本校验（口令由配置提供，不内置出厂值，ADR-0001）。

use crate::error::ProtoError;

/// 版本校验消息 ident（login.md §3 分发表）。
pub const CM_PROTOCOL: u16 = 2000;
/// 版本拒绝 / 接受响应 ident。
pub const SM_PROTOCOL_REJECT: u16 = 501;
pub const SM_PROTOCOL_ACCEPT: u16 = 502;

/// 握手模式（详细规划 §4.4）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HandshakeMode {
    /// 开放版本协商，默认；新客户端（F13）与 bot 使用。
    #[default]
    Open,
    /// LFM2 兼容：双向「不配套」版本校验 + ClientPassWord 口令（配置提供）。
    Lfm2Compat,
}

/// 握手状态机：Connected → Hello → VersionCheck → Authed → Streaming。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HandshakeState {
    #[default]
    Connected,
    Hello,
    VersionCheck,
    Authed,
    Streaming,
}

impl HandshakeState {
    /// 合法的下一步状态；Streaming 为终态。
    pub fn next(self) -> Option<HandshakeState> {
        match self {
            Self::Connected => Some(Self::Hello),
            Self::Hello => Some(Self::VersionCheck),
            Self::VersionCheck => Some(Self::Authed),
            Self::Authed => Some(Self::Streaming),
            Self::Streaming => None,
        }
    }

    /// 推进到指定状态；非法迁移返回错误（不允许跳步/回退）。
    pub fn advance_to(&mut self, target: HandshakeState) -> Result<(), ProtoError> {
        if self.next() == Some(target) {
            *self = target;
            Ok(())
        } else {
            Err(ProtoError::InvalidHandshakeTransition)
        }
    }

    pub fn is_streaming(self) -> bool {
        self == Self::Streaming
    }
}

/// 服务端版本校验决策（login.md §3.3：param < 最低版本 → 501，否则 502）。
#[derive(Debug, Clone)]
pub struct VersionCheck {
    pub min_client_version: i32,
}

impl VersionCheck {
    /// 返回响应 ident（501 拒绝 / 502 接受）。
    pub fn decide(&self, client_version: i32) -> u16 {
        if client_version < self.min_client_version {
            SM_PROTOCOL_REJECT
        } else {
            SM_PROTOCOL_ACCEPT
        }
    }
}

/// ClientPassWord 口令校验（login.md §3.3；口令由配置提供，不内置出厂值，ADR-0001）。
/// 未配置（None/空串）= 不校验；配置后必须逐字匹配。
pub fn client_password_ok(configured: Option<&str>, given: &str) -> bool {
    match configured {
        None | Some("") => true,
        Some(pw) => pw == given,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_mode_is_open() {
        assert_eq!(HandshakeMode::default(), HandshakeMode::Open);
    }

    #[test]
    fn state_walks_to_streaming() {
        let mut s = HandshakeState::default();
        let mut steps = 0;
        while let Some(n) = s.next() {
            s.advance_to(n).unwrap();
            steps += 1;
        }
        assert!(s.is_streaming());
        assert_eq!(steps, 4);
        assert_eq!(
            s.advance_to(HandshakeState::Connected),
            Err(ProtoError::InvalidHandshakeTransition)
        );
    }

    #[test]
    fn state_rejects_skip_and_backtrack() {
        let mut s = HandshakeState::Connected;
        assert!(s.advance_to(HandshakeState::Authed).is_err());
        s.advance_to(HandshakeState::Hello).unwrap();
        assert!(s.advance_to(HandshakeState::Connected).is_err());
        assert_eq!(s, HandshakeState::Hello);
    }

    #[test]
    fn version_check_boundary() {
        let vc = VersionCheck {
            min_client_version: 100,
        };
        assert_eq!(vc.decide(99), SM_PROTOCOL_REJECT);
        assert_eq!(vc.decide(100), SM_PROTOCOL_ACCEPT);
        assert_eq!(vc.decide(0), SM_PROTOCOL_REJECT);
        assert_eq!(vc.decide(-1), SM_PROTOCOL_REJECT);
    }

    #[test]
    fn client_password_from_config_only() {
        // 未配置：不校验（不内置 haom2 等出厂值）
        assert!(client_password_ok(None, "anything"));
        assert!(client_password_ok(Some(""), "anything"));
        // 配置后：逐字匹配
        assert!(client_password_ok(Some("cfg-pw"), "cfg-pw"));
        assert!(!client_password_ok(Some("cfg-pw"), "wrong"));
        assert!(!client_password_ok(Some("cfg-pw"), ""));
    }
}
