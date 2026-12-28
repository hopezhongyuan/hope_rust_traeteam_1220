//! 平台参数强校验与 13 项本地自检规则。
//!
//! 规则全部为本地静态/密码学结构校验，不发起任何外部网络请求；
//! 「商户号与私钥匹配」「凭据真实有效」「公网可达」固定标记为未验证。

use chrono::{DateTime, Utc};
use serde_json::{json, Value};

use shop_domain::platform::*;
use shop_domain::product::{AppError, ErrorKind};

use super::cert::{
    cert_expiry_status, inspect_platform_key, inspect_private_key, CertExpiryStatus,
};
use super::provider::PlatformConfigProvider;

const MAX_PRIVATE_KEY_LEN: usize = 8 * 1024;
const MAX_CERT_LEN: usize = 16 * 1024;
const MAX_VALUE_LEN: usize = 2048;

#[derive(Debug, Clone)]
pub struct ValidatedField {
    pub normalized: String,
    pub metadata: Value,
}

fn is_placeholder(value: &str) -> bool {
    value.contains('<') || value.contains('>')
}

fn has_whitespace_or_control(value: &str) -> bool {
    value
        .chars()
        .any(|ch| ch.is_whitespace() || ch.is_control())
}

pub fn valid_wechat_app_id(value: &str) -> bool {
    let value = value.trim();
    value.starts_with("wx")
        && value.len() >= 8
        && value.chars().all(|ch| ch.is_ascii_alphanumeric())
        && !is_placeholder(value)
}

pub fn valid_wechat_app_secret(value: &str) -> bool {
    let value = value.trim();
    (8..=128).contains(&value.len())
        && !is_placeholder(value)
        && !has_whitespace_or_control(value)
        && value.chars().all(|ch| ch.is_ascii_graphic())
}

pub fn valid_mch_id(value: &str) -> bool {
    let value = value.trim();
    value.len() == 10 && value.chars().all(|ch| ch.is_ascii_digit())
}

pub fn valid_serial_no_hex(value: &str) -> bool {
    let value = value.trim();
    (8..=64).contains(&value.len()) && value.chars().all(|ch| ch.is_ascii_hexdigit())
}

pub fn valid_api_v3_key(value: &str) -> bool {
    let value = value.trim();
    value.len() == 32
        && value.is_ascii()
        && !is_placeholder(value)
        && !has_whitespace_or_control(value)
}

pub fn notify_url_path_valid(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || is_placeholder(trimmed)
        || trimmed.contains("..")
        || trimmed
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return false;
    }
    let Ok(url) = reqwest::Url::parse(trimmed) else {
        return false;
    };
    if url.host_str().is_none() {
        return false;
    }
    let path = url.path();
    if !path.starts_with('/') || path.len() <= 1 {
        return false;
    }
    if path.contains("//") {
        return false;
    }
    path.chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '/' | '-' | '_' | '.' | '~' | '%'))
}

pub fn notify_url_https(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || is_placeholder(trimmed)
        || trimmed
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return false;
    }
    match reqwest::Url::parse(trimmed) {
        Ok(url) => url.scheme() == "https" && url.host_str().is_some(),
        Err(_) => false,
    }
}

pub fn share_link_base_valid(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || is_placeholder(trimmed)
        || trimmed
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return false;
    }
    match reqwest::Url::parse(trimmed) {
        Ok(url) => {
            matches!(url.scheme(), "http" | "https")
                && url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
                && (url.path().is_empty() || url.path() == "/")
        }
        Err(_) => false,
    }
}

fn invalid_field(field: &str, rule: &'static str, message: &str) -> AppError {
    AppError::new(ErrorKind::BadRequest, "PLATFORM_FIELD_INVALID", message)
        .with_field(field)
        .with_details(json!({ "field": field, "rule": rule }))
}

fn expiry_error(field: &str, code: &str, message: &str, rule: &str) -> AppError {
    AppError::new(ErrorKind::BadRequest, code, message)
        .with_field(field)
        .with_details(json!({ "field": field, "rule": rule }))
}

