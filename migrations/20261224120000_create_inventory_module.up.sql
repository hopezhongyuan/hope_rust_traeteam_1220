-- 08 库存模块：单仓库存余额、只追加流水、入库/出库/盘点单及明细、盘点草稿锁表。
-- 依赖 01 商品模块的 sku 表（sku_id 语义来源），但不在 08 表中设置跨模块外键，保持模块边界清晰。
-- 约束：on_hand >= 0、locked >= 0 且 locked <= on_hand、幂等键唯一、单据号唯一。

CREATE TABLE inventory_balance (
    sku_id BIGINT NOT NULL,
    on_hand INT NOT NULL DEFAULT 0,
    locked INT NOT NULL DEFAULT 0,
    version INT NOT NULL DEFAULT 0,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT pk_inventory_balance PRIMARY KEY (sku_id),
    CONSTRAINT ck_inventory_on_hand CHECK (on_hand >= 0),
    CONSTRAINT ck_inventory_locked CHECK (locked >= 0 AND locked <= on_hand)
);

CREATE TABLE inventory_ledger (
    id BIGSERIAL PRIMARY KEY,
    sku_id BIGINT NOT NULL,
    biz_type VARCHAR(16) NOT NULL CHECK (biz_type IN ('in', 'out', 'gain', 'loss', 'lock', 'unlock', 'deduct', 'initial')),
    change_qty INT NOT NULL,
    on_hand_before INT NOT NULL CHECK (on_hand_before >= 0),
    on_hand_after INT NOT NULL CHECK (on_hand_after >= 0),
    locked_before INT NOT NULL CHECK (locked_before >= 0),
    locked_after INT NOT NULL CHECK (locked_after >= 0),
    doc_type VARCHAR(16) NOT NULL,
    doc_no VARCHAR(32) NOT NULL,
    idempotency_key VARCHAR(80) NOT NULL,
    operator_id BIGINT,
    operator_name VARCHAR(32) NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_inventory_ledger_idem UNIQUE (idempotency_key),
    CONSTRAINT ck_inventory_ledger_before CHECK (locked_before <= on_hand_before),
    CONSTRAINT ck_inventory_ledger_after CHECK (locked_after <= on_hand_after)
);

CREATE INDEX idx_ledger_sku_created ON inventory_ledger (sku_id, id DESC);
CREATE INDEX idx_ledger_doc ON inventory_ledger (doc_no);
CREATE INDEX idx_ledger_created ON inventory_ledger (created_at DESC);

-- 单据号当日序号计数器：保证同日序号连续且不复用（草稿被清理后也不复用）。
CREATE TABLE inventory_doc_seq (
    prefix VARCHAR(8) NOT NULL,
    seq_date DATE NOT NULL,
    last_seq INT NOT NULL CHECK (last_seq > 0),
    CONSTRAINT pk_inventory_doc_seq PRIMARY KEY (prefix, seq_date)
);

CREATE TABLE stock_in_order (
    id BIGSERIAL PRIMARY KEY,
    doc_no VARCHAR(32) NOT NULL,
    status VARCHAR(16) NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'submitted')),
    source_type VARCHAR(16) NOT NULL DEFAULT 'manual' CHECK (source_type IN ('initial', 'manual')),
    source_id BIGINT,
    remark VARCHAR(255),
    item_count INT NOT NULL DEFAULT 0,
    total_qty INT NOT NULL DEFAULT 0 CHECK (total_qty >= 0),
    created_by BIGINT NOT NULL,
    submitted_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_in_doc_no UNIQUE (doc_no),
    CONSTRAINT ck_in_source CHECK (
        (source_type = 'initial' AND source_id IS NOT NULL)
        OR (source_type = 'manual' AND source_id IS NULL)
    )
);

-- 每商品最多 1 张 source_type = initial 的初始入库单。
CREATE UNIQUE INDEX uk_stock_in_initial_source ON stock_in_order (source_id) WHERE source_type = 'initial';
CREATE INDEX idx_stock_in_created ON stock_in_order (created_at DESC);

