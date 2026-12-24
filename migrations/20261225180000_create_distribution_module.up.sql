-- 04 分销员模块：分销员、两级关系、商品佣金规则、佣金快照/流水/退款回冲/抵扣、
-- 结算批次、提现单/日志、绑定日志。
-- 口径：仅两级分销、单上级、关系永久；金额整数分，比例万分比整数（0–10000，同一商品两级合计 ≤ 10000）；
-- 佣金流水幂等键 commission:{order_no}:{level} 唯一；同一分销员同一时间仅一笔待审核提现；
-- 提现最低 100 分；日志表（withdraw_log / bind_log）只追加。
-- 跨模块引用（user / product / orders）均为逻辑关联，不建外键，避免破坏既有模块迁移回退。
-- 实现补充表/列（commission_snapshot、commission_reversal、commission_offset、ledger.pending_offset /
-- offset_amount / settlement_id 等）已在 TECH.md 记录，未修改既有迁移。

CREATE SEQUENCE withdraw_no_seq START WITH 1;
CREATE SEQUENCE dist_code_seq START WITH 1;

CREATE TABLE distributor (
    id BIGSERIAL PRIMARY KEY,
    user_id BIGINT NOT NULL,
    dist_code VARCHAR(16) NOT NULL,
    status VARCHAR(12) NOT NULL DEFAULT 'active',
    total_commission INT NOT NULL DEFAULT 0,
    settled_commission INT NOT NULL DEFAULT 0,
    withdrawn_amount INT NOT NULL DEFAULT 0,
    frozen_amount INT NOT NULL DEFAULT 0,
    bound_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_distributor_user UNIQUE (user_id),
    CONSTRAINT uk_distributor_code UNIQUE (dist_code),
    CONSTRAINT ck_distributor_status CHECK (status IN ('active', 'disabled')),
    CONSTRAINT ck_distributor_code CHECK (dist_code ~ '^[A-Z0-9]{4,16}$'),
    CONSTRAINT ck_distributor_amounts CHECK (
        total_commission >= 0
        AND settled_commission >= 0
        AND withdrawn_amount >= 0
        AND frozen_amount >= 0
    )
);

CREATE INDEX idx_distributor_status ON distributor (status, id DESC);
CREATE INDEX idx_distributor_bound ON distributor (bound_at DESC, id DESC);

CREATE TABLE distributor_relation (
    user_id BIGINT PRIMARY KEY,
    parent_id BIGINT NOT NULL REFERENCES distributor(id) ON DELETE RESTRICT,
    depth SMALLINT NOT NULL,
    source VARCHAR(16) NOT NULL DEFAULT 'link',
    bound_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_relation_user UNIQUE (user_id),
    CONSTRAINT ck_relation_depth CHECK (depth IN (1, 2)),
    CONSTRAINT ck_relation_source CHECK (source IN ('link', 'admin'))
);

CREATE INDEX idx_relation_parent ON distributor_relation (parent_id, bound_at DESC);

-- 禁止自绑（关系下级的 user_id 不能等于上级分销员的 user_id）。
CREATE FUNCTION distributor_relation_no_self() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    parent_user BIGINT;
BEGIN
    SELECT user_id INTO parent_user FROM distributor WHERE id = NEW.parent_id;
    IF parent_user IS NULL THEN
        RAISE EXCEPTION 'parent distributor % not found', NEW.parent_id
            USING ERRCODE = '23503';
    END IF;
    IF parent_user = NEW.user_id THEN
        RAISE EXCEPTION 'self binding is not allowed'
            USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER trg_relation_no_self
BEFORE INSERT OR UPDATE ON distributor_relation
FOR EACH ROW EXECUTE FUNCTION distributor_relation_no_self();

CREATE TABLE product_commission_rule (
    product_id BIGINT PRIMARY KEY,
    level1_bps INT NOT NULL DEFAULT 0,
    level2_bps INT NOT NULL DEFAULT 0,
    updated_by BIGINT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ck_rule_range CHECK (
        level1_bps BETWEEN 0 AND 10000 AND level2_bps BETWEEN 0 AND 10000
    ),
    CONSTRAINT ck_rule_sum CHECK (level1_bps + level2_bps <= 10000)
);

CREATE TABLE commission_snapshot (
    id BIGSERIAL PRIMARY KEY,
    order_no VARCHAR(24) NOT NULL,
    idempotency_key VARCHAR(80) NOT NULL,
    user_id BIGINT NOT NULL,
    pay_amount INT NOT NULL,
    distributor_id BIGINT,
    product_id BIGINT,
    self_purchase BOOLEAN NOT NULL DEFAULT false,
    l1_bps INT NOT NULL DEFAULT 0,
    l1_amount INT NOT NULL DEFAULT 0,
    l2_bps INT NOT NULL DEFAULT 0,
    l2_amount INT NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_commission_snapshot_order UNIQUE (order_no),
    CONSTRAINT uk_commission_snapshot_key UNIQUE (idempotency_key),
    CONSTRAINT ck_commission_snapshot_amount CHECK (
        pay_amount >= 1
        AND l1_bps BETWEEN 0 AND 10000 AND l2_bps BETWEEN 0 AND 10000
        AND l1_amount >= 0 AND l2_amount >= 0
    )
);

