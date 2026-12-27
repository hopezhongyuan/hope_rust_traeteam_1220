//! 微信支付 JSAPI 可配置适配层：官方 API v3 协议签名/验签/AES-256-GCM 回调解密、
//! 真实商户适配（需配置，未联调）与本地模拟实现（仅非生产环境/测试）。
//!
//! 官方协议要点（v3）：
//! - 请求签名：`HTTP_METHOD\nURL\nTIMESTAMP\nNONCE\nBODY\n` 使用商户 API 私钥 SHA256-RSA 签名，
//!   Authorization: `WECHATPAY2-SHA256-RSA2048 mchid="",nonce_str="",signature="",timestamp="",serial_no=""`；
//! - 回调验签：`TIMESTAMP\nNONCE\nBODY\n` 使用微信支付平台证书公钥 SHA256-RSA 验签；
//! - 回调解密：`resource.ciphertext` 以 APIv3 密钥做 AEAD_AES_256_GCM 解密，AAD 为 `associated_data`；
//! - 调起支付参数签名：`appId\ntimeStamp\nnonceStr\npackage\n` 使用商户 API 私钥签名。

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use async_trait::async_trait;
use base64::Engine;
use chrono::{Duration as ChronoDuration, Utc};
use rand::rngs::OsRng;
use rand::RngCore;
use rsa::pkcs1v15::{Signature, SigningKey, VerifyingKey};
use rsa::pkcs8::{DecodePrivateKey, DecodePublicKey};
use rsa::signature::{SignatureEncoding, Signer, Verifier};
use rsa::{RsaPrivateKey, RsaPublicKey};
use serde_json::{json, Value};
use sha2::Sha256;

use shop_domain::order::*;
use shop_domain::product::{AppError, ErrorKind};

const MOCK_API_V3_KEY: &str = "0123456789abcdef0123456789abcdef";
const MOCK_MCH_ID: &str = "1900000109";
const MOCK_APP_ID: &str = "wxmockappid000001";
const MOCK_PLATFORM_SERIAL: &str = "MOCK_PLATFORM_SERIAL_001";

const MOCK_MERCHANT_PRIVATE_KEY: &str = "-----BEGIN PRIVATE KEY-----
MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQDjpYHoGDiVDKJu
/1RYtBsl5NCezhAmo6wrLXlotjgkBTNxv8lSpXZllIjWqSWgaQwdB4aNOm01CQPJ
WfnwnCXGgfpUUWRhF50+p1geAhUnYVT89NPdMyxFU9XoNYMQgP2kpfrGn8iV7tXr
uxbjnCJi8r1w108qCZ/XQoGW8oI98iNtTrTOQGcVPf3cCwI6tfpvPtZTAvuEyZjo
aknG5bv4RkhDU8X4OEiYwsNqZ7sXFzxwPmpbY820/FgBEP9Tkf6T/Oqs+a0lCNp1
nBDia3MWH2Mdml9ee84A2HfiqOPIYA5lsB5YourikqCnJBFELzOuNNdbNdXKfF8v
MQ+WG39BAgMBAAECggEAGXfWxMSQ7/vt4EUohpP/xYmH3XxoSipdhKcdwh1Awqbi
ToOKXnisekjX1kwuLXgTJtxErWAv/5L2nXw3fje58i9wdiZ0+HfP28aVESZif3lg
LLynR0QGW+s5LzVtaFdGCTmYiMgvhLansCvKL8S0BCXsE8fCz40sGMUUAnM3Jv7N
+IIAyAq4cA9tigdT2VXBUobWtzY7dJDb//0MNIzukDHCMerudOq2W8dEsFK9TskM
wXExCUe8Fb15JZ10tirHjyBBe94LfYFBghdS1HiHFm45IBBtWDJQ80wxprrAwEn8
B7H/eHXVHqvf5iBZTrfQpWwjW2SePIZmfOA/0plPAQKBgQD2rUCv+ka9xEdHtqFa
GN72dtBecv1jSNA5tHxwGtJhMovyJ/tKTNJ7zEdLnNBTBUc4X3bPbFj8tdguZjow
CuPRuLxdRi0NE+eq7Bi9gN8iuxFHzzcHRKDX/irMug3FPZJRyTEBoEUSZx/tQQ9k
Hao9Ia2bcQiOXU6A8A7ByIZ2qQKBgQDsQCAhP2R8Y0Ob+oGc76U0ARW9WuQfVEOm
9Zp3J6L1Mu6gR0y9CVllOPFTgVsnxZ1VrkAL+TXsmSI/AUKMHqjyjQxMLNssKdLe
siAiOi+YCd2o1+aTtvyUVJ6xD98nGFM+BOSJJsslR1HKX4INIXPOj/4PGYXoRuO+
ApCcwI3a2QKBgELEtGytlrZIyW5szZHAh6E4mb/m6hUUoV/tLX1+lRFACEc8cTU0
RAjES0v5Hx5JoHRuyo7sac3FPsWYYAme+PlMQpgQpaMTjzJhg3TPzBXvgoboXKG3
/r1YC6eseIu51cATcBNbmTaY+ThT0uGrcefoFMCtQL6gHN6jm6ryJws5AoGAPl4L
XVuT1naKAaJXFyv4i8sBhzR4ZoDjPy81MOGI1nw0nKFV882FCQDITIgonU5A476V
b9PBVY1zifh2LfFmHmn35iAtV/JOlbWmYALGT7fDCXC9kR9MfIf+QLX07igwyX2X
K1HPbS7vu6IM/hRnsw82PZw6SoB0XNPmg0sd57kCgYEAiSifdWoAdSOgh5O9f/uj
jqxkP3E5+Fsn1Mn7vFggjkLCU7mWf6dCUxWvFF6Xv2iRigAdTgmcfD9/OHX/3WUA
zs6xyUY8gVddRNhgH7gAEklBjzRsZLGeh1/x6rkcXZv8J78ytxK5o6zulU6BuqhH
0vy8IL7TnsjyhHAI4J5E/hU=
-----END PRIVATE KEY-----";

