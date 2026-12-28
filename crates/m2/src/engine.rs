//! 引擎 actor 消息泵（P2-T04，F6；详细规划 §3.3：单线程 actor，IO 与逻辑分离）。
//!
//! EngineMsg 为引擎唯一入口枚举（对齐 M2 ProcessUserMessage 分支模型的**架构语义**，
//! 分支集合为 OpenM2 自有设计，非翻译反编译代码）。P2-T04 交付：进图/离图/移动/心跳；
//! 选角/聊天/攻击等分支在 T05–T07 扩展。

use std::collections::HashMap;

use openm2_core::{Direction, EntityId, MapPoint};
use openm2_script::{Effect, PluginRegistry};
use tokio::sync::mpsc;

use crate::aoi::{Aoi, AoiEvent};
use crate::chat::{ChatChannel, ChatDelivery, WordFilter};
use crate::combat::{
    CombatAttrs, CombatConfig, CombatResolver, HitOutcome, MagicKind, magic_by_id,
};
use crate::item::{
    DropRule, EquipDef, EquipSet, GroundWorld, ItemError, make_instance, roll_drops, wear,
};
use crate::map::{Map, MapSet};
use crate::mob::{MobEvent, MobId, MobWorld, PlayerPos};
use crate::social::SocialWorld;
use crate::speed::{MoveKind, SpeedDetector, Verdict};

/// 引擎输入消息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineMsg {
    /// 实体进入地图（bot/网关侧已认证）。
    Enter {
        id: EntityId,
        map: String,
        at: MapPoint,
    },
    /// 实体离开地图（断线/换图）。
    Leave { id: EntityId },
    /// 沿方向走一步（无时间戳兼容入口；速度检测用 Move）。
    Walk { id: EntityId, dir: Direction },
    /// 带时间戳的移动（P2-T06：走/跑 + 速度检测；跑为快步频，P2 仍一步一格）。
    Move {
        id: EntityId,
        dir: Direction,
        kind: MoveKind,
        now_ms: u64,
    },
    /// 原地转向（P2-T06）。
    Turn { id: EntityId, dir: Direction },
    /// 聊天（P2-T07：过滤 + 频道扇出；Whisper 需 target；P3-T02 禁言判定用 now_ms）。
    Chat {
        from: EntityId,
        channel: ChatChannel,
        text: String,
        target: Option<EntityId>,
        now_ms: u64,
    },
    /// 设置/解除禁言（P3-T02 F7.10；until_ms=0 解除；IO 层从 db mute_until 换算注入）。
    SetMute { id: EntityId, until_ms: u64 },
    /// 玩家攻击怪物（P4-T04）。
    MobHit {
        id: EntityId,
        mob: MobId,
        damage: i64,
    },
    /// 设置战斗快照（P5：IO 层从角色/装备聚合注入；hp/mp 为当前值兼上限）。
    SetCombat {
        id: EntityId,
        attrs: CombatAttrs,
        hp: i64,
        mp: i64,
    },
    /// 物理攻击怪物（P5-T02：引擎内裁决命中/伤害/幸运，替代外部算好的 MobHit）。
    Attack { id: EntityId, mob: MobId },
    /// 按目标坐标攻击怪物（CM_HIT：引擎内解析坐标到 MobId，无目标返回 MoveRejected）。
    AttackAt { id: EntityId, x: i32, y: i32 },
    /// 施法（P5-T02：MP 校验；伤害/治疗/盾/物理增强按 MagicKind 分派）。
    Spell {
        id: EntityId,
        magic_id: u16,
        level: u32,
        mob: Option<MobId>,
    },
    /// 拾取地面物品（P5-T03：归属保护期判定）。
    PickUp {
        id: EntityId,
        ground: u64,
        now_ms: u64,
    },
    /// 拾取玩家当前坐标处的地面物品（CM_PICK_UP：原版 0xbfdda8 读取自身坐标寻址）。
    PickUpHere { id: EntityId, now_ms: u64 },
    /// 穿戴装备（P5-T03：等级/槽位校验）。
    Equip { id: EntityId, instance: u64 },
    /// 卸下装备。
    TakeOff { id: EntityId, slot: usize },
    /// 丢弃背包物品到地面（CM_DROP：instance=recog 实例序列号，count=w_a；count=0 或超量整件丢弃）。
    Drop {
        id: EntityId,
        instance: u64,
        count: u32,
        now_ms: u64,
    },
    /// 定时心跳（P2 仅计数；定时器轮 P3 扩展）。
    Tick { seq: u64 },
    /// 关闭消息泵。
    Shutdown,
}

/// 引擎输出事件（网关订阅广播）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineEvent {
    Entered {
        id: EntityId,
        map: String,
        at: MapPoint,
    },
    Left {
        id: EntityId,
    },
    Moved {
        id: EntityId,
        from: MapPoint,
        to: MapPoint,
        dir: Direction,
    },
    /// 移动被拒（越界/阻挡/未知实体）。
    MoveRejected {
        id: EntityId,
        reason: &'static str,
    },
    /// 聊天被拒（禁言/长度/私聊目标无效/不在世界）。
    ChatRejected {
        id: EntityId,
        reason: &'static str,
    },
    /// 转向生效。
    Turned {
        id: EntityId,
        dir: Direction,
    },
    /// 超速回退（OverSpeedSendBack：客户端拉回 at）。
    SpeedSendBack {
        id: EntityId,
        at: MapPoint,
    },
    /// 累计超速踢线（KickOverSpeed；实体已移除）。
    Kicked {
        id: EntityId,
        reason: &'static str,
    },
    /// 聊天投递（网关按 recipients 扇出；text 已过滤）。
    Chat(ChatDelivery),
    Aoi(AoiEvent),
    /// 怪物事件（P4-T04：刷新/移动/攻击/死亡）。
    Mob(MobEvent),
    /// 受击裁决结果（P5-T02；missed=true 时 dmg=0）。
    Struck {
        mob: MobId,
        dmg: u32,
        lucky: bool,
        missed: bool,
    },
    /// 魔法盾开启。
    ShieldOn {
        id: EntityId,
        shield: u32,
    },
    /// 治疗生效。
    Healed {
        id: EntityId,
        amount: u32,
    },
    /// 盾吸收（对应 ServerSendMagicshieldStruck 独立路径）。
    ShieldStruck {
        target: EntityId,
        absorbed: u32,
        hp_dmg: u32,
        shield_left: u32,
    },
    /// 地面物品生成（击杀掉落）。
    GroundSpawned {
        ground: u64,
        std_idx: u32,
        count: u32,
        at: MapPoint,
    },
    /// 拾取成功（实例已入引擎物品表）。
    PickedUp {
        id: EntityId,
        instance: u64,
        std_idx: u32,
        count: u32,
    },
    /// 穿戴/卸下生效。
    Equipped {
        id: EntityId,
        slot: usize,
        instance: u64,
    },
    TakenOff {
        id: EntityId,
        slot: usize,
        instance: u64,
    },
    /// 丢弃生效（部分丢弃时实例仍在背包，count 为本次落到地面的数量）。
    Dropped {
        id: EntityId,
        instance: u64,
        std_idx: u32,
        count: u32,
    },
    Ticked {
        seq: u64,
    },
}

/// 实体所在地图与位置。
#[derive(Debug, Clone)]
struct EntityLoc {
    map: String,
    at: MapPoint,
}

/// 实体战斗快照（P5：base 为裸属性，攻击时叠加装备聚合）。
#[derive(Debug, Clone)]
struct CombatState {
    base: CombatAttrs,
    hp: i64,
    max_hp: i64,
    mp: i64,
    shield: u32,
}

impl Default for CombatState {
    fn default() -> Self {
        Self {
            base: CombatAttrs::default(),
            hp: 100,
            max_hp: 100,
            mp: 100,
            shield: 0,
        }
    }
}

/// 引擎状态（单 actor 独占，无锁）。
pub struct Engine {
    maps: MapSet,
    entities: HashMap<EntityId, EntityLoc>,
    aois: HashMap<String, Aoi>,
    facing: HashMap<EntityId, Direction>,
    speed: SpeedDetector,
    words: WordFilter,
    /// 禁言到期毫秒（P3-T02；0/不存在=未禁言）。
    mutes: HashMap<EntityId, u64>,
    next_entity: u64,
    ticks: u64,
    mobs: MobWorld,
    /// P5：战斗裁决器（确定性种子）。
    resolver: CombatResolver,
    combat: HashMap<EntityId, CombatState>,
    equips: HashMap<EntityId, EquipSet>,
    equip_defs: std::collections::BTreeMap<u32, EquipDef>,
    instances: std::collections::BTreeMap<u64, openm2_core::item::ItemInstance>,
    /// 实例 → 归属玩家（拾取/显式发放时登记；丢弃或玩家离场时清理）。
    item_owners: HashMap<u64, EntityId>,
    next_instance: u64,
    ground: GroundWorld,
    drops: Vec<DropRule>,
    loot_rng: u64,
    social: SocialWorld,
    /// BK-06：WASM 插件注册表（默认空；IO 层可注入）。
    plugins: PluginRegistry,
    /// 插件分发产生的待应用 Effect（由 IO 层 `take_effects` 取走）。
    pending_effects: Vec<Effect>,
}

impl Engine {
    pub fn new(maps: MapSet) -> Self {
        Self {
            maps,
            entities: HashMap::new(),
            aois: HashMap::new(),
            facing: HashMap::new(),
            speed: SpeedDetector::default_policy(),
            words: WordFilter::default(),
            mutes: HashMap::new(),
            next_entity: 1,
            ticks: 0,
            mobs: MobWorld::new(),
            resolver: CombatResolver::new(1, CombatConfig::default()),
            combat: HashMap::new(),
            equips: HashMap::new(),
            equip_defs: std::collections::BTreeMap::new(),
            instances: std::collections::BTreeMap::new(),
            item_owners: HashMap::new(),
            next_instance: 0,
            ground: GroundWorld::default(),
            drops: Vec::new(),
            loot_rng: 7,
            social: SocialWorld::new(),
            plugins: PluginRegistry::default(),
            pending_effects: Vec::new(),
        }
    }

