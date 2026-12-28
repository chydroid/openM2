//! character 存储（P2-T05：建角/查角/选角/软删；ADR-0003）。
//!
//! 复用 AccountStore 的池与迁移（0002_character.sql 随 MIGRATOR 一起跑）。
//! 软删除：deleted_at 置时间戳；名字唯一仅约束存活角色（部分索引）。

use openm2_core::{AccountId, CharacterId, MapPoint};
use sqlx::sqlite::SqliteRow;
use sqlx::{Row, SqlitePool};

use crate::error::DbError;

/// 每账号角色上限（传奇惯例 2；P2 常量，P3 可配置）。
pub const MAX_CHARS_PER_ACCOUNT: usize = 2;

/// character 表行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Character {
    pub id: CharacterId,
    pub account_id: AccountId,
    pub name: String,
    pub job: u8,
    pub sex: u8,
    pub hair: u8,
    pub level: i64,
    pub map: String,
    pub pos: MapPoint,
    pub hp: i64,
    pub mp: i64,
    pub exp: i64,
    pub create_time: i64,
    pub last_online: i64,
    /// 禁言到期 Unix 秒（0=未禁言；0003_moderation，P3-T02）。
    pub mute_until: i64,
}

/// 建角输入。
#[derive(Debug, Clone)]
pub struct NewCharacter<'a> {
    pub account_id: AccountId,
    pub name: &'a str,
    pub job: u8,
    pub sex: u8,
    pub hair: u8,
    pub map: &'a str,
    pub pos: MapPoint,
    pub create_time: i64,
}

/// 存盘进度（P2-T08 存盘队列的载荷）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress<'a> {
    pub map: &'a str,
    pub pos: MapPoint,
    pub level: i64,
    pub hp: i64,
    pub mp: i64,
    pub exp: i64,
    pub now: i64,
}

/// 排行榜维度（P3-T03，F6.26）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RankKind {
    /// 等级优先，同等级比经验。
    Level,
    /// 经验优先，同经验比等级。
    Exp,
}

/// 角色库句柄（与 AccountStore 同库）。
#[derive(Clone)]
pub struct CharacterStore {
    pool: SqlitePool,
}

impl CharacterStore {
    pub fn from_pool(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// 查询账号名（供选角进图前的 IDS `check` 认证校验定位账号）。
    pub async fn account_name(
        &self,
        account_id: openm2_core::AccountId,
    ) -> Result<String, DbError> {
        Ok(sqlx::query_scalar("SELECT name FROM account WHERE id = ?")
            .bind(account_id.0 as i64)
            .fetch_one(&self.pool)
            .await?)
    }

    /// 建角：名字冲突/超上限 → AlreadyExists / LimitReached。
    pub async fn create(&self, new: NewCharacter<'_>) -> Result<CharacterId, DbError> {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM `character` WHERE account_id = ? AND deleted_at = 0",
        )
        .bind(new.account_id.0 as i64)
        .fetch_one(&self.pool)
        .await?;
        if count as usize >= MAX_CHARS_PER_ACCOUNT {
            return Err(DbError::LimitReached(format!(
                "account {} has {count} characters",
                new.account_id
            )));
        }
        // 自增 ID 必须与 INSERT 同连接取回（同 account.rs，P3-T01）。
        let mut conn = self.pool.acquire().await?;
        let res = sqlx::query(
            "INSERT INTO `character` (account_id, name, job, sex, hair, map, x, y, create_time)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(new.account_id.0 as i64)
        .bind(new.name)
        .bind(new.job as i64)
        .bind(new.sex as i64)
        .bind(new.hair as i64)
        .bind(new.map)
        .bind(new.pos.x)
        .bind(new.pos.y)
        .bind(new.create_time)
        .execute(&mut *conn)
        .await;
        match res {
            Ok(r) => {
                let id = match r.last_insert_rowid() {
                    0 => {
                        sqlx::query_scalar::<_, i64>("SELECT last_insert_rowid()")
                            .fetch_one(&mut *conn)
                            .await? as u64
                    }
                    v => v as u64,
                };
                Ok(CharacterId(id))
            }
            Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
                Err(DbError::AlreadyExists(new.name.to_string()))
            }
            Err(e) => Err(e.into()),
        }
    }

