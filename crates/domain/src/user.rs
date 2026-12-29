//! 02 用户模块领域模型、校验规则、微信适配契约与 DTO。

use std::collections::BTreeMap;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::asset::{kind_from_ext, normalize_mime};
use crate::product::AppError;
use crate::settings::is_valid_phone;

pub const USER_READ_PERMISSION: &str = "user:read";
pub const USER_WRITE_PERMISSION: &str = "user:write";
pub const USER_PHONE_READ_PERMISSION: &str = "user:phone:read";

pub const USER_STATUS_NORMAL: i16 = 1;
pub const USER_STATUS_DISABLED: i16 = 0;

pub const DEFAULT_NICKNAME: &str = "微信用户";
pub const DEFAULT_AVATAR_URL: &str = "/assets/default-avatar.png";
pub const DEFAULT_LEVEL_VALUE: i16 = 1;
pub const DEFAULT_LEVEL_NAME: &str = "普通会员";

pub const SESSION_TTL_DAYS: i64 = 7;
pub const CODE_TTL_MINUTES: i64 = 5;
pub const LEDGER_PAGE_SIZE: u32 = 20;
pub const LEDGER_MAX_PAGE_SIZE: u32 = 20;
pub const LEDGER_RETENTION_DAYS: i64 = 730;
pub const MAX_AVATAR_BYTES: u64 = 2 * 1024 * 1024;
pub const AVATAR_TICKET_TTL_SECS: i64 = 600;
pub const AVATAR_OBJECT_PREFIX: &str = "user-avatar";
pub const MAX_IDEMPOTENCY_KEY_CHARS: usize = 80;
pub const MAX_POINT_IDEMPOTENCY_KEY_CHARS: usize = 64;

pub const USER_DISABLE_REASONS: [&str; 4] = ["违规", "异常交易", "账号安全", "其他"];

pub const POINT_BIZ_REFUND_REVERSAL: &str = "refund_reversal";
pub const BALANCE_BIZ_COMMISSION: &str = "commission";
pub const BALANCE_BIZ_REVERSAL: &str = "commission_reversal";

// ---------------- 微信平台适配契约（可配置适配层，未真实联调） ----------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WechatLoginIdentity {
    pub openid: String,
    pub unionid: Option<String>,
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum WechatError {
    #[error("微信登录凭证无效或已过期")]
    InvalidCode,
    #[error("用户拒绝手机号授权")]
    PhoneAuthDenied,
    #[error("手机号解密失败")]
    PhoneDecryptFailed,
    #[error("微信能力未配置")]
    NotConfigured,
    #[error("平台参数解密失败，请检查 CONFIG_ENCRYPTION_KEY")]
    ConfigDecrypt(String),
    #[error("微信接口调用失败: {0}")]
    Upstream(String),
}

/// 微信小程序服务端接口契约：code 换 openid/unionid，手机号 code 换手机号。
/// 生产实现走微信 HTTPS 接口，集成测试注入测试替身。
#[async_trait]
pub trait WechatGateway: Send + Sync {
    async fn exchange_login_code(&self, code: &str) -> Result<WechatLoginIdentity, WechatError>;

    async fn resolve_phone(&self, phone_code: &str) -> Result<String, WechatError>;
}

// ---------------- 校验与格式化 ----------------

pub fn validate_agreements(
    agreed_terms: bool,
    agreed_privacy: bool,
    agreement_version: Option<&str>,
) -> Result<Option<String>, AppError> {
    if !agreed_terms {
        return Err(
            AppError::bad_request("AGREEMENT_REQUIRED", "请先阅读并同意用户协议")
                .with_field("agreed_terms"),
        );
    }
    if !agreed_privacy {
        return Err(
            AppError::bad_request("AGREEMENT_REQUIRED", "请先阅读并同意隐私政策")
                .with_field("agreed_privacy"),
        );
    }
    let version = agreement_version
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if let Some(version) = version {
        if version.chars().count() > 32 {
            return Err(AppError::validation(
                "agreement_version",
                "协议版本号不能超过 32 字",
            ));
        }
        return Ok(Some(version.to_string()));
    }
    Ok(None)
}

pub fn validate_nickname(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    let count = trimmed.chars().count();
    if (2..=20).contains(&count) {
        Ok(trimmed.to_string())
    } else {
        Err(AppError::validation("nickname", "昵称需为 2–20 个字"))
    }
}

