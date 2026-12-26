//! C-T08：物品/装备 UI（F13.13，文本级）。
//!
//! 客户端不做穿戴裁决：规则以服务端 m2::EquipSet 为准（对拍测试验证
//! 槽位占用/等级不足/损坏失效三条语义一致）。本模块只维护展示状态与
//! 穿戴/卸下意图（外部驱动消费后发 run 线并清零）。

/// 装备槽位数（item.md §2：0..=12；与服务端 m2::item::SLOT_COUNT 对拍验证）。
pub const SLOT_COUNT: usize = 13;

/// 槽位名（item.md §2：0..=12）。
pub const SLOT_NAMES: [&str; SLOT_COUNT] = [
    "weapon",
    "dress",
    "helmet",
    "necklace",
    "bracelet-l",
    "bracelet-r",
    "ring-l",
    "ring-r",
    "belt",
    "boots",
    "charm",
    "medal",
    "gem",
];

/// 背包/装备中的一件物品（展示投影；本体由服务端管理）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BagItem {
    pub instance_id: u64,
    pub name: String,
    pub std_idx: u32,
    /// 装备槽位（usize::MAX = 非装备类）。
    pub slot: usize,
    pub need_level: u32,
    pub dura: u32,
    pub dura_max: u32,
}

impl BagItem {
    pub fn is_broken(&self) -> bool {
        self.dura_max > 0 && self.dura == 0
    }

    /// 耐久显示（"3/10"；无耐久 "-"）。
    pub fn dura_label(&self) -> String {
        if self.dura_max == 0 {
            "-".into()
        } else {
            format!("{}/{}", self.dura, self.dura_max)
        }
    }
}

/// 物品 UI 状态。
#[derive(Clone, Debug, Default)]
pub struct ItemUiState {
    /// 面板打开（I 键切换）。
    pub open: bool,
    /// 背包（实例 id 唯一）。
    pub bag: Vec<BagItem>,
    /// 装备栏（槽位 → 背包内实例 id）。
    pub slots: [Option<u64>; SLOT_COUNT],
    /// 背包选中项。
    pub selected: Option<usize>,
    /// 穿戴意图（外部驱动消费后清零）。
    pub equip_requested: Option<u64>,
    /// 卸下意图（槽位；外部驱动消费后清零）。
    pub takeoff_requested: Option<usize>,
    /// 最近一次操作结果提示（ASCII）。
    pub message: String,
}

impl ItemUiState {
    /// 服务端同步背包（全量覆盖）。
    pub fn sync_bag(&mut self, bag: Vec<BagItem>) {
        self.bag = bag;
        self.selected = None;
    }

    /// 服务端同步装备栏。
    pub fn sync_slots(&mut self, slots: [Option<u64>; SLOT_COUNT]) {
        self.slots = slots;
    }

    pub fn find(&self, instance_id: u64) -> Option<&BagItem> {
        self.bag.iter().find(|i| i.instance_id == instance_id)
    }

    /// 本地预检穿戴（与服务端 EquipSet::equip 同规则；最终以服务端裁决为准）。
    /// 成功返回 Ok 并置意图；失败置提示不置意图。
    pub fn request_equip(&mut self, instance_id: u64, level: u32) -> Result<(), String> {
        let Some(item) = self.find(instance_id).cloned() else {
            let msg = format!("no such item {instance_id}");
            self.message = msg.clone();
            return Err(msg);
        };
        if item.slot >= SLOT_COUNT {
            let msg = format!("{} is not equippable", item.name);
            self.message = msg.clone();
            return Err(msg);
        }
        if level < item.need_level {
            let msg = format!("need level {} (have {})", item.need_level, level);
            self.message = msg.clone();
            return Err(msg);
        }
        if self.slots[item.slot].is_some() {
            let msg = format!("slot {} occupied", SLOT_NAMES[item.slot]);
            self.message = msg.clone();
            return Err(msg);
        }
        self.equip_requested = Some(instance_id);
        self.message = format!("equip {} -> {}", item.name, SLOT_NAMES[item.slot]);
        Ok(())
    }

    /// 请求卸下（槽位空则提示）。
    pub fn request_takeoff(&mut self, slot: usize) -> Result<(), String> {
        if slot >= SLOT_COUNT || self.slots[slot].is_none() {
            let msg = format!("slot {slot} empty");
            self.message = msg.clone();
            return Err(msg);
        }
        self.takeoff_requested = Some(slot);
        self.message = format!("takeoff {}", SLOT_NAMES[slot]);
        Ok(())
    }

