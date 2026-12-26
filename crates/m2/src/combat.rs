//! 战斗公式（P5-T02，F6 战斗/F10；规格 docs/protocol/combat.md v0）。
//!
//! 净室自研公式，参数全部可配（CombatConfig）；确定性 LCG 与 mob 模块同风格，
//! 同种子序列可复现（回放验收依据）。wire 编码延后至 D-PROTO。

/// 属性区间 [lo, hi]（DC/MC/SC/AC/MAC 通用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttrRange {
    pub lo: u32,
    pub hi: u32,
}

impl AttrRange {
    pub const ZERO: AttrRange = AttrRange { lo: 0, hi: 0 };

    pub fn new(lo: u32, hi: u32) -> Self {
        Self {
            lo: lo.min(hi),
            hi: hi.max(lo),
        }
    }
}

/// 战斗属性快照（装备聚合后传入；聚合逻辑 P5-T03）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CombatAttrs {
    pub level: u32,
    /// 物理攻击（战士 DC）。
    pub dc: AttrRange,
    /// 魔法攻击（法师 MC）。
    pub mc: AttrRange,
    /// 道术攻击（道士 SC）。
    pub sc: AttrRange,
    /// 物理防御 AC。
    pub ac: AttrRange,
    /// 魔法防御 MAC。
    pub mac: AttrRange,
    /// 准确。
    pub hit: u32,
    /// 敏捷。
    pub speed: u32,
    /// 幸运 0..=9。
    pub luck: u32,
}

impl Default for CombatAttrs {
    fn default() -> Self {
        Self {
            level: 1,
            dc: AttrRange::new(2, 5),
            mc: AttrRange::ZERO,
            sc: AttrRange::ZERO,
            ac: AttrRange::ZERO,
            mac: AttrRange::ZERO,
            hit: 5,
            speed: 5,
            luck: 0,
        }
    }
}

/// 魔法效果类别（对齐 combat.md §3）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MagicKind {
    /// 直接伤害（火球术/雷电术/灵魂火符…），用 MC。
    DamageMc,
    /// 道术伤害（施毒术首跳…），用 SC。
    DamageSc,
    /// 物理增强技（攻杀/刺杀/烈火…），倍率作用于物理伤害。
    PhysicalBoost,
    /// 治疗（治愈术），用 SC。
    Heal,
    /// 魔法盾：开启护盾。
    Shield,
}

/// 魔法定义（表驱动；等级 0..=3）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MagicDef {
    pub id: u16,
    pub name: &'static str,
    pub kind: MagicKind,
    /// 每级基础威力（索引=等级）。
    pub power: [u32; 4],
    /// MP 消耗。
    pub mp_cost: u32,
}

/// 初版魔法表（combat.md §3 清单；名称为通用公开技能名）。
pub const MAGIC_TABLE: &[MagicDef] = &[
    MagicDef {
        id: 1,
        name: "Fireball",
        kind: MagicKind::DamageMc,
        power: [8, 12, 16, 22],
        mp_cost: 4,
    },
    MagicDef {
        id: 2,
        name: "Lightning",
        kind: MagicKind::DamageMc,
        power: [14, 20, 27, 36],
        mp_cost: 8,
    },
    MagicDef {
        id: 3,
        name: "Slay",
        kind: MagicKind::PhysicalBoost,
        power: [12, 18, 25, 34],
        mp_cost: 0,
    },
    MagicDef {
        id: 4,
        name: "Thrust",
        kind: MagicKind::PhysicalBoost,
        power: [10, 15, 21, 28],
        mp_cost: 0,
    },
    MagicDef {
        id: 5,
        name: "Halfmoon",
        kind: MagicKind::PhysicalBoost,
        power: [6, 9, 13, 18],
        mp_cost: 2,
    },
    MagicDef {
        id: 6,
        name: "Flameblade",
        kind: MagicKind::PhysicalBoost,
        power: [20, 30, 42, 56],
        mp_cost: 10,
    },
    MagicDef {
        id: 7,
        name: "Healing",
        kind: MagicKind::Heal,
        power: [10, 16, 24, 34],
        mp_cost: 5,
    },
    MagicDef {
        id: 8,
        name: "Poison",
        kind: MagicKind::DamageSc,
        power: [4, 6, 9, 13],
        mp_cost: 4,
    },
    MagicDef {
        id: 9,
        name: "MagicShield",
        kind: MagicKind::Shield,
        power: [60, 90, 130, 180],
        mp_cost: 20,
    },
    MagicDef {
        id: 10,
        name: "Soulfire",
        kind: MagicKind::DamageSc,
        power: [8, 12, 17, 24],
        mp_cost: 5,
    },
];

