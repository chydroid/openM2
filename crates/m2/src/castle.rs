//! 沙巴克城堡战：申请/攻城/税收/占领（P6-T01，F6）。
//!
//! 净室规则见 docs/protocol/castle.md（证据仅为符号/键名存在性，数值自定）。
//! 确定性 tick 驱动：Peace → Applied(war_at) → AtWar(until) → Peace。
//! 申请费/提现通过 GuildWorld 结算（会长权限由行会侧校验）。

use crate::guild::{GuildError, GuildWorld, Rank};

/// 城堡配置（tick 单位；测试可用小值）。
#[derive(Debug, Clone)]
pub struct CastleConfig {
    /// 申请费（行会仓库金币）。
    pub apply_fee: i64,
    /// 申请到开战的延迟 tick。
    pub war_delay_ticks: u64,
    /// 战争持续 tick。
    pub war_duration_ticks: u64,
    /// 皇宫连续驻留占领所需 tick。
    pub capture_ticks: u64,
    /// 每日金库收入。
    pub daily_income: i64,
    /// 金库上限。
    pub gold_max: i64,
    /// NPC 购物税率（百分比）。
    pub tax_rate: u32,
    /// 占领行会成员购物价百分比（80 = 八折）。
    pub member_price_rate: u32,
    /// 一天的 tick 数（每日收入结算周期）。
    pub day_ticks: u64,
}

