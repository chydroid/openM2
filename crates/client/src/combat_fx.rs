//! C-T08：战斗/技能特效（F13.12，文本级）。
//!
//! 客户端不做伤害裁决：数值以服务端 HitOutcome/SpellOutcome 为准（对拍测试
//! 用 m2::CombatResolver 验证显示一致）。本模块只驱动特效生命周期：
//! 攻击 2 帧动画（sample-v1 hum/attack-*）、伤害/miss/技能飘字（TTL 过期）、
//! HP/MP 条比例。

/// 攻击动画帧率（2 帧交替，sample-v1 两帧素材）。
pub const ATTACK_FPS: f32 = 4.0;
/// 攻击动画时长（毫秒；到期回落行走帧）。
pub const ATTACK_ANIM_MS: u64 = 500;
/// 飘字存活时长（毫秒）。
pub const FLOAT_TTL_MS: u64 = 1200;

/// 飘字类别（决定颜色/前缀）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatKind {
    /// 物理伤害（lucky 时加 * 标记）。
    Dmg {
        lucky: bool,
    },
    Miss,
    /// 魔法伤害。
    SpellDmg,
    Heal,
    Shield,
}

/// 一条飘字。
#[derive(Clone, Debug)]
pub struct FloatingText {
    pub kind: FloatKind,
    pub amount: u32,
    pub born_ms: u64,
}

impl FloatingText {
    /// 显示文本（ASCII；lucky 加 *）。
    pub fn label(&self) -> String {
        match self.kind {
            FloatKind::Dmg { lucky } => {
                if lucky {
                    format!("*{}", self.amount)
                } else {
                    format!("-{}", self.amount)
                }
            }
            FloatKind::Miss => "miss".into(),
            FloatKind::SpellDmg => format!("~{}", self.amount),
            FloatKind::Heal => format!("+{}", self.amount),
            FloatKind::Shield => format!("[{}]", self.amount),
        }
    }
}

/// 特效状态（外部按帧 tick）。
#[derive(Clone, Debug, Default)]
pub struct FxState {
    pub floats: Vec<FloatingText>,
    /// 攻击动画起点（None = 未在攻击）。
    pub attack_start_ms: Option<u64>,
    pub hp: u32,
    pub hp_max: u32,
    pub mp: u32,
    pub mp_max: u32,
}

impl FxState {
    /// 发起攻击动画（外部驱动在发 run 线攻击时调用）。
    pub fn start_attack(&mut self, now_ms: u64) {
        self.attack_start_ms = Some(now_ms);
    }

    /// 攻击帧号（0/1 交替；动画到期返回 None 回落行走）。
    pub fn attack_frame(&self, now_ms: u64) -> Option<usize> {
        let start = self.attack_start_ms?;
        let elapsed = now_ms.saturating_sub(start);
        if elapsed >= ATTACK_ANIM_MS {
            return None;
        }
        Some(((elapsed as f32 / 1000.0 * ATTACK_FPS) as usize) % 2)
    }

    /// 服务端物理裁决 → 飘字（数值原样显示，不重算）。
    pub fn on_hit(&mut self, dmg: u32, lucky: bool, now_ms: u64) {
        self.floats.push(FloatingText {
            kind: FloatKind::Dmg { lucky },
            amount: dmg,
            born_ms: now_ms,
        });
    }

    pub fn on_miss(&mut self, now_ms: u64) {
        self.floats.push(FloatingText {
            kind: FloatKind::Miss,
            amount: 0,
            born_ms: now_ms,
        });
    }

    /// 服务端魔法裁决 → 飘字。
    pub fn on_spell(&mut self, kind: FloatKind, amount: u32, now_ms: u64) {
        self.floats.push(FloatingText {
            kind,
            amount,
            born_ms: now_ms,
        });
    }

    /// 帧驱动：过期飘字清理 + 攻击动画到期复位。
    pub fn tick(&mut self, now_ms: u64) {
        self.floats
            .retain(|f| now_ms.saturating_sub(f.born_ms) < FLOAT_TTL_MS);
        if let Some(start) = self.attack_start_ms {
            if now_ms.saturating_sub(start) >= ATTACK_ANIM_MS {
                self.attack_start_ms = None;
            }
        }
    }

