//! 怪物刷新与 AI（F6.7/F6.8，P4-T04）。
//!
//! MonGen 规则：地图 + 中心点 + 半径 + 数量 + 重生间隔；tick 驱动、确定性 LCG。
//! AI：主动怪索敌追击（切比雪夫距离），相邻攻击；被动怪在家点附近巡逻。
//! 净室：按 Mir2 公开惯例自研，不翻译反编译代码。

use std::collections::BTreeMap;

use openm2_core::{Direction, EntityId, MapPoint};

/// 怪物 ID（独立于玩家 EntityId 空间）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MobId(pub u64);

/// 怪物模板。
#[derive(Debug, Clone)]
pub struct MobTemplate {
    pub name: String,
    pub hp: i64,
    pub damage: i64,
    /// 主动攻击怪。
    pub aggressive: bool,
    /// 索敌半径（切比雪夫）。
    pub aggro_radius: i32,
    /// 巡逻半径（相对家点）。
    pub patrol_radius: i32,
    /// 每 N tick 移动一步。
    pub move_every: u64,
}

impl Default for MobTemplate {
    fn default() -> Self {
        Self {
            name: "怪物".into(),
            hp: 100,
            damage: 5,
            aggressive: false,
            aggro_radius: 5,
            patrol_radius: 3,
            move_every: 2,
        }
    }
}

/// MonGen 刷新规则（对应脚本 MONGEN / MonGen.txt 语义）。
#[derive(Debug, Clone)]
pub struct MonGenRule {
    pub map: String,
    pub center: MapPoint,
    pub radius: i32,
    pub count: u32,
    /// 死亡后重生间隔（tick）。
    pub respawn_ticks: u64,
    pub template: MobTemplate,
}

/// 怪物事件（引擎映射为 EngineEvent::Mob）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MobEvent {
    Spawned {
        mob: MobId,
        map: String,
        at: MapPoint,
        name: String,
    },
    Moved {
        mob: MobId,
        from: MapPoint,
        to: MapPoint,
    },
    Attack {
        mob: MobId,
        target: EntityId,
        damage: i64,
    },
    Died {
        mob: MobId,
        killer: Option<EntityId>,
    },
}

#[derive(Debug, Clone)]
struct Mob {
    rule: usize,
    at: MapPoint,
    home: MapPoint,
    hp: i64,
    /// 0 = 存活；>0 = 重生 tick。
    respawn_at: u64,
    next_move: u64,
}

/// 玩家位置快照（引擎每 tick 传入）。
#[derive(Debug, Clone)]
pub struct PlayerPos {
    pub id: EntityId,
    pub map: String,
    pub at: MapPoint,
}

/// 怪物世界（引擎独占，无锁）。
#[derive(Debug, Default)]
pub struct MobWorld {
    rules: Vec<MonGenRule>,
    mobs: BTreeMap<MobId, Mob>,
    next_id: u64,
    rng: u32,
}

impl MobWorld {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_rule(&mut self, rule: MonGenRule) {
        self.rules.push(rule);
    }

    pub fn rule_count(&self) -> usize {
        self.rules.len()
    }

    pub fn alive_count(&self) -> usize {
        self.mobs.values().filter(|m| m.respawn_at == 0).count()
    }

    pub fn position(&self, mob: MobId) -> Option<MapPoint> {
        self.mobs
            .get(&mob)
            .filter(|m| m.respawn_at == 0)
            .map(|m| m.at)
    }

    /// 按地图与坐标查找存活怪物（同点多只时取最小 `MobId`，保证确定性）。
    pub fn mob_at(&self, map: &str, pos: MapPoint) -> Option<MobId> {
        self.mobs
            .iter()
            .filter(|(_, m)| m.respawn_at == 0 && m.at == pos && self.rules[m.rule].map == map)
            .map(|(&id, _)| id)
            .min()
    }

