-- 07 数据分析模块：只读分析，不写业务表。
-- 金额统一整数分；比率统一万分比整数（10000 = 100%）；自然日/自然月边界固定 Asia/Shanghai。
-- 五张日粒度汇总表 + 导出任务/文件 + 批次/对账/数据范围配置 + 只读聚合索引（独立回退）。

CREATE TABLE stat_daily (
    stat_date DATE PRIMARY KEY,
    gmv BIGINT NOT NULL DEFAULT 0 CHECK (gmv >= 0),
    paid_orders BIGINT NOT NULL DEFAULT 0 CHECK (paid_orders >= 0),
    refund_amount BIGINT NOT NULL DEFAULT 0 CHECK (refund_amount >= 0),
    refund_orders BIGINT NOT NULL DEFAULT 0 CHECK (refund_orders >= 0),
    new_users BIGINT NOT NULL DEFAULT 0 CHECK (new_users >= 0),
    order_users BIGINT NOT NULL DEFAULT 0 CHECK (order_users >= 0),
    commission_l1 BIGINT NOT NULL DEFAULT 0 CHECK (commission_l1 >= 0),
    commission_l2 BIGINT NOT NULL DEFAULT 0 CHECK (commission_l2 >= 0),
    commission_settled BIGINT NOT NULL DEFAULT 0 CHECK (commission_settled >= 0),
    commission_pending BIGINT NOT NULL DEFAULT 0 CHECK (commission_pending >= 0),
    commission_reversal BIGINT NOT NULL DEFAULT 0 CHECK (commission_reversal >= 0),
    stock_out_qty BIGINT NOT NULL DEFAULT 0 CHECK (stock_out_qty >= 0),
    stock_avg BIGINT NOT NULL DEFAULT 0 CHECK (stock_avg >= 0),
    stock_begin BIGINT NOT NULL DEFAULT 0 CHECK (stock_begin >= 0),
    stock_end BIGINT NOT NULL DEFAULT 0 CHECK (stock_end >= 0),
    batch_no VARCHAR(24) NOT NULL,
    cal_version VARCHAR(8) NOT NULL DEFAULT 'v1',
    archived_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_stat_daily_archived ON stat_daily (stat_date) WHERE archived_at IS NOT NULL;

CREATE TABLE stat_goods_daily (
    stat_date DATE NOT NULL,
    goods_id BIGINT NOT NULL,
    sales_qty BIGINT NOT NULL DEFAULT 0 CHECK (sales_qty >= 0),
    sales_amount BIGINT NOT NULL DEFAULT 0 CHECK (sales_amount >= 0),
    refund_amount BIGINT NOT NULL DEFAULT 0 CHECK (refund_amount >= 0),
    refund_qty BIGINT NOT NULL DEFAULT 0 CHECK (refund_qty >= 0),
    order_users BIGINT NOT NULL DEFAULT 0 CHECK (order_users >= 0),
    paid_orders BIGINT NOT NULL DEFAULT 0 CHECK (paid_orders >= 0),
    cal_version VARCHAR(8) NOT NULL DEFAULT 'v1',
    archived_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT pk_stat_goods_daily PRIMARY KEY (stat_date, goods_id)
);
CREATE INDEX idx_stat_goods_amount ON stat_goods_daily (stat_date, sales_amount DESC);
CREATE INDEX idx_stat_goods_id_date ON stat_goods_daily (goods_id, stat_date);

CREATE TABLE stat_category_daily (
    stat_date DATE NOT NULL,
    category_id BIGINT NOT NULL,
    sales_qty BIGINT NOT NULL DEFAULT 0 CHECK (sales_qty >= 0),
    sales_amount BIGINT NOT NULL DEFAULT 0 CHECK (sales_amount >= 0),
    refund_amount BIGINT NOT NULL DEFAULT 0 CHECK (refund_amount >= 0),
    refund_qty BIGINT NOT NULL DEFAULT 0 CHECK (refund_qty >= 0),
    order_users BIGINT NOT NULL DEFAULT 0 CHECK (order_users >= 0),
    paid_orders BIGINT NOT NULL DEFAULT 0 CHECK (paid_orders >= 0),
    cal_version VARCHAR(8) NOT NULL DEFAULT 'v1',
    archived_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT pk_stat_category_daily PRIMARY KEY (stat_date, category_id)
);
CREATE INDEX idx_stat_category_amount ON stat_category_daily (stat_date, sales_amount DESC);

CREATE TABLE stat_distributor_daily (
    stat_date DATE NOT NULL,
    distributor_id BIGINT NOT NULL,
    level SMALLINT NOT NULL CHECK (level IN (1, 2)),
    commission BIGINT NOT NULL DEFAULT 0 CHECK (commission >= 0),
    orders BIGINT NOT NULL DEFAULT 0 CHECK (orders >= 0),
    settled_amount BIGINT NOT NULL DEFAULT 0 CHECK (settled_amount >= 0),
    pending_offset BIGINT NOT NULL DEFAULT 0 CHECK (pending_offset >= 0),
    pending_amount BIGINT NOT NULL DEFAULT 0 CHECK (pending_amount >= 0),
    reversal_amount BIGINT NOT NULL DEFAULT 0 CHECK (reversal_amount >= 0),
    gmv BIGINT NOT NULL DEFAULT 0 CHECK (gmv >= 0),
    cal_version VARCHAR(8) NOT NULL DEFAULT 'v1',
    archived_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT pk_stat_distributor_daily PRIMARY KEY (stat_date, distributor_id, level)
);
CREATE INDEX idx_stat_distributor_id_date ON stat_distributor_daily (distributor_id, stat_date);

CREATE TABLE stat_user_daily (
    stat_date DATE PRIMARY KEY,
    new_users BIGINT NOT NULL DEFAULT 0 CHECK (new_users >= 0),
    active_users BIGINT NOT NULL DEFAULT 0 CHECK (active_users >= 0),
    repeat_users BIGINT NOT NULL DEFAULT 0 CHECK (repeat_users >= 0),
    new_gmv BIGINT NOT NULL DEFAULT 0 CHECK (new_gmv >= 0),
    old_gmv BIGINT NOT NULL DEFAULT 0 CHECK (old_gmv >= 0),
    cal_version VARCHAR(8) NOT NULL DEFAULT 'v1',
    archived_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE stat_etl_batch (
    batch_no VARCHAR(24) NOT NULL,
    stat_date DATE NOT NULL,
    status VARCHAR(12) NOT NULL CHECK (status IN ('running', 'success', 'failed')),
    attempts INT NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    error_message VARCHAR(500),
    cal_version VARCHAR(8) NOT NULL DEFAULT 'v1',
    started_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    finished_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_etl_batch_no UNIQUE (batch_no),
    CONSTRAINT uk_etl_stat_date UNIQUE (stat_date)
);

CREATE TABLE stat_reconciliation (
    id BIGSERIAL PRIMARY KEY,
    stat_date DATE NOT NULL,
    alerted BOOLEAN NOT NULL DEFAULT false,
    threshold_bps INT NOT NULL DEFAULT 50 CHECK (threshold_bps >= 0),
    max_diff_bps INT NOT NULL DEFAULT 0 CHECK (max_diff_bps >= 0),
    detail JSONB NOT NULL DEFAULT '[]'::jsonb,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_stat_reconciliation_date ON stat_reconciliation (stat_date, id DESC);

CREATE TABLE analytics_role_scope (
    role_id BIGINT PRIMARY KEY,
    data_scope VARCHAR(16) NOT NULL DEFAULT 'all'
        CHECK (data_scope IN ('all', 'category', 'self')),
    category_ids JSONB NOT NULL DEFAULT '[]'::jsonb
        CHECK (jsonb_typeof(category_ids) = 'array'),
    updated_by BIGINT,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE export_task (
    id BIGSERIAL PRIMARY KEY,
    task_no VARCHAR(32) NOT NULL,
    user_id BIGINT NOT NULL,
    user_name VARCHAR(32) NOT NULL DEFAULT '',
    data_scope VARCHAR(24) NOT NULL
        CHECK (data_scope IN ('overview', 'goods', 'category', 'distributor', 'user')),
    range_start DATE NOT NULL,
    range_end DATE NOT NULL,
    scope_filter JSONB NOT NULL DEFAULT '{}'::jsonb,
    request_params JSONB NOT NULL DEFAULT '{}'::jsonb,
    request_hash VARCHAR(64) NOT NULL DEFAULT '',
    idempotency_key VARCHAR(128),
    status VARCHAR(12) NOT NULL DEFAULT 'queued'
        CHECK (status IN ('queued', 'running', 'success', 'failed', 'expired')),
    row_count BIGINT NOT NULL DEFAULT 0 CHECK (row_count >= 0),
    file_key VARCHAR(256),
    error_message VARCHAR(500),
    started_at TIMESTAMPTZ,
    finished_at TIMESTAMPTZ,
    expire_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_export_task_no UNIQUE (task_no),
    CONSTRAINT ck_export_range CHECK (range_end >= range_start),
    CONSTRAINT ck_export_row_limit CHECK (row_count <= 100000)
);
CREATE INDEX idx_export_task_user ON export_task (user_id, created_at DESC);
CREATE INDEX idx_export_task_status ON export_task (status, created_at);
CREATE INDEX idx_export_task_hash ON export_task (user_id, request_hash, created_at DESC);
CREATE UNIQUE INDEX uk_export_task_idem ON export_task (user_id, idempotency_key)
    WHERE idempotency_key IS NOT NULL;
CREATE SEQUENCE export_task_no_seq START WITH 1;

-- 导出文件当前落 07 自有表（不写业务表）；file_key 记录对象键，过期 7 天后清理内容。
CREATE TABLE export_file (
    export_id BIGINT PRIMARY KEY REFERENCES export_task (id) ON DELETE CASCADE,
    content TEXT NOT NULL,
    size_bytes BIGINT NOT NULL CHECK (size_bytes >= 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- 只读分析聚合所需索引（仅新增，不改业务表结构与写路径）。
CREATE INDEX idx_orders_paid_at ON orders (paid_at) WHERE paid_at IS NOT NULL;
CREATE INDEX idx_orders_paid_user ON orders (paid_at, user_id) WHERE paid_at IS NOT NULL;
CREATE INDEX idx_order_item_spu ON order_item (spu_id);
CREATE INDEX idx_refund_success_time ON refund (refunded_at) WHERE status = 'success';
CREATE INDEX idx_commission_ledger_created ON commission_ledger (created_at, distributor_id);
CREATE INDEX idx_order_log_operator ON order_log (operator_id, order_id) WHERE operator_id IS NOT NULL;
CREATE INDEX idx_inventory_ledger_biz_time ON inventory_ledger (biz_type, created_at);
CREATE INDEX idx_distributor_created_at ON distributor (created_at);
