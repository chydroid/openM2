//! 离线挂机（P3-T03，F6.25：AutoLoadOffline 语义）。
//!
//! 语义（自研规格，非 LFM2 代码翻译）：角色下线后按离线时长折算经验，
//! 上线时一次性结算；有每小时收益率与最大计费时长上限；可全局关闭。
//! 结算只加经验不改等级（升级判定属战斗/经验模块，P4）。
//! 时间一律 Unix 秒；now < last_online（时钟回拨）按 0 处理，不倒扣。

use openm2_core::CharacterId;
use openm2_db::{CharacterStore, DbError, Progress};

/// 离线挂机策略。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflinePolicy {
    /// 总开关（对应 AutoLoadOffline 配置项语义）。
    pub enabled: bool,
    /// 每离线小时折算经验。
    pub exp_per_hour: i64,
    /// 最大计费小时数（超出部分不收益）。
    pub max_hours: i64,
}

impl Default for OfflinePolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            exp_per_hour: 100,
            max_hours: 12,
        }
    }
}

/// 一次离线结算结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineGain {
    /// 实际计费小时数（截断取整，封顶 max_hours）。
    pub hours: i64,
    /// 本次折算经验。
    pub exp: i64,
}

impl OfflinePolicy {
    /// 纯函数结算：不触库，便于单测与引擎内联调用。
    pub fn settle(&self, last_online: i64, now: i64) -> OfflineGain {
        if !self.enabled || self.exp_per_hour <= 0 || now <= last_online {
            return OfflineGain { hours: 0, exp: 0 };
        }
        let hours = ((now - last_online) / 3600).min(self.max_hours.max(0));
        OfflineGain {
            hours,
            exp: hours * self.exp_per_hour,
        }
    }

    /// 结算并落库：读角色 → 加经验 → save_progress（同时刷新 last_online）。
    /// 角色不存在/已删 → NotFound；无收益也刷新 last_online（防重复计费）。
    pub async fn apply(
        &self,
        chars: &CharacterStore,
        id: CharacterId,
        now: i64,
    ) -> Result<OfflineGain, DbError> {
        let c = chars.get_by_id(id).await?;
        let gain = self.settle(c.last_online, now);
        chars
            .save_progress(
                id,
                Progress {
                    map: &c.map,
                    pos: c.pos,
                    level: c.level,
                    hp: c.hp,
                    mp: c.mp,
                    exp: c.exp + gain.exp,
                    now,
                },
            )
            .await?;
        Ok(gain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openm2_core::MapPoint;
    use openm2_db::{AccountStore, NewAccount, NewCharacter};

    #[test]
    fn settle_hours_cap_and_clock_skew() {
        let p = OfflinePolicy::default(); // 100/h, cap 12h
                                          // 2.5h → 截断 2h
        assert_eq!(p.settle(0, 9000), OfflineGain { hours: 2, exp: 200 });
        // 48h → 封顶 12h
        assert_eq!(
            p.settle(0, 48 * 3600),
            OfflineGain {
                hours: 12,
                exp: 1200
            }
        );
        // 不足 1h → 0
        assert_eq!(p.settle(0, 3599), OfflineGain { hours: 0, exp: 0 });
        // 时钟回拨 → 0（不倒扣）
        assert_eq!(p.settle(100, 50), OfflineGain { hours: 0, exp: 0 });
        // 关闭 → 0
        let off = OfflinePolicy {
            enabled: false,
            ..p.clone()
        };
        assert_eq!(off.settle(0, 48 * 3600).exp, 0);
        // 收益率 0 → 0
        let zero = OfflinePolicy {
            exp_per_hour: 0,
            ..p
        };
        assert_eq!(zero.settle(0, 48 * 3600).exp, 0);
    }

    async fn fixture() -> (CharacterStore, CharacterId) {
        let acc = AccountStore::open_memory().await.unwrap();
        let aid = acc
            .create(NewAccount {
                name: "offline-tester",
                password: "pw-123456",
                quiz1: "q",
                answer1: "a",
                quiz2: "",
                answer2: "",
                reg_ip: "127.0.0.1",
                reg_time: 1,
            })
            .await
            .unwrap();
        let chars = CharacterStore::from_pool(acc.pool().clone());
        let cid = chars
            .create(NewCharacter {
                account_id: aid,
                name: "Idler",
                job: 0,
                sex: 0,
                hair: 1,
                map: "0",
                pos: MapPoint::new(5, 5),
                create_time: 100,
            })
            .await
            .unwrap();
        (chars, cid)
    }

    #[tokio::test]
    async fn apply_adds_exp_and_prevents_double_billing() {
        let (chars, cid) = fixture().await;
        let p = OfflinePolicy::default();
        // 建角 last_online 初值 0；now=3h → +300
        let g = p.apply(&chars, cid, 3 * 3600).await.unwrap();
        assert_eq!(g.exp, 300);
        let c = chars.get_by_id(cid).await.unwrap();
        assert_eq!(c.exp, 300);
        assert_eq!(c.last_online, 3 * 3600);
        // 立即再结算 → 0（last_online 已刷新，防重复计费）
        let g2 = p.apply(&chars, cid, 3 * 3600 + 60).await.unwrap();
        assert_eq!(g2.exp, 0);
        assert_eq!(chars.get_by_id(cid).await.unwrap().exp, 300);
        // 不存在角色 → NotFound
        assert!(matches!(
            p.apply(&chars, CharacterId(99999), 1).await,
            Err(DbError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn apply_disabled_keeps_exp_but_refreshes_timestamp() {
        let (chars, cid) = fixture().await;
        let off = OfflinePolicy {
            enabled: false,
            ..OfflinePolicy::default()
        };
        let g = off.apply(&chars, cid, 48 * 3600).await.unwrap();
        assert_eq!(g.exp, 0);
        let c = chars.get_by_id(cid).await.unwrap();
        assert_eq!(c.exp, 0);
        assert_eq!(c.last_online, 48 * 3600);
    }
}
