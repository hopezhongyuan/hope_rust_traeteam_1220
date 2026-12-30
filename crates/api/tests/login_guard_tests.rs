//! 性能第二批 2-2：登录两阶段（Argon2 移出事务）+ 登录并发保护（D5-A）边界测试。
//!
//! 覆盖：并发错误密码恰好累加到上限并锁定（无丢失更新）、锁定后正确密码仍 ACCOUNT_LOCKED、
//! 锁定到期自动解锁写 auth.unlock、校验期间改密按失败处理不放行、并发正确密码不被挤掉且失败
//! 计数清零、饱和压测 4 并发 / 排队 300ms / 429 LOGIN_BUSY 且名额与连接不泄漏、Argon2 执行期间
//! 无 idle in transaction 连接且 admin_user 行锁已释放。
//!
//! 本文件是独立测试二进制（独立进程），登录校验闸门为进程级全局静态，因此与其它测试文件互不干扰；
//! 文件内用 `SERIAL` 串行执行，避免互相抢占全局名额。

mod common;

use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::Router;
use chrono::{DateTime, Utc};
use common::*;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use shop_domain::settings::{mask_phone, MAX_LOGIN_FAILURES};
use shop_infra::settings::crypto::{encrypt_phone, hash_password, hash_phone, phone_key_from_str};
use shop_infra::settings::LOGIN_VERIFY_PERMITS;
use tower::ServiceExt;

/// 慢哈希夹具：m=49152KiB/t=2/p=1，本机实测单次校验约 600ms（远大于 300ms 排队窗口）。
const SLOW_PASSWORD: &str = "GuardPass123";
const SLOW_HASH: &str = "$argon2id$v=19$m=49152,t=2,p=1$iH/V2AopCjPG0NqAOT+QoA$hFcp69Yek2MM7sdFlb2lM9XjeykDP7kRp/mreuiYlV0";

