//! 09 设置模块领域模型、权威权限清单与校验规则。

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::product::AppError;

pub const SESSION_TTL_HOURS: i64 = 8;
pub const MAX_LOGIN_FAILURES: i16 = 5;
pub const LOCK_MINUTES: i64 = 15;
pub const LOG_RETENTION_DAYS: i64 = 365;
pub const SUPER_ADMIN_PERMISSION: &str = "super_admin";
pub const ROLE_WRITE_PERMISSION: &str = "role:write";

pub const PRESET_ROLE_CODES: [&str; 5] = [
    "super_admin",
    "product_ops",
    "order_cs",
    "finance",
    "audit_readonly",
];

pub const DISABLE_REASONS: [&str; 5] = ["离职", "岗位调整", "权限回收", "安全事件", "其他"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionKind {
    Menu,
    Button,
    Api,
}

impl PermissionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            PermissionKind::Menu => "menu",
            PermissionKind::Button => "button",
            PermissionKind::Api => "api",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CatalogPermission {
    pub code: &'static str,
    pub name: &'static str,
    pub kind: PermissionKind,
    pub parent_code: Option<&'static str>,
    pub module: &'static str,
    pub sort_no: i32,
}

/// 权威权限码清单（docs/product/product-09-requirements.md §5.4）。
pub const PERMISSION_CATALOG: &[CatalogPermission] = &[
    CatalogPermission {
        code: "user:menu",
        name: "用户管理",
        kind: PermissionKind::Menu,
        parent_code: None,
        module: "user",
        sort_no: 10,
    },
    CatalogPermission {
        code: "user:read",
        name: "查看用户",
        kind: PermissionKind::Button,
        parent_code: Some("user:menu"),
        module: "user",
        sort_no: 11,
    },
    CatalogPermission {
        code: "user:write",
        name: "禁用 / 启用用户",
        kind: PermissionKind::Button,
        parent_code: Some("user:menu"),
        module: "user",
        sort_no: 12,
    },
    CatalogPermission {
        code: "user:phone:read",
        name: "查看完整手机号",
        kind: PermissionKind::Button,
        parent_code: Some("user:menu"),
        module: "user",
        sort_no: 13,
    },
    CatalogPermission {
        code: "tag:read",
        name: "查看标签",
        kind: PermissionKind::Button,
        parent_code: Some("user:menu"),
        module: "user",
        sort_no: 14,
    },
    CatalogPermission {
        code: "tag:manage",
        name: "管理标签",
        kind: PermissionKind::Button,
        parent_code: Some("user:menu"),
        module: "user",
        sort_no: 15,
    },
    CatalogPermission {
        code: "tag:assign",
        name: "用户打标",
        kind: PermissionKind::Button,
        parent_code: Some("user:menu"),
        module: "user",
        sort_no: 16,
    },
    CatalogPermission {
        code: "product:menu",
        name: "商品管理",
        kind: PermissionKind::Menu,
        parent_code: None,
        module: "product",
        sort_no: 20,
    },
    CatalogPermission {
        code: "product:write",
        name: "编辑商品与 SKU",
        kind: PermissionKind::Button,
        parent_code: Some("product:menu"),
        module: "product",
        sort_no: 21,
    },
    CatalogPermission {
        code: "product:schedule",
        name: "定时上下架",
        kind: PermissionKind::Button,
        parent_code: Some("product:menu"),
        module: "product",
        sort_no: 22,
    },
    CatalogPermission {
        code: "order:menu",
        name: "订单管理",
        kind: PermissionKind::Menu,
        parent_code: None,
        module: "order",
        sort_no: 30,
    },
    CatalogPermission {
        code: "order:read",
        name: "查看订单",
        kind: PermissionKind::Button,
        parent_code: Some("order:menu"),
        module: "order",
        sort_no: 31,
    },
    CatalogPermission {
        code: "order:ship",
        name: "订单发货",
        kind: PermissionKind::Button,
        parent_code: Some("order:menu"),
        module: "order",
        sort_no: 32,
    },
    CatalogPermission {
        code: "order:refund",
        name: "订单退款",
        kind: PermissionKind::Button,
        parent_code: Some("order:menu"),
        module: "order",
        sort_no: 33,
    },
    CatalogPermission {
        code: "order:aftersale",
        name: "售后处理",
        kind: PermissionKind::Button,
        parent_code: Some("order:menu"),
        module: "order",
        sort_no: 34,
    },
    CatalogPermission {
        code: "distribution:menu",
        name: "分销管理",
        kind: PermissionKind::Menu,
        parent_code: None,
        module: "distribution",
        sort_no: 40,
    },
    CatalogPermission {
        code: "distribution:read",
        name: "查看分销",
        kind: PermissionKind::Button,
        parent_code: Some("distribution:menu"),
        module: "distribution",
        sort_no: 41,
    },
    CatalogPermission {
        code: "distribution:config",
        name: "分销配置",
        kind: PermissionKind::Button,
        parent_code: Some("distribution:menu"),
        module: "distribution",
        sort_no: 42,
    },
    CatalogPermission {
        code: "distribution:manage",
        name: "分销员管理",
        kind: PermissionKind::Button,
        parent_code: Some("distribution:menu"),
        module: "distribution",
        sort_no: 43,
    },
    CatalogPermission {
        code: "distribution:withdraw",
        name: "提现审核",
        kind: PermissionKind::Button,
        parent_code: Some("distribution:menu"),
        module: "distribution",
        sort_no: 44,
    },
    CatalogPermission {
        code: "asset:menu",
        name: "素材管理",
        kind: PermissionKind::Menu,
        parent_code: None,
        module: "asset",
        sort_no: 50,
    },
    CatalogPermission {
        code: "asset:read",
        name: "查看素材",
        kind: PermissionKind::Button,
        parent_code: Some("asset:menu"),
        module: "asset",
        sort_no: 51,
    },
    CatalogPermission {
        code: "asset:upload",
        name: "上传素材",
        kind: PermissionKind::Button,
        parent_code: Some("asset:menu"),
        module: "asset",
        sort_no: 52,
    },
    CatalogPermission {
        code: "asset:manage",
        name: "管理素材",
        kind: PermissionKind::Button,
        parent_code: Some("asset:menu"),
        module: "asset",
        sort_no: 53,
    },
    CatalogPermission {
        code: "decoration:menu",
        name: "店铺装修",
        kind: PermissionKind::Menu,
        parent_code: None,
        module: "decoration",
        sort_no: 60,
    },
    CatalogPermission {
        code: "decoration:read",
        name: "查看装修",
        kind: PermissionKind::Button,
        parent_code: Some("decoration:menu"),
        module: "decoration",
        sort_no: 61,
    },
    CatalogPermission {
        code: "decoration:edit",
        name: "编辑草稿",
        kind: PermissionKind::Button,
        parent_code: Some("decoration:menu"),
        module: "decoration",
        sort_no: 62,
    },
    CatalogPermission {
        code: "decoration:publish",
        name: "发布与回滚",
        kind: PermissionKind::Button,
        parent_code: Some("decoration:menu"),
        module: "decoration",
        sort_no: 63,
    },
    CatalogPermission {
        code: "shop:manage",
        name: "店铺信息与条款",
        kind: PermissionKind::Button,
        parent_code: Some("decoration:menu"),
        module: "decoration",
        sort_no: 64,
    },
    CatalogPermission {
        code: "analytics:menu",
        name: "数据分析",
        kind: PermissionKind::Menu,
        parent_code: None,
        module: "analytics",
        sort_no: 70,
    },
    CatalogPermission {
        code: "analytics:read",
        name: "查看数据",
        kind: PermissionKind::Button,
        parent_code: Some("analytics:menu"),
        module: "analytics",
        sort_no: 71,
    },
    CatalogPermission {
        code: "analytics:export",
        name: "导出数据",
        kind: PermissionKind::Button,
        parent_code: Some("analytics:menu"),
        module: "analytics",
        sort_no: 72,
    },
    CatalogPermission {
        code: "inventory:menu",
        name: "库存管理",
        kind: PermissionKind::Menu,
        parent_code: None,
        module: "inventory",
        sort_no: 80,
    },
    CatalogPermission {
        code: "inventory:read",
        name: "查看库存",
        kind: PermissionKind::Button,
        parent_code: Some("inventory:menu"),
        module: "inventory",
        sort_no: 81,
    },
    CatalogPermission {
        code: "inventory:in",
        name: "入库管理",
        kind: PermissionKind::Button,
        parent_code: Some("inventory:menu"),
        module: "inventory",
        sort_no: 82,
    },
    CatalogPermission {
        code: "inventory:out",
        name: "出库管理",
        kind: PermissionKind::Button,
        parent_code: Some("inventory:menu"),
        module: "inventory",
        sort_no: 83,
    },
    CatalogPermission {
        code: "inventory:stocktake",
        name: "盘点",
        kind: PermissionKind::Button,
        parent_code: Some("inventory:menu"),
        module: "inventory",
        sort_no: 84,
    },
    CatalogPermission {
        code: "setting:menu",
        name: "系统设置",
        kind: PermissionKind::Menu,
        parent_code: None,
        module: "setting",
        sort_no: 90,
    },
    CatalogPermission {
        code: "role:write",
        name: "角色与权限",
        kind: PermissionKind::Button,
        parent_code: Some("setting:menu"),
        module: "setting",
        sort_no: 91,
    },
    CatalogPermission {
        code: "platform:read",
        name: "平台参数",
        kind: PermissionKind::Menu,
        parent_code: Some("setting:menu"),
        module: "platform",
        sort_no: 95,
    },
    CatalogPermission {
        code: "marketing:menu",
        name: "营销管理",
        kind: PermissionKind::Menu,
        parent_code: None,
        module: "marketing",
        sort_no: 100,
    },
    CatalogPermission {
        code: "marketing:read",
        name: "查看营销",
        kind: PermissionKind::Button,
        parent_code: Some("marketing:menu"),
        module: "marketing",
        sort_no: 101,
    },
    CatalogPermission {
        code: "marketing:config",
        name: "营销配置",
        kind: PermissionKind::Button,
        parent_code: Some("marketing:menu"),
        module: "marketing",
        sort_no: 102,
    },
    CatalogPermission {
        code: "marketing:coupon",
        name: "优惠券管理",
        kind: PermissionKind::Button,
        parent_code: Some("marketing:menu"),
        module: "marketing",
        sort_no: 103,
    },
    CatalogPermission {
        code: "marketing:community",
        name: "社群营销",
        kind: PermissionKind::Button,
        parent_code: Some("marketing:menu"),
        module: "marketing",
        sort_no: 104,
    },
];

pub fn is_menu_code(code: &str) -> bool {
    code.ends_with(":menu")
}

pub fn normalize_phone(raw: &str) -> String {
    raw.trim().to_string()
}

pub fn is_valid_phone(raw: &str) -> bool {
    let phone = raw.trim();
    phone.len() == 11
        && phone.as_bytes().first().is_some_and(|first| *first == b'1')
        && phone
            .as_bytes()
            .get(1)
            .is_some_and(|second| (b'3'..=b'9').contains(second))
        && phone.bytes().all(|byte| byte.is_ascii_digit())
}

pub fn mask_phone(phone: &str) -> String {
    let phone = phone.trim();
    if phone.len() >= 7 {
        format!("{}****{}", &phone[..3], &phone[phone.len() - 4..])
    } else {
        "****".to_string()
    }
}

/// 满足 S-BR-AUTH-05：8–20 位，含大小写字母与数字。
pub fn validate_password_strength(password: &str, field: &str) -> Result<(), AppError> {
    let len = password.chars().count();
    let has_lower = password.chars().any(|ch| ch.is_ascii_lowercase());
    let has_upper = password.chars().any(|ch| ch.is_ascii_uppercase());
    let has_digit = password.chars().any(|ch| ch.is_ascii_digit());
    if (8..=20).contains(&len) && has_lower && has_upper && has_digit {
        Ok(())
    } else {
        Err(
            AppError::bad_request("WEAK_PASSWORD", "密码需为 8–20 位，且包含大小写字母与数字")
                .with_field(field),
        )
    }
}

pub fn validate_account_name(name: &str) -> Result<String, AppError> {
    let trimmed = name.trim();
    let count = trimmed.chars().count();
    if (2..=20).contains(&count) {
        Ok(trimmed.to_string())
    } else {
        Err(AppError::validation("name", "姓名需为 2–20 个字"))
    }
}

pub fn validate_remark(remark: Option<&str>) -> Result<Option<String>, AppError> {
    match remark.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(None),
        Some(value) if value.chars().count() <= 100 => Ok(Some(value.to_string())),
        Some(_) => Err(AppError::validation("remark", "备注不能超过 100 字")),
    }
}

