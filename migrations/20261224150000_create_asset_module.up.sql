-- 05 素材模块：分组、素材、引用关系、上传任务。
-- 分组单层且名称唯一；素材软删保留 30 天；引用唯一键防重复计数；上传任务按幂等键唯一。
-- 实现补充：upload_task 增加 created_by（并发上限按账号统计）与 file_name（默认素材名），已在 TECH.md 记录。

CREATE TABLE asset_group (
    id BIGSERIAL PRIMARY KEY,
    name VARCHAR(20) NOT NULL,
    sort INT NOT NULL DEFAULT 0,
    asset_count INT NOT NULL DEFAULT 0 CHECK (asset_count >= 0),
    created_by BIGINT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_group_name UNIQUE (name)
);

CREATE TABLE asset (
    id BIGSERIAL PRIMARY KEY,
    group_id BIGINT REFERENCES asset_group(id) ON DELETE SET NULL,
    name VARCHAR(60) NOT NULL,
    object_key VARCHAR(255) NOT NULL,
    url VARCHAR(512) NOT NULL,
    mime VARCHAR(32) NOT NULL CHECK (mime IN ('image/jpeg', 'image/png', 'image/webp')),
    ext VARCHAR(8) NOT NULL CHECK (ext IN ('jpg', 'png', 'webp')),
    bytes INT NOT NULL CHECK (bytes > 0 AND bytes <= 5242880),
    width INT NOT NULL CHECK (width > 0),
    height INT NOT NULL CHECK (height > 0),
    ref_count INT NOT NULL DEFAULT 0 CHECK (ref_count >= 0),
    uploaded_by BIGINT NOT NULL,
    status VARCHAR(12) NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'deleted')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    deleted_at TIMESTAMPTZ,
    deleted_by BIGINT,
    CONSTRAINT uk_asset_key UNIQUE (object_key)
);

CREATE INDEX idx_asset_group ON asset (group_id, status, created_at DESC);
CREATE INDEX idx_asset_status ON asset (status, created_at DESC);

CREATE TABLE asset_reference (
    id BIGSERIAL PRIMARY KEY,
    asset_id BIGINT NOT NULL REFERENCES asset(id) ON DELETE CASCADE,
    module VARCHAR(16) NOT NULL
        CHECK (module IN ('product', 'category', 'decoration', 'marketing', 'community')),
    target_type VARCHAR(24) NOT NULL,
    target_id BIGINT NOT NULL,
    target_no VARCHAR(32),
    field VARCHAR(24) NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_ref_unique UNIQUE (asset_id, module, target_type, target_id, field)
);

CREATE INDEX idx_ref_asset ON asset_reference (asset_id);

CREATE TABLE upload_task (
    id BIGSERIAL PRIMARY KEY,
    idempotency_key VARCHAR(64) NOT NULL,
    object_key VARCHAR(255) NOT NULL,
    file_name VARCHAR(255) NOT NULL DEFAULT '',
    status VARCHAR(12) NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'success', 'failed')),
    error_code VARCHAR(32),
    asset_id BIGINT REFERENCES asset(id) ON DELETE SET NULL,
    created_by BIGINT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_task_idem UNIQUE (idempotency_key)
);

CREATE INDEX idx_task_owner_status ON upload_task (created_by, status, updated_at DESC);
CREATE INDEX idx_task_object_key ON upload_task (object_key);
