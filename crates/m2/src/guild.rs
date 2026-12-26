//! 行会：创建/成员/仓库/公告（P5-T05，F6）。
//!
//! 净室规则（自定参数，非原版数值翻译）：
//! - 行会名唯一（大小写规范化）；一人一会；创建者即会长。
//! - 职位：Master > Officer > Member；会长任免官员，官员可收人/踢普通成员，
//!   会长可踢任何人；会长退出须先移交，否则拒绝（解散仅会长显式操作且须清空成员）。
//! - 仓库：金币 + 物品（std_idx 计数），容量上限；存入全员可，取出仅会长/官员。
//! - 公告：会长/官员可改，长度上限 200 字符。
//! - 行会数据按名持久（跨会话）；掉线不清理成员关系。

use std::collections::BTreeMap;

pub const MAX_MEMBERS: usize = 100;
pub const MAX_WAREHOUSE_SLOTS: usize = 50;
pub const NOTICE_MAX_LEN: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rank {
    Member,
    Officer,
    Master,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GuildError {
    #[error("guild name taken")]
    NameTaken,
    #[error("no such guild")]
    NoSuchGuild,
    #[error("already in a guild")]
    AlreadyInGuild,
    #[error("not in a guild")]
    NotInGuild,
    #[error("not a member of this guild")]
    NotMember,
    #[error("permission denied")]
    PermissionDenied,
    #[error("guild full")]
    GuildFull,
    #[error("cannot target self")]
    SelfTarget,
    #[error("master must transfer before leaving")]
    MasterMustTransfer,
    #[error("disband requires empty membership")]
    NotEmpty,
    #[error("warehouse full")]
    WarehouseFull,
    #[error("insufficient warehouse stock")]
    Insufficient,
    #[error("notice too long ({0})")]
    NoticeTooLong(usize),
    #[error("invalid amount")]
    InvalidAmount,
}

#[derive(Debug, Clone)]
pub struct GuildMember {
    pub name: String,
    pub rank: Rank,
}

/// 仓库物品（按 std_idx 聚合计数）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WareItem {
    pub std_idx: u32,
    pub count: u32,
}

#[derive(Debug, Clone)]
pub struct Guild {
    pub name: String,
    pub master: String,
    pub members: BTreeMap<String, GuildMember>,
    pub notice: String,
    pub gold: i64,
    pub items: BTreeMap<u32, u32>,
}

/// 行会世界（单 actor 独占；按名持久）。
#[derive(Debug, Default)]
pub struct GuildWorld {
    guilds: BTreeMap<String, Guild>,
    /// 角色名 -> 行会名（均已小写规范化）。
    member_of: BTreeMap<String, String>,
}

fn key(s: &str) -> String {
    s.to_ascii_lowercase()
}

impl GuildWorld {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn guild_of(&self, name: &str) -> Option<&Guild> {
        self.guilds.get(&key(name))
    }

    pub fn guild_name_of(&self, who: &str) -> Option<&str> {
        self.member_of.get(&key(who)).map(String::as_str)
    }

    fn rank_of(&self, who: &str) -> Result<(String, Rank), GuildError> {
        let gname = self
            .member_of
            .get(&key(who))
            .cloned()
            .ok_or(GuildError::NotInGuild)?;
        let g = self.guilds.get(&gname).ok_or(GuildError::NoSuchGuild)?;
        let m = g.members.get(&key(who)).ok_or(GuildError::NotMember)?;
        Ok((gname, m.rank))
    }

    /// 创建行会（创建费用由调用方结算）。
    pub fn create(&mut self, master: &str, guild_name: &str) -> Result<(), GuildError> {
        let gk = key(guild_name);
        if gk.is_empty() {
            return Err(GuildError::InvalidAmount);
        }
        if self.guilds.contains_key(&gk) {
            return Err(GuildError::NameTaken);
        }
        let mk = key(master);
        if self.member_of.contains_key(&mk) {
            return Err(GuildError::AlreadyInGuild);
        }
        let mut members = BTreeMap::new();
        members.insert(
            mk.clone(),
            GuildMember {
                name: mk.clone(),
                rank: Rank::Master,
            },
        );
        self.guilds.insert(
            gk.clone(),
            Guild {
                name: gk.clone(),
                master: mk.clone(),
                members,
                notice: String::new(),
                gold: 0,
                items: BTreeMap::new(),
            },
        );
        self.member_of.insert(mk, gk);
        Ok(())
    }

