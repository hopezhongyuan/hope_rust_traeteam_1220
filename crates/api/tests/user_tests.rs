mod common;

use std::sync::atomic::{AtomicU64, Ordering};

use axum::http::{Method, StatusCode};
use chrono::{Duration, Utc};
use common::*;
use serde_json::{json, Value};
use shop_domain::user::{DEFAULT_AVATAR_URL, DEFAULT_NICKNAME};
use shop_infra::settings::crypto::{decrypt_phone, encrypt_phone, hash_phone, phone_key_from_str};

const USER_OPS: i64 = 400;
const USER_A: &str = "user:read";
const USER_W: &str = "user:read,user:write";
const USER_P: &str = "user:read,user:phone:read";

static NONCE: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, sqlx::FromRow)]
struct RebindAuditRow {
    action: String,
    reason: Option<String>,
    operator_name: String,
    before_status: Option<i16>,
    after_status: Option<i16>,
}

fn nonce() -> String {
    format!(
        "{}{}",
        Utc::now().timestamp_nanos_opt().unwrap_or(0),
        NONCE.fetch_add(1, Ordering::SeqCst)
    )
}

fn login_code(openid: &str) -> String {
    format!(
        "mock-login:{}:{}:{}",
        Utc::now().timestamp(),
        openid,
        nonce()
    )
}

fn login_code_with_union(openid: &str, unionid: &str) -> String {
    format!(
        "mock-login:{}:{}:{}:{}",
        Utc::now().timestamp(),
        openid,
        nonce(),
        unionid
    )
}

fn login_code_at(openid: &str, ts: i64) -> String {
    format!("mock-login:{ts}:{openid}:{}", nonce())
}

fn phone_code(phone: &str) -> String {
    format!(
        "mock-phone:{}:{}:{}",
        Utc::now().timestamp(),
        phone,
        nonce()
    )
}

fn phone_code_at(phone: &str, ts: i64) -> String {
    format!("mock-phone:{ts}:{phone}:{}", nonce())
}

async fn mp_login_raw(env: &TestEnv, body: Value) -> (StatusCode, Value) {
    request(env, Method::POST, "/mp/auth/login", None, Some(body)).await
}

async fn mp_login_with(
    env: &TestEnv,
    code: &str,
    phone_code: Option<&str>,
    confirm_rebind: bool,
) -> (StatusCode, Value) {
    let mut body = json!({
        "code": code,
        "agreed_terms": true,
        "agreed_privacy": true,
        "agreement_version": "v1"
    });
    if let Some(phone) = phone_code {
        body["phone_code"] = json!(phone);
    }
    if confirm_rebind {
        body["confirm_rebind"] = json!(true);
    }
    mp_login_raw(env, body).await
}

async fn mp_login_ok(env: &TestEnv, openid: &str, phone: &str) -> (String, Value) {
    let (status, body) =
        mp_login_with(env, &login_code(openid), Some(&phone_code(phone)), false).await;
    assert_eq!(status, StatusCode::OK, "mp login failed: {body}");
    assert_eq!(body["status"], "authenticated", "{body}");
    let token = body["token"].as_str().expect("token").to_string();
    (token, body)
}

async fn login_new_user(env: &TestEnv, openid: &str, phone: &str) -> (String, i64, Value) {
    let (token, body) = mp_login_ok(env, openid, phone).await;
    let uid = user_id_by_phone(env, phone).await;
    (token, uid, body)
}

async fn mp_call(
    env: &TestEnv,
    method: Method,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let headers = [("authorization", format!("Bearer {token}"))];
    request_with_headers(env, method, uri, &headers, body).await
}

async fn mp_get(env: &TestEnv, token: &str) -> (StatusCode, Value) {
    mp_call(env, Method::GET, "/mp/me", token, None).await
}

async fn admin_req(
    env: &TestEnv,
    method: Method,
    uri: &str,
    perms: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    request(env, method, uri, Some((USER_OPS, perms)), body).await
}

async fn admin_get(env: &TestEnv, uri: &str, perms: &str) -> (StatusCode, Value) {
    admin_req(env, Method::GET, uri, perms, None).await
}

async fn user_id_by_phone(env: &TestEnv, phone: &str) -> i64 {
    sqlx::query_scalar("SELECT id FROM \"user\" WHERE phone_hash = $1")
        .bind(hash_phone(phone))
        .fetch_one(&env.pool)
        .await
        .expect("find user by phone hash")
}

async fn user_count(env: &TestEnv) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM \"user\"")
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