/// 保存前的强校验 + 规范化 + 结构化元数据提取。错误只包含字段名与规则码，不包含原值。
pub fn validate_field_value(
    field: &str,
    raw: &str,
    now: DateTime<Utc>,
) -> Result<ValidatedField, AppError> {
    let spec = field_spec(field).ok_or_else(|| {
        AppError::validation("field", "未知的平台参数字段").with_details(json!({ "field": field }))
    })?;
    let raw_trimmed = raw.trim();
    if raw_trimmed.is_empty() {
        return Err(invalid_field(field, "EMPTY_VALUE", "平台参数值不能为空"));
    }
    let max_len = match field {
        "wechat_pay_private_key" => MAX_PRIVATE_KEY_LEN,
        "wechat_pay_platform_public_key" => MAX_CERT_LEN,
        _ => MAX_VALUE_LEN,
    };
    if raw.len() > max_len {
        return Err(AppError::new(
            ErrorKind::BadRequest,
            "PLATFORM_FILE_TOO_LARGE",
            "平台参数内容超出大小限制",
        )
        .with_field(field)
        .with_details(json!({ "field": field, "rule": "VALUE_TOO_LONG" })));
    }
    let normalized = match spec.key {
        "wechat_app_id" => {
            if !valid_wechat_app_id(raw) {
                return Err(invalid_field(
                    field,
                    "APP_ID_FORMAT",
                    "AppID 须以 wx 开头，至少 8 位且仅含字母数字",
                ));
            }
            raw.trim().to_string()
        }
        "wechat_app_secret" => {
            if !valid_wechat_app_secret(raw) {
                return Err(invalid_field(
                    field,
                    "APP_SECRET_LENGTH",
                    "AppSecret 长度须为 8–128 位且不含空白或占位符",
                ));
            }
            raw.trim().to_string()
        }
        "wechat_pay_mch_id" => {
            if !valid_mch_id(raw) {
                return Err(invalid_field(
                    field,
                    "MCH_ID_FORMAT",
                    "商户号须为 10 位数字",
                ));
            }
            raw.trim().to_string()
        }
        "wechat_pay_mch_serial_no" => {
            if !valid_serial_no_hex(raw) {
                return Err(invalid_field(
                    field,
                    "MCH_SERIAL_HEX",
                    "商户证书序列号须为 8–64 位十六进制字符",
                ));
            }
            raw.trim().to_string()
        }
        "wechat_pay_api_v3_key" => {
            if !valid_api_v3_key(raw) {
                return Err(invalid_field(
                    field,
                    "API_V3_KEY_LENGTH",
                    "APIv3 密钥须为 32 字节 ASCII 且不含空白",
                ));
            }
            raw.trim().to_string()
        }
        "wechat_pay_private_key" => {
            let normalized = super::cert::normalize_pem_input(raw, false);
            let info = inspect_private_key(&normalized, false)
                .map_err(|err| invalid_field(field, "PRIVATE_KEY_PEM", &err.message))?;
            if info.rsa_bits < 2048 {
                return Err(invalid_field(
                    field,
                    "PRIVATE_KEY_RSA_BITS",
                    "私钥 RSA 位数不得低于 2048",
                ));
            }
            normalized
        }
        "wechat_pay_platform_public_key" => {
            let normalized = super::cert::normalize_pem_input(raw, false);
            let info = inspect_platform_key(&normalized, false)
                .map_err(|err| invalid_field(field, "PLATFORM_KEY_PARSE", &err.message))?;
            if info.rsa_bits < 2048 {
                return Err(invalid_field(
                    field,
                    "PLATFORM_KEY_RSA_BITS",
                    "平台证书 / 公钥 RSA 位数不得低于 2048",
                ));
            }
            if let Some(not_before) = info.not_before {
                if not_before > now {
                    return Err(expiry_error(
                        field,
                        "PLATFORM_CERT_NOT_YET_VALID",
                        "平台证书尚未生效",
                        "PLATFORM_CERT_NOT_YET_VALID",
                    ));
                }
            }
            if let Some(not_after) = info.not_after {
                if not_after <= now {
                    return Err(expiry_error(
                        field,
                        "PLATFORM_CERT_EXPIRED",
                        "平台证书已过期，禁止保存",
                        "PLATFORM_CERT_EXPIRED",
                    ));
                }
            }
            super::cert::platform_spki_pem(&normalized, false)
                .map_err(|err| invalid_field(field, "PLATFORM_KEY_PARSE", &err.message))?;
            normalized
        }
        "wechat_pay_notify_url" => {
            if !notify_url_https(raw) {
                return Err(invalid_field(
                    field,
                    "NOTIFY_URL_HTTPS",
                    "支付回调地址必须使用 https",
                ));
            }
            if !notify_url_path_valid(raw) {
                return Err(invalid_field(
                    field,
                    "NOTIFY_URL_PATH",
                    "支付回调地址路径不合法",
                ));
            }
            raw.trim().to_string()
        }
        "share_link_base" => {
            if !share_link_base_valid(raw) {
                return Err(invalid_field(
                    field,
                    "SHARE_LINK_BASE_FORMAT",
                    "分享域名须为合法的 http/https URL（不含查询串与片段）",
                ));
            }
            raw.trim().trim_end_matches('/').to_string()
        }
        _ => raw.trim().to_string(),
    };
    let metadata = build_metadata(field, &normalized)?;
    Ok(ValidatedField {
        normalized,
        metadata,
    })
}

