-- 04 分销员模块回退：按外键逆序删除触发器、函数、表与序列，可重复 up → down → up。
DROP TRIGGER IF EXISTS trg_bind_log_no_truncate ON bind_log;
DROP TRIGGER IF EXISTS trg_bind_log_append_only ON bind_log;
DROP TRIGGER IF EXISTS trg_withdraw_log_no_truncate ON withdraw_log;
DROP TRIGGER IF EXISTS trg_withdraw_log_append_only ON withdraw_log;
DROP FUNCTION IF EXISTS distribution_log_append_only();

DROP TABLE IF EXISTS bind_log;
DROP TABLE IF EXISTS withdraw_log;
DROP TABLE IF EXISTS withdraw_order;
DROP TABLE IF EXISTS commission_offset;
DROP TABLE IF EXISTS commission_reversal;
DROP TABLE IF EXISTS commission_ledger;
DROP TABLE IF EXISTS settlement;
DROP TABLE IF EXISTS commission_snapshot;

DROP TRIGGER IF EXISTS trg_relation_no_self ON distributor_relation;
DROP FUNCTION IF EXISTS distributor_relation_no_self();
DROP TABLE IF EXISTS distributor_relation;
DROP TABLE IF EXISTS product_commission_rule;
DROP TABLE IF EXISTS distributor;

DROP SEQUENCE IF EXISTS dist_code_seq;
DROP SEQUENCE IF EXISTS withdraw_no_seq;
