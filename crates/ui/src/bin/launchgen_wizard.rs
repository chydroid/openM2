//! P5-T09 登录器生成向导页入口。
//! GUI：`cargo run -p openm2-ui --bin openm2-launchgen-wizard`
//! headless：`... -- --snap wizard.png --scene normal` / `--tree tree.json` / `--list-scenes`

#![forbid(unsafe_code)]

use openm2_ui::launchgen_wizard::{State, mark_generated, mark_invalid, view};
use rune::AppSpec;

fn main() {
    rune::run(AppSpec::<State> {
        scenes: &[
            ("normal", |_s| {}),
            ("generated", mark_generated),
            ("invalid", mark_invalid),
        ],
        ..AppSpec::new(
            "OpenM2 Launchgen Wizard",
            (560.0, 560.0),
            State::default,
            view,
        )
    });
}
