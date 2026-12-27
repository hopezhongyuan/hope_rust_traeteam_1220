-- 11 购物车与商品级限购：
-- 1. product.purchase_limit：商品级每人累计已支付件数上限，0 表示不限。
-- 2. cart_item：服务端购物车（用户 + SKU 唯一），qty 1..99，selected 默认勾选。
-- 3. cart_merge_batch：登录合并按 (user_id, batch_id) 幂等并保存首次返回快照。
-- 4. cart_clear_log：订单创建成功后按 order_no 幂等清理已结算购物车项。

ALTER TABLE product
    ADD COLUMN purchase_limit INT NOT NULL DEFAULT 0;

ALTER TABLE product
    ADD CONSTRAINT ck_product_purchase_limit CHECK (purchase_limit >= 0 AND purchase_limit <= 9999);

CREATE TABLE cart_item (
    id BIGSERIAL PRIMARY KEY,
    user_id BIGINT NOT NULL,
    sku_id BIGINT NOT NULL,
    qty INT NOT NULL,
    selected BOOLEAN NOT NULL DEFAULT true,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_cart_user_sku UNIQUE (user_id, sku_id),
    CONSTRAINT ck_cart_qty CHECK (qty >= 1 AND qty <= 99)
);

CREATE INDEX idx_cart_user_updated ON cart_item (user_id, updated_at DESC, id DESC);

CREATE TABLE cart_merge_batch (
    id BIGSERIAL PRIMARY KEY,
    user_id BIGINT NOT NULL,
    batch_id VARCHAR(64) NOT NULL,
    result JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_cart_merge_user_batch UNIQUE (user_id, batch_id)
);

CREATE INDEX idx_cart_merge_user_created ON cart_merge_batch (user_id, created_at DESC);

CREATE TABLE cart_clear_log (
    order_no VARCHAR(32) PRIMARY KEY,
    user_id BIGINT NOT NULL,
    removed_count INT NOT NULL DEFAULT 0 CHECK (removed_count >= 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