pub fn magic_by_id(id: u16) -> Option<&'static MagicDef> {
    MAGIC_TABLE.iter().find(|m| m.id == id)
}

/// 可配战斗参数（combat.md §3；比率均为万分比）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CombatConfig {
    /// 幸运触发取 DC.hi 的概率系数：rand(100) < luck * luck_factor。
    pub luck_factor: u32,
    /// 魔法盾吸收比率（万分比，默认 60%）。
    pub shield_rate_bp: u32,
    /// 基础攻击间隔 ms。
    pub base_interval_ms: u32,
    /// 武器攻速加成（万分比，对应 nWeaponHitSpeedAddRate）。
    pub weapon_hit_speed_add_bp: u32,
}

impl Default for CombatConfig {
    fn default() -> Self {
        Self {
            luck_factor: 5,
            shield_rate_bp: 6000,
            base_interval_ms: 1400,
            weapon_hit_speed_add_bp: 0,
        }
    }
}

/// 物理裁决结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitOutcome {
    Miss,
    Hit { dmg: u32, lucky: bool },
}

/// 魔法裁决结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpellOutcome {
    /// 伤害（Heal 时为治疗量；Shield 时为盾量）。
    pub amount: u32,
    pub mp_cost: u32,
}

/// 盾吸收结果（对应 ServerSendMagicshieldStruck 独立路径）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShieldAbsorb {
    pub absorbed: u32,
    pub hp_dmg: u32,
    pub shield_left: u32,
}

/// 确定性战斗裁决器（LCG 与 mob 同参数）。
pub struct CombatResolver {
    pub cfg: CombatConfig,
    rng: u64,
}

impl CombatResolver {
    pub fn new(seed: u64, cfg: CombatConfig) -> Self {
        Self { cfg, rng: seed }
    }

    fn rand(&mut self, n: u32) -> u32 {
        self.rng = self.rng.wrapping_mul(1103515245).wrapping_add(12345);
        ((self.rng >> 16) as u32) % n.max(1)
    }

    fn roll(&mut self, r: AttrRange) -> u32 {
        r.lo + self.rand(r.hi - r.lo + 1)
    }

    /// 物理命中判定（combat.md §3）。
    pub fn physical(&mut self, atk: &CombatAttrs, def: &CombatAttrs) -> HitOutcome {
        let hit_roll = self.rand(atk.hit * 2 + atk.level + 1);
        let dodge_roll = self.rand(def.speed * 2 + def.level + 1);
        if hit_roll <= dodge_roll {
            return HitOutcome::Miss;
        }
        let lucky = self.rand(100) < atk.luck.min(9) * self.cfg.luck_factor;
        let raw = if lucky { atk.dc.hi } else { self.roll(atk.dc) };
        let dmg = raw.saturating_sub(self.roll(def.ac));
        HitOutcome::Hit { dmg, lucky }
    }

    /// 物理增强技：物理伤害 + 技能威力（仍需命中判定）。
    pub fn physical_boost(
        &mut self,
        atk: &CombatAttrs,
        def: &CombatAttrs,
        magic: &MagicDef,
        level: u32,
    ) -> HitOutcome {
        match self.physical(atk, def) {
            HitOutcome::Miss => HitOutcome::Miss,
            HitOutcome::Hit { dmg, lucky } => HitOutcome::Hit {
                dmg: dmg + magic.power[level.min(3) as usize],
                lucky,
            },
        }
    }

