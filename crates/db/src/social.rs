//! 社交表存储（F7.13，P5-T04/T05；详细规划 §5.2）。
//!
//! guild/guild_member/guild_ware/castle/friend/master_apprentice 六表。
//! 名字在存储层统一小写规范化（与 m2 guild/social 的 key() 对齐）；
//! 业务规则（权限/人数上限/战争状态机）由 m2 层负责，本层只保证数据不变量：
//! 行会名唯一、一人一会、仓库计数非负、一徒一师、金库余额非负。

use sqlx::any::AnyPoolOptions;
use sqlx::{AnyPool, Row};
use std::str::FromStr;

use crate::account::MIGRATOR;
use crate::error::DbError;

/// 行会主表行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuildRow {
    pub name: String,
    pub master: String,
    pub notice: String,
    pub gold: i64,
    pub create_time: i64,
}

/// 行会成员行（rank：0=Member 1=Officer 2=Master，与 m2 Rank 序对齐）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberRow {
    pub guild_name: String,
    pub char_name: String,
    pub rank: u8,
}

/// 城堡行（war_state：0=Peace 1=Applied 2=AtWar；war_tick 为开战/结束 tick）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CastleRow {
    pub name: String,
    /// 占领行会（空串=无主）。
    pub owner: String,
    pub gold: i64,
    pub war_state: u8,
    pub war_guild: String,
    pub war_tick: u64,
    pub residence: u64,
    pub last_income_tick: u64,
}

/// 师徒关系行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BondRow {
    pub apprentice: String,
    pub master: String,
    pub graduated: bool,
    pub bind_time: i64,
}

/// 好友关系类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FriendKind {
    Friend = 0,
    Blacklist = 1,
}

/// 社交表句柄（与 AccountStore 共库）。
#[derive(Clone)]
pub struct SocialStore {
    pool: AnyPool,
}

fn key(s: &str) -> String {
    s.to_ascii_lowercase()
}

impl SocialStore {
    /// 借用已有池（表由 MIGRATOR 0006 建立）。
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

    // ---- guild ----