    /// 怪物模板名（掉落表按名匹配；死亡占位期仍可查）。
    pub fn name_of(&self, mob: MobId) -> Option<&str> {
        self.mobs
            .get(&mob)
            .map(|m| self.rules[m.rule].template.name.as_str())
    }

    /// 怪物所在地图（死亡占位期仍可查；插件 kill 事件 payload 用）。
    pub fn map_of(&self, mob: MobId) -> Option<&str> {
        self.mobs.get(&mob).map(|m| self.rules[m.rule].map.as_str())
    }

    pub fn hp(&self, mob: MobId) -> Option<i64> {
        self.mobs
            .get(&mob)
            .filter(|m| m.respawn_at == 0)
            .map(|m| m.hp)
    }

    fn rand(&mut self, n: u32) -> u32 {
        self.rng = self.rng.wrapping_mul(1103515245).wrapping_add(12345);
        (self.rng >> 16) % n.max(1)
    }

    /// 家点附近随机可走点（最多 16 次尝试，失败回家点）。
    fn pick_spot(
        &mut self,
        map: &str,
        home: MapPoint,
        radius: i32,
        walkable: &dyn Fn(&str, MapPoint) -> bool,
    ) -> MapPoint {
        let span = (radius * 2 + 1) as u32;
        for _ in 0..16 {
            let p = MapPoint::new(
                home.x + self.rand(span) as i32 - radius,
                home.y + self.rand(span) as i32 - radius,
            );
            if walkable(map, p) {
                return p;
            }
        }
        home
    }

    /// 推进一 tick：补刷/重生 → AI（索敌/追击/攻击/巡逻）。
    pub fn tick(
        &mut self,
        now: u64,
        players: &[PlayerPos],
        walkable: &dyn Fn(&str, MapPoint) -> bool,
    ) -> Vec<MobEvent> {
        let mut events = Vec::new();
        // 重生
        for (id, m) in self.mobs.iter_mut() {
            if m.respawn_at > 0 && now >= m.respawn_at {
                m.respawn_at = 0;
                m.hp = self.rules[m.rule].template.hp;
                m.at = m.home;
                let r = &self.rules[m.rule];
                events.push(MobEvent::Spawned {
                    mob: *id,
                    map: r.map.clone(),
                    at: m.at,
                    name: r.template.name.clone(),
                });
            }
        }
        // 补刷：每条规则维持 count 只（含待重生占位）
        for ri in 0..self.rules.len() {
            let have = self.mobs.values().filter(|m| m.rule == ri).count();
            let want = self.rules[ri].count as usize;
            for _ in have..want {
                let (map, home, radius, name) = {
                    let r = &self.rules[ri];
                    (r.map.clone(), r.center, r.radius, r.template.name.clone())
                };
                let at = self.pick_spot(&map, home, radius, walkable);
                let id = MobId(self.next_id);
                self.next_id += 1;
                self.mobs.insert(
                    id,
                    Mob {
                        rule: ri,
                        at,
                        home,
                        hp: self.rules[ri].template.hp,
                        respawn_at: 0,
                        next_move: now,
                    },
                );
                events.push(MobEvent::Spawned {
                    mob: id,
                    map,
                    at,
                    name,
                });
            }
        }
        // AI
        let ids: Vec<MobId> = self.mobs.keys().copied().collect();
        for id in ids {
            let Some(m) = self.mobs.get(&id).cloned() else {
                continue;
            };
            if m.respawn_at > 0 || now < m.next_move {
                continue;
            }
            let r = self.rules[m.rule].clone();
            let map = r.map.as_str();
            // 索敌：同图最近玩家
            let target = if r.template.aggressive {
                players
                    .iter()
                    .filter(|p| p.map == map)
                    .map(|p| (p.id, p.at, m.at.distance(p.at)))
                    .filter(|(_, _, d)| *d <= r.template.aggro_radius)
                    .min_by_key(|(pid, _, d)| (*d, *pid))
            } else {
                None
            };
            let mut moved = false;
            if let Some((tid, tat, dist)) = target {
                if dist <= 1 {
                    events.push(MobEvent::Attack {
                        mob: id,
                        target: tid,
                        damage: r.template.damage,
                    });
                } else {
                    // 追击：选距离最小且可走的方向
                    let mut best: Option<(i32, MapPoint)> = None;
                    for dir in Direction::ALL {
                        let p = m.at.step(dir);
                        if walkable(map, p) {
                            let d = p.distance(tat);
                            if best.is_none_or(|(bd, _)| d < bd) {
                                best = Some((d, p));
                            }
                        }
                    }
                    if let Some((_, to)) = best
                        && to != m.at
                    {
                        events.push(MobEvent::Moved {
                            mob: id,
                            from: m.at,
                            to,
                        });
                        self.mobs.get_mut(&id).unwrap().at = to;
                        moved = true;
                    }
                }
            } else {
                // 巡逻：家点半径内随机一步
                let span = (r.template.patrol_radius * 2 + 1) as u32;
                let to = MapPoint::new(
                    m.home.x + self.rand(span) as i32 - r.template.patrol_radius,
                    m.home.y + self.rand(span) as i32 - r.template.patrol_radius,
                );
                if to != m.at
                    && walkable(map, to)
                    && m.home.distance(to) <= r.template.patrol_radius
                {
                    events.push(MobEvent::Moved {
                        mob: id,
                        from: m.at,
                        to,
                    });
                    self.mobs.get_mut(&id).unwrap().at = to;
                    moved = true;
                }
            }
            let _ = moved;
            if let Some(m) = self.mobs.get_mut(&id) {
                m.next_move = now + r.template.move_every.max(1);
            }
        }
        events
    }

