//! account 存储（P1-T04：CRUD + argon2；ADR-0003 D1/D2/D4；SQLite 单后端）。
//!
//! SQLite WAL 单后端；池统一 sqlx SqlitePool；查询用运行时 API（无编译期 DATABASE_URL 依赖）。

use openm2_core::AccountId;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteRow};
use sqlx::{Row, SqlitePool};
use std::str::FromStr;

use crate::error::DbError;
use crate::password;

/// 内嵌迁移（SQLite 方言，migrations/）。
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// account 表行（详细规划 §5.2）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub id: AccountId,
    pub name: String,
    pub pass_hash: String,
    pub l2_password: String,
    pub quiz1: String,
    pub answer1: String,
    pub quiz2: String,
    pub answer2: String,
    pub ban_until: i64,
    pub must_change_pw: bool,
    pub reg_ip: String,
    pub reg_time: i64,
    pub last_login_ip: String,
    pub last_login_time: i64,
    pub error_count: i64,
}

/// 注册输入。
#[derive(Debug, Clone)]
pub struct NewAccount<'a> {
    pub name: &'a str,
    pub password: &'a str,
    pub quiz1: &'a str,
    pub answer1: &'a str,
    pub quiz2: &'a str,
    pub answer2: &'a str,
    pub reg_ip: &'a str,
    pub reg_time: i64,
}

/// 账号库句柄。
#[derive(Clone)]
pub struct AccountStore {
    pool: SqlitePool,
}

impl AccountStore {
    /// 打开（或创建）SQLite 账号库：WAL + 外键 + busy_timeout，跑迁移。
    /// SqliteConnectOptions 仅认无 authority 的 sqlite:<path> URL；
    /// 上游 build_url 对 Windows 绝对路径生成 sqlite://D:\...（盘符被当
    /// host:port → InvalidPort），故规范化路径与反斜杠后直接构造选项。
    pub async fn open(path: &str) -> Result<Self, DbError> {
        let raw = path
            .trim_start_matches("sqlite://")
            .trim_start_matches("sqlite:")
            .replace('\\', "/");
        let url = if raw.contains('?') {
            format!("sqlite:{raw}")
        } else {
            format!("sqlite:{raw}?mode=rwc")
        };
        let opts = SqliteConnectOptions::from_str(&url)?
            .create_if_missing(true)
            .foreign_keys(true)
            .busy_timeout(std::time::Duration::from_secs(5))
            .journal_mode(SqliteJournalMode::Wal);
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(opts)
            .await?;
        MIGRATOR.run(&pool).await?;
        Ok(Self { pool })
    }

    /// 内存库（测试用；单连接保活）。
    /// 必须禁用连接回收：sqlx 默认 max_lifetime=30min，回收后新建的
    /// `sqlite::memory:` 连接是独立空库（表全丢）——soak 1800s 边界实证。
    pub async fn open_memory() -> Result<Self, DbError> {
        let opts = SqliteConnectOptions::from_str("sqlite::memory:")?;
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .max_lifetime(None)
            .idle_timeout(None)
            .connect_with(opts)
            .await?;
        MIGRATOR.run(&pool).await?;
        Ok(Self { pool })
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// 注册：名字唯一冲突 → AlreadyExists；密码 argon2 哈希。
    pub async fn create(&self, new: NewAccount<'_>) -> Result<AccountId, DbError> {
        let hash = password::hash_password_async(new.password).await?;
        // 自增 ID 必须与 INSERT 同连接取回（last_insert_rowid 是连接级状态）。
        let mut conn = self.pool.acquire().await?;
        let res = sqlx::query(
            "INSERT INTO account (name, pass_hash, quiz1, answer1, quiz2, answer2, reg_ip, reg_time)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(new.name)
        .bind(&hash)
        .bind(new.quiz1)
        .bind(new.answer1)
        .bind(new.quiz2)
        .bind(new.answer2)
        .bind(new.reg_ip)
        .bind(new.reg_time)
        .execute(&mut *conn)
        .await;
        match res {
            Ok(r) => {
                // sqlx-sqlite 直接回填 last_insert_rowid；保守回退同连接补查
                let id = match r.last_insert_rowid() {
                    0 => {
                        sqlx::query_scalar::<_, i64>("SELECT last_insert_rowid()")
                            .fetch_one(&mut *conn)
                            .await? as u64
                    }
                    v => v as u64,
                };
                Ok(AccountId(id))
            }
            Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
                Err(DbError::AlreadyExists(new.name.to_string()))
            }
            Err(e) => Err(e.into()),
        }
    }

    /// 按名字查账号。
    pub async fn get_by_name(&self, name: &str) -> Result<Account, DbError> {
        let row = sqlx::query("SELECT * FROM account WHERE name = ?")
            .bind(name)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| DbError::NotFound(name.to_string()))?;
        Ok(row_to_account(&row))
    }

