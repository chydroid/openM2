//! openm2-client：F13 跨平台客户端占位（C 轨）。C-T01 实现 Rune 窗口 + Open 握手。

/// 客户端走 Open 握手模式（双客户端路线，路线规划 §3.5）。
pub const HANDSHAKE_MODE: &str = "open";

/// 目标桌面平台（§12.4 跨平台矩阵）。
pub const TARGET_PLATFORMS: &[&str] = &["windows", "macos", "linux"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_targets_three_desktop_platforms() {
        assert_eq!(HANDSHAKE_MODE, "open");
        assert_eq!(TARGET_PLATFORMS.len(), 3);
        assert!(TARGET_PLATFORMS.contains(&"macos"));
    }
}
