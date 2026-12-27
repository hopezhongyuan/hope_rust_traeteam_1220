//! 微信小程序平台适配层：真实 HTTP 适配（未在真实微信环境联调）与隔离环境测试替身。

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use chrono::Utc;
use serde::Deserialize;

use shop_domain::user::{is_valid_wechat_phone, WechatError, WechatGateway, WechatLoginIdentity};

use crate::platform::PlatformConfigProvider;

const CODE_TTL_SECONDS: i64 = 300;
const DEFAULT_API_BASE: &str = "https://api.weixin.qq.com";

pub fn wechat_gateway_from_env() -> Arc<dyn WechatGateway> {
    let adapter = std::env::var("WECHAT_ADAPTER")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if adapter == "mock" && crate::config::mock_allowed_from_env() {
        Arc::new(MockWechatGateway::new())
    } else {
        Arc::new(RealWechatGateway::from_env())
    }
}

/// 运行时平台配置装配：真实微信适配每次读取提供者（库 > env），保存后热生效。
pub fn wechat_gateway_with_provider(provider: PlatformConfigProvider) -> Arc<dyn WechatGateway> {
    let adapter = std::env::var("WECHAT_ADAPTER")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if adapter == "mock" && crate::config::mock_allowed_from_env() {
        Arc::new(MockWechatGateway::new())
    } else {
        Arc::new(RealWechatGateway::with_provider(provider))
    }
}

/// 真实微信接口适配：`jscode2session` 与 `getuserphonenumber`。
/// 本环境无法真实联调，仅按官方协议实现并保留可配置边界（见 TECH.md）。
pub struct RealWechatGateway {
    client: reqwest::Client,
    app_id: Option<String>,
    app_secret: Option<String>,
    api_base: String,
    /// 平台参数运行时提供者（库 > env，热生效）；为空时回退构造期 env 快照（兼容旧装配）。
    provider: Option<PlatformConfigProvider>,
    /// (app_id, app_secret, access_token, expiry)：凭据变更后旧 token 自动失效。
    access_token: Mutex<Option<(String, String, String, Instant)>>,
}

impl RealWechatGateway {
    pub fn from_env() -> Self {
        let app_id = non_empty_env("WECHAT_APP_ID");
        let app_secret = non_empty_env("WECHAT_APP_SECRET");
        Self::build(app_id, app_secret, None)
    }

    pub fn with_provider(provider: PlatformConfigProvider) -> Self {
        Self::build(None, None, Some(provider))
    }

