//! 09 设置 · 平台参数后端验收测试。
//!
//! 覆盖方案矩阵：
//! - 正常 PLT-N-01..16
//! - 异常 PLT-E-01..22
//! - 专项：加密往返/版本前缀、库>env 优先级、解密失败不回落、热生效登录行为变化、
//!   非超管 403 失败审计、审计无明文/掩码/指纹/PEM、生产「env 与库都缺」启动失败。

mod common;

use std::collections::HashMap;
use std::process::Command;
use std::sync::{Arc, Mutex};

use axum::extract::{Query, State};
use axum::http::{Method, Request, StatusCode};
use axum::routing::get as axum_get;
use axum::{Json, Router};
use common::*;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use shop_api::{build_router, AppState};
use shop_domain::platform::{PlatformSelfCheckReport, PlatformSettingsResponse};
use shop_domain::settings::{AuthenticatedAdmin, RequestMeta};
use shop_domain::user::WechatGateway;
use shop_infra::order::{OrderService, OrderServiceDeps, RealWechatPayGateway};
use shop_infra::platform::{
    crypto::{decrypt_config_value, encrypt_config_value},
    parse_config_key_strict, PlatformConfigProvider, PlatformSettingsService,
};
use shop_infra::settings::SqlOperationLogGateway;
use shop_infra::user::RealWechatGateway;
use tower::ServiceExt;

const PLT_SUPER: i64 = 500;
const PLT_READER: i64 = 501;
const PLT_NOPERM: i64 = 502;
const PLT_OPERATOR: i64 = 503;

const APP_ID: &str = "wx1234567890abcdef";
const APP_SECRET: &str = "secret-0123456789abcdef";
const MCH_ID: &str = "1234567890";
const SERIAL: &str = "1A2B3C4D5E6F708192A3B4C5D6E7F809";
const API_V3_KEY: &str = "0123456789abcdef0123456789abcdef";
const NOTIFY_URL: &str = "https://shop.example.com/mp/pay/notify";
const SHARE_BASE: &str = "https://hopemall.test";

const PRIVATE_KEY_2048: &str = "-----BEGIN PRIVATE KEY-----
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

const PRIVATE_KEY_1024: &str = "-----BEGIN RSA PRIVATE KEY-----
MIICWwIBAAKBgQDPBcDQglsHhfDi2ec/n1uV/NONRAKIdGVWzQ0Ttbmv3VvfTyOP
u0uh6Fi7e/nx92peLrpXQ2xt01bP8e3YvkiXTj/DEp4aTyzPGePCxpFqQF4IYe17
3NyX5S3e/rw9K5yzoUBvrcRC/oZNLLj3w5qpRyxAupPqQTeML6PWgvHCTQIDAQAB
AoGAPo+xhhFuquZaNmO9U2e4CKp/z9f2n//0w/dxdTxcof3WDrTevUfPgl0xu26q
yOmI9m9OlqJkeQf92xd0ViSi0LOLOoQc4IAqllNmN4SxxkGVbxMmUZ89qWlc/qjR
5+vmCMJ4rcGxW2LW/4MkB6PTAEB3cQcL1j90pLEVJ3KZbwECQQDnqRQhT1ouaolg
XvpGZlGk+9fOn9A9kyhzrjYrocjwopYspun8aaSzbMiA/D8di1lt5c3j99E7NKlf
HLY+5GpBAkEA5MX96o4eb4q5DQbYkaCsAsHLibupMqPRkIQRI9uca4B8TNVkhRFk
MDVlJ8gCL83hHkqNfEjPwUWlo6NCV48dDQJAcAg2sf08MaJYGYEVLCKjbVRWA5kK
Dh0yvO8NR4CQOr+GPMXj9qvoeNUtCiPzKgiQETPHpG3eg/Ftz4+FG1k/gQJAHHzv
RqMV9SvgKVgd5dyNLva1AtzEkBLISOe5Pq7dRqHEWMkF8HAe+sXbZ93HL+7CRsRf
5AcpH9ctbjgpTb/7jQJAMMEljHnjX4LwOLNKgTgrf4UpgjjbJWOfPquXZjeUydEi
w+grR5nL5PLRL1kplq5WFTHaz1kBOpDL1srDroPsYg==
-----END RSA PRIVATE KEY-----";

const VALID_CERT: &str = "-----BEGIN CERTIFICATE-----
MIIDETCCAfmgAwIBAgIQGis8TV5vcIGSo7TF1uf4CTANBgkqhkiG9w0BAQsFADAa
MRgwFgYDVQQDDA9ob3BlLXRlc3QtdmFsaWQwHhcNMjYwMTAxMDAwMDAwWhcNMzUw
MTAxMDAwMDAwWjAaMRgwFgYDVQQDDA9ob3BlLXRlc3QtdmFsaWQwggEiMA0GCSqG
SIb3DQEBAQUAA4IBDwAwggEKAoIBAQDS+DyMEje3hmwTrOJwU7gQ8QCHi5PUr3+L
X8PgwDlc8RV2bxWCn6vBQ1eB91LKv7qSxT91srI33pjHRKlXwxXaJh/C70HYIQjC
bcDhtFXhWaHCYFJdtjxeEMEZyr78t9H4ye7EyAK7fmo+Ug334LOQbIyQkONXdUcf
O8p6xCEnrWjIjFmCMeumnmxPvrqEAUiu9GbQvzlh/ZgNef/NL1wsGAboMFczvLdU
oX/JuTpzUPlZ4uJTg8hJL64Za7ollrRg/dbhseOW2mCIqjaBTq+aGc09srq8xG/q
85yBEspiwTW2T3fQRwNHRHZ7iUlB65HTSQOcxg2WoNUnZg+FRW7tAgMBAAGjUzBR
MB0GA1UdDgQWBBSNBhAbHWTIolXZvmQX2evtawGPhDAfBgNVHSMEGDAWgBSNBhAb
HWTIolXZvmQX2evtawGPhDAPBgNVHRMBAf8EBTADAQH/MA0GCSqGSIb3DQEBCwUA
A4IBAQC1Z5MfoCAcMPcvbzVqPIyGCeCyZZw+SdsnyAzivu9Fw97GU5o/4EuVyrTh
mMt9oAvub00po0toWUHbogiGNKLToW6nEvByrafqwkBOT0nE31/KGu1QdneVbmBj
1WIdoKppIXPSxXyUhIU9EZnD+KhpwxP/QFPn/xj32E42QNpajSZwgelf5ec5E9TZ
QSLQaKNAqJQ/0RPYb4elHHMKsyec2i2JlGxzmG540XNJNGZR3zBp4IjPWfetCxY7
Izr3eezWI1J9NeOr3D6mRC6pXnb554GxMgtM3dVsVpcKMxvzsxIMPapd0p01uENz
krmSWM/xViSPtKuHoiQqBnAC3TSb
-----END CERTIFICATE-----";

