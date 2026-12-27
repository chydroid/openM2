//! P3-T01：MySQL 后端实库测试（环境门控）。
//!
//! 仅当设置 OPENM2_MYSQL_URL（如 mysql://user:pw@127.0.0.1:3306/openm2_test）时执行；
//! 未设置则打印 SKIP 并通过（CI 无 MySQL 时不阻塞）。
//! 同一测试套件语义与 SQLite 单测对齐：注册/查重/改密/角色 CRUD/排行/禁言。
//! 每次运行用随机后缀账号/角色名，避免残留数据干扰（库可重复使用）。

use openm2_core::MapPoint;
use openm2_db::{
    AccountStore, CharacterStore, DbError, NewAccount, NewCharacter, Progress, RankKind,
};

fn mysql_url() -> Option<String> {
    std::env::var("OPENM2_MYSQL_URL")
        .ok()
        .filter(|s| !s.is_empty())
}

fn suffix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .subsec_nanos() as u64
}

#[tokio::test]
async fn mysql_full_suite() {
    let Some(url) = mysql_url() else {
        eprintln!("SKIP mysql_full_suite: OPENM2_MYSQL_URL not set");
        return;
    };
    let store = AccountStore::open_mysql(&url).await.expect("open mysql");
    let sfx = suffix();
    let name = format!("mytest{sfx}");
    let new = NewAccount {
        name: &name,
        password: "pw-123456",
        quiz1: "q",
        answer1: "a",
        quiz2: "",
        answer2: "",
        reg_ip: "127.0.0.1",
        reg_time: 1,
    };
    // 注册 + 查重
    let aid = store.create(new.clone()).await.unwrap();
    assert!(!aid.is_none());
    assert!(matches!(
        store.create(new.clone()).await,
        Err(DbError::AlreadyExists(_))
    ));
    // 校验/改密
    assert!(store.verify_password(&name, "pw-123456").await.unwrap());
    store.change_password(&name, "new-pw-9").await.unwrap();
    assert!(store.verify_password(&name, "new-pw-9").await.unwrap());
    // 登录记录/错误计数/封禁
    assert_eq!(store.bump_error_count(&name).await.unwrap(), 1);
    store.record_login(&name, "10.0.0.1", 100).await.unwrap();
    let acc = store.get_by_name(&name).await.unwrap();
    assert_eq!(acc.error_count, 0);
    store.set_ban(&name, 9999).await.unwrap();
    assert_eq!(store.get_by_name(&name).await.unwrap().ban_until, 9999);

    // 角色 CRUD + 软删名字复用（生成列唯一索引语义）
    let chars = CharacterStore::from_pool(store.pool().clone());
    let cname = format!("MyHero{sfx}");
    let nc = NewCharacter {
        account_id: aid,
        name: &cname,
        job: 0,
        sex: 0,
        hair: 1,
        map: "0",
        pos: MapPoint::new(3, 3),
        create_time: 1,
    };
    let cid = chars.create(nc.clone()).await.unwrap();
    assert!(matches!(
        chars.create(nc.clone()).await,
        Err(DbError::AlreadyExists(_))
    ));
    assert!(
        chars
            .save_progress(
                cid,
                Progress {
                    map: "1",
                    pos: MapPoint::new(10, 20),
                    level: 7,
                    hp: 30,
                    mp: 25,
                    exp: 999,
                    now: 300,
                },
            )
            .await
            .unwrap()
    );
    let got = chars.get_by_id(cid).await.unwrap();
    assert_eq!((got.level, got.exp, got.last_online), (7, 999, 300));
    // 禁言
    assert!(chars.set_mute(cid, 8888).await.unwrap());
    assert_eq!(chars.get_by_id(cid).await.unwrap().mute_until, 8888);
    // 排行（含本角色即可，全库排序不校验绝对名次）
    let top = chars.top(RankKind::Level, 100).await.unwrap();
    assert!(top.iter().any(|c| c.id == cid));
    // 软删 → 名字可复用（MySQL 生成列 NULL 语义）
    assert!(chars.soft_delete(cid, aid, 400).await.unwrap());
    let cid2 = chars.create(nc.clone()).await.unwrap();
    assert_ne!(cid2, cid);
    // 清理本轮数据
    chars.soft_delete(cid2, aid, 500).await.unwrap();
    store.delete(&name).await.unwrap();
}
