//! bot v3 战斗/交易场景（P5-T10）：进程内驱动 m2 引擎的战斗与交易全链路。
//!
//! 战斗：进图 → 战斗快照 → Tick 刷怪 → Attack 击杀 → 掉落 → 拾取保护 → 施法(盾/治疗)。
//! 交易：金币账本 → 摆摊 → 购买过户 → 收摊归还；个人商店挂单 → 购买扣减。
//! 场景函数同步驱动 `Engine::handle`（确定性）；另附 actor 级冒烟（消息泵全链路）。
//! 实机验收（真实客户端录像）延后：用户无人工测试窗口，以本模块自动化替代。

use openm2_core::{Direction, EntityId, MapPoint};
use openm2_m2::{
    spawn, AttrRange, CombatAttrs, CombatConfig, DropRule, Engine, EngineEvent, EngineMsg,
    EquipAttrs, EquipDef, MobEvent, MobId, MobTemplate, MonGenRule, MoveKind, ShopEntry,
    StallEntry,
};

use crate::world::WorldFixture;

/// 战斗场景结果（事件计数 + 拾取实例）。
#[derive(Debug, Default)]
pub struct CombatReport {
    pub spawned: usize,
    pub struck: usize,
    pub died: usize,
    pub ground: usize,
    pub picked: usize,
    pub protected_rejects: usize,
    pub shield_on: bool,
    pub healed: u32,
    pub instances: Vec<u64>,
}

/// 驱动一场战斗：attacker 击杀全部刷新怪并拾取；bystander 尝试抢拾被保护期拒绝。
pub fn run_combat_bot(e: &mut Engine, attacker: EntityId, bystander: EntityId) -> CombatReport {
    let mut rep = CombatReport::default();
    // 进图（可行走格）+ 战斗快照
    for (id, at) in [
        (attacker, MapPoint::new(1, 1)),
        (bystander, MapPoint::new(3, 3)),
    ] {
        e.handle(EngineMsg::Enter {
            id,
            map: "0".into(),
            at,
        });
    }
    e.handle(EngineMsg::SetCombat {
        id: attacker,
        attrs: CombatAttrs {
            level: 20,
            dc: AttrRange::new(10, 30),
            hit: 50,
            ..Default::default()
        },
        hp: 100,
        mp: 100,
    });
    // 合规移动两步（走位）
    for step in 0..2u64 {
        e.handle(EngineMsg::Move {
            id: attacker,
            dir: Direction::Right,
            kind: MoveKind::Walk,
            now_ms: step * 600,
        });
    }
    // Tick 刷怪
    let ev = e.handle(EngineMsg::Tick { seq: 1 });
    let mobs: Vec<MobId> = ev
        .iter()
        .filter_map(|x| match x {
            EngineEvent::Mob(MobEvent::Spawned { mob, .. }) => Some(*mob),
            _ => None,
        })
        .collect();
    rep.spawned = mobs.len();
    // 逐只击杀：Struck/Died/GroundSpawned；击杀者拾取，旁观者抢拾被拒
    for mob in mobs {
        let mut ground = None;
        for _ in 0..50 {
            let ev = e.handle(EngineMsg::Attack { id: attacker, mob });
            rep.struck += ev
                .iter()
                .filter(|x| matches!(x, EngineEvent::Struck { .. }))
                .count();
            if ev
                .iter()
                .any(|x| matches!(x, EngineEvent::Mob(MobEvent::Died { .. })))
            {
                rep.died += 1;
            }
            if let Some(g) = ev.iter().find_map(|x| match x {
                EngineEvent::GroundSpawned { ground, .. } => Some(*ground),
                _ => None,
            }) {
                ground = Some(g);
                break;
            }
        }
        let Some(g) = ground else { continue };
        rep.ground += 1;
        // 旁观者保护期内抢拾 → ground-protected
        let ev = e.handle(EngineMsg::PickUp {
            id: bystander,
            ground: g,
            now_ms: e.ticks(),
        });
        if ev.iter().any(|x| {
            matches!(
                x,
                EngineEvent::MoveRejected {
                    reason: "ground-protected",
                    ..
                }
            )
        }) {
            rep.protected_rejects += 1;
        }
        // 击杀者拾取
        let ev = e.handle(EngineMsg::PickUp {
            id: attacker,
            ground: g,
            now_ms: e.ticks(),
        });
        for x in &ev {
            if let EngineEvent::PickedUp { instance, .. } = x {
                rep.picked += 1;
                rep.instances.push(*instance);
            }
        }
    }
    // 施法：魔法盾(9) → 治疗(7)
    let ev = e.handle(EngineMsg::Spell {
        id: attacker,
        magic_id: 9,
        level: 0,
        mob: None,
    });
    rep.shield_on = ev.iter().any(|x| matches!(x, EngineEvent::ShieldOn { .. }));
    let ev = e.handle(EngineMsg::Spell {
        id: attacker,
        magic_id: 7,
        level: 0,
        mob: None,
    });
    rep.healed = ev
        .iter()
        .filter_map(|x| match x {
            EngineEvent::Healed { amount, .. } => Some(*amount),
            _ => None,
        })
        .sum();
    // 拾取实例为装备定义 std_idx=7：穿戴 → 卸下
    if let Some(inst) = rep.instances.first().copied() {
        let ev = e.handle(EngineMsg::Equip {
            id: attacker,
            instance: inst,
        });
        assert!(
            ev.iter().any(|x| matches!(x, EngineEvent::Equipped { .. })),
            "equip failed: {ev:?}"
        );
        let ev = e.handle(EngineMsg::TakeOff {
            id: attacker,
            slot: 1,
        });
        assert!(ev.iter().any(|x| matches!(x, EngineEvent::TakenOff { .. })));
    }
    e.handle(EngineMsg::Leave { id: attacker });
    e.handle(EngineMsg::Leave { id: bystander });
    rep
}

