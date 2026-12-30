-- no-transaction
CREATE INDEX CONCURRENTLY idx_inventory_ledger_created_id ON inventory_ledger (created_at DESC, id DESC);
