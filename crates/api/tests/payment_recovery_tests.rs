//! 线上支付回调与主动查单 / 补单修复回归测试（PAY-INC-20261228）。

mod common;

use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::response::Response;
use axum::Router;
use chrono::Utc;
use common::*;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use shop_api::{build_router, AppState};
use shop_domain::order::*;
use shop_domain::product::AppError;
use shop_infra::db::{create_pool, DbConfig};
use shop_infra::order::{
    MockWechatPayGateway, OrderService, OrderServiceDeps, RealWechatPayGateway,
};
use shop_infra::platform::{dev_config_key, PlatformConfigProvider, PlatformSettingsService};
use shop_infra::settings::SqlOperationLogGateway;
use sqlx::PgPool;
use tower::ServiceExt;

// ---------------- 测试夹具（公开测试密钥，非生产凭据） ----------------

const MOCK_APP_ID: &str = "wxmockappid000001";
const MOCK_MCH_ID: &str = "1900000109";
const MOCK_API_V3_KEY: &str = "0123456789abcdef0123456789abcdef";

const MERCHANT_PRIVATE_KEY: &str = r#"-----BEGIN PRIVATE KEY-----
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
-----END PRIVATE KEY-----"#;

const SPKI_PEM: &str = r#"-----BEGIN PUBLIC KEY-----
MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEA2vazgPXZe7XYRckSfkDT
GPfykamRWZkhxGmR1GPGlMwo9TW1ec7Jkm/AlUPEQDD777mKjmi8KYHX/NVtD4oL
GPL5sY/YLukzRbtJXpNn7YczSLSuvCWMDyLcCJdKx7+Qxiu2EFVb17apdb8uHWjg
9fJXsJaJcrfeQDnRpXeqKRVF/zVKNyw57rNRr+vqvIQnvtMAr/KVxJQoAiaPyOf6
HrUsD7C0WxIjR7AzWkJiVEVCxDnpBMYKf6Nerjbqa4MxYjsd6+aGMHVrlMAQgosX
0Wd6sNcxSbfwpDu1oKrw+xsbTKIsNTLsw5vDpTvcHoCa574AIbq42LwcvKYxJCrC
XQIDAQAB
-----END PUBLIC KEY-----"#;

const PKCS1_PEM: &str = r#"-----BEGIN RSA PUBLIC KEY-----
MIIBCgKCAQEA2vazgPXZe7XYRckSfkDTGPfykamRWZkhxGmR1GPGlMwo9TW1ec7J
km/AlUPEQDD777mKjmi8KYHX/NVtD4oLGPL5sY/YLukzRbtJXpNn7YczSLSuvCWM
DyLcCJdKx7+Qxiu2EFVb17apdb8uHWjg9fJXsJaJcrfeQDnRpXeqKRVF/zVKNyw5
7rNRr+vqvIQnvtMAr/KVxJQoAiaPyOf6HrUsD7C0WxIjR7AzWkJiVEVCxDnpBMYK
f6Nerjbqa4MxYjsd6+aGMHVrlMAQgosX0Wd6sNcxSbfwpDu1oKrw+xsbTKIsNTLs
w5vDpTvcHoCa574AIbq42LwcvKYxJCrCXQIDAQAB
-----END RSA PUBLIC KEY-----"#;

const CERT_PEM: &str = r#"-----BEGIN CERTIFICATE-----
MIIC7zCCAdegAwIBAgIQGis8TV5vcIGSo7TF1uf4CTANBgkqhkiG9w0BAQsFADAi
MSAwHgYDVQQDDBd3ZWNoYXRwYXktdGVzdC1wbGF0Zm9ybTAeFw0yNjAxMDEwMDAw
MDBaFw0zNjAxMDEwMDAwMDBaMCIxIDAeBgNVBAMMF3dlY2hhdHBheS10ZXN0LXBs
YXRmb3JtMIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEA2vazgPXZe7XY
RckSfkDTGPfykamRWZkhxGmR1GPGlMwo9TW1ec7Jkm/AlUPEQDD777mKjmi8KYHX
/NVtD4oLGPL5sY/YLukzRbtJXpNn7YczSLSuvCWMDyLcCJdKx7+Qxiu2EFVb17ap
db8uHWjg9fJXsJaJcrfeQDnRpXeqKRVF/zVKNyw57rNRr+vqvIQnvtMAr/KVxJQo
AiaPyOf6HrUsD7C0WxIjR7AzWkJiVEVCxDnpBMYKf6Nerjbqa4MxYjsd6+aGMHVr
lMAQgosX0Wd6sNcxSbfwpDu1oKrw+xsbTKIsNTLsw5vDpTvcHoCa574AIbq42Lwc
vKYxJCrCXQIDAQABoyEwHzAdBgNVHQ4EFgQU7AdVi2jsOdKhcPMR0weOEt70wYcw
DQYJKoZIhvcNAQELBQADggEBAI+6rPyKI5eecMtgzufoSB9b5c/k+DEO+78MNlJ0
Amb1MdIkiT41kHOEWm3R2TIk60RJZemkJcSp/4TIKbe34msjQSHndCtkBOswbLNS
UVV7NjwcyX4S6Oynu5T3dOkwEdQCdFQwx5pwSN2hNwQEQ3o0EjuiHD8OVPpy1uC7
xXO6Qdz33CBvD6/FV/QGULF8EA4nGw2YyiQOp4KJ6CigGYTgV06vHnKdklxX5/jw
tLOXssJy5Kw5XKtbba36EgYvhpu6ng7ieQ+Z9Sq0mNOLfen89VEIBMYgVFeH3BHn
Fl2LZW67/WZ8h1QYolH81jKSt3Pq9w9oBxXTMinZieEHMl8=
-----END CERTIFICATE-----"#;

const EC_CERT: &str = r#"-----BEGIN CERTIFICATE-----
MIIBgzCCASmgAwIBAgIUM2m0Wyn6dvogdTgoKP/zYoE3qZswCgYIKoZIzj0EAwIw
FzEVMBMGA1UEAwwMZWMtdGVzdC1jZXJ0MB4XDTI2MTIyODA4Mzg1M1oXDTM2MTIy
NTA4Mzg1M1owFzEVMBMGA1UEAwwMZWMtdGVzdC1jZXJ0MFkwEwYHKoZIzj0CAQYI
KoZIzj0DAQcDQgAE0ck6VBIco/ELlRcaE8xoWcaFMJBbtDSebqPwEsJJRTvBqrZr
nZ8d0W8rwDFOr+JNQ6KTg0XPvvPbV6qcScmwvKNTMFEwHQYDVR0OBBYEFPKhTb0y
Vx+44TcM8RXH2W11Os0FMB8GA1UdIwQYMBaAFPKhTb0yVx+44TcM8RXH2W11Os0F
MA8GA1UdEwEB/wQFMAMBAf8wCgYIKoZIzj0EAwIDSAAwRQIgIdGeHJw41ho/OQ4k
kvdcNbXTL/JHHGbq/7rphoQCcDcCIQDBP/jAc0dsUZT05PcD8tQCVnqWDqL8PAeh
CArkX1ZRqQ==
-----END CERTIFICATE-----"#;

