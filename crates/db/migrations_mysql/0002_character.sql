-- P3-T01 MySQL 方言：character 表（与 sqlite/0002 同构）。
-- CHARACTER 是 MySQL 保留字 → 反引号（SQLite 亦兼容）。
-- 部分唯一索引（WHERE deleted_at=0）MySQL 不支持 → 生成列 alive_name：
-- 存活=名字、已删=NULL；MySQL 唯一索引允许多个 NULL，语义等价。
CREATE TABLE IF NOT EXISTS `character` (
    id          BIGINT      NOT NULL AUTO_INCREMENT PRIMARY KEY,
    account_id  BIGINT      NOT NULL,
    name        VARCHAR(64) NOT NULL,
    job         BIGINT      NOT NULL DEFAULT 0,
    sex         BIGINT      NOT NULL DEFAULT 0,
    hair        BIGINT      NOT NULL DEFAULT 0,
    level       BIGINT      NOT NULL DEFAULT 1,
    map         VARCHAR(64) NOT NULL DEFAULT '0',
    x           BIGINT      NOT NULL DEFAULT 0,
    y           BIGINT      NOT NULL DEFAULT 0,
    hp          BIGINT      NOT NULL DEFAULT 15,
    mp          BIGINT      NOT NULL DEFAULT 15,
    exp         BIGINT      NOT NULL DEFAULT 0,
    create_time BIGINT      NOT NULL DEFAULT 0,
    last_online BIGINT      NOT NULL DEFAULT 0,
    deleted_at  BIGINT      NOT NULL DEFAULT 0,
    alive_name  VARCHAR(64) GENERATED ALWAYS AS (CASE WHEN deleted_at = 0 THEN name ELSE NULL END) STORED,
    CONSTRAINT fk_character_account FOREIGN KEY (account_id) REFERENCES account(id),
    UNIQUE KEY idx_character_name_alive (alive_name),
    KEY idx_character_account (account_id, deleted_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin;