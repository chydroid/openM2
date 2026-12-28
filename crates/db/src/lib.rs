//! openm2-db：账号/角色数据服务（P1-T04，F7；ADR-0003）。
//!
//! SQLite WAL 单后端（ADR-0003）；内嵌迁移可重放；argon2id 密码哈希。
//! P1 交付 account 存储；P2-T05 交付 character 存储；bin 服务化 P1-T08 接 center。

pub mod account;
pub mod character;
pub mod convert;
pub mod error;
pub mod import_accounts;
pub mod item_instance;
pub mod moderation;
pub mod password;
pub mod service;
pub mod social;
pub mod std_tables;

pub use account::AccountExt;
pub use account::{Account, AccountStore, MIGRATOR, NewAccount};
pub use character::{
    Character, CharacterStore, MAX_CHARS_PER_ACCOUNT, NewCharacter, Progress, RankKind,
};
pub use error::DbError;
pub use item_instance::{ItemRow, ItemStore, NewItem};
pub use moderation::{DenyLists, Moderation, ModerationSwitches, NameFilter};
pub use social::{BondRow, CastleRow, FriendKind, GuildRow, MemberRow, SocialStore};
pub use std_tables::{StdMagic, StdMap, StdMonster, StdTables};