pub fn build_metadata(field: &str, normalized: &str) -> Result<Value, AppError> {
    match field {
        "wechat_pay_private_key" => {
            let info = inspect_private_key(normalized, false)
                .map_err(|err| invalid_field(field, "PRIVATE_KEY_PEM", &err.message))?;
            Ok(json!({
                "pem_type": info.pem_type,
                "rsa_bits": info.rsa_bits,
                "fingerprint": info.fingerprint,
            }))
        }
        "wechat_pay_platform_public_key" => {
            let info = inspect_platform_key(normalized, false)
                .map_err(|err| invalid_field(field, "PLATFORM_KEY_PARSE", &err.message))?;
            Ok(serde_json::to_value(info).unwrap_or_else(|_| json!({})))
        }
        _ => Ok(json!({})),
    }
}

fn item(
    code: &str,
    name: &str,
    field: Option<&str>,
    status: &str,
    message: impl Into<String>,
    warning_level: Option<&str>,
) -> PlatformSelfCheckItem {
    PlatformSelfCheckItem {
        code: code.to_string(),
        name: name.to_string(),
        field: field.map(str::to_string),
        status: status.to_string(),
        message: message.into(),
        warning_level: warning_level.map(str::to_string),
    }
}

fn status_of(pass: bool) -> &'static str {
    if pass {
        "pass"
    } else {
        "fail"
    }
}

fn missing_item(code: &str, name: &str, field: &str, message: &str) -> PlatformSelfCheckItem {
    item(
        code,
        name,
        Some(field),
        "fail",
        format!("未配置：{message}"),
        None,
    )
}

