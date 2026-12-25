-- D-10-01：券已核销后订单退款时，若券已过期，需把券置为 expired 并保留 used_order_no/used_at 作为
-- 使用痕迹（审计可追溯）。原约束 ck_coupon_instance_used 要求非 used 必须清空使用字段，导致退款整笔失败。
-- 放宽为：used 必有使用字段；expired 允许保留使用字段（未使用即过期时两字段仍为空）；unused/voided 必须为空。
ALTER TABLE coupon_instance DROP CONSTRAINT ck_coupon_instance_used;

ALTER TABLE coupon_instance ADD CONSTRAINT ck_coupon_instance_used CHECK (
    (status = 'used' AND used_order_no IS NOT NULL AND used_at IS NOT NULL)
    OR (
        status = 'expired'
        AND (
            (used_order_no IS NULL AND used_at IS NULL)
            OR (used_order_no IS NOT NULL AND used_at IS NOT NULL)
        )
    )
    OR (status IN ('unused', 'voided') AND used_order_no IS NULL AND used_at IS NULL)
);
