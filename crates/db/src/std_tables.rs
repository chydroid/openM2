//! 静态定义表存储（F7.11，P2-T05；详细规划 §5.2）。
//!
//! std_items/std_monsters/std_magic/std_maps：对齐 StdItems.DB/Monster.DB/
//! Magic.DB/MapInfo 的 DBC 语义（净室：仅结构，不含原版数据）。
//! std_idx 为 DBC 行索引（1-based，0 保留）；convert-dbc 转换后 upsert 导入，
//! 重复导入幂等（同 idx 覆盖）。std_items 行复用 core::StdItem（含 validate）。

use openm2_core::item::StdItem;
use sqlx::any::AnyPoolOptions;
use sqlx::{AnyPool, Row};
use std::str::FromStr;

use crate::account::MIGRATOR;
use crate::error::DbError;

/// 怪物静态定义（Monster.DB 语义骨架）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StdMonster {
    pub std_idx: u32,
    pub name: String,
    pub level: u16,
    pub hp: u32,
    pub exp: u32,
    /// 主动攻击（m2 mob AI 用）。
    pub aggressive: bool,
}

/// 技能静态定义（Magic.DB 语义骨架）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StdMagic {
    pub std_idx: u32,
    pub name: String,
    /// 职业限制（0=战 1=法 2=道；255=通用，净室约定）。
    pub job: u8,
    pub need_level: u16,
    pub mp_cost: u16,
}

/// 地图静态定义（MapInfo 语义骨架；name 为地图标识）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StdMap {
    pub name: String,
    pub width: u16,
    pub height: u16,
    /// 黑暗地图（需蜡烛/火把）。
    pub dark: bool,
}

/// 静态定义表句柄（与 AccountStore 共库或独立库均可）。
#[derive(Clone)]
pub struct StdTables {
    pool: AnyPool,
}

impl StdTables {
    /// 借用已有池（表由 MIGRATOR 0004 建立）。
    pub fn from_pool(pool: AnyPool) -> Self {
        Self { pool }
    }

    /// 内存库（测试用）。
    pub async fn open_memory() -> Result<Self, DbError> {
        sqlx::any::install_default_drivers();
        let opts = sqlx::any::AnyConnectOptions::from_str("sqlite::memory:")?;
        let pool = AnyPoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await?;
        MIGRATOR.run(&pool).await?;
        Ok(Self { pool })
    }

    pub fn pool(&self) -> &AnyPool {
        &self.pool
    }

    // ---- std_items ----

    /// upsert（validate 失败拒绝；同 idx 覆盖 → 导入幂等）。
    pub async fn upsert_item(&self, it: &StdItem) -> Result<(), DbError> {
        it.validate()
            .map_err(|e| DbError::LimitReached(format!("std_item invalid: {e}")))?;
        if it.std_idx == 0 {
            return Err(DbError::LimitReached("std_idx 0 reserved".into()));
        }
        sqlx::query(
            "INSERT INTO std_items (std_idx, name, weight, dura_max, stackable, overlap) \
             VALUES (?, ?, ?, ?, ?, ?) \
             ON CONFLICT(std_idx) DO UPDATE SET name=excluded.name, weight=excluded.weight, \
             dura_max=excluded.dura_max, stackable=excluded.stackable, overlap=excluded.overlap",
        )
        .bind(it.std_idx as i64)
        .bind(&it.name)
        .bind(it.weight as i64)
        .bind(it.dura_max as i64)
        .bind(it.stackable as i64)
        .bind(it.overlap as i64)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn get_item(&self, std_idx: u32) -> Result<StdItem, DbError> {
        let row = sqlx::query(
            "SELECT std_idx, name, weight, dura_max, stackable, overlap FROM std_items WHERE std_idx = ?",
        )
        .bind(std_idx as i64)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| DbError::NotFound(format!("std_items[{std_idx}]")))?;
        Ok(StdItem {
            std_idx: row.try_get::<i64, _>("std_idx")? as u32,
            name: row.try_get("name")?,
            weight: row.try_get::<i64, _>("weight")? as u8,
            dura_max: row.try_get::<i64, _>("dura_max")? as u16,
            stackable: row.try_get::<i64, _>("stackable")? != 0,
            overlap: row.try_get::<i64, _>("overlap")? as u32,
        })
    }

    // ---- std_monsters ----

