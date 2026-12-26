-- P2-T05 静态定义表 v1（F7.11，MySQL 方言；与 migrations/0004 对齐）。
CREATE TABLE IF NOT EXISTS std_items (
    std_idx   INT PRIMARY KEY,
    name      VARCHAR(191) NOT NULL,
    weight    INT NOT NULL DEFAULT 0,
    dura_max  INT NOT NULL DEFAULT 0,
    stackable TINYINT NOT NULL DEFAULT 0,
    overlap   INT NOT NULL DEFAULT 1
);
CREATE TABLE IF NOT EXISTS std_monsters (
    std_idx    INT PRIMARY KEY,
    name       VARCHAR(191) NOT NULL,
    level      INT NOT NULL DEFAULT 1,
    hp         INT NOT NULL DEFAULT 10,
    exp        BIGINT NOT NULL DEFAULT 0,
    aggressive TINYINT NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS std_magic (
    std_idx    INT PRIMARY KEY,
    name       VARCHAR(191) NOT NULL,
    job        INT NOT NULL DEFAULT 0,
    need_level INT NOT NULL DEFAULT 1,
    mp_cost    INT NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS std_maps (
    name   VARCHAR(191) PRIMARY KEY,
    width  INT NOT NULL DEFAULT 0,
    height INT NOT NULL DEFAULT 0,
    dark   TINYINT NOT NULL DEFAULT 0
);