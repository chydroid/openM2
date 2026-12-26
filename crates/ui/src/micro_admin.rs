//! 微端管理页（P5-T09，F10；详细规划 §7.2）。
//!
//! 更新资源清单（pak 条目/大小/校验）+ 缓存模式（Memory/Direct）+ 线路组负载视图。
//! 数据为演示用静态状态（真实数据经 update-srv/admin-api，规格 docs/protocol/update.md）。
//! headless 验收：`openm2-micro-admin --snap micro.png --scene normal` / `--tree tree.json`。
//! 文本一律 ASCII（Rune 内嵌字体无 CJK 字形）。

use rune::tok::{self, type_};
use rune::{col, el, row, text, Cx, El};

/// 资源条目行（对齐 update-srv 资源清单子集）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceRow {
    pub name: &'static str,
    pub size_kb: u64,
    pub crc_ok: bool,
}

/// 线路组负载行。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineRow {
    pub group: &'static str,
    pub online: u32,
    pub capacity: u32,
}

pub struct State {
    pub cache_mode: &'static str,
    pub resources: Vec<ResourceRow>,
    pub lines: Vec<LineRow>,
}

impl Default for State {
    fn default() -> Self {
        State {
            cache_mode: "Memory",
            resources: vec![
                ResourceRow {
                    name: "data.pak",
                    size_kb: 20480,
                    crc_ok: true,
                },
                ResourceRow {
                    name: "sound.pak",
                    size_kb: 8192,
                    crc_ok: true,
                },
                ResourceRow {
                    name: "map.pak",
                    size_kb: 40960,
                    crc_ok: false,
                },
            ],
            lines: vec![
                LineRow {
                    group: "telecom",
                    online: 120,
                    capacity: 500,
                },
                LineRow {
                    group: "unicom",
                    online: 80,
                    capacity: 500,
                },
                LineRow {
                    group: "default",
                    online: 30,
                    capacity: 1000,
                },
            ],
        }
    }
}

impl State {
    pub fn bad_crc_count(&self) -> usize {
        self.resources.iter().filter(|r| !r.crc_ok).count()
    }
}

/// direct 场景：缓存切 Direct 模式（headless `--scene direct` 与测试共用）。
pub fn mark_direct(s: &mut State) {
    s.cache_mode = "Direct";
}

/// repaired 场景：全部资源 CRC 通过。
pub fn mark_repaired(s: &mut State) {
    for r in &mut s.resources {
        r.crc_ok = true;
    }
}

fn resource_card(r: &ResourceRow, idx: usize, t: &tok::Theme) -> El {
    // accent 调色板索引：4=green、2=pink/red。
    let dot = el()
        .key(format!("res-dot-{idx}"))
        .size(10.0, 10.0)
        .radius(5.0)
        .fill(if r.crc_ok {
            tok::accent(4, true)
        } else {
            tok::accent(2, true)
        });
    let title = text(format!(
        "{} {}KB [{}]",
        r.name,
        r.size_kb,
        if r.crc_ok { "CRC-OK" } else { "CRC-BAD" }
    ))
    .key(format!("res-{idx}"))
    .font(type_::BODY)
    .color(t.text);
    row()
        .key(format!("res-card-{idx}"))
        .gap(8.0)
        .child(dot)
        .child(title)
}

pub fn view(s: &State, _: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    let title = text("OpenM2 Micro Client Admin")
        .font(type_::TITLE)
        .color(t.text);
    let summary = text(format!(
        "Cache: {} | Resources: {} | CRC-BAD: {}",
        s.cache_mode,
        s.resources.len(),
        s.bad_crc_count()
    ))
    .key("summary")
    .font(type_::BODY)
    .color(t.text);
    let mut resources = col().key("resources").gap(8.0);
    for (i, r) in s.resources.iter().enumerate() {
        resources = resources.child(resource_card(r, i, &t));
    }
    let mut lines = col().key("lines").gap(4.0);
    for (i, l) in s.lines.iter().enumerate() {
        lines = lines.child(
            text(format!("{} {}/{}", l.group, l.online, l.capacity))
                .key(format!("line-{i}"))
                .font(type_::BODY)
                .color(t.text),
        );
    }
    let actions = row()
        .key("actions")
        .gap(8.0)
        .child(
            text("[Rebuild CRC]")
                .key("btn-rebuild")
                .font(type_::BODY)
                .color(t.text),
        )
        .child(
            text("[Switch Cache]")
                .key("btn-cache")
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
        .child(resources)
        .child(lines)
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
        let mut rt = Runtime::new(s, view, (560.0, 480.0), env);
        rt.frame(0.0);
        rt
    }

    #[test]
    fn resources_lines_actions_exist() {
        let rt = runtime_with(State::default());
        for i in 0..3 {
            assert!(rt.find(&format!("res-card-{i}")).is_some());
            assert!(rt.find(&format!("res-dot-{i}")).is_some());
            assert!(rt.find(&format!("line-{i}")).is_some());
        }
        for k in [
            "resources",
            "lines",
            "summary",
            "actions",
            "btn-rebuild",
            "btn-cache",
        ] {
            assert!(rt.find(k).is_some(), "missing {k}");
        }
    }

    #[test]
    fn summary_and_crc_bad_flag() {
        let s = State::default();
        assert_eq!(s.bad_crc_count(), 1);
        let rt = runtime_with(s);
        let json = rt.accessibility_json().to_string();
        assert!(json.contains("Cache: Memory | Resources: 3 | CRC-BAD: 1"));
        assert!(json.contains("map.pak 40960KB [CRC-BAD]"));
        assert!(json.contains("telecom 120/500"));
    }

    #[test]
    fn direct_and_repaired_scenes() {
        let mut s = State::default();
        mark_direct(&mut s);
        mark_repaired(&mut s);
        assert_eq!(s.bad_crc_count(), 0);
        let rt = runtime_with(s);
        let json = rt.accessibility_json().to_string();
        assert!(json.contains("Cache: Direct"));
        assert!(json.contains("CRC-BAD: 0"));
    }
}
