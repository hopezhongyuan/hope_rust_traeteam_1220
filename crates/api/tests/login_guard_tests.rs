//! 性能第二批 2-2：登录两阶段（Argon2 移出事务）+ 登录并发保护（D5-A）边界测试。
//!
//! 闸门准入在**任何查库之前**判定，因此饱和期「不存在 / 停用 / 锁定未到期 / 正常」四个分支
//! 一律返回 429 `LOGIN_BUSY`，且不产生任何 SQL、不写审计、不计失败次数；非饱和期语义与
//! 改动前完全一致。
//!
//! 覆盖：饱和期四分支统一 429 且 0 SQL / 0 事务（`pg_stat_statements` + `pg_stat_database`
//! 前后快照）、并发错误密码的确定性计数断言（计满 5 并锁定，或计数等于实际验证失败数）、
//! 锁定后正确密码仍 `ACCOUNT_LOCKED`、锁定到期自动解锁写 `auth.unlock`、校验期间改密按失败
//! 处理不放行、并发正确密码不被挤掉且失败计数清零、饱和压测 4 并发 / 排队 300ms / 429 且
//! 名额与连接不泄漏、Argon2 执行期间无 idle in transaction 且 `admin_user` 行锁已释放。
//!
//! 本文件是独立测试二进制（独立进程），登录闸门为进程级全局静态，因此与其它测试文件互不
//! 干扰；文件内用 `SERIAL` 串行执行，避免互相抢占全局名额。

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
use shop_infra::settings::login_guard::global_gate;
use shop_infra::settings::{
    encrypt_phone, hash_password, hash_phone, phone_key_from_str, LOGIN_VERIFY_PERMITS,
};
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

async fn session_count(env: &TestEnv, id: i64) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM admin_session WHERE admin_user_id = $1")
        .bind(id)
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

/// 解析 `pg_stat_statements` 视图的限定名；扩展缺失或未预加载时返回 `None`
/// （此时 SQL / 事务计数断言跳过并打印说明，不硬失败）。
async fn pg_stat_statements_view(env: &TestEnv) -> Option<String> {
    let schema: Option<String> = sqlx::query_scalar(
        "SELECT n.nspname FROM pg_extension e JOIN pg_namespace n ON n.oid = e.extnamespace \
         WHERE e.extname = 'pg_stat_statements' LIMIT 1",
    )
    .fetch_optional(&env.pool)
    .await
    .ok()
    .flatten();
    let schema = match schema {
        Some(schema) => schema,
        None => {
            eprintln!("skip SQL/tx-count assertion: pg_stat_statements extension not installed");
            return None;
        }
    };
    let view = format!("\"{schema}\".pg_stat_statements");
    let probe: Result<i64, sqlx::Error> = sqlx::query_scalar(&format!(
        "SELECT COALESCE(SUM(calls), 0)::bigint FROM {view}"
    ))
    .fetch_one(&env.pool)
    .await;
    match probe {
        Ok(_) => Some(view),
        Err(err) => {
            eprintln!("skip SQL/tx-count assertion: pg_stat_statements unavailable ({err})");
            None
        }
    }
}

/// 已执行语句总次数（排除快照语句自身，避免自我计数）。
async fn sql_calls(env: &TestEnv, view: &str) -> i64 {
    sqlx::query_scalar(&format!(
        "SELECT COALESCE(SUM(calls), 0)::bigint FROM {view} \
         WHERE query NOT ILIKE '%pg_stat_statements%'"
    ))
    .fetch_one(&env.pool)
    .await
    .unwrap()
}

/// 事务控制语句（BEGIN / COMMIT / ROLLBACK）总次数，用于证明事务数。
async fn xact_calls(env: &TestEnv, view: &str) -> i64 {
    sqlx::query_scalar(&format!(
        "SELECT COALESCE(SUM(calls), 0)::bigint FROM {view} \
         WHERE query ILIKE 'BEGIN%' OR query ILIKE 'COMMIT%' OR query ILIKE 'ROLLBACK%'"
    ))
    .fetch_one(&env.pool)
    .await
    .unwrap()
}