const MOCK_PLATFORM_PRIVATE_KEY: &str = "-----BEGIN PRIVATE KEY-----
MIIEvgIBADANBgkqhkiG9w0BAQEFAASCBKgwggSkAgEAAoIBAQDa9rOA9dl7tdhF
yRJ+QNMY9/KRqZFZmSHEaZHUY8aUzCj1NbV5zsmSb8CVQ8RAMPvvuYqOaLwpgdf8
1W0PigsY8vmxj9gu6TNFu0lek2fthzNItK68JYwPItwIl0rHv5DGK7YQVVvXtql1
vy4daOD18lewlolyt95AOdGld6opFUX/NUo3LDnus1Gv6+q8hCe+0wCv8pXElCgC
Jo/I5/oetSwPsLRbEiNHsDNaQmJURULEOekExgp/o16uNuprgzFiOx3r5oYwdWuU
wBCCixfRZ3qw1zFJt/CkO7WgqvD7GxtMoiw1MuzDm8OlO9wegJrnvgAhurjYvBy8
pjEkKsJdAgMBAAECggEABnliY9cBE/MTvrZ8BT8h7rxQEAYBPfK06KONdAfyNG6X
7G4m3D/kvl9vBIrRJ+u620LzaZQHsjt8WSWvWJUGkHmIr/sWk4aCJVbtC66UlVWY
ytbKztXWXxEzC877X04W+AENXEzFzyo/tvNM6AI0mpkMhjRhQoLUv7Xl8LxJy/ae
xRcTccy7yhRiNkxifd3J3oW4JaBY8TpnI3BnQrl1Jm1WursxvXNbDr9SBY6DOASg
6S38SZOMb+yTjqX/v4O3BQzIM807l72eEDTmrrT1QcXd5sAWbvJfEkCFwL4MMVIC
GIdFZyLQ3etD+LhjqXuD5f5+3myjBp3mMkYqlJ7L8QKBgQD/u9G4QzyrOLVyKja4
AFGval24nMCBUN03d2QkAbiahEjGsJn1bUyh6Nn0sm6R7H3DnW4LwBwv9G5E6KwP
Bgv0tHa1l+Qhd21mPmsQNya8Mcj9PMUK9/1vKL5ym1pj+cUo2GqgS3rOkqXUuVor
73l2nRMigwKKEIKq3rFTp0pqsQKBgQDbMRQqjwL/yljcGKtqpsILbbZ9TbBesF/c
x3WawpC5OTDCgErEyeP0wbSvj77WgvLOR2iemx6SpTtP+VKoM3/R3UEv30wG3Ffx
A+YbmCnev0bPi6eC030BWbjo4qlfJZLthyjbsBbobHWqwOXEJkj7d8PA/swSegYk
2xnopXvlbQKBgQCyjLLvQNqR/UUKEZkkvOxLWitXYvIxF4FsYYpkbWMzVtrtBo5n
wck4XjgW1aHHdmOUeU1FHPtRLAr1R7Ihxyn/zyP2w7b++sBCG6BqsOb1jJj03kIA
14Z13u+hWwAwP0o9q2Q+yJRUuCTaMhNYC5o1i5O5i9jxBngEzvjmHC4j8QKBgQCt
QEC5Vuq+9diAt3seRIrR77kzl6mVXoGXB40cczdjQCIbSr5Oh2mH92fy8IKeGUkD
5Qt7eg6TSMj18JL14ibg4ap5xVzZe2aDWVqTaxWFO9kjiTYxQSroW1u9sBLB4vgc
iR2xb6Dbu4bSHcA+5yf+o+51aLAy1oJutUPoUIz6jQKBgC0JnfSWnDy8xyC//1q6
diG/m2tL5HPXSRXKdi2L5D3c+5Q5dw0B467s9yVPb+z4SZeAW8YTQ0RIQ0cAnOcs
LwNCAEXphFBtRXJrKnlIVn1Y1jT3bcI2h1+va0DEFBIXI+gl2PPc2LorDWxNQP2w
+AqT3yDp507dG9oYlGGAluQS
-----END PRIVATE KEY-----";

const MOCK_PLATFORM_PUBLIC_KEY: &str = "-----BEGIN PUBLIC KEY-----
MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEA2vazgPXZe7XYRckSfkDT
GPfykamRWZkhxGmR1GPGlMwo9TW1ec7Jkm/AlUPEQDD777mKjmi8KYHX/NVtD4oL
GPL5sY/YLukzRbtJXpNn7YczSLSuvCWMDyLcCJdKx7+Qxiu2EFVb17apdb8uHWjg
9fJXsJaJcrfeQDnRpXeqKRVF/zVKNyw57rNRr+vqvIQnvtMAr/KVxJQoAiaPyOf6
HrUsD7C0WxIjR7AzWkJiVEVCxDnpBMYKf6Nerjbqa4MxYjsd6+aGMHVrlMAQgosX
0Wd6sNcxSbfwpDu1oKrw+xsbTKIsNTLsw5vDpTvcHoCa574AIbq42LwcvKYxJCrC
XQIDAQAB
-----END PUBLIC KEY-----";

