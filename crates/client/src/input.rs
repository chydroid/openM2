//! C-T06：输入/键位/相机（F13.10，文本级）。
//!
//! 键位：方向键/WASD → 8 向移动意图（walk_requested，外部驱动消费后发 run 线）；
//! 相机跟随本机角色（网格以 hero 为中心，C-T05），移动钳制在地图边界内。
//! Enter 开/发聊天，Esc 取消，Backspace 退格；聊天打开时屏蔽移动键。
//! C-T08：空格 → 攻击意图 + 攻击动画；I 键开关物品面板；Esc 关面板。
//! C-T09：NPC 对话打开时数字键 1-9 选项、Esc 关闭（屏蔽移动/攻击键）。
//! C-T10：聊天打开时 Tab 循环切换频道（say→whisper→shout）。
//! C-T12：G 键开关社交面板；打开时数字键 1-5 切页、Esc 关闭（屏蔽移动/攻击键）。
//! C-T13：键位以 AppState.settings 为准（可重映射；方向键恒有效）。

use openm2_core::{Direction, MapPoint};
use rune::{Key, KeyEvent};

use crate::ui::{AppState, Screen};

/// 键位 → 方向（出厂默认映射；运行时以 Settings::direction 为准，C-T13）。
pub fn key_to_direction(key: &Key) -> Option<Direction> {
    match key {
        Key::Up => Some(Direction::Up),
        Key::Right => Some(Direction::Right),
        Key::Down => Some(Direction::Down),
        Key::Left => Some(Direction::Left),
        Key::Text(t) => match t.to_ascii_lowercase().as_str() {
            "w" => Some(Direction::Up),
            "d" => Some(Direction::Right),
            "s" => Some(Direction::Down),
            "a" => Some(Direction::Left),
            _ => None,
        },
        _ => None,
    }
}

/// 相机跟随：移动后 hero 钳制在地图边界内（网格中心即相机）。
pub fn clamp_to_map(p: MapPoint, w: i32, h: i32) -> MapPoint {
    MapPoint::new(p.x.clamp(0, w - 1), p.y.clamp(0, h - 1))
}

/// 键盘事件处理（AppSpec.on_key 接线）。返回 true 表示已消费。
pub fn handle_key(s: &mut AppState, ev: &KeyEvent) -> bool {
    if s.screen != Screen::World {
        return false;
    }
    if s.chat_open {
        match &ev.key {
            Key::Tab => {
                s.chat_channel = s.chat_channel.cycle();
                true
            }
            Key::Enter => {
                if !s.chat_buf.is_empty() {
                    s.chat_send_requested = Some(std::mem::take(&mut s.chat_buf));
                }
                s.chat_open = false;
                true
            }
            Key::Escape => {
                s.chat_buf.clear();
                s.chat_open = false;
                true
            }
            Key::Backspace => {
                s.chat_buf.pop();
                true
            }
            Key::Text(t) => {
                s.chat_buf.push_str(t);
                true
            }
            _ => false,
        }
    } else if s.npc.open {
        match &ev.key {
            Key::Escape => {
                s.npc.close();
                true
            }
            Key::Text(t) if t.len() == 1 && t.as_bytes()[0].is_ascii_digit() => {
                let n = (t.as_bytes()[0] - b'0') as usize;
                s.npc.select(n)
            }
            _ => false,
        }
    } else if s.social.open {
        match &ev.key {
            Key::Escape => {
                s.social.open = false;
                true
            }
            Key::Text(t) if t.len() == 1 && t.as_bytes()[0].is_ascii_digit() => {
                let n = (t.as_bytes()[0] - b'0') as usize;
                s.social.select(n)
            }
            _ => false,
        }
    } else {
        match &ev.key {
            Key::Enter => {
                s.chat_open = true;
                true
            }
            Key::Escape if s.items.open => {
                s.items.open = false;
                true
            }
            k if s.settings.is_key(k, &s.settings.key_social) => {
                s.social.open = !s.social.open;
                true
            }
            k if s.settings.is_key(k, &s.settings.key_attack) => {
                s.attack_requested = true;
                s.fx.start_attack(s.now_ms);
                true
            }
            k if s.settings.is_key(k, &s.settings.key_items) => {
                s.items.open = !s.items.open;
                true
            }
            k => {
                if let Some(dir) = s.settings.direction(k) {
                    let next = clamp_to_map(s.world.hero.step(dir), s.world.map_w, s.world.map_h);
                    if next != s.world.hero {
                        s.world.hero = next;
                        s.walk_requested = Some(dir);
                    }
                    true
                } else {
                    false
                }
            }
        }
    }
}

