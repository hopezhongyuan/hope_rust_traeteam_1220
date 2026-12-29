-- no-transaction
CREATE INDEX CONCURRENTLY idx_orders_user_id_desc ON orders (user_id, id DESC);