    fn build(
        app_id: Option<String>,
        app_secret: Option<String>,
        provider: Option<PlatformConfigProvider>,
    ) -> Self {
        let api_base = non_empty_env("WECHAT_API_BASE")
            .unwrap_or_else(|| DEFAULT_API_BASE.to_string())
            .trim_end_matches('/')
            .to_string();
        let timeout_secs = non_empty_env("WECHAT_REQUEST_TIMEOUT_SECS")
            .and_then(|value| value.parse::<u64>().ok())
            .filter(|value| *value > 0)
            .unwrap_or(10);
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(timeout_secs))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            client,
            app_id,
            app_secret,
            api_base,
            provider,
            access_token: Mutex::new(None),
        }
    }

    fn configured(&self) -> Result<Option<(String, String)>, WechatError> {
        if let Some(provider) = &self.provider {
            let app_id = provider
                .resolve_value("wechat_app_id")
                .map_err(|err| WechatError::ConfigDecrypt(err.code))?;
            let app_secret = provider
                .resolve_value("wechat_app_secret")
                .map_err(|err| WechatError::ConfigDecrypt(err.code))?;
            return Ok(match (app_id, app_secret) {
                (Some(id), Some(secret)) if !id.is_empty() && !secret.is_empty() => {
                    Some((id, secret))
                }
                _ => None,
            });
        }
        Ok(match (self.app_id.as_deref(), self.app_secret.as_deref()) {
            (Some(id), Some(secret)) if !id.is_empty() && !secret.is_empty() => {
                Some((id.to_string(), secret.to_string()))
            }
            _ => None,
        })
    }

    async fn access_token(&self) -> Result<String, WechatError> {
        let (app_id, app_secret) = self.configured()?.ok_or(WechatError::NotConfigured)?;
        {
            let cached = self.access_token.lock().expect("token cache lock");
            if let Some((cached_id, cached_secret, token, expiry)) = cached.as_ref() {
                if cached_id == &app_id && cached_secret == &app_secret && Instant::now() < *expiry
                {
                    return Ok(token.clone());
                }
            }
        }
        let url = format!(
            "{}/cgi-bin/token?grant_type=client_credential&appid={}&secret={}",
            self.api_base, app_id, app_secret
        );
        let response = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|err| WechatError::Upstream(format!("token request failed: {err}")))?;
        if !response.status().is_success() {
            return Err(WechatError::Upstream(format!(
                "token http status {}",
                response.status()
            )));
        }
        let text = response
            .text()
            .await
            .map_err(|err| WechatError::Upstream(format!("token read failed: {err}")))?;
        let body: TokenResponse = serde_json::from_str(&text)
            .map_err(|err| WechatError::Upstream(format!("token parse failed: {err}")))?;
        let token = body.access_token.ok_or_else(|| {
            WechatError::Upstream(format!(
                "token missing errcode={:?} errmsg={:?}",
                body.errcode, body.errmsg
            ))
        })?;
        let ttl = body.expires_in.unwrap_or(7200).saturating_sub(120).max(60);
        let mut cached = self.access_token.lock().expect("token cache lock");
        *cached = Some((
            app_id,
            app_secret,
            token.clone(),
            Instant::now() + Duration::from_secs(ttl as u64),
        ));
        Ok(token)
    }

    async fn phone_request(
        &self,
        token: &str,
        phone_code: &str,
    ) -> Result<PhoneResponse, WechatError> {
        let url = format!(
            "{}/wxa/business/getuserphonenumber?access_token={}",
            self.api_base, token
        );
        let payload = serde_json::json!({ "code": phone_code }).to_string();
        let response = self
            .client
            .post(&url)
            .header("content-type", "application/json")
            .body(payload)
            .send()
            .await
            .map_err(|err| WechatError::Upstream(format!("phone request failed: {err}")))?;
        if !response.status().is_success() {
            return Err(WechatError::Upstream(format!(
                "phone http status {}",
                response.status()
            )));
        }
        let text = response
            .text()
            .await
            .map_err(|err| WechatError::Upstream(format!("phone read failed: {err}")))?;
        serde_json::from_str(&text)
            .map_err(|err| WechatError::Upstream(format!("phone parse failed: {err}")))
    }
}

