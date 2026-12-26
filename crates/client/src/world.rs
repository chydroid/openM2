//! C-T05：地图渲染 + AOI 视野 + 角色精灵行走动画（F13.8/F13.9，文本级）。
//!
//! 视野语义与服务端一致：切比雪夫距离 ≤ VIEW_RADIUS（m2::aoi 同常量，
//! 一致性由 dev 测试对拍）。渲染为 tile 网格 + 实体着色单元格（Rune 文本级，
//! 素材色取自 sample-v0 草地 tile）；行走动画 2 帧交替（sample-v0 hum/walk-*）。

use openm2_assets::SamplePack;
use openm2_core::{EntityId, MapPoint};

/// 视野半径（与 m2::aoi::VIEW_RADIUS 一致；客户端不依赖服务端 crate，
/// 常量对拍测试保证同步）。
pub const VIEW_RADIUS: i32 = 12;

/// 行走动画帧率（2 帧交替，sample-v0 两帧素材）。
pub const WALK_FPS: f32 = 2.0;

/// 渲染网格半径（tile 数；视野 12 格 > 网格 5 格，网格外实体不绘制）。
pub const GRID_RADIUS: i32 = 5;

/// 地图上的一个实体（角色/怪物；文本级只保留 id/位置/行走标志）。
#[derive(Clone, Debug)]
pub struct Actor {
    pub id: EntityId,
    pub pos: MapPoint,
    pub walking: bool,
}

/// 世界画面状态。
#[derive(Clone, Debug)]
pub struct WorldState {
    pub map_w: i32,
    pub map_h: i32,
    /// 本机角色位置（相机中心）。
    pub hero: MapPoint,
    pub actors: Vec<Actor>,
    /// 动画时钟（秒；外部驱动按帧累加）。
    pub anim_t: f32,
}

impl Default for WorldState {
    fn default() -> Self {
        Self {
            map_w: 100,
            map_h: 100,
            hero: MapPoint::new(50, 50),
            actors: Vec::new(),
            anim_t: 0.0,
        }
    }
}

impl WorldState {
    /// AOI 过滤：切比雪夫距离 ≤ VIEW_RADIUS 的实体（按 id 排序，
    /// 与 m2::Aoi::visible 语义一致；不含本机角色）。
    pub fn visible(&self) -> Vec<EntityId> {
        let mut out: Vec<EntityId> = self
            .actors
            .iter()
            .filter(|a| self.hero.distance(a.pos) <= VIEW_RADIUS)
            .map(|a| a.id)
            .collect();
        out.sort();
        out
    }

    /// 行走帧号（0/1 交替；静止恒 0）。
    pub fn walk_frame(&self, walking: bool) -> usize {
        if walking {
            ((self.anim_t * WALK_FPS) as usize) % 2
        } else {
            0
        }
    }

    /// 网格内 (x,y) 处的实体（渲染用）。
    pub fn actor_at(&self, p: MapPoint) -> Option<&Actor> {
        self.actors.iter().find(|a| a.pos == p)
    }

    /// 地图边界内判定（越界 tile 不渲染实体）。
    pub fn in_bounds(&self, p: MapPoint) -> bool {
        p.x >= 0 && p.y >= 0 && p.x < self.map_w && p.y < self.map_h
    }
}

/// tile 底色（sample-v0 草地棋盘两色；素材缺失时回落纯色）。
pub fn tile_colors(pack: Option<&SamplePack>) -> ([u8; 4], [u8; 4]) {
    match pack.and_then(|p| p.get("tiles/grass")) {
        Some(g) => (g.pixel(0, 0), g.pixel(8, 0)),
        None => ([34, 139, 34, 255], [46, 160, 46, 255]),
    }
}