    /// 账号的存活角色列表（选角界面数据源）。
    pub async fn list_by_account(&self, account: AccountId) -> Result<Vec<Character>, DbError> {
        let rows = sqlx::query(
            "SELECT * FROM `character` WHERE account_id = ? AND deleted_at = 0 ORDER BY id",
        )
        .bind(account.0 as i64)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.iter().map(row_to_character).collect())
    }

    /// 按名字查存活角色。
    pub async fn get_by_name(&self, name: &str) -> Result<Character, DbError> {
        let row = sqlx::query("SELECT * FROM `character` WHERE name = ? AND deleted_at = 0")
            .bind(name)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| DbError::NotFound(name.to_string()))?;
        Ok(row_to_character(&row))
    }

    /// 按 ID 查存活角色（无账号约束；离线结算等服务器内部路径，P3-T03）。
    pub async fn get_by_id(&self, id: CharacterId) -> Result<Character, DbError> {
        let row = sqlx::query("SELECT * FROM `character` WHERE id = ? AND deleted_at = 0")
            .bind(id.0 as i64)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| DbError::NotFound(id.to_string()))?;
        Ok(row_to_character(&row))
    }

    /// 按 ID 查存活角色（选角校验：必须属于该账号）。
    pub async fn get_for_account(
        &self,
        id: CharacterId,
        account: AccountId,
    ) -> Result<Character, DbError> {
        let row = sqlx::query(
            "SELECT * FROM `character` WHERE id = ? AND account_id = ? AND deleted_at = 0",
        )
        .bind(id.0 as i64)
        .bind(account.0 as i64)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| DbError::NotFound(id.to_string()))?;
        Ok(row_to_character(&row))
    }

    /// 软删（删角）：仅能删自己的存活角色；返回是否删除成功。
    pub async fn soft_delete(
        &self,
        id: CharacterId,
        account: AccountId,
        now: i64,
    ) -> Result<bool, DbError> {
        let r = sqlx::query(
            "UPDATE `character` SET deleted_at = ? WHERE id = ? AND account_id = ? AND deleted_at = 0",
        )
        .bind(now)
        .bind(id.0 as i64)
        .bind(account.0 as i64)
        .execute(&self.pool)
        .await?;
        Ok(r.rows_affected() > 0)
    }

    /// 禁言到指定 Unix 秒（0=解除；仅存活角色，P3-T02 F7.10）。
    pub async fn set_mute(&self, id: CharacterId, until: i64) -> Result<bool, DbError> {
        let r =
            sqlx::query("UPDATE `character` SET mute_until = ? WHERE id = ? AND deleted_at = 0")
                .bind(until)
                .bind(id.0 as i64)
                .execute(&self.pool)
                .await?;
        Ok(r.rows_affected() > 0)
    }

    /// 排行榜 Top-N（仅存活角色；同分按 id 升序保证确定性，P3-T03）。
    pub async fn top(&self, kind: RankKind, limit: u32) -> Result<Vec<Character>, DbError> {
        let order = match kind {
            RankKind::Level => "level DESC, exp DESC, id ASC",
            RankKind::Exp => "exp DESC, level DESC, id ASC",
        };
        let sql =
            format!("SELECT * FROM `character` WHERE deleted_at = 0 ORDER BY {order} LIMIT ?");
        let rows = sqlx::query(&sql)
            .bind(limit as i64)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.iter().map(row_to_character).collect())
    }

    /// 更新在线位置/等级（存盘路径 P2-T08 调用）。
    pub async fn save_progress(&self, id: CharacterId, p: Progress<'_>) -> Result<bool, DbError> {
        let r = sqlx::query(
            "UPDATE `character` SET map = ?, x = ?, y = ?, level = ?, hp = ?, mp = ?, exp = ?, last_online = ?
             WHERE id = ? AND deleted_at = 0",
        )
        .bind(p.map)
        .bind(p.pos.x)
        .bind(p.pos.y)
        .bind(p.level)
        .bind(p.hp)
        .bind(p.mp)
        .bind(p.exp)
        .bind(p.now)
        .bind(id.0 as i64)
        .execute(&self.pool)
        .await?;
        Ok(r.rows_affected() > 0)
    }
}