fn random_nonce(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    OsRng.fill_bytes(&mut buf);
    hex::encode(buf)
}

fn payment_not_configured() -> AppError {
    AppError::service_unavailable("WECHAT_PAY_NOT_CONFIGURED", "微信支付适配未配置")
}

fn signature_invalid(reason: &str) -> AppError {
    AppError::new(
        ErrorKind::Unauthorized,
        "PAYMENT_SIGNATURE_INVALID",
        format!("支付回调验签失败：{reason}"),
    )
}

fn sign_sha256_rsa(private_key_pem: &str, message: &str) -> Result<Vec<u8>, AppError> {
    let key = RsaPrivateKey::from_pkcs8_pem(private_key_pem.trim())
        .map_err(|err| AppError::internal(format!("商户私钥解析失败：{err}")))?;
    let signing_key = SigningKey::<Sha256>::new(key);
    let signature = signing_key.sign(message.as_bytes());
    Ok(signature.to_bytes().to_vec())
}

fn verify_sha256_rsa(
    public_key_pem: &str,
    message: &str,
    signature_bytes: &[u8],
) -> Result<bool, AppError> {
    let key = RsaPublicKey::from_public_key_pem(public_key_pem.trim())
        .map_err(|err| AppError::internal(format!("平台公钥解析失败：{err}")))?;
    let verifying_key = VerifyingKey::<Sha256>::new(key);
    let signature = match Signature::try_from(signature_bytes) {
        Ok(sig) => sig,
        Err(_) => return Ok(false),
    };
    Ok(verifying_key.verify(message.as_bytes(), &signature).is_ok())
}

fn decode_api_v3_key(raw: &str) -> Result<[u8; 32], AppError> {
    let bytes = raw.as_bytes();
    if bytes.len() != 32 {
        return Err(AppError::internal("微信支付 APIv3 密钥需为 32 字节"));
    }
    let mut key = [0u8; 32];
    key.copy_from_slice(bytes);
    Ok(key)
}

fn decrypt_notify_resource(
    api_v3_key: &str,
    associated_data: &str,
    nonce: &str,
    ciphertext_b64: &str,
) -> Result<String, AppError> {
    let key = decode_api_v3_key(api_v3_key)?;
    if nonce.len() != 12 {
        return Err(AppError::bad_request(
            "PAYMENT_NOTIFY_INVALID",
            "回调密文 nonce 无效",
        ));
    }
    let ciphertext = base64::engine::general_purpose::STANDARD
        .decode(ciphertext_b64.trim())
        .map_err(|_| AppError::bad_request("PAYMENT_NOTIFY_INVALID", "回调密文 base64 解码失败"))?;
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key));
    let plaintext = cipher
        .decrypt(
            Nonce::from_slice(nonce.as_bytes()),
            Payload {
                msg: ciphertext.as_ref(),
                aad: associated_data.as_bytes(),
            },
        )
        .map_err(|_| AppError::bad_request("PAYMENT_NOTIFY_INVALID", "回调解密失败"))?;
    String::from_utf8(plaintext)
        .map_err(|_| AppError::bad_request("PAYMENT_NOTIFY_INVALID", "回调解密内容非 UTF-8"))
}

fn encrypt_notify_resource(
    api_v3_key: &str,
    associated_data: &str,
    nonce: &str,
    plaintext: &[u8],
) -> Result<String, AppError> {
    let key = decode_api_v3_key(api_v3_key)?;
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key));
    let ciphertext = cipher
        .encrypt(
            Nonce::from_slice(nonce.as_bytes()),
            Payload {
                msg: plaintext,
                aad: associated_data.as_bytes(),
            },
        )
        .map_err(|_| AppError::internal("回调解密内容构造失败"))?;
    Ok(base64::engine::general_purpose::STANDARD.encode(ciphertext))
}

struct NotifyConfig<'a> {
    platform_public_key: &'a str,
    api_v3_key: &'a str,
    expected_mch_id: &'a str,
    expected_app_id: &'a str,
}

