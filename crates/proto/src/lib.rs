//! openm2-proto：协议骨架。P1-T02 实现帧编解码与 Open 握手，P2-T02 加 Lfm2Compat。

/// 握手模式（详细规划 §4.4）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HandshakeMode {
    /// 开放版本协商，默认；新客户端（F13）与 bot 使用。
    #[default]
    Open,
    /// LFM2 兼容：双向「不配套」版本校验 + ClientPassWord 口令（配置提供，不内置出厂值）。
    Lfm2Compat,
}

/// 握手状态机（§4.4）：Connected → Hello → VersionCheck → Authed → Streaming。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandshakeState {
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_mode_is_open() {
        assert_eq!(HandshakeMode::default(), HandshakeMode::Open);
    }

    #[test]
    fn handshake_state_walks_to_streaming() {
        let mut s = HandshakeState::Connected;
        let mut steps = 0;
        while let Some(n) = s.next() {
            s = n;
            steps += 1;
        }
        assert_eq!(s, HandshakeState::Streaming);
        assert_eq!(steps, 4);
    }
}