CREATE TABLE settlement (
    id BIGSERIAL PRIMARY KEY,
    distributor_id BIGINT NOT NULL REFERENCES distributor(id) ON DELETE RESTRICT,
    period VARCHAR(16) NOT NULL,
    amount INT NOT NULL DEFAULT 0,
    status VARCHAR(12) NOT NULL DEFAULT 'settled',
    settled_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_settlement_period UNIQUE (distributor_id, period),
    CONSTRAINT ck_settlement_amount CHECK (amount >= 0),
    CONSTRAINT ck_settlement_status CHECK (status IN ('settled'))
);

CREATE INDEX idx_settlement_period ON settlement (period, distributor_id);

CREATE TABLE commission_ledger (
    id BIGSERIAL PRIMARY KEY,
    order_no VARCHAR(24) NOT NULL,
    order_item_id BIGINT,
    distributor_id BIGINT NOT NULL REFERENCES distributor(id) ON DELETE RESTRICT,
    user_id BIGINT NOT NULL,
    level SMALLINT NOT NULL,
    base_amount INT NOT NULL,
    rate_bps INT NOT NULL,
    amount INT NOT NULL,
    status VARCHAR(12) NOT NULL DEFAULT 'pending',
    reversed_amount INT NOT NULL DEFAULT 0,
    pending_offset INT NOT NULL DEFAULT 0,
    offset_amount INT NOT NULL DEFAULT 0,
    settlement_id BIGINT REFERENCES settlement(id) ON DELETE RESTRICT,
    idempotency_key VARCHAR(80) NOT NULL,
    settled_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_commission_key UNIQUE (idempotency_key),
    CONSTRAINT uk_commission_order_level UNIQUE (order_no, level),
    CONSTRAINT ck_commission_level CHECK (level IN (1, 2)),
    CONSTRAINT ck_commission_base CHECK (base_amount >= 0),
    CONSTRAINT ck_commission_rate CHECK (rate_bps BETWEEN 0 AND 10000),
    CONSTRAINT ck_commission_amount CHECK (amount >= 0),
    CONSTRAINT ck_commission_status CHECK (status IN ('pending', 'settled', 'reversed', 'offset')),
    CONSTRAINT ck_commission_reversed CHECK (
        reversed_amount >= 0
        AND pending_offset >= 0
        AND offset_amount >= 0
        AND reversed_amount + pending_offset <= amount
        AND offset_amount <= amount
    ),
    CONSTRAINT ck_commission_offset_state CHECK (
        (status = 'offset' AND pending_offset > 0)
        OR (status <> 'offset' AND pending_offset = 0)
    ),
    CONSTRAINT ck_commission_reversed_state CHECK (
        status <> 'reversed' OR reversed_amount > 0
    ),
    CONSTRAINT ck_commission_settled_at CHECK (
        status <> 'settled' OR settled_at IS NOT NULL
    )
);

CREATE INDEX idx_commission_distributor ON commission_ledger (distributor_id, id DESC);
CREATE INDEX idx_commission_user ON commission_ledger (user_id, id DESC);
CREATE INDEX idx_commission_order ON commission_ledger (order_no);
CREATE INDEX idx_commission_status ON commission_ledger (status, id);
CREATE INDEX idx_commission_offset ON commission_ledger (distributor_id, id) WHERE status = 'offset';

CREATE TABLE commission_reversal (
    id BIGSERIAL PRIMARY KEY,
    idempotency_key VARCHAR(80) NOT NULL,
    order_no VARCHAR(24) NOT NULL,
    refund_no VARCHAR(32) NOT NULL,
    after_sale_no VARCHAR(32),
    refund_amount INT NOT NULL,
    pay_amount INT NOT NULL,
    l1_reversed INT NOT NULL DEFAULT 0,
    l2_reversed INT NOT NULL DEFAULT 0,
    l1_debited INT NOT NULL DEFAULT 0,
    l2_debited INT NOT NULL DEFAULT 0,
    refunded_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_commission_reversal_key UNIQUE (idempotency_key),
    CONSTRAINT ck_commission_reversal_amount CHECK (refund_amount > 0 AND pay_amount > 0),
    CONSTRAINT ck_commission_reversal_amts CHECK (
        l1_reversed >= 0 AND l2_reversed >= 0 AND l1_debited >= 0 AND l2_debited >= 0
    )
);

CREATE INDEX idx_commission_reversal_order ON commission_reversal (order_no, id);