const EXPIRED_CERT: &str = "-----BEGIN CERTIFICATE-----
MIIDFTCCAf2gAwIBAgIQCgsMDQ4PEBESExQVFhcYGTANBgkqhkiG9w0BAQsFADAc
MRowGAYDVQQDDBFob3BlLXRlc3QtZXhwaXJlZDAeFw0xOTAxMDEwMDAwMDBaFw0y
MDAxMDEwMDAwMDBaMBwxGjAYBgNVBAMMEWhvcGUtdGVzdC1leHBpcmVkMIIBIjAN
BgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEA0vg8jBI3t4ZsE6zicFO4EPEAh4uT
1K9/i1/D4MA5XPEVdm8Vgp+rwUNXgfdSyr+6ksU/dbKyN96Yx0SpV8MV2iYfwu9B
2CEIwm3A4bRV4VmhwmBSXbY8XhDBGcq+/LfR+MnuxMgCu35qPlIN9+CzkGyMkJDj
V3VHHzvKesQhJ61oyIxZgjHrpp5sT766hAFIrvRm0L85Yf2YDXn/zS9cLBgG6DBX
M7y3VKF/ybk6c1D5WeLiU4PISS+uGWu6JZa0YP3W4bHjltpgiKo2gU6vmhnNPbK6
vMRv6vOcgRLKYsE1tk930EcDR0R2e4lJQeuR00kDnMYNlqDVJ2YPhUVu7QIDAQAB
o1MwUTAdBgNVHQ4EFgQUjQYQGx1kyKJV2b5kF9nr7WsBj4QwHwYDVR0jBBgwFoAU
jQYQGx1kyKJV2b5kF9nr7WsBj4QwDwYDVR0TAQH/BAUwAwEB/zANBgkqhkiG9w0B
AQsFAAOCAQEAqAfSyjK5KbZ5y+DNXzTAu299wtiQZVCN337SNPVxF1bUSjLv07PZ
4MFmBj0rYwYut+pSyqCYuaqWZycbeaoIrPUaoZcLvZgI1Br6JKr5PxiopXXLorOw
SYmBJYFwtHw+XCNTSk+DFEyed0gIaJxXat3weFrn4EwEQtyY/AlmjC1RCEMca2df
4bH6LR+Rv2R+W9LeSTBDvTNC7F3gk47/v/wJEoU9TeykDg9tvDIcR4UGPP7kFXvK
ulyZdE+aLM0cxyHkVDWFTG2mN7+6DwgHKZglfvWIXKr/WL4KGbJYVbWHtUGi2JAu
pW3+9hgDjJHTLwN+YBcqHw4toGS6bXFdUw==
-----END CERTIFICATE-----";

fn miniprogram_values() -> Value {
    json!({
        "wechat_app_id": APP_ID,
        "wechat_app_secret": APP_SECRET,
    })
}

fn pay_values() -> Value {
    json!({
        "wechat_pay_mch_id": MCH_ID,
        "wechat_pay_mch_serial_no": SERIAL,
        "wechat_pay_private_key": PRIVATE_KEY_2048,
        "wechat_pay_api_v3_key": API_V3_KEY,
        "wechat_pay_platform_public_key": VALID_CERT,
        "wechat_pay_notify_url": NOTIFY_URL,
    })
}

fn share_values() -> Value {
    json!({ "share_link_base": SHARE_BASE })
}

fn super_principal() -> AuthenticatedAdmin {
    AuthenticatedAdmin {
        operator_id: PLT_SUPER,
        operator_name: "平台超管".to_string(),
        role_id: 1,
        role_name: "超级管理员".to_string(),
        role_code: "super_admin".to_string(),
        permissions: Default::default(),
        is_super: true,
        session_id: 1,
    }
}

fn request_meta() -> RequestMeta {
    RequestMeta {
        ip: Some("127.0.0.1".to_string()),
        user_agent: Some("platform-tests".to_string()),
        request_id: "plt-test-request".to_string(),
    }
}

async fn get_platform(env: &TestEnv, operator_id: i64, permissions: &str) -> (StatusCode, Value) {
    request(
        env,
        Method::GET,
        "/admin/settings/platform",
        Some((operator_id, permissions)),
        None,
    )
    .await
}

async fn put_platform(
    env: &TestEnv,
    operator_id: i64,
    permissions: &str,
    group: &str,
    values: Value,
) -> (StatusCode, Value) {
    request(
        env,
        Method::PUT,
        "/admin/settings/platform",
        Some((operator_id, permissions)),
        Some(json!({ "group": group, "values": values })),
    )
    .await
}

async fn post_self_check(
    env: &TestEnv,
    operator_id: i64,
    permissions: &str,
) -> (StatusCode, Value) {
    request(
        env,
        Method::POST,
        "/admin/settings/platform/self-check",
        Some((operator_id, permissions)),
        None,
    )
    .await
}

async fn delete_field(
    env: &TestEnv,
    operator_id: i64,
    permissions: &str,
    field: &str,
    confirm: Option<&str>,
) -> (StatusCode, Value) {
    let uri = match confirm {
        Some(value) => format!("/admin/settings/platform/{field}?confirm={value}"),
        None => format!("/admin/settings/platform/{field}"),
    };
    request(
        env,
        Method::DELETE,
        &uri,
        Some((operator_id, permissions)),
        None,
    )
    .await
}

fn field<'a>(settings: &'a Value, key: &str) -> &'a Value {
    settings["groups"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|group| group["fields"].as_array().unwrap())
        .find(|item| item["field"] == key)
        .unwrap_or_else(|| panic!("field {key} not found in {settings}"))
}

async fn fetch_row(env: &TestEnv, key: &str) -> Option<(String, i32, String, Value)> {
    sqlx::query_as(
        "SELECT cipher_text, version, updated_by_name, metadata FROM platform_config WHERE field = $1",
    )
    .bind(key)
    .fetch_optional(&env.pool)
    .await
    .unwrap()
}

async fn platform_logs(
    env: &TestEnv,
) -> Vec<(String, i16, Option<String>, Option<Value>, Option<Value>)> {
    sqlx::query_as(
        "SELECT action, result, error_code, before_json, after_json FROM operation_log \
         WHERE module = 'platform' ORDER BY id",
    )
    .fetch_all(&env.pool)
    .await
    .unwrap()
}

async fn save_full_config(env: &TestEnv, operator_id: i64, permissions: &str) {
    let (status, body) = put_platform(
        env,
        operator_id,
        permissions,
        "miniprogram",
        miniprogram_values(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "save miniprogram: {body}");
    let (status, body) = put_platform(env, operator_id, permissions, "pay", pay_values()).await;
    assert_eq!(status, StatusCode::OK, "save pay: {body}");
    let (status, body) = put_platform(env, operator_id, permissions, "share", share_values()).await;
    assert_eq!(status, StatusCode::OK, "save share: {body}");
}

async fn custom_router(env: &TestEnv, provider: PlatformConfigProvider) -> Router {
    let platform = Arc::new(PlatformSettingsService::new_with_provider(Arc::new(
        provider,
    )));
    build_router(AppState::new_with_services_and_platform(
        env.service.clone(),
        env.inventory_service.clone(),
        env.asset_service.clone(),
        platform,
    ))
}

async fn mp_authed_on(
    router: &Router,
    method: Method,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"));
    let request = if let Some(body) = body {
        builder
            .header("content-type", "application/json")
            .body(axum::body::Body::from(serde_json::to_vec(&body).unwrap()))
            .unwrap()
    } else {
        builder.body(axum::body::Body::empty()).unwrap()
    };
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).to_string()))
    };
    (status, value)
}

// ============================== 正常用例 PLT-N-01..16 ==============================

