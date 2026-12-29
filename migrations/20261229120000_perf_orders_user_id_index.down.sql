-- 回退订单用户维度分页索引 idx_orders_user_id_desc（首批回滚以代码回退为主，无需删除本索引）。
DROP INDEX IF EXISTS idx_orders_user_id_desc;
