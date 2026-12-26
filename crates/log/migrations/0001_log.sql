-- 0001_log（P3-T04，F8.2）：结构化日志记录。
-- 分类：login/trade/chat/item/gold/other；检索字段 account/char/map/conn_id（F8.7）。
CREATE TABLE IF NOT EXISTS log_record (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    ts        INTEGER NOT NULL,
    category  TEXT    NOT NULL,
    level     TEXT    NOT NULL DEFAULT 'info',
    account   TEXT    NOT NULL DEFAULT '',
    char      TEXT    NOT NULL DEFAULT '',
    map       TEXT    NOT NULL DEFAULT '',
    conn_id   INTEGER NOT NULL DEFAULT 0,
    message   TEXT    NOT NULL DEFAULT '',
    extra     TEXT    NOT NULL DEFAULT '{}'
);
CREATE INDEX IF NOT EXISTS idx_log_cat_ts  ON log_record (category, ts);
CREATE INDEX IF NOT EXISTS idx_log_acc_ts  ON log_record (account, ts);
CREATE INDEX IF NOT EXISTS idx_log_char_ts ON log_record (char, ts);