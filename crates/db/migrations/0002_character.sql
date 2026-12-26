-- P2-T05 character 表 v1（详细规划 §5.2；ADR-0003）。
-- 软删除：deleted_at=0 为存活；名字唯一约束仅对存活角色（部分索引）。
-- 坐标/地图为出生点与最后下线位置；时间戳 Unix 秒（UTC）。
CREATE TABLE IF NOT EXISTS character (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id  INTEGER NOT NULL REFERENCES account(id),
    name        TEXT    NOT NULL,
    job         INTEGER NOT NULL DEFAULT 0,
    sex         INTEGER NOT NULL DEFAULT 0,
    hair        INTEGER NOT NULL DEFAULT 0,
    level       INTEGER NOT NULL DEFAULT 1,
    map         TEXT    NOT NULL DEFAULT '0',
    x           INTEGER NOT NULL DEFAULT 0,
    y           INTEGER NOT NULL DEFAULT 0,
    hp          INTEGER NOT NULL DEFAULT 15,
    mp          INTEGER NOT NULL DEFAULT 15,
    exp         INTEGER NOT NULL DEFAULT 0,
    create_time INTEGER NOT NULL DEFAULT 0,
    last_online INTEGER NOT NULL DEFAULT 0,
    deleted_at  INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_character_name_alive
    ON character(name) WHERE deleted_at = 0;
CREATE INDEX IF NOT EXISTS idx_character_account
    ON character(account_id, deleted_at);