    /// 收人（会长/官员）。
    pub fn add_member(&mut self, actor: &str, target: &str) -> Result<(), GuildError> {
        let (gname, rank) = self.rank_of(actor)?;
        if rank < Rank::Officer {
            return Err(GuildError::PermissionDenied);
        }
        let tk = key(target);
        if self.member_of.contains_key(&tk) {
            return Err(GuildError::AlreadyInGuild);
        }
        let g = self.guilds.get_mut(&gname).ok_or(GuildError::NoSuchGuild)?;
        if g.members.len() >= MAX_MEMBERS {
            return Err(GuildError::GuildFull);
        }
        g.members.insert(
            tk.clone(),
            GuildMember {
                name: tk.clone(),
                rank: Rank::Member,
            },
        );
        self.member_of.insert(tk, gname);
        Ok(())
    }

    /// 踢人：会长可踢任何人（除自己）；官员只能踢普通成员。
    pub fn kick(&mut self, actor: &str, target: &str) -> Result<(), GuildError> {
        if key(actor) == key(target) {
            return Err(GuildError::SelfTarget);
        }
        let (gname, rank) = self.rank_of(actor)?;
        let g = self.guilds.get(&gname).ok_or(GuildError::NoSuchGuild)?;
        let tm = g.members.get(&key(target)).ok_or(GuildError::NotMember)?;
        if rank < Rank::Officer || (rank == Rank::Officer && tm.rank >= Rank::Officer) {
            return Err(GuildError::PermissionDenied);
        }
        let g = self.guilds.get_mut(&gname).unwrap();
        g.members.remove(&key(target));
        self.member_of.remove(&key(target));
        Ok(())
    }

    /// 任免官员（仅会长）。
    pub fn set_rank(&mut self, actor: &str, target: &str, rank: Rank) -> Result<(), GuildError> {
        if key(actor) == key(target) {
            return Err(GuildError::SelfTarget);
        }
        let (gname, arank) = self.rank_of(actor)?;
        if arank != Rank::Master || rank == Rank::Master {
            return Err(GuildError::PermissionDenied);
        }
        let g = self.guilds.get_mut(&gname).ok_or(GuildError::NoSuchGuild)?;
        let tm = g
            .members
            .get_mut(&key(target))
            .ok_or(GuildError::NotMember)?;
        tm.rank = rank;
        Ok(())
    }

    /// 移交会长（仅会长；目标须本会成员）。
    pub fn transfer(&mut self, actor: &str, target: &str) -> Result<(), GuildError> {
        if key(actor) == key(target) {
            return Err(GuildError::SelfTarget);
        }
        let (gname, rank) = self.rank_of(actor)?;
        if rank != Rank::Master {
            return Err(GuildError::PermissionDenied);
        }
        let g = self.guilds.get_mut(&gname).ok_or(GuildError::NoSuchGuild)?;
        if !g.members.contains_key(&key(target)) {
            return Err(GuildError::NotMember);
        }
        g.members.get_mut(&key(actor)).unwrap().rank = Rank::Member;
        g.members.get_mut(&key(target)).unwrap().rank = Rank::Master;
        g.master = key(target);
        Ok(())
    }

    /// 退出：会长须先移交。返回是否触发解散（最后一人退出）。
    pub fn leave(&mut self, who: &str) -> Result<bool, GuildError> {
        let (gname, rank) = self.rank_of(who)?;
        if rank == Rank::Master {
            return Err(GuildError::MasterMustTransfer);
        }
        let g = self.guilds.get_mut(&gname).unwrap();
        g.members.remove(&key(who));
        self.member_of.remove(&key(who));
        if g.members.is_empty() {
            self.guilds.remove(&gname);
            return Ok(true);
        }
        Ok(false)
    }

    /// 解散（仅会长且只剩会长一人；仓库须清空由调用方先行取出）。
    pub fn disband(&mut self, actor: &str) -> Result<(), GuildError> {
        let (gname, rank) = self.rank_of(actor)?;
        if rank != Rank::Master {
            return Err(GuildError::PermissionDenied);
        }
        let g = self.guilds.get(&gname).unwrap();
        if g.members.len() != 1 {
            return Err(GuildError::NotEmpty);
        }
        self.guilds.remove(&gname);
        self.member_of.remove(&key(actor));
        Ok(())
    }

    // ---- 仓库 ----

    pub fn deposit_gold(&mut self, who: &str, amount: i64) -> Result<(), GuildError> {
        if amount <= 0 {
            return Err(GuildError::InvalidAmount);
        }
        let (gname, _) = self.rank_of(who)?;
        self.guilds.get_mut(&gname).unwrap().gold += amount;
        Ok(())
    }

    /// 取金币（会长/官员）。
    pub fn withdraw_gold(&mut self, who: &str, amount: i64) -> Result<(), GuildError> {
        if amount <= 0 {
            return Err(GuildError::InvalidAmount);
        }
        let (gname, rank) = self.rank_of(who)?;
        if rank < Rank::Officer {
            return Err(GuildError::PermissionDenied);
        }
        let g = self.guilds.get_mut(&gname).unwrap();
        if g.gold < amount {
            return Err(GuildError::Insufficient);
        }
        g.gold -= amount;
        Ok(())
    }

