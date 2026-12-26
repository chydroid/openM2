//! bot v2 世界机器人（P2-T09）：进程内驱动 m2 actor 全链路。
//!
//! 流程：建账号 → 建角 → 选角 → 进图 → 移动（合规步频）→ 聊天 → 退出 → 存盘落库。
//! sel/run 线协议（P2-T02）待 REA 证据后补 TCP 版；本模块验证引擎/编排/存盘
//! 在并发负载下的正确性（100 并发无崩溃、事件守恒、落库一致）。

use openm2_core::{AccountId, CharacterId, Direction, EntityId, MapPoint};
use openm2_db::{AccountStore, CharacterStore, NewAccount};
use openm2_m2::{
    spawn, ChatChannel, Engine, EngineEvent, EngineHandle, EngineMsg, Map, MapSet, MoveKind,
    SaveEntry, SaveQueue, SelService,
};

/// 世界压测夹具：内存账号库 + 角色库 + 40×40 开放地图。
pub struct WorldFixture {
    pub chars: CharacterStore,
    pub sel: SelService,
    pub accounts: AccountStore,
}

impl WorldFixture {
    pub async fn new() -> Self {
        let accounts = AccountStore::open_memory().await.unwrap();
        let chars = CharacterStore::from_pool(accounts.pool().clone());
        let sel = SelService::new(chars.clone());
        Self {
            chars,
            sel,
            accounts,
        }
    }

    pub fn engine() -> Engine {
        // 100 bot 各占一行：地图需 40 宽 × 100 高
        let rows = ".".repeat(40);
        let text = format!("OPENM2MAP 40 100\n{}\n", vec![rows; 100].join("\n"));
        let mut maps = MapSet::default();
        maps.insert(Map::parse("0", &text).unwrap());
        Engine::new(maps)
    }

    /// 建账号 + 建角（测试夹具密码为固定测试值）。
    pub async fn seed(&self, i: u32) -> (AccountId, CharacterId) {
        let name = format!("wbot{i:04}");
        let aid = self
            .accounts
            .create(NewAccount {
                name: &name,
                password: "pw-123456",
                quiz1: "",
                answer1: "",
                quiz2: "",
                answer2: "",
                reg_ip: "127.0.0.1",
                reg_time: 1,
            })
            .await
            .unwrap();
        let cid = self
            .sel
            .create(
                aid,
                &format!("Hero{i:04}"),
                (i % 3) as u8,
                (i % 2) as u8,
                0,
                1,
            )
            .await
            .unwrap();
        (aid, cid)
    }
}