fn verify_and_parse_notify(
    config: NotifyConfig<'_>,
    headers: &PaymentNotifyHeaders,
    raw_body: &str,
) -> Result<PaymentNotifyEvent, AppError> {
    let timestamp = headers
        .timestamp
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| signature_invalid("缺少 Wechatpay-Timestamp"))?;
    let nonce = headers
        .nonce
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| signature_invalid("缺少 Wechatpay-Nonce"))?;
    let signature = headers
        .signature
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| signature_invalid("缺少 Wechatpay-Signature"))?;
    let _serial = headers
        .serial
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| signature_invalid("缺少 Wechatpay-Serial"))?;

    let ts: i64 = timestamp
        .parse()
        .map_err(|_| signature_invalid("时间戳格式无效"))?;
    let now_ts = Utc::now().timestamp();
    if (now_ts - ts).abs() > 300 {
        return Err(signature_invalid("通知时间戳超出 5 分钟窗口"));
    }
    let signature_bytes = base64::engine::general_purpose::STANDARD
        .decode(signature)
        .map_err(|_| signature_invalid("签名 base64 解码失败"))?;
    let message = format!("{timestamp}\n{nonce}\n{raw_body}\n");
    if !verify_sha256_rsa(config.platform_public_key, &message, &signature_bytes)? {
        return Err(signature_invalid("签名不匹配"));
    }

    let body: Value = serde_json::from_str(raw_body)
        .map_err(|_| AppError::bad_request("PAYMENT_NOTIFY_INVALID", "回调报文不是合法 JSON"))?;
    let event_type = body["event_type"].as_str().unwrap_or_default();
    if event_type != "TRANSACTION.SUCCESS" {
        return Err(AppError::bad_request(
            "UNSUPPORTED_NOTIFY_EVENT",
            format!("不支持的支付通知事件：{event_type}"),
        ));
    }
    let resource = &body["resource"];
    let algorithm = resource["algorithm"].as_str().unwrap_or_default();
    if algorithm != "AEAD_AES_256_GCM" {
        return Err(AppError::bad_request(
            "PAYMENT_NOTIFY_INVALID",
            "回调加密算法不受支持",
        ));
    }
    let ciphertext = resource["ciphertext"].as_str().unwrap_or_default();
    let associated_data = resource["associated_data"].as_str().unwrap_or_default();
    let resource_nonce = resource["nonce"].as_str().unwrap_or_default();
    let plaintext = decrypt_notify_resource(
        config.api_v3_key,
        associated_data,
        resource_nonce,
        ciphertext,
    )?;
    let transaction: Value = serde_json::from_str(&plaintext)
        .map_err(|_| AppError::bad_request("PAYMENT_NOTIFY_INVALID", "回调明文不是合法 JSON"))?;

    if let Some(mch_id) = transaction["mchid"].as_str() {
        if !config.expected_mch_id.is_empty() && mch_id != config.expected_mch_id {
            return Err(AppError::bad_request(
                "PAYMENT_NOTIFY_MISMATCH",
                "回调商户号与配置不一致",
            ));
        }
    }
    if let Some(app_id) = transaction["appid"].as_str() {
        if !config.expected_app_id.is_empty() && app_id != config.expected_app_id {
            return Err(AppError::bad_request(
                "PAYMENT_NOTIFY_MISMATCH",
                "回调 appid 与配置不一致",
            ));
        }
    }
    let transaction_id = transaction["transaction_id"]
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            AppError::bad_request("PAYMENT_NOTIFY_INVALID", "回调缺少 transaction_id")
        })?;
    let out_trade_no = transaction["out_trade_no"]
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| AppError::bad_request("PAYMENT_NOTIFY_INVALID", "回调缺少 out_trade_no"))?;
    let amount_cents = transaction["amount"]["total"]
        .as_i64()
        .or_else(|| transaction["amount"]["payer_total"].as_i64())
        .ok_or_else(|| AppError::bad_request("PAYMENT_NOTIFY_INVALID", "回调缺少支付金额"))?;
    if amount_cents <= 0 || amount_cents > i32::MAX as i64 {
        return Err(AppError::bad_request(
            "PAYMENT_NOTIFY_INVALID",
            "回调支付金额无效",
        ));
    }
    Ok(PaymentNotifyEvent {
        transaction_id: transaction_id.to_string(),
        out_trade_no: out_trade_no.to_string(),
        amount_cents: amount_cents as i32,
        trade_state: transaction["trade_state"]
            .as_str()
            .unwrap_or("SUCCESS")
            .to_string(),
        success_time: transaction["success_time"].as_str().map(str::to_string),
        app_id: transaction["appid"].as_str().map(str::to_string),
        mch_id: transaction["mchid"].as_str().map(str::to_string),
    })
}

// ---------------- 真实微信支付适配（需配置；未联调） ----------------

pub struct RealWechatPayGateway {
    http: reqwest::Client,
    mch_id: String,
    app_id: String,
    mch_serial_no: String,
    private_key_pem: Option<String>,
    api_v3_key: Option<String>,
    platform_public_key_pem: Option<String>,
    notify_url: String,
    api_base: String,
    /// 平台参数运行时提供者（库 > env，热生效）；为空时回退构造期 env 快照（兼容旧装配）。
    provider: Option<crate::platform::PlatformConfigProvider>,
}

#[derive(Debug, Clone)]
struct PayRuntimeConfig {
    mch_id: String,
    app_id: String,
    mch_serial_no: String,
    private_key_pem: Option<String>,
    api_v3_key: Option<String>,
    platform_public_key_pem: Option<String>,
    notify_url: String,
}

impl PayRuntimeConfig {
    fn is_complete(&self) -> bool {
        !self.mch_id.is_empty()
            && !self.app_id.is_empty()
            && !self.mch_serial_no.is_empty()
            && !self.notify_url.is_empty()
            && self.private_key_pem.is_some()
            && self.api_v3_key.is_some()
            && self.platform_public_key_pem.is_some()
    }

    fn ensure_configured(&self) -> Result<(), AppError> {
        if self.is_complete() {
            Ok(())
        } else {
            Err(payment_not_configured())
        }
    }
}

impl RealWechatPayGateway {
    pub fn from_env() -> Self {
        let app_id = env_non_empty("WECHAT_PAY_APP_ID")
            .or_else(|| env_non_empty("WECHAT_APP_ID"))
            .unwrap_or_default();
        let mch_id = env_non_empty("WECHAT_PAY_MCH_ID").unwrap_or_default();
        let mch_serial_no = env_non_empty("WECHAT_PAY_MCH_SERIAL_NO").unwrap_or_default();
        let private_key_pem = env_non_empty("WECHAT_PAY_PRIVATE_KEY").map(resolve_pem);
        let api_v3_key = env_non_empty("WECHAT_PAY_API_V3_KEY");
        let platform_public_key_pem =
            env_non_empty("WECHAT_PAY_PLATFORM_PUBLIC_KEY").map(resolve_pem);
        let notify_url = env_non_empty("WECHAT_PAY_NOTIFY_URL").unwrap_or_default();
        Self::build(
            app_id,
            mch_id,
            mch_serial_no,
            private_key_pem,
            api_v3_key,
            platform_public_key_pem,
            notify_url,
            None,
        )
    }

