-- P5-T04/T05 社交表 v1（F7.13，MySQL 方言；与 migrations/0006 对齐）。
CREATE TABLE IF NOT EXISTS guild (
    name        VARCHAR(191) PRIMARY KEY,
    master      VARCHAR(191) NOT NULL,
    notice      TEXT NOT NULL,
    gold        BIGINT NOT NULL DEFAULT 0,
    create_time BIGINT NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS guild_member (
    guild_name  VARCHAR(191) NOT NULL,
    char_name   VARCHAR(191) NOT NULL,
    member_rank INT NOT NULL DEFAULT 0,
    UNIQUE KEY idx_guild_member_char (char_name),
    KEY idx_guild_member_guild (guild_name)
);
CREATE TABLE IF NOT EXISTS guild_ware (
    guild_name VARCHAR(191) NOT NULL,
    std_idx    INT NOT NULL,
    count      BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (guild_name, std_idx)
);
CREATE TABLE IF NOT EXISTS castle (
    name             VARCHAR(191) PRIMARY KEY,
    owner            VARCHAR(191) NOT NULL DEFAULT '',
    gold             BIGINT NOT NULL DEFAULT 0,
    war_state        INT NOT NULL DEFAULT 0,
    war_guild        VARCHAR(191) NOT NULL DEFAULT '',
    war_tick         BIGINT NOT NULL DEFAULT 0,
    residence        BIGINT NOT NULL DEFAULT 0,
    last_income_tick BIGINT NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS friend (
    who    VARCHAR(191) NOT NULL,
    target VARCHAR(191) NOT NULL,
    kind   INT NOT NULL DEFAULT 0,
    PRIMARY KEY (who, target, kind)
);
CREATE TABLE IF NOT EXISTS master_apprentice (
    apprentice VARCHAR(191) PRIMARY KEY,
    master     VARCHAR(191) NOT NULL,
    graduated  TINYINT NOT NULL DEFAULT 0,
    bind_time  BIGINT NOT NULL DEFAULT 0,
    KEY idx_master_apprentice_master (master)
);