    /// 校验密码（不更新登录信息；登录流程由 login 服务编排）。
    pub async fn verify_password(&self, name: &str, pw: &str) -> Result<bool, DbError> {
        let acc = self.get_by_name(name).await?;
        password::verify_password_async(pw, &acc.pass_hash).await
    }

    /// 改密（重新哈希；清 must_change_pw）。
    pub async fn change_password(&self, name: &str, new_pw: &str) -> Result<(), DbError> {
        let hash = password::hash_password_async(new_pw).await?;
        let r = sqlx::query("UPDATE account SET pass_hash = ?, must_change_pw = 0 WHERE name = ?")
            .bind(&hash)
            .bind(name)
            .execute(&self.pool)
            .await?;
        if r.rows_affected() == 0 {
            return Err(DbError::NotFound(name.to_string()));
        }
        Ok(())
    }

    /// 设置/清除二级密码（空串=清除）。
    pub async fn set_l2_password(&self, name: &str, l2: &str) -> Result<(), DbError> {
        let stored = if l2.is_empty() {
            String::new()
        } else {
            password::hash_password_async(l2).await?
        };
        let r = sqlx::query("UPDATE account SET l2_password = ? WHERE name = ?")
            .bind(&stored)
            .bind(name)
            .execute(&self.pool)
            .await?;
        if r.rows_affected() == 0 {
            return Err(DbError::NotFound(name.to_string()));
        }
        Ok(())
    }

    /// 校验二级密码（未设置恒 true）。
    pub async fn verify_l2_password(&self, name: &str, l2: &str) -> Result<bool, DbError> {
        let acc = self.get_by_name(name).await?;
        if acc.l2_password.is_empty() {
            return Ok(true);
        }
        password::verify_password_async(l2, &acc.l2_password).await
    }

    /// 记录登录成功（IP/时间，清错误计数）。
    pub async fn record_login(&self, name: &str, ip: &str, time: i64) -> Result<(), DbError> {
        let r = sqlx::query(
            "UPDATE account SET last_login_ip = ?, last_login_time = ?, error_count = 0 WHERE name = ?",
        )
        .bind(ip)
        .bind(time)
        .bind(name)
        .execute(&self.pool)
        .await?;
        if r.rows_affected() == 0 {
            return Err(DbError::NotFound(name.to_string()));
        }
        Ok(())
    }

    /// 错误计数 +1，返回新值（登录失败限频用，login.md §3 2009 分支）。
    pub async fn bump_error_count(&self, name: &str) -> Result<i64, DbError> {
        let r = sqlx::query("UPDATE account SET error_count = error_count + 1 WHERE name = ?")
            .bind(name)
            .execute(&self.pool)
            .await?;
        if r.rows_affected() == 0 {
            return Err(DbError::NotFound(name.to_string()));
        }
        Ok(self.get_by_name(name).await?.error_count)
    }

    /// 封禁到指定 Unix 秒（0=解封）。
    pub async fn set_ban(&self, name: &str, until: i64) -> Result<(), DbError> {
        let r = sqlx::query("UPDATE account SET ban_until = ? WHERE name = ?")
            .bind(until)
            .bind(name)
            .execute(&self.pool)
            .await?;
        if r.rows_affected() == 0 {
            return Err(DbError::NotFound(name.to_string()));
        }
        Ok(())
    }

    /// 删除账号（管理操作）。
    pub async fn delete(&self, name: &str) -> Result<(), DbError> {
        let r = sqlx::query("DELETE FROM account WHERE name = ?")
            .bind(name)
            .execute(&self.pool)
            .await?;
        if r.rows_affected() == 0 {
            return Err(DbError::NotFound(name.to_string()));
        }
        Ok(())
    }

    /// 账号总数（监控/测试）。
    pub async fn count(&self) -> Result<i64, DbError> {
        let row = sqlx::query("SELECT COUNT(*) AS n FROM account")
            .fetch_one(&self.pool)
            .await?;
        Ok(row.get::<i64, _>("n"))
    }