const EC_PUBLIC_KEY: &str = r#"-----BEGIN PUBLIC KEY-----
MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEQW2WLB/X0qcrftv93iUh+Fss1P+I
Mr2Xg52dT0d002mjMgGbKAzxjUAZBbnZ5bHrkbFT//ISrVL5+w/ro+Yh8g==
-----END PUBLIC KEY-----"#;

// ---------------- 通用辅助 ----------------

static PHONE_SEQ: AtomicUsize = AtomicUsize::new(0);
static SEQ: AtomicUsize = AtomicUsize::new(1);

fn uniq(prefix: &str) -> String {
    format!("{prefix}{}", SEQ.fetch_add(1, Ordering::SeqCst))
}

fn next_phone() -> String {
    let n = PHONE_SEQ.fetch_add(1, Ordering::SeqCst) % 100000;
    format!("139{:08}", 10000000 + n)
}

async fn setup_product(env: &TestEnv, price_cents: i32, stock: i32) -> i64 {
    let root = create_category(env, &uniq("支付根类"), None).await;
    let leaf = create_category(env, &uniq("支付叶类"), Some(root)).await;
    let (_pid, sku_id) = create_publishable_product(
        env,
        &uniq("支付商品"),
        &uniq("SPU-"),
        leaf,
        &uniq("SKU-"),
        price_cents,
    )
    .await;
    if stock > 0 {
        seed_inventory(env, sku_id, stock).await;
    }
    sku_id
}

