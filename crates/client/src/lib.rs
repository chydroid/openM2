//! openm2-client：F13 跨平台游戏客户端（C 轨 §9.5）。
//!
//! C-T01 骨架：Rune 窗口（ui.rs 文本级登录/选角）+ Open 握手（session.rs）。
//! 双客户端路线（路线规划 §3.5）：本客户端走 Open 模式；旧 Windows 客户端
//! 经兼容模式并存。sel/run 线 ident 表延后（m2.md §4），C-T02 起接选角网络。

pub mod audio;
pub mod chat;
pub mod combat_fx;
pub mod input;
pub mod item_ui;
pub mod npc_ui;
pub mod session;
pub mod settings;
pub mod social_ui;
pub mod ui;
pub mod world;

pub use session::{register_and_login, ClientError, ClientSession};
pub use ui::{AppState, Screen};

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
