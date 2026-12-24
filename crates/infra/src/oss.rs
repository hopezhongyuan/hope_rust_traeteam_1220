//! 对象存储适配：阿里云 OSS V1 签名直传凭据、HEAD/前缀读取与对象删除。
//! 未配置 OSS 环境变量时显式返回 `NotConfigured`，不伪造上传成功。

use std::collections::BTreeMap;
use std::time::Duration;

use async_trait::async_trait;
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use serde_json::json;
use sha1::Sha1;
use shop_domain::asset::{OssError, OssGateway, OssObjectHead, OssUploadTicket, MAX_UPLOAD_BYTES};

type HmacSha1 = Hmac<Sha1>;

#[derive(Debug, Clone)]
pub struct OssConfig {
    pub endpoint: String,
    pub bucket: String,
    pub access_key_id: String,
    pub access_key_secret: String,
    pub public_base_url: Option<String>,
    pub request_timeout_secs: u64,
}

impl OssConfig {
    pub fn from_env() -> Option<Self> {
        let endpoint = std::env::var("OSS_ENDPOINT").ok()?.trim().to_string();
        let bucket = std::env::var("OSS_BUCKET").ok()?.trim().to_string();
        let access_key_id = std::env::var("OSS_ACCESS_KEY_ID").ok()?.trim().to_string();
        let access_key_secret = std::env::var("OSS_ACCESS_KEY_SECRET")
            .ok()?
            .trim()
            .to_string();
        if endpoint.is_empty()
            || bucket.is_empty()
            || access_key_id.is_empty()
            || access_key_secret.is_empty()
        {
            return None;
        }
        if endpoint.contains('<') || endpoint.contains('>') {
            return None;
        }
        let public_base_url = std::env::var("OSS_PUBLIC_BASE_URL")
            .ok()
            .map(|value| value.trim().trim_end_matches('/').to_string())
            .filter(|value| !value.is_empty());
        let request_timeout_secs = std::env::var("OSS_REQUEST_TIMEOUT_SECS")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(10);
        Some(Self {
            endpoint,
            bucket,
            access_key_id,
            access_key_secret,
            public_base_url,
            request_timeout_secs,
        })
    }
}

pub struct RealOssGateway {
    config: Option<OssConfig>,
    client: reqwest::Client,
}

impl RealOssGateway {
    pub fn from_env() -> Self {
        Self::new(OssConfig::from_env())
    }

    pub fn new(config: Option<OssConfig>) -> Self {
        let timeout = config
            .as_ref()
            .map(|cfg| cfg.request_timeout_secs)
            .unwrap_or(10);
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(timeout))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { config, client }
    }

    fn config(&self) -> Result<&OssConfig, OssError> {
        self.config.as_ref().ok_or(OssError::NotConfigured)
    }

    fn bucket_base(&self, cfg: &OssConfig) -> String {
        let endpoint = cfg.endpoint.trim().trim_end_matches('/');
        let (scheme, host) = match endpoint.split_once("://") {
            Some((scheme, host)) => (scheme, host.trim_end_matches('/')),
            None => ("https", endpoint),
        };
        let prefix = format!("{}.", cfg.bucket);
        if host.starts_with(&prefix) {
            format!("{scheme}://{host}")
        } else {
            format!("{scheme}://{prefix}{host}")
        }
    }

    fn object_url(&self, cfg: &OssConfig, object_key: &str) -> String {
        format!(
            "{}/{}",
            self.bucket_base(cfg),
            encode_object_key(object_key)
        )
    }

    fn sign(&self, cfg: &OssConfig, to_sign: &str) -> String {
        let mut mac = HmacSha1::new_from_slice(cfg.access_key_secret.as_bytes())
            .expect("hmac accepts any key length");
        mac.update(to_sign.as_bytes());
        BASE64.encode(mac.finalize().into_bytes())
    }

    fn authorization(
        &self,
        cfg: &OssConfig,
        method: &str,
        content_type: &str,
        date: &str,
        object_key: &str,
    ) -> String {
        let resource = format!("/{}/{}", cfg.bucket, object_key);
        let string_to_sign = format!("{method}\n\n{content_type}\n{date}\n{resource}");
        format!(
            "OSS {}:{}",
            cfg.access_key_id,
            self.sign(cfg, &string_to_sign)
        )
    }
}

fn http_date() -> String {
    Utc::now().format("%a, %d %b %Y %H:%M:%S GMT").to_string()
}

fn encode_object_key(object_key: &str) -> String {
    let mut out = String::new();
    for byte in object_key.as_bytes() {
        let ch = *byte as char;
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '~' | '/') {
            out.push(ch);
        } else {
            out.push_str(&format!("%{:02X}", byte));
        }
    }
    out
}

