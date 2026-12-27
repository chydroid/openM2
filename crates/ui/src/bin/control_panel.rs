//! P2-T11 总控面板入口。
//! GUI：`cargo run -p openm2-ui --bin openm2-control-panel`
//! headless：`... -- --snap control.png --scene all-up` / `--tree tree.json` / `--list-scenes`

#![forbid(unsafe_code)]

use openm2_ui::control_panel::{State, mark_db_down, view};
use rune::AppSpec;

fn main() {
    rune::run(AppSpec::<State> {
        scenes: &[("all-up", |_s| {}), ("degraded", mark_db_down)],
        ..AppSpec::new("OpenM2 Control", (480.0, 360.0), State::default, view)
    });
}
