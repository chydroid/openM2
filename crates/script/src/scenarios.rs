//! P4-T05 等价脚本集场景测试（F9.8/F9.9/F9.10）。
//! 脚本为净室自建（tests/scripts/*.txt），仅使用矩阵已录入命令。

use std::collections::BTreeMap;

use crate::commands::register_batch1;
use crate::parser::parse;
use crate::timer::TimerWheel;
use crate::vars::VarStore;
use crate::vm::tests_support::TestHost;
use crate::vm::{ExecCtx, Program, Registry, run};

const MOWANGLING: &str = include_str!("../../../tests/scripts/mowangling.txt");
const TAVERN: &str = include_str!("../../../tests/scripts/tavern.txt");
const SHOP: &str = include_str!("../../../tests/scripts/personal_shop.txt");
const QUEST: &str = include_str!("../../../tests/scripts/quest.txt");
const HERO_SERVICE: &str = include_str!("../../../tests/scripts/hero_service.txt");

struct Rig {
    prog: Program,
    reg: Registry,
    host: TestHost,
    vars: VarStore,
    timers: TimerWheel,
}

impl Rig {
    fn new(text: &str) -> Rig {
        let s = parse(text).unwrap();
        let mut reg = Registry::new();
        register_batch1(&mut reg);
        Rig {
            prog: Program::compile(&s),
            reg,
            host: TestHost::default(),
            vars: VarStore::new(),
            timers: TimerWheel::new(),
        }
    }

    fn run(&mut self, label: &str, tick: u64) -> crate::vm::RunOutcome {
        let mut builtin = BTreeMap::new();
        builtin.insert("USERNAME".to_string(), "alice".to_string());
        builtin.insert("MAPNAME".to_string(), "0".to_string());
        let mut ctx = ExecCtx {
            vars: &mut self.vars,
            builtin,
            timers: &mut self.timers,
            tick,
            npc: "场景NPC".into(),
        };
        run(&self.prog, &self.reg, &mut self.host, &mut ctx, label, 2000).unwrap()
    }
}

// ---- F9.8 魔王岭 ----

#[test]
fn mowangling_level_gate() {
    let mut r = Rig::new(MOWANGLING);
    r.host.level = 20;
    let out = r.run("main", 0);
    assert_eq!(out.say, vec!["需要等级 35 才能进入魔王岭。"]);
    assert!(r.host.moves.is_empty());
    assert!(out.errors.is_empty());
}

#[test]
fn mowangling_full_entry_flow() {
    let mut r = Rig::new(MOWANGLING);
    r.host.level = 40;
    r.host.items.insert("金币".into(), 1000);
    let out = r.run("main", 0);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    assert_eq!(out.say, vec!["勇士 alice，准备战斗！"]);
    assert_eq!(r.host.items.get("金币"), Some(&0));
    assert_eq!(r.host.moves, vec![("mwl".into(), 100, 100)]);
    assert!(r.host.effects.iter().any(|(n, _)| n == "MONGEN"));
    assert_eq!(r.timers.len(), 1);
    // 每日一次：D0 已置位，同日再进被拒
    let out2 = r.run("main", 1);
    assert_eq!(out2.say, vec!["今日已挑战过魔王岭，明日再来。"]);
}

#[test]
fn mowangling_fee_insufficient() {
    let mut r = Rig::new(MOWANGLING);
    r.host.level = 40;
    r.host.items.insert("金币".into(), 999);
    let out = r.run("main", 0);
    assert_eq!(out.say, vec!["门票需要 1000 金币。"]);
    assert!(r.host.moves.is_empty());
}

#[test]
fn mowangling_wave_timer_and_reward() {
    let mut r = Rig::new(MOWANGLING);
    r.host.level = 40;
    r.host.items.insert("金币".into(), 1000);
    r.run("main", 0);
    // 60 tick 后波次定时器到期
    let due = r.timers.due(60);
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].1, "wave");
    let out = r.run("wave", 60);
    assert!(out.errors.is_empty());
    assert!(r.host.msgs.iter().any(|(_, t)| t.contains("新一波怪物")));
    // 周期任务顺延，120 tick 再次到期
    assert_eq!(r.timers.due(120).len(), 1);
    // 击杀奖励
    let out = r.run("reward", 130);
    assert!(out.closed);
    assert_eq!(r.host.items.get("屠龙"), Some(&1));
    assert!(r.host.lists["mwl_heroes.txt"].contains(&"alice".to_string()));
}

