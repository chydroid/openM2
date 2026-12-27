//! 网关监控页（P2-T11，F1/F3；详细规划 §7.2）。
//!
//! 各网关连接数/每 IP 上限/封包速率/踢出计数。数据为演示用静态状态
//! （真实数据经 admin-api 网关状态端点，§7.3 纪律）。
//! headless 验收：`openm2-gate-monitor --snap gates.png --scene normal` / `--tree tree.json`。
//! 文本一律 ASCII（Rune 内嵌字体无 CJK 字形）。

use rune::tok::{self, type_};
use rune::{Cx, El, col, el, row, text};

/// 单网关运行指标（对齐 LoginGate/SelGate/RunGate Config.ini [Integer]/[Switch] 语义）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GateStats {
    pub name: &'static str,
    pub port: u16,
    pub connections: u32,
    pub max_per_ip: u32,
    pub packets_per_sec: u32,
    pub kicked_total: u32,
    pub cc_defence_on: bool,
}

pub struct State {
    pub gates: Vec<GateStats>,
}

impl Default for State {
    fn default() -> Self {
        // 端口对齐详细规划附录 12.1；上限对齐 Config.ini MaxConnectOfIP=20。
        State {
            gates: vec![
                GateStats {
                    name: "gate-login",
                    port: 7000,
                    connections: 12,
                    max_per_ip: 20,
                    packets_per_sec: 340,
                    kicked_total: 0,
                    cc_defence_on: false,
                },
                GateStats {
                    name: "gate-sel",
                    port: 7100,
                    connections: 5,
                    max_per_ip: 20,
                    packets_per_sec: 90,
                    kicked_total: 1,
                    cc_defence_on: true,
                },
                GateStats {
                    name: "gate-run",
                    port: 7200,
                    connections: 48,
                    max_per_ip: 20,
                    packets_per_sec: 2100,
                    kicked_total: 3,
                    cc_defence_on: true,
                },
            ],
        }
    }
}

impl State {
    pub fn total_connections(&self) -> u32 {
        self.gates.iter().map(|g| g.connections).sum()
    }
}

fn gate_card(g: &GateStats, t: &tok::Theme) -> El {
    // accent 调色板索引：4=green、2=pink/red、0=blue。
    let hot = g.connections >= g.max_per_ip * 2; // 演示阈值：连接数超每 IP 上限 2 倍标红
    let dot = el()
        .key(format!("dot-{}", g.name))
        .size(10.0, 10.0)
        .radius(5.0)
        .fill(if hot {
            tok::accent(2, true)
        } else {
            tok::accent(4, true)
        });
    let title = text(format!("{} :{}", g.name, g.port))
        .font(type_::BODY)
        .color(t.text);
    let stats = text(format!(
        "conn={} max/ip={} pps={} kicked={} cc={}",
        g.connections,
        g.max_per_ip,
        g.packets_per_sec,
        g.kicked_total,
        if g.cc_defence_on { "ON" } else { "OFF" }
    ))
    .key(format!("stats-{}", g.name))
    .font(type_::BODY)
    .color(t.text);
    col()
        .key(format!("card-{}", g.name))
        .gap(4.0)
        .child(row().gap(8.0).child(dot).child(title))
        .child(stats)
}

pub fn view(s: &State, _: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    let title = text("OpenM2 Gate Monitor").font(type_::TITLE).color(t.text);
    let total = text(format!("Total connections: {}", s.total_connections()))
        .key("total")
        .font(type_::BODY)
        .color(t.text);
    let mut list = col().key("gate-list").gap(12.0);
    for g in &s.gates {
        list = list.child(gate_card(g, &t));
    }
    col()
        .w_full()
        .h_full()
        .center()
        .gap(16.0)
        .fill(t.bg)
        .child(title)
        .child(total)
        .child(list)
}

/// flood 场景：gate-run 连接数暴涨（headless `--scene flood` 与测试共用）。
pub fn mark_run_flood(s: &mut State) {
    if let Some(g) = s.gates.iter_mut().find(|g| g.name == "gate-run") {
        g.connections = 500;
        g.packets_per_sec = 30_000;
        g.kicked_total = 42;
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
    fn cards_dots_stats_exist() {
        let rt = runtime_with(State::default());
        for name in ["gate-login", "gate-sel", "gate-run"] {
            assert!(rt.find(&format!("card-{name}")).is_some());
            assert!(rt.find(&format!("dot-{name}")).is_some());
            assert!(rt.find(&format!("stats-{name}")).is_some());
        }
        assert!(rt.find("gate-list").is_some());
        assert!(rt.find("total").is_some());
    }

    #[test]
    fn total_connections_sum() {
        let s = State::default();
        assert_eq!(s.total_connections(), 12 + 5 + 48);
        let rt = runtime_with(s);
        let json = rt.accessibility_json().to_string();
        assert!(json.contains("Total connections: 65"));
    }

    #[test]
    fn flood_scene_updates_stats() {
        let mut s = State::default();
        mark_run_flood(&mut s);
        let g = s.gates.iter().find(|g| g.name == "gate-run").unwrap();
        assert_eq!(g.connections, 500);
        assert_eq!(g.kicked_total, 42);
        let rt = runtime_with(s);
        assert!(rt.find("card-gate-run").is_some());
        let json = rt.accessibility_json().to_string();
        assert!(json.contains("conn=500"));
    }

    #[test]
    fn accessibility_tree_exposes_gate_names() {
        let rt = runtime_with(State::default());
        let json = rt.accessibility_json().to_string();
        assert!(json.contains("gate-login"));
        assert!(json.contains("Gate Monitor"));
    }
}