    /// 解锁账号（P3-T08）：清错误计数。
    /// 语义对应原版 SqliteAccountDB `unlock_Account`
    /// （update Account set LastActionTick=0, ErrorCount=0 where Account=?，
    /// 证据 LoginSrv_fullmem.bin+0xf3f9c）；OpenM2 无 LastActionTick 列，仅清 error_count。
    pub async fn unlock(&self, name: &str) -> Result<(), DbError> {
        let r = sqlx::query("UPDATE account SET error_count = 0 WHERE name = ?")
            .bind(name)
            .execute(&self.pool)
            .await?;
        if r.rows_affected() == 0 {
            return Err(DbError::NotFound(name.to_string()));
        }
        Ok(())
    }

    /// 账号简表（P3-T08）：(name, ban_until)，按 id 升序。
    /// 语义对应原版 `get_all_Account`（select Account, Disable from Account，
    /// 证据 LoginSrv_fullmem.bin+0xf4008）；Disable 映射为 ban_until。
    pub async fn list_brief(&self) -> Result<Vec<(String, i64)>, DbError> {
        let rows = sqlx::query("SELECT name, ban_until FROM account ORDER BY id")
            .fetch_all(&self.pool)
            .await?;
        Ok(rows
            .iter()
            .map(|r| (r.get::<String, _>("name"), r.get::<i64, _>("ban_until")))
            .collect())
    }
}

