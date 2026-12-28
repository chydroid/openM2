//! 物品/装备/耐久/极品/掉落（P5-T03，F6 物品/F10；规格 docs/protocol/item.md v0）。
//!
//! 复用 core::item 的 StdItem/ItemInstance 不变量；装备属性/极品/掉落表为 m2 层
//! 自研扩展。确定性 LCG 与 combat/mob 同风格（种子入事件，回放可复现）。

use std::collections::BTreeMap;

use openm2_core::item::{ItemInstance, StdItem};
use openm2_core::point::MapPoint;

use crate::combat::AttrRange;

/// 装备槽位（item.md §2：0..=12）。
pub const SLOT_COUNT: usize = 13;

/// 装备属性（区间族 + 固定值族）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EquipAttrs {
    pub dc: AttrRange,
    pub mc: AttrRange,
    pub sc: AttrRange,
    pub ac: AttrRange,
    pub mac: AttrRange,
    pub hit: u32,
    pub speed: u32,
    pub luck: u32,
}

impl Default for AttrRange {
    fn default() -> Self {
        AttrRange::ZERO
    }
}

impl EquipAttrs {
    /// 属性叠加（装备聚合/极品加成）。
    pub fn add(&mut self, o: &EquipAttrs) {
        self.dc = AttrRange::new(self.dc.lo + o.dc.lo, self.dc.hi + o.dc.hi);
        self.mc = AttrRange::new(self.mc.lo + o.mc.lo, self.mc.hi + o.mc.hi);
        self.sc = AttrRange::new(self.sc.lo + o.sc.lo, self.sc.hi + o.sc.hi);
        self.ac = AttrRange::new(self.ac.lo + o.ac.lo, self.ac.hi + o.ac.hi);
        self.mac = AttrRange::new(self.mac.lo + o.mac.lo, self.mac.hi + o.mac.hi);
        self.hit += o.hit;
        self.speed += o.speed;
        self.luck += o.luck;
    }
}

/// 装备定义（StdItem 之上的装备语义扩展，按 std_idx 关联）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EquipDef {
    pub std_idx: u32,
    pub slot: usize,
    pub need_level: u32,
    pub attrs: EquipAttrs,
}

/// 玩家装备栏（槽位 → 实例 id；实例本体在背包/仓库统一管理）。
#[derive(Debug, Clone, Default)]
pub struct EquipSet {
    slots: [Option<u64>; SLOT_COUNT],
}

impl EquipSet {
    /// 穿戴：槽位占用则失败（须先卸下）。
    pub fn equip(&mut self, def: &EquipDef, instance_id: u64, level: u32) -> Result<(), ItemError> {
        if def.slot >= SLOT_COUNT {
            return Err(ItemError::BadSlot(def.slot));
        }
        if level < def.need_level {
            return Err(ItemError::LevelTooLow {
                need: def.need_level,
                have: level,
            });
        }
        if self.slots[def.slot].is_some() {
            return Err(ItemError::SlotOccupied(def.slot));
        }
        self.slots[def.slot] = Some(instance_id);
        Ok(())
    }

    pub fn take_off(&mut self, slot: usize) -> Option<u64> {
        self.slots.get_mut(slot).and_then(|s| s.take())
    }

    pub fn get(&self, slot: usize) -> Option<u64> {
        self.slots.get(slot).copied().flatten()
    }

    /// 指定实例是否正在装备槽中穿戴。
    pub fn slots_contains(&self, instance: u64) -> bool {
        self.slots.iter().flatten().any(|&id| id == instance)
    }

    /// 聚合装备属性（损坏装备 dura=0 属性失效，item.md §2）。
    pub fn aggregate(
        &self,
        defs: &BTreeMap<u32, EquipDef>,
        instances: &BTreeMap<u64, ItemInstance>,
    ) -> EquipAttrs {
        let mut total = EquipAttrs::default();
        for id in self.slots.iter().flatten() {
            let Some(inst) = instances.get(id) else {
                continue;
            };
            if inst.is_broken() {
                continue;
            }
            if let Some(def) = defs.get(&inst.std_idx) {
                total.add(&def.attrs);
            }
        }
        total
    }
}

/// 物品操作错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ItemError {
    #[error("bad slot {0}")]
    BadSlot(usize),
    #[error("slot {0} occupied")]
    SlotOccupied(usize),
    #[error("level too low: need {need}, have {have}")]
    LevelTooLow { need: u32, have: u32 },
    #[error("unknown ground item {0}")]
    UnknownGround(u64),
    #[error("protected until tick {0}")]
    Protected(u64),
    #[error("no durability")]
    NoDura,
}

