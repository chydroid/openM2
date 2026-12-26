//! C-T01：文本级登录/选角界面（Rune；ASCII 文本，内嵌字体无 CJK 字形）。
//!
//! 纯状态机：网络由 session.rs 驱动（bin/测试外部接线），UI 只暴露意图标志
//! （login_requested/select_requested）与展示状态。sel/run 线 ident 延后
//! （m2.md §4），选角列表 C-T02 起从 2014 载荷解析，当前由外部注入。

use rune::tok::{self, motion, type_};
use rune::{col, el, row, text, Cx, El};

use crate::world::{tile_colors, WorldState, GRID_RADIUS};
use openm2_core::MapPoint;

/// 当前画面。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Login,
    CharSelect,
    World,
}

/// 客户端 UI 状态（文本级）。
#[derive(Clone, Debug)]
pub struct AppState {
    pub screen: Screen,
    pub account: String,
    pub password: String,
    /// 状态栏文本（错误码/提示；ASCII）。
    pub message: String,
    /// 选角列表（名字；C-T02 起从 2014 载荷解析）。
    pub chars: Vec<String>,
    pub selected: Option<usize>,
    /// Login 按钮意图（外部驱动消费后清零）。
    pub login_requested: bool,
    /// 选角按钮意图（外部驱动消费后清零）。
    pub select_requested: bool,
    /// 世界画面状态（C-T05；选角确认后进入）。
    pub world: WorldState,
    /// 移动意图（C-T06；外部驱动消费后发 run 线并清零）。
    pub walk_requested: Option<openm2_core::Direction>,
    /// 聊天输入打开（C-T06；Enter 开/发，Esc 取消）。
    pub chat_open: bool,
    /// 聊天输入缓冲。
    pub chat_buf: String,
    /// 聊天发送意图（外部驱动消费后清零）。
    pub chat_send_requested: Option<String>,
    /// 当前聊天频道（C-T10；聊天打开时 Tab 循环切换）。
    pub chat_channel: crate::chat::ChatChannel,
    /// 聊天日志（C-T10；服务端推送逐字入日志）。
    pub chat_log: crate::chat::ChatLog,
    /// 社交面板（C-T12；G 键开关，数字键 1-5 切页）。
    pub social: crate::social_ui::SocialPanel,
    /// 客户端设置（C-T13；键位/DPI/分辨率/音量，JSON 持久化）。
    pub settings: crate::settings::Settings,
    /// 战斗特效状态（C-T08；数值以服务端裁决为准）。
    pub fx: crate::combat_fx::FxState,
    /// 物品/装备面板（C-T08；I 键开关）。
    pub items: crate::item_ui::ItemUiState,
    /// NPC 对话面板（C-T09；服务端 SAY 推送打开，数字键选项/Esc 关闭）。
    pub npc: crate::npc_ui::NpcUiState,
    /// 攻击意图（C-T08；空格置位，外部驱动消费后发 run 线并清零）。
    pub attack_requested: bool,
    /// 帧时钟（毫秒；外部驱动每帧推进，特效生命周期用）。
    pub now_ms: u64,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            screen: Screen::Login,
            account: String::new(),
            password: String::new(),
            message: "Open mode: connect to OpenM2 gate".into(),
            chars: Vec::new(),
            selected: None,
            login_requested: false,
            select_requested: false,
            world: WorldState::default(),
            walk_requested: None,
            chat_open: false,
            chat_buf: String::new(),
            chat_send_requested: None,
            chat_channel: crate::chat::ChatChannel::default(),
            chat_log: crate::chat::ChatLog::default(),
            social: crate::social_ui::SocialPanel::default(),
            settings: crate::settings::Settings::default(),
            fx: crate::combat_fx::FxState::default(),
            items: crate::item_ui::ItemUiState::default(),
            npc: crate::npc_ui::NpcUiState::default(),
            attack_requested: false,
            now_ms: 0,
        }
    }
}

impl AppState {
    /// 登录成功：进入选角画面（外部驱动调用）。
    pub fn on_login_ok(&mut self, chars: Vec<String>) {
        self.screen = Screen::CharSelect;
        self.chars = chars;
        self.selected = None;
        self.message = "login ok: select a character".into();
        self.login_requested = false;
    }

    /// 登录失败：停留登录画面并显示错误（外部驱动调用）。
    pub fn on_login_err(&mut self, msg: &str) {
        self.message = msg.to_string();
        self.login_requested = false;
    }