async fn user_with_address(env: &TestEnv, tag: &str) -> (String, i64, i64) {
    let phone = next_phone();
    let (token, user_id) = mp_login_user(env, &uniq(&format!("openid-{tag}-")), &phone).await;
    let (status, body) = mp_authed(
        env,
        Method::POST,
        "/mp/addresses",
        &token,
        Some(json!({
            "receiver": "测试收货人",
            "phone": phone,
            "province": "浙江省",
            "city": "杭州市",
            "district": "西湖区",
            "detail": "文三路 90 号 3 幢 502",
            "is_default": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create address failed: {body}");
    (token, user_id, body["id"].as_i64().unwrap())
}

async fn create_order(env: &TestEnv, token: &str, sku_id: i64, qty: i32, address_id: i64) -> Value {
    let (status, body) = mp_authed(
        env,
        Method::POST,
        "/mp/orders",
        token,
        Some(json!({
            "sku_id": sku_id,
            "qty": qty,
            "address_id": address_id,
            "nonce": uniq("nonce-"),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create order failed: {body}");
    body
}

async fn send_raw_to(
    router: &Router,
    method: Method,
    uri: &str,
    headers: &[(String, String)],
    raw_body: &[u8],
) -> (StatusCode, Value, String, axum::http::HeaderMap) {
    let mut builder = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    let req = builder
        .header("content-type", "application/json")
        .body(Body::from(raw_body.to_vec()))
        .unwrap();
    let response: Response = router.clone().oneshot(req).await.unwrap();
    let status = response.status();
    let resp_headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8_lossy(&bytes).to_string();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|_| json!(text))
    };
    (status, value, text, resp_headers)
}

async fn put_platform_key(router: &Router, token: &str, pem: &str) -> (StatusCode, Value, String) {
    let (status, body, text, _) = send_raw_to(
        router,
        Method::PUT,
        "/admin/settings/platform",
        &[
            ("authorization".into(), format!("Bearer {token}")),
            ("content-type".into(), "application/json".into()),
        ],
        json!({
            "group": "pay",
            "values": { "wechat_pay_platform_public_key": pem }
        })
        .to_string()
        .as_bytes(),
    )
    .await;
    (status, body, text)
}

async fn post_notify(
    router: &Router,
    event: &PaymentNotifyEvent,
    gw: &MockWechatPayGateway,
) -> (StatusCode, Value, String, String) {
    let (headers, body) = gw.notification_request(event);
    let raw_headers: Vec<(String, String)> = headers.clone();
    let (status, value, text, _) = send_raw_to(
        router,
        Method::POST,
        "/mp/payments/wechat/notify",
        &raw_headers,
        body.as_bytes(),
    )
    .await;
    (status, value, text, body)
}

fn success_event(order_no: &str, amount_cents: i32, txn: &str) -> PaymentNotifyEvent {
    PaymentNotifyEvent {
        transaction_id: txn.to_string(),
        out_trade_no: order_no.to_string(),
        amount_cents,
        trade_state: "SUCCESS".to_string(),
        success_time: Some("2026-12-28T08:00:00+08:00".to_string()),
        app_id: None,
        mch_id: None,
    }
}

async fn order_status_of(pool: &PgPool, order_id: i64) -> String {
    sqlx::query_scalar("SELECT status FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn payment_rows(pool: &PgPool, order_id: i64) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM payment WHERE order_id = $1")
        .bind(order_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn deduct_ledger_count(pool: &PgPool, sku_id: i64, order_no: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_ledger WHERE sku_id = $1 AND biz_type = 'deduct' AND doc_no = $2",
    )
    .bind(sku_id)
    .bind(order_no)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn order_deps(env: &TestEnv, payment: Arc<dyn PaymentGateway>) -> OrderServiceDeps {
    OrderServiceDeps {
        pool: env.pool.clone(),
        operation_log: Arc::new(SqlOperationLogGateway::new(env.pool.clone())),
        clock: env.clock.clone(),
        inventory_service: env.inventory_service.clone(),
        marketing_internal: None,
        payment,
        marketing: env.marketing.clone(),
        commission: env.commission.clone(),
        distributor: env.distributor.clone(),
        alert: env.order_alert.clone(),
    }
}

fn custom_order_service(env: &TestEnv, payment: Arc<dyn PaymentGateway>) -> Arc<OrderService> {
    Arc::new(OrderService::new(order_deps(env, payment)))
}

fn router_with_parts(
    env: &TestEnv,
    order: Arc<OrderService>,
    platform: Option<Arc<PlatformSettingsService>>,
) -> Router {
    let mut state = AppState::new_with_services(
        env.service.clone(),
        env.inventory_service.clone(),
        env.asset_service.clone(),
    )
    .with_service_token(Some(SERVICE_TOKEN.to_string()))
    .with_user_service(env.users.clone())
    .with_order_service(order)
    .with_distribution_service(env.distribution.clone())
    .with_decoration_service(env.decoration.clone())
    .with_marketing_service(env.marketing_service.clone())
    .with_analytics_service(env.analytics.clone());
    if let Some(platform) = platform {
        state = state.with_platform_service(platform);
    }
    build_router(state)
}

// ---------------- 1. 三种公钥格式：保存 + 自检 + 真实网关回调 ----------------

#[tokio::test]
async fn pay_key_three_formats_save_selfcheck_and_real_callback() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let sku_id = setup_product(&env, 2, 20).await;
    let (token, _user_id, address_id) = user_with_address(&env, "pk3").await;
    let super_token = env.auth_token(510, "super_admin").await;

    let provider = PlatformConfigProvider::new_with_env(
        env.pool.clone(),
        dev_config_key(),
        HashMap::from([
            ("WECHAT_APP_ID".to_string(), MOCK_APP_ID.to_string()),
            ("WECHAT_PAY_MCH_ID".to_string(), MOCK_MCH_ID.to_string()),
            (
                "WECHAT_PAY_MCH_SERIAL_NO".to_string(),
                "1A2B3C4D5E6F7081".to_string(),
            ),
            (
                "WECHAT_PAY_PRIVATE_KEY".to_string(),
                MERCHANT_PRIVATE_KEY.to_string(),
            ),
            (
                "WECHAT_PAY_API_V3_KEY".to_string(),
                MOCK_API_V3_KEY.to_string(),
            ),
            (
                "WECHAT_PAY_NOTIFY_URL".to_string(),
                "https://shop.example.com/mp/payments/wechat/notify".to_string(),
            ),
        ]),
    );
    provider.reload().await.unwrap();
    let platform_svc = Arc::new(PlatformSettingsService::new_with_provider(Arc::new(
        provider.clone(),
    )));
    let real_gw = RealWechatPayGateway::with_provider(provider.clone());
    let router = router_with_parts(
        &env,
        custom_order_service(&env, Arc::new(real_gw)),
        Some(platform_svc),
    );

    for (label, pem, expected_pem_type) in [
        ("spki", SPKI_PEM, "public_key"),
        ("pkcs1", PKCS1_PEM, "public_key"),
        ("certificate", CERT_PEM, "certificate"),
    ] {
        let (status, body, text) = put_platform_key(&router, &super_token, pem).await;
        assert_eq!(status, StatusCode::OK, "{label} save failed: {text}");
        assert_eq!(body["saved"], true, "{label} response: {text}");

        let (sc_status, sc_body, _, _) = send_raw_to(
            &router,
            Method::POST,
            "/admin/settings/platform/self-check",
            &[("authorization".into(), format!("Bearer {super_token}"))],
            b"",
        )
        .await;
        assert_eq!(sc_status, StatusCode::OK, "{label} self-check: {sc_body}");
        let items = sc_body["items"].as_array().unwrap();
        for code in ["PLATFORM_KEY_PARSE", "PLATFORM_CERT_EXPIRY"] {
            let item = items
                .iter()
                .find(|i| i["code"] == code)
                .unwrap_or_else(|| panic!("{code} item present in {sc_body}"));
            assert_eq!(item["status"], "pass", "{label} {code}: {item}");
        }

        let (_, settings, _, _) = send_raw_to(
            &router,
            Method::GET,
            "/admin/settings/platform",
            &[("authorization".into(), format!("Bearer {super_token}"))],
            b"",
        )
        .await;
        let mut found_field = None;
        for g in settings["groups"].as_array().unwrap() {
            for f in g["fields"].as_array().unwrap() {
                if f["field"] == "wechat_pay_platform_public_key" {
                    found_field = Some(f.clone());
                }
            }
        }
        let field_view = found_field.expect("platform key field present");
        assert_eq!(field_view["masked"], "");
        assert_eq!(field_view["metadata"]["pem_type"], expected_pem_type);
        assert!(!settings.to_string().contains("BEGIN RSA PUBLIC KEY"));
        assert!(!settings.to_string().contains("BEGIN CERTIFICATE"));

        // 订单金额 2 分（0.02 元），复刻线上事故金额；真实 RealWechatPayGateway 验签。
        let order = create_order(&env, &token, sku_id, 1, address_id).await;
        let order_id = order["id"].as_i64().unwrap();
        let order_no = order["order_no"].as_str().unwrap().to_string();
        assert_eq!(order["pay_amount"].as_i64().unwrap(), 2);
        let event = success_event(&order_no, 2, &uniq(&format!("wx-real-{label}-")));
        let (n_status, n_body, n_text, _) =
            post_notify(&router, &event, &env.payment_gateway).await;
        assert_eq!(
            n_status,
            StatusCode::OK,
            "{label} real gateway notify failed: {n_text}"
        );
        assert_eq!(n_body["code"], "SUCCESS", "{n_text}");
        assert_eq!(n_body["result"], "success", "{n_text}");
        assert_eq!(order_status_of(&env.pool, order_id).await, "paid");
        assert_eq!(payment_rows(&env.pool, order_id).await, 1);

        let (r_status, r_body, _, _) = post_notify(&router, &event, &env.payment_gateway).await;
        assert_eq!(r_status, StatusCode::OK);
        assert_eq!(r_body["result"], "idempotent_success");
        assert_eq!(payment_rows(&env.pool, order_id).await, 1);
    }

    env.cleanup().await;
}

// ---------------- 2. 非法证书保存报错 + 自检明确失败 ----------------

#[tokio::test]
async fn pay_invalid_cert_rejected_on_save_and_self_check_clear_fail() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let super_token = env.auth_token(511, "super_admin").await;
    let provider =
        PlatformConfigProvider::new_with_env(env.pool.clone(), dev_config_key(), HashMap::new());
    provider.reload().await.unwrap();
    let platform_svc = Arc::new(PlatformSettingsService::new_with_provider(Arc::new(
        provider,
    )));
    let router = router_with_parts(&env, env.order.clone(), Some(platform_svc));

    for bad in [
        "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----".to_string(),
        EC_CERT.to_string(),
        EC_PUBLIC_KEY.to_string(),
        "-----BEGIN RSA PUBLIC KEY-----\nAAAA\n-----END RSA PUBLIC KEY-----".to_string(),
        "garbage-not-pem".to_string(),
    ] {
        let (status, body, _) = put_platform_key(&router, &super_token, &bad).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "bad input must fail 400: {body}"
        );
        assert_eq!(body["code"], "PLATFORM_FIELD_INVALID", "{body}");
        assert_eq!(body["details"]["rule"], "PLATFORM_KEY_PARSE", "{body}");
        assert_eq!(body["field"], "wechat_pay_platform_public_key");
        let msg = body["message"].as_str().unwrap_or_default();
        assert!(!msg.is_empty(), "error message must be explicit");
        assert!(!body.to_string().contains("BEGIN CERTIFICATE-----\nAAAA"));
    }

    let saved_rows: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM platform_config WHERE field = 'wechat_pay_platform_public_key'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(saved_rows, 0, "invalid keys must never be persisted");

    // 自检对 env 兜底来源中的坏证书也给出明确 fail（不等到回调才 500）。
    let env_provider = PlatformConfigProvider::new_with_env(
        env.pool.clone(),
        dev_config_key(),
        HashMap::from([(
            "WECHAT_PAY_PLATFORM_PUBLIC_KEY".to_string(),
            "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----".to_string(),
        )]),
    );
    env_provider.reload().await.unwrap();
    let env_svc = PlatformSettingsService::new_with_provider(Arc::new(env_provider));
    let report = env_svc.run_self_check().await.unwrap();
    let item = report
        .items
        .iter()
        .find(|i| i.code == "PLATFORM_KEY_PARSE")
        .unwrap();
    assert_eq!(item.status, "fail", "{item:?}");
    assert!(
        item.message.len() > 10,
        "self-check failure message must be specific: {}",
        item.message
    );
    assert!(
        !item.message.contains("AAAA"),
        "must not echo PEM body: {}",
        item.message
    );

    env.cleanup().await;
}

// ---------------- 3. 回调异常不 500、脱敏、可重试且幂等 ----------------

#[tokio::test]
async fn notify_db_error_never_500_and_retry_is_idempotent() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let sku_id = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = user_with_address(&env, "notify-db").await;
    let order = create_order(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();
    let amount = order["pay_amount"].as_i64().unwrap() as i32;

    sqlx::raw_sql(
        r#"CREATE OR REPLACE FUNCTION fail_payment_insert_pr() RETURNS trigger AS $$
           BEGIN RAISE EXCEPTION 'injected_payment_db_secret_failure'; END $$ LANGUAGE plpgsql;"#,
    )
    .execute(&env.pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TRIGGER trg_fail_payment_insert_pr BEFORE INSERT ON payment \
         FOR EACH ROW EXECUTE FUNCTION fail_payment_insert_pr()",
    )
    .execute(&env.pool)
    .await
    .unwrap();

    let event = success_event(&order_no, amount, "wx-db-fail-txn-0001");
    let (s1, b1, text1, raw_notify_body) =
        post_notify(&env.router, &event, &env.payment_gateway).await;
    assert_ne!(s1, StatusCode::INTERNAL_SERVER_ERROR, "{text1}");
    assert_eq!(s1, StatusCode::SERVICE_UNAVAILABLE, "{text1}");
    assert_eq!(b1["result"], "fail", "{text1}");
    assert_eq!(b1["retryable"], true, "{text1}");
    assert!(b1["code"].as_str().map(|s| !s.is_empty()).unwrap_or(false));
    assert!(
        !text1.contains("injected_payment_db_secret_failure"),
        "{text1}"
    );
    assert!(
        !text1.contains("ciphertext") && !text1.contains("signature"),
        "{text1}"
    );
    assert!(!text1.contains(&raw_notify_body[..40.min(raw_notify_body.len())]));
    assert_eq!(order_status_of(&env.pool, order_id).await, "pending_pay");
    assert_eq!(payment_rows(&env.pool, order_id).await, 0);
    assert_eq!(deduct_ledger_count(&env.pool, sku_id, &order_no).await, 0);

    sqlx::raw_sql("DROP TRIGGER trg_fail_payment_insert_pr ON payment")
        .execute(&env.pool)
        .await
        .unwrap();
    sqlx::raw_sql("DROP FUNCTION fail_payment_insert_pr()")
        .execute(&env.pool)
        .await
        .unwrap();

    let (s2, b2, text2, _) = post_notify(&env.router, &event, &env.payment_gateway).await;
    assert_eq!(s2, StatusCode::OK, "{text2}");
    assert_eq!(b2["code"], "SUCCESS", "{text2}");
    assert_eq!(b2["result"], "success", "{text2}");
    assert_eq!(order_status_of(&env.pool, order_id).await, "paid");
    assert_eq!(payment_rows(&env.pool, order_id).await, 1);
    assert_eq!(deduct_ledger_count(&env.pool, sku_id, &order_no).await, 1);

    let (s3, b3, _, _) = post_notify(&env.router, &event, &env.payment_gateway).await;
    assert_eq!(s3, StatusCode::OK);
    assert_eq!(b3["result"], "idempotent_success");
    assert_eq!(payment_rows(&env.pool, order_id).await, 1);
    assert_eq!(deduct_ledger_count(&env.pool, sku_id, &order_no).await, 1);
    assert_eq!(env.marketing.paid_effective_count(), 1);
    assert_eq!(env.commission.snapshot_effective_count(), 1);

    env.cleanup().await;
}

struct PanicNotifyGateway;

#[async_trait]
impl PaymentGateway for PanicNotifyGateway {
    fn adapter_name(&self) -> &'static str {
        "panic-test"
    }

    async fn prepay_jsapi(&self, _command: PrepayCommand) -> Result<PrepayParams, AppError> {
        Err(AppError::internal("unused"))
    }

    async fn verify_notify(
        &self,
        _headers: &PaymentNotifyHeaders,
        _raw_body: &str,
    ) -> Result<PaymentNotifyEvent, AppError> {
        panic!("injected-panic-secret-should-not-leak")
    }

    async fn refund(&self, _command: RefundCommand) -> Result<RefundResult, AppError> {
        Err(AppError::internal("unused"))
    }
}

#[tokio::test]
async fn notify_panic_and_bad_platform_key_never_500() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();

    // 1) 验签阶段 panic：返回非 500 的结构化失败结果。
    let panic_order = custom_order_service(&env, Arc::new(PanicNotifyGateway));
    let panic_router = router_with_parts(&env, panic_order, None);
    let (ps, pb, ptext, _) = send_raw_to(
        &panic_router,
        Method::POST,
        "/mp/payments/wechat/notify",
        &[
            (
                "wechatpay-timestamp".into(),
                Utc::now().timestamp().to_string(),
            ),
            ("wechatpay-nonce".into(), "nonce123456".into()),
            ("wechatpay-signature".into(), "c2lnbmF0dXJl".into()),
            ("wechatpay-serial".into(), "serial123".into()),
        ],
        b"{\"secret_body\":\"do-not-echo-me\"}",
    )
    .await;
    assert_ne!(ps, StatusCode::INTERNAL_SERVER_ERROR, "{ptext}");
    assert_eq!(ps, StatusCode::SERVICE_UNAVAILABLE, "{ptext}");
    assert_eq!(pb["result"], "fail", "{ptext}");
    assert!(
        !ptext.contains("injected-panic-secret") && !ptext.contains("do-not-echo-me"),
        "{ptext}"
    );

    // 2) 真实网关平台证书非法（env 配置为坏 PEM）：返回非 500，不泄露 PEM。
    let mut envs = HashMap::new();
    for (k, v) in [
        ("WECHAT_APP_ID", MOCK_APP_ID),
        ("WECHAT_PAY_MCH_ID", MOCK_MCH_ID),
        ("WECHAT_PAY_MCH_SERIAL_NO", "1A2B3C4D5E6F7081"),
        ("WECHAT_PAY_PRIVATE_KEY", MERCHANT_PRIVATE_KEY),
        ("WECHAT_PAY_API_V3_KEY", MOCK_API_V3_KEY),
        (
            "WECHAT_PAY_NOTIFY_URL",
            "https://shop.example.com/mp/payments/wechat/notify",
        ),
        (
            "WECHAT_PAY_PLATFORM_PUBLIC_KEY",
            "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----",
        ),
    ] {
        envs.insert(k.to_string(), v.to_string());
    }
    let bad_provider =
        PlatformConfigProvider::new_with_env(env.pool.clone(), dev_config_key(), envs);
    bad_provider.reload().await.unwrap();
    let bad_router = router_with_parts(
        &env,
        custom_order_service(
            &env,
            Arc::new(RealWechatPayGateway::with_provider(bad_provider)),
        ),
        None,
    );
    let event = success_event("HP202612280000099", 2, "wx-badkey-txn-00001");
    let (bs, bb, btext, _) = post_notify(&bad_router, &event, &env.payment_gateway).await;
    assert_ne!(bs, StatusCode::INTERNAL_SERVER_ERROR, "{btext}");
    assert_eq!(bs, StatusCode::SERVICE_UNAVAILABLE, "{btext}");
    assert_eq!(bb["code"], "WECHAT_PLATFORM_KEY_INVALID", "{btext}");
    assert!(
        !btext.contains("AAAA"),
        "must not echo key payload: {btext}"
    );

    env.cleanup().await;
}

// ---------------- 4. 主动查单：成功幂等 / 金额不一致 / 未支付 / 超时 ----------------

#[tokio::test]
async fn query_payment_success_updates_and_idempotent_across_channels() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let sku_id = setup_product(&env, 5000, 10).await;
    let (token, _user_id, address_id) = user_with_address(&env, "query-ok").await;
    let order = create_order(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();
    let amount = order["pay_amount"].as_i64().unwrap() as i32;
    let txn = "wx-query-txn-000001";
    env.payment_gateway
        .set_query_result(&order_no, success_event(&order_no, amount, txn));

    let uri = format!("/mp/orders/{order_id}/query-payment");
    let (s1, b1) = mp_authed(&env, Method::POST, &uri, &token, None).await;
    assert_eq!(s1, StatusCode::OK, "{b1}");
    assert_eq!(b1["code"], "PAYMENT_QUERY_SUCCESS", "{b1}");
    assert_eq!(b1["result"], "success", "{b1}");
    assert_eq!(b1["paid"], true, "{b1}");
    assert_eq!(b1["order_status"], "paid", "{b1}");
    assert_eq!(b1["transaction_id"], txn, "{b1}");
    assert_eq!(order_status_of(&env.pool, order_id).await, "paid");
    assert_eq!(payment_rows(&env.pool, order_id).await, 1);
    assert_eq!(deduct_ledger_count(&env.pool, sku_id, &order_no).await, 1);
    assert_eq!(env.payment_gateway.query_call_count(), 1);
    assert_eq!(env.payment_gateway.query_calls(), vec![order_no.clone()]);

    // 第二次主动查单：幂等改单，不重复扣库存、不重复记账。
    let (s2, b2) = mp_authed(&env, Method::POST, &uri, &token, None).await;
    assert_eq!(s2, StatusCode::OK, "{b2}");
    assert_eq!(b2["result"], "idempotent_success", "{b2}");
    assert_eq!(b2["paid"], true);
    assert_eq!(payment_rows(&env.pool, order_id).await, 1);
    assert_eq!(deduct_ledger_count(&env.pool, sku_id, &order_no).await, 1);

    // 后续微信异步回调到达同一交易号：依然幂等。
    let cb_event = success_event(&order_no, amount, txn);
    let (cs, cb, ctext, _) = post_notify(&env.router, &cb_event, &env.payment_gateway).await;
    assert_eq!(cs, StatusCode::OK, "{ctext}");
    assert_eq!(cb["result"], "idempotent_success", "{ctext}");
    assert_eq!(payment_rows(&env.pool, order_id).await, 1);
    assert_eq!(deduct_ledger_count(&env.pool, sku_id, &order_no).await, 1);
    assert_eq!(env.marketing.paid_effective_count(), 1);
    assert_eq!(env.commission.snapshot_effective_count(), 1);

    env.cleanup().await;
}

#[tokio::test]
async fn query_payment_amount_mismatch_does_not_change_order() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let sku_id = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = user_with_address(&env, "query-mm").await;
    let order = create_order(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();
    let amount = order["pay_amount"].as_i64().unwrap() as i32;
    env.payment_gateway.set_query_result(
        &order_no,
        success_event(&order_no, amount + 1, "wx-query-mm-txn-001"),
    );

    let (s, b) = mp_authed(
        &env,
        Method::POST,
        &format!("/mp/orders/{order_id}/query-payment"),
        &token,
        None,
    )
    .await;
    assert_ne!(s, StatusCode::INTERNAL_SERVER_ERROR, "{b}");
    assert_eq!(s, StatusCode::BAD_REQUEST, "{b}");
    assert_eq!(b["code"], "PAYMENT_AMOUNT_MISMATCH", "{b}");
    assert_eq!(b["result"], "amount_mismatch", "{b}");
    assert_eq!(b["paid"], false, "{b}");
    assert_eq!(order_status_of(&env.pool, order_id).await, "pending_pay");
    assert_eq!(payment_rows(&env.pool, order_id).await, 0);
    assert_eq!(deduct_ledger_count(&env.pool, sku_id, &order_no).await, 0);
    let mismatch_anomaly: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM order_anomaly WHERE order_no = $1 AND type = 'amount_mismatch'",
    )
    .bind(&order_no)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(mismatch_anomaly, 1);

    env.cleanup().await;
}

struct StaticQueryGateway {
    result: Mutex<VecDeque<Result<PaymentQueryOutcome, AppError>>>,
}

#[async_trait]
impl PaymentGateway for StaticQueryGateway {
    fn adapter_name(&self) -> &'static str {
        "static-query-test"
    }

    async fn prepay_jsapi(&self, _command: PrepayCommand) -> Result<PrepayParams, AppError> {
        Err(AppError::internal("unused"))
    }

    async fn verify_notify(
        &self,
        _headers: &PaymentNotifyHeaders,
        _raw_body: &str,
    ) -> Result<PaymentNotifyEvent, AppError> {
        Err(AppError::internal("unused"))
    }

    async fn refund(&self, _command: RefundCommand) -> Result<RefundResult, AppError> {
        Err(AppError::internal("unused"))
    }

    async fn query_transaction(&self, _order_no: &str) -> Result<PaymentQueryOutcome, AppError> {
        self.result
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Ok(PaymentQueryOutcome::OrderNotFound))
    }
}

