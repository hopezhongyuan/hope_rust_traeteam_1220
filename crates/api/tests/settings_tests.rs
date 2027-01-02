mod common;

use axum::http::{Method, StatusCode};
use chrono::{Duration, Utc};
use common::*;
use serde_json::{json, Value};
use shop_domain::settings::PERMISSION_CATALOG;
use shop_infra::settings::crypto::{
    decrypt_phone, encrypt_phone, hash_password, hash_phone, phone_key_from_str,
};

async fn seed_super(env: &TestEnv, phone: &str, password: &str) -> (i64, String) {
    let password_hash = hash_password(password).unwrap();
    let phone_hash = hash_phone(phone);
    let phone_cipher = encrypt_phone(phone, &phone_key_from_str("")).unwrap();
    let masked = shop_domain::settings::mask_phone(phone);
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO admin_user \
         (name, phone_cipher, phone_hash, phone_masked, password_hash, role_id, is_super, status, \
          must_change_password, failed_count, created_by) \
         VALUES ('超级管理员', $1, $2, $3, $4, 1, 1, 1, 0, 0, 1) RETURNING id",
    )
    .bind(&phone_cipher)
    .bind(&phone_hash)
    .bind(&masked)
    .bind(&password_hash)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let (status, body) = login(env, phone, password).await;
    assert_eq!(status, StatusCode::OK, "super login failed: {body}");
    let token = body["token"].as_str().unwrap().to_string();
    (id, token)
}

async fn login(env: &TestEnv, phone: &str, password: &str) -> (StatusCode, Value) {
    request(
        env,
        Method::POST,
        "/admin/auth/login",
        None,
        Some(json!({ "phone": phone, "password": password })),
    )
    .await
}

async fn login_with_headers(
    env: &TestEnv,
    phone: &str,
    password: &str,
    extra: &[(&str, String)],
) -> (StatusCode, Value) {
    let mut headers: Vec<(&str, String)> = extra.to_vec();
    headers.push(("x-request-id", "test-request".to_string()));
    request_with_headers(
        env,
        Method::POST,
        "/admin/auth/login",
        &headers,
        Some(json!({ "phone": phone, "password": password })),
    )
    .await
}

async fn auth_call(
    env: &TestEnv,
    method: Method,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let headers = [("authorization", format!("Bearer {token}"))];
    request_with_headers(env, method, uri, &headers, body).await
}

async fn create_account(
    env: &TestEnv,
    token: &str,
    name: &str,
    phone: &str,
    role_id: i64,
    password: Option<&str>,
) -> (StatusCode, Value) {
    let mut body = json!({
        "name": name,
        "phone": phone,
        "role_id": role_id,
    });
    if let Some(password) = password {
        body["password"] = json!(password);
    }
    auth_call(
        env,
        Method::POST,
        "/admin/settings/accounts",
        token,
        Some(body),
    )
    .await
}

async fn create_account_ok(
    env: &TestEnv,
    token: &str,
    name: &str,
    phone: &str,
    role_id: i64,
    password: &str,
) -> i64 {
    let (status, body) = create_account(env, token, name, phone, role_id, Some(password)).await;
    assert_eq!(status, StatusCode::OK, "create account failed: {body}");
    body["account"]["id"].as_i64().unwrap()
}

