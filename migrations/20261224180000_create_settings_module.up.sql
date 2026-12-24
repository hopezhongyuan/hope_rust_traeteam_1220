-- 09 设置模块：子账号、会话、角色、权限点、角色权限与只追加操作日志。
-- 关键约束：唯一超管、手机号哈希唯一、角色编码/名称唯一、权限码唯一、日志拒绝 UPDATE/DELETE。
-- 实现补充：admin_user.password_history（最近密码哈希，用于禁止复用最近 3 次）、role.updated_at（角色列表更新时间）
-- 已在 TECH.md 记录；未修改既有迁移。

CREATE TABLE role (
    id BIGSERIAL PRIMARY KEY,
    code VARCHAR(32) NOT NULL,
    name VARCHAR(20) NOT NULL,
    description VARCHAR(100) NOT NULL DEFAULT '',
    is_preset SMALLINT NOT NULL DEFAULT 0 CHECK (is_preset IN (0, 1)),
    is_system SMALLINT NOT NULL DEFAULT 0 CHECK (is_system IN (0, 1)),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_role_code UNIQUE (code),
    CONSTRAINT uk_role_name UNIQUE (name)
);

CREATE TABLE permission (
    id BIGSERIAL PRIMARY KEY,
    code VARCHAR(64) NOT NULL,
    name VARCHAR(40) NOT NULL,
    type VARCHAR(10) NOT NULL CHECK (type IN ('menu', 'button', 'api')),
    parent_id BIGINT REFERENCES permission(id) ON DELETE RESTRICT,
    module VARCHAR(20) NOT NULL,
    sort_no INT NOT NULL DEFAULT 0,
    CONSTRAINT uk_permission_code UNIQUE (code)
);

CREATE INDEX idx_permission_parent ON permission (parent_id, sort_no, id);

CREATE TABLE role_permission (
    role_id BIGINT NOT NULL REFERENCES role(id) ON DELETE CASCADE,
    permission_id BIGINT NOT NULL REFERENCES permission(id) ON DELETE CASCADE,
    CONSTRAINT pk_role_permission PRIMARY KEY (role_id, permission_id)
);

CREATE TABLE admin_user (
    id BIGSERIAL PRIMARY KEY,
    name VARCHAR(32) NOT NULL,
    phone_cipher TEXT NOT NULL,
    phone_hash CHAR(64) NOT NULL,
    phone_masked VARCHAR(20) NOT NULL,
    password_hash VARCHAR(100) NOT NULL,
    password_history JSONB NOT NULL DEFAULT '[]'::jsonb,
    role_id BIGINT NOT NULL REFERENCES role(id) ON DELETE RESTRICT,
    is_super SMALLINT NOT NULL DEFAULT 0 CHECK (is_super IN (0, 1)),
    status SMALLINT NOT NULL DEFAULT 1 CHECK (status IN (0, 1)),
    must_change_password SMALLINT NOT NULL DEFAULT 0 CHECK (must_change_password IN (0, 1)),
    failed_count SMALLINT NOT NULL DEFAULT 0,
    locked_until TIMESTAMPTZ,
    last_login_at TIMESTAMPTZ,
    last_login_ip INET,
    remark VARCHAR(100),
    disabled_at TIMESTAMPTZ,
    disabled_by BIGINT,
    disabled_reason VARCHAR(100),
    created_by BIGINT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ck_admin_failed CHECK (failed_count >= 0),
    CONSTRAINT ck_admin_is_super CHECK (is_super IN (0, 1))
);

CREATE UNIQUE INDEX uk_admin_phone_hash ON admin_user (phone_hash);
CREATE UNIQUE INDEX uk_admin_super ON admin_user (is_super) WHERE is_super = 1;
CREATE INDEX idx_admin_role ON admin_user (role_id);
CREATE INDEX idx_admin_status ON admin_user (status, created_at DESC);

CREATE TABLE admin_session (
    id BIGSERIAL PRIMARY KEY,
    admin_user_id BIGINT NOT NULL REFERENCES admin_user(id) ON DELETE CASCADE,
    token_hash CHAR(64) NOT NULL,
    issued_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    last_seen_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ,
    ip INET,
    user_agent VARCHAR(255),
    CONSTRAINT uk_admin_session_token UNIQUE (token_hash)
);

CREATE INDEX idx_admin_session_user ON admin_session (admin_user_id, revoked_at);

