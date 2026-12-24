-- 09 设置模块回退：按外键依赖逆序删除，并移除只追加触发器函数。
DROP TRIGGER IF EXISTS trg_operation_log_no_truncate ON operation_log;
DROP TRIGGER IF EXISTS trg_operation_log_append_only ON operation_log;
DROP TABLE IF EXISTS operation_log;
DROP FUNCTION IF EXISTS operation_log_append_only();
DROP TABLE IF EXISTS admin_session;
DROP TABLE IF EXISTS admin_user;
DROP TABLE IF EXISTS role_permission;
DROP TABLE IF EXISTS permission;
DROP TABLE IF EXISTS role;
