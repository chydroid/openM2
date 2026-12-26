//! 登录器生成向导页（P5-T09，F10；详细规划 §7.2）。
//!
//! 三步配置预览（Step1 服务器 / Step2 列表与更新 / Step3 显示公告）+ 校验状态 + 产物清单。
//! 数据为演示用静态状态（真实生成经 openm2-launchgen，规格 docs/protocol/launchgen.md）。
//! headless 验收：`openm2-launchgen-wizard --snap wizard.png --scene normal` / `--tree tree.json`。
//! 文本一律 ASCII（Rune 内嵌字体无 CJK 字形）。

use rune::tok::{self, type_};
use rune::{col, el, row, text, Cx, El};

/// 一步的字段行（演示数据）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepView {
    pub title: &'static str,
    pub fields: Vec<(&'static str, &'static str)>,
    pub valid: bool,
}

pub struct State {
    pub steps: Vec<StepView>,
    /// 当前步骤（0-based）。
    pub current: usize,
    /// 产物清单（generate 成功后填充）。
    pub outputs: Vec<&'static str>,
}

impl Default for State {
    fn default() -> Self {
        State {
            steps: vec![
                StepView {
                    title: "Step1 Server",
                    fields: vec![
                        ("name", "OpenM2Test"),
                        ("ip", "127.0.0.1"),
                        ("port", "7000"),
                    ],
                    valid: true,
                },
                StepView {
                    title: "Step2 List/Update",
                    fields: vec![
                        ("list", "127.0.0.1:1923"),
                        ("config-url", "http://127.0.0.1/Config.txt"),
                        ("update", "127.0.0.1:7008"),
                    ],
                    valid: true,
                },
                StepView {
                    title: "Step3 Display",
                    fields: vec![
                        ("shortcut", "OpenM2"),
                        ("windowed", "YES"),
                        ("multi-open", "6"),
                    ],
                    valid: true,
                },
            ],
            current: 0,
            outputs: vec![],
        }
    }
}

impl State {
    pub fn all_valid(&self) -> bool {
        self.steps.iter().all(|s| s.valid)
    }
}

/// generated 场景：三步全过 + 产物清单（与 launchgen::generate 一致）。
pub fn mark_generated(s: &mut State) {
    s.current = 2;
    s.outputs = vec!["Config.ini", "Config.txt", "list.txt", "serverinfo.txt"];
}

/// invalid 场景：Step2 config-url 校验失败（演示错误态）。
pub fn mark_invalid(s: &mut State) {
    s.current = 1;
    s.steps[1].valid = false;
    s.steps[1].fields[1] = ("config-url", "ftp://bad (INVALID)");
    s.outputs.clear();
}

fn step_card(st: &StepView, idx: usize, current: bool, t: &tok::Theme) -> El {
    // accent 调色板索引：4=green、2=pink/red。
    let dot = el()
        .key(format!("step-dot-{idx}"))
        .size(10.0, 10.0)
        .radius(5.0)
        .fill(if st.valid {
            tok::accent(4, true)
        } else {
            tok::accent(2, true)
        });
    let title = text(format!(
        "{}{} [{}]",
        st.title,
        if current { " [current]" } else { "" },
        if st.valid { "OK" } else { "INVALID" }
    ))
    .key(format!("step-title-{idx}"))
    .font(type_::BODY)
    .color(t.text);
    let mut card = col()
        .key(format!("step-{idx}"))
        .gap(4.0)
        .child(row().gap(8.0).child(dot).child(title));
    for (fi, (k, v)) in st.fields.iter().enumerate() {
        card = card.child(
            text(format!("{k}={v}"))
                .key(format!("field-{idx}-{fi}"))
                .font(type_::BODY)
                .color(t.text),
        );
    }
    card
}

pub fn view(s: &State, _: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    let title = text("OpenM2 Launchgen Wizard")
        .font(type_::TITLE)
        .color(t.text);
    let summary = text(format!(
        "Steps: {} | Valid: {} | Outputs: {}",
        s.steps.len(),
        if s.all_valid() { "YES" } else { "NO" },
        s.outputs.len()
    ))
    .key("summary")
    .font(type_::BODY)
    .color(t.text);
    let mut steps = col().key("steps").gap(12.0);
    for (i, st) in s.steps.iter().enumerate() {
        steps = steps.child(step_card(st, i, s.current == i, &t));
    }
    let mut outputs = col().key("outputs").gap(4.0);
    for (i, o) in s.outputs.iter().enumerate() {
        outputs = outputs.child(
            text(format!("wrote {o}"))
                .key(format!("out-{i}"))
                .font(type_::BODY)
                .color(t.text),
        );
    }
    let actions = row()
        .key("actions")
        .gap(8.0)
        .child(
            text("[Back]")
                .key("btn-back")
                .font(type_::BODY)
                .color(t.text),
        )
        .child(
            text("[Next]")
                .key("btn-next")
                .font(type_::BODY)
                .color(t.text),
        )
        .child(
            text("[Generate]")
                .key("btn-generate")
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
        .child(steps)
        .child(outputs)
        .child(actions)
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
    fn steps_and_actions_exist() {
        let rt = runtime_with(State::default());
        for i in 0..3 {
            assert!(rt.find(&format!("step-{i}")).is_some());
            assert!(rt.find(&format!("step-dot-{i}")).is_some());
            assert!(rt.find(&format!("step-title-{i}")).is_some());
        }
        for k in [
            "steps",
            "summary",
            "outputs",
            "actions",
            "btn-back",
            "btn-next",
            "btn-generate",
        ] {
            assert!(rt.find(k).is_some(), "missing {k}");
        }
        assert!(rt.find("field-0-0").is_some());
        assert!(rt.find("field-2-2").is_some());
    }

    #[test]
    fn generated_scene_lists_outputs() {
        let mut s = State::default();
        assert!(s.all_valid());
        mark_generated(&mut s);
        let rt = runtime_with(s);
        let json = rt.accessibility_json().to_string();
        assert!(json.contains("Valid: YES | Outputs: 4"));
        assert!(json.contains("wrote Config.ini"));
        assert!(json.contains("wrote serverinfo.txt"));
        assert!(json.contains("Step3 Display [current] [OK]"));
    }

    #[test]
    fn invalid_scene_blocks_generate() {
        let mut s = State::default();
        mark_invalid(&mut s);
        assert!(!s.all_valid());
        let rt = runtime_with(s);
        let json = rt.accessibility_json().to_string();
        assert!(json.contains("Valid: NO | Outputs: 0"));
        assert!(json.contains("Step2 List/Update [current] [INVALID]"));
        assert!(json.contains("ftp://bad (INVALID)"));
    }
}
