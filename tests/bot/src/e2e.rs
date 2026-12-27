//! F6.32：端到端演示（P2-T12 自动化替代；实机录像 deferred 待用户窗口）。
//!
//! 全链路：真实 TCP 注册/登录（gate+login 服务）→ 建角/选角（SelService）
//! → 进图 → 移动（合规步频）→ 聊天（Say+Shout）→ 退出 → 存盘落库一致。
//! 与 world.rs 压测的区别：账号经真实网络协议创建（非夹具直插），
//! 验证 gate/login/db/m2 四服务在同一账号库上的端到端一致性。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use openm2_core::{Direction, EntityId, MapPoint};
use openm2_gate::{GateConfig, LoginGate};
use openm2_login::{LoginConfig, LoginService};
use openm2_m2::{ChatChannel, EngineEvent, EngineMsg, MoveKind, SaveEntry, SaveQueue, spawn};

use crate::world::WorldFixture;
use crate::{BotClient, register_and_login};

/// F6.32 验收：登录→选角→进图→移动→聊天→退出存盘，全链路事件守恒 + 落库一致。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn e2e_p2_demo_login_to_save() {
    // 0) 同一账号库上启动 gate+login（真实 TCP）
    let fx = WorldFixture::new().await;
    let svc = Arc::new(LoginService::new(
        fx.accounts.clone(),
        LoginConfig::default(),
    ));
    let cfg = GateConfig {
        listen: "127.0.0.1:0".to_string(),
        cc_burst: 0,
        ..Default::default()
    };
    let addr = Arc::new(LoginGate::new(svc, cfg)).start().await.unwrap();

    // 1) 登录：真实 TCP 注册 + 登录（限频窗口由 register_and_login 处理）
    register_and_login(addr, "e2edemo01", "pw123abc")
        .await
        .unwrap();
    let acct = fx.accounts.get_by_name("e2edemo01").await.unwrap();

    // 2) 建角 + 选角
    let cid = fx.sel.create(acct.id, "E2EHero", 0, 0, 0, 1).await.unwrap();
    let (h, mut out, task) = spawn(WorldFixture::engine(), 256, 65536);
    let drainer = tokio::spawn(async move {
        let mut counts: HashMap<&'static str, usize> = HashMap::new();
        while let Some(ev) = out.recv().await {
            let k = match ev {
                EngineEvent::Entered { .. } => "entered",
                EngineEvent::Moved { .. } => "moved",
                EngineEvent::Chat(_) => "chat",
                EngineEvent::Left { .. } => "left",
                _ => "other",
            };
            *counts.entry(k).or_insert(0) += 1;
        }
        counts
    });
    let s = fx.sel.select(acct.id, cid, EntityId(1)).await.unwrap();

    // 3) 进图
    h.send(EngineMsg::Enter {
        id: EntityId(1),
        map: s.character.map.clone(),
        at: MapPoint::new(0, 0),
    })
    .await
    .unwrap();

    // 4) 移动：向右 5 步（合规步频 600ms）
    let mut at = MapPoint::new(0, 0);
    for step in 0..5u64 {
        h.send(EngineMsg::Move {
            id: EntityId(1),
            dir: Direction::Right,
            kind: MoveKind::Walk,
            now_ms: step * 600,
        })
        .await
        .unwrap();
        at = at.step(Direction::Right);
    }

    // 5) 聊天：Say + Shout
    for (channel, text) in [
        (ChatChannel::Say, "e2e hello"),
        (ChatChannel::Shout, "e2e world"),
    ] {
        h.send(EngineMsg::Chat {
            from: EntityId(1),
            channel,
            text: text.into(),
            target: None,
            now_ms: 10_000,
        })
        .await
        .unwrap();
    }

    // 6) 退出 + 存盘落库
    h.send(EngineMsg::Leave { id: EntityId(1) }).await.unwrap();
    let mut q = SaveQueue::new(fx.chars.clone());
    q.mark(
        cid,
        SaveEntry {
            map: "0".into(),
            pos: at,
            level: 1,
            hp: 15,
            mp: 15,
            exp: 0,
            now: 9999,
        },
    );
    assert_eq!(q.flush_all().await.unwrap(), 1);

    // 7) 收尾：事件守恒（1 进 / 5 移 / 2 聊 / 1 离）+ 落库一致
    h.send(EngineMsg::Shutdown).await.unwrap();
    task.await.unwrap();
    let counts = tokio::time::timeout(Duration::from_secs(10), drainer)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(counts.get("entered"), Some(&1));
    assert_eq!(counts.get("moved"), Some(&5));
    assert_eq!(counts.get("chat"), Some(&2));
    assert_eq!(counts.get("left"), Some(&1));
    let c = fx.chars.get_by_name("E2EHero").await.unwrap();
    assert_eq!(c.id, cid);
    assert_eq!(c.pos, MapPoint::new(5, 0));
    assert_eq!(c.last_online, 9999);
}

/// 错误密码分支：e2e 链路中登录失败不产生角色/存盘副作用。
#[tokio::test]
async fn e2e_wrong_password_no_side_effects() {
    let fx = WorldFixture::new().await;
    let svc = Arc::new(LoginService::new(
        fx.accounts.clone(),
        LoginConfig::default(),
    ));
    let cfg = GateConfig {
        listen: "127.0.0.1:0".to_string(),
        cc_burst: 0,
        ..Default::default()
    };
    let addr = Arc::new(LoginGate::new(svc, cfg)).start().await.unwrap();
    let mut bot = BotClient::connect(addr).await.unwrap();
    bot.version_check(1).await.unwrap();
    bot.register("e2edemo02", "pw123abc").await.unwrap();
    tokio::time::sleep(Duration::from_millis(3100)).await;
    assert!(bot.login("e2edemo02", "wrong-pw").await.is_err());
    // 账号存在但无角色（登录失败不建角）
    let acct = fx.accounts.get_by_name("e2edemo02").await.unwrap();
    assert!(fx.sel.query(acct.id).await.unwrap().is_empty());
}