CREATE TABLE operation_log (
    id BIGSERIAL PRIMARY KEY,
    actor_id BIGINT,
    actor_name VARCHAR(32) NOT NULL DEFAULT '',
    actor_role VARCHAR(20) NOT NULL DEFAULT '',
    module VARCHAR(32) NOT NULL,
    action VARCHAR(40) NOT NULL,
    object_type VARCHAR(32) NOT NULL DEFAULT '',
    object_id VARCHAR(64),
    object_label VARCHAR(80),
    before_json JSONB,
    after_json JSONB,
    result SMALLINT NOT NULL CHECK (result IN (0, 1)),
    error_code VARCHAR(40),
    request_id VARCHAR(40),
    ip INET,
    user_agent VARCHAR(255),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_log_created ON operation_log (created_at DESC);
CREATE INDEX idx_log_actor ON operation_log (actor_id, created_at DESC);
CREATE INDEX idx_log_module ON operation_log (module, created_at DESC);

-- 操作日志只追加：数据库层拒绝任何 UPDATE / DELETE / TRUNCATE，应用账号亦不授予改删权限。
CREATE FUNCTION operation_log_append_only() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'operation_log is append-only: % is not allowed', TG_OP
        USING ERRCODE = '55000';
END;
$$;

CREATE TRIGGER trg_operation_log_append_only
BEFORE UPDATE OR DELETE ON operation_log
FOR EACH ROW EXECUTE FUNCTION operation_log_append_only();

CREATE TRIGGER trg_operation_log_no_truncate
BEFORE TRUNCATE ON operation_log
FOR EACH STATEMENT EXECUTE FUNCTION operation_log_append_only();

-- 预置五类角色：超管为系统内置，其余预置角色可调权限、不可删除或改编码。
INSERT INTO role (id, code, name, description, is_preset, is_system) VALUES
    (1, 'super_admin', '超管', '系统内置唯一超级管理员，拥有全部权限', 1, 1),
    (2, 'product_ops', '商品运营', '可维护商品与分类、上传素材、查看用户基础资料', 1, 0),
    (3, 'order_cs', '订单客服', '订单查看、发货与售后处理', 1, 0),
    (4, 'finance', '财务', '退款、提现与数据导出', 1, 0),
    (5, 'audit_readonly', '只读审计', '全模块只读查看', 1, 0);
SELECT setval(pg_get_serial_sequence('role', 'id'), 5);

-- 权限树：菜单节点为结构码（type=menu，仅作树结构、不作鉴权），业务码为权威清单（type=button）。
INSERT INTO permission (code, name, type, parent_id, module, sort_no) VALUES
    ('user:menu', '用户管理', 'menu', NULL, 'user', 10),
    ('product:menu', '商品管理', 'menu', NULL, 'product', 20),
    ('order:menu', '订单管理', 'menu', NULL, 'order', 30),
    ('distribution:menu', '分销管理', 'menu', NULL, 'distribution', 40),
    ('asset:menu', '素材管理', 'menu', NULL, 'asset', 50),
    ('decoration:menu', '店铺装修', 'menu', NULL, 'decoration', 60),
    ('analytics:menu', '数据分析', 'menu', NULL, 'analytics', 70),
    ('inventory:menu', '库存管理', 'menu', NULL, 'inventory', 80),
    ('setting:menu', '系统设置', 'menu', NULL, 'setting', 90),
    ('marketing:menu', '营销管理', 'menu', NULL, 'marketing', 100);

INSERT INTO permission (code, name, type, parent_id, module, sort_no) VALUES
    ('user:read', '查看用户', 'button', (SELECT id FROM permission WHERE code = 'user:menu'), 'user', 11),
    ('user:write', '禁用 / 启用用户', 'button', (SELECT id FROM permission WHERE code = 'user:menu'), 'user', 12),
    ('user:phone:read', '查看完整手机号', 'button', (SELECT id FROM permission WHERE code = 'user:menu'), 'user', 13),
    ('product:write', '编辑商品与 SKU', 'button', (SELECT id FROM permission WHERE code = 'product:menu'), 'product', 21),
    ('product:schedule', '定时上下架', 'button', (SELECT id FROM permission WHERE code = 'product:menu'), 'product', 22),
    ('order:read', '查看订单', 'button', (SELECT id FROM permission WHERE code = 'order:menu'), 'order', 31),
    ('order:ship', '订单发货', 'button', (SELECT id FROM permission WHERE code = 'order:menu'), 'order', 32),
    ('order:refund', '订单退款', 'button', (SELECT id FROM permission WHERE code = 'order:menu'), 'order', 33),
    ('order:aftersale', '售后处理', 'button', (SELECT id FROM permission WHERE code = 'order:menu'), 'order', 34),
    ('distribution:read', '查看分销', 'button', (SELECT id FROM permission WHERE code = 'distribution:menu'), 'distribution', 41),
    ('distribution:config', '分销配置', 'button', (SELECT id FROM permission WHERE code = 'distribution:menu'), 'distribution', 42),
    ('distribution:manage', '分销员管理', 'button', (SELECT id FROM permission WHERE code = 'distribution:menu'), 'distribution', 43),
    ('distribution:withdraw', '提现审核', 'button', (SELECT id FROM permission WHERE code = 'distribution:menu'), 'distribution', 44),
    ('asset:read', '查看素材', 'button', (SELECT id FROM permission WHERE code = 'asset:menu'), 'asset', 51),
    ('asset:upload', '上传素材', 'button', (SELECT id FROM permission WHERE code = 'asset:menu'), 'asset', 52),
    ('asset:manage', '管理素材', 'button', (SELECT id FROM permission WHERE code = 'asset:menu'), 'asset', 53),
    ('decoration:read', '查看装修', 'button', (SELECT id FROM permission WHERE code = 'decoration:menu'), 'decoration', 61),
    ('decoration:edit', '编辑草稿', 'button', (SELECT id FROM permission WHERE code = 'decoration:menu'), 'decoration', 62),
    ('decoration:publish', '发布与回滚', 'button', (SELECT id FROM permission WHERE code = 'decoration:menu'), 'decoration', 63),
    ('shop:manage', '店铺信息与条款', 'button', (SELECT id FROM permission WHERE code = 'decoration:menu'), 'decoration', 64),
    ('analytics:read', '查看数据', 'button', (SELECT id FROM permission WHERE code = 'analytics:menu'), 'analytics', 71),
    ('analytics:export', '导出数据', 'button', (SELECT id FROM permission WHERE code = 'analytics:menu'), 'analytics', 72),
    ('inventory:read', '查看库存', 'button', (SELECT id FROM permission WHERE code = 'inventory:menu'), 'inventory', 81),
    ('inventory:in', '入库管理', 'button', (SELECT id FROM permission WHERE code = 'inventory:menu'), 'inventory', 82),
    ('inventory:out', '出库管理', 'button', (SELECT id FROM permission WHERE code = 'inventory:menu'), 'inventory', 83),
    ('inventory:stocktake', '盘点', 'button', (SELECT id FROM permission WHERE code = 'inventory:menu'), 'inventory', 84),
    ('role:write', '角色与权限', 'button', (SELECT id FROM permission WHERE code = 'setting:menu'), 'setting', 91),
    ('marketing:read', '查看营销', 'button', (SELECT id FROM permission WHERE code = 'marketing:menu'), 'marketing', 101),
    ('marketing:config', '营销配置', 'button', (SELECT id FROM permission WHERE code = 'marketing:menu'), 'marketing', 102),
    ('marketing:coupon', '优惠券管理', 'button', (SELECT id FROM permission WHERE code = 'marketing:menu'), 'marketing', 103),
    ('marketing:community', '社群营销', 'button', (SELECT id FROM permission WHERE code = 'marketing:menu'), 'marketing', 104);

SELECT setval(pg_get_serial_sequence('permission', 'id'), (SELECT MAX(id) FROM permission));

INSERT INTO role_permission (role_id, permission_id)
SELECT 1, id FROM permission WHERE type <> 'menu';

INSERT INTO role_permission (role_id, permission_id)
SELECT 2, id FROM permission WHERE code IN (
    'product:write', 'product:schedule', 'asset:read', 'asset:upload', 'asset:manage', 'user:read'
);

INSERT INTO role_permission (role_id, permission_id)
SELECT 3, id FROM permission WHERE code IN (
    'order:read', 'order:ship', 'order:aftersale', 'user:read'
);

INSERT INTO role_permission (role_id, permission_id)
SELECT 4, id FROM permission WHERE code IN (
    'order:read', 'order:refund', 'analytics:read', 'analytics:export',
    'distribution:read', 'distribution:withdraw'
);

INSERT INTO role_permission (role_id, permission_id)
SELECT 5, id FROM permission WHERE code IN (
    'user:read', 'order:read', 'distribution:read', 'asset:read', 'decoration:read',
    'analytics:read', 'inventory:read', 'marketing:read'
);