pub fn normalize_disable_reason(reason: &str) -> Option<&'static str> {
    match reason.trim() {
        "违规" | "violation" => Some("违规"),
        "异常交易" | "abnormal_trade" | "abnormal" => Some("异常交易"),
        "账号安全" | "security" => Some("账号安全"),
        "其他" | "other" => Some("其他"),
        _ => None,
    }
}

pub fn validate_disable_reason(reason: &str, note: Option<&str>) -> Result<String, AppError> {
    let normalized = normalize_disable_reason(reason)
        .ok_or_else(|| AppError::validation("reason", "禁用原因不合法"))?;
    let note = note.map(str::trim).filter(|value| !value.is_empty());
    if let Some(note) = note {
        if note.chars().count() > 100 {
            return Err(AppError::validation("note", "补充说明不能超过 100 字"));
        }
        let combined = format!("{normalized}：{note}");
        return Ok(combined.chars().take(100).collect());
    }
    Ok(normalized.to_string())
}

pub fn validate_required_idempotency_key(
    raw: Option<&str>,
    max_chars: usize,
) -> Result<String, AppError> {
    let key = raw.map(str::trim).unwrap_or_default();
    if key.is_empty() {
        return Err(AppError::bad_request(
            "IDEMPOTENCY_KEY_REQUIRED",
            "幂等键必填",
        ));
    }
    if key.chars().count() > max_chars {
        return Err(AppError::validation(
            "idempotency_key",
            format!("幂等键不能超过 {max_chars} 字符"),
        ));
    }
    Ok(key.to_string())
}

pub fn validate_biz_id(raw: &str) -> Result<String, AppError> {
    let value = raw.trim();
    if value.is_empty() {
        return Err(AppError::validation("biz_id", "业务单号必填"));
    }
    if value.chars().count() > 64 {
        return Err(AppError::validation("biz_id", "业务单号不能超过 64 字符"));
    }
    Ok(value.to_string())
}

pub fn validate_biz_type(raw: &str) -> Result<String, AppError> {
    let value = raw.trim();
    if value.is_empty() {
        return Err(AppError::validation("biz_type", "业务类型必填"));
    }
    if value.chars().count() > 32 {
        return Err(AppError::validation("biz_type", "业务类型不能超过 32 字符"));
    }
    Ok(value.to_string())
}

pub fn validate_remark(remark: Option<&str>) -> Result<Option<String>, AppError> {
    match remark.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(None),
        Some(value) if value.chars().count() <= 200 => Ok(Some(value.to_string())),
        Some(_) => Err(AppError::validation("remark", "备注不能超过 200 字")),
    }
}

#[derive(Debug, Clone)]
pub struct AvatarUploadMeta {
    pub ext: &'static str,
    pub mime: &'static str,
}

/// 头像上传凭据前置校验：jpg/jpeg/png/webp，≤2MB；不要求 1:1（1:1 在完成上传后按真实宽高校验）。
pub fn validate_avatar_upload_meta(
    filename: &str,
    size_bytes: u64,
    mime: Option<&str>,
) -> Result<AvatarUploadMeta, AppError> {
    let filename = filename.trim();
    if filename.is_empty() || filename.chars().count() > 255 {
        return Err(AppError::validation(
            "filename",
            "文件名必填且不超过 255 字符",
        ));
    }
    let ext = filename
        .rsplit_once('.')
        .map(|(_, ext)| ext)
        .unwrap_or_default();
    let kind = kind_from_ext(ext).ok_or_else(|| {
        AppError::unsupported_media_type("AVATAR_TYPE_UNSUPPORTED", "头像仅支持 jpg / png / webp")
    })?;
    if size_bytes == 0 {
        return Err(AppError::validation("size_bytes", "文件大小需大于 0"));
    }
    if size_bytes > MAX_AVATAR_BYTES {
        return Err(AppError::payload_too_large(
            "AVATAR_TOO_LARGE",
            "头像不能超过 2MB",
        ));
    }
    if let Some(raw_mime) = mime.filter(|value| !value.trim().is_empty()) {
        let normalized = normalize_mime(raw_mime);
        let allowed = ["image/jpeg", "image/png", "image/webp"];
        if !allowed.contains(&normalized.as_str()) {
            return Err(AppError::unsupported_media_type(
                "AVATAR_TYPE_UNSUPPORTED",
                "头像仅支持 jpg / png / webp",
            ));
        }
        if normalized != kind.mime {
            return Err(AppError::unsupported_media_type(
                "AVATAR_MIME_MISMATCH",
                "头像文件类型与扩展名不一致",
            ));
        }
    }
    Ok(AvatarUploadMeta {
        ext: kind.ext,
        mime: kind.mime,
    })
}

