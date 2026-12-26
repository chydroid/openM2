//! 物品实例表存储（F7.12，P5-T03；详细规划 §5.2）。
//!
//! item_instance：id/char_id/slot/std_idx/dura/dura_max/count + 极品属性 JSON
//! （extra）/绑定（bound）/强化（enhance）。slot 为角色物品位序号（装备位/背包位
//! 统一编号，范围语义由 m2 层定义），(char_id, slot) 唯一。
//! 耐久/数量不变量与 core::ItemInstance::validate 对齐；extra 必须为 JSON object。

use openm2_core::id::{CharacterId, ItemId};
use serde_json::Value;
use sqlx::any::AnyPoolOptions;
use sqlx::{AnyPool, Row};
use std::str::FromStr;

use crate::account::MIGRATOR;
use crate::error::DbError;

/// 物品实例行（含极品/绑定/强化扩展字段）。
#[derive(Debug, Clone, PartialEq)]
pub struct ItemRow {
    pub id: ItemId,
    pub char_id: CharacterId,
    pub slot: u16,
    pub std_idx: u32,
    pub dura: u16,
    pub dura_max: u16,
    pub count: u32,
    /// 极品属性（JSON object；无极品为 `{}`）。
    pub extra: Value,
    pub bound: bool,
    pub enhance: u8,
}

/// 新物品实例（insert 载荷；id 由库自增分配）。
#[derive(Debug, Clone)]
pub struct NewItem<'a> {
    pub char_id: CharacterId,
    pub slot: u16,
    pub std_idx: u32,
    pub dura: u16,
    pub dura_max: u16,
    pub count: u32,
    pub extra: &'a Value,
    pub bound: bool,
    pub enhance: u8,
}

/// 物品实例表句柄（与 AccountStore/CharacterStore 共库）。
#[derive(Clone)]
pub struct ItemStore {
    pool: AnyPool,
}

impl ItemStore {
    /// 借用已有池（表由 MIGRATOR 0005 建立）。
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

    /// 插入（不变量校验；(char_id, slot) 冲突 → AlreadyExists）。
    pub async fn insert(&self, new: NewItem<'_>) -> Result<ItemId, DbError> {
        validate_fields(new.dura, new.dura_max, new.count, new.extra)?;
        let extra = serde_json::to_string(new.extra)
            .map_err(|e| DbError::LimitReached(format!("extra json: {e}")))?;
        // 自增 ID 必须与 INSERT 同连接取回（同 account.rs/character.rs）。
        let mut conn = self.pool.acquire().await?;
        let res = sqlx::query(
            "INSERT INTO item_instance (char_id, slot, std_idx, dura, dura_max, count, extra, bound, enhance)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(new.char_id.0 as i64)
        .bind(new.slot as i64)
        .bind(new.std_idx as i64)
        .bind(new.dura as i64)
        .bind(new.dura_max as i64)
        .bind(new.count as i64)
        .bind(&extra)
        .bind(new.bound as i64)
        .bind(new.enhance as i64)
        .execute(&mut *conn)
        .await;
        match res {
            Ok(r) => {
                let id = match r.last_insert_id() {
                    Some(v) => v as u64,
                    None => {
                        sqlx::query_scalar::<_, i64>("SELECT last_insert_rowid()")
                            .fetch_one(&mut *conn)
                            .await? as u64
                    }
                };
                Ok(ItemId(id))
            }
            Err(sqlx::Error::Database(e)) if e.is_unique_violation() => Err(
                DbError::AlreadyExists(format!("char {} slot {}", new.char_id, new.slot)),
            ),
            Err(e) => Err(e.into()),
        }
    }

    pub async fn get(&self, id: ItemId) -> Result<ItemRow, DbError> {
        let row = sqlx::query(
            "SELECT id, char_id, slot, std_idx, dura, dura_max, count, extra, bound, enhance
             FROM item_instance WHERE id = ?",
        )
        .bind(id.0 as i64)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| DbError::NotFound(format!("item_instance[{id}]")))?;
        row_to_item(&row)
    }

