-- P5-T04/T05 社交表 v1（F7.13，详细规划 §5.2；ADR-0003）。
-- 名字均小写规范化（与 m2 guild/social key() 对齐）。
-- guild：行会主表；guild_member：成员（一人一会，char_name 唯一）；
-- guild_ware：仓库按 std_idx 聚合；castle：城堡（首版一城）；
-- friend：好友/黑名单（kind 0=好友 1=黑名单）；master_apprentice：师徒（一徒一师）。
CREATE TABLE IF NOT EXISTS guild (
    name        TEXT PRIMARY KEY,
    master      TEXT NOT NULL,
    notice      TEXT NOT NULL DEFAULT '',
    gold        INTEGER NOT NULL DEFAULT 0,
    create_time INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS guild_member (
    guild_name  TEXT NOT NULL,
    char_name   TEXT NOT NULL,
    member_rank INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_guild_member_char
    ON guild_member(char_name);
CREATE INDEX IF NOT EXISTS idx_guild_member_guild
    ON guild_member(guild_name);
CREATE TABLE IF NOT EXISTS guild_ware (
    guild_name TEXT NOT NULL,
    std_idx    INTEGER NOT NULL,
    count      INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (guild_name, std_idx)
);
CREATE TABLE IF NOT EXISTS castle (
    name             TEXT PRIMARY KEY,
    owner            TEXT NOT NULL DEFAULT '',
    gold             INTEGER NOT NULL DEFAULT 0,
    war_state        INTEGER NOT NULL DEFAULT 0,
    war_guild        TEXT NOT NULL DEFAULT '',
    war_tick         INTEGER NOT NULL DEFAULT 0,
    residence        INTEGER NOT NULL DEFAULT 0,
    last_income_tick INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS friend (
    who    TEXT NOT NULL,
    target TEXT NOT NULL,
    kind   INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (who, target, kind)
);
CREATE TABLE IF NOT EXISTS master_apprentice (
    apprentice TEXT PRIMARY KEY,
    master     TEXT NOT NULL,
    graduated  INTEGER NOT NULL DEFAULT 0,
    bind_time  INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_master_apprentice_master
    ON master_apprentice(master);