    pub async fn upsert_monster(&self, m: &StdMonster) -> Result<(), DbError> {
        if m.std_idx == 0 || m.name.is_empty() {
            return Err(DbError::LimitReached("monster idx/name invalid".into()));
        }
        sqlx::query(
            "INSERT INTO std_monsters (std_idx, name, level, hp, exp, aggressive) \
             VALUES (?, ?, ?, ?, ?, ?) \
             ON CONFLICT(std_idx) DO UPDATE SET name=excluded.name, level=excluded.level, \
             hp=excluded.hp, exp=excluded.exp, aggressive=excluded.aggressive",
        )
        .bind(m.std_idx as i64)
        .bind(&m.name)
        .bind(m.level as i64)
        .bind(m.hp as i64)
        .bind(m.exp as i64)
        .bind(m.aggressive as i64)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn get_monster(&self, std_idx: u32) -> Result<StdMonster, DbError> {
        let row = sqlx::query(
            "SELECT std_idx, name, level, hp, exp, aggressive FROM std_monsters WHERE std_idx = ?",
        )
        .bind(std_idx as i64)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| DbError::NotFound(format!("std_monsters[{std_idx}]")))?;
        Ok(StdMonster {
            std_idx: row.try_get::<i64, _>("std_idx")? as u32,
            name: row.try_get("name")?,
            level: row.try_get::<i64, _>("level")? as u16,
            hp: row.try_get::<i64, _>("hp")? as u32,
            exp: row.try_get::<i64, _>("exp")? as u32,
            aggressive: row.try_get::<i64, _>("aggressive")? != 0,
        })
    }

    // ---- std_magic ----

    pub async fn upsert_magic(&self, m: &StdMagic) -> Result<(), DbError> {
        if m.std_idx == 0 || m.name.is_empty() {
            return Err(DbError::LimitReached("magic idx/name invalid".into()));
        }
        sqlx::query(
            "INSERT INTO std_magic (std_idx, name, job, need_level, mp_cost) \
             VALUES (?, ?, ?, ?, ?) \
             ON CONFLICT(std_idx) DO UPDATE SET name=excluded.name, job=excluded.job, \
             need_level=excluded.need_level, mp_cost=excluded.mp_cost",
        )
        .bind(m.std_idx as i64)
        .bind(&m.name)
        .bind(m.job as i64)
        .bind(m.need_level as i64)
        .bind(m.mp_cost as i64)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn get_magic(&self, std_idx: u32) -> Result<StdMagic, DbError> {
        let row = sqlx::query(
            "SELECT std_idx, name, job, need_level, mp_cost FROM std_magic WHERE std_idx = ?",
        )
        .bind(std_idx as i64)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| DbError::NotFound(format!("std_magic[{std_idx}]")))?;
        Ok(StdMagic {
            std_idx: row.try_get::<i64, _>("std_idx")? as u32,
            name: row.try_get("name")?,
            job: row.try_get::<i64, _>("job")? as u8,
            need_level: row.try_get::<i64, _>("need_level")? as u16,
            mp_cost: row.try_get::<i64, _>("mp_cost")? as u16,
        })
    }

    // ---- std_maps ----

    pub async fn upsert_map(&self, m: &StdMap) -> Result<(), DbError> {
        if m.name.is_empty() {
            return Err(DbError::LimitReached("map name empty".into()));
        }
        sqlx::query(
            "INSERT INTO std_maps (name, width, height, dark) VALUES (?, ?, ?, ?) \
             ON CONFLICT(name) DO UPDATE SET width=excluded.width, height=excluded.height, \
             dark=excluded.dark",
        )
        .bind(&m.name)
        .bind(m.width as i64)
        .bind(m.height as i64)
        .bind(m.dark as i64)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn get_map(&self, name: &str) -> Result<StdMap, DbError> {
        let row = sqlx::query("SELECT name, width, height, dark FROM std_maps WHERE name = ?")
            .bind(name)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| DbError::NotFound(format!("std_maps[{name}]")))?;
        Ok(StdMap {
            name: row.try_get("name")?,
            width: row.try_get::<i64, _>("width")? as u16,
            height: row.try_get::<i64, _>("height")? as u16,
            dark: row.try_get::<i64, _>("dark")? != 0,
        })
    }