/// PLT-N-01 GET 返回三组字段、来源、掩码、证书元数据与最近自检结果（空库初始态）。
#[tokio::test]
async fn plt_n_01_get_settings_structure() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, body) = get_platform(&env, PLT_SUPER, "super_admin").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let groups = body["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 3);
    let summary: Vec<(String, usize)> = groups
        .iter()
        .map(|group| {
            (
                group["group"].as_str().unwrap().to_string(),
                group["fields"].as_array().unwrap().len(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            ("miniprogram".to_string(), 2),
            ("pay".to_string(), 6),
            ("share".to_string(), 1),
        ]
    );
    for group in groups {
        for item in group["fields"].as_array().unwrap() {
            assert_eq!(item["source"], "missing");
            assert_eq!(item["configured"], false);
            assert!(item["masked"].is_null());
        }
    }
    let report = &body["last_self_check"];
    assert_eq!(report["items"].as_array().unwrap().len(), 13);
    assert_eq!(report["unverified"].as_array().unwrap().len(), 3);
    assert_eq!(report["overall"], "fail");
    let text = body.to_string();
    assert!(!text.contains("已联通"));
    assert!(!text.contains("支付可用"));
    env.cleanup().await;
}

/// PLT-N-02 小程序组保存：密文落库（v1 前缀）、掩码返回、来源 db。
#[tokio::test]
async fn plt_n_02_save_miniprogram_encrypted_and_masked() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, body) = put_platform(
        &env,
        PLT_SUPER,
        "super_admin",
        "miniprogram",
        miniprogram_values(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["saved"], true);
    assert_eq!(body["group"], "miniprogram");
    assert_eq!(
        body["updated_fields"],
        json!(["wechat_app_id", "wechat_app_secret"])
    );
    assert_eq!(body["sources"]["wechat_app_id"], "db");
    assert_eq!(body["sources"]["wechat_app_secret"], "db");

    let (cipher, version, updated_by, _) = fetch_row(&env, "wechat_app_secret").await.unwrap();
    assert!(cipher.starts_with("v1:"), "cipher={cipher}");
    assert!(!cipher.contains(APP_SECRET));
    let key = shop_infra::platform::dev_config_key();
    assert_eq!(decrypt_config_value(&cipher, &key).unwrap(), APP_SECRET);
    assert_eq!(version, 1);
    assert_eq!(updated_by, "测试账号500");
    // 密文可再次加密出不同 nonce，验证加密往返。
    let again = encrypt_config_value(APP_SECRET, &key).unwrap();
    assert_ne!(again, cipher);
    assert_eq!(decrypt_config_value(&again, &key).unwrap(), APP_SECRET);

    let (status, settings) = get_platform(&env, PLT_SUPER, "super_admin").await;
    assert_eq!(status, StatusCode::OK);
    let app_id = field(&settings, "wechat_app_id");
    assert_eq!(app_id["source"], "db");
    assert_eq!(app_id["configured"], true);
    assert_eq!(app_id["masked"], "wx****cdef");
    let secret = field(&settings, "wechat_app_secret");
    assert_eq!(secret["source"], "db");
    assert_eq!(secret["masked"], "********");
    assert_eq!(secret["version"], 1);
    let text = settings.to_string();
    assert!(
        !text.contains(APP_SECRET),
        "GET must not leak secret: {text}"
    );
    env.cleanup().await;
}

/// PLT-N-03 三组完整保存：自动自检 13 项全通过，证书元数据齐全（序列号/有效期/RSA 位数/指纹）。
#[tokio::test]
async fn plt_n_03_full_save_self_check_pass_and_cert_metadata() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    save_full_config(&env, PLT_SUPER, "super_admin").await;
    let (status, settings) = get_platform(&env, PLT_SUPER, "super_admin").await;
    assert_eq!(status, StatusCode::OK, "{settings}");
    let report = &settings["last_self_check"];
    assert_eq!(report["overall"], "pass", "{report}");
    let items = report["items"].as_array().unwrap();
    assert_eq!(items.len(), 13);
    assert!(
        items.iter().all(|item| item["status"] == "pass"),
        "{report}"
    );
    let unverified = report["unverified"].as_array().unwrap();
    assert_eq!(unverified.len(), 3);
    assert!(unverified.iter().all(|item| item["status"] == "unverified"));
    assert_eq!(field(&settings, "wechat_pay_mch_id")["configured"], true);

    let platform_key = field(&settings, "wechat_pay_platform_public_key");
    // O-PLT-04：PEM 字段 masked 不返回任何原文/边界字符（空串），已配置与证书信息由 configured + metadata 体现。
    assert_eq!(platform_key["configured"], true);
    assert_eq!(platform_key["masked"], "");
    let metadata = &platform_key["metadata"];
    assert_eq!(metadata["serial_no"], SERIAL);
    assert_eq!(metadata["rsa_bits"], 2048);
    assert_eq!(metadata["expiry_status"], "valid");
    assert_eq!(metadata["fingerprint"].as_str().unwrap().len(), 64);
    assert_eq!(metadata["not_after"], "2035-01-01T08:00:00+08:00");
    assert!(!settings.to_string().contains("-----BEGIN CERTIFICATE-----"));
    let private_key = field(&settings, "wechat_pay_private_key");
    assert_eq!(private_key["masked"], "********");
    assert_eq!(private_key["metadata"]["rsa_bits"], 2048);
    let text = settings.to_string();
    assert!(
        !text.contains("BEGIN PRIVATE KEY"),
        "private key must never leave server"
    );
    assert!(!text.contains(APP_SECRET));
    assert!(!text.contains(API_V3_KEY));
    env.cleanup().await;
}

/// PLT-N-04 分享组保存与来源展示。
#[tokio::test]
async fn plt_n_04_save_share_group() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, body) =
        put_platform(&env, PLT_SUPER, "super_admin", "share", share_values()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["updated_fields"], json!(["share_link_base"]));
    let (status, settings) = get_platform(&env, PLT_SUPER, "super_admin").await;
    assert_eq!(status, StatusCode::OK);
    let share = field(&settings, "share_link_base");
    assert_eq!(share["source"], "db");
    assert_eq!(share["configured"], true);
    assert_eq!(share["masked"], "https://hopemall.test/****");
    env.cleanup().await;
}

