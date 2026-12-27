//! 排行榜服务（P3-T03，F6.26）。
//!
//! 数据源：CharacterStore::top（SQL 排序，确定性 tie-break）。
//! 本层做展示编排：名次编号、维度切换、Top-N 截断；带 TTL 缓存
//! 避免高频查询打库（传奇惯例榜单分钟级刷新即可）。

use std::time::{Duration, Instant};

use openm2_db::{Character, CharacterStore, DbError, RankKind};

/// 榜单条目（名次从 1 起）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankEntry {
    pub rank: u32,
    pub name: String,
    pub level: i64,
    pub exp: i64,
    pub job: u8,
}

/// 默认榜单长度（传奇惯例 Top-10）。
pub const DEFAULT_TOP_N: u32 = 10;

/// 排行榜服务：TTL 缓存 + 维度查询。
pub struct RankBoard {
    chars: CharacterStore,
    ttl: Duration,
    top_n: u32,
    cache: Option<(RankKind, Instant, Vec<RankEntry>)>,
}

impl RankBoard {
    pub fn new(chars: CharacterStore) -> Self {
        Self {
            chars,
            ttl: Duration::from_secs(60),
            top_n: DEFAULT_TOP_N,
            cache: None,
        }
    }

    pub fn with_ttl(mut self, ttl: Duration) -> Self {
        self.ttl = ttl;
        self
    }

    pub fn with_top_n(mut self, n: u32) -> Self {
        self.top_n = n.max(1);
        self
    }

    /// 查榜：缓存命中（同维度且未过期）直接返回，否则查库并回填。
    pub async fn query(&mut self, kind: RankKind) -> Result<Vec<RankEntry>, DbError> {
        if let Some((k, at, entries)) = &self.cache
            && *k == kind
            && at.elapsed() < self.ttl
        {
            return Ok(entries.clone());
        }
        let rows: Vec<Character> = self.chars.top(kind, self.top_n).await?;
        let entries = rows
            .into_iter()
            .enumerate()
            .map(|(i, c)| RankEntry {
                rank: i as u32 + 1,
                name: c.name,
                level: c.level,
                exp: c.exp,
                job: c.job,
            })
            .collect();
        self.cache = Some((kind, Instant::now(), entries));
        Ok(self.cache.as_ref().unwrap().2.clone())
    }

    /// 强制失效（存盘刷盘后调用可即时反映新进度）。
    pub fn invalidate(&mut self) {
        self.cache = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openm2_core::MapPoint;
    use openm2_db::{AccountStore, NewAccount, NewCharacter, Progress};

    async fn fixture() -> CharacterStore {
        let acc = AccountStore::open_memory().await.unwrap();
        let chars = CharacterStore::from_pool(acc.pool().clone());
        // 每角色独立账号（每账号上限 2，榜单夹具需 3 角）
        for (i, (name, level, exp)) in [("Aaa", 3, 10), ("Bbb", 9, 50), ("Ccc", 9, 80)]
            .into_iter()
            .enumerate()
        {
            let aid = acc
                .create(NewAccount {
                    name: &format!("rank-tester-{i}"),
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
            let cid = chars
                .create(NewCharacter {
                    account_id: aid,
                    name,
                    job: 1,
                    sex: 0,
                    hair: 1,
                    map: "0",
                    pos: MapPoint::new(1, 1),
                    create_time: 1,
                })
                .await
                .unwrap();
            chars
                .save_progress(
                    cid,
                    Progress {
                        map: "0",
                        pos: MapPoint::new(1, 1),
                        level,
                        hp: 10,
                        mp: 10,
                        exp,
                        now: 2,
                    },
                )
                .await
                .unwrap();
        }
        chars
    }

    #[tokio::test]
    async fn rank_order_and_numbering() {
        let mut board = RankBoard::new(fixture().await);
        let top = board.query(RankKind::Level).await.unwrap();
        assert_eq!(top.len(), 3);
        // 同级比经验：Ccc(9,80) > Bbb(9,50) > Aaa(3,10)
        let names: Vec<&str> = top.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Ccc", "Bbb", "Aaa"]);
        assert_eq!(top[0].rank, 1);
        assert_eq!(top[2].rank, 3);
        assert_eq!(top[0].job, 1);
        // 经验榜：Ccc(80) > Bbb(50) > Aaa(10)
        let top = board.query(RankKind::Exp).await.unwrap();
        assert_eq!(top[0].name, "Ccc");
    }

    #[tokio::test]
    async fn cache_hit_and_invalidate() {
        let chars = fixture().await;
        let mut board = RankBoard::new(chars.clone()).with_ttl(Duration::from_secs(3600));
        let first = board.query(RankKind::Level).await.unwrap();
        // 直接改库（绕过 board），缓存未失效前应仍返回旧值
        let c = chars.get_by_name("Aaa").await.unwrap();
        chars
            .save_progress(
                c.id,
                Progress {
                    map: "0",
                    pos: MapPoint::new(1, 1),
                    level: 99,
                    hp: 10,
                    mp: 10,
                    exp: 10,
                    now: 3,
                },
            )
            .await
            .unwrap();
        let cached = board.query(RankKind::Level).await.unwrap();
        assert_eq!(cached, first);
        // 失效后重查：Aaa 99 级登顶
        board.invalidate();
        let fresh = board.query(RankKind::Level).await.unwrap();
        assert_eq!(fresh[0].name, "Aaa");
        assert_eq!(fresh[0].level, 99);
    }

    #[tokio::test]
    async fn top_n_truncation() {
        let mut board = RankBoard::new(fixture().await).with_top_n(2);
        let top = board.query(RankKind::Level).await.unwrap();
        assert_eq!(top.len(), 2);
        assert_eq!(top[1].rank, 2);
    }
}
