//! 存盘队列（P2-T08，F6.4：脏标记合并 + 定时刷盘 + 退出落库）。
//!
//! IO 侧组件：引擎事件（Moved/Left 等）由 IO 层转成 mark()；
//! 同一角色多次 mark 只保留最新快照（合并写，降低 SQLite 压力）。
//! 崩溃语义：已 flush 的数据在 WAL 提交后持久；未 flush 的脏数据丢失，
//! 但库内始终是「最后一次完整刷盘」的一致状态（无半写）。

use std::collections::HashMap;
use std::time::Duration;

use openm2_core::{CharacterId, MapPoint};
use openm2_db::{CharacterStore, DbError, Progress};
use tokio::sync::mpsc;

/// 待存快照（Progress 的拥有型版本）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveEntry {
    pub map: String,
    pub pos: MapPoint,
    pub level: i64,
    pub hp: i64,
    pub mp: i64,
    pub exp: i64,
    pub now: i64,
}

/// 存盘队列（单任务独占；跨任务共享由上层 actor 化）。
pub struct SaveQueue {
    chars: CharacterStore,
    dirty: HashMap<CharacterId, SaveEntry>,
}

impl SaveQueue {
    pub fn new(chars: CharacterStore) -> Self {
        Self {
            chars,
            dirty: HashMap::new(),
        }
    }

    /// 标脏：同角色后写覆盖先写（合并）。
    pub fn mark(&mut self, id: CharacterId, entry: SaveEntry) {
        self.dirty.insert(id, entry);
    }

    pub fn dirty_len(&self) -> usize {
        self.dirty.len()
    }

    /// 关键事件即时写（F7.7：交易/元宝/删角等不等定时轮）：
    /// 立即落库单条快照并清除对应脏标记；角色已删/不存在返回 false。
    pub async fn flush_one(&mut self, id: CharacterId, entry: SaveEntry) -> Result<bool, DbError> {
        let ok = self
            .chars
            .save_progress(
                id,
                Progress {
                    map: &entry.map,
                    pos: entry.pos,
                    level: entry.level,
                    hp: entry.hp,
                    mp: entry.mp,
                    exp: entry.exp,
                    now: entry.now,
                },
            )
            .await?;
        self.dirty.remove(&id);
        Ok(ok)
    }

    /// 全量刷盘：逐条写库；失败条目保留在队列中待下轮重试。
    pub async fn flush_all(&mut self) -> Result<usize, DbError> {
        let ids: Vec<CharacterId> = self.dirty.keys().copied().collect();
        let mut written = 0;
        for id in ids {
            let e = &self.dirty[&id];
            let ok = self
                .chars
                .save_progress(
                    id,
                    Progress {
                        map: &e.map,
                        pos: e.pos,
                        level: e.level,
                        hp: e.hp,
                        mp: e.mp,
                        exp: e.exp,
                        now: e.now,
                    },
                )
                .await?;
            // 角色已删/不存在：丢弃脏标记，避免无限重试
            if ok {
                written += 1;
            }
            self.dirty.remove(&id);
        }
        Ok(written)
    }