/// PLT-N-05 组内部分字段更新：未提交字段保持原值，提交字段版本递增。
#[tokio::test]
async fn plt_n_05_partial_update_preserves_other_fields_and_bumps_version() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, _) = put_platform(
        &env,
        PLT_SUPER,
        "super_admin",
        "miniprogram",
        json!({ "wechat_app_id": APP_ID }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = put_platform(
        &env,
        PLT_SUPER,
        "super_admin",
        "miniprogram",
        json!({ "wechat_app_secret": APP_SECRET }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = put_platform(
        &env,
        PLT_SUPER,
        "super_admin",
        "miniprogram",
        json!({ "wechat_app_secret": "new-secret-0123456789" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, settings) = get_platform(&env, PLT_SUPER, "super_admin").await;
    assert_eq!(field(&settings, "wechat_app_id")["configured"], true);
    assert_eq!(field(&settings, "wechat_app_id")["version"], 1);
    assert_eq!(field(&settings, "wechat_app_secret")["version"], 2);
    let (cipher, version, _, _) = fetch_row(&env, "wechat_app_secret").await.unwrap();
    assert_eq!(version, 2);
    assert_eq!(
        decrypt_config_value(&cipher, &shop_infra::platform::dev_config_key()).unwrap(),
        "new-secret-0123456789"
    );
    env.cleanup().await;
}

#[derive(Clone)]
struct WxMockState {
    expected_secret: Arc<Mutex<String>>,
    seen_secrets: Arc<Mutex<Vec<String>>>,
}

async fn mock_jscode2session(
    State(state): State<WxMockState>,
    Query(query): Query<HashMap<String, String>>,
) -> Json<Value> {
    let secret = query.get("secret").cloned().unwrap_or_default();
    state.seen_secrets.lock().unwrap().push(secret.clone());
    let expected = state.expected_secret.lock().unwrap().clone();
    if secret == expected {
        Json(json!({
            "openid": format!("openid-{secret}"),
            "session_key": "mock-session-key",
        }))
    } else {
        Json(json!({ "errcode": 40013, "errmsg": "invalid secret" }))
    }
}

/// PLT-N-06 热生效：修改 Secret 后登录换取 openid 的行为立即变化，无需重启。
#[tokio::test]
async fn plt_n_06_hot_reload_changes_login_behavior() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let old_secret = "env-secret-11111111";
    let new_secret = "db-secret-22222222";
    let mock_state = WxMockState {
        expected_secret: Arc::new(Mutex::new(old_secret.to_string())),
        seen_secrets: Arc::new(Mutex::new(Vec::new())),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = Router::new()
        .route("/sns/jscode2session", axum_get(mock_jscode2session))
        .with_state(mock_state.clone());
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let original_api_base = std::env::var("WECHAT_API_BASE").ok();
    std::env::set_var("WECHAT_API_BASE", format!("http://{addr}"));

    let key = [9u8; 32];
    let mut env_vars = HashMap::new();
    env_vars.insert("WECHAT_APP_ID".to_string(), APP_ID.to_string());
    env_vars.insert("WECHAT_APP_SECRET".to_string(), old_secret.to_string());
    let provider = PlatformConfigProvider::new_with_env(env.pool.clone(), key, env_vars);
    provider.reload().await.unwrap();
    let service = PlatformSettingsService::new_with_provider(Arc::new(provider.clone()));
    let gateway = RealWechatGateway::with_provider(provider.clone());

    let first = gateway.exchange_login_code("code-1").await.unwrap();
    assert_eq!(first.openid, format!("openid-{old_secret}"));

    *mock_state.expected_secret.lock().unwrap() = new_secret.to_string();
    let response = service
        .update_group(
            &super_principal(),
            shop_domain::platform::PlatformUpdateRequest {
                group: "miniprogram".to_string(),
                values: [("wechat_app_secret".to_string(), new_secret.to_string())]
                    .into_iter()
                    .collect(),
            },
            &request_meta(),
        )
        .await
        .unwrap();
    assert!(response.saved);

    let second = gateway.exchange_login_code("code-2").await.unwrap();
    assert_eq!(second.openid, format!("openid-{new_secret}"));
    assert_ne!(first.openid, second.openid);
    assert_eq!(
        *mock_state.seen_secrets.lock().unwrap(),
        vec![old_secret.to_string(), new_secret.to_string()]
    );
    let (value, source) = provider.resolve("wechat_app_secret").unwrap();
    assert_eq!(value.as_deref(), Some(new_secret));
    assert_eq!(source.as_str(), "db");

    match original_api_base {
        Some(value) => std::env::set_var("WECHAT_API_BASE", value),
        None => std::env::remove_var("WECHAT_API_BASE"),
    }
    server.abort();
    env.cleanup().await;
}

/// PLT-N-07 删除库内值回落 env；env 也没有时回落 missing（需 confirm=true）。
#[tokio::test]
async fn plt_n_07_delete_falls_back_to_env_or_missing() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let key = [3u8; 32];
    let mut env_vars = HashMap::new();
    env_vars.insert(
        "WECHAT_APP_SECRET".to_string(),
        "env-fallback-secret".to_string(),
    );
    let provider = PlatformConfigProvider::new_with_env(env.pool.clone(), key, env_vars);
    provider.reload().await.unwrap();
    let router = custom_router(&env, provider.clone()).await;

    let (status, body) = request_on(
        &env,
        &router,
        Method::PUT,
        "/admin/settings/platform",
        Some((PLT_SUPER, "super_admin")),
        Some(json!({ "group": "miniprogram", "values": { "wechat_app_secret": APP_SECRET } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, settings) = request_on(
        &env,
        &router,
        Method::GET,
        "/admin/settings/platform",
        Some((PLT_SUPER, "super_admin")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(field(&settings, "wechat_app_secret")["source"], "db");

    let (status, deleted) = request_on(
        &env,
        &router,
        Method::DELETE,
        "/admin/settings/platform/wechat_app_secret?confirm=true",
        Some((PLT_SUPER, "super_admin")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    assert_eq!(deleted["deleted"], true);
    assert_eq!(deleted["source"], "env");
    let (status, settings) = request_on(
        &env,
        &router,
        Method::GET,
        "/admin/settings/platform",
        Some((PLT_SUPER, "super_admin")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let secret = field(&settings, "wechat_app_secret");
    assert_eq!(secret["source"], "env");
    assert_eq!(secret["configured"], true);
    assert_eq!(secret["masked"], "********");
    assert!(!settings.to_string().contains("env-fallback-secret"));

    let (status, saved) = request_on(
        &env,
        &router,
        Method::PUT,
        "/admin/settings/platform",
        Some((PLT_SUPER, "super_admin")),
        Some(json!({ "group": "share", "values": { "share_link_base": SHARE_BASE } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, deleted) = request_on(
        &env,
        &router,
        Method::DELETE,
        "/admin/settings/platform/share_link_base?confirm=true",
        Some((PLT_SUPER, "super_admin")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    assert_eq!(deleted["source"], "missing");
    assert_eq!(
        field(&deleted["settings"], "share_link_base")["configured"],
        false
    );
    env.cleanup().await;
}

/// PLT-N-08 自检接口：13 项本地规则 + 3 项 unverified，结果回写为「最近自检结果」。
#[tokio::test]
async fn plt_n_08_self_check_endpoint_updates_latest_report() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    save_full_config(&env, PLT_SUPER, "super_admin").await;
    let (status, report) = post_self_check(&env, PLT_SUPER, "super_admin").await;
    assert_eq!(status, StatusCode::OK, "{report}");
    let report: PlatformSelfCheckReport = serde_json::from_value(report).unwrap();
    assert_eq!(report.overall, "pass");
    assert_eq!(report.items.len(), 13);
    assert_eq!(report.unverified.len(), 3);
    assert!(report
        .unverified
        .iter()
        .all(|entry| entry.status == "unverified"));
    let text = serde_json::to_string(&report).unwrap();
    assert!(!text.contains("已联通"));
    assert!(!text.contains("支付可用"));
    assert!(text.contains("未验证"));

    let (status, settings) = get_platform(&env, PLT_SUPER, "super_admin").await;
    assert_eq!(status, StatusCode::OK);
    let settings: PlatformSettingsResponse = serde_json::from_value(settings).unwrap();
    assert_eq!(settings.last_self_check.checked_at, report.checked_at);
    env.cleanup().await;
}

/// PLT-N-09 证书元数据与有效期展示（30/7 天预警阈值由 infra 单测覆盖）。
#[tokio::test]
async fn plt_n_09_cert_metadata_expiry_displayed() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, _) = put_platform(&env, PLT_SUPER, "super_admin", "pay", pay_values()).await;
    assert_eq!(status, StatusCode::OK);
    let (_, settings) = get_platform(&env, PLT_SUPER, "super_admin").await;
    let metadata = &field(&settings, "wechat_pay_platform_public_key")["metadata"];
    assert_eq!(metadata["expiry_status"], "valid");
    assert!(metadata["days_remaining"].as_i64().unwrap() > 30);
    assert_eq!(metadata["serial_no"], SERIAL);
    assert_eq!(metadata["pem_type"], "certificate");
    // 预警阈值 30/7 天的精确断言见 infra::platform::cert::expiry_status_thresholds 与
    // infra::platform::self_check::tests::expiry_warning_levels_are_30_and_7_days。
    env.cleanup().await;
}

/// PLT-N-10 密文版本前缀与加密往返（密钥轮换基础）。
#[tokio::test]
async fn plt_n_10_cipher_version_prefix_and_roundtrip() {
    let key = parse_config_key_strict(&"ab".repeat(32)).unwrap();
    let cipher = encrypt_config_value(APP_SECRET, &key).unwrap();
    let parts: Vec<&str> = cipher.split(':').collect();
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0], "v1");
    assert_eq!(parts[1].len(), 24);
    assert_eq!(decrypt_config_value(&cipher, &key).unwrap(), APP_SECRET);
    assert!(decrypt_config_value(&cipher.replace("v1:", "v2:"), &key).is_err());
}

/// PLT-N-11 库优先：库内值覆盖 env，来源为 db，掩码只暴露脱敏值。
#[tokio::test]
async fn plt_n_11_db_priority_over_env() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let key = [5u8; 32];
    let mut env_vars = HashMap::new();
    env_vars.insert("WECHAT_APP_ID".to_string(), "wxenvsource0001".to_string());
    env_vars.insert(
        "WECHAT_APP_SECRET".to_string(),
        "env-secret-000111".to_string(),
    );
    let provider = PlatformConfigProvider::new_with_env(env.pool.clone(), key, env_vars);
    provider.reload().await.unwrap();
    let router = custom_router(&env, provider.clone()).await;

    let (status, settings) = request_on(
        &env,
        &router,
        Method::GET,
        "/admin/settings/platform",
        Some((PLT_SUPER, "super_admin")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(field(&settings, "wechat_app_id")["source"], "env");
    assert_eq!(field(&settings, "wechat_app_secret")["source"], "env");

    let (status, body) = request_on(
        &env,
        &router,
        Method::PUT,
        "/admin/settings/platform",
        Some((PLT_SUPER, "super_admin")),
        Some(json!({ "group": "miniprogram", "values": { "wechat_app_secret": APP_SECRET } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        provider
            .resolve_value("wechat_app_secret")
            .unwrap()
            .as_deref(),
        Some(APP_SECRET)
    );
    let (status, settings) = request_on(
        &env,
        &router,
        Method::GET,
        "/admin/settings/platform",
        Some((PLT_SUPER, "super_admin")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let secret = field(&settings, "wechat_app_secret");
    assert_eq!(secret["source"], "db");
    assert_eq!(secret["masked"], "********");
    assert!(!settings.to_string().contains(APP_SECRET));
    assert!(!settings.to_string().contains("env-secret-000111"));
    env.cleanup().await;
}

/// PLT-N-12 env 兜底：库内无值时来源为 env。
#[tokio::test]
async fn plt_n_12_env_fallback_source() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let mut env_vars = HashMap::new();
    env_vars.insert("WECHAT_APP_ID".to_string(), APP_ID.to_string());
    env_vars.insert("SHARE_LINK_BASE".to_string(), SHARE_BASE.to_string());
    let provider = PlatformConfigProvider::new_with_env(env.pool.clone(), [6u8; 32], env_vars);
    provider.reload().await.unwrap();
    let router = custom_router(&env, provider.clone()).await;
    let (status, settings) = request_on(
        &env,
        &router,
        Method::GET,
        "/admin/settings/platform",
        Some((PLT_SUPER, "super_admin")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let app_id = field(&settings, "wechat_app_id");
    assert_eq!(app_id["source"], "env");
    assert_eq!(app_id["configured"], true);
    assert_eq!(app_id["masked"], "wx****cdef");
    assert_eq!(field(&settings, "share_link_base")["source"], "env");
    assert_eq!(field(&settings, "wechat_pay_mch_id")["source"], "missing");
    assert_eq!(
        provider.resolve_value("wechat_app_id").unwrap().as_deref(),
        Some(APP_ID)
    );
    env.cleanup().await;
}

/// PLT-N-13 审计成功记录：仅字段名、来源变化与结果，不含值/掩码/指纹/PEM。
#[tokio::test]
async fn plt_n_13_audit_success_records_sources_without_secrets() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    save_full_config(&env, PLT_SUPER, "super_admin").await;
    let logs = platform_logs(&env).await;
    assert_eq!(
        logs.len(),
        3,
        "three groups => three success logs: {logs:?}"
    );
    let all_text = format!("{logs:?}");
    for forbidden in [
        APP_SECRET,
        API_V3_KEY,
        "BEGIN PRIVATE KEY",
        "BEGIN CERTIFICATE",
        "********",
        "fingerprint",
        "fingerprints",
    ] {
        assert!(
            !all_text.contains(forbidden),
            "audit must not contain {forbidden}: {all_text}"
        );
    }
    let (action, result, error_code, before, after) = &logs[0];
    assert_eq!(action, "platform.config_update");
    assert_eq!(*result, 1);
    assert!(error_code.is_none());
    let before = before.as_ref().unwrap();
    let after = after.as_ref().unwrap();
    assert_eq!(
        before["fields"],
        json!(["wechat_app_id", "wechat_app_secret"])
    );
    assert_eq!(after["sources"]["wechat_app_secret"], "db");
    assert!(before.to_string().contains("missing") || before.to_string().contains("env"));
    env.cleanup().await;
}

/// PLT-N-14 保存成功后已登录会话不主动失效。
#[tokio::test]
async fn plt_n_14_existing_session_not_invalidated_by_config_update() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let token = env.auth_token(PLT_SUPER, "super_admin").await;
    let auth_header = format!("Bearer {token}");
    let (status, _) = request_with_headers(
        &env,
        Method::GET,
        "/admin/auth/me",
        &[("authorization", auth_header.clone())],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = request_with_headers(
        &env,
        Method::PUT,
        "/admin/settings/platform",
        &[
            ("authorization", auth_header.clone()),
            ("content-type", "application/json".to_string()),
        ],
        Some(json!({ "group": "share", "values": { "share_link_base": SHARE_BASE } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _) = request_with_headers(
        &env,
        Method::GET,
        "/admin/auth/me",
        &[("authorization", auth_header)],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "existing session must stay valid");
    env.cleanup().await;
}

/// PLT-N-15 只读权限 platform:read：可 GET 与自检，但不能写。
#[tokio::test]
async fn plt_n_15_reader_with_platform_read_can_get_and_self_check() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, body) = get_platform(&env, PLT_READER, "platform:read").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = post_self_check(&env, PLT_READER, "platform:read").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) =
        put_platform(&env, PLT_READER, "platform:read", "share", share_values()).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    env.cleanup().await;
}

/// PLT-N-16 权限种子：platform:read 为菜单型，挂在设置菜单下，写操作无独立权限码。
#[tokio::test]
async fn plt_n_16_permission_seed_is_menu_type_read_only() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let row: (String, Option<i64>, Option<String>) = sqlx::query_as(
        "SELECT p.type, p.parent_id, parent.code FROM permission p \
         LEFT JOIN permission parent ON parent.id = p.parent_id WHERE p.code = 'platform:read'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(row.0, "menu");
    assert!(row.1.is_some());
    assert_eq!(row.2.as_deref(), Some("setting:menu"));
    let write_codes: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM permission WHERE code LIKE 'platform:%' AND code <> 'platform:read'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(write_codes, 0);
    env.cleanup().await;
}

// ============================== 异常用例 PLT-E-01..22 ==============================

#[tokio::test]
async fn plt_e_01_get_requires_session() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, body) = request(&env, Method::GET, "/admin/settings/platform", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    env.cleanup().await;
}

#[tokio::test]
async fn plt_e_02_put_requires_session() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, body) = request(
        &env,
        Method::PUT,
        "/admin/settings/platform",
        None,
        Some(json!({ "group": "share", "values": share_values() })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    env.cleanup().await;
}

#[tokio::test]
async fn plt_e_03_self_check_requires_session() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, body) = request(
        &env,
        Method::POST,
        "/admin/settings/platform/self-check",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    env.cleanup().await;
}

#[tokio::test]
async fn plt_e_04_delete_requires_session() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, body) = request(
        &env,
        Method::DELETE,
        "/admin/settings/platform/share_link_base?confirm=true",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    env.cleanup().await;
}

#[tokio::test]
async fn plt_e_05_get_without_read_permission_forbidden() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, body) = get_platform(&env, PLT_NOPERM, "").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = get_platform(&env, PLT_NOPERM, "product:read").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    env.cleanup().await;
}

#[tokio::test]
async fn plt_e_06_non_super_put_forbidden_and_audited() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, body) = put_platform(
        &env,
        PLT_OPERATOR,
        "platform:read,product:write",
        "miniprogram",
        miniprogram_values(),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert!(fetch_row(&env, "wechat_app_secret").await.is_none());
    let logs = platform_logs(&env).await;
    assert_eq!(logs.len(), 1, "{logs:?}");
    assert_eq!(logs[0].0, "platform.config_update");
    assert_eq!(logs[0].1, 0);
    assert_eq!(logs[0].2.as_deref(), Some("SUPER_ADMIN_ONLY"));
    let text = format!("{logs:?}");
    assert!(!text.contains(APP_SECRET));
    env.cleanup().await;
}

#[tokio::test]
async fn plt_e_07_non_super_delete_forbidden_and_audited() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, _) = put_platform(&env, PLT_SUPER, "super_admin", "share", share_values()).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = delete_field(
        &env,
        PLT_OPERATOR,
        "platform:read",
        "share_link_base",
        Some("true"),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert!(fetch_row(&env, "share_link_base").await.is_some());
    let logs = platform_logs(&env).await;
    let denied = logs
        .iter()
        .find(|log| log.0 == "platform.config_delete")
        .expect("denied delete audit");
    assert_eq!(denied.1, 0);
    assert_eq!(denied.2.as_deref(), Some("SUPER_ADMIN_ONLY"));
    env.cleanup().await;
}

/// O-PLT-03 回归：非超管 DELETE 未知字段时审计只记固定标记，不落原始路径片段；未知字段仍 404。
#[tokio::test]
async fn plt_x_non_super_delete_unknown_field_audit_normalized() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let marker = "PathSegmentMarker-9f2c";
    let (status, body) =
        delete_field(&env, PLT_OPERATOR, "platform:read", marker, Some("true")).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (result, error_code, object_id, object_label): (
        i16,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT result, error_code, object_id, object_label FROM operation_log \
         WHERE module = 'platform' AND action = 'platform.config_delete' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(result, 0);
    assert_eq!(error_code.as_deref(), Some("SUPER_ADMIN_ONLY"));
    assert_eq!(object_id.as_deref(), Some("unknown_field"));
    assert_eq!(object_label.as_deref(), Some("unknown_field"));
    let audit_text = format!("{object_id:?}{object_label:?}");
    assert!(!audit_text.contains(marker));

    // 未知字段对超管仍返回 404，且同样不记录原始路径片段。
    let (status, body) = delete_field(&env, PLT_SUPER, "super_admin", marker, Some("true")).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "UNKNOWN_PLATFORM_FIELD");
    let (object_id, object_label): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT object_id, object_label FROM operation_log \
         WHERE module = 'platform' AND action = 'platform.config_delete' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(object_id, None);
    assert_eq!(object_label, None);
    env.cleanup().await;
}

#[tokio::test]
async fn plt_e_08_invalid_group_rejected() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, body) = put_platform(
        &env,
        PLT_SUPER,
        "super_admin",
        "unknown-group",
        miniprogram_values(),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let logs = platform_logs(&env).await;
    assert_eq!(logs.last().unwrap().2.as_deref(), Some("INVALID_GROUP"));
    env.cleanup().await;
}

#[tokio::test]
async fn plt_e_09_unknown_field_rejected() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, body) = put_platform(
        &env,
        PLT_SUPER,
        "super_admin",
        "miniprogram",
        json!({ "not_a_field": "value" }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "UNKNOWN_PLATFORM_FIELD");
    env.cleanup().await;
}

#[tokio::test]
async fn plt_e_10_field_group_mismatch_rejected() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, body) = put_platform(
        &env,
        PLT_SUPER,
        "super_admin",
        "share",
        json!({ "wechat_app_secret": APP_SECRET }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "FIELD_GROUP_MISMATCH");
    assert!(fetch_row(&env, "wechat_app_secret").await.is_none());
    env.cleanup().await;
}

#[tokio::test]
async fn plt_e_11_empty_values_rejected() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, body) = put_platform(&env, PLT_SUPER, "super_admin", "share", json!({})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "EMPTY_VALUES");
    env.cleanup().await;
}

/// PLT-E-12 AppID 格式非法 → 整组回滚（同组合法 Secret 也不得落库），失败审计仅含字段名。
#[tokio::test]
async fn plt_e_12_invalid_app_id_rolls_back_whole_group() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, body) = put_platform(
        &env,
        PLT_SUPER,
        "super_admin",
        "miniprogram",
        json!({
            "wechat_app_id": "bad-id",
            "wechat_app_secret": APP_SECRET,
        }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "PLATFORM_FIELD_INVALID");
    assert_eq!(body["field"], "wechat_app_id");
    assert!(fetch_row(&env, "wechat_app_id").await.is_none());
    assert!(fetch_row(&env, "wechat_app_secret").await.is_none());
    let logs = platform_logs(&env).await;
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0].1, 0);
    assert_eq!(logs[0].2.as_deref(), Some("PLATFORM_FIELD_INVALID"));
    let text = format!("{logs:?}");
    assert!(text.contains("wechat_app_secret"));
    assert!(!text.contains(APP_SECRET));
    env.cleanup().await;
}

#[tokio::test]
async fn plt_e_13_invalid_secret_length_rejected() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, body) = put_platform(
        &env,
        PLT_SUPER,
        "super_admin",
        "miniprogram",
        json!({ "wechat_app_secret": "short" }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "PLATFORM_FIELD_INVALID");
    assert_eq!(body["details"]["rule"], "APP_SECRET_LENGTH");
    assert!(!body.to_string().contains("short"));
    env.cleanup().await;
}

#[tokio::test]
async fn plt_e_14_invalid_mch_id_rejected() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, body) = put_platform(
        &env,
        PLT_SUPER,
        "super_admin",
        "pay",
        json!({ "wechat_pay_mch_id": "12345" }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["details"]["rule"], "MCH_ID_FORMAT");
    env.cleanup().await;
}

#[tokio::test]
async fn plt_e_15_invalid_serial_hex_rejected() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, body) = put_platform(
        &env,
        PLT_SUPER,
        "super_admin",
        "pay",
        json!({ "wechat_pay_mch_serial_no": "not-hex-serial" }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["details"]["rule"], "MCH_SERIAL_HEX");
    env.cleanup().await;
}