    /// 玩家攻击怪物；返回 Died（若击杀）。死亡怪占位等待重生。
    pub fn hit(
        &mut self,
        mob: MobId,
        damage: i64,
        attacker: EntityId,
        now: u64,
    ) -> Option<MobEvent> {
        let m = self.mobs.get_mut(&mob)?;
        if m.respawn_at > 0 {
            return None;
        }
        m.hp -= damage.max(0);
        if m.hp <= 0 {
            m.respawn_at = now + self.rules[m.rule].respawn_ticks.max(1);
            return Some(MobEvent::Died {
                mob,
                killer: Some(attacker),
            });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(aggressive: bool) -> MonGenRule {
        MonGenRule {
            map: "0".into(),
            center: MapPoint::new(50, 50),
            radius: 2,
            count: 3,
            respawn_ticks: 10,
            template: MobTemplate {
                name: "稻草人".into(),
                hp: 30,
                damage: 5,
                aggressive,
                aggro_radius: 6,
                patrol_radius: 2,
                move_every: 1,
            },
        }
    }

    fn open(_: &str, _: MapPoint) -> bool {
        true
    }

    #[test]
    fn mongen_spawns_to_count_within_radius() {
        let mut w = MobWorld::new();
        w.add_rule(rule(false));
        let ev = w.tick(0, &[], &open);
        let spawns: Vec<_> = ev
            .iter()
            .filter_map(|e| match e {
                MobEvent::Spawned { at, .. } => Some(*at),
                _ => None,
            })
            .collect();
        assert_eq!(spawns.len(), 3);
        assert_eq!(w.alive_count(), 3);
        for p in spawns {
            assert!(MapPoint::new(50, 50).distance(p) <= 2);
        }
        // 再 tick 不超刷
        w.tick(1, &[], &open);
        assert_eq!(w.alive_count(), 3);
    }

    #[test]
    fn patrol_stays_near_home() {
        let mut w = MobWorld::new();
        w.add_rule(rule(false));
        w.tick(0, &[], &open);
        for t in 1..30 {
            for e in w.tick(t, &[], &open) {
                if let MobEvent::Moved { mob, to, .. } = e {
                    let home = MapPoint::new(50, 50);
                    assert!(home.distance(to) <= 2, "t={t} mob={mob:?} to={to:?}");
                }
            }
        }
    }

    #[test]
    fn aggressive_chase_and_attack() {
        let mut w = MobWorld::new();
        let mut r = rule(true);
        r.count = 1;
        r.center = MapPoint::new(50, 50);
        r.radius = 0;
        w.add_rule(r);
        w.tick(0, &[], &open);
        let players = vec![PlayerPos {
            id: EntityId(1),
            map: "0".into(),
            at: MapPoint::new(53, 50),
        }];
        let mut attacked = false;
        for t in 1..10 {
            for e in w.tick(t, &players, &open) {
                if let MobEvent::Attack { target, damage, .. } = e {
                    assert_eq!(target, EntityId(1));
                    assert_eq!(damage, 5);
                    attacked = true;
                }
            }
            if attacked {
                break;
            }
        }
        assert!(attacked, "主动怪应追击并攻击 3 格外玩家");
    }

    #[test]
    fn passive_ignores_player() {
        let mut w = MobWorld::new();
        let mut r = rule(false);
        r.count = 1;
        w.add_rule(r);
        w.tick(0, &[], &open);
        let players = vec![PlayerPos {
            id: EntityId(1),
            map: "0".into(),
            at: MapPoint::new(51, 50),
        }];
        for t in 1..10 {
            assert!(
                !w.tick(t, &players, &open)
                    .iter()
                    .any(|e| matches!(e, MobEvent::Attack { .. }))
            );
        }
    }

    #[test]
    fn kill_and_respawn() {
        let mut w = MobWorld::new();
        let mut r = rule(false);
        r.count = 1;
        w.add_rule(r);
        let ev = w.tick(0, &[], &open);
        let mob = match ev[0] {
            MobEvent::Spawned { mob, .. } => mob,
            _ => unreachable!(),
        };
        assert!(w.hit(mob, 10, EntityId(1), 1).is_none());
        assert_eq!(w.hp(mob), Some(20));
        let died = w.hit(mob, 25, EntityId(1), 2);
        assert_eq!(
            died,
            Some(MobEvent::Died {
                mob,
                killer: Some(EntityId(1))
            })
        );
        assert_eq!(w.alive_count(), 0);
        // 未到重生时间不复活
        w.tick(11, &[], &open);
        assert_eq!(w.alive_count(), 0);
        // respawn_ticks=10，t=12 重生
        let ev = w.tick(12, &[], &open);
        assert!(
            ev.iter()
                .any(|e| matches!(e, MobEvent::Spawned { mob: m, .. } if *m == mob))
        );
        assert_eq!(w.alive_count(), 1);
        assert_eq!(w.hp(mob), Some(30));
    }

    #[test]
    fn blocked_tiles_respected() {
        let mut w = MobWorld::new();
        let mut r = rule(true);
        r.count = 1;
        r.radius = 0;
        w.add_rule(r);
        // 只有 (50,50) 与 (51,50) 可走
        let walk = |_: &str, p: MapPoint| p == MapPoint::new(50, 50) || p == MapPoint::new(51, 50);
        w.tick(0, &[], &walk);
        let players = vec![PlayerPos {
            id: EntityId(1),
            map: "0".into(),
            at: MapPoint::new(52, 50),
        }];
        let ev = w.tick(1, &players, &walk);
        assert!(
            ev.iter()
                .any(|e| matches!(e, MobEvent::Moved { to, .. } if *to == MapPoint::new(51, 50)))
        );
    }

    #[test]
    fn deterministic_same_seed() {
        let run = || {
            let mut w = MobWorld::new();
            w.add_rule(rule(false));
            let mut all = Vec::new();
            for t in 0..20 {
                all.extend(w.tick(t, &[], &open));
            }
            all
        };
        assert_eq!(run(), run());
    }
}