    /// 定时刷盘循环：interval 到点或收到 Shutdown 时刷盘；Shutdown 后退出。
    /// 返回已刷盘总条数（供监控/测试）。
    pub async fn run_periodic(
        mut self,
        interval: Duration,
        mut shutdown: mpsc::Receiver<()>,
    ) -> Result<usize, DbError> {
        let mut ticker = tokio::time::interval(interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut total = 0;
        loop {
            tokio::select! {
                _ = ticker.tick() => { total += self.flush_all().await?; }
                msg = shutdown.recv() => {
                    // None（发送端全关）也视为退出信号：退出前落库
                    let _ = msg;
                    total += self.flush_all().await?;
                    return Ok(total);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openm2_db::{AccountStore, NewAccount, NewCharacter};

    async fn fixture() -> (CharacterStore, CharacterId) {
        let acc = AccountStore::open_memory().await.unwrap();
        let aid = acc
            .create(NewAccount {
                name: "saver",
                password: "pw-123456",
                quiz1: "",
                answer1: "",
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
                name: "SaveHero",
                job: 0,
                sex: 0,
                hair: 0,
                map: "0",
                pos: MapPoint::new(0, 0),
                create_time: 1,
            })
            .await
            .unwrap();
        (chars, cid)
    }

    fn entry(x: i32, now: i64) -> SaveEntry {
        SaveEntry {
            map: "0".into(),
            pos: MapPoint::new(x, 0),
            level: 2,
            hp: 30,
            mp: 10,
            exp: 99,
            now,
        }
    }

    #[tokio::test]
    async fn coalesce_and_flush() {
        let (chars, cid) = fixture().await;
        let mut q = SaveQueue::new(chars.clone());
        q.mark(cid, entry(1, 10));
        q.mark(cid, entry(5, 20));
        assert_eq!(q.dirty_len(), 1); // 合并：只留最新
        assert_eq!(q.flush_all().await.unwrap(), 1);
        assert_eq!(q.dirty_len(), 0);
        let c = chars.get_by_name("SaveHero").await.unwrap();
        assert_eq!(c.pos, MapPoint::new(5, 0));
        assert_eq!(c.level, 2);
        assert_eq!(c.last_online, 20);
        // 已删角色：脏标记被丢弃不重试
        let acc_id = c.account_id;
        assert!(chars.soft_delete(cid, acc_id, 30).await.unwrap());
        q.mark(cid, entry(9, 40));
        assert_eq!(q.flush_all().await.unwrap(), 0);
        assert_eq!(q.dirty_len(), 0);
    }

    #[tokio::test]
    async fn critical_event_immediate_write() {
        let (chars, cid) = fixture().await;
        let mut q = SaveQueue::new(chars.clone());
        q.mark(cid, entry(1, 10));
        // 即时写：不等定时轮，新快照立即落库且覆盖旧脏标记
        assert!(q.flush_one(cid, entry(8, 50)).await.unwrap());
        assert_eq!(q.dirty_len(), 0);
        let c = chars.get_by_name("SaveHero").await.unwrap();
        assert_eq!(c.pos, MapPoint::new(8, 0));
        assert_eq!(c.last_online, 50);
        // 已删角色：即时写返回 false 不重试
        let acc_id = c.account_id;
        assert!(chars.soft_delete(cid, acc_id, 60).await.unwrap());
        assert!(!q.flush_one(cid, entry(9, 70)).await.unwrap());
    }

    #[tokio::test]
    async fn periodic_flush_and_shutdown_flush() {
        let (chars, cid) = fixture().await;
        let mut q = SaveQueue::new(chars.clone());
        q.mark(cid, entry(3, 100));
        let (tx, rx) = mpsc::channel::<()>(1);
        let task = tokio::spawn(q.run_periodic(Duration::from_millis(20), rx));
        tokio::time::sleep(Duration::from_millis(60)).await;
        let c = chars.get_by_name("SaveHero").await.unwrap();
        assert_eq!(c.pos, MapPoint::new(3, 0)); // 定时刷盘已生效
                                                // 退出前再标脏 → Shutdown 触发最终落库
                                                // （run_periodic 独占队列，此处通过新队列模拟退出路径）
        tx.send(()).await.unwrap();
        let total = task.await.unwrap().unwrap();
        assert!(total >= 1);
        let mut q2 = SaveQueue::new(chars.clone());
        q2.mark(cid, entry(7, 200));
        let (tx2, rx2) = mpsc::channel::<()>(1);
        let t2 = tokio::spawn(q2.run_periodic(Duration::from_secs(3600), rx2));
        tx2.send(()).await.unwrap(); // 立即退出：仍须落库
        assert_eq!(t2.await.unwrap().unwrap(), 1);
        let c = chars.get_by_name("SaveHero").await.unwrap();
        assert_eq!(c.pos, MapPoint::new(7, 0));
    }

    #[tokio::test]
    async fn crash_recovery_last_flush_consistent() {
        // 文件库：flush 后模拟进程崩溃（直接 drop 连接池，不做优雅关闭），
        // 重开库验证「最后刷盘」数据完整；未 flush 的脏数据丢失但库一致。
        let dir = std::env::temp_dir().join(format!("openm2-save-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("crash.db");
        let path_str = path.to_str().unwrap().to_string();
        let cid;
        {
            let acc = AccountStore::open(&path_str).await.unwrap();
            let aid = acc
                .create(NewAccount {
                    name: "crasher",
                    password: "pw-123456",
                    quiz1: "",
                    answer1: "",
                    quiz2: "",
                    answer2: "",
                    reg_ip: "127.0.0.1",
                    reg_time: 1,
                })
                .await
                .unwrap();
            let chars = CharacterStore::from_pool(acc.pool().clone());
            cid = chars
                .create(NewCharacter {
                    account_id: aid,
                    name: "CrashHero",
                    job: 1,
                    sex: 1,
                    hair: 1,
                    map: "0",
                    pos: MapPoint::new(0, 0),
                    create_time: 1,
                })
                .await
                .unwrap();
            let mut q = SaveQueue::new(chars);
            q.mark(cid, entry(4, 500));
            assert_eq!(q.flush_all().await.unwrap(), 1);
            q.mark(cid, entry(9, 600)); // 未 flush → 崩溃后应丢失
                                        // 模拟 kill -9：直接 drop（WAL 已提交数据不受影响）
        }
        let acc2 = AccountStore::open(&path_str).await.unwrap();
        let chars2 = CharacterStore::from_pool(acc2.pool().clone());
        let c = chars2.get_by_name("CrashHero").await.unwrap();
        assert_eq!(c.id, cid);
        assert_eq!(c.pos, MapPoint::new(4, 0)); // 最后刷盘一致
        assert_eq!(c.last_online, 500);
        drop(acc2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
