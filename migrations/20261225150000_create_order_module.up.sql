-- 03 订单模块：订单、明细快照、地址快照、地址簿、支付、退款、售后、发货、订单日志与异常记录。
-- 金额全部为整数分，比例全部为万分比；库存只走 08 内部契约，不在本模块建任何库存列/表。
-- 约束口径：订单号/售后单号格式、金额勾稽关系、实付 >= 1 分、退款与售后数量上限、
-- 进行中售后一单一唯一、默认地址唯一、支付/退款幂等键唯一、订单日志只追加。
-- 实现补充列（buyer_note / create_idempotency_key / paid_amount / refunded_amount /
-- refunded_qty / tracking_change_count / original_tracking_no / refund_started_at / reminded_at）
-- 已在 TECH.md 记录；未修改既有迁移。

-- 单据号序列：HP（订单）/ AS（售后）/ RF（退款），按 Asia/Shanghai 日期递增，删除/回滚不复用。
CREATE TABLE order_doc_seq (
    prefix VARCHAR(8) NOT NULL,
    seq_date DATE NOT NULL,
    last_seq INT NOT NULL CHECK (last_seq >= 1),
    PRIMARY KEY (prefix, seq_date)
);

-- C 端地址簿：最多 20 条由服务层事务 + 用户级咨询锁保证；默认地址唯一由部分唯一索引兜底。
CREATE TABLE user_address (
    id BIGSERIAL PRIMARY KEY,
    user_id BIGINT NOT NULL,
    receiver VARCHAR(20) NOT NULL,
    phone VARCHAR(20) NOT NULL,
    province VARCHAR(32) NOT NULL,
    city VARCHAR(32) NOT NULL,
    district VARCHAR(32) NOT NULL,
    detail VARCHAR(120) NOT NULL,
    is_default BOOLEAN NOT NULL DEFAULT false,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ck_user_address_receiver CHECK (char_length(btrim(receiver)) BETWEEN 2 AND 20),
    CONSTRAINT ck_user_address_phone CHECK (phone ~ '^1[0-9]{10}$'),
    CONSTRAINT ck_user_address_region CHECK (
        char_length(btrim(province)) >= 1
        AND char_length(btrim(city)) >= 1
        AND char_length(btrim(district)) >= 1
    ),
    CONSTRAINT ck_user_address_detail CHECK (char_length(btrim(detail)) BETWEEN 5 AND 120)
);

CREATE UNIQUE INDEX uk_user_address_default ON user_address (user_id) WHERE is_default = true;
CREATE INDEX idx_user_address_user ON user_address (user_id, id DESC);

CREATE TABLE orders (
    id BIGSERIAL PRIMARY KEY,
    order_no VARCHAR(24) NOT NULL,
    user_id BIGINT NOT NULL,
    status VARCHAR(16) NOT NULL DEFAULT 'pending_pay',
    item_amount INT NOT NULL,
    member_discount_amount INT NOT NULL DEFAULT 0,
    coupon_discount_amount INT NOT NULL DEFAULT 0,
    coupon_instance_id BIGINT,
    discount_amount INT NOT NULL DEFAULT 0,
    shipping_fee INT NOT NULL DEFAULT 0,
    pay_amount INT NOT NULL,
    distributor_id BIGINT,
    l1_bps INT NOT NULL DEFAULT 0,
    l1_amount INT NOT NULL DEFAULT 0,
    l2_bps INT NOT NULL DEFAULT 0,
    l2_amount INT NOT NULL DEFAULT 0,
    point_awarded INT NOT NULL DEFAULT 0,
    refunded_amount INT NOT NULL DEFAULT 0,
    remark VARCHAR(200),
    buyer_note VARCHAR(200),
    create_idempotency_key VARCHAR(128) NOT NULL,
    paid_at TIMESTAMPTZ,
    shipped_at TIMESTAMPTZ,
    completed_at TIMESTAMPTZ,
    cancelled_at TIMESTAMPTZ,
    close_reason VARCHAR(32),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_orders_no UNIQUE (order_no),
    CONSTRAINT uk_orders_create_idem UNIQUE (create_idempotency_key),
    CONSTRAINT ck_orders_order_no CHECK (order_no ~ '^HP[0-9]{16}$'),
    CONSTRAINT ck_orders_status CHECK (
        status IN ('pending_pay', 'paid', 'shipped', 'completed', 'cancelled', 'refunded')
    ),
    CONSTRAINT ck_orders_item_amount CHECK (item_amount >= 1),
    CONSTRAINT ck_orders_discounts CHECK (
        member_discount_amount >= 0 AND coupon_discount_amount >= 0 AND discount_amount >= 0
    ),
    CONSTRAINT ck_orders_discount_sum CHECK (
        discount_amount = member_discount_amount + coupon_discount_amount
    ),
    CONSTRAINT ck_orders_shipping_fee CHECK (shipping_fee = 0),
    CONSTRAINT ck_orders_pay_amount CHECK (
        pay_amount >= 1 AND pay_amount = item_amount - discount_amount + shipping_fee
    ),
    CONSTRAINT ck_orders_commission CHECK (
        l1_bps BETWEEN 0 AND 10000
        AND l2_bps BETWEEN 0 AND 10000
        AND l1_amount >= 0
        AND l2_amount >= 0
        AND point_awarded >= 0
    ),
    CONSTRAINT ck_orders_refunded CHECK (refunded_amount >= 0 AND refunded_amount <= pay_amount),
    CONSTRAINT ck_orders_close_reason CHECK (
        close_reason IS NULL OR close_reason IN ('timeout', 'user', 'admin', 'refund')
    )
);

