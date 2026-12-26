//! P4-T10 脚本错误面板入口。
//! GUI：`cargo run -p openm2-ui --bin openm2-script-errors`
//! headless：`... -- --snap scripts.png --scene errors` / `--tree tree.json` / `--list-scenes`

#![forbid(unsafe_code)]

use openm2_ui::script_errors::{mark_errors, view, State};
use rune::AppSpec;

fn main() {
    rune::run(AppSpec::<State> {
        scenes: &[("normal", |_s| {}), ("errors", mark_errors)],
        ..AppSpec::new("OpenM2 Script Errors", (560.0, 480.0), State::default, view)
    });
}
