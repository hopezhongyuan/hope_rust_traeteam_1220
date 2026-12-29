//! 09 设置 · 平台参数领域模型：字段清单、分组、来源标识、脱敏与接口 DTO。
//!
//! 运行时配置优先级为「库 > env」，来源标识 `db` / `env` / `missing`。
//! 敏感值（AppSecret / 商户私钥 / APIv3 密钥）只返回掩码，私钥禁止下载。

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const PLATFORM_READ_PERMISSION: &str = "platform:read";
pub const CONFIG_ENCRYPTION_KEY_ENV: &str = "CONFIG_ENCRYPTION_KEY";
pub const CONFIG_CIPHER_VERSION: &str = "v1";
pub const PLATFORM_AUDIT_MODULE: &str = "platform";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlatformGroup {
    Miniprogram,
    Pay,
    Share,
}

impl PlatformGroup {
    pub fn as_str(self) -> &'static str {
        match self {
            PlatformGroup::Miniprogram => "miniprogram",
            PlatformGroup::Pay => "pay",
            PlatformGroup::Share => "share",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PlatformGroup::Miniprogram => "小程序",
            PlatformGroup::Pay => "微信支付",
            PlatformGroup::Share => "分享",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "miniprogram" => Some(PlatformGroup::Miniprogram),
            "pay" => Some(PlatformGroup::Pay),
            "share" => Some(PlatformGroup::Share),
            _ => None,
        }
    }
}