CREATE INDEX idx_orders_user_status ON orders (user_id, status, id DESC);
CREATE INDEX idx_orders_created ON orders (created_at DESC, id DESC);
CREATE INDEX idx_orders_pending_created ON orders (created_at) WHERE status = 'pending_pay';
CREATE INDEX idx_orders_shipped_at ON orders (shipped_at) WHERE status = 'shipped';

CREATE TABLE order_item (
    id BIGSERIAL PRIMARY KEY,
    order_id BIGINT NOT NULL REFERENCES orders(id) ON DELETE RESTRICT,
    spu_id BIGINT NOT NULL,
    sku_id BIGINT NOT NULL,
    product_name VARCHAR(120) NOT NULL,
    sku_code VARCHAR(32),
    sku_spec VARCHAR(120) NOT NULL DEFAULT '',
    image_url VARCHAR(512) NOT NULL DEFAULT '',
    unit_price INT NOT NULL,
    qty INT NOT NULL,
    item_amount INT NOT NULL,
    paid_amount INT NOT NULL,
    refunded_qty INT NOT NULL DEFAULT 0,
    refunded_amount INT NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_order_item_order_sku UNIQUE (order_id, sku_id),
    CONSTRAINT ck_order_item_unit_price CHECK (unit_price >= 1),
    CONSTRAINT ck_order_item_qty CHECK (qty BETWEEN 1 AND 99),
    CONSTRAINT ck_order_item_amount CHECK (item_amount = unit_price * qty),
    CONSTRAINT ck_order_item_paid CHECK (paid_amount >= 0 AND paid_amount <= item_amount),
    CONSTRAINT ck_order_item_refunded_qty CHECK (refunded_qty >= 0 AND refunded_qty <= qty),
    CONSTRAINT ck_order_item_refunded_amount CHECK (
        refunded_amount >= 0 AND refunded_amount <= paid_amount
    )
);

CREATE INDEX idx_order_item_order ON order_item (order_id);

CREATE TABLE order_address (
    order_id BIGINT PRIMARY KEY REFERENCES orders(id) ON DELETE RESTRICT,
    receiver VARCHAR(20) NOT NULL,
    phone VARCHAR(20) NOT NULL,
    province VARCHAR(32) NOT NULL,
    city VARCHAR(32) NOT NULL,
    district VARCHAR(32) NOT NULL,
    detail VARCHAR(120) NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ck_order_address_receiver CHECK (char_length(btrim(receiver)) BETWEEN 2 AND 20),
    CONSTRAINT ck_order_address_phone CHECK (phone ~ '^1[0-9]{10}$'),
    CONSTRAINT ck_order_address_detail CHECK (char_length(btrim(detail)) BETWEEN 5 AND 120)
);

