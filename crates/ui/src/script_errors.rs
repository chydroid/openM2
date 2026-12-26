//! 脚本错误面板（P4-T10，F9；详细规划 §7.2 工具面板子视图）。
//!
//! 展示脚本引擎错误流水：解析错误（行号+原因）、VM 运行时错误、
//! Rhai/WASM 宿主限额击杀。数据为演示用静态状态（真实数据经 admin-api
//! 引擎状态端点，§7.3 纪律）。
//! headless 验收：`openm2-script-errors --snap scripts.png --scene errors` / `--tree tree.json`。
//! 文本一律 ASCII（Rune 内嵌字体无 CJK 字形）。

use rune::tok::{self, type_};
use rune::{col, el, row, text, Cx, El};

/// 错误来源（对齐 script crate 的错误族）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorSource {
    Parse,
    Vm,
    Rhai,
    Wasm,
}

impl ErrorSource {
    pub fn label(self) -> &'static str {
        match self {
            ErrorSource::Parse => "PARSE",
            ErrorSource::Vm => "VM",
            ErrorSource::Rhai => "RHAI",
            ErrorSource::Wasm => "WASM",
        }
    }
}

/// 单条错误记录（同键错误聚合计数）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptErrorRecord {
    pub script: &'static str,
    pub line: usize,
    pub source: ErrorSource,
    pub message: &'static str,
    pub count: u32,
}

pub struct State {
    pub errors: Vec<ScriptErrorRecord>,
    /// 已加载脚本总数（分母，用于错误率展示）。
    pub scripts_loaded: u32,
}

impl Default for State {
    fn default() -> Self {
        State {
            errors: Vec::new(),
            scripts_loaded: 214,
        }
    }
}

impl State {
    pub fn total_occurrences(&self) -> u32 {
        self.errors.iter().map(|e| e.count).sum()
    }
}

/// errors 场景：三类宿主各一条典型错误（headless `--scene errors` 与测试共用）。
pub fn mark_errors(s: &mut State) {
    s.errors = vec![
        ScriptErrorRecord {
            script: "Market_Def/tavern.txt",
            line: 42,
            source: ErrorSource::Parse,
            message: "unknown directive #SAYY",
            count: 3,
        },
        ScriptErrorRecord {
            script: "QManage.txt",
            line: 108,
            source: ErrorSource::Vm,
            message: "unknown command GIVEGOLD",
            count: 1,
        },
        ScriptErrorRecord {
            script: "plugins/quest.rhai",
            line: 7,
            source: ErrorSource::Rhai,
            message: "operation limit exceeded (killed)",
            count: 2,
        },
        ScriptErrorRecord {
            script: "plugins/demo.wasm",
            line: 0,
            source: ErrorSource::Wasm,
            message: "fuel exhausted (killed)",
            count: 1,
        },
    ];
}

fn error_row(e: &ScriptErrorRecord, idx: usize, t: &tok::Theme) -> El {
    // accent 调色板索引：2=pink/red（错误）、3=yellow（警告聚合）。
    let badge = el()
        .key(format!("badge-{idx}"))
        .size(10.0, 10.0)
        .radius(5.0)
        .fill(tok::accent(2, true));
    let head = text(format!(
        "[{}] {}:{} x{}",
        e.source.label(),
        e.script,
        e.line,
        e.count
    ))
    .key(format!("err-head-{idx}"))
    .font(type_::BODY)
    .color(t.text);
    let msg = text(e.message.to_string())
        .key(format!("err-msg-{idx}"))
        .font(type_::BODY)
        .color(t.text);
    col()
        .key(format!("err-{idx}"))
        .gap(2.0)
        .child(row().gap(8.0).child(badge).child(head))
        .child(msg)
}

pub fn view(s: &State, _: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    let title = text("OpenM2 Script Errors")
        .font(type_::TITLE)
        .color(t.text);
    let summary = text(format!(
        "scripts_loaded={} errors={} occurrences={}",
        s.scripts_loaded,
        s.errors.len(),
        s.total_occurrences()
    ))
    .key("summary")
    .font(type_::BODY)
    .color(t.text);
    let mut list = col().key("error-list").gap(10.0);
    if s.errors.is_empty() {
        list = list.child(
            text("No script errors. All green.".to_string())
                .key("all-green")
                .font(type_::BODY)
                .color(t.text),
        );
    } else {
        for (i, e) in s.errors.iter().enumerate() {
            list = list.child(error_row(e, i, &t));
        }
    }
    col()
        .w_full()
        .h_full()
        .center()
        .gap(16.0)
        .fill(t.bg)
        .child(title)
        .child(summary)
        .child(list)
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
        let mut rt = Runtime::new(s, view, (560.0, 480.0), env);
        rt.frame(0.0);
        rt
    }

    #[test]
    fn empty_state_shows_all_green() {
        let rt = runtime_with(State::default());
        assert!(rt.find("all-green").is_some());
        assert!(rt.find("summary").is_some());
        let json = rt.accessibility_json().to_string();
        assert!(json.contains("scripts_loaded=214 errors=0 occurrences=0"));
        assert!(json.contains("Script Errors"));
    }

    #[test]
    fn errors_scene_lists_all_sources() {
        let mut s = State::default();
        mark_errors(&mut s);
        assert_eq!(s.total_occurrences(), 7);
        let rt = runtime_with(s);
        assert!(rt.find("all-green").is_none());
        for i in 0..4 {
            assert!(rt.find(&format!("err-{i}")).is_some());
            assert!(rt.find(&format!("badge-{i}")).is_some());
        }
        let json = rt.accessibility_json().to_string();
        assert!(json.contains("[PARSE] Market_Def/tavern.txt:42 x3"));
        assert!(json.contains("[VM] QManage.txt:108 x1"));
        assert!(json.contains("[RHAI] plugins/quest.rhai:7 x2"));
        assert!(json.contains("[WASM] plugins/demo.wasm:0 x1"));
        assert!(json.contains("errors=4 occurrences=7"));
    }
}
