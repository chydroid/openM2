//! 引擎监控页（P3-T06，F4/F1；P4-T10 扩展脚本错误计数与插件状态；详细规划 §7.2）。
//!
//! M2 引擎指标：在线人数/地图数/消息速率/存盘队列/内存/脚本错误/插件宿主。
//! 数据为演示用静态状态（真实数据经 admin-api /metrics 与引擎状态端点，§7.3 纪律；
//! 指标族对齐 center::metrics Prometheus exposition）。
//! headless 验收：`openm2-engine-monitor --snap engine.png --scene normal` / `--tree tree.json`。
//! 文本一律 ASCII（Rune 内嵌字体无 CJK 字形）。

use rune::tok::{self, type_};
use rune::{col, el, row, text, Cx, El};

/// 单引擎运行指标。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineStats {
    pub name: &'static str,
    pub online: u32,
    pub maps_loaded: u32,
    pub msgs_per_sec: u32,
    pub save_queue: u32,
    pub mem_mb: u32,
    pub healthy: bool,
    /// 脚本错误累计（P4-T10；明细见 script_errors 面板）。
    pub script_errors: u32,
    /// Rhai 宿主已加载脚本数（P4-T10）。
    pub rhai_scripts: u32,
    /// WASM 插件已加载数（P4-T10）。
    pub wasm_plugins: u32,
}

pub struct State {
    pub engines: Vec<EngineStats>,
}

impl Default for State {
    fn default() -> Self {
        State {
            engines: vec![
                EngineStats {
                    name: "m2-z0",
                    online: 128,
                    maps_loaded: 12,
                    msgs_per_sec: 4200,
                    save_queue: 3,
                    mem_mb: 220,
                    healthy: true,
                    script_errors: 0,
                    rhai_scripts: 3,
                    wasm_plugins: 1,
                },
                EngineStats {
                    name: "m2-z1",
                    online: 45,
                    maps_loaded: 8,
                    msgs_per_sec: 1500,
                    save_queue: 0,
                    mem_mb: 140,
                    healthy: true,
                    script_errors: 0,
                    rhai_scripts: 1,
                    wasm_plugins: 0,
                },
            ],
        }
    }
}

impl State {
    pub fn total_online(&self) -> u32 {
        self.engines.iter().map(|e| e.online).sum()
    }

    pub fn total_script_errors(&self) -> u32 {
        self.engines.iter().map(|e| e.script_errors).sum()
    }
}

fn engine_card(e: &EngineStats, t: &tok::Theme) -> El {
    // accent 调色板索引：4=green、2=pink/red。
    let dot = el()
        .key(format!("dot-{}", e.name))
        .size(10.0, 10.0)
        .radius(5.0)
        .fill(if e.healthy {
            tok::accent(4, true)
        } else {
            tok::accent(2, true)
        });
    let title = text(format!(
        "{} {}",
        e.name,
        if e.healthy { "UP" } else { "DOWN" }
    ))
    .font(type_::BODY)
    .color(t.text);
    let stats = text(format!(
        "online={} maps={} mps={} save_q={} mem={}MB",
        e.online, e.maps_loaded, e.msgs_per_sec, e.save_queue, e.mem_mb
    ))
    .key(format!("stats-{}", e.name))
    .font(type_::BODY)
    .color(t.text);
    // P4-T10：脚本错误与插件宿主行（错误>0 时红色提示）。
    let script = text(format!(
        "script_err={} rhai={} wasm={}",
        e.script_errors, e.rhai_scripts, e.wasm_plugins
    ))
    .key(format!("script-{}", e.name))
    .font(type_::BODY)
    .color(if e.script_errors > 0 {
        tok::accent(2, true)
    } else {
        t.text
    });
    col()
        .key(format!("card-{}", e.name))
        .gap(4.0)
        .child(row().gap(8.0).child(dot).child(title))
        .child(stats)
        .child(script)
}

pub fn view(s: &State, _: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    let title = text("OpenM2 Engine Monitor")
        .font(type_::TITLE)
        .color(t.text);
    let total = text(format!("Total online: {}", s.total_online()))
        .key("total-online")
        .font(type_::BODY)
        .color(t.text);
    let script_total = text(format!("Total script errors: {}", s.total_script_errors()))
        .key("total-script-errors")
        .font(type_::BODY)
        .color(t.text);
    let mut list = col().key("engine-list").gap(12.0);
    for e in &s.engines {
        list = list.child(engine_card(e, &t));
    }
    col()
        .w_full()
        .h_full()
        .center()
        .gap(16.0)
        .fill(t.bg)
        .child(title)
        .child(total)
        .child(script_total)
        .child(list)
}

/// degraded 场景：z1 引擎失联 + 存盘积压（headless `--scene degraded` 与测试共用）。
pub fn mark_degraded(s: &mut State) {
    if let Some(e) = s.engines.iter_mut().find(|e| e.name == "m2-z1") {
        e.healthy = false;
        e.online = 0;
        e.save_queue = 97;
        e.script_errors = 7;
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
        let mut rt = Runtime::new(s, view, (480.0, 400.0), env);
        rt.frame(0.0);
        rt
    }

    #[test]
    fn cards_and_totals_exist() {
        let rt = runtime_with(State::default());
        for name in ["m2-z0", "m2-z1"] {
            assert!(rt.find(&format!("card-{name}")).is_some());
            assert!(rt.find(&format!("dot-{name}")).is_some());
            assert!(rt.find(&format!("stats-{name}")).is_some());
        }
        assert!(rt.find("engine-list").is_some());
        assert!(rt.find("total-online").is_some());
        let json = rt.accessibility_json().to_string();
        assert!(json.contains("Total online: 173"));
        assert!(json.contains("Engine Monitor"));
    }

    #[test]
    fn degraded_scene_shows_down_and_backlog() {
        let mut s = State::default();
        mark_degraded(&mut s);
        assert_eq!(s.total_online(), 128);
        let rt = runtime_with(s);
        let json = rt.accessibility_json().to_string();
        assert!(json.contains("m2-z1 DOWN"));
        assert!(json.contains("save_q=97"));
        assert!(json.contains("script_err=7"));
        assert!(json.contains("Total script errors: 7"));
    }

    #[test]
    fn script_and_plugin_line_present() {
        let rt = runtime_with(State::default());
        assert!(rt.find("script-m2-z0").is_some());
        assert!(rt.find("script-m2-z1").is_some());
        assert!(rt.find("total-script-errors").is_some());
        let json = rt.accessibility_json().to_string();
        assert!(json.contains("script_err=0 rhai=3 wasm=1"));
        assert!(json.contains("script_err=0 rhai=1 wasm=0"));
        assert!(json.contains("Total script errors: 0"));
    }
}
