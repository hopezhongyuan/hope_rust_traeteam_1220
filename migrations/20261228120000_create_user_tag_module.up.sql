-- 12 用户标签模块第一期：四层标签定义、成员关系、只追加成员变更日志与自动规则重算运行记录。
-- 跨模块引用（"user" / coupon_template 等）均为逻辑关联，不建跨模块外键（沿用现有迁移约定）。
-- 权限种子：tag:read / tag:manage / tag:assign，挂载 user:menu 下；只读审计预置角色补充 tag:read。

CREATE TABLE user_tag (
    id BIGSERIAL PRIMARY KEY,
    name VARCHAR(16) NOT NULL,
    layer VARCHAR(12) NOT NULL,
    description VARCHAR(200) NOT NULL DEFAULT '',
    rule_json JSONB,
    rule_version INT NOT NULL DEFAULT 1,
    status VARCHAR(12) NOT NULL DEFAULT 'enabled',
    merged_into BIGINT REFERENCES user_tag(id),
    member_count INT NOT NULL DEFAULT 0,
    last_run_at TIMESTAMPTZ,
    last_run_status VARCHAR(12),
    created_by BIGINT,
    updated_by BIGINT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    deleted_at TIMESTAMPTZ,
    CONSTRAINT ck_user_tag_name_len CHECK (char_length(name) BETWEEN 1 AND 16),
    CONSTRAINT ck_user_tag_layer CHECK (layer IN ('trade', 'behavior', 'source', 'manual')),
    CONSTRAINT ck_user_tag_status CHECK (status IN ('enabled', 'disabled', 'merged')),
    CONSTRAINT ck_user_tag_rule CHECK (
        (layer = 'manual' AND rule_json IS NULL)
        OR (layer <> 'manual' AND rule_json IS NOT NULL AND jsonb_typeof(rule_json) = 'object')
    ),
    CONSTRAINT ck_user_tag_merge CHECK (
        (status = 'merged') = (merged_into IS NOT NULL)
        AND (merged_into IS NULL OR merged_into <> id)
    ),
    CONSTRAINT ck_user_tag_member_count CHECK (member_count >= 0),
    CONSTRAINT ck_user_tag_rule_version CHECK (rule_version >= 1),
    CONSTRAINT ck_user_tag_last_run_status CHECK (
        last_run_status IS NULL OR last_run_status IN ('running', 'success', 'failed')
    )
);

-- 名称 trim 后落库，未删除标签全局唯一（不区分层，T-05）；软删后名称可复用。
CREATE UNIQUE INDEX uk_user_tag_name ON user_tag (lower(name)) WHERE deleted_at IS NULL;
CREATE INDEX idx_user_tag_layer_status ON user_tag (layer, status, id DESC) WHERE deleted_at IS NULL;
CREATE INDEX idx_user_tag_auto_status ON user_tag (status, id) WHERE deleted_at IS NULL AND layer <> 'manual';

CREATE TABLE user_tag_member (
    user_id BIGINT NOT NULL,
    tag_id BIGINT NOT NULL REFERENCES user_tag(id),
    source VARCHAR(12) NOT NULL,
    matched_at TIMESTAMPTZ NOT NULL,
    rule_version INT,
    operator_id BIGINT,
    reason VARCHAR(100),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT pk_user_tag_member PRIMARY KEY (user_id, tag_id),
    CONSTRAINT ck_user_tag_member_source CHECK (source IN ('auto', 'manual', 'merge'))
);

CREATE INDEX idx_tag_member_tag ON user_tag_member (tag_id, matched_at DESC, user_id);
CREATE INDEX idx_user_tag_member_user ON user_tag_member (user_id, tag_id);

CREATE TABLE user_tag_member_log (
    id BIGSERIAL PRIMARY KEY,
    tag_id BIGINT NOT NULL,
    user_id BIGINT NOT NULL,
    action VARCHAR(12) NOT NULL,
    source VARCHAR(12) NOT NULL,
    operator_id BIGINT,
    operator_name VARCHAR(32) NOT NULL DEFAULT '',
    reason VARCHAR(200),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ck_user_tag_member_log_action CHECK (action IN ('add', 'remove', 'merge_in')),
    CONSTRAINT ck_user_tag_member_log_source CHECK (source IN ('auto', 'manual', 'merge'))
);

CREATE INDEX idx_tag_member_log_user ON user_tag_member_log (user_id, id DESC);
CREATE INDEX idx_tag_member_log_tag ON user_tag_member_log (tag_id, id DESC);

-- 成员日志只追加：数据库触发器拒绝 UPDATE / DELETE / TRUNCATE（含表属主与应用账号）。
CREATE FUNCTION user_tag_member_log_append_only() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'user_tag_member_log is append-only: % is not allowed', TG_OP
        USING ERRCODE = '55000';
END;
$$;

CREATE TRIGGER trg_user_tag_member_log_append_only
BEFORE UPDATE OR DELETE ON user_tag_member_log
FOR EACH ROW EXECUTE FUNCTION user_tag_member_log_append_only();

CREATE TRIGGER trg_user_tag_member_log_no_truncate
BEFORE TRUNCATE ON user_tag_member_log
FOR EACH STATEMENT EXECUTE FUNCTION user_tag_member_log_append_only();

CREATE TABLE user_tag_rule_run (
    id BIGSERIAL PRIMARY KEY,
    tag_id BIGINT NOT NULL REFERENCES user_tag(id),
    "trigger" VARCHAR(12) NOT NULL,
    status VARCHAR(12) NOT NULL,
    scanned INT NOT NULL DEFAULT 0,
    added INT NOT NULL DEFAULT 0,
    removed INT NOT NULL DEFAULT 0,
    error VARCHAR(500),
    started_at TIMESTAMPTZ NOT NULL,
    finished_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ck_user_tag_run_trigger CHECK ("trigger" IN ('event', 'schedule', 'manual', 'rule_save')),
    CONSTRAINT ck_user_tag_run_status CHECK (status IN ('running', 'success', 'failed')),
    CONSTRAINT ck_user_tag_run_counts CHECK (scanned >= 0 AND added >= 0 AND removed >= 0)
);

CREATE INDEX idx_tag_run_tag ON user_tag_rule_run (tag_id, id DESC);

INSERT INTO permission (code, name, type, parent_id, module, sort_no) VALUES
    ('tag:read', '查看标签', 'button', (SELECT id FROM permission WHERE code = 'user:menu'), 'user', 14),
    ('tag:manage', '管理标签', 'button', (SELECT id FROM permission WHERE code = 'user:menu'), 'user', 15),
    ('tag:assign', '用户打标', 'button', (SELECT id FROM permission WHERE code = 'user:menu'), 'user', 16)
ON CONFLICT (code) DO NOTHING;

-- 只读审计预置角色补充标签只读权限；超管由 is_super 与 PERMISSION_CATALOG 覆盖。
INSERT INTO role_permission (role_id, permission_id)
SELECT 5, id FROM permission WHERE code = 'tag:read'
ON CONFLICT DO NOTHING;