#[tokio::test]
async fn plt_e_16_invalid_api_v3_key_rejected() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, body) = put_platform(
        &env,
        PLT_SUPER,
        "super_admin",
        "pay",
        json!({ "wechat_pay_api_v3_key": "too-short" }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["details"]["rule"], "API_V3_KEY_LENGTH");
    env.cleanup().await;
}

#[tokio::test]
async fn plt_e_17_invalid_private_key_pem_rejected() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, body) = put_platform(
        &env,
        PLT_SUPER,
        "super_admin",
        "pay",
        json!({ "wechat_pay_private_key": "not-a-pem-secret-material" }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["details"]["rule"], "PRIVATE_KEY_PEM");
    assert!(fetch_row(&env, "wechat_pay_private_key").await.is_none());
    env.cleanup().await;
}

#[tokio::test]
async fn plt_e_18_rsa_1024_private_key_rejected() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, body) = put_platform(
        &env,
        PLT_SUPER,
        "super_admin",
        "pay",
        json!({ "wechat_pay_private_key": PRIVATE_KEY_1024 }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["details"]["rule"], "PRIVATE_KEY_RSA_BITS");
    assert!(fetch_row(&env, "wechat_pay_private_key").await.is_none());
    env.cleanup().await;
}

#[tokio::test]
async fn plt_e_19_malformed_platform_cert_rejected() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, body) = put_platform(
        &env,
        PLT_SUPER,
        "super_admin",
        "pay",
        json!({ "wechat_pay_platform_public_key": "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----" }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["details"]["rule"], "PLATFORM_KEY_PARSE");
    env.cleanup().await;
}

