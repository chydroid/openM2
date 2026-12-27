//! P5-T09 微端管理页入口。
//! GUI：`cargo run -p openm2-ui --bin openm2-micro-admin`
//! headless：`... -- --snap micro.png --scene normal` / `--tree tree.json` / `--list-scenes`

#![forbid(unsafe_code)]

use openm2_ui::micro_admin::{State, mark_direct, mark_repaired, view};
use rune::AppSpec;

fn main() {
    rune::run(AppSpec::<State> {
        scenes: &[
            ("normal", |_s| {}),
            ("direct", mark_direct),
            ("repaired", mark_repaired),
        ],
        ..AppSpec::new("OpenM2 Micro Admin", (560.0, 480.0), State::default, view)
    });
}