impl Default for CastleConfig {
    fn default() -> Self {
        Self {
            apply_fee: 100_000,
            war_delay_ticks: 3 * 86_400,
            war_duration_ticks: 7_200,
            capture_ticks: 600,
            daily_income: 200_000,
            gold_max: 10_000_000,
            tax_rate: 5,
            member_price_rate: 80,
            day_ticks: 86_400,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CastleError {
    #[error("not guild master")]
    NotMaster,
    #[error("war already scheduled")]
    WarScheduled,
    #[error("owner guild cannot apply")]
    OwnerCannotApply,
    #[error("not at war")]
    NotAtWar,
    #[error("not in palace")]
    NotInPalace,
    #[error("no owner")]
    NoOwner,
    #[error("insufficient castle gold")]
    Insufficient,
    #[error("invalid amount")]
    InvalidAmount,
    #[error(transparent)]
    Guild(#[from] GuildError),
}

/// 战争日程。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WarState {
    Peace,
    /// 已申请：war_at 开战。
    Applied {
        guild: String,
        war_at: u64,
    },
    /// 战争中：until 结束。
    AtWar {
        guild: String,
        until: u64,
    },
}

/// 城堡事件（供引擎广播/日志）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CastleEvent {
    Applied { guild: String, war_at: u64 },
    WarStarted { guild: String, until: u64 },
    Captured { guild: String },
    WarEnded { captured: bool },
    DailyIncome { amount: i64 },
}

/// 单城堡状态（OpenM2 首版一城；多城堡列表留待需要时扩展）。
#[derive(Debug)]
pub struct Castle {
    pub name: String,
    pub config: CastleConfig,
    /// 占领行会名（小写规范化）。
    owner: Option<String>,
    pub gold: i64,
    pub war: WarState,
    /// 皇宫驻留计数（仅申请行会会长在皇宫时累计）。
    residence: u64,
    /// 上次每日收入结算 tick。
    last_income_tick: u64,
}

fn key(s: &str) -> String {
    s.to_ascii_lowercase()
}

impl Castle {
    pub fn new(name: &str, config: CastleConfig) -> Self {
        Self {
            name: name.to_string(),
            config,
            owner: None,
            gold: 0,
            war: WarState::Peace,
            residence: 0,
            last_income_tick: 0,
        }
    }

    pub fn owner(&self) -> Option<&str> {
        self.owner.as_deref()
    }

    /// 是否占领行会成员（购物折扣判定）。
    pub fn is_owner_member(&self, who: &str, guilds: &GuildWorld) -> bool {
        match (&self.owner, guilds.guild_name_of(who)) {
            (Some(o), Some(g)) => o == &key(g),
            _ => false,
        }
    }

    /// NPC 购物结算：返回 (买家实付, 入城堡金库税额)。
    /// 占领行会成员享 member_price_rate 折扣；税额按实付计。
    pub fn shop_price(&mut self, who: &str, base: i64, guilds: &GuildWorld) -> (i64, i64) {
        let pay = if self.is_owner_member(who, guilds) {
            base * self.config.member_price_rate as i64 / 100
        } else {
            base
        };
        let tax = pay * self.config.tax_rate as i64 / 100;
        self.gold = (self.gold + tax).min(self.config.gold_max);
        (pay, tax)
    }

    /// 申请攻城：仅会长；扣行会仓库申请费；同一时刻仅一个日程。
    pub fn apply(
        &mut self,
        who: &str,
        now: u64,
        guilds: &mut GuildWorld,
    ) -> Result<CastleEvent, CastleError> {
        if self.war != WarState::Peace {
            return Err(CastleError::WarScheduled);
        }
        let gname = guilds
            .guild_name_of(who)
            .ok_or(CastleError::NotMaster)?
            .to_string();
        let g = guilds.guild_of(&gname).ok_or(CastleError::NotMaster)?;
        if key(&g.master) != key(who) {
            return Err(CastleError::NotMaster);
        }
        if self.owner.as_deref() == Some(key(&gname).as_str()) {
            return Err(CastleError::OwnerCannotApply);
        }
        // 会长提现权限由 GuildWorld 校验（Master >= Officer）。
        guilds.withdraw_gold(who, self.config.apply_fee)?;
        let war_at = now + self.config.war_delay_ticks;
        self.war = WarState::Applied {
            guild: key(&gname),
            war_at,
        };
        Ok(CastleEvent::Applied {
            guild: gname,
            war_at,
        })
    }

    /// 推进日程（引擎每 tick 调用；返回状态迁移事件）。
    pub fn tick(&mut self, now: u64) -> Vec<CastleEvent> {
        let mut out = Vec::new();
        match self.war.clone() {
            WarState::Applied { guild, war_at } if now >= war_at => {
                let until = now + self.config.war_duration_ticks;
                self.war = WarState::AtWar {
                    guild: guild.clone(),
                    until,
                };
                self.residence = 0;
                out.push(CastleEvent::WarStarted { guild, until });
            }
            WarState::AtWar { until, .. } if now >= until => {
                self.war = WarState::Peace;
                self.residence = 0;
                out.push(CastleEvent::WarEnded { captured: false });
            }
            _ => {}
        }
        // 和平期每日收入（含无主城堡：税收归系统金库）。
        if self.war == WarState::Peace && now >= self.last_income_tick + self.config.day_ticks {
            let before = self.gold;
            self.gold = (self.gold + self.config.daily_income).min(self.config.gold_max);
            self.last_income_tick = now;
            out.push(CastleEvent::DailyIncome {
                amount: self.gold - before,
            });
        }
        out
    }

    /// 皇宫驻留推进：AtWar 且申请行会会长在皇宫 → 累计；否则清零。
    /// 驻留满 capture_ticks 即占领，战争立即结束。
    pub fn palace_tick(
        &mut self,
        now: u64,
        who: &str,
        in_palace: bool,
        guilds: &GuildWorld,
    ) -> Result<Option<CastleEvent>, CastleError> {
        let (attacker, until) = match &self.war {
            WarState::AtWar { guild, until } => (guild.clone(), *until),
            _ => return Err(CastleError::NotAtWar),
        };
        let _ = until;
        let is_attacker_master = guilds
            .guild_of(&attacker)
            .map(|g| {
                key(&g.master) == key(who)
                    && g.members.get(&key(who)).map(|m| m.rank) == Some(Rank::Master)
            })
            .unwrap_or(false);
        if !in_palace || !is_attacker_master {
            self.residence = 0;
            return Ok(None);
        }
        self.residence += 1;
        if self.residence >= self.config.capture_ticks {
            self.owner = Some(attacker.clone());
            self.war = WarState::Peace;
            self.residence = 0;
            self.last_income_tick = now;
            return Ok(Some(CastleEvent::Captured { guild: attacker }));
        }
        Ok(None)
    }

    /// 提现：仅占领行会会长，入行会仓库。
    pub fn withdraw(
        &mut self,
        who: &str,
        amount: i64,
        guilds: &mut GuildWorld,
    ) -> Result<(), CastleError> {
        if amount <= 0 {
            return Err(CastleError::InvalidAmount);
        }
        let owner = self.owner.as_deref().ok_or(CastleError::NoOwner)?;
        let g = guilds.guild_of(owner).ok_or(CastleError::NoOwner)?;
        if key(&g.master) != key(who) {
            return Err(CastleError::NotMaster);
        }
        if self.gold < amount {
            return Err(CastleError::Insufficient);
        }
        self.gold -= amount;
        guilds.deposit_gold(who, amount)?;
        Ok(())
    }

    /// 持久化为键值文本（LF，ASCII 键；见规格 §2）。
    pub fn save_text(&self) -> String {
        let mut s = format!("name={}\ngold={}\n", self.name, self.gold);
        if let Some(o) = &self.owner {
            s.push_str(&format!("owner={o}\n"));
        }
        match &self.war {
            WarState::Peace => s.push_str("war=peace\n"),
            WarState::Applied { guild, war_at } => {
                s.push_str(&format!(
                    "war=applied\nwar_guild={guild}\nwar_at={war_at}\n"
                ));
            }
            WarState::AtWar { guild, until } => {
                s.push_str(&format!(
                    "war=atwar\nwar_guild={guild}\nwar_until={until}\n"
                ));
            }
        }
        s
    }

    /// 从键值文本恢复（配置由调用方提供；未知键忽略）。
    pub fn load_text(name: &str, config: CastleConfig, text: &str) -> Option<Self> {
        let mut c = Self::new(name, config);
        for line in text.lines() {
            let (k, v) = line.split_once('=')?;
            match k {
                "gold" => c.gold = v.parse().ok()?,
                "owner" => c.owner = Some(v.to_string()),
                "war" => match v {
                    "peace" => c.war = WarState::Peace,
                    "applied" | "atwar" => {}
                    _ => return None,
                },
                "war_guild" => match &mut c.war {
                    WarState::Applied { guild, .. } | WarState::AtWar { guild, .. } => {
                        *guild = v.to_string();
                    }
                    WarState::Peace => {
                        // 先占位，后续 war_at/war_until 决定形态。
                        c.war = WarState::Applied {
                            guild: v.to_string(),
                            war_at: 0,
                        };
                    }
                },
                "war_at" => {
                    if let WarState::Applied { war_at, .. } = &mut c.war {
                        *war_at = v.parse().ok()?;
                    }
                }
                "war_until" => {
                    if let WarState::Applied { guild, .. } = c.war.clone() {
                        c.war = WarState::AtWar {
                            guild,
                            until: v.parse().ok()?,
                        };
                    }
                }
                _ => {}
            }
        }
        Some(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> CastleConfig {
        CastleConfig {
            apply_fee: 100,
            war_delay_ticks: 10,
            war_duration_ticks: 100,
            capture_ticks: 3,
            daily_income: 50,
            gold_max: 500,
            tax_rate: 10,
            member_price_rate: 80,
            day_ticks: 1_000,
        }
    }

    /// 两个行会：a 会长 alpha，b 会长 beta；a 仓库 1000 金。
    fn guilds() -> GuildWorld {
        let mut g = GuildWorld::new();
        g.create("alpha", "A").unwrap();
        g.create("beta", "B").unwrap();
        g.deposit_gold("alpha", 1_000).unwrap();
        g
    }

    #[test]
    fn apply_charges_fee_and_schedules() {
        let mut g = guilds();
        let mut c = Castle::new("sabuk", cfg());
        let ev = c.apply("alpha", 0, &mut g).unwrap();
        assert_eq!(
            ev,
            CastleEvent::Applied {
                guild: "a".into(),
                war_at: 10
            }
        );
        assert_eq!(g.guild_of("A").unwrap().gold, 900);
        // 重复申请拒绝
        assert_eq!(c.apply("alpha", 1, &mut g), Err(CastleError::WarScheduled));
    }

    #[test]
    fn apply_requires_master_and_funds() {
        let mut g = guilds();
        g.add_member("alpha", "gamma").unwrap();
        let mut c = Castle::new("sabuk", cfg());
        assert_eq!(c.apply("gamma", 0, &mut g), Err(CastleError::NotMaster));
        assert_eq!(c.apply("nobody", 0, &mut g), Err(CastleError::NotMaster));
        // b 会长但仓库无钱
        assert!(matches!(
            c.apply("beta", 0, &mut g),
            Err(CastleError::Guild(GuildError::Insufficient))
        ));
    }

    #[test]
    fn war_lifecycle_and_capture() {
        let mut g = guilds();
        let mut c = Castle::new("sabuk", cfg());
        c.apply("alpha", 0, &mut g).unwrap();
        assert!(c.tick(9).is_empty());
        let ev = c.tick(10);
        assert_eq!(
            ev,
            vec![CastleEvent::WarStarted {
                guild: "a".into(),
                until: 110
            }]
        );
        // 非会长驻留无效
        assert_eq!(c.palace_tick(11, "beta", true, &g).unwrap(), None);
        // 会长驻留 3 tick 占领
        assert_eq!(c.palace_tick(11, "alpha", true, &g).unwrap(), None);
        assert_eq!(c.palace_tick(12, "alpha", true, &g).unwrap(), None);
        assert_eq!(
            c.palace_tick(13, "alpha", true, &g).unwrap(),
            Some(CastleEvent::Captured { guild: "a".into() })
        );
        assert_eq!(c.owner(), Some("a"));
        assert_eq!(c.war, WarState::Peace);
        // 占领者不可再申请
        assert_eq!(
            c.apply("alpha", 20, &mut g),
            Err(CastleError::OwnerCannotApply)
        );
    }

    #[test]
    fn residence_resets_on_leave_and_war_timeout() {
        let mut g = guilds();
        let mut c = Castle::new("sabuk", cfg());
        c.apply("alpha", 0, &mut g).unwrap();
        c.tick(10);
        c.palace_tick(11, "alpha", true, &g).unwrap();
        c.palace_tick(12, "alpha", true, &g).unwrap();
        // 离开皇宫清零
        c.palace_tick(13, "alpha", false, &g).unwrap();
        c.palace_tick(14, "alpha", true, &g).unwrap();
        c.palace_tick(15, "alpha", true, &g).unwrap();
        assert_eq!(c.owner(), None);
        // 战争超时失败
        let ev = c.tick(110);
        assert_eq!(ev, vec![CastleEvent::WarEnded { captured: false }]);
        assert_eq!(c.war, WarState::Peace);
        assert_eq!(
            c.palace_tick(111, "alpha", true, &g),
            Err(CastleError::NotAtWar)
        );
    }

    #[test]
    fn tax_discount_and_daily_income_cap() {
        let mut g = guilds();
        let mut c = Castle::new("sabuk", cfg());
        // 无主：全价 100，税 10
        assert_eq!(c.shop_price("beta", 100, &g), (100, 10));
        // 占领后 a 成员八折
        c.apply("alpha", 0, &mut g).unwrap();
        c.tick(10);
        for t in 11..=13 {
            c.palace_tick(t, "alpha", true, &g).unwrap();
        }
        assert_eq!(c.shop_price("alpha", 100, &g), (80, 8));
        // 每日收入封顶 500
        c.gold = 480;
        let ev = c.tick(1_013);
        assert!(ev.contains(&CastleEvent::DailyIncome { amount: 20 }));
        assert_eq!(c.gold, 500);
    }

    #[test]
    fn withdraw_permissions_and_roundtrip() {
        let mut g = guilds();
        let mut c = Castle::new("sabuk", cfg());
        c.apply("alpha", 0, &mut g).unwrap();
        c.tick(10);
        for t in 11..=13 {
            c.palace_tick(t, "alpha", true, &g).unwrap();
        }
        c.gold = 300;
        assert_eq!(c.withdraw("beta", 100, &mut g), Err(CastleError::NotMaster));
        assert_eq!(
            c.withdraw("alpha", 400, &mut g),
            Err(CastleError::Insufficient)
        );
        c.withdraw("alpha", 200, &mut g).unwrap();
        assert_eq!(c.gold, 100);
        assert_eq!(g.guild_of("A").unwrap().gold, 1_100); // 900 + 200
                                                          // 持久化往返（AtWar 形态）
        let mut c2 = Castle::new("sabuk", cfg());
        c2.apply("beta", 0, &mut {
            let mut g2 = guilds();
            g2.deposit_gold("beta", 500).unwrap();
            g2
        })
        .unwrap();
        c2.tick(10);
        let text = c2.save_text();
        let back = Castle::load_text("sabuk", cfg(), &text).unwrap();
        assert_eq!(back.war, c2.war);
        assert_eq!(back.gold, c2.gold);
        // Peace + owner 往返
        let back2 = Castle::load_text("sabuk", cfg(), &c.save_text()).unwrap();
        assert_eq!(back2.owner(), Some("a"));
        assert_eq!(back2.gold, 100);
    }
}