#[tokio::test]
async fn plt_e_20_expired_platform_cert_rejected() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, body) = put_platform(
        &env,
        PLT_SUPER,
        "super_admin",
        "pay",
        json!({ "wechat_pay_platform_public_key": EXPIRED_CERT }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "PLATFORM_CERT_EXPIRED");
    assert!(fetch_row(&env, "wechat_pay_platform_public_key")
        .await
        .is_none());
    env.cleanup().await;
}

#[tokio::test]
async fn plt_e_21_invalid_notify_url_rejected() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    for (url, rule) in [
        ("http://shop.example.com/mp/pay/notify", "NOTIFY_URL_HTTPS"),
        ("https://shop.example.com/", "NOTIFY_URL_PATH"),
        ("https://shop.example.com/mp/../notify", "NOTIFY_URL_PATH"),
    ] {
        let (status, body) = put_platform(
            &env,
            PLT_SUPER,
            "super_admin",
            "pay",
            json!({ "wechat_pay_notify_url": url }),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["details"]["rule"], rule);
    }
    env.cleanup().await;
}

#[tokio::test]
async fn plt_e_22_invalid_share_domain_rejected() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    for bad in [
        "not-a-url",
        "ftp://hopemall.cn",
        "https://hopemall.cn/path",
        "https://hopemall.cn?x=1",
        "https://user:pass@hopemall.cn",
    ] {
        let (status, body) = put_platform(
            &env,
            PLT_SUPER,
            "super_admin",
            "share",
            json!({ "share_link_base": bad }),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "bad={bad} body={body}");
        assert_eq!(body["details"]["rule"], "SHARE_LINK_BASE_FORMAT");
    }
    assert!(fetch_row(&env, "share_link_base").await.is_none());
    env.cleanup().await;
}

// ============================== 专项异常/一致性用例 ==============================

/// 专项：删除需要 confirm=true，否则 400 并记失败审计。
#[tokio::test]
async fn plt_x_delete_requires_confirm_true() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let (status, _) = put_platform(&env, PLT_SUPER, "super_admin", "share", share_values()).await;
    assert_eq!(status, StatusCode::OK);
    for confirm in [None, Some("false")] {
        let (status, body) =
            delete_field(&env, PLT_SUPER, "super_admin", "share_link_base", confirm).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["code"], "CONFIRM_REQUIRED");
        assert!(fetch_row(&env, "share_link_base").await.is_some());
    }
    let logs = platform_logs(&env).await;
    assert_eq!(
        logs.iter()
            .filter(|log| log.2.as_deref() == Some("CONFIRM_REQUIRED"))
            .count(),
        2
    );
    env.cleanup().await;
}