    /// HP 条比例（0.0..=1.0；max=0 视为 0）。
    pub fn hp_ratio(&self) -> f32 {
        if self.hp_max == 0 {
            0.0
        } else {
            (self.hp.min(self.hp_max) as f32) / (self.hp_max as f32)
        }
    }

    pub fn mp_ratio(&self) -> f32 {
        if self.mp_max == 0 {
            0.0
        } else {
            (self.mp.min(self.mp_max) as f32) / (self.mp_max as f32)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F13.12 验收：攻击 2 帧交替，到期回落（None）。
    #[test]
    fn attack_anim_alternates_and_expires() {
        let mut fx = FxState::default();
        assert_eq!(fx.attack_frame(0), None);
        fx.start_attack(1000);
        assert_eq!(fx.attack_frame(1000), Some(0));
        assert_eq!(fx.attack_frame(1250), Some(1)); // 0.25s * 4fps = 1
        assert_eq!(fx.attack_frame(1500), None); // 500ms 到期
        fx.tick(1500);
        assert_eq!(fx.attack_start_ms, None);
    }

    /// F13.12 验收：飘字生命周期（hit/miss/spell 入队，TTL 过期清理）。
    #[test]
    fn floating_text_lifecycle() {
        let mut fx = FxState::default();
        fx.on_hit(12, false, 0);
        fx.on_hit(30, true, 100);
        fx.on_miss(200);
        fx.on_spell(FloatKind::Heal, 8, 300);
        assert_eq!(fx.floats.len(), 4);
        assert_eq!(fx.floats[0].label(), "-12");
        assert_eq!(fx.floats[1].label(), "*30");
        assert_eq!(fx.floats[2].label(), "miss");
        assert_eq!(fx.floats[3].label(), "+8");
        fx.tick(FLOAT_TTL_MS + 100); // t=1300：前两条（0/100）过期
        assert_eq!(fx.floats.len(), 2);
        fx.tick(FLOAT_TTL_MS + 300);
        assert!(fx.floats.is_empty());
    }

    /// F13.12 验收（对拍）：显示数值与服务端 CombatResolver 裁决一致。
    #[test]
    fn display_matches_server_resolver() {
        use openm2_m2::combat::{CombatAttrs, CombatConfig, CombatResolver, HitOutcome};
        let mut resolver = CombatResolver::new(42, CombatConfig::default());
        let atk = CombatAttrs {
            level: 5,
            dc: openm2_m2::combat::AttrRange::new(8, 15),
            hit: 8,
            luck: 3,
            ..Default::default()
        };
        let def = CombatAttrs {
            level: 3,
            ac: openm2_m2::combat::AttrRange::new(1, 4),
            speed: 4,
            ..Default::default()
        };
        let mut fx = FxState::default();
        let mut hits = 0;
        for t in 0..20u64 {
            match resolver.physical(&atk, &def) {
                HitOutcome::Miss => fx.on_miss(t * 100),
                HitOutcome::Hit { dmg, lucky } => {
                    fx.on_hit(dmg, lucky, t * 100);
                    hits += 1;
                    let last = fx.floats.last().unwrap();
                    assert_eq!(last.amount, dmg);
                    assert_eq!(last.kind, FloatKind::Dmg { lucky });
                }
            }
        }
        assert!(hits > 0);
        assert_eq!(fx.floats.len(), 20);
    }

    /// HP/MP 条比例钳制（溢出/零除）。
    #[test]
    fn bar_ratios_clamped() {
        let mut fx = FxState {
            hp: 15,
            hp_max: 30,
            mp: 5,
            mp_max: 10,
            ..Default::default()
        };
        assert!((fx.hp_ratio() - 0.5).abs() < 1e-6);
        assert!((fx.mp_ratio() - 0.5).abs() < 1e-6);
        fx.hp = 99;
        assert!((fx.hp_ratio() - 1.0).abs() < 1e-6);
        fx.hp_max = 0;
        assert_eq!(fx.hp_ratio(), 0.0);
    }
}