    /// 角色全部物品（按 slot 升序；登录装载/存盘对账用）。
    pub async fn list_by_char(&self, char_id: CharacterId) -> Result<Vec<ItemRow>, DbError> {
        let rows = sqlx::query(
            "SELECT id, char_id, slot, std_idx, dura, dura_max, count, extra, bound, enhance
             FROM item_instance WHERE char_id = ? ORDER BY slot",
        )
        .bind(char_id.0 as i64)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_item).collect()
    }

    /// 更新耐久（修理/磨损；dura > dura_max 拒绝）。
    pub async fn update_dura(&self, id: ItemId, dura: u16) -> Result<bool, DbError> {
        let cur = self.get(id).await?;
        if dura > cur.dura_max {
            return Err(DbError::LimitReached(format!(
                "dura {dura} > dura_max {}",
                cur.dura_max
            )));
        }
        let r = sqlx::query("UPDATE item_instance SET dura = ? WHERE id = ?")
            .bind(dura as i64)
            .bind(id.0 as i64)
            .execute(&self.pool)
            .await?;
        Ok(r.rows_affected() > 0)
    }

    /// 更新堆叠数量（0 拒绝；拾取/使用消耗）。
    pub async fn update_count(&self, id: ItemId, count: u32) -> Result<bool, DbError> {
        if count == 0 {
            return Err(DbError::LimitReached("count 0".into()));
        }
        let r = sqlx::query("UPDATE item_instance SET count = ? WHERE id = ?")
            .bind(count as i64)
            .bind(id.0 as i64)
            .execute(&self.pool)
            .await?;
        Ok(r.rows_affected() > 0)
    }

    /// 绑定/解绑（掉落保护语义由 m2 层消费）。
    pub async fn set_bound(&self, id: ItemId, bound: bool) -> Result<bool, DbError> {
        let r = sqlx::query("UPDATE item_instance SET bound = ? WHERE id = ?")
            .bind(bound as i64)
            .bind(id.0 as i64)
            .execute(&self.pool)
            .await?;
        Ok(r.rows_affected() > 0)
    }

    /// 强化等级（升级/降级；上限语义由 m2 层定义）。
    pub async fn set_enhance(&self, id: ItemId, enhance: u8) -> Result<bool, DbError> {
        let r = sqlx::query("UPDATE item_instance SET enhance = ? WHERE id = ?")
            .bind(enhance as i64)
            .bind(id.0 as i64)
            .execute(&self.pool)
            .await?;
        Ok(r.rows_affected() > 0)
    }

    /// 覆盖极品属性 JSON（必须为 object）。
    pub async fn update_extra(&self, id: ItemId, extra: &Value) -> Result<bool, DbError> {
        if !extra.is_object() {
            return Err(DbError::LimitReached("extra must be JSON object".into()));
        }
        let s = serde_json::to_string(extra)
            .map_err(|e| DbError::LimitReached(format!("extra json: {e}")))?;
        let r = sqlx::query("UPDATE item_instance SET extra = ? WHERE id = ?")
            .bind(&s)
            .bind(id.0 as i64)
            .execute(&self.pool)
            .await?;
        Ok(r.rows_affected() > 0)
    }

    /// 删除（销毁/交易转出/存盘清理）。
    pub async fn delete(&self, id: ItemId) -> Result<bool, DbError> {
        let r = sqlx::query("DELETE FROM item_instance WHERE id = ?")
            .bind(id.0 as i64)
            .execute(&self.pool)
            .await?;
        Ok(r.rows_affected() > 0)
    }

    /// 角色物品数（上限检查用）。
    pub async fn count_by_char(&self, char_id: CharacterId) -> Result<i64, DbError> {
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM item_instance WHERE char_id = ?")
            .bind(char_id.0 as i64)
            .fetch_one(&self.pool)
            .await?;
        Ok(n)
    }
}

fn validate_fields(dura: u16, dura_max: u16, count: u32, extra: &Value) -> Result<(), DbError> {
    if dura > dura_max {
        return Err(DbError::LimitReached(format!(
            "dura {dura} > dura_max {dura_max}"
        )));
    }
    if count == 0 {
        return Err(DbError::LimitReached("count 0".into()));
    }
    if !extra.is_object() {
        return Err(DbError::LimitReached("extra must be JSON object".into()));
    }
    Ok(())
}

