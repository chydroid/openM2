//! 选角编排（P2-T05：查角/建角/删角/选角进图）。
//!
//! SelService 是 IO 侧编排层：查库校验后产出 EngineMsg 交给引擎 actor，
//! 不直接触碰引擎内部状态（§3.3 IO 与逻辑分离）。
//! 名字规则为 OpenM2 自有设计（长度 2..=14、可见 ASCII/中文由上层 GBK 边界保证）。

use openm2_core::{AccountId, CharacterId, EntityId, MapPoint};
use openm2_db::{Character, CharacterStore, DbError, NewCharacter};

use crate::engine::EngineMsg;

/// 选角错误（负值码语义对齐 login.md §3.1 风格；sel 码表见 selgate.md 待补节）。
#[derive(Debug, thiserror::Error)]
pub enum SelError {
    #[error("db: {0}")]
    Db(#[from] DbError),
    #[error("bad character name")]
    BadName,
    #[error("bad job/sex/hair")]
    BadAppearance,
    #[error("character not found")]
    NotFound,
}

/// 选角结果：进图消息 + 角色快照。
#[derive(Debug, Clone)]
pub struct Selected {
    pub character: Character,
    pub entity: EntityId,
    pub enter: EngineMsg,
}

pub struct SelService {
    chars: CharacterStore,
}

impl SelService {
    pub fn new(chars: CharacterStore) -> Self {
        Self { chars }
    }

    /// 查角（选角界面列表）。
    pub async fn query(&self, account: AccountId) -> Result<Vec<Character>, SelError> {
        Ok(self.chars.list_by_account(account).await?)
    }

    fn valid_name(name: &str) -> bool {
        let n = name.chars().count();
        (2..=14).contains(&n)
            && name
                .chars()
                .all(|c| !c.is_control() && c != ' ' && c != '/' && c != '!')
    }

    /// 建角：job 0..=2（战/法/道），sex 0..=1，hair 0..=3。
    pub async fn create(
        &self,
        account: AccountId,
        name: &str,
        job: u8,
        sex: u8,
        hair: u8,
        now: i64,
    ) -> Result<CharacterId, SelError> {
        if !Self::valid_name(name) {
            return Err(SelError::BadName);
        }
        if job > 2 || sex > 1 || hair > 3 {
            return Err(SelError::BadAppearance);
        }
        Ok(self
            .chars
            .create(NewCharacter {
                account_id: account,
                name,
                job,
                sex,
                hair,
                map: "0",
                pos: MapPoint::new(0, 0),
                create_time: now,
            })
            .await?)
    }

    /// 删角（软删，仅本人）。
    pub async fn delete(
        &self,
        account: AccountId,
        id: CharacterId,
        now: i64,
    ) -> Result<bool, SelError> {
        Ok(self.chars.soft_delete(id, account, now).await?)
    }

    /// 选角进图：校验归属 → 产出 Enter 消息（entity 由调用方从引擎分配）。
    pub async fn select(
        &self,
        account: AccountId,
        id: CharacterId,
        entity: EntityId,
    ) -> Result<Selected, SelError> {
        let c = self
            .chars
            .get_for_account(id, account)
            .await
            .map_err(|_| SelError::NotFound)?;
        let enter = EngineMsg::Enter {
            id: entity,
            map: c.map.clone(),
            at: c.pos,
        };
        Ok(Selected {
            character: c,
            entity,
            enter,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openm2_db::{AccountStore, NewAccount};

    async fn fixture() -> (SelService, AccountId) {
        let acc = AccountStore::open_memory().await.unwrap();
        let id = acc
            .create(NewAccount {
                name: "seltester",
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
        (
            SelService::new(CharacterStore::from_pool(acc.pool().clone())),
            id,
        )
    }

    #[tokio::test]
    async fn create_query_select_flow() {
        let (sel, acc) = fixture().await;
        let cid = sel.create(acc, "Hero", 0, 0, 1, 100).await.unwrap();
        let list = sel.query(acc).await.unwrap();
        assert_eq!(list.len(), 1);
        let s = sel.select(acc, cid, EntityId(7)).await.unwrap();
        assert_eq!(s.entity, EntityId(7));
        assert_eq!(
            s.enter,
            EngineMsg::Enter {
                id: EntityId(7),
                map: "0".into(),
                at: MapPoint::new(0, 0)
            }
        );
        // 他人不可选
        assert!(matches!(
            sel.select(AccountId(999), cid, EntityId(8)).await,
            Err(SelError::NotFound)
        ));
    }

    #[tokio::test]
    async fn validation_rejections() {
        let (sel, acc) = fixture().await;
        assert!(matches!(
            sel.create(acc, "x", 0, 0, 0, 1).await,
            Err(SelError::BadName)
        ));
        assert!(matches!(
            sel.create(acc, "bad name", 0, 0, 0, 1).await,
            Err(SelError::BadName)
        ));
        assert!(matches!(
            sel.create(acc, "Hero", 3, 0, 0, 1).await,
            Err(SelError::BadAppearance)
        ));
        assert!(matches!(
            sel.create(acc, "Hero", 0, 2, 0, 1).await,
            Err(SelError::BadAppearance)
        ));
        // 同名冲突透传 db 错误
        sel.create(acc, "Hero", 0, 0, 0, 1).await.unwrap();
        assert!(matches!(
            sel.create(acc, "Hero", 1, 1, 2, 2).await,
            Err(SelError::Db(DbError::AlreadyExists(_)))
        ));
    }

    #[tokio::test]
    async fn delete_then_select_fails() {
        let (sel, acc) = fixture().await;
        let cid = sel.create(acc, "Hero", 2, 1, 3, 100).await.unwrap();
        assert!(sel.delete(acc, cid, 200).await.unwrap());
        assert!(!sel.delete(acc, cid, 201).await.unwrap());
        assert!(matches!(
            sel.select(acc, cid, EntityId(1)).await,
            Err(SelError::NotFound)
        ));
        assert!(sel.query(acc).await.unwrap().is_empty());
    }
}
