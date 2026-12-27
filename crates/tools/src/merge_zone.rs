//! 合区工具（P6-T05，规格 docs/protocol/merge-zone.md，F12.9/F12.10）。
//!
//! 净室自定规则：基准区保留原名，并入区冲突名加后缀并级联改名；
//! 行会冲突三策略（Rename/Merge/Reject）；零丢失不变量。纯函数，无 I/O。

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub name: String,
    pub gold: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Character {
    pub name: String,
    pub account: String,
    pub level: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guild {
    pub name: String,
    pub leader: String,
    pub gold: u64,
    pub members: Vec<String>,
}

/// 一个区的数据快照（三源：账号/角色/行会）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZoneData {
    pub accounts: Vec<Account>,
    pub chars: Vec<Character>,
    pub guilds: Vec<Guild>,
}

impl ZoneData {
    /// 零丢失审计口径：(账号数, 角色数, 行会成员总数, 金币总量)。
    pub fn totals(&self) -> (usize, usize, usize, u64) {
        let members: usize = self.guilds.iter().map(|g| g.members.len()).sum();
        let gold: u64 = self.accounts.iter().map(|a| a.gold).sum::<u64>()
            + self.guilds.iter().map(|g| g.gold).sum::<u64>();
        (self.accounts.len(), self.chars.len(), members, gold)
    }

    /// 交换格式导出（自定行文本，LF）。
    pub fn export(&self) -> String {
        let mut out = String::new();
        for a in &self.accounts {
            out.push_str(&format!("account|{}|{}\n", a.name, a.gold));
        }
        for c in &self.chars {
            out.push_str(&format!("char|{}|{}|{}\n", c.name, c.account, c.level));
        }
        for g in &self.guilds {
            out.push_str(&format!(
                "guild|{}|{}|{}|{}\n",
                g.name,
                g.leader,
                g.gold,
                g.members.join(",")
            ));
        }
        out
    }

    pub fn parse(text: &str) -> Result<Self, MergeError> {
        let mut z = Self::default();
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let f: Vec<&str> = line.split('|').collect();
            match f.as_slice() {
                ["account", name, gold] => z.accounts.push(Account {
                    name: (*name).to_string(),
                    gold: gold.parse().map_err(|_| MergeError::BadFormat)?,
                }),
                ["char", name, account, level] => z.chars.push(Character {
                    name: (*name).to_string(),
                    account: (*account).to_string(),
                    level: level.parse().map_err(|_| MergeError::BadFormat)?,
                }),
                ["guild", name, leader, gold, members] => z.guilds.push(Guild {
                    name: (*name).to_string(),
                    leader: (*leader).to_string(),
                    gold: gold.parse().map_err(|_| MergeError::BadFormat)?,
                    members: if members.is_empty() {
                        Vec::new()
                    } else {
                        members.split(',').map(str::to_string).collect()
                    },
                }),
                _ => return Err(MergeError::BadFormat),
            }
        }
        Ok(z)
    }
}

/// 行会重名策略（可配）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GuildPolicy {
    /// 加后缀独立保留（默认）。
    #[default]
    Rename,
    /// 并入基准区同名行会：金库相加、成员并集、基准会长保留。
    Merge,
    /// 报错中止（零副作用）。
    Reject,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MergeError {
    #[error("guild-conflict-rejected")]
    GuildConflictRejected,
    #[error("bad-format")]
    BadFormat,
    #[error("empty-zone-id")]
    EmptyZoneId,
}

/// 合并审计（改名映射，供运维复核）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MergeAudit {
    pub account_renames: Vec<(String, String)>,
    pub char_renames: Vec<(String, String)>,
    pub guild_renames: Vec<(String, String)>,
    pub guilds_merged: Vec<String>,
}