#[tokio::test]
async fn query_payment_not_paid_and_mismatch_safe_outcomes() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let sku_id = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = user_with_address(&env, "query-np").await;
    let order = create_order(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();
    let uri = format!("/mp/orders/{order_id}/query-payment");

    // 默认 mock 查单：微信侧 NOTPAY。
    let (s1, b1) = mp_authed(&env, Method::POST, &uri, &token, None).await;
    assert_eq!(s1, StatusCode::OK, "{b1}");
    assert_eq!(b1["code"], "WECHAT_PAY_NOT_PAID", "{b1}");
    assert_eq!(b1["result"], "not_paid", "{b1}");
    assert_eq!(b1["trade_state"], "NOTPAY", "{b1}");
    assert_eq!(b1["paid"], false);
    assert_eq!(order_status_of(&env.pool, order_id).await, "pending_pay");

    // USERPAYING / CLOSED 都不改本地状态。
    let mut user_paying = success_event(&order_no, 9900, "");
    user_paying.trade_state = "USERPAYING".to_string();
    env.payment_gateway.set_query_result(&order_no, user_paying);
    let (s2, b2) = mp_authed(&env, Method::POST, &uri, &token, None).await;
    assert_eq!(s2, StatusCode::OK, "{b2}");
    assert_eq!(b2["code"], "WECHAT_PAY_NOT_PAID", "{b2}");
    assert_eq!(b2["trade_state"], "USERPAYING");
    assert_eq!(order_status_of(&env.pool, order_id).await, "pending_pay");

    let mut closed = success_event(&order_no, 9900, "");
    closed.trade_state = "CLOSED".to_string();
    env.payment_gateway.set_query_result(&order_no, closed);
    let (s3, b3) = mp_authed(&env, Method::POST, &uri, &token, None).await;
    assert_eq!(s3, StatusCode::OK, "{b3}");
    assert_eq!(b3["result"], "not_success", "{b3}");
    assert_eq!(b3["trade_state"], "CLOSED");
    assert_eq!(order_status_of(&env.pool, order_id).await, "pending_pay");

    // 微信侧 404 ORDERNOTEXIST + 查单响应验签失败：均不得改单。
    let static_gw = Arc::new(StaticQueryGateway {
        result: Mutex::new(VecDeque::from([
            Ok(PaymentQueryOutcome::OrderNotFound),
            Err(AppError::new(
                shop_domain::product::ErrorKind::Unauthorized,
                "PAYMENT_SIGNATURE_INVALID",
                "支付回调验签失败：签名不匹配",
            )),
        ])),
    });
    let router = router_with_parts(&env, custom_order_service(&env, static_gw), None);
    let (s4, b4, _, _) = send_raw_to(
        &router,
        Method::POST,
        &uri,
        &[("authorization".into(), format!("Bearer {token}"))],
        b"",
    )
    .await;
    assert_eq!(s4, StatusCode::OK, "{b4}");
    assert_eq!(b4["code"], "WECHAT_PAY_NOT_PAID", "{b4}");
    assert_eq!(b4["trade_state"], "ORDERNOTEXIST");
    let (s5, b5, _, _) = send_raw_to(
        &router,
        Method::POST,
        &uri,
        &[("authorization".into(), format!("Bearer {token}"))],
        b"",
    )
    .await;
    assert_eq!(s5, StatusCode::UNAUTHORIZED, "{b5}");
    assert_eq!(b5["code"], "PAYMENT_SIGNATURE_INVALID");

    assert_eq!(order_status_of(&env.pool, order_id).await, "pending_pay");
    assert_eq!(payment_rows(&env.pool, order_id).await, 0);
    let anomalies: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM order_anomaly WHERE order_no = $1")
            .bind(&order_no)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(anomalies, 0, "unpaid query must not create anomaly spam");

    env.cleanup().await;
}

