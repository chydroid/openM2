//! 社交：组队/好友/师徒/摆摊/个人商店（P5-T04，F6）。
//!
//! 净室规则（自定参数，非原版数值翻译）：
//! - 组队：上限 10 人；队长创建/邀请/踢人；队长退出自动移交，空队解散。
//! - 好友/黑名单：按角色名持久（跨会话），各上限 50；不能加自己/重复。
//! - 师徒：徒弟等级 < 28 可拜师，师父等级 >= 35；每师父最多 5 徒；
//!   徒弟到 35 级出师（graduate），双方可解除（unmaster）。
//! - 摆摊：会话级（EntityId），一人一摊；购买走内部金币账本（IO 层与 db 同步）。
//! - 个人商店：按角色名持久（CREATEMYSHOP 语义），金币结算由调用方负责。

use std::collections::{BTreeMap, BTreeSet, HashMap};

use openm2_core::id::EntityId;
use openm2_core::point::MapPoint;

pub const MAX_GROUP: usize = 10;
pub const MAX_FRIENDS: usize = 50;
pub const MAX_BLACKLIST: usize = 50;
pub const MAX_APPRENTICES: usize = 5;
pub const APPRENTICE_MAX_LEVEL: u32 = 28;
pub const MASTER_MIN_LEVEL: u32 = 35;
pub const GRADUATE_LEVEL: u32 = 35;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SocialError {
    #[error("already in group {0}")]
    AlreadyInGroup(u64),
    #[error("not in any group")]
    NotInGroup,
    #[error("no such group {0}")]
    NoSuchGroup(u64),
    #[error("group full")]
    GroupFull,
    #[error("not group leader")]
    NotLeader,
    #[error("target not in your group")]
    NotMember,
    #[error("cannot target self")]
    SelfTarget,
    #[error("friend list full")]
    FriendsFull,
    #[error("already friend")]
    AlreadyFriend,
    #[error("not friend")]
    NotFriend,
    #[error("blacklist full")]
    BlacklistFull,
    #[error("already blacklisted")]
    AlreadyBlacklisted,
    #[error("not blacklisted")]
    NotBlacklisted,
    #[error("level too high to apprentice ({0})")]
    ApprenticeTooHigh(u32),
    #[error("level too low to master ({0})")]
    MasterTooLow(u32),
    #[error("already has master")]
    HasMaster,
    #[error("master apprentice slots full")]
    MasterFull,
    #[error("no such bond")]
    NoBond,
    #[error("not graduated yet ({0})")]
    NotGraduated(u32),
    #[error("stall already open")]
    StallOpen,
    #[error("no stall")]
    NoStall,
    #[error("no such stall slot {0}")]
    BadSlot(usize),
    #[error("not enough gold")]
    NoGold,
    #[error("cannot buy own stall")]
    OwnStall,
    #[error("shop already exists")]
    ShopExists,
    #[error("no such shop")]
    NoShop,
    #[error("sold out")]
    SoldOut,
}

/// 队伍（会话级）。
#[derive(Debug, Clone)]
pub struct Group {
    pub id: u64,
    pub leader: EntityId,
    /// 按加入顺序（队长移交取首位）。
    pub members: Vec<EntityId>,
}

/// 摆摊摊位（会话级）。
#[derive(Debug, Clone)]
pub struct Stall {
    pub owner: EntityId,
    pub map: String,
    pub pos: MapPoint,
    pub title: String,
    pub entries: Vec<StallEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StallEntry {
    pub instance: u64,
    pub count: u32,
    pub price: i64,
}

/// 个人商店条目（持久，按 std_idx 计价）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShopEntry {
    pub std_idx: u32,
    pub count: u32,
    pub price: i64,
}

#[derive(Debug, Clone, Default)]
pub struct PersonalShop {
    pub title: String,
    pub entries: Vec<ShopEntry>,
    /// FORBIDMYSHOP：被禁止开店（管理员）。
    pub forbidden: bool,
}