    /// 注入运行时平台配置提供者：每次调用按「库 > env」读取，保存后热生效，无需重启。
    pub fn with_provider(provider: crate::platform::PlatformConfigProvider) -> Self {
        Self::build(
            String::new(),
            String::new(),
            String::new(),
            None,
            None,
            None,
            String::new(),
            Some(provider),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn build(
        app_id: String,
        mch_id: String,
        mch_serial_no: String,
        private_key_pem: Option<String>,
        api_v3_key: Option<String>,
        platform_public_key_pem: Option<String>,
        notify_url: String,
        provider: Option<crate::platform::PlatformConfigProvider>,
    ) -> Self {
        let api_base = env_non_empty("WECHAT_PAY_API_BASE")
            .unwrap_or_else(|| "https://api.mch.weixin.qq.com".to_string());
        let timeout_secs = std::env::var("WECHAT_PAY_REQUEST_TIMEOUT_SECS")
            .ok()
            .and_then(|value| value.trim().parse::<u64>().ok())
            .filter(|value| *value > 0)
            .unwrap_or(10);
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(timeout_secs))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            http,
            mch_id,
            app_id,
            mch_serial_no,
            private_key_pem,
            api_v3_key,
            platform_public_key_pem,
            notify_url,
            api_base: api_base.trim_end_matches('/').to_string(),
            provider,
        }
    }

    fn load_runtime(&self) -> Result<PayRuntimeConfig, AppError> {
        if let Some(provider) = &self.provider {
            let app_id = match provider.resolve_value("wechat_app_id")? {
                Some(value) if !value.is_empty() => value,
                _ => env_non_empty("WECHAT_PAY_APP_ID").unwrap_or_default(),
            };
            let mch_id = provider
                .resolve_value("wechat_pay_mch_id")?
                .unwrap_or_default();
            let mch_serial_no = provider
                .resolve_value("wechat_pay_mch_serial_no")?
                .unwrap_or_default();
            let private_key_pem = provider
                .resolve_value("wechat_pay_private_key")?
                .map(resolve_pem);
            let api_v3_key = provider.resolve_value("wechat_pay_api_v3_key")?;
            let platform_public_key_pem = provider
                .resolve_value("wechat_pay_platform_public_key")?
                .map(resolve_pem);
            let notify_url = provider
                .resolve_value("wechat_pay_notify_url")?
                .unwrap_or_default();
            return Ok(PayRuntimeConfig {
                mch_id,
                app_id,
                mch_serial_no,
                private_key_pem,
                api_v3_key,
                platform_public_key_pem,
                notify_url,
            });
        }
        Ok(PayRuntimeConfig {
            mch_id: self.mch_id.clone(),
            app_id: self.app_id.clone(),
            mch_serial_no: self.mch_serial_no.clone(),
            private_key_pem: self.private_key_pem.clone(),
            api_v3_key: self.api_v3_key.clone(),
            platform_public_key_pem: self.platform_public_key_pem.clone(),
            notify_url: self.notify_url.clone(),
        })
    }

    fn authorization_header(
        &self,
        config: &PayRuntimeConfig,
        method: &str,
        url_path: &str,
        body: &str,
    ) -> Result<String, AppError> {
        let private_key = config
            .private_key_pem
            .as_deref()
            .ok_or_else(payment_not_configured)?;
        let timestamp = Utc::now().timestamp().to_string();
        let nonce = random_nonce(16);
        let message = format!("{method}\n{url_path}\n{timestamp}\n{nonce}\n{body}\n");
        let signature = sign_sha256_rsa(private_key, &message)?;
        let signature_b64 = base64::engine::general_purpose::STANDARD.encode(signature);
        Ok(format!(
            "WECHATPAY2-SHA256-RSA2048 mchid=\"{}\",nonce_str=\"{}\",signature=\"{}\",timestamp=\"{}\",serial_no=\"{}\"",
            config.mch_id, nonce, signature_b64, timestamp, config.mch_serial_no
        ))
    }
}

