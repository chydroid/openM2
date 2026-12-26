-- P2-T05 静态定义表 v1（F7.11，详细规划 §5.2；ADR-0003）。
-- 对齐 StdItems.DB/Monster.DB/Magic.DB/MapInfo 语义（净室：仅结构，不含原版数据）。
-- std_idx 为 DBC 行索引（1-based，0 保留）；导入工具 convert-dbc 转换后 upsert。
CREATE TABLE IF NOT EXISTS std_items (
    std_idx   INTEGER PRIMARY KEY,
    name      TEXT    NOT NULL,
    weight    INTEGER NOT NULL DEFAULT 0,
    dura_max  INTEGER NOT NULL DEFAULT 0,
    stackable INTEGER NOT NULL DEFAULT 0,
    overlap   INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE IF NOT EXISTS std_monsters (
    std_idx   INTEGER PRIMARY KEY,
    name      TEXT    NOT NULL,
    level     INTEGER NOT NULL DEFAULT 1,
    hp        INTEGER NOT NULL DEFAULT 10,
    exp       INTEGER NOT NULL DEFAULT 0,
    aggressive INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS std_magic (
    std_idx    INTEGER PRIMARY KEY,
    name       TEXT    NOT NULL,
    job        INTEGER NOT NULL DEFAULT 0,
    need_level INTEGER NOT NULL DEFAULT 1,
    mp_cost    INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS std_maps (
    name   TEXT PRIMARY KEY,
    width  INTEGER NOT NULL DEFAULT 0,
    height INTEGER NOT NULL DEFAULT 0,
    dark   INTEGER NOT NULL DEFAULT 0
);