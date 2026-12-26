//! AOI 视野管理（P2-T04，F6）。
//!
//! 九宫格 bucket（cell 边长 = 视野半径）：进出视野事件按切比雪夫距离判定。
//! 单 actor 内使用，无锁（§3.3 并发模型）。

use openm2_core::{EntityId, MapPoint};
use std::collections::{HashMap, HashSet};

/// 视野半径（传奇惯例约 12 格；P2 用常量，P3 可配置）。
pub const VIEW_RADIUS: i32 = 12;

/// 进出视野事件（广播给订阅者）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AoiEvent {
    /// watcher 看到 target 出现。
    Appear { watcher: EntityId, target: EntityId },
    /// watcher 看到 target 消失。
    Disappear { watcher: EntityId, target: EntityId },
}

/// 单地图 AOI。
pub struct Aoi {
    cell: i32,
    pos: HashMap<EntityId, MapPoint>,
    buckets: HashMap<(i32, i32), HashSet<EntityId>>,
}

impl Default for Aoi {
    fn default() -> Self {
        Self::new(VIEW_RADIUS)
    }
}

impl Aoi {
    pub fn new(cell: i32) -> Self {
        assert!(cell > 0);
        Self {
            cell,
            pos: HashMap::new(),
            buckets: HashMap::new(),
        }
    }

    fn bucket_of(&self, p: MapPoint) -> (i32, i32) {
        (p.x.div_euclid(self.cell), p.y.div_euclid(self.cell))
    }

    pub fn position(&self, id: EntityId) -> Option<MapPoint> {
        self.pos.get(&id).copied()
    }

    pub fn len(&self) -> usize {
        self.pos.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pos.is_empty()
    }

    /// 当前对 id 可见的其他实体（切比雪夫距离 ≤ cell）。
    pub fn visible(&self, id: EntityId) -> Vec<EntityId> {
        let Some(p) = self.pos.get(&id).copied() else {
            return Vec::new();
        };
        let mut out: Vec<EntityId> = self
            .nearby(p)
            .into_iter()
            .filter(|&other| other != id && p.distance(self.pos[&other]) <= self.cell)
            .collect();
        out.sort();
        out
    }

