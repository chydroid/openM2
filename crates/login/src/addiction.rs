//! 防沉迷标记与开关（F2.9，P1-T05）。
//!
//! 净室：LFM2 无防沉迷实现证据（原版仅有实名认证 Certification* 键），
//! 本模块为 OpenM2 自定语义：开关 EnableAddictionCheck（LoginConfig.addiction_enabled）
//! 关闭时一律 Disabled；开启时按累计在线分钟分级（阈值自定并标注）：
//! <180 分钟 Healthy；180..300 Fatigued（收益减半提示）；≥300 Unhealthy（强制下线提示）。
//! 分级判定为纯函数，在线时长由引擎侧累计后传入（login 登录时按 0 起算）。

/// 防沉迷状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddictionState {
    /// 开关关闭：不检查。
    Disabled,
    /// 健康游戏时间。
    Healthy,
    /// 疲劳时间（提示收益减半）。
    Fatigued,
    /// 不健康时间（提示强制下线）。
    Unhealthy,
}

/// 疲劳阈值（分钟，自定）。
pub const FATIGUE_MINUTES: u64 = 180;
/// 不健康阈值（分钟，自定）。
pub const UNHEALTHY_MINUTES: u64 = 300;

/// 分级判定（纯函数，确定性）。
pub fn classify(enabled: bool, online_minutes: u64) -> AddictionState {
    if !enabled {
        return AddictionState::Disabled;
    }
    if online_minutes >= UNHEALTHY_MINUTES {
        AddictionState::Unhealthy
    } else if online_minutes >= FATIGUE_MINUTES {
        AddictionState::Fatigued
    } else {
        AddictionState::Healthy
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_off_always_disabled() {
        for m in [0, 179, 180, 299, 300, 10000] {
            assert_eq!(classify(false, m), AddictionState::Disabled);
        }
    }

    #[test]
    fn thresholds_boundary() {
        assert_eq!(classify(true, 0), AddictionState::Healthy);
        assert_eq!(classify(true, 179), AddictionState::Healthy);
        assert_eq!(classify(true, 180), AddictionState::Fatigued);
        assert_eq!(classify(true, 299), AddictionState::Fatigued);
        assert_eq!(classify(true, 300), AddictionState::Unhealthy);
        assert_eq!(classify(true, u64::MAX), AddictionState::Unhealthy);
    }

    #[test]
    fn config_switch_maps_from_ini() {
        let c = crate::LoginConfig::from_ini_str("[Server]\nEnableAddictionCheck=1\n");
        assert!(c.addiction_enabled);
        assert_eq!(classify(c.addiction_enabled, 0), AddictionState::Healthy);
        let d = crate::LoginConfig::default();
        assert!(!d.addiction_enabled);
        assert_eq!(classify(d.addiction_enabled, 999), AddictionState::Disabled);
    }
}
