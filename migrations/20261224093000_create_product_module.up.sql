-- 01 商品模块：分类、商品、规格项、规格值、SKU、SKU-规格值关系。
-- 库存值不在 01 落库（唯一源为 08 台账）；sku.initial_stock 仅保存草稿态初始库存输入。
-- 草稿允许字段暂不完整（AC-N-03 / P01-PRD-04），必填完整性在保存并上架时按 BR-PRD-04 校验。

CREATE TABLE category (
    id BIGSERIAL PRIMARY KEY,
    parent_id BIGINT REFERENCES category(id),
    level SMALLINT NOT NULL CHECK (level IN (1, 2)),
    name VARCHAR(20) NOT NULL,
    sort_no INT NOT NULL DEFAULT 100,
    status SMALLINT NOT NULL DEFAULT 1 CHECK (status IN (0, 1)),
    image_url VARCHAR(512),
    image_asset_id BIGINT,
    deleted_at TIMESTAMPTZ,
    deleted_by BIGINT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_by BIGINT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_by BIGINT NOT NULL,
    CONSTRAINT ck_category_level_parent CHECK (
        (level = 1 AND parent_id IS NULL) OR (level = 2 AND parent_id IS NOT NULL)
    )
);

-- 同级不重名；用 COALESCE 保证一级分类（parent_id IS NULL）也受唯一约束。
CREATE UNIQUE INDEX uk_category_name
    ON category (COALESCE(parent_id, 0), name)
    WHERE deleted_at IS NULL;
CREATE INDEX idx_category_parent ON category (parent_id, sort_no);

CREATE TABLE product (
    id BIGSERIAL PRIMARY KEY,
    spu_code VARCHAR(32),
    name VARCHAR(60) NOT NULL,
    category_id BIGINT REFERENCES category(id),
    main_image_url VARCHAR(512),
    main_image_asset_id BIGINT,
    image_urls JSONB NOT NULL DEFAULT '[]'::jsonb,
    image_asset_ids JSONB NOT NULL DEFAULT '[]'::jsonb,
    detail_html TEXT NOT NULL DEFAULT '',
    status VARCHAR(16) NOT NULL DEFAULT 'draft'
        CHECK (status IN ('draft', 'on_sale', 'off_sale')),
    scheduled_action VARCHAR(16)
        CHECK (scheduled_action IS NULL OR scheduled_action IN ('on_sale', 'off_sale')),
    scheduled_at TIMESTAMPTZ,
    schedule_failed_at TIMESTAMPTZ,
    schedule_fail_reason TEXT,
    price_min_cents INT CHECK (price_min_cents IS NULL OR (price_min_cents >= 1 AND price_min_cents <= 999999999)),
    price_max_cents INT CHECK (price_max_cents IS NULL OR (price_max_cents >= 1 AND price_max_cents <= 999999999)),
    sku_count INT NOT NULL DEFAULT 0,
    published_at TIMESTAMPTZ,
    off_shelf_at TIMESTAMPTZ,
    exclude_member_discount BOOLEAN NOT NULL DEFAULT false,
    version INT NOT NULL DEFAULT 0,
    deleted_at TIMESTAMPTZ,
    deleted_by BIGINT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_by BIGINT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_by BIGINT NOT NULL
);

-- 含软删行唯一，保证 SPU 编码软删后仍占用、不复用。
CREATE UNIQUE INDEX uk_product_spu_code ON product (spu_code);
CREATE INDEX idx_product_category_status ON product (category_id, status, deleted_at);
CREATE INDEX idx_product_updated ON product (updated_at DESC);
CREATE INDEX idx_product_published
    ON product (published_at DESC)
    WHERE status = 'on_sale' AND deleted_at IS NULL;
CREATE INDEX idx_product_schedule
    ON product (scheduled_at)
    WHERE scheduled_action IS NOT NULL;

CREATE TABLE spec_group (
    id BIGSERIAL PRIMARY KEY,
    product_id BIGINT NOT NULL REFERENCES product(id),
    name VARCHAR(6) NOT NULL,
    sort_no INT NOT NULL DEFAULT 0,
    deleted_at TIMESTAMPTZ,
    deleted_by BIGINT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_by BIGINT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_by BIGINT NOT NULL
);

CREATE INDEX idx_spec_group_product ON spec_group (product_id) WHERE deleted_at IS NULL;

CREATE TABLE spec_value (
    id BIGSERIAL PRIMARY KEY,
    group_id BIGINT NOT NULL REFERENCES spec_group(id),
    value VARCHAR(12) NOT NULL,
    sort_no INT NOT NULL DEFAULT 0,
    deleted_at TIMESTAMPTZ,
    deleted_by BIGINT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_by BIGINT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_by BIGINT NOT NULL
);

CREATE INDEX idx_spec_value_group ON spec_value (group_id) WHERE deleted_at IS NULL;

CREATE TABLE sku (
    id BIGSERIAL PRIMARY KEY,
    product_id BIGINT NOT NULL REFERENCES product(id),
    code VARCHAR(32),
    price_cents INT CHECK (price_cents IS NULL OR (price_cents >= 1 AND price_cents <= 999999999)),
    initial_stock INT CHECK (initial_stock IS NULL OR (initial_stock >= 0 AND initial_stock <= 999)),
    spec_text VARCHAR(120) NOT NULL DEFAULT '',
    deleted_at TIMESTAMPTZ,
    deleted_by BIGINT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_by BIGINT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_by BIGINT NOT NULL
);

-- 含软删行唯一，保证 SKU 编码软删后不复用。
CREATE UNIQUE INDEX uk_sku_code ON sku (code);
CREATE INDEX idx_sku_product ON sku (product_id, deleted_at);

CREATE TABLE sku_spec_value (
    sku_id BIGINT NOT NULL REFERENCES sku(id),
    spec_value_id BIGINT NOT NULL REFERENCES spec_value(id),
    PRIMARY KEY (sku_id, spec_value_id)
);

CREATE INDEX idx_sku_spec_value_value ON sku_spec_value (spec_value_id);