// ---- F9.9 酒馆 ----

#[test]
fn tavern_buy_success_and_fail() {
    let mut r = Rig::new(TAVERN);
    r.host.items.insert("金币".into(), 100);
    let out = r.run("buy", 0);
    assert_eq!(out.say, vec!["好酒一坛，请慢用。"]);
    assert_eq!(r.host.items.get("烧酒"), Some(&1));
    assert_eq!(r.host.items.get("金币"), Some(&0));
    let out2 = r.run("buy", 1);
    assert_eq!(out2.say, vec!["金币不足，一坛烧酒 100 金币。"]);
}

#[test]
fn tavern_gossip_picks_exactly_one() {
    // RAND 三选一：每次运行只发一条传闻（回归 fall-through 缺陷）
    for seed in 0u32..8 {
        let mut r = Rig::new(TAVERN);
        r.host.rng_state = seed;
        let out = r.run("gossip", 0);
        assert!(out.errors.is_empty());
        let gossips: Vec<_> = r
            .host
            .msgs
            .iter()
            .filter(|(_, t)| t.starts_with("传闻"))
            .collect();
        assert_eq!(gossips.len(), 1, "seed={seed}: {:?}", r.host.msgs);
    }
}

#[test]
fn tavern_job_dialog() {
    let mut r = Rig::new(TAVERN);
    let out = r.run("jobtalk", 0);
    assert_eq!(out.say, vec!["战士当饮烈酒，壮胆气！"]);
    r.host.job = "wizard".into();
    let out2 = r.run("jobtalk", 1);
    assert_eq!(out2.say, vec!["法师或道士？来杯清心茶吧。"]);
}

// ---- F9.10 个人商店 ----

#[test]
fn shop_open_listing() {
    let mut r = Rig::new(SHOP);
    r.host.items.insert("金创药".into(), 1);
    let out = r.run("open", 0);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    assert_eq!(r.host.items.get("金创药"), Some(&0));
    assert_eq!(r.vars.get_int("G10", "").unwrap(), 1);
    assert_eq!(r.vars.get_int("G11", "").unwrap(), 500);
    assert!(
        r.host
            .msgs
            .iter()
            .any(|(_, t)| t.contains("alice") && t.contains("开张"))
    );
    // 无货再开店被拒
    let out2 = r.run("open", 1);
    assert_eq!(out2.say, vec!["背包里没有金创药可卖。"]);
}

#[test]
fn shop_buy_and_accounting() {
    let mut r = Rig::new(SHOP);
    r.host.items.insert("金创药".into(), 1);
    r.run("open", 0);
    // 买家（同一宿主模拟）金币足量购买
    r.host.items.insert("金币".into(), 500);
    let out = r.run("buy", 1);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    assert_eq!(out.say, vec!["购买成功，欢迎再来。"]);
    assert_eq!(r.host.items.get("金创药"), Some(&1));
    assert_eq!(r.host.items.get("金币"), Some(&0));
    assert_eq!(r.vars.get_int("G10", "").unwrap(), 0);
    assert_eq!(r.vars.get_int("G12", "").unwrap(), 500);
    // 售罄后再买被拒
    let out2 = r.run("buy", 2);
    assert_eq!(out2.say, vec!["无货或金币不足（单价 500）。"]);
    // 账目展开 <$INT(G*)>
    let out3 = r.run("status", 3);
    assert!(out3.errors.is_empty());
    assert!(
        r.host
            .msgs
            .iter()
            .any(|(_, t)| t.contains("G10=0") && t.contains("G12=500"))
    );
}

#[test]
fn shop_buy_without_listing() {
    let mut r = Rig::new(SHOP);
    r.host.items.insert("金币".into(), 500);
    let out = r.run("buy", 0);
    assert_eq!(out.say, vec!["无货或金币不足（单价 500）。"]);
    assert_eq!(r.host.items.get("金币"), Some(&500));
}

// ---- F6.16 任务系统（QManage/QFunction 等价）----