    /// 选角确认：进入世界画面（C-T05；run 线 ident 延后，外部驱动调用）。
    pub fn on_enter_world(&mut self) {
        self.screen = Screen::World;
        self.select_requested = false;
        self.message = "in world: AOI view".into();
    }
}

fn button(key: &str, label: &str, t: &tok::Theme) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .size(140.0, 28.0)
        .radius(6.0)
        .fill(tok::accent(0, true))
        .motion(motion::SNAPPY)
        .child(text(label).font(type_::BODY).color(t.text))
}

pub fn view(s: &AppState, _: &mut Cx<AppState>) -> El {
    let t = tok::theme(true);
    let title = text("OpenM2 Client (Open mode)")
        .font(type_::TITLE)
        .color(t.text);
    let status = text(&s.message).font(type_::BODY).color(t.text);
    let body = match s.screen {
        Screen::Login => {
            let acct = text(format!(
                "Account: {}",
                if s.account.is_empty() {
                    "<empty>"
                } else {
                    &s.account
                }
            ))
            .font(type_::BODY)
            .color(t.text);
            let pwd = text(format!(
                "Password: {}",
                if s.password.is_empty() {
                    "<empty>"
                } else {
                    "********"
                }
            ))
            .font(type_::BODY)
            .color(t.text);
            let login = button("login-btn", "Login", &t)
                .on_press(|s: &mut AppState| s.login_requested = true);
            col()
                .key("login-screen")
                .gap(10.0)
                .child(acct)
                .child(pwd)
                .child(login)
        }
        Screen::CharSelect => {
            let mut list = col().key("char-list").gap(8.0);
            for (i, name) in s.chars.iter().enumerate() {
                let mark = if s.selected == Some(i) { "*" } else { " " };
                let b = button(&format!("char-{i}"), &format!("{mark} {name}"), &t).on_press(
                    move |s: &mut AppState| {
                        s.selected = Some(i);
                        s.select_requested = true;
                    },
                );
                list = list.child(b);
            }
            let create = button("create-btn", "New Character", &t);
            col()
                .key("char-select-screen")
                .gap(10.0)
                .child(list)
                .child(create)
        }
        Screen::World => {
            let w = &s.world;
            let pack = openm2_assets::SamplePack::sample_v1().ok();
            let (c0, c1) = tile_colors(pack.as_ref());
            let to_color = |b: [u8; 4]| {
                rune::hex(&format!(
                    "#{:02x}{:02x}{:02x}{:02x}",
                    b[0], b[1], b[2], b[3]
                ))
                .unwrap()
            };
            let mut grid = col().key("world-grid").gap(0.0);
            for dy in -GRID_RADIUS..=GRID_RADIUS {
                let mut r = row().gap(0.0);
                for dx in -GRID_RADIUS..=GRID_RADIUS {
                    let p = MapPoint::new(w.hero.x + dx, w.hero.y + dy);
                    let actor = w.actor_at(p);
                    let (key, color) = if p == w.hero {
                        ("hero-cell".to_string(), to_color([230, 190, 150, 255]))
                    } else if let Some(a) = actor {
                        let c = if w.walk_frame(a.walking) == 0 {
                            [60, 90, 200, 255]
                        } else {
                            [120, 150, 240, 255]
                        };
                        (format!("actor-{}", a.id), to_color(c))
                    } else {
                        let base = if (p.x + p.y).rem_euclid(2) == 0 {
                            c0
                        } else {
                            c1
                        };
                        (format!("tile-{dx}-{dy}"), to_color(base))
                    };
                    r = r.child(el().key(&key).size(12.0, 12.0).fill(color));
                }
                grid = grid.child(r);
            }
            let info = text(format!(
                "pos=({},{}) visible={} frame={}",
                w.hero.x,
                w.hero.y,
                w.visible().len(),
                w.walk_frame(true)
            ))
            .font(type_::BODY)
            .color(t.text);
            let chat = text(if s.chat_open {
                format!("[{}] chat> {}_", s.chat_channel.tag(), s.chat_buf)
            } else {
                "chat: press Enter".to_string()
            })
            .font(type_::BODY)
            .color(t.text);
            let fx_line = text(format!(
                "hp={}/{} mp={}/{} fx=[{}]",
                s.fx.hp,
                s.fx.hp_max,
                s.fx.mp,
                s.fx.mp_max,
                s.fx.floats
                    .iter()
                    .map(|f| f.label())
                    .collect::<Vec<_>>()
                    .join(" ")
            ))
            .font(type_::BODY)
            .color(t.text);
            let mut screen = col()
                .key("world-screen")
                .gap(8.0)
                .child(grid)
                .child(info)
                .child(el().key("chat-line").child(chat))
                .child(el().key("fx-line").child(fx_line));
            if s.items.open {
                let mut panel = col().key("item-panel").gap(2.0);
                for (i, line) in s.items.panel_lines().iter().enumerate() {
                    panel = panel.child(
                        el().key(format!("item-line-{i}"))
                            .child(text(line).font(type_::BODY).color(t.text)),
                    );
                }
                screen = screen.child(panel);
            }
            if s.npc.open {
                let mut dlg = col().key("npc-dialog").gap(2.0);
                for (i, line) in s.npc.panel_lines().iter().enumerate() {
                    dlg = dlg.child(
                        el().key(format!("npc-line-{i}"))
                            .child(text(line).font(type_::BODY).color(t.text)),
                    );
                }
                screen = screen.child(dlg);
            }
            if s.social.open {
                let mut sp = col().key("social-panel").gap(2.0);
                for (i, line) in s.social.panel_lines().iter().enumerate() {
                    sp = sp.child(
                        el().key(format!("social-line-{i}"))
                            .child(text(line).font(type_::BODY).color(t.text)),
                    );
                }
                screen = screen.child(sp);
            }
            let mut log_col = col().key("chat-log").gap(1.0);
            for (i, line) in s.chat_log.recent_lines(5).iter().enumerate() {
                log_col = log_col.child(
                    el().key(format!("chat-log-{i}"))
                        .child(text(line).font(type_::BODY).color(t.text)),
                );
            }
            screen = screen.child(log_col);
            screen
        }
    };
    col()
        .key("client-root")
        .w_full()
        .h_full()
        .center()
        .gap(16.0)
        .fill(t.bg)
        .child(title)
        .child(status)
        .child(body)
}

