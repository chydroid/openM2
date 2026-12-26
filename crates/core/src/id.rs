//! 新类型 ID：账号/角色/物品/通用实体，禁止裸 u64 混用（详细规划 §3.3）。

use std::fmt;

macro_rules! define_id {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub u64);

        impl $name {
            /// 无效 ID 哨兵值（对齐 LFM2 中 0 表示空引用的语义）。
            pub const NONE: $name = $name(0);

            pub fn is_none(self) -> bool {
                self == Self::NONE
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }
    };
}

define_id!(EntityId, "通用实体 ID（怪物/NPC 等）。");
define_id!(AccountId, "账号 ID。");
define_id!(CharacterId, "角色 ID。");
define_id!(ItemId, "物品实例 ID。");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn none_sentinel() {
        assert!(EntityId::NONE.is_none());
        assert!(AccountId::NONE.is_none());
        assert!(CharacterId::NONE.is_none());
        assert!(ItemId::NONE.is_none());
        assert!(!EntityId(1).is_none());
    }

    #[test]
    fn ordering_and_display() {
        assert!(AccountId(1) < AccountId(2));
        assert_eq!(CharacterId(42).to_string(), "42");
        assert_ne!(EntityId(1), EntityId(2));
    }

    #[test]
    fn hash_usable_as_map_key() {
        use std::collections::HashMap;
        let mut m = HashMap::new();
        m.insert(ItemId(7), "sword");
        assert_eq!(m.get(&ItemId(7)), Some(&"sword"));
        assert_eq!(m.get(&ItemId(8)), None);
    }
}