async fn balance_of(env: &TestEnv, user_id: i64) -> i64 {
    sqlx::query_scalar("SELECT balance_cents FROM balance_account WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

async fn points_of(env: &TestEnv, user_id: i64) -> i32 {
    sqlx::query_scalar("SELECT balance FROM point_account WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

async fn credit_req(
    env: &TestEnv,
    user_id: i64,
    amount_cents: i64,
    biz_id: &str,
    key: Option<&str>,
) -> (StatusCode, Value) {
    let mut body = json!({ "amount_cents": amount_cents, "biz_id": biz_id });
    if let Some(key) = key {
        body["idempotency_key"] = json!(key);
    }
    internal_request(
        env,
        Method::POST,
        &format!("/internal/users/{user_id}/balance/credit"),
        Some(SERVICE_TOKEN),
        Some(body),
    )
    .await
}

async fn credit_ok(
    env: &TestEnv,
    user_id: i64,
    amount_cents: i64,
    biz_id: &str,
    key: &str,
) -> Value {
    let (status, body) = credit_req(env, user_id, amount_cents, biz_id, Some(key)).await;
    assert_eq!(status, StatusCode::OK, "credit failed: {body}");
    body
}

async fn reversal_req(
    env: &TestEnv,
    user_id: i64,
    amount_cents: i64,
    biz_id: &str,
    key: Option<&str>,
) -> (StatusCode, Value) {
    let mut body = json!({ "amount_cents": amount_cents, "biz_id": biz_id });
    if let Some(key) = key {
        body["idempotency_key"] = json!(key);
    }
    internal_request(
        env,
        Method::POST,
        &format!("/internal/users/{user_id}/balance/reversal"),
        Some(SERVICE_TOKEN),
        Some(body),
    )
    .await
}

async fn point_req(
    env: &TestEnv,
    user_id: i64,
    change_amount: i64,
    biz_type: &str,
    biz_id: &str,
    key: Option<&str>,
) -> (StatusCode, Value) {
    let mut body = json!({
        "change_amount": change_amount,
        "biz_type": biz_type,
        "biz_id": biz_id
    });
    if let Some(key) = key {
        body["idempotency_key"] = json!(key);
    }
    internal_request(
        env,
        Method::POST,
        &format!("/internal/users/{user_id}/points/change"),
        Some(SERVICE_TOKEN),
        Some(body),
    )
    .await
}

async fn point_ok(
    env: &TestEnv,
    user_id: i64,
    change_amount: i64,
    biz_type: &str,
    biz_id: &str,
    key: &str,
) -> Value {
    let (status, body) = point_req(env, user_id, change_amount, biz_type, biz_id, Some(key)).await;
    assert_eq!(status, StatusCode::OK, "point change failed: {body}");
    body
}

async fn set_valid_avatar(env: &TestEnv, token: &str, user_id: i64) -> String {
    let (status, ticket) = mp_call(
        env,
        Method::POST,
        "/mp/me/avatar-ticket",
        token,
        Some(json!({
            "filename": "avatar.jpg",
            "size_bytes": 2048,
            "mime": "image/jpeg"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "avatar ticket failed: {ticket}");
    let object_key = ticket["object_key"].as_str().unwrap().to_string();
    env.oss
        .put_object(&object_key, "image/jpeg", jpeg_image(4096, 800, 800));
    let (status, body) = mp_call(
        env,
        Method::PATCH,
        "/mp/me/profile",
        token,
        Some(json!({ "nickname": "小满", "avatar_object_key": object_key })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "profile update failed: {body}");
    assert_eq!(
        body["avatar_url"].as_str().unwrap(),
        format!("https://oss.test.example.com/{object_key}")
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT avatar_url FROM \"user\" WHERE id = $1")
            .bind(user_id)
            .fetch_one(&env.pool)
            .await
            .unwrap(),
        body["avatar_url"].as_str().unwrap()
    );
    object_key
}

async fn seed_many_users(env: &TestEnv, count: usize) {
    let key = phone_key_from_str("");
    let mut tx = env.pool.begin().await.unwrap();
    for i in 0..count {
        let phone = format!("138{i:08}");
        let masked = shop_domain::settings::mask_phone(&phone);
        let cipher = encrypt_phone(&phone, &key).unwrap();
        let hash = hash_phone(&phone);
        let level = (i % 4 + 1) as i16;
        let level_name = match level {
            1 => "普通会员",
            2 => "银卡会员",
            3 => "金卡会员",
            _ => "钻石会员",
        };
        let status: i16 = if i % 10 == 0 { 0 } else { 1 };
        let nickname = if i == 42 {
            "林小满".to_string()
        } else {
            format!("测试用户{i:04}")
        };
        let registered = Utc::now() - Duration::minutes((count - i) as i64);
        let user_id: i64 = sqlx::query_scalar(
            "INSERT INTO \"user\" (user_no, nickname, avatar_url, phone_cipher, phone_hash, \
             phone_masked, level_value, level_name, status, registered_at, last_login_at, version, \
             created_at, updated_at) \
             VALUES ('U' || lpad(nextval('user_no_seq')::text, 6, '0'), $1, $2, $3, $4, $5, \
                     $6, $7, $8, $9, $9, 0, $9, $9) RETURNING id",
        )
        .bind(&nickname)
        .bind(DEFAULT_AVATAR_URL)
        .bind(&cipher)
        .bind(&hash)
        .bind(&masked)
        .bind(level)
        .bind(level_name)
        .bind(status)
        .bind(registered)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO point_account (user_id, balance, total_earned, total_spent) \
             VALUES ($1, $2, $2, 0)",
        )
        .bind(user_id)
        .bind((i % 500) as i32)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query("INSERT INTO balance_account (user_id, balance_cents) VALUES ($1, $2)")
            .bind(user_id)
            .bind((i as i64) * 10)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
}

// ======================= 正常路径 U-N-01 .. U-N-14 =======================

#[tokio::test]
async fn user_n_01_new_user_phone_quick_login_creates_accounts() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let phone = "13800006621";
    let (status, body) = mp_login_with(
        &env,
        &login_code_with_union("wx_new_001", "union_001"),
        Some(&phone_code(phone)),
        false,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "login failed: {body}");
    assert_eq!(body["status"], "authenticated");
    assert_eq!(body["is_new_user"], true);
    assert!(body["token"].as_str().is_some());
    assert!(body["expires_at"].as_str().is_some());
    let user = &body["user"];
    let user_no = user["user_no"].as_str().unwrap();
    assert!(user_no.starts_with('U') && user_no.len() == 7, "{user_no}");
    assert_eq!(user["level_value"], 1);
    assert_eq!(user["level_name"], "普通会员");
    assert_eq!(user["phone_masked"], "138****6621");
    assert_eq!(user["points"]["balance"], 0);
    assert_eq!(user["points"]["total_earned"], 0);
    assert_eq!(user["points"]["total_spent"], 0);
    assert_eq!(user["balance"]["balance_cents"], 0);
    assert_eq!(user["balance"]["balance_yuan"], "0.00");
    assert_eq!(user["need_profile"], true);

    assert_eq!(user_count(&env).await, 1);
    let uid = user_id_by_phone(&env, phone).await;
    let (cipher, hash, level, level_name): (String, String, i16, String) = sqlx::query_as(
        "SELECT phone_cipher, phone_hash, level_value, level_name FROM \"user\" WHERE id = $1",
    )
    .bind(uid)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(cipher.starts_with("v1:") && !cipher.contains(phone));
    assert_eq!(hash, hash_phone(phone));
    assert_eq!(
        decrypt_phone(&cipher, &phone_key_from_str("")).unwrap(),
        phone
    );
    assert_eq!(level, 1);
    assert_eq!(level_name, "普通会员");
    let (identity_user, openid, unionid, unbound): (i64, String, Option<String>, bool) =
        sqlx::query_as(
            "SELECT user_id, openid, unionid, (unbound_at IS NOT NULL) FROM user_identity \
             WHERE openid = $1",
        )
        .bind("wx_new_001")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(identity_user, uid);
    assert_eq!(openid, "wx_new_001");
    assert_eq!(unionid.as_deref(), Some("union_001"));
    assert!(!unbound);
    let (points, balance): (i32, i64) = sqlx::query_as(
        "SELECT pa.balance, ba.balance_cents FROM point_account pa \
         JOIN balance_account ba ON ba.user_id = pa.user_id WHERE pa.user_id = $1",
    )
    .bind(uid)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(points, 0);
    assert_eq!(balance, 0);
    let login_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM user_status_log WHERE user_id = $1 AND action = 'login'",
    )
    .bind(uid)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(login_logs, 1);
}

#[tokio::test]
async fn user_n_02_bound_openid_direct_login_without_phone_auth() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let phone = "13800006622";
    let (_, _, first) = login_new_user(&env, "wx_bound_001", phone).await;
    let user_no = first["user"]["user_no"].as_str().unwrap().to_string();

    let (status, body) = mp_login_with(&env, &login_code("wx_bound_001"), None, false).await;
    assert_eq!(status, StatusCode::OK, "direct login failed: {body}");
    assert_eq!(body["status"], "authenticated");
    assert_eq!(body["is_new_user"], false);
    assert_eq!(body["user"]["user_no"], user_no);
    assert_eq!(body["user"]["phone_masked"], "138****6622");
    assert!(body["token"].as_str().is_some());
    assert_eq!(user_count(&env).await, 1);
    let identity_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_identity")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(identity_count, 1);
    let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_session")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(sessions, 2);
}

#[tokio::test]
async fn user_n_03_profile_nickname_and_oss_avatar_saved() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, uid, _) = login_new_user(&env, "wx_profile_001", "13800006623").await;

    let (status, ticket) = mp_call(
        &env,
        Method::POST,
        "/mp/me/avatar-ticket",
        &token,
        Some(json!({ "filename": "avatar.jpg", "size_bytes": 4096, "mime": "image/jpeg" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "ticket failed: {ticket}");
    let object_key = ticket["object_key"].as_str().unwrap().to_string();
    assert!(object_key.starts_with(&format!("user-avatar/{uid}/")));
    assert_eq!(ticket["headers"]["Content-Type"], "image/jpeg");
    env.oss
        .put_object(&object_key, "image/jpeg", jpeg_image(4096, 800, 800));

    let (status, body) = mp_call(
        &env,
        Method::PATCH,
        "/mp/me/profile",
        &token,
        Some(json!({ "nickname": "  小满  ", "avatar_object_key": object_key })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "profile save failed: {body}");
    assert_eq!(body["nickname"], "小满");
    let expected_url = format!("https://oss.test.example.com/{object_key}");
    assert_eq!(body["avatar_url"], expected_url);
    assert_eq!(body["avatar_is_default"], false);
    assert_eq!(body["profile_completed"], true);

    let (_, me) = mp_get(&env, &token).await;
    assert_eq!(me["nickname"], "小满");
    assert_eq!(me["avatar_url"], expected_url);
    assert_eq!(me["profile_completed"], true);

    let (_, detail) = admin_get(&env, &format!("/admin/users/{uid}"), USER_A).await;
    assert_eq!(detail["nickname"], "小满");
    assert_eq!(detail["avatar_url"], expected_url);
    assert_eq!(detail["profile_completed"], true);

    let saved_avatar: String = sqlx::query_scalar("SELECT avatar_url FROM \"user\" WHERE id = $1")
        .bind(uid)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(saved_avatar, expected_url);
    assert!(!saved_avatar.contains("tmp") && !saved_avatar.contains("wxfile"));
    let audit: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM user_status_log WHERE user_id = $1 AND action = 'profile_update'",
    )
    .bind(uid)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(audit, 1);
}

#[tokio::test]
async fn user_n_04_mine_masks_phone_and_hides_cipher() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let phone = "13800006624";
    let (token, _, _) = login_new_user(&env, "wx_mine_001", phone).await;
    let (status, me) = mp_get(&env, &token).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["phone_masked"], "138****6624");
    let text = serde_json::to_string(&me).unwrap();
    assert!(!text.contains(phone), "must not expose full phone: {text}");
    assert!(!text.contains("phone_cipher"));
    assert!(!text.contains("phone_hash"));
    assert!(!text.contains("v1:"));
}

#[tokio::test]
async fn user_n_05_point_ledger_pagination_20_and_contiguous_balance() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, uid, _) = login_new_user(&env, "wx_pts_001", "13800006625").await;
    for i in 1..=25 {
        point_ok(
            &env,
            uid,
            10,
            "payment_rebate",
            &format!("10-{i:04}"),
            &format!("points:test:{i}"),
        )
        .await;
    }
    let (status, page1) = mp_call(
        &env,
        Method::GET,
        "/mp/me/points/ledger?page=1",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{page1}");
    assert_eq!(page1["total"], 25);
    assert_eq!(page1["page"], 1);
    assert_eq!(page1["page_size"], 20);
    assert_eq!(page1["has_more"], true);
    let items1 = page1["items"].as_array().unwrap();
    assert_eq!(items1.len(), 20);
    assert_eq!(page1["account"]["balance"], 250);

    let (status, page2) = mp_call(
        &env,
        Method::GET,
        "/mp/me/points/ledger?page=2",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{page2}");
    assert_eq!(page2["total"], 25);
    assert_eq!(page2["has_more"], false);
    let items2 = page2["items"].as_array().unwrap();
    assert_eq!(items2.len(), 5);
    let all: Vec<Value> = items1.iter().chain(items2.iter()).cloned().collect();
    for pair in all.windows(2) {
        let newer = &pair[0];
        let older = &pair[1];
        assert!(
            newer["id"].as_i64().unwrap() > older["id"].as_i64().unwrap(),
            "ledger must be id desc"
        );
        assert_eq!(
            newer["balance_after"].as_i64().unwrap(),
            older["balance_after"].as_i64().unwrap() + newer["change_amount"].as_i64().unwrap()
        );
    }
    assert_eq!(all.last().unwrap()["balance_after"], 10);
    assert_eq!(all.first().unwrap()["balance_after"], 250);

    // 后台详情分页与小程序一致（U-ADM-06）
    let (status, admin_page2) = admin_get(
        &env,
        &format!("/admin/users/{uid}/points/ledger?page=2"),
        USER_A,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{admin_page2}");
    assert_eq!(admin_page2["items"].as_array().unwrap().len(), 5);
    assert_eq!(admin_page2["has_more"], false);
}

#[tokio::test]
async fn user_n_06_balance_credit_1250_and_ledger_display() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, uid, _) = login_new_user(&env, "wx_bal_001", "13800006626").await;
    credit_ok(&env, uid, 7390, "CM-INIT", "commission:CM-INIT").await;
    let credited = credit_ok(&env, uid, 1250, "CM-0007", "commission:CM-0007").await;
    assert_eq!(credited["idempotent"], false);
    assert_eq!(credited["account"]["balance_cents"], 8640);
    assert_eq!(credited["account"]["balance_yuan"], "86.40");
    assert_eq!(credited["ledger"]["biz_type"], "commission");
    assert_eq!(credited["ledger"]["change_cents"], 1250);
    assert_eq!(credited["ledger"]["balance_after_cents"], 8640);
    assert_eq!(balance_of(&env, uid).await, 8640);

    let (status, ledger) = mp_call(
        &env,
        Method::GET,
        "/mp/me/balance/ledger?page=1",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ledger}");
    assert_eq!(ledger["account"]["balance_cents"], 8640);
    assert_eq!(ledger["account"]["balance_yuan"], "86.40");
    let first = &ledger["items"][0];
    assert_eq!(first["change_cents"], 1250);
    assert_eq!(first["balance_after_cents"], 8640);
    assert_eq!(first["biz_type"], "commission");
    assert_eq!(first["biz_id"], "CM-0007");

    let (_, me) = mp_get(&env, &token).await;
    assert_eq!(me["balance"]["balance_cents"], 8640);
    assert_eq!(me["balance"]["balance_yuan"], "86.40");
}

#[tokio::test]
async fn user_n_07_admin_user_search_filter_and_pagination() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    seed_many_users(&env, 1286).await;

    // 默认注册时间倒序
    let (status, first_page) = admin_get(&env, "/admin/users?page=1&page_size=20", USER_A).await;
    assert_eq!(status, StatusCode::OK, "{first_page}");
    assert_eq!(first_page["total"], 1286);
    assert_eq!(first_page["items"].as_array().unwrap().len(), 20);
    assert_eq!(first_page["items"][0]["nickname"], "测试用户1285");
    let first_item = &first_page["items"][0];
    assert_eq!(first_item["phone_masked"], "138****1285");

    // 用户 ID 精确匹配
    let user_no = first_item["user_no"].as_str().unwrap().to_string();
    let (status, by_id) = admin_get(&env, &format!("/admin/users?keyword={user_no}"), USER_A).await;
    assert_eq!(status, StatusCode::OK, "{by_id}");
    assert_eq!(by_id["total"], 1);
    assert_eq!(by_id["items"][0]["id"], first_item["id"]);

    // 昵称模糊匹配
    let (status, by_nick) = admin_get(
        &env,
        "/admin/users?keyword=%E6%9E%97%E5%B0%8F%E6%BB%A1",
        USER_A,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{by_nick}");
    assert_eq!(by_nick["total"], 1);
    assert_eq!(by_nick["items"][0]["nickname"], "林小满");
    assert_eq!(by_nick["items"][0]["phone_masked"], "138****0042");

    // 手机号前缀匹配（至少 3 位）
    let (status, by_phone) = admin_get(&env, "/admin/users?keyword=1380000128", USER_A).await;
    assert_eq!(status, StatusCode::OK, "{by_phone}");
    assert_eq!(by_phone["total"], 6);
    for item in by_phone["items"].as_array().unwrap() {
        let nickname = item["nickname"].as_str().unwrap();
        let idx: usize = nickname.trim_start_matches("测试用户").parse().unwrap();
        assert!((1280..1286).contains(&idx));
    }
    // 2 位数字不作为手机号前缀匹配（仅昵称模糊命中；若手机号参与会命中全部 1286 位）
    let (_, short_digits) = admin_get(&env, "/admin/users?keyword=13", USER_A).await;
    let expected_short = (0..1286usize)
        .filter(|i| format!("测试用户{i:04}").contains("13"))
        .count() as i64;
    assert_eq!(short_digits["total"], expected_short);
    for item in short_digits["items"].as_array().unwrap() {
        assert!(item["nickname"].as_str().unwrap().contains("13"));
    }

    // 等级 + 状态筛选与分页联动
    let expected_level2_active = (0..1286usize)
        .filter(|i| (i % 4) + 1 == 2 && i % 10 != 0)
        .count() as i64;
    let (status, filtered) = admin_get(
        &env,
        "/admin/users?level_value=2&status=1&page=1&page_size=20",
        USER_A,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{filtered}");
    assert_eq!(filtered["total"], expected_level2_active);
    assert_eq!(filtered["items"].as_array().unwrap().len(), 20);
    for item in filtered["items"].as_array().unwrap() {
        assert_eq!(item["level_value"], 2);
        assert_eq!(item["status"], 1);
    }
    let (_, page2) = admin_get(
        &env,
        "/admin/users?level_value=2&status=1&page=2&page_size=20",
        USER_A,
    )
    .await;
    assert_ne!(filtered["items"][0]["id"], page2["items"][0]["id"]);
    assert_eq!(page2["total"], expected_level2_active);

    // 手机号前缀 + 等级组合
    let expected_combo = (1280..1286usize).filter(|i| (i % 4) + 1 == 2).count() as i64;
    let (_, combo) = admin_get(
        &env,
        "/admin/users?keyword=1380000128&level_value=2",
        USER_A,
    )
    .await;
    assert_eq!(combo["total"], expected_combo);
}

#[tokio::test]
async fn user_n_08_admin_disable_user_blocks_login_and_shows_audit() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, uid, _) = login_new_user(&env, "wx_disable_001", "13800006628").await;
    let (status, body) = admin_req(
        &env,
        Method::POST,
        &format!("/admin/users/{uid}/disable"),
        USER_W,
        Some(json!({ "reason": "异常交易", "note": "人工核查" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "disable failed: {body}");
    assert_eq!(body["status"], 0);
    assert_eq!(body["disabled_reason"], "异常交易：人工核查");
    assert_eq!(body["disabled_by_name"], "测试账号400");

    let (status, login) = mp_login_with(
        &env,
        &login_code("wx_disable_001"),
        Some(&phone_code("13800006628")),
        false,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{login}");
    assert_eq!(login["code"], "ACCOUNT_DISABLED");
    assert!(login["token"].is_null());

    let (status, list) = admin_get(&env, "/admin/users?keyword=13800006628", USER_A).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["items"][0]["status"], 0);
    assert_eq!(list["items"][0]["disabled_reason"], "异常交易：人工核查");

    let (status, detail) = admin_get(&env, &format!("/admin/users/{uid}"), USER_A).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["status"], 0);
    assert_eq!(detail["disabled_reason"], "异常交易：人工核查");
    assert_eq!(detail["disabled_by_name"], "测试账号400");
    let logs = detail["status_logs"].as_array().unwrap();
    assert_eq!(logs[0]["action"], "disable");
    assert_eq!(logs[0]["operator_id"], USER_OPS);
    assert_eq!(logs[0]["operator_name"], "测试账号400");
    assert_eq!(logs[0]["before_status"], 1);
    assert_eq!(logs[0]["after_status"], 0);

    let status_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM user_status_log WHERE user_id = $1 AND action = 'disable'",
    )
    .bind(uid)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(status_logs, 1);
    let op_logs: Vec<(String, i16, Option<String>)> = sqlx::query_as(
        "SELECT action, result, after_json::text FROM operation_log \
         WHERE module = 'user' AND object_id = $1 ORDER BY id DESC",
    )
    .bind(uid.to_string())
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert!(op_logs
        .iter()
        .any(|(action, result, after)| action == "user.disable"
            && *result == 1
            && after.as_deref().unwrap_or_default().contains("138****6628")));
    let raw_hits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE module = 'user' \
         AND (COALESCE(before_json::text,'') LIKE '%13800006628%' \
              OR COALESCE(after_json::text,'') LIKE '%13800006628%' \
              OR COALESCE(object_label,'') LIKE '%13800006628%')",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(raw_hits, 0, "operation_log must never contain full phone");

    // 旧会话已失效
    let (status, me) = mp_get(&env, &token).await;
    assert!(status == StatusCode::FORBIDDEN || status == StatusCode::UNAUTHORIZED);
    assert!(me.get("user_no").is_none());
}

#[tokio::test]
async fn user_n_09_admin_enable_user_restores_login_keeps_assets() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, uid, _) = login_new_user(&env, "wx_enable_001", "13800006629").await;
    credit_ok(&env, uid, 8640, "CM-OPEN", "commission:CM-OPEN").await;
    point_ok(&env, uid, 120, "payment_rebate", "10-OPEN", "points:open").await;
    let _ = admin_req(
        &env,
        Method::POST,
        &format!("/admin/users/{uid}/disable"),
        USER_W,
        Some(json!({ "reason": "账号安全" })),
    )
    .await;

    let (status, body) = admin_req(
        &env,
        Method::POST,
        &format!("/admin/users/{uid}/enable"),
        USER_W,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "enable failed: {body}");
    assert_eq!(body["status"], 1);
    assert!(body["disabled_reason"].is_null());

    let (status, login) = mp_login_with(
        &env,
        &login_code("wx_enable_001"),
        Some(&phone_code("13800006629")),
        false,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "relogin failed: {login}");
    let new_token = login["token"].as_str().unwrap().to_string();
    assert_eq!(login["user"]["balance"]["balance_cents"], 8640);
    assert_eq!(login["user"]["points"]["balance"], 120);
    let (_, me) = mp_get(&env, &new_token).await;
    assert_eq!(me["points"]["balance"], 120);
    assert_eq!(me["balance"]["balance_cents"], 8640);
    // 旧 token 不会因启用而复活
    let (status, _) = mp_get(&env, &token).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let logs: Vec<String> =
        sqlx::query_scalar("SELECT action FROM user_status_log WHERE user_id = $1 ORDER BY id")
            .bind(uid)
            .fetch_all(&env.pool)
            .await
            .unwrap();
    assert!(logs.iter().any(|action| action == "disable"));
    assert!(logs.iter().any(|action| action == "enable"));
}