#[async_trait]
impl PaymentGateway for RealWechatPayGateway {
    fn adapter_name(&self) -> &'static str {
        "real"
    }

    fn is_configured(&self) -> bool {
        self.load_runtime()
            .map(|config| config.is_complete())
            .unwrap_or(false)
    }

    async fn prepay_jsapi(&self, command: PrepayCommand) -> Result<PrepayParams, AppError> {
        let config = self.load_runtime()?;
        config.ensure_configured()?;
        let path = "/v3/pay/transactions/jsapi";
        let body_value = json!({
            "appid": config.app_id,
            "mchid": config.mch_id,
            "description": command.description.chars().take(127).collect::<String>(),
            "out_trade_no": command.order_no,
            "notify_url": config.notify_url,
            "amount": {
                "total": command.amount_cents,
                "currency": "CNY"
            },
            "payer": {
                "openid": command.openid
            }
        });
        let body = serde_json::to_string(&body_value)
            .map_err(|err| AppError::internal(format!("预支付请求序列化失败：{err}")))?;
        let authorization = self.authorization_header(&config, "POST", path, &body)?;
        let response = self
            .http
            .post(format!("{}{}", self.api_base, path))
            .header("Authorization", authorization)
            .header("Accept", "application/json")
            .header("Content-Type", "application/json")
            .body(body)
            .send()
            .await
            .map_err(|err| {
                AppError::service_unavailable(
                    "PAYMENT_UPSTREAM_ERROR",
                    format!("微信预支付请求失败：{err}"),
                )
            })?;
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(AppError::service_unavailable(
                "PAYMENT_UPSTREAM_ERROR",
                format!(
                    "微信预支付返回 {}：{}",
                    status.as_u16(),
                    text.chars().take(200).collect::<String>()
                ),
            ));
        }
        let value: Value = serde_json::from_str(&text).map_err(|_| {
            AppError::service_unavailable("PAYMENT_UPSTREAM_ERROR", "微信预支付响应不是合法 JSON")
        })?;
        let prepay_id = value["prepay_id"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| {
                AppError::service_unavailable(
                    "PAYMENT_UPSTREAM_ERROR",
                    "微信预支付响应缺少 prepay_id",
                )
            })?;
        let time_stamp = command.now.timestamp().to_string();
        let nonce_str = random_nonce(16);
        let package = format!("prepay_id={prepay_id}");
        let private_key = config
            .private_key_pem
            .as_deref()
            .ok_or_else(payment_not_configured)?;
        let pay_message = format!(
            "{}\n{}\n{}\n{}\n",
            config.app_id, time_stamp, nonce_str, package
        );
        let pay_sign = base64::engine::general_purpose::STANDARD
            .encode(sign_sha256_rsa(private_key, &pay_message)?);
        Ok(PrepayParams {
            app_id: config.app_id.clone(),
            time_stamp,
            nonce_str,
            package,
            sign_type: "RSA".to_string(),
            pay_sign,
            prepay_id: Some(prepay_id),
            expires_at: command.now + ChronoDuration::seconds(PREPAY_TTL_SECONDS),
        })
    }

    async fn verify_notify(
        &self,
        headers: &PaymentNotifyHeaders,
        raw_body: &str,
    ) -> Result<PaymentNotifyEvent, AppError> {
        let config = self.load_runtime()?;
        config.ensure_configured()?;
        let platform_public_key = config
            .platform_public_key_pem
            .as_deref()
            .ok_or_else(payment_not_configured)?;
        let api_v3_key = config
            .api_v3_key
            .as_deref()
            .ok_or_else(payment_not_configured)?;
        verify_and_parse_notify(
            NotifyConfig {
                platform_public_key,
                api_v3_key,
                expected_mch_id: &config.mch_id,
                expected_app_id: &config.app_id,
            },
            headers,
            raw_body,
        )
    }

    async fn refund(&self, command: RefundCommand) -> Result<RefundResult, AppError> {
        let config = self.load_runtime()?;
        config.ensure_configured()?;
        let path = "/v3/refund/domestic/refunds";
        let body_value = json!({
            "out_trade_no": command.order_no,
            "out_refund_no": command.refund_no,
            "reason": command.reason.chars().take(80).collect::<String>(),
            "amount": {
                "refund": command.amount_cents,
                "total": command.total_cents,
                "currency": "CNY"
            }
        });
        let body = serde_json::to_string(&body_value)
            .map_err(|err| AppError::internal(format!("退款请求序列化失败：{err}")))?;
        let authorization = self.authorization_header(&config, "POST", path, &body)?;
        let response = self
            .http
            .post(format!("{}{}", self.api_base, path))
            .header("Authorization", authorization)
            .header("Accept", "application/json")
            .header("Content-Type", "application/json")
            .body(body)
            .send()
            .await
            .map_err(|err| {
                AppError::service_unavailable(
                    "PAYMENT_UPSTREAM_ERROR",
                    format!("微信退款请求失败：{err}"),
                )
            })?;
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(AppError::service_unavailable(
                "PAYMENT_UPSTREAM_ERROR",
                format!(
                    "微信退款返回 {}：{}",
                    status.as_u16(),
                    text.chars().take(200).collect::<String>()
                ),
            ));
        }
        let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        Ok(RefundResult {
            refund_id: value["refund_id"].as_str().map(str::to_string),
            status: value["status"].as_str().unwrap_or("PROCESSING").to_string(),
        })
    }
}

// ---------------- 模拟实现（官方协议签名验签 + 本地密钥；仅非生产/测试） ----------------

pub struct MockWechatPayGateway {
    prepay_calls: AtomicUsize,
    refund_calls: AtomicUsize,
    verified_callbacks: AtomicUsize,
    refund_failure: Mutex<Option<String>>,
}

impl Default for MockWechatPayGateway {
    fn default() -> Self {
        Self::new()
    }
}

impl MockWechatPayGateway {
    pub fn new() -> Self {
        Self {
            prepay_calls: AtomicUsize::new(0),
            refund_calls: AtomicUsize::new(0),
            verified_callbacks: AtomicUsize::new(0),
            refund_failure: Mutex::new(None),
        }
    }

    pub fn prepay_call_count(&self) -> usize {
        self.prepay_calls.load(Ordering::SeqCst)
    }

    pub fn refund_call_count(&self) -> usize {
        self.refund_calls.load(Ordering::SeqCst)
    }

    pub fn verified_callback_count(&self) -> usize {
        self.verified_callbacks.load(Ordering::SeqCst)
    }

    pub fn reset_counts(&self) {
        self.prepay_calls.store(0, Ordering::SeqCst);
        self.refund_calls.store(0, Ordering::SeqCst);
        self.verified_callbacks.store(0, Ordering::SeqCst);
    }

    /// 模拟“退款通道失败”，用于 Q-07 失败转人工场景；`None` 恢复成功。
    pub fn set_refund_failure(&self, message: Option<&str>) {
        *self.refund_failure.lock().unwrap() = message.map(str::to_string);
    }

