-- P5-T03 item_instance 表 v1（F7.12，MySQL 方言；与 migrations/0005 对齐）。
CREATE TABLE IF NOT EXISTS item_instance (
    id        BIGINT PRIMARY KEY AUTO_INCREMENT,
    char_id   BIGINT NOT NULL,
    slot      INT NOT NULL,
    std_idx   INT NOT NULL,
    dura      INT NOT NULL DEFAULT 0,
    dura_max  INT NOT NULL DEFAULT 0,
    count     BIGINT NOT NULL DEFAULT 1,
    extra     TEXT NOT NULL,
    bound     TINYINT NOT NULL DEFAULT 0,
    enhance   INT NOT NULL DEFAULT 0,
    UNIQUE KEY idx_item_instance_char_slot (char_id, slot),
    KEY idx_item_instance_std (std_idx)
);