CREATE TABLE payment (
    id BIGSERIAL PRIMARY KEY,
    order_id BIGINT NOT NULL REFERENCES orders(id) ON DELETE RESTRICT,
    transaction_id VARCHAR(64) NOT NULL,
    pay_amount INT NOT NULL,
    status VARCHAR(16) NOT NULL DEFAULT 'success',
    idempotency_key VARCHAR(80) NOT NULL,
    paid_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_payment_txn UNIQUE (transaction_id),
    CONSTRAINT uk_payment_idem UNIQUE (idempotency_key),
    CONSTRAINT ck_payment_amount CHECK (pay_amount >= 1),
    CONSTRAINT ck_payment_status CHECK (status IN ('success', 'failed', 'closed'))
);

CREATE UNIQUE INDEX uk_payment_order_success ON payment (order_id) WHERE status = 'success';
CREATE INDEX idx_payment_order ON payment (order_id, id DESC);

CREATE TABLE after_sale (
    id BIGSERIAL PRIMARY KEY,
    after_sale_no VARCHAR(24) NOT NULL,
    order_id BIGINT NOT NULL REFERENCES orders(id) ON DELETE RESTRICT,
    user_id BIGINT NOT NULL,
    type VARCHAR(16) NOT NULL,
    reason VARCHAR(100) NOT NULL,
    description VARCHAR(500) NOT NULL DEFAULT '',
    amount INT NOT NULL,
    status VARCHAR(16) NOT NULL DEFAULT 'pending',
    reject_reason VARCHAR(200),
    evidence_urls JSONB NOT NULL DEFAULT '[]'::jsonb,
    item_count INT NOT NULL,
    approved_at TIMESTAMPTZ,
    refund_started_at TIMESTAMPTZ,
    completed_at TIMESTAMPTZ,
    reminded_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_after_sale_no UNIQUE (after_sale_no),
    CONSTRAINT ck_after_sale_no CHECK (after_sale_no ~ '^AS[0-9]{14}$'),
    CONSTRAINT ck_after_sale_type CHECK (type IN ('refund_only', 'return_refund')),
    CONSTRAINT ck_after_sale_status CHECK (
        status IN ('pending', 'approved', 'returning', 'completed', 'rejected', 'closed')
    ),
    CONSTRAINT ck_after_sale_reason CHECK (char_length(btrim(reason)) >= 1),
    CONSTRAINT ck_after_sale_amount CHECK (amount >= 1),
    CONSTRAINT ck_after_sale_item_count CHECK (item_count >= 1),
    CONSTRAINT ck_after_sale_evidence CHECK (
        jsonb_typeof(evidence_urls) = 'array' AND jsonb_array_length(evidence_urls) <= 3
    ),
    CONSTRAINT ck_after_sale_reject_reason CHECK (
        status <> 'rejected'
        OR (reject_reason IS NOT NULL AND char_length(btrim(reject_reason)) >= 1)
    )
);

-- 同一订单同一时间仅一张进行中售后单（pending / approved / returning）。
CREATE UNIQUE INDEX uk_after_sale_active
    ON after_sale (order_id)
    WHERE status IN ('pending', 'approved', 'returning');
CREATE INDEX idx_after_sale_order ON after_sale (order_id, id DESC);
CREATE INDEX idx_after_sale_user ON after_sale (user_id, id DESC);
CREATE INDEX idx_after_sale_status_created ON after_sale (status, created_at);

CREATE TABLE after_sale_item (
    id BIGSERIAL PRIMARY KEY,
    after_sale_id BIGINT NOT NULL REFERENCES after_sale(id) ON DELETE RESTRICT,
    order_item_id BIGINT NOT NULL REFERENCES order_item(id) ON DELETE RESTRICT,
    sku_id BIGINT NOT NULL,
    qty INT NOT NULL,
    refund_amount INT NOT NULL,
    CONSTRAINT uk_after_sale_item UNIQUE (after_sale_id, order_item_id),
    CONSTRAINT ck_after_sale_item_qty CHECK (qty BETWEEN 1 AND 99),
    CONSTRAINT ck_after_sale_item_amount CHECK (refund_amount >= 1)
);

CREATE INDEX idx_after_sale_item_order_item ON after_sale_item (order_item_id);

