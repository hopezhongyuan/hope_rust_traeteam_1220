-- 回退操作日志 (created_at, id) 复合排序索引 idx_log_created_id（首批回滚以代码回退为主，无需删除本索引）。
DROP INDEX IF EXISTS idx_log_created_id;