pub fn validate_role_name(name: &str) -> Result<String, AppError> {
    let trimmed = name.trim();
    let count = trimmed.chars().count();
    if (2..=12).contains(&count) {
        Ok(trimmed.to_string())
    } else {
        Err(AppError::validation("name", "角色名称需为 2–12 个字"))
    }
}

pub fn validate_role_description(description: Option<&str>) -> Result<String, AppError> {
    let value = description.unwrap_or("").trim();
    if value.chars().count() <= 100 {
        Ok(value.to_string())
    } else {
        Err(AppError::validation(
            "description",
            "角色说明不能超过 100 字",
        ))
    }
}

pub fn validate_disable_reason(reason: &str, note: Option<&str>) -> Result<String, AppError> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(AppError::validation("reason", "停用原因必填"));
    }
    let note = note.map(str::trim).filter(|value| !value.is_empty());
    if let Some(note) = note {
        if note.chars().count() > 100 {
            return Err(AppError::validation("note", "补充说明不能超过 100 字"));
        }
        let combined = format!("{reason}：{note}");
        Ok(combined.chars().take(100).collect())
    } else {
        Ok(reason.chars().take(100).collect())
    }
}

pub fn validate_required_reason(reason: &str) -> Result<String, AppError> {
    let trimmed = reason.trim();
    if trimmed.is_empty() {
        return Err(AppError::validation("reason", "原因必填"));
    }
    if trimmed.chars().count() > 100 {
        return Err(AppError::validation("reason", "原因不能超过 100 字"));
    }
    Ok(trimmed.to_string())
}

