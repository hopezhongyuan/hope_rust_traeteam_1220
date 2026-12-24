-- 02 用户模块：用户主档、第三方绑定、等级值、积分/余额账户与流水、状态审计、C 端会话、
-- 微信登录 code 使用记录与超期流水归档表。
-- 清单元数据：手机号全局唯一（phone_hash）、openid 唯一、user_no 唯一、流水幂等键唯一、
-- 账户余额 CHECK >= 0、流水只追加（UPDATE/DELETE/TRUNCATE 拒绝；归档任务在白名单 GUC 下清理）。
-- 实现补充：user_session / wechat_code_usage / *_ledger_archive 为鉴权、code 单次有效与
-- 2 年归档所需辅助表，已在 TECH.md 记录；未修改既有迁移。

CREATE SEQUENCE user_no_seq START WITH 100001;

-- 等级值：02 只读；升级与保级规则归 10 营销。等级名在用户主档做快照。
CREATE TABLE user_level (
    level_value SMALLINT PRIMARY KEY,
    level_name VARCHAR(20) NOT NULL,
    sort_no INT NOT NULL DEFAULT 0,
    status SMALLINT NOT NULL DEFAULT 1 CHECK (status IN (0, 1)),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

INSERT INTO user_level (level_value, level_name, sort_no, status) VALUES
    (1, '普通会员', 10, 1),
    (2, '银卡会员', 20, 1),
    (3, '金卡会员', 30, 1),
    (4, '钻石会员', 40, 1);

CREATE TABLE "user" (
    id BIGSERIAL PRIMARY KEY,
    user_no VARCHAR(16) NOT NULL,
    nickname VARCHAR(32) NOT NULL DEFAULT '微信用户',
    avatar_url VARCHAR(512) NOT NULL DEFAULT '/assets/default-avatar.png',
    phone_cipher TEXT NOT NULL,
    phone_hash CHAR(64) NOT NULL,
    phone_masked VARCHAR(20) NOT NULL,
    level_value SMALLINT NOT NULL DEFAULT 1 REFERENCES user_level(level_value) ON DELETE RESTRICT,
    level_name VARCHAR(20) NOT NULL DEFAULT '普通会员',
    status SMALLINT NOT NULL DEFAULT 1,
    registered_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_login_at TIMESTAMPTZ,
    disabled_at TIMESTAMPTZ,
    disabled_by BIGINT,
    disabled_reason VARCHAR(100),
    version INT NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_user_no UNIQUE (user_no),
    CONSTRAINT uk_user_phone_hash UNIQUE (phone_hash),
    CONSTRAINT ck_user_status CHECK (status IN (0, 1)),
    CONSTRAINT ck_user_user_no CHECK (user_no ~ '^U[0-9]{6}$'),
    CONSTRAINT ck_user_nickname_len CHECK (char_length(nickname) BETWEEN 2 AND 20)
);

CREATE INDEX idx_user_status_registered ON "user" (status, registered_at DESC, id DESC);
CREATE INDEX idx_user_registered ON "user" (registered_at DESC, id DESC);
CREATE INDEX idx_user_level ON "user" (level_value);

CREATE TABLE user_identity (
    id BIGSERIAL PRIMARY KEY,
    user_id BIGINT NOT NULL REFERENCES "user"(id) ON DELETE RESTRICT,
    provider VARCHAR(16) NOT NULL DEFAULT 'wechat',
    openid VARCHAR(64) NOT NULL,
    unionid VARCHAR(64),
    bound_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    unbound_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_identity_openid UNIQUE (openid),
    CONSTRAINT ck_identity_provider CHECK (provider IN ('wechat')),
    CONSTRAINT ck_identity_openid_len CHECK (char_length(openid) BETWEEN 1 AND 64)
);

CREATE INDEX idx_identity_unionid ON user_identity (unionid);
CREATE INDEX idx_identity_user ON user_identity (user_id, unbound_at);

CREATE TABLE point_account (
    user_id BIGINT PRIMARY KEY REFERENCES "user"(id) ON DELETE RESTRICT,
    balance INT NOT NULL DEFAULT 0,
    total_earned INT NOT NULL DEFAULT 0,
    total_spent INT NOT NULL DEFAULT 0,
    version INT NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ck_point_balance_non_negative CHECK (balance >= 0),
    CONSTRAINT ck_point_earned_non_negative CHECK (total_earned >= 0),
    CONSTRAINT ck_point_spent_non_negative CHECK (total_spent >= 0)
);

CREATE TABLE point_ledger (
    id BIGSERIAL PRIMARY KEY,
    user_id BIGINT NOT NULL REFERENCES "user"(id) ON DELETE RESTRICT,
    change_amount INT NOT NULL,
    balance_after INT NOT NULL,
    biz_type VARCHAR(32) NOT NULL,
    biz_id VARCHAR(64) NOT NULL,
    idempotency_key VARCHAR(64) NOT NULL,
    remark VARCHAR(200),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_point_idem UNIQUE (idempotency_key),
    CONSTRAINT ck_point_ledger_change_non_zero CHECK (change_amount <> 0),
    CONSTRAINT ck_point_ledger_balance_after_non_negative CHECK (balance_after >= 0)
);

CREATE INDEX idx_point_ledger_user ON point_ledger (user_id, id DESC);

CREATE TABLE balance_account (
    user_id BIGINT PRIMARY KEY REFERENCES "user"(id) ON DELETE RESTRICT,
    balance_cents BIGINT NOT NULL DEFAULT 0,
    version INT NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ck_balance_non_negative CHECK (balance_cents >= 0)
);

CREATE TABLE balance_ledger (
    id BIGSERIAL PRIMARY KEY,
    user_id BIGINT NOT NULL REFERENCES "user"(id) ON DELETE RESTRICT,
    change_cents BIGINT NOT NULL,
    balance_after_cents BIGINT NOT NULL,
    biz_type VARCHAR(32) NOT NULL,
    biz_id VARCHAR(64) NOT NULL,
    idempotency_key VARCHAR(80) NOT NULL,
    remark VARCHAR(200),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_balance_idem UNIQUE (idempotency_key),
    CONSTRAINT ck_balance_ledger_type CHECK (biz_type IN ('commission', 'commission_reversal')),
    CONSTRAINT ck_balance_ledger_change_non_zero CHECK (change_cents <> 0),
    CONSTRAINT ck_balance_ledger_balance_after_non_negative CHECK (balance_after_cents >= 0)
);

CREATE INDEX idx_balance_ledger_user ON balance_ledger (user_id, id DESC);

CREATE TABLE user_status_log (
    id BIGSERIAL PRIMARY KEY,
    user_id BIGINT NOT NULL REFERENCES "user"(id) ON DELETE RESTRICT,
    action VARCHAR(16) NOT NULL CHECK (action IN ('disable', 'enable', 'rebind', 'login', 'profile_update')),
    reason VARCHAR(100),
    operator_id BIGINT,
    operator_name VARCHAR(32) NOT NULL DEFAULT 'system',
    before_status SMALLINT,
    after_status SMALLINT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_user_status_log_user ON user_status_log (user_id, id DESC);

-- C 端登录态：7 天绝对到期；禁用/换绑撤销会话；请求级校验用户状态。
CREATE TABLE user_session (
    id BIGSERIAL PRIMARY KEY,
    user_id BIGINT NOT NULL REFERENCES "user"(id) ON DELETE CASCADE,
    token_hash CHAR(64) NOT NULL,
    issued_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    last_seen_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ,
    ip INET,
    user_agent VARCHAR(255),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_user_session_token UNIQUE (token_hash)
);

CREATE INDEX idx_user_session_user ON user_session (user_id, revoked_at);

-- 微信登录 code / 手机号 code 单次使用（5 分钟）记录，防重放。
CREATE TABLE wechat_code_usage (
    code_hash CHAR(64) PRIMARY KEY,
    purpose VARCHAR(16) NOT NULL CHECK (purpose IN ('login', 'phone')),
    used_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX idx_wechat_code_expires ON wechat_code_usage (expires_at);

-- 超期流水归档：仅保留 2 年在线；归档行只追加保存于归档表，账户余额与累计值不变。
CREATE TABLE point_ledger_archive (
    id BIGINT PRIMARY KEY,
    user_id BIGINT NOT NULL,
    change_amount INT NOT NULL,
    balance_after INT NOT NULL,
    biz_type VARCHAR(32) NOT NULL,
    biz_id VARCHAR(64) NOT NULL,
    idempotency_key VARCHAR(64) NOT NULL,
    remark VARCHAR(200),
    created_at TIMESTAMPTZ NOT NULL,
    archived_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_point_ledger_archive_user ON point_ledger_archive (user_id, id DESC);

CREATE TABLE balance_ledger_archive (
    id BIGINT PRIMARY KEY,
    user_id BIGINT NOT NULL,
    change_cents BIGINT NOT NULL,
    balance_after_cents BIGINT NOT NULL,
    biz_type VARCHAR(32) NOT NULL,
    biz_id VARCHAR(64) NOT NULL,
    idempotency_key VARCHAR(80) NOT NULL,
    remark VARCHAR(200),
    created_at TIMESTAMPTZ NOT NULL,
    archived_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_balance_ledger_archive_user ON balance_ledger_archive (user_id, id DESC);

-- 流水只追加：拒绝 UPDATE；DELETE 仅在归档任务显式设置 app.ledger_archive = 'on' 时放行；拒绝 TRUNCATE。
CREATE FUNCTION ledger_append_only() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'UPDATE' THEN
        RAISE EXCEPTION '% is append-only: UPDATE is not allowed', TG_TABLE_NAME
            USING ERRCODE = '55000';
    END IF;
    IF TG_OP = 'DELETE' THEN
        IF current_setting('app.ledger_archive', true) IS DISTINCT FROM 'on' THEN
            RAISE EXCEPTION '% is append-only: DELETE is not allowed', TG_TABLE_NAME
                USING ERRCODE = '55000';
        END IF;
        RETURN OLD;
    END IF;
    RAISE EXCEPTION '% is append-only: % is not allowed', TG_TABLE_NAME, TG_OP
        USING ERRCODE = '55000';
END;
$$;

CREATE TRIGGER trg_point_ledger_append_only
BEFORE UPDATE OR DELETE ON point_ledger
FOR EACH ROW EXECUTE FUNCTION ledger_append_only();

CREATE TRIGGER trg_point_ledger_no_truncate
BEFORE TRUNCATE ON point_ledger
FOR EACH STATEMENT EXECUTE FUNCTION ledger_append_only();

CREATE TRIGGER trg_balance_ledger_append_only
BEFORE UPDATE OR DELETE ON balance_ledger
FOR EACH ROW EXECUTE FUNCTION ledger_append_only();

CREATE TRIGGER trg_balance_ledger_no_truncate
BEFORE TRUNCATE ON balance_ledger
FOR EACH STATEMENT EXECUTE FUNCTION ledger_append_only();