/// 耐久损耗：按 1/N 概率 -1（无耐久物品跳过）。返回是否实际损耗。
pub fn wear(inst: &mut ItemInstance, rng: &mut u64, chance_n: u32) -> bool {
    if inst.dura_max == 0 || inst.dura == 0 {
        return false;
    }
    if rand(rng, chance_n.max(1)) == 0 {
        inst.dura -= 1;
        true
    } else {
        false
    }
}

/// 修理（item.md §2）：普通修理恢复 dura 但 dura_max 按损耗折减；特修不降上限。
/// 返回修理费用（按缺失耐久 * 单价系数）。
pub fn repair(
    inst: &mut ItemInstance,
    special: bool,
    price_per_dura: u32,
) -> Result<u32, ItemError> {
    if inst.dura_max == 0 {
        return Err(ItemError::NoDura);
    }
    let missing = (inst.dura_max - inst.dura) as u32;
    let cost = missing * price_per_dura * if special { 3 } else { 1 };
    if !special {
        // 普通修理：上限折减缺失的 1/10（至少保留 1）
        inst.dura_max = (inst.dura_max - (missing / 10) as u16).max(1);
    }
    inst.dura = inst.dura_max;
    Ok(cost)
}

/// 极品加成生成（item.md §3）：1/rate 概率触发，0..2 条属性各 +1..3。
pub fn roll_superior(rng: &mut u64, rate_n: u32) -> EquipAttrs {
    let mut a = EquipAttrs::default();
    if rate_n == 0 || rand(rng, rate_n) != 0 {
        return a;
    }
    let lines = 1 + rand(rng, 2); // 1..2 条
    for _ in 0..lines {
        let pts = 1 + rand(rng, 3);
        match rand(rng, 5) {
            0 => a.dc = AttrRange::new(pts, pts),
            1 => a.mc = AttrRange::new(pts, pts),
            2 => a.sc = AttrRange::new(pts, pts),
            3 => a.ac = AttrRange::new(pts, pts),
            _ => a.mac = AttrRange::new(pts, pts),
        }
    }
    a
}

/// 掉落规则（MonItems 语义：1/N 概率掉 count 个）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropRule {
    pub monster: String,
    pub std_idx: u32,
    pub chance_n: u32,
    pub count: u32,
}

/// 掉落表：怪物死亡时逐条 roll，返回命中的 (std_idx, count)。
pub fn roll_drops(rules: &[DropRule], monster: &str, rng: &mut u64) -> Vec<(u32, u32)> {
    rules
        .iter()
        .filter(|r| r.monster == monster && r.chance_n > 0 && rand(rng, r.chance_n) == 0)
        .map(|r| (r.std_idx, r.count.max(1)))
        .collect()
}

/// 地面物品（归属保护期 + TTL，item.md §4）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroundItem {
    pub id: u64,
    pub map: String,
    pub pos: MapPoint,
    pub std_idx: u32,
    pub count: u32,
    /// 归属者（击杀者/队伍）；0 = 无主。
    pub owner: u64,
    pub protect_until: u64,
    pub expire_at: u64,
}

/// 地面物品世界（保护期/TTL 为世界策略，item.md §4 可配）。
#[derive(Debug)]
pub struct GroundWorld {
    items: BTreeMap<u64, GroundItem>,
    next_id: u64,
    protect_ms: u64,
    ttl_ms: u64,
}

impl Default for GroundWorld {
    fn default() -> Self {
        Self::new(500, 2000)
    }
}

impl GroundWorld {
    pub fn new(protect_ms: u64, ttl_ms: u64) -> Self {
        Self {
            items: BTreeMap::new(),
            next_id: 0,
            protect_ms,
            ttl_ms,
        }
    }

