-- no-transaction
CREATE INDEX CONCURRENTLY idx_inventory_ledger_sku_created_id ON inventory_ledger (sku_id, created_at DESC, id DESC);
