//! SQLite 脱敏夹具集成测试（来源：D:\MirServer 表结构，行数据为合成样本）。
//!
//! 验证：
//! - 旧账号库夹具可被 `import_accounts` 正确迁移（argon2 重哈希 + 强制首登改密 + 禁用跳过）；
//! - 静态表夹具可被 `StdTables` 正确导入与读取；
//! - 夹具不含原版明文口令/身份证/手机号等隐私字段。

use openm2_core::item::StdItem;
use openm2_db::import_accounts::import_accounts;
use openm2_db::{AccountStore, StdMagic, StdMonster, StdTables};
use sqlx::Row;
use std::path::PathBuf;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/sqlite")
        .join(name)
}

fn temp_copy(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("openm2_fixture_{}_{}", name, std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dst = dir.join(name);
    let _ = std::fs::remove_file(&dst);
    std::fs::copy(fixture(name), &dst).unwrap();
    dst
}

#[tokio::test]
async fn legacy_accounts_fixture_imports_cleanly() {
    let old = temp_copy("legacy_accounts.db");
    let target = old.with_file_name("target.db");
    let _ = std::fs::remove_file(&target);
    let store = AccountStore::open(target.to_str().unwrap()).await.unwrap();

    let report = import_accounts(old.to_str().unwrap(), &store)
        .await
        .unwrap();
    assert_eq!(report.total, 3);
    assert_eq!(report.imported, 2);
    assert_eq!(report.skipped_disabled, 1);
    assert_eq!(report.skipped_existing, 0);
    assert_eq!(report.skipped_invalid, 0);

    let a1 = store.get_by_name("fixture_a1").await.unwrap();
    assert!(a1.pass_hash.starts_with("$argon2id$"));
    assert!(a1.must_change_pw);
    assert_eq!(a1.reg_time, 1700000000);
    assert!(
        store
            .verify_password("fixture_a1", "fixture-pw-alpha-01")
            .await
            .unwrap()
    );
    assert!(store.get_by_name("fixture_banned").await.is_err());

    // 幂等复跑
    let again = import_accounts(old.to_str().unwrap(), &store)
        .await
        .unwrap();
    assert_eq!(again.imported, 0);
    assert_eq!(again.skipped_existing, 2);

    // 隐私字段检查：夹具中身份证/手机号/密保答案均为 NULL 或合成串
    let con = sqlx::SqlitePool::connect(&format!("sqlite:{}", old.display()))
        .await
        .unwrap();
    let rows =
        sqlx::query("SELECT IDCard, Phone, MobilePhone, Mail, Answers1, Answers2 FROM Account")
            .fetch_all(&con)
            .await
            .unwrap();
    for r in rows {
        for col in ["IDCard", "Phone", "MobilePhone", "Mail"] {
            let v: Option<String> = r.try_get(col).unwrap();
            assert!(v.is_none(), "privacy column {col} must be NULL in fixture");
        }
        for col in ["Answers1", "Answers2"] {
            let v: Option<String> = r.try_get(col).unwrap();
            assert!(
                v.as_deref().unwrap_or("").is_empty(),
                "answer column {col} must be empty"
            );
        }
    }
    con.close().await;
    drop(store);
    let _ = std::fs::remove_dir_all(old.parent().unwrap());
}

#[tokio::test]
async fn std_tables_fixture_imports_cleanly() {
    let src = fixture("std_tables.db");
    let con = sqlx::SqlitePool::connect(&format!("sqlite:{}", src.display()))
        .await
        .unwrap();

    let t = StdTables::open_memory().await.unwrap();
    let items = sqlx::query("SELECT Idx, Name, Weight, DuraMax FROM StdItems")
        .fetch_all(&con)
        .await
        .unwrap();
    for r in items {
        t.upsert_item(&StdItem {
            std_idx: r.try_get::<i64, _>("Idx").unwrap() as u32,
            name: r.try_get("Name").unwrap(),
            weight: r.try_get::<i64, _>("Weight").unwrap() as u8,
            dura_max: r.try_get::<i64, _>("DuraMax").unwrap() as u16,
            stackable: false,
            overlap: 1,
        })
        .await
        .unwrap();
    }
    let magics = sqlx::query("SELECT MagID, MagName, Job, NeedL1, Spell FROM Magic")
        .fetch_all(&con)
        .await
        .unwrap();
    for r in magics {
        t.upsert_magic(&StdMagic {
            std_idx: r.try_get::<i64, _>("MagID").unwrap() as u32,
            name: r.try_get("MagName").unwrap(),
            job: r.try_get::<i64, _>("Job").unwrap() as u8,
            need_level: r.try_get::<i64, _>("NeedL1").unwrap() as u16,
            mp_cost: r.try_get::<i64, _>("Spell").unwrap() as u16,
        })
        .await
        .unwrap();
    }
    let monsters = sqlx::query("SELECT Name, Lvl, HP, Exp, CoolEye FROM Monster")
        .fetch_all(&con)
        .await
        .unwrap();
    for (idx, r) in monsters.iter().enumerate() {
        t.upsert_monster(&StdMonster {
            std_idx: (idx + 1) as u32,
            name: r.try_get("Name").unwrap(),
            level: r.try_get::<i64, _>("Lvl").unwrap() as u16,
            hp: r.try_get::<i64, _>("HP").unwrap() as u32,
            exp: r.try_get::<i64, _>("Exp").unwrap() as u32,
            aggressive: r.try_get::<i64, _>("CoolEye").unwrap() != 0,
        })
        .await
        .unwrap();
    }
    con.close().await;

    assert_eq!(t.counts().await.unwrap(), (2, 2, 2, 0));
    assert_eq!(t.get_item(1).await.unwrap().name, "FixtureSword");
    assert_eq!(t.get_magic(1).await.unwrap().name, "FixtureFireball");
    assert_eq!(t.get_monster(1).await.unwrap().name, "FixtureChicken");
}

#[tokio::test]
async fn character_data_fixture_has_synthetic_rows_and_fk_integrity() {
    let src = fixture("character_data.db");
    let con = sqlx::SqlitePool::connect(&format!("sqlite:{}", src.display()))
        .await
        .unwrap();

    let humans = sqlx::query(
        "SELECT HumanID, Account, HumanName, Level, Map, X, Y, StoragePassword FROM Human ORDER BY HumanID",
    )
    .fetch_all(&con)
    .await
    .unwrap();
    assert_eq!(humans.len(), 2);
    assert_eq!(
        humans[0].try_get::<String, _>("Account").unwrap(),
        "fixture_a1"
    );
    assert_eq!(
        humans[0].try_get::<String, _>("HumanName").unwrap(),
        "FixtureHero1"
    );
    assert_eq!(humans[0].try_get::<i64, _>("Level").unwrap(), 12);
    assert_eq!(
        humans[1].try_get::<String, _>("Account").unwrap(),
        "fixture_a2"
    );
    // 仓库口令等敏感字段保持为空
    for r in &humans {
        let pw: Option<String> = r.try_get("StoragePassword").unwrap();
        assert!(pw.as_deref().unwrap_or("").is_empty());
    }

    // 外键链路：HumanItems/HumanMagic/Hero/HeroItems/HeroMagic 均引用有效父行
    let items = sqlx::query("SELECT HumanID FROM HumanItems")
        .fetch_all(&con)
        .await
        .unwrap();
    assert_eq!(items.len(), 2);
    for r in &items {
        assert!(r.try_get::<i64, _>("HumanID").unwrap() > 0);
    }
    let hero: i64 = sqlx::query_scalar("SELECT HeroID FROM Hero")
        .fetch_one(&con)
        .await
        .unwrap();
    assert_eq!(hero, 1);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT HeroID FROM HeroItems")
            .fetch_one(&con)
            .await
            .unwrap(),
        hero
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT HeroID FROM HeroMagic")
            .fetch_one(&con)
            .await
            .unwrap(),
        hero
    );
    con.close().await;
}

#[tokio::test]
async fn storage_ex_fixture_has_synthetic_rows() {
    let src = fixture("storage_ex.db");
    let con = sqlx::SqlitePool::connect(&format!("sqlite:{}", src.display()))
        .await
        .unwrap();
    let names: Vec<String> =
        sqlx::query_scalar("SELECT HumanName FROM StorageEx ORDER BY StorageID")
            .fetch_all(&con)
            .await
            .unwrap();
    assert_eq!(names, ["FixtureHero1", "FixtureHero2"]);
    con.close().await;
}
