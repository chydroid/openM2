//! OpenM2 服务状态面板最小 Demo（P0-T04，Gate-0 后续）。
//!
//! 数据为演示用静态状态（P2 起经 admin-api 取真实数据，§7.3 纪律）。
//! headless 验收：`openm2-status-panel --snap panel.png --scene all-up` / `--tree tree.json`；
//! 进程内测试用 Runtime 驱动输入并断言元素树（进 cargo test / CI）。
//!
//! 文本一律 ASCII：Rune 内嵌字体（Inter）无 CJK 字形，避免 headless 渲染缺字。

use rune::tok::{self, motion, type_};
use rune::{Cx, El, col, el, row, text};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    Up,
    Down,
}

pub struct Service {
    pub name: &'static str,
    pub port: u16,
    pub health: Health,
}

pub struct State {
    pub services: Vec<Service>,
    pub refresh_count: u32,
}

impl Default for State {
    fn default() -> Self {
        // 端口对齐详细规划附录 12.1（服务监听视角）。
        State {
            services: vec![
                Service {
                    name: "gate-login",
                    port: 7000,
                    health: Health::Up,
                },
                Service {
                    name: "login",
                    port: 5500,
                    health: Health::Up,
                },
                Service {
                    name: "db",
                    port: 16300,
                    health: Health::Up,
                },
                Service {
                    name: "m2",
                    port: 5000,
                    health: Health::Up,
                },
                Service {
                    name: "log",
                    port: 10000,
                    health: Health::Up,
                },
            ],
            refresh_count: 0,
        }
    }
}

fn service_row(svc: &Service, t: &tok::Theme) -> El {
    let up = svc.health == Health::Up;
    // accent 是调色板索引（tok.rs ACCENT_NAMES）：4=green、2=pink/red、0=blue。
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
        "{} :{} {}",
        svc.name,
        svc.port,
        if up { "UP" } else { "DOWN" }
    ))
    .font(type_::BODY)
    .color(t.text);
    row()
        .key(format!("row-{}", svc.name))
        .gap(8.0)
        .child(dot)
        .child(label)
}

pub fn view(s: &State, _: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    let title = text("OpenM2 Service Status")
        .font(type_::TITLE)
        .color(t.text);
    let mut list = col().key("service-list").gap(8.0);
    for svc in &s.services {
        list = list.child(service_row(svc, &t));
    }
    let refresh = el()
        .key("refresh")
        .role("button")
        .label("Refresh")
        .focusable(true)
        .size(96.0, 26.0)
        .radius(6.0)
        .fill(tok::accent(0, true))
        .motion(motion::SNAPPY)
        .on_press(|s: &mut State| s.refresh_count += 1)
        .child(
            text(format!("Refresh ({})", s.refresh_count))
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
        .child(list)
        .child(refresh)
}

/// degraded 场景：db 置 Down（headless `--scene degraded` 与测试共用）。
pub fn mark_db_down(s: &mut State) {
    if let Some(db) = s.services.iter_mut().find(|x| x.name == "db") {
        db.health = Health::Down;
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
        let mut rt = Runtime::new(State::default(), view, (360.0, 280.0), env);
        rt.frame(0.0);
        rt
    }

    #[test]
    fn all_service_rows_and_dots_exist() {
        let rt = runtime();
        for name in ["gate-login", "login", "db", "m2", "log"] {
            assert!(
                rt.find(&format!("dot-{name}")).is_some(),
                "missing dot-{name}"
            );
            assert!(
                rt.find(&format!("row-{name}")).is_some(),
                "missing row-{name}"
            );
        }
        assert!(rt.find("service-list").is_some());
        assert!(rt.find("refresh").is_some());
    }

    #[test]
    fn refresh_press_increments_counter() {
        let mut rt = runtime();
        assert_eq!(rt.state.refresh_count, 0);
        let (x, y) = rt.find("refresh").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.refresh_count, 1);
    }

    #[test]
    fn accessibility_tree_exposes_button_and_title() {
        let rt = runtime();
        let json = rt.accessibility_json().to_string();
        assert!(
            json.contains("Refresh"),
            "a11y tree must expose Refresh button"
        );
        assert!(json.contains("button"), "a11y tree must expose button role");
    }

    #[test]
    fn degraded_scene_marks_db_down() {
        let mut s = State::default();
        mark_db_down(&mut s);
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(s, view, (360.0, 280.0), env);
        rt.frame(0.0);
        assert!(rt.find("dot-db").is_some());
        assert_eq!(
            rt.state
                .services
                .iter()
                .find(|x| x.name == "db")
                .unwrap()
                .health,
            Health::Down
        );
    }
}