/// 预热连接池，避免测量窗口内新建连接产生 `SET search_path` 之类的额外语句。
async fn warm_pool(env: &TestEnv) {
    let mut tasks = Vec::new();
    for _ in 0..8 {
        let pool = env.pool.clone();
        tasks.push(tokio::spawn(async move {
            sqlx::query_scalar::<_, i64>("SELECT 1::bigint")
                .fetch_one(&pool)
                .await
                .unwrap()
        }));
    }
    for task in tasks {
        task.await.unwrap();
    }
}

/// 占满全局闸门全部名额，返回许可（测试结束时 drop 归还）。
async fn occupy_all_permits() -> Vec<tokio::sync::OwnedSemaphorePermit> {
    let gate = global_gate();
    let mut held = Vec::new();
    for _ in 0..LOGIN_VERIFY_PERMITS {
        held.push(gate.acquire().await.expect("permit within limit"));
    }
    held
}

/// 饱和期四个分支一律 429，且不产生任何 SQL、不写审计、不计失败次数、不签发会话。
#[tokio::test]
async fn login_gate_admission_precedes_all_sql_and_all_branches_return_429() {
    if !require_env() {
        return;
    }
    let _serial = SERIAL.lock().await;
    let env = TestEnv::new().await.unwrap();
    let hash = hash_password(SLOW_PASSWORD).unwrap();
    let disabled_id = seed_account(&env, "13900002211", &hash).await;
    sqlx::query("UPDATE admin_user SET status = 0 WHERE id = $1")
        .bind(disabled_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let locked_id = seed_account(&env, "13900002212", &hash).await;
    sqlx::query(
        "UPDATE admin_user SET failed_count = $2, locked_until = now() + interval '15 minutes' \
         WHERE id = $1",
    )
    .bind(locked_id)
    .bind(MAX_LOGIN_FAILURES)
    .execute(&env.pool)
    .await
    .unwrap();
    let normal_id = seed_account(&env, "13900002213", &hash).await;

    // 非饱和期对照：同样四个分支必须产生 SQL 与事务（证明后面的「0 SQL / 0 事务」不是快照失灵）。
    warm_pool(&env).await;
    let view = pg_stat_statements_view(&env).await;
    let (status, body) = post_login(&env.router, "13900002299", "WrongPass1").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "不存在账号：{body}");
    let baseline_sql = match &view {
        Some(view) => Some(sql_calls(&env, view).await),
        None => None,
    };
    let baseline_xact = match &view {
        Some(view) => Some(xact_calls(&env, view).await),
        None => None,
    };
    let (status, body) = post_login(&env.router, "13900002211", SLOW_PASSWORD).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "停用账号：{body}");
    let (status, body) = post_login(&env.router, "13900002212", SLOW_PASSWORD).await;
    assert_eq!(status, StatusCode::LOCKED, "锁定未到期：{body}");
    let (status, body) = post_login(&env.router, "13900002213", SLOW_PASSWORD).await;
    assert_eq!(status, StatusCode::OK, "正常账号：{body}");
    if let (Some(view), Some(before)) = (&view, baseline_sql) {
        let after = sql_calls(&env, view).await;
        assert!(
            after > before,
            "非饱和期四个分支必须产生 SQL（对照）：before={before} after={after}"
        );
    }
    if let (Some(view), Some(before)) = (&view, baseline_xact) {
        let after = xact_calls(&env, view).await;
        assert!(
            after > before,
            "非饱和期必须产生事务（对照）：before={before} after={after}"
        );
    }

    // 复位账号状态（operation_log 为 append-only，只能按增量断言）。
    sqlx::query(
        "UPDATE admin_user SET failed_count = 0, locked_until = NULL, status = 1 WHERE id = $1",
    )
    .bind(normal_id)
    .execute(&env.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE admin_user SET status = 0 WHERE id = $1")
        .bind(disabled_id)
        .execute(&env.pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE admin_user SET failed_count = $2, locked_until = now() + interval '15 minutes' \
         WHERE id = $1",
    )
    .bind(locked_id)
    .bind(MAX_LOGIN_FAILURES)
    .execute(&env.pool)
    .await
    .unwrap();

    // 确定性饱和：直接占满全局闸门 4 个名额。
    let held = occupy_all_permits().await;
    // 先采集审计/会话基线，避免这些查询落进 SQL / 事务快照窗口。
    let fail_before = log_count(&env, "auth.login_fail").await;
    let unlock_before = log_count(&env, "auth.unlock").await;
    let lock_before = log_count(&env, "auth.lock").await;
    let success_before = log_count(&env, "auth.login_success").await;
    let session_before = session_count(&env, normal_id).await;
    let sql_before = match &view {
        Some(view) => Some(sql_calls(&env, view).await),
        None => None,
    };
    let xact_before = match &view {
        Some(view) => Some(xact_calls(&env, view).await),
        None => None,
    };

    for (label, phone) in [
        ("不存在账号", "13900002299"),
        ("停用账号", "13900002211"),
        ("锁定未到期账号", "13900002212"),
        ("正常账号", "13900002213"),
    ] {
        let started = Instant::now();
        let (status, body) = post_login(&env.router, phone, SLOW_PASSWORD).await;
        let elapsed = started.elapsed();
        assert_eq!(
            status,
            StatusCode::TOO_MANY_REQUESTS,
            "{label} 饱和期必须返回 429：{body}"
        );
        assert_eq!(body["code"], "LOGIN_BUSY", "{label}：{body}");
        assert_eq!(body["details"]["limit"], json!(LOGIN_VERIFY_PERMITS));
        assert_eq!(body["details"]["wait_ms"], json!(300));
        assert!(body.get("field").is_none(), "{label} 不得带 field：{body}");
        assert!(
            elapsed >= Duration::from_millis(300),
            "{label} 必须等满排队窗口：{elapsed:?}"
        );
        eprintln!("saturated {label} -> 429 in {elapsed:?}");
    }

    if let (Some(view), Some(before)) = (&view, sql_before) {
        let after = sql_calls(&env, view).await;
        assert_eq!(
            after, before,
            "饱和期 429 请求必须 0 次 SQL：before={before} after={after}"
        );
        eprintln!("saturated 429 path: sql_calls before={before} after={after} (delta 0)");
    }
    if let (Some(view), Some(before)) = (&view, xact_before) {
        let after = xact_calls(&env, view).await;
        assert_eq!(
            after, before,
            "饱和期 429 请求必须 0 事务：before={before} after={after}"
        );
        eprintln!("saturated 429 path: xact_calls before={before} after={after} (delta 0)");
    }

    // 429 不写审计、不计失败次数、不签发会话、不解锁。
    assert_eq!(
        log_count(&env, "auth.login_fail").await,
        fail_before,
        "429 不得写审计"
    );
    assert_eq!(
        log_count(&env, "auth.unlock").await,
        unlock_before,
        "429 不得解锁"
    );
    assert_eq!(log_count(&env, "auth.lock").await, lock_before);
    assert_eq!(log_count(&env, "auth.login_success").await, success_before);
    assert_eq!(session_count(&env, normal_id).await, session_before);
    let (failed_count, locked_until) = account_state(&env, normal_id).await;
    assert_eq!(failed_count, 0, "429 不得计失败次数");
    assert!(locked_until.is_none());
    let (failed_count, locked_until) = account_state(&env, locked_id).await;
    assert_eq!(
        failed_count, MAX_LOGIN_FAILURES,
        "锁定账号状态不得被 429 改变"
    );
    assert!(locked_until.is_some(), "429 不得免费解锁");

    // 名额归还后恢复正常登录。
    drop(held);
    let (status, body) = post_login(&env.router, "13900002213", SLOW_PASSWORD).await;
    assert_eq!(status, StatusCode::OK, "名额归还后必须可正常登录：{body}");
    env.cleanup().await;
}