/// 首次登录并完成改密，返回可访问业务接口的会话令牌。
async fn login_and_change_password(
    env: &TestEnv,
    phone: &str,
    initial_password: &str,
    new_password: &str,
) -> String {
    let (status, body) = login(env, phone, initial_password).await;
    assert_eq!(status, StatusCode::OK, "initial login failed: {body}");
    let token = body["token"].as_str().unwrap().to_string();
    let (status, changed) = auth_call(
        env,
        Method::POST,
        "/admin/auth/change-password",
        &token,
        Some(json!({
            "old_password": initial_password,
            "new_password": new_password,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "change password failed: {changed}");
    token
}

async fn get_logs(env: &TestEnv, token: &str, query: &str) -> Value {
    let (status, body) = auth_call(
        env,
        Method::GET,
        &format!("/admin/settings/logs?{query}"),
        token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "list logs failed: {body}");
    body
}

async fn log_count_by_action(env: &TestEnv, action: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM operation_log WHERE action = $1")
        .bind(action)
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

// ---------------- 正常路径 S-N-01 .. S-N-15 ----------------

#[tokio::test]
async fn settings_n_01_create_account_and_audit_log() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let (status, created) =
        create_account(&env, &token, "周明", "13900001111", 2, Some("InitPass123")).await;
    assert_eq!(status, StatusCode::OK, "{created}");
    assert_eq!(created["account"]["name"], "周明");
    assert_eq!(created["account"]["phone_masked"], "139****1111");
    assert_eq!(created["account"]["role_name"], "商品运营");
    assert_eq!(created["account"]["must_change_password"], true);

    let (status, list) =
        auth_call(&env, Method::GET, "/admin/settings/accounts", &token, None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], 2);
    assert!(list["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["phone_masked"] == "139****1111"));

    let logs = get_logs(&env, &token, "action=account.create").await;
    assert_eq!(logs["total"], 1);
    let item = &logs["items"][0];
    assert_eq!(item["actor_name"], "超级管理员");
    assert_eq!(item["actor_role"], "超管");
    assert_eq!(item["result"], 1);
    assert_eq!(item["object_label"], "139****1111");
    let (status, detail) = auth_call(
        &env,
        Method::GET,
        &format!("/admin/settings/logs/{}", item["id"]),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["after_json"]["role_name"], "商品运营");
    assert_eq!(detail["after_json"]["phone_masked"], "139****1111");
    assert!(detail["after_json"].get("password").is_none());
    assert_eq!(detail["ip"], "127.0.0.1");
    env.cleanup().await;
}

#[tokio::test]
async fn settings_acc_01_list_accounts_search_full_phone_and_fuzzy_keyword() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    create_account_ok(&env, &token, "Alice", "13900001111", 2, "InitPass123").await;
    create_account_ok(&env, &token, "Bob", "13712345678", 2, "InitPass123").await;

    // 完整 11 位手机号按 phone_hash 精确匹配。
    let (status, by_phone) = auth_call(
        &env,
        Method::GET,
        "/admin/settings/accounts?keyword=13900001111",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{by_phone}");
    assert_eq!(by_phone["total"], 1, "{by_phone}");
    assert_eq!(by_phone["items"][0]["name"], "Alice");
    assert_eq!(by_phone["items"][0]["phone_masked"], "139****1111");

    // 非 11 位关键词仍走姓名/脱敏号模糊匹配。
    for (keyword, expected_name) in [
        ("alice", "Alice"),
        ("139****1111", "Alice"),
        ("1111", "Alice"),
        ("Bob", "Bob"),
    ] {
        let (status, body) = auth_call(
            &env,
            Method::GET,
            &format!("/admin/settings/accounts?keyword={keyword}"),
            &token,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{keyword}: {body}");
        assert_eq!(body["total"], 1, "{keyword}: {body}");
        assert_eq!(body["items"][0]["name"], expected_name, "{keyword}: {body}");
    }
    env.cleanup().await;
}

#[tokio::test]
async fn settings_n_02_first_login_forces_password_change() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    create_account_ok(&env, &token, "新员工", "13900001112", 2, "InitPass123").await;

    let (status, login_body) = login(&env, "13900001112", "InitPass123").await;
    assert_eq!(status, StatusCode::OK, "{login_body}");
    assert_eq!(login_body["must_change_password"], true);
    let user_token = login_body["token"].as_str().unwrap().to_string();

    let (status, blocked) = auth_call(
        &env,
        Method::GET,
        "/admin/settings/accounts",
        &user_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{blocked}");
    assert_eq!(blocked["code"], "PASSWORD_CHANGE_REQUIRED");

    let (status, changed) = auth_call(
        &env,
        Method::POST,
        "/admin/auth/change-password",
        &user_token,
        Some(json!({ "old_password": "InitPass123", "new_password": "NewPass456" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    assert_eq!(changed["changed"], true);

    let (status, old_login) = login(&env, "13900001112", "InitPass123").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{old_login}");
    assert_eq!(old_login["code"], "BAD_CREDENTIALS");

    let (status, new_login) = login(&env, "13900001112", "NewPass456").await;
    assert_eq!(status, StatusCode::OK, "{new_login}");
    assert_eq!(new_login["must_change_password"], false);
    let new_token = new_login["token"].as_str().unwrap();
    let (status, products) = auth_call(&env, Method::GET, "/admin/products", new_token, None).await;
    assert_eq!(status, StatusCode::OK, "{products}");
    let (status, me) = auth_call(&env, Method::GET, "/admin/auth/me", new_token, None).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(me["user"]["must_change_password"], false);
    assert_eq!(log_count_by_action(&env, "auth.password_change").await, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn settings_log_password_change_keeps_must_change_password() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    create_account_ok(&env, &token, "改密日志", "13900001119", 2, "InitPass123").await;
    let (_, login_body) = login(&env, "13900001119", "InitPass123").await;
    let user_token = login_body["token"].as_str().unwrap().to_string();
    let (status, changed) = auth_call(
        &env,
        Method::POST,
        "/admin/auth/change-password",
        &user_token,
        Some(json!({ "old_password": "InitPass123", "new_password": "NewPass456" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    let logs = get_logs(&env, &token, "action=auth.password_change").await;
    assert_eq!(logs["total"], 1, "{logs}");
    let (status, detail) = auth_call(
        &env,
        Method::GET,
        &format!("/admin/settings/logs/{}", logs["items"][0]["id"]),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(
        detail["before_json"],
        json!({ "must_change_password": true })
    );
    assert_eq!(
        detail["after_json"],
        json!({ "must_change_password": false })
    );
    let text = detail.to_string();
    assert!(!text.contains("InitPass123"), "{text}");
    assert!(!text.contains("NewPass456"), "{text}");
    for key in ["password", "old_password", "new_password", "password_hash"] {
        assert!(detail["before_json"].get(key).is_none(), "{key}");
        assert!(detail["after_json"].get(key).is_none(), "{key}");
    }
    env.cleanup().await;
}

#[tokio::test]
async fn settings_n_03_disable_account_revokes_session_and_blocks_login() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let account_id =
        create_account_ok(&env, &token, "待停用", "13900001113", 2, "InitPass123").await;
    let (_, login_body) = login(&env, "13900001113", "InitPass123").await;
    let user_token = login_body["token"].as_str().unwrap().to_string();

    let (status, disabled) = auth_call(
        &env,
        Method::POST,
        &format!("/admin/settings/accounts/{account_id}/disable"),
        &token,
        Some(json!({ "reason": "离职", "note": "已办理交接" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{disabled}");
    assert_eq!(disabled["status"], 0);
    assert_eq!(disabled["disabled_reason"], "离职：已办理交接");

    let (status, me) = auth_call(&env, Method::GET, "/admin/auth/me", &user_token, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{me}");
    assert_eq!(me["code"], "SESSION_EXPIRED");
    assert_eq!(me["message"], "登录状态已失效，请重新登录");
    assert_eq!(me["details"]["reason"], "revoked");
    assert!(me["details"]["expires_at"].as_str().is_some(), "{me}");

    let (status, blocked) = login(&env, "13900001113", "InitPass123").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{blocked}");
    assert_eq!(blocked["code"], "ACCOUNT_DISABLED");
    assert_eq!(log_count_by_action(&env, "account.disable").await, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn settings_n_04_enable_account_keeps_role_and_logs() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let account_id =
        create_account_ok(&env, &token, "重新启用", "13900001114", 2, "InitPass123").await;
    let (status, _) = auth_call(
        &env,
        Method::POST,
        &format!("/admin/settings/accounts/{account_id}/disable"),
        &token,
        Some(json!({ "reason": "岗位调整" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, enabled) = auth_call(
        &env,
        Method::POST,
        &format!("/admin/settings/accounts/{account_id}/enable"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{enabled}");
    assert_eq!(enabled["status"], 1);
    assert_eq!(enabled["role_name"], "商品运营");
    let (status, login_body) = login(&env, "13900001114", "InitPass123").await;
    assert_eq!(status, StatusCode::OK, "{login_body}");
    assert_eq!(login_body["user"]["role_name"], "商品运营");
    assert_eq!(log_count_by_action(&env, "account.create").await, 1);
    assert_eq!(log_count_by_action(&env, "account.disable").await, 1);
    assert_eq!(log_count_by_action(&env, "account.enable").await, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn settings_n_05_reset_password_revokes_sessions_and_forces_change() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let account_id =
        create_account_ok(&env, &token, "重置对象", "13900001115", 2, "InitPass123").await;
    let (_, login_body) = login(&env, "13900001115", "InitPass123").await;
    let user_token = login_body["token"].as_str().unwrap().to_string();

    let (status, reset) = auth_call(
        &env,
        Method::POST,
        &format!("/admin/settings/accounts/{account_id}/reset-password"),
        &token,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reset}");
    let generated = reset["generated_password"].as_str().unwrap().to_string();
    assert!(shop_domain::settings::validate_password_strength(&generated, "new_password").is_ok());

    let (status, me) = auth_call(&env, Method::GET, "/admin/auth/me", &user_token, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{me}");

    let (status, old_login) = login(&env, "13900001115", "InitPass123").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{old_login}");
    let (status, new_login) = login(&env, "13900001115", &generated).await;
    assert_eq!(status, StatusCode::OK, "{new_login}");
    assert_eq!(new_login["must_change_password"], true);

    let logs = get_logs(&env, &token, "action=account.reset_password").await;
    assert_eq!(logs["total"], 1);
    assert_eq!(logs["items"][0]["actor_name"], "超级管理员");
    env.cleanup().await;
}

#[tokio::test]
async fn settings_n_06_login_success_clears_failures_and_records_ip() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let account_id =
        create_account_ok(&env, &token, "登录用户", "13900001116", 2, "InitPass123").await;
    sqlx::query("UPDATE admin_user SET failed_count = 2 WHERE id = $1")
        .bind(account_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, body) = login_with_headers(
        &env,
        "13900001116",
        "InitPass123",
        &[("x-forwarded-for", "203.0.113.9".to_string())],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (failed_count, ip): (i16, Option<String>) =
        sqlx::query_as("SELECT failed_count, host(last_login_ip) FROM admin_user WHERE id = $1")
            .bind(account_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(failed_count, 0);
    assert_eq!(ip.as_deref(), Some("203.0.113.9"));
    let logs = get_logs(
        &env,
        &token,
        &format!("action=auth.login_success&actor_id={account_id}"),
    )
    .await;
    assert_eq!(logs["total"], 1);
    assert_eq!(logs["items"][0]["ip"], "203.0.113.9");
    env.cleanup().await;
}

#[tokio::test]
async fn settings_n_07_role_permissions_take_effect_and_log() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let (status, role) = auth_call(
        &env,
        Method::POST,
        "/admin/settings/roles",
        &token,
        Some(json!({
            "name": "内容运营",
            "description": "自定义角色",
            "permission_codes": []
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{role}");
    let role_id = role["id"].as_i64().unwrap();
    let codes = [
        "product:write",
        "product:schedule",
        "asset:read",
        "asset:upload",
        "asset:manage",
        "inventory:read",
        "inventory:in",
        "inventory:out",
        "inventory:stocktake",
        "order:read",
        "order:ship",
        "user:read",
    ];
    let (status, saved) = auth_call(
        &env,
        Method::PUT,
        &format!("/admin/settings/roles/{role_id}/permissions"),
        &token,
        Some(json!({ "permission_codes": codes })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["permission_count"], 12);
    let logs = get_logs(&env, &token, "action=role.permissions_update").await;
    assert_eq!(logs["total"], 1);
    let (status, detail) = auth_call(
        &env,
        Method::GET,
        &format!("/admin/settings/logs/{}", logs["items"][0]["id"]),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        detail["after_json"]["permission_codes"]
            .as_array()
            .unwrap()
            .len(),
        12
    );

    create_account_ok(
        &env,
        &token,
        "角色成员",
        "13900001117",
        role_id,
        "InitPass123",
    )
    .await;
    let member_token =
        login_and_change_password(&env, "13900001117", "InitPass123", "NewPass456").await;
    let (status, body) = auth_call(
        &env,
        Method::GET,
        "/admin/inventory/balances",
        &member_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, _) = auth_call(
        &env,
        Method::PUT,
        &format!("/admin/settings/roles/{role_id}/permissions"),
        &token,
        Some(json!({ "permission_codes": ["product:write"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = auth_call(
        &env,
        Method::GET,
        "/admin/inventory/balances",
        &member_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    env.cleanup().await;
}

#[tokio::test]
async fn settings_n_08_log_detail_is_readonly_with_diff() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let account_id =
        create_account_ok(&env, &token, "日志对象", "13900001118", 2, "InitPass123").await;
    let (status, _) = auth_call(
        &env,
        Method::PATCH,
        &format!("/admin/settings/accounts/{account_id}"),
        &token,
        Some(json!({ "name": "日志对象改", "role_id": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let logs = get_logs(&env, &token, "action=account.update").await;
    assert_eq!(logs["total"], 1);
    let log_id = logs["items"][0]["id"].as_i64().unwrap();
    let (status, detail) = auth_call(
        &env,
        Method::GET,
        &format!("/admin/settings/logs/{log_id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["before_json"], json!({ "name": "日志对象" }));
    assert_eq!(detail["after_json"], json!({ "name": "日志对象改" }));
    assert_eq!(detail["result"], 1);
    assert!(detail["request_id"].is_string());
    assert_eq!(detail["ip"], "127.0.0.1");

    // 无任何字段变化时仍记录成功日志，before/after 为空对象，不伪造差异。
    let (status, _) = auth_call(
        &env,
        Method::PATCH,
        &format!("/admin/settings/accounts/{account_id}"),
        &token,
        Some(json!({ "name": "日志对象改", "role_id": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (before, after): (Option<Value>, Option<Value>) = sqlx::query_as(
        "SELECT before_json, after_json FROM operation_log \
         WHERE action = 'account.update' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(before, Some(json!({})));
    assert_eq!(after, Some(json!({})));
    env.cleanup().await;
}

#[tokio::test]
async fn settings_n_09_log_filter_and_pagination_1000() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    sqlx::query(
        "INSERT INTO operation_log \
         (actor_id, actor_name, actor_role, module, action, object_type, result, created_at) \
         SELECT 1, '超级管理员', '超管', 'user', 'user.update', 'user', 1, now() - interval '1 day' \
         FROM generate_series(1, 1000)",
    )
    .execute(&env.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO operation_log \
         (actor_id, actor_name, actor_role, module, action, object_type, result, created_at) \
         SELECT 1, '超级管理员', '超管', 'order', 'order.ship', 'order', 0, now() - interval '1 day' \
         FROM generate_series(1, 10)",
    )
    .execute(&env.pool)
    .await
    .unwrap();
    let from = (Utc::now() - Duration::days(7)).to_rfc3339();
    let to = (Utc::now() + Duration::minutes(1)).to_rfc3339();
    let logs = get_logs(
        &env,
        &token,
        &format!(
            "module=user&result=success&from={}&to={}&page=2&page_size=20",
            url_encode(&from),
            url_encode(&to)
        ),
    )
    .await;
    assert_eq!(logs["total"], 1000);
    assert_eq!(logs["items"].as_array().unwrap().len(), 20);
    assert_eq!(logs["page"], 2);
    assert_eq!(logs["page_size"], 20);
    assert!(logs["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|item| item["module"] == "user" && item["result"] == 1));
    env.cleanup().await;
}

#[tokio::test]
async fn settings_n_10_super_admin_bypass_and_system_role_locked() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    for uri in [
        "/admin/products",
        "/admin/settings/accounts",
        "/admin/settings/roles",
        "/admin/settings/permissions",
        "/admin/settings/logs",
    ] {
        let (status, body) = auth_call(&env, Method::GET, uri, &token, None).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {body}");
    }
    let (status, tree) = auth_call(
        &env,
        Method::GET,
        "/admin/settings/permissions",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(tree["total"], 45);
    let (status, blocked) = auth_call(
        &env,
        Method::PUT,
        "/admin/settings/roles/1/permissions",
        &token,
        Some(json!({ "permission_codes": [] })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{blocked}");
    assert_eq!(blocked["code"], "SYSTEM_ROLE_PROTECTED");
    let (status, role) =
        auth_call(&env, Method::GET, "/admin/settings/roles/1", &token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(role["permission_count"], 31);
    env.cleanup().await;
}

#[tokio::test]
async fn settings_n_11_delete_unreferenced_custom_role() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let (_, role) = auth_call(
        &env,
        Method::POST,
        "/admin/settings/roles",
        &token,
        Some(json!({ "name": "临时角色" })),
    )
    .await;
    let role_id = role["id"].as_i64().unwrap();
    let (status, deleted) = auth_call(
        &env,
        Method::DELETE,
        &format!("/admin/settings/roles/{role_id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    let (status, missing) = auth_call(
        &env,
        Method::GET,
        &format!("/admin/settings/roles/{role_id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");
    assert_eq!(log_count_by_action(&env, "role.delete").await, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn settings_n_12_preset_roles_and_counts() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let (status, body) = auth_call(&env, Method::GET, "/admin/settings/roles", &token, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 5);
    let codes: Vec<&str> = items
        .iter()
        .map(|item| item["code"].as_str().unwrap())
        .collect();
    for code in [
        "super_admin",
        "product_ops",
        "order_cs",
        "finance",
        "audit_readonly",
    ] {
        assert!(codes.contains(&code), "missing preset role {code}");
    }
    let super_role = items
        .iter()
        .find(|item| item["code"] == "super_admin")
        .unwrap();
    assert_eq!(super_role["is_system"], true);
    assert_eq!(super_role["is_preset"], true);
    assert_eq!(super_role["member_count"], 1);
    assert_eq!(super_role["permission_count"], 31);
    let product_ops = items
        .iter()
        .find(|item| item["code"] == "product_ops")
        .unwrap();
    assert_eq!(product_ops["is_system"], false);
    assert_eq!(product_ops["permission_count"], 6);
    assert_eq!(product_ops["member_count"], 0);
    env.cleanup().await;
}

#[tokio::test]
async fn settings_n_13_unlock_locked_account() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let account_id =
        create_account_ok(&env, &token, "锁定用户", "13900001119", 2, "InitPass123").await;
    for _ in 0..5 {
        let _ = login(&env, "13900001119", "WrongPass1").await;
    }
    let (status, unlocked) = auth_call(
        &env,
        Method::POST,
        &format!("/admin/settings/accounts/{account_id}/unlock"),
        &token,
        Some(json!({ "reason": "已电话核实本人，提前解锁" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{unlocked}");
    assert_eq!(unlocked["failed_count"], 0);
    assert!(unlocked["locked_until"].is_null());
    let (status, login_body) = login(&env, "13900001119", "InitPass123").await;
    assert_eq!(status, StatusCode::OK, "{login_body}");
    let logs = get_logs(&env, &token, "action=account.unlock").await;
    assert_eq!(logs["total"], 1);
    assert_eq!(logs["items"][0]["result"], 1);
    env.cleanup().await;
}

#[tokio::test]
async fn settings_n_14_preset_role_adjust_permissions_keeps_code_and_name() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let (_, before) = auth_call(&env, Method::GET, "/admin/settings/roles/2", &token, None).await;
    let mut codes: Vec<String> = before["permission_codes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap().to_string())
        .collect();
    assert!(codes.contains(&"asset:upload".to_string()));
    codes.retain(|code| code != "asset:upload");
    codes.push("distribution:read".to_string());
    codes.push("order:read".to_string());
    let (status, saved) = auth_call(
        &env,
        Method::PUT,
        "/admin/settings/roles/2/permissions",
        &token,
        Some(json!({ "permission_codes": codes })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["code"], "product_ops");
    assert_eq!(saved["name"], "商品运营");
    let saved_codes: Vec<&str> = saved["permission_codes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap())
        .collect();
    assert!(saved_codes.contains(&"distribution:read"));
    assert!(saved_codes.contains(&"order:read"));
    assert!(!saved_codes.contains(&"asset:upload"));
    assert_eq!(
        log_count_by_action(&env, "role.permissions_update").await,
        1
    );
    env.cleanup().await;
}

#[tokio::test]
async fn settings_n_15_save_authoritative_codes() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let (_, role) = auth_call(
        &env,
        Method::POST,
        "/admin/settings/roles",
        &token,
        Some(json!({ "name": "权限码测试" })),
    )
    .await;
    let role_id = role["id"].as_i64().unwrap();
    let (status, saved) = auth_call(
        &env,
        Method::PUT,
        &format!("/admin/settings/roles/{role_id}/permissions"),
        &token,
        Some(json!({ "permission_codes": ["product:write", "order:read"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        saved["permission_codes"],
        json!(["order:read", "product:write"])
    );
    for code in ["product:write", "order:read"] {
        assert!(PERMISSION_CATALOG.iter().any(|item| item.code == code));
    }
    assert_eq!(
        log_count_by_action(&env, "role.permissions_update").await,
        1
    );
    env.cleanup().await;
}

// ---------------- 异常与边界 S-E-02 .. S-E-26 ----------------

#[tokio::test]
async fn settings_e_02_e_23_duplicate_phone_including_disabled() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let account_id =
        create_account_ok(&env, &token, "原账号", "13900002222", 2, "InitPass123").await;
    let (status, duplicate) = create_account(
        &env,
        &token,
        "重复账号",
        "13900002222",
        2,
        Some("InitPass123"),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{duplicate}");
    assert_eq!(duplicate["code"], "PHONE_EXISTS");
    assert_eq!(duplicate["field"], "phone");
    let (status, list) =
        auth_call(&env, Method::GET, "/admin/settings/accounts", &token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["total"], 2);

    let (status, _) = auth_call(
        &env,
        Method::POST,
        &format!("/admin/settings/accounts/{account_id}/disable"),
        &token,
        Some(json!({ "reason": "离职" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, blocked) = create_account(
        &env,
        &token,
        "重建账号",
        "13900002222",
        2,
        Some("InitPass123"),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{blocked}");
    assert_eq!(blocked["code"], "PHONE_EXISTS");
    assert_eq!(blocked["details"]["existing_account_id"], account_id);
    assert_eq!(blocked["details"]["existing_status"], 0);
    let (_, list) = auth_call(&env, Method::GET, "/admin/settings/accounts", &token, None).await;
    assert_eq!(list["total"], 2);
    assert_eq!(log_count_by_action(&env, "account.create").await, 3);
    env.cleanup().await;
}

#[tokio::test]
async fn settings_e_03_delete_referenced_role_returns_in_use() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    create_account_ok(&env, &token, "财务一", "13900003331", 4, "InitPass123").await;
    create_account_ok(&env, &token, "财务二", "13900003332", 4, "InitPass123").await;
    create_account_ok(&env, &token, "财务三", "13900003333", 4, "InitPass123").await;
    let (status, blocked) = auth_call(
        &env,
        Method::DELETE,
        "/admin/settings/roles/4",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{blocked}");
    assert_eq!(blocked["code"], "ROLE_IN_USE");
    assert_eq!(blocked["details"]["member_count"], 3);
    assert_eq!(blocked["details"]["members"].as_array().unwrap().len(), 3);
    let (status, role) =
        auth_call(&env, Method::GET, "/admin/settings/roles/4", &token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(role["member_count"], 3);
    env.cleanup().await;
}

#[tokio::test]
async fn settings_e_04_super_admin_cannot_disable_self() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (super_id, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let (status, blocked) = auth_call(
        &env,
        Method::POST,
        &format!("/admin/settings/accounts/{super_id}/disable"),
        &token,
        Some(json!({ "reason": "离职" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{blocked}");
    assert_eq!(blocked["code"], "SUPER_ADMIN_PROTECTED");
    let status_value: i16 = sqlx::query_scalar("SELECT status FROM admin_user WHERE id = $1")
        .bind(super_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(status_value, 1);
    let logs = get_logs(&env, &token, "action=account.disable&result=fail").await;
    assert_eq!(logs["total"], 1);
    assert_eq!(logs["items"][0]["error_code"], "SUPER_ADMIN_PROTECTED");
    env.cleanup().await;
}

#[tokio::test]
async fn settings_e_05_e_06_e_09_lock_after_fifth_failure_and_reject_correct_password() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let account_id =
        create_account_ok(&env, &token, "锁定样本", "13900004441", 2, "InitPass123").await;
    for attempt in 1..=4 {
        let (status, body) = login(&env, "13900004441", "WrongPass1").await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "attempt {attempt}: {body}"
        );
        assert_eq!(body["code"], "BAD_CREDENTIALS");
    }
    let (status, fifth) = login(&env, "13900004441", "WrongPass1").await;
    assert_eq!(status, StatusCode::LOCKED, "{fifth}");
    assert_eq!(fifth["code"], "ACCOUNT_LOCKED");
    let remaining = fifth["details"]["remaining_seconds"].as_i64().unwrap();
    assert!((890..=900).contains(&remaining), "remaining={remaining}");
    let (failed_count, locked_until): (i16, Option<chrono::DateTime<Utc>>) =
        sqlx::query_as("SELECT failed_count, locked_until FROM admin_user WHERE id = $1")
            .bind(account_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(failed_count, 5);
    assert!(locked_until.is_some());

    let (status, correct) = login(&env, "13900004441", "InitPass123").await;
    assert_eq!(status, StatusCode::LOCKED, "{correct}");
    assert_eq!(correct["code"], "ACCOUNT_LOCKED");
    let sessions: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM admin_session WHERE admin_user_id = $1 AND revoked_at IS NULL",
    )
    .bind(account_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(sessions, 0);
    assert_eq!(log_count_by_action(&env, "auth.login_fail").await, 6);
    assert_eq!(log_count_by_action(&env, "auth.lock").await, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn settings_e_07_operation_log_append_only() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let logs = get_logs(&env, &token, "action=auth.login_success").await;
    let log_id = logs["items"][0]["id"].as_i64().unwrap();
    let (status, put_body) = auth_call(
        &env,
        Method::PUT,
        &format!("/admin/settings/logs/{log_id}"),
        &token,
        Some(json!({ "action": "tampered" })),
    )
    .await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED, "{put_body}");
    let (status, delete_body) = auth_call(
        &env,
        Method::DELETE,
        &format!("/admin/settings/logs/{log_id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED, "{delete_body}");

    let update_err = sqlx::query("UPDATE operation_log SET action = 'tampered' WHERE id = $1")
        .bind(log_id)
        .execute(&env.pool)
        .await
        .unwrap_err();
    assert!(
        update_err.to_string().contains("append-only"),
        "unexpected update error: {update_err}"
    );
    let delete_err = sqlx::query("DELETE FROM operation_log WHERE id = $1")
        .bind(log_id)
        .execute(&env.pool)
        .await
        .unwrap_err();
    assert!(
        delete_err.to_string().contains("append-only"),
        "unexpected delete error: {delete_err}"
    );
    let (action, count): (String, i64) =
        sqlx::query_as("SELECT action, COUNT(*) OVER () FROM operation_log WHERE id = $1")
            .bind(log_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(action, "auth.login_success");
    assert_eq!(count, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn settings_e_08_e_10_login_error_messages() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let account_id =
        create_account_ok(&env, &token, "错误提示", "13900005551", 2, "InitPass123").await;

    let (status, unknown) = login(&env, "13700009999", "AnyPass123").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{unknown}");
    assert_eq!(unknown["code"], "BAD_CREDENTIALS");
    let (status, wrong) = login(&env, "13900005551", "WrongPass1").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{wrong}");
    assert_eq!(wrong["code"], "BAD_CREDENTIALS");
    assert_eq!(unknown["message"], wrong["message"]);

    let (status, _) = auth_call(
        &env,
        Method::POST,
        &format!("/admin/settings/accounts/{account_id}/disable"),
        &token,
        Some(json!({ "reason": "安全事件" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, disabled) = login(&env, "13900005551", "InitPass123").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{disabled}");
    assert_eq!(disabled["code"], "ACCOUNT_DISABLED");
    assert!(disabled["message"]
        .as_str()
        .unwrap()
        .contains("联系超级管理员"));
    env.cleanup().await;
}

#[tokio::test]
async fn settings_e_11_e_19_session_idle_absolute_expiry_and_logout() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    create_account_ok(&env, &token, "会话样本", "13900006661", 2, "InitPass123").await;
    let user_token =
        login_and_change_password(&env, "13900006661", "InitPass123", "NewPass456").await;
    let token_hash = shop_infra::settings::hash_token(&user_token);
    let (expires_at, issued_at, last_seen_at): (
        chrono::DateTime<Utc>,
        chrono::DateTime<Utc>,
        chrono::DateTime<Utc>,
    ) = sqlx::query_as(
        "SELECT expires_at, issued_at, last_seen_at FROM admin_session WHERE token_hash = $1",
    )
    .bind(&token_hash)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        last_seen_at, issued_at,
        "last_seen_at initialized to issued_at"
    );
    assert!(expires_at - issued_at <= chrono::Duration::hours(8));
    assert!(expires_at - issued_at >= chrono::Duration::hours(8) - chrono::Duration::seconds(5));

    let (status, me) = auth_call(&env, Method::GET, "/admin/auth/me", &user_token, None).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(
        me["expires_at"].as_str().unwrap(),
        shop_domain::time::format_iso8601_beijing(expires_at),
        "me.expires_at must be ISO8601 +08:00: {me}"
    );

    // 无操作 31 分钟仍 200；触发器拒绝任何 last_seen_at 更新，确保 30 秒 touch 已移除
    sqlx::query(
        "UPDATE admin_session SET last_seen_at = now() - interval '31 minutes' \
         WHERE token_hash = $1",
    )
    .bind(&token_hash)
    .execute(&env.pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE FUNCTION reject_admin_session_touch() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN \
           IF NEW.last_seen_at IS DISTINCT FROM OLD.last_seen_at THEN \
             RAISE EXCEPTION 'admin_session last_seen_at touch is forbidden'; \
           END IF; \
           RETURN NEW; \
         END $$",
    )
    .execute(&env.pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE TRIGGER trg_reject_admin_session_touch BEFORE UPDATE ON admin_session \
         FOR EACH ROW EXECUTE FUNCTION reject_admin_session_touch()",
    )
    .execute(&env.pool)
    .await
    .unwrap();

    let (status, idle) = auth_call(&env, Method::GET, "/admin/auth/me", &user_token, None).await;
    assert_eq!(status, StatusCode::OK, "31min idle must stay valid: {idle}");
    assert_eq!(
        idle["expires_at"].as_str().unwrap(),
        shop_domain::time::format_iso8601_beijing(expires_at)
    );
    let (status, other) =
        auth_call(&env, Method::GET, "/admin/categories", &user_token, None).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "other /admin/* must stay valid: {other}"
    );
    let unchanged_last_seen: chrono::DateTime<Utc> =
        sqlx::query_scalar("SELECT last_seen_at FROM admin_session WHERE token_hash = $1")
            .bind(&token_hash)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert!(
        unchanged_last_seen <= Utc::now() - Duration::minutes(31),
        "last_seen_at must not be refreshed by requests"
    );
    sqlx::query("DROP TRIGGER trg_reject_admin_session_touch ON admin_session")
        .execute(&env.pool)
        .await
        .unwrap();
    sqlx::query("DROP FUNCTION reject_admin_session_touch()")
        .execute(&env.pool)
        .await
        .unwrap();

    // 绝对到期：未到期 200，恰好到期（now >= expires_at）401 absolute_expired + details
    sqlx::query(
        "UPDATE admin_session SET expires_at = now() + interval '1 hour' WHERE token_hash = $1",
    )
    .bind(&token_hash)
    .execute(&env.pool)
    .await
    .unwrap();
    let (status, before_expiry) =
        auth_call(&env, Method::GET, "/admin/auth/me", &user_token, None).await;
    assert_eq!(status, StatusCode::OK, "{before_expiry}");

    let (exact_expires,): (chrono::DateTime<Utc>,) = sqlx::query_as(
        "UPDATE admin_session SET expires_at = now() WHERE token_hash = $1 RETURNING expires_at",
    )
    .bind(&token_hash)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let (status, expired) = auth_call(&env, Method::GET, "/admin/auth/me", &user_token, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{expired}");
    assert_eq!(expired["code"], "SESSION_EXPIRED");
    assert_eq!(expired["message"], "登录状态已到期，请重新登录");
    assert_eq!(expired["details"]["reason"], "absolute_expired");
    assert_eq!(
        expired["details"]["expires_at"].as_str().unwrap(),
        shop_domain::time::format_iso8601_beijing(exact_expires)
    );

    // 退出登录 → 401 revoked，details.expires_at 仍返回该会话到期时间
    let (status, login_body) = login(&env, "13900006661", "NewPass456").await;
    assert_eq!(status, StatusCode::OK, "{login_body}");
    let fresh_token = login_body["token"].as_str().unwrap().to_string();
    let fresh_hash = shop_infra::settings::hash_token(&fresh_token);
    let (fresh_expires,): (chrono::DateTime<Utc>,) =
        sqlx::query_as("SELECT expires_at FROM admin_session WHERE token_hash = $1")
            .bind(&fresh_hash)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    let (status, fresh_me) =
        auth_call(&env, Method::GET, "/admin/auth/me", &fresh_token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        fresh_me["expires_at"].as_str().unwrap(),
        shop_domain::time::format_iso8601_beijing(fresh_expires)
    );
    let (status, logout_body) =
        auth_call(&env, Method::POST, "/admin/auth/logout", &fresh_token, None).await;
    assert_eq!(status, StatusCode::OK, "{logout_body}");
    assert_eq!(logout_body["logged_out"], true);
    let (status, after_logout) =
        auth_call(&env, Method::GET, "/admin/auth/me", &fresh_token, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{after_logout}");
    assert_eq!(after_logout["code"], "SESSION_EXPIRED");
    assert_eq!(after_logout["message"], "登录状态已失效，请重新登录");
    assert_eq!(after_logout["details"]["reason"], "revoked");
    assert_eq!(
        after_logout["details"]["expires_at"].as_str().unwrap(),
        shop_domain::time::format_iso8601_beijing(fresh_expires)
    );

    // token 查无会话 → 401 UNAUTHORIZED（无 SESSION_EXPIRED details）
    let (status, unknown) = auth_call(
        &env,
        Method::GET,
        "/admin/auth/me",
        "non-existent-token-ux8",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{unknown}");
    assert_eq!(unknown["code"], "UNAUTHORIZED");
    assert_eq!(unknown["message"], "未登录或会话无效，请重新登录");
    assert!(unknown.get("details").is_none(), "{unknown}");
    env.cleanup().await;
}

#[tokio::test]
async fn settings_ux8_session_reason_precedence_password_revoke_and_missing_me_row() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    create_account_ok(&env, &token, "原因样本", "13900007771", 2, "InitPass123").await;
    let token_a = login_and_change_password(&env, "13900007771", "InitPass123", "NewPass456").await;
    let hash_a = shop_infra::settings::hash_token(&token_a);
    let (exp_a,): (chrono::DateTime<Utc>,) =
        sqlx::query_as("SELECT expires_at FROM admin_session WHERE token_hash = $1")
            .bind(&hash_a)
            .fetch_one(&env.pool)
            .await
            .unwrap();

    // 停用但未写 revoked_at 的历史会话 → account_disabled
    sqlx::query("UPDATE admin_user SET status = 0 WHERE phone_hash = $1")
        .bind(hash_phone("13900007771"))
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, disabled) = auth_call(&env, Method::GET, "/admin/auth/me", &token_a, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{disabled}");
    assert_eq!(disabled["code"], "SESSION_EXPIRED");
    assert_eq!(disabled["message"], "登录状态已失效，请重新登录");
    assert_eq!(disabled["details"]["reason"], "account_disabled");
    assert_eq!(
        disabled["details"]["expires_at"].as_str().unwrap(),
        shop_domain::time::format_iso8601_beijing(exp_a)
    );

    // 判定顺序：expires_at 优先于 status；revoked_at 优先于 expires_at
    sqlx::query(
        "UPDATE admin_session SET expires_at = now() - interval '1 second' WHERE token_hash = $1",
    )
    .bind(&hash_a)
    .execute(&env.pool)
    .await
    .unwrap();
    let (_, expired_disabled) =
        auth_call(&env, Method::GET, "/admin/auth/me", &token_a, None).await;
    assert_eq!(expired_disabled["details"]["reason"], "absolute_expired");
    sqlx::query("UPDATE admin_session SET revoked_at = now() WHERE token_hash = $1")
        .bind(&hash_a)
        .execute(&env.pool)
        .await
        .unwrap();
    let (_, revoked_expired) = auth_call(&env, Method::GET, "/admin/auth/me", &token_a, None).await;
    assert_eq!(revoked_expired["details"]["reason"], "revoked");

    // 改密踢其他设备：A 改密成功且当前会话保留，另一设备 B 收到 401 reason=revoked
    sqlx::query("UPDATE admin_user SET status = 1 WHERE phone_hash = $1")
        .bind(hash_phone("13900007771"))
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, login_a) = login(&env, "13900007771", "NewPass456").await;
    assert_eq!(status, StatusCode::OK, "{login_a}");
    let token_dev_a = login_a["token"].as_str().unwrap().to_string();
    let (status, login_b) = login(&env, "13900007771", "NewPass456").await;
    assert_eq!(status, StatusCode::OK, "{login_b}");
    let token_dev_b = login_b["token"].as_str().unwrap().to_string();
    let hash_b = shop_infra::settings::hash_token(&token_dev_b);
    let (exp_b,): (chrono::DateTime<Utc>,) =
        sqlx::query_as("SELECT expires_at FROM admin_session WHERE token_hash = $1")
            .bind(&hash_b)
            .fetch_one(&env.pool)
            .await
            .unwrap();

    let (status, changed) = auth_call(
        &env,
        Method::POST,
        "/admin/auth/change-password",
        &token_dev_a,
        Some(json!({ "old_password": "NewPass456", "new_password": "NextPass789" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    let (status, me_a) = auth_call(&env, Method::GET, "/admin/auth/me", &token_dev_a, None).await;
    assert_eq!(status, StatusCode::OK, "current session kept: {me_a}");
    let (status, me_b) = auth_call(&env, Method::GET, "/admin/auth/me", &token_dev_b, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{me_b}");
    assert_eq!(me_b["code"], "SESSION_EXPIRED");
    assert_eq!(me_b["details"]["reason"], "revoked");
    assert_eq!(
        me_b["details"]["expires_at"].as_str().unwrap(),
        shop_domain::time::format_iso8601_beijing(exp_b)
    );

    // me 会话行缺失（直接调用 service 模拟并发删除）：401 SESSION_EXPIRED reason=revoked
    let settings = shop_infra::settings::SettingsService::new(env.pool.clone());
    let missing_session_principal = shop_domain::settings::AuthenticatedAdmin {
        operator_id: 1,
        operator_name: "测试".to_string(),
        role_id: 1,
        role_name: "超级管理员".to_string(),
        role_code: "super_admin".to_string(),
        permissions: std::collections::HashSet::new(),
        is_super: true,
        session_id: i64::MAX - 12345,
    };
    let err = settings
        .me(&missing_session_principal)
        .await
        .expect_err("missing session row must fail");
    assert_eq!(err.code, "SESSION_EXPIRED");
    assert_eq!(
        err.details.as_ref().unwrap()["reason"],
        serde_json::json!("revoked")
    );
    env.cleanup().await;
}

#[tokio::test]
async fn settings_e_12_super_role_protected() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let (status, blocked) = auth_call(
        &env,
        Method::DELETE,
        "/admin/settings/roles/1",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{blocked}");
    assert_eq!(blocked["code"], "SYSTEM_ROLE_PROTECTED");
    let (status, blocked) = auth_call(
        &env,
        Method::PUT,
        "/admin/settings/roles/1/permissions",
        &token,
        Some(json!({ "permission_codes": ["product:write"] })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{blocked}");
    assert_eq!(blocked["code"], "SYSTEM_ROLE_PROTECTED");
    let (_, role) = auth_call(&env, Method::GET, "/admin/settings/roles/1", &token, None).await;
    assert_eq!(role["permission_count"], 31);
    env.cleanup().await;
}

#[tokio::test]
async fn settings_e_13_delete_super_account_rejected() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (super_id, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let (status, blocked) = auth_call(
        &env,
        Method::DELETE,
        &format!("/admin/settings/accounts/{super_id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{blocked}");
    assert_eq!(blocked["code"], "SUPER_ADMIN_PROTECTED");
    assert!(blocked["message"].as_str().unwrap().contains("唯一超管"));
    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM admin_user WHERE id = $1)")
        .bind(super_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert!(exists);
    env.cleanup().await;
}

#[tokio::test]
async fn settings_e_14_concurrent_role_delete_and_member_create() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let (_, role) = auth_call(
        &env,
        Method::POST,
        "/admin/settings/roles",
        &token,
        Some(json!({ "name": "并发角色" })),
    )
    .await;
    let role_id = role["id"].as_i64().unwrap();
    let delete_uri = format!("/admin/settings/roles/{role_id}");
    let delete_fut = auth_call(&env, Method::DELETE, &delete_uri, &token, None);
    let create_fut = create_account(
        &env,
        &token,
        "并发成员",
        "13900007771",
        role_id,
        Some("InitPass123"),
    );
    let ((delete_status, delete_body), (create_status, create_body)) =
        tokio::join!(delete_fut, create_fut);
    let delete_ok = delete_status == StatusCode::OK;
    let create_ok = create_status == StatusCode::OK;
    assert!(
        delete_ok ^ create_ok,
        "expected exactly one success: delete={delete_status} {delete_body}, create={create_status} {create_body}"
    );
    let role_exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM role WHERE id = $1)")
        .bind(role_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    let member_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM admin_user WHERE role_id = $1")
            .bind(role_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    if role_exists {
        assert_eq!(member_count, 1);
    } else {
        assert_eq!(member_count, 0);
    }
    env.cleanup().await;
}

#[tokio::test]
async fn settings_e_15_logs_older_than_one_year_not_returned() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let old_id: i64 = sqlx::query_scalar(
        "INSERT INTO operation_log \
         (actor_id, actor_name, actor_role, module, action, object_type, result, created_at) \
         VALUES (1, '超级管理员', '超管', 'settings', 'old.action', 'admin_user', 1, \
                 now() - interval '400 days') RETURNING id",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let from = (Utc::now() - Duration::days(401)).to_rfc3339();
    let to = (Utc::now() - Duration::days(399)).to_rfc3339();
    let logs = get_logs(
        &env,
        &token,
        &format!("from={}&to={}", url_encode(&from), url_encode(&to)),
    )
    .await;
    assert_eq!(logs["total"], 0);
    assert_eq!(logs["items"].as_array().unwrap().len(), 0);
    assert!(logs["retention_notice"]
        .as_str()
        .unwrap()
        .contains("仅保留近 1 年"));
    let (status, detail) = auth_call(
        &env,
        Method::GET,
        &format!("/admin/settings/logs/{old_id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{detail}");
    assert_eq!(detail["code"], "LOG_EXPIRED");
    env.cleanup().await;
}

#[tokio::test]
async fn settings_e_16_c_token_and_forged_headers_rejected() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    // C 端 token 不能识别为后台管理员。
    let (status, body) = request_with_headers(
        &env,
        Method::GET,
        "/admin/products",
        &[(
            "authorization",
            "Bearer eyJhbGciOiJIUzI1NiJ9.c-end-token.signature".to_string(),
        )],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert!(body.get("items").is_none());

    // 伪造 x-operator-id / x-permissions 必须失效（无 Authorization）。
    let (status, forged) = request_with_headers(
        &env,
        Method::GET,
        "/admin/products",
        &[
            ("x-operator-id", "1".to_string()),
            ("x-permissions", "product:write,super_admin".to_string()),
        ],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{forged}");
    let (status, forged_write) = request_with_headers(
        &env,
        Method::POST,
        "/admin/products",
        &[
            ("x-operator-id", "1".to_string()),
            ("x-permissions", "product:write,super_admin".to_string()),
        ],
        Some(json!({ "name": "伪造头商品" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{forged_write}");

    // 有效只读会话 + 伪造写权限头：仍按真实角色拒绝。
    let readonly_token = env.auth_token(300, "").await;
    let (status, denied) = request_with_headers(
        &env,
        Method::POST,
        "/admin/products",
        &[
            ("authorization", format!("Bearer {readonly_token}")),
            ("x-operator-id", "1".to_string()),
            ("x-permissions", "product:write,super_admin".to_string()),
        ],
        Some(json!({ "name": "伪造头应被忽略" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
    assert_eq!(denied["code"], "FORBIDDEN");

    // 内部接口拒绝用户会话。
    let (status, internal) = request_with_headers(
        &env,
        Method::POST,
        "/internal/assets/references",
        &[("authorization", format!("Bearer {readonly_token}"))],
        Some(json!({
            "asset_id": 1,
            "module": "product",
            "target_type": "spu",
            "target_id": 1,
            "field": "main_image"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{internal}");
    env.cleanup().await;
}

#[tokio::test]
async fn settings_e_17_no_role_write_forbidden_and_logged() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, before) = auth_call(
        &env,
        Method::GET,
        "/admin/settings/roles/2",
        &env.auth_token(1, "super_admin").await,
        None,
    )
    .await;
    let product_ops_token = env.auth_token(400, "product:write").await;
    let (status, denied) = auth_call(
        &env,
        Method::PUT,
        "/admin/settings/roles/2/permissions",
        &product_ops_token,
        Some(json!({ "permission_codes": ["role:write"] })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
    assert_eq!(denied["code"], "FORBIDDEN");
    let (_, after) = auth_call(
        &env,
        Method::GET,
        "/admin/settings/roles/2",
        &product_ops_token,
        None,
    )
    .await;
    assert_eq!(after["permission_codes"], before["permission_codes"]);
    let logs = get_logs(&env, &product_ops_token, "actor_id=400&result=fail").await;
    assert_eq!(logs["total"], 1);
    assert_eq!(logs["items"][0]["action"], "role.permissions_update");
    assert_eq!(logs["items"][0]["error_code"], "FORBIDDEN");
    env.cleanup().await;
}

#[tokio::test]
async fn settings_e_18_weak_password_rejected() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let (status, weak) = auth_call(
        &env,
        Method::POST,
        "/admin/auth/change-password",
        &token,
        Some(json!({ "old_password": "AdminPass1", "new_password": "12345678" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{weak}");
    assert_eq!(weak["code"], "WEAK_PASSWORD");
    assert_eq!(weak["field"], "new_password");
    env.cleanup().await;
}

#[tokio::test]
async fn settings_e_20_lock_is_per_account_not_per_ip() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    create_account_ok(&env, &token, "跨 IP 账号", "13900008881", 2, "InitPass123").await;
    for attempt in 1..=5 {
        let ip = format!("10.0.0.{attempt}");
        let (status, body) = login_with_headers(
            &env,
            "13900008881",
            "WrongPass1",
            &[("x-forwarded-for", ip)],
        )
        .await;
        if attempt < 5 {
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
        } else {
            assert_eq!(status, StatusCode::LOCKED, "{body}");
            assert_eq!(body["code"], "ACCOUNT_LOCKED");
        }
    }
    let (status, blocked) = login_with_headers(
        &env,
        "13900008881",
        "InitPass123",
        &[("x-forwarded-for", "10.0.0.9".to_string())],
    )
    .await;
    assert_eq!(status, StatusCode::LOCKED, "{blocked}");
    env.cleanup().await;
}

#[tokio::test]
async fn settings_e_21_log_role_snapshot_survives_rename_and_delete() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, super_token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let (status, role) = auth_call(
        &env,
        Method::POST,
        "/admin/settings/roles",
        &super_token,
        Some(json!({
            "name": "历史角色",
            "permission_codes": ["role:write", "product:write"]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{role}");
    let role_id = role["id"].as_i64().unwrap();
    let account_id = create_account_ok(
        &env,
        &super_token,
        "快照成员",
        "13900009991",
        role_id,
        "InitPass123",
    )
    .await;
    let member_token =
        login_and_change_password(&env, "13900009991", "InitPass123", "NewPass456").await;
    let (status, _) = auth_call(
        &env,
        Method::PATCH,
        &format!("/admin/settings/accounts/{account_id}"),
        &member_token,
        Some(json!({ "name": "快照成员改" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = auth_call(
        &env,
        Method::PATCH,
        &format!("/admin/settings/roles/{role_id}"),
        &super_token,
        Some(json!({ "name": "新角色名" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = auth_call(
        &env,
        Method::PATCH,
        &format!("/admin/settings/accounts/{account_id}"),
        &super_token,
        Some(json!({ "role_id": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, deleted) = auth_call(
        &env,
        Method::DELETE,
        &format!("/admin/settings/roles/{role_id}"),
        &super_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");

    let logs = get_logs(&env, &super_token, &format!("actor_id={account_id}")).await;
    assert!(logs["total"].as_i64().unwrap() >= 2);
    for item in logs["items"].as_array().unwrap() {
        assert_eq!(item["actor_role"], "历史角色", "{item}");
    }
    env.cleanup().await;
}

#[tokio::test]
async fn settings_e_22_preset_role_code_and_delete_protected() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let (status, blocked) = auth_call(
        &env,
        Method::PATCH,
        "/admin/settings/roles/4",
        &token,
        Some(json!({ "code": "finance_v2" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{blocked}");
    assert_eq!(blocked["code"], "SYSTEM_ROLE_PROTECTED");
    let (status, blocked) = auth_call(
        &env,
        Method::DELETE,
        "/admin/settings/roles/4",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{blocked}");
    assert_eq!(blocked["code"], "SYSTEM_ROLE_PROTECTED");
    let (_, role) = auth_call(&env, Method::GET, "/admin/settings/roles/4", &token, None).await;
    assert_eq!(role["code"], "finance");
    assert_eq!(role["name"], "财务");
    env.cleanup().await;
}

#[tokio::test]
async fn settings_e_24_must_change_blocks_business_endpoints() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    create_account_ok(&env, &token, "改密拦截", "13900001234", 2, "InitPass123").await;
    let (status, login_body) = login(&env, "13900001234", "InitPass123").await;
    assert_eq!(status, StatusCode::OK, "{login_body}");
    let user_token = login_body["token"].as_str().unwrap();
    for uri in [
        "/admin/settings/accounts",
        "/admin/products",
        "/admin/settings/logs",
    ] {
        let (status, body) = auth_call(&env, Method::GET, uri, user_token, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}: {body}");
        assert_eq!(body["code"], "PASSWORD_CHANGE_REQUIRED");
    }
    let (status, logout_body) =
        auth_call(&env, Method::POST, "/admin/auth/logout", user_token, None).await;
    assert_eq!(status, StatusCode::OK, "{logout_body}");
    env.cleanup().await;
}

#[tokio::test]
async fn settings_e_25_reset_log_masks_phone_and_has_no_secret() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let account_id =
        create_account_ok(&env, &token, "脱敏样本", "13800006621", 2, "InitPass123").await;
    let (status, reset) = auth_call(
        &env,
        Method::POST,
        &format!("/admin/settings/accounts/{account_id}/reset-password"),
        &token,
        Some(json!({ "new_password": "ResetPass789" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reset}");
    let logs = get_logs(&env, &token, "action=account.reset_password").await;
    assert_eq!(logs["total"], 1);
    let (status, detail) = auth_call(
        &env,
        Method::GET,
        &format!("/admin/settings/logs/{}", logs["items"][0]["id"]),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["after_json"]["phone_masked"], "138****6621");
    let text = detail.to_string();
    assert!(!text.contains("13800006621"), "{text}");
    assert!(!text.contains("ResetPass789"), "{text}");
    assert!(!text.contains("password_hash"), "{text}");
    assert!(detail["before_json"].get("password").is_none());
    assert!(detail["after_json"].get("password").is_none());
    assert!(detail["after_json"].get("password_hash").is_none());
    env.cleanup().await;
}

#[tokio::test]
async fn settings_e_26_unknown_permission_code_rejected() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let (_, before) = auth_call(&env, Method::GET, "/admin/settings/roles/2", &token, None).await;
    let (status, body) = auth_call(
        &env,
        Method::PUT,
        "/admin/settings/roles/2/permissions",
        &token,
        Some(json!({ "permission_codes": ["product:write", "order:export"] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "UNKNOWN_PERMISSION_CODE");
    assert_eq!(body["field"], "permission_codes");
    assert_eq!(body["details"]["unknown_codes"], json!(["order:export"]));
    let (_, after) = auth_call(&env, Method::GET, "/admin/settings/roles/2", &token, None).await;
    assert_eq!(after["permission_codes"], before["permission_codes"]);
    env.cleanup().await;
}

#[tokio::test]
async fn settings_auth_auto_unlock_after_expiry_and_password_history() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let account_id =
        create_account_ok(&env, &token, "到期解锁", "13900001235", 2, "InitPass123").await;
    for _ in 0..5 {
        let _ = login(&env, "13900001235", "WrongPass1").await;
    }
    sqlx::query("UPDATE admin_user SET locked_until = now() - interval '1 second' WHERE id = $1")
        .bind(account_id)
        .execute(&env.pool)
        .await
        .unwrap();
    // 到期后第一次错误从 0 重新计数，不应立即再次锁定。
    let (status, body) = login(&env, "13900001235", "WrongPass1").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    let failed_count: i16 = sqlx::query_scalar("SELECT failed_count FROM admin_user WHERE id = $1")
        .bind(account_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(failed_count, 1);
    assert!(log_count_by_action(&env, "auth.unlock").await >= 1);

    // 密码历史：不得复用最近 3 次。
    let p1 = "InitPass123";
    let token = login_and_change_password(&env, "13900001235", p1, "PassTwo234").await;
    let token = {
        let (status, body) = auth_call(
            &env,
            Method::POST,
            "/admin/auth/change-password",
            &token,
            Some(json!({ "old_password": "PassTwo234", "new_password": "PassThree34" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let (_, relogin) = login(&env, "13900001235", "PassThree34").await;
        relogin["token"].as_str().unwrap().to_string()
    };
    let (status, reused) = auth_call(
        &env,
        Method::POST,
        "/admin/auth/change-password",
        &token,
        Some(json!({ "old_password": "PassThree34", "new_password": "PassTwo234" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{reused}");
    assert_eq!(reused["code"], "PASSWORD_REUSED");
    env.cleanup().await;
}

#[tokio::test]
async fn settings_super_self_reset_phone_and_password_audits_field_names_only() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (super_id, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    let (status, second_login) = login(&env, "13800000001", "AdminPass1").await;
    assert_eq!(status, StatusCode::OK, "{second_login}");
    let second_token = second_login["token"].as_str().unwrap().to_string();

    let (status, reset) = auth_call(
        &env,
        Method::POST,
        "/admin/auth/self-reset",
        &token,
        Some(json!({
            "current_password": "AdminPass1",
            "new_phone": "13800009991",
            "new_password": "NewPass456",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reset}");
    assert_eq!(reset["account_id"], super_id);
    assert_eq!(reset["changed_fields"], json!(["phone", "password"]));
    assert!(reset["other_sessions_revoked"].as_u64().unwrap() >= 1);

    // 选择保留当前会话：当前 token 继续可用，其他会话被吊销。
    let (status, me) = auth_call(&env, Method::GET, "/admin/auth/me", &token, None).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(me["user"]["phone_masked"], "138****9991");
    let (status, other) = auth_call(&env, Method::GET, "/admin/auth/me", &second_token, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{other}");
    assert_eq!(other["code"], "SESSION_EXPIRED");

    // 旧手机号/旧密码失效，新手机号 + 新密码可登录。
    let (status, old_phone) = login(&env, "13800000001", "AdminPass1").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{old_phone}");
    let (status, old_password) = login(&env, "13800009991", "AdminPass1").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{old_password}");
    let (status, new_login) = login(&env, "13800009991", "NewPass456").await;
    assert_eq!(status, StatusCode::OK, "{new_login}");
    assert_eq!(new_login["must_change_password"], false);

    let (phone_cipher, phone_hash): (String, String) =
        sqlx::query_as("SELECT phone_cipher, phone_hash FROM admin_user WHERE id = $1")
            .bind(super_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(
        decrypt_phone(&phone_cipher, &phone_key_from_str("")).unwrap(),
        "13800009991"
    );
    assert_eq!(phone_hash, hash_phone("13800009991"));

    // 审计只记字段名，不含手机号、密码或脱敏值。
    let (before, after, result, object_label, error_code): (
        Option<Value>,
        Option<Value>,
        i16,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT before_json, after_json, result, object_label, error_code \
         FROM operation_log WHERE action = 'auth.self_reset' AND result = 1 \
         ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(result, 1);
    assert!(before.is_none());
    assert_eq!(
        after,
        Some(json!({ "changed_fields": ["phone", "password"] }))
    );
    assert!(object_label.is_none());
    assert!(error_code.is_none());
    let log_text = serde_json::to_string(&json!({ "before": before, "after": after })).unwrap();
    for forbidden in [
        "13800009991",
        "13800000001",
        "138****9991",
        "AdminPass1",
        "NewPass456",
    ] {
        assert!(!log_text.contains(forbidden), "{forbidden} in {log_text}");
    }
    env.cleanup().await;
}

#[tokio::test]
async fn settings_super_self_reset_validates_scope_password_and_phone_uniqueness() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (super_id, token) = seed_super(&env, "13800000001", "AdminPass1").await;
    create_account_ok(&env, &token, "运营", "13900001001", 2, "InitPass123").await;
    let sub_token =
        login_and_change_password(&env, "13900001001", "InitPass123", "NewPass456").await;

    // 非超管不可调用自助重置。
    let (status, forbidden) = auth_call(
        &env,
        Method::POST,
        "/admin/auth/self-reset",
        &sub_token,
        Some(json!({
            "current_password": "NewPass456",
            "new_phone": "13900001002",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{forbidden}");
    assert_eq!(forbidden["code"], "FORBIDDEN");

    // 当前密码错误。
    let (status, wrong) = auth_call(
        &env,
        Method::POST,
        "/admin/auth/self-reset",
        &token,
        Some(json!({
            "current_password": "WrongPass1",
            "new_phone": "13800009992",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{wrong}");
    assert_eq!(wrong["code"], "INVALID_OLD_PASSWORD");
    assert_eq!(wrong["field"], "current_password");

    // 新手机号格式错误。
    let (status, invalid_phone) = auth_call(
        &env,
        Method::POST,
        "/admin/auth/self-reset",
        &token,
        Some(json!({
            "current_password": "AdminPass1",
            "new_phone": "12345",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{invalid_phone}");
    assert_eq!(invalid_phone["code"], "VALIDATION_ERROR");
    assert_eq!(invalid_phone["field"], "new_phone");

    // 新手机号与其他账号重复。
    let (status, duplicate) = auth_call(
        &env,
        Method::POST,
        "/admin/auth/self-reset",
        &token,
        Some(json!({
            "current_password": "AdminPass1",
            "new_phone": "13900001001",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{duplicate}");
    assert_eq!(duplicate["code"], "PHONE_EXISTS");

    // 弱密码与历史复用沿现有规则。
    let (status, weak) = auth_call(
        &env,
        Method::POST,
        "/admin/auth/self-reset",
        &token,
        Some(json!({
            "current_password": "AdminPass1",
            "new_password": "weak",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{weak}");
    assert_eq!(weak["code"], "WEAK_PASSWORD");

    let (status, reused) = auth_call(
        &env,
        Method::POST,
        "/admin/auth/self-reset",
        &token,
        Some(json!({
            "current_password": "AdminPass1",
            "new_password": "AdminPass1",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{reused}");
    assert_eq!(reused["code"], "PASSWORD_REUSED");

    // 未提供任何新字段。
    let (status, empty) = auth_call(
        &env,
        Method::POST,
        "/admin/auth/self-reset",
        &token,
        Some(json!({ "current_password": "AdminPass1" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{empty}");
    assert_eq!(empty["code"], "VALIDATION_ERROR");

    // 以上失败均未改动账号；失败审计同样不含手机号与密码值。
    let (status, _) = login(&env, "13800000001", "AdminPass1").await;
    assert_eq!(status, StatusCode::OK);
    let failure_logs: Vec<String> = sqlx::query_scalar(
        "SELECT COALESCE(before_json::text, '') || COALESCE(after_json::text, '') || \
                COALESCE(object_label, '') || COALESCE(error_code, '') \
         FROM operation_log WHERE action = 'auth.self_reset' AND result = 0",
    )
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert!(!failure_logs.is_empty());
    for text in &failure_logs {
        for forbidden in [
            "13800009992",
            "13900001001",
            "AdminPass1",
            "WrongPass1",
            "weak",
        ] {
            assert!(!text.contains(forbidden), "{forbidden} in {text}");
        }
    }

    // 仅改手机号不吊销其他会话；响应明确 changed_fields 与吊销数量。
    let (status, second_login) = login(&env, "13800000001", "AdminPass1").await;
    assert_eq!(status, StatusCode::OK, "{second_login}");
    let second_token = second_login["token"].as_str().unwrap().to_string();
    let (status, phone_only) = auth_call(
        &env,
        Method::POST,
        "/admin/auth/self-reset",
        &token,
        Some(json!({
            "current_password": "AdminPass1",
            "new_phone": "13800009992",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{phone_only}");
    assert_eq!(phone_only["changed_fields"], json!(["phone"]));
    assert_eq!(phone_only["other_sessions_revoked"], 0);
    let (status, me) = auth_call(&env, Method::GET, "/admin/auth/me", &second_token, None).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(me["user"]["phone_masked"], "138****9992");
    let (is_super, role_id): (i16, i64) =
        sqlx::query_as("SELECT is_super, role_id FROM admin_user WHERE id = $1")
            .bind(super_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(is_super, 1);
    assert_eq!(role_id, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn settings_last_super_admin_cannot_delete_demote_or_disable() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (super_id, token) = seed_super(&env, "13800000001", "AdminPass1").await;

    // 降级：改角色为商品运营 -> 409 SUPER_ADMIN_PROTECTED。
    let (status, demote) = auth_call(
        &env,
        Method::PATCH,
        &format!("/admin/settings/accounts/{super_id}"),
        &token,
        Some(json!({ "role_id": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{demote}");
    assert_eq!(demote["code"], "SUPER_ADMIN_PROTECTED");

    // 停用 -> 409 SUPER_ADMIN_PROTECTED。
    let (status, disable) = auth_call(
        &env,
        Method::POST,
        &format!("/admin/settings/accounts/{super_id}/disable"),
        &token,
        Some(json!({ "reason": "离职" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{disable}");
    assert_eq!(disable["code"], "SUPER_ADMIN_PROTECTED");

    // 删除 -> 409 SUPER_ADMIN_PROTECTED。
    let (status, delete) = auth_call(
        &env,
        Method::DELETE,
        &format!("/admin/settings/accounts/{super_id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{delete}");
    assert_eq!(delete["code"], "SUPER_ADMIN_PROTECTED");

    let (role_id, is_super, status): (i64, i16, i16) =
        sqlx::query_as("SELECT role_id, is_super, status FROM admin_user WHERE id = $1")
            .bind(super_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(role_id, 1);
    assert_eq!(is_super, 1);
    assert_eq!(status, 1);

    // 即使 is_super 标记缺失，只要仍挂 super_admin 角色也受保护。
    sqlx::query("UPDATE admin_user SET is_super = 0 WHERE id = $1")
        .bind(super_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, blocked) = auth_call(
        &env,
        Method::PATCH,
        &format!("/admin/settings/accounts/{super_id}"),
        &token,
        Some(json!({ "role_id": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{blocked}");
    assert_eq!(blocked["code"], "SUPER_ADMIN_PROTECTED");
    env.cleanup().await;
}

#[tokio::test]
async fn settings_migration_down_then_up_reversible() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let migrations_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("migrations");
    let down = std::fs::read_to_string(
        migrations_dir.join("20261224180000_create_settings_module.down.sql"),
    )
    .unwrap();
    let up = std::fs::read_to_string(
        migrations_dir.join("20261224180000_create_settings_module.up.sql"),
    )
    .unwrap();
    let mut conn = env.pool.acquire().await.unwrap();
    sqlx::raw_sql(&down).execute(&mut *conn).await.unwrap();
    for table in [
        "admin_user",
        "admin_session",
        "role",
        "permission",
        "role_permission",
        "operation_log",
    ] {
        let reg: Option<String> =
            sqlx::query_scalar(&format!("SELECT to_regclass('{table}')::text"))
                .fetch_one(&mut *conn)
                .await
                .unwrap();
        assert!(reg.is_none(), "{table} should be dropped");
    }
    sqlx::raw_sql(&up).execute(&mut *conn).await.unwrap();
    let role_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM role")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    let permission_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM permission")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert_eq!(role_count, 5);
    assert_eq!(permission_count, 41);
    let trigger_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM pg_trigger WHERE tgname = 'trg_operation_log_append_only')",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert!(trigger_exists);
    env.cleanup().await;
}