    /// 邻域 3×3 bucket 内全部实体（粗筛）。
    fn nearby(&self, p: MapPoint) -> Vec<EntityId> {
        let (bx, by) = self.bucket_of(p);
        let mut out = Vec::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(set) = self.buckets.get(&(bx + dx, by + dy)) {
                    out.extend(set.iter().copied());
                }
            }
        }
        out
    }

    /// 实体进入地图：返回其出现事件 + 对既有 watcher 的出现事件。
    pub fn enter(&mut self, id: EntityId, p: MapPoint) -> Vec<AoiEvent> {
        assert!(!self.pos.contains_key(&id), "duplicate enter");
        let watchers: Vec<EntityId> = self
            .nearby(p)
            .into_iter()
            .filter(|&w| w != id && p.distance(self.pos[&w]) <= self.cell)
            .collect();
        self.pos.insert(id, p);
        self.buckets
            .entry(self.bucket_of(p))
            .or_default()
            .insert(id);
        let mut events = Vec::new();
        for w in watchers {
            events.push(AoiEvent::Appear {
                watcher: w,
                target: id,
            });
            events.push(AoiEvent::Appear {
                watcher: id,
                target: w,
            });
        }
        events
    }

    /// 实体离开地图：双向消失事件。
    pub fn leave(&mut self, id: EntityId) -> Vec<AoiEvent> {
        let Some(p) = self.pos.remove(&id) else {
            return Vec::new();
        };
        let b = self.bucket_of(p);
        if let Some(set) = self.buckets.get_mut(&b) {
            set.remove(&id);
            if set.is_empty() {
                self.buckets.remove(&b);
            }
        }
        let mut events = Vec::new();
        for w in self.visible_at(p, id) {
            events.push(AoiEvent::Disappear {
                watcher: w,
                target: id,
            });
            events.push(AoiEvent::Disappear {
                watcher: id,
                target: w,
            });
        }
        events
    }

    fn visible_at(&self, p: MapPoint, exclude: EntityId) -> Vec<EntityId> {
        self.nearby(p)
            .into_iter()
            .filter(|&w| {
                w != exclude && self.pos.contains_key(&w) && p.distance(self.pos[&w]) <= self.cell
            })
            .collect()
    }

    /// 实体移动：返回增量进出视野事件（双向）。
    pub fn move_to(&mut self, id: EntityId, new_p: MapPoint) -> Vec<AoiEvent> {
        let Some(old_p) = self.pos.get(&id).copied() else {
            return Vec::new();
        };
        if old_p == new_p {
            return Vec::new();
        }
        let old_vis: HashSet<EntityId> = self.visible_at(old_p, id).into_iter().collect();
        // 先更新位置再算新视野
        let ob = self.bucket_of(old_p);
        if let Some(set) = self.buckets.get_mut(&ob) {
            set.remove(&id);
            if set.is_empty() {
                self.buckets.remove(&ob);
            }
        }
        self.pos.insert(id, new_p);
        self.buckets
            .entry(self.bucket_of(new_p))
            .or_default()
            .insert(id);
        let new_vis: HashSet<EntityId> = self.visible_at(new_p, id).into_iter().collect();
        let mut events = Vec::new();
        for w in new_vis.difference(&old_vis) {
            events.push(AoiEvent::Appear {
                watcher: *w,
                target: id,
            });
            events.push(AoiEvent::Appear {
                watcher: id,
                target: *w,
            });
        }
        for w in old_vis.difference(&new_vis) {
            events.push(AoiEvent::Disappear {
                watcher: *w,
                target: id,
            });
            events.push(AoiEvent::Disappear {
                watcher: id,
                target: *w,
            });
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_leave_events_bidirectional() {
        let mut aoi = Aoi::default();
        assert!(aoi.enter(EntityId(1), MapPoint::new(10, 10)).is_empty());
        let ev = aoi.enter(EntityId(2), MapPoint::new(12, 11));
        assert_eq!(ev.len(), 2);
        assert!(ev.contains(&AoiEvent::Appear {
            watcher: EntityId(1),
            target: EntityId(2)
        }));
        assert!(ev.contains(&AoiEvent::Appear {
            watcher: EntityId(2),
            target: EntityId(1)
        }));
        assert_eq!(aoi.visible(EntityId(1)), vec![EntityId(2)]);
        let ev = aoi.leave(EntityId(2));
        assert_eq!(ev.len(), 2);
        assert!(ev.contains(&AoiEvent::Disappear {
            watcher: EntityId(1),
            target: EntityId(2)
        }));
        assert!(aoi.visible(EntityId(1)).is_empty());
        assert_eq!(aoi.len(), 1);
    }

    #[test]
    fn far_entities_not_visible() {
        let mut aoi = Aoi::default();
        aoi.enter(EntityId(1), MapPoint::new(0, 0));
        let ev = aoi.enter(EntityId(2), MapPoint::new(100, 100));
        assert!(ev.is_empty());
        assert!(aoi.visible(EntityId(1)).is_empty());
        // 边界：恰好 VIEW_RADIUS 可见，+1 不可见
        aoi.enter(EntityId(3), MapPoint::new(VIEW_RADIUS, 0));
        assert_eq!(aoi.visible(EntityId(1)), vec![EntityId(3)]);
        aoi.enter(EntityId(4), MapPoint::new(VIEW_RADIUS + 1, 0));
        assert_eq!(aoi.visible(EntityId(1)), vec![EntityId(3)]);
    }

    #[test]
    fn move_generates_delta_events() {
        let mut aoi = Aoi::default();
        aoi.enter(EntityId(1), MapPoint::new(0, 0));
        aoi.enter(EntityId(2), MapPoint::new(100, 100));
        // 1 移向 2：进入视野
        let ev = aoi.move_to(EntityId(1), MapPoint::new(95, 100));
        assert!(ev.contains(&AoiEvent::Appear {
            watcher: EntityId(2),
            target: EntityId(1)
        }));
        assert!(ev.contains(&AoiEvent::Appear {
            watcher: EntityId(1),
            target: EntityId(2)
        }));
        // 同视野内小移动：无事件
        let ev = aoi.move_to(EntityId(1), MapPoint::new(96, 100));
        assert!(ev.is_empty());
        // 移远：双向消失
        let ev = aoi.move_to(EntityId(1), MapPoint::new(0, 0));
        assert!(ev.contains(&AoiEvent::Disappear {
            watcher: EntityId(2),
            target: EntityId(1)
        }));
        assert!(ev.contains(&AoiEvent::Disappear {
            watcher: EntityId(1),
            target: EntityId(2)
        }));
        assert_eq!(aoi.position(EntityId(1)), Some(MapPoint::new(0, 0)));
    }

    #[test]
    fn negative_coords_bucket_correctly() {
        let mut aoi = Aoi::default();
        aoi.enter(EntityId(1), MapPoint::new(-1, -1));
        let ev = aoi.enter(EntityId(2), MapPoint::new(-3, -2));
        assert_eq!(ev.len(), 2);
        assert_eq!(aoi.visible(EntityId(1)), vec![EntityId(2)]);
    }
}