pub const PLATFORM_GROUPS: [PlatformGroup; 3] = [
    PlatformGroup::Miniprogram,
    PlatformGroup::Pay,
    PlatformGroup::Share,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigSource {
    Db,
    Env,
    Missing,
}

impl ConfigSource {
    pub fn as_str(self) -> &'static str {
        match self {
            ConfigSource::Db => "db",
            ConfigSource::Env => "env",
            ConfigSource::Missing => "missing",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PlatformFieldSpec {
    pub key: &'static str,
    pub env_name: &'static str,
    pub group: PlatformGroup,
    pub label: &'static str,
    /// 敏感字段：GET 只返回固定掩码，永不返回原值；私钥禁止下载。
    pub sensitive: bool,
}

pub const PLATFORM_FIELDS: &[PlatformFieldSpec] = &[
    PlatformFieldSpec {
        key: "wechat_app_id",
        env_name: "WECHAT_APP_ID",
        group: PlatformGroup::Miniprogram,
        label: "小程序 AppID",
        sensitive: false,
    },
    PlatformFieldSpec {
        key: "wechat_app_secret",
        env_name: "WECHAT_APP_SECRET",
        group: PlatformGroup::Miniprogram,
        label: "小程序 AppSecret",
        sensitive: true,
    },
    PlatformFieldSpec {
        key: "wechat_pay_mch_id",
        env_name: "WECHAT_PAY_MCH_ID",
        group: PlatformGroup::Pay,
        label: "微信支付商户号",
        sensitive: false,
    },
    PlatformFieldSpec {
        key: "wechat_pay_mch_serial_no",
        env_name: "WECHAT_PAY_MCH_SERIAL_NO",
        group: PlatformGroup::Pay,
        label: "商户证书序列号",
        sensitive: false,
    },
    PlatformFieldSpec {
        key: "wechat_pay_private_key",
        env_name: "WECHAT_PAY_PRIVATE_KEY",
        group: PlatformGroup::Pay,
        label: "商户 API 私钥",
        sensitive: true,
    },
    PlatformFieldSpec {
        key: "wechat_pay_api_v3_key",
        env_name: "WECHAT_PAY_API_V3_KEY",
        group: PlatformGroup::Pay,
        label: "APIv3 密钥",
        sensitive: true,
    },
    PlatformFieldSpec {
        key: "wechat_pay_platform_public_key",
        env_name: "WECHAT_PAY_PLATFORM_PUBLIC_KEY",
        group: PlatformGroup::Pay,
        label: "微信支付平台证书 / 公钥",
        sensitive: false,
    },
    PlatformFieldSpec {
        key: "wechat_pay_notify_url",
        env_name: "WECHAT_PAY_NOTIFY_URL",
        group: PlatformGroup::Pay,
        label: "支付回调地址",
        sensitive: false,
    },
    PlatformFieldSpec {
        key: "share_link_base",
        env_name: "SHARE_LINK_BASE",
        group: PlatformGroup::Share,
        label: "分享链接基础域名",
        sensitive: false,
    },
];

pub fn field_spec(key: &str) -> Option<&'static PlatformFieldSpec> {
    PLATFORM_FIELDS.iter().find(|spec| spec.key == key)
}

/// 字段名归一化：同时接受规范 key、对应环境变量名（大小写不敏感）以及文档常用点分别名。
pub fn canonical_field_key(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    if let Some(spec) = field_spec(trimmed) {
        return Some(spec.key);
    }
    if let Some(spec) = PLATFORM_FIELDS
        .iter()
        .find(|spec| spec.env_name.eq_ignore_ascii_case(trimmed))
    {
        return Some(spec.key);
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "mp.app_id" | "miniprogram.app_id" => Some("wechat_app_id"),
        "mp.app_secret" | "miniprogram.app_secret" => Some("wechat_app_secret"),
        "pay.mch_id" => Some("wechat_pay_mch_id"),
        "pay.mch_serial_no" => Some("wechat_pay_mch_serial_no"),
        "pay.private_key" => Some("wechat_pay_private_key"),
        "pay.api_v3_key" => Some("wechat_pay_api_v3_key"),
        "pay.platform_cert" | "pay.platform_public_key" => Some("wechat_pay_platform_public_key"),
        "pay.notify_url" => Some("wechat_pay_notify_url"),
        "share.link_base" | "share.base_url" | "share_link_base" => Some("share_link_base"),
        _ => None,
    }
}

/// 生产启动「env 或库内任一存在即可」的必需平台字段（含 env 名与字段名）。
pub const PRODUCTION_REQUIRED_PLATFORM_FIELDS: &[&str] = &[
    "wechat_app_id",
    "wechat_app_secret",
    "wechat_pay_mch_id",
    "wechat_pay_mch_serial_no",
    "wechat_pay_private_key",
    "wechat_pay_api_v3_key",
    "wechat_pay_platform_public_key",
    "wechat_pay_notify_url",
    "share_link_base",
];

/// 掩码规则：敏感字段固定 8 个星号；非敏感字段保留可识别前后缀（URL 保留协议与主机）。
pub fn mask_platform_value(spec: &PlatformFieldSpec, value: &str) -> String {
    if spec.sensitive {
        return "********".to_string();
    }
    match spec.key {
        "wechat_app_id" => mask_edges(value, 2, 4),
        "wechat_pay_mch_id" => mask_edges(value, 2, 2),
        "wechat_pay_mch_serial_no" => mask_edges(value, 4, 4),
        // PEM 边界符也属于原文，平台证书/公钥不返回任何原文片段，仅以 configured + metadata 展示。
        "wechat_pay_platform_public_key" => String::new(),
        "wechat_pay_notify_url" | "share_link_base" => mask_url(value),
        _ => mask_edges(value, 2, 2),
    }
}

fn mask_edges(value: &str, left: usize, right: usize) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() <= left + right {
        return "****".to_string();
    }
    let head: String = chars.iter().take(left).collect();
    let tail: String = chars
        .iter()
        .rev()
        .take(right)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{head}****{tail}")
}

fn mask_url(value: &str) -> String {
    match reqwest_url_parts(value) {
        Some((scheme, host, _path)) => format!("{scheme}://{host}/****"),
        None => "********".to_string(),
    }
}

/// 轻量 URL 拆分（不引入额外依赖）：返回 (scheme, host[:port], path)。
fn reqwest_url_parts(value: &str) -> Option<(String, String, String)> {
    let trimmed = value.trim();
    let (scheme, rest) = trimmed.split_once("://")?;
    if scheme.is_empty() || rest.is_empty() {
        return None;
    }
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() {
        return None;
    }
    let host = authority.rsplit('@').next().unwrap_or(authority);
    if host.is_empty() {
        return None;
    }
    Some((
        scheme.to_string(),
        host.to_string(),
        rest[authority_end..].to_string(),
    ))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformFieldView {
    pub field: String,
    pub label: String,
    pub group: String,
    pub sensitive: bool,
    pub configured: bool,
    pub masked: Option<String>,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_by_name: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::time::serde_beijing_opt::serialize"
    )]
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformGroupView {
    pub group: String,
    pub label: String,
    pub fields: Vec<PlatformFieldView>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformSelfCheckItem {
    pub code: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// pass / warn / fail
    pub status: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning_level: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformUnverifiedItem {
    pub code: String,
    pub name: String,
    /// 固定为 unverified；本地不发起外部探测。
    pub status: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformSelfCheckReport {
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub checked_at: DateTime<Utc>,
    /// pass / warn / fail
    pub overall: String,
    pub items: Vec<PlatformSelfCheckItem>,
    pub unverified: Vec<PlatformUnverifiedItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformSettingsResponse {
    pub groups: Vec<PlatformGroupView>,
    pub last_self_check: PlatformSelfCheckReport,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PlatformUpdateRequest {
    pub group: String,
    #[serde(default)]
    pub values: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlatformUpdateResponse {
    pub saved: bool,
    pub group: String,
    pub updated_fields: Vec<String>,
    pub sources: BTreeMap<String, String>,
    pub self_check: PlatformSelfCheckReport,
    pub settings: PlatformSettingsResponse,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlatformDeleteResponse {
    pub deleted: bool,
    pub field: String,
    pub source: String,
    pub self_check: PlatformSelfCheckReport,
    pub settings: PlatformSettingsResponse,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_parsing_and_field_specs_are_grouped() {
        assert_eq!(
            PlatformGroup::parse("miniprogram"),
            Some(PlatformGroup::Miniprogram)
        );
        assert_eq!(PlatformGroup::parse("PAY"), Some(PlatformGroup::Pay));
        assert_eq!(PlatformGroup::parse("share"), Some(PlatformGroup::Share));
        assert_eq!(PlatformGroup::parse("other"), None);
        assert_eq!(PLATFORM_FIELDS.len(), 9);
        let pay = PLATFORM_FIELDS
            .iter()
            .filter(|spec| spec.group == PlatformGroup::Pay)
            .count();
        assert_eq!(pay, 6);
        assert_eq!(
            canonical_field_key("wechat_app_secret"),
            Some("wechat_app_secret")
        );
        assert_eq!(
            canonical_field_key("WECHAT_PAY_MCH_ID"),
            Some("wechat_pay_mch_id")
        );
        assert_eq!(
            canonical_field_key("mp.app_secret"),
            Some("wechat_app_secret")
        );
        assert_eq!(
            canonical_field_key("pay.platform_cert"),
            Some("wechat_pay_platform_public_key")
        );
        assert_eq!(canonical_field_key("unknown"), None);
    }

    #[test]
    fn masking_never_exposes_sensitive_values() {
        for key in [
            "wechat_app_secret",
            "wechat_pay_private_key",
            "wechat_pay_api_v3_key",
        ] {
            let spec = field_spec(key).unwrap();
            let masked = mask_platform_value(spec, "super-secret-value-0123456789");
            assert_eq!(masked, "********");
            assert!(!masked.contains("secret"));
        }
        let app_id = field_spec("wechat_app_id").unwrap();
        let masked = mask_platform_value(app_id, "wx1234567890abcdef");
        assert_eq!(masked, "wx****cdef");
        let notify = field_spec("wechat_pay_notify_url").unwrap();
        let masked = mask_platform_value(notify, "https://shop.example.com/mp/pay/notify");
        assert_eq!(masked, "https://shop.example.com/****");
        // 平台证书/公钥不返回任何 PEM 字符（含固定首尾边界符 `--`），仅以 configured + metadata 展示。
        let platform_key = field_spec("wechat_pay_platform_public_key").unwrap();
        for pem in [
            "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----",
            "-----BEGIN PUBLIC KEY-----\nAAAA\n-----END PUBLIC KEY-----",
        ] {
            let masked = mask_platform_value(platform_key, pem);
            assert_eq!(masked, "");
            assert!(!masked.contains('-'));
            assert!(!masked.contains("BEGIN"));
        }
    }
}
