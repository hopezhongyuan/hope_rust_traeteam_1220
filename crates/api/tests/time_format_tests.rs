//! 口径 A（TIME-A）时间体系统一集成测试：
//! - 接口时间点字段序列化为 `YYYY-MM-DDTHH:mm:ss+08:00`；
//! - 查询入参仍兼容 `Z` 与 `+08:00`；
//! - `NaiveDate` 自然日字段保持 `YYYY-MM-DD`；
//! - 分析标签 `data_updated_to_label` 为北京时间 `YYYY-MM-DD HH:mm:ss`；
//! - 导出 CSV 抽样与导出任务接口时间字段一致。

mod common;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use chrono::{DateTime, NaiveDate, Utc};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

use common::*;

const ANALYTICS_EXPORT_PERMS: &str = "analytics:read,analytics:export";

fn assert_beijing_iso(value: &Value) -> DateTime<Utc> {
    let text = value
        .as_str()
        .unwrap_or_else(|| panic!("expected string datetime, got {value}"));
    assert_eq!(
        text.len(),
        25,
        "expected YYYY-MM-DDTHH:mm:ss+08:00 (25 chars), got {text}"
    );
    assert_eq!(&text[10..11], "T", "separator must be T: {text}");
    assert_eq!(&text[19..25], "+08:00", "offset must be +08:00: {text}");
    assert!(text.as_bytes()[4] == b'-' && text.as_bytes()[7] == b'-');
    assert!(text.as_bytes()[13] == b':' && text.as_bytes()[16] == b':');
    text.parse::<DateTime<Utc>>()
        .unwrap_or_else(|e| panic!("invalid RFC3339 {text}: {e}"))
}

async fn raw_get_bytes(
    env: &TestEnv,
    operator: i64,
    perms: &str,
    uri: &str,
) -> (StatusCode, Vec<u8>) {
    let token = env.auth_token(operator, perms).await;
    let req = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    let resp = env.router.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    (status, bytes)
}

