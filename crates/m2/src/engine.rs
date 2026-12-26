//! 引擎 actor 消息泵（P2-T04，F6；详细规划 §3.3：单线程 actor，IO 与逻辑分离）。
//!
//! EngineMsg 为引擎唯一入口枚举（对齐 M2 ProcessUserMessage 分支模型的**架构语义**，
//! 分支集合为 OpenM2 自有设计，非翻译反编译代码）。P2-T04 交付：进图/离图/移动/心跳；
//! 选角/聊天/攻击等分支在 T05–T07 扩展。

use std::collections::HashMap;

use openm2_core::{Direction, EntityId, MapPoint};
use tokio::sync::mpsc;

use crate::aoi::{Aoi, AoiEvent};
use crate::chat::{ChatChannel, ChatDelivery, WordFilter};
use crate::map::{Map, MapSet};
use crate::mob::{MobEvent, MobId, MobWorld, PlayerPos};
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
        }
    }

    /// 怪物世界（P4-T04：加载 MonGen 规则）。
    pub fn mobs_mut(&mut self) -> &mut MobWorld {
        &mut self.mobs
    }

    pub fn mobs(&self) -> &MobWorld {
        &self.mobs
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
    pub fn handle(&mut self, msg: EngineMsg) -> Vec<EngineEvent> {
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
            return vec![EngineEvent::MoveRejected {
                id: from,
                reason: "not-in-world",
            }];
        };
        if self.mutes.get(&from).is_some_and(|&until| until > now_ms) {
            return vec![EngineEvent::MoveRejected {
                id: from,
                reason: "muted",
            }];
        }
        if text.is_empty() || text.chars().count() > 200 {
            return vec![EngineEvent::MoveRejected {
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
                    return vec![EngineEvent::MoveRejected {
                        id: from,
                        reason: "whisper-no-target",
                    }];
                };
                if !self.entities.contains_key(&t) {
                    return vec![EngineEvent::MoveRejected {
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
        if let Some(aoi) = self.aois.get(&loc.map) {
            if aoi.visible(id).iter().any(|&o| aoi.position(o) == Some(to)) {
                return vec![EngineEvent::MoveRejected {
                    id,
                    reason: "occupied",
                }];
            }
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
        assert!(ev
            .iter()
            .any(|x| matches!(x, EngineEvent::Mob(MobEvent::Spawned { mob: m, .. }) if *m == mob)));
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
            EngineEvent::MoveRejected {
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
            EngineEvent::MoveRejected {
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
            EngineEvent::MoveRejected {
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
            EngineEvent::MoveRejected {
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
}