#[derive(Debug, Clone)]
pub struct RequestMeta {
    pub ip: Option<String>,
    pub user_agent: Option<String>,
    pub request_id: String,
}

#[derive(Debug, Clone)]
pub struct AuthenticatedAdmin {
    pub operator_id: i64,
    pub operator_name: String,
    pub role_id: i64,
    pub role_name: String,
    pub role_code: String,
    pub permissions: HashSet<String>,
    pub is_super: bool,
    pub session_id: i64,
}

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub phone: String,
    pub password: String,
}

#[derive(Debug, Serialize)]
pub struct AdminProfile {
    pub id: i64,
    pub name: String,
    pub phone_masked: String,
    pub role_id: i64,
    pub role_code: String,
    pub role_name: String,
    pub is_super: bool,
    pub status: i16,
    pub must_change_password: bool,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub last_login_at: Option<DateTime<Utc>>,
    pub last_login_ip: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct LoginResponse {
    pub token: String,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub expires_at: DateTime<Utc>,
    pub must_change_password: bool,
    pub user: AdminProfile,
    pub permissions: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct ChangePasswordRequest {
    pub old_password: String,
    pub new_password: String,
}

#[derive(Debug, Serialize)]
pub struct ChangePasswordResponse {
    pub changed: bool,
}

/// 超管自助重置：修改当前超管自己的手机号与/或密码，须验证当前密码。
/// `new_phone` / `new_password` 至少提供一个；`current_password` 兼容别名 `old_password`。
#[derive(Debug, Deserialize)]
pub struct SelfResetRequest {
    #[serde(alias = "old_password")]
    pub current_password: String,
    #[serde(default)]
    pub new_phone: Option<String>,
    #[serde(default)]
    pub new_password: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SelfResetResponse {
    pub account_id: i64,
    pub changed_fields: Vec<String>,
    pub other_sessions_revoked: u64,
}

#[derive(Debug, Serialize)]
pub struct LogoutResponse {
    pub logged_out: bool,
}

#[derive(Debug, Serialize)]
pub struct MeResponse {
    pub user: AdminProfile,
    pub permissions: Vec<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct AccountQuery {
    pub keyword: Option<String>,
    pub role_id: Option<i64>,
    pub status: Option<i16>,
    pub page: Option<u32>,
    pub page_size: Option<u32>,
}

#[derive(Debug, Serialize)]
pub struct AdminAccountItem {
    pub id: i64,
    pub name: String,
    pub phone_masked: String,
    pub role_id: i64,
    pub role_code: String,
    pub role_name: String,
    pub is_super: bool,
    pub status: i16,
    pub must_change_password: bool,
    pub failed_count: i16,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub locked_until: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub last_login_at: Option<DateTime<Utc>>,
    pub last_login_ip: Option<String>,
    pub remark: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub disabled_at: Option<DateTime<Utc>>,
    pub disabled_reason: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct AccountListResponse {
    pub items: Vec<AdminAccountItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
}

#[derive(Debug, Deserialize)]
pub struct AccountCreateRequest {
    pub name: String,
    pub phone: String,
    pub role_id: i64,
    pub password: Option<String>,
    pub remark: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct AccountCreateResponse {
    pub account: AdminAccountItem,
    pub generated_password: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct AccountUpdateRequest {
    pub name: Option<String>,
    pub role_id: Option<i64>,
    pub remark: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct DisableAccountRequest {
    pub reason: String,
    pub note: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ResetPasswordRequest {
    pub new_password: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ResetPasswordResponse {
    pub account_id: i64,
    pub generated_password: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UnlockAccountRequest {
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct RoleItem {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub description: String,
    pub is_preset: bool,
    pub is_system: bool,
    pub member_count: i64,
    pub permission_count: i64,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct RoleListResponse {
    pub items: Vec<RoleItem>,
}

#[derive(Debug, Serialize)]
pub struct RoleDetail {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub description: String,
    pub is_preset: bool,
    pub is_system: bool,
    pub member_count: i64,
    pub permission_count: i64,
    pub permission_codes: Vec<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct RoleCreateRequest {
    pub code: Option<String>,
    pub name: String,
    pub description: Option<String>,
    pub permission_codes: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
pub struct RoleUpdateRequest {
    pub code: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct RolePermissionsRequest {
    pub permission_codes: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct PermissionNode {
    pub code: String,
    pub name: String,
    #[serde(rename = "type")]
    pub node_type: String,
    pub module: String,
    pub children: Vec<PermissionNode>,
}

#[derive(Debug, Serialize)]
pub struct PermissionTreeResponse {
    pub items: Vec<PermissionNode>,
    pub total: usize,
}

#[derive(Debug, Deserialize)]
pub struct OperationLogQuery {
    pub actor_id: Option<i64>,
    pub actor: Option<String>,
    pub module: Option<String>,
    pub action: Option<String>,
    pub result: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub page: Option<u32>,
    pub page_size: Option<u32>,
}

#[derive(Debug, Serialize)]
pub struct OperationLogItem {
    pub id: i64,
    pub actor_id: Option<i64>,
    pub actor_name: String,
    pub actor_role: String,
    pub module: String,
    pub action: String,
    pub object_type: String,
    pub object_id: Option<String>,
    pub object_label: Option<String>,
    pub result: i16,
    pub error_code: Option<String>,
    pub ip: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct OperationLogDetail {
    pub id: i64,
    pub actor_id: Option<i64>,
    pub actor_name: String,
    pub actor_role: String,
    pub module: String,
    pub action: String,
    pub object_type: String,
    pub object_id: Option<String>,
    pub object_label: Option<String>,
    pub before_json: Option<serde_json::Value>,
    pub after_json: Option<serde_json::Value>,
    pub result: i16,
    pub error_code: Option<String>,
    pub request_id: Option<String>,
    pub ip: Option<String>,
    pub user_agent: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct OperationLogListResponse {
    pub items: Vec<OperationLogItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retention_notice: Option<String>,
}

fn is_sensitive_log_key(lower: &str) -> bool {
    matches!(
        lower,
        "password"
            | "old_password"
            | "new_password"
            | "confirm_password"
            | "confirm_new_password"
            | "current_password"
            | "password_hash"
            | "password_history"
    ) || lower.contains("secret")
        || lower.contains("token")
        || lower.contains("hash")
        || lower.contains("cipher")
}

/// 手机号脱敏 + 密码/密钥字段剔除 + 长文本截断 200 字（S-BR-LOG-02/05）。
/// 密码类字段按精确字段名剔除，保留 `must_change_password` 等非敏感标记字段。
pub fn sanitize_log_value(value: &serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (key, val) in map {
                let lower = key.to_ascii_lowercase();
                if is_sensitive_log_key(&lower) {
                    continue;
                }
                let sanitized = if lower.contains("phone") {
                    match val {
                        serde_json::Value::String(text) if !text.contains("****") => {
                            serde_json::Value::String(mask_phone(text))
                        }
                        other => sanitize_log_value(other),
                    }
                } else {
                    sanitize_log_value(val)
                };
                out.insert(key.clone(), truncate_log_value(sanitized));
            }
            serde_json::Value::Object(out)
        }
        serde_json::Value::Array(items) => {
            serde_json::Value::Array(items.iter().map(sanitize_log_value).collect())
        }
        serde_json::Value::String(text) => {
            if text.len() == 11 && is_valid_phone(text) {
                serde_json::Value::String(mask_phone(text))
            } else {
                truncate_log_value(serde_json::Value::String(text.clone()))
            }
        }
        other => other.clone(),
    }
}

fn truncate_log_value(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::String(text) if text.chars().count() > 200 => {
            serde_json::Value::String(text.chars().take(200).collect())
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::sanitize_log_value;

    #[test]
    fn sanitize_log_value_keeps_must_change_password_and_drops_password_fields() {
        let raw = json!({
            "must_change_password": true,
            "password": "PlainPass1",
            "old_password": "OldPass123",
            "new_password": "NewPass456",
            "confirm_password": "NewPass456",
            "current_password": "OldPass123",
            "password_hash": "$argon2id$hash",
            "password_history": ["hash-1", "hash-2"],
            "sessions_revoked": true,
        });
        let sanitized = sanitize_log_value(&raw);
        assert_eq!(sanitized["must_change_password"], true);
        assert_eq!(sanitized["sessions_revoked"], true);
        for key in [
            "password",
            "old_password",
            "new_password",
            "confirm_password",
            "current_password",
            "password_hash",
            "password_history",
        ] {
            assert!(sanitized.get(key).is_none(), "{key} 应被剔除");
        }
        assert!(!sanitized.to_string().contains("PlainPass1"));
        assert!(!sanitized.to_string().contains("$argon2id$hash"));
    }

    #[test]
    fn sanitize_log_value_masks_phone_without_dropping_flags() {
        let sanitized = sanitize_log_value(&json!({
            "must_change_password": false,
            "phone": "13800006621",
            "phone_masked": "138****6621",
        }));
        assert_eq!(sanitized["must_change_password"], false);
        assert_eq!(sanitized["phone"], "138****6621");
        assert_eq!(sanitized["phone_masked"], "138****6621");
    }
}