    pub fn deposit_item(&mut self, who: &str, std_idx: u32, count: u32) -> Result<(), GuildError> {
        if count == 0 {
            return Err(GuildError::InvalidAmount);
        }
        let (gname, _) = self.rank_of(who)?;
        let g = self.guilds.get_mut(&gname).unwrap();
        if !g.items.contains_key(&std_idx) && g.items.len() >= MAX_WAREHOUSE_SLOTS {
            return Err(GuildError::WarehouseFull);
        }
        *g.items.entry(std_idx).or_insert(0) += count;
        Ok(())
    }

    /// 取物品（会长/官员）；取空自动移除槽位。
    pub fn withdraw_item(&mut self, who: &str, std_idx: u32, count: u32) -> Result<(), GuildError> {
        if count == 0 {
            return Err(GuildError::InvalidAmount);
        }
        let (gname, rank) = self.rank_of(who)?;
        if rank < Rank::Officer {
            return Err(GuildError::PermissionDenied);
        }
        let g = self.guilds.get_mut(&gname).unwrap();
        let stock = g.items.get_mut(&std_idx).ok_or(GuildError::Insufficient)?;
        if *stock < count {
            return Err(GuildError::Insufficient);
        }
        *stock -= count;
        if *stock == 0 {
            g.items.remove(&std_idx);
        }
        Ok(())
    }

    pub fn warehouse(&self, guild_name: &str) -> Option<(i64, Vec<WareItem>)> {
        self.guild_of(guild_name).map(|g| {
            (
                g.gold,
                g.items
                    .iter()
                    .map(|(k, v)| WareItem {
                        std_idx: *k,
                        count: *v,
                    })
                    .collect(),
            )
        })
    }

    // ---- 公告 ----