    /// 魔法/道术裁决（必中，防御减免；combat.md §3）。
    pub fn spell(
        &mut self,
        atk: &CombatAttrs,
        def: &CombatAttrs,
        magic: &MagicDef,
        level: u32,
    ) -> SpellOutcome {
        let lv = level.min(3) as usize;
        let amount = match magic.kind {
            MagicKind::DamageMc => {
                (magic.power[lv] + self.roll(atk.mc)).saturating_sub(self.roll(def.mac))
            }
            MagicKind::DamageSc => {
                (magic.power[lv] + self.roll(atk.sc)).saturating_sub(self.roll(def.mac))
            }
            MagicKind::Heal => magic.power[lv] + self.roll(atk.sc),
            MagicKind::Shield => magic.power[lv],
            MagicKind::PhysicalBoost => magic.power[lv],
        };
        SpellOutcome {
            amount,
            mp_cost: magic.mp_cost,
        }
    }

    /// 魔法盾吸收：先扣盾，溢出扣 HP。
    pub fn shield_absorb(&self, shield: u32, dmg: u32) -> ShieldAbsorb {
        let to_shield = (dmg as u64 * self.cfg.shield_rate_bp as u64 / 10000) as u32;
        let absorbed = to_shield.min(shield);
        ShieldAbsorb {
            absorbed,
            hp_dmg: dmg - absorbed,
            shield_left: shield - absorbed,
        }
    }

