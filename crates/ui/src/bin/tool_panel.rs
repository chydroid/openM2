//! P6-T08 工具面板入口。
//! GUI：`cargo run -p openm2-ui --bin openm2-tool-panel`
//! headless：`... -- --snap tools.png --scene normal` / `--tree tree.json` / `--list-scenes`

#![forbid(unsafe_code)]

use openm2_ui::tool_panel::{add_filter_demo, apply_merge_demo, view, State};
use rune::AppSpec;

fn main() {
    rune::run(AppSpec::<State> {
        scenes: &[
            ("normal", |_s| {}),
            ("merged", apply_merge_demo),
            ("filtered", add_filter_demo),
        ],
        ..AppSpec::new("OpenM2 Tools", (560.0, 560.0), State::default, view)
    });
}
