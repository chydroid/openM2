//! 日志存储（P3-T04，F8.2/F8.3/F8.5；ADR-0003 SQLite WAL）。
//!
//! 查询契约（log.md §2.3）：多条件 AND；ts 区间闭开 [from, to)；
//! limit 默认 1000、上限 10000；按 ts 升序（同 ts 按 id）。

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{Row, SqlitePool};
use std::str::FromStr;

use crate::record::LogRecord;

/// 内嵌迁移（0001_log.sql）。
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// 查询默认/上限条数。
pub const DEFAULT_LIMIT: u32 = 1000;
pub const MAX_LIMIT: u32 = 10_000;

/// 多条件查询（None=不限；F8.3）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LogQuery {
    pub category: Option<String>,
    pub account: Option<String>,
    pub char: Option<String>,
    pub map: Option<String>,
    pub from_ts: Option<i64>,
    pub to_ts: Option<i64>,
    pub limit: Option<u32>,
}

/// 按类别差异化日志保留策略（BK-04 后续扩展）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RetentionPolicy {
    /// 未单列类别的默认保留天数。
    pub default_days: i64,
    /// 类别 → 保留天数（覆盖 default_days）。
    pub per_category: std::collections::BTreeMap<String, i64>,
}

impl RetentionPolicy {
    /// 某类别在 now_ts 下的过期截止时间戳（ts < cutoff 即过期）。
    pub fn cutoff(&self, category: &str, now_ts: i64) -> i64 {
        let days = self
            .per_category
            .get(category)
            .copied()
            .unwrap_or(self.default_days)
            .max(0);
        now_ts - days.saturating_mul(86_400)
    }
}

