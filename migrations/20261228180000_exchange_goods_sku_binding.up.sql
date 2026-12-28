-- 积分兑换商品绑定具体商品与 SKU；存量未绑定行保持 NULL（legacy），不做猜测回填。
-- 遵循营销模块跨模块逻辑关联约定，不在 product/sku 上建跨模块外键。

ALTER TABLE exchange_goods
    ADD COLUMN product_id BIGINT,
    ADD COLUMN sku_id BIGINT;

ALTER TABLE exchange_goods
    ADD CONSTRAINT ck_exchange_goods_sku_binding CHECK (
        (sku_id IS NULL AND product_id IS NULL)
        OR (sku_id IS NOT NULL AND product_id IS NOT NULL)
    ) NOT VALID;

ALTER TABLE exchange_goods VALIDATE CONSTRAINT ck_exchange_goods_sku_binding;

-- 同一 SKU 最多一个启用（有效）的兑换商品；停用项不占名额，NULL 不受唯一索引约束。
CREATE UNIQUE INDEX uk_exchange_goods_active_sku
    ON exchange_goods (sku_id)
    WHERE sku_id IS NOT NULL AND status = 'enabled';

CREATE INDEX idx_exchange_goods_product
    ON exchange_goods (product_id)
    WHERE product_id IS NOT NULL;

ALTER TABLE exchange_order
    ADD COLUMN product_id BIGINT,
    ADD COLUMN sku_id BIGINT;

ALTER TABLE exchange_order
    ADD CONSTRAINT ck_exchange_order_sku_binding CHECK (
        (sku_id IS NULL AND product_id IS NULL)
        OR (sku_id IS NOT NULL AND product_id IS NOT NULL)
    ) NOT VALID;

ALTER TABLE exchange_order VALIDATE CONSTRAINT ck_exchange_order_sku_binding;

CREATE INDEX idx_exchange_order_sku
    ON exchange_order (sku_id, created_at DESC)
    WHERE sku_id IS NOT NULL;