#[tokio::test]
async fn user_n_10_rebind_phone_to_new_wechat_keeps_assets() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let phone = "13800006630";
    let (old_token, uid, first) = login_new_user(&env, "wx_old_001", phone).await;
    let user_no = first["user"]["user_no"].as_str().unwrap().to_string();
    credit_ok(&env, uid, 8640, "CM-OPEN", "commission:CM-OPEN").await;
    point_ok(&env, uid, 300, "payment_rebate", "10-OPEN", "points:open").await;
    sqlx::query("UPDATE \"user\" SET level_value = 2, level_name = '银卡会员' WHERE id = $1")
        .bind(uid)
        .execute(&env.pool)
        .await
        .unwrap();

    let (status, new_login) = mp_login_with(
        &env,
        &login_code("wx_new_001"),
        Some(&phone_code(phone)),
        true,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "rebind failed: {new_login}");
    assert_eq!(new_login["is_new_user"], false);
    assert_eq!(new_login["user"]["user_no"], user_no);
    assert_eq!(new_login["user"]["balance"]["balance_cents"], 8640);
    assert_eq!(new_login["user"]["points"]["balance"], 300);
    assert_eq!(new_login["user"]["level_value"], 2);
    assert_eq!(new_login["user"]["level_name"], "银卡会员");
    let new_token = new_login["token"].as_str().unwrap().to_string();
    let (status, me) = mp_get(&env, &new_token).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["balance"]["balance_cents"], 8640);
    assert_eq!(uid, user_id_by_phone(&env, phone).await);

    // 旧 openid 已解绑，新 openid 绑定同一 user_id
    let old_unbound: Option<chrono::DateTime<Utc>> =
        sqlx::query_scalar("SELECT unbound_at FROM user_identity WHERE openid = 'wx_old_001'")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert!(old_unbound.is_some());
    let (new_user, new_unbound): (i64, Option<chrono::DateTime<Utc>>) =
        sqlx::query_as("SELECT user_id, unbound_at FROM user_identity WHERE openid = 'wx_new_001'")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(new_user, uid);
    assert!(new_unbound.is_none());

    // 旧会话立即失效
    let (status, _) = mp_get(&env, &old_token).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let audit: Vec<RebindAuditRow> = sqlx::query_as(
        "SELECT action, reason, operator_name, before_status, after_status FROM user_status_log \
         WHERE user_id = $1 AND action = 'rebind' ORDER BY id DESC",
    )
    .bind(uid)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].action, "rebind");
    assert_eq!(audit[0].operator_name, "system");
    let reason = audit[0].reason.clone().unwrap_or_default();
    assert!(
        reason.contains("****"),
        "rebind audit must mask openid: {reason}"
    );
    assert!(!reason.contains("wx_old_001") && !reason.contains("wx_new_001"));
    assert_eq!(audit[0].before_status, Some(1));
    assert_eq!(audit[0].after_status, Some(1));
}

