//! 定时器轮（F9.7，P4-T03）：SETONTIMER/SETOFFTIMER/DELAYGOTO/TIMERECALL 的后端。
//! 逻辑 tick 驱动（宿主每 tick 调用 due()），不依赖 OS 时钟——跨平台且可确定性测试。

use std::collections::BTreeMap;

/// 一个定时任务：到期 tick + 目标标签 + 是否周期。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timer {
    pub id: u32,
    pub due_tick: u64,
    pub label: String,
    /// Some(interval)=周期重复；None=一次性。
    pub interval: Option<u64>,
}

#[derive(Debug, Default)]
pub struct TimerWheel {
    timers: BTreeMap<u32, Timer>,
}

impl TimerWheel {
    pub fn new() -> Self {
        Self::default()
    }

    /// SETONTIMER id interval label：interval>0 周期触发；首次到期 = now+interval。
    pub fn set_on(&mut self, id: u32, interval: u64, label: &str, now: u64) {
        let interval = interval.max(1);
        self.timers.insert(
            id,
            Timer {
                id,
                due_tick: now + interval,
                label: label.to_string(),
                interval: Some(interval),
            },
        );
    }

    /// DELAYGOTO seconds label / TIMERECALL minutes label：一次性延迟。
    pub fn set_once(&mut self, id: u32, delay: u64, label: &str, now: u64) {
        self.timers.insert(
            id,
            Timer {
                id,
                due_tick: now + delay.max(1),
                label: label.to_string(),
                interval: None,
            },
        );
    }

    /// SETOFFTIMER / CLEARDELAYGOTO / BREAKTIMERECALL。
    pub fn set_off(&mut self, id: u32) -> bool {
        self.timers.remove(&id).is_some()
    }

    pub fn clear_all(&mut self) {
        self.timers.clear();
    }

    pub fn len(&self) -> usize {
        self.timers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.timers.is_empty()
    }

    /// 取出所有 due_tick <= now 的任务标签；周期任务顺延，一次性任务移除。
    pub fn due(&mut self, now: u64) -> Vec<(u32, String)> {
        let mut fired = Vec::new();
        let mut remove = Vec::new();
        for t in self.timers.values_mut() {
            if t.due_tick <= now {
                fired.push((t.id, t.label.clone()));
                match t.interval {
                    Some(iv) => {
                        // 跳过已错过的周期，避免补发风暴
                        while t.due_tick <= now {
                            t.due_tick += iv;
                        }
                    }
                    None => remove.push(t.id),
                }
            }
        }
        for id in remove {
            self.timers.remove(&id);
        }
        fired
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn periodic_timer_fires_and_reschedules() {
        let mut w = TimerWheel::new();
        w.set_on(1, 10, "@tick", 0);
        assert!(w.due(9).is_empty());
        assert_eq!(w.due(10), vec![(1, "@tick".to_string())]);
        assert!(w.due(19).is_empty());
        assert_eq!(w.due(20), vec![(1, "@tick".to_string())]);
        assert_eq!(w.len(), 1);
    }

    #[test]
    fn once_timer_removed_after_fire() {
        let mut w = TimerWheel::new();
        w.set_once(2, 5, "@later", 0);
        assert_eq!(w.due(5), vec![(2, "@later".to_string())]);
        assert!(w.is_empty());
    }

    #[test]
    fn missed_periods_do_not_storm() {
        let mut w = TimerWheel::new();
        w.set_on(1, 2, "@t", 0);
        // 长时间未轮询：只触发一次，且下次到期在未来
        assert_eq!(w.due(100).len(), 1);
        assert!(w.due(101).is_empty());
        assert_eq!(w.due(102).len(), 1);
    }

    #[test]
    fn set_off_and_overwrite() {
        let mut w = TimerWheel::new();
        w.set_on(1, 5, "@a", 0);
        w.set_on(1, 7, "@b", 0); // 覆盖
        assert!(w.set_off(1));
        assert!(!w.set_off(1));
        assert!(w.due(100).is_empty());
    }

    #[test]
    fn zero_interval_clamped_to_one() {
        let mut w = TimerWheel::new();
        w.set_on(1, 0, "@t", 0);
        assert_eq!(w.due(1).len(), 1);
    }
}
