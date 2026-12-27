-- 09 设置 · 平台参数：字段名主键的密文配置表 + 读取权限码 platform:read。
-- 值统一以 AES-256-GCM 密文落库（cipher_text 格式 `v1:<nonce_hex>:<cipher_hex>`），
-- metadata 仅保存证书/密钥的非敏感结构元数据（证书序列号、有效期、RSA 位数、指纹等）。
-- 审计复用既有 operation_log（module = 'platform'），不在本迁移新增审计表。
-- 写操作不设权限码，服务端按 admin_user.is_super = 1 强制；platform:read 为菜单型只读权限。

CREATE TABLE platform_config (
    field VARCHAR(64) PRIMARY KEY,
    group_code VARCHAR(16) NOT NULL,
    cipher_text TEXT NOT NULL,
    metadata JSONB NOT NULL DEFAULT '{}'::jsonb,
    version INT NOT NULL DEFAULT 1,
    updated_by BIGINT,
    updated_by_name VARCHAR(32) NOT NULL DEFAULT '',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ck_platform_config_group CHECK (group_code IN ('miniprogram', 'pay', 'share')),
    CONSTRAINT ck_platform_config_version CHECK (version >= 1),
    CONSTRAINT ck_platform_config_cipher CHECK (length(cipher_text) > 0)
);

CREATE INDEX idx_platform_config_group ON platform_config (group_code, field);
CREATE INDEX idx_platform_config_updated ON platform_config (updated_at DESC);

-- 权限树种子：只读平台参数（菜单型）；写入仅超管，不新增写权限码。
INSERT INTO permission (code, name, type, parent_id, module, sort_no)
VALUES (
    'platform:read',
    '平台参数',
    'menu',
    (SELECT id FROM permission WHERE code = 'setting:menu'),
    'platform',
    95
)
ON CONFLICT (code) DO NOTHING;
