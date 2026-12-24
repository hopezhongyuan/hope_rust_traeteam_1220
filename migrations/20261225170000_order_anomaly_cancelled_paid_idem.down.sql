-- 回退：仅删除幂等唯一索引；迁移时置空的历史重复记录 transaction_id 不回填（detail JSON 仍保留原交易号）。
DROP INDEX IF EXISTS uk_order_anomaly_cancelled_paid_txn;