CREATE TABLE refund (
    id BIGSERIAL PRIMARY KEY,
    refund_no VARCHAR(24) NOT NULL,
    order_id BIGINT NOT NULL REFERENCES orders(id) ON DELETE RESTRICT,
    after_sale_id BIGINT REFERENCES after_sale(id) ON DELETE RESTRICT,
    amount INT NOT NULL,
    status VARCHAR(16) NOT NULL DEFAULT 'pending',
    idempotency_key VARCHAR(80) NOT NULL,
    refunded_at TIMESTAMPTZ,
    fail_reason VARCHAR(200),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_refund_no UNIQUE (refund_no),
    CONSTRAINT uk_refund_idem UNIQUE (idempotency_key),
    CONSTRAINT ck_refund_amount CHECK (amount >= 1),
    CONSTRAINT ck_refund_status CHECK (status IN ('pending', 'success', 'failed'))
);

-- 一张售后单最多一条退款记录；后台整单取消退款（after_sale_id IS NULL）可多条？实际仅一条，按幂等键约束。
CREATE UNIQUE INDEX uk_refund_after_sale ON refund (after_sale_id) WHERE after_sale_id IS NOT NULL;
CREATE INDEX idx_refund_order ON refund (order_id, id DESC);

CREATE TABLE shipment (
    id BIGSERIAL PRIMARY KEY,
    order_id BIGINT NOT NULL REFERENCES orders(id) ON DELETE RESTRICT,
    company VARCHAR(32) NOT NULL,
    tracking_no VARCHAR(32) NOT NULL,
    original_tracking_no VARCHAR(32),
    tracking_change_count SMALLINT NOT NULL DEFAULT 0,
    shipped_by BIGINT NOT NULL,
    shipped_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_shipment_order UNIQUE (order_id),
    CONSTRAINT ck_shipment_company CHECK (char_length(btrim(company)) >= 1),
    CONSTRAINT ck_shipment_tracking CHECK (tracking_no ~ '^[A-Za-z0-9]{6,32}$'),
    CONSTRAINT ck_shipment_change_count CHECK (
        tracking_change_count BETWEEN 0 AND 1
        AND (tracking_change_count = 0 OR original_tracking_no IS NOT NULL)
    )
);

CREATE TABLE order_log (
    id BIGSERIAL PRIMARY KEY,
    order_id BIGINT NOT NULL REFERENCES orders(id) ON DELETE RESTRICT,
    action VARCHAR(32) NOT NULL,
    from_status VARCHAR(16),
    to_status VARCHAR(16),
    operator_type VARCHAR(8) NOT NULL,
    operator_id BIGINT,
    operator_name VARCHAR(32) NOT NULL DEFAULT 'system',
    detail TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ck_order_log_operator_type CHECK (operator_type IN ('user', 'admin', 'system'))
);

CREATE INDEX idx_log_order ON order_log (order_id, id DESC);

-- 订单日志只追加：数据库层拒绝 UPDATE / DELETE / TRUNCATE。
CREATE FUNCTION order_log_append_only() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'order_log is append-only: % is not allowed', TG_OP
        USING ERRCODE = '55000';
END;
$$;

CREATE TRIGGER trg_order_log_append_only
BEFORE UPDATE OR DELETE ON order_log
FOR EACH ROW EXECUTE FUNCTION order_log_append_only();

CREATE TRIGGER trg_order_log_no_truncate
BEFORE TRUNCATE ON order_log
FOR EACH STATEMENT EXECUTE FUNCTION order_log_append_only();

-- 支付/退款/库存/佣金/营销异常记录：不阻断主流程，供告警、人工处理与对账。
CREATE TABLE order_anomaly (
    id BIGSERIAL PRIMARY KEY,
    type VARCHAR(40) NOT NULL,
    order_no VARCHAR(24),
    transaction_id VARCHAR(64),
    refund_no VARCHAR(24),
    detail JSONB,
    status VARCHAR(16) NOT NULL DEFAULT 'open',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ck_order_anomaly_status CHECK (status IN ('open', 'manual_refund', 'resolved'))
);

CREATE INDEX idx_order_anomaly_order ON order_anomaly (order_no, id DESC);
CREATE INDEX idx_order_anomaly_created ON order_anomaly (created_at DESC);