#[test]
fn quest_level_gate() {
    let mut r = Rig::new(QUEST);
    r.host.level = 10;
    let out = r.run("main", 0);
    assert_eq!(out.say, vec!["需要等级 20 才能接取任务。"]);
    assert!(r.host.moves.is_empty());
    assert!(out.errors.is_empty());
}

#[test]
fn quest_accept_and_spawn_flow() {
    let mut r = Rig::new(QUEST);
    r.host.level = 25;
    r.host.lists.insert(
        "quest_mobs.txt".into(),
        vec!["任务小怪".into(), "任务精英".into()],
    );
    let out = r.run("main", 0);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    // GOQUEST 传送 + 地图任务标记 + 波次定时器
    assert_eq!(r.host.moves, vec![("q001".into(), 50, 60)]);
    assert_eq!(r.host.attrs.get("mapquest:q001"), Some(&1));
    assert_eq!(r.timers.len(), 1);
    // 同日再接被拒
    let out2 = r.run("main", 1);
    assert_eq!(out2.say, vec!["今日任务已完成，明日再来。"]);
    // 30 tick 后刷怪：随机行文本选怪 + MISSION 坐标 + PARAM 参数链
    let due = r.timers.due(30);
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].1, "spawn");
    let out = r.run("spawn", 30);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    let mob = r
        .host
        .effects
        .iter()
        .find(|(n, _)| n == "MOBPLACE")
        .expect("MOBPLACE 副作用");
    assert!(
        mob.1[0] == "任务小怪" || mob.1[0] == "任务精英",
        "MOBPLACE args={:?}",
        mob.1
    );
    assert_eq!(&mob.1[1..], ["q001", "58", "43", "31", "20", "1", "0"]);
    // 周期顺延；M0 计数到 3 后停表
    for t in [60, 90] {
        assert_eq!(r.timers.due(t).len(), 1);
        let out = r.run("spawn", t);
        assert!(out.errors.is_empty());
    }
    let out = r.run("spawn", 120);
    assert!(out.errors.is_empty());
    assert!(
        r.host
            .msgs
            .iter()
            .any(|(_, t)| t.contains("阻击任务已结束"))
    );
    assert_eq!(r.timers.due(150).len(), 0);
    assert_eq!(
        r.host
            .effects
            .iter()
            .filter(|(n, _)| n == "MOBPLACE")
            .count(),
        3
    );
}

#[test]
fn quest_finish_reward_and_gate() {
    let mut r = Rig::new(QUEST);
    // 未接任务：无标记被拒
    let out = r.run("finish", 0);
    assert_eq!(out.say, vec!["没有进行中的任务。"]);
    assert!(!r.host.items.contains_key("任务奖章"));
    // 接取后完成：奖励 + 标记清零 + ENDQUEST
    r.host.level = 25;
    r.run("main", 0);
    let out = r.run("finish", 10);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    assert!(out.closed);
    assert_eq!(r.host.items.get("任务奖章"), Some(&1));
    assert_eq!(r.host.attrs.get("mapquest:q001"), Some(&0));
    assert!(r.host.effects.iter().any(|(n, _)| n == "ENDQUEST"));
    // 重复领奖被拒
    let out2 = r.run("finish", 11);
    assert_eq!(out2.say, vec!["没有进行中的任务。"]);
    assert_eq!(r.host.items.get("任务奖章"), Some(&1));
}

#[test]
fn quest_daily_random_in_range() {
    for seed in 0u32..8 {
        let mut r = Rig::new(QUEST);
        r.host.rng_state = seed;
        let out = r.run("pickdaily", 0);
        assert!(out.errors.is_empty());
        let v = r.vars.get_int("D1", "day:alice").unwrap();
        assert!((0..3).contains(&v), "seed={seed}: D1={v}");
        // 跨日清零后重新随机
        r.vars.reset_daily();
        assert_eq!(r.vars.get_int("D1", "day:alice").unwrap(), 0);
    }
}

// ---- F9.11 英雄服务（QFunction 英雄 NPC 等价）----