#[tokio::test]
async fn query_payment_timeout_returns_504_without_changing_order() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let sku_id = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = user_with_address(&env, "query-to").await;
    let order = create_order(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();
    env.payment_gateway.set_query_timeout(&order_no, true);

    let order_svc = Arc::new(
        OrderService::new(order_deps(&env, env.payment_gateway.clone()))
            .with_payment_query_timeout(Duration::from_millis(60)),
    );
    let router = router_with_parts(&env, order_svc, None);
    let started = Instant::now();
    let (s, b, _, _) = send_raw_to(
        &router,
        Method::POST,
        &format!("/mp/orders/{order_id}/query-payment"),
        &[("authorization".into(), format!("Bearer {token}"))],
        b"",
    )
    .await;
    assert_ne!(s, StatusCode::INTERNAL_SERVER_ERROR, "{b}");
    assert_eq!(s, StatusCode::GATEWAY_TIMEOUT, "{b}");
    assert_eq!(b["code"], "PAYMENT_QUERY_TIMEOUT", "{b}");
    assert_eq!(b["result"], "timeout", "{b}");
    assert_eq!(b["paid"], false);
    assert!(
        started.elapsed().as_secs() < 3,
        "timeout must cut off hanging query promptly"
    );
    assert_eq!(order_status_of(&env.pool, order_id).await, "pending_pay");
    assert_eq!(payment_rows(&env.pool, order_id).await, 0);

    env.cleanup().await;
}

