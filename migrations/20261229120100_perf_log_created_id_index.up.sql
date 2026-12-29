-- no-transaction
CREATE INDEX CONCURRENTLY idx_log_created_id ON operation_log (created_at DESC, id DESC);