/// AppSpec.on_key 适配（Tx 未用：意图标志由外部驱动消费）。
pub fn on_key(s: &mut AppState, ev: &KeyEvent, _: &mut rune::Tx) -> bool {
    handle_key(s, ev)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Mods;

    fn ev(key: Key) -> KeyEvent {
        KeyEvent {
            key,
            mods: Mods::default(),
        }
    }

    fn world_state() -> AppState {
        let mut s = AppState::default();
        s.on_enter_world();
        s
    }

    /// F13.10 验收：方向键/WASD 双套键位映射 4 正方向。
    #[test]
    fn keymap_arrows_and_wasd() {
        assert_eq!(key_to_direction(&Key::Up), Some(Direction::Up));
        assert_eq!(key_to_direction(&Key::Right), Some(Direction::Right));
        assert_eq!(key_to_direction(&Key::Down), Some(Direction::Down));
        assert_eq!(key_to_direction(&Key::Left), Some(Direction::Left));
        for (c, d) in [
            ('w', Direction::Up),
            ('d', Direction::Right),
            ('s', Direction::Down),
            ('a', Direction::Left),
        ] {
            assert_eq!(
                key_to_direction(&Key::Text(c.to_string())),
                Some(d),
                "key {c}"
            );
            assert_eq!(
                key_to_direction(&Key::Text(c.to_ascii_uppercase().to_string())),
                Some(d),
                "key {c} uppercase"
            );
        }
        assert_eq!(key_to_direction(&Key::Text("x".into())), None);
        assert_eq!(key_to_direction(&Key::Escape), None);
    }

    /// F13.10 验收：移动置意图 + 相机跟随 + 边界钳制（不越界、不置意图）。
    #[test]
    fn walk_moves_hero_and_clamps_at_bounds() {
        let mut s = world_state();
        let start = s.world.hero;
        assert!(handle_key(&mut s, &ev(Key::Right)));
        assert_eq!(s.world.hero, start.step(Direction::Right));
        assert_eq!(s.walk_requested, Some(Direction::Right));
        s.walk_requested = None;
        // 走到右边界后钳制：位置不变、无意图
        s.world.hero = MapPoint::new(s.world.map_w - 1, start.y);
        assert!(handle_key(&mut s, &ev(Key::Right)));
        assert_eq!(s.world.hero.x, s.world.map_w - 1);
        assert_eq!(s.walk_requested, None);
        // 非世界画面不消费
        let mut login = AppState::default();
        assert!(!handle_key(&mut login, &ev(Key::Right)));
    }

    /// F13.10 验收：聊天输入流（Enter 开 → 文本累积 → Enter 发送 → Esc 取消）。
    #[test]
    fn chat_open_type_send_and_cancel() {
        let mut s = world_state();
        assert!(handle_key(&mut s, &ev(Key::Enter)));
        assert!(s.chat_open);
        // 聊天打开时移动键被屏蔽（'a' 进聊天缓冲而非移动）
        for c in ["h", "i", "a"] {
            assert!(handle_key(&mut s, &ev(Key::Text(c.into()))));
        }
        assert_eq!(s.chat_buf, "hia");
        assert_eq!(s.walk_requested, None);
        assert!(handle_key(&mut s, &ev(Key::Backspace)));
        assert_eq!(s.chat_buf, "hi");
        assert!(handle_key(&mut s, &ev(Key::Enter)));
        assert!(!s.chat_open);
        assert_eq!(s.chat_send_requested.as_deref(), Some("hi"));
        assert!(s.chat_buf.is_empty());
        // 取消：Esc 清空不发送
        assert!(handle_key(&mut s, &ev(Key::Enter)));
        assert!(handle_key(&mut s, &ev(Key::Text("x".into()))));
        assert!(handle_key(&mut s, &ev(Key::Escape)));
        assert!(!s.chat_open);
        assert!(s.chat_buf.is_empty());
        assert_eq!(s.chat_send_requested.as_deref(), Some("hi"));
        // 空缓冲 Enter 不产生发送意图
        assert!(handle_key(&mut s, &ev(Key::Enter)));
        assert!(handle_key(&mut s, &ev(Key::Enter)));
        assert_eq!(s.chat_send_requested.as_deref(), Some("hi"));
    }

    /// F13.12/F13.13 验收：空格攻击意图 + 动画；I 键开关面板；Esc 关面板。
    #[test]
    fn attack_and_item_panel_keys() {
        let mut s = world_state();
        s.now_ms = 1000;
        assert!(handle_key(&mut s, &ev(Key::Text(" ".into()))));
        assert!(s.attack_requested);
        assert_eq!(s.fx.attack_frame(1000), Some(0));
        assert_eq!(s.fx.attack_frame(1250), Some(1));
        // I 键开关面板（大小写均可）
        assert!(!s.items.open);
        assert!(handle_key(&mut s, &ev(Key::Text("i".into()))));
        assert!(s.items.open);
        assert!(handle_key(&mut s, &ev(Key::Text("I".into()))));
        assert!(!s.items.open);
        assert!(handle_key(&mut s, &ev(Key::Text("i".into()))));
        // Esc 关面板（面板关闭时 Esc 不消费）
        assert!(handle_key(&mut s, &ev(Key::Escape)));
        assert!(!s.items.open);
        assert!(!handle_key(&mut s, &ev(Key::Escape)));
        // 聊天打开时空格进缓冲而非攻击
        s.attack_requested = false;
        assert!(handle_key(&mut s, &ev(Key::Enter)));
        assert!(handle_key(&mut s, &ev(Key::Text(" ".into()))));
        assert_eq!(s.chat_buf, " ");
        assert!(!s.attack_requested);
    }

    /// F13.14 验收：NPC 对话打开时数字键选项/Esc 关闭，屏蔽移动与攻击键。
    #[test]
    fn npc_dialog_keys() {
        let mut s = world_state();
        s.npc
            .on_server_say("tavern", vec!["Buy @buy or gossip @gossip.".into()]);
        // 数字键选项
        assert!(handle_key(&mut s, &ev(Key::Text("2".into()))));
        assert_eq!(s.npc.select_requested.as_deref(), Some("gossip"));
        // 越界数字不消费
        assert!(!handle_key(&mut s, &ev(Key::Text("9".into()))));
        // 对话打开时移动/攻击键被屏蔽
        assert!(!handle_key(&mut s, &ev(Key::Right)));
        assert!(!handle_key(&mut s, &ev(Key::Text(" ".into()))));
        assert!(!s.attack_requested);
        assert_eq!(s.walk_requested, None);
        // Esc 关闭
        assert!(handle_key(&mut s, &ev(Key::Escape)));
        assert!(!s.npc.open);
        assert!(s.npc.close_requested);
        // 关闭后移动键恢复
        assert!(handle_key(&mut s, &ev(Key::Right)));
        assert!(s.walk_requested.is_some());
    }

    /// F13.15 验收：聊天打开时 Tab 循环切频道；关闭时 Tab 不消费。
    #[test]
    fn chat_channel_tab_cycle() {
        use crate::chat::ChatChannel;
        let mut s = world_state();
        assert_eq!(s.chat_channel, ChatChannel::Say);
        // 聊天未打开：Tab 不消费
        assert!(!handle_key(&mut s, &ev(Key::Tab)));
        assert!(handle_key(&mut s, &ev(Key::Enter)));
        assert!(handle_key(&mut s, &ev(Key::Tab)));
        assert_eq!(s.chat_channel, ChatChannel::Whisper);
        assert!(handle_key(&mut s, &ev(Key::Tab)));
        assert_eq!(s.chat_channel, ChatChannel::Shout);
        assert!(handle_key(&mut s, &ev(Key::Tab)));
        assert_eq!(s.chat_channel, ChatChannel::Say);
        // 切频道不影响输入缓冲
        assert!(handle_key(&mut s, &ev(Key::Text("hi".into()))));
        assert!(handle_key(&mut s, &ev(Key::Tab)));
        assert_eq!(s.chat_buf, "hi");
        assert_eq!(s.chat_channel, ChatChannel::Whisper);
    }

    /// F13.18 验收：G 键开关社交面板；打开时数字键 1-5 切页、Esc 关闭、屏蔽移动。
    #[test]
    fn social_panel_keys() {
        use crate::social_ui::SocialTab;
        let mut s = world_state();
        assert!(!s.social.open);
        assert!(handle_key(&mut s, &ev(Key::Text("g".into()))));
        assert!(s.social.open);
        assert_eq!(s.social.tab, SocialTab::Guild);
        // 数字键切页
        assert!(handle_key(&mut s, &ev(Key::Text("4".into()))));
        assert_eq!(s.social.tab, SocialTab::Stall);
        assert!(handle_key(&mut s, &ev(Key::Text("5".into()))));
        assert_eq!(s.social.tab, SocialTab::Shop);
        // 越界数字不消费
        assert!(!handle_key(&mut s, &ev(Key::Text("9".into()))));
        // 打开时屏蔽移动/攻击键
        let hero = s.world.hero;
        assert!(!handle_key(&mut s, &ev(Key::Up)));
        assert_eq!(s.world.hero, hero);
        assert!(!handle_key(&mut s, &ev(Key::Text(" ".into()))));
        assert!(!s.attack_requested);
        // Esc 关闭
        assert!(handle_key(&mut s, &ev(Key::Escape)));
        assert!(!s.social.open);
        // 关闭后 G 再开（大写也识别）
        assert!(handle_key(&mut s, &ev(Key::Text("G".into()))));
        assert!(s.social.open);
    }

    /// F13.19 验收：键位重映射后 handle_key 按设置生效（旧键失效新键生效）。
    #[test]
    fn rebind_settings_drive_handle_key() {
        let mut s = world_state();
        s.settings.key_up = "t".into();
        s.settings.key_attack = "f".into();
        s.settings.key_items = "b".into();
        s.settings.key_social = "n".into();
        s.settings.sanitize();
        // 旧键失效
        assert!(!handle_key(&mut s, &ev(Key::Text("w".into()))));
        assert!(!handle_key(&mut s, &ev(Key::Text(" ".into()))));
        assert!(!handle_key(&mut s, &ev(Key::Text("i".into()))));
        assert!(!handle_key(&mut s, &ev(Key::Text("g".into()))));
        // 新键生效（大小写不敏感）
        assert!(handle_key(&mut s, &ev(Key::Text("T".into()))));
        assert_eq!(s.walk_requested, Some(Direction::Up));
        assert!(handle_key(&mut s, &ev(Key::Text("f".into()))));
        assert!(s.attack_requested);
        assert!(handle_key(&mut s, &ev(Key::Text("b".into()))));
        assert!(s.items.open);
        assert!(handle_key(&mut s, &ev(Key::Escape)));
        assert!(handle_key(&mut s, &ev(Key::Text("n".into()))));
        assert!(s.social.open);
        // 方向键恒有效
        assert!(handle_key(&mut s, &ev(Key::Escape)));
        assert!(handle_key(&mut s, &ev(Key::Right)));
        assert_eq!(s.walk_requested, Some(Direction::Right));
    }

    /// 相机钳制函数边界。
    #[test]
    fn clamp_bounds() {
        assert_eq!(
            clamp_to_map(MapPoint::new(-3, 200), 100, 100),
            MapPoint::new(0, 99)
        );
        assert_eq!(
            clamp_to_map(MapPoint::new(50, 50), 100, 100),
            MapPoint::new(50, 50)
        );
    }
}