#[tokio::test]
async fn user_n_11_level_display_readonly_from_marketing() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, uid, _) = login_new_user(&env, "wx_level_001", "13800006631").await;
    sqlx::query("UPDATE \"user\" SET level_value = 2, level_name = '银卡会员' WHERE id = $1")
        .bind(uid)
        .execute(&env.pool)
        .await
        .unwrap();
    let (_, me) = mp_get(&env, &token).await;
    assert_eq!(me["level_value"], 2);
    assert_eq!(me["level_name"], "银卡会员");

    let (_, detail) = admin_get(&env, &format!("/admin/users/{uid}"), USER_A).await;
    assert_eq!(detail["level_value"], 2);
    assert_eq!(detail["level_name"], "银卡会员");

    // 02 不提供等级修改入口：后台用户 PATCH 路由不存在；资料更新忽略 level 字段
    let (status, _) = admin_req(
        &env,
        Method::PATCH,
        &format!("/admin/users/{uid}"),
        USER_W,
        Some(json!({ "level_value": 3, "level_name": "金卡会员" })),
    )
    .await;
    assert!(
        status == StatusCode::METHOD_NOT_ALLOWED || status == StatusCode::NOT_FOUND,
        "unexpected status {status}"
    );
    let (status, _) = mp_call(
        &env,
        Method::PATCH,
        "/mp/me/profile",
        &token,
        Some(json!({ "nickname": "小满", "level_value": 3, "level_name": "金卡会员" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (level, level_name): (i16, String) =
        sqlx::query_as("SELECT level_value, level_name FROM \"user\" WHERE id = $1")
            .bind(uid)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(level, 2);
    assert_eq!(level_name, "银卡会员");
}

#[tokio::test]
async fn user_n_12_skipped_profile_shows_default_avatar_and_entry() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, _, body) = login_new_user(&env, "wx_default_001", "13800006632").await;
    assert_eq!(body["user"]["need_profile"], true);
    let (status, me) = mp_get(&env, &token).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["nickname"], DEFAULT_NICKNAME);
    assert_eq!(me["avatar_url"], DEFAULT_AVATAR_URL);
    assert_eq!(me["avatar_is_default"], true);
    assert_eq!(me["profile_completed"], false);
    assert_eq!(me["need_profile"], true);

    let uid = user_id_by_phone(&env, "13800006632").await;
    let (_, detail) = admin_get(&env, &format!("/admin/users/{uid}"), USER_A).await;
    assert_eq!(detail["nickname"], "微信用户");
    assert_eq!(detail["avatar_is_default"], true);
    assert_eq!(detail["profile_completed"], false);
}

#[tokio::test]
async fn user_admin_list_returns_synced_avatar_only_and_omits_sensitive_fields() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, default_uid, _) = login_new_user(&env, "wx_list_default", "13800006801").await;
    let (synced_token, synced_uid, _) = login_new_user(&env, "wx_list_synced", "13800006802").await;
    let object_key = set_valid_avatar(&env, &synced_token, synced_uid).await;
    let expected_url = format!("https://oss.test.example.com/{object_key}");
    let (_, legacy_uid, _) = login_new_user(&env, "wx_list_legacy", "13800006803").await;
    // 历史遗留的微信临时链接不得透出到后台列表。
    sqlx::query("UPDATE \"user\" SET avatar_url = $2 WHERE id = $1")
        .bind(legacy_uid)
        .bind("http://tmp/wx-legacy-avatar.jpg")
        .execute(&env.pool)
        .await
        .unwrap();

    let (status, list) = admin_get(&env, "/admin/users?page_size=100", USER_A).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let items = list["items"].as_array().unwrap();
    let item_of = |uid: i64| {
        items
            .iter()
            .find(|item| item["id"].as_i64() == Some(uid))
            .unwrap_or_else(|| panic!("missing user {uid} in {list}"))
    };

    assert_eq!(item_of(default_uid)["avatar_url"], "");
    assert_eq!(item_of(default_uid)["avatar_is_default"], true);
    assert_eq!(item_of(synced_uid)["avatar_url"], expected_url);
    assert_eq!(item_of(synced_uid)["avatar_is_default"], false);
    assert_eq!(item_of(legacy_uid)["avatar_url"], "");
    assert_eq!(item_of(legacy_uid)["avatar_is_default"], true);

    let text = serde_json::to_string(&list).unwrap();
    for forbidden in [
        "13800006801",
        "13800006802",
        "13800006803",
        "phone_cipher",
        "phone_hash",
        "openid",
        "unionid",
        "wx_list_default",
        "wx-legacy-avatar",
        "http://tmp/",
        DEFAULT_AVATAR_URL,
    ] {
        assert!(
            !text.contains(forbidden),
            "unexpected {forbidden} in {text}"
        );
    }
}

#[tokio::test]
async fn user_n_13_balance_reversal_1250() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, uid, _) = login_new_user(&env, "wx_rev_001", "13800006633").await;
    credit_ok(&env, uid, 8640, "CM-OPEN", "commission:CM-OPEN").await;

    let (status, body) = reversal_req(
        &env,
        uid,
        1250,
        "CR-0012",
        Some("commission_reversal:CR-0012"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "reversal failed: {body}");
    assert_eq!(body["idempotent"], false);
    assert_eq!(body["account"]["balance_cents"], 7390);
    assert_eq!(body["account"]["balance_yuan"], "73.90");
    assert_eq!(body["ledger"]["biz_type"], "commission_reversal");
    assert_eq!(body["ledger"]["change_cents"], -1250);
    assert_eq!(body["ledger"]["balance_after_cents"], 7390);
    assert_eq!(balance_of(&env, uid).await, 7390);

    let (_, ledger) = mp_call(&env, Method::GET, "/mp/me/balance/ledger", &token, None).await;
    assert_eq!(ledger["account"]["balance_cents"], 7390);
    assert_eq!(ledger["items"][0]["biz_type"], "commission_reversal");
    assert_eq!(ledger["items"][0]["change_cents"], -1250);
    assert_eq!(ledger["items"][0]["balance_after_cents"], 7390);
}

#[tokio::test]
async fn user_n_14_point_ledger_uses_marketing_biz_types() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, uid, _) = login_new_user(&env, "wx_ptstype_001", "13800006634").await;
    point_ok(&env, uid, 1280, "payment_rebate", "10-0001", "ptype:1").await;
    point_ok(&env, uid, 80, "payment_rebate", "10-0042", "ptype:2").await;
    point_ok(&env, uid, -40, "refund_reversal", "RF-0021", "ptype:3").await;
    point_ok(&env, uid, -100, "exchange_deduct", "EX-0003", "ptype:4").await;

    let (status, ledger) = mp_call(
        &env,
        Method::GET,
        "/mp/me/points/ledger?page=1",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ledger}");
    let items = ledger["items"].as_array().unwrap();
    let types: Vec<&str> = items
        .iter()
        .map(|item| item["biz_type"].as_str().unwrap())
        .collect();
    assert!(types.contains(&"payment_rebate"));
    assert!(types.contains(&"refund_reversal"));
    assert!(types.contains(&"exchange_deduct"));
    for item in items {
        let biz_type = item["biz_type"].as_str().unwrap();
        assert!(
            !biz_type.contains("抵现") && !biz_type.contains("签到"),
            "{biz_type}"
        );
    }
    let amounts: Vec<i64> = items
        .iter()
        .map(|item| item["change_amount"].as_i64().unwrap())
        .collect();
    assert!(amounts.contains(&80));
    assert!(amounts.contains(&-40));
    assert!(amounts.contains(&-100));
    assert_eq!(ledger["account"]["balance"], 1220);
}

// ======================= 异常与边界 U-E-01 .. U-E-20 =======================

#[tokio::test]
async fn user_e_01_phone_bound_other_rejected_without_merge() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let phone = "13800006701";
    let (_, uid, first) = login_new_user(&env, "wx_bound_old", phone).await;
    let (status, body) = mp_login_with(
        &env,
        &login_code("wx_bound_new"),
        Some(&phone_code(phone)),
        false,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "PHONE_BOUND_OTHER");
    assert_eq!(body["details"]["phone_masked"], "138****6701");
    assert_eq!(body["details"]["rebind_required"], true);
    assert!(body["token"].is_null());
    assert_eq!(user_count(&env).await, 1);
    let identities: Vec<(String, bool)> =
        sqlx::query_as("SELECT openid, (unbound_at IS NOT NULL) FROM user_identity ORDER BY id")
            .fetch_all(&env.pool)
            .await
            .unwrap();
    assert_eq!(identities.len(), 1);
    assert_eq!(identities[0].0, "wx_bound_old");
    assert!(!identities[0].1);
    assert_eq!(uid, user_id_by_phone(&env, phone).await);
    assert_eq!(first["user"]["phone_masked"], "138****6701");
}

#[tokio::test]
async fn user_e_02_expired_or_forged_login_code_invalid() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let expired = login_code_at("wx_expired", Utc::now().timestamp() - 301);
    let (status, body) =
        mp_login_with(&env, &expired, Some(&phone_code("13800006702")), false).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["code"], "CODE_INVALID");
    assert!(body["token"].is_null());

    let (status, body) =
        mp_login_with(&env, "forged-code", Some(&phone_code("13800006702")), false).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["code"], "CODE_INVALID");
    assert_eq!(user_count(&env).await, 0);
    let identities: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_identity")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(identities, 0);
    let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_session")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(sessions, 0);
}

#[tokio::test]
async fn user_e_03_replayed_login_code_rejected() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let code = login_code("wx_replay");
    let (status, first) = mp_login_with(&env, &code, Some(&phone_code("13800006703")), false).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let (status, second) =
        mp_login_with(&env, &code, Some(&phone_code("13800006703")), false).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{second}");
    assert_eq!(second["code"], "CODE_INVALID");
    assert!(second["token"].is_null());
    assert_eq!(user_count(&env).await, 1);
    let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_session")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(sessions, 1);
}

