-- 回退积分兑换商品 SKU 绑定：移除绑定快照列、约束与索引，保留原 exchange_goods / exchange_order 行。
-- 注意：回退会丢弃绑定关系与兑换单 SKU 快照（point_ledger / inventory_ledger 仍以单号可追溯）。

DROP INDEX IF EXISTS idx_exchange_order_sku;
DROP INDEX IF EXISTS idx_exchange_goods_product;
DROP INDEX IF EXISTS uk_exchange_goods_active_sku;

ALTER TABLE exchange_order
    DROP CONSTRAINT IF EXISTS ck_exchange_order_sku_binding;

ALTER TABLE exchange_goods
    DROP CONSTRAINT IF EXISTS ck_exchange_goods_sku_binding;

ALTER TABLE exchange_order
    DROP COLUMN IF EXISTS sku_id,
    DROP COLUMN IF EXISTS product_id;

ALTER TABLE exchange_goods
    DROP COLUMN IF EXISTS sku_id,
    DROP COLUMN IF EXISTS product_id;