CREATE TABLE commission_offset (
    id BIGSERIAL PRIMARY KEY,
    from_ledger_id BIGINT NOT NULL REFERENCES commission_ledger(id) ON DELETE RESTRICT,
    to_ledger_id BIGINT NOT NULL REFERENCES commission_ledger(id) ON DELETE RESTRICT,
    amount INT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_commission_offset UNIQUE (from_ledger_id, to_ledger_id),
    CONSTRAINT ck_commission_offset_amount CHECK (amount > 0)
);

CREATE INDEX idx_commission_offset_to ON commission_offset (to_ledger_id);

CREATE TABLE withdraw_order (
    id BIGSERIAL PRIMARY KEY,
    withdraw_no VARCHAR(20) NOT NULL,
    distributor_id BIGINT NOT NULL REFERENCES distributor(id) ON DELETE RESTRICT,
    user_id BIGINT NOT NULL,
    amount INT NOT NULL,
    status VARCHAR(16) NOT NULL DEFAULT 'pending',
    reject_reason VARCHAR(200),
    fail_reason VARCHAR(200),
    reviewed_by BIGINT,
    reviewed_at TIMESTAMPTZ,
    paid_at TIMESTAMPTZ,
    payout_ref VARCHAR(64),
    payout_note VARCHAR(200),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_withdraw_no UNIQUE (withdraw_no),
    CONSTRAINT ck_withdraw_no CHECK (withdraw_no ~ '^WD[0-9]{12}$'),
    CONSTRAINT ck_withdraw_min CHECK (amount >= 100),
    CONSTRAINT ck_withdraw_status CHECK (status IN ('pending', 'approved', 'completed', 'rejected')),
    CONSTRAINT ck_withdraw_reject_reason CHECK (
        status <> 'rejected'
        OR (reject_reason IS NOT NULL AND char_length(btrim(reject_reason)) >= 1)
    ),
    CONSTRAINT ck_withdraw_completed CHECK (
        status <> 'completed'
        OR (paid_at IS NOT NULL AND payout_ref IS NOT NULL AND char_length(btrim(payout_ref)) >= 1)
    )
);

CREATE UNIQUE INDEX uk_withdraw_pending ON withdraw_order (distributor_id) WHERE status = 'pending';
CREATE INDEX idx_withdraw_distributor ON withdraw_order (distributor_id, id DESC);
CREATE INDEX idx_withdraw_status_created ON withdraw_order (status, created_at DESC, id DESC);

CREATE TABLE withdraw_log (
    id BIGSERIAL PRIMARY KEY,
    withdraw_id BIGINT NOT NULL REFERENCES withdraw_order(id) ON DELETE RESTRICT,
    action VARCHAR(24) NOT NULL,
    operator VARCHAR(32) NOT NULL DEFAULT 'system',
    operator_id BIGINT,
    detail JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ck_withdraw_log_action CHECK (
        action IN ('submit', 'approve', 'reject', 'payout_success', 'payout_fail')
    )
);

CREATE INDEX idx_withdraw_log_withdraw ON withdraw_log (withdraw_id, id);

CREATE TABLE bind_log (
    id BIGSERIAL PRIMARY KEY,
    user_id BIGINT NOT NULL,
    parent_id BIGINT,
    action VARCHAR(16) NOT NULL,
    source VARCHAR(16) NOT NULL,
    operator VARCHAR(32) NOT NULL DEFAULT 'system',
    operator_id BIGINT,
    detail JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ck_bind_log_action CHECK (action IN ('bind', 'unbind')),
    CONSTRAINT ck_bind_log_source CHECK (source IN ('link', 'admin'))
);

CREATE INDEX idx_bind_log_user ON bind_log (user_id, id DESC);
CREATE INDEX idx_bind_log_parent ON bind_log (parent_id, id DESC);

-- 提现日志与绑定日志只追加：数据库层拒绝 UPDATE / DELETE / TRUNCATE。
CREATE FUNCTION distribution_log_append_only() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION '% is append-only: % is not allowed', TG_TABLE_NAME, TG_OP
        USING ERRCODE = '55000';
END;
$$;

CREATE TRIGGER trg_withdraw_log_append_only
BEFORE UPDATE OR DELETE ON withdraw_log
FOR EACH ROW EXECUTE FUNCTION distribution_log_append_only();
CREATE TRIGGER trg_withdraw_log_no_truncate
BEFORE TRUNCATE ON withdraw_log
FOR EACH STATEMENT EXECUTE FUNCTION distribution_log_append_only();
CREATE TRIGGER trg_bind_log_append_only
BEFORE UPDATE OR DELETE ON bind_log
FOR EACH ROW EXECUTE FUNCTION distribution_log_append_only();
CREATE TRIGGER trg_bind_log_no_truncate
BEFORE TRUNCATE ON bind_log
FOR EACH STATEMENT EXECUTE FUNCTION distribution_log_append_only();
