//! openm2-m2：游戏主引擎 actor（F6，P2-T04）。
//!
//! 单线程消息泵（EngineMsg）+ 地图加载 + AOI 视野广播；IO 与逻辑分离（§3.3）。
//! 选角/聊天/攻击分支 T05–T07 扩展；定时器轮 P3。

pub mod aoi;
pub mod backend_lfm2;
pub mod castle;
pub mod chat;
pub mod cm;
pub mod combat;
pub mod engine;
pub mod gold;
pub mod guild;
pub mod hero;
pub mod ids_link;
pub mod item;
pub mod map;
pub mod mob;
pub mod offline;
pub mod plugin_bridge;
pub mod rank;
pub mod save;
pub mod sel;
pub mod sel_gate_backend;
pub mod sm;
pub mod social;
pub mod span;
pub mod speed;
pub mod tmethod;

pub use aoi::{Aoi, AoiEvent, VIEW_RADIUS};
pub use castle::{Castle, CastleConfig, CastleError, CastleEvent, WarState};
pub use chat::{ChatChannel, ChatDelivery, WordFilter};
pub use combat::{
    AttrRange, CombatAttrs, CombatConfig, CombatResolver, HitOutcome, MAGIC_TABLE, MagicDef,
    MagicKind, ShieldAbsorb, SpellOutcome,
};
pub use engine::{Engine, EngineEvent, EngineHandle, EngineMsg, spawn};
pub use gold::{
    Account as GoldAccount, Deal, DealKind, GoldConfig, GoldError, GoldWorld, MockGateway,
    RechargeGateway, RechargeOrder, SmsGateway,
};
pub use guild::{Guild, GuildError, GuildMember, GuildWorld, Rank as GuildRank, WareItem};
pub use hero::{Hero, HeroConfig, HeroError, HeroJob, HeroMode, HeroOwner, HeroWorld};
pub use item::{
    DropRule, EquipAttrs, EquipDef, EquipSet, GroundItem, GroundWorld, ItemError, SLOT_COUNT,
    make_instance, repair, roll_drops, roll_superior, wear,
};
pub use map::{Map, MapError, MapSet, Tile};
pub use mob::{MobEvent, MobId, MobTemplate, MobWorld, MonGenRule, PlayerPos};
pub use offline::{OfflineGain, OfflinePolicy};
pub use rank::{DEFAULT_TOP_N, RankBoard, RankEntry};
pub use save::{SaveEntry, SaveQueue};
pub use sel::{SelError, SelService, Selected};
pub use sel_gate_backend::{SelBackendConfig, serve as serve_sel_backend};
pub use social::{
    Group, MAX_GROUP, PersonalShop, ShopEntry, SocialError, SocialWorld, Stall, StallEntry,
};
pub use span::{MasterCore, Session as SpanSession, SpanConfig, Visitor, spawn_master};
pub use speed::{MoveKind, SpeedDetector, Verdict};
