-- 平台参数模块回退：移除权限种子、索引与配置表（可逆）。
DELETE FROM role_permission
WHERE permission_id IN (SELECT id FROM permission WHERE code = 'platform:read');
DELETE FROM permission WHERE code = 'platform:read';
DROP INDEX IF EXISTS idx_platform_config_updated;
DROP INDEX IF EXISTS idx_platform_config_group;
DROP TABLE IF EXISTS platform_config;
