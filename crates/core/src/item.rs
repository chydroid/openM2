//! 物品域骨架（详细规划 §5.2：std_items 静态定义 + item_instance 实例）。
//!
//! P1 只建骨架与不变量校验；极品属性/绑定/强化等 P2/P5 填充。
//! 字段语义对齐 StdItems.DB 公开格式（净室：不复制原版数据，仅结构语义）。

use crate::error::CoreError;
use crate::id::ItemId;

/// 静态物品定义（std_items 表行的内存形态骨架）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StdItem {
    /// StdItems.DB 行索引（协议中物品以此索引引用，1-based；0 保留为空）。
    pub std_idx: u32,
    /// 物品名（GBK 边界转 UTF-8 后的形态）。
    pub name: String,
    /// 重量（背包负重计算用）。
    pub weight: u8,
    /// 最大耐久（0 = 无耐久概念，如金币/药水）。
    pub dura_max: u16,
    /// 是否可堆叠（金币/药品等）。
    pub stackable: bool,
    /// 堆叠上限（stackable=false 时恒为 1）。
    pub overlap: u32,
}

impl StdItem {
    /// 校验定义自身一致性。
    pub fn validate(&self) -> Result<(), CoreError> {
        if self.name.is_empty() {
            return Err(CoreError::InvalidName(self.name.clone()));
        }
        if !self.stackable && self.overlap != 1 {
            return Err(CoreError::InvalidCount(self.overlap));
        }
        if self.stackable && self.overlap == 0 {
            return Err(CoreError::InvalidCount(0));
        }
        Ok(())
    }
}

/// 物品实例（item_instance 表行的内存形态骨架）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemInstance {
    pub id: ItemId,
    /// 引用静态定义行索引。
    pub std_idx: u32,
    /// 当前耐久（千分比语义的换算在 m2 层；此处存原始值）。
    pub dura: u16,
    pub dura_max: u16,
    /// 堆叠数量（不可堆叠物品恒 1）。
    pub count: u32,
}

impl ItemInstance {
    /// 由静态定义创建满耐久实例。
    pub fn from_std(id: ItemId, def: &StdItem, count: u32) -> Result<Self, CoreError> {
        def.validate()?;
        if count == 0 || (def.stackable && count > def.overlap) || (!def.stackable && count != 1) {
            return Err(CoreError::InvalidCount(count));
        }
        Ok(Self {
            id,
            std_idx: def.std_idx,
            dura: def.dura_max,
            dura_max: def.dura_max,
            count,
        })
    }

    /// 校验实例不变量（耐久不超上限、数量合法）。
    pub fn validate(&self) -> Result<(), CoreError> {
        if self.dura > self.dura_max {
            return Err(CoreError::DurabilityOverflow {
                dura: self.dura,
                dura_max: self.dura_max,
            });
        }
        if self.count == 0 {
            return Err(CoreError::InvalidCount(0));
        }
        Ok(())
    }

    /// 是否已损坏（耐久归零；无耐久物品永不损坏）。
    pub fn is_broken(&self) -> bool {
        self.dura_max > 0 && self.dura == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sword() -> StdItem {
        StdItem {
            std_idx: 1,
            name: "Wooden Sword".into(),
            weight: 7,
            dura_max: 5000,
            stackable: false,
            overlap: 1,
        }
    }

    fn gold() -> StdItem {
        StdItem {
            std_idx: 2,
            name: "Gold".into(),
            weight: 0,
            dura_max: 0,
            stackable: true,
            overlap: 50000,
        }
    }

    #[test]
    fn std_validate() {
        assert!(sword().validate().is_ok());
        assert!(gold().validate().is_ok());
        let mut bad = sword();
        bad.name.clear();
        assert_eq!(bad.validate(), Err(CoreError::InvalidName(String::new())));
        let mut bad2 = sword();
        bad2.overlap = 5;
        assert_eq!(bad2.validate(), Err(CoreError::InvalidCount(5)));
    }

    #[test]
    fn instance_from_std() {
        let s = ItemInstance::from_std(ItemId(10), &sword(), 1).unwrap();
        assert_eq!(s.dura, 5000);
        assert!(!s.is_broken());
        assert!(s.validate().is_ok());

        let g = ItemInstance::from_std(ItemId(11), &gold(), 300).unwrap();
        assert_eq!(g.count, 300);
        assert!(!g.is_broken()); // dura_max=0 永不损坏

        assert_eq!(
            ItemInstance::from_std(ItemId(12), &sword(), 2),
            Err(CoreError::InvalidCount(2))
        );
        assert_eq!(
            ItemInstance::from_std(ItemId(13), &gold(), 50001),
            Err(CoreError::InvalidCount(50001))
        );
        assert_eq!(
            ItemInstance::from_std(ItemId(14), &gold(), 0),
            Err(CoreError::InvalidCount(0))
        );
    }

    #[test]
    fn durability_invariant() {
        let mut s = ItemInstance::from_std(ItemId(20), &sword(), 1).unwrap();
        s.dura = 0;
        assert!(s.is_broken());
        assert!(s.validate().is_ok());
        s.dura = 5001;
        assert_eq!(
            s.validate(),
            Err(CoreError::DurabilityOverflow {
                dura: 5001,
                dura_max: 5000
            })
        );
    }
}
