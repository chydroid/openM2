//! C-T13：设置/键位/DPI/多分辨率（F13.19，文本级）。
//!
//! 设置 JSON 持久化（用户目录 client-settings.json）：键位重映射（移动/攻击/
//! 物品/社交）、DPI 缩放（rune Env.scale，钳制 0.5..=4.0）、分辨率预设、
//! 主音量/静音、暗色主题。加载失败回落默认（不阻塞启动）。

use openm2_core::Direction;
use rune::Key;
use serde::{Deserialize, Serialize};

/// 分辨率预设（宽, 高；多分辨率验收口径）。
pub const RESOLUTIONS: [(u32, u32); 5] = [
    (800, 600),
    (1280, 720),
    (1600, 900),
    (1920, 1080),
    (2560, 1440),
];

/// 客户端设置（可序列化；默认值即出厂键位）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// 移动键（单字符，大小写不敏感；方向键恒有效）。
    pub key_up: String,
    pub key_down: String,
    pub key_left: String,
    pub key_right: String,
    /// 攻击键（默认空格）。
    pub key_attack: String,
    /// 物品面板键。
    pub key_items: String,
    /// 社交面板键。
    pub key_social: String,
    /// DPI 缩放（rune Env.scale；钳制 0.5..=4.0）。
    pub scale: f32,
    /// 窗口分辨率（须在 RESOLUTIONS 预设内，否则回落默认）。
    pub resolution: (u32, u32),
    /// 主音量（0..=100）。
    pub master_volume: u8,
    /// 音效开关。
    pub sound_enabled: bool,
    /// 暗色主题（rune Env.system_dark）。
    pub dark: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            key_up: "w".into(),
            key_down: "s".into(),
            key_left: "a".into(),
            key_right: "d".into(),
            key_attack: " ".into(),
            key_items: "i".into(),
            key_social: "g".into(),
            scale: 1.0,
            resolution: (1280, 720),
            master_volume: 100,
            sound_enabled: true,
            dark: true,
        }
    }
}

impl Settings {
    /// 规范化：DPI/音量钳制，分辨率回落预设，键位取首字符小写。
    pub fn sanitize(&mut self) {
        self.scale = self.scale.clamp(0.5, 4.0);
        self.master_volume = self.master_volume.min(100);
        if !RESOLUTIONS.contains(&self.resolution) {
            self.resolution = (1280, 720);
        }
        for k in [
            &mut self.key_up,
            &mut self.key_down,
            &mut self.key_left,
            &mut self.key_right,
            &mut self.key_attack,
            &mut self.key_items,
            &mut self.key_social,
        ] {
            let c = k.chars().next().unwrap_or(' ');
            *k = c.to_ascii_lowercase().to_string();
        }
    }