/// 专项：解密失败直接返回 CONFIG_DECRYPT_FAILED，绝不回落 env 或返回空串。
#[tokio::test]
async fn plt_x_decrypt_failure_no_env_fallback() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let mut env_vars = HashMap::new();
    env_vars.insert(
        "WECHAT_APP_SECRET".to_string(),
        "env-secret-must-not-leak".to_string(),
    );
    let provider = PlatformConfigProvider::new_with_env(env.pool.clone(), [7u8; 32], env_vars);
    provider.reload().await.unwrap();
    let router = custom_router(&env, provider.clone()).await;

    sqlx::query(
        "INSERT INTO platform_config (field, group_code, cipher_text, metadata, version, updated_by_name) \
         VALUES ('wechat_app_secret', 'miniprogram', 'v1:00112233445566778899aabb:deadbeef', '{}'::jsonb, 1, 'tamper')",
    )
    .execute(&env.pool)
    .await
    .unwrap();

    let (status, body) = request_on(
        &env,
        &router,
        Method::GET,
        "/admin/settings/platform",
        Some((PLT_SUPER, "super_admin")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["code"], "PLATFORM_SECRET_DECRYPT_FAILED");
    let text = body.to_string();
    assert!(!text.contains("env-secret-must-not-leak"));
    assert!(!text.contains("missing"));

    let err = provider.resolve_value("wechat_app_secret").unwrap_err();
    assert_eq!(err.code, "PLATFORM_SECRET_DECRYPT_FAILED");

    let (status, report) = request_on(
        &env,
        &router,
        Method::POST,
        "/admin/settings/platform/self-check",
        Some((PLT_SUPER, "super_admin")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{report}");
    assert_eq!(report["code"], "PLATFORM_SECRET_DECRYPT_FAILED");
    env.cleanup().await;
}

/// 专项 D-PLT-01：预支付遇库内损坏密文返回 PLATFORM_SECRET_DECRYPT_FAILED，
/// 不得被 is_configured() 吞成 WECHAT_PAY_NOT_CONFIGURED，也不回落 env、不外发。
#[tokio::test]
async fn plt_x_prepay_decrypt_failure_propagates_error_code() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    // 真实链路准备待支付订单（登录 → 地址 → 商品与库存 → 下单）。
    let (token, _user_id) = mp_login_user(&env, "plt-dplt01", "13800000961").await;
    let root = create_category(&env, "平台支付根类", None).await;
    let leaf = create_category(&env, "平台支付叶类", Some(root)).await;
    let (_product_id, sku_id) = create_publishable_product(
        &env,
        "平台支付测试商品",
        "SPU-DPLT-01",
        leaf,
        "SKU-DPLT-01",
        100,
    )
    .await;
    seed_inventory(&env, sku_id, 5).await;
    let (status, address) = mp_authed(
        &env,
        Method::POST,
        "/mp/addresses",
        &token,
        Some(json!({
            "receiver": "林小满",
            "phone": "13800000961",
            "province": "浙江省",
            "city": "杭州市",
            "district": "西湖区",
            "detail": "文三路 90 号 3 幢 502",
            "is_default": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create address failed: {address}");
    let address_id = address["id"].as_i64().unwrap();
    let (status, order) = mp_authed(
        &env,
        Method::POST,
        "/mp/orders",
        &token,
        Some(json!({
            "sku_id": sku_id,
            "qty": 1,
            "address_id": address_id,
            "nonce": unique_nonce(),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "submit order failed: {order}");
    let order_id = order["id"].as_i64().unwrap();

    // 运行时提供者带合法 env 兜底；先保存合法支付组，再篡改库内 APIv3 密文。
    let mut env_vars = HashMap::new();
    env_vars.insert("WECHAT_APP_ID".to_string(), APP_ID.to_string());
    env_vars.insert("WECHAT_APP_SECRET".to_string(), APP_SECRET.to_string());
    env_vars.insert("WECHAT_PAY_MCH_ID".to_string(), MCH_ID.to_string());
    env_vars.insert("WECHAT_PAY_MCH_SERIAL_NO".to_string(), SERIAL.to_string());
    env_vars.insert(
        "WECHAT_PAY_PRIVATE_KEY".to_string(),
        PRIVATE_KEY_2048.to_string(),
    );
    env_vars.insert("WECHAT_PAY_API_V3_KEY".to_string(), API_V3_KEY.to_string());
    env_vars.insert(
        "WECHAT_PAY_PLATFORM_PUBLIC_KEY".to_string(),
        VALID_CERT.to_string(),
    );
    env_vars.insert("WECHAT_PAY_NOTIFY_URL".to_string(), NOTIFY_URL.to_string());
    env_vars.insert("SHARE_LINK_BASE".to_string(), SHARE_BASE.to_string());
    let provider = PlatformConfigProvider::new_with_env(env.pool.clone(), [11u8; 32], env_vars);
    provider.reload().await.unwrap();
    // 与 TestEnv 下单一致的固定时钟 + 真实支付适配器（经运行时提供者读取支付配置）。
    let order_service = Arc::new(OrderService::new(OrderServiceDeps {
        pool: env.pool.clone(),
        operation_log: Arc::new(SqlOperationLogGateway::new(env.pool.clone())),
        clock: env.clock.clone(),
        inventory_service: env.inventory_service.clone(),
        marketing_internal: None,
        payment: Arc::new(RealWechatPayGateway::with_provider(provider.clone())),
        marketing: env.marketing.clone(),
        commission: env.commission.clone(),
        distributor: env.distributor.clone(),
        alert: env.order_alert.clone(),
    }));
    let platform = Arc::new(PlatformSettingsService::new_with_provider(Arc::new(
        provider.clone(),
    )));
    let router = build_router(
        AppState::new_with_services_and_platform(
            env.service.clone(),
            env.inventory_service.clone(),
            env.asset_service.clone(),
            platform,
        )
        .with_order_service(order_service),
    );

    let (status, body) = request_on(
        &env,
        &router,
        Method::PUT,
        "/admin/settings/platform",
        Some((PLT_SUPER, "super_admin")),
        Some(json!({ "group": "pay", "values": pay_values() })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["self_check"]["overall"], "pass", "{body}");

    sqlx::query(
        "UPDATE platform_config SET cipher_text = 'v1:00112233445566778899aabb:deadbeef' \
         WHERE field = 'wechat_pay_api_v3_key'",
    )
    .execute(&env.pool)
    .await
    .unwrap();

    // GET 重载并安装损坏快照（自身返回 503），随后预支付必须返回明确解密失败码。
    let (status, body) = request_on(
        &env,
        &router,
        Method::GET,
        "/admin/settings/platform",
        Some((PLT_SUPER, "super_admin")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["code"], "PLATFORM_SECRET_DECRYPT_FAILED");

    let (status, body) = mp_authed_on(
        &router,
        Method::POST,
        &format!("/mp/orders/{order_id}/pay"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["code"], "PLATFORM_SECRET_DECRYPT_FAILED", "{body}");
    let text = body.to_string();
    assert!(!text.contains(API_V3_KEY));
    assert!(!text.contains("WECHAT_PAY_NOT_CONFIGURED"));
    env.cleanup().await;
}

/// 专项：提交前切换校验失败 → 整组回滚数据库事务、保留旧运行时值、记失败审计。
#[tokio::test]
async fn plt_x_switch_failure_rolls_back_and_preserves_old_runtime_value() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let provider =
        PlatformConfigProvider::new_with_env(env.pool.clone(), [8u8; 32], HashMap::new());
    provider.reload().await.unwrap();
    let service = PlatformSettingsService::new_with_provider(Arc::new(provider.clone()));

    // 先成功保存旧 Secret。
    service
        .update_group(
            &super_principal(),
            shop_domain::platform::PlatformUpdateRequest {
                group: "miniprogram".to_string(),
                values: [("wechat_app_secret".to_string(), APP_SECRET.to_string())]
                    .into_iter()
                    .collect(),
            },
            &request_meta(),
        )
        .await
        .unwrap();
    assert_eq!(
        provider
            .resolve_value("wechat_app_secret")
            .unwrap()
            .as_deref(),
        Some(APP_SECRET)
    );
    let old_row = fetch_row(&env, "wechat_app_secret").await.unwrap();

    // 制造一行损坏密文，使事务提交前全量解密校验失败。
    sqlx::query(
        "INSERT INTO platform_config (field, group_code, cipher_text, metadata, version, updated_by_name) \
         VALUES ('wechat_pay_api_v3_key', 'pay', 'v1:zz:zz', '{}'::jsonb, 1, 'tamper')",
    )
    .execute(&env.pool)
    .await
    .unwrap();

    let err = service
        .update_group(
            &super_principal(),
            shop_domain::platform::PlatformUpdateRequest {
                group: "miniprogram".to_string(),
                values: [
                    ("wechat_app_id".to_string(), APP_ID.to_string()),
                    (
                        "wechat_app_secret".to_string(),
                        "new-secret-should-rollback".to_string(),
                    ),
                ]
                .into_iter()
                .collect(),
            },
            &request_meta(),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, "PLATFORM_SECRET_DECRYPT_FAILED");

    // 整组回滚：app_id 未写入，secret 密文与版本保持旧值。
    assert!(fetch_row(&env, "wechat_app_id").await.is_none());
    let new_row = fetch_row(&env, "wechat_app_secret").await.unwrap();
    assert_eq!(new_row.0, old_row.0);
    assert_eq!(new_row.1, old_row.1);
    // 运行时仍保留旧快照值，未切换到新值。
    assert_eq!(
        provider
            .resolve_value("wechat_app_secret")
            .unwrap()
            .as_deref(),
        Some(APP_SECRET)
    );
    let logs = platform_logs(&env).await;
    let failed = logs.last().unwrap();
    assert_eq!(failed.1, 0);
    assert_eq!(failed.2.as_deref(), Some("PLATFORM_SECRET_DECRYPT_FAILED"));
    let text = format!("{logs:?}");
    assert!(!text.contains("new-secret-should-rollback"));
    env.cleanup().await;
}

/// 专项：迁移 down 可逆（删除权限种子与配置表），重新 up 恢复。
#[tokio::test]
async fn plt_x_migration_down_is_reversible() {
    let Some(env) = TestEnv::new().await else {
        return;
    };
    let down =
        include_str!("../../../migrations/20261227200000_create_platform_config_module.down.sql");
    let up =
        include_str!("../../../migrations/20261227200000_create_platform_config_module.up.sql");
    sqlx::raw_sql(down)
        .execute(&env.pool)
        .await
        .expect("run down migration");
    let table: Option<String> = sqlx::query_scalar("SELECT to_regclass('platform_config')::text")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert!(table.is_none(), "platform_config should be dropped");
    let perm_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM permission WHERE code = 'platform:read'")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(perm_count, 0, "platform:read should be removed by down");

    sqlx::raw_sql(up)
        .execute(&env.pool)
        .await
        .expect("run up migration");
    let table: Option<String> = sqlx::query_scalar("SELECT to_regclass('platform_config')::text")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert!(table.is_some(), "platform_config should be recreated");
    let perm_type: String =
        sqlx::query_scalar("SELECT type FROM permission WHERE code = 'platform:read'")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(perm_type, "menu");
    env.cleanup().await;
}

/// 专项：生产环境连库后补校验，env 与库都缺时启动失败并列出字段名。
#[tokio::test]
async fn plt_x_production_missing_env_and_db_fails_startup() {
    let base_url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .ok();
    let Some(base_url) = base_url.filter(|url| !url.trim().is_empty()) else {
        return;
    };
    let admin_pool = sqlx::PgPool::connect(&base_url)
        .await
        .expect("connect base database");
    let db_name = format!(
        "plt_startup_{}_{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    );
    sqlx::query(&format!("CREATE DATABASE \"{db_name}\""))
        .execute(&admin_pool)
        .await
        .expect("create temp database");

    // 构造临时库连接串（替换路径部分）。
    let (without_query, query) = match base_url.split_once('?') {
        Some((left, right)) => (left.to_string(), Some(right.to_string())),
        None => (base_url.clone(), None),
    };
    let scheme_end = without_query.find("://").map(|idx| idx + 3).unwrap_or(0);
    let slash = without_query[scheme_end..]
        .rfind('/')
        .map(|idx| scheme_end + idx);
    let database_url = match slash {
        Some(idx) => {
            let mut url = format!("{}/{db_name}", &without_query[..idx]);
            if let Some(query) = &query {
                url.push('?');
                url.push_str(query);
            }
            url
        }
        None => format!("{without_query}/{db_name}"),
    };
    let temp_pool = sqlx::PgPool::connect(&database_url)
        .await
        .expect("connect temp database");
    let migrations_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("migrations");
    let mut files: Vec<_> = std::fs::read_dir(&migrations_dir)
        .expect("read migrations dir")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .map(|name| name.ends_with(".up.sql"))
                .unwrap_or(false)
        })
        .collect();
    files.sort();
    for file in files {
        let sql = std::fs::read_to_string(&file).expect("read migration");
        sqlx::raw_sql(&sql)
            .execute(&temp_pool)
            .await
            .unwrap_or_else(|err| panic!("apply migration {}: {err}", file.display()));
    }
    temp_pool.close().await;

    let envs = vec![
        ("APP_ENV", "production".to_string()),
        ("DATABASE_URL", database_url.clone()),
        ("CONFIG_ENCRYPTION_KEY", "cd".repeat(32)),
        ("PHONE_ENCRYPTION_KEY", "ab".repeat(32)),
        (
            "SERVICE_API_TOKEN",
            "prod-service-token-0123456789".to_string(),
        ),
        (
            "ANALYTICS_EXPORT_SIGNING_SECRET",
            "prod-analytics-signing-secret-0123456789".to_string(),
        ),
        (
            "OSS_ENDPOINT",
            "https://oss-cn-hangzhou.aliyuncs.com".to_string(),
        ),
        ("OSS_BUCKET", "hope-assets-prod".to_string()),
        ("OSS_ACCESS_KEY_ID", "LTAI5tProdKeyId012345".to_string()),
        (
            "OSS_ACCESS_KEY_SECRET",
            "prod-oss-access-key-secret-012345".to_string(),
        ),
        (
            "REDIS_URL",
            "redis://:redis-pass@127.0.0.1:6379/0".to_string(),
        ),
    ];
    let mut command = Command::new(env!("CARGO_BIN_EXE_shop-api"));
    command.env_clear().current_dir(std::env::temp_dir());
    for (name, value) in &envs {
        command.env(name, value);
    }
    let output = command.output().expect("spawn shop-api");
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    assert!(!output.status.success(), "startup must fail: {stderr}");
    assert!(
        stderr.contains("生产环境启动配置校验失败（连库后"),
        "stderr: {stderr}"
    );
    for name in [
        "WECHAT_APP_ID",
        "WECHAT_APP_SECRET",
        "WECHAT_PAY_MCH_ID",
        "WECHAT_PAY_MCH_SERIAL_NO",
        "WECHAT_PAY_PRIVATE_KEY",
        "WECHAT_PAY_API_V3_KEY",
        "WECHAT_PAY_PLATFORM_PUBLIC_KEY",
        "WECHAT_PAY_NOTIFY_URL",
        "SHARE_LINK_BASE",
    ] {
        assert!(stderr.contains(name), "missing {name} in stderr: {stderr}");
    }
    assert!(
        !stderr.contains("DATABASE_URL"),
        "only platform fields: {stderr}"
    );
    assert!(
        !stderr.contains("CONFIG_ENCRYPTION_KEY"),
        "only platform fields: {stderr}"
    );

    sqlx::query(
        "SELECT pg_terminate_backend(pid) FROM pg_stat_activity \
         WHERE datname = $1 AND pid <> pg_backend_pid()",
    )
    .bind(&db_name)
    .execute(&admin_pool)
    .await
    .ok();
    sqlx::query(&format!("DROP DATABASE IF EXISTS \"{db_name}\""))
        .execute(&admin_pool)
        .await
        .expect("drop temp database");
    admin_pool.close().await;
}