// ---------------- 5. 鉴权与频率限制 ----------------

#[tokio::test]
async fn query_payment_non_owner_403_unauth_401_missing_404() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let sku_id = setup_product(&env, 9900, 5).await;
    let (token_a, _uid_a, addr_a) = user_with_address(&env, "owner-a").await;
    let (token_b, _uid_b, _addr_b) = user_with_address(&env, "other-b").await;
    let order = create_order(&env, &token_a, sku_id, 1, addr_a).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();
    env.payment_gateway.set_query_result(
        &order_no,
        success_event(&order_no, 9900, "wx-nonowner-000001"),
    );

    let (s1, b1) = mp_authed(
        &env,
        Method::POST,
        &format!("/mp/orders/{order_id}/query-payment"),
        &token_b,
        None,
    )
    .await;
    assert_eq!(s1, StatusCode::FORBIDDEN, "{b1}");

    let (s2, b2) = mp_authed(
        &env,
        Method::POST,
        &format!("/mp/orders/{order_no}/query-payment"),
        &token_b,
        None,
    )
    .await;
    assert_eq!(s2, StatusCode::FORBIDDEN, "{b2}");

    let (s3, _, _, _) = send_raw_to(
        &env.router,
        Method::POST,
        &format!("/mp/orders/{order_id}/query-payment"),
        &[],
        b"",
    )
    .await;
    assert_eq!(s3, StatusCode::UNAUTHORIZED);

    let (s4, b4) = mp_authed(
        &env,
        Method::POST,
        "/mp/orders/999999999/query-payment",
        &token_a,
        None,
    )
    .await;
    assert_eq!(s4, StatusCode::NOT_FOUND, "{b4}");
    assert_eq!(b4["code"], "ORDER_NOT_FOUND");

    assert_eq!(env.payment_gateway.query_call_count(), 0);
    assert_eq!(order_status_of(&env.pool, order_id).await, "pending_pay");
    env.cleanup().await;
}