#[tokio::test]
async fn user_e_04_disabled_user_login_and_refresh_403() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let phone = "13800006704";
    let (token, uid, _) = login_new_user(&env, "wx_disabled_001", phone).await;
    let (status, _) = admin_req(
        &env,
        Method::POST,
        &format!("/admin/users/{uid}/disable"),
        USER_W,
        Some(json!({ "reason": "违规" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = mp_login_with(
        &env,
        &login_code("wx_disabled_001"),
        Some(&phone_code(phone)),
        false,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "ACCOUNT_DISABLED");
    assert!(body["token"].is_null());

    let headers = [("authorization", format!("Bearer {token}"))];
    let (status, body) =
        request_with_headers(&env, Method::POST, "/mp/auth/refresh", &headers, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "ACCOUNT_DISABLED");
    assert!(body["token"].is_null());
    let sessions: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM user_session WHERE revoked_at IS NULL")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(
        sessions, 0,
        "disabled user must not receive a valid session"
    );
}

#[tokio::test]
async fn user_e_05_duplicate_commission_callback_idempotent() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, uid, _) = login_new_user(&env, "wx_idem_bal", "13800006705").await;
    let key = "commission:CM-0008";
    let (s1, r1) = credit_req(&env, uid, 1250, "CM-0008", Some(key)).await;
    assert_eq!(s1, StatusCode::OK, "{r1}");
    assert_eq!(r1["idempotent"], false);
    let ledger_id = r1["ledger"]["id"].as_i64().unwrap();
    for _ in 0..2 {
        let (status, body) = credit_req(&env, uid, 1250, "CM-0008", Some(key)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["idempotent"], true);
        assert_eq!(body["ledger"]["id"], ledger_id);
        assert_eq!(body["account"]["balance_cents"], 1250);
    }
    assert_eq!(balance_of(&env, uid).await, 1250);
    let ledger_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM balance_ledger WHERE user_id = $1 AND biz_id = 'CM-0008'",
    )
    .bind(uid)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(ledger_count, 1);
}

#[tokio::test]
async fn user_e_06_concurrent_balance_deductions_no_overdraft() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, uid, _) = login_new_user(&env, "wx_concurrent", "13800006706").await;
    credit_ok(&env, uid, 150, "CM-INIT", "commission:CM-INIT").await;
    let uri = format!("/internal/users/{uid}/balance/reversal");
    let body_a = json!({
        "amount_cents": 100,
        "biz_id": "CR-A",
        "idempotency_key": "commission_reversal:CR-A"
    });
    let body_b = json!({
        "amount_cents": 100,
        "biz_id": "CR-B",
        "idempotency_key": "commission_reversal:CR-B"
    });
    let (res_a, res_b) = tokio::join!(
        internal_request(&env, Method::POST, &uri, Some(SERVICE_TOKEN), Some(body_a)),
        internal_request(&env, Method::POST, &uri, Some(SERVICE_TOKEN), Some(body_b))
    );
    let mut ok_count = 0;
    let mut conflict_count = 0;
    for (status, body) in [res_a, res_b] {
        if status == StatusCode::OK {
            ok_count += 1;
            assert_eq!(body["account"]["balance_cents"], 50);
        } else {
            assert_eq!(status, StatusCode::CONFLICT, "{body}");
            assert_eq!(body["code"], "INSUFFICIENT_BALANCE");
            conflict_count += 1;
        }
    }
    assert_eq!(ok_count, 1, "exactly one deduction must succeed");
    assert_eq!(conflict_count, 1, "the other must be rejected");
    assert_eq!(balance_of(&env, uid).await, 50);
    let reversals: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM balance_ledger WHERE user_id = $1 AND biz_type = 'commission_reversal'",
    )
    .bind(uid)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(reversals, 1);
}

#[tokio::test]
async fn user_e_07_balance_insufficient_deduct_rejected() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, uid, _) = login_new_user(&env, "wx_insuff_bal", "13800006707").await;
    credit_ok(&env, uid, 150, "CM-INIT", "commission:CM-INIT").await;
    let (status, body) = reversal_req(
        &env,
        uid,
        200,
        "CR-TOO-MUCH",
        Some("commission_reversal:CR-TOO-MUCH"),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "INSUFFICIENT_BALANCE");
    assert_eq!(balance_of(&env, uid).await, 150);
    let reversals: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM balance_ledger WHERE user_id = $1 AND biz_type = 'commission_reversal'",
    )
    .bind(uid)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(reversals, 0);
}

#[tokio::test]
async fn user_e_08_point_insufficient_deduct_rejected() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, uid, _) = login_new_user(&env, "wx_insuff_pts", "13800006708").await;
    let (status, body) = point_req(
        &env,
        uid,
        -100,
        "exchange_deduct",
        "EX-1",
        Some("points:ex-1"),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "INSUFFICIENT_POINTS");
    assert_eq!(points_of(&env, uid).await, 0);
    let ledger_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM point_ledger WHERE user_id = $1")
            .bind(uid)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(ledger_count, 0, "must not write negative ledger row");

    point_ok(&env, uid, 100, "payment_rebate", "10-1", "points:earn").await;
    let (status, body) = point_req(
        &env,
        uid,
        -150,
        "exchange_deduct",
        "EX-2",
        Some("points:ex-2"),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "INSUFFICIENT_POINTS");
    assert_eq!(points_of(&env, uid).await, 100);
    let ledger_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM point_ledger WHERE user_id = $1")
            .bind(uid)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(ledger_count, 1);
    let (earned, spent): (i32, i32) =
        sqlx::query_as("SELECT total_earned, total_spent FROM point_account WHERE user_id = $1")
            .bind(uid)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!((earned, spent), (100, 0));
}

#[tokio::test]
async fn user_e_09_missing_idempotency_key_rejected() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, uid, _) = login_new_user(&env, "wx_no_idem", "13800006709").await;
    for (status, body) in [
        credit_req(&env, uid, 100, "CM-1", None).await,
        reversal_req(&env, uid, 100, "CR-1", None).await,
        point_req(&env, uid, 10, "payment_rebate", "10-1", None).await,
        credit_req(&env, uid, 100, "CM-2", Some("   ")).await,
        reversal_req(&env, uid, 100, "CR-2", Some("")).await,
        point_req(&env, uid, 10, "payment_rebate", "10-2", Some("")).await,
    ] {
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["code"], "IDEMPOTENCY_KEY_REQUIRED");
    }
    assert_eq!(balance_of(&env, uid).await, 0);
    assert_eq!(points_of(&env, uid).await, 0);
    let balance_ledgers: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM balance_ledger WHERE user_id = $1")
            .bind(uid)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    let point_ledgers: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM point_ledger WHERE user_id = $1")
            .bind(uid)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(balance_ledgers, 0);
    assert_eq!(point_ledgers, 0);
}

#[tokio::test]
async fn user_e_10_phone_auth_failure_creates_nothing() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let phone = "13800006710";
    for phone_code_value in [
        "mock-phone-denied".to_string(),
        "mock-phone-decrypt-fail".to_string(),
        phone_code_at(phone, Utc::now().timestamp() - 301),
    ] {
        let (status, body) = mp_login_with(
            &env,
            &login_code("wx_phone_fail"),
            Some(&phone_code_value),
            false,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["code"], "PHONE_AUTH_FAILED");
        assert_eq!(body["details"]["retryable"], true);
        assert!(body["token"].is_null());
    }
    assert_eq!(user_count(&env).await, 0);
    let identities: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_identity")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(identities, 0);
    let accounts: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM point_account")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(accounts, 0);

    // 手机号未被占用，重新授权后可正常建档
    let (status, body) = mp_login_with(
        &env,
        &login_code("wx_phone_ok"),
        Some(&phone_code(phone)),
        false,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "authenticated");
    assert_eq!(user_count(&env).await, 1);
}