/// 名字去重：冲突加 `_<zoneid>`，仍冲突追加 `_2/_3…`。
fn unique_name(base: &str, zoneid: &str, taken: &mut BTreeMap<String, ()>) -> String {
    let mut cand = base.to_string();
    if taken.contains_key(&cand) {
        cand = format!("{base}_{zoneid}");
        let mut n = 2;
        while taken.contains_key(&cand) {
            cand = format!("{base}_{zoneid}_{n}");
            n += 1;
        }
    }
    taken.insert(cand.clone(), ());
    cand
}

/// 两区合并：base 保留原名，incoming 冲突名加后缀并级联改名。
pub fn merge_zones(
    base: &ZoneData,
    incoming: &ZoneData,
    zoneid: &str,
    policy: GuildPolicy,
) -> Result<(ZoneData, MergeAudit), MergeError> {
    if zoneid.trim().is_empty() {
        return Err(MergeError::EmptyZoneId);
    }
    // Reject 策略先检查，保证零副作用。
    if policy == GuildPolicy::Reject {
        for g in &incoming.guilds {
            if base.guilds.iter().any(|b| b.name == g.name) {
                return Err(MergeError::GuildConflictRejected);
            }
        }
    }
    let mut out = base.clone();
    let mut audit = MergeAudit::default();

    // 1) 账号改名映射
    let mut taken: BTreeMap<String, ()> =
        base.accounts.iter().map(|a| (a.name.clone(), ())).collect();
    let mut acc_map: BTreeMap<String, String> = BTreeMap::new();
    for a in &incoming.accounts {
        let new = unique_name(&a.name, zoneid, &mut taken);
        if new != a.name {
            audit.account_renames.push((a.name.clone(), new.clone()));
        }
        acc_map.insert(a.name.clone(), new.clone());
        out.accounts.push(Account {
            name: new,
            gold: a.gold,
        });
    }
    let remap_acc = |n: &str| acc_map.get(n).cloned().unwrap_or_else(|| n.to_string());

    // 2) 角色改名（级联 account 引用）
    let mut taken: BTreeMap<String, ()> = base.chars.iter().map(|c| (c.name.clone(), ())).collect();
    let mut char_map: BTreeMap<String, String> = BTreeMap::new();
    for c in &incoming.chars {
        let new = unique_name(&c.name, zoneid, &mut taken);
        if new != c.name {
            audit.char_renames.push((c.name.clone(), new.clone()));
        }
        char_map.insert(c.name.clone(), new.clone());
        out.chars.push(Character {
            name: new,
            account: remap_acc(&c.account),
            level: c.level,
        });
    }
    let remap_char = |n: &str| char_map.get(n).cloned().unwrap_or_else(|| n.to_string());

    // 3) 行会（leader/members 是角色名，级联改名）
    let mut taken: BTreeMap<String, ()> =
        base.guilds.iter().map(|g| (g.name.clone(), ())).collect();
    for g in &incoming.guilds {
        let leader = remap_char(&g.leader);
        let members: Vec<String> = g.members.iter().map(|m| remap_char(m)).collect();
        if let Some(bg) = out.guilds.iter_mut().find(|b| b.name == g.name) {
            match policy {
                GuildPolicy::Merge => {
                    bg.gold += g.gold;
                    for m in members {
                        if !bg.members.contains(&m) {
                            bg.members.push(m);
                        }
                    }
                    audit.guilds_merged.push(g.name.clone());
                    continue;
                }
                GuildPolicy::Reject => return Err(MergeError::GuildConflictRejected),
                GuildPolicy::Rename => {}
            }
        }
        let new = unique_name(&g.name, zoneid, &mut taken);
        if new != g.name {
            audit.guild_renames.push((g.name.clone(), new.clone()));
        }
        out.guilds.push(Guild {
            name: new,
            leader,
            gold: g.gold,
            members,
        });
    }
    Ok((out, audit))
}

