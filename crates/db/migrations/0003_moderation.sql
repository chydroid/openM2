-- 0003_moderation（P3-T02，F7.9/F7.10）：角色禁言到期时间（Unix 秒，0=未禁言）。
-- 账号封禁复用 account.ban_until（0001）；角色级封禁/禁言由本列 + 拒绝列表承担。
ALTER TABLE character ADD COLUMN mute_until INTEGER NOT NULL DEFAULT 0;