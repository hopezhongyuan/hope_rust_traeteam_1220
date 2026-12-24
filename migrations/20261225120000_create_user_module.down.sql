-- 02 用户模块回退：按外键/触发器依赖逆序删除表、函数与序列。
DROP TRIGGER IF EXISTS trg_balance_ledger_no_truncate ON balance_ledger;
DROP TRIGGER IF EXISTS trg_balance_ledger_append_only ON balance_ledger;
DROP TRIGGER IF EXISTS trg_point_ledger_no_truncate ON point_ledger;
DROP TRIGGER IF EXISTS trg_point_ledger_append_only ON point_ledger;
DROP TABLE IF EXISTS balance_ledger_archive;
DROP TABLE IF EXISTS point_ledger_archive;
DROP TABLE IF EXISTS wechat_code_usage;
DROP TABLE IF EXISTS user_session;
DROP TABLE IF EXISTS user_status_log;
DROP TABLE IF EXISTS balance_ledger;
DROP TABLE IF EXISTS balance_account;
DROP TABLE IF EXISTS point_ledger;
DROP TABLE IF EXISTS point_account;
DROP TABLE IF EXISTS user_identity;
DROP TABLE IF EXISTS "user";
DROP TABLE IF EXISTS user_level;
DROP FUNCTION IF EXISTS ledger_append_only();
DROP SEQUENCE IF EXISTS user_no_seq;