pub fn validate_avatar_object_key(user_id: i64, object_key: &str) -> Result<(), AppError> {
    let key = object_key.trim();
    let prefix = format!("{AVATAR_OBJECT_PREFIX}/{user_id}/");
    if key.is_empty() || key.len() > 255 || !key.starts_with(&prefix) || key.contains("..") {
        return Err(AppError::validation(
            "avatar_object_key",
            "头像对象标识不合法，请先获取上传凭据并直传 OSS",
        ));
    }
    if kind_from_ext(key.rsplit('.').next().unwrap_or_default()).is_none() {
        return Err(AppError::unsupported_media_type(
            "AVATAR_TYPE_UNSUPPORTED",
            "头像仅支持 jpg / png / webp",
        ));
    }
    Ok(())
}

pub fn avatar_is_default(avatar_url: &str) -> bool {
    avatar_url.trim().is_empty() || avatar_url == DEFAULT_AVATAR_URL
}

/// 后台列表头像口径：仅返回已同步到自有存储的头像地址；
/// 未同步、默认占位、非法地址或疑似微信临时链接一律返回空串（不向前端透出原始临时链接）。
pub fn synced_avatar_url(avatar_url: &str) -> String {
    let trimmed = avatar_url.trim();
    if avatar_is_default(trimmed) || trimmed.len() > 512 {
        return String::new();
    }
    if trimmed
        .chars()
        .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return String::new();
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("wxfile://")
        || lower.contains("://tmp/")
        || lower.contains("qlogo.cn")
        || lower.contains("weixin.qq.com")
    {
        return String::new();
    }
    if lower.starts_with("http://") || lower.starts_with("https://") {
        trimmed.to_string()
    } else {
        String::new()
    }
}

pub fn profile_completed(nickname: &str, avatar_url: &str) -> bool {
    nickname != DEFAULT_NICKNAME && !avatar_is_default(avatar_url)
}