/// 社交世界（单 actor 独占；好友/师徒/个人商店按名持久，组队/摆摊按会话）。
#[derive(Debug, Default)]
pub struct SocialWorld {
    groups: BTreeMap<u64, Group>,
    next_group: u64,
    member_of: HashMap<EntityId, u64>,
    friends: BTreeMap<String, BTreeSet<String>>,
    blacklist: BTreeMap<String, BTreeSet<String>>,
    /// 徒弟名 -> 师父名。
    bonds: BTreeMap<String, String>,
    stalls: HashMap<EntityId, Stall>,
    shops: BTreeMap<String, PersonalShop>,
    gold: HashMap<EntityId, i64>,
}

impl SocialWorld {
    pub fn new() -> Self {
        Self::default()
    }

    // ---- 金币账本（IO 层登录时注入、变更时回写 db）----

    pub fn set_gold(&mut self, id: EntityId, amount: i64) {
        self.gold.insert(id, amount.max(0));
    }

    pub fn gold(&self, id: EntityId) -> i64 {
        self.gold.get(&id).copied().unwrap_or(0)
    }

    // ---- 组队 ----

    pub fn group_create(&mut self, leader: EntityId) -> Result<u64, SocialError> {
        if let Some(g) = self.member_of.get(&leader) {
            return Err(SocialError::AlreadyInGroup(*g));
        }
        self.next_group += 1;
        let gid = self.next_group;
        self.groups.insert(
            gid,
            Group {
                id: gid,
                leader,
                members: vec![leader],
            },
        );
        self.member_of.insert(leader, gid);
        Ok(gid)
    }

    /// 队长邀请（目标须无队）。
    pub fn group_invite(&mut self, leader: EntityId, target: EntityId) -> Result<u64, SocialError> {
        if leader == target {
            return Err(SocialError::SelfTarget);
        }
        let gid = *self.member_of.get(&leader).ok_or(SocialError::NotInGroup)?;
        let g = self
            .groups
            .get_mut(&gid)
            .ok_or(SocialError::NoSuchGroup(gid))?;
        if g.leader != leader {
            return Err(SocialError::NotLeader);
        }
        if let Some(other) = self.member_of.get(&target) {
            return Err(SocialError::AlreadyInGroup(*other));
        }
        if g.members.len() >= MAX_GROUP {
            return Err(SocialError::GroupFull);
        }
        g.members.push(target);
        self.member_of.insert(target, gid);
        Ok(gid)
    }

    pub fn group_kick(&mut self, leader: EntityId, target: EntityId) -> Result<(), SocialError> {
        if leader == target {
            return Err(SocialError::SelfTarget);
        }
        let gid = *self.member_of.get(&leader).ok_or(SocialError::NotInGroup)?;
        let g = self
            .groups
            .get_mut(&gid)
            .ok_or(SocialError::NoSuchGroup(gid))?;
        if g.leader != leader {
            return Err(SocialError::NotLeader);
        }
        if self.member_of.get(&target) != Some(&gid) {
            return Err(SocialError::NotMember);
        }
        g.members.retain(|m| *m != target);
        self.member_of.remove(&target);
        Ok(())
    }

    /// 退出：队长退出移交给首位剩余成员；最后一人退出解散。
    /// 返回 (解散的队 id, 新队长)。
    pub fn group_leave(
        &mut self,
        id: EntityId,
    ) -> Result<(Option<u64>, Option<EntityId>), SocialError> {
        let gid = *self.member_of.get(&id).ok_or(SocialError::NotInGroup)?;
        let g = self
            .groups
            .get_mut(&gid)
            .ok_or(SocialError::NoSuchGroup(gid))?;
        g.members.retain(|m| *m != id);
        self.member_of.remove(&id);
        if g.members.is_empty() {
            self.groups.remove(&gid);
            return Ok((Some(gid), None));
        }
        let mut new_leader = None;
        if g.leader == id {
            g.leader = g.members[0];
            new_leader = Some(g.leader);
        }
        Ok((None, new_leader))
    }

