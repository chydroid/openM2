//! openm2-core：共享域类型（P1-T01）。
//!
//! 最底层 crate，不依赖其他 openm2 crate（详细规划 §3.3）。
//! 模块：id（新类型 ID）/ point（坐标与八方向）/ error（域错误）/ item（物品骨架）。

pub mod error;
pub mod id;
pub mod item;
pub mod point;

pub use error::CoreError;
pub use id::{AccountId, CharacterId, EntityId, ItemId};
pub use item::{ItemInstance, StdItem};
pub use point::{Direction, MapPoint};

/// workspace 版本（与 Cargo.toml 同步，握手版本协商用）。
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_matches_cargo() {
        assert_eq!(VERSION, "0.0.1");
    }
}
