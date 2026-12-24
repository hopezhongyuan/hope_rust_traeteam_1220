-- 回退 08 库存模块全部表（按外键逆序删除）。
DROP TABLE IF EXISTS stocktake_draft_sku;
DROP TABLE IF EXISTS stocktake_item;
DROP TABLE IF EXISTS stocktake_order;
DROP TABLE IF EXISTS stock_out_item;
DROP TABLE IF EXISTS stock_out_order;
DROP TABLE IF EXISTS stock_in_item;
DROP TABLE IF EXISTS stock_in_order;
DROP TABLE IF EXISTS inventory_doc_seq;
DROP TABLE IF EXISTS inventory_ledger;
DROP TABLE IF EXISTS inventory_balance;