CREATE TABLE stock_in_item (
    id BIGSERIAL PRIMARY KEY,
    order_id BIGINT NOT NULL REFERENCES stock_in_order(id) ON DELETE CASCADE,
    sku_id BIGINT NOT NULL,
    qty INT NOT NULL CHECK (qty > 0),
    remark VARCHAR(255),
    CONSTRAINT uk_in_item_order_sku UNIQUE (order_id, sku_id)
);

CREATE INDEX idx_in_item_order ON stock_in_item (order_id);

CREATE TABLE stock_out_order (
    id BIGSERIAL PRIMARY KEY,
    doc_no VARCHAR(32) NOT NULL,
    status VARCHAR(16) NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'submitted')),
    reason VARCHAR(16) NOT NULL CHECK (reason IN ('other', 'sample', 'damage', 'internal_use')),
    remark VARCHAR(255),
    item_count INT NOT NULL DEFAULT 0,
    total_qty INT NOT NULL DEFAULT 0 CHECK (total_qty >= 0),
    created_by BIGINT NOT NULL,
    submitted_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_out_doc_no UNIQUE (doc_no)
);

CREATE INDEX idx_stock_out_created ON stock_out_order (created_at DESC);

CREATE TABLE stock_out_item (
    id BIGSERIAL PRIMARY KEY,
    order_id BIGINT NOT NULL REFERENCES stock_out_order(id) ON DELETE CASCADE,
    sku_id BIGINT NOT NULL,
    qty INT NOT NULL CHECK (qty > 0),
    remark VARCHAR(255),
    CONSTRAINT uk_out_item_order_sku UNIQUE (order_id, sku_id)
);

CREATE INDEX idx_out_item_order ON stock_out_item (order_id);

CREATE TABLE stocktake_order (
    id BIGSERIAL PRIMARY KEY,
    doc_no VARCHAR(32) NOT NULL,
    scope VARCHAR(16) NOT NULL CHECK (scope IN ('all', 'category', 'sku')),
    category_id BIGINT,
    status VARCHAR(16) NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'submitted')),
    snapshot_at TIMESTAMPTZ NOT NULL,
    remark VARCHAR(255),
    item_count INT NOT NULL DEFAULT 0,
    created_by BIGINT NOT NULL,
    submitted_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_cnt_doc_no UNIQUE (doc_no),
    CONSTRAINT ck_cnt_scope CHECK ((scope = 'category' AND category_id IS NOT NULL) OR (scope <> 'category'))
);

CREATE INDEX idx_stocktake_created ON stocktake_order (created_at DESC);

CREATE TABLE stocktake_item (
    id BIGSERIAL PRIMARY KEY,
    order_id BIGINT NOT NULL REFERENCES stocktake_order(id) ON DELETE CASCADE,
    sku_id BIGINT NOT NULL,
    snapshot_qty INT NOT NULL CHECK (snapshot_qty >= 0),
    actual_qty INT CHECK (actual_qty IS NULL OR actual_qty >= 0),
    diff_qty INT,
    remark VARCHAR(255),
    CONSTRAINT uk_cnt_item_order_sku UNIQUE (order_id, sku_id),
    CONSTRAINT ck_cnt_item_diff CHECK (
        (actual_qty IS NULL AND diff_qty IS NULL)
        OR (actual_qty IS NOT NULL AND diff_qty IS NOT NULL AND diff_qty = actual_qty - snapshot_qty)
    )
);

CREATE INDEX idx_cnt_item_order ON stocktake_item (order_id);

-- 盘点草稿锁表：全盘 / 按分类 / 单 SKU 草稿统一写入，sku_id 主键保证同一 SKU 同时仅一张草稿。
CREATE TABLE stocktake_draft_sku (
    sku_id BIGINT NOT NULL,
    CONSTRAINT pk_stocktake_draft_sku PRIMARY KEY (sku_id)
);
