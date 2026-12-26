//! 工具面板（P6-T08，F12；详细规划 §7.2）。
//!
//! 三区：合区（merge-zone 审计摘要）/ 转换（convert-dbc 结果摘要）/
//! 过滤编辑（敏感词列表增删）。数据为演示用静态状态（真实动作经
//! openm2-tools CLI / admin-api，§7.3 纪律）。
//! headless 验收：`openm2-tool-panel --snap tools.png --scene normal` / `--tree tree.json`。
//! 文本一律 ASCII（Rune 内嵌字体无 CJK 字形）。

use rune::tok::{self, type_};
use rune::{col, el, row, text, Cx, El};

/// 合区审计摘要（键集对齐 tools MergeAudit 子集）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeSummary {
    pub zones: usize,
    pub account_renames: usize,
    pub char_renames: usize,
    pub guild_renames: usize,
    pub guilds_merged: usize,
}

/// 转换结果摘要（键集对齐 convert-dbc CLI stderr 输出）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConvertSummary {
    pub table: &'static str,
    pub rows: usize,
    pub fields: usize,
    pub idx_sorted: bool,
    pub need_level_added: bool,
}

pub struct State {
    pub merge: MergeSummary,
    pub convert: ConvertSummary,
    /// 敏感词过滤列表（过滤编辑区）。
    pub filters: Vec<&'static str>,
    pub selected_filter: Option<usize>,
}

impl Default for State {
    fn default() -> Self {
        State {
            merge: MergeSummary {
                zones: 2,
                account_renames: 3,
                char_renames: 5,
                guild_renames: 1,
                guilds_merged: 1,
            },
            convert: ConvertSummary {
                table: "StdItems",
                rows: 234,
                fields: 34,
                idx_sorted: true,
                need_level_added: true,
            },
            filters: vec!["spam", "cheat", "abuse"],
            selected_filter: Some(0),
        }
    }
}

fn section_title(s: &str, key: &str, t: &tok::Theme) -> El {
    text(s).key(key).font(type_::BODY).color(t.text)
}

fn merge_section(m: &MergeSummary, t: &tok::Theme) -> El {
    let stats = text(format!(
        "zones={} acc_renames={} char_renames={} guild_renames={} merged={}",
        m.zones, m.account_renames, m.char_renames, m.guild_renames, m.guilds_merged
    ))
    .key("merge-stats")
    .font(type_::BODY)
    .color(t.text);
    let actions = row()
        .key("merge-actions")
        .gap(8.0)
        .child(
            text("[Merge Zones]")
                .key("btn-merge")
                .font(type_::BODY)
                .color(t.text),
        )
        .child(
            text("[Policy: rename]")
                .key("btn-policy")
                .font(type_::BODY)
                .color(t.text),
        );
    col()
        .key("merge-section")
        .gap(6.0)
        .child(section_title("== Merge Zone ==", "merge-title", t))
        .child(stats)
        .child(actions)
}

fn convert_section(c: &ConvertSummary, t: &tok::Theme) -> El {
    let stats = text(format!(
        "table={} rows={} fields={} idx_sorted={} need_level={}",
        c.table,
        c.rows,
        c.fields,
        if c.idx_sorted { "YES" } else { "NO" },
        if c.need_level_added { "YES" } else { "NO" }
    ))
    .key("convert-stats")
    .font(type_::BODY)
    .color(t.text);
    let actions = row()
        .key("convert-actions")
        .gap(8.0)
        .child(
            text("[Convert DBC]")
                .key("btn-convert")
                .font(type_::BODY)
                .color(t.text),
        )
        .child(
            text("[Export SQL]")
                .key("btn-export-sql")
                .font(type_::BODY)
                .color(t.text),
        );
    col()
        .key("convert-section")
        .gap(6.0)
        .child(section_title("== Convert DBC ==", "convert-title", t))
        .child(stats)
        .child(actions)
}