fn row_to_character(row: &SqliteRow) -> Character {
    Character {
        id: CharacterId(row.get::<i64, _>("id") as u64),
        account_id: AccountId(row.get::<i64, _>("account_id") as u64),
        name: row.get("name"),
        job: row.get::<i64, _>("job") as u8,
        sex: row.get::<i64, _>("sex") as u8,
        hair: row.get::<i64, _>("hair") as u8,
        level: row.get("level"),
        map: row.get("map"),
        pos: MapPoint::new(row.get("x"), row.get("y")),
        hp: row.get("hp"),
        mp: row.get("mp"),
        exp: row.get("exp"),
        create_time: row.get("create_time"),
        last_online: row.get("last_online"),
        mute_until: row.get("mute_until"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::{AccountStore, NewAccount};

    async fn fixture() -> (AccountStore, CharacterStore, AccountId) {
        let acc = AccountStore::open_memory().await.unwrap();
        let id = acc
            .create(NewAccount {
                name: "tester",
                password: "pw-123456",
                quiz1: "q",
                answer1: "a",
                quiz2: "",
                answer2: "",
                reg_ip: "127.0.0.1",
                reg_time: 1,
            })
            .await
            .unwrap();
        let chars = CharacterStore::from_pool(acc.pool().clone());
        (acc, chars, id)
    }

    fn new_char<'a>(account: AccountId, name: &'a str) -> NewCharacter<'a> {
        NewCharacter {
            account_id: account,
            name,
            job: 0,
            sex: 0,
            hair: 1,
            map: "0",
            pos: MapPoint::new(3, 3),
            create_time: 100,
        }
    }

    #[tokio::test]
    async fn create_list_select_flow() {
        let (_acc, chars, acc_id) = fixture().await;
        let c1 = chars.create(new_char(acc_id, "Hero")).await.unwrap();
        let list = chars.list_by_account(acc_id).await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Hero");
        assert_eq!(list[0].pos, MapPoint::new(3, 3));
        let got = chars.get_for_account(c1, acc_id).await.unwrap();
        assert_eq!(got.id, c1);
        assert_eq!(got.level, 1);
        // 他人账号不可选
        assert!(chars.get_for_account(c1, AccountId(999)).await.is_err());
    }

    #[tokio::test]
    async fn name_conflict_and_limit() {
        let (_acc, chars, acc_id) = fixture().await;
        chars.create(new_char(acc_id, "Hero")).await.unwrap();
        // 同名冲突
        assert!(matches!(
            chars.create(new_char(acc_id, "Hero")).await,
            Err(DbError::AlreadyExists(_))
        ));
        // 第二个 OK，第三个超上限
        chars.create(new_char(acc_id, "Hero2")).await.unwrap();
        assert!(matches!(
            chars.create(new_char(acc_id, "Hero3")).await,
            Err(DbError::LimitReached(_))
        ));
    }

    #[tokio::test]
    async fn soft_delete_frees_name_and_slot() {
        let (_acc, chars, acc_id) = fixture().await;
        let c1 = chars.create(new_char(acc_id, "Hero")).await.unwrap();
        assert!(chars.soft_delete(c1, acc_id, 200).await.unwrap());
        // 再删无效
        assert!(!chars.soft_delete(c1, acc_id, 201).await.unwrap());
        // 列表为空；名字可复用
        assert!(chars.list_by_account(acc_id).await.unwrap().is_empty());
        assert!(chars.get_by_name("Hero").await.is_err());
        chars.create(new_char(acc_id, "Hero")).await.unwrap();
        assert_eq!(chars.list_by_account(acc_id).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn mute_set_expire_and_deleted_rejected() {
        let (_acc, chars, acc_id) = fixture().await;
        let c1 = chars.create(new_char(acc_id, "Hero")).await.unwrap();
        assert_eq!(chars.get_by_name("Hero").await.unwrap().mute_until, 0);
        // 禁言到 9999；到期判定由调用方比较 now
        assert!(chars.set_mute(c1, 9999).await.unwrap());
        assert_eq!(chars.get_by_name("Hero").await.unwrap().mute_until, 9999);
        // 解除
        assert!(chars.set_mute(c1, 0).await.unwrap());
        assert_eq!(chars.get_by_name("Hero").await.unwrap().mute_until, 0);
        // 已删角色不可禁言
        chars.soft_delete(c1, acc_id, 400).await.unwrap();
        assert!(!chars.set_mute(c1, 9999).await.unwrap());
        // 不存在的角色
        assert!(!chars.set_mute(CharacterId(99999), 1).await.unwrap());
    }

    #[tokio::test]
    async fn rank_top_order_and_deleted_excluded() {
        let (acc, chars, acc_id) = fixture().await;
        let acc2 = acc
            .create(NewAccount {
                name: "tester2",
                password: "pw-123456",
                quiz1: "q",
                answer1: "a",
                quiz2: "",
                answer2: "",
                reg_ip: "127.0.0.1",
                reg_time: 1,
            })
            .await
            .unwrap();
        let c1 = chars.create(new_char(acc_id, "Low")).await.unwrap();
        let c2 = chars.create(new_char(acc_id, "High")).await.unwrap();
        let c3 = chars.create(new_char(acc2, "Mid")).await.unwrap();
        let p = |level: i64, exp: i64, now: i64| Progress {
            map: "0",
            pos: MapPoint::new(1, 1),
            level,
            hp: 10,
            mp: 10,
            exp,
            now,
        };
        chars.save_progress(c1, p(5, 900, 10)).await.unwrap();
        chars.save_progress(c2, p(10, 100, 10)).await.unwrap();
        chars.save_progress(c3, p(10, 500, 10)).await.unwrap();
        // 等级榜：High(10,100) vs Mid(10,500) → 同级比经验 Mid 在前
        let top = chars.top(RankKind::Level, 10).await.unwrap();
        let names: Vec<&str> = top.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Mid", "High", "Low"]);
        // 经验榜：Low(900) > Mid(500) > High(100)
        let top = chars.top(RankKind::Exp, 2).await.unwrap();
        let names: Vec<&str> = top.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Low", "Mid"]);
        // 软删角色不入榜
        chars.soft_delete(c3, acc2, 20).await.unwrap();
        let top = chars.top(RankKind::Level, 10).await.unwrap();
        assert_eq!(top.len(), 2);
        assert_eq!(top[0].name, "High");
    }

    #[tokio::test]
    async fn save_progress_roundtrip() {
        let (_acc, chars, acc_id) = fixture().await;
        let c1 = chars.create(new_char(acc_id, "Hero")).await.unwrap();
        assert!(
            chars
                .save_progress(
                    c1,
                    Progress {
                        map: "1",
                        pos: MapPoint::new(10, 20),
                        level: 7,
                        hp: 30,
                        mp: 25,
                        exp: 999,
                        now: 300,
                    }
                )
                .await
                .unwrap()
        );
        let got = chars.get_by_name("Hero").await.unwrap();
        assert_eq!(
            (
                got.map.as_str(),
                got.pos,
                got.level,
                got.hp,
                got.mp,
                got.exp
            ),
            ("1", MapPoint::new(10, 20), 7, 30, 25, 999)
        );
        assert_eq!(got.last_online, 300);
        // 已删角色不可存盘
        chars.soft_delete(c1, acc_id, 400).await.unwrap();
        assert!(
            !chars
                .save_progress(
                    c1,
                    Progress {
                        map: "1",
                        pos: MapPoint::new(0, 0),
                        level: 1,
                        hp: 1,
                        mp: 1,
                        exp: 0,
                        now: 500,
                    }
                )
                .await
                .unwrap()
        );
    }
}