#[tokio::test]
async fn user_e_11_nickname_length_validation() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, uid, _) = login_new_user(&env, "wx_nick", "13800006711").await;
    for bad in ["小".to_string(), "字".repeat(21), "   ".to_string()] {
        let (status, body) = mp_call(
            &env,
            Method::PATCH,
            "/mp/me/profile",
            &token,
            Some(json!({ "nickname": bad })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["code"], "VALIDATION_ERROR");
        assert_eq!(body["field"], "nickname");
    }
    let (_, me) = mp_get(&env, &token).await;
    assert_eq!(me["nickname"], DEFAULT_NICKNAME);
    let (status, body) = mp_call(
        &env,
        Method::PATCH,
        "/mp/me/profile",
        &token,
        Some(json!({ "nickname": "  小满  " })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["nickname"], "小满");
    let nickname: String = sqlx::query_scalar("SELECT nickname FROM \"user\" WHERE id = $1")
        .bind(uid)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(nickname, "小满");
}

#[tokio::test]
async fn user_e_12_avatar_too_large_or_non_image_rejected_keeps_old() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, uid, _) = login_new_user(&env, "wx_avatar", "13800006712").await;
    set_valid_avatar(&env, &token, uid).await;
    let old_avatar: String = sqlx::query_scalar("SELECT avatar_url FROM \"user\" WHERE id = $1")
        .bind(uid)
        .fetch_one(&env.pool)
        .await
        .unwrap();

    // 3MB 声明直接拒绝
    let (status, body) = mp_call(
        &env,
        Method::POST,
        "/mp/me/avatar-ticket",
        &token,
        Some(json!({ "filename": "big.jpg", "size_bytes": 3 * 1024 * 1024, "mime": "image/jpeg" })),
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{body}");
    assert_eq!(body["code"], "AVATAR_TOO_LARGE");

    // 非图片扩展名 / MIME
    let (status, body) = mp_call(
        &env,
        Method::POST,
        "/mp/me/avatar-ticket",
        &token,
        Some(json!({ "filename": "bad.gif", "size_bytes": 1024, "mime": "image/gif" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{body}");
    assert_eq!(body["code"], "AVATAR_TYPE_UNSUPPORTED");
    let (status, body) = mp_call(
        &env,
        Method::POST,
        "/mp/me/avatar-ticket",
        &token,
        Some(json!({ "filename": "bad.png", "size_bytes": 1024, "mime": "image/jpeg" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{body}");
    assert_eq!(body["code"], "AVATAR_MIME_MISMATCH");

    // 实际对象 3MB：拿到合法凭据后上传超大对象，完成时校验拒绝
    let (_, ticket) = mp_call(
        &env,
        Method::POST,
        "/mp/me/avatar-ticket",
        &token,
        Some(json!({ "filename": "big2.jpg", "size_bytes": 2048, "mime": "image/jpeg" })),
    )
    .await;
    let big_key = ticket["object_key"].as_str().unwrap().to_string();
    env.oss.put_object(
        &big_key,
        "image/jpeg",
        jpeg_image(3 * 1024 * 1024, 800, 800),
    );
    let (status, body) = mp_call(
        &env,
        Method::PATCH,
        "/mp/me/profile",
        &token,
        Some(json!({ "avatar_object_key": big_key })),
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{body}");
    assert_eq!(body["code"], "AVATAR_TOO_LARGE");

    // 非图片内容
    let (_, ticket) = mp_call(
        &env,
        Method::POST,
        "/mp/me/avatar-ticket",
        &token,
        Some(json!({ "filename": "fake.jpg", "size_bytes": 1024, "mime": "image/jpeg" })),
    )
    .await;
    let fake_key = ticket["object_key"].as_str().unwrap().to_string();
    env.oss
        .put_object(&fake_key, "image/jpeg", b"not-an-image".to_vec());
    let (status, body) = mp_call(
        &env,
        Method::PATCH,
        "/mp/me/profile",
        &token,
        Some(json!({ "avatar_object_key": fake_key })),
    )
    .await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{body}");
    assert_eq!(body["code"], "AVATAR_TYPE_UNSUPPORTED");

    // 非 1:1
    let (_, ticket) = mp_call(
        &env,
        Method::POST,
        "/mp/me/avatar-ticket",
        &token,
        Some(json!({ "filename": "wide.jpg", "size_bytes": 2048, "mime": "image/jpeg" })),
    )
    .await;
    let wide_key = ticket["object_key"].as_str().unwrap().to_string();
    env.oss
        .put_object(&wide_key, "image/jpeg", jpeg_image(4096, 800, 400));
    let (status, body) = mp_call(
        &env,
        Method::PATCH,
        "/mp/me/profile",
        &token,
        Some(json!({ "avatar_object_key": wide_key })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "AVATAR_NOT_SQUARE");

    // 微信临时链接不允许直接保存
    let (status, body) = mp_call(
        &env,
        Method::PATCH,
        "/mp/me/profile",
        &token,
        Some(json!({ "avatar_url": "http://tmp/wx-avatar.jpg" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "AVATAR_URL_NOT_ALLOWED");

    let current_avatar: String =
        sqlx::query_scalar("SELECT avatar_url FROM \"user\" WHERE id = $1")
            .bind(uid)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(current_avatar, old_avatar);
    let (_, me) = mp_get(&env, &token).await;
    assert_eq!(me["avatar_url"], old_avatar);
}

#[tokio::test]
async fn user_e_13_disable_twice_no_duplicate_audit() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, uid, _) = login_new_user(&env, "wx_disable_twice", "13800006713").await;
    let (status, _) = admin_req(
        &env,
        Method::POST,
        &format!("/admin/users/{uid}/disable"),
        USER_W,
        Some(json!({ "reason": "违规" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = admin_req(
        &env,
        Method::POST,
        &format!("/admin/users/{uid}/disable"),
        USER_W,
        Some(json!({ "reason": "账号安全" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "USER_ALREADY_DISABLED");
    assert!(body["message"].as_str().unwrap().contains("已是禁用状态"));
    let status_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM user_status_log WHERE user_id = $1 AND action = 'disable'",
    )
    .bind(uid)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(status_logs, 1);
    let op_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE module = 'user' AND object_id = $1 \
         AND action = 'user.disable' AND result = 1",
    )
    .bind(uid.to_string())
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(op_logs, 1);
}

#[tokio::test]
async fn user_e_14_disable_without_user_write_forbidden() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, uid, _) = login_new_user(&env, "wx_no_write", "13800006714").await;
    let (status, body) = admin_req(
        &env,
        Method::POST,
        &format!("/admin/users/{uid}/disable"),
        USER_A,
        Some(json!({ "reason": "违规" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "FORBIDDEN");
    let current_status: i16 = sqlx::query_scalar("SELECT status FROM \"user\" WHERE id = $1")
        .bind(uid)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(current_status, 1);
    let status_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM user_status_log WHERE user_id = $1 AND action = 'disable'",
    )
    .bind(uid)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(status_logs, 0);
    let denied: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE module = 'user' AND action = 'user.disable' \
         AND result = 0 AND error_code = 'FORBIDDEN'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(denied, 1);

    // 无 user:write 启用同样 403
    let (status, body) = admin_req(
        &env,
        Method::POST,
        &format!("/admin/users/{uid}/enable"),
        USER_A,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    // 无 user:read 查看列表/详情 403
    let (status, _) = admin_get(&env, "/admin/users", "").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = admin_get(&env, &format!("/admin/users/{uid}"), "").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

async fn admin_raw_post(
    env: &TestEnv,
    uri: &str,
    perms: &str,
    raw_body: &str,
) -> (StatusCode, axum::http::HeaderMap, Value) {
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    let token = env.auth_token(USER_OPS, perms).await;
    let request = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(Body::from(raw_body.to_string()))
        .unwrap();
    let response = env.router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).to_string()))
    };
    (status, headers, value)
}

#[tokio::test]
async fn user_e_14b_disable_reason_rejection_returns_unified_json_400() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, uid, _) = login_new_user(&env, "wx_disable_bad_json", "13800006716").await;
    let uri = format!("/admin/users/{uid}/disable");

    let (status, headers, body) = admin_raw_post(&env, &uri, USER_W, "{}").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        headers
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.starts_with("application/json")),
        "{headers:?}"
    );
    assert_eq!(body["code"], "VALIDATION_ERROR", "{body}");
    assert_eq!(body["field"], "reason", "{body}");
    assert!(body.get("message").is_some(), "{body}");

    let (status, headers, body) = admin_raw_post(&env, &uri, USER_W, "{\"reason\":").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        headers
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.starts_with("application/json")),
        "{headers:?}"
    );
    assert!(body.is_object(), "{body}");
    assert_eq!(body["code"], "VALIDATION_ERROR", "{body}");

    let (status, headers, body) = admin_raw_post(&env, &uri, USER_W, "{\"reason\":\"\"}").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        headers
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.starts_with("application/json")),
        "{headers:?}"
    );
    assert_eq!(body["code"], "VALIDATION_ERROR", "{body}");
    assert_eq!(body["field"], "reason", "{body}");

    let current_status: i16 = sqlx::query_scalar("SELECT status FROM \"user\" WHERE id = $1")
        .bind(uid)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(current_status, 1);
}

#[tokio::test]
async fn user_e_15_old_openid_after_rebind_requires_phone_binding() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let phone = "13800006715";
    let (_, _, first) = login_new_user(&env, "wx_old_e15", phone).await;
    let user_no = first["user"]["user_no"].as_str().unwrap().to_string();
    let (status, rebind) = mp_login_with(
        &env,
        &login_code("wx_new_e15"),
        Some(&phone_code(phone)),
        true,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rebind}");
    assert_eq!(rebind["user"]["user_no"], user_no);

    let (status, body) = mp_login_with(&env, &login_code("wx_old_e15"), None, false).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "phone_required");
    assert!(body["token"].is_null());
    assert!(body["user"].is_null());

    // 旧微信重新走手机号绑定时，仍需显式确认换绑
    let (status, body) = mp_login_with(
        &env,
        &login_code("wx_old_e15"),
        Some(&phone_code(phone)),
        false,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "PHONE_BOUND_OTHER");
    let active_openid: String = sqlx::query_scalar(
        "SELECT openid FROM user_identity WHERE user_id = \
         (SELECT id FROM \"user\" WHERE phone_hash = $1) AND unbound_at IS NULL",
    )
    .bind(hash_phone(phone))
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(active_openid, "wx_new_e15");
}

#[tokio::test]
async fn user_e_16_phone_permission_masking_and_audit() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let phone = "13800006716";
    let (_, _, _) = login_new_user(&env, "wx_phone_perm", phone).await;
    let uid = user_id_by_phone(&env, phone).await;

    // 无 user:phone:read：详情默认脱敏，不返回密文或全量号
    let (status, detail) = admin_get(&env, &format!("/admin/users/{uid}"), USER_A).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["phone_masked"], "138****6716");
    assert!(detail["phone_full"].is_null());
    let text = serde_json::to_string(&detail).unwrap();
    assert!(!text.contains(phone));
    assert!(!text.contains("phone_cipher"));
    assert!(!text.contains("phone_hash"));

    // 申请查看全量被拒 + 记审计
    let (status, body) = admin_get(
        &env,
        &format!("/admin/users/{uid}?include_phone=true"),
        USER_A,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "FORBIDDEN");
    assert!(!body.to_string().contains(phone));

    // 列表始终脱敏
    let (_, list) = admin_get(&env, "/admin/users?keyword=13800006716", USER_A).await;
    assert_eq!(list["items"][0]["phone_masked"], "138****6716");
    let list_text = serde_json::to_string(&list).unwrap();
    assert!(!list_text.contains(phone));

    let denied_logs: Vec<(String, i16, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT action, result, error_code, after_json::text FROM operation_log \
         WHERE module = 'user' AND object_id = $1 AND action = 'user.phone_view' ORDER BY id",
    )
    .bind(uid.to_string())
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(denied_logs.len(), 1);
    assert_eq!(denied_logs[0].0, "user.phone_view");
    assert_eq!(denied_logs[0].1, 0);
    assert_eq!(denied_logs[0].2.as_deref(), Some("FORBIDDEN"));
    let after = denied_logs[0].3.clone().unwrap_or_default();
    assert!(after.contains("138****6716") && !after.contains(phone));

    // 有 user:phone:read：可查看全量并写成功审计（日志仍脱敏）
    let (status, full_detail) = admin_get(
        &env,
        &format!("/admin/users/{uid}?include_phone=true"),
        USER_P,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{full_detail}");
    assert_eq!(full_detail["phone_full"], phone);
    assert_eq!(full_detail["phone_masked"], "138****6716");
    let full_log: (String, i16, Option<String>) = sqlx::query_as(
        "SELECT action, result, after_json::text FROM operation_log \
         WHERE module = 'user' AND object_id = $1 AND action = 'user.phone_view' AND result = 1 \
         ORDER BY id DESC LIMIT 1",
    )
    .bind(uid.to_string())
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(full_log.0, "user.phone_view");
    assert_eq!(full_log.1, 1);
    let log_text = full_log.2.unwrap_or_default();
    assert!(log_text.contains("138****6716"));
    assert!(!log_text.contains(phone));

    let raw_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE module = 'user' \
         AND (COALESCE(before_json::text,'') LIKE '%13800006716%' \
              OR COALESCE(after_json::text,'') LIKE '%13800006716%')",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(raw_logs, 0);

    // 超管旁路权限，默认返回全量
    let (status, super_detail) =
        admin_get(&env, &format!("/admin/users/{uid}"), "super_admin").await;
    assert_eq!(status, StatusCode::OK, "{super_detail}");
    assert_eq!(super_detail["phone_full"], phone);
}

/// 09 S-E-01：商品运营（仅 user:read）调用用户详情申请完整手机号 -> 403 FORBIDDEN；
/// 普通详情仍可用且返回脱敏手机号，列表仍为脱敏值。
#[tokio::test]
async fn user_s_e_01_product_ops_detail_phone_denied_and_list_masked() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let phone = "13800006719";
    let (_, _, _) = login_new_user(&env, "wx_product_ops", phone).await;
    let uid = user_id_by_phone(&env, phone).await;

    // 商品运营权限等价：user:read（无 user:phone:read）
    let product_ops = "user:read";
    let (status, detail) = admin_get(&env, &format!("/admin/users/{uid}"), product_ops).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["phone_masked"], "138****6719");
    assert!(detail["phone_full"].is_null());

    let (status, requested) = admin_get(
        &env,
        &format!("/admin/users/{uid}?include_phone=true"),
        product_ops,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{requested}");
    assert_eq!(requested["code"], "FORBIDDEN");
    assert!(!requested.to_string().contains(phone));

    let (_, list) = admin_get(&env, "/admin/users?keyword=13800006719", product_ops).await;
    assert_eq!(list["items"][0]["phone_masked"], "138****6719");
    assert!(!serde_json::to_string(&list).unwrap().contains(phone));

    let denied: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE module = 'user' AND action = 'user.phone_view' \
         AND result = 0 AND error_code = 'FORBIDDEN'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(denied, 1);
}

#[tokio::test]
async fn user_e_17_archive_expired_ledgers_keeps_accounts() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, uid, _) = login_new_user(&env, "wx_archive", "13800006717").await;
    sqlx::query(
        "UPDATE point_account SET balance = 120, total_earned = 200, total_spent = 80 WHERE user_id = $1",
    )
    .bind(uid)
    .execute(&env.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE balance_account SET balance_cents = 8640 WHERE user_id = $1")
        .bind(uid)
        .execute(&env.pool)
        .await
        .unwrap();
    let old = Utc::now() - Duration::days(731);
    let recent = Utc::now() - Duration::days(1);
    for (key, created) in [("archive:old:p", old), ("archive:new:p", recent)] {
        sqlx::query(
            "INSERT INTO point_ledger (user_id, change_amount, balance_after, biz_type, biz_id, \
             idempotency_key, remark, created_at) VALUES ($1, 10, 120, 'payment_rebate', $2, $3, '归档测试', $4)",
        )
        .bind(uid)
        .bind(key)
        .bind(key)
        .bind(created)
        .execute(&env.pool)
        .await
        .unwrap();
    }
    for (key, created) in [("archive:old:b", old), ("archive:new:b", recent)] {
        sqlx::query(
            "INSERT INTO balance_ledger (user_id, change_cents, balance_after_cents, biz_type, \
             biz_id, idempotency_key, remark, created_at) \
             VALUES ($1, 1000, 8640, 'commission', $2, $3, '归档测试', $4)",
        )
        .bind(uid)
        .bind(key)
        .bind(key)
        .bind(created)
        .execute(&env.pool)
        .await
        .unwrap();
    }

    let result = env
        .users
        .archive_expired_ledgers(Utc::now())
        .await
        .expect("archive");
    assert_eq!(result.point_archived, 1);
    assert_eq!(result.balance_archived, 1);

    let old_point_online: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM point_ledger WHERE idempotency_key = 'archive:old:p'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let old_point_archived: String = sqlx::query_scalar(
        "SELECT biz_id FROM point_ledger_archive WHERE idempotency_key = 'archive:old:p'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let old_balance_online: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM balance_ledger WHERE idempotency_key = 'archive:old:b'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let old_balance_archived: String = sqlx::query_scalar(
        "SELECT biz_id FROM balance_ledger_archive WHERE idempotency_key = 'archive:old:b'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(old_point_online, 0);
    assert_eq!(old_balance_online, 0);
    assert_eq!(old_point_archived, "archive:old:p");
    assert_eq!(old_balance_archived, "archive:old:b");

    let recent_point: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM point_ledger WHERE idempotency_key = 'archive:new:p'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let recent_balance: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM balance_ledger WHERE idempotency_key = 'archive:new:b'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(recent_point, 1);
    assert_eq!(recent_balance, 1);

    let (balance, earned, spent): (i32, i32, i32) = sqlx::query_as(
        "SELECT balance, total_earned, total_spent FROM point_account WHERE user_id = $1",
    )
    .bind(uid)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!((balance, earned, spent), (120, 200, 80));
    assert_eq!(balance_of(&env, uid).await, 8640);
    // 归档可追溯：归档批次时间已记录
    let archived_at: chrono::DateTime<Utc> = sqlx::query_scalar(
        "SELECT archived_at FROM balance_ledger_archive WHERE idempotency_key = 'archive:old:b'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(archived_at > old);
}

#[tokio::test]
async fn user_e_18_disabled_old_token_rejected_within_5s() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, uid, _) = login_new_user(&env, "wx_e18", "13800006718").await;
    credit_ok(&env, uid, 8640, "CM-E18", "commission:CM-E18").await;
    let (status, _) = admin_req(
        &env,
        Method::POST,
        &format!("/admin/users/{uid}/disable"),
        USER_W,
        Some(json!({ "reason": "账号安全" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let start = std::time::Instant::now();
    let (status, body) = mp_get(&env, &token).await;
    assert!(
        status == StatusCode::FORBIDDEN || status == StatusCode::UNAUTHORIZED,
        "expected 401/403, got {status}: {body}"
    );
    assert!(start.elapsed() < Duration::seconds(5).to_std().unwrap());
    let text = serde_json::to_string(&body).unwrap();
    assert!(
        !text.contains("U1"),
        "must not return business data: {text}"
    );
    assert!(!text.contains("8640"));
    assert!(text.contains("ACCOUNT_DISABLED") || text.contains("SESSION_EXPIRED"));

    let (status, body) = mp_call(&env, Method::GET, "/mp/me/points/ledger", &token, None).await;
    assert!(status == StatusCode::FORBIDDEN || status == StatusCode::UNAUTHORIZED);
    assert!(body.get("items").is_none());
}

#[tokio::test]
async fn user_e_19_db_check_rejects_negative_account() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, uid, _) = login_new_user(&env, "wx_e19", "13800006720").await;
    credit_ok(&env, uid, 150, "CM-E19", "commission:CM-E19").await;
    point_ok(&env, uid, 20, "payment_rebate", "10-E19", "points:e19").await;

    let mut tx = env.pool.begin().await.unwrap();
    let balance_err =
        sqlx::query("UPDATE balance_account SET balance_cents = -1 WHERE user_id = $1")
            .bind(uid)
            .execute(&mut *tx)
            .await
            .unwrap_err();
    assert!(
        balance_err.to_string().contains("ck_balance_non_negative"),
        "unexpected error: {balance_err}"
    );
    tx.rollback().await.unwrap();
    assert_eq!(balance_of(&env, uid).await, 150);

    let mut tx = env.pool.begin().await.unwrap();
    let point_err = sqlx::query("UPDATE point_account SET balance = -1 WHERE user_id = $1")
        .bind(uid)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert!(
        point_err
            .to_string()
            .contains("ck_point_balance_non_negative"),
        "unexpected error: {point_err}"
    );
    tx.rollback().await.unwrap();
    assert_eq!(points_of(&env, uid).await, 20);
}

#[tokio::test]
async fn user_e_20_duplicate_reversal_callback_idempotent() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, uid, _) = login_new_user(&env, "wx_e20", "13800006721").await;
    credit_ok(&env, uid, 8640, "CM-OPEN", "commission:CM-OPEN").await;
    let key = "commission_reversal:CR-0020";
    let (s1, r1) = reversal_req(&env, uid, 1250, "CR-0020", Some(key)).await;
    assert_eq!(s1, StatusCode::OK, "{r1}");
    assert_eq!(r1["idempotent"], false);
    let ledger_id = r1["ledger"]["id"].as_i64().unwrap();
    for _ in 0..2 {
        let (status, body) = reversal_req(&env, uid, 1250, "CR-0020", Some(key)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["idempotent"], true);
        assert_eq!(body["ledger"]["id"], ledger_id);
        assert_eq!(body["account"]["balance_cents"], 7390);
    }
    assert_eq!(balance_of(&env, uid).await, 7390);
    let reversals: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM balance_ledger WHERE user_id = $1 AND biz_type = 'commission_reversal'",
    )
    .bind(uid)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(reversals, 1);
}

