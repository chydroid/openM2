//! import-accounts：LFM2 旧账号库迁移（F2.15，P1-T05；ADR-0003 D4）。
//!
//! 旧库为 LoginSrv 内嵌 SQLite（样本 LoginSrv/DB/ApexID.DB，Account 表，
//! 字符串证据 login.md §5）。迁移语义（净室）：
//! - 旧 Password 为明文/弱哈希，**不实现旧哈希算法**：按原文重新 argon2id
//!   哈希入库，并置 must_change_pw=1（强制首登改密完成过渡）；
//! - Disable≠0 的账号跳过（封禁语义不随迁移放宽）；
//! - 目标库已存在的账号跳过（幂等，可重复执行）；
//! - 空账号名/空口令跳过（无效记录）。
//!
//! LoginIP 为打包整数，按网络字节序还原点分十进制（样本未确证字节序，标注假设）。

use crate::account::{AccountStore, NewAccount};
use crate::error::DbError;

/// 迁移报告（审计用）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub total: usize,
    pub imported: usize,
    pub skipped_existing: usize,
    pub skipped_disabled: usize,
    pub skipped_invalid: usize,
}

/// 打包 IP → 点分十进制（网络字节序假设；0 → 空串）。
fn packed_ip(v: i64) -> String {
    if v == 0 {
        return String::new();
    }
    let b = (v as u32).to_be_bytes();
    format!("{}.{}.{}.{}", b[0], b[1], b[2], b[3])
}