#[test]
fn hero_create_gate() {
    let mut r = Rig::new(HERO_SERVICE);
    r.host.level = 10;
    let out = r.run("main", 0);
    assert_eq!(out.say, vec!["创建英雄需要等级 40 与 1000 金币。"]);
    assert_eq!(r.host.attrs.get("herocount").copied().unwrap_or(0), 0);
    assert!(out.errors.is_empty());
}

#[test]
fn hero_create_recall_train_flow() {
    let mut r = Rig::new(HERO_SERVICE);
    r.host.level = 40;
    r.host.items.insert("金币".into(), 1000);
    let out = r.run("main", 0);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    assert_eq!(r.host.items.get("金币"), Some(&0));
    assert_eq!(r.host.attrs.get("herocount"), Some(&1));
    assert_eq!(r.host.attrs.get("heromain"), Some(&1));
    assert_eq!(r.host.attrs.get("heroloyal"), Some(&100));
    assert_eq!(r.host.attrs.get("herolevel"), Some(&1));
    let create = r
        .host
        .effects
        .iter()
        .find(|(n, _)| n == "CREATEHERO")
        .expect("CREATEHERO 副作用");
    assert_eq!(create.1[0], "alice的英雄");
    // 已有英雄：main 不再重复创建
    let out2 = r.run("main", 1);
    assert_eq!(out2.say, vec!["你的英雄已随时候命。"]);
    assert_eq!(r.host.attrs.get("herocount"), Some(&1));
    // 未出战训练被拒
    let out = r.run("train", 2);
    assert_eq!(out.say, vec!["请先召唤英雄出战。"]);
    // 召唤 → 训练（忠诚封顶 100，等级 +1，存盘钩子）
    let out = r.run("recall", 3);
    assert!(out.errors.is_empty());
    assert_eq!(r.host.attrs.get("heroonline"), Some(&1));
    let out = r.run("train", 4);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    assert_eq!(r.host.attrs.get("heroloyal"), Some(&100));
    assert_eq!(r.host.attrs.get("herolevel"), Some(&2));
    assert!(r.host.effects.iter().any(|(n, _)| n == "SAVEHERO"));
    // 收回后再训练被拒
    r.run("takeback", 5);
    assert_eq!(r.host.attrs.get("heroonline"), Some(&0));
    let out = r.run("train", 6);
    assert_eq!(out.say, vec!["请先召唤英雄出战。"]);
}

#[test]
fn hero_loyal_betray_and_recover() {
    let mut r = Rig::new(HERO_SERVICE);
    r.host.level = 40;
    r.host.items.insert("金币".into(), 1000);
    r.run("main", 0);
    // 忠诚 100 → -30 = 70 < 80：安抚提示
    let out = r.run("betray", 1);
    assert!(out.errors.is_empty());
    assert_eq!(r.host.attrs.get("heroloyal"), Some(&70));
    assert_eq!(out.say, vec!["英雄忠诚度下降，请尽快安抚。"]);
    // +30 回到 100：忠诚尚高
    r.host.attrs.insert("heroloyal".into(), 100);
    let out = r.run("betray", 2);
    assert_eq!(r.host.attrs.get("heroloyal"), Some(&70));
    assert_eq!(out.say, vec!["英雄忠诚度下降，请尽快安抚。"]);
}

#[test]
fn hero_delete_and_recreate() {
    let mut r = Rig::new(HERO_SERVICE);
    // 无英雄解雇被拒
    let out = r.run("delete", 0);
    assert_eq!(out.say, vec!["你还没有英雄。"]);
    r.host.level = 40;
    r.host.items.insert("金币".into(), 2000);
    r.run("main", 0);
    r.run("recall", 1);
    let out = r.run("delete", 2);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    assert_eq!(r.host.attrs.get("herocount"), Some(&0));
    assert_eq!(r.host.attrs.get("heromain"), Some(&0));
    assert_eq!(r.host.attrs.get("heroonline"), Some(&0));
    assert!(r.host.effects.iter().any(|(n, _)| n == "DELETEHERO"));
    // 解雇后可重新创建（金币尚余 1000）
    let out = r.run("main", 3);
    assert!(out.errors.is_empty());
    assert_eq!(r.host.attrs.get("herocount"), Some(&1));
    assert_eq!(r.host.items.get("金币"), Some(&0));
}
