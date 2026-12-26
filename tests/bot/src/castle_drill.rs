//! bot v3 攻城演练（P6-T01）：多行会「申请→开战→驻留占领→收税→提现」全链路。
//!
//! 确定性 tick 驱动 Castle + GuildWorld（无墙钟）；含失败攻城（超时/驻留被打断）分支。
//! 实机多 bot 演练延后（用户无人工窗口），以本场景自动化替代。

use openm2_m2::{Castle, CastleConfig, CastleError, CastleEvent, GuildWorld, WarState};

fn drill_cfg() -> CastleConfig {
    CastleConfig {
        apply_fee: 100,
        war_delay_ticks: 5,
        war_duration_ticks: 50,
        capture_ticks: 3,
        daily_income: 50,
        gold_max: 500,
        tax_rate: 10,
        member_price_rate: 80,
        day_ticks: 1_000,
    }
}

/// 三方行会：攻方 A（会长 alpha，仓库 1000）、守方 B（会长 beta，已占领）、
/// 搅局 C（会长 gamma，仓库 1000）。
fn guilds() -> GuildWorld {
    let mut g = GuildWorld::new();
    g.create("alpha", "A").unwrap();
    g.create("beta", "B").unwrap();
    g.create("gamma", "C").unwrap();
    g.deposit_gold("alpha", 1_000).unwrap();
    g.deposit_gold("gamma", 1_000).unwrap();
    g
}

/// 演练一：C 申请攻占 B 的城 → 开战 → 会长驻留占领 → 成员折扣购物 → 提现。
#[test]
fn siege_success_drill() {
    let mut g = guilds();
    // 预置 B 占领（用 load_text 恢复守方状态）
    let mut c = Castle::load_text(
        "sabuk",
        drill_cfg(),
        "name=sabuk\ngold=200\nowner=b\nwar=peace\n",
    )
    .unwrap();
    // 守方不可申请自己的城
    assert_eq!(
        c.apply("beta", 0, &mut g),
        Err(CastleError::OwnerCannotApply)
    );
    // C 申请
    let ev = c.apply("gamma", 0, &mut g).unwrap();
    assert_eq!(
        ev,
        CastleEvent::Applied {
            guild: "c".into(),
            war_at: 5
        }
    );
    assert_eq!(g.guild_of("C").unwrap().gold, 900);
    // 开战
    assert_eq!(
        c.tick(5),
        vec![CastleEvent::WarStarted {
            guild: "c".into(),
            until: 55
        }]
    );
    // 攻方会长驻留 3 tick 占领（守方会长驻留无效）
    assert_eq!(c.palace_tick(6, "beta", true, &g).unwrap(), None);
    for t in 6..=8 {
        let ev = c.palace_tick(t, "gamma", true, &g).unwrap();
        if t == 8 {
            assert_eq!(ev, Some(CastleEvent::Captured { guild: "c".into() }));
        }
    }
    assert_eq!(c.owner(), Some("c"));
    // 新占领行会成员八折购物，税入城堡
    let gold_before = c.gold;
    assert_eq!(c.shop_price("gamma", 100, &g), (80, 8));
    assert_eq!(c.gold, gold_before + 8);
    // 旧守方失去折扣
    assert_eq!(c.shop_price("beta", 100, &g).0, 100);
    // 提现到 C 仓库
    c.withdraw("gamma", 100, &mut g).unwrap();
    assert_eq!(g.guild_of("C").unwrap().gold, 1_000);
}

/// 演练二：驻留被打断 + 战争超时 → 攻城失败，守方保住城。
#[test]
fn siege_timeout_drill() {
    let mut g = guilds();
    let mut c = Castle::load_text(
        "sabuk",
        drill_cfg(),
        "name=sabuk\ngold=0\nowner=b\nwar=peace\n",
    )
    .unwrap();
    c.apply("alpha", 0, &mut g).unwrap();
    c.tick(5);
    // 驻留 2 tick 后离开 → 清零
    c.palace_tick(6, "alpha", true, &g).unwrap();
    c.palace_tick(7, "alpha", true, &g).unwrap();
    c.palace_tick(8, "alpha", false, &g).unwrap();
    c.palace_tick(9, "alpha", true, &g).unwrap();
    c.palace_tick(10, "alpha", true, &g).unwrap();
    assert_eq!(c.owner(), Some("b"));
    // 超时结束
    assert_eq!(c.tick(55), vec![CastleEvent::WarEnded { captured: false }]);
    assert_eq!(c.war, WarState::Peace);
    assert_eq!(c.owner(), Some("b"));
    // 失败后可再次申请（费用再扣）
    c.apply("alpha", 60, &mut g).unwrap();
    assert_eq!(g.guild_of("A").unwrap().gold, 800);
}
