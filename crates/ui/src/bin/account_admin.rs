//! P3-T06 账号管理页入口。
//! GUI：`cargo run -p openm2-ui --bin openm2-account-admin`
//! headless：`... -- --snap accounts.png --scene normal` / `--tree tree.json` / `--list-scenes`

#![forbid(unsafe_code)]

use openm2_ui::account_admin::{mark_all_banned, view, State};
use rune::AppSpec;

fn main() {
    rune::run(AppSpec::<State> {
        scenes: &[("normal", |_s| {}), ("banned", mark_all_banned)],
        ..AppSpec::new("OpenM2 Accounts", (520.0, 440.0), State::default, view)
    });
}