/// 从旧库迁移账号到目标 store（幂等）。
pub async fn import_accounts(
    old_path: &str,
    store: &AccountStore,
) -> Result<ImportReport, DbError> {
    use sqlx::sqlite::SqliteConnectOptions;
    use std::str::FromStr;

    // 与 AccountStore::open 同模式：无 authority 的 sqlite:<path>，反斜杠规范化
    let raw = old_path
        .trim_start_matches("sqlite://")
        .trim_start_matches("sqlite:")
        .replace('\\', "/");
    let opts = SqliteConnectOptions::from_str(&format!("sqlite:{raw}"))?.read_only(true);
    let old = sqlx::SqlitePool::connect_with(opts).await?;
    let rows = sqlx::query(
        "SELECT Account, Password, Questions1, Answers1, Questions2, Answers2, \
         Disable, CreateDate, LoginIP FROM Account",
    )
    .fetch_all(&old)
    .await?;

    let mut report = ImportReport {
        total: rows.len(),
        ..Default::default()
    };
    for row in &rows {
        use sqlx::Row;
        let name: String = row.try_get("Account").unwrap_or_default();
        let pw: String = row.try_get("Password").unwrap_or_default();
        let disable: i64 = row.try_get("Disable").unwrap_or(0);
        if name.trim().is_empty() || pw.is_empty() {
            report.skipped_invalid += 1;
            continue;
        }
        if disable != 0 {
            report.skipped_disabled += 1;
            continue;
        }
        if store.get_by_name(&name).await.is_ok() {
            report.skipped_existing += 1;
            continue;
        }
        let quiz1: String = row.try_get("Questions1").unwrap_or_default();
        let answer1: String = row.try_get("Answers1").unwrap_or_default();
        let quiz2: String = row.try_get("Questions2").unwrap_or_default();
        let answer2: String = row.try_get("Answers2").unwrap_or_default();
        let create_date: i64 = row.try_get("CreateDate").unwrap_or(0);
        let login_ip: i64 = row.try_get("LoginIP").unwrap_or(0);
        let reg_ip = packed_ip(login_ip);
        store
            .create(NewAccount {
                name: &name,
                password: &pw,
                quiz1: &quiz1,
                answer1: &answer1,
                quiz2: &quiz2,
                answer2: &answer2,
                reg_ip: if reg_ip.is_empty() {
                    "0.0.0.0"
                } else {
                    &reg_ip
                },
                reg_time: create_date,
            })
            .await?;
        // ADR D4：强制首登改密（change_password 成功后自动清零）。
        sqlx::query("UPDATE account SET must_change_pw = 1 WHERE name = ?")
            .bind(&name)
            .execute(store.pool())
            .await?;
        report.imported += 1;
    }
    old.close().await;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造旧格式 Account 表（样本 schema 的最小列集）。
    async fn make_old_db(tag: &str) -> String {
        let dir = std::env::temp_dir().join(format!("openm2_import_{tag}_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("old.db");
        let _ = std::fs::remove_file(&path);
        let url = format!(
            "sqlite:{}?mode=rwc",
            path.display().to_string().replace('\\', "/")
        );
        let pool = sqlx::SqlitePool::connect(&url).await.unwrap();
        sqlx::query(
            "CREATE TABLE \"Account\" (\
             \"Account\" TEXT NOT NULL PRIMARY KEY, \
             \"Password\" TEXT NOT NULL, \
             \"Questions1\" TEXT, \"Answers1\" TEXT, \
             \"Questions2\" TEXT, \"Answers2\" TEXT, \
             \"Disable\" INTEGER DEFAULT 0, \
             \"CreateDate\" INTEGER, \"LoginIP\" INTEGER)",
        )
        .execute(&pool)
        .await
        .unwrap();
        for (name, pw, disable) in [
            ("olduser1", "legacy-pw-1", 0i64),
            ("disabled1", "legacy-pw-2", 1),
            ("dupuser", "legacy-pw-3", 0),
            ("", "x", 0),
        ] {
            sqlx::query(
                "INSERT INTO Account (Account, Password, Questions1, Answers1, Questions2, Answers2, Disable, CreateDate, LoginIP) \
                 VALUES (?, ?, 'q1', 'a1', 'q2', 'a2', ?, 1700000000, 2130706433)",
            )
            .bind(name)
            .bind(pw)
            .bind(disable)
            .execute(&pool)
            .await
            .unwrap();
        }
        pool.close().await;
        path.display().to_string()
    }

    #[tokio::test]
    async fn import_forces_first_login_change() {
        let old = make_old_db("force").await;
        let store = AccountStore::open_memory().await.unwrap();
        // 预置重名账号 → 跳过
        store
            .create(NewAccount {
                name: "dupuser",
                password: "already-here-1",
                quiz1: "q",
                answer1: "a",
                quiz2: "q",
                answer2: "a",
                reg_ip: "127.0.0.1",
                reg_time: 1,
            })
            .await
            .unwrap();
        let r = import_accounts(&old, &store).await.unwrap();
        assert_eq!(r.total, 4);
        assert_eq!(r.imported, 1);
        assert_eq!(r.skipped_existing, 1);
        assert_eq!(r.skipped_disabled, 1);
        assert_eq!(r.skipped_invalid, 1);
        // 迁移账号：旧口令可验证（argon2 重哈希）+ 强制首登改密
        let acc = store.get_by_name("olduser1").await.unwrap();
        assert!(acc.must_change_pw);
        assert!(acc.pass_hash.starts_with("$argon2id$"));
        assert_eq!(acc.reg_time, 1700000000);
        assert_eq!(acc.reg_ip, "127.0.0.1"); // 2130706433 = 0x7F000001
        assert!(
            store
                .verify_password("olduser1", "legacy-pw-1")
                .await
                .unwrap()
        );
        // 首登改密后标记清零
        store
            .change_password("olduser1", "brand-new-pw-9")
            .await
            .unwrap();
        let acc = store.get_by_name("olduser1").await.unwrap();
        assert!(!acc.must_change_pw);
        assert!(
            store
                .verify_password("olduser1", "brand-new-pw-9")
                .await
                .unwrap()
        );
        // 禁用账号未迁移
        assert!(store.get_by_name("disabled1").await.is_err());
        let _ = std::fs::remove_file(&old);
    }

    #[tokio::test]
    async fn import_idempotent_second_run() {
        let old = make_old_db("idem").await;
        let store = AccountStore::open_memory().await.unwrap();
        let r1 = import_accounts(&old, &store).await.unwrap();
        assert_eq!(r1.imported, 2); // olduser1 + dupuser（未预置）
        let r2 = import_accounts(&old, &store).await.unwrap();
        assert_eq!(r2.imported, 0);
        assert_eq!(r2.skipped_existing, 2);
        assert_eq!(store.count().await.unwrap(), 2);
        let _ = std::fs::remove_file(&old);
    }

    #[test]
    fn packed_ip_conversion() {
        assert_eq!(packed_ip(0), "");
        assert_eq!(packed_ip(2130706433), "127.0.0.1");
        assert_eq!(packed_ip(0x0A000001), "10.0.0.1");
    }
}