/// 13 项本地规则自检；任一库内密文解密失败直接返回 `PLATFORM_SECRET_DECRYPT_FAILED`，不回落 env。
pub fn run_local_self_check(
    provider: &PlatformConfigProvider,
    now: DateTime<Utc>,
) -> Result<PlatformSelfCheckReport, AppError> {
    let mut items: Vec<PlatformSelfCheckItem> = Vec::with_capacity(13);

    // 1. AppID 格式
    let app_id = resolve(provider, "wechat_app_id")?;
    items.push(match app_id {
        None => missing_item(
            "APP_ID_FORMAT",
            "AppID 格式",
            "wechat_app_id",
            "WECHAT_APP_ID",
        ),
        Some(value) => {
            let ok = valid_wechat_app_id(&value);
            item(
                "APP_ID_FORMAT",
                "AppID 格式",
                Some("wechat_app_id"),
                status_of(ok),
                if ok {
                    "AppID 格式合法"
                } else {
                    "AppID 须以 wx 开头，至少 8 位且仅含字母数字"
                },
                None,
            )
        }
    });

    // 2. Secret 长度
    let secret = resolve(provider, "wechat_app_secret")?;
    items.push(match secret {
        None => missing_item(
            "APP_SECRET_LENGTH",
            "Secret 长度",
            "wechat_app_secret",
            "WECHAT_APP_SECRET",
        ),
        Some(value) => {
            let ok = valid_wechat_app_secret(&value);
            item(
                "APP_SECRET_LENGTH",
                "Secret 长度",
                Some("wechat_app_secret"),
                status_of(ok),
                if ok {
                    "AppSecret 长度与字符集合法"
                } else {
                    "AppSecret 长度须为 8–128 位且不含空白或占位符"
                },
                None,
            )
        }
    });

    // 3. 商户号 10 位数字
    let mch_id = resolve(provider, "wechat_pay_mch_id")?;
    items.push(match mch_id {
        None => missing_item(
            "MCH_ID_FORMAT",
            "商户号格式",
            "wechat_pay_mch_id",
            "WECHAT_PAY_MCH_ID",
        ),
        Some(value) => {
            let ok = valid_mch_id(&value);
            item(
                "MCH_ID_FORMAT",
                "商户号格式",
                Some("wechat_pay_mch_id"),
                status_of(ok),
                if ok {
                    "商户号为 10 位数字"
                } else {
                    "商户号须为 10 位数字"
                },
                None,
            )
        }
    });

    // 4. 序列号 hex
    let serial = resolve(provider, "wechat_pay_mch_serial_no")?;
    items.push(match serial {
        None => missing_item(
            "MCH_SERIAL_HEX",
            "证书序列号格式",
            "wechat_pay_mch_serial_no",
            "WECHAT_PAY_MCH_SERIAL_NO",
        ),
        Some(value) => {
            let ok = valid_serial_no_hex(&value);
            item(
                "MCH_SERIAL_HEX",
                "证书序列号格式",
                Some("wechat_pay_mch_serial_no"),
                status_of(ok),
                if ok {
                    "商户证书序列号为十六进制"
                } else {
                    "商户证书序列号须为 8–64 位十六进制字符"
                },
                None,
            )
        }
    });

    // 5. API v3 密钥 32 字节
    let api_v3 = resolve(provider, "wechat_pay_api_v3_key")?;
    items.push(match api_v3 {
        None => missing_item(
            "API_V3_KEY_LENGTH",
            "APIv3 密钥长度",
            "wechat_pay_api_v3_key",
            "WECHAT_PAY_API_V3_KEY",
        ),
        Some(value) => {
            let ok = valid_api_v3_key(&value);
            item(
                "API_V3_KEY_LENGTH",
                "APIv3 密钥长度",
                Some("wechat_pay_api_v3_key"),
                status_of(ok),
                if ok {
                    "APIv3 密钥为 32 字节 ASCII"
                } else {
                    "APIv3 密钥须为 32 字节 ASCII 且不含空白"
                },
                None,
            )
        }
    });

    // 6/7. 私钥 PEM 结构与 RSA 位数
    let private_key = resolve(provider, "wechat_pay_private_key")?;
    match private_key.as_deref() {
        None => {
            items.push(missing_item(
                "PRIVATE_KEY_PEM",
                "私钥 PEM 结构",
                "wechat_pay_private_key",
                "WECHAT_PAY_PRIVATE_KEY",
            ));
            items.push(missing_item(
                "PRIVATE_KEY_RSA_BITS",
                "私钥 RSA 位数",
                "wechat_pay_private_key",
                "WECHAT_PAY_PRIVATE_KEY",
            ));
        }
        Some(value) => match inspect_private_key(value, true) {
            Ok(info) => {
                items.push(item(
                    "PRIVATE_KEY_PEM",
                    "私钥 PEM 结构",
                    Some("wechat_pay_private_key"),
                    "pass",
                    "私钥 PEM 结构可解析",
                    None,
                ));
                let ok = info.rsa_bits >= 2048;
                items.push(item(
                    "PRIVATE_KEY_RSA_BITS",
                    "私钥 RSA 位数",
                    Some("wechat_pay_private_key"),
                    status_of(ok),
                    if ok {
                        format!("私钥 RSA 位数 {} 位", info.rsa_bits)
                    } else {
                        "私钥 RSA 位数不得低于 2048".to_string()
                    },
                    None,
                ));
            }
            Err(_) => {
                items.push(item(
                    "PRIVATE_KEY_PEM",
                    "私钥 PEM 结构",
                    Some("wechat_pay_private_key"),
                    "fail",
                    "私钥 PEM 结构无法解析",
                    None,
                ));
                items.push(item(
                    "PRIVATE_KEY_RSA_BITS",
                    "私钥 RSA 位数",
                    Some("wechat_pay_private_key"),
                    "fail",
                    "私钥无法解析，无法校验 RSA 位数",
                    None,
                ));
            }
        },
    }

    // 8/9. 平台证书/公钥可解析且未过期（30/7 天预警）
    let platform_key = resolve(provider, "wechat_pay_platform_public_key")?;
    match platform_key.as_deref() {
        None => {
            items.push(missing_item(
                "PLATFORM_KEY_PARSE",
                "平台证书 / 公钥可解析",
                "wechat_pay_platform_public_key",
                "WECHAT_PAY_PLATFORM_PUBLIC_KEY",
            ));
            items.push(missing_item(
                "PLATFORM_CERT_EXPIRY",
                "平台证书有效期",
                "wechat_pay_platform_public_key",
                "WECHAT_PAY_PLATFORM_PUBLIC_KEY",
            ));
        }
        Some(value) => match inspect_platform_key(value, true) {
            Ok(info) => {
                let bits_ok = info.rsa_bits >= 2048;
                let spki_ok = super::cert::platform_spki_pem(value, true).is_ok();
                let parse_ok = bits_ok && spki_ok;
                let parse_message = if !bits_ok {
                    "平台证书 / 公钥 RSA 位数不得低于 2048".to_string()
                } else if !spki_ok {
                    "平台公钥无法导出为 SPKI 格式，请检查 PEM 编码".to_string()
                } else {
                    format!(
                        "平台证书 / 公钥 PEM 可解析并已统一为 SPKI（RSA {} 位）",
                        info.rsa_bits
                    )
                };
                items.push(item(
                    "PLATFORM_KEY_PARSE",
                    "平台证书 / 公钥可解析",
                    Some("wechat_pay_platform_public_key"),
                    status_of(parse_ok),
                    parse_message,
                    None,
                ));
                items.push(expiry_check_item(&info, now));
            }
            Err(err) => {
                items.push(item(
                    "PLATFORM_KEY_PARSE",
                    "平台证书 / 公钥可解析",
                    Some("wechat_pay_platform_public_key"),
                    "fail",
                    format!("平台证书 / 公钥解析失败：{}", err.message),
                    None,
                ));
                items.push(item(
                    "PLATFORM_CERT_EXPIRY",
                    "平台证书有效期",
                    Some("wechat_pay_platform_public_key"),
                    "fail",
                    "平台证书 / 公钥无法解析，无法校验证书有效期",
                    None,
                ));
            }
        },
    }

    // 10/11. 回调地址必须 https 且路径合法
    let notify_url = resolve(provider, "wechat_pay_notify_url")?;
    match notify_url.as_deref() {
        None => {
            items.push(missing_item(
                "NOTIFY_URL_HTTPS",
                "回调地址 HTTPS",
                "wechat_pay_notify_url",
                "WECHAT_PAY_NOTIFY_URL",
            ));
            items.push(missing_item(
                "NOTIFY_URL_PATH",
                "回调地址路径",
                "wechat_pay_notify_url",
                "WECHAT_PAY_NOTIFY_URL",
            ));
        }
        Some(value) => {
            let https_ok = notify_url_https(value);
            items.push(item(
                "NOTIFY_URL_HTTPS",
                "回调地址 HTTPS",
                Some("wechat_pay_notify_url"),
                status_of(https_ok),
                if https_ok {
                    "回调地址使用 https"
                } else {
                    "支付回调地址必须使用 https"
                },
                None,
            ));
            let path_ok = notify_url_path_valid(value);
            items.push(item(
                "NOTIFY_URL_PATH",
                "回调地址路径",
                Some("wechat_pay_notify_url"),
                status_of(path_ok),
                if path_ok {
                    "回调地址路径合法"
                } else {
                    "支付回调地址路径不合法"
                },
                None,
            ));
        }
    }

    // 12. 分享域名格式
    let share_base = resolve(provider, "share_link_base")?;
    items.push(match share_base {
        None => missing_item(
            "SHARE_LINK_BASE_FORMAT",
            "分享域名格式",
            "share_link_base",
            "SHARE_LINK_BASE",
        ),
        Some(value) => {
            let ok = share_link_base_valid(&value);
            item(
                "SHARE_LINK_BASE_FORMAT",
                "分享域名格式",
                Some("share_link_base"),
                status_of(ok),
                if ok {
                    "分享域名格式合法"
                } else {
                    "分享域名须为合法的 http/https URL（不含查询串与片段）"
                },
                None,
            )
        }
    });

    // 13. 配置加密密钥（本进程仅在使用合法 32 字节密钥时才会构造）
    items.push(item(
        "CONFIG_ENCRYPTION_KEY",
        "配置加密密钥",
        None,
        "pass",
        "配置加密密钥已配置（AES-256-GCM，密文版本 v1）",
        None,
    ));

    let unverified = vec![
        PlatformUnverifiedItem {
            code: "MCH_KEY_MATCH".to_string(),
            name: "商户号与私钥匹配".to_string(),
            status: "unverified".to_string(),
            message: "未验证：本地无法核验商户号与私钥是否匹配".to_string(),
        },
        PlatformUnverifiedItem {
            code: "CREDENTIAL_VALIDITY".to_string(),
            name: "凭据真实有效".to_string(),
            status: "unverified".to_string(),
            message: "未验证：本地不连接微信平台，无法确认凭据真实有效".to_string(),
        },
        PlatformUnverifiedItem {
            code: "PUBLIC_REACHABILITY".to_string(),
            name: "公网可达".to_string(),
            status: "unverified".to_string(),
            message: "未验证：本地不发起公网探测，无法确认回调地址公网可达".to_string(),
        },
    ];

    let overall = if items.iter().any(|entry| entry.status == "fail") {
        "fail"
    } else if items.iter().any(|entry| entry.status == "warn") {
        "warn"
    } else {
        "pass"
    };
    Ok(PlatformSelfCheckReport {
        checked_at: now,
        overall: overall.to_string(),
        items,
        unverified,
    })
}

