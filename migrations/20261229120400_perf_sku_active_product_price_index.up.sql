-- no-transaction
CREATE INDEX CONCURRENTLY idx_sku_active_product_price ON sku (product_id, price_cents) WHERE deleted_at IS NULL AND price_cents IS NOT NULL;