#[tokio::test]
async fn query_payment_rate_limit_returns_429_before_upstream() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let sku_id = setup_product(&env, 9900, 20).await;
    let (token_a, _uid_a, addr_a) = user_with_address(&env, "rl-a").await;
    let (token_b, _uid_b, addr_b) = user_with_address(&env, "rl-b").await;
    let order1 = create_order(&env, &token_a, sku_id, 1, addr_a).await;
    let order2 = create_order(&env, &token_a, sku_id, 1, addr_a).await;
    let order3 = create_order(&env, &token_a, sku_id, 1, addr_a).await;
    let order_b = create_order(&env, &token_b, sku_id, 1, addr_b).await;

    let order_svc = Arc::new(
        OrderService::new(order_deps(&env, env.payment_gateway.clone()))
            .with_payment_query_rate_limit(4, 2, Duration::from_secs(60)),
    );
    let router = router_with_parts(&env, order_svc, None);
    let call = |order: &Value, token: &str| {
        let id = order["id"].as_i64().unwrap();
        let r = router.clone();
        let t = token.to_string();
        async move {
            send_raw_to(
                &r,
                Method::POST,
                &format!("/mp/orders/{id}/query-payment"),
                &[("authorization".into(), format!("Bearer {t}"))],
                b"",
            )
            .await
        }
    };

    assert_eq!(call(&order1, &token_a).await.0, StatusCode::OK);
    assert_eq!(call(&order1, &token_a).await.0, StatusCode::OK);
    let (rl_s, rl_b, _, rl_h) = call(&order1, &token_a).await;
    assert_eq!(rl_s, StatusCode::TOO_MANY_REQUESTS, "{rl_b}");
    assert_eq!(rl_b["code"], "PAYMENT_QUERY_RATE_LIMITED", "{rl_b}");
    assert!(
        rl_h.get("retry-after").is_some(),
        "429 should include Retry-After"
    );
    assert_eq!(env.payment_gateway.query_call_count(), 2);

    // 用户维度限流：再查 order2 一次（用户累计 3 次成功）、order3 一次（累计 4 次成功），随后用户级 429。
    assert_eq!(call(&order2, &token_a).await.0, StatusCode::OK);
    assert_eq!(call(&order3, &token_a).await.0, StatusCode::OK);
    let (user_rl_s, _, _, _) = call(&order2, &token_a).await;
    assert_eq!(user_rl_s, StatusCode::TOO_MANY_REQUESTS);

    // 其他用户限流桶独立，不受影响。
    assert_eq!(call(&order_b, &token_b).await.0, StatusCode::OK);
    assert_eq!(
        order_status_of(&env.pool, order1["id"].as_i64().unwrap()).await,
        "pending_pay"
    );

    env.cleanup().await;
}

// ---------------- 6. 运维补单命令行（reconcile_payment） ----------------

type MockQueryResponse = (u16, String, String);
type MockQueryResponses = Arc<Mutex<HashMap<String, MockQueryResponse>>>;

struct CliMockWechatServer {
    base_url: String,
    responses: MockQueryResponses,
    stop: Arc<AtomicBool>,
}

fn sign_query_body(gw: &MockWechatPayGateway, body: &str) -> String {
    let ts = Utc::now().timestamp().to_string();
    let nonce = format!("n{:x}", Utc::now().timestamp_nanos_opt().unwrap_or(0));
    let sig = gw.sign_platform_message(&format!("{ts}\n{nonce}\n{body}\n"));
    format!(
        "Wechatpay-Timestamp: {ts}\r\nWechatpay-Nonce: {nonce}\r\nWechatpay-Signature: {sig}\r\nWechatpay-Serial: MOCK_PLATFORM_SERIAL_001\r\n"
    )
}