fn resolve(provider: &PlatformConfigProvider, field: &str) -> Result<Option<String>, AppError> {
    provider.resolve_value(field)
}

fn expiry_check_item(
    info: &super::cert::PlatformKeyInfo,
    now: DateTime<Utc>,
) -> PlatformSelfCheckItem {
    match cert_expiry_status(info, now) {
        None => item(
            "PLATFORM_CERT_EXPIRY",
            "平台证书有效期",
            Some("wechat_pay_platform_public_key"),
            "pass",
            "平台公钥无有效期限制",
            None,
        ),
        Some(CertExpiryStatus::Valid { days_left }) => item(
            "PLATFORM_CERT_EXPIRY",
            "平台证书有效期",
            Some("wechat_pay_platform_public_key"),
            "pass",
            format!("平台证书有效，剩余 {days_left} 天"),
            None,
        ),
        Some(CertExpiryStatus::Warn30 { days_left }) => item(
            "PLATFORM_CERT_EXPIRY",
            "平台证书有效期",
            Some("wechat_pay_platform_public_key"),
            "warn",
            format!("平台证书将在 {days_left} 天内到期，请及时轮换"),
            Some("30d"),
        ),
        Some(CertExpiryStatus::Warn7 { days_left }) => item(
            "PLATFORM_CERT_EXPIRY",
            "平台证书有效期",
            Some("wechat_pay_platform_public_key"),
            "warn",
            format!("平台证书将在 {days_left} 天内到期，请立即轮换"),
            Some("7d"),
        ),
        Some(CertExpiryStatus::Expired { .. }) => item(
            "PLATFORM_CERT_EXPIRY",
            "平台证书有效期",
            Some("wechat_pay_platform_public_key"),
            "fail",
            "平台证书已过期",
            None,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone};

    fn cert_info(days: i64) -> super::super::cert::PlatformKeyInfo {
        let now = Utc.with_ymd_and_hms(2026, 12, 27, 0, 0, 0).unwrap();
        super::super::cert::PlatformKeyInfo {
            pem_type: "certificate".to_string(),
            rsa_bits: 2048,
            serial_no: Some("1A2B".to_string()),
            not_before: Some(now - Duration::days(100)),
            not_after: Some(now + Duration::days(days)),
            fingerprint: "f".repeat(64),
        }
    }

    #[test]
    fn expiry_warning_levels_are_30_and_7_days() {
        let now = Utc.with_ymd_and_hms(2026, 12, 27, 0, 0, 0).unwrap();
        let warn30 = expiry_check_item(&cert_info(20), now);
        assert_eq!(warn30.status, "warn");
        assert_eq!(warn30.warning_level.as_deref(), Some("30d"));
        let warn7 = expiry_check_item(&cert_info(3), now);
        assert_eq!(warn7.status, "warn");
        assert_eq!(warn7.warning_level.as_deref(), Some("7d"));
        let expired = expiry_check_item(&cert_info(-1), now);
        assert_eq!(expired.status, "fail");
        let valid = expiry_check_item(&cert_info(60), now);
        assert_eq!(valid.status, "pass");
    }

    #[test]
    fn local_rules_validate_formats_without_echoing_values() {
        let now = Utc.with_ymd_and_hms(2026, 12, 27, 0, 0, 0).unwrap();
        assert!(valid_wechat_app_id("wx12345678"));
        assert!(!valid_wechat_app_id("ab12345678"));
        assert!(valid_wechat_app_secret("secret-0123456789"));
        assert!(!valid_wechat_app_secret("short"));
        assert!(valid_mch_id("1234567890"));
        assert!(!valid_mch_id("123456"));
        assert!(valid_serial_no_hex("1A2B3C4D5E6F"));
        assert!(!valid_serial_no_hex("not-hex-value"));
        assert!(valid_api_v3_key("0123456789abcdef0123456789abcdef"));
        assert!(!valid_api_v3_key("short"));
        assert!(notify_url_https("https://shop.example.com/mp/pay/notify"));
        assert!(!notify_url_https("http://shop.example.com/mp/pay/notify"));
        assert!(notify_url_path_valid(
            "https://shop.example.com/mp/pay/notify"
        ));
        assert!(!notify_url_path_valid("https://shop.example.com/"));
        assert!(!notify_url_path_valid(
            "https://shop.example.com/mp/../notify"
        ));
        assert!(share_link_base_valid("https://hopemall.cn"));
        assert!(!share_link_base_valid("ftp://hopemall.cn"));
        let err = validate_field_value("wechat_app_secret", "tiny", now).unwrap_err();
        assert_eq!(err.code, "PLATFORM_FIELD_INVALID");
        assert!(!err.message.contains("tiny"));
    }
}