#[derive(Debug, Deserialize)]
struct SessionResponse {
    openid: Option<String>,
    unionid: Option<String>,
    errcode: Option<i64>,
    errmsg: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: Option<String>,
    expires_in: Option<i64>,
    errcode: Option<i64>,
    errmsg: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PhoneInfo {
    #[serde(rename = "phoneNumber")]
    phone_number: Option<String>,
    #[serde(rename = "purePhoneNumber")]
    pure_phone_number: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PhoneResponse {
    errcode: Option<i64>,
    errmsg: Option<String>,
    phone_info: Option<PhoneInfo>,
}

#[async_trait]
impl WechatGateway for RealWechatGateway {
    async fn exchange_login_code(&self, code: &str) -> Result<WechatLoginIdentity, WechatError> {
        let (app_id, app_secret) = self.configured()?.ok_or(WechatError::NotConfigured)?;
        let code = code.trim();
        if code.is_empty() {
            return Err(WechatError::InvalidCode);
        }
        let url = format!(
            "{}/sns/jscode2session?appid={}&secret={}&js_code={}&grant_type=authorization_code",
            self.api_base, app_id, app_secret, code
        );
        let response = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|err| WechatError::Upstream(format!("jscode2session failed: {err}")))?;
        if !response.status().is_success() {
            return Err(WechatError::Upstream(format!(
                "jscode2session http status {}",
                response.status()
            )));
        }
        let text = response
            .text()
            .await
            .map_err(|err| WechatError::Upstream(format!("jscode2session read failed: {err}")))?;
        let body: SessionResponse = serde_json::from_str(&text)
            .map_err(|err| WechatError::Upstream(format!("jscode2session parse failed: {err}")))?;
        match body.errcode.unwrap_or(0) {
            0 => {
                let openid = body
                    .openid
                    .filter(|value| !value.trim().is_empty())
                    .ok_or_else(|| WechatError::Upstream("openid missing".to_string()))?;
                let unionid = body
                    .unionid
                    .map(|value| value.trim().to_string())
                    .filter(|value| !value.is_empty());
                Ok(WechatLoginIdentity { openid, unionid })
            }
            40029 | 40163 | 40226 => Err(WechatError::InvalidCode),
            other => Err(WechatError::Upstream(format!(
                "jscode2session errcode={other} errmsg={}",
                body.errmsg.unwrap_or_default()
            ))),
        }
    }

    async fn resolve_phone(&self, phone_code: &str) -> Result<String, WechatError> {
        if self.configured()?.is_none() {
            return Err(WechatError::NotConfigured);
        }
        let phone_code = phone_code.trim();
        if phone_code.is_empty() {
            return Err(WechatError::PhoneAuthDenied);
        }
        for attempt in 0..2 {
            let token = self.access_token().await?;
            let body = self.phone_request(&token, phone_code).await?;
            match body.errcode.unwrap_or(0) {
                0 => {
                    let phone = body
                        .phone_info
                        .and_then(|info| info.pure_phone_number.or(info.phone_number))
                        .map(|value| value.trim().to_string())
                        .filter(|value| !value.is_empty())
                        .ok_or(WechatError::PhoneDecryptFailed)?;
                    if !is_valid_wechat_phone(&phone) {
                        return Err(WechatError::PhoneDecryptFailed);
                    }
                    return Ok(phone);
                }
                40001 | 42001 if attempt == 0 => {
                    let mut cached = self.access_token.lock().expect("token cache lock");
                    *cached = None;
                }
                40029 | 40163 => return Err(WechatError::PhoneAuthDenied),
                other => {
                    return Err(WechatError::Upstream(format!(
                        "getuserphonenumber errcode={other} errmsg={}",
                        body.errmsg.unwrap_or_default()
                    )));
                }
            }
        }
        Err(WechatError::Upstream(
            "getuserphonenumber token retry exhausted".to_string(),
        ))
    }
}

/// 隔离环境测试替身：不访问微信，按约定格式解析 code，便于逐条覆盖断言。
/// 仅允许在非生产环境通过 `WECHAT_ADAPTER=mock` 启用，或由集成测试直接注入。
/// - 登录 code：`mock-login:<unix_secs>:<openid>:<nonce>[:<unionid>]`（5 分钟有效）
/// - 手机号 code：`mock-phone:<unix_secs>:<11 位手机号>:<nonce>`；`mock-phone-denied` / `mock-phone-decrypt-fail`
#[derive(Debug, Default, Clone)]
pub struct MockWechatGateway;

impl MockWechatGateway {
    pub fn new() -> Self {
        Self
    }
}

fn timestamp_valid(ts: i64) -> bool {
    let now = Utc::now().timestamp();
    ts <= now + 60 && now - ts <= CODE_TTL_SECONDS
}

#[async_trait]
impl WechatGateway for MockWechatGateway {
    async fn exchange_login_code(&self, code: &str) -> Result<WechatLoginIdentity, WechatError> {
        let parts: Vec<&str> = code.trim().split(':').collect();
        if parts.len() != 4 && parts.len() != 5 {
            return Err(WechatError::InvalidCode);
        }
        if parts[0] != "mock-login" {
            return Err(WechatError::InvalidCode);
        }
        let ts = parts[1]
            .parse::<i64>()
            .map_err(|_| WechatError::InvalidCode)?;
        if !timestamp_valid(ts) {
            return Err(WechatError::InvalidCode);
        }
        let openid = parts[2].trim();
        if openid.is_empty() || openid.chars().count() > 64 {
            return Err(WechatError::InvalidCode);
        }
        if parts[3].trim().is_empty() {
            return Err(WechatError::InvalidCode);
        }
        let unionid = parts
            .get(4)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        if unionid
            .as_ref()
            .is_some_and(|value| value.chars().count() > 64)
        {
            return Err(WechatError::InvalidCode);
        }
        Ok(WechatLoginIdentity {
            openid: openid.to_string(),
            unionid,
        })
    }