    /// 四表行数（导入报告/监控用）。
    pub async fn counts(&self) -> Result<(i64, i64, i64, i64), DbError> {
        let mut out = [0i64; 4];
        for (i, t) in ["std_items", "std_monsters", "std_magic", "std_maps"]
            .iter()
            .enumerate()
        {
            let row = sqlx::query(&format!("SELECT COUNT(*) AS n FROM {t}"))
                .fetch_one(&self.pool)
                .await?;
            out[i] = row.try_get("n")?;
        }
        Ok((out[0], out[1], out[2], out[3]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(idx: u32, name: &str) -> StdItem {
        StdItem {
            std_idx: idx,
            name: name.into(),
            weight: 3,
            dura_max: 20,
            stackable: false,
            overlap: 1,
        }
    }

    /// F7.11 验收测试名：db_std_tables_tests。
    #[tokio::test]
    async fn db_std_tables_tests() {
        let t = StdTables::open_memory().await.unwrap();
        // 四表 upsert + get 往返
        let it = item(1, "木剑");
        t.upsert_item(&it).await.unwrap();
        assert_eq!(t.get_item(1).await.unwrap(), it);
        let mo = StdMonster {
            std_idx: 2,
            name: "鸡".into(),
            level: 5,
            hp: 30,
            exp: 12,
            aggressive: false,
        };
        t.upsert_monster(&mo).await.unwrap();
        assert_eq!(t.get_monster(2).await.unwrap(), mo);
        let ma = StdMagic {
            std_idx: 3,
            name: "火球术".into(),
            job: 1,
            need_level: 7,
            mp_cost: 6,
        };
        t.upsert_magic(&ma).await.unwrap();
        assert_eq!(t.get_magic(3).await.unwrap(), ma);
        let mp = StdMap {
            name: "0".into(),
            width: 500,
            height: 500,
            dark: false,
        };
        t.upsert_map(&mp).await.unwrap();
        assert_eq!(t.get_map("0").await.unwrap(), mp);
        assert_eq!(t.counts().await.unwrap(), (1, 1, 1, 1));
        // upsert 幂等：同 idx 覆盖不增行
        let it2 = StdItem {
            weight: 5,
            ..item(1, "铁剑")
        };
        t.upsert_item(&it2).await.unwrap();
        assert_eq!(t.get_item(1).await.unwrap(), it2);
        assert_eq!(t.counts().await.unwrap(), (1, 1, 1, 1));
        // 不存在 → NotFound
        assert!(matches!(t.get_item(999).await, Err(DbError::NotFound(_))));
        assert!(matches!(t.get_map("nope").await, Err(DbError::NotFound(_))));
    }

    #[tokio::test]
    async fn std_tables_reject_invalid() {
        let t = StdTables::open_memory().await.unwrap();
        // idx 0 保留
        assert!(t.upsert_item(&item(0, "x")).await.is_err());
        // core validate：空名/overlap 不一致
        assert!(t.upsert_item(&item(1, "")).await.is_err());
        let bad = StdItem {
            stackable: false,
            overlap: 5,
            ..item(1, "y")
        };
        assert!(t.upsert_item(&bad).await.is_err());
        // 怪物/技能/地图无效输入
        let mo = StdMonster {
            std_idx: 0,
            name: "x".into(),
            level: 1,
            hp: 1,
            exp: 0,
            aggressive: false,
        };
        assert!(t.upsert_monster(&mo).await.is_err());
        let ma = StdMagic {
            std_idx: 1,
            name: "".into(),
            job: 0,
            need_level: 1,
            mp_cost: 0,
        };
        assert!(t.upsert_magic(&ma).await.is_err());
        let mp = StdMap {
            name: "".into(),
            width: 1,
            height: 1,
            dark: false,
        };
        assert!(t.upsert_map(&mp).await.is_err());
        assert_eq!(t.counts().await.unwrap(), (0, 0, 0, 0));
    }

    #[tokio::test]
    async fn std_tables_share_account_pool() {
        // 与 AccountStore 共库：迁移含 0004，from_pool 直接可用
        let acc = crate::account::AccountStore::open_memory().await.unwrap();
        let t = StdTables::from_pool(acc.pool().clone());
        t.upsert_map(&StdMap {
            name: "3".into(),
            width: 400,
            height: 400,
            dark: true,
        })
        .await
        .unwrap();
        assert!(t.get_map("3").await.unwrap().dark);
    }
}
