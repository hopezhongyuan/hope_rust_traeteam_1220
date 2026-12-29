//! 启动期环境配置：APP_ENV 白名单校验、生产严格模式校验与非生产密钥兜底警告。
//!
//! 生产严格模式只影响 `APP_ENV=production`；未设置、空值、`development`、`test`
//! 保持既有开发/测试/e2e 行为。非法 `APP_ENV`（例如拼写 `prod`）启动即失败，
//! 避免静默回落到非生产语义而启用 mock 适配器或开发密钥。

use std::fmt;
use std::str::FromStr;

use sqlx::postgres::PgConnectOptions;

use crate::cache::is_valid_redis_url;
use crate::platform::crypto::parse_config_key_strict;
use crate::settings::crypto::parse_phone_key_strict;

pub const VALID_APP_ENVS: &str = "development / test / production";

const MOCK_FORBIDDEN_ADAPTERS: [&str; 4] = [
    "WECHAT_ADAPTER",
    "WECHAT_PAY_ADAPTER",
    "MARKETING_ADAPTER",
    "DISTRIBUTION_WECHAT_ADAPTER",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError(pub String);

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ConfigError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppEnv {
    Development,
    Test,
    Production,
}

impl AppEnv {
    pub fn parse(raw: Option<&str>) -> Result<Self, ConfigError> {
        let normalized = raw
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_ascii_lowercase);
        match normalized.as_deref() {
            None | Some("development") => Ok(Self::Development),
            Some("test") => Ok(Self::Test),
            Some("production") => Ok(Self::Production),
            Some(other) => Err(ConfigError(format!(
                "APP_ENV={other} 非法：合法值仅为 {VALID_APP_ENVS}（未设置或空值按 development 处理）"
            ))),
        }
    }

    pub fn from_env() -> Result<Self, ConfigError> {
        let raw = std::env::var("APP_ENV").ok();
        Self::parse(raw.as_deref())
    }

    pub fn is_production(self) -> bool {
        matches!(self, Self::Production)
    }

    pub fn mock_allowed(self) -> bool {
        matches!(self, Self::Development | Self::Test)
    }
}

/// 适配器 mock 门禁：仅 `development`/`test`（含未设置）允许 mock；
/// `production` 或非法 `APP_ENV` 一律不允许，防止拼写错误静默启用 mock。
pub fn mock_allowed_from_env() -> bool {
    AppEnv::from_env()
        .map(AppEnv::mock_allowed)
        .unwrap_or(false)
}

pub fn is_production_from_env() -> bool {
    matches!(AppEnv::from_env(), Ok(AppEnv::Production))
}

/// 启动入口调用：校验 `APP_ENV` 白名单；`production` 下额外校验适配器与必需配置，
/// 所有问题一次性汇总返回。
pub fn validate_startup_from_env() -> Result<AppEnv, ConfigError> {
    validate_startup_with(|name| std::env::var(name).ok())
}

pub fn validate_startup_with<F>(get: F) -> Result<AppEnv, ConfigError>
where
    F: Fn(&str) -> Option<String>,
{
    let raw_app_env = get("APP_ENV");
    let app_env = AppEnv::parse(raw_app_env.as_deref())?;
    if app_env.is_production() {
        let errors = production_config_errors(&get);
        if !errors.is_empty() {
            let mut message = format!("生产环境启动配置校验失败（共 {} 项）：", errors.len());
            for error in errors {
                message.push_str("\n  - ");
                message.push_str(&error);
            }
            return Err(ConfigError(message));
        }
    }
    Ok(app_env)
}