    /// 创建行会（会长自动入会 rank=2；重名 → AlreadyExists）。
    pub async fn create_guild(
        &self,
        name: &str,
        master: &str,
        create_time: i64,
    ) -> Result<(), DbError> {
        if name.is_empty() || master.is_empty() {
            return Err(DbError::LimitReached("guild name/master empty".into()));
        }
        let (name, master) = (key(name), key(master));
        let res = sqlx::query("INSERT INTO guild (name, master, create_time) VALUES (?, ?, ?)")
            .bind(&name)
            .bind(&master)
            .bind(create_time)
            .execute(&self.pool)
            .await;
        match res {
            Ok(_) => {}
            Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
                return Err(DbError::AlreadyExists(format!("guild {name}")));
            }
            Err(e) => return Err(e.into()),
        }
        // 会长入会（一人一会约束由 guild_member 唯一索引保证）。
        self.add_member(&name, &master, 2).await
    }

    pub async fn get_guild(&self, name: &str) -> Result<GuildRow, DbError> {
        let row =
            sqlx::query("SELECT name, master, notice, gold, create_time FROM guild WHERE name = ?")
                .bind(key(name))
                .fetch_optional(&self.pool)
                .await?
                .ok_or_else(|| DbError::NotFound(format!("guild[{name}]")))?;
        Ok(GuildRow {
            name: row.try_get("name")?,
            master: row.try_get("master")?,
            notice: row.try_get("notice")?,
            gold: row.try_get("gold")?,
            create_time: row.try_get("create_time")?,
        })
    }

    /// 解散（连带成员/仓库；m2 层先校验空成员规则）。
    pub async fn disband_guild(&self, name: &str) -> Result<bool, DbError> {
        let name = key(name);
        sqlx::query("DELETE FROM guild_member WHERE guild_name = ?")
            .bind(&name)
            .execute(&self.pool)
            .await?;
        sqlx::query("DELETE FROM guild_ware WHERE guild_name = ?")
            .bind(&name)
            .execute(&self.pool)
            .await?;
        let r = sqlx::query("DELETE FROM guild WHERE name = ?")
            .bind(&name)
            .execute(&self.pool)
            .await?;
        Ok(r.rows_affected() > 0)
    }

    pub async fn set_notice(&self, name: &str, notice: &str) -> Result<bool, DbError> {
        let r = sqlx::query("UPDATE guild SET notice = ? WHERE name = ?")
            .bind(notice)
            .bind(key(name))
            .execute(&self.pool)
            .await?;
        Ok(r.rows_affected() > 0)
    }

    /// 会长移交（同步双方 rank）。
    pub async fn transfer_master(&self, name: &str, to: &str) -> Result<(), DbError> {
        let (name, to) = (key(name), key(to));
        let g = self.get_guild(&name).await?;
        // 目标必须是本会成员。
        let n: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM guild_member WHERE guild_name = ? AND char_name = ?",
        )
        .bind(&name)
        .bind(&to)
        .fetch_one(&self.pool)
        .await?;
        if n == 0 {
            return Err(DbError::NotFound(format!("member {to} in {name}")));
        }
        sqlx::query("UPDATE guild SET master = ? WHERE name = ?")
            .bind(&to)
            .bind(&name)
            .execute(&self.pool)
            .await?;
        sqlx::query(
            "UPDATE guild_member SET member_rank = 0 WHERE guild_name = ? AND char_name = ?",
        )
        .bind(&name)
        .bind(&g.master)
        .execute(&self.pool)
        .await?;
        sqlx::query(
            "UPDATE guild_member SET member_rank = 2 WHERE guild_name = ? AND char_name = ?",
        )
        .bind(&name)
        .bind(&to)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// 金库增减（delta 可负；余额不足拒绝）。
    pub async fn add_guild_gold(&self, name: &str, delta: i64) -> Result<i64, DbError> {
        let name = key(name);
        let g = self.get_guild(&name).await?;
        let next = g
            .gold
            .checked_add(delta)
            .filter(|v| *v >= 0)
            .ok_or_else(|| DbError::LimitReached(format!("guild gold {}", g.gold + delta)))?;
        sqlx::query("UPDATE guild SET gold = ? WHERE name = ?")
            .bind(next)
            .bind(&name)
            .execute(&self.pool)
            .await?;
        Ok(next)
    }

    // ---- guild_member ----

    /// 入会（一人一会：char_name 唯一 → AlreadyExists）。
    pub async fn add_member(
        &self,
        guild_name: &str,
        char_name: &str,
        rank: u8,
    ) -> Result<(), DbError> {
        if rank > 2 {
            return Err(DbError::LimitReached(format!("rank {rank}")));
        }
        let res = sqlx::query(
            "INSERT INTO guild_member (guild_name, char_name, member_rank) VALUES (?, ?, ?)",
        )
        .bind(key(guild_name))
        .bind(key(char_name))
        .bind(rank as i64)
        .execute(&self.pool)
        .await;
        match res {
            Ok(_) => Ok(()),
            Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
                Err(DbError::AlreadyExists(format!("member {char_name}")))
            }
            Err(e) => Err(e.into()),
        }
    }

    pub async fn remove_member(&self, char_name: &str) -> Result<bool, DbError> {
        let r = sqlx::query("DELETE FROM guild_member WHERE char_name = ?")
            .bind(key(char_name))
            .execute(&self.pool)
            .await?;
        Ok(r.rows_affected() > 0)
    }

    pub async fn set_rank(&self, char_name: &str, rank: u8) -> Result<bool, DbError> {
        if rank > 2 {
            return Err(DbError::LimitReached(format!("rank {rank}")));
        }
        let r = sqlx::query("UPDATE guild_member SET member_rank = ? WHERE char_name = ?")
            .bind(rank as i64)
            .bind(key(char_name))
            .execute(&self.pool)
            .await?;
        Ok(r.rows_affected() > 0)
    }

    /// 角色所在行会名（None=无会）。
    pub async fn guild_of(&self, char_name: &str) -> Result<Option<String>, DbError> {
        let v: Option<String> =
            sqlx::query_scalar("SELECT guild_name FROM guild_member WHERE char_name = ?")
                .bind(key(char_name))
                .fetch_optional(&self.pool)
                .await?;
        Ok(v)
    }

    pub async fn members_of(&self, guild_name: &str) -> Result<Vec<MemberRow>, DbError> {
        let rows = sqlx::query(
            "SELECT guild_name, char_name, member_rank FROM guild_member \
             WHERE guild_name = ? ORDER BY member_rank DESC, char_name",
        )
        .bind(key(guild_name))
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|r| {
                Ok(MemberRow {
                    guild_name: r.try_get("guild_name")?,
                    char_name: r.try_get("char_name")?,
                    rank: r.try_get::<i64, _>("member_rank")? as u8,
                })
            })
            .collect()
    }

    // ---- guild_ware ----

    /// 仓库存入（按 std_idx 聚合累加）。
    pub async fn ware_deposit(
        &self,
        guild_name: &str,
        std_idx: u32,
        count: u32,
    ) -> Result<(), DbError> {
        if count == 0 {
            return Err(DbError::LimitReached("ware count 0".into()));
        }
        sqlx::query(
            "INSERT INTO guild_ware (guild_name, std_idx, count) VALUES (?, ?, ?) \
             ON CONFLICT(guild_name, std_idx) DO UPDATE SET count = count + excluded.count",
        )
        .bind(key(guild_name))
        .bind(std_idx as i64)
        .bind(count as i64)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// 仓库取出（库存不足拒绝；取空删行）。
    pub async fn ware_withdraw(
        &self,
        guild_name: &str,
        std_idx: u32,
        count: u32,
    ) -> Result<(), DbError> {
        let name = key(guild_name);
        let cur: Option<i64> =
            sqlx::query_scalar("SELECT count FROM guild_ware WHERE guild_name = ? AND std_idx = ?")
                .bind(&name)
                .bind(std_idx as i64)
                .fetch_optional(&self.pool)
                .await?;
        let cur = cur.ok_or_else(|| DbError::NotFound(format!("ware[{name}/{std_idx}]")))?;
        if count == 0 || count as i64 > cur {
            return Err(DbError::LimitReached(format!("ware stock {cur} < {count}")));
        }
        if count as i64 == cur {
            sqlx::query("DELETE FROM guild_ware WHERE guild_name = ? AND std_idx = ?")
                .bind(&name)
                .bind(std_idx as i64)
                .execute(&self.pool)
                .await?;
        } else {
            sqlx::query(
                "UPDATE guild_ware SET count = count - ? WHERE guild_name = ? AND std_idx = ?",
            )
            .bind(count as i64)
            .bind(&name)
            .bind(std_idx as i64)
            .execute(&self.pool)
            .await?;
        }
        Ok(())
    }

    /// 仓库清单（std_idx 升序）。
    pub async fn ware_list(&self, guild_name: &str) -> Result<Vec<(u32, u32)>, DbError> {
        let rows = sqlx::query(
            "SELECT std_idx, count FROM guild_ware WHERE guild_name = ? ORDER BY std_idx",
        )
        .bind(key(guild_name))
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|r| {
                Ok((
                    r.try_get::<i64, _>("std_idx")? as u32,
                    r.try_get::<i64, _>("count")? as u32,
                ))
            })
            .collect()
    }

    // ---- castle ----

    /// upsert 城堡状态（m2 城堡 actor 定期落盘）。
    pub async fn save_castle(&self, c: &CastleRow) -> Result<(), DbError> {
        if c.name.is_empty() || c.war_state > 2 {
            return Err(DbError::LimitReached(
                "castle name/war_state invalid".into(),
            ));
        }
        if c.gold < 0 {
            return Err(DbError::LimitReached("castle gold negative".into()));
        }
        sqlx::query(
            "INSERT INTO castle (name, owner, gold, war_state, war_guild, war_tick, residence, last_income_tick) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT(name) DO UPDATE SET owner=excluded.owner, gold=excluded.gold, \
             war_state=excluded.war_state, war_guild=excluded.war_guild, war_tick=excluded.war_tick, \
             residence=excluded.residence, last_income_tick=excluded.last_income_tick",
        )
        .bind(key(&c.name))
        .bind(key(&c.owner))
        .bind(c.gold)
        .bind(c.war_state as i64)
        .bind(key(&c.war_guild))
        .bind(c.war_tick as i64)
        .bind(c.residence as i64)
        .bind(c.last_income_tick as i64)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn get_castle(&self, name: &str) -> Result<CastleRow, DbError> {
        let row = sqlx::query(
            "SELECT name, owner, gold, war_state, war_guild, war_tick, residence, last_income_tick \
             FROM castle WHERE name = ?",
        )
        .bind(key(name))
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| DbError::NotFound(format!("castle[{name}]")))?;
        Ok(CastleRow {
            name: row.try_get("name")?,
            owner: row.try_get("owner")?,
            gold: row.try_get("gold")?,
            war_state: row.try_get::<i64, _>("war_state")? as u8,
            war_guild: row.try_get("war_guild")?,
            war_tick: row.try_get::<i64, _>("war_tick")? as u64,
            residence: row.try_get::<i64, _>("residence")? as u64,
            last_income_tick: row.try_get::<i64, _>("last_income_tick")? as u64,
        })
    }

    // ---- friend ----

    /// 加好友/黑名单（幂等：重复添加不报错）。
    pub async fn friend_add(
        &self,
        who: &str,
        target: &str,
        kind: FriendKind,
    ) -> Result<(), DbError> {
        if who.eq_ignore_ascii_case(target) {
            return Err(DbError::LimitReached("self target".into()));
        }
        sqlx::query(
            "INSERT INTO friend (who, target, kind) VALUES (?, ?, ?) \
             ON CONFLICT(who, target, kind) DO NOTHING",
        )
        .bind(key(who))
        .bind(key(target))
        .bind(kind as i64)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn friend_del(
        &self,
        who: &str,
        target: &str,
        kind: FriendKind,
    ) -> Result<bool, DbError> {
        let r = sqlx::query("DELETE FROM friend WHERE who = ? AND target = ? AND kind = ?")
            .bind(key(who))
            .bind(key(target))
            .bind(kind as i64)
            .execute(&self.pool)
            .await?;
        Ok(r.rows_affected() > 0)
    }

    /// 好友/黑名单列表（target 升序）。
    pub async fn friend_list(&self, who: &str, kind: FriendKind) -> Result<Vec<String>, DbError> {
        let v: Vec<String> = sqlx::query_scalar(
            "SELECT target FROM friend WHERE who = ? AND kind = ? ORDER BY target",
        )
        .bind(key(who))
        .bind(kind as i64)
        .fetch_all(&self.pool)
        .await?;
        Ok(v)
    }

    // ---- master_apprentice ----

    /// 拜师（一徒一师：重复 → AlreadyExists；自拜拒绝）。
    pub async fn pose_master(
        &self,
        master: &str,
        apprentice: &str,
        bind_time: i64,
    ) -> Result<(), DbError> {
        if master.eq_ignore_ascii_case(apprentice) {
            return Err(DbError::LimitReached("self master".into()));
        }
        let res = sqlx::query(
            "INSERT INTO master_apprentice (apprentice, master, bind_time) VALUES (?, ?, ?)",
        )
        .bind(key(apprentice))
        .bind(key(master))
        .bind(bind_time)
        .execute(&self.pool)
        .await;
        match res {
            Ok(_) => Ok(()),
            Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
                Err(DbError::AlreadyExists(format!("apprentice {apprentice}")))
            }
            Err(e) => Err(e.into()),
        }
    }

    /// 出师（置 graduated；关系保留供出师奖励对账）。
    pub async fn graduate(&self, apprentice: &str) -> Result<bool, DbError> {
        let r = sqlx::query(
            "UPDATE master_apprentice SET graduated = 1 WHERE apprentice = ? AND graduated = 0",
        )
        .bind(key(apprentice))
        .execute(&self.pool)
        .await?;
        Ok(r.rows_affected() > 0)
    }

    /// 解除师徒（删行）。
    pub async fn unmaster(&self, apprentice: &str) -> Result<bool, DbError> {
        let r = sqlx::query("DELETE FROM master_apprentice WHERE apprentice = ?")
            .bind(key(apprentice))
            .execute(&self.pool)
            .await?;
        Ok(r.rows_affected() > 0)
    }

    pub async fn master_of(&self, apprentice: &str) -> Result<Option<BondRow>, DbError> {
        let row = sqlx::query(
            "SELECT apprentice, master, graduated, bind_time FROM master_apprentice WHERE apprentice = ?",
        )
        .bind(key(apprentice))
        .fetch_optional(&self.pool)
        .await?;
        row.map(|r| {
            Ok(BondRow {
                apprentice: r.try_get("apprentice")?,
                master: r.try_get("master")?,
                graduated: r.try_get::<i64, _>("graduated")? != 0,
                bind_time: r.try_get("bind_time")?,
            })
        })
        .transpose()
    }

    /// 师父的未出师徒弟（人数上限检查用）。
    pub async fn apprentices_of(&self, master: &str) -> Result<Vec<String>, DbError> {
        let v: Vec<String> = sqlx::query_scalar(
            "SELECT apprentice FROM master_apprentice \
             WHERE master = ? AND graduated = 0 ORDER BY apprentice",
        )
        .bind(key(master))
        .fetch_all(&self.pool)
        .await?;
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F7.13 验收测试名：db_social_tables_tests。
    #[tokio::test]
    async fn db_social_tables_tests() {
        let s = SocialStore::open_memory().await.unwrap();
        // 行会：创建（会长自动入会）+ 大小写规范化
        s.create_guild("Dragon", "MasterA", 100).await.unwrap();
        let g = s.get_guild("dragon").await.unwrap();
        assert_eq!(g.master, "mastera");
        assert_eq!(g.create_time, 100);
        assert_eq!(
            s.guild_of("MASTERA").await.unwrap().as_deref(),
            Some("dragon")
        );
        // 成员：入会/职级/列表（会长排前）
        s.add_member("Dragon", "MemberB", 0).await.unwrap();
        s.add_member("Dragon", "OfficerC", 1).await.unwrap();
        let ms = s.members_of("dragon").await.unwrap();
        assert_eq!(ms.len(), 3);
        assert_eq!(ms[0].char_name, "mastera");
        assert_eq!(ms[0].rank, 2);
        assert!(s.set_rank("memberb", 1).await.unwrap());
        // 移交：旧会长降 Member，新会长升 Master
        s.transfer_master("dragon", "officerc").await.unwrap();
        let g = s.get_guild("dragon").await.unwrap();
        assert_eq!(g.master, "officerc");
        let ms = s.members_of("dragon").await.unwrap();
        assert_eq!(ms[0].char_name, "officerc");
        assert_eq!(ms[0].rank, 2);
        // 公告/金库
        assert!(s.set_notice("dragon", "招募中").await.unwrap());
        assert_eq!(s.get_guild("dragon").await.unwrap().notice, "招募中");
        assert_eq!(s.add_guild_gold("dragon", 500).await.unwrap(), 500);
        assert_eq!(s.add_guild_gold("dragon", -200).await.unwrap(), 300);
        // 仓库：聚合存入/部分取出/取空删行
        s.ware_deposit("dragon", 1, 10).await.unwrap();
        s.ware_deposit("dragon", 1, 5).await.unwrap();
        s.ware_deposit("dragon", 2, 3).await.unwrap();
        assert_eq!(s.ware_list("dragon").await.unwrap(), vec![(1, 15), (2, 3)]);
        s.ware_withdraw("dragon", 1, 5).await.unwrap();
        s.ware_withdraw("dragon", 2, 3).await.unwrap();
        assert_eq!(s.ware_list("dragon").await.unwrap(), vec![(1, 10)]);
        // 城堡：upsert 往返（AtWar 状态）
        let c = CastleRow {
            name: "Sabuk".into(),
            owner: "dragon".into(),
            gold: 200_000,
            war_state: 2,
            war_guild: "tiger".into(),
            war_tick: 9000,
            residence: 42,
            last_income_tick: 8000,
        };
        s.save_castle(&c).await.unwrap();
        let got = s.get_castle("sabuk").await.unwrap();
        assert_eq!(
            got,
            CastleRow {
                name: "sabuk".into(),
                ..c.clone()
            }
        );
        // 覆盖更新（Peace）
        let c2 = CastleRow {
            war_state: 0,
            war_guild: "".into(),
            war_tick: 0,
            residence: 0,
            ..c
        };
        s.save_castle(&c2).await.unwrap();
        assert_eq!(s.get_castle("sabuk").await.unwrap().war_state, 0);
        // 好友/黑名单：幂等添加、分类隔离
        s.friend_add("Alice", "Bob", FriendKind::Friend)
            .await
            .unwrap();
        s.friend_add("alice", "bob", FriendKind::Friend)
            .await
            .unwrap();
        s.friend_add("alice", "carol", FriendKind::Friend)
            .await
            .unwrap();
        s.friend_add("alice", "bob", FriendKind::Blacklist)
            .await
            .unwrap();
        assert_eq!(
            s.friend_list("ALICE", FriendKind::Friend).await.unwrap(),
            vec!["bob", "carol"]
        );
        assert_eq!(
            s.friend_list("alice", FriendKind::Blacklist).await.unwrap(),
            vec!["bob"]
        );
        assert!(
            s.friend_del("alice", "bob", FriendKind::Friend)
                .await
                .unwrap()
        );
        assert!(
            !s.friend_del("alice", "bob", FriendKind::Friend)
                .await
                .unwrap()
        );
        // 师徒：拜师/出师/解除
        s.pose_master("MasterA", "NoviceX", 200).await.unwrap();
        s.pose_master("mastera", "NoviceY", 201).await.unwrap();
        assert_eq!(
            s.apprentices_of("MASTERA").await.unwrap(),
            vec!["novicex", "novicey"]
        );
        let bond = s.master_of("novicex").await.unwrap().unwrap();
        assert_eq!(bond.master, "mastera");
        assert!(!bond.graduated);
        assert!(s.graduate("novicex").await.unwrap());
        assert!(!s.graduate("novicex").await.unwrap());
        assert!(s.master_of("novicex").await.unwrap().unwrap().graduated);
        assert_eq!(s.apprentices_of("mastera").await.unwrap(), vec!["novicey"]);
        assert!(s.unmaster("novicey").await.unwrap());
        assert!(s.master_of("novicey").await.unwrap().is_none());
        // 解散：连带成员/仓库清空
        assert!(s.disband_guild("dragon").await.unwrap());
        assert!(s.guild_of("mastera").await.unwrap().is_none());
        assert!(s.members_of("dragon").await.unwrap().is_empty());
        assert!(s.ware_list("dragon").await.unwrap().is_empty());
        assert!(matches!(
            s.get_guild("dragon").await,
            Err(DbError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn social_tables_reject_invalid() {
        let s = SocialStore::open_memory().await.unwrap();
        // 空名/重名
        assert!(s.create_guild("", "a", 0).await.is_err());
        s.create_guild("g1", "m1", 0).await.unwrap();
        assert!(matches!(
            s.create_guild("G1", "m2", 0).await,
            Err(DbError::AlreadyExists(_))
        ));
        // 一人一会
        assert!(matches!(
            s.add_member("g1", "M1", 0).await,
            Err(DbError::AlreadyExists(_))
        ));
        s.create_guild("g2", "m2", 0).await.unwrap();
        assert!(matches!(
            s.add_member("g2", "m1", 0).await,
            Err(DbError::AlreadyExists(_))
        ));
        // 非法 rank
        assert!(s.add_member("g1", "x", 3).await.is_err());
        assert!(s.set_rank("m1", 9).await.is_err());
        // 移交目标非本会成员
        assert!(s.transfer_master("g1", "m2").await.is_err());
        // 金库透支
        assert!(s.add_guild_gold("g1", -1).await.is_err());
        // 仓库：0 量/超库存/无库存
        assert!(s.ware_deposit("g1", 1, 0).await.is_err());
        s.ware_deposit("g1", 1, 5).await.unwrap();
        assert!(s.ware_withdraw("g1", 1, 6).await.is_err());
        assert!(s.ware_withdraw("g1", 99, 1).await.is_err());
        // 城堡非法状态/负金库
        let bad = CastleRow {
            name: "c".into(),
            owner: "".into(),
            gold: -1,
            war_state: 0,
            war_guild: "".into(),
            war_tick: 0,
            residence: 0,
            last_income_tick: 0,
        };
        assert!(s.save_castle(&bad).await.is_err());
        let bad2 = CastleRow {
            gold: 0,
            war_state: 3,
            ..bad
        };
        assert!(s.save_castle(&bad2).await.is_err());
        // 自好友/自拜师/重复拜师
        assert!(s.friend_add("a", "A", FriendKind::Friend).await.is_err());
        assert!(s.pose_master("a", "A", 0).await.is_err());
        s.pose_master("m1", "app1", 0).await.unwrap();
        assert!(matches!(
            s.pose_master("m2", "APP1", 0).await,
            Err(DbError::AlreadyExists(_))
        ));
        // 不存在
        assert!(matches!(
            s.get_guild("nope").await,
            Err(DbError::NotFound(_))
        ));
        assert!(matches!(
            s.get_castle("nope").await,
            Err(DbError::NotFound(_))
        ));
        assert!(!s.disband_guild("nope").await.unwrap());
    }

    #[tokio::test]
    async fn social_tables_shared_pool() {
        // 与账号库共池：迁移 0001..0006 全跑，账号表不受影响
        let acc = crate::account::AccountStore::open_memory().await.unwrap();
        let s = SocialStore::from_pool(acc.pool().clone());
        s.create_guild("共享会", "会长", 1).await.unwrap();
        // 中文名字不受 ascii 小写影响
        assert_eq!(s.get_guild("共享会").await.unwrap().master, "会长");
        // 账号功能仍可用（同库无冲突）
        let aid = acc
            .create(crate::account::NewAccount {
                name: "socialuser",
                password: "pw123456",
                quiz1: "q",
                answer1: "a",
                quiz2: "q2",
                answer2: "a2",
                reg_ip: "127.0.0.1",
                reg_time: 1,
            })
            .await
            .unwrap();
        assert!(!aid.is_none());
    }
}
