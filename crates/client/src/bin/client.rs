//! C-T01 客户端入口（F13 C 轨）。
//! GUI：`cargo run -p openm2-client --bin openm2-client`
//! headless：`... -- --snap client.png --scene login` / `--tree tree.json` / `--list-scenes`
//!
//! 网络接线（Login 按钮 → ClientSession）在 C-T02 headless 流程断言中驱动；
//! 本入口先交付窗口骨架 + 场景（三 OS 构建绿验收）。

#![forbid(unsafe_code)]

use openm2_client::settings::Settings;
use openm2_client::ui::{scene_char_select, scene_login_filled, view, AppState};
use openm2_client::world::scene_world;
use rune::AppSpec;

/// 初始状态：加载用户设置（键位/DPI/音量；损坏回落默认，C-T13）。
fn init_state() -> AppState {
    AppState {
        settings: Settings::load(&Settings::default_path()),
        ..Default::default()
    }
}

fn main() {
    let settings = Settings::load(&Settings::default_path());
    let (w, h) = settings.resolution;
    rune::run(AppSpec::<AppState> {
        scenes: &[
            ("login", |_s| {}),
            ("login-filled", scene_login_filled),
            ("char-select", scene_char_select),
            ("world", scene_world),
        ],
        ..AppSpec {
            on_key: Some(openm2_client::input::on_key),
            ..AppSpec::new("OpenM2 Client", (w as f32, h as f32), init_state, view)
        }
    });
}
