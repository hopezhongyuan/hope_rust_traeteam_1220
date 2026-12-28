-- 12 用户标签模块回退：删除标签四表与只追加触发器函数，并移除权限种子及其角色授权。
DROP TRIGGER IF EXISTS trg_user_tag_member_log_no_truncate ON user_tag_member_log;
DROP TRIGGER IF EXISTS trg_user_tag_member_log_append_only ON user_tag_member_log;
DROP TABLE IF EXISTS user_tag_rule_run;
DROP TABLE IF EXISTS user_tag_member_log;
DROP TABLE IF EXISTS user_tag_member;
DROP TABLE IF EXISTS user_tag;
DROP FUNCTION IF EXISTS user_tag_member_log_append_only();

DELETE FROM role_permission
WHERE permission_id IN (SELECT id FROM permission WHERE code IN ('tag:read', 'tag:manage', 'tag:assign'));
DELETE FROM permission WHERE code IN ('tag:read', 'tag:manage', 'tag:assign');