/// 存储错误。
#[derive(Debug, thiserror::Error)]
pub enum LogError {
    #[error("sqlx: {0}")]
    Sqlx(#[from] sqlx::Error),
    #[error("migrate: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    #[error("record: {0}")]
    Record(#[from] crate::record::RecordError),
}

/// 日志库句柄。
#[derive(Clone)]
pub struct LogStore {
    pool: SqlitePool,
}

impl LogStore {
    /// 打开（或创建）SQLite 日志库：WAL + busy_timeout，跑迁移。
    pub async fn open(path: &str) -> Result<Self, LogError> {
        let opts = SqliteConnectOptions::from_str(path)?
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .busy_timeout(std::time::Duration::from_secs(5));
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(opts)
            .await?;
        MIGRATOR.run(&pool).await?;
        Ok(Self { pool })
    }

    /// 内存库（测试用；单连接保活）。
    pub async fn open_memory() -> Result<Self, LogError> {
        let opts = SqliteConnectOptions::from_str("sqlite::memory:")?;
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await?;
        MIGRATOR.run(&pool).await?;
        Ok(Self { pool })
    }

    /// 写入一条（先校验分类/级别）。
    pub async fn insert(&self, rec: &LogRecord) -> Result<i64, LogError> {
        rec.validate()?;
        let extra = serde_json::to_string(&rec.extra).expect("extra serializable");
        let r = sqlx::query(
            "INSERT INTO log_record (ts, category, level, account, char, map, conn_id, message, extra)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(rec.ts)
        .bind(&rec.category)
        .bind(&rec.level)
        .bind(&rec.account)
        .bind(&rec.char)
        .bind(&rec.map)
        .bind(rec.conn_id)
        .bind(&rec.message)
        .bind(&extra)
        .execute(&self.pool)
        .await?;
        Ok(r.last_insert_rowid())
    }

    /// 多条件查询（契约见模块注释）。
    pub async fn query(&self, q: &LogQuery) -> Result<Vec<LogRecord>, LogError> {
        let mut sql = String::from("SELECT * FROM log_record WHERE 1=1");
        if q.category.is_some() {
            sql.push_str(" AND category = ?");
        }
        if q.account.is_some() {
            sql.push_str(" AND account = ?");
        }
        if q.char.is_some() {
            sql.push_str(" AND char = ?");
        }
        if q.map.is_some() {
            sql.push_str(" AND map = ?");
        }
        if q.from_ts.is_some() {
            sql.push_str(" AND ts >= ?");
        }
        if q.to_ts.is_some() {
            sql.push_str(" AND ts < ?");
        }
        sql.push_str(" ORDER BY ts, id LIMIT ?");
        let limit = q.limit.unwrap_or(DEFAULT_LIMIT).min(MAX_LIMIT);
        let mut query = sqlx::query(&sql);
        if let Some(v) = &q.category {
            query = query.bind(v);
        }
        if let Some(v) = &q.account {
            query = query.bind(v);
        }
        if let Some(v) = &q.char {
            query = query.bind(v);
        }
        if let Some(v) = &q.map {
            query = query.bind(v);
        }
        if let Some(v) = q.from_ts {
            query = query.bind(v);
        }
        if let Some(v) = q.to_ts {
            query = query.bind(v);
        }
        query = query.bind(limit as i64);
        let rows = query.fetch_all(&self.pool).await?;
        Ok(rows.iter().map(row_to_record).collect())
    }

    /// 导出 JSON-lines（F8.5：与接收 schema 一致，可回放重灌）。
    pub async fn export_jsonl(&self, q: &LogQuery) -> Result<String, LogError> {
        let recs = self.query(q).await?;
        let mut out = String::new();
        for r in recs {
            out.push_str(&r.to_line());
            out.push('\n');
        }
        Ok(out)
    }

    /// 总条数（监控/测试）。
    pub async fn count(&self) -> Result<i64, LogError> {
        let row = sqlx::query("SELECT COUNT(*) AS n FROM log_record")
            .fetch_one(&self.pool)
            .await?;
        Ok(row.get::<i64, _>("n"))
    }

    /// 删除 ts < cutoff 的记录（BK-04 保留策略），返回删除条数。
    pub async fn purge_before(&self, cutoff_ts: i64) -> Result<u64, LogError> {
        let r = sqlx::query("DELETE FROM log_record WHERE ts < ?")
            .bind(cutoff_ts)
            .execute(&self.pool)
            .await?;
        Ok(r.rows_affected())
    }

    /// 按类别差异化保留期清理（BK-04 后续扩展），返回删除总条数。
    /// 对库中实际存在的每个类别，按 `policy.cutoff(category, now_ts)` 删除过期记录。
    pub async fn purge_with_retention(
        &self,
        now_ts: i64,
        policy: &RetentionPolicy,
    ) -> Result<u64, LogError> {
        let rows = sqlx::query("SELECT DISTINCT category FROM log_record")
            .fetch_all(&self.pool)
            .await?;
        let mut total = 0u64;
        for row in rows {
            let cat: String = row.get("category");
            let cutoff = policy.cutoff(&cat, now_ts);
            let r = sqlx::query("DELETE FROM log_record WHERE category = ? AND ts < ?")
                .bind(&cat)
                .bind(cutoff)
                .execute(&self.pool)
                .await?;
            total += r.rows_affected();
        }
        Ok(total)
    }
}

fn row_to_record(row: &sqlx::sqlite::SqliteRow) -> LogRecord {
    let extra: String = row.get("extra");
    LogRecord {
        ts: row.get("ts"),
        category: row.get("category"),
        level: row.get("level"),
        account: row.get("account"),
        char: row.get("char"),
        map: row.get("map"),
        conn_id: row.get("conn_id"),
        message: row.get("message"),
        extra: serde_json::from_str(&extra).unwrap_or_else(|_| serde_json::json!({})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(ts: i64, category: &str, account: &str, char: &str) -> LogRecord {
        LogRecord {
            ts,
            category: category.into(),
            level: "info".into(),
            account: account.into(),
            char: char.into(),
            map: "0".into(),
            conn_id: 1,
            message: format!("{category} at {ts}"),
            extra: serde_json::json!({"k": ts}),
        }
    }

    async fn seeded() -> LogStore {
        let s = LogStore::open_memory().await.unwrap();
        for (ts, cat, acc, ch) in [
            (100, "login", "a1", ""),
            (200, "chat", "a1", "Hero"),
            (300, "trade", "a2", "Mage"),
            (400, "chat", "a2", "Mage"),
            (500, "item", "a1", "Hero"),
        ] {
            s.insert(&rec(ts, cat, acc, ch)).await.unwrap();
        }
        s
    }

    #[tokio::test]
    async fn insert_roundtrip_and_count() {
        let s = LogStore::open_memory().await.unwrap();
        let r = rec(42, "gold", "acc", "Chr");
        let id = s.insert(&r).await.unwrap();
        assert!(id > 0);
        let got = s.query(&LogQuery::default()).await.unwrap();
        assert_eq!(got, vec![r]);
        assert_eq!(s.count().await.unwrap(), 1);
        // 非法分类拒写
        let mut bad = rec(1, "hack", "", "");
        bad.category = "hack".into();
        assert!(s.insert(&bad).await.is_err());
    }

    #[tokio::test]
    async fn query_contract_multi_condition_and_time_range() {
        let s = seeded().await;
        // 单条件
        let q = LogQuery {
            category: Some("chat".into()),
            ..Default::default()
        };
        let got = s.query(&q).await.unwrap();
        assert_eq!(got.iter().map(|r| r.ts).collect::<Vec<_>>(), vec![200, 400]);
        // 多条件 AND
        let q = LogQuery {
            category: Some("chat".into()),
            account: Some("a2".into()),
            ..Default::default()
        };
        assert_eq!(s.query(&q).await.unwrap()[0].ts, 400);
        // 时间区间闭开 [200, 400)
        let q = LogQuery {
            from_ts: Some(200),
            to_ts: Some(400),
            ..Default::default()
        };
        assert_eq!(
            s.query(&q)
                .await
                .unwrap()
                .iter()
                .map(|r| r.ts)
                .collect::<Vec<_>>(),
            vec![200, 300]
        );
        // char + map 组合
        let q = LogQuery {
            char: Some("Hero".into()),
            map: Some("0".into()),
            ..Default::default()
        };
        assert_eq!(s.query(&q).await.unwrap().len(), 2);
        // 无命中
        let q = LogQuery {
            account: Some("ghost".into()),
            ..Default::default()
        };
        assert!(s.query(&q).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn limit_default_and_cap() {
        let s = LogStore::open_memory().await.unwrap();
        for i in 0..(MAX_LIMIT as i64 + 50) {
            s.insert(&rec(i, "other", "", "")).await.unwrap();
        }
        // 默认 1000
        assert_eq!(s.query(&LogQuery::default()).await.unwrap().len(), 1000);
        // 上限 10000（请求更大被截断）
        let q = LogQuery {
            limit: Some(MAX_LIMIT + 999),
            ..Default::default()
        };
        assert_eq!(s.query(&q).await.unwrap().len(), MAX_LIMIT as usize);
        // 升序
        let got = s.query(&q).await.unwrap();
        assert_eq!(got[0].ts, 0);
        assert_eq!(got.last().unwrap().ts, MAX_LIMIT as i64 - 1);
    }

    #[tokio::test]
    async fn export_jsonl_reimportable() {
        let s = seeded().await;
        let q = LogQuery {
            category: Some("chat".into()),
            ..Default::default()
        };
        let text = s.export_jsonl(&q).await.unwrap();
        assert_eq!(text.lines().count(), 2);
        // 重灌到另一个库：逐行解析+写入，内容一致
        let s2 = LogStore::open_memory().await.unwrap();
        for line in text.lines() {
            let r = LogRecord::parse_line(line).unwrap();
            s2.insert(&r).await.unwrap();
        }
        assert_eq!(
            s2.query(&LogQuery::default()).await.unwrap(),
            s.query(&q).await.unwrap()
        );
    }

    #[tokio::test]
    async fn purge_before_retention() {
        let s = seeded().await; // ts 100..500
        // 删除 ts < 300：剩 300/400/500
        assert_eq!(s.purge_before(300).await.unwrap(), 2);
        assert_eq!(s.count().await.unwrap(), 3);
        assert_eq!(
            s.query(&LogQuery::default())
                .await
                .unwrap()
                .iter()
                .map(|r| r.ts)
                .collect::<Vec<_>>(),
            vec![300, 400, 500]
        );
        // 幂等：再删无命中
        assert_eq!(s.purge_before(300).await.unwrap(), 0);
        // 全部清空
        assert_eq!(s.purge_before(1000).await.unwrap(), 3);
        assert_eq!(s.count().await.unwrap(), 0);
    }

    #[tokio::test]
    async fn purge_with_retention_per_category() {
        let s = seeded().await; // ts 100(login) 200(chat) 300(trade) 400(chat) 500(item)
        let now_ts = 500 + 86_400;
        let mut policy = RetentionPolicy {
            default_days: 1,
            ..Default::default()
        };
        policy.per_category.insert("chat".into(), 0); // 立即过期
        policy.per_category.insert("login".into(), 2); // 2 天保留（未过期）
        // chat: cutoff=now_ts → 200/400 删除（2）
        // trade: 默认 1 天 → cutoff 500 → 300 删除（1）
        // login: 2 天 → cutoff <100 保留；item: 默认 cutoff 500 → 500 保留（严格 <）
        assert_eq!(s.purge_with_retention(now_ts, &policy).await.unwrap(), 3);
        assert_eq!(
            s.query(&LogQuery::default())
                .await
                .unwrap()
                .iter()
                .map(|r| r.ts)
                .collect::<Vec<_>>(),
            vec![100, 500]
        );
        // 幂等：再清无命中
        assert_eq!(s.purge_with_retention(now_ts, &policy).await.unwrap(), 0);
    }

    #[test]
    fn retention_policy_cutoff() {
        let mut p = RetentionPolicy {
            default_days: 30,
            ..Default::default()
        };
        p.per_category.insert("chat".into(), 7);
        p.per_category.insert("negative".into(), -5);
        let now = 1_000_000i64;
        assert_eq!(p.cutoff("chat", now), now - 7 * 86_400);
        assert_eq!(p.cutoff("login", now), now - 30 * 86_400);
        // 负数按 0 处理（立即过期）
        assert_eq!(p.cutoff("negative", now), now);
    }

    #[tokio::test]
    async fn file_db_migration_replayable() {
        // 目录名含纳秒时间戳，避免 PID 复用或上次失败残留的 log.db 污染计数断言。
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("openm2_log_test_{}_{}", std::process::id(), nonce));
        std::fs::create_dir_all(&dir).unwrap();
        let url = format!("sqlite://{}", dir.join("log.db").display());
        {
            let s = LogStore::open(&url).await.unwrap();
            s.insert(&rec(1, "login", "persist", "")).await.unwrap();
        }
        {
            let s = LogStore::open(&url).await.unwrap();
            assert_eq!(s.count().await.unwrap(), 1);
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
