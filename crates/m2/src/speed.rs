//! 移动速度检测（P2-T06，F5.2；selgate.md §4 OverSpeedSendBack/KickOverSpeed）。
//!
//! 纯数据结构（单 actor 内使用）：每实体记录上次移动时间戳；
//! 间隔不足 → SendBack（回退，客户端拉回原位）；累计违规超限 → Kick。
//! 时间戳由消息携带（now_ms），保证确定性可单测。

use std::collections::HashMap;

use openm2_core::EntityId;

/// 移动类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveKind {
    Walk,
    Run,
}

/// 判定结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Ok,
    /// 超速：本次移动回退（不生效）。
    SendBack,
    /// 累计超速超限：踢线。
    Kick,
}

/// 速度检测器。
pub struct SpeedDetector {
    walk_ms: u64,
    run_ms: u64,
    max_strikes: u32,
    last: HashMap<EntityId, u64>,
    strikes: HashMap<EntityId, u32>,
}

impl SpeedDetector {
    /// 传奇惯例：走 ~600ms/步，跑 ~250ms/步；P2 默认值，P3 可配置。
    pub fn new(walk_ms: u64, run_ms: u64, max_strikes: u32) -> Self {
        Self {
            walk_ms,
            run_ms,
            max_strikes,
            last: HashMap::new(),
            strikes: HashMap::new(),
        }
    }

    pub fn default_policy() -> Self {
        Self::new(600, 250, 5)
    }

    /// 检查并记录：Ok 时更新最后移动时间；SendBack/Kick 不更新。
    pub fn check(&mut self, id: EntityId, kind: MoveKind, now_ms: u64) -> Verdict {
        let min = match kind {
            MoveKind::Walk => self.walk_ms,
            MoveKind::Run => self.run_ms,
        };
        if let Some(&last) = self.last.get(&id) {
            // 时间回拨视为违规（外挂改时钟）
            if now_ms < last || now_ms - last < min {
                let n = self.strikes.entry(id).or_insert(0);
                *n += 1;
                return if *n >= self.max_strikes {
                    Verdict::Kick
                } else {
                    Verdict::SendBack
                };
            }
        }
        self.last.insert(id, now_ms);
        // 合规移动清零累计（容忍偶发网络抖动）
        self.strikes.remove(&id);
        Verdict::Ok
    }

    /// 实体离开：清状态。
    pub fn forget(&mut self, id: EntityId) {
        self.last.remove(&id);
        self.strikes.remove(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walk_pacing() {
        let mut d = SpeedDetector::new(600, 250, 3);
        let e = EntityId(1);
        assert_eq!(d.check(e, MoveKind::Walk, 0), Verdict::Ok);
        assert_eq!(d.check(e, MoveKind::Walk, 300), Verdict::SendBack);
        assert_eq!(d.check(e, MoveKind::Walk, 600), Verdict::Ok);
        // 合规后累计清零
        assert_eq!(d.check(e, MoveKind::Walk, 700), Verdict::SendBack);
        assert_eq!(d.check(e, MoveKind::Walk, 1200), Verdict::Ok);
    }

    #[test]
    fn run_faster_than_walk_and_kick_after_strikes() {
        let mut d = SpeedDetector::new(600, 250, 3);
        let e = EntityId(2);
        assert_eq!(d.check(e, MoveKind::Run, 0), Verdict::Ok);
        assert_eq!(d.check(e, MoveKind::Run, 250), Verdict::Ok);
        // 加速外挂：连续超速 → SendBack×2 → Kick
        assert_eq!(d.check(e, MoveKind::Run, 300), Verdict::SendBack);
        assert_eq!(d.check(e, MoveKind::Run, 350), Verdict::SendBack);
        assert_eq!(d.check(e, MoveKind::Run, 400), Verdict::Kick);
    }

    #[test]
    fn clock_rewind_is_violation_and_forget_resets() {
        let mut d = SpeedDetector::new(600, 250, 2);
        let e = EntityId(3);
        assert_eq!(d.check(e, MoveKind::Walk, 1000), Verdict::Ok);
        assert_eq!(d.check(e, MoveKind::Walk, 500), Verdict::SendBack);
        assert_eq!(d.check(e, MoveKind::Walk, 500), Verdict::Kick);
        d.forget(e);
        assert_eq!(d.check(e, MoveKind::Walk, 0), Verdict::Ok);
    }
}