/// 非饱和期语义与审计写入不变：不存在 401、停用 403、锁定未到期 423、到期自动解锁写
/// `auth.unlock`、失败累计到上限锁定、成功后清零。
#[tokio::test]
async fn login_non_saturated_semantics_and_audit_are_unchanged() {
    if !require_env() {
        return;
    }
    let _serial = SERIAL.lock().await;
    let env = TestEnv::new().await.unwrap();
    let hash = hash_password(SLOW_PASSWORD).unwrap();

    // 不存在账号：401 + 1 条 auth.login_fail（unknown 对象）。
    let (status, body) = post_login(&env.router, "13900002298", "WrongPass1").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["code"], "BAD_CREDENTIALS");
    assert_eq!(log_count(&env, "auth.login_fail").await, 1);

    // 停用账号：403 + 1 条 auth.login_fail。
    let disabled_id = seed_account(&env, "13900002221", &hash).await;
    sqlx::query("UPDATE admin_user SET status = 0 WHERE id = $1")
        .bind(disabled_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, body) = post_login(&env.router, "13900002221", SLOW_PASSWORD).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "ACCOUNT_DISABLED");
    assert_eq!(log_count(&env, "auth.login_fail").await, 2);

    // 正常账号：错误密码累计到上限并锁定。
    let id = seed_account(&env, "13900002222", &hash).await;
    for expected in 1..MAX_LOGIN_FAILURES {
        let (status, body) = post_login(&env.router, "13900002222", "WrongPass1").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "第 {expected} 次：{body}");
        let (failed_count, locked_until) = account_state(&env, id).await;
        assert_eq!(failed_count, expected, "失败计数必须逐次递增");
        assert!(locked_until.is_none());
    }
    let (status, body) = post_login(&env.router, "13900002222", "WrongPass1").await;
    assert_eq!(status, StatusCode::LOCKED, "第 5 次必须锁定：{body}");
    assert_eq!(body["code"], "ACCOUNT_LOCKED");
    let (failed_count, locked_until) = account_state(&env, id).await;
    assert_eq!(failed_count, MAX_LOGIN_FAILURES);
    assert!(locked_until.is_some());
    assert_eq!(log_count(&env, "auth.lock").await, 1, "只允许一次加锁");
    assert_eq!(
        log_count(&env, "auth.login_fail").await,
        2 + MAX_LOGIN_FAILURES as i64,
        "每次尝试各写一条 auth.login_fail"
    );

    // 锁定未到期 + 正确密码：仍返回原 ACCOUNT_LOCKED，不解锁、不签发会话。
    let (status, body) = post_login(&env.router, "13900002222", SLOW_PASSWORD).await;
    assert_eq!(status, StatusCode::LOCKED, "{body}");
    assert_eq!(body["code"], "ACCOUNT_LOCKED");
    let (failed_count, _) = account_state(&env, id).await;
    assert_eq!(failed_count, MAX_LOGIN_FAILURES);
    assert_eq!(session_count(&env, id).await, 0);
    assert_eq!(log_count(&env, "auth.unlock").await, 0);

    // 锁定到期：同事务自动解锁并写 auth.unlock，成功登录后计数清零。
    sqlx::query("UPDATE admin_user SET locked_until = now() - interval '1 second' WHERE id = $1")
        .bind(id)
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, body) = post_login(&env.router, "13900002222", SLOW_PASSWORD).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(log_count(&env, "auth.unlock").await, 1);
    assert_eq!(log_count(&env, "auth.login_success").await, 1);
    assert_eq!(session_count(&env, id).await, 1);
    let (failed_count, locked_until) = account_state(&env, id).await;
    assert_eq!(failed_count, 0, "成功后失败计数必须清零");
    assert!(locked_until.is_none());
    env.cleanup().await;
}

