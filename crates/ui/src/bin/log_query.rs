//! P3-T06 日志查询页入口。
//! GUI：`cargo run -p openm2-ui --bin openm2-log-query`
//! headless：`... -- --snap logs.png --scene normal` / `--tree tree.json` / `--list-scenes`

#![forbid(unsafe_code)]

use openm2_ui::log_query::{State, mark_empty, view};
use rune::AppSpec;

fn main() {
    rune::run(AppSpec::<State> {
        scenes: &[("normal", |_s| {}), ("empty", mark_empty)],
        ..AppSpec::new("OpenM2 Logs", (560.0, 440.0), State::default, view)
    });
}