/// 批量合区：以第一区为基准顺序折叠，返回每步审计。
pub fn batch_merge(
    zones: &[ZoneData],
    zoneids: &[&str],
    policy: GuildPolicy,
) -> Result<(ZoneData, Vec<MergeAudit>), MergeError> {
    if zones.is_empty() || zones.len() != zoneids.len() {
        return Err(MergeError::BadFormat);
    }
    let mut acc = zones[0].clone();
    let mut audits = Vec::new();
    for (z, id) in zones.iter().zip(zoneids).skip(1) {
        let (merged, audit) = merge_zones(&acc, z, id, policy)?;
        acc = merged;
        audits.push(audit);
    }
    Ok((acc, audits))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone(tag: &str) -> ZoneData {
        ZoneData {
            accounts: vec![
                Account {
                    name: format!("acc_{tag}"),
                    gold: 100,
                },
                Account {
                    name: "shared".into(),
                    gold: 200,
                },
            ],
            chars: vec![
                Character {
                    name: format!("hero_{tag}"),
                    account: format!("acc_{tag}"),
                    level: 10,
                },
                Character {
                    name: "dup".into(),
                    account: "shared".into(),
                    level: 20,
                },
            ],
            guilds: vec![Guild {
                name: "war".into(),
                leader: "dup".into(),
                gold: 50,
                members: vec!["dup".into(), format!("hero_{tag}")],
            }],
        }
    }

    #[test]
    fn rename_cascade_and_suffix() {
        let (out, audit) = merge_zones(&zone("a"), &zone("b"), "z2", GuildPolicy::Rename).unwrap();
        // 账号/角色/行会重名全部加后缀
        assert!(out.accounts.iter().any(|a| a.name == "shared_z2"));
        assert!(
            out.chars
                .iter()
                .any(|c| c.name == "dup_z2" && c.account == "shared_z2")
        );
        let g = out.guilds.iter().find(|g| g.name == "war_z2").unwrap();
        assert_eq!(g.leader, "dup_z2");
        assert!(g.members.contains(&"dup_z2".to_string()));
        assert!(g.members.contains(&"hero_b".to_string()));
        assert_eq!(audit.account_renames.len(), 1);
        assert_eq!(audit.char_renames.len(), 1);
        assert_eq!(audit.guild_renames.len(), 1);
        // 零丢失
        let (a1, c1, m1, g1) = zone("a").totals();
        let (a2, c2, m2, g2) = zone("b").totals();
        assert_eq!(out.totals(), (a1 + a2, c1 + c2, m1 + m2, g1 + g2));
    }

    #[test]
    fn suffix_collision_sequence() {
        let base = zone("a");
        let mut inc = zone("b");
        // 预占 shared_z2（排在 shared 之前处理），shared 改名时触发序号后缀
        inc.accounts.insert(
            0,
            Account {
                name: "shared_z2".into(),
                gold: 1,
            },
        );
        let (out, _) = merge_zones(&base, &inc, "z2", GuildPolicy::Rename).unwrap();
        assert!(out.accounts.iter().any(|a| a.name == "shared_z2_2"));
    }

    #[test]
    fn guild_merge_policy_conserves() {
        let (out, audit) = merge_zones(&zone("a"), &zone("b"), "z2", GuildPolicy::Merge).unwrap();
        assert_eq!(out.guilds.len(), 1);
        let g = &out.guilds[0];
        assert_eq!(g.gold, 100);
        assert_eq!(g.leader, "dup"); // 基准会长保留
        assert_eq!(g.members.len(), 4); // 并集：dup/hero_a/dup_z2/hero_b
        assert_eq!(audit.guilds_merged, vec!["war".to_string()]);
        let (a1, c1, m1, g1) = zone("a").totals();
        let (a2, c2, m2, g2) = zone("b").totals();
        assert_eq!(out.totals(), (a1 + a2, c1 + c2, m1 + m2, g1 + g2));
    }

    #[test]
    fn reject_policy_zero_side_effect() {
        let base = zone("a");
        let err = merge_zones(&base, &zone("b"), "z2", GuildPolicy::Reject);
        assert_eq!(err, Err(MergeError::GuildConflictRejected));
        // base 未被改动（纯函数 + 先检查）
        assert_eq!(base.totals(), zone("a").totals());
        // 无行会冲突时 Reject 可通过
        let mut inc = zone("b");
        inc.guilds.clear();
        assert!(merge_zones(&base, &inc, "z2", GuildPolicy::Reject).is_ok());
        assert_eq!(
            merge_zones(&base, &inc, " ", GuildPolicy::Rename),
            Err(MergeError::EmptyZoneId)
        );
    }

    #[test]
    fn zero_loss_drill_random_pairs() {
        // 确定性 LCG：100 对随机区合并，零丢失恒等式。
        let mut state = 0xdead_beef_u64;
        let mut next = || {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            (state >> 33) as u32
        };
        for i in 0..100 {
            fn mk(n: u32, next: &mut impl FnMut() -> u32) -> ZoneData {
                let mut z = ZoneData::default();
                for _ in 0..(n % 7 + 1) {
                    let name = format!("u{}", next() % 12); // 高冲突率
                    z.accounts.push(Account {
                        name: name.clone(),
                        gold: u64::from(next() % 999),
                    });
                    z.chars.push(Character {
                        name: format!("c{}", next() % 15),
                        account: name,
                        level: next() % 50,
                    });
                }
                z.guilds.push(Guild {
                    name: format!("g{}", next() % 4),
                    leader: "c0".into(),
                    gold: u64::from(next() % 500),
                    members: vec!["c0".into(), "c1".into()],
                });
                z
            }
            let (na, nb) = (next(), next());
            let (a, b) = (mk(na, &mut next), mk(nb, &mut next));
            let policy = match next() % 2 {
                0 => GuildPolicy::Rename,
                _ => GuildPolicy::Merge,
            };
            let (out, _) = merge_zones(&a, &b, &format!("z{i}"), policy).unwrap();
            let (a1, c1, m1, g1) = a.totals();
            let (a2, c2, m2, g2) = b.totals();
            // 账号/角色名去重后数量守恒（改名不丢行）；成员 Merge 并集可能去重，
            // 故成员数 >= 基准侧且金币守恒恒成立。
            assert_eq!(out.accounts.len(), a1 + a2);
            assert_eq!(out.chars.len(), c1 + c2);
            let gold_out = out.totals().3;
            assert_eq!(gold_out, g1 + g2, "gold lost at pair {i}");
            if policy == GuildPolicy::Rename {
                assert_eq!(out.totals().2, m1 + m2);
            }
        }
    }

    #[test]
    fn batch_four_zones() {
        let zones: Vec<ZoneData> = ["a", "b", "c", "d"].iter().map(|t| zone(t)).collect();
        let (out, audits) =
            batch_merge(&zones, &["z1", "z2", "z3", "z4"], GuildPolicy::Rename).unwrap();
        assert_eq!(audits.len(), 3);
        assert_eq!(out.accounts.len(), 8);
        assert_eq!(out.chars.len(), 8);
        assert_eq!(out.guilds.len(), 4);
        let sum: u64 = zones.iter().map(|z| z.totals().3).sum();
        assert_eq!(out.totals().3, sum);
        assert!(batch_merge(&[], &[], GuildPolicy::Rename).is_err());
        assert!(batch_merge(&zones, &["z1"], GuildPolicy::Rename).is_err());
    }

    #[test]
    fn text_roundtrip() {
        let z = zone("a");
        let text = z.export();
        assert_eq!(ZoneData::parse(&text).unwrap(), z);
        assert_eq!(ZoneData::parse("garbage|x"), Err(MergeError::BadFormat));
        assert_eq!(
            ZoneData::parse("account|a|notnum"),
            Err(MergeError::BadFormat)
        );
        // 空成员行会往返
        let mut z2 = zone("b");
        z2.guilds[0].members.clear();
        assert_eq!(ZoneData::parse(&z2.export()).unwrap(), z2);
    }
}