fn row_to_item(row: &sqlx::any::AnyRow) -> Result<ItemRow, DbError> {
    let extra_s: String = row.try_get("extra")?;
    let extra: Value = serde_json::from_str(&extra_s)
        .map_err(|e| DbError::LimitReached(format!("extra json decode: {e}")))?;
    Ok(ItemRow {
        id: ItemId(row.try_get::<i64, _>("id")? as u64),
        char_id: CharacterId(row.try_get::<i64, _>("char_id")? as u64),
        slot: row.try_get::<i64, _>("slot")? as u16,
        std_idx: row.try_get::<i64, _>("std_idx")? as u32,
        dura: row.try_get::<i64, _>("dura")? as u16,
        dura_max: row.try_get::<i64, _>("dura_max")? as u16,
        count: row.try_get::<i64, _>("count")? as u32,
        extra,
        bound: row.try_get::<i64, _>("bound")? != 0,
        enhance: row.try_get::<i64, _>("enhance")? as u8,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn new_item<'a>(char_id: CharacterId, slot: u16, extra: &'a Value) -> NewItem<'a> {
        NewItem {
            char_id,
            slot,
            std_idx: 1,
            dura: 5000,
            dura_max: 5000,
            count: 1,
            extra,
            bound: false,
            enhance: 0,
        }
    }

    /// F7.12 验收测试名：db_item_instance_tests。
    #[tokio::test]
    async fn db_item_instance_tests() {
        let s = ItemStore::open_memory().await.unwrap();
        let cid = CharacterId(7);
        // 装备位：极品 JSON + 绑定 + 强化
        let extra = json!({"ac": [1, 3], "dc": 2, "lucky": 7});
        let mut n = new_item(cid, 0, &extra);
        n.bound = true;
        n.enhance = 3;
        let id1 = s.insert(n).await.unwrap();
        let got = s.get(id1).await.unwrap();
        assert_eq!(got.char_id, cid);
        assert_eq!(got.slot, 0);
        assert_eq!(got.extra, extra);
        assert!(got.bound);
        assert_eq!(got.enhance, 3);
        // 背包位：可堆叠
        let empty = json!({});
        let mut n2 = new_item(cid, 1, &empty);
        n2.std_idx = 2;
        n2.dura = 0;
        n2.dura_max = 0;
        n2.count = 500;
        let id2 = s.insert(n2).await.unwrap();
        // list 按 slot 升序
        let list = s.list_by_char(cid).await.unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, id1);
        assert_eq!(list[1].id, id2);
        assert_eq!(list[1].count, 500);
        assert_eq!(s.count_by_char(cid).await.unwrap(), 2);
        // 更新：耐久/数量/绑定/强化/极品
        assert!(s.update_dura(id1, 4200).await.unwrap());
        assert!(s.update_count(id2, 499).await.unwrap());
        assert!(s.set_bound(id1, false).await.unwrap());
        assert!(s.set_enhance(id1, 4).await.unwrap());
        let extra2 = json!({"ac": [2, 4]});
        assert!(s.update_extra(id1, &extra2).await.unwrap());
        let got = s.get(id1).await.unwrap();
        assert_eq!(got.dura, 4200);
        assert!(!got.bound);
        assert_eq!(got.enhance, 4);
        assert_eq!(got.extra, extra2);
        assert_eq!(s.get(id2).await.unwrap().count, 499);
        // 删除
        assert!(s.delete(id2).await.unwrap());
        assert!(!s.delete(id2).await.unwrap());
        assert_eq!(s.list_by_char(cid).await.unwrap().len(), 1);
        assert!(matches!(s.get(id2).await, Err(DbError::NotFound(_))));
        // 其他角色隔离
        assert!(s.list_by_char(CharacterId(8)).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn item_instance_reject_invalid() {
        let s = ItemStore::open_memory().await.unwrap();
        let cid = CharacterId(1);
        let empty = json!({});
        // 耐久溢出
        let mut bad = new_item(cid, 0, &empty);
        bad.dura = 5001;
        assert!(s.insert(bad).await.is_err());
        // 数量 0
        let mut bad = new_item(cid, 0, &empty);
        bad.count = 0;
        assert!(s.insert(bad).await.is_err());
        // extra 非 object
        let scalar = json!(5);
        assert!(s.insert(new_item(cid, 0, &scalar)).await.is_err());
        // (char_id, slot) 唯一
        let id = s.insert(new_item(cid, 0, &empty)).await.unwrap();
        assert!(matches!(
            s.insert(new_item(cid, 0, &empty)).await,
            Err(DbError::AlreadyExists(_))
        ));
        // 不同角色同 slot 允许
        s.insert(new_item(CharacterId(2), 0, &empty)).await.unwrap();
        // 更新非法值
        assert!(s.update_dura(id, 5001).await.is_err());
        assert!(s.update_count(id, 0).await.is_err());
        assert!(s.update_extra(id, &scalar).await.is_err());
        // 不存在
        assert!(matches!(
            s.get(ItemId(999)).await,
            Err(DbError::NotFound(_))
        ));
        assert!(!s.delete(ItemId(999)).await.unwrap());
    }

    #[tokio::test]
    async fn item_instance_shared_pool() {
        // 与账号/角色共库：真实 char_id 链路（迁移 0001..0005 全跑）
        let acc = crate::account::AccountStore::open_memory().await.unwrap();
        let aid = acc
            .create(crate::account::NewAccount {
                name: "itemuser",
                password: "pw123456",
                quiz1: "q",
                answer1: "a",
                quiz2: "q2",
                answer2: "a2",
                reg_ip: "127.0.0.1",
                reg_time: 100,
            })
            .await
            .unwrap();
        let chars = crate::character::CharacterStore::from_pool(acc.pool().clone());
        let cid = chars
            .create(crate::character::NewCharacter {
                account_id: aid,
                name: "持剑者",
                job: 0,
                sex: 0,
                hair: 0,
                map: "0",
                pos: openm2_core::point::MapPoint::new(0, 0),
                create_time: 100,
            })
            .await
            .unwrap();
        let items = ItemStore::from_pool(acc.pool().clone());
        let extra = json!({"dc": [0, 5]});
        let id = items.insert(new_item(cid, 0, &extra)).await.unwrap();
        let got = items.get(id).await.unwrap();
        assert_eq!(got.char_id, cid);
        assert_eq!(got.extra, extra);
        assert_eq!(items.count_by_char(cid).await.unwrap(), 1);
    }
}
