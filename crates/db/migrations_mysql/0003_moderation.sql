-- P3-T01 MySQL 方言：0003_moderation（与 sqlite/0003 同构）。
ALTER TABLE `character` ADD COLUMN mute_until BIGINT NOT NULL DEFAULT 0;