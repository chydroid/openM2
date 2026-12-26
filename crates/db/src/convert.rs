//! P3-T07 convert-db v1（F12.8）：SQLite↔MySQL 互转，校验和一致。
//!
//! 设计：
//! - 规范化导出：显式列序（与迁移 DDL 一致）、按 id 升序；每字段长度前缀编码
//!   后喂 sha256，跨后端字节级可比（整数统一十进制文本，文本 UTF-8 原样）。
//! - 复制：显式 id 逐行 INSERT（先 account 后 character 满足 FK）；
//!   目标库必须为空（两表 count=0），避免主键/唯一冲突与半合并状态。
//! - 占位符统一 `?`（sqlx Any 对 MySQL/SQLite 均支持）；表名反引号两方言通用。
//! - MySQL 实库验证环境门控（OPENM2_MYSQL_URL，同 tests/mysql_backend.rs）；
//!   单测用 SQLite→SQLite 文件库往返证明校验和语义。

use sha2::{Digest, Sha256};
use sqlx::any::AnyRow;
use sqlx::{AnyPool, Row};

use crate::account::AccountStore;
use crate::error::DbError;

/// 列规范：(列名, 是否文本)。顺序即规范化导出顺序，与迁移 DDL 对齐。
const ACCOUNT_COLS: &[(&str, bool)] = &[
    ("id", false),
    ("name", true),
    ("pass_hash", true),
    ("salt", true),
    ("l2_password", true),
    ("quiz1", true),
    ("answer1", true),
    ("quiz2", true),
    ("answer2", true),
    ("real_name_state", false),
    ("anti_addiction", false),
    ("ban_until", false),
    ("must_change_pw", false),
    ("reg_ip", true),
    ("reg_time", false),
    ("last_login_ip", true),
    ("last_login_time", false),
    ("error_count", false),
];

const CHARACTER_COLS: &[(&str, bool)] = &[
    ("id", false),
    ("account_id", false),
    ("name", true),
    ("job", false),
    ("sex", false),
    ("hair", false),
    ("level", false),
    ("map", true),
    ("x", false),
    ("y", false),
    ("hp", false),
    ("mp", false),
    ("exp", false),
    ("create_time", false),
    ("last_online", false),
    ("deleted_at", false),
    ("mute_until", false),
];

#[derive(Debug, Clone, PartialEq, Eq)]
enum Val {
    I(i64),
    T(String),
}

impl Val {
    fn bytes(&self) -> Vec<u8> {
        match self {
            Val::I(i) => i.to_string().into_bytes(),
            Val::T(s) => s.as_bytes().to_vec(),
        }
    }
}

/// 转换报告：行数 + 目标库校验和（与源一致才算成功）。
#[derive(Debug, Clone)]
pub struct ConvertReport {
    pub accounts: usize,
    pub characters: usize,
    pub checksum: String,
}

/// 按 URL 打开任一端（sqlite 路径/URL 或 mysql://），跑对应方言迁移。
pub async fn open_pool(url: &str) -> Result<AnyPool, DbError> {
    if url.starts_with("mysql://") {
        Ok(AccountStore::open_mysql(url).await?.pool().clone())
    } else {
        Ok(AccountStore::open(url).await?.pool().clone())
    }
}

async fn read_table(
    pool: &AnyPool,
    table: &str,
    cols: &[(&str, bool)],
) -> Result<Vec<Vec<Val>>, DbError> {
    let collist = cols
        .iter()
        .map(|(c, _)| format!("`{c}`"))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!("SELECT {collist} FROM `{table}` ORDER BY id");
    let rows: Vec<AnyRow> = sqlx::query(&sql).fetch_all(pool).await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let mut vals = Vec::with_capacity(cols.len());
        for (name, is_text) in cols {
            vals.push(if *is_text {
                Val::T(row.try_get::<String, _>(*name)?)
            } else {
                Val::I(row.try_get::<i64, _>(*name)?)
            });
        }
        out.push(vals);
    }
    Ok(out)
}

fn hash_table(h: &mut Sha256, table: &str, rows: &[Vec<Val>]) {
    h.update(table.as_bytes());
    h.update(b"\n");
    for row in rows {
        for v in row {
            let b = v.bytes();
            h.update((b.len() as u64).to_le_bytes());
            h.update(&b);
        }
        h.update(b"\x1e"); // 行界
    }
}

/// 全库规范化校验和（account + character，hex sha256）。
pub async fn checksum(pool: &AnyPool) -> Result<String, DbError> {
    let accounts = read_table(pool, "account", ACCOUNT_COLS).await?;
    let characters = read_table(pool, "character", CHARACTER_COLS).await?;
    let mut h = Sha256::new();
    hash_table(&mut h, "account", &accounts);
    hash_table(&mut h, "character", &characters);
    Ok(format!("{:x}", h.finalize()))
}

async fn copy_table(
    src: &[Vec<Val>],
    dst: &AnyPool,
    table: &str,
    cols: &[(&str, bool)],
) -> Result<(), DbError> {
    if src.is_empty() {
        return Ok(());
    }
    let collist = cols
        .iter()
        .map(|(c, _)| format!("`{c}`"))
        .collect::<Vec<_>>()
        .join(", ");
    let placeholders = vec!["?"; cols.len()].join(", ");
    let sql = format!("INSERT INTO `{table}` ({collist}) VALUES ({placeholders})");
    for row in src {
        let mut q = sqlx::query(&sql);
        for v in row {
            q = match v {
                Val::I(i) => q.bind(*i),
                Val::T(s) => q.bind(s.clone()),
            };
        }
        q.execute(dst).await?;
    }
    Ok(())
}