    pub fn group_of(&self, id: EntityId) -> Option<&Group> {
        self.member_of.get(&id).and_then(|g| self.groups.get(g))
    }

    pub fn is_leader(&self, id: EntityId) -> bool {
        self.group_of(id).map(|g| g.leader == id).unwrap_or(false)
    }

    /// 掉线清理：退出队伍 + 收摊（IO 层 Leave 时调用）。
    pub fn on_leave(&mut self, id: EntityId) {
        let _ = self.group_leave(id);
        self.stalls.remove(&id);
        self.gold.remove(&id);
    }

    // ---- 好友 / 黑名单（按名）----

    pub fn friend_add(&mut self, who: &str, target: &str) -> Result<(), SocialError> {
        if who == target {
            return Err(SocialError::SelfTarget);
        }
        let list = self.friends.entry(who.to_ascii_lowercase()).or_default();
        if list.len() >= MAX_FRIENDS {
            return Err(SocialError::FriendsFull);
        }
        if !list.insert(target.to_ascii_lowercase()) {
            return Err(SocialError::AlreadyFriend);
        }
        Ok(())
    }

    pub fn friend_del(&mut self, who: &str, target: &str) -> Result<(), SocialError> {
        let key = who.to_ascii_lowercase();
        let ok = self
            .friends
            .get_mut(&key)
            .map(|l| l.remove(&target.to_ascii_lowercase()))
            .unwrap_or(false);
        if ok {
            Ok(())
        } else {
            Err(SocialError::NotFriend)
        }
    }

