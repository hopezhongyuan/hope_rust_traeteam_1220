-- 回退 11 购物车与商品级限购迁移：按依赖逆序删除新表并移除商品限购字段。
DROP TABLE IF EXISTS cart_clear_log;
DROP TABLE IF EXISTS cart_merge_batch;
DROP TABLE IF EXISTS cart_item;

ALTER TABLE product DROP CONSTRAINT IF EXISTS ck_product_purchase_limit;
ALTER TABLE product DROP COLUMN IF EXISTS purchase_limit;
