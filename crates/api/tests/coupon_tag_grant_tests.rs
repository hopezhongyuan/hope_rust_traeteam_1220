//! 按标签发券后端集成测试（TECH §42.5）。
//! 覆盖：预览排除/错误码、创建幂等与并发兜底、超预算整批拦截、发放可见性、快照冻结与差异解释、
//! partial_failed/blocked 重试幂等与预算释放、跨批次与跨渠道防重/防超卖、批次状态机非法流转与并发回收、
//! 权限 401/403 与失败日志、明细筛选分页与 CSV 导出、标签引用网关 TAG_IN_USE、迁移 up/down/up 与全新库 sqlx::migrate!。

mod common;

use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::Router;
use common::*;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use shop_api::{build_router, AppState};
use shop_infra::marketing::SqlCouponTagReferenceGateway;
use shop_infra::tag::{TagService, TagServiceDeps};
use sqlx::postgres::PgPoolOptions;
use tower::ServiceExt;

const MIG_VERSION: i64 = 20270102120000;

static SEQ: AtomicI64 = AtomicI64::new(1);

fn next_seq() -> i64 {
    SEQ.fetch_add(1, Ordering::Relaxed)
}

fn preview_uri(template_id: i64, tag_id: i64) -> String {
    format!("/admin/marketing/coupons/{template_id}/tag-grant/preview?tag_id={tag_id}")
}

fn batches_uri(template_id: i64) -> String {
    format!("/admin/marketing/coupons/{template_id}/tag-grant-batches")
}

fn batch_uri(template_id: i64, batch_id: i64) -> String {
    format!("/admin/marketing/coupons/{template_id}/tag-grant-batches/{batch_id}")
}

async fn req_with(
    router: &Router,
    token: &str,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"));
    let req = if let Some(body) = body {
        builder = builder.header("content-type", "application/json");
        builder
            .body(Body::from(serde_json::to_vec(&body).unwrap()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };
    let resp = router.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).to_string()))
    };
    (status, value)
}

async fn req(
    env: &TestEnv,
    token: &str,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    req_with(&env.router, token, method, uri, body).await
}

async fn raw_request(
    router: &Router,
    method: Method,
    uri: &str,
    token: Option<&str>,
    raw_body: Option<&[u8]>,
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    let req = if let Some(raw) = raw_body {
        builder = builder.header("content-type", "application/json");
        builder.body(Body::from(raw.to_vec())).unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };
    let resp = router.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    (status, headers, bytes)
}

