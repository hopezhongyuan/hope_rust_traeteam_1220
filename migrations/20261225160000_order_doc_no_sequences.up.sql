-- 03 订单模块单据号发号修正：HP（订单）/ AS（售后）/ RF（退款）改用 PostgreSQL 独立序列。
-- nextval 不受业务事务回滚影响：下单锁库失败、报价失败或售后/退款事务回滚时序号不回收，
-- 下一笔单据不会复用旧单号，避免 10 quote 按 quote:{order_no} 命中旧缓存。
-- 单号格式保持不变：HP+YYYYMMDD+8 位、AS+YYYYMMDD+6 位、RF+YYYYMMDD+6 位（Asia/Shanghai 日期）。
-- order_doc_seq 表保留为历史计数器（不再写入），用于回退与序列起点初始化。

CREATE SEQUENCE order_no_seq AS BIGINT START WITH 1;
CREATE SEQUENCE after_sale_no_seq AS BIGINT START WITH 1;
CREATE SEQUENCE refund_no_seq AS BIGINT START WITH 1;

-- 以既有计数器与已落库单号的最大序号为起点，避免同日与历史单号重复。
DO $$
DECLARE
    v_max BIGINT;
BEGIN
    SELECT GREATEST(
        COALESCE((SELECT MAX(last_seq) FROM order_doc_seq WHERE prefix = 'HP'), 0),
        COALESCE((SELECT MAX(substring(order_no FROM 11)::bigint) FROM orders), 0)
    ) INTO v_max;
    PERFORM setval('order_no_seq', GREATEST(v_max, 1), v_max > 0);

    SELECT GREATEST(
        COALESCE((SELECT MAX(last_seq) FROM order_doc_seq WHERE prefix = 'AS'), 0),
        COALESCE((SELECT MAX(substring(after_sale_no FROM 11)::bigint) FROM after_sale), 0)
    ) INTO v_max;
    PERFORM setval('after_sale_no_seq', GREATEST(v_max, 1), v_max > 0);

    SELECT GREATEST(
        COALESCE((SELECT MAX(last_seq) FROM order_doc_seq WHERE prefix = 'RF'), 0),
        COALESCE((SELECT MAX(substring(refund_no FROM 11)::bigint) FROM refund
                  WHERE refund_no ~ '^RF[0-9]{14}$'), 0)
    ) INTO v_max;
    PERFORM setval('refund_no_seq', GREATEST(v_max, 1), v_max > 0);
END
$$;