fn filter_section(s: &State, t: &tok::Theme) -> El {
    let mut list = col().key("filter-list").gap(4.0);
    for (i, w) in s.filters.iter().enumerate() {
        let selected = s.selected_filter == Some(i);
        let dot = el()
            .key(format!("fdot-{i}"))
            .size(8.0, 8.0)
            .radius(4.0)
            .fill(tok::accent(if selected { 0 } else { 4 }, true));
        let label = text(format!(
            "{}{}",
            w,
            if selected { " [selected]" } else { "" }
        ))
        .key(format!("filter-{i}"))
        .font(type_::BODY)
        .color(t.text);
        list = list.child(
            row()
                .key(format!("frow-{i}"))
                .gap(8.0)
                .child(dot)
                .child(label),
        );
    }
    let actions = row()
        .key("filter-actions")
        .gap(8.0)
        .child(
            text("[Add Word]")
                .key("btn-add-filter")
                .font(type_::BODY)
                .color(t.text),
        )
        .child(
            text("[Remove]")
                .key("btn-remove-filter")
                .font(type_::BODY)
                .color(t.text),
        );
    col()
        .key("filter-section")
        .gap(6.0)
        .child(section_title("== Word Filter ==", "filter-title", t))
        .child(list)
        .child(actions)
}

pub fn view(s: &State, _: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    let title = text("OpenM2 Tool Panel").font(type_::TITLE).color(t.text);
    let summary = text(format!(
        "Merge zones: {} | Convert rows: {} | Filters: {}",
        s.merge.zones,
        s.convert.rows,
        s.filters.len()
    ))
    .key("summary")
    .font(type_::BODY)
    .color(t.text);
    col()
        .w_full()
        .h_full()
        .center()
        .gap(16.0)
        .fill(t.bg)
        .child(title)
        .child(summary)
        .child(merge_section(&s.merge, &t))
        .child(convert_section(&s.convert, &t))
        .child(filter_section(s, &t))
}

/// merged 场景：三区合区完成（headless `--scene merged` 与测试共用）。
pub fn apply_merge_demo(s: &mut State) {
    s.merge = MergeSummary {
        zones: 3,
        account_renames: 7,
        char_renames: 12,
        guild_renames: 2,
        guilds_merged: 2,
    };
}

/// filtered 场景：新增敏感词并选中（headless `--scene filtered`）。
pub fn add_filter_demo(s: &mut State) {
    s.filters.push("scam");
    s.selected_filter = Some(s.filters.len() - 1);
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
        let mut rt = Runtime::new(s, view, (560.0, 560.0), env);
        rt.frame(0.0);
        rt
    }

    #[test]
    fn sections_and_actions_exist() {
        let rt = runtime_with(State::default());
        for k in [
            "summary",
            "merge-section",
            "merge-stats",
            "btn-merge",
            "btn-policy",
            "convert-section",
            "convert-stats",
            "btn-convert",
            "btn-export-sql",
            "filter-section",
            "filter-list",
            "btn-add-filter",
            "btn-remove-filter",
        ] {
            assert!(rt.find(k).is_some(), "missing {k}");
        }
        for i in 0..3 {
            assert!(rt.find(&format!("filter-{i}")).is_some());
            assert!(rt.find(&format!("fdot-{i}")).is_some());
        }
    }

    #[test]
    fn summary_and_stats_text() {
        let rt = runtime_with(State::default());
        let json = rt.accessibility_json().to_string();
        assert!(json.contains("Merge zones: 2 | Convert rows: 234 | Filters: 3"));
        assert!(json.contains("table=StdItems rows=234 fields=34"));
        assert!(json.contains("idx_sorted=YES need_level=YES"));
        assert!(json.contains("spam [selected]"));
        assert!(json.contains("zones=2 acc_renames=3"));
    }

    #[test]
    fn merged_scene_updates_audit() {
        let mut s = State::default();
        apply_merge_demo(&mut s);
        assert_eq!(s.merge.zones, 3);
        let rt = runtime_with(s);
        let json = rt.accessibility_json().to_string();
        assert!(json.contains("Merge zones: 3"));
        assert!(json.contains("guild_renames=2 merged=2"));
    }

    #[test]
    fn filtered_scene_adds_word() {
        let mut s = State::default();
        add_filter_demo(&mut s);
        assert_eq!(s.filters.len(), 4);
        let rt = runtime_with(s);
        assert!(rt.find("filter-3").is_some());
        let json = rt.accessibility_json().to_string();
        assert!(json.contains("Filters: 4"));
        assert!(json.contains("scam [selected]"));
    }
}