/// 互转：src → dst（目标必须为空）。复制后双端校验和必须一致，否则报错。
pub async fn convert(src: &AnyPool, dst: &AnyPool) -> Result<ConvertReport, DbError> {
    for table in ["account", "character"] {
        let n: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM `{table}`"))
            .fetch_one(dst)
            .await?;
        if n != 0 {
            return Err(DbError::AlreadyExists(format!(
                "convert target not empty: {table} has {n} rows"
            )));
        }
    }
    let accounts = read_table(src, "account", ACCOUNT_COLS).await?;
    let characters = read_table(src, "character", CHARACTER_COLS).await?;
    // 先 account 后 character：满足外键。
    copy_table(&accounts, dst, "account", ACCOUNT_COLS).await?;
    copy_table(&characters, dst, "character", CHARACTER_COLS).await?;
    let src_sum = checksum(src).await?;
    let dst_sum = checksum(dst).await?;
    if src_sum != dst_sum {
        return Err(DbError::ChecksumMismatch(src_sum, dst_sum));
    }
    Ok(ConvertReport {
        accounts: accounts.len(),
        characters: characters.len(),
        checksum: dst_sum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character::{CharacterStore, NewCharacter, Progress};
    use crate::account::NewAccount;
    use openm2_core::MapPoint;

    fn acc(name: &str) -> NewAccount<'_> {
        NewAccount {
            name,
            password: "pw-123456",
            quiz1: "q",
            answer1: "a",
            quiz2: "",
            answer2: "",
            reg_ip: "127.0.0.1",
            reg_time: 1,
        }
    }

    async fn seed(src: &AccountStore) -> (crate::CharacterStore, u64) {
        let aid = src.create(acc("convuser")).await.unwrap();
        src.set_ban("convuser", 9999).await.unwrap();
        src.bump_error_count("convuser").await.unwrap();
        let chars = CharacterStore::from_pool(src.pool().clone());
        let cid = chars
            .create(NewCharacter {
                account_id: aid,
                name: "ConvHero",
                job: 1,
                sex: 0,
                hair: 2,
                map: "0",
                pos: MapPoint::new(5, 6),
                create_time: 10,
            })
            .await
            .unwrap();
        chars
            .save_progress(
                cid,
                Progress {
                    map: "1",
                    pos: MapPoint::new(11, 22),
                    level: 9,
                    hp: 40,
                    mp: 30,
                    exp: 12345,
                    now: 500,
                },
            )
            .await
            .unwrap();
        chars.set_mute(cid, 8888).await.unwrap();
        // 软删角色也要完整搬运（deleted_at 语义保留）
        let cid2 = chars
            .create(NewCharacter {
                account_id: aid,
                name: "ConvDead",
                job: 2,
                sex: 1,
                hair: 0,
                map: "0",
                pos: MapPoint::new(1, 1),
                create_time: 20,
            })
            .await
            .unwrap();
        chars.soft_delete(cid2, aid, 600).await.unwrap();
        (chars, aid.0)
    }

    fn temp_dst(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "openm2_convert_{tag}_{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("dst.db")
    }

    /// F12.8 验收测试名：tools_convert_db_checksum。
    #[tokio::test]
    async fn tools_convert_db_checksum() {
        let src = AccountStore::open_memory().await.unwrap();
        seed(&src).await;
        let dst_path = temp_dst("roundtrip");
        let dst = open_pool(dst_path.to_str().unwrap()).await.unwrap();
        let report = convert(src.pool(), &dst).await.unwrap();
        assert_eq!((report.accounts, report.characters), (1, 2));
        let src_sum = checksum(src.pool()).await.unwrap();
        let dst_sum = checksum(&dst).await.unwrap();
        assert_eq!(src_sum, dst_sum);
        assert_eq!(report.checksum, dst_sum);
        // 目标非空 → 拒绝二次转换
        assert!(matches!(
            convert(src.pool(), &dst).await,
            Err(DbError::AlreadyExists(_))
        ));
        // 数据变更 → 校验和必须变化（敏感性）
        sqlx::query("UPDATE account SET error_count = error_count + 1")
            .execute(&dst)
            .await
            .unwrap();
        assert_ne!(checksum(&dst).await.unwrap(), src_sum);
        drop(dst);
        let _ = std::fs::remove_dir_all(dst_path.parent().unwrap());
    }

    #[tokio::test]
    async fn empty_db_checksum_stable_and_convert_noop() {
        let a = AccountStore::open_memory().await.unwrap();
        let b = AccountStore::open_memory().await.unwrap();
        let sa = checksum(a.pool()).await.unwrap();
        assert_eq!(sa, checksum(b.pool()).await.unwrap());
        let report = convert(a.pool(), b.pool()).await.unwrap();
        assert_eq!((report.accounts, report.characters), (0, 0));
        assert_eq!(report.checksum, sa);
    }

    #[tokio::test]
    async fn mysql_roundtrip_env_gated() {
        let Ok(url) = std::env::var("OPENM2_MYSQL_URL") else {
            eprintln!("SKIP mysql_roundtrip: OPENM2_MYSQL_URL not set");
            return;
        };
        if url.is_empty() {
            return;
        }
        let src = AccountStore::open_memory().await.unwrap();
        seed(&src).await;
        let dst = open_pool(&url).await.unwrap();
        // 实库可能残留上轮数据：仅当为空时执行（与 convert 语义一致）
        match convert(src.pool(), &dst).await {
            Ok(report) => {
                assert_eq!(report.checksum, checksum(src.pool()).await.unwrap());
                // 清理：显式 id 已知，按名字删
                sqlx::query("DELETE FROM `character` WHERE name IN ('ConvHero','ConvDead')")
                    .execute(&dst)
                    .await
                    .unwrap();
                sqlx::query("DELETE FROM account WHERE name = 'convuser'")
                    .execute(&dst)
                    .await
                    .unwrap();
            }
            Err(DbError::AlreadyExists(_)) => {
                eprintln!("SKIP mysql_roundtrip: target not empty");
            }
            Err(e) => panic!("mysql convert failed: {e}"),
        }
    }
}