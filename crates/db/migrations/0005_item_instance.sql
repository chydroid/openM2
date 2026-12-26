-- P5-T03 item_instance 表 v1（F7.12，详细规划 §5.2；ADR-0003）。
-- slot：角色物品位序号（>=0；装备位/背包位统一编号，范围语义由 m2 层定义）。(char_id, slot) 唯一。
-- extra：极品属性 JSON（serde_json::Value，默认 '{}'）；bound 绑定；enhance 强化等级。
CREATE TABLE IF NOT EXISTS item_instance (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    char_id   INTEGER NOT NULL,
    slot      INTEGER NOT NULL,
    std_idx   INTEGER NOT NULL,
    dura      INTEGER NOT NULL DEFAULT 0,
    dura_max  INTEGER NOT NULL DEFAULT 0,
    count     INTEGER NOT NULL DEFAULT 1,
    extra     TEXT    NOT NULL DEFAULT '{}',
    bound     INTEGER NOT NULL DEFAULT 0,
    enhance   INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_item_instance_char_slot
    ON item_instance(char_id, slot);
CREATE INDEX IF NOT EXISTS idx_item_instance_std
    ON item_instance(std_idx);