    /// 构造一条按微信支付 v3 官方协议签名与 AES-256-GCM 加密的支付成功回调请求。
    /// 返回 (请求头列表, 原始 JSON 请求体)，可直接 POST 到 `/mp/payments/wechat/notify`。
    pub fn notification_request(
        &self,
        event: &PaymentNotifyEvent,
    ) -> (Vec<(String, String)>, String) {
        let success_time = event
            .success_time
            .clone()
            .unwrap_or_else(|| Utc::now().to_rfc3339());
        let transaction = json!({
            "mchid": MOCK_MCH_ID,
            "appid": MOCK_APP_ID,
            "out_trade_no": event.out_trade_no,
            "transaction_id": event.transaction_id,
            "trade_type": "JSAPI",
            "trade_state": if event.trade_state.is_empty() { "SUCCESS" } else { event.trade_state.as_str() },
            "trade_state_desc": "支付成功",
            "success_time": success_time,
            "payer": { "openid": "mock-openid" },
            "amount": {
                "total": event.amount_cents,
                "payer_total": event.amount_cents,
                "currency": "CNY"
            }
        });
        let plaintext = serde_json::to_vec(&transaction).expect("serialize transaction");
        let resource_nonce = random_nonce(6);
        let associated_data = "transaction";
        let ciphertext = encrypt_notify_resource(
            MOCK_API_V3_KEY,
            associated_data,
            &resource_nonce,
            &plaintext,
        )
        .expect("encrypt notification resource");
        let body = json!({
            "id": format!("mock-notify-{}", random_nonce(6)),
            "create_time": Utc::now().to_rfc3339(),
            "resource_type": "encrypt-resource",
            "event_type": "TRANSACTION.SUCCESS",
            "summary": "支付成功",
            "resource": {
                "original_type": "transaction",
                "algorithm": "AEAD_AES_256_GCM",
                "ciphertext": ciphertext,
                "associated_data": associated_data,
                "nonce": resource_nonce
            }
        });
        let raw_body = serde_json::to_string(&body).expect("serialize notification body");
        let timestamp = Utc::now().timestamp().to_string();
        let nonce = random_nonce(16);
        let message = format!("{timestamp}\n{nonce}\n{raw_body}\n");
        let signature =
            sign_sha256_rsa(MOCK_PLATFORM_PRIVATE_KEY, &message).expect("sign mock notification");
        let signature_b64 = base64::engine::general_purpose::STANDARD.encode(signature);
        let headers = vec![
            ("Wechatpay-Timestamp".to_string(), timestamp),
            ("Wechatpay-Nonce".to_string(), nonce),
            ("Wechatpay-Signature".to_string(), signature_b64),
            (
                "Wechatpay-Serial".to_string(),
                MOCK_PLATFORM_SERIAL.to_string(),
            ),
        ];
        (headers, raw_body)
    }

    /// 使用测试商户私钥对任意报文签名（用于单测签名格式）。
    pub fn sign_merchant_message(&self, message: &str) -> String {
        base64::engine::general_purpose::STANDARD
            .encode(sign_sha256_rsa(MOCK_MERCHANT_PRIVATE_KEY, message).expect("sign"))
    }
}

#[async_trait]
impl PaymentGateway for MockWechatPayGateway {
    fn adapter_name(&self) -> &'static str {
        "mock"
    }

    fn is_configured(&self) -> bool {
        true
    }

    async fn prepay_jsapi(&self, command: PrepayCommand) -> Result<PrepayParams, AppError> {
        self.prepay_calls.fetch_add(1, Ordering::SeqCst);
        let prepay_id = format!(
            "mock_prepay_{}_{}",
            command.order_no,
            command.now.timestamp()
        );
        let time_stamp = command.now.timestamp().to_string();
        let nonce_str = random_nonce(16);
        let package = format!("prepay_id={prepay_id}");
        let message = format!(
            "{}\n{}\n{}\n{}\n",
            MOCK_APP_ID, time_stamp, nonce_str, package
        );
        let pay_sign = base64::engine::general_purpose::STANDARD
            .encode(sign_sha256_rsa(MOCK_MERCHANT_PRIVATE_KEY, &message)?);
        Ok(PrepayParams {
            app_id: MOCK_APP_ID.to_string(),
            time_stamp,
            nonce_str,
            package,
            sign_type: "RSA".to_string(),
            pay_sign,
            prepay_id: Some(prepay_id),
            expires_at: command.now + ChronoDuration::seconds(PREPAY_TTL_SECONDS),
        })
    }

    async fn verify_notify(
        &self,
        headers: &PaymentNotifyHeaders,
        raw_body: &str,
    ) -> Result<PaymentNotifyEvent, AppError> {
        let event = verify_and_parse_notify(
            NotifyConfig {
                platform_public_key: MOCK_PLATFORM_PUBLIC_KEY,
                api_v3_key: MOCK_API_V3_KEY,
                expected_mch_id: MOCK_MCH_ID,
                expected_app_id: MOCK_APP_ID,
            },
            headers,
            raw_body,
        )?;
        self.verified_callbacks.fetch_add(1, Ordering::SeqCst);
        Ok(event)
    }

    async fn refund(&self, command: RefundCommand) -> Result<RefundResult, AppError> {
        self.refund_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(message) = self.refund_failure.lock().unwrap().clone() {
            return Err(AppError::service_unavailable(
                "PAYMENT_REFUND_FAILED",
                message,
            ));
        }
        Ok(RefundResult {
            refund_id: Some(format!("mock_refund_{}", command.refund_no)),
            status: "SUCCESS".to_string(),
        })
    }
}