async fn create_template(
    env: &TestEnv,
    token: &str,
    name: &str,
    total_qty: i32,
    per_user_limit: i32,
) -> i64 {
    let (st, body) = req(
        env,
        token,
        Method::POST,
        "/admin/marketing/coupons",
        Some(json!({
            "name": format!("{}-{}", name, next_seq() % 100000),
            "amount": 500,
            "threshold": 0,
            "valid_type": "fixed",
            "valid_from": "2026-12-01T00:00:00Z",
            "valid_to": "2026-12-31T15:59:59Z",
            "total_qty": total_qty,
            "per_user_limit": per_user_limit
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "create template failed: {body}");
    body["id"].as_i64().unwrap()
}

async fn create_tag(env: &TestEnv, name: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO user_tag (name, layer, status, created_at, updated_at) \
         VALUES ($1, 'manual', 'enabled', now(), now()) RETURNING id",
    )
    .bind(format!(
        "标签{}{}",
        next_seq() % 10000,
        name.chars().count()
    ))
    .fetch_one(&env.pool)
    .await
    .unwrap()
}

async fn seed_plain_users(env: &TestEnv, count: i64) -> Vec<i64> {
    sqlx::query_scalar(
        "WITH src AS (SELECT nextval('user_no_seq') AS v FROM generate_series(1, $1)) \
         INSERT INTO \"user\" (user_no, nickname, avatar_url, phone_cipher, phone_hash, phone_masked, level_value, level_name, status, registered_at) \
         SELECT 'U' || lpad(v::text, 6, '0'), '成员' || lpad((v % 10000)::text, 4, '0'), \
                '/assets/default-avatar.png', 'cipher', lpad(v::text, 64, '0'), '138****0000', 1, '普通会员', 1, now() \
         FROM src RETURNING id",
    )
    .bind(count)
    .fetch_all(&env.pool)
    .await
    .unwrap()
}

/// 批量插入真实用户并打标（用 user_no_seq 保证 user_no / phone_hash 唯一）。
async fn seed_tag_users(env: &TestEnv, tag_id: i64, count: i64) -> Vec<i64> {
    let ids = seed_plain_users(env, count).await;
    add_members(env, tag_id, &ids).await;
    tag_member_ids(env, tag_id).await
}

async fn tag_member_ids(env: &TestEnv, tag_id: i64) -> Vec<i64> {
    sqlx::query_scalar("SELECT user_id FROM user_tag_member WHERE tag_id = $1 ORDER BY user_id")
        .bind(tag_id)
        .fetch_all(&env.pool)
        .await
        .unwrap()
}

async fn add_members(env: &TestEnv, tag_id: i64, user_ids: &[i64]) {
    sqlx::query(
        "INSERT INTO user_tag_member (user_id, tag_id, source, matched_at) \
         SELECT u, $2, 'manual', now() FROM unnest($1::bigint[]) u ON CONFLICT DO NOTHING",
    )
    .bind(user_ids)
    .bind(tag_id)
    .execute(&env.pool)
    .await
    .unwrap();
}

async fn create_batch(
    env: &TestEnv,
    token: &str,
    template_id: i64,
    tag_id: i64,
    key: &str,
    remark: Option<&str>,
) -> i64 {
    let (st, body) = req(
        env,
        token,
        Method::POST,
        &batches_uri(template_id),
        Some(json!({"tag_id": tag_id, "idempotency_key": key, "remark": remark})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "create batch failed: {body}");
    assert_eq!(body["idempotent"], false, "{body}");
    body["id"].as_i64().unwrap()
}

async fn poll_terminal(env: &TestEnv, token: &str, template_id: i64, batch_id: i64) -> Value {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let (st, body) = req(
            env,
            token,
            Method::GET,
            &batch_uri(template_id, batch_id),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK, "detail failed: {body}");
        let status = body["status"].as_str().unwrap_or("");
        if matches!(status, "succeeded" | "partial_failed" | "blocked") {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "poll timeout for batch {batch_id}, last: {body}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

async fn execute_batch(
    env: &TestEnv,
    token: &str,
    template_id: i64,
    batch_id: i64,
) -> (StatusCode, Value) {
    req(
        env,
        token,
        Method::POST,
        &format!("{}/execute", batch_uri(template_id, batch_id)),
        None,
    )
    .await
}

async fn retry_batch(
    env: &TestEnv,
    token: &str,
    template_id: i64,
    batch_id: i64,
) -> (StatusCode, Value) {
    req(
        env,
        token,
        Method::POST,
        &format!("{}/retry", batch_uri(template_id, batch_id)),
        None,
    )
    .await
}

async fn instance_count(env: &TestEnv, template_id: i64) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM coupon_instance WHERE template_id = $1")
        .bind(template_id)
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

async fn template_issued(env: &TestEnv, template_id: i64) -> i32 {
    sqlx::query_scalar("SELECT issued_qty FROM coupon_template WHERE id = $1")
        .bind(template_id)
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

/// 简单 RFC4180 CSV 解析器（支持双引号转义、字段内逗号与换行）。
fn parse_csv(input: &str) -> Vec<Vec<String>> {
    let mut records = Vec::new();
    let mut record = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
        } else {
            match ch {
                '"' => in_quotes = true,
                ',' => {
                    record.push(std::mem::take(&mut field));
                }
                '\n' => {
                    record.push(std::mem::take(&mut field));
                    records.push(std::mem::take(&mut record));
                }
                '\r' => {}
                other => field.push(other),
            }
        }
    }
    if !field.is_empty() || !record.is_empty() {
        record.push(field);
        records.push(record);
    }
    records
}

async fn build_partial_failed_batch(
    env: &TestEnv,
    _token: &str,
    template_id: i64,
    batch_id: i64,
    granted: usize,
    failed: usize,
    pending: usize,
) {
    // 已执行成功的批次中把部分用户回退为 failed/pending（删除对应实例与发放记录、回退计数器），
    // 保留 granted 明细原样不动，真实模拟「部分成功、部分失败待重试」且预算已预留的状态。
    let items: Vec<(i64, i64, Option<i64>, Option<i64>)> = sqlx::query_as(
        "SELECT id, user_id, instance_id, grant_id FROM coupon_tag_grant_item WHERE batch_id = $1 ORDER BY user_id",
    )
    .bind(batch_id)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(items.len(), granted + failed + pending);
    for (idx, (item_id, user_id, _, _)) in items.iter().enumerate() {
        if idx < granted {
            continue;
        }
        // 先解除明细对 instance/grant 的外键引用（单语句同时改 status 满足 CHECK），再清理实例/发放/计数器。
        if idx < granted + failed {
            sqlx::query(
                "UPDATE coupon_tag_grant_item SET status = 'failed', instance_id = NULL, grant_id = NULL, \
                 error_code = 'COUPON_TAG_GRANT_ITEM_FAILED', error_message = '发券明细写入失败，可重试', \
                 attempts = attempts + 1 WHERE id = $1",
            )
            .bind(item_id)
            .execute(&env.pool)
            .await
            .unwrap();
        } else {
            sqlx::query(
                "UPDATE coupon_tag_grant_item SET status = 'pending', instance_id = NULL, grant_id = NULL, \
                 error_code = NULL, error_message = NULL, processed_at = NULL, attempts = attempts + 1 WHERE id = $1",
            )
            .bind(item_id)
            .execute(&env.pool)
            .await
            .unwrap();
        }
        sqlx::query("DELETE FROM coupon_grant WHERE template_id = $1 AND user_id = $2")
            .bind(template_id)
            .bind(user_id)
            .execute(&env.pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM coupon_instance WHERE template_id = $1 AND user_id = $2")
            .bind(template_id)
            .bind(user_id)
            .execute(&env.pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM coupon_claim_counter WHERE template_id = $1 AND user_id = $2")
            .bind(template_id)
            .bind(user_id)
            .execute(&env.pool)
            .await
            .unwrap();
    }
    sqlx::query(
        "UPDATE coupon_tag_grant_batch SET status = 'partial_failed', total_count = $2, \
         granted_count = $3, failed_count = $4, skipped_count = 0, \
         last_error_code = 'COUPON_TAG_GRANT_ITEM_FAILED', last_error_message = '发券明细写入失败，可重试', \
         finished_at = now() WHERE id = $1",
    )
    .bind(batch_id)
    .bind((granted + failed + pending) as i32)
    .bind(granted as i32)
    .bind(failed as i32)
    .execute(&env.pool)
    .await
    .unwrap();
}

// ---------------- 测试用例 ----------------

#[tokio::test]
async fn preview_counts_exclusions_and_error_codes() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let token = env
        .auth_token(7701, "marketing:coupon,marketing:read")
        .await;
    let template_id = create_template(&env, &token, "预览券", 100, 1).await;
    let tag_id = create_tag(&env, "prev").await;
    let users = seed_tag_users(&env, tag_id, 5).await;
    let (u1, u2, u3, u4, u5) = (users[0], users[1], users[2], users[3], users[4]);

    // u3 禁用、u5 禁用且已持有（只计禁用一次）、u4 已持有券、u1/u2 可发
    let (st, _) = req(
        &env,
        &token,
        Method::POST,
        &format!("/admin/marketing/coupons/{template_id}/grant"),
        Some(json!({"target": "users", "user_ids": [u4, u5]})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    sqlx::query("UPDATE \"user\" SET status = 0 WHERE id = ANY($1)")
        .bind([u3, u5])
        .execute(&env.pool)
        .await
        .unwrap();
    let missing_uid: i64 = 88_888_888;
    add_members(&env, tag_id, &[missing_uid]).await;

    let (st, p) = req(
        &env,
        &token,
        Method::GET,
        &preview_uri(template_id, tag_id),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{p}");
    assert_eq!(p["template_id"], template_id);
    assert_eq!(p["template_status"], "enabled");
    assert_eq!(p["template_state"], "active");
    assert_eq!(p["remaining_qty"], 98);
    assert_eq!(p["tag_id"], tag_id);
    assert_eq!(p["tag_layer"], "manual");
    assert_eq!(p["tag_status"], "enabled");
    assert_eq!(p["total_member_count"], 6);
    assert_eq!(p["disabled_user_count"], 2);
    assert_eq!(p["missing_user_count"], 1);
    assert_eq!(p["already_owned_count"], 1);
    assert_eq!(p["history_item_count"], 0);
    assert_eq!(p["eligible_count"], 2);
    assert_eq!(p["batch_limit"], 50000);
    assert_eq!(p["within_batch_limit"], true);
    assert_eq!(p["budget_sufficient"], true);
    assert!(p["generated_at"].as_str().unwrap().ends_with("+08:00"));
    let sample = p["sample_users"].as_array().unwrap();
    assert_eq!(sample.len(), 2);
    assert_eq!(sample[0]["user_id"], u1);
    assert_eq!(sample[1]["user_id"], u2);
    assert!(sample[0].get("phone").is_none() && sample[0].get("phone_masked").is_none());
    assert!(!sample[0]["user_no"].as_str().unwrap().is_empty());

    // 参数与标签/模板错误码
    for bad_tag in ["0", "-3", "abc", ""] {
        let (st, e) = req(
            &env,
            &token,
            Method::GET,
            &format!("/admin/marketing/coupons/{template_id}/tag-grant/preview?tag_id={bad_tag}"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{e}");
        assert_eq!(e["code"], "VALIDATION_ERROR");
        assert_eq!(e["field"], "tag_id");
    }
    let (st, e) = req(
        &env,
        &token,
        Method::GET,
        &format!("/admin/marketing/coupons/{template_id}/tag-grant/preview"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(e["field"], "tag_id");

    let (st, e) = req(
        &env,
        &token,
        Method::GET,
        &preview_uri(99_999_999, tag_id),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(e["code"], "COUPON_TEMPLATE_NOT_FOUND");

    let (st, e) = req(
        &env,
        &token,
        Method::GET,
        &preview_uri(template_id, 99_999_999),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(e["code"], "TAG_NOT_FOUND");

    // 软删标签即使 status=disabled 也优先返回 TAG_NOT_FOUND
    let deleted_tag = create_tag(&env, "del").await;
    sqlx::query("UPDATE user_tag SET deleted_at = now(), status = 'disabled' WHERE id = $1")
        .bind(deleted_tag)
        .execute(&env.pool)
        .await
        .unwrap();
    let (st, e) = req(
        &env,
        &token,
        Method::GET,
        &preview_uri(template_id, deleted_tag),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(e["code"], "TAG_NOT_FOUND");

    let disabled_tag = create_tag(&env, "dis").await;
    sqlx::query("UPDATE user_tag SET status = 'disabled' WHERE id = $1")
        .bind(disabled_tag)
        .execute(&env.pool)
        .await
        .unwrap();
    let (st, e) = req(
        &env,
        &token,
        Method::GET,
        &preview_uri(template_id, disabled_tag),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(e["code"], "TAG_DISABLED");
    assert_eq!(e["details"]["tag_status"], "disabled");

    let merged_tag = create_tag(&env, "mrg").await;
    sqlx::query("UPDATE user_tag SET status = 'merged', merged_into = $2 WHERE id = $1")
        .bind(merged_tag)
        .bind(disabled_tag)
        .execute(&env.pool)
        .await
        .unwrap();
    let (st, e) = req(
        &env,
        &token,
        Method::GET,
        &preview_uri(template_id, merged_tag),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(e["code"], "TAG_DISABLED");
    assert_eq!(e["details"]["tag_status"], "merged");

    // 模板停用/过期预览仍 200
    sqlx::query("UPDATE coupon_template SET status = 'disabled' WHERE id = $1")
        .bind(template_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let (st, p2) = req(
        &env,
        &token,
        Method::GET,
        &preview_uri(template_id, tag_id),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(p2["template_status"], "disabled");
    assert_eq!(p2["template_state"], "disabled");

    sqlx::query("UPDATE coupon_template SET status = 'enabled', valid_to = $2 WHERE id = $1")
        .bind(template_id)
        .bind(
            "2026-12-10T00:00:00Z"
                .parse::<chrono::DateTime<chrono::Utc>>()
                .unwrap(),
        )
        .execute(&env.pool)
        .await
        .unwrap();
    let (st, p3) = req(
        &env,
        &token,
        Method::GET,
        &preview_uri(template_id, tag_id),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(p3["template_state"], "ended");

    // 预览只读不写操作日志
    let log_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE action = 'coupon.tag_grant_preview'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(log_count, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn create_idempotency_conflict_validation_and_concurrency() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let token = env
        .auth_token(7702, "marketing:coupon,marketing:read")
        .await;
    let template_id = create_template(&env, &token, "创建幂等", 10, 1).await;
    let tag_id = create_tag(&env, "idem").await;
    seed_tag_users(&env, tag_id, 4).await;

    let (st, b1) = req(
        &env,
        &token,
        Method::POST,
        &batches_uri(template_id),
        Some(json!({"tag_id": tag_id, "idempotency_key": "  key-create-1 ", "remark": "  元旦回馈  "})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{b1}");
    assert_eq!(b1["status"], "pending");
    assert_eq!(b1["idempotency_key"], "key-create-1");
    assert_eq!(b1["remark"], "元旦回馈");
    assert_eq!(b1["idempotent"], false);
    assert_eq!(b1["preview"]["eligible_count"], 4);
    assert_eq!(b1["preview"]["member_count"], 4);
    assert!(b1["snapshot"]["captured_at"].is_null());
    assert_eq!(b1["snapshot"]["budget_reserved"], 0);
    assert!(b1["delta"]["note"].is_null());
    assert_eq!(b1["delta"]["explanation_codes"], json!([]));
    assert_eq!(
        b1["counters"],
        json!({"total":0,"processed":0,"pending":0,"granted":0,"failed":0,"skipped":0})
    );
    assert!(b1["created_at"].as_str().unwrap().ends_with("+08:00"));

    // 同键同负载（trim 后一致）返回原批次且不重复写 create 日志
    let (st, b2) = req(
        &env,
        &token,
        Method::POST,
        &batches_uri(template_id),
        Some(json!({"tag_id": tag_id, "idempotency_key": "key-create-1", "remark": "元旦回馈"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(b2["id"], b1["id"]);
    assert_eq!(b2["idempotent"], true);

    // 异负载 409 IDEMPOTENCY_CONFLICT（remark / tag_id / template_id）
    for (tid, body) in [
        (
            template_id,
            json!({"tag_id": tag_id, "idempotency_key": "key-create-1", "remark": "别的备注"}),
        ),
        (
            template_id,
            json!({"tag_id": tag_id + 999, "idempotency_key": "key-create-1"}),
        ),
        (
            template_id + 1,
            json!({"tag_id": tag_id, "idempotency_key": "key-create-1"}),
        ),
    ] {
        let (st, e) = req(&env, &token, Method::POST, &batches_uri(tid), Some(body)).await;
        assert_eq!(st, StatusCode::CONFLICT, "{e}");
        assert_eq!(e["code"], "IDEMPOTENCY_CONFLICT");
    }

    // 字段校验：key 长度按字符数计、remark trim 后 ≤200
    let long_ok = "券".repeat(64);
    let long_bad = "券".repeat(65);
    let remark_bad = "备".repeat(201);
    for (body, field) in [
        (json!({"tag_id": tag_id}), "idempotency_key"),
        (
            json!({"tag_id": tag_id, "idempotency_key": "   "}),
            "idempotency_key",
        ),
        (
            json!({"tag_id": tag_id, "idempotency_key": long_bad}),
            "idempotency_key",
        ),
        (
            json!({"tag_id": tag_id, "idempotency_key": "k-len", "remark": remark_bad}),
            "remark",
        ),
        (json!({"tag_id": 0, "idempotency_key": "k-zero"}), "tag_id"),
        (json!({"idempotency_key": "k-notag"}), "tag_id"),
        (
            json!({"tag_id": tag_id, "idempotency_key": 123}),
            "idempotency_key",
        ),
    ] {
        let (st, e) = req(
            &env,
            &token,
            Method::POST,
            &batches_uri(template_id),
            Some(body),
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{e}");
        assert_eq!(e["code"], "VALIDATION_ERROR");
        assert_eq!(e["field"], field);
    }
    let (st, ok64) = req(
        &env,
        &token,
        Method::POST,
        &batches_uri(template_id),
        Some(json!({"tag_id": tag_id, "idempotency_key": long_ok})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{ok64}");

    // 无可用用户 / 模板停用 / 过期
    let empty_tag = create_tag(&env, "empty").await;
    let (st, e) = req(
        &env,
        &token,
        Method::POST,
        &batches_uri(template_id),
        Some(json!({"tag_id": empty_tag, "idempotency_key": "k-empty"})),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(e["code"], "COUPON_TAG_NO_ELIGIBLE_USER");

    let tpl_off = create_template(&env, &token, "停用券", 10, 1).await;
    sqlx::query("UPDATE coupon_template SET status = 'disabled' WHERE id = $1")
        .bind(tpl_off)
        .execute(&env.pool)
        .await
        .unwrap();
    let (st, e) = req(
        &env,
        &token,
        Method::POST,
        &batches_uri(tpl_off),
        Some(json!({"tag_id": tag_id, "idempotency_key": "k-off"})),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(e["code"], "COUPON_OFF_SHELF");

    let tpl_exp = create_template(&env, &token, "过期券", 10, 1).await;
    sqlx::query("UPDATE coupon_template SET valid_to = '2026-12-10T00:00:00Z' WHERE id = $1")
        .bind(tpl_exp)
        .execute(&env.pool)
        .await
        .unwrap();
    let (st, e) = req(
        &env,
        &token,
        Method::POST,
        &batches_uri(tpl_exp),
        Some(json!({"tag_id": tag_id, "idempotency_key": "k-exp"})),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(e["code"], "COUPON_EXPIRED");

    let (st, e) = req(
        &env,
        &token,
        Method::POST,
        &batches_uri(template_id),
        Some(json!({"tag_id": 99_999_999, "idempotency_key": "k-nt"})),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(e["code"], "TAG_NOT_FOUND");
    let (st, e) = req(
        &env,
        &token,
        Method::POST,
        &batches_uri(99_999_999),
        Some(json!({"tag_id": tag_id, "idempotency_key": "k-nt2"})),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(e["code"], "COUPON_TEMPLATE_NOT_FOUND");

    // 预算不足创建不拒绝
    let tpl_small = create_template(&env, &token, "小预算", 1, 1).await;
    let (st, small_b) = req(
        &env,
        &token,
        Method::POST,
        &batches_uri(tpl_small),
        Some(json!({"tag_id": tag_id, "idempotency_key": "k-small-budget"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{small_b}");
    assert_eq!(small_b["preview"]["eligible_count"], 4);
    assert_eq!(small_b["preview"]["remaining_qty"], 1);

    // 并发同键创建：uk 兜底，仅 1 次落库、1 次 idempotent=false、1 条 create 日志
    let mut handles = Vec::new();
    for _ in 0..8 {
        let router = env.router.clone();
        let token = token.clone();
        let uri = batches_uri(template_id);
        let body =
            json!({"tag_id": tag_id, "idempotency_key": "key-concurrent-race", "remark": "并发"});
        handles.push(tokio::spawn(async move {
            req_with(&router, &token, Method::POST, &uri, Some(body)).await
        }));
    }
    let mut ids = Vec::new();
    let mut false_count = 0;
    for h in handles {
        let (st, b) = h.await.unwrap();
        assert_eq!(st, StatusCode::OK, "{b}");
        ids.push(b["id"].as_i64().unwrap());
        if b["idempotent"] == false {
            false_count += 1;
        }
    }
    assert!(ids.iter().all(|id| *id == ids[0]));
    assert_eq!(
        false_count, 1,
        "并发同键只允许一次非幂等返回: {false_count}"
    );
    let create_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE action = 'coupon.tag_grant_create' AND object_id = $1",
    )
    .bind(ids[0].to_string())
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(create_logs, 1);

    env.cleanup().await;
}

#[tokio::test]
async fn budget_insufficient_blocks_whole_batch_no_partial_grant() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let token = env
        .auth_token(7703, "marketing:coupon,marketing:read")
        .await;
    let template_id = create_template(&env, &token, "超预算券", 3, 1).await;
    let tag_id = create_tag(&env, "budget").await;
    seed_tag_users(&env, tag_id, 5).await;
    let batch_id = create_batch(&env, &token, template_id, tag_id, "k-budget-block", None).await;

    let (st, b) = execute_batch(&env, &token, template_id, batch_id).await;
    assert_eq!(st, StatusCode::OK, "预算不足执行仍 HTTP 200: {b}");
    assert_eq!(b["status"], "blocked");
    assert_eq!(b["block_reason_code"], "COUPON_TAG_BUDGET_INSUFFICIENT");
    let msg = b["block_reason_message"].as_str().unwrap();
    assert!(
        msg.contains('5') && msg.contains('3'),
        "message 含所需/剩余张数: {msg}"
    );
    assert_eq!(b["idempotent"], false);
    assert_eq!(b["counters"]["total"], 0);
    assert_eq!(b["snapshot"]["budget_required"], 5);
    assert_eq!(b["snapshot"]["budget_reserved"], 0);
    assert_eq!(b["snapshot"]["eligible_count"], 5);
    assert!(!b["snapshot"]["captured_at"].is_null());

    assert_eq!(instance_count(&env, template_id).await, 0);
    assert_eq!(template_issued(&env, template_id).await, 0);
    let item_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM coupon_tag_grant_item WHERE batch_id = $1")
            .bind(batch_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    let grant_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM coupon_grant WHERE template_id = $1")
            .bind(template_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(item_count, 0);
    assert_eq!(grant_count, 0);
    let (b_row_budget, b_row_total): (i32, i32) = sqlx::query_as(
        "SELECT budget_reserved, total_count FROM coupon_tag_grant_batch WHERE id = $1",
    )
    .bind(batch_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!((b_row_budget, b_row_total), (0, 0));

    let exec_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE action = 'coupon.tag_grant_execute' AND object_id = $1 AND after_json->>'status' = 'blocked'",
    )
    .bind(batch_id.to_string())
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(exec_logs, 1);

    // blocked 再 execute 幂等返回当前视图
    let (st, again) = execute_batch(&env, &token, template_id, batch_id).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(again["status"], "blocked");
    assert_eq!(again["idempotent"], true);

    // 批次级 CHECK 约束直接验证
    let bad_insert = sqlx::query(
        "INSERT INTO coupon_tag_grant_batch (template_id, tag_id, tag_name, status, idempotency_key, created_by, created_by_name) \
         VALUES ($1, $2, 'x', 'blocked', $3, 1, 't')",
    )
    .bind(template_id)
    .bind(tag_id)
    .bind("ck-direct-bad-blocked")
    .execute(&env.pool)
    .await;
    assert!(
        bad_insert.is_err(),
        "blocked 批次 block_reason_code 非空 CHECK 生效"
    );

    env.cleanup().await;
}

#[tokio::test]
async fn execute_success_visible_in_mp_and_admin_grants_and_audit_logs() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let token = env
        .auth_token(7704, "marketing:coupon,marketing:read")
        .await;
    let template_id = create_template(&env, &token, "成功发放券", 50, 1).await;
    let tag_id = create_tag(&env, "ok").await;
    let users = seed_tag_users(&env, tag_id, 8).await;
    // 1 个禁用用户排除
    sqlx::query("UPDATE \"user\" SET status = 0 WHERE id = $1")
        .bind(users[7])
        .execute(&env.pool)
        .await
        .unwrap();

    // 加入 1 个真实 mp 登录用户用于验证小程序「我的券」零改动可见
    let (mp_token, mp_user_id) =
        mp_login_user(&env, &format!("tag-ok-{}", next_seq()), "13912345678").await;
    add_members(&env, tag_id, &[mp_user_id]).await;

    let batch_id = create_batch(
        &env,
        &token,
        template_id,
        tag_id,
        "k-ok-exec",
        Some("  春节福利  "),
    )
    .await;
    let (st, run) = req(
        &env,
        &token,
        Method::POST,
        &format!("{}/execute", batch_uri(template_id, batch_id)),
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{run}");
    assert_eq!(run["status"], "running", "execute 快速返回 running: {run}");
    assert_eq!(run["idempotent"], false);
    assert_eq!(run["remark"], "春节福利");

    let done = poll_terminal(&env, &token, template_id, batch_id).await;
    assert_eq!(done["status"], "succeeded", "{done}");
    assert_eq!(done["counters"]["total"], 8);
    assert_eq!(done["counters"]["granted"], 8);
    assert_eq!(done["counters"]["processed"], 8);
    assert_eq!(done["counters"]["pending"], 0);
    assert_eq!(done["counters"]["failed"], 0);
    assert_eq!(done["counters"]["skipped"], 0);
    assert_eq!(done["snapshot"]["eligible_count"], 8);
    assert_eq!(done["snapshot"]["budget_reserved"], 8);
    assert_eq!(
        done["delta"]["disabled_count"], 0,
        "预览时禁用已排除，快照仍 1 禁用"
    );
    assert_eq!(
        done["delta"]["disabled_count"],
        done["snapshot"]["disabled_count"].as_i64().unwrap()
            - done["preview"]["disabled_count"].as_i64().unwrap()
    );
    assert!(done["finished_at"].as_str().unwrap().ends_with("+08:00"));

    assert_eq!(instance_count(&env, template_id).await, 8);
    assert_eq!(template_issued(&env, template_id).await, 8);
    // 禁用用户未发券
    let disabled_got: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM coupon_instance WHERE template_id = $1 AND user_id = $2",
    )
    .bind(template_id)
    .bind(users[7])
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(disabled_got, 0);

    // 小程序「我的券」可见（channel=grant）
    let (st, mine) = mp_authed(&env, Method::GET, "/api/coupons/mine", &mp_token, None).await;
    assert_eq!(st, StatusCode::OK, "{mine}");
    let mine_items = mine["items"].as_array().unwrap();
    assert!(
        mine_items.iter().any(|i| i["template_id"] == template_id
            && i["channel"] == "grant"
            && i["status"] == "unused"),
        "我的券应可见按标签发放的券: {mine}"
    );

    // 发放记录列表 channel='grant' 可见
    let (st, grants) = req(
        &env,
        &token,
        Method::GET,
        &format!(
            "/admin/marketing/coupon-grants?template_id={template_id}&channel=grant&page_size=50"
        ),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(grants["total"], 8);
    let g0 = &grants["items"][0];
    assert_eq!(g0["channel"], "grant");
    assert!(
        !g0["operator"].as_str().unwrap().is_empty(),
        "operator 写创建批次管理员姓名"
    );

    // 明细可反查实例与发放记录、操作日志 finish 已写
    let (st, items) = req(
        &env,
        &token,
        Method::GET,
        &format!("{}/items", batch_uri(template_id, batch_id)),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(items["total"], 8);
    assert_eq!(
        items["summary"],
        json!({"total":8,"pending":0,"granted":8,"failed":0,"skipped":0})
    );
    for item in items["items"].as_array().unwrap() {
        assert_eq!(item["status"], "granted");
        assert_eq!(item["attempts"], 1);
        assert!(item["instance_id"].as_i64().unwrap() > 0);
        assert!(item["grant_id"].as_i64().unwrap() > 0);
        assert!(item["user_no"].as_str().unwrap().starts_with('U'));
    }

    let finish_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE action = 'coupon.tag_grant_finish' AND object_id = $1 AND module = 'marketing' AND after_json->>'status' = 'succeeded'",
    )
    .bind(batch_id.to_string())
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(finish_logs, 1);
    // 审计日志不含手机号/用户明细列表
    let log_dump: String = sqlx::query_scalar::<_, String>(
        "SELECT COALESCE(before_json::text, '') || COALESCE(after_json::text, '') FROM operation_log WHERE object_id = $1 AND module = 'marketing'",
    )
    .bind(batch_id.to_string())
    .fetch_all(&env.pool)
    .await
    .unwrap()
    .join(" ");
    assert!(
        !log_dump.contains("13912345678") && !log_dump.contains("138****"),
        "审计日志不记录手机号: {log_dump}"
    );

    // 终态 succeeded execute / retry 幂等
    let (st, ex2) = execute_batch(&env, &token, template_id, batch_id).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ex2["idempotent"], true);
    assert_eq!(ex2["status"], "succeeded");
    let (st, rt2) = retry_batch(&env, &token, template_id, batch_id).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(rt2["idempotent"], true);
    assert_eq!(rt2["retry_count"], 0);
    assert_eq!(instance_count(&env, template_id).await, 8);

    env.cleanup().await;
}

#[tokio::test]
async fn snapshot_frozen_after_create_and_delta_explanation_codes() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let token = env
        .auth_token(7705, "marketing:coupon,marketing:read")
        .await;
    let template_id = create_template(&env, &token, "快照券", 100, 1).await;
    let tag_id = create_tag(&env, "snap").await;
    let users = seed_tag_users(&env, tag_id, 3).await; // A, B, C
    let (ua, ub, uc) = (users[0], users[1], users[2]);

    let batch_id = create_batch(&env, &token, template_id, tag_id, "k-snap-1", None).await;
    let (_, before) = req(
        &env,
        &token,
        Method::GET,
        &batch_uri(template_id, batch_id),
        None,
    )
    .await;
    assert_eq!(before["preview"]["member_count"], 3);
    assert_eq!(before["preview"]["disabled_count"], 0);
    assert_eq!(before["preview"]["missing_user_count"], 0);
    assert!(before["snapshot"]["captured_at"].is_null());
    assert_eq!(before["delta"]["member_count"], 0);

    // 创建后变更：新增 D（成员+1）、禁用 B（禁用+1）、手工发 C（已持有+1 且剩余量-1）、移除 C、加入 1 个不存在 user_id 再移除 D 的关联？
    // 设计确定成员数变化：新增 D 与缺失行 m（total +2 = 5）；B 禁用（disabled +1）；移除 C（total -1，最终 total = 4）。
    let extra = seed_plain_users(&env, 1).await;
    let ud = extra[0];
    let missing_user: i64 = 77_777_777;
    add_members(&env, tag_id, &[ud, missing_user]).await;
    sqlx::query("DELETE FROM user_tag_member WHERE tag_id = $1 AND user_id = $2")
        .bind(tag_id)
        .bind(uc)
        .execute(&env.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE \"user\" SET status = 0 WHERE id = $1")
        .bind(ub)
        .execute(&env.pool)
        .await
        .unwrap();
    // A 由另一渠道手动领走/发走 1 张（已持有 +1，剩余量 -1）
    let (st, _) = req(
        &env,
        &token,
        Method::POST,
        &format!("/admin/marketing/coupons/{template_id}/grant"),
        Some(json!({"target": "users", "user_ids": [ua]})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    // 当前标签成员：A（已持有）、B（禁用）、D（可发）、missing（缺失）→ total=4, disabled=1, missing=1, owned=1, eligible=1
    let (st, exec) = execute_batch(&env, &token, template_id, batch_id).await;
    assert_eq!(st, StatusCode::OK, "{exec}");
    assert_eq!(exec["status"], "running");
    // 响应视图已包含执行闸门快照（snapshot_at 非空、delta 已计算）
    assert!(!exec["snapshot"]["captured_at"].is_null());
    assert_eq!(exec["snapshot"]["member_count"], 4);
    assert_eq!(exec["delta"]["member_count"], 1);
    assert_eq!(exec["delta"]["disabled_count"], 1);
    assert_eq!(exec["delta"]["missing_user_count"], 1);
    assert_eq!(exec["delta"]["already_owned_count"], 1);
    assert_eq!(exec["delta"]["history_item_count"], 0);
    assert_eq!(exec["delta"]["eligible_count"], 1 - 3);
    assert_eq!(exec["delta"]["remaining_qty"], 99 - 100);

    let codes: Vec<String> =
        serde_json::from_value(exec["delta"]["explanation_codes"].clone()).unwrap();
    assert_eq!(
        codes,
        vec![
            "TAG_MEMBERS_CHANGED",
            "TAG_DISABLED_COUNT_CHANGED",
            "TAG_MISSING_USER_CHANGED",
            "TAG_ALREADY_OWNED_CHANGED",
            "TAG_BUDGET_CHANGED",
        ]
    );
    assert!(exec["delta"]["note"]
        .as_str()
        .unwrap()
        .contains("执行快照较创建预览"));

    let done = poll_terminal(&env, &token, template_id, batch_id).await;
    assert_eq!(done["status"], "succeeded", "{done}");
    assert_eq!(done["counters"]["granted"], 1);

    // 快照冻结校验：本批只发 D，A/B/C 均未因本批拿到券（A 只有手工那张）；执行后把 B 重新启用并新增 E 也不补发
    sqlx::query("UPDATE \"user\" SET status = 1 WHERE id = $1")
        .bind(ub)
        .execute(&env.pool)
        .await
        .unwrap();
    let extra2 = seed_plain_users(&env, 1).await;
    add_members(&env, tag_id, &[extra2[0]]).await;

    let got_users: Vec<i64> = sqlx::query_scalar(
        "SELECT user_id FROM coupon_tag_grant_item WHERE batch_id = $1 AND status = 'granted' ORDER BY user_id",
    )
    .bind(batch_id)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(got_users, vec![ud]);
    let (st, r) = retry_batch(&env, &token, template_id, batch_id).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(r["idempotent"], true);
    assert_eq!(instance_count(&env, template_id).await, 2); // A 手工 1 张 + D 按标签 1 张
    assert_eq!(template_issued(&env, template_id).await, 2);

    env.cleanup().await;
}

#[tokio::test]
async fn retry_partial_failed_only_resumes_pending_failed_and_never_duplicates() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let token = env
        .auth_token(7706, "marketing:coupon,marketing:read")
        .await;
    let template_id = create_template(&env, &token, "重试券", 100, 1).await;
    let tag_id = create_tag(&env, "retry").await;
    seed_tag_users(&env, tag_id, 20).await;
    let batch_id = create_batch(&env, &token, template_id, tag_id, "k-retry-pf", None).await;
    let (st, _) = execute_batch(&env, &token, template_id, batch_id).await;
    assert_eq!(st, StatusCode::OK);
    let first_done = poll_terminal(&env, &token, template_id, batch_id).await;
    assert_eq!(first_done["status"], "succeeded");
    assert_eq!(instance_count(&env, template_id).await, 20);

    // 构造 partial_failed：15 granted 保持不动，3 failed、2 pending
    build_partial_failed_batch(&env, &token, template_id, batch_id, 15, 3, 2).await;
    let issued_before_retry = template_issued(&env, template_id).await;
    assert_eq!(issued_before_retry, 20, "failed/pending 预算保持预留");

    #[derive(sqlx::FromRow)]
    struct Snap {
        id: i64,
        status: String,
        attempts: i32,
        instance_id: Option<i64>,
        grant_id: Option<i64>,
    }
    let before: Vec<Snap> = sqlx::query_as(
        "SELECT id, status, attempts, instance_id, grant_id FROM coupon_tag_grant_item WHERE batch_id = $1 ORDER BY user_id",
    )
    .bind(batch_id)
    .fetch_all(&env.pool)
    .await
    .unwrap();

    let (st, r) = retry_batch(&env, &token, template_id, batch_id).await;
    assert_eq!(st, StatusCode::OK, "{r}");
    assert_eq!(r["status"], "running");
    assert_eq!(r["idempotent"], false);
    assert_eq!(r["retry_count"], 1);
    assert!(r["last_error_code"].is_null());

    let done = poll_terminal(&env, &token, template_id, batch_id).await;
    assert_eq!(done["status"], "succeeded", "{done}");
    assert_eq!(done["counters"]["granted"], 20);
    assert_eq!(done["counters"]["failed"], 0);
    assert_eq!(done["counters"]["total"], 20);
    assert_eq!(done["snapshot"]["eligible_count"], 20, "重试不重新取快照");

    let after: Vec<Snap> = sqlx::query_as(
        "SELECT id, status, attempts, instance_id, grant_id FROM coupon_tag_grant_item WHERE batch_id = $1 ORDER BY user_id",
    )
    .bind(batch_id)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    for (b, a) in before.iter().zip(after.iter()) {
        assert_eq!(b.id, a.id);
        if b.status == "granted" {
            assert_eq!(a.status, "granted");
            assert_eq!(a.attempts, b.attempts, "granted 明细 attempts 不变");
            assert_eq!(a.instance_id, b.instance_id, "granted 实例不重建");
            assert_eq!(a.grant_id, b.grant_id, "granted 发放记录不重建");
        } else {
            assert_eq!(a.status, "granted");
            assert_eq!(a.attempts, b.attempts + 1, "补发明细 attempts +1");
            assert!(a.instance_id.is_some() && a.grant_id.is_some());
        }
    }

    // 无重复实例、issued_qty 不因重试二次增加
    let distinct_users: i64 = sqlx::query_scalar(
        "SELECT COUNT(DISTINCT user_id) FROM coupon_instance WHERE template_id = $1",
    )
    .bind(template_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(distinct_users, 20);
    assert_eq!(instance_count(&env, template_id).await, 20);
    assert_eq!(template_issued(&env, template_id).await, 20);

    let retry_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE action = 'coupon.tag_grant_retry' AND object_id = $1",
    )
    .bind(batch_id.to_string())
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(retry_logs, 1);

    env.cleanup().await;
}

#[tokio::test]
async fn retry_skips_release_budget_and_three_layer_dedup_holds() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let token = env
        .auth_token(7707, "marketing:coupon,marketing:read")
        .await;
    let template_id = create_template(&env, &token, "跳过预算释放", 100, 1).await;
    let tag_id = create_tag(&env, "skip").await;
    let users = seed_tag_users(&env, tag_id, 6).await;
    let batch_id = create_batch(&env, &token, template_id, tag_id, "k-skip-budget", None).await;
    execute_batch(&env, &token, template_id, batch_id).await;
    let d = poll_terminal(&env, &token, template_id, batch_id).await;
    assert_eq!(d["status"], "succeeded");

    // 4 个转 pending/failed（保留预算预留：issued_qty 保持 6），2 个 granted 不动
    build_partial_failed_batch(&env, &token, template_id, batch_id, 2, 2, 2).await;
    // users 排序与 item ORDER BY user_id 一致
    let kept_u0 = users[0];
    let kept_u1 = users[1];
    let missing_user = users[2];
    let owned_user = users[3];
    let limit_user = users[4];
    let grant_user = users[5];

    // 1) user_missing：用户被物理删除
    sqlx::query("DELETE FROM \"user\" WHERE id = $1")
        .bind(missing_user)
        .execute(&env.pool)
        .await
        .unwrap();
    // 2) already_owned：pending/failed 期间被其他渠道发放
    let (st, _) = req(
        &env,
        &token,
        Method::POST,
        &format!("/admin/marketing/coupons/{template_id}/grant"),
        Some(json!({"target": "users", "user_ids": [owned_user]})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    // 3) limit_reached：无实例但计数器已达 per_user_limit
    sqlx::query(
        "INSERT INTO coupon_claim_counter (template_id, user_id, claimed_qty, updated_at) VALUES ($1, $2, 1, now()) \
         ON CONFLICT (template_id, user_id) DO UPDATE SET claimed_qty = 1",
    )
    .bind(template_id)
    .bind(limit_user)
    .execute(&env.pool)
    .await
    .unwrap();

    let (st, r) = retry_batch(&env, &token, template_id, batch_id).await;
    assert_eq!(st, StatusCode::OK, "{r}");
    assert_eq!(r["status"], "running");
    let done = poll_terminal(&env, &token, template_id, batch_id).await;
    assert_eq!(done["status"], "succeeded", "{done}");
    assert_eq!(done["counters"]["granted"], 3);
    assert_eq!(done["counters"]["skipped"], 3);
    assert_eq!(done["counters"]["failed"], 0);
    assert_eq!(done["counters"]["pending"], 0);

    let skip_rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT user_id, skip_reason FROM coupon_tag_grant_item WHERE batch_id = $1 AND status = 'skipped' ORDER BY user_id",
    )
    .bind(batch_id)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        skip_rows,
        vec![
            (missing_user, "user_missing".to_string()),
            (owned_user, "already_owned".to_string()),
            (limit_user, "limit_reached".to_string()),
        ]
    );

    // 预算守恒：原预留 6，手工发 owned_user +1 → 7，3 次跳过各释放 1 → 最终 issued_qty=4，与实际实例数一致
    assert_eq!(template_issued(&env, template_id).await, 4);
    assert_eq!(instance_count(&env, template_id).await, 4);
    assert_eq!(done["snapshot"]["budget_reserved"], 3);
    let b_reserved: i32 =
        sqlx::query_scalar("SELECT budget_reserved FROM coupon_tag_grant_batch WHERE id = $1")
            .bind(batch_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(b_reserved, 3);

    // 被跳过的用户本渠道未多发券（owned_user 仅手工那 1 张，limit_user 0 张，grant_user 1 张）
    let cnt_for = |uid: i64| {
        let pool = env.pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>(
                "SELECT COUNT(*) FROM coupon_instance WHERE template_id = $1 AND user_id = $2",
            )
            .bind(template_id)
            .bind(uid)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    assert_eq!(cnt_for(missing_user).await, 0);
    assert_eq!(cnt_for(owned_user).await, 1);
    assert_eq!(cnt_for(limit_user).await, 0);
    assert_eq!(cnt_for(grant_user).await, 1);
    assert_eq!(cnt_for(kept_u0).await, 1);
    assert_eq!(cnt_for(kept_u1).await, 1);

    // 明细 skip_reason 过滤
    let (st, filtered) = req(
        &env,
        &token,
        Method::GET,
        &format!(
            "{}/items?status=skipped&skip_reason=limit_reached",
            batch_uri(template_id, batch_id)
        ),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(filtered["total"], 1);
    assert_eq!(filtered["items"][0]["user_id"], limit_user);
    assert_eq!(filtered["summary"]["skipped"], 3);

    env.cleanup().await;
}

#[tokio::test]
async fn blocked_retry_recheck_and_gate_block_reasons_and_50000_limit() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let token = env
        .auth_token(7708, "marketing:coupon,marketing:read")
        .await;

    // blocked 预算补足后 retry 成功
    let tpl = create_template(&env, &token, "补足预算券", 2, 1).await;
    let tag = create_tag(&env, "b-retry").await;
    seed_tag_users(&env, tag, 4).await;
    let batch_id = create_batch(&env, &token, tpl, tag, "k-blocked-retry", None).await;
    let (_, b1) = execute_batch(&env, &token, tpl, batch_id).await;
    assert_eq!(b1["status"], "blocked");
    assert_eq!(b1["block_reason_code"], "COUPON_TAG_BUDGET_INSUFFICIENT");

    // 预算仍不足 retry：保持 blocked、刷新快照、retry_count +1
    let (st, b2) = retry_batch(&env, &token, tpl, batch_id).await;
    assert_eq!(st, StatusCode::OK, "{b2}");
    assert_eq!(b2["status"], "blocked");
    assert_eq!(b2["retry_count"], 1);
    assert_eq!(b2["idempotent"], false);
    assert_eq!(b2["block_reason_code"], "COUPON_TAG_BUDGET_INSUFFICIENT");
    assert_eq!(instance_count(&env, tpl).await, 0);

    sqlx::query("UPDATE coupon_template SET total_qty = 10 WHERE id = $1")
        .bind(tpl)
        .execute(&env.pool)
        .await
        .unwrap();
    let (st, b3) = retry_batch(&env, &token, tpl, batch_id).await;
    assert_eq!(st, StatusCode::OK, "{b3}");
    assert_eq!(b3["status"], "running");
    assert_eq!(b3["retry_count"], 2);
    assert_eq!(b3["block_reason_code"], Value::Null);
    let d3 = poll_terminal(&env, &token, tpl, batch_id).await;
    assert_eq!(d3["status"], "succeeded");
    assert_eq!(instance_count(&env, tpl).await, 4);

    // 创建后改状态触发各闸门拦截原因
    let t_off = create_template(&env, &token, "闸门停用", 50, 1).await;
    let tag_off = create_tag(&env, "goff").await;
    seed_tag_users(&env, tag_off, 2).await;
    let bid_off = create_batch(&env, &token, t_off, tag_off, "k-off-gate", None).await;
    sqlx::query("UPDATE coupon_template SET status = 'disabled' WHERE id = $1")
        .bind(t_off)
        .execute(&env.pool)
        .await
        .unwrap();
    let (_, b) = execute_batch(&env, &token, t_off, bid_off).await;
    assert_eq!(b["block_reason_code"], "COUPON_OFF_SHELF");
    assert_eq!(b["status"], "blocked");

    let t_exp = create_template(&env, &token, "闸门过期", 50, 1).await;
    let bid_exp = create_batch(&env, &token, t_exp, tag_off, "k-exp-gate", None).await;
    sqlx::query("UPDATE coupon_template SET valid_to = '2026-12-10T00:00:00Z' WHERE id = $1")
        .bind(t_exp)
        .execute(&env.pool)
        .await
        .unwrap();
    let (_, b) = execute_batch(&env, &token, t_exp, bid_exp).await;
    assert_eq!(b["block_reason_code"], "COUPON_EXPIRED");

    let t_tag = create_template(&env, &token, "闸门标签", 50, 1).await;
    let tag_t = create_tag(&env, "gts").await;
    seed_tag_users(&env, tag_t, 2).await;
    let bid_tag = create_batch(&env, &token, t_tag, tag_t, "k-tag-dis-gate", None).await;
    sqlx::query("UPDATE user_tag SET status = 'disabled' WHERE id = $1")
        .bind(tag_t)
        .execute(&env.pool)
        .await
        .unwrap();
    let (_, b) = execute_batch(&env, &token, t_tag, bid_tag).await;
    assert_eq!(b["block_reason_code"], "TAG_DISABLED");
    // 重新启用标签后 retry 成功
    sqlx::query("UPDATE user_tag SET status = 'enabled' WHERE id = $1")
        .bind(tag_t)
        .execute(&env.pool)
        .await
        .unwrap();
    let (st, rb) = retry_batch(&env, &token, t_tag, bid_tag).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(rb["status"], "running");
    let db = poll_terminal(&env, &token, t_tag, bid_tag).await;
    assert_eq!(db["status"], "succeeded");

    let t_del = create_template(&env, &token, "闸门软删标签", 50, 1).await;
    let tag_del = create_tag(&env, "gdel").await;
    seed_tag_users(&env, tag_del, 2).await;
    let bid_del = create_batch(&env, &token, t_del, tag_del, "k-tag-del-gate", None).await;
    sqlx::query("UPDATE user_tag SET deleted_at = now(), status = 'disabled' WHERE id = $1")
        .bind(tag_del)
        .execute(&env.pool)
        .await
        .unwrap();
    let (_, b) = execute_batch(&env, &token, t_del, bid_del).await;
    assert_eq!(b["block_reason_code"], "TAG_NOT_FOUND");

    // eligible=0 拦截（标签成员全被移除）
    let tag_e0 = create_tag(&env, "ge0").await;
    seed_tag_users(&env, tag_e0, 2).await;
    let bid_e0 = create_batch(&env, &token, t_tag, tag_e0, "k-e0-gate", None).await;
    sqlx::query("DELETE FROM user_tag_member WHERE tag_id = $1")
        .bind(tag_e0)
        .execute(&env.pool)
        .await
        .unwrap();
    let (_, b) = execute_batch(&env, &token, t_tag, bid_e0).await;
    assert_eq!(b["block_reason_code"], "COUPON_TAG_NO_ELIGIBLE_USER");

    // 50000 上限：真实造 50001 个启用用户
    let big_tag = create_tag(&env, "big50k").await;
    seed_tag_users(&env, big_tag, 50_001).await;
    let t_big = create_template(&env, &token, "五万上限", 60_000, 1).await;
    let (st, p) = req(
        &env,
        &token,
        Method::GET,
        &preview_uri(t_big, big_tag),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{p}");
    assert_eq!(p["eligible_count"], 50_001);
    assert_eq!(p["within_batch_limit"], false);
    assert_eq!(p["sample_users"].as_array().unwrap().len(), 20);

    let (st, e) = req(
        &env,
        &token,
        Method::POST,
        &batches_uri(t_big),
        Some(json!({"tag_id": big_tag, "idempotency_key": "k-over-50k-create"})),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT, "{e}");
    assert_eq!(e["code"], "COUPON_TAG_BATCH_LIMIT_EXCEEDED");
    assert_eq!(e["details"]["eligible_count"], 50_001);
    assert_eq!(e["details"]["limit"], 50_000);

    // 执行闸门二次校验：创建时合法，执行前扩到 50001 → 整批 blocked
    let small_tag2 = create_tag(&env, "sm2").await;
    seed_tag_users(&env, small_tag2, 5).await;
    let bid_gate50k = create_batch(&env, &token, t_big, small_tag2, "k-over-50k-gate", None).await;
    sqlx::query("INSERT INTO user_tag_member (user_id, tag_id, source, matched_at) SELECT user_id, $2, 'manual', now() FROM user_tag_member WHERE tag_id = $1 ON CONFLICT DO NOTHING")
        .bind(big_tag)
        .bind(small_tag2)
        .execute(&env.pool)
        .await
        .unwrap();
    let (_, b50k) = execute_batch(&env, &token, t_big, bid_gate50k).await;
    assert_eq!(b50k["status"], "blocked");
    assert_eq!(b50k["block_reason_code"], "COUPON_TAG_BATCH_LIMIT_EXCEEDED");
    assert_eq!(instance_count(&env, t_big).await, 0);

    env.cleanup().await;
}

#[tokio::test]
async fn state_machine_illegal_transitions_and_concurrent_execute_and_retry() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let token = env
        .auth_token(7709, "marketing:coupon,marketing:read")
        .await;
    let tpl = create_template(&env, &token, "状态机券", 500, 1).await;
    let tag = create_tag(&env, "sm").await;
    seed_tag_users(&env, tag, 40).await;

    // pending retry → 409 COUPON_TAG_BATCH_NOT_RETRYABLE 且不改状态
    let pending_b = create_batch(&env, &token, tpl, tag, "k-pending-retry", None).await;
    let (st, e) = retry_batch(&env, &token, tpl, pending_b).await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(e["code"], "COUPON_TAG_BATCH_NOT_RETRYABLE");
    let (_, after_p) = req(&env, &token, Method::GET, &batch_uri(tpl, pending_b), None).await;
    assert_eq!(after_p["status"], "pending");
    assert_eq!(after_p["retry_count"], 0);

    // 并发 12 个 execute：仅 1 个非幂等，发放恰好 40 张
    let mut handles = Vec::new();
    for _ in 0..12 {
        let router = env.router.clone();
        let token = token.clone();
        let uri = format!("{}/execute", batch_uri(tpl, pending_b));
        handles.push(tokio::spawn(async move {
            req_with(&router, &token, Method::POST, &uri, None).await
        }));
    }
    let mut non_idem = 0;
    for h in handles {
        let (st, b) = h.await.unwrap();
        assert_eq!(st, StatusCode::OK, "{b}");
        if b["idempotent"] == false {
            non_idem += 1;
            assert_eq!(b["status"], "running");
        } else {
            assert!(matches!(
                b["status"].as_str(),
                Some("running" | "succeeded")
            ));
        }
    }
    assert_eq!(non_idem, 1);
    let done = poll_terminal(&env, &token, tpl, pending_b).await;
    assert_eq!(done["status"], "succeeded");
    assert_eq!(instance_count(&env, tpl).await, 40);

    // 已 succeeded 再 execute 幂等
    let (st, ex2) = execute_batch(&env, &token, tpl, pending_b).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ex2["idempotent"], true);
    assert_eq!(ex2["status"], "succeeded");

    // partial_failed 调 execute 不续发、不改状态（仅 retry 续发）
    let tag_pf = create_tag(&env, "smpf").await;
    seed_tag_users(&env, tag_pf, 30).await;
    let pf_b = create_batch(&env, &token, tpl, tag_pf, "k-pf-exec", None).await;
    execute_batch(&env, &token, tpl, pf_b).await;
    poll_terminal(&env, &token, tpl, pf_b).await;
    build_partial_failed_batch(&env, &token, tpl, pf_b, 10, 10, 10).await;
    let (st, ex_pf) = execute_batch(&env, &token, tpl, pf_b).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ex_pf["idempotent"], true);
    assert_eq!(ex_pf["status"], "partial_failed");
    tokio::time::sleep(Duration::from_millis(200)).await;
    let (_, still_pf) = req(&env, &token, Method::GET, &batch_uri(tpl, pf_b), None).await;
    assert_eq!(still_pf["status"], "partial_failed");
    assert_eq!(still_pf["counters"]["granted"], 10);

    // 并发 12 个 retry 同一 partial_failed 批次：状态机互斥，retry_count 只 +1、无重复发券
    let mut retry_handles = Vec::new();
    for _ in 0..12 {
        let router = env.router.clone();
        let token = token.clone();
        let uri = format!("{}/retry", batch_uri(tpl, pf_b));
        retry_handles.push(tokio::spawn(async move {
            req_with(&router, &token, Method::POST, &uri, None).await
        }));
    }
    for h in retry_handles {
        let (st, b) = h.await.unwrap();
        assert_eq!(st, StatusCode::OK, "{b}");
    }
    let pf_done = poll_terminal(&env, &token, tpl, pf_b).await;
    assert_eq!(pf_done["status"], "succeeded", "{pf_done}");
    assert_eq!(pf_done["retry_count"], 1, "并发 retry 只推进一次状态迁移");
    assert_eq!(pf_done["counters"]["granted"], 30);
    assert_eq!(instance_count(&env, tpl).await, 40 + 30);
    let dup_users: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM (SELECT user_id FROM coupon_instance WHERE template_id = $1 GROUP BY user_id HAVING COUNT(*) > 1) d",
    )
    .bind(tpl)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(dup_users, 0);

    env.cleanup().await;
}

#[tokio::test]
async fn stale_running_recovery_and_advisory_lock_guard() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let token = env
        .auth_token(7710, "marketing:coupon,marketing:read")
        .await;
    let tpl = create_template(&env, &token, "stale券", 100, 1).await;
    let tag = create_tag(&env, "stale").await;
    let users = seed_tag_users(&env, tag, 10).await;

    // 契约 advisory lock key 为全局字符串 'marketing:coupon_tag_grant:' || batch_id（跨 schema 同数字会争用全局锁），
    // 本用例为外部持锁断言构造进程内唯一的超大 batch_id，彻底避开并行 schema 的批次 ID 区间。
    let batch_id = 9_000_000_000_i64 + next_seq() * 1000;
    sqlx::query(
        "INSERT INTO coupon_tag_grant_batch (id, template_id, tag_id, tag_name, status, idempotency_key, \
         preview_member_count, preview_eligible_count, total_count, budget_reserved, started_at, \
         created_by, created_by_name, created_at, updated_at) \
         VALUES ($1, $2, $3, 'stale', 'running', $4, 10, 10, 10, 10, $5, 7710, '测试', $5, $5)",
    )
    .bind(batch_id)
    .bind(tpl)
    .bind(tag)
    .bind(format!("k-stale-run-{}", next_seq()))
    .bind(fixed_now())
    .execute(&env.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO coupon_tag_grant_item (batch_id, template_id, user_id, status, created_at, updated_at) \
         SELECT $1, $2, u, 'pending', $3, $3 FROM unnest($4::bigint[]) u",
    )
    .bind(batch_id)
    .bind(tpl)
    .bind(fixed_now())
    .bind(&users)
    .execute(&env.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE coupon_template SET issued_qty = 10 WHERE id = $1")
        .bind(tpl)
        .execute(&env.pool)
        .await
        .unwrap();

    // A. 心跳未超 5 分钟（FixedClock now == updated_at）→ 不回收、返回 idempotent=true
    let (st, r1) = retry_batch(&env, &token, tpl, batch_id).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(r1["idempotent"], true);
    assert_eq!(r1["status"], "running");
    assert_eq!(r1["retry_count"], 0);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(instance_count(&env, tpl).await, 0);

    // B. 心跳超 5 分钟但外部持有批次 advisory lock → 不回收
    sqlx::query("UPDATE coupon_tag_grant_batch SET updated_at = $2 WHERE id = $1")
        .bind(batch_id)
        .bind(fixed_now() - chrono::Duration::minutes(10))
        .execute(&env.pool)
        .await
        .unwrap();
    let mut lock_conn = env.pool.acquire().await.unwrap();
    let locked: bool = sqlx::query_scalar(
        "SELECT pg_try_advisory_lock(hashtext('marketing:coupon_tag_grant:' || $1))",
    )
    .bind(batch_id.to_string())
    .fetch_one(&mut *lock_conn)
    .await
    .unwrap();
    assert!(locked, "测试连接成功持有批次 advisory lock");
    let (st, r2) = retry_batch(&env, &token, tpl, batch_id).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        r2["idempotent"], true,
        "外部持锁时 stale running 不回收: {r2}"
    );
    assert_eq!(r2["retry_count"], 0);
    let _: bool = sqlx::query_scalar(
        "SELECT pg_advisory_unlock(hashtext('marketing:coupon_tag_grant:' || $1))",
    )
    .bind(batch_id.to_string())
    .fetch_one(&mut *lock_conn)
    .await
    .unwrap();
    drop(lock_conn);

    // C. 无锁持有者的 stale running → 回收续发，且不重复预留预算
    let (st, r3) = retry_batch(&env, &token, tpl, batch_id).await;
    assert_eq!(st, StatusCode::OK, "{r3}");
    assert_eq!(r3["idempotent"], false);
    assert_eq!(r3["status"], "running");
    assert_eq!(r3["retry_count"], 1);
    let done = poll_terminal(&env, &token, tpl, batch_id).await;
    assert_eq!(done["status"], "succeeded", "{done}");
    assert_eq!(done["counters"]["granted"], 10);
    assert_eq!(instance_count(&env, tpl).await, 10);
    assert_eq!(template_issued(&env, tpl).await, 10);

    env.cleanup().await;
}

#[tokio::test]
async fn cross_batch_and_other_channels_uniqueness_and_no_oversell() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let token = env
        .auth_token(7711, "marketing:coupon,marketing:read")
        .await;
    // per_user_limit 故意设 5：仅靠 counter 不会挡住第二张，验证「按标签每人最多 1 张」口径
    let tpl = create_template(&env, &token, "跨批次券", 100, 5).await;
    let t1 = create_tag(&env, "t1").await;
    let users1 = seed_tag_users(&env, t1, 6).await;
    let t2 = create_tag(&env, "t2").await;
    let extra = seed_plain_users(&env, 3).await;
    add_members(
        &env,
        t2,
        &[
            users1[3], users1[4], users1[5], extra[0], extra[1], extra[2],
        ],
    )
    .await;

    let b1 = create_batch(&env, &token, tpl, t1, "k-xb-1", None).await;
    execute_batch(&env, &token, tpl, b1).await;
    assert_eq!(
        poll_terminal(&env, &token, tpl, b1).await["status"],
        "succeeded"
    );

    // t2 预览：重叠 3 人计入 already_owned（尽管 per_user_limit=5 未达限领）
    let (st, p2) = req(&env, &token, Method::GET, &preview_uri(tpl, t2), None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(p2["already_owned_count"], 3);
    assert_eq!(p2["history_item_count"], 0);
    assert_eq!(p2["eligible_count"], 3);

    let b2 = create_batch(&env, &token, tpl, t2, "k-xb-2", None).await;
    execute_batch(&env, &token, tpl, b2).await;
    assert_eq!(
        poll_terminal(&env, &token, tpl, b2).await["status"],
        "succeeded"
    );

    let total_inst = instance_count(&env, tpl).await;
    let distinct_users: i64 = sqlx::query_scalar(
        "SELECT COUNT(DISTINCT user_id) FROM coupon_instance WHERE template_id = $1",
    )
    .bind(tpl)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(total_inst, 9);
    assert_eq!(distinct_users, 9, "同模板同用户在按标签渠道跨批次至多 1 张");

    // uk_coupon_tag_item_template_user 唯一约束直接验证
    let dup_item = sqlx::query(
        "INSERT INTO coupon_tag_grant_item (batch_id, template_id, user_id, status, created_at, updated_at) \
         VALUES ($1, $2, $3, 'pending', now(), now())",
    )
    .bind(b2)
    .bind(tpl)
    .bind(users1[0])
    .execute(&env.pool)
    .await;
    assert!(
        dup_item.is_err(),
        "uk_coupon_tag_item_template_user 拒绝同模板同用户第二条明细"
    );

    // 与手动发放 / 小程序领取并发不超发、不超预算
    let tpl2 = create_template(&env, &token, "并发预算券", 10, 2).await;
    let t3 = create_tag(&env, "t3").await;
    let u3 = seed_tag_users(&env, t3, 12).await;
    let mut mp_tokens = Vec::new();
    for i in 0..8 {
        let (mt, _) = mp_login_user(
            &env,
            &format!("race-openid-{i}-{}", next_seq()),
            &format!("1380000{:04}", i + 1),
        )
        .await;
        mp_tokens.push(mt);
    }
    let b3 = create_batch(&env, &token, tpl2, t3, "k-race-budget", None).await;
    let tag_router = env.router.clone();
    let tag_token = token.clone();
    let tag_exec = tokio::spawn(async move {
        req_with(
            &tag_router,
            &tag_token,
            Method::POST,
            &format!("{}/execute", batch_uri(tpl2, b3)),
            None,
        )
        .await
    });
    let mut mp_handles = Vec::new();
    for mt in mp_tokens {
        let router = env.router.clone();
        mp_handles.push(tokio::spawn(async move {
            req_with(
                &router,
                &mt,
                Method::POST,
                &format!("/api/coupons/{tpl2}/claim"),
                None,
            )
            .await
        }));
    }
    let manual_router = env.router.clone();
    let manual_token = token.clone();
    let manual_uids = u3[8..].to_vec();
    let manual = tokio::spawn(async move {
        req_with(
            &manual_router,
            &manual_token,
            Method::POST,
            &format!("/admin/marketing/coupons/{tpl2}/grant"),
            Some(json!({"target": "users", "user_ids": manual_uids})),
        )
        .await
    });
    let (st, _) = tag_exec.await.unwrap();
    assert_eq!(st, StatusCode::OK);
    for h in mp_handles {
        let _ = h.await.unwrap();
    }
    let _ = manual.await.unwrap();
    // 等待批次终态
    let final_b3 = poll_terminal(&env, &token, tpl2, b3).await;
    let issued: i32 = template_issued(&env, tpl2).await;
    let inst_cnt = instance_count(&env, tpl2).await;
    assert!(
        issued <= 10,
        "并发后 issued_qty 不超 total_qty=10: {issued}"
    );
    assert_eq!(inst_cnt, issued as i64, "实例总数与 issued_qty 对账一致");
    let _ = final_b3;

    // 旧 /grant target=tag 仍 400 VALIDATION_ERROR（契约保持）
    let (st, old) = req(
        &env,
        &token,
        Method::POST,
        &format!("/admin/marketing/coupons/{tpl}/grant"),
        Some(json!({"target": "tag", "tag_id": t1})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(old["code"], "VALIDATION_ERROR");

    env.cleanup().await;
}

#[tokio::test]
async fn permissions_401_403_denied_logs_and_no_new_permission_seeds() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let full = env
        .auth_token(7720, "marketing:coupon,marketing:read")
        .await;
    let read_only = env.auth_token(7721, "marketing:read").await;
    let write_only = env.auth_token(7722, "marketing:coupon").await;
    let other_perm = env.auth_token(7723, "tag:read").await;

    let tpl = create_template(&env, &full, "权限券", 20, 1).await;
    let tag = create_tag(&env, "perm").await;
    seed_tag_users(&env, tag, 3).await;
    let batch_id = create_batch(&env, &full, tpl, tag, "k-perm-base", None).await;
    let detail = batch_uri(tpl, batch_id);
    let items = format!("{detail}/items");
    let export = format!("{detail}/items/export");
    let preview = preview_uri(tpl, tag);
    let batches = batches_uri(tpl);

    // 未登录全部 401 UNAUTHORIZED
    for (method, uri, body) in [
        (Method::GET, preview.clone(), None),
        (
            Method::POST,
            batches.clone(),
            Some(json!({"tag_id": tag, "idempotency_key": "unauth"})),
        ),
        (Method::POST, format!("{detail}/execute"), None),
        (Method::GET, detail.clone(), None),
        (Method::GET, batches.clone(), None),
        (Method::POST, format!("{detail}/retry"), None),
        (Method::GET, items.clone(), None),
        (Method::GET, export.clone(), None),
    ] {
        let (st, b) = req(&env, "invalid-token-xyz", method, &uri, body).await;
        assert_eq!(st, StatusCode::UNAUTHORIZED, "{uri}: {b}");
        assert_eq!(b["code"], "UNAUTHORIZED");
    }

    // 仅 marketing:read：写接口 403 FORBIDDEN 且写失败日志
    for (uri, body) in [
        (
            batches.clone(),
            json!({"tag_id": tag, "idempotency_key": "deny-create"}),
        ),
        (format!("{detail}/execute"), Value::Null),
        (format!("{detail}/retry"), Value::Null),
    ] {
        let body_opt = if body.is_null() { None } else { Some(body) };
        let (st, b) = req(&env, &read_only, Method::POST, &uri, body_opt).await;
        assert_eq!(st, StatusCode::FORBIDDEN, "{uri}: {b}");
        assert_eq!(b["code"], "FORBIDDEN");
    }
    let denied_logs: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM operation_log WHERE result = 0 AND error_code = 'FORBIDDEN' AND actor_id = 7721 AND action LIKE 'coupon.tag_grant_%'",
    )
    .fetch_all(&env.pool)
    .await
    .unwrap();
    for expected in [
        "coupon.tag_grant_create",
        "coupon.tag_grant_execute",
        "coupon.tag_grant_retry",
    ] {
        assert!(
            denied_logs.iter().any(|a| a == expected),
            "403 失败日志包含 {expected}: {denied_logs:?}"
        );
    }

    // 仅 marketing:read：读接口全部可用
    for uri in [
        preview.clone(),
        detail.clone(),
        batches.clone(),
        items.clone(),
        export.clone(),
    ] {
        let (st, _) = req(&env, &read_only, Method::GET, &uri, None).await;
        assert_eq!(st, StatusCode::OK, "marketing:read 可读 {uri}");
    }

    // 仅 marketing:coupon（无 marketing:read）：读接口 403 FORBIDDEN
    for uri in [
        preview.clone(),
        detail.clone(),
        batches.clone(),
        items.clone(),
        export.clone(),
    ] {
        let (st, b) = req(&env, &write_only, Method::GET, &uri, None).await;
        assert_eq!(
            st,
            StatusCode::FORBIDDEN,
            "marketing:coupon 不可读 {uri}: {b}"
        );
        assert_eq!(b["code"], "FORBIDDEN");
    }
    // 完全无营销权限：8 个接口全部 403
    for (m, uri) in [
        (Method::GET, preview.clone()),
        (Method::POST, batches.clone()),
        (Method::POST, format!("{detail}/execute")),
        (Method::GET, detail.clone()),
        (Method::GET, batches.clone()),
        (Method::POST, format!("{detail}/retry")),
        (Method::GET, items.clone()),
        (Method::GET, export.clone()),
    ] {
        let (st, _) = req(&env, &other_perm, m, &uri, None).await;
        assert_eq!(st, StatusCode::FORBIDDEN);
    }
    // decoration:edit 也不能读按标签发券（契约固定 marketing:read）
    let deco = env.auth_token(7724, "decoration:edit").await;
    let (st, _) = req(&env, &deco, Method::GET, &preview, None).await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // 权限码与种子未新增
    let weird_perms: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM permission WHERE code LIKE '%tag-grant%' OR code LIKE '%coupon_tag%' OR code LIKE '%coupon:tag%'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(weird_perms, 0);
    for existing in ["marketing:read", "marketing:coupon"] {
        let c: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM permission WHERE code = $1")
            .bind(existing)
            .fetch_one(&env.pool)
            .await
            .unwrap();
        assert_eq!(c, 1);
    }

    env.cleanup().await;
}

#[tokio::test]
async fn items_pagination_filters_csv_export_and_cross_template_scoping() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let token = env
        .auth_token(7730, "marketing:coupon,marketing:read")
        .await;
    let tpl = create_template(&env, &token, "导出券", 50, 1).await;
    let other_tpl = create_template(&env, &token, "其他模板", 50, 1).await;
    let tag = create_tag(&env, "exp").await;
    let users = seed_tag_users(&env, tag, 6).await;
    // 特殊字符昵称测试 CSV 转义（逗号、双引号、换行）
    sqlx::query("UPDATE \"user\" SET nickname = $2 WHERE id = $1")
        .bind(users[1])
        .bind("含,逗\"号\n换行")
        .execute(&env.pool)
        .await
        .unwrap();

    let batch_id = create_batch(&env, &token, tpl, tag, "k-csv-batch", None).await;
    execute_batch(&env, &token, tpl, batch_id).await;
    poll_terminal(&env, &token, tpl, batch_id).await;

    // 分页与排序
    let (st, p1) = req(
        &env,
        &token,
        Method::GET,
        &format!("{}/items?page=1&page_size=2", batch_uri(tpl, batch_id)),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(p1["total"], 6);
    assert_eq!(p1["page"], 1);
    assert_eq!(p1["page_size"], 2);
    assert_eq!(p1["has_more"], true);
    assert_eq!(p1["items"].as_array().unwrap().len(), 2);
    let (_, p3) = req(
        &env,
        &token,
        Method::GET,
        &format!("{}/items?page=3&page_size=2", batch_uri(tpl, batch_id)),
        None,
    )
    .await;
    assert_eq!(p3["has_more"], false);
    assert_eq!(p3["items"].as_array().unwrap().len(), 2);
    let (_, p500) = req(
        &env,
        &token,
        Method::GET,
        &format!("{}/items?page_size=500", batch_uri(tpl, batch_id)),
        None,
    )
    .await;
    assert_eq!(p500["page_size"], 100, "越界 page_size clamp 到 100");
    let (_, p0) = req(
        &env,
        &token,
        Method::GET,
        &format!("{}/items?page=0&page_size=0", batch_uri(tpl, batch_id)),
        None,
    )
    .await;
    assert_eq!(p0["page"], 1);
    assert_eq!(p0["page_size"], 1);

    // user_id 过滤
    let (st, by_user) = req(
        &env,
        &token,
        Method::GET,
        &format!("{}/items?user_id={}", batch_uri(tpl, batch_id), users[2]),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(by_user["total"], 1);
    assert_eq!(by_user["items"][0]["user_id"], users[2]);
    assert_eq!(by_user["summary"]["total"], 6, "summary 为整批统计");

    // 非法过滤/分页参数 → 400 VALIDATION_ERROR + field
    for (qs, field) in [
        ("status=bogus", "status"),
        ("skip_reason=bad", "skip_reason"),
        ("user_id=abc", "user_id"),
        ("user_id=0", "user_id"),
        ("page=abc", "page"),
        ("page_size=xyz", "page_size"),
    ] {
        let (st, e) = req(
            &env,
            &token,
            Method::GET,
            &format!("{}/items?{qs}", batch_uri(tpl, batch_id)),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{qs}: {e}");
        assert_eq!(e["code"], "VALIDATION_ERROR");
        assert_eq!(e["field"], field);
    }
    let (st, le) = req(
        &env,
        &token,
        Method::GET,
        &format!("{}/items/export?status=bogus", batch_uri(tpl, batch_id)),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(le["field"], "status");
    // 参数非法 400 的导出请求不写读审计日志
    let export_logs_before: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE action = 'coupon.tag_grant_export' AND result = 1",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        export_logs_before, 0,
        "非法参数导出被拒绝时不写成功审计日志"
    );

    // 放入一个专属昵称哨兵，用于断言审计日志不记录用户名单明文
    sqlx::query("UPDATE \"user\" SET nickname = '日志禁入敏感昵称哨兵' WHERE id = $1")
        .bind(users[3])
        .execute(&env.pool)
        .await
        .unwrap();

    // CSV 导出：响应头、固定列、行数、转义、时间格式、无手机号、写一条读审计日志
    let (st, headers, bytes) = raw_request(
        &env.router,
        Method::GET,
        &format!("{}/items/export", batch_uri(tpl, batch_id)),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        headers.get("content-type").unwrap(),
        "text/csv; charset=utf-8"
    );
    assert_eq!(
        headers.get("content-disposition").unwrap(),
        &format!("attachment; filename=\"coupon-tag-grant-{batch_id}.csv\"")
    );
    let csv = String::from_utf8(bytes).unwrap();
    assert_eq!(
        csv.split('\n').next().unwrap(),
        "batch_id,template_id,user_id,user_no,nickname,status,skip_reason,error_code,error_message,instance_id,grant_id,attempts,processed_at"
    );
    assert!(
        csv.contains("\"含,逗\"\"号\n换行\""),
        "含逗号/引号/换行正确转义: {csv}"
    );
    assert!(!csv.contains("138****"), "CSV 不含手机号");
    let records = parse_csv(&csv);
    assert_eq!(records.len(), 7, "1 表头 + 6 条记录（含内嵌换行昵称）");
    for rec in &records {
        assert_eq!(rec.len(), 13, "每条记录 13 列: {rec:?}");
    }
    let special = records
        .iter()
        .find(|r| r[2] == users[1].to_string())
        .expect("找到特殊昵称用户行");
    assert_eq!(special[4], "含,逗\"号\n换行", "CSV 解析还原原始昵称");
    for rec in &records[1..] {
        assert_eq!(rec[0], batch_id.to_string());
        assert_eq!(rec[1], tpl.to_string());
        assert_eq!(rec[5], "granted");
        let ts = &rec[12];
        assert_eq!(ts.len(), 19, "processed_at 为 YYYY-MM-DD HH:mm:ss: {ts}");
        assert_eq!(&ts[4..5], "-");
        assert_eq!(&ts[7..8], "-");
        assert_eq!(&ts[10..11], " ");
        assert_eq!(&ts[13..14], ":");
        assert_eq!(&ts[16..17], ":");
    }
    let export_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE action = 'coupon.tag_grant_export' AND result = 1",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(export_logs, 1, "导出成功后产生 1 条读审计日志");
    let (log_obj_type, log_obj_id, log_label, log_after): (
        String,
        Option<String>,
        Option<String>,
        Option<Value>,
    ) = sqlx::query_as(
        "SELECT object_type, object_id, object_label, after_json FROM operation_log \
         WHERE action = 'coupon.tag_grant_export' AND result = 1 ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(log_obj_type, "coupon_tag_grant_batch");
    assert_eq!(log_obj_id.as_deref(), Some(batch_id.to_string().as_str()));
    let log_label_text = log_label.unwrap_or_default();
    assert!(!log_label_text.contains("日志禁入敏感昵称哨兵"));
    let log_after = log_after.expect("导出审计日志 after_json 非空");
    assert_eq!(log_after["template_id"], tpl);
    assert_eq!(log_after["batch_id"], batch_id);
    assert_eq!(log_after["tag_id"], tag);
    assert_eq!(log_after["export_count"], 6);
    assert!(!log_after["tag_name"].as_str().unwrap_or("").is_empty());
    let log_after_text = log_after.to_string();
    for forbidden in ["日志禁入敏感昵称哨兵", "user_id", "user_no", "nickname"] {
        assert!(
            !log_after_text.contains(forbidden),
            "导出审计日志不得包含用户名单字段/明文 {forbidden}: {log_after_text}"
        );
    }

    // 带筛选条件的导出同样记录一条读审计，export_count 为筛选后实际导出条数（此处 status=skipped 为 0 条）
    let (st, headers_f, _) = raw_request(
        &env.router,
        Method::GET,
        &format!("{}/items/export?status=skipped", batch_uri(tpl, batch_id)),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        headers_f.get("content-type").unwrap(),
        "text/csv; charset=utf-8"
    );
    let filtered_log_after: Option<Value> = sqlx::query_scalar(
        "SELECT after_json FROM operation_log WHERE action = 'coupon.tag_grant_export' AND result = 1 ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let filtered_log_after = filtered_log_after.unwrap();
    assert_eq!(filtered_log_after["export_count"], 0);
    assert_eq!(filtered_log_after["status"], "skipped");
    assert_eq!(filtered_log_after["template_id"], tpl);
    assert_eq!(filtered_log_after["batch_id"], batch_id);
    assert_eq!(filtered_log_after["tag_id"], tag);

    // 批次列表：状态过滤、id DESC、分页、非法 status（用新标签避免全部已持有）
    let tag_list_new = create_tag(&env, "exp2").await;
    seed_tag_users(&env, tag_list_new, 2).await;
    let b_pending = create_batch(&env, &token, tpl, tag_list_new, "k-list-p1", None).await;
    let (st, list) = req(
        &env,
        &token,
        Method::GET,
        &format!("{}?status=succeeded", batches_uri(tpl)),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(list["total"], 1);
    assert_eq!(list["items"][0]["id"], batch_id);
    let (_, list_pending) = req(
        &env,
        &token,
        Method::GET,
        &format!("{}?status=pending", batches_uri(tpl)),
        None,
    )
    .await;
    assert_eq!(list_pending["total"], 1);
    assert_eq!(list_pending["items"][0]["id"], b_pending);
    assert_eq!(list_pending["items"][0]["idempotent"], false);
    let (st, le2) = req(
        &env,
        &token,
        Method::GET,
        &format!("{}?status=weird", batches_uri(tpl)),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(le2["field"], "status");

    // 跨模板访问统一 404 COUPON_TAG_BATCH_NOT_FOUND（不泄露）
    for (m, path) in [
        (Method::GET, batch_uri(other_tpl, batch_id)),
        (
            Method::POST,
            format!("{}/execute", batch_uri(other_tpl, batch_id)),
        ),
        (
            Method::POST,
            format!("{}/retry", batch_uri(other_tpl, batch_id)),
        ),
        (
            Method::GET,
            format!("{}/items", batch_uri(other_tpl, batch_id)),
        ),
        (
            Method::GET,
            format!("{}/items/export", batch_uri(other_tpl, batch_id)),
        ),
    ] {
        let (st, e) = req(&env, &token, m, &path, None).await;
        assert_eq!(st, StatusCode::NOT_FOUND, "{path}: {e}");
        assert_eq!(
            e["code"], "COUPON_TAG_BATCH_NOT_FOUND",
            "path={path} body={e}"
        );
    }
    let (st, e) = req(&env, &token, Method::GET, &batch_uri(tpl, 99_999_999), None).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(e["code"], "COUPON_TAG_BATCH_NOT_FOUND");

    // 跨模板 404 导出尝试不写成功导出审计日志（仍只有上述 2 次成功导出）
    let export_logs_final: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE action = 'coupon.tag_grant_export' AND result = 1 AND object_id = $1",
    )
    .bind(batch_id.to_string())
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        export_logs_final, 2,
        "404/400 导出失败请求不产生成功读审计日志"
    );

    env.cleanup().await;
}

#[tokio::test]
async fn multi_chunk_1200_users_progress_consistency_and_export_count() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let token = env
        .auth_token(7740, "marketing:coupon,marketing:read")
        .await;
    let tpl = create_template(&env, &token, "多块券", 2000, 1).await;
    let tag = create_tag(&env, "mc1200").await;
    seed_tag_users(&env, tag, 1200).await;
    let batch_id = create_batch(&env, &token, tpl, tag, "k-mc-1200", None).await;
    let (st, run) = execute_batch(&env, &token, tpl, batch_id).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(run["status"], "running");

    // 轮询观察进度单调推进且心跳/计数自洽
    let mut last_processed = 0i64;
    loop {
        let (_, b) = req(&env, &token, Method::GET, &batch_uri(tpl, batch_id), None).await;
        let c = &b["counters"];
        let processed = c["processed"].as_i64().unwrap();
        let total = c["total"].as_i64().unwrap();
        assert_eq!(c["pending"].as_i64().unwrap(), total - processed);
        assert_eq!(
            c["granted"].as_i64().unwrap()
                + c["failed"].as_i64().unwrap()
                + c["skipped"].as_i64().unwrap(),
            processed
        );
        assert!(
            processed >= last_processed,
            "processed 单调不减: {processed} vs {last_processed}"
        );
        last_processed = processed;
        if matches!(
            b["status"].as_str(),
            Some("succeeded" | "partial_failed" | "blocked")
        ) {
            assert_eq!(b["status"], "succeeded");
            assert_eq!(c["granted"], 1200);
            assert_eq!(total, 1200);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(instance_count(&env, tpl).await, 1200);
    assert_eq!(template_issued(&env, tpl).await, 1200);

    let (_, items) = req(
        &env,
        &token,
        Method::GET,
        &format!("{}/items?page_size=100", batch_uri(tpl, batch_id)),
        None,
    )
    .await;
    assert_eq!(items["total"], 1200);
    assert_eq!(items["summary"]["granted"], 1200);
    assert_eq!(items["has_more"], true);

    let (st, headers, bytes) = raw_request(
        &env.router,
        Method::GET,
        &format!("{}/items/export", batch_uri(tpl, batch_id)),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(headers.contains_key("content-disposition"));
    let csv = String::from_utf8(bytes).unwrap();
    assert_eq!(csv.lines().count(), 1201, "1200 行数据 + 1 行表头");

    env.cleanup().await;
}

#[tokio::test]
async fn tag_reference_gateway_real_wiring_blocks_delete_and_merge() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    // 直接使用 AppState 默认 assemble 的 tags 服务（state.rs 已替换为 SqlCouponTagReferenceGateway），
    // 仅注入 schema 池一致的 marketing_service 与显式真实网关 tags 双保险验证 state.rs 默认装配。
    let prod_default_state = AppState::new_with_services(
        env.service.clone(),
        env.inventory_service.clone(),
        env.asset_service.clone(),
    )
    .with_marketing_service(env.marketing_service.clone());
    let prod_router = build_router(prod_default_state);

    let token = env
        .auth_token(7750, "marketing:coupon,marketing:read,tag:manage")
        .await;
    let tpl_b = create_template(&env, &token, "引用券B", 20, 1).await;
    let tag_src = create_tag(&env, "refsrc").await;
    let tag_dst = create_tag(&env, "refdst").await;
    seed_tag_users(&env, tag_src, 4).await;

    // 未引用标签可正常 merge-preview
    let (st, _) = req_with(
        &prod_router,
        &token,
        Method::GET,
        &format!("/admin/tags/{tag_src}/merge-preview?target_tag_id={tag_dst}"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "未引用标签可预览合并");

    // 批次 1：budget 不足触发 blocked（已拦截批次也算引用）；另有 2 个不同模板的引用批次验证 DISTINCT
    let small_tpl = create_template(&env, &token, "小库存券", 1, 1).await;
    let blocked_b = create_batch(&env, &token, small_tpl, tag_src, "k-ref-blocked", None).await;
    let (_, bb) = execute_batch(&env, &token, small_tpl, blocked_b).await;
    assert_eq!(bb["status"], "blocked");
    let mid_tpl = create_template(&env, &token, "引用券C", 20, 1).await;
    create_batch(&env, &token, mid_tpl, tag_src, "k-ref-tplb", None).await;
    create_batch(&env, &token, tpl_b, tag_src, "k-ref-tplc", None).await;

    // 删除 → 409 TAG_IN_USE（含 blocked 批次引用），返回引用模板去重
    let (st, del_err) = req_with(
        &prod_router,
        &token,
        Method::DELETE,
        &format!("/admin/tags/{tag_src}"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT, "{del_err}");
    assert_eq!(del_err["code"], "TAG_IN_USE");
    let refs = del_err["details"]["references"]
        .as_array()
        .expect("references array");
    assert!(
        refs.iter().any(|r| r["template_id"] == small_tpl),
        "blocked 批次模板在引用列表中: {del_err}"
    );
    let mut tids: Vec<i64> = refs
        .iter()
        .map(|r| r["template_id"].as_i64().unwrap())
        .collect();
    tids.sort();
    tids.dedup();
    assert_eq!(tids.len(), refs.len(), "引用模板去重");

    // merge-preview → 409 TAG_IN_USE
    let (st, mp_err) = req_with(
        &prod_router,
        &token,
        Method::GET,
        &format!("/admin/tags/{tag_src}/merge-preview?target_tag_id={tag_dst}"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(mp_err["code"], "TAG_IN_USE");

    // merge confirm=true → 409 TAG_IN_USE
    let (st, mg_err) = req_with(
        &prod_router,
        &token,
        Method::POST,
        &format!("/admin/tags/{tag_src}/merge"),
        Some(json!({"target_tag_id": tag_dst, "confirm": true})),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(mg_err["code"], "TAG_IN_USE");

    // 同样验证环境 router 注入真实网关后一致
    let custom_tags = Arc::new(TagService::new(TagServiceDeps {
        pool: env.pool.clone(),
        clock: env.tag_clock.clone(),
        coupon_refs: Arc::new(SqlCouponTagReferenceGateway::new(env.pool.clone())),
    }));
    let custom_state = AppState::new_with_services(
        env.service.clone(),
        env.inventory_service.clone(),
        env.asset_service.clone(),
    )
    .with_marketing_service(env.marketing_service.clone())
    .with_tag_service(custom_tags);
    let custom_router = build_router(custom_state);
    let (st, e2) = req_with(
        &custom_router,
        &token,
        Method::DELETE,
        &format!("/admin/tags/{tag_src}"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(e2["code"], "TAG_IN_USE");

    // 完全无批次引用的干净标签仍可正常删除
    let clean_tag = create_tag(&env, "cleanref").await;
    let (st, _) = req_with(
        &prod_router,
        &token,
        Method::DELETE,
        &format!("/admin/tags/{clean_tag}"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "无批次引用的标签可正常删除");

    env.cleanup().await;
}

use std::sync::Arc;

#[tokio::test]
async fn migration_up_down_up_preserves_instances_and_fresh_db_sqlx_migrate() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let token = env
        .auth_token(7760, "marketing:coupon,marketing:read")
        .await;

    // 先在环境 schema 发 1 张普通券，验证 down 不影响 coupon_instance / coupon_grant
    let tpl = create_template(&env, &token, "迁移验证券", 10, 1).await;
    let u = seed_plain_users(&env, 1).await[0];
    let (st, _) = req(
        &env,
        &token,
        Method::POST,
        &format!("/admin/marketing/coupons/{tpl}/grant"),
        Some(json!({"target": "users", "user_ids": [u]})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    // 未改三张旧表结构：无 tag_id / batch_id / remark 列
    for table in ["coupon_template", "coupon_instance", "coupon_grant"] {
        let extra_cols: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM information_schema.columns \
             WHERE table_schema = current_schema() AND table_name = $1 AND column_name IN ('tag_id', 'batch_id', 'remark', 'skip_reason')",
        )
        .bind(table)
        .fetch_one(&env.pool)
        .await
        .unwrap();
        assert_eq!(extra_cols, 0, "{table} 结构未新增标签批次列");
    }

    let mig_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    let down_sql = std::fs::read_to_string(
        mig_dir.join("20270102120000_create_coupon_tag_grant_batch.down.sql"),
    )
    .unwrap();
    let up_sql = std::fs::read_to_string(
        mig_dir.join("20270102120000_create_coupon_tag_grant_batch.up.sql"),
    )
    .unwrap();

    let mut conn = env.pool.acquire().await.unwrap();
    sqlx::raw_sql(&down_sql).execute(&mut *conn).await.unwrap();
    let exists_after_down: Option<String> =
        sqlx::query_scalar("SELECT to_regclass('coupon_tag_grant_batch')::text")
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    assert!(exists_after_down.is_none(), "down 后批次表已删除");
    sqlx::raw_sql(&up_sql).execute(&mut *conn).await.unwrap();
    let exists_after_up: Option<String> =
        sqlx::query_scalar("SELECT to_regclass('coupon_tag_grant_batch')::text")
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    assert_eq!(
        exists_after_up.as_deref(),
        Some("coupon_tag_grant_batch"),
        "重新 up 后表存在"
    );
    let idx_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pg_indexes WHERE schemaname = current_schema() AND tablename IN ('coupon_tag_grant_batch', 'coupon_tag_grant_item')",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert!(
        idx_count >= 10,
        "索引重建完整（含 pkey 至少 11 个）: {idx_count}"
    );
    drop(conn);

    // down→up 后既有券实例与发放记录完整保留
    assert_eq!(instance_count(&env, tpl).await, 1);

    // 全新空数据库执行 sqlx::migrate! → undo 20270102120000 → 重新 run
    let base_url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .unwrap();
    let db_name = format!("coupon_tag_mig_{}_{}", std::process::id(), next_seq());
    sqlx::query(&format!("CREATE DATABASE \"{db_name}\""))
        .execute(&env.pool)
        .await
        .unwrap();
    let fresh_url = {
        let idx = base_url.rfind('/').unwrap();
        format!("{}{}", &base_url[..idx + 1], db_name)
    };
    let fresh_pool = PgPoolOptions::new()
        .max_connections(3)
        .connect(&fresh_url)
        .await
        .unwrap();
    let migrator = sqlx::migrate!("../../migrations");
    migrator
        .run(&fresh_pool)
        .await
        .expect("fresh database sqlx::migrate run");

    let ver_ok: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM _sqlx_migrations WHERE version = $1 AND success = true)",
    )
    .bind(MIG_VERSION)
    .fetch_one(&fresh_pool)
    .await
    .unwrap();
    assert!(ver_ok);
    let tbl_exists: bool =
        sqlx::query_scalar("SELECT to_regclass('public.coupon_tag_grant_batch') IS NOT NULL")
            .fetch_one(&fresh_pool)
            .await
            .unwrap();
    assert!(tbl_exists, "fresh 库 public 下批次表存在");

    // 回退最新迁移（undo target 语义为回退所有 version > target 的已应用迁移）再重新应用
    migrator
        .undo(&fresh_pool, MIG_VERSION - 1)
        .await
        .expect("undo tag grant migration");
    let after_undo: bool =
        sqlx::query_scalar("SELECT to_regclass('public.coupon_tag_grant_batch') IS NULL")
            .fetch_one(&fresh_pool)
            .await
            .unwrap();
    assert!(after_undo, "undo 后批次表已删除");
    migrator
        .run(&fresh_pool)
        .await
        .expect("re-run migrate after undo");
    let after_reup: bool =
        sqlx::query_scalar("SELECT to_regclass('public.coupon_tag_grant_item') IS NOT NULL")
            .fetch_one(&fresh_pool)
            .await
            .unwrap();
    assert!(after_reup, "重新 migrate 后明细表已重建");

    fresh_pool.close().await;
    sqlx::query(&format!("DROP DATABASE \"{db_name}\""))
        .execute(&env.pool)
        .await
        .expect("drop fresh migration db");

    env.cleanup().await;
}

#[tokio::test]
async fn cross_batch_non_granted_uk_conflict_rolls_back_atomically() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let token = env
        .auth_token(7770, "marketing:coupon,marketing:read")
        .await;
    let tpl = create_template(&env, &token, "跨批冲突券", 100, 1).await;
    let tag1 = create_tag(&env, "cb1").await;
    let tag2 = create_tag(&env, "cb2").await;
    let u1 = seed_tag_users(&env, tag1, 2).await; // [u1_0, u1_1]
    let u2_shared = u1[1];
    let u2_only = seed_plain_users(&env, 1).await[0];
    add_members(&env, tag2, &[u1[0], u2_shared, u2_only]).await;

    // 批次 1：u1[0] granted，u2_shared 为 failed（无实例、保留非 granted 明细占用 uk）
    let b1 = create_batch(&env, &token, tpl, tag1, "k-uk-b1", None).await;
    execute_batch(&env, &token, tpl, b1).await;
    poll_terminal(&env, &token, tpl, b1).await;
    build_partial_failed_batch(&env, &token, tpl, b1, 1, 1, 0).await;
    assert_eq!(
        template_issued(&env, tpl).await,
        2,
        "批次 1 失败预算保留预留"
    );

    // 批次 2：tag2 下 u1[0] 已持有（already_owned=1）、u2_shared 有 failed 历史明细（history_item=1）、u2_only 可发
    let (st, p2) = req(&env, &token, Method::GET, &preview_uri(tpl, tag2), None).await;
    assert_eq!(st, StatusCode::OK, "{p2}");
    assert_eq!(p2["total_member_count"], 3);
    assert_eq!(p2["already_owned_count"], 1);
    assert_eq!(p2["history_item_count"], 1);
    assert_eq!(p2["eligible_count"], 1);
    let sample_ids: Vec<i64> = p2["sample_users"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["user_id"].as_i64().unwrap())
        .collect();
    assert_eq!(
        sample_ids,
        vec![u2_only],
        "预览 sample_users 排除历史明细用户"
    );

    let b2 = create_batch(&env, &token, tpl, tag2, "k-uk-b2", None).await;
    let (_, b2_view) = req(&env, &token, Method::GET, &batch_uri(tpl, b2), None).await;
    assert_eq!(b2_view["preview"]["eligible_count"], 1);
    assert_eq!(b2_view["preview"]["history_item_count"], 1);

    // 最后防线验证：测试专用触发器对本批明细 INSERT 强制抛 SQLSTATE 23505，闸门仍须整批原子回滚
    let force_uk_sql = format!(
        "CREATE OR REPLACE FUNCTION coupon_tag_test_force_23505_fn() RETURNS trigger AS $$ \
         BEGIN \
             IF NEW.batch_id = {b2} THEN \
                 RAISE EXCEPTION 'forced unique violation' USING ERRCODE = '23505'; \
             END IF; \
             RETURN NEW; \
         END; \
         $$ LANGUAGE plpgsql; \
         CREATE TRIGGER coupon_tag_test_force_23505_trg BEFORE INSERT ON coupon_tag_grant_item \
         FOR EACH ROW EXECUTE FUNCTION coupon_tag_test_force_23505_fn();"
    );
    sqlx::raw_sql(&force_uk_sql)
        .execute(&env.pool)
        .await
        .unwrap();

    let (st, e) = execute_batch(&env, &token, tpl, b2).await;
    assert_eq!(st, StatusCode::INTERNAL_SERVER_ERROR, "{e}");
    assert_eq!(e["code"], "INTERNAL_ERROR");
    let emsg = e["message"].as_str().unwrap_or("");
    assert!(
        !emsg.contains("uk_coupon") && !emsg.contains("coupon_tag_test_force_23505"),
        "错误消息不泄露约束名/触发器名: {e}"
    );

    let b2_row: (String, i32, i32, Option<chrono::DateTime<chrono::Utc>>) = sqlx::query_as(
        "SELECT status, total_count, budget_reserved, snapshot_at FROM coupon_tag_grant_batch WHERE id = $1",
    )
    .bind(b2)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(b2_row.0, "pending", "闸门失败回滚后批次状态不变");
    assert_eq!((b2_row.1, b2_row.2), (0, 0));
    assert!(b2_row.3.is_none());

    let b2_items: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM coupon_tag_grant_item WHERE batch_id = $1")
            .bind(b2)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(b2_items, 0, "未残留部分明细");
    assert_eq!(template_issued(&env, tpl).await, 2, "预留预算随事务回滚");
    assert_eq!(instance_count(&env, tpl).await, 1, "同批新用户未被部分发放");

    // 移除触发器后重试执行：正常路径完全绕开历史 failed/granted 用户，不触发 uk、不再 500
    sqlx::raw_sql(
        "DROP TRIGGER coupon_tag_test_force_23505_trg ON coupon_tag_grant_item; \
         DROP FUNCTION coupon_tag_test_force_23505_fn();",
    )
    .execute(&env.pool)
    .await
    .unwrap();

    let (st, exec2) = execute_batch(&env, &token, tpl, b2).await;
    assert_eq!(
        st,
        StatusCode::OK,
        "正常路径不再因 uk 23505 报 500: {exec2}"
    );
    assert_eq!(exec2["status"], "running", "{exec2}");
    assert_eq!(exec2["snapshot"]["eligible_count"], 1);
    assert_eq!(exec2["snapshot"]["history_item_count"], 1);
    assert_eq!(exec2["counters"]["total"], 1);
    assert_eq!(exec2["delta"]["explanation_codes"], json!([]));
    assert!(exec2["delta"]["note"]
        .as_str()
        .unwrap()
        .contains("已有历史发放记录，请在原批次重试"));

    let done2 = poll_terminal(&env, &token, tpl, b2).await;
    assert_eq!(done2["status"], "succeeded", "{done2}");
    assert_eq!(done2["counters"]["granted"], 1);
    let b2_item_users: Vec<i64> = sqlx::query_scalar(
        "SELECT user_id FROM coupon_tag_grant_item WHERE batch_id = $1 ORDER BY user_id",
    )
    .bind(b2)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(b2_item_users, vec![u2_only]);

    env.cleanup().await;
}

#[tokio::test]
async fn cross_batch_failed_history_excluded_preview_no_500_and_original_batch_retry() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let token = env
        .auth_token(7771, "marketing:coupon,marketing:read")
        .await;
    let tpl = create_template(&env, &token, "历史排除券", 100, 5).await;
    let tag1 = create_tag(&env, "h1").await;
    let users = seed_tag_users(&env, tag1, 4).await; // [u0, u1, u2, u3]

    // 批次 1：u0 granted、u1/u2 failed、u3 置为 skipped（无实例但占用历史明细行），失败预算保留预留
    let b1 = create_batch(&env, &token, tpl, tag1, "k-hist-b1", None).await;
    execute_batch(&env, &token, tpl, b1).await;
    poll_terminal(&env, &token, tpl, b1).await;
    build_partial_failed_batch(&env, &token, tpl, b1, 1, 2, 1).await;
    sqlx::query(
        "UPDATE coupon_tag_grant_item SET status = 'skipped', skip_reason = 'limit_reached', \
         error_code = NULL, error_message = NULL, processed_at = now() \
         WHERE batch_id = $1 AND user_id = $2 AND status = 'pending'",
    )
    .bind(b1)
    .bind(users[3])
    .execute(&env.pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE coupon_tag_grant_batch SET skipped_count = 1, budget_reserved = budget_reserved - 1 WHERE id = $1",
    )
    .bind(b1)
    .execute(&env.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE coupon_template SET issued_qty = issued_qty - 1 WHERE id = $1")
        .bind(tpl)
        .execute(&env.pool)
        .await
        .unwrap();
    assert_eq!(template_issued(&env, tpl).await, 3);

    // 场景 1：批次 1 留 failed/skipped 明细 → 批次 2 同标签预览排除这些用户且不 500
    let (st, p1) = req(&env, &token, Method::GET, &preview_uri(tpl, tag1), None).await;
    assert_eq!(st, StatusCode::OK, "{p1}");
    assert_eq!(p1["total_member_count"], 4);
    assert_eq!(p1["already_owned_count"], 1, "仅 u0 计已持有");
    assert_eq!(
        p1["history_item_count"], 3,
        "u1/u2 failed 与 u3 skipped 计入历史明细排除（不论状态）"
    );
    assert_eq!(p1["eligible_count"], 0);
    assert_eq!(p1["sample_users"], json!([]));

    // 可发人数全被历史明细占用 → 创建返回 409 COUPON_TAG_NO_ELIGIBLE_USER，绝不 500
    let (st, e) = req(
        &env,
        &token,
        Method::POST,
        &batches_uri(tpl),
        Some(json!({"tag_id": tag1, "idempotency_key": "k-hist-empty", "remark": null})),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT, "{e}");
    assert_eq!(e["code"], "COUPON_TAG_NO_ELIGIBLE_USER");

    // 新加入 1 个无历史用户 u_new：预览可发 1 人，批次 2 创建/执行均排除历史 3 人且不 500
    let u_new = seed_plain_users(&env, 1).await[0];
    add_members(&env, tag1, &[u_new]).await;
    let (_, p1b) = req(&env, &token, Method::GET, &preview_uri(tpl, tag1), None).await;
    assert_eq!(p1b["eligible_count"], 1);
    assert_eq!(p1b["history_item_count"], 3);
    assert_eq!(p1b["sample_users"][0]["user_id"], u_new);

    let b2 = create_batch(&env, &token, tpl, tag1, "k-hist-b2", None).await;
    let (st, exec2) = execute_batch(&env, &token, tpl, b2).await;
    assert_eq!(st, StatusCode::OK, "{exec2}");
    assert_eq!(exec2["status"], "running");
    assert_eq!(exec2["snapshot"]["history_item_count"], 3);
    assert_eq!(exec2["snapshot"]["eligible_count"], 1);
    assert_eq!(exec2["delta"]["history_item_count"], 0);
    assert_eq!(exec2["delta"]["explanation_codes"], json!([]));
    assert!(exec2["delta"]["note"]
        .as_str()
        .unwrap()
        .contains("已有历史发放记录，请在原批次重试"));
    let done2 = poll_terminal(&env, &token, tpl, b2).await;
    assert_eq!(done2["status"], "succeeded");
    assert_eq!(done2["counters"]["granted"], 1);

    for u in &users[1..] {
        let c: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM coupon_instance WHERE template_id = $1 AND user_id = $2",
        )
        .bind(tpl)
        .bind(u)
        .fetch_one(&env.pool)
        .await
        .unwrap();
        assert_eq!(c, 0, "历史明细用户不被批次 2 重复发券/建行: {u}");
    }

    // 验证提示语语义：在原批次 b1 重试可补发 u1/u2 failed 明细（u3 skipped 终态不动），预算守恒不重复预留
    let (st, r1) = retry_batch(&env, &token, tpl, b1).await;
    assert_eq!(st, StatusCode::OK, "{r1}");
    let done1 = poll_terminal(&env, &token, tpl, b1).await;
    assert_eq!(done1["status"], "succeeded", "{done1}");
    assert_eq!(done1["counters"]["granted"], 3);
    assert_eq!(done1["counters"]["skipped"], 1);
    assert_eq!(template_issued(&env, tpl).await, 4);
    assert_eq!(
        instance_count(&env, tpl).await,
        4,
        "u0/u1/u2 与 u_new 各 1 张"
    );

    // 场景 2：创建预览与执行快照之间新产生的历史明细 → delta 出稳定码与中文说明
    let tpl2 = create_template(&env, &token, "历史差异码券", 100, 5).await;
    let ta = create_tag(&env, "ha").await;
    let va = seed_tag_users(&env, ta, 3).await; // v0, v1, v2
    let tb = create_tag(&env, "hb").await;
    add_members(&env, tb, &[va[1]]).await;

    let b_delay = create_batch(&env, &token, tpl2, ta, "k-hist-delay", None).await;
    let b_first = create_batch(&env, &token, tpl2, tb, "k-hist-first", None).await;
    execute_batch(&env, &token, tpl2, b_first).await;
    poll_terminal(&env, &token, tpl2, b_first).await;
    build_partial_failed_batch(&env, &token, tpl2, b_first, 0, 1, 0).await;

    let (st, d2) = execute_batch(&env, &token, tpl2, b_delay).await;
    assert_eq!(st, StatusCode::OK, "{d2}");
    assert_eq!(d2["status"], "running");
    assert_eq!(d2["preview"]["history_item_count"], 0);
    assert_eq!(d2["preview"]["eligible_count"], 3);
    assert_eq!(d2["snapshot"]["history_item_count"], 1);
    assert_eq!(d2["snapshot"]["eligible_count"], 2);
    assert_eq!(d2["delta"]["history_item_count"], 1);
    assert_eq!(d2["delta"]["already_owned_count"], 0);
    assert_eq!(d2["delta"]["eligible_count"], -1);
    // b_first 闸门为 v1 预留了 1 张预算（failed 未释放），故剩余发放量亦 100 → 99，预算差异码按固定顺序排在最后
    assert_eq!(d2["delta"]["remaining_qty"], -1);
    assert_eq!(
        d2["delta"]["explanation_codes"],
        json!(["TAG_HISTORY_ITEM_CHANGED", "TAG_BUDGET_CHANGED"])
    );
    assert_eq!(
        d2["delta"]["note"].as_str().unwrap(),
        "执行快照较创建预览：成员 0（历史明细 +1），可发人数 3 → 2，剩余发放量 100 → 99；1 人已有历史发放记录，请在原批次重试"
    );

    let done_delay = poll_terminal(&env, &token, tpl2, b_delay).await;
    assert_eq!(done_delay["status"], "succeeded", "{done_delay}");
    assert_eq!(done_delay["counters"]["granted"], 2);
    let delay_users: Vec<i64> = sqlx::query_scalar(
        "SELECT user_id FROM coupon_tag_grant_item WHERE batch_id = $1 ORDER BY user_id",
    )
    .bind(b_delay)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        delay_users,
        vec![va[0], va[2]],
        "快照排除了 b_first 留下的 failed 用户 va[1]"
    );
    let dup_users: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM (SELECT user_id FROM coupon_tag_grant_item WHERE template_id = $1 GROUP BY user_id HAVING COUNT(*) > 1) t",
    )
    .bind(tpl2)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(dup_users, 0, "uk 维度无重复明细");

    env.cleanup().await;
}