pub fn format_yuan(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let abs = cents.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

pub fn mask_openid(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    if chars.len() <= 8 {
        let head: String = chars.iter().take(2).collect();
        return format!("{head}****");
    }
    let head: String = chars.iter().take(6).collect();
    let tail: String = chars[chars.len() - 3..].iter().collect();
    format!("{head}****{tail}")
}

pub fn mask_unionid(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    if chars.len() <= 6 {
        return "****".to_string();
    }
    let head: String = chars.iter().take(2).collect();
    let tail: String = chars[chars.len() - 3..].iter().collect();
    format!("{head}****{tail}")
}

pub fn is_valid_wechat_phone(raw: &str) -> bool {
    is_valid_phone(raw)
}

// ---------------- DTO ----------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PointAccountView {
    pub balance: i64,
    pub total_earned: i64,
    pub total_spent: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BalanceAccountView {
    pub balance_cents: i64,
    pub balance_yuan: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MpUserProfile {
    pub user_no: String,
    pub nickname: String,
    pub avatar_url: String,
    pub avatar_is_default: bool,
    pub phone_masked: String,
    pub level_value: i16,
    pub level_name: String,
    pub status: i16,
    pub points: PointAccountView,
    pub balance: BalanceAccountView,
    pub profile_completed: bool,
    pub need_profile: bool,
    pub version: i32,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub registered_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub last_login_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
pub struct MpLoginRequest {
    pub code: String,
    pub phone_code: Option<String>,
    #[serde(default)]
    pub confirm_rebind: bool,
    #[serde(default)]
    pub agreed_terms: bool,
    #[serde(default)]
    pub agreed_privacy: bool,
    pub agreement_version: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct MpLoginResponse {
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::time::serde_beijing_opt::serialize"
    )]
    pub expires_at: Option<DateTime<Utc>>,
    pub is_new_user: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<MpUserProfile>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub terms_required: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_terms: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct MpRefreshResponse {
    pub token: String,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub expires_at: DateTime<Utc>,
    pub user: MpUserProfile,
}

#[derive(Debug, Serialize)]
pub struct LogoutResponse {
    pub logged_out: bool,
}

#[derive(Debug, Deserialize)]
pub struct MpProfileUpdateRequest {
    pub nickname: Option<String>,
    pub avatar_object_key: Option<String>,
    pub avatar_url: Option<String>,
    pub version: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct AvatarTicketRequest {
    pub filename: String,
    pub size_bytes: u64,
    pub mime: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct AvatarTicketResponse {
    pub object_key: String,
    pub upload_url: String,
    pub headers: BTreeMap<String, String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct LedgerQuery {
    pub page: Option<u32>,
    pub page_size: Option<u32>,
    pub biz_type: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PointLedgerItem {
    pub id: i64,
    pub user_id: i64,
    pub biz_type: String,
    pub change_amount: i64,
    pub balance_after: i64,
    pub biz_id: String,
    pub idempotency_key: String,
    pub remark: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PointLedgerListResponse {
    pub items: Vec<PointLedgerItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
    pub account: PointAccountView,
}

#[derive(Debug, Clone, Serialize)]
pub struct BalanceLedgerItem {
    pub id: i64,
    pub user_id: i64,
    pub biz_type: String,
    pub change_cents: i64,
    pub balance_after_cents: i64,
    pub biz_id: String,
    pub idempotency_key: String,
    pub remark: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BalanceLedgerListResponse {
    pub items: Vec<BalanceLedgerItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
    pub account: BalanceAccountView,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AdminUserListQuery {
    pub keyword: Option<String>,
    pub level_value: Option<i16>,
    pub status: Option<i16>,
    pub page: Option<u32>,
    pub page_size: Option<u32>,
    #[serde(skip)]
    pub tag_ids: Vec<i64>,
    #[serde(default)]
    pub tag_match: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdminUserItem {
    pub id: i64,
    pub user_no: String,
    pub nickname: String,
    pub avatar_url: String,
    pub avatar_is_default: bool,
    pub phone_masked: String,
    pub level_value: i16,
    pub level_name: String,
    pub status: i16,
    pub points_balance: i64,
    pub balance_cents: i64,
    pub balance_yuan: String,
    pub wechat_bound: bool,
    pub disabled_reason: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub registered_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub last_login_at: Option<DateTime<Utc>>,
    pub tags: Vec<crate::tag::UserTagBrief>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdminUserListResponse {
    pub items: Vec<AdminUserItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct UserIdentityView {
    pub id: i64,
    pub provider: String,
    pub openid_masked: String,
    pub unionid_masked: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub bound_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub unbound_at: Option<DateTime<Utc>>,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct UserStatusLogView {
    pub id: i64,
    pub user_id: i64,
    pub action: String,
    pub reason: Option<String>,
    pub operator_id: Option<i64>,
    pub operator_name: String,
    pub before_status: Option<i16>,
    pub after_status: Option<i16>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdminUserDetail {
    #[serde(flatten)]
    pub user: AdminUserItem,
    pub phone_full: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub disabled_at: Option<DateTime<Utc>>,
    pub disabled_by: Option<i64>,
    pub disabled_by_name: Option<String>,
    pub version: i32,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
    pub profile_completed: bool,
    pub identities: Vec<UserIdentityView>,
    pub points: PointAccountView,
    pub balance: BalanceAccountView,
    pub latest_status_log: Option<UserStatusLogView>,
    pub status_logs: Vec<UserStatusLogView>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct AdminUserDetailQuery {
    #[serde(default, alias = "full_phone")]
    pub include_phone: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AdminUserDisableRequest {
    pub reason: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AdminActor {
    pub operator_id: i64,
    pub operator_name: String,
    pub role_name: String,
    pub is_super: bool,
    pub can_read: bool,
    pub can_write: bool,
    pub can_phone_read: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct InternalPointChangeRequest {
    pub change_amount: i64,
    pub biz_type: String,
    pub biz_id: String,
    pub idempotency_key: Option<String>,
    pub remark: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InternalPointChangeResponse {
    pub user_id: i64,
    pub idempotent: bool,
    pub ledger: PointLedgerItem,
    pub account: PointAccountView,
}

#[derive(Debug, Clone, Deserialize)]
pub struct InternalBalanceChangeRequest {
    pub amount_cents: i64,
    pub biz_id: String,
    pub idempotency_key: Option<String>,
    pub remark: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InternalBalanceChangeResponse {
    pub user_id: i64,
    pub idempotent: bool,
    pub ledger: BalanceLedgerItem,
    pub account: BalanceAccountView,
}

/// 02 提供给 04 的同事务入账结果（不单独开启事务，由调用方提交/回滚）。
#[derive(Debug, Clone)]
pub struct InternalBalanceCreditOutcome {
    pub idempotent: bool,
    pub ledger_id: i64,
    pub change_cents: i64,
    pub balance_after_cents: i64,
}

/// 02 提供给 04 的「最多扣减至 0」同事务回冲结果：余额不足时只扣到 0，不写负余额。
#[derive(Debug, Clone)]
pub struct InternalPartialDebitOutcome {
    pub idempotent: bool,
    pub debited_cents: i64,
    pub balance_after_cents: i64,
    pub ledger_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArchiveResult {
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub cutoff: DateTime<Utc>,
    pub point_archived: u64,
    pub balance_archived: u64,
}

#[derive(Debug, Clone)]
pub struct MpSessionUser {
    pub user_id: i64,
    pub user_no: String,
    pub session_id: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nickname_and_reason_validation() {
        assert_eq!(validate_nickname("  小满  ").unwrap(), "小满");
        assert_eq!(
            validate_nickname("小").unwrap_err().field.as_deref(),
            Some("nickname")
        );
        let twenty_one = "字".repeat(21);
        assert!(validate_nickname(&twenty_one).is_err());
        assert_eq!(
            validate_disable_reason("异常交易", Some("人工核查")).unwrap(),
            "异常交易：人工核查"
        );
        assert_eq!(validate_disable_reason("violation", None).unwrap(), "违规");
        assert!(validate_disable_reason("随便", None).is_err());
    }

    #[test]
    fn avatar_meta_and_masks() {
        let ok = validate_avatar_upload_meta("a.png", 1024, Some("image/png")).unwrap();
        assert_eq!(ok.mime, "image/png");
        let err = validate_avatar_upload_meta("a.png", MAX_AVATAR_BYTES + 1, None).unwrap_err();
        assert_eq!(err.code, "AVATAR_TOO_LARGE");
        let err = validate_avatar_upload_meta("a.gif", 1024, None).unwrap_err();
        assert_eq!(err.code, "AVATAR_TYPE_UNSUPPORTED");
        assert!(validate_avatar_object_key(7, "user-avatar/7/a.jpg").is_ok());
        assert!(validate_avatar_object_key(7, "user-avatar/8/a.jpg").is_err());
        assert_eq!(mask_openid("wx_oGZ123456789f2"), "wx_oGZ****9f2");
        assert_eq!(format_yuan(8640), "86.40");
        assert_eq!(format_yuan(0), "0.00");
    }

    #[test]
    fn synced_avatar_url_only_returns_synced_storage_url() {
        assert_eq!(synced_avatar_url(DEFAULT_AVATAR_URL), "");
        assert_eq!(synced_avatar_url(""), "");
        assert_eq!(synced_avatar_url("http://tmp/wx-temp-avatar.jpg"), "");
        assert_eq!(
            synced_avatar_url("https://thirdwx.qlogo.cn/mmopen/avatar"),
            ""
        );
        assert_eq!(
            synced_avatar_url("https://oss.example.com/user-avatar/7/a.jpg"),
            "https://oss.example.com/user-avatar/7/a.jpg"
        );
    }

    #[test]
    fn idempotency_key_required() {
        let err = validate_required_idempotency_key(None, 64).unwrap_err();
        assert_eq!(err.code, "IDEMPOTENCY_KEY_REQUIRED");
        let err = validate_required_idempotency_key(Some("   "), 64).unwrap_err();
        assert_eq!(err.code, "IDEMPOTENCY_KEY_REQUIRED");
        assert_eq!(
            validate_required_idempotency_key(Some(" commission:1 "), 64).unwrap(),
            "commission:1"
        );
    }
}
