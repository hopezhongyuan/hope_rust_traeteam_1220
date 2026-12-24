-- 回退：先将历史计数器同步到已落库单号的最大序号，避免旧版本同事务发号与序列已发出的单号冲突，
-- 再删除独立发号序列；order_doc_seq 表保留，旧版本发号逻辑可继续使用。
WITH hp AS (
    SELECT to_date(substring(order_no FROM 3 FOR 8), 'YYYYMMDD') AS seq_date,
           MAX(substring(order_no FROM 11)::bigint) AS max_seq
    FROM orders
    GROUP BY 1
)
INSERT INTO order_doc_seq (prefix, seq_date, last_seq)
SELECT 'HP', seq_date, max_seq::int FROM hp WHERE max_seq >= 1
ON CONFLICT (prefix, seq_date) DO UPDATE
SET last_seq = GREATEST(order_doc_seq.last_seq, EXCLUDED.last_seq);

WITH a_s AS (
    SELECT to_date(substring(after_sale_no FROM 3 FOR 8), 'YYYYMMDD') AS seq_date,
           MAX(substring(after_sale_no FROM 11)::bigint) AS max_seq
    FROM after_sale
    GROUP BY 1
)
INSERT INTO order_doc_seq (prefix, seq_date, last_seq)
SELECT 'AS', seq_date, max_seq::int FROM a_s WHERE max_seq >= 1
ON CONFLICT (prefix, seq_date) DO UPDATE
SET last_seq = GREATEST(order_doc_seq.last_seq, EXCLUDED.last_seq);

WITH rf AS (
    SELECT to_date(substring(refund_no FROM 3 FOR 8), 'YYYYMMDD') AS seq_date,
           MAX(substring(refund_no FROM 11)::bigint) AS max_seq
    FROM refund
    WHERE refund_no ~ '^RF[0-9]{14}$'
    GROUP BY 1
)
INSERT INTO order_doc_seq (prefix, seq_date, last_seq)
SELECT 'RF', seq_date, max_seq::int FROM rf WHERE max_seq >= 1
ON CONFLICT (prefix, seq_date) DO UPDATE
SET last_seq = GREATEST(order_doc_seq.last_seq, EXCLUDED.last_seq);

DROP SEQUENCE IF EXISTS refund_no_seq;
DROP SEQUENCE IF EXISTS after_sale_no_seq;
DROP SEQUENCE IF EXISTS order_no_seq;