    pub fn friends(&self, who: &str) -> Vec<String> {
        self.friends
            .get(&who.to_ascii_lowercase())
            .map(|s| s.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn is_friend(&self, who: &str, target: &str) -> bool {
        self.friends
            .get(&who.to_ascii_lowercase())
            .map(|s| s.contains(&target.to_ascii_lowercase()))
            .unwrap_or(false)
    }

    pub fn blacklist_add(&mut self, who: &str, target: &str) -> Result<(), SocialError> {
        if who == target {
            return Err(SocialError::SelfTarget);
        }
        let list = self.blacklist.entry(who.to_ascii_lowercase()).or_default();
        if list.len() >= MAX_BLACKLIST {
            return Err(SocialError::BlacklistFull);
        }
        if !list.insert(target.to_ascii_lowercase()) {
            return Err(SocialError::AlreadyBlacklisted);
        }
        Ok(())
    }

    pub fn blacklist_del(&mut self, who: &str, target: &str) -> Result<(), SocialError> {
        let ok = self
            .blacklist
            .get_mut(&who.to_ascii_lowercase())
            .map(|l| l.remove(&target.to_ascii_lowercase()))
            .unwrap_or(false);
        if ok {
            Ok(())
        } else {
            Err(SocialError::NotBlacklisted)
        }
    }

    /// 私聊拦截判定（chat 层调用）。
    pub fn is_blacklisted(&self, who: &str, target: &str) -> bool {
        self.blacklist
            .get(&who.to_ascii_lowercase())
            .map(|s| s.contains(&target.to_ascii_lowercase()))
            .unwrap_or(false)
    }

    // ---- 师徒（按名）----

    pub fn apprentice_count(&self, master: &str) -> usize {
        let m = master.to_ascii_lowercase();
        self.bonds.values().filter(|v| **v == m).count()
    }

    pub fn master_of(&self, apprentice: &str) -> Option<&str> {
        self.bonds
            .get(&apprentice.to_ascii_lowercase())
            .map(String::as_str)
    }

    /// 拜师（POSEMASTER 语义）：等级门槛 + 名额 + 不可自拜/已有师父。
    pub fn pose_master(
        &mut self,
        apprentice: &str,
        master: &str,
        apprentice_level: u32,
        master_level: u32,
    ) -> Result<(), SocialError> {
        if apprentice.eq_ignore_ascii_case(master) {
            return Err(SocialError::SelfTarget);
        }
        if apprentice_level >= APPRENTICE_MAX_LEVEL {
            return Err(SocialError::ApprenticeTooHigh(apprentice_level));
        }
        if master_level < MASTER_MIN_LEVEL {
            return Err(SocialError::MasterTooLow(master_level));
        }
        let a = apprentice.to_ascii_lowercase();
        if self.bonds.contains_key(&a) {
            return Err(SocialError::HasMaster);
        }
        if self.apprentice_count(master) >= MAX_APPRENTICES {
            return Err(SocialError::MasterFull);
        }
        self.bonds.insert(a, master.to_ascii_lowercase());
        Ok(())
    }

    /// 出师（徒弟达到毕业等级）。
    pub fn graduate(&mut self, apprentice: &str, level: u32) -> Result<String, SocialError> {
        let a = apprentice.to_ascii_lowercase();
        if !self.bonds.contains_key(&a) {
            return Err(SocialError::NoBond);
        }
        if level < GRADUATE_LEVEL {
            return Err(SocialError::NotGraduated(level));
        }
        Ok(self.bonds.remove(&a).unwrap())
    }

    /// 解除师徒（任一方发起，UNMASTER/DELMASTER 语义）。
    pub fn unmaster(&mut self, apprentice: &str) -> Result<String, SocialError> {
        self.bonds
            .remove(&apprentice.to_ascii_lowercase())
            .ok_or(SocialError::NoBond)
    }

    pub fn apprentices(&self, master: &str) -> Vec<String> {
        let m = master.to_ascii_lowercase();
        self.bonds
            .iter()
            .filter(|(_, v)| **v == m)
            .map(|(k, _)| k.clone())
            .collect()
    }

    // ---- 摆摊（会话级，内部金币账本）----

    pub fn stall_open(
        &mut self,
        owner: EntityId,
        map: &str,
        pos: MapPoint,
        title: &str,
        entries: Vec<StallEntry>,
    ) -> Result<(), SocialError> {
        if self.stalls.contains_key(&owner) {
            return Err(SocialError::StallOpen);
        }
        if entries.iter().any(|e| e.price <= 0 || e.count == 0) {
            return Err(SocialError::BadSlot(usize::MAX));
        }
        self.stalls.insert(
            owner,
            Stall {
                owner,
                map: map.to_ascii_lowercase(),
                pos,
                title: title.into(),
                entries,
            },
        );
        Ok(())
    }

    pub fn stall_of(&self, owner: EntityId) -> Option<&Stall> {
        self.stalls.get(&owner)
    }

    /// 购买整条摊位条目：金币过户 + 条目移除。返回买到的 (instance, count)。
    pub fn stall_buy(
        &mut self,
        buyer: EntityId,
        owner: EntityId,
        slot: usize,
    ) -> Result<(u64, u32), SocialError> {
        if buyer == owner {
            return Err(SocialError::OwnStall);
        }
        let stall = self.stalls.get(&owner).ok_or(SocialError::NoStall)?;
        let entry = stall
            .entries
            .get(slot)
            .ok_or(SocialError::BadSlot(slot))?
            .clone();
        if self.gold(buyer) < entry.price {
            return Err(SocialError::NoGold);
        }
        *self.gold.entry(buyer).or_insert(0) -= entry.price;
        *self.gold.entry(owner).or_insert(0) += entry.price;
        self.stalls.get_mut(&owner).unwrap().entries.remove(slot);
        Ok((entry.instance, entry.count))
    }

    /// 收摊：返回未售出条目（IO 层归还背包）。
    pub fn stall_close(&mut self, owner: EntityId) -> Result<Vec<StallEntry>, SocialError> {
        self.stalls
            .remove(&owner)
            .map(|s| s.entries)
            .ok_or(SocialError::NoStall)
    }

    // ---- 个人商店（按名持久；金币结算由调用方负责）----

    pub fn shop_create(
        &mut self,
        owner: &str,
        title: &str,
        entries: Vec<ShopEntry>,
    ) -> Result<(), SocialError> {
        let key = owner.to_ascii_lowercase();
        if self.shops.contains_key(&key) {
            return Err(SocialError::ShopExists);
        }
        if entries.iter().any(|e| e.price <= 0 || e.count == 0) {
            return Err(SocialError::BadSlot(usize::MAX));
        }
        self.shops.insert(
            key,
            PersonalShop {
                title: title.into(),
                entries,
                forbidden: false,
            },
        );
        Ok(())
    }

    pub fn shop_of(&self, owner: &str) -> Option<&PersonalShop> {
        self.shops.get(&owner.to_ascii_lowercase())
    }

    /// 管理员禁店（FORBIDMYSHOP）：立即下架。
    pub fn shop_forbid(&mut self, owner: &str) -> Result<(), SocialError> {
        let shop = self
            .shops
            .get_mut(&owner.to_ascii_lowercase())
            .ok_or(SocialError::NoShop)?;
        shop.forbidden = true;
        shop.entries.clear();
        Ok(())
    }

    /// 购买：校验禁售/库存，扣减数量；返回 (std_idx, count, 总价)。
    /// 金币过户由调用方（IO 层/db）完成。
    pub fn shop_buy(
        &mut self,
        owner: &str,
        slot: usize,
        amount: u32,
    ) -> Result<(u32, u32, i64), SocialError> {
        let shop = self
            .shops
            .get_mut(&owner.to_ascii_lowercase())
            .ok_or(SocialError::NoShop)?;
        if shop.forbidden {
            return Err(SocialError::SoldOut);
        }
        let entry = shop
            .entries
            .get_mut(slot)
            .ok_or(SocialError::BadSlot(slot))?;
        if amount == 0 || entry.count < amount {
            return Err(SocialError::SoldOut);
        }
        entry.count -= amount;
        let total = entry.price * amount as i64;
        let std_idx = entry.std_idx;
        if entry.count == 0 {
            shop.entries.remove(slot);
        }
        Ok((std_idx, amount, total))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(n: u64) -> EntityId {
        EntityId(n)
    }

    /// 场景：建队→邀请→踢人→队长退出移交→解散。
    #[test]
    fn group_lifecycle() {
        let mut w = SocialWorld::new();
        let gid = w.group_create(e(1)).unwrap();
        assert!(w.is_leader(e(1)));
        assert_eq!(w.group_create(e(1)), Err(SocialError::AlreadyInGroup(gid)));
        w.group_invite(e(1), e(2)).unwrap();
        w.group_invite(e(1), e(3)).unwrap();
        // 非队长不能邀请/踢人
        assert_eq!(w.group_invite(e(2), e(4)), Err(SocialError::NotLeader));
        assert_eq!(w.group_kick(e(2), e(3)), Err(SocialError::NotLeader));
        // 已在队者不能再被邀请
        assert_eq!(
            w.group_invite(e(1), e(2)),
            Err(SocialError::AlreadyInGroup(gid))
        );
        w.group_kick(e(1), e(3)).unwrap();
        assert!(w.group_of(e(3)).is_none());
        // 队长退出 → 移交给 e(2)
        let (disbanded, new_leader) = w.group_leave(e(1)).unwrap();
        assert_eq!(disbanded, None);
        assert_eq!(new_leader, Some(e(2)));
        assert!(w.is_leader(e(2)));
        // 最后一人退出 → 解散
        let (disbanded, _) = w.group_leave(e(2)).unwrap();
        assert_eq!(disbanded, Some(gid));
        assert!(w.group_of(e(2)).is_none());
        assert_eq!(w.group_leave(e(2)), Err(SocialError::NotInGroup));
    }

    #[test]
    fn group_full_and_self_target() {
        let mut w = SocialWorld::new();
        w.group_create(e(1)).unwrap();
        assert_eq!(w.group_invite(e(1), e(1)), Err(SocialError::SelfTarget));
        for i in 2..=MAX_GROUP as u64 {
            w.group_invite(e(1), e(i)).unwrap();
        }
        assert_eq!(w.group_invite(e(1), e(100)), Err(SocialError::GroupFull));
    }

    /// 场景：好友双向独立 + 黑名单拦截私聊。
    #[test]
    fn friends_and_blacklist() {
        let mut w = SocialWorld::new();
        w.friend_add("Alice", "Bob").unwrap();
        assert!(w.is_friend("alice", "bob")); // 大小写规范化
        assert!(!w.is_friend("bob", "alice")); // 单向
        assert_eq!(
            w.friend_add("Alice", "BOB"),
            Err(SocialError::AlreadyFriend)
        );
        assert_eq!(w.friend_add("Alice", "Alice"), Err(SocialError::SelfTarget));
        w.friend_del("Alice", "Bob").unwrap();
        assert_eq!(w.friend_del("Alice", "Bob"), Err(SocialError::NotFriend));
        w.blacklist_add("Bob", "Mallory").unwrap();
        assert!(w.is_blacklisted("bob", "mallory"));
        w.blacklist_del("Bob", "Mallory").unwrap();
        assert!(!w.is_blacklisted("bob", "mallory"));
        assert_eq!(
            w.blacklist_del("Bob", "Mallory"),
            Err(SocialError::NotBlacklisted)
        );
    }

    #[test]
    fn friend_limit() {
        let mut w = SocialWorld::new();
        for i in 0..MAX_FRIENDS {
            w.friend_add("a", &format!("f{i}")).unwrap();
        }
        assert_eq!(w.friend_add("a", "overflow"), Err(SocialError::FriendsFull));
    }

    /// 场景：拜师门槛→名额→出师→解除。
    #[test]
    fn mentor_lifecycle() {
        let mut w = SocialWorld::new();
        // 等级门槛
        assert_eq!(
            w.pose_master("tom", "master", 30, 40),
            Err(SocialError::ApprenticeTooHigh(30))
        );
        assert_eq!(
            w.pose_master("tom", "master", 10, 20),
            Err(SocialError::MasterTooLow(20))
        );
        w.pose_master("tom", "master", 10, 40).unwrap();
        assert_eq!(w.master_of("Tom"), Some("master"));
        assert_eq!(
            w.pose_master("tom", "other", 10, 40),
            Err(SocialError::HasMaster)
        );
        // 名额
        for i in 1..MAX_APPRENTICES {
            w.pose_master(&format!("a{i}"), "master", 10, 40).unwrap();
        }
        assert_eq!(
            w.pose_master("overflow", "master", 10, 40),
            Err(SocialError::MasterFull)
        );
        assert_eq!(w.apprentice_count("MASTER"), MAX_APPRENTICES);
        // 出师
        assert_eq!(w.graduate("tom", 30), Err(SocialError::NotGraduated(30)));
        assert_eq!(w.graduate("tom", GRADUATE_LEVEL).unwrap(), "master");
        assert!(w.master_of("tom").is_none());
        // 解除
        w.pose_master("tom", "master", 10, 40).unwrap();
        assert_eq!(w.unmaster("tom").unwrap(), "master");
        assert_eq!(w.unmaster("tom"), Err(SocialError::NoBond));
        assert_eq!(
            w.pose_master("self", "SELF", 10, 40),
            Err(SocialError::SelfTarget)
        );
    }

    /// 场景：开摊→他人购买（金币过户）→自购拒绝→收摊归还。
    #[test]
    fn stall_trade_flow() {
        let mut w = SocialWorld::new();
        w.set_gold(e(2), 1000);
        let entries = vec![
            StallEntry {
                instance: 11,
                count: 1,
                price: 300,
            },
            StallEntry {
                instance: 12,
                count: 5,
                price: 100,
            },
        ];
        w.stall_open(e(1), "0", MapPoint::new(3, 3), "杂货", entries.clone())
            .unwrap();
        assert_eq!(
            w.stall_open(e(1), "0", MapPoint::new(3, 3), "x", vec![]),
            Err(SocialError::StallOpen)
        );
        assert_eq!(w.stall_buy(e(1), e(1), 0), Err(SocialError::OwnStall));
        assert_eq!(w.stall_buy(e(3), e(1), 0), Err(SocialError::NoGold));
        assert_eq!(w.stall_buy(e(2), e(1), 9), Err(SocialError::BadSlot(9)));
        assert_eq!(w.stall_buy(e(2), e(1), 0).unwrap(), (11, 1));
        assert_eq!(w.gold(e(2)), 700);
        assert_eq!(w.gold(e(1)), 300);
        // 收摊归还剩余
        let left = w.stall_close(e(1)).unwrap();
        assert_eq!(left, vec![entries[1].clone()]);
        assert_eq!(w.stall_close(e(1)), Err(SocialError::NoStall));
        assert_eq!(w.stall_buy(e(2), e(1), 0), Err(SocialError::NoStall));
    }

    #[test]
    fn stall_invalid_entries() {
        let mut w = SocialWorld::new();
        assert!(
            w.stall_open(
                e(1),
                "0",
                MapPoint::new(1, 1),
                "t",
                vec![StallEntry {
                    instance: 1,
                    count: 1,
                    price: 0
                }]
            )
            .is_err()
        );
        assert!(
            w.stall_open(
                e(1),
                "0",
                MapPoint::new(1, 1),
                "t",
                vec![StallEntry {
                    instance: 1,
                    count: 0,
                    price: 5
                }]
            )
            .is_err()
        );
    }

    /// 场景：个人商店创建→部分购买→售罄下架→禁店。
    #[test]
    fn personal_shop_flow() {
        let mut w = SocialWorld::new();
        let entries = vec![
            ShopEntry {
                std_idx: 7,
                count: 10,
                price: 50,
            },
            ShopEntry {
                std_idx: 8,
                count: 1,
                price: 999,
            },
        ];
        w.shop_create("Alice", "药水店", entries).unwrap();
        assert_eq!(
            w.shop_create("alice", "x", vec![]),
            Err(SocialError::ShopExists)
        );
        // 部分购买
        assert_eq!(w.shop_buy("ALICE", 0, 4).unwrap(), (7, 4, 200));
        assert_eq!(w.shop_of("alice").unwrap().entries[0].count, 6);
        // 超量拒绝
        assert_eq!(w.shop_buy("alice", 0, 7), Err(SocialError::SoldOut));
        // 买空 → 条目下架
        assert_eq!(w.shop_buy("alice", 1, 1).unwrap(), (8, 1, 999));
        assert_eq!(w.shop_of("alice").unwrap().entries.len(), 1);
        // 禁店
        w.shop_forbid("alice").unwrap();
        assert_eq!(w.shop_buy("alice", 0, 1), Err(SocialError::SoldOut));
        assert_eq!(w.shop_forbid("nobody"), Err(SocialError::NoShop));
        assert_eq!(w.shop_buy("nobody", 0, 1), Err(SocialError::NoShop));
    }

    /// 场景：掉线清理（退队 + 收摊 + 金币账本移除）。
    #[test]
    fn leave_cleanup() {
        let mut w = SocialWorld::new();
        w.group_create(e(1)).unwrap();
        w.group_invite(e(1), e(2)).unwrap();
        w.set_gold(e(1), 500);
        w.stall_open(
            e(1),
            "0",
            MapPoint::new(1, 1),
            "t",
            vec![StallEntry {
                instance: 1,
                count: 1,
                price: 10,
            }],
        )
        .unwrap();
        w.on_leave(e(1));
        assert!(w.stall_of(e(1)).is_none());
        assert_eq!(w.gold(e(1)), 0);
        // 队长掉线 → 移交 e(2)
        assert!(w.is_leader(e(2)));
        // 好友/师徒/个人商店不受掉线影响（持久）
        w.friend_add("a", "b").unwrap();
        w.on_leave(e(9));
        assert!(w.is_friend("a", "b"));
    }
}