    /// 注入插件注册表（BK-06）。
    pub fn with_plugins(mut self, plugins: PluginRegistry) -> Self {
        self.plugins = plugins;
        self
    }

    pub fn plugins(&self) -> &PluginRegistry {
        &self.plugins
    }

    pub fn plugins_mut(&mut self) -> &mut PluginRegistry {
        &mut self.plugins
    }

    /// 取走插件分发产生的待应用 Effect（m2 IO 层统一应用）。
    pub fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.pending_effects)
    }

    /// 怪物世界（P4-T04：加载 MonGen 规则）。
    pub fn mobs_mut(&mut self) -> &mut MobWorld {
        &mut self.mobs
    }

    pub fn mobs(&self) -> &MobWorld {
        &self.mobs
    }

    /// P5：战斗种子/参数（回放可复现）。
    pub fn with_combat(mut self, seed: u64, cfg: CombatConfig) -> Self {
        self.resolver = CombatResolver::new(seed, cfg);
        self.loot_rng = seed;
        self
    }

    pub fn equip_defs_mut(&mut self) -> &mut std::collections::BTreeMap<u32, EquipDef> {
        &mut self.equip_defs
    }

    pub fn instances_mut(
        &mut self,
    ) -> &mut std::collections::BTreeMap<u64, openm2_core::item::ItemInstance> {
        &mut self.instances
    }

    /// 记录实例归属（IO 层注入背包或测试构造时使用；拾取路径自动登记）。
    pub fn set_item_owner(&mut self, instance: u64, owner: EntityId) {
        self.item_owners.insert(instance, owner);
    }

    pub fn drops_mut(&mut self) -> &mut Vec<DropRule> {
        &mut self.drops
    }

    pub fn ground(&self) -> &GroundWorld {
        &self.ground
    }

    /// P5-T04：社交世界（组队/好友/师徒/摆摊/个人商店）。
    pub fn social_mut(&mut self) -> &mut SocialWorld {
        &mut self.social
    }

    pub fn social(&self) -> &SocialWorld {
        &self.social
    }

    pub fn combat_state(&self, id: EntityId) -> Option<(i64, i64, u32)> {
        self.combat.get(&id).map(|c| (c.hp, c.mp, c.shield))
    }

    /// 裸属性 + 装备聚合（损坏装备属性失效由 EquipSet::aggregate 保证）。
    fn effective_attrs(&self, id: EntityId) -> CombatAttrs {
        let base = self.combat.get(&id).map(|c| c.base).unwrap_or_default();
        let eq = self
            .equips
            .get(&id)
            .map(|s| s.aggregate(&self.equip_defs, &self.instances))
            .unwrap_or_default();
        CombatAttrs {
            dc: crate::combat::AttrRange::new(base.dc.lo + eq.dc.lo, base.dc.hi + eq.dc.hi),
            mc: crate::combat::AttrRange::new(base.mc.lo + eq.mc.lo, base.mc.hi + eq.mc.hi),
            sc: crate::combat::AttrRange::new(base.sc.lo + eq.sc.lo, base.sc.hi + eq.sc.hi),
            ac: crate::combat::AttrRange::new(base.ac.lo + eq.ac.lo, base.ac.hi + eq.ac.hi),
            mac: crate::combat::AttrRange::new(base.mac.lo + eq.mac.lo, base.mac.hi + eq.mac.hi),
            hit: base.hit + eq.hit,
            speed: base.speed + eq.speed,
            luck: base.luck + eq.luck,
            level: base.level,
        }
    }

    /// 击杀掉落：按怪物名 roll 掉落表，地面生成（归属=击杀者）。
    fn on_mob_died(&mut self, mob: MobId, killer: EntityId, at: MapPoint) -> Vec<EngineEvent> {
        let Some(name) = self.mobs.name_of(mob).map(str::to_owned) else {
            return Vec::new();
        };
        let map = self.map_of(killer).unwrap_or("0").to_owned();
        let drops = roll_drops(&self.drops, &name, &mut self.loot_rng);
        let mut events = Vec::new();
        for (std_idx, count) in drops {
            let g = self
                .ground
                .spawn(&map, at, std_idx, count, killer.0, self.ticks);
            events.push(EngineEvent::GroundSpawned {
                ground: g,
                std_idx,
                count,
                at,
            });
        }
        events
    }

    /// 对怪施加伤害；击杀时追加 Died + 掉落事件。
    fn damage_mob(&mut self, id: EntityId, mob: MobId, dmg: u32, at: MapPoint) -> Vec<EngineEvent> {
        match self.mobs.hit(mob, dmg as i64, id, self.ticks) {
            Some(ev) => {
                let mut events = vec![EngineEvent::Mob(ev)];
                events.extend(self.on_mob_died(mob, id, at));
                events
            }
            None => Vec::new(),
        }
    }

    /// 自定义速度策略（测试/配置用）。
    pub fn with_speed_policy(mut self, speed: SpeedDetector) -> Self {
        self.speed = speed;
        self
    }

    /// 加载敏感词表（P2-T07）。
    pub fn with_word_filter(mut self, words: WordFilter) -> Self {
        self.words = words;
        self
    }

    pub fn facing(&self, id: EntityId) -> Option<Direction> {
        self.facing.get(&id).copied()
    }

    /// 分配新实体 ID（测试/bot 用；正式 ID 由 db 层分配）。
    pub fn alloc_entity(&mut self) -> EntityId {
        let id = EntityId(self.next_entity);
        self.next_entity += 1;
        id
    }

    pub fn entity_count(&self) -> usize {
        self.entities.len()
    }

    pub fn position(&self, id: EntityId) -> Option<MapPoint> {
        self.entities.get(&id).map(|l| l.at)
    }

    pub fn map_of(&self, id: EntityId) -> Option<&str> {
        self.entities.get(&id).map(|l| l.map.as_str())
    }

    pub fn ticks(&self) -> u64 {
        self.ticks
    }

    fn map(&self, name: &str) -> Option<&Map> {
        self.maps.get(name)
    }

    /// 处理一条消息，返回产生的事件（确定性，可单测）。
    /// 事件产生后向已注册插件分发（BK-06：`Mob(Died)` → `EVENT_KILL`）。
    pub fn handle(&mut self, msg: EngineMsg) -> Vec<EngineEvent> {
        let events = self.handle_inner(msg);
        self.dispatch_plugins(&events);
        events
    }

    /// 插件分发：把引擎事件映射为插件事件并收集 Effect（不改变引擎事件流）。
    fn dispatch_plugins(&mut self, events: &[EngineEvent]) {
        let kills: Vec<(Option<EntityId>, MobId, String)> = events
            .iter()
            .filter_map(|ev| match ev {
                EngineEvent::Mob(MobEvent::Died { mob, killer }) => Some((
                    *killer,
                    *mob,
                    self.mobs.map_of(*mob).unwrap_or_default().to_string(),
                )),
                _ => None,
            })
            .collect();
        for (killer, mob, map) in kills {
            let effects = crate::plugin_bridge::dispatch_kill(&mut self.plugins, killer, mob, &map);
            self.pending_effects.extend(effects);
        }
    }

    fn handle_inner(&mut self, msg: EngineMsg) -> Vec<EngineEvent> {
        match msg {
            EngineMsg::Enter { id, map, at } => self.enter(id, &map, at),
            EngineMsg::Leave { id } => self.leave(id),
            EngineMsg::Walk { id, dir } => self.walk(id, dir),
            EngineMsg::Move {
                id,
                dir,
                kind,
                now_ms,
            } => self.timed_move(id, dir, kind, now_ms),
            EngineMsg::Turn { id, dir } => {
                if !self.entities.contains_key(&id) {
                    return vec![EngineEvent::MoveRejected {
                        id,
                        reason: "not-in-world",
                    }];
                }
                self.facing.insert(id, dir);
                vec![EngineEvent::Turned { id, dir }]
            }
            EngineMsg::Chat {
                from,
                channel,
                text,
                target,
                now_ms,
            } => self.chat(from, channel, &text, target, now_ms),
            EngineMsg::SetMute { id, until_ms } => {
                if until_ms == 0 {
                    self.mutes.remove(&id);
                } else {
                    self.mutes.insert(id, until_ms);
                }
                Vec::new()
            }
            EngineMsg::MobHit { id, mob, damage } => {
                if !self.entities.contains_key(&id) {
                    return vec![EngineEvent::MoveRejected {
                        id,
                        reason: "not-in-world",
                    }];
                }
                match self.mobs.hit(mob, damage, id, self.ticks) {
                    Some(ev) => vec![EngineEvent::Mob(ev)],
                    None => Vec::new(),
                }
            }
            EngineMsg::SetCombat { id, attrs, hp, mp } => {
                self.combat.insert(
                    id,
                    CombatState {
                        base: attrs,
                        hp,
                        max_hp: hp,
                        mp,
                        shield: 0,
                    },
                );
                Vec::new()
            }
            EngineMsg::AttackAt { id, x, y } => {
                let Some(map) = self.map_of(id).map(str::to_owned) else {
                    return vec![EngineEvent::MoveRejected {
                        id,
                        reason: "not-in-world",
                    }];
                };
                let Some(mob) = self.mobs.mob_at(&map, MapPoint::new(x, y)) else {
                    return vec![EngineEvent::MoveRejected {
                        id,
                        reason: "no-mob-at-pos",
                    }];
                };
                self.handle_inner(EngineMsg::Attack { id, mob })
            }
            EngineMsg::Attack { id, mob } => {
                if !self.entities.contains_key(&id) {
                    return vec![EngineEvent::MoveRejected {
                        id,
                        reason: "not-in-world",
                    }];
                }
                let Some(at) = self.mobs.position(mob) else {
                    return vec![EngineEvent::MoveRejected {
                        id,
                        reason: "no-such-mob",
                    }];
                };
                let attrs = self.effective_attrs(id);
                let mob_def = CombatAttrs {
                    level: 0,
                    hit: 0,
                    speed: 0,
                    ..Default::default()
                };
                let outcome = self.resolver.physical(&attrs, &mob_def);
                // 武器耐久损耗（槽 1；1/20 概率）
                if let Some(wid) = self.equips.get(&id).and_then(|s| s.get(1))
                    && let Some(inst) = self.instances.get_mut(&wid)
                {
                    wear(inst, &mut self.loot_rng, 20);
                }
                match outcome {
                    HitOutcome::Miss => vec![EngineEvent::Struck {
                        mob,
                        dmg: 0,
                        lucky: false,
                        missed: true,
                    }],
                    HitOutcome::Hit { dmg, lucky } => {
                        let mut events = vec![EngineEvent::Struck {
                            mob,
                            dmg,
                            lucky,
                            missed: false,
                        }];
                        events.extend(self.damage_mob(id, mob, dmg, at));
                        events
                    }
                }
            }
            EngineMsg::Spell {
                id,
                magic_id,
                level,
                mob,
            } => {
                if !self.entities.contains_key(&id) {
                    return vec![EngineEvent::MoveRejected {
                        id,
                        reason: "not-in-world",
                    }];
                }
                let Some(magic) = magic_by_id(magic_id) else {
                    return vec![EngineEvent::MoveRejected {
                        id,
                        reason: "unknown-magic",
                    }];
                };
                let state = self.combat.entry(id).or_default();
                if state.mp < magic.mp_cost as i64 {
                    return vec![EngineEvent::MoveRejected {
                        id,
                        reason: "no-mp",
                    }];
                }
                state.mp -= magic.mp_cost as i64;
                let attrs = self.effective_attrs(id);
                let mob_def = CombatAttrs {
                    level: 0,
                    hit: 0,
                    speed: 0,
                    ..Default::default()
                };
                match magic.kind {
                    MagicKind::Shield => {
                        let out = self.resolver.spell(&attrs, &mob_def, magic, level);
                        self.combat.get_mut(&id).unwrap().shield = out.amount;
                        vec![EngineEvent::ShieldOn {
                            id,
                            shield: out.amount,
                        }]
                    }
                    MagicKind::Heal => {
                        let out = self.resolver.spell(&attrs, &mob_def, magic, level);
                        let st = self.combat.get_mut(&id).unwrap();
                        st.hp = (st.hp + out.amount as i64).min(st.max_hp);
                        vec![EngineEvent::Healed {
                            id,
                            amount: out.amount,
                        }]
                    }
                    MagicKind::PhysicalBoost => {
                        let Some(m) = mob else {
                            return vec![EngineEvent::MoveRejected {
                                id,
                                reason: "spell-no-target",
                            }];
                        };
                        let Some(at) = self.mobs.position(m) else {
                            return vec![EngineEvent::MoveRejected {
                                id,
                                reason: "no-such-mob",
                            }];
                        };
                        match self.resolver.physical_boost(&attrs, &mob_def, magic, level) {
                            HitOutcome::Miss => vec![EngineEvent::Struck {
                                mob: m,
                                dmg: 0,
                                lucky: false,
                                missed: true,
                            }],
                            HitOutcome::Hit { dmg, lucky } => {
                                let mut events = vec![EngineEvent::Struck {
                                    mob: m,
                                    dmg,
                                    lucky,
                                    missed: false,
                                }];
                                events.extend(self.damage_mob(id, m, dmg, at));
                                events
                            }
                        }
                    }
                    MagicKind::DamageMc | MagicKind::DamageSc => {
                        let Some(m) = mob else {
                            return vec![EngineEvent::MoveRejected {
                                id,
                                reason: "spell-no-target",
                            }];
                        };
                        let Some(at) = self.mobs.position(m) else {
                            return vec![EngineEvent::MoveRejected {
                                id,
                                reason: "no-such-mob",
                            }];
                        };
                        let out = self.resolver.spell(&attrs, &mob_def, magic, level);
                        let mut events = vec![EngineEvent::Struck {
                            mob: m,
                            dmg: out.amount,
                            lucky: false,
                            missed: false,
                        }];
                        events.extend(self.damage_mob(id, m, out.amount, at));
                        events
                    }
                }
            }
            EngineMsg::PickUpHere { id, now_ms } => {
                let Some(map) = self.map_of(id).map(str::to_owned) else {
                    return vec![EngineEvent::MoveRejected {
                        id,
                        reason: "not-in-world",
                    }];
                };
                let pos = self
                    .position(id)
                    .expect("map_of and position share entities");
                let Some(ground) = self.ground.item_at(&map, pos, now_ms) else {
                    return vec![EngineEvent::MoveRejected {
                        id,
                        reason: "no-ground-at-pos",
                    }];
                };
                self.handle_inner(EngineMsg::PickUp { id, ground, now_ms })
            }
            EngineMsg::PickUp { id, ground, now_ms } => {
                if !self.entities.contains_key(&id) {
                    return vec![EngineEvent::MoveRejected {
                        id,
                        reason: "not-in-world",
                    }];
                }
                match self.ground.pickup(ground, id.0, now_ms) {
                    Ok(g) => {
                        self.next_instance += 1;
                        let iid = self.next_instance;
                        let std = openm2_core::item::StdItem {
                            std_idx: g.std_idx,
                            name: format!("item-{}", g.std_idx),
                            weight: 1,
                            dura_max: 0,
                            stackable: true,
                            overlap: u32::MAX,
                        };
                        if let Ok(inst) = make_instance(iid, &std, g.count) {
                            self.instances.insert(iid, inst);
                            self.item_owners.insert(iid, id);
                        }
                        vec![EngineEvent::PickedUp {
                            id,
                            instance: iid,
                            std_idx: g.std_idx,
                            count: g.count,
                        }]
                    }
                    Err(ItemError::Protected(_)) => vec![EngineEvent::MoveRejected {
                        id,
                        reason: "ground-protected",
                    }],
                    Err(_) => vec![EngineEvent::MoveRejected {
                        id,
                        reason: "ground-gone",
                    }],
                }
            }
            EngineMsg::Equip { id, instance } => {
                if !self.entities.contains_key(&id) {
                    return vec![EngineEvent::MoveRejected {
                        id,
                        reason: "not-in-world",
                    }];
                }
                if self
                    .item_owners
                    .get(&instance)
                    .is_some_and(|owner| *owner != id)
                {
                    return vec![EngineEvent::MoveRejected {
                        id,
                        reason: "not-item-owner",
                    }];
                }
                let Some(inst) = self.instances.get(&instance) else {
                    return vec![EngineEvent::MoveRejected {
                        id,
                        reason: "no-such-instance",
                    }];
                };
                let Some(def) = self.equip_defs.get(&inst.std_idx).cloned() else {
                    return vec![EngineEvent::MoveRejected {
                        id,
                        reason: "not-equippable",
                    }];
                };
                let level = self.combat.get(&id).map(|c| c.base.level).unwrap_or(1);
                let set = self.equips.entry(id).or_default();
                match set.equip(&def, instance, level) {
                    Ok(()) => vec![EngineEvent::Equipped {
                        id,
                        slot: def.slot,
                        instance,
                    }],
                    Err(ItemError::LevelTooLow { .. }) => vec![EngineEvent::MoveRejected {
                        id,
                        reason: "level-too-low",
                    }],
                    Err(ItemError::SlotOccupied(_)) => vec![EngineEvent::MoveRejected {
                        id,
                        reason: "slot-occupied",
                    }],
                    Err(_) => vec![EngineEvent::MoveRejected {
                        id,
                        reason: "bad-slot",
                    }],
                }
            }
            EngineMsg::TakeOff { id, slot } => {
                match self.equips.get_mut(&id).and_then(|s| s.take_off(slot)) {
                    Some(instance) => vec![EngineEvent::TakenOff { id, slot, instance }],
                    None => vec![EngineEvent::MoveRejected {
                        id,
                        reason: "slot-empty",
                    }],
                }
            }
            EngineMsg::Drop {
                id,
                instance,
                count,
                now_ms,
            } => {
                let Some(loc) = self.entities.get(&id).cloned() else {
                    return vec![EngineEvent::MoveRejected {
                        id,
                        reason: "not-in-world",
                    }];
                };
                if self.item_owners.get(&instance) != Some(&id) {
                    return vec![EngineEvent::MoveRejected {
                        id,
                        reason: "not-item-owner",
                    }];
                }
                if self
                    .equips
                    .get(&id)
                    .is_some_and(|set| set.slots_contains(instance))
                {
                    return vec![EngineEvent::MoveRejected {
                        id,
                        reason: "item-equipped",
                    }];
                }
                let Some(inst) = self.instances.get(&instance) else {
                    return vec![EngineEvent::MoveRejected {
                        id,
                        reason: "no-such-instance",
                    }];
                };
                let drop_count = if count == 0 || count >= inst.count {
                    inst.count
                } else {
                    count
                };
                let std_idx = inst.std_idx;
                if count == 0 || count >= inst.count {
                    self.instances.remove(&instance);
                    self.item_owners.remove(&instance);
                } else if let Some(inst) = self.instances.get_mut(&instance) {
                    inst.count -= drop_count;
                }
                let map = loc.map;
                let at = loc.at;
                self.ground
                    .spawn(&map, at, std_idx, drop_count, id.0, now_ms);
                vec![EngineEvent::Dropped {
                    id,
                    instance,
                    std_idx,
                    count: drop_count,
                }]
            }
            EngineMsg::Tick { seq } => {
                self.ticks += 1;
                let players: Vec<PlayerPos> = self
                    .entities
                    .iter()
                    .map(|(&id, l)| PlayerPos {
                        id,
                        map: l.map.clone(),
                        at: l.at,
                    })
                    .collect();
                let maps = &self.maps;
                let walkable =
                    |map: &str, p: MapPoint| maps.get(map).is_some_and(|m| m.walkable(p));
                let mut events: Vec<EngineEvent> = self
                    .mobs
                    .tick(self.ticks, &players, &walkable)
                    .into_iter()
                    .map(EngineEvent::Mob)
                    .collect();
                // 盾吸收：怪物攻击先扣盾（P5-T02，ServerSendMagicshieldStruck 语义）。
                let mut extra = Vec::new();
                for ev in &events {
                    if let EngineEvent::Mob(MobEvent::Attack { target, damage, .. }) = ev
                        && let Some(st) = self.combat.get_mut(target)
                    {
                        if st.shield > 0 && *damage > 0 {
                            let a = self.resolver.shield_absorb(st.shield, *damage as u32);
                            st.shield = a.shield_left;
                            st.hp -= a.hp_dmg as i64;
                            extra.push(EngineEvent::ShieldStruck {
                                target: *target,
                                absorbed: a.absorbed,
                                hp_dmg: a.hp_dmg,
                                shield_left: a.shield_left,
                            });
                        } else {
                            st.hp -= (*damage).max(0);
                        }
                    }
                }
                events.extend(extra);
                self.ground.tick_expire(self.ticks);
                events.push(EngineEvent::Ticked { seq });
                events
            }
            EngineMsg::Shutdown => Vec::new(),
        }
    }

    fn enter(&mut self, id: EntityId, map: &str, at: MapPoint) -> Vec<EngineEvent> {
        let Some(m) = self.map(map) else {
            return vec![EngineEvent::MoveRejected {
                id,
                reason: "no-such-map",
            }];
        };
        if !m.walkable(at) {
            return vec![EngineEvent::MoveRejected {
                id,
                reason: "blocked-spawn",
            }];
        }
        if self.entities.contains_key(&id) {
            return vec![EngineEvent::MoveRejected {
                id,
                reason: "already-in-world",
            }];
        }
        let key = map.to_ascii_lowercase();
        let aoi = self.aois.entry(key.clone()).or_default();
        let mut events = vec![EngineEvent::Entered {
            id,
            map: key.clone(),
            at,
        }];
        events.extend(aoi.enter(id, at).into_iter().map(EngineEvent::Aoi));
        self.entities.insert(id, EntityLoc { map: key, at });
        events
    }

    fn leave(&mut self, id: EntityId) -> Vec<EngineEvent> {
        let Some(loc) = self.entities.remove(&id) else {
            return Vec::new();
        };
        let mut events = vec![EngineEvent::Left { id }];
        if let Some(aoi) = self.aois.get_mut(&loc.map) {
            events.extend(aoi.leave(id).into_iter().map(EngineEvent::Aoi));
        }
        self.facing.remove(&id);
        self.speed.forget(id);
        self.mutes.remove(&id);
        self.combat.remove(&id);
        self.equips.remove(&id);
        // item_owners 生命周期与 instances 一致：离场时背包实例仍保留，归属记录同步保留。
        self.social.on_leave(id);
        events
    }

    /// 聊天：禁言判定→过滤后按频道计算收件人（P2-T07/P3-T02）。
    fn chat(
        &mut self,
        from: EntityId,
        channel: ChatChannel,
        text: &str,
        target: Option<EntityId>,
        now_ms: u64,
    ) -> Vec<EngineEvent> {
        let Some(loc) = self.entities.get(&from).cloned() else {
            return vec![EngineEvent::ChatRejected {
                id: from,
                reason: "not-in-world",
            }];
        };
        if self.mutes.get(&from).is_some_and(|&until| until > now_ms) {
            return vec![EngineEvent::ChatRejected {
                id: from,
                reason: "muted",
            }];
        }
        if text.is_empty() || text.chars().count() > 200 {
            return vec![EngineEvent::ChatRejected {
                id: from,
                reason: "bad-chat-length",
            }];
        }
        let mut recipients = std::collections::HashSet::new();
        match channel {
            ChatChannel::Say => {
                recipients.insert(from);
                if let Some(aoi) = self.aois.get(&loc.map) {
                    recipients.extend(aoi.visible(from).iter().copied());
                }
            }
            ChatChannel::Whisper => {
                let Some(t) = target else {
                    return vec![EngineEvent::ChatRejected {
                        id: from,
                        reason: "whisper-no-target",
                    }];
                };
                if !self.entities.contains_key(&t) {
                    return vec![EngineEvent::ChatRejected {
                        id: from,
                        reason: "whisper-target-offline",
                    }];
                }
                recipients.insert(from);
                recipients.insert(t);
            }
            ChatChannel::Shout => {
                recipients.extend(
                    self.entities
                        .iter()
                        .filter(|(_, l)| l.map == loc.map)
                        .map(|(&id, _)| id),
                );
            }
        }
        vec![EngineEvent::Chat(ChatDelivery {
            from,
            channel,
            text: self.words.filter(text),
            recipients,
        })]
    }

    /// 带速度检测的移动（P2-T06）。
    fn timed_move(
        &mut self,
        id: EntityId,
        dir: Direction,
        kind: MoveKind,
        now_ms: u64,
    ) -> Vec<EngineEvent> {
        let Some(loc) = self.entities.get(&id).cloned() else {
            return vec![EngineEvent::MoveRejected {
                id,
                reason: "not-in-world",
            }];
        };
        match self.speed.check(id, kind, now_ms) {
            Verdict::Ok => {
                self.facing.insert(id, dir);
                self.walk(id, dir)
            }
            Verdict::SendBack => vec![EngineEvent::SpeedSendBack { id, at: loc.at }],
            Verdict::Kick => {
                let mut events = self.leave(id);
                events.push(EngineEvent::Kicked {
                    id,
                    reason: "over-speed",
                });
                events
            }
        }
    }

    fn walk(&mut self, id: EntityId, dir: Direction) -> Vec<EngineEvent> {
        let Some(loc) = self.entities.get(&id).cloned() else {
            return vec![EngineEvent::MoveRejected {
                id,
                reason: "not-in-world",
            }];
        };
        let to = loc.at.step(dir);
        let Some(m) = self.map(&loc.map) else {
            return vec![EngineEvent::MoveRejected {
                id,
                reason: "no-such-map",
            }];
        };
        if !m.walkable(to) {
            return vec![EngineEvent::MoveRejected {
                id,
                reason: "blocked",
            }];
        }
        // 占位判定：目标格已有其他实体则拒绝（P2 简化：同格不可叠站）
        if let Some(aoi) = self.aois.get(&loc.map)
            && aoi.visible(id).iter().any(|&o| aoi.position(o) == Some(to))
        {
            return vec![EngineEvent::MoveRejected {
                id,
                reason: "occupied",
            }];
        }
        let mut events = vec![EngineEvent::Moved {
            id,
            from: loc.at,
            to,
            dir,
        }];
        if let Some(aoi) = self.aois.get_mut(&loc.map) {
            events.extend(aoi.move_to(id, to).into_iter().map(EngineEvent::Aoi));
        }
        self.entities.get_mut(&id).expect("checked above").at = to;
        events
    }
}

