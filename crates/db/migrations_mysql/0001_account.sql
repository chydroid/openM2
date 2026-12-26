-- P3-T01 MySQL 方言：account 表（与 sqlite/0001 同构；ADR-0003）。
-- 整数统一 BIGINT（与 Rust i64 对齐）；字符串 VARCHAR 定长上限；utf8mb4_bin 保名字大小写敏感。
CREATE TABLE IF NOT EXISTS account (
    id              BIGINT       NOT NULL AUTO_INCREMENT PRIMARY KEY,
    name            VARCHAR(64)  NOT NULL UNIQUE,
    pass_hash       VARCHAR(255) NOT NULL,
    salt            VARCHAR(255) NOT NULL DEFAULT '',
    l2_password     VARCHAR(255) NOT NULL DEFAULT '',
    quiz1           VARCHAR(255) NOT NULL DEFAULT '',
    answer1         VARCHAR(255) NOT NULL DEFAULT '',
    quiz2           VARCHAR(255) NOT NULL DEFAULT '',
    answer2         VARCHAR(255) NOT NULL DEFAULT '',
    real_name_state BIGINT       NOT NULL DEFAULT 0,
    anti_addiction  BIGINT       NOT NULL DEFAULT 0,
    ban_until       BIGINT       NOT NULL DEFAULT 0,
    must_change_pw  BIGINT       NOT NULL DEFAULT 0,
    reg_ip          VARCHAR(64)  NOT NULL DEFAULT '',
    reg_time        BIGINT       NOT NULL DEFAULT 0,
    last_login_ip   VARCHAR(64)  NOT NULL DEFAULT '',
    last_login_time BIGINT       NOT NULL DEFAULT 0,
    error_count     BIGINT       NOT NULL DEFAULT 0
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin;