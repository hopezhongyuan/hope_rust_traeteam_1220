//! 操作日志元数据回归：统一日志网关成功日志携带请求上下文，失败日志与 02/09 既有行为不变。

mod common;

use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use common::*;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use shop_infra::settings::hash_phone;
use tower::ServiceExt;

#[derive(Debug, sqlx::FromRow)]
struct LogMetaRow {
    module: String,
    result: i16,
    error_code: Option<String>,
    ip: Option<String>,
    user_agent: Option<String>,
    request_id: Option<String>,
}

async fn send_with_headers(
    env: &TestEnv,
    method: Method,
    uri: &str,
    token: Option<&str>,
    headers: &[(&str, &str)],
    body: Option<Value>,
) -> (StatusCode, HeaderMap, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = if let Some(body) = body {
        builder
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_vec(&body).unwrap()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };
    let response = env.router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let response_headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).to_string()))
    };
    (status, response_headers, value)
}

async fn latest_log(env: &TestEnv, action: &str) -> LogMetaRow {
    sqlx::query_as(
        "SELECT module, result, error_code, host(ip) AS ip, user_agent, request_id \
         FROM operation_log WHERE action = $1 ORDER BY id DESC LIMIT 1",
    )
    .bind(action)
    .fetch_one(&env.pool)
    .await
    .unwrap_or_else(|err| panic!("query operation_log action={action}: {err}"))
}

fn assert_request_meta(
    row: &LogMetaRow,
    action: &str,
    module: &str,
    ip: &str,
    user_agent: &str,
    request_id: &str,
) {
    assert_eq!(row.module, module, "{action} module");
    assert_eq!(row.result, 1, "{action} result");
    assert_eq!(row.error_code, None, "{action} error_code");
    assert_eq!(row.ip.as_deref(), Some(ip), "{action} ip");
    assert_eq!(
        row.user_agent.as_deref(),
        Some(user_agent),
        "{action} user_agent"
    );
    assert_eq!(
        row.request_id.as_deref(),
        Some(request_id),
        "{action} request_id"
    );
}