#[tokio::test]
async fn time_a_product_list_and_detail_emit_beijing_offset_and_cross_day_boundaries() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, created) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({ "name": "口径A时间商品" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_i64().unwrap();

    // 跨日边界：UTC 2026-12-28 16:01:05 -> 北京 2026-12-29 00:01:05
    sqlx::query("UPDATE product SET updated_at = $1 WHERE id = $2")
        .bind(utc_str("2026-12-28T16:01:05Z"))
        .bind(id)
        .execute(&env.pool)
        .await
        .unwrap();

    let (status, list) = admin_read(&env, "/admin/products?keyword=口径A时间商品").await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let items = list["items"].as_array().unwrap();
    let item = items
        .iter()
        .find(|it| it["id"] == id)
        .expect("created item in list");
    assert_eq!(item["updated_at"], "2026-12-29T00:01:05+08:00");

    let (status, detail) = admin_read(&env, &format!("/admin/products/{id}")).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["updated_at"], "2026-12-29T00:01:05+08:00");
    assert_beijing_iso(&detail["created_at"]);

    // 月末跨月边界：UTC 2026-01-31 16:00:00 -> 北京 2026-02-01 00:00:00
    sqlx::query("UPDATE product SET updated_at = $1 WHERE id = $2")
        .bind(utc_str("2026-01-31T16:00:00Z"))
        .bind(id)
        .execute(&env.pool)
        .await
        .unwrap();
    let (_, detail) = admin_read(&env, &format!("/admin/products/{id}")).await;
    assert_eq!(detail["updated_at"], "2026-02-01T00:00:00+08:00");

    // 客户端以 +08:00 与 Z 作为筛选入参均应命中同一时刻
    for (from, to, should_hit) in [
        (
            "2026-01-31T23:59:59%2B08:00",
            "2026-02-01T00:00:01%2B08:00",
            true,
        ),
        ("2026-01-31T15:59:59Z", "2026-01-31T16:00:01Z", true),
        (
            "2026-02-01T00:00:01%2B08:00",
            "2026-02-01T23:59:59%2B08:00",
            false,
        ),
    ] {
        let (status, filtered) = admin_read(
            &env,
            &format!("/admin/products?page_size=100&updated_from={from}&updated_to={to}"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "filter should parse: {filtered}");
        let hit = filtered["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|it| it["id"] == id);
        assert_eq!(
            hit, should_hit,
            "filter [{from}, {to}] hit mismatch: {filtered}"
        );
    }

    // 分类接口返回的 CategoryAdminItem 时间字段同样带 +08:00
    let (status, cat) = admin_write(
        &env,
        Method::POST,
        "/admin/categories",
        Some(json!({
            "parent_id": null,
            "name": "口径A分类",
            "image": { "url": "https://oss.example.com/cat.jpg" }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cat}");
    assert_beijing_iso(&cat["created_at"]);
    assert_beijing_iso(&cat["updated_at"]);

    env.cleanup().await;
}

fn utc_str(s: &str) -> DateTime<Utc> {
    s.parse().unwrap()
}

#[tokio::test]
async fn time_a_coupon_validity_and_labels_use_beijing_semantics() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, coupon) = request(
        &env,
        Method::POST,
        "/admin/marketing/coupons",
        Some((700, "marketing:coupon")),
        Some(json!({
            "name": "口径A优惠券",
            "type": "full_reduction",
            "amount": 500,
            "threshold": 1000,
            "valid_type": "fixed",
            "valid_from": "2026-12-01T00:00:00Z",
            "valid_to": "2026-12-31T15:59:59Z",
            "total_qty": 10,
            "per_user_limit": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{coupon}");
    assert_eq!(coupon["valid_from"], "2026-12-01T08:00:00+08:00");
    assert_eq!(coupon["valid_to"], "2026-12-31T23:59:59+08:00");
    assert_beijing_iso(&coupon["created_at"]);
    assert_beijing_iso(&coupon["updated_at"]);

    let (status, list) = request(
        &env,
        Method::GET,
        "/admin/marketing/coupons",
        Some((700, "marketing:read")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["items"][0]["valid_to"], "2026-12-31T23:59:59+08:00");

    env.cleanup().await;
}

#[tokio::test]
async fn time_a_analytics_labels_have_seconds_and_dates_stay_calendar_dates() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let day = NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();
    let batch = env
        .analytics
        .run_daily_batch_for(day)
        .await
        .expect("run daily batch");
    assert_eq!(batch.status, "success");

    let (status, body) = request(
        &env,
        Method::GET,
        "/admin/analytics/overview?start=2026-12-18&end=2026-12-18",
        Some((700, "analytics:read")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["freshness"]["data_updated_to"],
        "2026-12-19T10:00:00+08:00"
    );
    assert_eq!(
        body["freshness"]["data_updated_to_label"],
        "2026-12-19 10:00:00"
    );
    assert_eq!(body["freshness"]["batch_date"], "2026-12-18");
    assert_eq!(body["range"]["start"], "2026-12-18");
    assert_eq!(body["range"]["end"], "2026-12-18");

    let (status, meta) = request(
        &env,
        Method::GET,
        "/admin/analytics/meta",
        Some((700, "analytics:read")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{meta}");
    assert_eq!(meta["data_updated_to"], "2026-12-19T10:00:00+08:00");
    assert_eq!(meta["data_updated_to_label"], "2026-12-19 10:00:00");
    assert_beijing_iso(&meta["server_time"]);
    assert_eq!(meta["last_batch_date"], "2026-12-18");

    env.cleanup().await;
}

#[tokio::test]
async fn time_a_export_task_fields_and_csv_sampling_follow_unified_rules() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let day = NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();
    env.analytics
        .run_daily_batch_for(day)
        .await
        .expect("run batch");

    let (status, created) = request(
        &env,
        Method::POST,
        "/admin/analytics/exports",
        Some((700, ANALYTICS_EXPORT_PERMS)),
        Some(json!({ "data_scope": "overview", "start": "2026-12-18", "end": "2026-12-18", "scope": "all" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create export failed: {created}");
    let task_id = created["id"].as_i64().unwrap();
    assert_beijing_iso(&created["created_at"]);
    assert_eq!(created["range_start"], "2026-12-18");
    assert_eq!(created["range_end"], "2026-12-18");

    let processed = env.analytics.process_pending_exports(10).await.unwrap();
    assert_eq!(processed, 1);

    let (status, list) = request(
        &env,
        Method::GET,
        "/admin/analytics/exports?status=success",
        Some((700, ANALYTICS_EXPORT_PERMS)),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let item = &list["items"][0];
    assert_beijing_iso(&item["created_at"]);
    assert_beijing_iso(&item["started_at"]);
    assert_beijing_iso(&item["finished_at"]);
    assert_beijing_iso(&item["expire_at"]);

    let (status, url_body) = request(
        &env,
        Method::GET,
        &format!("/admin/analytics/exports/{task_id}/url"),
        Some((700, ANALYTICS_EXPORT_PERMS)),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{url_body}");
    assert_beijing_iso(&url_body["expires_at"]);
    let download_url = url_body["url"].as_str().unwrap().to_string();

    let (status, bytes) = raw_get_bytes(&env, 700, ANALYTICS_EXPORT_PERMS, &download_url).await;
    assert_eq!(status, StatusCode::OK);
    let csv = String::from_utf8(bytes).unwrap();
    let lines: Vec<&str> = csv.trim_end().lines().collect();
    assert!(
        lines.len() >= 2,
        "csv should contain at least one data row: {csv}"
    );
    assert!(
        lines[0].starts_with("stat_date,gmv,"),
        "header: {}",
        lines[0]
    );
    for line in &lines[1..] {
        let first = line.split(',').next().unwrap_or_default();
        assert_eq!(first.len(), 10, "stat_date must be YYYY-MM-DD: {line}");
        assert_eq!(&first[4..5], "-");
        assert_eq!(&first[7..8], "-");
        assert!(first.parse::<NaiveDate>().is_ok(), "invalid date {first}");
    }
    assert!(
        !csv.contains("+08:00") && !csv.contains('T'),
        "CSV must not leak unformatted RFC3339 timestamps: {csv}"
    );

    env.cleanup().await;
}
