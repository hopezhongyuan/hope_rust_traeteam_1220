-- 03 已取消订单支付回调异常退款幂等：同一 transaction_id 只允许一条 cancelled_order_paid 异常记录。
-- 旧版本缺陷可能已遗留同一交易号的多条 cancelled_order_paid 异常：保留最早一条的 transaction_id 作为幂等键，
-- 其余重复记录的 transaction_id 置空（detail JSON 内仍保留原交易号），不删除审计记录。
WITH ranked AS (
    SELECT id,
           row_number() OVER (PARTITION BY transaction_id ORDER BY id ASC) AS rn
    FROM order_anomaly
    WHERE type = 'cancelled_order_paid' AND transaction_id IS NOT NULL
)
UPDATE order_anomaly anomaly
SET transaction_id = NULL
FROM ranked
WHERE anomaly.id = ranked.id AND ranked.rn > 1;

CREATE UNIQUE INDEX uk_order_anomaly_cancelled_paid_txn
    ON order_anomaly (transaction_id)
    WHERE type = 'cancelled_order_paid' AND transaction_id IS NOT NULL;
