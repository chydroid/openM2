//! P3-T06 引擎监控页入口。
//! GUI：`cargo run -p openm2-ui --bin openm2-engine-monitor`
//! headless：`... -- --snap engine.png --scene normal` / `--tree tree.json` / `--list-scenes`

#![forbid(unsafe_code)]

use openm2_ui::engine_monitor::{mark_degraded, view, State};
use rune::AppSpec;

fn main() {
    rune::run(AppSpec::<State> {
        scenes: &[("normal", |_s| {}), ("degraded", mark_degraded)],
        ..AppSpec::new("OpenM2 Engines", (480.0, 400.0), State::default, view)
    });
}