// ======================= 迁移 / 鉴权隔离 / 约束 / 附加边界 =======================

#[tokio::test]
async fn user_migration_down_then_up_reversible() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let migrations_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("migrations");
    let down =
        std::fs::read_to_string(migrations_dir.join("20261225120000_create_user_module.down.sql"))
            .unwrap();
    let up =
        std::fs::read_to_string(migrations_dir.join("20261225120000_create_user_module.up.sql"))
            .unwrap();
    let mut conn = env.pool.acquire().await.unwrap();
    sqlx::raw_sql(&down).execute(&mut *conn).await.unwrap();
    for table in [
        "\"user\"",
        "user_identity",
        "user_level",
        "point_account",
        "point_ledger",
        "balance_account",
        "balance_ledger",
        "user_status_log",
        "user_session",
        "wechat_code_usage",
        "point_ledger_archive",
        "balance_ledger_archive",
    ] {
        let reg: Option<String> =
            sqlx::query_scalar(&format!("SELECT to_regclass('{table}')::text"))
                .fetch_one(&mut *conn)
                .await
                .unwrap();
        assert!(reg.is_none(), "{table} should be dropped");
    }
    let seq_reg: Option<String> = sqlx::query_scalar("SELECT to_regclass('user_no_seq')::text")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert!(seq_reg.is_none());
    let fn_reg: Option<String> =
        sqlx::query_scalar("SELECT to_regprocedure('ledger_append_only()')::text")
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    assert!(fn_reg.is_none());

    sqlx::raw_sql(&up).execute(&mut *conn).await.unwrap();
    let reg: Option<String> = sqlx::query_scalar("SELECT to_regclass('\"user\"')::text")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert!(reg.is_some());
    let levels: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_level")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert_eq!(levels, 4);
    let triggers: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pg_trigger t JOIN pg_class c ON c.oid = t.tgrelid \
         JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE NOT t.tgisinternal AND n.nspname = current_schema() \
           AND c.relname IN ('point_ledger', 'balance_ledger')",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(triggers, 4);
    let constraints: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pg_constraint co \
         JOIN pg_namespace n ON n.oid = co.connamespace \
         WHERE n.nspname = current_schema() AND co.conname IN \
         ('uk_user_phone_hash','uk_user_no','uk_identity_openid','uk_point_idem', \
          'uk_balance_idem','ck_balance_non_negative','ck_point_balance_non_negative')",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(constraints, 7);
}