    /// 键位 → 方向（方向键恒有效 + 自定义移动键，大小写不敏感）。
    pub fn direction(&self, key: &Key) -> Option<Direction> {
        match key {
            Key::Up => Some(Direction::Up),
            Key::Right => Some(Direction::Right),
            Key::Down => Some(Direction::Down),
            Key::Left => Some(Direction::Left),
            Key::Text(t) => {
                let lower = t.to_ascii_lowercase();
                if lower == self.key_up {
                    Some(Direction::Up)
                } else if lower == self.key_right {
                    Some(Direction::Right)
                } else if lower == self.key_down {
                    Some(Direction::Down)
                } else if lower == self.key_left {
                    Some(Direction::Left)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// 功能键判定（大小写不敏感）。
    pub fn is_key(&self, key: &Key, binding: &str) -> bool {
        match key {
            Key::Text(t) => t.eq_ignore_ascii_case(binding),
            _ => false,
        }
    }

    /// rune Env（DPI/主题）。
    pub fn env(&self) -> rune::Env {
        rune::Env {
            system_dark: self.dark,
            scale: self.scale,
        }
    }

    /// 从 JSON 文本加载（失败回落默认；加载后规范化）。
    pub fn from_json(text: &str) -> Self {
        let mut s: Settings = serde_json::from_str(text).unwrap_or_default();
        s.sanitize();
        s
    }

    /// 序列化为 JSON（美化，便于用户手改）。
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("settings serialize")
    }

    /// 从文件加载（不存在/损坏回落默认）。
    pub fn load(path: &std::path::Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::from_json(&text),
            Err(_) => Self::default(),
        }
    }

    /// 保存到文件（先规范化）。
    pub fn save(&mut self, path: &std::path::Path) -> std::io::Result<()> {
        self.sanitize();
        std::fs::write(path, self.to_json())
    }

    /// 默认设置文件路径（用户目录 client-settings.json；无 HOME 回落临时目录）。
    pub fn default_path() -> std::path::PathBuf {
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        home.join("client-settings.json")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F13.19 验收：默认键位与方向键恒有效；重映射后旧键失效新键生效。
    #[test]
    fn keymap_rebind_and_arrows_always_work() {
        let mut s = Settings::default();
        assert_eq!(s.direction(&Key::Up), Some(Direction::Up));
        assert_eq!(s.direction(&Key::Text("W".into())), Some(Direction::Up));
        assert_eq!(s.direction(&Key::Text("x".into())), None);
        // 重映射：上移改为 t
        s.key_up = "t".into();
        s.sanitize();
        assert_eq!(s.direction(&Key::Text("w".into())), None);
        assert_eq!(s.direction(&Key::Text("T".into())), Some(Direction::Up));
        assert_eq!(s.direction(&Key::Up), Some(Direction::Up));
        // 功能键判定
        assert!(s.is_key(&Key::Text("I".into()), &s.key_items));
        assert!(!s.is_key(&Key::Escape, &s.key_items));
    }

    /// F13.19 验收：DPI/音量钳制 + 分辨率预设回落。
    #[test]
    fn sanitize_clamps_dpi_volume_resolution() {
        let mut s = Settings {
            scale: 99.0,
            master_volume: 250,
            resolution: (123, 456),
            key_up: "WASD".into(),
            ..Default::default()
        };
        s.sanitize();
        assert_eq!(s.scale, 4.0);
        assert_eq!(s.master_volume, 100);
        assert_eq!(s.resolution, (1280, 720));
        assert_eq!(s.key_up, "w"); // 取首字符小写
        s.scale = 0.01;
        s.sanitize();
        assert_eq!(s.scale, 0.5);
        // 全部预设合法
        for r in RESOLUTIONS {
            let mut s2 = Settings {
                resolution: r,
                ..Default::default()
            };
            s2.sanitize();
            assert_eq!(s2.resolution, r);
        }
    }

    /// F13.19 验收：JSON 往返 + 损坏回落默认 + 文件加载/保存。
    #[test]
    fn json_roundtrip_and_file_persistence() {
        let mut s = Settings {
            key_attack: "f".into(),
            scale: 2.0,
            resolution: (1920, 1080),
            master_volume: 60,
            sound_enabled: false,
            dark: false,
            ..Default::default()
        };
        let json = s.to_json();
        let back = Settings::from_json(&json);
        assert_eq!(back, s);
        // 部分字段 JSON（serde default 补齐）
        let partial = Settings::from_json(r#"{"scale":1.5}"#);
        assert_eq!(partial.scale, 1.5);
        assert_eq!(partial.key_up, "w");
        // 损坏回落默认
        assert_eq!(Settings::from_json("not json"), Settings::default());
        // 文件往返（临时目录）
        let dir = std::env::temp_dir().join(format!("openm2-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("client-settings.json");
        s.save(&path).unwrap();
        let loaded = Settings::load(&path);
        assert_eq!(loaded, s);
        // 不存在回落默认
        assert_eq!(
            Settings::load(&dir.join("missing.json")),
            Settings::default()
        );
        std::fs::remove_dir_all(&dir).ok();
        // env 映射
        let e = s.env();
        assert_eq!(e.scale, 2.0);
        assert!(!e.system_dark);
    }

    /// F13.19 验收：全部分辨率预设 × DPI 缩放 headless 渲染成功（多分辨率）。
    #[test]
    fn multi_resolution_and_dpi_headless_render() {
        use crate::ui::{AppState, view};
        use rune::Runtime;
        for (w, h) in RESOLUTIONS {
            for scale in [0.5f32, 1.0, 2.0, 4.0] {
                let mut s = AppState::default();
                s.on_enter_world();
                s.settings.scale = scale;
                s.settings.resolution = (w, h);
                let env = s.settings.env();
                let mut rt = Runtime::new(s, view, (w as f32, h as f32), env);
                rt.frame(0.0);
                assert!(
                    rt.find("world-screen").is_some(),
                    "render failed at {w}x{h} scale={scale}"
                );
                assert!(rt.find("hero-cell").is_some());
            }
        }
    }
}
