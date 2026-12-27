//! C-T12：行会/交易/摆摊/社交 UI（F13.18，文本级）。
//!
//! 客户端不做裁决：行会/组队/好友/摆摊/商店数据以服务端推送为准
//! （对拍测试验证与 m2::GuildWorld/SocialWorld 状态一致）。
//! 交易口径：摆摊 stall_buy / 个人商店 shop_buy（m2 无面对面 trade 模块）。
//! G 键开关面板，打开时数字键 1-5 切页（行会/组队/好友/摆摊/商店），Esc 关闭。

use openm2_core::EntityId;

/// 社交面板页签。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SocialTab {
    #[default]
    Guild,
    Group,
    Friends,
    Stall,
    Shop,
}

impl SocialTab {
    pub fn tag(self) -> &'static str {
        match self {
            SocialTab::Guild => "guild",
            SocialTab::Group => "group",
            SocialTab::Friends => "friends",
            SocialTab::Stall => "stall",
            SocialTab::Shop => "shop",
        }
    }

    /// 数字键 1-5 → 页签（越界返回 None）。
    pub fn from_digit(n: usize) -> Option<Self> {
        match n {
            1 => Some(SocialTab::Guild),
            2 => Some(SocialTab::Group),
            3 => Some(SocialTab::Friends),
            4 => Some(SocialTab::Stall),
            5 => Some(SocialTab::Shop),
            _ => None,
        }
    }
}

/// 行会视图（服务端推送快照）。
#[derive(Clone, Debug, Default)]
pub struct GuildView {
    pub name: String,
    pub master: String,
    pub notice: String,
    pub gold: i64,
    /// (名字, 职位标签 master/officer/member)。
    pub members: Vec<(String, String)>,
    /// 仓库物品 (std_idx, count)。
    pub ware: Vec<(u32, u32)>,
}

/// 组队视图。
#[derive(Clone, Debug)]
pub struct GroupView {
    pub leader: EntityId,
    pub members: Vec<EntityId>,
}

impl Default for GroupView {
    fn default() -> Self {
        Self {
            leader: EntityId(0),
            members: Vec::new(),
        }
    }
}

/// 摆摊视图（会话级）。
#[derive(Clone, Debug)]
pub struct StallView {
    pub owner: EntityId,
    pub title: String,
    /// (instance, count, price)。
    pub entries: Vec<(u64, u32, i64)>,
}

impl Default for StallView {
    fn default() -> Self {
        Self {
            owner: EntityId(0),
            title: String::new(),
            entries: Vec::new(),
        }
    }
}

/// 个人商店视图（持久）。
#[derive(Clone, Debug, Default)]
pub struct ShopView {
    pub title: String,
    pub forbidden: bool,
    /// (std_idx, count, price)。
    pub entries: Vec<(u32, u32, i64)>,
}

/// 社交面板状态。
#[derive(Clone, Debug, Default)]
pub struct SocialPanel {
    pub open: bool,
    pub tab: SocialTab,
    pub guild: Option<GuildView>,
    pub group: Option<GroupView>,
    pub friends: Vec<String>,
    pub blacklist: Vec<String>,
    pub stall: Option<StallView>,
    pub shop: Option<ShopView>,
}

impl SocialPanel {
    /// 数字键选页（仅打开时有效）。
    pub fn select(&mut self, n: usize) -> bool {
        if !self.open {
            return false;
        }
        match SocialTab::from_digit(n) {
            Some(t) => {
                self.tab = t;
                true
            }
            None => false,
        }
    }