fn trimmed<F>(get: &F, name: &str) -> Option<String>
where
    F: Fn(&str) -> Option<String>,
{
    get(name)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn is_placeholder(value: &str) -> bool {
    value.contains('<') || value.contains('>')
}

fn has_whitespace_or_control(value: &str) -> bool {
    value
        .chars()
        .any(|ch| ch.is_whitespace() || ch.is_control())
}

fn is_reasonable_secret(value: &str, min_len: usize) -> bool {
    value.len() >= min_len && !is_placeholder(value) && !has_whitespace_or_control(value)
}

fn is_valid_http_url(value: &str) -> bool {
    if is_placeholder(value) || has_whitespace_or_control(value) {
        return false;
    }
    match reqwest::Url::parse(value) {
        Ok(url) => matches!(url.scheme(), "http" | "https") && url.host_str().is_some(),
        Err(_) => false,
    }
}

fn production_config_errors<F>(get: &F) -> Vec<String>
where
    F: Fn(&str) -> Option<String>,
{
    let mut errors = Vec::new();

    for name in MOCK_FORBIDDEN_ADAPTERS {
        if trimmed(get, name)
            .map(|value| value.eq_ignore_ascii_case("mock"))
            .unwrap_or(false)
        {
            errors.push(format!(
                "生产环境禁止使用 mock 适配器：{name}=mock，请改为真实适配器"
            ));
        }
    }

    fn require<F>(
        get: &F,
        errors: &mut Vec<String>,
        name: &str,
        description: &str,
    ) -> Option<String>
    where
        F: Fn(&str) -> Option<String>,
    {
        match trimmed(get, name) {
            Some(value) => Some(value),
            None => {
                errors.push(format!("缺少必需变量 {name}（{description}）"));
                None
            }
        }
    }

    if let Some(value) = require(
        get,
        &mut errors,
        "DATABASE_URL",
        "PostgreSQL 应用账号连接串，postgres:// 或 postgresql://",
    ) {
        if is_placeholder(&value) {
            errors.push("DATABASE_URL 格式非法：仍为占位符".to_string());
        } else if !(value.starts_with("postgres://") || value.starts_with("postgresql://")) {
            errors
                .push("DATABASE_URL 格式非法：须以 postgres:// 或 postgresql:// 开头".to_string());
        } else if PgConnectOptions::from_str(&value).is_err() {
            errors.push("DATABASE_URL 格式非法：无法解析为 PostgreSQL 连接串".to_string());
        }
    }

    if let Some(value) = require(
        get,
        &mut errors,
        "CONFIG_ENCRYPTION_KEY",
        "平台参数 AES-256-GCM 密钥，64 位 hex 或 base64 编码的 32 字节",
    ) {
        if parse_config_key_strict(&value).is_none() {
            errors.push(
                "CONFIG_ENCRYPTION_KEY 格式非法：须为 64 位 hex 或 base64 编码的 32 字节密钥"
                    .to_string(),
            );
        }
    }

    if let Some(value) = require(
        get,
        &mut errors,
        "PHONE_ENCRYPTION_KEY",
        "手机号 AES-256-GCM 密钥，64 位 hex 或 base64 编码的 32 字节",
    ) {
        if parse_phone_key_strict(&value).is_none() {
            errors.push(
                "PHONE_ENCRYPTION_KEY 格式非法：须为 64 位 hex 或 base64 编码的 32 字节密钥"
                    .to_string(),
            );
        }
    }

    if let Some(value) = require(
        get,
        &mut errors,
        "SERVICE_API_TOKEN",
        "内部接口 x-service-token 静态凭证，至少 8 位且不含空白",
    ) {
        if !is_reasonable_secret(&value, 8) {
            errors.push("SERVICE_API_TOKEN 格式非法：至少 8 位且不得含空白或占位符".to_string());
        }
    }

    if let Some(value) = require(
        get,
        &mut errors,
        "ANALYTICS_EXPORT_SIGNING_SECRET",
        "数据分析导出签名密钥，至少 8 位且不含空白",
    ) {
        if !is_reasonable_secret(&value, 8) {
            errors.push(
                "ANALYTICS_EXPORT_SIGNING_SECRET 格式非法：至少 8 位且不得含空白或占位符"
                    .to_string(),
            );
        }
    }

    // WECHAT_APP_ID / WECHAT_APP_SECRET / WECHAT_PAY_* / SHARE_LINK_BASE 自平台参数模块起
    // 改为「env 或库内任一存在即可」，连库后由 validate_post_db_production_fields 补校验；
    // 连库前不再要求这些变量必填，也不对 env 中的值做格式拦截（库内值优先覆盖）。

    if let Some(value) = require(
        get,
        &mut errors,
        "OSS_ENDPOINT",
        "OSS Endpoint（http/https URL）",
    ) {
        if !is_valid_http_url(&value) {
            errors.push("OSS_ENDPOINT 格式非法：须为合法的 http/https URL".to_string());
        }
    }

    if let Some(value) = require(get, &mut errors, "OSS_BUCKET", "OSS Bucket 名称（3–63 位）")
    {
        let valid_bucket = (3..=63).contains(&value.len())
            && value
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'));
        if !valid_bucket {
            errors.push("OSS_BUCKET 格式非法：长度须为 3–63 且仅含字母数字、-、_、.".to_string());
        }
    }

    if let Some(value) = require(
        get,
        &mut errors,
        "OSS_ACCESS_KEY_ID",
        "OSS AccessKeyId，至少 8 位",
    ) {
        if !is_reasonable_secret(&value, 8) {
            errors.push("OSS_ACCESS_KEY_ID 格式非法：至少 8 位且不得含空白或占位符".to_string());
        }
    }

    if let Some(value) = require(
        get,
        &mut errors,
        "OSS_ACCESS_KEY_SECRET",
        "OSS AccessKeySecret，至少 8 位",
    ) {
        if !is_reasonable_secret(&value, 8) {
            errors
                .push("OSS_ACCESS_KEY_SECRET 格式非法：至少 8 位且不得含空白或占位符".to_string());
        }
    }

    if let Some(value) = trimmed(get, "OSS_PUBLIC_BASE_URL") {
        if !is_valid_http_url(&value) {
            errors
                .push("OSS_PUBLIC_BASE_URL 格式非法：配置时须为合法的 http/https URL".to_string());
        }
    }

    for name in [
        "ASSET_URL_NORMALIZE_ENABLED",
        "OSS_THUMBNAIL_ENABLED",
        "OSS_THUMBNAIL_WEBP_ENABLED",
    ] {
        if let Some(value) = trimmed(get, name) {
            let valid = matches!(
                value.to_ascii_lowercase().as_str(),
                "true" | "false" | "1" | "0" | "yes" | "no" | "on" | "off"
            );
            if !valid {
                errors.push(format!(
                    "{name} 格式非法：须为 true/false（兼容 1/0、yes/no、on/off）"
                ));
            }
        }
    }

    if let Some(value) = trimmed(get, "ASSET_URL_NORMALIZE_PERCENT") {
        let digits_only = value.bytes().all(|b| b.is_ascii_digit());
        let in_range = digits_only && value.parse::<u16>().map(|n| n <= 100).unwrap_or(false);
        if !in_range {
            errors.push("ASSET_URL_NORMALIZE_PERCENT 格式非法：须为 0-100 整数".to_string());
        }
    }

    if let Some(value) = trimmed(get, "ASSET_LEGACY_PROXY_BASE") {
        let url_ok = is_valid_http_url(&value)
            && reqwest::Url::parse(&value)
                .map(|u| {
                    u.query().is_none()
                        && u.fragment().is_none()
                        && u.username().is_empty()
                        && u.password().is_none()
                })
                .unwrap_or(false);
        if !url_ok {
            errors.push(
                "ASSET_LEGACY_PROXY_BASE 格式非法：须为不含账号密码、query 或 fragment 的 http/https 基址"
                    .to_string(),
            );
        }
    }

    if let Some(value) = require(get, &mut errors, "REDIS_URL", "Redis 连接串（redis://...）")
    {
        if !is_valid_redis_url(&value) {
            errors.push(
                "REDIS_URL 格式非法：须为 redis://[user:password@]host[:port][/db] 格式"
                    .to_string(),
            );
        }
    }

    errors
}

/// 非生产环境未显式配置密钥时的启动警告（每条密钥一条，包含泄漏风险提示）。
pub fn insecure_dev_default_warnings_with<F>(get: &F) -> Vec<String>
where
    F: Fn(&str) -> Option<String>,
{
    let mut warnings = Vec::new();
    if trimmed(get, "PHONE_ENCRYPTION_KEY").is_none() {
        warnings.push(
            "非生产环境未设置 PHONE_ENCRYPTION_KEY，将使用代码内开发兜底密钥；生产环境将拒绝启动。该密钥泄漏即数据可解密。"
                .to_string(),
        );
    }
    if trimmed(get, "ANALYTICS_EXPORT_SIGNING_SECRET").is_none() {
        warnings.push(
            "非生产环境未设置 ANALYTICS_EXPORT_SIGNING_SECRET，将回退 SERVICE_API_TOKEN 或代码内 dev 常量；生产环境将拒绝启动。该密钥泄漏即数据可解密。"
                .to_string(),
        );
    }
    if trimmed(get, "CONFIG_ENCRYPTION_KEY")
        .as_deref()
        .and_then(parse_config_key_strict)
        .is_none()
    {
        warnings.push(
            "非生产环境未设置或非法配置 CONFIG_ENCRYPTION_KEY，将使用代码内固定测试密钥加密平台参数；生产环境将拒绝启动。该密钥泄漏即数据可解密。"
                .to_string(),
        );
    }
    warnings
}

/// 连库后补校验：生产环境平台参数（微信小程序 / 微信支付 / 分享）必须「env 或库内任一存在」。
/// `missing` 为 (字段名, 环境变量名) 列表；两者都缺时一次列全并拒绝启动。
pub fn validate_post_db_production_fields(
    app_env: AppEnv,
    missing: &[(&str, &str)],
) -> Result<(), ConfigError> {
    if !app_env.is_production() || missing.is_empty() {
        return Ok(());
    }
    let mut message = format!(
        "生产环境启动配置校验失败（连库后，共 {} 项平台参数在 env 与数据库均缺失）：",
        missing.len()
    );
    for (field, env_name) in missing {
        message.push_str(&format!("\n  - {env_name}（字段 {field}）"));
    }
    Err(ConfigError(message))
}

/// 非生产启动时输出密钥兜底警告；生产环境与非法 APP_ENV 不输出。
pub fn warn_insecure_dev_defaults_from_env() {
    if AppEnv::from_env()
        .map(|env| env.is_production())
        .unwrap_or(true)
    {
        return;
    }
    for warning in insecure_dev_default_warnings_with(&|name| std::env::var(name).ok()) {
        tracing::warn!("{warning}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn valid_production_env() -> BTreeMap<String, String> {
        let mut env = BTreeMap::new();
        env.insert("APP_ENV".to_string(), "production".to_string());
        env.insert(
            "DATABASE_URL".to_string(),
            "postgres://app:pass@127.0.0.1:5432/hope".to_string(),
        );
        env.insert("PHONE_ENCRYPTION_KEY".to_string(), "ab".repeat(32));
        env.insert("CONFIG_ENCRYPTION_KEY".to_string(), "cd".repeat(32));
        env.insert(
            "SERVICE_API_TOKEN".to_string(),
            "prod-service-token-0123456789".to_string(),
        );
        env.insert(
            "ANALYTICS_EXPORT_SIGNING_SECRET".to_string(),
            "prod-analytics-signing-secret-0123456789".to_string(),
        );
        env.insert(
            "WECHAT_APP_ID".to_string(),
            "wx1234567890abcdef".to_string(),
        );
        env.insert(
            "WECHAT_APP_SECRET".to_string(),
            "0123456789abcdef0123456789abcdef".to_string(),
        );
        env.insert("WECHAT_PAY_MCH_ID".to_string(), "1234567890".to_string());
        env.insert(
            "WECHAT_PAY_API_V3_KEY".to_string(),
            "0123456789abcdef0123456789abcdef".to_string(),
        );
        env.insert(
            "WECHAT_PAY_MCH_SERIAL_NO".to_string(),
            "ABC1234567890DEF".to_string(),
        );
        env.insert(
            "WECHAT_PAY_PRIVATE_KEY".to_string(),
            "-----BEGIN PRIVATE KEY-----\\nMIIE\\n-----END PRIVATE KEY-----".to_string(),
        );
        env.insert(
            "WECHAT_PAY_PLATFORM_PUBLIC_KEY".to_string(),
            "-----BEGIN PUBLIC KEY-----\\nMIIB\\n-----END PUBLIC KEY-----".to_string(),
        );
        env.insert(
            "WECHAT_PAY_NOTIFY_URL".to_string(),
            "https://shop.example.com/mp/payments/wechat/notify".to_string(),
        );
        env.insert(
            "OSS_ENDPOINT".to_string(),
            "https://oss-cn-hangzhou.aliyuncs.com".to_string(),
        );
        env.insert("OSS_BUCKET".to_string(), "hope-assets-prod".to_string());
        env.insert(
            "OSS_ACCESS_KEY_ID".to_string(),
            "LTAI5tProdKeyId012345".to_string(),
        );
        env.insert(
            "OSS_ACCESS_KEY_SECRET".to_string(),
            "prod-oss-access-key-secret-012345".to_string(),
        );
        env.insert(
            "REDIS_URL".to_string(),
            "redis://:redis-pass@127.0.0.1:6379/0".to_string(),
        );
        env
    }

    fn validate_map(env: &BTreeMap<String, String>) -> Result<AppEnv, ConfigError> {
        validate_startup_with(|name| env.get(name).cloned())
    }

    #[test]
    fn app_env_whitelist_and_defaults() {
        assert_eq!(AppEnv::parse(None).unwrap(), AppEnv::Development);
        assert_eq!(AppEnv::parse(Some("")).unwrap(), AppEnv::Development);
        assert_eq!(AppEnv::parse(Some("  ")).unwrap(), AppEnv::Development);
        assert_eq!(
            AppEnv::parse(Some("development")).unwrap(),
            AppEnv::Development
        );
        assert_eq!(AppEnv::parse(Some("test")).unwrap(), AppEnv::Test);
        assert_eq!(
            AppEnv::parse(Some(" PRODUCTION ")).unwrap(),
            AppEnv::Production
        );
        assert!(AppEnv::Development.mock_allowed());
        assert!(AppEnv::Test.mock_allowed());
        assert!(!AppEnv::Production.mock_allowed());
    }

    #[test]
    fn app_env_rejects_typo_and_lists_valid_values() {
        for raw in ["prod", "staging", "prodcution"] {
            let err = AppEnv::parse(Some(raw)).unwrap_err();
            let text = err.to_string();
            assert!(text.contains(raw), "{text}");
            assert!(
                text.contains("development / test / production"),
                "error must list valid values: {text}"
            );
        }
    }

    #[test]
    fn non_production_skips_strict_validation() {
        for raw in [None, Some("development"), Some("test")] {
            let mut env = BTreeMap::new();
            if let Some(value) = raw {
                env.insert("APP_ENV".to_string(), value.to_string());
            }
            let app_env = validate_map(&env).expect("non-production must not fail");
            assert!(!app_env.is_production());
            assert!(app_env.mock_allowed());
        }
    }

    #[test]
    fn production_accepts_valid_config() {
        let env = valid_production_env();
        assert_eq!(validate_map(&env).unwrap(), AppEnv::Production);
    }

    #[test]
    fn production_missing_required_config_lists_all_at_once() {
        let mut env = BTreeMap::new();
        env.insert("APP_ENV".to_string(), "production".to_string());
        let err = validate_map(&env).unwrap_err().to_string();
        for name in [
            "DATABASE_URL",
            "CONFIG_ENCRYPTION_KEY",
            "PHONE_ENCRYPTION_KEY",
            "SERVICE_API_TOKEN",
            "ANALYTICS_EXPORT_SIGNING_SECRET",
            "OSS_ENDPOINT",
            "OSS_BUCKET",
            "OSS_ACCESS_KEY_ID",
            "OSS_ACCESS_KEY_SECRET",
            "REDIS_URL",
        ] {
            assert!(err.contains(name), "missing {name} in error: {err}");
        }
        // 微信生态与分享配置改为连库后「env 或库内任一存在即可」，不再在连库前报缺失。
        for name in [
            "WECHAT_APP_ID",
            "WECHAT_APP_SECRET",
            "WECHAT_PAY_MCH_ID",
            "WECHAT_PAY_API_V3_KEY",
            "WECHAT_PAY_MCH_SERIAL_NO",
            "WECHAT_PAY_PRIVATE_KEY",
            "WECHAT_PAY_PLATFORM_PUBLIC_KEY",
            "WECHAT_PAY_NOTIFY_URL",
        ] {
            assert!(
                !err.contains(name),
                "平台参数 {name} 应延后到连库后校验: {err}"
            );
        }
    }

    #[test]
    fn production_rejects_each_mock_adapter_and_names_variable() {
        for adapter in MOCK_FORBIDDEN_ADAPTERS {
            let mut env = valid_production_env();
            env.insert(adapter.to_string(), "mock".to_string());
            let err = validate_map(&env).unwrap_err().to_string();
            assert!(err.contains(adapter), "must name {adapter}: {err}");
            assert!(err.contains("mock"), "must mention mock: {err}");
        }
        let mut env = valid_production_env();
        for adapter in MOCK_FORBIDDEN_ADAPTERS {
            env.insert(adapter.to_string(), "MOCK".to_string());
        }
        let err = validate_map(&env).unwrap_err().to_string();
        for adapter in MOCK_FORBIDDEN_ADAPTERS {
            assert!(err.contains(adapter), "must name {adapter}: {err}");
        }
    }

    #[test]
    fn production_rejects_invalid_formats() {
        let mut env = valid_production_env();
        env.insert("DATABASE_URL".to_string(), "mysql://u:p@h/db".to_string());
        env.insert("CONFIG_ENCRYPTION_KEY".to_string(), "short".to_string());
        env.insert("PHONE_ENCRYPTION_KEY".to_string(), "short".to_string());
        env.insert("OSS_ENDPOINT".to_string(), "not-a-url".to_string());
        env.insert("REDIS_URL".to_string(), "http://127.0.0.1:6379".to_string());
        let err = validate_map(&env).unwrap_err().to_string();
        for name in [
            "DATABASE_URL",
            "CONFIG_ENCRYPTION_KEY",
            "PHONE_ENCRYPTION_KEY",
            "OSS_ENDPOINT",
            "REDIS_URL",
        ] {
            assert!(err.contains(name), "invalid {name} must be listed: {err}");
        }
        // 平台参数格式由保存强校验与自检拦截，不再在连库前按 env 格式阻断启动。
        for name in [
            "WECHAT_APP_ID",
            "WECHAT_PAY_MCH_ID",
            "WECHAT_PAY_API_V3_KEY",
            "WECHAT_PAY_PRIVATE_KEY",
            "WECHAT_PAY_PLATFORM_PUBLIC_KEY",
        ] {
            assert!(
                !err.contains(name),
                "平台参数 {name} 格式应由保存校验/自检处理: {err}"
            );
        }
    }

    #[test]
    fn oss_plan_c_optional_env_validation_in_production() {
        assert!(validate_map(&valid_production_env()).is_ok());

        let mut ok = valid_production_env();
        ok.insert("ASSET_URL_NORMALIZE_ENABLED".into(), "true".into());
        ok.insert("ASSET_URL_NORMALIZE_PERCENT".into(), "25".into());
        ok.insert(
            "ASSET_LEGACY_PROXY_BASE".into(),
            "https://test3.aition.xin/oss-file".into(),
        );
        ok.insert("OSS_THUMBNAIL_ENABLED".into(), "true".into());
        ok.insert("OSS_THUMBNAIL_WEBP_ENABLED".into(), "false".into());
        assert!(validate_map(&ok).is_ok(), "{:?}", validate_map(&ok));

        for (key, value) in [
            ("ASSET_URL_NORMALIZE_ENABLED", "yes-please"),
            ("OSS_THUMBNAIL_ENABLED", "2"),
            ("OSS_THUMBNAIL_WEBP_ENABLED", "maybe"),
            ("ASSET_URL_NORMALIZE_PERCENT", "101"),
            ("ASSET_URL_NORMALIZE_PERCENT", "-1"),
            ("ASSET_URL_NORMALIZE_PERCENT", "10.5"),
            ("ASSET_URL_NORMALIZE_PERCENT", "abc"),
            ("ASSET_LEGACY_PROXY_BASE", "not-a-url"),
            (
                "ASSET_LEGACY_PROXY_BASE",
                "https://proxy.example.com/oss-file?x=1",
            ),
        ] {
            let mut env = valid_production_env();
            env.insert(key.to_string(), value.to_string());
            let err = validate_map(&env).expect_err("invalid optional env must be rejected");
            let msg = err.to_string();
            assert!(msg.contains(key), "error should name {key}: {msg}");
        }
    }

    #[test]
    fn dev_default_warnings_include_leak_phrase() {
        let empty = BTreeMap::<String, String>::new();
        let warnings = insecure_dev_default_warnings_with(&|name| empty.get(name).cloned());
        assert_eq!(warnings.len(), 3);
        for warning in &warnings {
            assert!(
                warning.contains("该密钥泄漏即数据可解密"),
                "warning must include leak phrase: {warning}"
            );
        }
        let env = valid_production_env();
        let warnings = insecure_dev_default_warnings_with(&|name| env.get(name).cloned());
        assert!(warnings.is_empty());
    }
}
