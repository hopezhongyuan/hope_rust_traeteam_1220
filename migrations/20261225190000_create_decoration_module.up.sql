-- 06 装修模块：微页面、区块、版本快照、底部导航、主题、店铺信息、条款版本与同意记录。
-- 独立迁移；跨模块引用（user / product / category / asset）均为逻辑关联，不建跨模块外键。

CREATE TABLE micro_page (
    id BIGSERIAL PRIMARY KEY,
    name VARCHAR(30) NOT NULL,
    status VARCHAR(12) NOT NULL DEFAULT 'draft'
        CHECK (status IN ('draft', 'published', 'offline')),
    is_home BOOLEAN NOT NULL DEFAULT FALSE,
    draft_json JSONB NOT NULL DEFAULT '[]'::jsonb,
    published_version_id BIGINT,
    has_unpublished BOOLEAN NOT NULL DEFAULT FALSE,
    version BIGINT NOT NULL DEFAULT 0 CHECK (version >= 0),
    created_by BIGINT NOT NULL DEFAULT 0,
    updated_by BIGINT NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    published_at TIMESTAMPTZ,
    deleted_at TIMESTAMPTZ,
    deleted_by BIGINT
);

CREATE UNIQUE INDEX uk_page_home ON micro_page (is_home) WHERE is_home;
CREATE INDEX idx_page_status_updated ON micro_page (status, updated_at DESC);
CREATE INDEX idx_page_updated ON micro_page (updated_at DESC, id DESC);

