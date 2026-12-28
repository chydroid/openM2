-- 0007_account_ext：5500 注册（2002）携带的扩展资料（生日/电话/密保问题2答案/推荐人），
-- 单独成表避免改动既有 account 表结构与 Account 查询映射。
CREATE TABLE IF NOT EXISTS account_ext (
    account_id  INTEGER PRIMARY KEY REFERENCES account(id) ON DELETE CASCADE,
    birthday    TEXT NOT NULL DEFAULT '',
    phone       TEXT NOT NULL DEFAULT '',
    quiz2_text  TEXT NOT NULL DEFAULT '',
    answer2_ext TEXT NOT NULL DEFAULT '',
    referrer    TEXT NOT NULL DEFAULT ''
);