/// headless 场景：本机角色 + 视野内/外各一个实体（演示 AOI 过滤）。
pub fn scene_world(s: &mut crate::ui::AppState) {
    s.on_enter_world();
    let hero = s.world.hero;
    s.world.actors = vec![
        Actor {
            id: EntityId(101),
            pos: hero.step(openm2_core::Direction::from_u8(2).unwrap()),
            walking: true,
        },
        Actor {
            id: EntityId(102),
            pos: MapPoint::new(hero.x + VIEW_RADIUS + 3, hero.y),
            walking: false,
        },
    ];
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F13.8 验收：客户端 AOI 过滤与服务端 m2::Aoi 逐实体对拍一致。
    #[test]
    fn aoi_matches_server_semantics() {
        let mut w = WorldState::default();
        // 边界内/外/对角/负偏移多种距离
        let offsets = [
            (0, 0),
            (12, 0),
            (0, -12),
            (12, 12),
            (13, 0),
            (-13, 1),
            (5, -7),
            (12, -12),
            (13, 13),
        ];
        let mut aoi = openm2_m2::Aoi::default();
        let hero_id = EntityId(1);
        aoi.enter(hero_id, w.hero);
        for (i, &(dx, dy)) in offsets.iter().enumerate() {
            let id = EntityId(100 + i as u64);
            let p = MapPoint::new(w.hero.x + dx, w.hero.y + dy);
            w.actors.push(Actor {
                id,
                pos: p,
                walking: false,
            });
            aoi.enter(id, p);
        }
        assert_eq!(w.visible(), aoi.visible(hero_id));
        // 移动后仍一致（切比雪夫边界随之变化）
        w.hero = MapPoint::new(w.hero.x + 4, w.hero.y - 3);
        aoi.move_to(hero_id, w.hero);
        assert_eq!(w.visible(), aoi.visible(hero_id));
    }

    /// F13.9 验收：行走帧随时间交替，静止恒 0。
    #[test]
    fn walk_frame_alternates_with_time() {
        let mut w = WorldState::default();
        assert_eq!(w.walk_frame(true), 0);
        assert_eq!(w.walk_frame(false), 0);
        w.anim_t = 0.5;
        assert_eq!(w.walk_frame(true), 1);
        assert_eq!(w.walk_frame(false), 0);
        w.anim_t = 1.0;
        assert_eq!(w.walk_frame(true), 0);
        w.anim_t = 1.5;
        assert_eq!(w.walk_frame(true), 1);
    }

    /// tile 色取自 sample-v0（与素材包一致）。
    #[test]
    fn tile_colors_from_sample_pack() {
        let pack = SamplePack::sample_v0().unwrap();
        let (a, b) = tile_colors(Some(&pack));
        assert_eq!(a, [34, 139, 34, 255]);
        assert_eq!(b, [46, 160, 46, 255]);
        assert_ne!(a, b);
        // 素材缺失回落同色（兜底可渲染）
        assert_eq!(tile_colors(None), (a, b));
    }

    /// 边界判定与 actor_at 查找。
    #[test]
    fn bounds_and_actor_lookup() {
        let mut w = WorldState::default();
        assert!(w.in_bounds(MapPoint::new(0, 0)));
        assert!(w.in_bounds(MapPoint::new(99, 99)));
        assert!(!w.in_bounds(MapPoint::new(100, 0)));
        assert!(!w.in_bounds(MapPoint::new(-1, 5)));
        w.actors.push(Actor {
            id: EntityId(7),
            pos: MapPoint::new(51, 50),
            walking: true,
        });
        assert_eq!(w.actor_at(MapPoint::new(51, 50)).unwrap().id, EntityId(7));
        assert!(w.actor_at(MapPoint::new(52, 50)).is_none());
    }

    /// F13.11 验收（C1 DoD）：开源 sample-v1 素材可玩——
    /// 登录→选角→进世界→走动→聊天全链路，渲染用 v1 素材色。
    #[test]
    fn e2e_opensource_play_with_sample_v1() {
        use crate::input::handle_key;
        use crate::ui::{AppState, Screen};
        use rune::{Key, KeyEvent, Mods};

        let pack = SamplePack::sample_v1().unwrap();
        assert!(pack.playable_complete());
        // v1 草地色驱动 tile 渲染（与素材逐像素一致）
        let (c0, c1) = tile_colors(Some(&pack));
        assert_eq!(c0, pack.get("tiles/grass").unwrap().pixel(0, 0));
        assert_eq!(c1, pack.get("tiles/grass").unwrap().pixel(8, 0));

        let mut s = AppState::default();
        s.on_login_ok(vec!["HeroA".into()]);
        assert_eq!(s.screen, Screen::CharSelect);
        s.on_enter_world();
        scene_world(&mut s);
        assert_eq!(s.screen, Screen::World);
        assert_eq!(s.world.visible(), vec![EntityId(101)]); // 102 在视野外

        // 走动：意图 + 相机跟随
        let ev = |k: Key| KeyEvent {
            key: k,
            mods: Mods::default(),
        };
        let before = s.world.hero;
        assert!(handle_key(&mut s, &ev(Key::Right)));
        assert_eq!(s.world.hero, before.step(openm2_core::Direction::Right));
        assert!(s.walk_requested.is_some());
        // 聊天：开→输入→发送
        assert!(handle_key(&mut s, &ev(Key::Enter)));
        assert!(handle_key(&mut s, &ev(Key::Text("hi".into()))));
        assert!(handle_key(&mut s, &ev(Key::Enter)));
        assert_eq!(s.chat_send_requested.as_deref(), Some("hi"));
        // 行走动画帧可驱动（v1 两帧素材存在且不同）
        assert_ne!(
            pack.get("hum/walk-0").unwrap().pixels,
            pack.get("hum/walk-1").unwrap().pixels
        );
        s.world.anim_t = 0.5;
        assert_eq!(s.world.walk_frame(true), 1);
    }
}
