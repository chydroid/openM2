//! P0-T04 服务状态面板 Demo 入口。
//! GUI：`cargo run -p openm2-ui --bin openm2-status-panel`
//! headless：`... -- --snap panel.png --scene all-up` / `--tree tree.json` / `--list-scenes`

#![forbid(unsafe_code)]

use openm2_ui::status_panel::{State, mark_db_down, view};
use rune::AppSpec;

fn main() {
    rune::run(AppSpec::<State> {
        scenes: &[("all-up", |_s| {}), ("degraded", mark_db_down)],
        ..AppSpec::new("OpenM2 Status", (360.0, 280.0), State::default, view)
    });
}
