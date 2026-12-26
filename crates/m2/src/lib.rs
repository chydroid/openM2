//! openm2-m2：游戏主引擎 actor（F6，P2-T04）。
//!
//! 单线程消息泵（EngineMsg）+ 地图加载 + AOI 视野广播；IO 与逻辑分离（§3.3）。
//! 选角/聊天/攻击分支 T05–T07 扩展；定时器轮 P3。

pub mod aoi;
pub mod castle;
pub mod chat;
pub mod combat;
pub mod engine;
pub mod gold;
pub mod guild;
pub mod hero;
pub mod item;
pub mod map;
pub mod mob;
pub mod offline;
pub mod rank;
pub mod save;
pub mod sel;
pub mod social;
pub mod span;
pub mod speed;

pub use aoi::{Aoi, AoiEvent, VIEW_RADIUS};
pub use castle::{Castle, CastleConfig, CastleError, CastleEvent, WarState};
pub use chat::{ChatChannel, ChatDelivery, WordFilter};
pub use combat::{
    AttrRange, CombatAttrs, CombatConfig, CombatResolver, HitOutcome, MagicDef, MagicKind,
    ShieldAbsorb, SpellOutcome, MAGIC_TABLE,
};
pub use engine::{spawn, Engine, EngineEvent, EngineHandle, EngineMsg};
pub use gold::{
    Account as GoldAccount, Deal, DealKind, GoldConfig, GoldError, GoldWorld, MockGateway,
    RechargeGateway, RechargeOrder, SmsGateway,
};
pub use guild::{Guild, GuildError, GuildMember, GuildWorld, Rank as GuildRank, WareItem};
pub use hero::{Hero, HeroConfig, HeroError, HeroJob, HeroMode, HeroOwner, HeroWorld};
pub use item::{
    make_instance, repair, roll_drops, roll_superior, wear, DropRule, EquipAttrs, EquipDef,
    EquipSet, GroundItem, GroundWorld, ItemError, SLOT_COUNT,
};
pub use map::{Map, MapError, MapSet, Tile};
pub use mob::{MobEvent, MobId, MobTemplate, MobWorld, MonGenRule, PlayerPos};
pub use offline::{OfflineGain, OfflinePolicy};
pub use rank::{RankBoard, RankEntry, DEFAULT_TOP_N};
pub use save::{SaveEntry, SaveQueue};
pub use sel::{SelError, SelService, Selected};
pub use social::{
    Group, PersonalShop, ShopEntry, SocialError, SocialWorld, Stall, StallEntry, MAX_GROUP,
};
pub use span::{spawn_master, MasterCore, Session as SpanSession, SpanConfig, Visitor};
pub use speed::{MoveKind, SpeedDetector, Verdict};