/// 生成 OSS PostObject V1 直传凭据（浏览器直传，服务端不中转文件流）。
pub fn presigned_post(
    cfg: &OssConfig,
    object_key: &str,
    content_type: &str,
    expires_at: DateTime<Utc>,
) -> OssUploadTicket {
    let policy = json!({
        "expiration": expires_at.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        "conditions": [
            ["content-length-range", 1, MAX_UPLOAD_BYTES],
            ["eq", "$key", object_key],
            ["eq", "$Content-Type", content_type]
        ]
    });
    let policy_encoded = BASE64.encode(policy.to_string());
    let mut mac = HmacSha1::new_from_slice(cfg.access_key_secret.as_bytes())
        .expect("hmac accepts any key length");
    mac.update(policy_encoded.as_bytes());
    let signature = BASE64.encode(mac.finalize().into_bytes());
    let endpoint = cfg.endpoint.trim().trim_end_matches('/');
    let (scheme, host) = match endpoint.split_once("://") {
        Some((scheme, host)) => (scheme, host.trim_end_matches('/')),
        None => ("https", endpoint),
    };
    let prefix = format!("{}.", cfg.bucket);
    let upload_url = if host.starts_with(&prefix) {
        format!("{scheme}://{host}/")
    } else {
        format!("{scheme}://{prefix}{host}/")
    };
    let mut headers = BTreeMap::new();
    headers.insert("key".to_string(), object_key.to_string());
    headers.insert("policy".to_string(), policy_encoded);
    headers.insert("OSSAccessKeyId".to_string(), cfg.access_key_id.clone());
    headers.insert("Signature".to_string(), signature);
    headers.insert("Content-Type".to_string(), content_type.to_string());
    headers.insert("success_action_status".to_string(), "200".to_string());
    OssUploadTicket {
        upload_url,
        headers,
        expires_at,
    }
}

fn map_request_error(err: reqwest::Error) -> OssError {
    OssError::Remote {
        code: "OSS_NETWORK_ERROR".to_string(),
        message: err.to_string(),
    }
}

async fn response_error(resp: reqwest::Response) -> OssError {
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    OssError::Remote {
        code: format!("OSS_HTTP_{}", status.as_u16()),
        message: text.chars().take(200).collect(),
    }
}

#[async_trait]
impl OssGateway for RealOssGateway {
    fn is_configured(&self) -> bool {
        self.config.is_some()
    }

    fn public_url(&self, object_key: &str) -> String {
        match &self.config {
            Some(cfg) => {
                let base = cfg
                    .public_base_url
                    .clone()
                    .unwrap_or_else(|| self.bucket_base(cfg));
                format!("{}/{}", base.trim_end_matches('/'), object_key)
            }
            None => format!("/assets/{}", object_key.trim_start_matches('/')),
        }
    }

    async fn presign_post(
        &self,
        object_key: &str,
        content_type: &str,
        expires_at: DateTime<Utc>,
    ) -> Result<OssUploadTicket, OssError> {
        let cfg = self.config()?;
        Ok(presigned_post(cfg, object_key, content_type, expires_at))
    }

    async fn head_object(&self, object_key: &str) -> Result<Option<OssObjectHead>, OssError> {
        let cfg = self.config()?;
        let url = self.object_url(cfg, object_key);
        let date = http_date();
        let auth = self.authorization(cfg, "HEAD", "", &date, object_key);
        let resp = self
            .client
            .head(&url)
            .header("Date", &date)
            .header("Authorization", &auth)
            .send()
            .await
            .map_err(map_request_error)?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !resp.status().is_success() {
            return Err(response_error(resp).await);
        }
        let content_length = resp
            .headers()
            .get(reqwest::header::CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(0);
        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(ToString::to_string);
        Ok(Some(OssObjectHead {
            content_length,
            content_type,
        }))
    }

    async fn read_prefix(
        &self,
        object_key: &str,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, OssError> {
        let cfg = self.config()?;
        let url = self.object_url(cfg, object_key);
        let date = http_date();
        let auth = self.authorization(cfg, "GET", "", &date, object_key);
        let range = format!("bytes=0-{}", max_bytes.saturating_sub(1));
        let resp = self
            .client
            .get(&url)
            .header("Date", &date)
            .header("Authorization", &auth)
            .header("Range", &range)
            .send()
            .await
            .map_err(map_request_error)?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !resp.status().is_success() {
            return Err(response_error(resp).await);
        }
        let bytes = resp.bytes().await.map_err(map_request_error)?;
        let mut out = bytes.to_vec();
        out.truncate(max_bytes);
        Ok(Some(out))
    }

    async fn delete_object(&self, object_key: &str) -> Result<(), OssError> {
        let cfg = self.config()?;
        let url = self.object_url(cfg, object_key);
        let date = http_date();
        let auth = self.authorization(cfg, "DELETE", "", &date, object_key);
        let resp = self
            .client
            .delete(&url)
            .header("Date", &date)
            .header("Authorization", &auth)
            .send()
            .await
            .map_err(map_request_error)?;
        if resp.status().is_success() || resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(());
        }
        Err(response_error(resp).await)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn unconfigured_gateway_is_not_configured() {
        let gateway = RealOssGateway::new(None);
        assert!(!gateway.is_configured());
    }

    #[test]
    fn presigned_post_contains_signature_fields() {
        let cfg = OssConfig {
            endpoint: "https://oss-cn-hangzhou.aliyuncs.com".to_string(),
            bucket: "hope-assets".to_string(),
            access_key_id: "test-key".to_string(),
            access_key_secret: "test-secret".to_string(),
            public_base_url: None,
            request_timeout_secs: 5,
        };
        let expires = Utc.with_ymd_and_hms(2026, 12, 19, 2, 15, 0).unwrap();
        let ticket = presigned_post(&cfg, "assets/2026/12/a.jpg", "image/jpeg", expires);
        assert_eq!(
            ticket.upload_url,
            "https://hope-assets.oss-cn-hangzhou.aliyuncs.com/"
        );
        assert_eq!(ticket.headers.get("key").unwrap(), "assets/2026/12/a.jpg");
        assert_eq!(ticket.headers.get("Content-Type").unwrap(), "image/jpeg");
        assert_eq!(ticket.headers.get("OSSAccessKeyId").unwrap(), "test-key");
        assert!(!ticket.headers.get("Signature").unwrap().is_empty());
        assert!(!ticket.headers.get("policy").unwrap().is_empty());
        assert_eq!(ticket.expires_at, expires);
    }
}