static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn send(
    router: &Router,
    method: Method,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    let request = match body {
        Some(body) => builder
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_vec(&body).unwrap()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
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

async fn post_login(router: &Router, phone: &str, password: &str) -> (StatusCode, Value) {
    send(
        router,
        Method::POST,
        "/admin/auth/login",
        None,
        Some(json!({ "phone": phone, "password": password })),
    )
    .await
}

async fn seed_account(env: &TestEnv, phone: &str, password_hash: &str) -> i64 {
    let phone_hash = hash_phone(phone);
    let phone_cipher = encrypt_phone(phone, &phone_key_from_str("")).unwrap();
    let masked = mask_phone(phone);
    sqlx::query_scalar(
        "INSERT INTO admin_user \
         (name, phone_cipher, phone_hash, phone_masked, password_hash, role_id, is_super, status, \
          must_change_password, failed_count, created_by) \
         VALUES ('登录守卫测试', $1, $2, $3, $4, 2, 0, 1, 0, 0, 1) RETURNING id",
    )
    .bind(&phone_cipher)
    .bind(&phone_hash)
    .bind(&masked)
    .bind(password_hash)
    .fetch_one(&env.pool)
    .await
    .unwrap()
}

async fn account_state(env: &TestEnv, id: i64) -> (i16, Option<DateTime<Utc>>) {
    sqlx::query_as("SELECT failed_count, locked_until FROM admin_user WHERE id = $1")
        .bind(id)
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

async fn log_count(env: &TestEnv, action: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM operation_log WHERE action = $1")
        .bind(action)
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

async fn idle_in_transaction(env: &TestEnv) -> i64 {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM pg_stat_activity \
         WHERE datname = current_database() AND state = 'idle in transaction' \
           AND pid <> pg_backend_pid()",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn login_two_phase_concurrent_wrong_passwords_lock_at_max_without_lost_updates() {
    if !require_env() {
        return;
    }
    let _serial = SERIAL.lock().await;
    let env = TestEnv::new().await.unwrap();
    let id = seed_account(&env, "13900002201", &hash_password(SLOW_PASSWORD).unwrap()).await;

    let router = env.router.clone();
    let mut tasks = Vec::new();
    for _ in 0..8 {
        let router = router.clone();
        tasks.push(tokio::spawn(async move {
            post_login(&router, "13900002201", "WrongPass1").await
        }));
    }
    let mut results = Vec::new();
    for task in tasks {
        results.push(task.await.unwrap());
    }
    for (status, body) in &results {
        assert!(
            matches!(*status, StatusCode::UNAUTHORIZED | StatusCode::LOCKED),
            "并发错误密码只允许 401/423：{status} {body}"
        );
    }

    let (failed_count, locked_until) = account_state(&env, id).await;
    assert_eq!(
        failed_count, MAX_LOGIN_FAILURES,
        "并发失败必须恰好累加到上限，不得丢失更新"
    );
    assert!(locked_until.is_some(), "达到上限必须锁定");
    assert_eq!(log_count(&env, "auth.lock").await, 1, "只允许一次加锁");
    assert_eq!(
        log_count(&env, "auth.login_fail").await,
        8,
        "每次尝试各写一条 auth.login_fail"
    );
    assert_eq!(log_count(&env, "auth.login_success").await, 0);

    // 锁定后正确密码仍返回原 ACCOUNT_LOCKED。
    let (status, body) = post_login(&env.router, "13900002201", SLOW_PASSWORD).await;
    assert_eq!(status, StatusCode::LOCKED, "{body}");
    assert_eq!(body["code"], "ACCOUNT_LOCKED");

    // 锁定到期自动解锁并写 auth.unlock。
    sqlx::query("UPDATE admin_user SET locked_until = now() - interval '1 second' WHERE id = $1")
        .bind(id)
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, body) = post_login(&env.router, "13900002201", SLOW_PASSWORD).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        log_count(&env, "auth.unlock").await >= 1,
        "锁定到期必须写 auth.unlock"
    );
    env.cleanup().await;
}

#[tokio::test]
async fn login_two_phase_password_changed_during_verification_is_rejected() {
    if !require_env() {
        return;
    }
    let _serial = SERIAL.lock().await;
    let env = TestEnv::new().await.unwrap();
    // 对照账号：同样的慢哈希，校验期间不改密码 -> 必须成功。
    let _control_id = seed_account(&env, "13900002203", SLOW_HASH).await;
    let target_id = seed_account(&env, "13900002202", SLOW_HASH).await;

    let router = env.router.clone();
    let control_router = router.clone();
    let control =
        tokio::spawn(
            async move { post_login(&control_router, "13900002203", SLOW_PASSWORD).await },
        );
    let target_router = router.clone();
    let target =
        tokio::spawn(async move { post_login(&target_router, "13900002202", SLOW_PASSWORD).await });

    // 校验进行中（单次约 600ms）改密。
    tokio::time::sleep(Duration::from_millis(150)).await;
    let new_hash = hash_password("OtherPass456").unwrap();
    sqlx::query("UPDATE admin_user SET password_hash = $2, updated_at = now() WHERE id = $1")
        .bind(target_id)
        .bind(&new_hash)
        .execute(&env.pool)
        .await
        .unwrap();

    let (control_status, control_body) = control.await.unwrap();
    assert_eq!(
        control_status,
        StatusCode::OK,
        "对照：未改密必须成功 {control_body}"
    );

    let (status, body) = target.await.unwrap();
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "校验期间改密必须按登录失败处理，不得放行：{body}"
    );
    assert_eq!(body["code"], "BAD_CREDENTIALS");

    let sessions: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM admin_session WHERE admin_user_id = $1")
            .bind(target_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(sessions, 0, "不得签发会话");
    let (failed_count, locked_until) = account_state(&env, target_id).await;
    assert_eq!(failed_count, 1, "按登录失败处理需计入失败次数");
    assert!(locked_until.is_none());

    // 改密本身生效：新密码可正常登录。
    let (status, body) = post_login(&env.router, "13900002202", "OtherPass456").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    env.cleanup().await;
}

#[tokio::test]
async fn login_two_phase_concurrent_correct_passwords_are_not_squeezed_out() {
    if !require_env() {
        return;
    }
    let _serial = SERIAL.lock().await;
    let env = TestEnv::new().await.unwrap();
    let id = seed_account(&env, "13900002204", &hash_password(SLOW_PASSWORD).unwrap()).await;
    sqlx::query("UPDATE admin_user SET failed_count = 2 WHERE id = $1")
        .bind(id)
        .execute(&env.pool)
        .await
        .unwrap();

    let router = env.router.clone();
    let mut correct = Vec::new();
    for _ in 0..4 {
        let router = router.clone();
        correct.push(tokio::spawn(async move {
            post_login(&router, "13900002204", SLOW_PASSWORD).await
        }));
    }
    let mut wrong = Vec::new();
    for _ in 0..2 {
        let router = router.clone();
        wrong.push(tokio::spawn(async move {
            post_login(&router, "13900002204", "WrongPass1").await
        }));
    }

    for task in correct {
        let (status, body) = task.await.unwrap();
        assert_eq!(status, StatusCode::OK, "正确密码不得被错误尝试挤掉：{body}");
        assert!(body["token"].as_str().is_some(), "{body}");
    }
    for task in wrong {
        let (status, body) = task.await.unwrap();
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    }
    let (_, locked_until) = account_state(&env, id).await;
    assert!(locked_until.is_none(), "未达上限不得锁定");

    // 成功后失败计数清零。
    let (status, body) = post_login(&env.router, "13900002204", SLOW_PASSWORD).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (failed_count, locked_until) = account_state(&env, id).await;
    assert_eq!(failed_count, 0, "成功后失败计数必须清零");
    assert!(locked_until.is_none());
    env.cleanup().await;
}

#[tokio::test]
async fn login_two_phase_saturation_caps_verification_and_returns_429_without_leaks() {
    if !require_env() {
        return;
    }
    let _serial = SERIAL.lock().await;
    let env = TestEnv::new().await.unwrap();
    let _id = seed_account(&env, "13900002205", SLOW_HASH).await;
    // 已登录会话：用于证明并发冲击下其它接口与会话写入不受影响。
    let token = env.auth_token(OPERATOR, "").await;

    for round in 0..3 {
        let router = env.router.clone();
        let mut tasks = Vec::new();
        for _ in 0..32 {
            let router = router.clone();
            tasks.push(tokio::spawn(async move {
                post_login(&router, "13900002205", SLOW_PASSWORD).await
            }));
        }
        let other_router = router.clone();
        let other_token = token.clone();
        let other = tokio::spawn(async move {
            send(
                &other_router,
                Method::GET,
                "/admin/auth/me",
                Some(&other_token),
                None,
            )
            .await
        });

        let started = Instant::now();
        let mut ok = 0usize;
        let mut busy = 0usize;
        let mut unexpected = Vec::new();
        for task in tasks {
            let (status, body) = task.await.unwrap();
            match status {
                StatusCode::OK => ok += 1,
                StatusCode::TOO_MANY_REQUESTS => {
                    busy += 1;
                    assert_eq!(body["code"], "LOGIN_BUSY", "{body}");
                }
                _ => unexpected.push((status, body)),
            }
        }
        let elapsed = started.elapsed();

        assert!(
            unexpected.is_empty(),
            "round {round}: 不得出现 500 或其它状态：{unexpected:?}"
        );
        assert_eq!(ok + busy, 32, "round {round}");
        assert!(
            (1..=LOGIN_VERIFY_PERMITS).contains(&ok),
            "round {round}: 同时校验不得超过 {} 个，实测 ok={ok}",
            LOGIN_VERIFY_PERMITS
        );
        assert!(busy >= 1, "round {round}: 排队超 300ms 必须返回 429");

        let (other_status, other_body) = other.await.unwrap();
        assert_eq!(
            other_status,
            StatusCode::OK,
            "round {round}: 并发冲击下其它接口必须可用：{other_body}"
        );
        assert_eq!(
            idle_in_transaction(&env).await,
            0,
            "round {round}: 不得残留 idle in transaction 连接"
        );
        eprintln!(
            "saturation round={round} ok={ok} busy={busy} elapsed_ms={}",
            elapsed.as_millis()
        );
    }

    // 连续多轮后名额未泄漏：4 个并发登录全部成功。
    let router = env.router.clone();
    let mut tasks = Vec::new();
    for _ in 0..LOGIN_VERIFY_PERMITS {
        let router = router.clone();
        tasks.push(tokio::spawn(async move {
            post_login(&router, "13900002205", SLOW_PASSWORD).await
        }));
    }
    for task in tasks {
        let (status, body) = task.await.unwrap();
        assert_eq!(status, StatusCode::OK, "名额不得泄漏：{body}");
    }

    let (status, body) = post_login(&env.router, "13900002205", SLOW_PASSWORD).await;
    assert_eq!(status, StatusCode::OK, "多轮压测后仍能正常登录：{body}");
    env.cleanup().await;
}

#[tokio::test]
async fn login_two_phase_argon2_runs_outside_transaction_and_releases_row_lock() {
    if !require_env() {
        return;
    }
    let _serial = SERIAL.lock().await;
    let env = TestEnv::new().await.unwrap();
    let id = seed_account(&env, "13900002206", SLOW_HASH).await;

    let router = env.router.clone();
    let task = tokio::spawn(async move { post_login(&router, "13900002206", SLOW_PASSWORD).await });

    // 校验进行中（单次约 600ms）：行锁必须已释放，且不得有 idle in transaction 连接。
    tokio::time::sleep(Duration::from_millis(150)).await;
    let probe: Result<i64, sqlx::Error> =
        sqlx::query_scalar("SELECT id FROM admin_user WHERE id = $1 FOR UPDATE NOWAIT")
            .bind(id)
            .fetch_one(&env.pool)
            .await;
    assert!(
        probe.is_ok(),
        "Argon2 校验期间 admin_user 行锁必须已释放：{probe:?}"
    );
    assert_eq!(
        idle_in_transaction(&env).await,
        0,
        "Argon2 校验期间不得有 idle in transaction 连接"
    );

    let (status, body) = task.await.unwrap();
    assert_eq!(status, StatusCode::OK, "{body}");
    env.cleanup().await;
}