impl CliMockWechatServer {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        listener.set_nonblocking(true).unwrap();
        let responses: MockQueryResponses = Arc::new(Mutex::new(HashMap::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let resp_c = responses.clone();
        let stop_c = stop.clone();
        std::thread::spawn(move || {
            while !stop_c.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        handle_cli_http(&mut stream, &resp_c);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            base_url,
            responses,
            stop,
        }
    }

    fn set_trade(&self, gw: &MockWechatPayGateway, order_no: &str, status: u16, txn: &Value) {
        let body = serde_json::to_string(txn).unwrap();
        let sig_headers = sign_query_body(gw, &body);
        self.responses
            .lock()
            .unwrap()
            .insert(order_no.to_string(), (status, body, sig_headers));
    }
}

impl Drop for CliMockWechatServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

fn handle_cli_http(stream: &mut TcpStream, responses: &MockQueryResponses) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
        }
        if buf.len() > 64 * 1024 {
            break;
        }
    }
    let req = String::from_utf8_lossy(&buf).to_string();
    let first_line = req.lines().next().unwrap_or_default().to_string();
    let target = first_line.split_whitespace().nth(1).unwrap_or_default();
    let order_no = target
        .split("/out-trade-no/")
        .nth(1)
        .and_then(|rest| rest.split('?').next())
        .unwrap_or_default()
        .to_string();
    let found = responses.lock().unwrap().get(&order_no).cloned();
    let (status, body, extra_headers) = found.unwrap_or_else(|| {
        (
            404,
            "{\"code\":\"ORDERNOTEXIST\",\"message\":\"order not exist\"}".to_string(),
            String::new(),
        )
    });
    let reason = if status == 200 { "OK" } else { "Not Found" };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\n{extra_headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

fn run_reconcile_cli(
    cli_db_url: &str,
    api_base: &str,
    platform_key_pem: &str,
    args: &[&str],
) -> Output {
    Command::new(env!("CARGO_BIN_EXE_reconcile_payment"))
        .env_clear()
        .current_dir(std::env::temp_dir())
        .env("APP_ENV", "development")
        .env("DATABASE_URL", cli_db_url)
        .env("DATABASE_MAX_CONNECTIONS", "2")
        .env("CONFIG_ENCRYPTION_KEY", "ab".repeat(32))
        .env("WECHAT_PAY_ADAPTER", "real")
        .env("WECHAT_PAY_API_BASE", api_base)
        .env("WECHAT_PAY_APP_ID", MOCK_APP_ID)
        .env("WECHAT_PAY_MCH_ID", MOCK_MCH_ID)
        .env("WECHAT_PAY_MCH_SERIAL_NO", "1A2B3C4D5E6F7081")
        .env(
            "WECHAT_PAY_PRIVATE_KEY",
            MERCHANT_PRIVATE_KEY.replace('\n', "\\n"),
        )
        .env(
            "WECHAT_PAY_PLATFORM_PUBLIC_KEY",
            platform_key_pem.replace('\n', "\\n"),
        )
        .env("WECHAT_PAY_API_V3_KEY", MOCK_API_V3_KEY)
        .env(
            "WECHAT_PAY_NOTIFY_URL",
            "https://shop.example.com/mp/payments/wechat/notify",
        )
        .args(args)
        .output()
        .expect("spawn reconcile_payment binary")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let sku_id = setup_product(&env, 2, 20).await;
    let (token, _user_id, address_id) = user_with_address(&env, "cli-rec").await;

    // 指定订单号场景（金额 2 分 = 0.02 元）：CLI 按 schema search_path 连入测试库。
    let base_url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .unwrap();
    let sep = if base_url.contains('?') { '&' } else { '?' };
    let cli_db_url = format!("{base_url}{sep}options=-c%20search_path%3D{}", env.schema);
    let verify_pool = create_pool(
        &cli_db_url,
        &DbConfig {
            max_connections: 1,
            ..DbConfig::default()
        },
    )
    .await
    .expect("connect CLI db url");
    let current_schema: String = sqlx::query_scalar("SELECT current_schema()")
        .fetch_one(&verify_pool)
        .await
        .unwrap();
    assert_eq!(
        current_schema, env.schema,
        "CLI URL must target TestEnv schema"
    );
    verify_pool.close().await;

    let server = CliMockWechatServer::start();

    // 场景 A：已扣款待支付订单补单 -> 成功改单，第二次幂等。
    let order_a = create_order(&env, &token, sku_id, 1, address_id).await;
    let id_a = order_a["id"].as_i64().unwrap();
    let no_a = order_a["order_no"].as_str().unwrap().to_string();
    assert_eq!(order_a["pay_amount"].as_i64().unwrap(), 2);
    server.set_trade(
        &env.payment_gateway,
        &no_a,
        200,
        &json!({
            "mchid": MOCK_MCH_ID,
            "appid": MOCK_APP_ID,
            "out_trade_no": no_a,
            "transaction_id": "wx-cli-reconcile-txn-001",
            "trade_state": "SUCCESS",
            "success_time": "2026-12-28T08:10:00+08:00",
            "amount": { "total": 2, "payer_total": 2, "currency": "CNY" }
        }),
    );

    let out1 = run_reconcile_cli(
        &cli_db_url,
        &server.base_url,
        CERT_PEM,
        &["--order-no", &no_a],
    );
    let stdout1 = String::from_utf8_lossy(&out1.stdout).to_string();
    let stderr1 = String::from_utf8_lossy(&out1.stderr).to_string();
    assert!(
        out1.status.success(),
        "CLI run 1 failed: code={:?} stdout={stdout1} stderr={stderr1}",
        out1.status.code()
    );
    assert!(
        stdout1.trim().starts_with('{'),
        "stdout must be single JSON object: {stdout1}"
    );
    let v1: Value = serde_json::from_str(stdout1.trim()).expect("parse CLI JSON stdout");
    assert_eq!(v1["result"], "success", "{stdout1}");
    assert_eq!(v1["order_no"], no_a);
    assert_eq!(v1["order_status"], "paid");
    assert_eq!(v1["paid"], true);
    assert_eq!(order_status_of(&env.pool, id_a).await, "paid");
    assert_eq!(payment_rows(&env.pool, id_a).await, 1);

    let out2 = run_reconcile_cli(&cli_db_url, &server.base_url, PKCS1_PEM, &[&no_a]);
    let stdout2 = String::from_utf8_lossy(&out2.stdout).to_string();
    assert!(
        out2.status.success(),
        "CLI run 2 failed: {stdout2} {}",
        String::from_utf8_lossy(&out2.stderr)
    );
    let v2: Value = serde_json::from_str(stdout2.trim()).expect("parse CLI run 2 JSON");
    assert_eq!(v2["result"], "idempotent_success", "{stdout2}");
    assert_eq!(payment_rows(&env.pool, id_a).await, 1);
    assert_eq!(deduct_ledger_count(&env.pool, sku_id, &no_a).await, 1);

    // 场景 B：金额不一致 -> 不改单、不改金额、退出码非 0。
    let order_b = create_order(&env, &token, sku_id, 1, address_id).await;
    let id_b = order_b["id"].as_i64().unwrap();
    let no_b = order_b["order_no"].as_str().unwrap().to_string();
    let orig_pay_amount_b = order_b["pay_amount"].as_i64().unwrap() as i32;
    server.set_trade(
        &env.payment_gateway,
        &no_b,
        200,
        &json!({
            "mchid": MOCK_MCH_ID,
            "appid": MOCK_APP_ID,
            "out_trade_no": no_b,
            "transaction_id": "wx-cli-reconcile-txn-002",
            "trade_state": "SUCCESS",
            "amount": { "total": orig_pay_amount_b + 1, "payer_total": orig_pay_amount_b + 1, "currency": "CNY" }
        }),
    );
    let out_b = run_reconcile_cli(&cli_db_url, &server.base_url, SPKI_PEM, &[&no_b]);
    let out_b_text = format!(
        "{}{}",
        String::from_utf8_lossy(&out_b.stdout),
        String::from_utf8_lossy(&out_b.stderr)
    );
    assert_eq!(
        out_b.status.code(),
        Some(1),
        "mismatch exit 1 expected: {out_b_text}"
    );
    assert!(
        out_b_text.contains("PAYMENT_AMOUNT_MISMATCH"),
        "{out_b_text}"
    );
    assert_eq!(order_status_of(&env.pool, id_b).await, "pending_pay");
    let db_pay_b: i32 = sqlx::query_scalar("SELECT pay_amount FROM orders WHERE id = $1")
        .bind(id_b)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(
        db_pay_b, orig_pay_amount_b,
        "CLI must never modify order amount"
    );
    assert_eq!(payment_rows(&env.pool, id_b).await, 0);

    // 场景 C：微信侧未支付 -> 不改单，退出码 2。
    let order_c = create_order(&env, &token, sku_id, 1, address_id).await;
    let id_c = order_c["id"].as_i64().unwrap();
    let no_c = order_c["order_no"].as_str().unwrap().to_string();
    server.set_trade(
        &env.payment_gateway,
        &no_c,
        200,
        &json!({
            "mchid": MOCK_MCH_ID,
            "appid": MOCK_APP_ID,
            "out_trade_no": no_c,
            "trade_state": "NOTPAY",
            "amount": { "total": 2, "currency": "CNY" }
        }),
    );
    let out_c = run_reconcile_cli(&cli_db_url, &server.base_url, CERT_PEM, &[&no_c]);
    let stdout_c = String::from_utf8_lossy(&out_c.stdout).to_string();
    assert_eq!(
        out_c.status.code(),
        Some(2),
        "unpaid exit 2 expected: {stdout_c}"
    );
    let vc: Value = serde_json::from_str(stdout_c.trim()).expect("parse unpaid JSON");
    assert_eq!(vc["code"], "WECHAT_PAY_NOT_PAID", "{stdout_c}");
    assert_eq!(order_status_of(&env.pool, id_c).await, "pending_pay");
    assert_eq!(payment_rows(&env.pool, id_c).await, 0);

    // 场景 D：不存在的订单号 -> 404 错误结果，退出码 1。
    let out_missing = run_reconcile_cli(
        &cli_db_url,
        &server.base_url,
        CERT_PEM,
        &["--order-no", "HP999999999999999999"],
    );
    let out_missing_text = format!(
        "{}{}",
        String::from_utf8_lossy(&out_missing.stdout),
        String::from_utf8_lossy(&out_missing.stderr)
    );
    assert_eq!(out_missing.status.code(), Some(1), "{out_missing_text}");
    assert!(
        out_missing_text.contains("ORDER_NOT_FOUND"),
        "{out_missing_text}"
    );

    env.cleanup().await;
}