/// 交易场景结果。
#[derive(Debug, Default)]
pub struct TradeReport {
    pub stall_bought: Option<(u64, u32)>,
    pub seller_gold: i64,
    pub buyer_gold: i64,
    pub returned: usize,
    pub shop_bought: Option<(u32, u32, i64)>,
}

/// 驱动一场交易：摆摊买卖 + 收摊归还 + 个人商店购买（引擎 social 状态）。
pub fn run_trade_bot(e: &mut Engine, seller: EntityId, buyer: EntityId) -> TradeReport {
    let mut rep = TradeReport::default();
    for (id, at) in [(seller, MapPoint::new(1, 1)), (buyer, MapPoint::new(2, 1))] {
        e.handle(EngineMsg::Enter {
            id,
            map: "0".into(),
            at,
        });
    }
    let w = e.social_mut();
    // 金币账本 + 摆摊（两条目：一条售出、一条收摊归还）
    w.set_gold(seller, 100);
    w.set_gold(buyer, 500);
    w.stall_open(
        seller,
        "0",
        MapPoint::new(1, 1),
        "cheap",
        vec![
            StallEntry {
                instance: 900,
                count: 1,
                price: 200,
            },
            StallEntry {
                instance: 901,
                count: 2,
                price: 50,
            },
        ],
    )
    .unwrap();
    // 购买 slot0：金币过户
    rep.stall_bought = w.stall_buy(buyer, seller, 0).ok();
    // 个人商店：挂单 → 购买 2 个（金币结算由 IO 层负责，此处按返回总额对账）
    w.shop_create(
        "Seller",
        "potions",
        vec![ShopEntry {
            std_idx: 7,
            count: 5,
            price: 10,
        }],
    )
    .unwrap();
    rep.shop_bought = w.shop_buy("Seller", 0, 2).ok();
    // 收摊：未售条目归还
    rep.returned = w.stall_close(seller).map(|v| v.len()).unwrap_or(0);
    rep.seller_gold = w.gold(seller);
    rep.buyer_gold = w.gold(buyer);
    e.handle(EngineMsg::Leave { id: seller });
    e.handle(EngineMsg::Leave { id: buyer });
    rep
}

