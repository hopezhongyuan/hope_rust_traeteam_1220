-- 回退 D-10-01 约束放宽：旧约束无法表示「expired 且保留使用字段」，先清理这类行的使用字段（回退场景
-- 仅保留状态 expired，核销痕迹以退款记录为准）再恢复原约束。
UPDATE coupon_instance
SET used_order_no = NULL, used_at = NULL, updated_at = now()
WHERE status = 'expired'
  AND (used_order_no IS NOT NULL OR used_at IS NOT NULL);

ALTER TABLE coupon_instance DROP CONSTRAINT ck_coupon_instance_used;

ALTER TABLE coupon_instance ADD CONSTRAINT ck_coupon_instance_used CHECK (
    (status = 'used' AND used_order_no IS NOT NULL AND used_at IS NOT NULL)
    OR (status <> 'used' AND used_order_no IS NULL AND used_at IS NULL)
);