impl AccountStore {
    /// 保存 5500 注册扩展资料（0007_account_ext.sql）。
    pub async fn save_account_ext(
        &self,
        account_id: AccountId,
        ext: &AccountExt,
    ) -> Result<(), DbError> {
        sqlx::query(
            "INSERT INTO account_ext (account_id, birthday, phone, quiz2_text, answer2_ext, referrer)              VALUES (?1, ?2, ?3, ?4, ?5, ?6)              ON CONFLICT(account_id) DO UPDATE SET birthday=excluded.birthday, phone=excluded.phone,              quiz2_text=excluded.quiz2_text, answer2_ext=excluded.answer2_ext, referrer=excluded.referrer",
        )
        .bind(account_id.0 as i64)
        .bind(&ext.birthday)
        .bind(&ext.phone)
        .bind(&ext.quiz2_text)
        .bind(&ext.answer2_ext)
        .bind(&ext.referrer)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// 读取扩展资料（不存在时返回全空默认）。
    pub async fn get_account_ext(&self, account_id: AccountId) -> Result<AccountExt, DbError> {
        let row = sqlx::query(
            "SELECT birthday, phone, quiz2_text, answer2_ext, referrer FROM account_ext WHERE account_id = ?1",
        )
        .bind(account_id.0 as i64)
        .fetch_optional(&self.pool)
        .await?;
        Ok(match row {
            Some(r) => AccountExt {
                birthday: r.get("birthday"),
                phone: r.get("phone"),
                quiz2_text: r.get("quiz2_text"),
                answer2_ext: r.get("answer2_ext"),
                referrer: r.get("referrer"),
            },
            None => AccountExt::default(),
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccountExt {
    pub birthday: String,
    pub phone: String,
    pub quiz2_text: String,
    pub answer2_ext: String,
    pub referrer: String,
}

fn row_to_account(row: &SqliteRow) -> Account {
    Account {
        id: AccountId(row.get::<i64, _>("id") as u64),
        name: row.get("name"),
        pass_hash: row.get("pass_hash"),
        l2_password: row.get("l2_password"),
        quiz1: row.get("quiz1"),
        answer1: row.get("answer1"),
        quiz2: row.get("quiz2"),
        answer2: row.get("answer2"),
        ban_until: row.get("ban_until"),
        must_change_pw: row.get::<i64, _>("must_change_pw") != 0,
        reg_ip: row.get("reg_ip"),
        reg_time: row.get("reg_time"),
        last_login_ip: row.get("last_login_ip"),
        last_login_time: row.get("last_login_time"),
        error_count: row.get("error_count"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new_account<'a>(name: &'a str) -> NewAccount<'a> {
        NewAccount {
            name,
            password: "pass-1234",
            quiz1: "q1",
            answer1: "a1",
            quiz2: "q2",
            answer2: "a2",
            reg_ip: "127.0.0.1",
            reg_time: 1000,
        }
    }

    #[tokio::test]
    async fn create_get_verify_delete() {
        let store = AccountStore::open_memory().await.unwrap();
        let id = store.create(new_account("tester01")).await.unwrap();
        assert!(!id.is_none());
        let acc = store.get_by_name("tester01").await.unwrap();
        assert_eq!(acc.id, id);
        assert_eq!(acc.reg_ip, "127.0.0.1");
        assert!(acc.pass_hash.starts_with("$argon2id$"));
        assert!(
            store
                .verify_password("tester01", "pass-1234")
                .await
                .unwrap()
        );
        assert!(!store.verify_password("tester01", "bad").await.unwrap());
        store.delete("tester01").await.unwrap();
        assert!(matches!(
            store.get_by_name("tester01").await,
            Err(DbError::NotFound(_))
        ));
        assert_eq!(store.count().await.unwrap(), 0);
    }

    #[tokio::test]
    async fn duplicate_name_rejected() {
        let store = AccountStore::open_memory().await.unwrap();
        store.create(new_account("dupuser")).await.unwrap();
        assert!(matches!(
            store.create(new_account("dupuser")).await,
            Err(DbError::AlreadyExists(_))
        ));
        assert_eq!(store.count().await.unwrap(), 1);
    }

    #[tokio::test]
    async fn change_password_and_l2() {
        let store = AccountStore::open_memory().await.unwrap();
        store.create(new_account("pwuser")).await.unwrap();
        store.change_password("pwuser", "new-pass-9").await.unwrap();
        assert!(!store.verify_password("pwuser", "pass-1234").await.unwrap());
        assert!(store.verify_password("pwuser", "new-pass-9").await.unwrap());
        // 二级密码：未设置恒 true；设置后校验
        assert!(
            store
                .verify_l2_password("pwuser", "anything")
                .await
                .unwrap()
        );
        store.set_l2_password("pwuser", "l2-4321").await.unwrap();
        assert!(store.verify_l2_password("pwuser", "l2-4321").await.unwrap());
        assert!(!store.verify_l2_password("pwuser", "wrong").await.unwrap());
        store.set_l2_password("pwuser", "").await.unwrap();
        assert!(
            store
                .verify_l2_password("pwuser", "anything")
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn login_record_error_count_ban() {
        let store = AccountStore::open_memory().await.unwrap();
        store.create(new_account("loginuser")).await.unwrap();
        assert_eq!(store.bump_error_count("loginuser").await.unwrap(), 1);
        assert_eq!(store.bump_error_count("loginuser").await.unwrap(), 2);
        store
            .record_login("loginuser", "10.0.0.9", 2000)
            .await
            .unwrap();
        let acc = store.get_by_name("loginuser").await.unwrap();
        assert_eq!(acc.error_count, 0);
        assert_eq!(acc.last_login_ip, "10.0.0.9");
        assert_eq!(acc.last_login_time, 2000);
        store.set_ban("loginuser", 9999).await.unwrap();
        assert_eq!(
            store.get_by_name("loginuser").await.unwrap().ban_until,
            9999
        );
        store.set_ban("loginuser", 0).await.unwrap();
        assert_eq!(store.get_by_name("loginuser").await.unwrap().ban_until, 0);
    }

    #[tokio::test]
    async fn migration_replayable_on_file_db() {
        // 迁移可重放：同一文件库打开两次，数据保留、迁移不重复执行
        let dir = std::env::temp_dir().join(format!("openm2_db_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("account.db");
        let url = format!("sqlite://{}", path.display());
        {
            let store = AccountStore::open(&url).await.unwrap();
            store.create(new_account("persist01")).await.unwrap();
        }
        {
            let store = AccountStore::open(&url).await.unwrap();
            assert!(
                store
                    .verify_password("persist01", "pass-1234")
                    .await
                    .unwrap()
            );
            assert_eq!(store.count().await.unwrap(), 1);
            // WAL 模式确证
            let row = sqlx::query("PRAGMA journal_mode")
                .fetch_one(store.pool())
                .await
                .unwrap();
            assert_eq!(row.get::<String, _>(0), "wal");
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn not_found_paths() {
        let store = AccountStore::open_memory().await.unwrap();
        assert!(matches!(
            store.change_password("ghost", "x").await,
            Err(DbError::NotFound(_))
        ));
        assert!(matches!(
            store.record_login("ghost", "ip", 0).await,
            Err(DbError::NotFound(_))
        ));
        assert!(matches!(
            store.bump_error_count("ghost").await,
            Err(DbError::NotFound(_))
        ));
        assert!(matches!(
            store.delete("ghost").await,
            Err(DbError::NotFound(_))
        ));
    }
}
