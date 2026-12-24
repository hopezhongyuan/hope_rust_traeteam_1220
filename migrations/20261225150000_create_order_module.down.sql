-- 03 订单模块回退：按外键逆序删除表、触发器与函数，可重复 up → down → up。
DROP TRIGGER IF EXISTS trg_order_log_no_truncate ON order_log;
DROP TRIGGER IF EXISTS trg_order_log_append_only ON order_log;
DROP FUNCTION IF EXISTS order_log_append_only();

DROP TABLE IF EXISTS order_anomaly;
DROP TABLE IF EXISTS order_log;
DROP TABLE IF EXISTS shipment;
DROP TABLE IF EXISTS refund;
DROP TABLE IF EXISTS after_sale_item;
DROP TABLE IF EXISTS after_sale;
DROP TABLE IF EXISTS payment;
DROP TABLE IF EXISTS order_address;
DROP TABLE IF EXISTS order_item;
DROP TABLE IF EXISTS orders;
DROP TABLE IF EXISTS user_address;
DROP TABLE IF EXISTS order_doc_seq;