/// 单 bot 会话：经 actor handle 驱动全链路，返回 (entity, 最终位置)。
pub async fn run_world_bot(
    h: &EngineHandle,
    sel: &SelService,
    aid: AccountId,
    cid: CharacterId,
    entity: EntityId,
    lane: i32,
) -> MapPoint {
    // 选角 → 进图（每 bot 独占一行，避免占位冲突）
    let s = sel.select(aid, cid, entity).await.unwrap();
    h.send(EngineMsg::Enter {
        id: entity,
        map: s.character.map.clone(),
        at: MapPoint::new(0, lane),
    })
    .await
    .unwrap();
    // 移动：合规步频（now_ms 递增 600ms），向右 5 步
    let mut at = MapPoint::new(0, lane);
    for step in 0..5u64 {
        h.send(EngineMsg::Move {
            id: entity,
            dir: Direction::Right,
            kind: MoveKind::Walk,
            now_ms: step * 600,
        })
        .await
        .unwrap();
        at = at.step(Direction::Right);
    }
    // 聊天：Say + Shout
    h.send(EngineMsg::Chat {
        from: entity,
        channel: ChatChannel::Say,
        text: format!("hello from {entity:?}"),
        target: None,
        now_ms: 10_000,
    })
    .await
    .unwrap();
    h.send(EngineMsg::Chat {
        from: entity,
        channel: ChatChannel::Shout,
        text: "world shout".into(),
        target: None,
        now_ms: 10_001,
    })
    .await
    .unwrap();
    // 退出
    h.send(EngineMsg::Leave { id: entity }).await.unwrap();
    at
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::time::Duration;

    /// P2-T09 验收：100 并发世界会话无崩溃；事件守恒；退出后存盘落库一致。
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn hundred_world_bots_full_flow() {
        let fx = WorldFixture::new().await;
        let mut seeds = Vec::new();
        for i in 0..100u32 {
            seeds.push(fx.seed(i).await);
        }
        let (h, mut out, task) = spawn(WorldFixture::engine(), 4096, 65536);
        // 事件收集器：统计 Entered/Moved/Chat/Left
        let drainer = tokio::spawn(async move {
            let mut counts: HashMap<&'static str, usize> = HashMap::new();
            while let Some(ev) = out.recv().await {
                let k = match ev {
                    EngineEvent::Entered { .. } => "entered",
                    EngineEvent::Moved { .. } => "moved",
                    EngineEvent::Chat(_) => "chat",
                    EngineEvent::Left { .. } => "left",
                    EngineEvent::Aoi(_) => "aoi",
                    _ => "other",
                };
                *counts.entry(k).or_insert(0) += 1;
            }
            counts
        });
        let mut bots = Vec::new();
        for (i, (aid, cid)) in seeds.iter().copied().enumerate() {
            let h = h.clone();
            let sel = SelService::new(fx.chars.clone());
            bots.push(tokio::spawn(async move {
                let entity = EntityId(i as u64 + 1);
                let at = run_world_bot(&h, &sel, aid, cid, entity, i as i32).await;
                (cid, entity, at)
            }));
        }
        let mut results = Vec::new();
        for b in bots {
            results.push(b.await.unwrap());
        }
        h.send(EngineMsg::Shutdown).await.unwrap();
        task.await.unwrap();
        let counts = drainer.await.unwrap();
        // 事件守恒：100 进图 / 500 移动 / 200 聊天 / 100 离图
        assert_eq!(counts.get("entered"), Some(&100));
        assert_eq!(counts.get("moved"), Some(&500));
        assert_eq!(counts.get("chat"), Some(&200));
        assert_eq!(counts.get("left"), Some(&100));
        // 退出存盘：最终位置落库
        let mut q = SaveQueue::new(fx.chars.clone());
        for (cid, _, at) in &results {
            q.mark(
                *cid,
                SaveEntry {
                    map: "0".into(),
                    pos: *at,
                    level: 1,
                    hp: 15,
                    mp: 15,
                    exp: 0,
                    now: 9999,
                },
            );
        }
        assert_eq!(q.flush_all().await.unwrap(), 100);
        for (i, (cid, _, at)) in results.iter().enumerate() {
            let c = fx.chars.get_by_name(&format!("Hero{i:04}")).await.unwrap();
            assert_eq!(c.id, *cid);
            assert_eq!(c.pos, *at);
            assert_eq!(c.pos, MapPoint::new(5, i as i32));
            assert_eq!(c.last_online, 9999);
        }
    }

    /// 持续负载：单 bot 长时间循环（模拟 30min 压测的短版：2000 轮移动+聊天）。
    #[tokio::test]
    async fn sustained_loop_no_crash() {
        let fx = WorldFixture::new().await;
        let (aid, cid) = fx.seed(0).await;
        let (h, mut out, task) = spawn(WorldFixture::engine(), 256, 65536);
        let drainer = tokio::spawn(async move {
            let mut n = 0usize;
            while out.recv().await.is_some() {
                n += 1;
            }
            n
        });
        let sel = SelService::new(fx.chars.clone());
        let s = sel.select(aid, cid, EntityId(1)).await.unwrap();
        h.send(EngineMsg::Enter {
            id: EntityId(1),
            map: s.character.map,
            at: MapPoint::new(0, 0),
        })
        .await
        .unwrap();
        // 往返走：右 10 步左 10 步 × 100 轮，合规步频
        let mut t = 0u64;
        for _ in 0..100 {
            for dir in [Direction::Right; 10]
                .into_iter()
                .chain([Direction::Left; 10])
            {
                h.send(EngineMsg::Move {
                    id: EntityId(1),
                    dir,
                    kind: MoveKind::Walk,
                    now_ms: t,
                })
                .await
                .unwrap();
                t += 600;
            }
            h.send(EngineMsg::Chat {
                from: EntityId(1),
                channel: ChatChannel::Say,
                text: "ping".into(),
                target: None,
                now_ms: t,
            })
            .await
            .unwrap();
        }
        h.send(EngineMsg::Leave { id: EntityId(1) }).await.unwrap();
        h.send(EngineMsg::Shutdown).await.unwrap();
        task.await.unwrap();
        let n = tokio::time::timeout(Duration::from_secs(10), drainer)
            .await
            .unwrap()
            .unwrap();
        assert!(n > 2000, "events={n}");
    }
}