/// headless 场景：登录画面预填账号（演示/测试共用）。
pub fn scene_login_filled(s: &mut AppState) {
    s.account = "demo01".into();
    s.password = "pw123abc".into();
}

/// headless 场景：选角画面（两个演示角色）。
pub fn scene_char_select(s: &mut AppState) {
    s.on_login_ok(vec!["HeroA".into(), "HeroB".into()]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    fn runtime(s: AppState) -> Runtime<AppState> {
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(s, view, (420.0, 360.0), env);
        rt.frame(0.0);
        rt
    }

    /// C-T01：登录画面元素齐全；Login 按下置意图标志。
    #[test]
    fn login_screen_elements_and_press() {
        let mut rt = runtime(AppState::default());
        assert!(rt.find("client-root").is_some());
        assert!(rt.find("login-screen").is_some());
        assert!(rt.find("login-btn").is_some());
        assert!(!rt.state.login_requested);
        let (x, y) = rt.find("login-btn").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.state.login_requested);
    }

    /// C-T01：选角画面列表/按下选中；on_login_ok/on_login_err 状态机。
    #[test]
    fn char_select_screen_and_state_machine() {
        let mut s = AppState::default();
        s.on_login_ok(vec!["HeroA".into(), "HeroB".into()]);
        assert_eq!(s.screen, Screen::CharSelect);
        let mut rt = runtime(s);
        assert!(rt.find("char-select-screen").is_some());
        assert!(rt.find("char-list").is_some());
        assert!(rt.find("char-0").is_some());
        assert!(rt.find("char-1").is_some());
        assert!(rt.find("create-btn").is_some());
        let (x, y) = rt.find("char-1").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.selected, Some(1));
        assert!(rt.state.select_requested);
        // 登录失败回退
        let mut s2 = AppState::default();
        s2.on_login_err("503 wrong password");
        assert_eq!(s2.screen, Screen::Login);
        assert!(s2.message.contains("503"));
    }

    /// a11y 树暴露按钮与标题（headless 断言基础，C-T02 进 CI）。
    #[test]
    fn accessibility_tree_exposes_controls() {
        let rt = runtime(AppState::default());
        let json = rt.accessibility_json().to_string();
        assert!(json.contains("Login"));
        assert!(json.contains("button"));
        assert!(json.contains("OpenM2 Client"));
    }
}
