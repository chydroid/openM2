//! 账号管理页（P3-T06，F2/F7；详细规划 §7.2）。
//!
//! 账号列表（脱敏视图，对齐 admin-api AccountView）+ 封禁/解封/强制改密操作位。
//! 数据为演示用静态状态（真实数据经 admin-api /api/accounts，§7.3 纪律）。
//! headless 验收：`openm2-account-admin --snap accounts.png --scene normal` / `--tree tree.json`。
//! 文本一律 ASCII（Rune 内嵌字体无 CJK 字形）。

use rune::tok::{self, type_};
use rune::{col, el, row, text, Cx, El};

/// 账号脱敏行（键集对齐 admin-api AccountView 子集）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountRow {
    pub name: &'static str,
    pub ban_until: i64,
    pub must_change_pw: bool,
    pub error_count: i64,
    pub last_login_ip: &'static str,
}

pub struct State {
    pub accounts: Vec<AccountRow>,
    /// 当前选中账号（操作目标）。
    pub selected: Option<usize>,
}

impl Default for State {
    fn default() -> Self {
        State {
            accounts: vec![
                AccountRow {
                    name: "alice",
                    ban_until: 0,
                    must_change_pw: false,
                    error_count: 0,
                    last_login_ip: "127.0.0.1",
                },
                AccountRow {
                    name: "bob",
                    ban_until: 1_900_000_000,
                    must_change_pw: true,
                    error_count: 5,
                    last_login_ip: "10.0.0.8",
                },
                AccountRow {
                    name: "carol",
                    ban_until: 0,
                    must_change_pw: false,
                    error_count: 1,
                    last_login_ip: "10.0.0.9",
                },
            ],
            selected: Some(0),
        }
    }
}

impl State {
    pub fn banned_count(&self) -> usize {
        self.accounts.iter().filter(|a| a.ban_until > 0).count()
    }
}

fn account_card(a: &AccountRow, idx: usize, selected: bool, t: &tok::Theme) -> El {
    // accent 调色板索引：4=green、2=pink/red、0=blue。
    let banned = a.ban_until > 0;
    let dot = el()
        .key(format!("dot-{idx}"))
        .size(10.0, 10.0)
        .radius(5.0)
        .fill(if banned {
            tok::accent(2, true)
        } else {
            tok::accent(4, true)
        });
    let title = text(format!(
        "{}{}",
        a.name,
        if selected { " [selected]" } else { "" }
    ))
    .key(format!("name-{idx}"))
    .font(type_::BODY)
    .color(t.text);
    let stats = text(format!(
        "ban_until={} must_change={} errors={} ip={}",
        a.ban_until,
        if a.must_change_pw { "YES" } else { "NO" },
        a.error_count,
        a.last_login_ip
    ))
    .key(format!("stats-{idx}"))
    .font(type_::BODY)
    .color(t.text);
    col()
        .key(format!("card-{idx}"))
        .gap(4.0)
        .child(row().gap(8.0).child(dot).child(title))
        .child(stats)
}

pub fn view(s: &State, _: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    let title = text("OpenM2 Account Admin")
        .font(type_::TITLE)
        .color(t.text);
    let summary = text(format!(
        "Accounts: {} | Banned: {}",
        s.accounts.len(),
        s.banned_count()
    ))
    .key("summary")
    .font(type_::BODY)
    .color(t.text);
    let mut list = col().key("account-list").gap(12.0);
    for (i, a) in s.accounts.iter().enumerate() {
        list = list.child(account_card(a, i, s.selected == Some(i), &t));
    }
    // 操作位（演示：按钮元素存在性即验收；真实动作经 admin-api POST，P3 后续）
    let actions = row()
        .key("actions")
        .gap(8.0)
        .child(text("[Ban]").key("btn-ban").font(type_::BODY).color(t.text))
        .child(
            text("[Unban]")
                .key("btn-unban")
                .font(type_::BODY)
                .color(t.text),
        )
        .child(
            text("[Force PW Change]")
                .key("btn-force-pw")
                .font(type_::BODY)
                .color(t.text),
        );
    col()
        .w_full()
        .h_full()
        .center()
        .gap(16.0)
        .fill(t.bg)
        .child(title)
        .child(summary)
        .child(list)
        .child(actions)
}

/// banned 场景：全部账号封禁（headless `--scene banned` 与测试共用）。
pub fn mark_all_banned(s: &mut State) {
    for a in &mut s.accounts {
        a.ban_until = 1_900_000_000;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    fn runtime_with(s: State) -> Runtime<State> {
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(s, view, (520.0, 440.0), env);
        rt.frame(0.0);
        rt
    }

    #[test]
    fn cards_and_actions_exist() {
        let rt = runtime_with(State::default());
        for i in 0..3 {
            assert!(rt.find(&format!("card-{i}")).is_some());
            assert!(rt.find(&format!("dot-{i}")).is_some());
            assert!(rt.find(&format!("stats-{i}")).is_some());
        }
        for k in [
            "account-list",
            "summary",
            "actions",
            "btn-ban",
            "btn-unban",
            "btn-force-pw",
        ] {
            assert!(rt.find(k).is_some(), "missing {k}");
        }
    }

    #[test]
    fn summary_counts_and_selection() {
        let s = State::default();
        assert_eq!(s.banned_count(), 1);
        let rt = runtime_with(s);
        let json = rt.accessibility_json().to_string();
        assert!(json.contains("Accounts: 3 | Banned: 1"));
        assert!(json.contains("alice [selected]"));
        assert!(json.contains("ban_until=1900000000"));
    }

    #[test]
    fn banned_scene_marks_all() {
        let mut s = State::default();
        mark_all_banned(&mut s);
        assert_eq!(s.banned_count(), 3);
        let rt = runtime_with(s);
        let json = rt.accessibility_json().to_string();
        assert!(json.contains("Banned: 3"));
    }
}