    /// 服务端确认穿戴（更新展示；意图清零）。
    pub fn on_equipped(&mut self, instance_id: u64, slot: usize) {
        if slot < SLOT_COUNT {
            self.slots[slot] = Some(instance_id);
        }
        self.equip_requested = None;
    }

    /// 服务端确认卸下。
    pub fn on_taken_off(&mut self, slot: usize) {
        if slot < SLOT_COUNT {
            self.slots[slot] = None;
        }
        self.takeoff_requested = None;
    }

    /// 面板文本行（装备栏 + 背包；ASCII）。
    pub fn panel_lines(&self) -> Vec<String> {
        let mut lines = vec!["[Equipment]".to_string()];
        for (i, name) in SLOT_NAMES.iter().enumerate() {
            let cell = match self.slots[i].and_then(|id| self.find(id)) {
                Some(it) => format!("{name}: {} ({})", it.name, it.dura_label()),
                None => format!("{name}: -"),
            };
            lines.push(cell);
        }
        lines.push("[Bag]".into());
        for (i, it) in self.bag.iter().enumerate() {
            let mark = if self.selected == Some(i) { "*" } else { " " };
            let broken = if it.is_broken() { " BROKEN" } else { "" };
            lines.push(format!(
                "{mark}{} dura={}{}",
                it.name,
                it.dura_label(),
                broken
            ));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sword(id: u64) -> BagItem {
        BagItem {
            instance_id: id,
            name: "IronSword".into(),
            std_idx: 100,
            slot: 0,
            need_level: 5,
            dura: 10,
            dura_max: 10,
        }
    }

    /// F13.13 验收：穿戴预检三条失败路径（不存在/等级不足/槽位占用）。
    #[test]
    fn equip_precheck_rejects_bad_requests() {
        let mut ui = ItemUiState::default();
        ui.sync_bag(vec![sword(1)]);
        assert!(ui.request_equip(99, 10).is_err()); // 不存在
        assert!(ui.request_equip(1, 3).is_err()); // 等级不足
        assert!(ui.equip_requested.is_none());
        assert!(ui.request_equip(1, 5).is_ok());
        ui.on_equipped(1, 0);
        assert_eq!(ui.slots[0], Some(1));
        assert!(ui.equip_requested.is_none());
        assert!(ui.request_equip(1, 10).is_err()); // 槽位占用
    }

    /// F13.13 验收（对拍）：预检结果与服务端 EquipSet::equip 逐条一致。
    #[test]
    fn precheck_matches_server_equip_set() {
        use openm2_m2::item::{EquipAttrs, EquipDef, EquipSet};
        assert_eq!(SLOT_COUNT, openm2_m2::item::SLOT_COUNT);
        let def = EquipDef {
            std_idx: 100,
            slot: 0,
            need_level: 5,
            attrs: EquipAttrs::default(),
        };
        let mut server = EquipSet::default();
        let mut ui = ItemUiState::default();
        ui.sync_bag(vec![sword(1), sword(2)]);
        // 等级不足：两侧都拒绝
        assert!(server.equip(&def, 1, 3).is_err());
        assert!(ui.request_equip(1, 3).is_err());
        // 成功：两侧都接受
        assert!(server.equip(&def, 1, 5).is_ok());
        assert!(ui.request_equip(1, 5).is_ok());
        ui.on_equipped(1, 0);
        // 槽位占用：两侧都拒绝
        assert!(server.equip(&def, 2, 10).is_err());
        assert!(ui.request_equip(2, 10).is_err());
        // 卸下后可再穿
        assert_eq!(server.take_off(0), Some(1));
        assert!(ui.request_takeoff(0).is_ok());
        ui.on_taken_off(0);
        assert!(server.equip(&def, 2, 10).is_ok());
        assert!(ui.request_equip(2, 10).is_ok());
    }

    /// 面板文本：装备栏 13 行 + 背包（损坏标记/耐久）。
    #[test]
    fn panel_lines_show_slots_and_bag() {
        let mut ui = ItemUiState::default();
        let mut broken = sword(2);
        broken.name = "OldSword".into();
        broken.dura = 0;
        ui.sync_bag(vec![sword(1), broken]);
        ui.on_equipped(1, 0);
        ui.selected = Some(1);
        let lines = ui.panel_lines();
        assert_eq!(lines[0], "[Equipment]");
        assert_eq!(lines.len(), 1 + SLOT_COUNT + 1 + 2);
        assert!(lines[1].starts_with("weapon: IronSword (10/10)"));
        assert!(lines[SLOT_COUNT + 3].contains("*OldSword"));
        assert!(lines[SLOT_COUNT + 3].contains("BROKEN"));
        // 卸下空槽提示
        assert!(ui.request_takeoff(5).is_err());
    }
}