    async fn resolve_phone(&self, phone_code: &str) -> Result<String, WechatError> {
        match phone_code.trim() {
            "mock-phone-denied" => return Err(WechatError::PhoneAuthDenied),
            "mock-phone-decrypt-fail" => return Err(WechatError::PhoneDecryptFailed),
            _ => {}
        }
        let parts: Vec<&str> = phone_code.trim().split(':').collect();
        if parts.len() != 4 || parts[0] != "mock-phone" {
            return Err(WechatError::PhoneAuthDenied);
        }
        let ts = parts[1]
            .parse::<i64>()
            .map_err(|_| WechatError::PhoneAuthDenied)?;
        if !timestamp_valid(ts) || parts[3].trim().is_empty() {
            return Err(WechatError::PhoneAuthDenied);
        }
        let phone = parts[2].trim();
        if !is_valid_wechat_phone(phone) {
            return Err(WechatError::PhoneAuthDenied);
        }
        Ok(phone.to_string())
    }
}

fn non_empty_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mock_code_validation() {
        let gw = MockWechatGateway::new();
        let now = Utc::now().timestamp();
        let ok = gw
            .exchange_login_code(&format!("mock-login:{now}:openid_1:n1:union_1"))
            .await
            .unwrap();
        assert_eq!(ok.openid, "openid_1");
        assert_eq!(ok.unionid.as_deref(), Some("union_1"));
        assert!(matches!(
            gw.exchange_login_code(&format!("mock-login:{}:openid_1:n1", now - 301))
                .await
                .unwrap_err(),
            WechatError::InvalidCode
        ));
        assert!(matches!(
            gw.exchange_login_code("forged").await.unwrap_err(),
            WechatError::InvalidCode
        ));
        assert_eq!(
            gw.resolve_phone(&format!("mock-phone:{now}:13800006621:n1"))
                .await
                .unwrap(),
            "13800006621"
        );
        assert!(matches!(
            gw.resolve_phone("mock-phone-denied").await.unwrap_err(),
            WechatError::PhoneAuthDenied
        ));
        assert!(matches!(
            gw.resolve_phone("mock-phone-decrypt-fail")
                .await
                .unwrap_err(),
            WechatError::PhoneDecryptFailed
        ));
    }

    #[tokio::test]
    async fn real_gateway_without_config_is_not_configured() {
        let gw = RealWechatGateway {
            client: reqwest::Client::new(),
            app_id: None,
            app_secret: None,
            api_base: DEFAULT_API_BASE.to_string(),
            provider: None,
            access_token: Mutex::new(None),
        };
        assert!(matches!(
            gw.exchange_login_code("code").await.unwrap_err(),
            WechatError::NotConfigured
        ));
        assert!(matches!(
            gw.resolve_phone("code").await.unwrap_err(),
            WechatError::NotConfigured
        ));
    }
}
