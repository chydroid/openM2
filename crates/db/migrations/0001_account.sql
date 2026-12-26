-- P1-T04 account 表 v1（详细规划 §5.2；ADR-0003 D2/D4）。
-- 密码哈希 argon2（pass_hash 为 PHC 字符串，自带 salt/参数，salt 列保留兼容语义）。
-- 时间戳统一 Unix 秒（UTC）；封禁到期 0=未封禁。
CREATE TABLE IF NOT EXISTS account (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    name            TEXT    NOT NULL UNIQUE,
    pass_hash       TEXT    NOT NULL,
    salt            TEXT    NOT NULL DEFAULT '',
    l2_password     TEXT    NOT NULL DEFAULT '',
    quiz1           TEXT    NOT NULL DEFAULT '',
    answer1         TEXT    NOT NULL DEFAULT '',
    quiz2           TEXT    NOT NULL DEFAULT '',
    answer2         TEXT    NOT NULL DEFAULT '',
    real_name_state INTEGER NOT NULL DEFAULT 0,
    anti_addiction  INTEGER NOT NULL DEFAULT 0,
    ban_until       INTEGER NOT NULL DEFAULT 0,
    must_change_pw  INTEGER NOT NULL DEFAULT 0,
    reg_ip          TEXT    NOT NULL DEFAULT '',
    reg_time        INTEGER NOT NULL DEFAULT 0,
    last_login_ip   TEXT    NOT NULL DEFAULT '',
    last_login_time INTEGER NOT NULL DEFAULT 0,
    error_count     INTEGER NOT NULL DEFAULT 0
);