    pub fn spawn(
        &mut self,
        map: &str,
        pos: MapPoint,
        std_idx: u32,
        count: u32,
        owner: u64,
        now: u64,
    ) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.items.insert(
            id,
            GroundItem {
                id,
                map: map.into(),
                pos,
                std_idx,
                count,
                owner,
                protect_until: now + self.protect_ms,
                expire_at: now + self.ttl_ms,
            },
        );
        id
    }

    /// 拾取：保护期内仅归属者可拾；过期物品不可拾。
    pub fn pickup(&mut self, id: u64, who: u64, now: u64) -> Result<GroundItem, ItemError> {
        let g = self.items.get(&id).ok_or(ItemError::UnknownGround(id))?;
        if now >= g.expire_at {
            return Err(ItemError::UnknownGround(id));
        }
        if g.owner != 0 && who != g.owner && now < g.protect_until {
            return Err(ItemError::Protected(g.protect_until));
        }
        Ok(self.items.remove(&id).unwrap())
    }

    /// TTL 清理，返回消失数量。
    pub fn tick_expire(&mut self, now: u64) -> usize {
        let dead: Vec<u64> = self
            .items
            .iter()
            .filter(|(_, g)| now >= g.expire_at)
            .map(|(id, _)| *id)
            .collect();
        let n = dead.len();
        for id in dead {
            self.items.remove(&id);
        }
        n
    }

    /// 按地图与坐标查找未过期地面物品（同点多个时取最小实例 id，保证确定性）。
    pub fn item_at(&self, map: &str, pos: MapPoint, now: u64) -> Option<u64> {
        self.items
            .iter()
            .filter(|(_, g)| g.map == map && g.pos == pos && now < g.expire_at)
            .map(|(&id, _)| id)
            .min()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// 由 StdItem 创建实例并附加极品（make_index 由调用方分配）。
pub fn make_instance(
    id: u64,
    def: &StdItem,
    count: u32,
) -> Result<ItemInstance, openm2_core::error::CoreError> {
    ItemInstance::from_std(openm2_core::id::ItemId(id), def, count)
}

fn rand(rng: &mut u64, n: u32) -> u32 {
    *rng = rng.wrapping_mul(1103515245).wrapping_add(12345);
    ((*rng >> 16) as u32) % n.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn sword_std() -> StdItem {
        StdItem {
            std_idx: 1,
            name: "Sword".into(),
            weight: 7,
            dura_max: 5000,
            stackable: false,
            overlap: 1,
        }
    }

    fn sword_def() -> EquipDef {
        EquipDef {
            std_idx: 1,
            slot: 1,
            need_level: 10,
            attrs: EquipAttrs {
                dc: AttrRange::new(5, 12),
                hit: 1,
                ..Default::default()
            },
        }
    }

    fn armor_def() -> EquipDef {
        EquipDef {
            std_idx: 2,
            slot: 0,
            need_level: 5,
            attrs: EquipAttrs {
                ac: AttrRange::new(3, 6),
                mac: AttrRange::new(1, 2),
                ..Default::default()
            },
        }
    }

    #[test]
    fn equip_and_aggregate() {
        let mut set = EquipSet::default();
        let mut defs = BTreeMap::new();
        defs.insert(1, sword_def());
        defs.insert(2, armor_def());
        let mut insts = BTreeMap::new();
        insts.insert(100, make_instance(100, &sword_std(), 1).unwrap());
        let armor_std = StdItem {
            std_idx: 2,
            name: "Armor".into(),
            weight: 20,
            dura_max: 8000,
            stackable: false,
            overlap: 1,
        };
        insts.insert(101, make_instance(101, &armor_std, 1).unwrap());

        assert_eq!(
            set.equip(&sword_def(), 100, 9),
            Err(ItemError::LevelTooLow { need: 10, have: 9 })
        );
        set.equip(&sword_def(), 100, 10).unwrap();
        set.equip(&armor_def(), 101, 10).unwrap();
        assert_eq!(
            set.equip(&sword_def(), 100, 10),
            Err(ItemError::SlotOccupied(1))
        );

        let total = set.aggregate(&defs, &insts);
        assert_eq!(total.dc, AttrRange::new(5, 12));
        assert_eq!(total.ac, AttrRange::new(3, 6));
        assert_eq!(total.hit, 1);

        // 损坏装备属性失效
        insts.get_mut(&100).unwrap().dura = 0;
        let total2 = set.aggregate(&defs, &insts);
        assert_eq!(total2.dc, AttrRange::ZERO);
        assert_eq!(total2.ac, AttrRange::new(3, 6));

        assert_eq!(set.take_off(1), Some(100));
        assert_eq!(set.take_off(1), None);
    }

    #[test]
    fn wear_and_repair() {
        let mut inst = make_instance(1, &sword_std(), 1).unwrap();
        let mut rng = 7u64;
        let before = inst.dura;
        let mut worn = 0;
        for _ in 0..1000 {
            if wear(&mut inst, &mut rng, 1) {
                worn += 1;
            }
        }
        assert_eq!(worn, 1000); // N=1 必损耗
        assert_eq!(inst.dura, before - 1000);

        // 普通修理：上限折减
        let cost = repair(&mut inst, false, 2).unwrap();
        assert_eq!(cost, 1000 * 2);
        assert_eq!(inst.dura_max, 5000 - 100);
        assert_eq!(inst.dura, inst.dura_max);

        // 特修：上限不降
        inst.dura -= 500;
        let cost2 = repair(&mut inst, true, 2).unwrap();
        assert_eq!(cost2, 500 * 2 * 3);
        assert_eq!(inst.dura_max, 4900);

        // 无耐久物品
        let gold = StdItem {
            std_idx: 9,
            name: "Gold".into(),
            weight: 0,
            dura_max: 0,
            stackable: true,
            overlap: 50000,
        };
        let mut g = make_instance(2, &gold, 10).unwrap();
        assert!(!wear(&mut g, &mut rng, 1));
        assert_eq!(repair(&mut g, false, 1), Err(ItemError::NoDura));
    }

    #[test]
    fn superior_deterministic() {
        let roll = |seed: u64| {
            let mut rng = seed;
            (0..30)
                .map(|_| roll_superior(&mut rng, 15))
                .collect::<Vec<_>>()
        };
        assert_eq!(roll(42), roll(42));
        // rate=1 必触发且属性非零
        let mut rng = 1u64;
        for _ in 0..20 {
            let a = roll_superior(&mut rng, 1);
            assert!(a != EquipAttrs::default());
        }
        // rate=0 永不触发
        let mut rng2 = 1u64;
        assert_eq!(roll_superior(&mut rng2, 0), EquipAttrs::default());
    }

    #[test]
    fn drop_chance_boundaries() {
        let rules = vec![
            DropRule {
                monster: "Wolf".into(),
                std_idx: 1,
                chance_n: 1,
                count: 2,
            },
            DropRule {
                monster: "Wolf".into(),
                std_idx: 2,
                chance_n: 100000,
                count: 1,
            },
            DropRule {
                monster: "Bear".into(),
                std_idx: 3,
                chance_n: 1,
                count: 1,
            },
        ];
        let mut rng = 3u64;
        let drops = roll_drops(&rules, "Wolf", &mut rng);
        assert!(drops.contains(&(1, 2))); // N=1 必掉
        assert!(!drops.iter().any(|(i, _)| *i == 3)); // 怪物过滤
        // 大数定律：N=100000 在 1000 次内几乎不掉
        let mut hits = 0;
        for _ in 0..1000 {
            if roll_drops(&rules, "Wolf", &mut rng)
                .iter()
                .any(|(i, _)| *i == 2)
            {
                hits += 1;
            }
        }
        assert!(hits < 20, "hits={hits}");
    }

    #[test]
    fn ground_ownership_and_ttl() {
        let mut w = GroundWorld::default();
        let p = MapPoint::new(10, 10);
        let id = w.spawn("0", p, 1, 1, 77, 1000);
        // 保护期内他人不可拾
        assert_eq!(w.pickup(id, 88, 1200), Err(ItemError::Protected(1500)));
        // 归属者可拾（重新生成）
        let id2 = w.spawn("0", p, 1, 1, 77, 1000);
        assert!(w.pickup(id2, 77, 1200).is_ok());
        // 保护期后公共可拾
        assert!(w.pickup(id, 88, 1600).is_ok());
        // TTL 过期
        let id3 = w.spawn("0", p, 2, 5, 0, 1000);
        assert_eq!(w.pickup(id3, 1, 3000), Err(ItemError::UnknownGround(id3)));
        assert_eq!(w.tick_expire(3000), 1);
        assert!(w.is_empty());
        assert_eq!(w.pickup(999, 1, 0), Err(ItemError::UnknownGround(999)));
    }

    #[test]
    fn aggregate_into_combat_attrs() {
        // 聚合结果可直接叠加到 CombatAttrs（T04 engine 接线路径）
        let mut base = crate::combat::CombatAttrs::default();
        let eq = EquipAttrs {
            dc: AttrRange::new(5, 12),
            luck: 2,
            ..Default::default()
        };
        base.dc = AttrRange::new(base.dc.lo + eq.dc.lo, base.dc.hi + eq.dc.hi);
        base.luck += eq.luck;
        assert_eq!(base.dc, AttrRange::new(7, 17));
        assert_eq!(base.luck, 2);
    }

    proptest! {
        #[test]
        fn aggregate_monotonic(seed in any::<u64>(), n in 0usize..13) {
            // 任意装备组合聚合属性 ≥ 单件属性（区间逐分量）
            let mut rng = seed;
            let mut total = EquipAttrs::default();
            let mut parts = Vec::new();
            for _ in 0..n {
                let a = roll_superior(&mut rng, 1);
                total.add(&a);
                parts.push(a);
            }
            for p in &parts {
                prop_assert!(total.dc.hi >= p.dc.hi);
                prop_assert!(total.ac.hi >= p.ac.hi);
                prop_assert!(total.luck >= p.luck);
            }
        }

        #[test]
        fn repair_invariant(dura in 0u16..5000, special in any::<bool>()) {
            let mut inst = make_instance(1, &sword_std(), 1).unwrap();
            inst.dura = dura;
            let max_before = inst.dura_max;
            repair(&mut inst, special, 1).unwrap();
            prop_assert_eq!(inst.dura, inst.dura_max);
            prop_assert!(inst.dura_max <= max_before);
            prop_assert!(inst.dura_max >= 1);
            prop_assert!(inst.validate().is_ok());
        }
    }
}