    pub fn set_notice(&mut self, who: &str, notice: &str) -> Result<(), GuildError> {
        let len = notice.chars().count();
        if len > NOTICE_MAX_LEN {
            return Err(GuildError::NoticeTooLong(len));
        }
        let (gname, rank) = self.rank_of(who)?;
        if rank < Rank::Officer {
            return Err(GuildError::PermissionDenied);
        }
        self.guilds.get_mut(&gname).unwrap().notice = notice.into();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 场景：创建→收人→任免→踢人权限矩阵。
    #[test]
    fn create_and_member_management() {
        let mut w = GuildWorld::new();
        w.create("King", "Dragons").unwrap();
        assert_eq!(w.guild_name_of("king"), Some("dragons"));
        assert_eq!(w.create("Other", "DRAGONS"), Err(GuildError::NameTaken));
        assert_eq!(w.create("King", "Second"), Err(GuildError::AlreadyInGuild));
        // 普通成员不能收人
        w.add_member("King", "a").unwrap();
        assert_eq!(w.add_member("a", "b"), Err(GuildError::PermissionDenied));
        // 官员可收人
        w.set_rank("King", "a", Rank::Officer).unwrap();
        w.add_member("a", "b").unwrap();
        // 官员不能踢官员，会长可以
        assert_eq!(w.kick("a", "King"), Err(GuildError::PermissionDenied));
        w.set_rank("King", "b", Rank::Officer).unwrap();
        assert_eq!(w.kick("a", "b"), Err(GuildError::PermissionDenied));
        w.kick("King", "b").unwrap();
        assert!(w.guild_name_of("b").is_none());
        // 不能任免会长/自踢
        assert_eq!(
            w.set_rank("King", "a", Rank::Master),
            Err(GuildError::PermissionDenied)
        );
        assert_eq!(w.kick("King", "King"), Err(GuildError::SelfTarget));
        // 非成员操作
        assert_eq!(w.add_member("outsider", "x"), Err(GuildError::NotInGuild));
        assert_eq!(w.kick("King", "outsider"), Err(GuildError::NotMember));
    }

    /// 场景：移交→原会长可退→最后一人解散。
    #[test]
    fn transfer_leave_disband() {
        let mut w = GuildWorld::new();
        w.create("King", "Dragons").unwrap();
        w.add_member("King", "a").unwrap();
        assert_eq!(w.leave("King"), Err(GuildError::MasterMustTransfer));
        assert_eq!(w.transfer("a", "King"), Err(GuildError::PermissionDenied));
        assert_eq!(w.transfer("King", "outsider"), Err(GuildError::NotMember));
        w.transfer("King", "a").unwrap();
        assert_eq!(w.guild_of("dragons").unwrap().master, "a");
        assert!(!w.leave("king").unwrap());
        // a 已是会长且只剩自己 → 可解散
        assert!(w.guild_name_of("king").is_none());
        w.disband("a").unwrap();
        assert!(w.guild_of("dragons").is_none());
        // 普通成员最后一人退出 → 自动解散
        w.create("Solo", "One").unwrap();
        assert_eq!(w.leave("Solo"), Err(GuildError::MasterMustTransfer));
        w.create("m2", "Two").unwrap();
        w.add_member("m2", "last").unwrap();
        w.transfer("m2", "last").unwrap();
        assert!(!w.leave("m2").unwrap());
        // last 是会长，须移交回…只剩自己 → disband
        w.disband("last").unwrap();
        assert!(w.guild_of("two").is_none());
    }

    #[test]
    fn disband_requires_empty() {
        let mut w = GuildWorld::new();
        w.create("King", "G").unwrap();
        w.add_member("King", "a").unwrap();
        assert_eq!(w.disband("King"), Err(GuildError::NotEmpty));
    }

    /// 场景：仓库存取权限 + 库存不足 + 槽位上限。
    #[test]
    fn warehouse_flow() {
        let mut w = GuildWorld::new();
        w.create("King", "G").unwrap();
        w.add_member("King", "m").unwrap();
        w.add_member("King", "o").unwrap();
        w.set_rank("King", "o", Rank::Officer).unwrap();
        // 全员可存
        w.deposit_gold("m", 100).unwrap();
        w.deposit_item("m", 7, 5).unwrap();
        // 普通成员不可取
        assert_eq!(w.withdraw_gold("m", 1), Err(GuildError::PermissionDenied));
        assert_eq!(
            w.withdraw_item("m", 7, 1),
            Err(GuildError::PermissionDenied)
        );
        // 官员可取
        w.withdraw_gold("o", 40).unwrap();
        w.withdraw_item("o", 7, 5).unwrap();
        let (gold, items) = w.warehouse("g").unwrap();
        assert_eq!(gold, 60);
        assert!(items.is_empty()); // 取空移除槽位
                                   // 不足/非法
        assert_eq!(w.withdraw_gold("o", 61), Err(GuildError::Insufficient));
        assert_eq!(w.withdraw_item("o", 7, 1), Err(GuildError::Insufficient));
        assert_eq!(w.deposit_gold("m", 0), Err(GuildError::InvalidAmount));
        assert_eq!(w.deposit_item("m", 1, 0), Err(GuildError::InvalidAmount));
        // 槽位上限
        for i in 0..MAX_WAREHOUSE_SLOTS as u32 {
            w.deposit_item("m", 100 + i, 1).unwrap();
        }
        assert_eq!(w.deposit_item("m", 999, 1), Err(GuildError::WarehouseFull));
        // 已有槽位可继续叠加
        w.deposit_item("m", 100, 9).unwrap();
        assert_eq!(
            w.warehouse("g")
                .unwrap()
                .1
                .iter()
                .find(|i| i.std_idx == 100)
                .unwrap()
                .count,
            10
        );
    }

    /// 场景：公告权限 + 长度上限。
    #[test]
    fn notice_flow() {
        let mut w = GuildWorld::new();
        w.create("King", "G").unwrap();
        w.add_member("King", "m").unwrap();
        assert_eq!(w.set_notice("m", "hi"), Err(GuildError::PermissionDenied));
        w.set_notice("King", "今晚攻城").unwrap();
        assert_eq!(w.guild_of("g").unwrap().notice, "今晚攻城");
        let long = "x".repeat(NOTICE_MAX_LEN + 1);
        assert_eq!(
            w.set_notice("King", &long),
            Err(GuildError::NoticeTooLong(NOTICE_MAX_LEN + 1))
        );
        assert_eq!(w.set_notice("outsider", "x"), Err(GuildError::NotInGuild));
    }

    #[test]
    fn member_limit() {
        let mut w = GuildWorld::new();
        w.create("King", "G").unwrap();
        for i in 1..MAX_MEMBERS {
            w.add_member("King", &format!("m{i}")).unwrap();
        }
        assert_eq!(w.add_member("King", "overflow"), Err(GuildError::GuildFull));
    }

    /// 掉线不清理行会（持久关系）：leave 是显式退会，掉线仅 IO 层在线表变化。
    #[test]
    fn persistence_semantics() {
        let mut w = GuildWorld::new();
        w.create("King", "G").unwrap();
        w.add_member("King", "a").unwrap();
        // 模拟掉线：不调用 leave，关系仍在
        assert_eq!(w.guild_name_of("a"), Some("g"));
        assert_eq!(w.guild_of("g").unwrap().members.len(), 2);
    }
}