    /// 攻击间隔（攻速加成万分比）。
    pub fn attack_interval_ms(&self) -> u32 {
        ((self.cfg.base_interval_ms as u64 * 10000)
            / (10000 + self.cfg.weapon_hit_speed_add_bp as u64)) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn warrior() -> CombatAttrs {
        CombatAttrs {
            level: 20,
            dc: AttrRange::new(10, 30),
            hit: 15,
            speed: 10,
            luck: 0,
            ..Default::default()
        }
    }

    fn mage() -> CombatAttrs {
        CombatAttrs {
            level: 20,
            mc: AttrRange::new(5, 15),
            mac: AttrRange::new(2, 6),
            hit: 8,
            speed: 12,
            ..Default::default()
        }
    }

    #[test]
    fn damage_floor_zero() {
        // 防御远高于攻击 → 伤害恒 0（不为负）
        let mut r = CombatResolver::new(42, CombatConfig::default());
        let weak = CombatAttrs {
            dc: AttrRange::new(1, 2),
            hit: 100,
            ..Default::default()
        };
        let tank = CombatAttrs {
            ac: AttrRange::new(50, 60),
            speed: 0,
            level: 0,
            ..Default::default()
        };
        for _ in 0..100 {
            if let HitOutcome::Hit { dmg, .. } = r.physical(&weak, &tank) {
                assert_eq!(dmg, 0);
            }
        }
    }

    #[test]
    fn lucky_takes_hi() {
        let mut r = CombatResolver::new(7, CombatConfig::default());
        let mut atk = warrior();
        atk.luck = 9; // 45% 概率
        let def = CombatAttrs {
            ac: AttrRange::ZERO,
            speed: 0,
            level: 0,
            ..Default::default()
        };
        let mut saw_lucky = false;
        for _ in 0..200 {
            if let HitOutcome::Hit { dmg, lucky } = r.physical(&atk, &def) {
                if lucky {
                    assert_eq!(dmg, atk.dc.hi);
                    saw_lucky = true;
                }
            }
        }
        assert!(saw_lucky, "luck=9 应出现幸运上限命中");
    }

    #[test]
    fn deterministic_same_seed() {
        let seq = |seed: u64| {
            let mut r = CombatResolver::new(seed, CombatConfig::default());
            (0..50)
                .map(|_| r.physical(&warrior(), &mage()))
                .collect::<Vec<_>>()
        };
        assert_eq!(seq(123), seq(123));
        assert_ne!(seq(123), seq(124));
    }

    #[test]
    fn spell_damage_and_heal() {
        let mut r = CombatResolver::new(9, CombatConfig::default());
        let fb = magic_by_id(1).unwrap();
        let out = r.spell(&mage(), &warrior(), fb, 3);
        // power 22 + mc[5,15] - mac 0 → [27,37]
        assert!((27..=37).contains(&out.amount), "amount={}", out.amount);
        assert_eq!(out.mp_cost, 4);
        let heal = magic_by_id(7).unwrap();
        let h = r.spell(&mage(), &warrior(), heal, 0);
        assert!(h.amount >= 10);
    }

    #[test]
    fn shield_absorb_overflow() {
        let r = CombatResolver::new(1, CombatConfig::default());
        // 盾 30，伤害 100：吸收 min(60,30)=30，HP 扣 70
        let a = r.shield_absorb(30, 100);
        assert_eq!((a.absorbed, a.hp_dmg, a.shield_left), (30, 70, 0));
        // 盾充足：吸收 60，HP 扣 40
        let b = r.shield_absorb(1000, 100);
        assert_eq!((b.absorbed, b.hp_dmg, b.shield_left), (60, 40, 940));
        // 无盾：全扣 HP
        let c = r.shield_absorb(0, 50);
        assert_eq!((c.absorbed, c.hp_dmg), (0, 50));
    }

    #[test]
    fn physical_boost_adds_power() {
        let mut r1 = CombatResolver::new(5, CombatConfig::default());
        let mut r2 = CombatResolver::new(5, CombatConfig::default());
        let flame = magic_by_id(6).unwrap();
        let (a, b) = (warrior(), mage());
        for _ in 0..50 {
            let plain = r1.physical(&a, &b);
            let boost = r2.physical_boost(&a, &b, flame, 2);
            match (plain, boost) {
                (HitOutcome::Miss, HitOutcome::Miss) => {}
                (HitOutcome::Hit { dmg: d1, .. }, HitOutcome::Hit { dmg: d2, .. }) => {
                    assert_eq!(d2, d1 + flame.power[2]);
                }
                _ => panic!("同种子命中序列必须一致"),
            }
        }
    }

    #[test]
    fn attack_interval_speed_bonus() {
        let mut cfg = CombatConfig::default();
        let r = CombatResolver::new(0, cfg);
        assert_eq!(r.attack_interval_ms(), 1400);
        cfg.weapon_hit_speed_add_bp = 4000; // +40%
        let r2 = CombatResolver::new(0, cfg);
        assert_eq!(r2.attack_interval_ms(), 1000);
    }

    #[test]
    fn magic_table_sane() {
        assert_eq!(MAGIC_TABLE.len(), 10);
        for m in MAGIC_TABLE {
            assert!(
                m.power.windows(2).all(|w| w[0] <= w[1]),
                "{} 威力随等级递增",
                m.name
            );
        }
        assert!(magic_by_id(999).is_none());
    }

    proptest! {
        #[test]
        fn dmg_bounded(seed in any::<u64>(), dc_lo in 0u32..50, dc_hi in 50u32..100,
                       ac_lo in 0u32..30, ac_hi in 30u32..80, luck in 0u32..10) {
            let mut r = CombatResolver::new(seed, CombatConfig::default());
            let atk = CombatAttrs { dc: AttrRange::new(dc_lo, dc_hi), luck, hit: 50, ..Default::default() };
            let def = CombatAttrs { ac: AttrRange::new(ac_lo, ac_hi), speed: 0, level: 0, ..Default::default() };
            for _ in 0..20 {
                if let HitOutcome::Hit { dmg, .. } = r.physical(&atk, &def) {
                    prop_assert!(dmg <= dc_hi);
                }
            }
        }

        #[test]
        fn shield_never_negative(shield in 0u32..1000, dmg in 0u32..1000,
                                 rate in 0u32..10000) {
            let cfg = CombatConfig { shield_rate_bp: rate, ..Default::default() };
            let r = CombatResolver::new(0, cfg);
            let a = r.shield_absorb(shield, dmg);
            prop_assert_eq!(a.absorbed + a.hp_dmg, dmg);
            prop_assert!(a.absorbed <= shield);
        }
    }
}