/// 战斗场景引擎：开放图 + 固定种子 + 2 只稻草人（必掉 std_idx=7）+ 装备定义。
pub fn combat_engine() -> Engine {
    let mut e = WorldFixture::engine().with_combat(42, CombatConfig::default());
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
    e.equip_defs_mut().insert(
        7,
        EquipDef {
            std_idx: 7,
            slot: 1,
            need_level: 1,
            attrs: EquipAttrs {
                dc: AttrRange::new(2, 5),
                ..Default::default()
            },
        },
    );
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P5-T10 战斗验收：刷怪/击杀/掉落/拾取保护/盾/治疗/穿卸全链路事件守恒。
    #[test]
    fn combat_bot_full_flow() {
        let mut e = combat_engine();
        let rep = run_combat_bot(&mut e, EntityId(1), EntityId(2));
        assert_eq!(rep.spawned, 2);
        assert_eq!(rep.died, 2);
        assert_eq!(rep.ground, 2);
        assert_eq!(rep.picked, 2);
        assert_eq!(rep.protected_rejects, 2);
        assert!(rep.struck >= 2);
        assert!(rep.shield_on);
        assert!(rep.healed > 0);
        assert_eq!(rep.instances.len(), 2);
    }

    /// P5-T10 交易验收：摆摊购买过户 + 收摊归还 + 个人商店扣减，金币守恒。
    #[test]
    fn trade_bot_full_flow() {
        let mut e = WorldFixture::engine();
        let rep = run_trade_bot(&mut e, EntityId(1), EntityId(2));
        assert_eq!(rep.stall_bought, Some((900, 1)));
        // 卖家 100+200=300；买家 500-200=300
        assert_eq!(rep.seller_gold, 300);
        assert_eq!(rep.buyer_gold, 300);
        assert_eq!(rep.returned, 1);
        assert_eq!(rep.shop_bought, Some((7, 2, 20)));
    }

    /// actor 级冒烟：经消息泵驱动战斗序列，输出通道事件与同步路径一致。
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn actor_combat_smoke() {
        let (h, mut out, task) = spawn(combat_engine(), 256, 65536);
        h.send(EngineMsg::Enter {
            id: EntityId(1),
            map: "0".into(),
            at: MapPoint::new(1, 1),
        })
        .await
        .unwrap();
        h.send(EngineMsg::SetCombat {
            id: EntityId(1),
            attrs: CombatAttrs {
                level: 20,
                dc: AttrRange::new(10, 30),
                hit: 50,
                ..Default::default()
            },
            hp: 100,
            mp: 100,
        })
        .await
        .unwrap();
        h.send(EngineMsg::Tick { seq: 1 }).await.unwrap();
        // 盲攻两个 MobId（MobWorld 从 0 起分配：0、1），每只最多 50 次
        for mob in [MobId(0), MobId(1)] {
            for _ in 0..50 {
                h.send(EngineMsg::Attack {
                    id: EntityId(1),
                    mob,
                })
                .await
                .unwrap();
            }
        }
        h.send(EngineMsg::Leave { id: EntityId(1) }).await.unwrap();
        h.send(EngineMsg::Shutdown).await.unwrap();
        task.await.unwrap();
        let mut spawned = 0;
        let mut died = 0;
        let mut ground = 0;
        while let Ok(ev) = out.try_recv() {
            match ev {
                EngineEvent::Mob(MobEvent::Spawned { .. }) => spawned += 1,
                EngineEvent::Mob(MobEvent::Died { .. }) => died += 1,
                EngineEvent::GroundSpawned { .. } => ground += 1,
                _ => {}
            }
        }
        assert_eq!(spawned, 2);
        assert_eq!(died, 2);
        assert_eq!(ground, 2);
    }
}
