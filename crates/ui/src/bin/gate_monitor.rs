//! P2-T11 网关监控页入口。
//! GUI：`cargo run -p openm2-ui --bin openm2-gate-monitor`
//! headless：`... -- --snap gates.png --scene normal` / `--tree tree.json` / `--list-scenes`

#![forbid(unsafe_code)]

use openm2_ui::gate_monitor::{mark_run_flood, view, State};
use rune::AppSpec;

fn main() {
    rune::run(AppSpec::<State> {
        scenes: &[("normal", |_s| {}), ("flood", mark_run_flood)],
        ..AppSpec::new("OpenM2 Gates", (480.0, 400.0), State::default, view)
    });
}
