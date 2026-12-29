-- G-07 会员等级阈值/启停保存后的存量用户等级重算运行记录（运行状态/进度/耗时/成功与失败计数）
-- 只新增表与索引，不改 member_level / growth_account / growth_ledger 既有结构与数据，回退直接 DROP。

CREATE TABLE IF NOT EXISTS growth_level_recalc_run (
    id BIGSERIAL PRIMARY KEY,
    status VARCHAR(16) NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'running', 'succeeded', 'failed')),
    trigger_level_id BIGINT NOT NULL,
    trigger_action VARCHAR(40) NOT NULL,
    changed_fields JSONB NOT NULL DEFAULT '[]'::jsonb
        CHECK (jsonb_typeof(changed_fields) = 'array'),
    requested_by BIGINT,
    batch_size INT NOT NULL DEFAULT 500 CHECK (batch_size BETWEEN 1 AND 10000),
    last_user_id BIGINT NOT NULL DEFAULT 0 CHECK (last_user_id >= 0),
    total_count BIGINT NOT NULL DEFAULT 0 CHECK (total_count >= 0),
    processed_count BIGINT NOT NULL DEFAULT 0 CHECK (processed_count >= 0),
    changed_count BIGINT NOT NULL DEFAULT 0 CHECK (changed_count >= 0),
    unchanged_count BIGINT NOT NULL DEFAULT 0 CHECK (unchanged_count >= 0),
    failed_count BIGINT NOT NULL DEFAULT 0 CHECK (failed_count >= 0),
    batch_count INT NOT NULL DEFAULT 0 CHECK (batch_count >= 0),
    pass_count INT NOT NULL DEFAULT 0 CHECK (pass_count >= 0),
    retry_count INT NOT NULL DEFAULT 0 CHECK (retry_count >= 0),
    rerun_requested BOOLEAN NOT NULL DEFAULT FALSE,
    duration_ms BIGINT NOT NULL DEFAULT 0 CHECK (duration_ms >= 0),
    last_error VARCHAR(200),
    started_at TIMESTAMPTZ,
    finished_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ck_growth_level_recalc_processed
        CHECK (processed_count = changed_count + unchanged_count)
);

COMMENT ON TABLE growth_level_recalc_run IS
    'G-07 等级重算运行表：同一时刻至多一条 pending/running 活动记录，按 growth_account 主键游标分批推进';

-- 同一时刻只允许一个活动（pending / running）重算任务，由数据库部分唯一索引强制兜底
CREATE UNIQUE INDEX IF NOT EXISTS uk_growth_level_recalc_active
    ON growth_level_recalc_run ((1)) WHERE status IN ('pending', 'running');

CREATE INDEX IF NOT EXISTS idx_growth_level_recalc_created_id
    ON growth_level_recalc_run (id DESC);