#[tokio::test]
async fn operation_log_success_metadata_from_request() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new_with_sql_logs().await.unwrap();

    // 01 product.create + 08 inventory.initial_stock（同一请求链路上的两条成功日志）
    let product_token = env.auth_token(OPERATOR, WRITE).await;
    let (status, headers, created) = send_with_headers(
        &env,
        Method::POST,
        "/admin/products",
        Some(&product_token),
        &[
            ("x-forwarded-for", "203.0.113.88"),
            ("user-agent", "PV-UA-PRODUCT"),
            ("x-request-id", "req-product-create"),
        ],
        Some(json!({
            "name": "审计元数据商品",
            "skus": [{ "code": "SKU-META-1", "price_cents": 1000, "initial_stock": 5 }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    assert_eq!(
        headers.get("x-request-id").and_then(|v| v.to_str().ok()),
        Some("req-product-create")
    );
    let product_log = latest_log(&env, "product.create").await;
    assert_request_meta(
        &product_log,
        "product.create",
        "product",
        "203.0.113.88",
        "PV-UA-PRODUCT",
        "req-product-create",
    );
    let inventory_log = latest_log(&env, "inventory.initial_stock").await;
    assert_request_meta(
        &inventory_log,
        "inventory.initial_stock",
        "inventory",
        "203.0.113.88",
        "PV-UA-PRODUCT",
        "req-product-create",
    );

    // 05 asset_group.create
    let asset_token = env.auth_token(ASSET_OPERATOR, ASSET_MANAGE).await;
    let (status, headers, group) = send_with_headers(
        &env,
        Method::POST,
        "/admin/assets/groups",
        Some(&asset_token),
        &[
            ("x-forwarded-for", "203.0.113.89"),
            ("user-agent", "PV-UA-ASSET"),
            ("x-request-id", "req-asset-group"),
        ],
        Some(json!({ "name": "审计元数据分组" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{group}");
    assert_eq!(
        headers.get("x-request-id").and_then(|v| v.to_str().ok()),
        Some("req-asset-group")
    );
    let asset_log = latest_log(&env, "asset_group.create").await;
    assert_request_meta(
        &asset_log,
        "asset_group.create",
        "asset",
        "203.0.113.89",
        "PV-UA-ASSET",
        "req-asset-group",
    );

    // 07 analytics export.create
    let analytics_token = env.auth_token(700, "analytics:export").await;
    let (status, headers, export) = send_with_headers(
        &env,
        Method::POST,
        "/admin/analytics/exports",
        Some(&analytics_token),
        &[
            ("x-forwarded-for", "203.0.113.90"),
            ("user-agent", "PV-UA-ANALYTICS"),
            ("x-request-id", "req-analytics-export"),
        ],
        Some(json!({
            "data_scope": "overview",
            "start": "2026-12-18",
            "end": "2026-12-19"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{export}");
    assert_eq!(
        headers.get("x-request-id").and_then(|v| v.to_str().ok()),
        Some("req-analytics-export")
    );
    let export_log = latest_log(&env, "export.create").await;
    assert_request_meta(
        &export_log,
        "export.create",
        "analytics",
        "203.0.113.90",
        "PV-UA-ANALYTICS",
        "req-analytics-export",
    );

    env.cleanup().await;
}

#[tokio::test]
async fn operation_log_failure_and_existing_02_09_behavior_unchanged() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();

    // 失败/拒绝日志仍直接写入并带三字段（07 无导出权限 403）。
    let read_only_token = env.auth_token(701, "analytics:read").await;
    let (status, headers, denied) = send_with_headers(
        &env,
        Method::POST,
        "/admin/analytics/exports",
        Some(&read_only_token),
        &[
            ("x-forwarded-for", "203.0.113.91"),
            ("user-agent", "PV-UA-DENIED"),
            ("x-request-id", "req-denied"),
        ],
        Some(json!({
            "data_scope": "overview",
            "start": "2026-12-18",
            "end": "2026-12-19"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
    assert_eq!(
        headers.get("x-request-id").and_then(|v| v.to_str().ok()),
        Some("req-denied")
    );
    let denied_log = latest_log(&env, "analytics.export.create").await;
    assert_eq!(denied_log.module, "analytics");
    assert_eq!(denied_log.result, 0);
    assert_eq!(denied_log.error_code.as_deref(), Some("FORBIDDEN"));
    assert_eq!(denied_log.ip.as_deref(), Some("203.0.113.91"));
    assert_eq!(denied_log.user_agent.as_deref(), Some("PV-UA-DENIED"));
    assert_eq!(denied_log.request_id.as_deref(), Some("req-denied"));

    // 09 设置成功日志保持直接写入并带三字段。
    let settings_token = env.auth_token(950, "role:write").await;
    let (status, headers, account) = send_with_headers(
        &env,
        Method::POST,
        "/admin/settings/accounts",
        Some(&settings_token),
        &[
            ("x-forwarded-for", "203.0.113.92"),
            ("user-agent", "PV-UA-SETTINGS"),
            ("x-request-id", "req-settings"),
        ],
        Some(json!({
            "name": "审计测试账号",
            "phone": "13900001111",
            "role_id": 2,
            "password": "StrongPass1"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{account}");
    assert_eq!(
        headers.get("x-request-id").and_then(|v| v.to_str().ok()),
        Some("req-settings")
    );
    let settings_log = latest_log(&env, "account.create").await;
    assert_request_meta(
        &settings_log,
        "account.create",
        "settings",
        "203.0.113.92",
        "PV-UA-SETTINGS",
        "req-settings",
    );

    // 02 用户后台成功日志保持直接写入、带三字段且手机号仍脱敏。
    let stamp = chrono::Utc::now().timestamp();
    let phone = "13900002222";
    let login_body = json!({
        "code": format!("mock-login:{stamp}:meta_openid_{stamp}:{stamp}"),
        "phone_code": format!("mock-phone:{stamp}:{phone}:{stamp}"),
        "agreed_terms": true,
        "agreed_privacy": true,
        "agreement_version": "v1"
    });
    let (status, _, login) = send_with_headers(
        &env,
        Method::POST,
        "/mp/auth/login",
        None,
        &[],
        Some(login_body),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{login}");
    let user_id: i64 = sqlx::query_scalar("SELECT id FROM \"user\" WHERE phone_hash = $1")
        .bind(hash_phone(phone))
        .fetch_one(&env.pool)
        .await
        .expect("find user");
    let user_token = env.auth_token(960, "user:write").await;
    let (status, headers, disabled) = send_with_headers(
        &env,
        Method::POST,
        &format!("/admin/users/{user_id}/disable"),
        Some(&user_token),
        &[
            ("x-forwarded-for", "203.0.113.93"),
            ("user-agent", "PV-UA-USER"),
            ("x-request-id", "req-user-disable"),
        ],
        Some(json!({ "reason": "违规" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{disabled}");
    assert_eq!(
        headers.get("x-request-id").and_then(|v| v.to_str().ok()),
        Some("req-user-disable")
    );
    let user_log = latest_log(&env, "user.disable").await;
    assert_request_meta(
        &user_log,
        "user.disable",
        "user",
        "203.0.113.93",
        "PV-UA-USER",
        "req-user-disable",
    );
    let after_text: String = sqlx::query_scalar(
        "SELECT COALESCE(after_json::text, '') FROM operation_log \
         WHERE action = 'user.disable' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(after_text.contains("139****2222"), "{after_text}");
    assert!(!after_text.contains(phone), "{after_text}");

    env.cleanup().await;
}

#[tokio::test]
async fn request_id_backfill_consistent_for_empty_whitespace_missing_and_valid() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let token = env.auth_token(950, "role:write").await;

    // 客户端分别发送：不发送、空串、纯空白、合法 id；09 直写日志 request_id 必须与响应头一致。
    let cases: [(&str, Option<&str>); 4] = [
        ("absent", None),
        ("empty", Some("")),
        ("whitespace", Some("   ")),
        ("valid", Some("req-valid-d-r4-01")),
    ];
    for (index, (label, header)) in cases.into_iter().enumerate() {
        let phone = format!("1390000300{}", index + 1);
        let headers: Vec<(&str, &str)> = match header {
            Some(value) => vec![("x-request-id", value)],
            None => Vec::new(),
        };
        let (status, response_headers, body) = send_with_headers(
            &env,
            Method::POST,
            "/admin/settings/accounts",
            Some(&token),
            &headers,
            Some(json!({
                "name": format!("R4上下文账号{index}"),
                "phone": phone,
                "role_id": 2,
                "password": "StrongPass1"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{label}: {body}");
        let response_id = response_headers
            .get("x-request-id")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_else(|| panic!("{label}: missing response x-request-id"))
            .to_string();
        if label == "valid" {
            assert_eq!(
                response_id, "req-valid-d-r4-01",
                "{label}: valid id preserved"
            );
        } else {
            assert_eq!(response_id.len(), 16, "{label}: generated id length");
            assert!(
                response_id.chars().all(|c| c.is_ascii_hexdigit()),
                "{label}: generated id must be hex: {response_id}"
            );
        }
        let log = latest_log(&env, "account.create").await;
        assert_eq!(
            log.request_id.as_deref(),
            Some(response_id.as_str()),
            "{label}: log request_id must match response header"
        );
    }

    // 非法 IP 兜底 127.0.0.1，request_id 截断 40、user_agent 截断 255 保持不破坏。
    let long_request_id = "r".repeat(60);
    let long_user_agent = "u".repeat(300);
    let (status, response_headers, body) = send_with_headers(
        &env,
        Method::POST,
        "/admin/settings/accounts",
        Some(&token),
        &[
            ("x-forwarded-for", "not-an-ip"),
            ("user-agent", long_user_agent.as_str()),
            ("x-request-id", long_request_id.as_str()),
        ],
        Some(json!({
            "name": "R4截断账号",
            "phone": "13900003009",
            "role_id": 2,
            "password": "StrongPass1"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let truncated_id = "r".repeat(40);
    let truncated_ua = "u".repeat(255);
    assert_eq!(
        response_headers
            .get("x-request-id")
            .and_then(|value| value.to_str().ok()),
        Some(truncated_id.as_str())
    );
    let log = latest_log(&env, "account.create").await;
    assert_eq!(log.request_id.as_deref(), Some(truncated_id.as_str()));
    assert_eq!(log.ip.as_deref(), Some("127.0.0.1"));
    assert_eq!(log.user_agent.as_deref(), Some(truncated_ua.as_str()));

    env.cleanup().await;
}
