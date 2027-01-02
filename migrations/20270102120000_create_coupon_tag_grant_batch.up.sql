-- 20270102120000_create_coupon_tag_grant_batch.up.sql
-- 10 营销扩展：按标签发券批次与成员快照明细（仅立即发放；跨模块 user_tag / "user" 为逻辑关联，不建跨模块外键）。
-- 不改 coupon_template / coupon_instance / coupon_grant 结构；不新增权限码与种子数据。

CREATE TABLE coupon_tag_grant_batch (
    id BIGSERIAL PRIMARY KEY,
    template_id BIGINT NOT NULL REFERENCES coupon_template(id) ON DELETE RESTRICT,
    tag_id BIGINT NOT NULL,
    tag_name VARCHAR(16) NOT NULL,
    status VARCHAR(16) NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'running', 'succeeded', 'partial_failed', 'blocked')),
    idempotency_key VARCHAR(64) NOT NULL,
    remark VARCHAR(200),
    preview_member_count INT NOT NULL DEFAULT 0 CHECK (preview_member_count >= 0),
    preview_disabled_count INT NOT NULL DEFAULT 0 CHECK (preview_disabled_count >= 0),
    preview_missing_user_count INT NOT NULL DEFAULT 0 CHECK (preview_missing_user_count >= 0),
    preview_already_owned_count INT NOT NULL DEFAULT 0 CHECK (preview_already_owned_count >= 0),
    preview_history_item_count INT NOT NULL DEFAULT 0 CHECK (preview_history_item_count >= 0),
    preview_eligible_count INT NOT NULL DEFAULT 0 CHECK (preview_eligible_count >= 0),
    preview_remaining_qty INT NOT NULL DEFAULT 0 CHECK (preview_remaining_qty >= 0),
    snapshot_at TIMESTAMPTZ,
    snapshot_member_count INT NOT NULL DEFAULT 0 CHECK (snapshot_member_count >= 0),
    snapshot_disabled_count INT NOT NULL DEFAULT 0 CHECK (snapshot_disabled_count >= 0),
    snapshot_missing_user_count INT NOT NULL DEFAULT 0 CHECK (snapshot_missing_user_count >= 0),
    snapshot_already_owned_count INT NOT NULL DEFAULT 0 CHECK (snapshot_already_owned_count >= 0),
    snapshot_history_item_count INT NOT NULL DEFAULT 0 CHECK (snapshot_history_item_count >= 0),
    snapshot_eligible_count INT NOT NULL DEFAULT 0 CHECK (snapshot_eligible_count >= 0),
    snapshot_remaining_qty INT NOT NULL DEFAULT 0 CHECK (snapshot_remaining_qty >= 0),
    total_count INT NOT NULL DEFAULT 0 CHECK (total_count >= 0),
    granted_count INT NOT NULL DEFAULT 0 CHECK (granted_count >= 0),
    failed_count INT NOT NULL DEFAULT 0 CHECK (failed_count >= 0),
    skipped_count INT NOT NULL DEFAULT 0 CHECK (skipped_count >= 0),
    budget_reserved INT NOT NULL DEFAULT 0 CHECK (budget_reserved >= 0),
    block_reason_code VARCHAR(48),
    block_reason_message VARCHAR(200),
    last_error_code VARCHAR(48),
    last_error_message VARCHAR(200),
    retry_count INT NOT NULL DEFAULT 0 CHECK (retry_count >= 0),
    created_by BIGINT NOT NULL,
    created_by_name VARCHAR(64) NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    started_at TIMESTAMPTZ,
    finished_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_coupon_tag_batch_idem UNIQUE (idempotency_key),
    CONSTRAINT ck_coupon_tag_batch_counts CHECK (
        granted_count + failed_count + skipped_count <= total_count
    ),
    CONSTRAINT ck_coupon_tag_batch_blocked CHECK (
        status <> 'blocked'
        OR (total_count = 0 AND granted_count = 0 AND failed_count = 0
            AND skipped_count = 0 AND budget_reserved = 0)
    ),
    CONSTRAINT ck_coupon_tag_batch_block_reason CHECK (
        (status = 'blocked') = (block_reason_code IS NOT NULL)
    ),
    CONSTRAINT ck_coupon_tag_batch_succeeded CHECK (
        status <> 'succeeded'
        OR (failed_count = 0 AND granted_count + skipped_count = total_count)
    )
);

CREATE INDEX idx_coupon_tag_batch_template ON coupon_tag_grant_batch (template_id, id DESC);
CREATE INDEX idx_coupon_tag_batch_tag ON coupon_tag_grant_batch (tag_id, id DESC);
CREATE INDEX idx_coupon_tag_batch_status ON coupon_tag_grant_batch (status, id)
    WHERE status IN ('pending', 'running');
CREATE INDEX idx_coupon_tag_batch_created ON coupon_tag_grant_batch (created_at DESC, id DESC);

CREATE TABLE coupon_tag_grant_item (
    id BIGSERIAL PRIMARY KEY,
    batch_id BIGINT NOT NULL REFERENCES coupon_tag_grant_batch(id) ON DELETE RESTRICT,
    template_id BIGINT NOT NULL REFERENCES coupon_template(id) ON DELETE RESTRICT,
    user_id BIGINT NOT NULL,
    status VARCHAR(12) NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'granted', 'failed', 'skipped')),
    skip_reason VARCHAR(24)
        CHECK (skip_reason IS NULL OR skip_reason IN ('already_owned', 'limit_reached', 'user_missing')),
    error_code VARCHAR(48),
    error_message VARCHAR(200),
    attempts INT NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    instance_id BIGINT REFERENCES coupon_instance(id) ON DELETE RESTRICT,
    grant_id BIGINT REFERENCES coupon_grant(id) ON DELETE RESTRICT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    processed_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_coupon_tag_item_template_user UNIQUE (template_id, user_id),
    CONSTRAINT ck_coupon_tag_item_skip CHECK ((status = 'skipped') = (skip_reason IS NOT NULL)),
    CONSTRAINT ck_coupon_tag_item_failed CHECK ((status = 'failed') = (error_code IS NOT NULL)),
    CONSTRAINT ck_coupon_tag_item_grant_refs CHECK (
        (status = 'granted') = (instance_id IS NOT NULL AND grant_id IS NOT NULL)
    )
);

CREATE INDEX idx_coupon_tag_item_batch_status ON coupon_tag_grant_item (batch_id, status, user_id);
CREATE INDEX idx_coupon_tag_item_batch_user ON coupon_tag_grant_item (batch_id, user_id);
CREATE INDEX idx_coupon_tag_item_instance ON coupon_tag_grant_item (instance_id)
    WHERE instance_id IS NOT NULL;
CREATE INDEX idx_coupon_tag_item_grant ON coupon_tag_grant_item (grant_id)
    WHERE grant_id IS NOT NULL;