fn env_non_empty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// 支持直接放 PEM 内容（用 `\n` 转义）或 PEM 文件路径。
fn resolve_pem(raw: String) -> String {
    let value = raw.replace("\\n", "\n");
    if value.contains("BEGIN ") {
        value
    } else if let Ok(content) = std::fs::read_to_string(value.trim()) {
        content
    } else {
        value
    }
}

fn mock_allowed() -> bool {
    crate::config::mock_allowed_from_env()
}

/// 环境装配：`WECHAT_PAY_ADAPTER=mock` 仅在非生产生效；默认 `real`（未配置时预支付返回 503）。
pub fn payment_gateway_from_env() -> Arc<dyn PaymentGateway> {
    let adapter = std::env::var("WECHAT_PAY_ADAPTER")
        .unwrap_or_else(|_| "real".to_string())
        .trim()
        .to_ascii_lowercase();
    if adapter == "mock" && mock_allowed() {
        Arc::new(MockWechatPayGateway::new())
    } else {
        Arc::new(RealWechatPayGateway::from_env())
    }
}

/// 运行时平台配置装配：真实支付适配每次读取提供者（库 > env），保存后热生效。
pub fn payment_gateway_with_provider(
    provider: crate::platform::PlatformConfigProvider,
) -> Arc<dyn PaymentGateway> {
    let adapter = std::env::var("WECHAT_PAY_ADAPTER")
        .unwrap_or_else(|_| "real".to_string())
        .trim()
        .to_ascii_lowercase();
    if adapter == "mock" && mock_allowed() {
        Arc::new(MockWechatPayGateway::new())
    } else {
        Arc::new(RealWechatPayGateway::with_provider(provider))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn official_sign_verify_roundtrip_and_tamper_reject() {
        let message = "2026-12-19T02:00:00Z\npay\norder";
        let sig = sign_sha256_rsa(MOCK_MERCHANT_PRIVATE_KEY, message).unwrap();
        assert!(!verify_sha256_rsa(MOCK_PLATFORM_PUBLIC_KEY, message, &sig).unwrap());

        let gateway = MockWechatPayGateway::new();
        let event = PaymentNotifyEvent {
            transaction_id: "4200000000000000000000000001".to_string(),
            out_trade_no: "HP2026121900000001".to_string(),
            amount_cents: 19800,
            trade_state: "SUCCESS".to_string(),
            success_time: None,
            app_id: None,
            mch_id: None,
        };
        let (headers, body) = gateway.notification_request(&event);
        let header_map = |name: &str| {
            headers
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
        };
        let notify_headers = PaymentNotifyHeaders {
            timestamp: header_map("Wechatpay-Timestamp"),
            nonce: header_map("Wechatpay-Nonce"),
            signature: header_map("Wechatpay-Signature"),
            serial: header_map("Wechatpay-Serial"),
        };
        let verified = verify_and_parse_notify(
            NotifyConfig {
                platform_public_key: MOCK_PLATFORM_PUBLIC_KEY,
                api_v3_key: MOCK_API_V3_KEY,
                expected_mch_id: MOCK_MCH_ID,
                expected_app_id: MOCK_APP_ID,
            },
            &notify_headers,
            &body,
        )
        .unwrap();
        assert_eq!(verified.transaction_id, event.transaction_id);
        assert_eq!(verified.out_trade_no, event.out_trade_no);
        assert_eq!(verified.amount_cents, 19800);

        // 篡改报文 body 后验签失败
        let tampered = body.replace("支付成功", "支付失败");
        let err = verify_and_parse_notify(
            NotifyConfig {
                platform_public_key: MOCK_PLATFORM_PUBLIC_KEY,
                api_v3_key: MOCK_API_V3_KEY,
                expected_mch_id: MOCK_MCH_ID,
                expected_app_id: MOCK_APP_ID,
            },
            &notify_headers,
            &tampered,
        )
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Unauthorized);
    }

    #[tokio::test]
    async fn mock_prepay_and_refund_are_signed_and_counted() {
        let gateway = MockWechatPayGateway::new();
        let params = gateway
            .prepay_jsapi(PrepayCommand {
                order_no: "HP2026121900000001".to_string(),
                amount_cents: 19800,
                description: "测试商品".to_string(),
                openid: "openid".to_string(),
                now: Utc::now(),
            })
            .await
            .unwrap();
        assert_eq!(params.app_id, MOCK_APP_ID);
        assert_eq!(params.sign_type, "RSA");
        assert!(params.package.starts_with("prepay_id=mock_prepay_"));
        assert!(!params.pay_sign.is_empty());
        assert_eq!(gateway.prepay_call_count(), 1);
        let refund = gateway
            .refund(RefundCommand {
                order_no: "HP2026121900000001".to_string(),
                refund_no: "AS20261219000021".to_string(),
                amount_cents: 9900,
                total_cents: 19800,
                reason: "退款".to_string(),
                now: Utc::now(),
            })
            .await
            .unwrap();
        assert_eq!(refund.status, "SUCCESS");
        assert_eq!(gateway.refund_call_count(), 1);
        gateway.set_refund_failure(Some("通道异常"));
        let err = gateway
            .refund(RefundCommand {
                order_no: "HP2026121900000001".to_string(),
                refund_no: "AS20261219000021".to_string(),
                amount_cents: 9900,
                total_cents: 19800,
                reason: "退款".to_string(),
                now: Utc::now(),
            })
            .await
            .unwrap_err();
        assert_eq!(err.code, "PAYMENT_REFUND_FAILED");
    }
}
