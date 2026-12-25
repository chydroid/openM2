//! openm2-core：共享类型骨架（ID/坐标/版本常量）。P1-T01 填充完整域模型。

/// 实体 ID（账号/角色/物品/怪物统一新类型，禁止裸 u64 混用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EntityId(pub u64);

impl EntityId {
    /// 无效 ID 哨兵值（对齐 LFM2 中 0 表示空引用的语义）。
    pub const NONE: EntityId = EntityId(0);

    pub fn is_none(self) -> bool {
        self == Self::NONE
    }
}

/// 地图坐标（i32 允许负值边界校验在 m2 层做）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapPoint {
    pub x: i32,
    pub y: i32,
}

impl MapPoint {
    /// 切比雪夫距离（传奇视野/相邻判定用八方向距离）。
    pub fn distance(self, other: MapPoint) -> i32 {
        (self.x - other.x).abs().max((self.y - other.y).abs())
    }
}

/// workspace 版本（与 Cargo.toml 同步，握手版本协商用）。
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_id_none_sentinel() {
        assert!(EntityId::NONE.is_none());
        assert!(!EntityId(1).is_none());
        assert_ne!(EntityId(1), EntityId(2));
    }

    #[test]
    fn map_point_chebyshev_distance() {
        let a = MapPoint { x: 10, y: 10 };
        assert_eq!(a.distance(MapPoint { x: 13, y: 12 }), 3);
        assert_eq!(a.distance(MapPoint { x: 8, y: 7 }), 3);
        assert_eq!(a.distance(a), 0);
    }

    #[test]
    fn version_matches_cargo() {
        assert_eq!(VERSION, "0.0.1");
    }
}