    /// 当前页显示行（ASCII 标签 + 数据；空数据显示 no-data）。
    pub fn panel_lines(&self) -> Vec<String> {
        let mut out = vec![format!(
            "[social] {} (1guild 2group 3friends 4stall 5shop)",
            self.tab.tag()
        )];
        match self.tab {
            SocialTab::Guild => match &self.guild {
                Some(g) => {
                    out.push(format!("guild={} master={}", g.name, g.master));
                    out.push(format!("notice: {}", g.notice));
                    out.push(format!("gold={}", g.gold));
                    for (name, rank) in &g.members {
                        out.push(format!("member {name} [{rank}]"));
                    }
                    for (idx, count) in &g.ware {
                        out.push(format!("ware idx={idx} x{count}"));
                    }
                }
                None => out.push("no guild".into()),
            },
            SocialTab::Group => match &self.group {
                Some(g) => {
                    out.push(format!("leader={}", g.leader.0));
                    for m in &g.members {
                        out.push(format!("member {}", m.0));
                    }
                }
                None => out.push("no group".into()),
            },
            SocialTab::Friends => {
                for f in &self.friends {
                    out.push(format!("friend {f}"));
                }
                for b in &self.blacklist {
                    out.push(format!("blacklist {b}"));
                }
                if self.friends.is_empty() && self.blacklist.is_empty() {
                    out.push("no friends".into());
                }
            }
            SocialTab::Stall => match &self.stall {
                Some(st) => {
                    out.push(format!("stall owner={} title={}", st.owner.0, st.title));
                    for (i, (inst, count, price)) in st.entries.iter().enumerate() {
                        out.push(format!("slot{i} inst={inst} x{count} price={price}"));
                    }
                }
                None => out.push("no stall".into()),
            },
            SocialTab::Shop => match &self.shop {
                Some(sh) => {
                    out.push(format!(
                        "shop title={}{}",
                        sh.title,
                        if sh.forbidden { " [FORBIDDEN]" } else { "" }
                    ));
                    for (i, (idx, count, price)) in sh.entries.iter().enumerate() {
                        out.push(format!("slot{i} idx={idx} x{count} price={price}"));
                    }
                }
                None => out.push("no shop".into()),
            },
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F13.18 验收（对拍）：行会视图与 m2::GuildWorld 状态一致
    /// （创建/收人/任免/公告/仓库金/仓库物品）。
    #[test]
    fn guild_view_matches_server() {
        use openm2_m2::guild::{GuildWorld, Rank};
        let mut gw = GuildWorld::new();
        gw.create("alice", "TestGuild").unwrap();
        gw.add_member("alice", "bob").unwrap();
        gw.set_rank("alice", "bob", Rank::Officer).unwrap();
        gw.set_notice("alice", "welcome all").unwrap();
        gw.deposit_gold("alice", 500).unwrap();
        gw.deposit_item("alice", 7, 3).unwrap();
        let g = gw.guild_of("TestGuild").unwrap();
        let rank_tag = |r: Rank| format!("{r:?}").to_ascii_lowercase();
        let view = GuildView {
            name: g.name.clone(),
            master: g.master.clone(),
            notice: g.notice.clone(),
            gold: g.gold,
            members: g
                .members
                .iter()
                .map(|(n, m)| (n.clone(), rank_tag(m.rank)))
                .collect(),
            ware: g.items.iter().map(|(i, c)| (*i, *c)).collect(),
        };
        let mut p = SocialPanel {
            open: true,
            guild: Some(view),
            ..Default::default()
        };
        let lines = p.panel_lines();
        // 服务端按 key() 小写存储会名/成员名（对拍口径）
        assert!(lines.iter().any(|l| l == "guild=testguild master=alice"));
        assert!(lines.iter().any(|l| l == "notice: welcome all"));
        assert!(lines.iter().any(|l| l == "gold=500"));
        assert!(lines.iter().any(|l| l == "member alice [master]"));
        assert!(lines.iter().any(|l| l == "member bob [officer]"));
        assert!(lines.iter().any(|l| l == "ware idx=7 x3"));
        // 仓库口径与 warehouse() 一致
        let (gold, ware) = gw.warehouse("TestGuild").unwrap();
        assert_eq!(gold, 500);
        assert_eq!(ware.len(), 1);
        // 切页后行会数据仍在
        assert!(p.select(2));
        assert_eq!(p.tab, SocialTab::Group);
        assert!(p.select(1));
        assert!(p.panel_lines().iter().any(|l| l.contains("testguild")));
    }

    /// F13.18 验收（对拍）：组队/好友/黑名单与 m2::SocialWorld 一致。
    #[test]
    fn group_friends_blacklist_match_server() {
        use openm2_m2::social::SocialWorld;
        let mut sw = SocialWorld::new();
        // 队长须先建队（group_invite 前置：NotInGroup 否则报错）
        let gid = sw.group_create(EntityId(1)).unwrap();
        assert_eq!(sw.group_invite(EntityId(1), EntityId(2)).unwrap(), gid);
        sw.friend_add("alice", "bob").unwrap();
        sw.blacklist_add("alice", "carol").unwrap();
        let g = sw.group_of(EntityId(1)).unwrap();
        assert_eq!(g.id, gid);
        let p = SocialPanel {
            open: true,
            tab: SocialTab::Group,
            group: Some(GroupView {
                leader: g.leader,
                members: g.members.clone(),
            }),
            friends: sw.friends("alice"),
            blacklist: vec!["carol".into()],
            ..Default::default()
        };
        let lines = p.panel_lines();
        assert!(lines.iter().any(|l| l == "leader=1"));
        assert!(lines.iter().any(|l| l == "member 1"));
        assert!(lines.iter().any(|l| l == "member 2"));
        let mut p2 = p.clone();
        p2.tab = SocialTab::Friends;
        let fl = p2.panel_lines();
        assert!(fl.iter().any(|l| l == "friend bob"));
        assert!(fl.iter().any(|l| l == "blacklist carol"));
        assert!(sw.is_blacklisted("alice", "carol"));
        assert!(sw.is_friend("alice", "bob"));
    }

    /// F13.18 验收（对拍）：摆摊/个人商店视图与 m2 一致（含 FORBIDDEN 标记）。
    #[test]
    fn stall_shop_views_match_server() {
        use openm2_core::MapPoint;
        use openm2_m2::social::{ShopEntry, SocialWorld, StallEntry};
        let mut sw = SocialWorld::new();
        sw.stall_open(
            EntityId(9),
            "bichon",
            MapPoint::new(10, 10),
            "cheap swords",
            vec![StallEntry {
                instance: 42,
                count: 1,
                price: 100,
            }],
        )
        .unwrap();
        sw.shop_create(
            "alice",
            "alice shop",
            vec![ShopEntry {
                std_idx: 7,
                count: 5,
                price: 20,
            }],
        )
        .unwrap();
        let st = sw.stall_of(EntityId(9)).unwrap();
        let sh = sw.shop_of("alice").unwrap();
        let mut p = SocialPanel {
            open: true,
            tab: SocialTab::Stall,
            stall: Some(StallView {
                owner: st.owner,
                title: st.title.clone(),
                entries: st
                    .entries
                    .iter()
                    .map(|e| (e.instance, e.count, e.price))
                    .collect(),
            }),
            shop: Some(ShopView {
                title: sh.title.clone(),
                forbidden: sh.forbidden,
                entries: sh
                    .entries
                    .iter()
                    .map(|e| (e.std_idx, e.count, e.price))
                    .collect(),
            }),
            ..Default::default()
        };
        let lines = p.panel_lines();
        assert!(
            lines
                .iter()
                .any(|l| l == "stall owner=9 title=cheap swords")
        );
        assert!(lines.iter().any(|l| l == "slot0 inst=42 x1 price=100"));
        assert!(p.select(5));
        let sl = p.panel_lines();
        assert!(sl.iter().any(|l| l == "shop title=alice shop"));
        assert!(sl.iter().any(|l| l == "slot0 idx=7 x5 price=20"));
        // 管理员禁店 → FORBIDDEN 标记
        sw.shop_forbid("alice").unwrap();
        let sh2 = sw.shop_of("alice").unwrap();
        assert!(sh2.forbidden);
        p.shop.as_mut().unwrap().forbidden = sh2.forbidden;
        assert!(
            p.panel_lines()
                .iter()
                .any(|l| l == "shop title=alice shop [FORBIDDEN]")
        );
    }

    /// F13.18 验收：页签数字键映射与空数据占位。
    #[test]
    fn tab_digits_and_empty_placeholders() {
        assert_eq!(SocialTab::from_digit(1), Some(SocialTab::Guild));
        assert_eq!(SocialTab::from_digit(5), Some(SocialTab::Shop));
        assert_eq!(SocialTab::from_digit(0), None);
        assert_eq!(SocialTab::from_digit(6), None);
        let mut p = SocialPanel::default();
        assert!(!p.open);
        assert!(!p.select(1)); // 未打开不消费
        p.open = true;
        assert!(p.select(3));
        assert_eq!(p.tab, SocialTab::Friends);
        assert!(p.panel_lines().iter().any(|l| l == "no friends"));
        assert!(p.select(4));
        assert!(p.panel_lines().iter().any(|l| l == "no stall"));
        assert!(p.select(2));
        assert!(p.panel_lines().iter().any(|l| l == "no group"));
        assert!(p.select(1));
        assert!(p.panel_lines().iter().any(|l| l == "no guild"));
        assert!(p.select(5));
        assert!(p.panel_lines().iter().any(|l| l == "no shop"));
    }
}