/// 消息泵 handle（IO 侧持有，发送 EngineMsg）。
#[derive(Clone)]
pub struct EngineHandle {
    tx: mpsc::Sender<EngineMsg>,
}

impl EngineHandle {
    pub async fn send(&self, msg: EngineMsg) -> Result<(), mpsc::error::SendError<EngineMsg>> {
        self.tx.send(msg).await
    }

    /// 非阻塞投递（供同步网络回调使用；队列满或 actor 退出时返回错误由调用方决定记录/丢弃）。
    pub fn try_send(&self, msg: EngineMsg) -> Result<(), mpsc::error::TrySendError<EngineMsg>> {
        self.tx.try_send(msg)
    }
}

/// 启动 actor：输入 mpsc + 输出 broadcast 式 mpsc（P2 单订阅者；多网关扇出 P3）。
/// 返回 (输入 handle, 输出接收端, task join)。
pub fn spawn(
    engine: Engine,
    input_cap: usize,
    output_cap: usize,
) -> (
    EngineHandle,
    mpsc::Receiver<EngineEvent>,
    tokio::task::JoinHandle<()>,
) {
    let (in_tx, mut in_rx) = mpsc::channel::<EngineMsg>(input_cap);
    let (out_tx, out_rx) = mpsc::channel::<EngineEvent>(output_cap);
    let task = tokio::spawn(async move {
        let mut engine = engine;
        while let Some(msg) = in_rx.recv().await {
            let shutdown = msg == EngineMsg::Shutdown;
            for ev in engine.handle(msg) {
                if out_tx.send(ev).await.is_err() {
                    return; // 订阅者断开
                }
            }
            if shutdown {
                return;
            }
        }
    });
    (EngineHandle { tx: in_tx }, out_rx, task)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine() -> Engine {
        let mut maps = MapSet::default();
        maps.insert(Map::parse("0", "OPENM2MAP 8 8\n........\n........\n..##....\n........\n........\n........\n........\n........\n").unwrap());
        Engine::new(maps)
    }

    /// BK-06：引擎击杀事件分发到插件，Effect 由 take_effects 取走。
    #[test]
    fn kill_event_dispatches_to_plugin() {
        use crate::mob::{MobTemplate, MonGenRule};
        use openm2_plugin_sdk::SUB_KILL;
        use openm2_script::{Effect, PluginLimits, PluginRegistry};
        let wat = format!(
            r#"
            (module
              (import "openm2" "add_gold" (func $add_gold (param i64)))
              (memory (export "memory") 1)
              (global $bump (mut i32) (i32.const 4096))
              (func (export "openm2_abi_version") (result i32) i32.const 1)
              (func (export "openm2_subscriptions") (result i32) i32.const {sub})
              (func (export "openm2_alloc") (param i32) (result i32)
                (local $p i32)
                global.get $bump local.set $p
                global.get $bump local.get 0 i32.add global.set $bump
                local.get $p)
              (func (export "openm2_on_event") (param i32 i32 i32) (result i32)
                i64.const 50 call $add_gold
                i32.const 1))
        "#,
            sub = SUB_KILL
        );
        let wasm = wat::parse_str(&wat).unwrap();
        let mut reg = PluginRegistry::new(PluginLimits::default());
        reg.load("kill-bonus", &wasm).unwrap();
        let mut e = engine().with_plugins(reg);
        let id = e.alloc_entity();
        e.handle(EngineMsg::Enter {
            id,
            map: "0".into(),
            at: MapPoint::new(1, 1),
        });
        e.mobs_mut().add_rule(MonGenRule {
            map: "0".into(),
            center: MapPoint::new(6, 6),
            radius: 0,
            count: 1,
            respawn_ticks: 3,
            template: MobTemplate {
                name: "稻草人".into(),
                hp: 20,
                damage: 3,
                aggressive: false,
                aggro_radius: 0,
                patrol_radius: 0,
                move_every: 100,
            },
        });
        let ev = e.handle(EngineMsg::Tick { seq: 1 });
        let mob = ev
            .iter()
            .find_map(|x| match x {
                EngineEvent::Mob(MobEvent::Spawned { mob, .. }) => Some(*mob),
                _ => None,
            })
            .expect("Tick 应刷出怪物");
        // 未击杀：无插件 Effect
        e.handle(EngineMsg::MobHit {
            id,
            mob,
            damage: 10,
        });
        assert!(e.take_effects().is_empty());
        // 击杀：插件收到 EVENT_KILL 并产生 AddGold(50)
        e.handle(EngineMsg::MobHit {
            id,
            mob,
            damage: 15,
        });
        assert_eq!(e.take_effects(), vec![Effect::AddGold(50)]);
        // 取走后清空
        assert!(e.take_effects().is_empty());
    }

    /// P4-T04 击杀流程：Tick 刷怪 → MobHit 击杀 → Died → 重生。
    #[test]
    fn mob_kill_flow_via_engine() {
        use crate::mob::{MobTemplate, MonGenRule};
        let mut e = engine();
        let id = e.alloc_entity();
        e.handle(EngineMsg::Enter {
            id,
            map: "0".into(),
            at: MapPoint::new(1, 1),
        });
        e.mobs_mut().add_rule(MonGenRule {
            map: "0".into(),
            center: MapPoint::new(6, 6),
            radius: 0,
            count: 1,
            respawn_ticks: 3,
            template: MobTemplate {
                name: "稻草人".into(),
                hp: 20,
                damage: 3,
                aggressive: false,
                aggro_radius: 0,
                patrol_radius: 0,
                move_every: 100,
            },
        });
        let ev = e.handle(EngineMsg::Tick { seq: 1 });
        let mob = ev
            .iter()
            .find_map(|x| match x {
                EngineEvent::Mob(MobEvent::Spawned { mob, .. }) => Some(*mob),
                _ => None,
            })
            .expect("Tick 应刷出怪物");
        // 未死：无 Died
        let ev = e.handle(EngineMsg::MobHit {
            id,
            mob,
            damage: 10,
        });
        assert!(ev.is_empty());
        // 击杀
        let ev = e.handle(EngineMsg::MobHit {
            id,
            mob,
            damage: 15,
        });
        assert_eq!(
            ev,
            vec![EngineEvent::Mob(MobEvent::Died {
                mob,
                killer: Some(id)
            })]
        );
        assert_eq!(e.mobs().alive_count(), 0);
        // 3 tick 后重生（ticks 从 1 起，死亡时 ticks=1，respawn_at=4）
        e.handle(EngineMsg::Tick { seq: 2 });
        e.handle(EngineMsg::Tick { seq: 3 });
        let ev = e.handle(EngineMsg::Tick { seq: 4 });
        assert!(
            ev.iter().any(
                |x| matches!(x, EngineEvent::Mob(MobEvent::Spawned { mob: m, .. }) if *m == mob)
            )
        );
        assert_eq!(e.mobs().alive_count(), 1);
        // 不在世界的玩家不能攻击
        let ev = e.handle(EngineMsg::MobHit {
            id: EntityId(999),
            mob,
            damage: 1,
        });
        assert_eq!(
            ev,
            vec![EngineEvent::MoveRejected {
                id: EntityId(999),
                reason: "not-in-world"
            }]
        );
    }

    #[test]
    fn enter_walk_leave_flow() {
        let mut e = engine();
        let id = e.alloc_entity();
        let ev = e.handle(EngineMsg::Enter {
            id,
            map: "0".into(),
            at: MapPoint::new(0, 0),
        });
        assert!(ev.contains(&EngineEvent::Entered {
            id,
            map: "0".into(),
            at: MapPoint::new(0, 0)
        }));
        assert_eq!(e.entity_count(), 1);
        let ev = e.handle(EngineMsg::Walk {
            id,
            dir: Direction::Right,
        });
        assert!(ev.contains(&EngineEvent::Moved {
            id,
            from: MapPoint::new(0, 0),
            to: MapPoint::new(1, 0),
            dir: Direction::Right
        }));
        assert_eq!(e.position(id), Some(MapPoint::new(1, 0)));
        let ev = e.handle(EngineMsg::Leave { id });
        assert_eq!(ev, vec![EngineEvent::Left { id }]);
        assert_eq!(e.entity_count(), 0);
    }

    #[test]
    fn walk_rejections() {
        let mut e = engine();
        let id = e.alloc_entity();
        // 未进图
        assert_eq!(
            e.handle(EngineMsg::Walk {
                id,
                dir: Direction::Up
            }),
            vec![EngineEvent::MoveRejected {
                id,
                reason: "not-in-world"
            }]
        );
        e.handle(EngineMsg::Enter {
            id,
            map: "0".into(),
            at: MapPoint::new(0, 0),
        });
        // 越界
        assert_eq!(
            e.handle(EngineMsg::Walk {
                id,
                dir: Direction::Left
            }),
            vec![EngineEvent::MoveRejected {
                id,
                reason: "blocked"
            }]
        );
        // 阻挡格 (2,2)：从 (1,2) 向右
        e.handle(EngineMsg::Walk {
            id,
            dir: Direction::Down,
        });
        e.handle(EngineMsg::Walk {
            id,
            dir: Direction::Down,
        });
        e.handle(EngineMsg::Walk {
            id,
            dir: Direction::Right,
        });
        assert_eq!(e.position(id), Some(MapPoint::new(1, 2)));
        assert_eq!(
            e.handle(EngineMsg::Walk {
                id,
                dir: Direction::Right
            }),
            vec![EngineEvent::MoveRejected {
                id,
                reason: "blocked"
            }]
        );
        // 不存在的地图 / 阻挡出生点 / 重复进图
        let id2 = e.alloc_entity();
        assert_eq!(
            e.handle(EngineMsg::Enter {
                id: id2,
                map: "999".into(),
                at: MapPoint::new(0, 0)
            }),
            vec![EngineEvent::MoveRejected {
                id: id2,
                reason: "no-such-map"
            }]
        );
        assert_eq!(
            e.handle(EngineMsg::Enter {
                id: id2,
                map: "0".into(),
                at: MapPoint::new(2, 2)
            }),
            vec![EngineEvent::MoveRejected {
                id: id2,
                reason: "blocked-spawn"
            }]
        );
        assert_eq!(
            e.handle(EngineMsg::Enter {
                id,
                map: "0".into(),
                at: MapPoint::new(5, 5)
            }),
            vec![EngineEvent::MoveRejected {
                id,
                reason: "already-in-world"
            }]
        );
    }

    #[test]
    fn occupied_tile_rejected_and_aoi_events() {
        let mut e = engine();
        let a = e.alloc_entity();
        let b = e.alloc_entity();
        e.handle(EngineMsg::Enter {
            id: a,
            map: "0".into(),
            at: MapPoint::new(3, 3),
        });
        let ev = e.handle(EngineMsg::Enter {
            id: b,
            map: "0".into(),
            at: MapPoint::new(4, 3),
        });
        // 互相可见
        assert!(ev.contains(&EngineEvent::Aoi(AoiEvent::Appear {
            watcher: a,
            target: b
        })));
        assert!(ev.contains(&EngineEvent::Aoi(AoiEvent::Appear {
            watcher: b,
            target: a
        })));
        // a 向右撞 b 所在格
        assert_eq!(
            e.handle(EngineMsg::Walk {
                id: a,
                dir: Direction::Right
            }),
            vec![EngineEvent::MoveRejected {
                id: a,
                reason: "occupied"
            }]
        );
        // b 离开 → a 收到消失
        let ev = e.handle(EngineMsg::Leave { id: b });
        assert!(ev.contains(&EngineEvent::Aoi(AoiEvent::Disappear {
            watcher: a,
            target: b
        })));
    }

    #[test]
    fn tick_counts() {
        let mut e = engine();
        assert_eq!(
            e.handle(EngineMsg::Tick { seq: 7 }),
            vec![EngineEvent::Ticked { seq: 7 }]
        );
        assert_eq!(e.ticks(), 1);
    }

    #[test]
    fn timed_move_run_and_turn() {
        let mut e = engine().with_speed_policy(SpeedDetector::new(600, 250, 3));
        let id = e.alloc_entity();
        e.handle(EngineMsg::Enter {
            id,
            map: "0".into(),
            at: MapPoint::new(0, 0),
        });
        // 跑步节奏 250ms 合规
        let ev = e.handle(EngineMsg::Move {
            id,
            dir: Direction::Right,
            kind: MoveKind::Run,
            now_ms: 0,
        });
        assert!(ev.contains(&EngineEvent::Moved {
            id,
            from: MapPoint::new(0, 0),
            to: MapPoint::new(1, 0),
            dir: Direction::Right
        }));
        assert_eq!(e.facing(id), Some(Direction::Right));
        let ev = e.handle(EngineMsg::Move {
            id,
            dir: Direction::Down,
            kind: MoveKind::Run,
            now_ms: 250,
        });
        assert!(ev.iter().any(|ev| matches!(ev, EngineEvent::Moved { .. })));
        // 转向：原地不动
        let ev = e.handle(EngineMsg::Turn {
            id,
            dir: Direction::Up,
        });
        assert_eq!(
            ev,
            vec![EngineEvent::Turned {
                id,
                dir: Direction::Up
            }]
        );
        assert_eq!(e.facing(id), Some(Direction::Up));
        assert_eq!(e.position(id), Some(MapPoint::new(1, 1)));
        // 未进图实体转向被拒
        let ghost = e.alloc_entity();
        assert_eq!(
            e.handle(EngineMsg::Turn {
                id: ghost,
                dir: Direction::Up
            }),
            vec![EngineEvent::MoveRejected {
                id: ghost,
                reason: "not-in-world"
            }]
        );
    }

    #[test]
    fn overspeed_sendback_then_kick() {
        let mut e = engine().with_speed_policy(SpeedDetector::new(600, 250, 3));
        let id = e.alloc_entity();
        e.handle(EngineMsg::Enter {
            id,
            map: "0".into(),
            at: MapPoint::new(0, 0),
        });
        e.handle(EngineMsg::Move {
            id,
            dir: Direction::Right,
            kind: MoveKind::Walk,
            now_ms: 0,
        });
        // 超速 → SendBack，位置不变
        let ev = e.handle(EngineMsg::Move {
            id,
            dir: Direction::Down,
            kind: MoveKind::Walk,
            now_ms: 100,
        });
        assert_eq!(
            ev,
            vec![EngineEvent::SpeedSendBack {
                id,
                at: MapPoint::new(1, 0)
            }]
        );
        assert_eq!(e.position(id), Some(MapPoint::new(1, 0)));
        // 连续超速累计到阈值 → 踢线并移除实体
        e.handle(EngineMsg::Move {
            id,
            dir: Direction::Down,
            kind: MoveKind::Walk,
            now_ms: 200,
        });
        let ev = e.handle(EngineMsg::Move {
            id,
            dir: Direction::Down,
            kind: MoveKind::Walk,
            now_ms: 300,
        });
        assert!(ev.contains(&EngineEvent::Kicked {
            id,
            reason: "over-speed"
        }));
        assert!(ev.contains(&EngineEvent::Left { id }));
        assert_eq!(e.entity_count(), 0);
        assert_eq!(e.facing(id), None);
    }

    #[test]
    fn chat_channels_and_filter() {
        use crate::chat::{ChatChannel, WordFilter};
        // 视野半径 12：需大地图才能构造「同图但不可见」的第三方
        let rows = ".".repeat(40);
        let text = format!("OPENM2MAP 40 40\n{}\n", vec![rows; 40].join("\n"));
        let mut maps = MapSet::default();
        maps.insert(Map::parse("0", &text).unwrap());
        let mut e = Engine::new(maps).with_word_filter(WordFilter::from_list("badword"));
        let a = e.alloc_entity();
        let b = e.alloc_entity();
        let far = e.alloc_entity();
        for (id, at) in [
            (a, MapPoint::new(0, 0)),
            (b, MapPoint::new(1, 0)),
            (far, MapPoint::new(30, 30)),
        ] {
            e.handle(EngineMsg::Enter {
                id,
                map: "0".into(),
                at,
            });
        }
        // Say：视野内 a/b 收到，far 收不到；敏感词被过滤
        let ev = e.handle(EngineMsg::Chat {
            from: a,
            channel: ChatChannel::Say,
            text: "hello BadWord".into(),
            target: None,
            now_ms: 0,
        });
        let EngineEvent::Chat(d) = &ev[0] else {
            panic!("expected chat")
        };
        assert_eq!(d.text, "hello *******");
        assert!(d.recipients.contains(&a) && d.recipients.contains(&b));
        assert!(!d.recipients.contains(&far));
        // Whisper：仅双方
        let ev = e.handle(EngineMsg::Chat {
            from: a,
            channel: ChatChannel::Whisper,
            text: "psst".into(),
            target: Some(far),
            now_ms: 0,
        });
        let EngineEvent::Chat(d) = &ev[0] else {
            panic!("expected chat")
        };
        assert_eq!(d.recipients.len(), 2);
        assert!(d.recipients.contains(&far));
        // Shout：全图
        let ev = e.handle(EngineMsg::Chat {
            from: a,
            channel: ChatChannel::Shout,
            text: "yo".into(),
            target: None,
            now_ms: 0,
        });
        let EngineEvent::Chat(d) = &ev[0] else {
            panic!("expected chat")
        };
        assert_eq!(d.recipients.len(), 3);
        // 拒绝分支：无目标私聊 / 空文本 / 未进图
        assert!(matches!(
            e.handle(EngineMsg::Chat {
                from: a,
                channel: ChatChannel::Whisper,
                text: "x".into(),
                target: None,
                now_ms: 0,
            })[0],
            EngineEvent::ChatRejected {
                reason: "whisper-no-target",
                ..
            }
        ));
        assert!(matches!(
            e.handle(EngineMsg::Chat {
                from: a,
                channel: ChatChannel::Say,
                text: "".into(),
                target: None,
                now_ms: 0,
            })[0],
            EngineEvent::ChatRejected {
                reason: "bad-chat-length",
                ..
            }
        ));
        let ghost = e.alloc_entity();
        assert!(matches!(
            e.handle(EngineMsg::Chat {
                from: ghost,
                channel: ChatChannel::Say,
                text: "x".into(),
                target: None,
                now_ms: 0,
            })[0],
            EngineEvent::ChatRejected {
                reason: "not-in-world",
                ..
            }
        ));
    }

    #[test]
    fn mute_blocks_chat_until_expiry_and_leave_clears() {
        let mut e = engine();
        let a = e.alloc_entity();
        e.handle(EngineMsg::Enter {
            id: a,
            map: "0".into(),
            at: MapPoint::new(0, 0),
        });
        // 禁言到 10_000ms：期内聊天被拒（reason=muted）
        e.handle(EngineMsg::SetMute {
            id: a,
            until_ms: 10_000,
        });
        assert!(matches!(
            e.handle(EngineMsg::Chat {
                from: a,
                channel: ChatChannel::Say,
                text: "hi".into(),
                target: None,
                now_ms: 9_999,
            })[0],
            EngineEvent::ChatRejected {
                reason: "muted",
                ..
            }
        ));
        // 到期放行（边界：until == now 不算禁言）
        assert!(matches!(
            e.handle(EngineMsg::Chat {
                from: a,
                channel: ChatChannel::Say,
                text: "hi".into(),
                target: None,
                now_ms: 10_000,
            })[0],
            EngineEvent::Chat(_)
        ));
        // 解除禁言（until_ms=0）
        e.handle(EngineMsg::SetMute {
            id: a,
            until_ms: 50_000,
        });
        e.handle(EngineMsg::SetMute { id: a, until_ms: 0 });
        assert!(matches!(
            e.handle(EngineMsg::Chat {
                from: a,
                channel: ChatChannel::Say,
                text: "hi".into(),
                target: None,
                now_ms: 20_000,
            })[0],
            EngineEvent::Chat(_)
        ));
        // 离图清除禁言状态：重新进图后可聊
        e.handle(EngineMsg::SetMute {
            id: a,
            until_ms: 99_000,
        });
        e.handle(EngineMsg::Leave { id: a });
        e.handle(EngineMsg::Enter {
            id: a,
            map: "0".into(),
            at: MapPoint::new(0, 0),
        });
        assert!(matches!(
            e.handle(EngineMsg::Chat {
                from: a,
                channel: ChatChannel::Say,
                text: "back".into(),
                target: None,
                now_ms: 30_000,
            })[0],
            EngineEvent::Chat(_)
        ));
    }

    #[tokio::test]
    async fn actor_pump_end_to_end() {
        let mut e = engine();
        let id = e.alloc_entity();
        let (h, mut out, task) = spawn(e, 16, 64);
        h.send(EngineMsg::Enter {
            id,
            map: "0".into(),
            at: MapPoint::new(0, 0),
        })
        .await
        .unwrap();
        h.send(EngineMsg::Walk {
            id,
            dir: Direction::Down,
        })
        .await
        .unwrap();
        h.send(EngineMsg::Tick { seq: 1 }).await.unwrap();
        h.send(EngineMsg::Shutdown).await.unwrap();
        let mut got = Vec::new();
        while let Some(ev) = out.recv().await {
            got.push(ev);
        }
        task.await.unwrap();
        assert!(got.contains(&EngineEvent::Entered {
            id,
            map: "0".into(),
            at: MapPoint::new(0, 0)
        }));
        assert!(got.contains(&EngineEvent::Moved {
            id,
            from: MapPoint::new(0, 0),
            to: MapPoint::new(0, 1),
            dir: Direction::Down
        }));
        assert!(got.contains(&EngineEvent::Ticked { seq: 1 }));
    }

    /// P5-T02/T03 验收：Attack 裁决 → 击杀掉落 → 归属保护 → 拾取。
    #[test]
    fn attack_drop_pickup_flow() {
        use crate::combat::{AttrRange, CombatAttrs, CombatConfig};
        use crate::item::DropRule;
        use crate::mob::{MobTemplate, MonGenRule};
        let mut e = engine().with_combat(42, CombatConfig::default());
        let id = e.alloc_entity();
        let other = e.alloc_entity();
        e.handle(EngineMsg::Enter {
            id,
            map: "0".into(),
            at: MapPoint::new(1, 1),
        });
        e.handle(EngineMsg::Enter {
            id: other,
            map: "0".into(),
            at: MapPoint::new(3, 3),
        });
        e.handle(EngineMsg::SetCombat {
            id,
            attrs: CombatAttrs {
                level: 20,
                dc: AttrRange::new(10, 30),
                hit: 50,
                ..Default::default()
            },
            hp: 100,
            mp: 100,
        });
        e.mobs_mut().add_rule(MonGenRule {
            map: "0".into(),
            center: MapPoint::new(6, 6),
            radius: 0,
            count: 2,
            respawn_ticks: 100,
            template: MobTemplate {
                name: "Scarecrow".into(),
                hp: 20,
                damage: 0,
                aggressive: false,
                aggro_radius: 0,
                patrol_radius: 0,
                move_every: 100,
            },
        });
        e.drops_mut().push(DropRule {
            monster: "Scarecrow".into(),
            std_idx: 7,
            chance_n: 1,
            count: 1,
        });
        let ev = e.handle(EngineMsg::Tick { seq: 1 });
        let mobs: Vec<MobId> = ev
            .iter()
            .filter_map(|x| match x {
                EngineEvent::Mob(MobEvent::Spawned { mob, .. }) => Some(*mob),
                _ => None,
            })
            .collect();
        assert_eq!(mobs.len(), 2);

        // 击杀第一只：Struck + Died + GroundSpawned 同批
        let mut g1 = None;
        for _ in 0..50 {
            let ev = e.handle(EngineMsg::Attack { id, mob: mobs[0] });
            assert!(ev.iter().any(|x| matches!(x, EngineEvent::Struck { .. })));
            if let Some(g) = ev.iter().find_map(|x| match x {
                EngineEvent::GroundSpawned { ground, .. } => Some(*ground),
                _ => None,
            }) {
                assert!(
                    ev.iter()
                        .any(|x| matches!(x, EngineEvent::Mob(MobEvent::Died { .. })))
                );
                g1 = Some(g);
                break;
            }
        }
        let g1 = g1.expect("N=1 必掉落");
        // 击杀者保护期内可拾
        let ev = e.handle(EngineMsg::PickUp {
            id,
            ground: g1,
            now_ms: e.ticks(),
        });
        assert!(matches!(
            ev[0],
            EngineEvent::PickedUp {
                std_idx: 7,
                count: 1,
                ..
            }
        ));
        // 已拾走的再拾 → ground-gone
        let ev = e.handle(EngineMsg::PickUp {
            id,
            ground: g1,
            now_ms: e.ticks(),
        });
        assert_eq!(
            ev,
            vec![EngineEvent::MoveRejected {
                id,
                reason: "ground-gone"
            }]
        );

        // 击杀第二只：他人保护期内被拒，归属者可拾
        let mut g2 = None;
        for _ in 0..50 {
            let ev = e.handle(EngineMsg::Attack { id, mob: mobs[1] });
            if let Some(g) = ev.iter().find_map(|x| match x {
                EngineEvent::GroundSpawned { ground, .. } => Some(*ground),
                _ => None,
            }) {
                g2 = Some(g);
                break;
            }
        }
        let g2 = g2.expect("第二只也应掉落");
        let ev = e.handle(EngineMsg::PickUp {
            id: other,
            ground: g2,
            now_ms: e.ticks(),
        });
        assert_eq!(
            ev,
            vec![EngineEvent::MoveRejected {
                id: other,
                reason: "ground-protected"
            }]
        );
        let ev = e.handle(EngineMsg::PickUp {
            id,
            ground: g2,
            now_ms: e.ticks(),
        });
        assert!(matches!(ev[0], EngineEvent::PickedUp { .. }));
        // 死亡怪不可再攻击
        let ev = e.handle(EngineMsg::Attack { id, mob: mobs[0] });
        assert_eq!(
            ev,
            vec![EngineEvent::MoveRejected {
                id,
                reason: "no-such-mob"
            }]
        );
    }

    /// P5-T02 验收：魔法盾开启 → 怪物攻击盾吸收 → 治疗 → MP 耗尽拒绝。
    #[test]
    fn spell_shield_heal_flow() {
        use crate::combat::{CombatAttrs, CombatConfig};
        use crate::mob::{MobTemplate, MonGenRule};
        let mut e = engine().with_combat(7, CombatConfig::default());
        let id = e.alloc_entity();
        e.handle(EngineMsg::Enter {
            id,
            map: "0".into(),
            at: MapPoint::new(1, 1),
        });
        e.handle(EngineMsg::SetCombat {
            id,
            attrs: CombatAttrs {
                level: 10,
                ..Default::default()
            },
            hp: 100,
            mp: 100,
        });
        // 魔法盾（id 9，level 0 → 盾 60，MP -20）
        let ev = e.handle(EngineMsg::Spell {
            id,
            magic_id: 9,
            level: 0,
            mob: None,
        });
        assert_eq!(ev, vec![EngineEvent::ShieldOn { id, shield: 60 }]);
        assert_eq!(e.combat_state(id).unwrap().1, 80);
        // 主动怪贴身攻击 → 盾吸收 6，HP 扣 4
        e.mobs_mut().add_rule(MonGenRule {
            map: "0".into(),
            center: MapPoint::new(1, 1),
            radius: 0,
            count: 1,
            respawn_ticks: 100,
            template: MobTemplate {
                name: "Wolf".into(),
                hp: 50,
                damage: 10,
                aggressive: true,
                aggro_radius: 1,
                patrol_radius: 0,
                move_every: 1,
            },
        });
        let ev = e.handle(EngineMsg::Tick { seq: 1 });
        let ss = ev
            .iter()
            .find_map(|x| match x {
                EngineEvent::ShieldStruck {
                    absorbed,
                    hp_dmg,
                    shield_left,
                    ..
                } => Some((*absorbed, *hp_dmg, *shield_left)),
                _ => None,
            })
            .expect("应有盾吸收事件");
        assert_eq!(ss, (6, 4, 54));
        assert_eq!(e.combat_state(id).unwrap().0, 96);
        // 治疗（id 7，level 0，SC=0 → +10，封顶 100）
        let ev = e.handle(EngineMsg::Spell {
            id,
            magic_id: 7,
            level: 0,
            mob: None,
        });
        assert!(matches!(ev[0], EngineEvent::Healed { amount: 10, .. }));
        assert_eq!(e.combat_state(id).unwrap().0, 100);
        // MP 耗尽
        e.handle(EngineMsg::SetCombat {
            id,
            attrs: CombatAttrs::default(),
            hp: 50,
            mp: 0,
        });
        let ev = e.handle(EngineMsg::Spell {
            id,
            magic_id: 1,
            level: 0,
            mob: None,
        });
        assert_eq!(
            ev,
            vec![EngineEvent::MoveRejected {
                id,
                reason: "no-mp"
            }]
        );
        // 未知魔法
        let ev = e.handle(EngineMsg::Spell {
            id,
            magic_id: 999,
            level: 0,
            mob: None,
        });
        assert_eq!(
            ev,
            vec![EngineEvent::MoveRejected {
                id,
                reason: "unknown-magic"
            }]
        );
    }

    /// P5-T03 验收：穿戴等级/槽位校验 → 卸下 → 空槽拒绝。
    #[test]
    fn equip_takeoff_flow() {
        use crate::combat::{AttrRange, CombatAttrs};
        use crate::item::{EquipAttrs, EquipDef, make_instance};
        use openm2_core::item::StdItem;
        let mut e = engine();
        let id = e.alloc_entity();
        e.handle(EngineMsg::Enter {
            id,
            map: "0".into(),
            at: MapPoint::new(1, 1),
        });
        let std = StdItem {
            std_idx: 1,
            name: "Sword".into(),
            weight: 7,
            dura_max: 5000,
            stackable: false,
            overlap: 1,
        };
        e.instances_mut()
            .insert(100, make_instance(100, &std, 1).unwrap());
        e.equip_defs_mut().insert(
            1,
            EquipDef {
                std_idx: 1,
                slot: 1,
                need_level: 10,
                attrs: EquipAttrs {
                    dc: AttrRange::new(5, 12),
                    ..Default::default()
                },
            },
        );
        e.handle(EngineMsg::SetCombat {
            id,
            attrs: CombatAttrs {
                level: 5,
                ..Default::default()
            },
            hp: 100,
            mp: 100,
        });
        let ev = e.handle(EngineMsg::Equip { id, instance: 100 });
        assert_eq!(
            ev,
            vec![EngineEvent::MoveRejected {
                id,
                reason: "level-too-low"
            }]
        );
        e.handle(EngineMsg::SetCombat {
            id,
            attrs: CombatAttrs {
                level: 10,
                ..Default::default()
            },
            hp: 100,
            mp: 100,
        });
        let ev = e.handle(EngineMsg::Equip { id, instance: 100 });
        assert_eq!(
            ev,
            vec![EngineEvent::Equipped {
                id,
                slot: 1,
                instance: 100
            }]
        );
        let ev = e.handle(EngineMsg::Equip { id, instance: 100 });
        assert_eq!(
            ev,
            vec![EngineEvent::MoveRejected {
                id,
                reason: "slot-occupied"
            }]
        );
        let ev = e.handle(EngineMsg::TakeOff { id, slot: 1 });
        assert_eq!(
            ev,
            vec![EngineEvent::TakenOff {
                id,
                slot: 1,
                instance: 100
            }]
        );
        let ev = e.handle(EngineMsg::TakeOff { id, slot: 1 });
        assert_eq!(
            ev,
            vec![EngineEvent::MoveRejected {
                id,
                reason: "slot-empty"
            }]
        );
        let ev = e.handle(EngineMsg::Equip { id, instance: 999 });
        assert_eq!(
            ev,
            vec![EngineEvent::MoveRejected {
                id,
                reason: "no-such-instance"
            }]
        );
    }

    /// P5-T04 验收：engine Leave → 社交清理（队长移交/收摊/金币账本移除）。
    #[test]
    fn social_leave_cleanup_via_engine() {
        use crate::social::StallEntry;
        let mut e = engine();
        let a = e.alloc_entity();
        let b = e.alloc_entity();
        e.handle(EngineMsg::Enter {
            id: a,
            map: "0".into(),
            at: MapPoint::new(1, 1),
        });
        e.handle(EngineMsg::Enter {
            id: b,
            map: "0".into(),
            at: MapPoint::new(3, 3),
        });
        let s = e.social_mut();
        s.group_create(a).unwrap();
        s.group_invite(a, b).unwrap();
        s.set_gold(a, 500);
        s.stall_open(
            a,
            "0",
            MapPoint::new(1, 1),
            "t",
            vec![StallEntry {
                instance: 1,
                count: 1,
                price: 10,
            }],
        )
        .unwrap();
        s.friend_add("a", "b").unwrap();
        e.handle(EngineMsg::Leave { id: a });
        assert!(e.social().stall_of(a).is_none());
        assert_eq!(e.social().gold(a), 0);
        assert!(e.social().is_leader(b));
        assert!(e.social().is_friend("a", "b")); // 持久关系不受掉线影响
    }

    /// P6-T10 基准探针：100 实体单 actor（走/聊天/Tick 混合负载）。
    /// 目的=为「地图分片是否必要」提供数据；上限宽松（防 CI 抖动），
    /// 实测吞吐经 eprintln 输出，决策记录见 docs/adr/0004。
    #[test]
    fn bench_single_actor_100_entities() {
        use crate::chat::ChatChannel;
        // 64×64 全开阔图
        let rows = "................................................................";
        let mut src = String::from("OPENM2MAP 64 64\n");
        for _ in 0..64 {
            src.push_str(rows);
            src.push('\n');
        }
        let mut maps = MapSet::default();
        maps.insert(Map::parse("bench", &src).unwrap());
        let mut e = Engine::new(maps);
        let mut ids = Vec::new();
        for i in 0..100u32 {
            let id = e.alloc_entity();
            e.handle(EngineMsg::Enter {
                id,
                map: "bench".into(),
                at: MapPoint::new((i % 10 * 6 + 1) as i32, (i / 10 * 6 + 1) as i32),
            });
            ids.push(id);
        }
        let start = std::time::Instant::now();
        let rounds = 200u64;
        let mut msgs = 0u64;
        for r in 0..rounds {
            for (k, &id) in ids.iter().enumerate() {
                let dir = Direction::ALL[(k + r as usize) % 8];
                e.handle(EngineMsg::Walk { id, dir });
                msgs += 1;
                if k % 10 == 0 {
                    e.handle(EngineMsg::Chat {
                        from: id,
                        channel: ChatChannel::Say,
                        text: "hello bench".into(),
                        target: None,
                        now_ms: r * 1000,
                    });
                    msgs += 1;
                }
            }
            e.handle(EngineMsg::Tick { seq: r + 1 });
            msgs += 1;
        }
        let elapsed = start.elapsed();
        let per_sec = msgs as f64 / elapsed.as_secs_f64().max(1e-9);
        eprintln!(
            "bench_single_actor: {} msgs in {:?} ({:.0} msg/s, 100 entities)",
            msgs, elapsed, per_sec
        );
        // 宽松上限：debug 构建 22k 消息 < 30s（实测远低于此；防 CI 抖动）
        assert!(
            elapsed.as_secs() < 30,
            "single-actor throughput degraded: {elapsed:?}"
        );
        assert_eq!(e.ticks(), rounds);
    }

    #[test]
    fn attack_at_and_pick_up_here_resolve_by_coordinate() {
        let mut maps = MapSet::default();
        maps.insert(
            Map::parse(
                "0",
                "OPENM2MAP 16 16\n................\n................\n................\n................\n................\n................\n................\n................\n................\n................\n................\n................\n................\n................\n................\n................\n",
            )
            .unwrap(),
        );
        let mut e = Engine::new(maps);
        e.mobs_mut().add_rule(crate::mob::MonGenRule {
            map: "0".into(),
            center: MapPoint::new(4, 4),
            radius: 0,
            count: 1,
            respawn_ticks: 1000,
            template: crate::mob::MobTemplate {
                name: "Scarecrow".into(),
                hp: 5000,
                damage: 0,
                aggressive: false,
                aggro_radius: 0,
                patrol_radius: 0,
                move_every: 100,
            },
        });
        e.drops_mut().push(DropRule {
            monster: "Scarecrow".into(),
            std_idx: 7,
            chance_n: 1,
            count: 1,
        });
        let id = e.alloc_entity();
        e.handle(EngineMsg::Enter {
            id,
            map: "0".into(),
            at: MapPoint::new(3, 4),
        });
        e.handle(EngineMsg::Tick { seq: 1 });

        // AttackAt hits the live mob at (4,4) and misses cleanly at empty (9,9).
        let hit_ev = e.handle(EngineMsg::AttackAt { id, x: 4, y: 4 });
        assert!(
            hit_ev
                .iter()
                .any(|x| matches!(x, EngineEvent::Struck { .. }))
        );
        assert_eq!(
            e.handle(EngineMsg::AttackAt { id, x: 9, y: 9 }),
            vec![EngineEvent::MoveRejected {
                id,
                reason: "no-mob-at-pos"
            }]
        );

        // Spawn a ground item directly at the player's position; PickUpHere ignores header coords.
        let gid = e.ground.spawn("0", MapPoint::new(3, 4), 7, 1, 0, e.ticks());
        assert!(gid > 0);
        let wrong_pos = e.handle(EngineMsg::AttackAt { id, x: 15, y: 15 });
        assert!(
            wrong_pos
                .iter()
                .all(|x| !matches!(x, EngineEvent::Struck { .. }))
        );
        let picked = e.handle(EngineMsg::PickUpHere {
            id,
            now_ms: e.ticks(),
        });
        assert!(
            picked
                .iter()
                .any(|x| matches!(x, EngineEvent::PickedUp { id: pid, .. } if *pid == id))
        );
        assert_eq!(
            e.handle(EngineMsg::PickUpHere {
                id,
                now_ms: e.ticks()
            }),
            vec![EngineEvent::MoveRejected {
                id,
                reason: "no-ground-at-pos"
            }]
        );
    }

    #[test]
    fn drop_partial_full_equipped_and_owner_checks() {
        use openm2_core::item::StdItem;
        let mut e = engine();
        let id = e.alloc_entity();
        let other = e.alloc_entity();
        e.handle(EngineMsg::Enter {
            id,
            map: "0".into(),
            at: MapPoint::new(2, 3),
        });
        e.handle(EngineMsg::Enter {
            id: other,
            map: "0".into(),
            at: MapPoint::new(2, 3),
        });
        let std = StdItem {
            std_idx: 42,
            name: "Potion".into(),
            weight: 1,
            dura_max: 0,
            stackable: true,
            overlap: 99,
        };
        e.instances_mut()
            .insert(500, make_instance(500, &std, 10).unwrap());
        e.set_item_owner(500, id);

        // 非归属玩家丢弃被拒
        assert_eq!(
            e.handle(EngineMsg::Drop {
                id: other,
                instance: 500,
                count: 0,
                now_ms: 100,
            }),
            vec![EngineEvent::MoveRejected {
                id: other,
                reason: "not-item-owner"
            }]
        );
        // 部分丢弃 4 个，背包剩 6 个
        assert_eq!(
            e.handle(EngineMsg::Drop {
                id,
                instance: 500,
                count: 4,
                now_ms: 200,
            }),
            vec![EngineEvent::Dropped {
                id,
                instance: 500,
                std_idx: 42,
                count: 4,
            }]
        );
        assert_eq!(e.instances.get(&500).unwrap().count, 6);
        // 已穿戴实例禁止直接丢弃
        e.equip_defs_mut().insert(
            42,
            crate::item::EquipDef {
                std_idx: 42,
                slot: 3,
                need_level: 1,
                attrs: Default::default(),
            },
        );
        // 他人实例不可穿戴（跨人越权保护）
        assert_eq!(
            e.handle(EngineMsg::Equip {
                id: other,
                instance: 500,
            }),
            vec![EngineEvent::MoveRejected {
                id: other,
                reason: "not-item-owner"
            }]
        );
        assert!(matches!(
            e.handle(EngineMsg::Equip { id, instance: 500 })[0],
            EngineEvent::Equipped { .. }
        ));
        assert_eq!(
            e.handle(EngineMsg::Drop {
                id,
                instance: 500,
                count: 0,
                now_ms: 300,
            }),
            vec![EngineEvent::MoveRejected {
                id,
                reason: "item-equipped"
            }]
        );
        assert!(matches!(
            e.handle(EngineMsg::TakeOff { id, slot: 3 })[0],
            EngineEvent::TakenOff { .. }
        ));
        // count=0 整件丢弃剩余 6 个
        assert_eq!(
            e.handle(EngineMsg::Drop {
                id,
                instance: 500,
                count: 0,
                now_ms: 400,
            }),
            vec![EngineEvent::Dropped {
                id,
                instance: 500,
                std_idx: 42,
                count: 6,
            }]
        );
        assert!(!e.instances.contains_key(&500));
        assert!(!e.item_owners.contains_key(&500));
        // item_at 返回同点最小地面句柄：部分丢弃 4 个生成地面句柄 1，整件丢弃 6 个生成句柄 2。
        assert_eq!(e.ground.item_at("0", MapPoint::new(2, 3), 400), Some(1));
    }
}