#[tokio::test]
async fn user_auth_token_isolation_and_internal_service_token() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (mp_token, uid, _) = login_new_user(&env, "wx_isolate", "13800006730").await;
    let admin_token = env.auth_token(USER_OPS, USER_A).await;

    // C 端令牌不能访问后台接口（09 S-E-16）
    let headers = [("authorization", format!("Bearer {mp_token}"))];
    let (status, body) =
        request_with_headers(&env, Method::GET, "/admin/users", &headers, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    let (status, _) = request_with_headers(
        &env,
        Method::GET,
        &format!("/admin/users/{uid}"),
        &headers,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // 后台令牌不能访问 C 端个人中心 / 刷新
    let admin_headers = [("authorization", format!("Bearer {admin_token}"))];
    let (status, body) =
        request_with_headers(&env, Method::GET, "/mp/me", &admin_headers, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    let (status, _) =
        request_with_headers(&env, Method::POST, "/mp/auth/refresh", &admin_headers, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // 内部契约必须使用服务凭证，后台令牌 / 用户令牌 / 错误凭证均 401
    let body =
        json!({ "amount_cents": 100, "biz_id": "CM-ISO", "idempotency_key": "commission:CM-ISO" });
    let uri = format!("/internal/users/{uid}/balance/credit");
    let (status, _) =
        request_with_headers(&env, Method::POST, &uri, &admin_headers, Some(body.clone())).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) =
        request_with_headers(&env, Method::POST, &uri, &headers, Some(body.clone())).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = internal_request(
        &env,
        Method::POST,
        &uri,
        Some("wrong-token"),
        Some(body.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = internal_request(&env, Method::POST, &uri, None, Some(body)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, created) =
        internal_request(
            &env,
            Method::POST,
            &uri,
            Some(SERVICE_TOKEN),
            Some(json!({ "amount_cents": 100, "biz_id": "CM-ISO", "idempotency_key": "commission:CM-ISO" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");
}

#[tokio::test]
async fn user_agreements_required_and_profile_version_idempotent() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    for (terms, privacy, field) in [
        (false, false, "agreed_terms"),
        (false, true, "agreed_terms"),
        (true, false, "agreed_privacy"),
    ] {
        let (status, body) = mp_login_raw(
            &env,
            json!({
                "code": login_code("wx_agree"),
                "phone_code": phone_code("13800006731"),
                "agreed_terms": terms,
                "agreed_privacy": privacy
            }),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["code"], "TERMS_NOT_ACCEPTED");
        assert_eq!(body["field"], field);
    }
    assert_eq!(user_count(&env).await, 0);
    // 协议拒绝不应消耗登录 code 之外的业务写入；正常同意后可登录
    let (token, _, _) = login_new_user(&env, "wx_version", "13800006731").await;
    // D-02-02：/mp/me 返回资料乐观锁 version
    let (status, me) = mp_get(&env, &token).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(me["version"], 0);

    let (status, first) = mp_call(
        &env,
        Method::PATCH,
        "/mp/me/profile",
        &token,
        Some(json!({ "nickname": "小满", "version": 0 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["nickname"], "小满");
    assert_eq!(first["version"], 1);
    // 同一资料版本重复提交幂等成功（不递增版本）
    let (status, repeat) = mp_call(
        &env,
        Method::PATCH,
        "/mp/me/profile",
        &token,
        Some(json!({ "nickname": "小满", "version": 0 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{repeat}");
    assert_eq!(repeat["nickname"], "小满");
    assert_eq!(repeat["version"], 1);
    let (_, me) = mp_get(&env, &token).await;
    assert_eq!(me["version"], 1);
    // 不同内容但旧版本 -> 409 JSON（code + field）
    let (status, conflict) = mp_call(
        &env,
        Method::PATCH,
        "/mp/me/profile",
        &token,
        Some(json!({ "nickname": "小满二号", "version": 0 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{conflict}");
    assert_eq!(conflict["code"], "VERSION_CONFLICT");
    assert_eq!(conflict["field"], "version");
    // 新版本 -> 成功
    let (status, updated) = mp_call(
        &env,
        Method::PATCH,
        "/mp/me/profile",
        &token,
        Some(json!({ "nickname": "小满二号", "version": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["nickname"], "小满二号");
    assert_eq!(updated["version"], 2);
    // 旧版小程序不传 version：保持现有内容幂等行为，不同内容更新并递增版本
    let (status, legacy_repeat) = mp_call(
        &env,
        Method::PATCH,
        "/mp/me/profile",
        &token,
        Some(json!({ "nickname": "小满二号" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{legacy_repeat}");
    assert_eq!(legacy_repeat["version"], 2);
    let (status, legacy_updated) = mp_call(
        &env,
        Method::PATCH,
        "/mp/me/profile",
        &token,
        Some(json!({ "nickname": "小满三号" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{legacy_updated}");
    assert_eq!(legacy_updated["nickname"], "小满三号");
    assert_eq!(legacy_updated["version"], 3);
    let (_, me) = mp_get(&env, &token).await;
    assert_eq!(me["version"], 3);
}

#[tokio::test]
async fn user_refresh_logout_rotation_and_audit() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, uid, _) = login_new_user(&env, "wx_refresh", "13800006732").await;
    let headers = [("authorization", format!("Bearer {token}"))];
    let (status, refreshed) =
        request_with_headers(&env, Method::POST, "/mp/auth/refresh", &headers, None).await;
    assert_eq!(status, StatusCode::OK, "{refreshed}");
    let new_token = refreshed["token"].as_str().unwrap().to_string();
    assert_ne!(new_token, token);
    assert_eq!(refreshed["user"]["user_no"].as_str().unwrap().len(), 7);
    let (status, _) = mp_get(&env, &token).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, me) = mp_get(&env, &new_token).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["phone_masked"], "138****6732");

    let (status, logged_out) =
        mp_call(&env, Method::POST, "/mp/auth/logout", &new_token, None).await;
    assert_eq!(status, StatusCode::OK, "{logged_out}");
    assert_eq!(logged_out["logged_out"], true);
    let (status, _) = mp_get(&env, &new_token).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // 登录审计包含协议版本
    let reason: String = sqlx::query_scalar(
        "SELECT reason FROM user_status_log WHERE user_id = $1 AND action = 'login' \
         ORDER BY id DESC LIMIT 1",
    )
    .bind(uid)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(reason.contains("v1"), "{reason}");
}

#[tokio::test]
async fn user_db_constraints_and_append_only_ledgers() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, uid, _) = login_new_user(&env, "wx_constraints", "13800006733").await;
    credit_ok(&env, uid, 500, "CM-C1", "commission:CM-C1").await;
    point_ok(&env, uid, 50, "payment_rebate", "10-C1", "points:c1").await;

    // 唯一手机号哈希 / openid / 幂等键
    let phone_hash = hash_phone("13800006733");
    let dup_phone = sqlx::query(
        "INSERT INTO \"user\" (user_no, phone_cipher, phone_hash, phone_masked) \
         VALUES ('U999999', 'v1:a:b', $1, '138****6733')",
    )
    .bind(&phone_hash)
    .execute(&env.pool)
    .await;
    assert!(dup_phone.is_err());

    let dup_openid = sqlx::query(
        "INSERT INTO user_identity (user_id, provider, openid) VALUES ($1, 'wechat', 'wx_constraints')",
    )
    .bind(uid)
    .execute(&env.pool)
    .await;
    assert!(dup_openid.is_err());

    let dup_idem = sqlx::query(
        "INSERT INTO point_ledger (user_id, change_amount, balance_after, biz_type, biz_id, idempotency_key) \
         VALUES ($1, 1, 1, 'payment_rebate', 'x', 'points:c1')",
    )
    .bind(uid)
    .execute(&env.pool)
    .await;
    assert!(dup_idem.is_err());

    // 流水不可修改 / 不可删除 / 不可 truncate
    let update_point =
        sqlx::query("UPDATE point_ledger SET change_amount = 999 WHERE user_id = $1")
            .bind(uid)
            .execute(&env.pool)
            .await;
    assert!(update_point.is_err());
    let delete_point = sqlx::query("DELETE FROM point_ledger WHERE user_id = $1")
        .bind(uid)
        .execute(&env.pool)
        .await;
    assert!(delete_point.is_err());
    let update_balance =
        sqlx::query("UPDATE balance_ledger SET change_cents = 999 WHERE user_id = $1")
            .bind(uid)
            .execute(&env.pool)
            .await;
    assert!(update_balance.is_err());
    let delete_balance = sqlx::query("DELETE FROM balance_ledger WHERE user_id = $1")
        .bind(uid)
        .execute(&env.pool)
        .await;
    assert!(delete_balance.is_err());
    let truncate = sqlx::query("TRUNCATE point_ledger")
        .execute(&env.pool)
        .await;
    assert!(truncate.is_err());

    // 数据库约束拒绝非法昵称
    let bad_nick = sqlx::query("UPDATE \"user\" SET nickname = '小' WHERE id = $1")
        .bind(uid)
        .execute(&env.pool)
        .await;
    assert!(bad_nick.is_err());

    // 余额与流水仍可用
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM point_ledger WHERE user_id = $1")
        .bind(uid)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
}
