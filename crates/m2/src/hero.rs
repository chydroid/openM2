//! 英雄系统：召唤/跟随/合击（P6-T03，F6）。
//!
//! 净室规则见 docs/protocol/hero.md（证据仅为符号存在性，数值自定）。
//! 确定性 tick 驱动；主/副英雄槽、跟随靠拢、三种攻击模式、合击冷却。

use openm2_core::MapPoint;
use std::collections::BTreeMap;

/// 英雄职业。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeroJob {
    Warrior,
    Wizard,
    Taoist,
}

/// 攻击模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HeroMode {
    #[default]
    Peace,
    Defend,
    Attack,
}

/// 英雄配置（tick 单位）。
#[derive(Debug, Clone)]
pub struct HeroConfig {
    /// 跟随牵引距离（超过自动收回）。
    pub leash: i32,
    /// 阵亡复活冷却 tick。
    pub revive_ticks: u64,
    /// 合击冷却 tick。
    pub combo_cooldown: u64,
    /// 合击距离上限（切比雪夫）。
    pub combo_range: i32,
    /// 合击伤害倍率。
    pub combo_multiplier: i64,
}

impl Default for HeroConfig {
    fn default() -> Self {
        Self {
            leash: 12,
            revive_ticks: 60,
            combo_cooldown: 30,
            combo_range: 2,
            combo_multiplier: 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HeroError {
    #[error("hero name taken")]
    NameTaken,
    #[error("slot occupied")]
    SlotOccupied,
    #[error("no such hero")]
    NoSuchHero,
    #[error("hero dead")]
    HeroDead,
    #[error("call disabled")]
    CallDisabled,
    #[error("another hero active")]
    AnotherActive,
    #[error("not active")]
    NotActive,
    #[error("combo not ready")]
    ComboNotReady,
    #[error("out of combo range")]
    OutOfRange,
}

/// 单个英雄。
#[derive(Debug, Clone)]
pub struct Hero {
    pub name: String,
    pub job: HeroJob,
    pub level: u32,
    pub hp: u32,
    pub max_hp: u32,
    pub attack: i64,
    pub mode: HeroMode,
    /// 阵亡后复活就绪 tick（0 = 可召）。
    pub revive_at: u64,
}

/// 主人侧英雄状态（主/副槽 + 出战指针）。
#[derive(Debug)]
pub struct HeroOwner {
    pub main: Option<Hero>,
    pub deputy: Option<Hero>,
    /// 出战槽：true = 主，false = 副；None = 未出战。
    active: Option<bool>,
    /// 出战英雄位置。
    pub pos: MapPoint,
    /// 合击就绪 tick。
    combo_ready_at: u64,
}

impl Default for HeroOwner {
    fn default() -> Self {
        Self {
            main: None,
            deputy: None,
            active: None,
            pos: MapPoint::new(0, 0),
            combo_ready_at: 0,
        }
    }
}

impl HeroOwner {
    pub fn active(&self) -> Option<&Hero> {
        match self.active {
            Some(true) => self.main.as_ref(),
            Some(false) => self.deputy.as_ref(),
            None => None,
        }
    }

    fn active_mut(&mut self) -> Option<&mut Hero> {
        match self.active {
            Some(true) => self.main.as_mut(),
            Some(false) => self.deputy.as_mut(),
            None => None,
        }
    }
}

/// 英雄世界（名字全局唯一；按主人名管理）。
#[derive(Debug)]
pub struct HeroWorld {
    pub config: HeroConfig,
    owners: BTreeMap<String, HeroOwner>,
    /// 英雄名（小写）-> 主人名（小写）。
    name_of: BTreeMap<String, String>,
    /// 地图级禁止召唤（地图名小写）。
    call_disabled: Vec<String>,
}

fn key(s: &str) -> String {
    s.to_ascii_lowercase()
}

impl HeroWorld {
    pub fn new(config: HeroConfig) -> Self {
        Self {
            config,
            owners: BTreeMap::new(),
            name_of: BTreeMap::new(),
            call_disabled: Vec::new(),
        }
    }

    pub fn owner(&self, who: &str) -> Option<&HeroOwner> {
        self.owners.get(&key(who))
    }

    pub fn set_call_disabled(&mut self, map: &str, disabled: bool) {
        let k = key(map);
        self.call_disabled.retain(|m| m != &k);
        if disabled {
            self.call_disabled.push(k);
        }
    }

    /// 创建英雄（deputy=false 主槽 / true 副槽）。
    pub fn create(
        &mut self,
        who: &str,
        hero_name: &str,
        job: HeroJob,
        deputy: bool,
    ) -> Result<(), HeroError> {
        if self.name_of.contains_key(&key(hero_name)) {
            return Err(HeroError::NameTaken);
        }
        let o = self.owners.entry(key(who)).or_default();
        let slot = if deputy { &mut o.deputy } else { &mut o.main };
        if slot.is_some() {
            return Err(HeroError::SlotOccupied);
        }
        *slot = Some(Hero {
            name: hero_name.to_string(),
            job,
            level: 1,
            hp: 100,
            max_hp: 100,
            attack: 10,
            mode: HeroMode::default(),
            revive_at: 0,
        });
        self.name_of.insert(key(hero_name), key(who));
        Ok(())
    }

    /// 删除英雄（出战中先收回）。
    pub fn delete(&mut self, who: &str, deputy: bool) -> Result<(), HeroError> {
        let o = self
            .owners
            .get_mut(&key(who))
            .ok_or(HeroError::NoSuchHero)?;
        let slot = if deputy { &mut o.deputy } else { &mut o.main };
        let h = slot.take().ok_or(HeroError::NoSuchHero)?;
        if o.active == Some(!deputy) {
            o.active = None;
        }
        self.name_of.remove(&key(&h.name));
        Ok(())
    }

    /// 召唤出战（now 用于复活冷却判定）。
    pub fn call_out(
        &mut self,
        who: &str,
        deputy: bool,
        map: &str,
        master_pos: MapPoint,
        now: u64,
    ) -> Result<(), HeroError> {
        if self.call_disabled.iter().any(|m| m == &key(map)) {
            return Err(HeroError::CallDisabled);
        }
        let o = self
            .owners
            .get_mut(&key(who))
            .ok_or(HeroError::NoSuchHero)?;
        if o.active.is_some() {
            return Err(HeroError::AnotherActive);
        }
        let h = if deputy {
            o.deputy.as_ref()
        } else {
            o.main.as_ref()
        }
        .ok_or(HeroError::NoSuchHero)?;
        if h.hp == 0 || now < h.revive_at {
            return Err(HeroError::HeroDead);
        }
        o.active = Some(!deputy);
        o.pos = master_pos;
        Ok(())
    }

    pub fn dismiss(&mut self, who: &str) {
        if let Some(o) = self.owners.get_mut(&key(who)) {
            o.active = None;
        }
    }

    pub fn set_mode(&mut self, who: &str, mode: HeroMode) -> Result<(), HeroError> {
        let o = self
            .owners
            .get_mut(&key(who))
            .ok_or(HeroError::NoSuchHero)?;
        o.active_mut().ok_or(HeroError::NotActive)?.mode = mode;
        Ok(())
    }

    /// 跟随 tick：距离 >1 向主人靠拢一步；超过 leash 自动收回。
    /// 返回是否仍在出战。
    pub fn follow_tick(&mut self, who: &str, master_pos: MapPoint) -> bool {
        let Some(o) = self.owners.get_mut(&key(who)) else {
            return false;
        };
        if o.active.is_none() {
            return false;
        }
        let dist = o.pos.distance(master_pos);
        if dist > self.config.leash {
            o.active = None;
            return false;
        }
        if dist > 1 {
            let dx = (master_pos.x - o.pos.x).signum();
            let dy = (master_pos.y - o.pos.y).signum();
            o.pos = MapPoint::new(o.pos.x + dx, o.pos.y + dy);
        }
        true
    }

    /// 英雄受击：HP 扣减；归零阵亡收回并设复活冷却。返回是否阵亡。
    pub fn hero_struck(&mut self, who: &str, damage: u32, now: u64) -> Result<bool, HeroError> {
        let cfg = self.config.clone();
        let o = self
            .owners
            .get_mut(&key(who))
            .ok_or(HeroError::NoSuchHero)?;
        let h = o.active_mut().ok_or(HeroError::NotActive)?;
        h.hp = h.hp.saturating_sub(damage);
        if h.hp == 0 {
            h.revive_at = now + cfg.revive_ticks;
            o.active = None;
            return Ok(true);
        }
        Ok(false)
    }

    /// 合击：主人在战（master_attack>0）+ 英雄在战 + 距离 ≤combo_range + 冷却就绪。
    /// 返回合击伤害；成功后进入冷却。
    pub fn combo(
        &mut self,
        who: &str,
        master_pos: MapPoint,
        master_attack: i64,
        now: u64,
    ) -> Result<i64, HeroError> {
        let cfg = self.config.clone();
        let o = self
            .owners
            .get_mut(&key(who))
            .ok_or(HeroError::NoSuchHero)?;
        if o.active().is_none() {
            return Err(HeroError::NotActive);
        }
        if now < o.combo_ready_at {
            return Err(HeroError::ComboNotReady);
        }
        if o.pos.distance(master_pos) > cfg.combo_range {
            return Err(HeroError::OutOfRange);
        }
        let h = o.active_mut().ok_or(HeroError::NotActive)?;
        let dmg = (master_attack + h.attack) * cfg.combo_multiplier;
        o.combo_ready_at = now + cfg.combo_cooldown;
        Ok(dmg)
    }

    /// 英雄存盘文本（LF，ASCII 键）。
    pub fn save_text(&self, who: &str) -> Option<String> {
        let o = self.owners.get(&key(who))?;
        let mut s = String::new();
        for (slot, h) in [("main", &o.main), ("deputy", &o.deputy)] {
            if let Some(h) = h {
                s.push_str(&format!(
                    "{slot}={} {:?} {} {} {} {} {}\n",
                    h.name, h.job, h.level, h.hp, h.max_hp, h.attack, h.revive_at
                ));
            }
        }
        Some(s)
    }

    /// 从存盘文本恢复（覆盖该主人槽位）。
    pub fn load_text(&mut self, who: &str, text: &str) -> Result<(), HeroError> {
        let o = self.owners.entry(key(who)).or_default();
        for line in text.lines() {
            let Some((slot, rest)) = line.split_once('=') else {
                continue;
            };
            let f: Vec<&str> = rest.split_whitespace().collect();
            if f.len() != 7 {
                continue;
            }
            let job = match f[1] {
                "Warrior" => HeroJob::Warrior,
                "Wizard" => HeroJob::Wizard,
                _ => HeroJob::Taoist,
            };
            let h = Hero {
                name: f[0].to_string(),
                job,
                level: f[2].parse().unwrap_or(1),
                hp: f[3].parse().unwrap_or(0),
                max_hp: f[4].parse().unwrap_or(100),
                attack: f[5].parse().unwrap_or(10),
                mode: HeroMode::default(),
                revive_at: f[6].parse().unwrap_or(0),
            };
            self.name_of.insert(key(&h.name), key(who));
            if slot == "deputy" {
                o.deputy = Some(h);
            } else {
                o.main = Some(h);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> HeroWorld {
        HeroWorld::new(HeroConfig {
            leash: 5,
            revive_ticks: 10,
            combo_cooldown: 5,
            combo_range: 2,
            combo_multiplier: 2,
        })
    }

    #[test]
    fn create_unique_and_slots() {
        let mut w = world();
        w.create("alpha", "H1", HeroJob::Warrior, false).unwrap();
        w.create("alpha", "H2", HeroJob::Wizard, true).unwrap();
        assert_eq!(
            w.create("beta", "h1", HeroJob::Taoist, false),
            Err(HeroError::NameTaken)
        );
        assert_eq!(
            w.create("alpha", "H3", HeroJob::Taoist, false),
            Err(HeroError::SlotOccupied)
        );
        // 删除主英雄后名字释放
        w.delete("alpha", false).unwrap();
        w.create("beta", "h1", HeroJob::Taoist, false).unwrap();
    }

    #[test]
    fn call_dismiss_and_disable_map() {
        let mut w = world();
        w.create("alpha", "H1", HeroJob::Warrior, false).unwrap();
        w.create("alpha", "H2", HeroJob::Wizard, true).unwrap();
        let p = MapPoint::new(5, 5);
        w.call_out("alpha", false, "m0", p, 0).unwrap();
        assert_eq!(w.owner("alpha").unwrap().active().unwrap().name, "H1");
        // 已有出战 → 拒绝副英雄
        assert_eq!(
            w.call_out("alpha", true, "m0", p, 0),
            Err(HeroError::AnotherActive)
        );
        w.dismiss("alpha");
        // 禁召地图
        w.set_call_disabled("m1", true);
        assert_eq!(
            w.call_out("alpha", true, "m1", p, 0),
            Err(HeroError::CallDisabled)
        );
        w.call_out("alpha", true, "m0", p, 0).unwrap();
        assert_eq!(w.owner("alpha").unwrap().active().unwrap().name, "H2");
    }

    #[test]
    fn follow_and_leash() {
        let mut w = world();
        w.create("alpha", "H1", HeroJob::Warrior, false).unwrap();
        let p = MapPoint::new(5, 5);
        w.call_out("alpha", false, "m0", p, 0).unwrap();
        // 主人走远：英雄每 tick 靠拢一步
        let far = MapPoint::new(8, 5);
        assert!(w.follow_tick("alpha", far));
        assert_eq!(w.owner("alpha").unwrap().pos, MapPoint::new(6, 5));
        assert!(w.follow_tick("alpha", far));
        assert_eq!(w.owner("alpha").unwrap().pos, MapPoint::new(7, 5));
        // 距离 1 不再移动
        assert!(w.follow_tick("alpha", far));
        assert_eq!(w.owner("alpha").unwrap().pos, MapPoint::new(7, 5));
        // 超 leash 自动收回
        assert!(!w.follow_tick("alpha", MapPoint::new(20, 20)));
        assert!(w.owner("alpha").unwrap().active().is_none());
    }

    #[test]
    fn death_revive_cooldown() {
        let mut w = world();
        w.create("alpha", "H1", HeroJob::Warrior, false).unwrap();
        let p = MapPoint::new(5, 5);
        w.call_out("alpha", false, "m0", p, 0).unwrap();
        assert!(w.hero_struck("alpha", 100, 7).unwrap());
        assert!(w.owner("alpha").unwrap().active().is_none());
        // 冷却内拒召
        assert_eq!(
            w.call_out("alpha", false, "m0", p, 10),
            Err(HeroError::HeroDead)
        );
        // 复活（测试直接回满 HP 模拟复活流程）+ 冷却到期可召
        w.owners.get_mut("alpha").unwrap().main.as_mut().unwrap().hp = 100;
        w.call_out("alpha", false, "m0", p, 17).unwrap();
    }

    #[test]
    fn combo_conditions_and_cooldown() {
        let mut w = world();
        w.create("alpha", "H1", HeroJob::Warrior, false).unwrap();
        let p = MapPoint::new(5, 5);
        // 未出战
        assert_eq!(w.combo("alpha", p, 20, 0), Err(HeroError::NotActive));
        w.call_out("alpha", false, "m0", p, 0).unwrap();
        // 距离超限
        assert_eq!(
            w.combo("alpha", MapPoint::new(9, 9), 20, 0),
            Err(HeroError::OutOfRange)
        );
        // (20+10)*2 = 60
        assert_eq!(w.combo("alpha", p, 20, 0).unwrap(), 60);
        // 冷却内拒绝
        assert_eq!(w.combo("alpha", p, 20, 3), Err(HeroError::ComboNotReady));
        assert_eq!(w.combo("alpha", p, 20, 5).unwrap(), 60);
    }

    #[test]
    fn save_load_roundtrip() {
        let mut w = world();
        w.create("alpha", "H1", HeroJob::Warrior, false).unwrap();
        w.create("alpha", "H2", HeroJob::Wizard, true).unwrap();
        let text = w.save_text("alpha").unwrap();
        let mut w2 = world();
        w2.load_text("alpha", &text).unwrap();
        let o = w2.owner("alpha").unwrap();
        assert_eq!(o.main.as_ref().unwrap().name, "H1");
        assert_eq!(o.deputy.as_ref().unwrap().job, HeroJob::Wizard);
        assert_eq!(w2.save_text("alpha").unwrap(), text);
    }
}