/// 并发错误密码：确定性断言「计满上限并锁定，或出现 429 且计数等于实际验证失败数」。
#[tokio::test]
async fn login_two_phase_concurrent_wrong_passwords_have_deterministic_counts() {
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
    let mut n401 = 0i64;
    let mut n423 = 0i64;
    let mut busy = 0i64;
    for task in tasks {
        let (status, body) = task.await.unwrap();
        match status {
            StatusCode::UNAUTHORIZED => n401 += 1,
            StatusCode::LOCKED => n423 += 1,
            StatusCode::TOO_MANY_REQUESTS => {
                busy += 1;
                assert_eq!(body["code"], "LOGIN_BUSY", "{body}");
            }
            other => panic!("并发错误密码只允许 401/423/429：{other} {body}"),
        }
    }
    let admitted = n401 + n423;
    assert_eq!(admitted + busy, 8, "8 次尝试必须全部有确定结果");

    // 每个被准入的尝试恰好写一条 auth.login_fail；429 不写审计。
    assert_eq!(
        log_count(&env, "auth.login_fail").await,
        admitted,
        "429 不得写审计，被准入的尝试各写一条"
    );
    assert_eq!(log_count(&env, "auth.login_success").await, 0);
    assert_eq!(session_count(&env, id).await, 0);

    let (failed_count, locked_until) = account_state(&env, id).await;
    if admitted == 0 {
        assert_eq!(busy, 8, "全部 429 时不得有任何副作用");
        assert_eq!(failed_count, 0);
        assert!(locked_until.is_none());
        assert_eq!(log_count(&env, "auth.lock").await, 0);
    } else if locked_until.is_some() {
        // 计满上限并锁定：前 4 次各返回 401，第 5 次触发加锁返回 423，其余被锁定早退。
        assert_eq!(
            failed_count, MAX_LOGIN_FAILURES,
            "锁定时失败计数必须恰为上限（无丢失更新）"
        );
        assert_eq!(
            n401,
            (MAX_LOGIN_FAILURES - 1) as i64,
            "只有前 4 次计数递增返回 401，第 5 次加锁返回 423"
        );
        assert_eq!(log_count(&env, "auth.lock").await, 1, "只允许一次加锁");
    } else {
        // 被 429 分流后未达上限：计数必须等于实际验证失败数，且不得出现 423。
        assert_eq!(
            failed_count as i64, n401,
            "未锁定时失败计数必须等于实际验证失败数（无丢失更新）"
        );
        assert_eq!(n423, 0, "未锁定时不得出现 423");
        assert_eq!(log_count(&env, "auth.lock").await, 0);
    }
    eprintln!(
        "concurrent wrong passwords: n401={n401} n423={n423} busy={busy} failed={failed_count}"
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

    assert_eq!(session_count(&env, target_id).await, 0, "不得签发会话");
    let (failed_count, locked_until) = account_state(&env, target_id).await;
    assert_eq!(failed_count, 1, "按登录失败处理需计入失败次数");
    assert!(locked_until.is_none());

    // 改密本身生效：新密码可正常登录。
    let (status, body) = post_login(&env.router, "13900002202", "OtherPass456").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    env.cleanup().await;
}

/// 并发正确密码：被准入的尝试必须全部成功（不被错误尝试挤掉），成功后失败计数清零。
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

    let mut ok = 0i64;
    let mut busy = 0i64;
    for task in correct {
        let (status, body) = task.await.unwrap();
        match status {
            StatusCode::OK => {
                ok += 1;
                assert!(body["token"].as_str().is_some(), "{body}");
            }
            StatusCode::TOO_MANY_REQUESTS => {
                busy += 1;
                assert_eq!(body["code"], "LOGIN_BUSY", "{body}");
            }
            other => panic!("正确密码不得被错误尝试挤掉：{other} {body}"),
        }
    }
    for task in wrong {
        let (status, body) = task.await.unwrap();
        assert!(
            matches!(
                status,
                StatusCode::UNAUTHORIZED | StatusCode::TOO_MANY_REQUESTS
            ),
            "错误密码只允许 401 或被闸门拦下：{status} {body}"
        );
    }
    assert_eq!(ok + busy, 4, "4 次正确密码尝试必须全部有确定结果");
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
            "round {round}: 同时进入登录流程不得超过 {} 个，实测 ok={ok}",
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
