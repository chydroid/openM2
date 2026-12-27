//! 总控面板雏形（P2-T11，F1；详细规划 §7.2）。
//!
//! 服务启停控制 + 健康汇总。数据为演示用静态状态（经 admin-api 取真实数据
//! 待 center 状态端点，§7.3 纪律：UI 只经 admin-api 取数）。
//! headless 验收：`openm2-control-panel --snap control.png --scene all-up` / `--tree tree.json`。
//! 文本一律 ASCII（Rune 内嵌字体无 CJK 字形）。

use rune::tok::{self, motion, type_};
use rune::{Cx, El, col, el, row, text};

use crate::status_panel::{Health, Service};

/// 受管服务（启停语义：Running/Stopped 由 center supervisor 驱动）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagedService {
    pub name: &'static str,
    pub port: u16,
    pub health: Health,
    pub running: bool,
    pub restarts: u32,
}

pub struct State {
    pub services: Vec<ManagedService>,
    /// 最近一次操作（a11y/测试断言用）。
    pub last_action: String,
}

impl Default for State {
    fn default() -> Self {
        let mk = |name: &'static str, port: u16| ManagedService {
            name,
            port,
            health: Health::Up,
            running: true,
            restarts: 0,
        };
        State {
            services: vec![
                mk("gate-login", 7000),
                mk("login", 5500),
                mk("db", 16300),
                mk("center", 0),
            ],
            last_action: String::new(),
        }
    }
}

impl State {
    pub fn up_count(&self) -> usize {
        self.services
            .iter()
            .filter(|s| s.running && s.health == Health::Up)
            .count()
    }

    /// 启停切换（演示语义：Stopped 置 Down；真实启停经 admin-api → center）。
    pub fn toggle(&mut self, name: &str) {
        if let Some(s) = self.services.iter_mut().find(|s| s.name == name) {
            s.running = !s.running;
            s.health = if s.running { Health::Up } else { Health::Down };
            self.last_action = format!("{} {}", if s.running { "start" } else { "stop" }, s.name);
        }
    }
}

fn service_row(svc: &ManagedService, t: &tok::Theme) -> El {
    let up = svc.running && svc.health == Health::Up;
    let dot = el()
        .key(format!("dot-{}", svc.name))
        .size(10.0, 10.0)
        .radius(5.0)
        .fill(if up {
            tok::accent(4, true)
        } else {
            tok::accent(2, true)
        });
    let label = text(format!(
        "{} :{} {} restarts={}",
        svc.name,
        svc.port,
        if up { "UP" } else { "DOWN" },
        svc.restarts
    ))
    .font(type_::BODY)
    .color(t.text);
    let name = svc.name;
    let btn = el()
        .key(format!("toggle-{}", svc.name))
        .role("button")
        .label(if svc.running { "Stop" } else { "Start" })
        .focusable(true)
        .size(64.0, 24.0)
        .radius(6.0)
        .fill(tok::accent(if svc.running { 2 } else { 4 }, true))
        .motion(motion::SNAPPY)
        .on_press(move |s: &mut State| s.toggle(name))
        .child(
            text(if svc.running { "Stop" } else { "Start" })
                .font(type_::BODY)
                .color(t.text),
        );
    row()
        .key(format!("row-{}", svc.name))
        .gap(8.0)
        .child(dot)
        .child(label)
        .child(btn)
}

pub fn view(s: &State, _: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    let title = text("OpenM2 Control Center")
        .font(type_::TITLE)
        .color(t.text);
    let summary = text(format!(
        "Services: {}/{} up",
        s.up_count(),
        s.services.len()
    ))
    .key("summary")
    .font(type_::BODY)
    .color(t.text);
    let mut list = col().key("service-list").gap(8.0);
    for svc in &s.services {
        list = list.child(service_row(svc, &t));
    }
    let action = text(if s.last_action.is_empty() {
        "Last action: -".to_string()
    } else {
        format!("Last action: {}", s.last_action)
    })
    .key("last-action")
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
        .child(list)
        .child(action)
}

/// degraded 场景：db 置 Down（headless `--scene degraded` 与测试共用）。
pub fn mark_db_down(s: &mut State) {
    if let Some(db) = s.services.iter_mut().find(|x| x.name == "db") {
        db.health = Health::Down;
    }
}

/// 复用 status_panel 的 Service 视图转换（供网关监控页共享健康语义）。
pub fn to_service(m: &ManagedService) -> Service {
    Service {
        name: m.name,
        port: m.port,
        health: m.health,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    fn runtime() -> Runtime<State> {
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(State::default(), view, (480.0, 360.0), env);
        rt.frame(0.0);
        rt
    }

    #[test]
    fn rows_dots_and_toggle_buttons_exist() {
        let rt = runtime();
        for name in ["gate-login", "login", "db", "center"] {
            assert!(rt.find(&format!("dot-{name}")).is_some());
            assert!(rt.find(&format!("row-{name}")).is_some());
            assert!(rt.find(&format!("toggle-{name}")).is_some());
        }
        assert!(rt.find("summary").is_some());
        assert!(rt.find("last-action").is_some());
    }

    #[test]
    fn stop_press_marks_down_and_updates_summary() {
        let mut rt = runtime();
        assert_eq!(rt.state.up_count(), 4);
        let (x, y) = rt.find("toggle-db").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.up_count(), 3);
        assert_eq!(rt.state.last_action, "stop db");
        let db = rt.state.services.iter().find(|s| s.name == "db").unwrap();
        assert!(!db.running);
        assert_eq!(db.health, Health::Down);
        // 再按一次恢复
        let (x, y) = rt.find("toggle-db").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.up_count(), 4);
        assert_eq!(rt.state.last_action, "start db");
    }

    #[test]
    fn accessibility_tree_exposes_buttons() {
        let rt = runtime();
        let json = rt.accessibility_json().to_string();
        assert!(json.contains("Stop"));
        assert!(json.contains("button"));
        assert!(json.contains("Control Center"));
    }

    #[test]
    fn degraded_scene_db_down() {
        let mut s = State::default();
        mark_db_down(&mut s);
        assert_eq!(s.up_count(), 3);
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(s, view, (480.0, 360.0), env);
        rt.frame(0.0);
        assert!(rt.find("dot-db").is_some());
    }
}
