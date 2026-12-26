//! 日志查询页（P3-T06，F8.6；详细规划 §7.2）。
//!
//! 检索条件（category/account/char/时间区间）+ 结果行 + 导出位。
//! 数据为演示用静态状态（真实数据经 admin-api /api/logs，§7.3 纪律；
//! 查询契约对齐 openm2-log LogQuery：多条件 AND、[from,to)、limit 上限）。
//! headless 验收：`openm2-log-query --snap logs.png --scene normal` / `--tree tree.json`。
//! 文本一律 ASCII（Rune 内嵌字体无 CJK 字形）。

use rune::tok::{self, type_};
use rune::{col, row, text, Cx, El};

/// 查询条件（演示态；键名对齐 LogQuery）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryForm {
    pub category: &'static str,
    pub account: &'static str,
    pub char_name: &'static str,
    pub from_ts: i64,
    pub to_ts: i64,
}

/// 结果行（对齐 LogRecord 展示子集）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogRow {
    pub ts: i64,
    pub category: &'static str,
    pub level: &'static str,
    pub account: &'static str,
    pub message: &'static str,
}

pub struct State {
    pub form: QueryForm,
    pub rows: Vec<LogRow>,
}

impl Default for State {
    fn default() -> Self {
        State {
            form: QueryForm {
                category: "chat",
                account: "alice",
                char_name: "",
                from_ts: 1_700_000_000,
                to_ts: 1_700_003_600,
            },
            rows: vec![
                LogRow {
                    ts: 1_700_000_100,
                    category: "chat",
                    level: "info",
                    account: "alice",
                    message: "hello world",
                },
                LogRow {
                    ts: 1_700_000_200,
                    category: "chat",
                    level: "warn",
                    account: "alice",
                    message: "word filtered",
                },
                LogRow {
                    ts: 1_700_000_300,
                    category: "chat",
                    level: "info",
                    account: "alice",
                    message: "guild chat",
                },
            ],
        }
    }
}

fn log_line(r: &LogRow, idx: usize, t: &tok::Theme) -> El {
    text(format!(
        "[{}] {} {} {}: {}",
        r.ts, r.category, r.level, r.account, r.message
    ))
    .key(format!("row-{idx}"))
    .font(type_::BODY)
    .color(t.text)
}

pub fn view(s: &State, _: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    let title = text("OpenM2 Log Query").font(type_::TITLE).color(t.text);
    let form = text(format!(
        "category={} account={} char={} from={} to={}",
        s.form.category, s.form.account, s.form.char_name, s.form.from_ts, s.form.to_ts
    ))
    .key("query-form")
    .font(type_::BODY)
    .color(t.text);
    let count = text(format!("Results: {}", s.rows.len()))
        .key("result-count")
        .font(type_::BODY)
        .color(t.text);
    let mut list = col().key("log-list").gap(6.0);
    for (i, r) in s.rows.iter().enumerate() {
        list = list.child(log_line(r, i, &t));
    }
    let actions = row()
        .key("actions")
        .gap(8.0)
        .child(
            text("[Search]")
                .key("btn-search")
                .font(type_::BODY)
                .color(t.text),
        )
        .child(
            text("[Export JSONL]")
                .key("btn-export")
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
        .child(form)
        .child(count)
        .child(list)
        .child(actions)
}

/// empty 场景：无命中（headless `--scene empty` 与测试共用）。
pub fn mark_empty(s: &mut State) {
    s.rows.clear();
    s.form.account = "ghost";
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
        let mut rt = Runtime::new(s, view, (560.0, 440.0), env);
        rt.frame(0.0);
        rt
    }

    #[test]
    fn form_rows_actions_exist() {
        let rt = runtime_with(State::default());
        for k in [
            "query-form",
            "result-count",
            "log-list",
            "actions",
            "btn-search",
            "btn-export",
        ] {
            assert!(rt.find(k).is_some(), "missing {k}");
        }
        for i in 0..3 {
            assert!(rt.find(&format!("row-{i}")).is_some());
        }
    }

    #[test]
    fn query_form_and_results_rendered() {
        let rt = runtime_with(State::default());
        let json = rt.accessibility_json().to_string();
        assert!(json.contains("category=chat account=alice"));
        assert!(json.contains("Results: 3"));
        assert!(json.contains("word filtered"));
        assert!(json.contains("Log Query"));
    }

    #[test]
    fn empty_scene_zero_results() {
        let mut s = State::default();
        mark_empty(&mut s);
        let rt = runtime_with(s);
        let json = rt.accessibility_json().to_string();
        assert!(json.contains("Results: 0"));
        assert!(json.contains("account=ghost"));
        assert!(rt.find("row-0").is_none());
    }
}