CREATE TABLE page_block (
    id BIGSERIAL PRIMARY KEY,
    page_id BIGINT NOT NULL REFERENCES micro_page(id) ON DELETE CASCADE,
    type VARCHAR(16) NOT NULL
        CHECK (type IN ('banner', 'image', 'goods', 'category', 'richtext', 'coupon', 'notice')),
    sort INT NOT NULL DEFAULT 0 CHECK (sort >= 0),
    props JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_block_page ON page_block (page_id, sort);

CREATE TABLE page_version (
    id BIGSERIAL PRIMARY KEY,
    page_id BIGINT NOT NULL REFERENCES micro_page(id) ON DELETE CASCADE,
    version_no INT NOT NULL CHECK (version_no > 0),
    snapshot JSONB NOT NULL,
    block_count INT NOT NULL DEFAULT 0 CHECK (block_count >= 0),
    published_by BIGINT NOT NULL DEFAULT 0,
    published_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    op_key VARCHAR(64),
    CONSTRAINT uk_version_no UNIQUE (page_id, version_no)
);

CREATE UNIQUE INDEX uk_version_op_key ON page_version (page_id, op_key) WHERE op_key IS NOT NULL;
CREATE INDEX idx_version_page ON page_version (page_id, published_at DESC);
CREATE INDEX idx_version_page_no ON page_version (page_id, version_no DESC);

CREATE TABLE nav_config (
    id BIGSERIAL PRIMARY KEY,
    items JSONB NOT NULL DEFAULT '[]'::jsonb,
    published_items JSONB NOT NULL DEFAULT '[]'::jsonb,
    status VARCHAR(12) NOT NULL DEFAULT 'draft'
        CHECK (status IN ('draft', 'published')),
    has_unpublished BOOLEAN NOT NULL DEFAULT FALSE,
    published_at TIMESTAMPTZ,
    updated_by BIGINT,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE theme_config (
    id BIGSERIAL PRIMARY KEY,
    primary_color CHAR(7) NOT NULL CHECK (primary_color ~ '^#[0-9A-Fa-f]{6}$'),
    light_color CHAR(7) NOT NULL CHECK (light_color ~ '^#[0-9A-Fa-f]{6}$'),
    dark_color CHAR(7) NOT NULL CHECK (dark_color ~ '^#[0-9A-Fa-f]{6}$'),
    updated_by BIGINT,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE shop_profile (
    id BIGSERIAL PRIMARY KEY,
    name VARCHAR(20) NOT NULL CHECK (char_length(btrim(name)) > 0),
    logo_asset_id BIGINT,
    logo_url VARCHAR(512),
    intro VARCHAR(100) NOT NULL DEFAULT '',
    service_phone VARCHAR(20) NOT NULL,
    business_hours VARCHAR(24) NOT NULL,
    updated_by BIGINT,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE terms_version (
    id BIGSERIAL PRIMARY KEY,
    doc_type VARCHAR(12) NOT NULL CHECK (doc_type IN ('agreement', 'privacy')),
    version_no VARCHAR(16) NOT NULL CHECK (version_no ~ '^v[0-9]+$'),
    title VARCHAR(60) NOT NULL,
    content TEXT NOT NULL,
    status VARCHAR(12) NOT NULL DEFAULT 'current'
        CHECK (status IN ('draft', 'current', 'history')),
    published_by BIGINT,
    published_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_terms_version UNIQUE (doc_type, version_no)
);

CREATE UNIQUE INDEX uk_terms_current ON terms_version (doc_type) WHERE status = 'current';

CREATE TABLE terms_consent (
    id BIGSERIAL PRIMARY KEY,
    user_id BIGINT NOT NULL,
    doc_type VARCHAR(12) NOT NULL CHECK (doc_type IN ('agreement', 'privacy')),
    version_id BIGINT NOT NULL REFERENCES terms_version(id) ON DELETE RESTRICT,
    version_no VARCHAR(16) NOT NULL,
    agreed_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    ip VARCHAR(45) NOT NULL,
    source VARCHAR(32) NOT NULL,
    CONSTRAINT uk_consent_user UNIQUE (user_id, version_id)
);

CREATE INDEX idx_consent_doc_version ON terms_consent (doc_type, version_id, agreed_at DESC);
CREATE INDEX idx_consent_user ON terms_consent (user_id, doc_type);

-- 条款内容发布后不可修改（仅允许 current -> history 状态流转与 updated_at 刷新）。
CREATE FUNCTION decoration_terms_version_immutable() RETURNS TRIGGER AS $$
BEGIN
    IF NEW.doc_type IS DISTINCT FROM OLD.doc_type
        OR NEW.version_no IS DISTINCT FROM OLD.version_no
        OR NEW.title IS DISTINCT FROM OLD.title
        OR NEW.content IS DISTINCT FROM OLD.content
        OR NEW.published_by IS DISTINCT FROM OLD.published_by
        OR NEW.published_at IS DISTINCT FROM OLD.published_at THEN
        RAISE EXCEPTION 'terms_version content is immutable after publish' USING ERRCODE = '55000';
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER trg_terms_version_immutable
    BEFORE UPDATE ON terms_version
    FOR EACH ROW EXECUTE FUNCTION decoration_terms_version_immutable();

-- 同意记录永久保留，仅追加：拒绝 UPDATE / DELETE / TRUNCATE。
CREATE FUNCTION decoration_consent_append_only() RETURNS TRIGGER AS $$
BEGIN
    RAISE EXCEPTION 'terms_consent is append-only' USING ERRCODE = '55000';
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER trg_terms_consent_append_only
    BEFORE UPDATE OR DELETE ON terms_consent
    FOR EACH ROW EXECUTE FUNCTION decoration_consent_append_only();

CREATE TRIGGER trg_terms_consent_no_truncate
    BEFORE TRUNCATE ON terms_consent
    FOR EACH STATEMENT EXECUTE FUNCTION decoration_consent_append_only();

-- 预置单例配置与唯一内置首页（占 1 个页面名额）。
INSERT INTO nav_config (items, published_items, status, has_unpublished, updated_by)
VALUES ('[]'::jsonb, '[]'::jsonb, 'draft', FALSE, NULL);

-- 默认主色 #0071E3，派生色按 HSL 亮度 ±8% 计算（浅 #0D85FF / 深 #005DBA）。
INSERT INTO theme_config (primary_color, light_color, dark_color, updated_by)
VALUES ('#0071E3', '#0D85FF', '#005DBA', NULL);

INSERT INTO shop_profile (name, logo_asset_id, logo_url, intro, service_phone, business_hours, updated_by)
VALUES ('HOPE 严选', NULL, NULL, '专注基础款与通勤穿搭，全场满 99 包邮。', '400-820-1188', '09:00-22:00', NULL);

-- 内置首页初始为已发布空白装修（v1，0 区块），小程序首页在未配置内容时也能降级打开。
INSERT INTO micro_page (name, status, is_home, draft_json, has_unpublished, created_by, updated_by, published_at)
VALUES ('首页（默认）', 'published', TRUE, '[]'::jsonb, FALSE, 0, 0, now());

INSERT INTO page_version (page_id, version_no, snapshot, block_count, published_by, published_at)
SELECT p.id,
       1,
       jsonb_build_object(
           'blocks', '[]'::jsonb,
           'theme_ref', jsonb_build_object(
               'theme_config_id', t.id,
               'primary_color', t.primary_color
           )
       ),
       0,
       0,
       now()
FROM micro_page p CROSS JOIN LATERAL (SELECT id, primary_color FROM theme_config ORDER BY id LIMIT 1) t
WHERE p.is_home = TRUE;

UPDATE micro_page
SET published_version_id = (
    SELECT v.id FROM page_version v WHERE v.page_id = micro_page.id ORDER BY v.version_no DESC LIMIT 1
)
WHERE is_home = TRUE;
