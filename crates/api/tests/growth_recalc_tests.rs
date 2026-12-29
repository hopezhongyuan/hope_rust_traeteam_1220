//! G-07 会员等级阈值/启停保存后存量用户等级重算：
//! 阈值变更端到端（03 下单真实 10 quote/paid）、启停重算、审计字段与数量、权限隔离、
//! 分批与进度游标、重算幂等不重复写、并发触发单任务、失败可重入与迁移可逆、与支付入账/退款并发互斥。

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::Router;
use common::*;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use shop_domain::order::PaymentNotifyEvent;
use shop_infra::order::{OrderService, OrderServiceDeps};
use shop_infra::settings::SqlOperationLogGateway;
use sqlx::PgConnection;
use tokio::task::JoinHandle;
use tower::ServiceExt;

const MKT_READ: &str = "marketing:read";
const MKT_CONFIG: &str = "marketing:config";
const MKT_OPS: i64 = 760;

const MIGRATION_NAME: &str = "20261229100000_growth_level_recalc";

async fn mkt_req(
    env: &TestEnv,
    method: Method,
    uri: &str,
    perms: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    request(env, method, uri, Some((MKT_OPS, perms)), body).await
}

async fn internal_req(env: &TestEnv, path: &str, body: Value) -> (StatusCode, Value) {
    internal_request(env, Method::POST, path, Some(SERVICE_TOKEN), Some(body)).await
}

fn spawn_with_token(
    router: Router,
    token: Option<String>,
    service_token: bool,
    method: Method,
    uri: String,
    body: Option<Value>,
) -> JoinHandle<(StatusCode, Value)> {
    tokio::spawn(async move {
        let mut builder = Request::builder().method(method).uri(uri);
        if let Some(token) = token {
            if service_token {
                builder = builder.header("x-service-token", token);
            } else {
                builder = builder.header("authorization", format!("Bearer {token}"));
            }
        }
        let request = if let Some(value) = body {
            builder
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&value).unwrap()))
                .unwrap()
        } else {
            builder.body(Body::empty()).unwrap()
        };
        let response = router.oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, value)
    })
}

async fn mp_req(
    router: &Router,
    method: Method,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    builder = builder.header("authorization", format!("Bearer {token}"));
    let request = if let Some(value) = body {
        builder
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_vec(&value).unwrap()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, value)
}

fn real_order_router(env: &TestEnv) -> Router {
    let order = Arc::new(OrderService::new(OrderServiceDeps {
        pool: env.pool.clone(),
        operation_log: Arc::new(SqlOperationLogGateway::new(env.pool.clone())),
        clock: env.clock.clone(),
        inventory_service: env.inventory_service.clone(),
        marketing_internal: Some(env.marketing_service.clone()),
        payment: env.payment_gateway.clone(),
        marketing: Arc::new(shop_infra::marketing::MarketingContractGateway::new(
            env.marketing_service.clone(),
        )),
        commission: env.commission.clone(),
        distributor: env.distributor.clone(),
        alert: env.order_alert.clone(),
    }));
    let state = shop_api::AppState::new_with_services(
        env.service.clone(),
        env.inventory_service.clone(),
        env.asset_service.clone(),
    )
    .with_service_token(Some(SERVICE_TOKEN.to_string()))
    .with_user_service(env.users.clone())
    .with_order_service(order)
    .with_distribution_service(env.distribution.clone())
    .with_decoration_service(env.decoration.clone())
    .with_marketing_service(env.marketing_service.clone());
    shop_api::build_router(state)
}

async fn seed_user_at(
    env: &TestEnv,
    seed_no: i64,
    balance: i32,
    level_id: i64,
    level_value: i16,
    level_name: &str,
) -> i64 {
    let user_no = format!("U{:06}", (700_000 + seed_no) % 1_000_000);
    let phone_hash = format!("{:064x}", 9_000_000_000_i64 + seed_no);
    let user_id: i64 = sqlx::query_scalar(
        "INSERT INTO \"user\" (user_no, nickname, phone_cipher, phone_hash, phone_masked, \
         level_value, level_name, status, registered_at, created_at, updated_at) \
         VALUES ($1, '测试会员', 'cipher', $2, '139****0000', $3, $4, 1, now(), now(), now()) \
         RETURNING id",
    )
    .bind(&user_no)
    .bind(&phone_hash)
    .bind(level_value)
    .bind(level_name)
    .fetch_one(&env.pool)
    .await
    .expect("insert user");
    sqlx::query(
        "INSERT INTO growth_account (user_id, level_id, balance, version, created_at, updated_at) \
         VALUES ($1, $2, $3, 0, now(), now())",
    )
    .bind(user_id)
    .bind(level_id)
    .bind(balance)
    .execute(&env.pool)
    .await
    .expect("insert growth_account");
    user_id
}

/// (id, name, threshold, status) 按 threshold, id 升序
async fn load_levels_tuple(env: &TestEnv) -> Vec<(i64, String, i32, String)> {
    sqlx::query_as(
        "SELECT id, name, threshold, status FROM member_level ORDER BY threshold ASC, id ASC",
    )
    .fetch_all(&env.pool)
    .await
    .unwrap()
}

fn expected_level(levels: &[(i64, String, i32, String)], balance: i32) -> (i64, String, i16) {
    let enabled_max = levels
        .iter()
        .filter(|l| l.3 == "enabled" && l.2 <= balance)
        .max_by_key(|l| (l.2, l.0));
    let chosen = enabled_max
        .or_else(|| {
            levels
                .iter()
                .filter(|l| l.3 == "enabled")
                .min_by_key(|l| (l.2, l.0))
        })
        .or_else(|| levels.iter().min_by_key(|l| (l.2, l.0)))
        .expect("member levels seeded");
    let rank = levels
        .iter()
        .position(|l| l.0 == chosen.0)
        .map(|idx| (idx as i16 + 1).clamp(1, 4))
        .unwrap_or(1);
    (chosen.0, chosen.1.clone(), rank)
}

async fn assert_all_accounts_consistent(env: &TestEnv) {
    let levels = load_levels_tuple(env).await;
    let rows: Vec<(i64, i64, i32, i16, String)> = sqlx::query_as(
        "SELECT g.user_id, g.level_id, g.balance, u.level_value, u.level_name \
         FROM growth_account g JOIN \"user\" u ON u.id = g.user_id ORDER BY g.user_id",
    )
    .fetch_all(&env.pool)
    .await
    .unwrap();
    for (user_id, level_id, balance, lvl_val, lvl_name) in rows {
        let (exp_id, exp_name, exp_val) = expected_level(&levels, balance);
        assert_eq!(
            level_id, exp_id,
            "user_id={user_id} level_id 应按 balance={balance} 与当前启用阈值一致"
        );
        assert_eq!(
            lvl_name, exp_name,
            "user_id={user_id} user.level_name 快照一致"
        );
        assert_eq!(
            lvl_val, exp_val,
            "user_id={user_id} user.level_value 快照一致"
        );
    }
}

async fn run_items(env: &TestEnv) -> Vec<Value> {
    let (status, body) = mkt_req(
        env,
        Method::GET,
        "/admin/marketing/growth-level-recalc?limit=50",
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "重算运行列表接口应可用: {body}");
    body["items"].as_array().cloned().unwrap_or_default()
}

async fn get_run(env: &TestEnv, run_id: i64) -> Value {
    let (status, body) = mkt_req(
        env,
        Method::GET,
        &format!("/admin/marketing/growth-level-recalc/{run_id}"),
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "重算运行详情接口应可用: {body}");
    body
}

async fn wait_run_terminal(env: &TestEnv, run_id: i64) -> Value {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let run = get_run(env, run_id).await;
        let status = run["status"].as_str().unwrap_or("");
        if status == "succeeded" || status == "failed" {
            return run;
        }
        assert!(Instant::now() < deadline, "重算运行超时未完成: {run}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn latest_run_id(env: &TestEnv) -> i64 {
    let items = run_items(env).await;
    assert!(!items.is_empty(), "保存等级配置后应产生重算运行记录");
    items[0]["id"].as_i64().unwrap()
}

async fn acquire_worker_lock(conn: &mut PgConnection) {
    sqlx::query("SELECT pg_advisory_lock(hashtextextended('marketing:growth_level_recalc:worker:' || current_schema(), 0))")
        .execute(conn)
        .await
        .expect("acquire worker lock");
}

async fn release_worker_lock(conn: &mut PgConnection) {
    sqlx::query("SELECT pg_advisory_unlock(hashtextextended('marketing:growth_level_recalc:worker:' || current_schema(), 0))")
        .execute(conn)
        .await
        .expect("release worker lock");
}

fn assert_no_user_details(value: &Value) {
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                let lower = k.to_ascii_lowercase();
                assert!(
                    !matches!(
                        lower.as_str(),
                        "user_id" | "user_ids" | "users" | "nickname" | "phone" | "phone_masked"
                    ),
                    "审计/运行字段不得包含用户明细键 {k}: {value}"
                );
                assert_no_user_details(v);
            }
        }
        Value::Array(items) => {
            for item in items {
                assert_no_user_details(item);
            }
        }
        _ => {}
    }
}

// -------------------------------------------------------------------------
// 1. 阈值/启停端到端：真实 03 下单 → 支付 → 调阈值 → 重算 → 新订单折扣立即变化
// -------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn g07_threshold_and_status_change_e2e_recalc() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let router = real_order_router(&env);

    let root = create_category(&env, "重算根类", None).await;
    let leaf = create_category(&env, "重算叶类", Some(root)).await;
    let (_pid, sku_id) =
        create_publishable_product(&env, "重算测试商品", "MSPU-G07", leaf, "MSKU-G07", 10000).await;
    seed_inventory(&env, sku_id, 20).await;

    let (token, user_id) = mp_login_user(&env, "g07-e2e-u1", "13900076001").await;
    // 先通过真实内部契约入账 600 元 → 600 成长值（银卡 500 阈值）
    let (st, paid) = internal_req(
        &env,
        "/internal/marketing/paid",
        json!({
            "idempotency_key": "paid:G07INIT1",
            "order_no": "G07INIT1",
            "user_id": user_id,
            "pay_amount": 60000
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{paid}");
    let ledger_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM growth_ledger")
        .fetch_one(&env.pool)
        .await
        .unwrap();

    // 银卡 9.5 折：100 元商品折后 95 元
    let (status, address) = mp_req(
        &router,
        Method::POST,
        "/mp/addresses",
        &token,
        Some(json!({
            "receiver": "林小满", "phone": "13900076001", "province": "浙江省",
            "city": "杭州市", "district": "西湖区", "detail": "文三路 90 号", "is_default": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{address}");
    let address_id = address["id"].as_i64().unwrap();

    let (status, order1) = mp_req(
        &router,
        Method::POST,
        "/mp/orders",
        &token,
        Some(json!({ "sku_id": sku_id, "qty": 1, "address_id": address_id, "nonce": unique_nonce() })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order1}");
    assert_eq!(
        order1["member_discount_amount"], 500,
        "银卡 9.5 折应减 5 元"
    );
    assert_eq!(order1["pay_amount"], 9500);

    // 仅改折扣率（值未变）不触发阈值/启停重算，重算列表接口已可用
    let (st, _) = mkt_req(
        &env,
        Method::PATCH,
        "/admin/marketing/levels/2",
        MKT_CONFIG,
        Some(json!({ "discount_rate": 9500 })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, list_before) = mkt_req(
        &env,
        Method::GET,
        "/admin/marketing/growth-level-recalc",
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "重算列表接口应存在: {list_before}");
    assert_eq!(
        list_before["items"]
            .as_array()
            .map(|a| a.len())
            .unwrap_or(0),
        0,
        "未修改阈值/启停不应触发重算"
    );

    // 调高银卡阈值 500 → 800：保存后触发重算，当前用户余额 600 应降回普通会员
    let (st, updated) = mkt_req(
        &env,
        Method::PATCH,
        "/admin/marketing/levels/2",
        MKT_CONFIG,
        Some(json!({ "threshold": 800 })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{updated}");
    assert_eq!(updated["threshold"], 800);

    let items = run_items(&env).await;
    assert!(!items.is_empty(), "阈值保存后应生成重算运行记录");
    let run_id = items
        .iter()
        .find(|r| r["trigger_level_id"].as_i64() == Some(2))
        .expect("应存在 trigger_level_id=2 的重算运行")["id"]
        .as_i64()
        .unwrap();
    let finished = wait_run_terminal(&env, run_id).await;
    assert_eq!(finished["status"], "succeeded", "{finished}");
    assert!(finished["changed_fields"]
        .as_array()
        .unwrap()
        .contains(&json!("threshold")));

    // 用户等级降回普通会员、余额不变、不写成长值流水
    let (lvl_id, lvl_val, lvl_name, balance): (i64, i16, String, i32) = sqlx::query_as(
        "SELECT g.level_id, u.level_value, u.level_name, g.balance FROM growth_account g \
         JOIN \"user\" u ON u.id = g.user_id WHERE g.user_id = $1",
    )
    .bind(user_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!((lvl_id, lvl_val, lvl_name.as_str()), (1, 1, "普通会员"));
    assert_eq!(balance, 600);
    let ledger_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM growth_ledger")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(
        ledger_after, ledger_before,
        "阈值重算不扣减/不新增成长值流水"
    );

    // 小程序会员中心与新下单实时按重算后等级：无会员折扣、pay_amount=10000
    let (st, center) = mp_req(&router, Method::GET, "/api/member/center", &token, None).await;
    assert_eq!(st, StatusCode::OK, "{center}");
    assert_eq!(center["level"]["name"], "普通会员");
    assert_eq!(center["level"]["discount_rate"], 10000);

    let (status, order2) = mp_req(
        &router,
        Method::POST,
        "/mp/orders",
        &token,
        Some(json!({ "sku_id": sku_id, "qty": 1, "address_id": address_id, "nonce": unique_nonce() })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order2}");
    assert_eq!(
        order2["member_discount_amount"], 0,
        "降为普通会员后新订单不再享银卡折扣"
    );
    assert_eq!(order2["pay_amount"], 10000);

    // 启停重算：停用银卡后 1000 成长值用户在启用等级中按阈值 0 回到普通会员；启用后回到银卡
    let u2 = seed_user_at(&env, 2, 1000, 2, 2, "银卡会员").await;
    let (st, _) = mkt_req(
        &env,
        Method::PATCH,
        "/admin/marketing/levels/2",
        MKT_CONFIG,
        Some(json!({ "status": "disabled" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let items = run_items(&env).await;
    let disable_run_id = items[0]["id"].as_i64().unwrap();
    let disable_run = wait_run_terminal(&env, disable_run_id).await;
    assert_eq!(disable_run["status"], "succeeded", "{disable_run}");
    assert!(disable_run["changed_fields"]
        .as_array()
        .unwrap()
        .contains(&json!("status")));
    let u2_level: i64 =
        sqlx::query_scalar("SELECT level_id FROM growth_account WHERE user_id = $1")
            .bind(u2)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(u2_level, 1, "银卡停用后 1000 成长值用户应回退到普通会员");

    let (st, _) = mkt_req(
        &env,
        Method::PATCH,
        "/admin/marketing/levels/2",
        MKT_CONFIG,
        Some(json!({ "status": "enabled" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let run = wait_run_terminal(&env, latest_run_id(&env).await).await;
    assert_eq!(run["status"], "succeeded", "{run}");
    let u2_level: i64 =
        sqlx::query_scalar("SELECT level_id FROM growth_account WHERE user_id = $1")
            .bind(u2)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(u2_level, 2, "银卡重新启用后 1000 成长值用户应回到银卡");
    assert_all_accounts_consistent(&env).await;

    // 订单1支付成功：按当前实付 9500 分计 95 成长值（折后券后实付、1 元 1 点），余额 695 仍不足 800 阈值
    let order1_id = order1["id"].as_i64().unwrap();
    let order1_no = order1["order_no"].as_str().unwrap().to_string();
    let (status, prepay) = mp_req(
        &router,
        Method::POST,
        &format!("/mp/orders/{order1_id}/pay"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{prepay}");
    let event = PaymentNotifyEvent {
        transaction_id: "4200000000000000000000007601".to_string(),
        out_trade_no: order1_no,
        amount_cents: 9500,
        trade_state: "SUCCESS".to_string(),
        success_time: None,
        app_id: None,
        mch_id: None,
    };
    let (headers, notify_body) = env.payment_gateway.notification_request(&event);
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri("/mp/payments/wechat/notify");
    for (name, value) in &headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    let resp = router
        .clone()
        .oneshot(
            builder
                .header("content-type", "application/json")
                .body(Body::from(notify_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_all_accounts_consistent(&env).await;

    env.cleanup().await;
}

// -------------------------------------------------------------------------
// 2. 审计与权限：谁、何时、改哪些字段、数量；不记用户明细；接口权限隔离
// -------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn g07_audit_fields_counts_and_endpoint_auth() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();

    // 未登录 401；无权限 403
    let (st, _) = request(
        &env,
        Method::GET,
        "/admin/marketing/growth-level-recalc",
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let (st, _) = mkt_req(
        &env,
        Method::GET,
        "/admin/marketing/growth-level-recalc",
        "",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // POST 新建等级（新阈值）亦触发重算并记审计
    let u1 = seed_user_at(&env, 101, 13000, 4, 4, "钻石会员").await;
    let (st, created) = mkt_req(
        &env,
        Method::POST,
        "/admin/marketing/levels",
        MKT_CONFIG,
        Some(json!({ "name": "至尊会员", "threshold": 10000, "discount_rate": 8800 })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{created}");
    let run = wait_run_terminal(&env, latest_run_id(&env).await).await;
    assert_eq!(run["status"], "succeeded", "{run}");
    assert_eq!(run["trigger_action"], "level.create");
    assert_eq!(run["requested_by"], MKT_OPS);
    assert_eq!(run["total_count"], 1);
    assert_eq!(run["processed_count"], 1);
    assert_eq!(run["changed_count"], 1);
    assert!(run["duration_ms"].as_i64().unwrap() >= 0);
    assert_no_user_details(&run);

    let new_level_id = created["id"].as_i64().unwrap();
    let u1_level: i64 =
        sqlx::query_scalar("SELECT level_id FROM growth_account WHERE user_id = $1")
            .bind(u1)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(
        u1_level, new_level_id,
        "新建更高等级后 13000 成长值用户应晋级"
    );

    // 修改阈值 → changed_fields 包含 threshold
    let (st, _) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/levels/{new_level_id}"),
        MKT_CONFIG,
        Some(json!({ "threshold": 15000 })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let run2 = wait_run_terminal(&env, latest_run_id(&env).await).await;
    assert_eq!(run2["status"], "succeeded", "{run2}");
    let fields: Vec<&str> = run2["changed_fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(fields.contains(&"threshold"), "{run2}");

    let (st, only_threshold) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/levels/{new_level_id}"),
        MKT_CONFIG,
        Some(json!({ "threshold": 16000 })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{only_threshold}");
    let _ = only_threshold;
    let run3 = wait_run_terminal(&env, latest_run_id(&env).await).await;
    assert_eq!(run3["status"], "succeeded", "{run3}");

    #[derive(sqlx::FromRow)]
    struct TriggerLogRow {
        actor_id: Option<i64>,
        after_json: serde_json::Value,
        before_json: Option<serde_json::Value>,
        created_at: chrono::DateTime<chrono::Utc>,
    }
    let trigger_logs: Vec<TriggerLogRow> = sqlx::query_as(
        "SELECT actor_id, after_json, before_json, created_at FROM operation_log \
         WHERE module = 'marketing' AND action = 'level.recalc_trigger' ORDER BY id ASC",
    )
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert!(
        trigger_logs.len() >= 3,
        "每次触发重算均应落审计: {}",
        trigger_logs.len()
    );
    let last = &trigger_logs[trigger_logs.len() - 1];
    assert_eq!(last.actor_id, Some(MKT_OPS), "审计记录触发操作人 actor_id");
    assert!(
        last.created_at.timestamp() > 0,
        "审计记录触发时间 created_at"
    );
    let after = last.after_json.as_object().unwrap();
    assert!(after.get("changed_fields").is_some(), "{after:?}");
    assert!(after.get("changed_field_count").is_some(), "{after:?}");
    if let Some(before) = &last.before_json {
        assert_no_user_details(before);
    }
    assert_no_user_details(&last.after_json);

    let finish_logs: Vec<(i16, serde_json::Value)> = sqlx::query_as(
        "SELECT result, after_json FROM operation_log \
         WHERE module = 'marketing' AND action = 'level.recalc_finish' ORDER BY id ASC",
    )
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert!(
        finish_logs.len() >= 3,
        "每次重算结束应落完成审计: {}",
        finish_logs.len()
    );
    for (result, after) in &finish_logs {
        assert_eq!(*result, 1);
        for key in [
            "total_count",
            "changed_count",
            "failed_count",
            "duration_ms",
        ] {
            assert!(after.get(key).is_some(), "完成审计缺少 {key}: {after}");
        }
        assert_no_user_details(after);
    }

    // 无 marketing:config 不能 retry
    let (st, _) = mkt_req(
        &env,
        Method::POST,
        &format!(
            "/admin/marketing/growth-level-recalc/{}/retry",
            run2["id"].as_i64().unwrap()
        ),
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let (st_empty, _) = mkt_req(
        &env,
        Method::POST,
        "/admin/marketing/growth-level-recalc/999999/retry",
        "",
        None,
    )
    .await;
    assert_eq!(st_empty, StatusCode::FORBIDDEN);
    // 有权限但运行不存在 → 404
    let (st_nf, _) = mkt_req(
        &env,
        Method::POST,
        "/admin/marketing/growth-level-recalc/999999/retry",
        MKT_CONFIG,
        None,
    )
    .await;
    assert_eq!(st_nf, StatusCode::NOT_FOUND);

    env.cleanup().await;
}

// -------------------------------------------------------------------------
// 3. 分批与进度游标 + 幂等不重复写（version 不空增、余额不动、流水不重复）
// -------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn g07_batch_progress_cursor_and_idempotent_no_rewrite() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();

    // 25 个成长账户：余额 100..2500，初始按原阈值（500 银卡 / 2000 金卡 / 8000 钻石）
    let levels = load_levels_tuple(&env).await;
    for i in 1..=25_i64 {
        let balance = (i * 100) as i32;
        let (lid, _, lval) = expected_level(&levels, balance);
        let lname: String = levels.iter().find(|l| l.0 == lid).unwrap().1.clone();
        seed_user_at(&env, 200 + i, balance, lid, lval, &lname).await;
    }

    // 测试先持 worker advisory 锁 → HTTP 保存只落 pending 运行记录，不阻塞在请求内全量重算
    let mut holder = env.pool.acquire().await.unwrap();
    acquire_worker_lock(&mut holder).await;

    let (st, _) = mkt_req(
        &env,
        Method::PATCH,
        "/admin/marketing/levels/2",
        MKT_CONFIG,
        Some(json!({ "threshold": 1200 })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    tokio::time::sleep(Duration::from_millis(80)).await;

    let items = run_items(&env).await;
    assert_eq!(items.len(), 1, "同一时刻只应有一个活动重算任务: {items:?}");
    let run_id = items[0]["id"].as_i64().unwrap();
    assert_eq!(
        items[0]["status"], "pending",
        "请求保存后入队即返回，后台持锁未执行"
    );
    assert_eq!(items[0]["processed_count"], 0);
    assert_eq!(items[0]["last_user_id"], 0);
    assert_eq!(items[0]["batch_size"], 500);
    // 尚未重算：balance=600 的用户仍是银卡 level_id=2
    let still_silver: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM growth_account WHERE balance = 600 AND level_id = 2",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        still_silver, 1,
        "后台执行前存量 level_id 尚未被请求内同步改掉"
    );

    // 改小批次为 7 并锁第 2 批首行，用于观察第 1 批已提交的进度
    sqlx::query("UPDATE growth_level_recalc_run SET batch_size = 7 WHERE id = $1")
        .bind(run_id)
        .execute(&env.pool)
        .await
        .unwrap();
    release_worker_lock(&mut holder).await;
    holder.close().await.unwrap();

    let user_ids: Vec<i64> =
        sqlx::query_scalar("SELECT user_id FROM growth_account ORDER BY user_id ASC")
            .fetch_all(&env.pool)
            .await
            .unwrap();
    let seventh_user = user_ids[6];
    let eighth_user = user_ids[7];
    let mut blocker_tx = env.pool.begin().await.unwrap();
    sqlx::query("SELECT user_id FROM growth_account WHERE user_id = $1 FOR UPDATE")
        .bind(eighth_user)
        .execute(&mut *blocker_tx)
        .await
        .unwrap();

    // retry 触发 worker 执行（持锁期间批次 2 阻塞，但批次 1 已提交并记进度）
    let (st, retried) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/growth-level-recalc/{run_id}/retry"),
        MKT_CONFIG,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{retried}");

    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let r = get_run(&env, run_id).await;
        if r["processed_count"].as_i64().unwrap_or(0) >= 7 {
            assert_eq!(
                r["processed_count"], 7,
                "批次 2 首行被锁，进度应停在第 1 批: {r}"
            );
            assert_eq!(
                r["last_user_id"], seventh_user,
                "游标 last_user_id 指向已提交末行: {r}"
            );
            assert_eq!(r["batch_count"], 1, "已提交 1 个批次: {r}");
            assert_eq!(r["status"], "running");
            break;
        }
        assert!(Instant::now() < deadline, "未观察到第 1 批进度落库");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let after_b1_level: i64 =
        sqlx::query_scalar("SELECT level_id FROM growth_account WHERE balance = 600")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(after_b1_level, 1, "第 1 批账户已提交重算结果");

    blocker_tx.rollback().await.unwrap();
    let done = wait_run_terminal(&env, run_id).await;
    assert_eq!(done["status"], "succeeded", "{done}");
    assert_eq!(
        done["batch_count"], 4,
        "25 个账户按 batch_size=7 应分 4 批: {done}"
    );
    assert_eq!(done["processed_count"], 25);
    assert_eq!(
        done["processed_count"].as_i64().unwrap(),
        done["changed_count"].as_i64().unwrap() + done["unchanged_count"].as_i64().unwrap()
    );
    assert_eq!(done["failed_count"], 0);
    assert!(done["last_error"].is_null());
    assert!(done["finished_at"].is_string());
    assert_no_user_details(&done);
    assert_all_accounts_consistent(&env).await;

    // 幂等验证 1：对已 succeeded 运行 retry 幂等返回成功且不重新执行
    let (st, ok_retry) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/growth-level-recalc/{run_id}/retry"),
        MKT_CONFIG,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{ok_retry}");
    assert_eq!(
        ok_retry["status"], "succeeded",
        "已成功运行 retry 幂等返回原成功结果"
    );
    assert_eq!(ok_retry["changed_count"], done["changed_count"]);

    // 幂等验证 2：新插入一次全量重入运行扫描已正确账户 → changed_count=0，version/余额/流水不变
    let before_versions: Vec<(i64, i32, i32)> =
        sqlx::query_as("SELECT user_id, version, balance FROM growth_account ORDER BY user_id ASC")
            .fetch_all(&env.pool)
            .await
            .unwrap();
    let ledger_cnt_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM growth_ledger")
        .fetch_one(&env.pool)
        .await
        .unwrap();

    let manual_run: i64 = sqlx::query_scalar(
        "INSERT INTO growth_level_recalc_run (status, trigger_level_id, trigger_action, changed_fields, requested_by, batch_size) \
         VALUES ('pending', 2, 'level.update', '[\"threshold\"]'::jsonb, $1, 7) RETURNING id",
    )
    .bind(MKT_OPS)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let (st, _) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/growth-level-recalc/{manual_run}/retry"),
        MKT_CONFIG,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let manual_done = wait_run_terminal(&env, manual_run).await;
    assert_eq!(manual_done["status"], "succeeded", "{manual_done}");
    assert_eq!(manual_done["processed_count"], 25);
    assert_eq!(
        manual_done["changed_count"], 0,
        "已正确的账户不应重复变更 level_id: {manual_done}"
    );
    assert_eq!(manual_done["unchanged_count"], 25);

    let after_versions: Vec<(i64, i32, i32)> =
        sqlx::query_as("SELECT user_id, version, balance FROM growth_account ORDER BY user_id ASC")
            .fetch_all(&env.pool)
            .await
            .unwrap();
    assert_eq!(
        before_versions, after_versions,
        "幂等重算不改 balance、不空增 version"
    );
    let ledger_cnt_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM growth_ledger")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(
        ledger_cnt_before, ledger_cnt_after,
        "幂等重算不写成长值流水"
    );

    env.cleanup().await;
}

// -------------------------------------------------------------------------
// 4. 并发触发：仅一个活动任务 / worker 互斥锁 / 合并触发后按最终阈值一致
// -------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
async fn g07_concurrent_triggers_single_active_and_worker_lock() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let levels = load_levels_tuple(&env).await;
    for i in 1..=30_i64 {
        let balance = (i * 37) as i32;
        let (lid, _, lval) = expected_level(&levels, balance);
        let lname: String = levels.iter().find(|l| l.0 == lid).unwrap().1.clone();
        seed_user_at(&env, 400 + i, balance, lid, lval, &lname).await;
    }

    // 12 路并发保存不同合法阈值（均在 600..710 区间，与现有阈值不冲突）
    let mut handles = Vec::new();
    for i in 0..12_i32 {
        let token = env.auth_token(MKT_OPS, MKT_CONFIG).await;
        handles.push(spawn_with_token(
            env.router.clone(),
            Some(token),
            false,
            Method::PATCH,
            "/admin/marketing/levels/2".to_string(),
            Some(json!({ "threshold": 600 + i * 10 })),
        ));
    }
    for h in handles {
        let (st, body) = h.await.unwrap();
        assert_eq!(
            st,
            StatusCode::OK,
            "并发保存等级阈值应全部成功（合并重算而非丢配置）: {body}"
        );
    }

    // 等待全部活动运行结束
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let active: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM growth_level_recalc_run WHERE status IN ('pending', 'running')",
        )
        .fetch_one(&env.pool)
        .await
        .unwrap();
        if active == 0 {
            break;
        }
        assert!(Instant::now() < deadline, "并发重算未在期限内收敛");
        tokio::time::sleep(Duration::from_millis(30)).await;
    }

    let failed_runs: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM growth_level_recalc_run WHERE status = 'failed'")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(failed_runs, 0, "正常并发触发不应产生失败运行");
    assert_all_accounts_consistent(&env).await;

    // worker 互斥：测试持有 worker 会话级 advisory 锁时，任何保存触发的后台 worker 都无法并发执行
    let mut holder = env.pool.acquire().await.unwrap();
    acquire_worker_lock(&mut holder).await;
    let (st, _) = mkt_req(
        &env,
        Method::PATCH,
        "/admin/marketing/levels/3",
        MKT_CONFIG,
        Some(json!({ "threshold": 2100 })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    tokio::time::sleep(Duration::from_millis(120)).await;
    let running_or_pending_cnt: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM growth_level_recalc_run WHERE status IN ('pending', 'running')",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(running_or_pending_cnt, 1, "同一时刻最多 1 个活动运行记录");
    let active_view = run_items(&env).await.into_iter().next().unwrap();
    assert_eq!(
        active_view["processed_count"], 0,
        "worker 锁被占用时后台任务不得绕过锁执行"
    );
    release_worker_lock(&mut holder).await;
    holder.close().await.unwrap();

    // 释放锁后通过 retry 驱动重入执行并收敛
    let run_id = active_view["id"].as_i64().unwrap();
    let (st, _) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/growth-level-recalc/{run_id}/retry"),
        MKT_CONFIG,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let done = wait_run_terminal(&env, run_id).await;
    assert_eq!(done["status"], "succeeded", "{done}");
    assert_all_accounts_consistent(&env).await;

    // 直接 SQL 部分唯一索引验证：最多一条活动记录
    let dup = sqlx::query(
        "INSERT INTO growth_level_recalc_run (status, trigger_level_id, trigger_action, changed_fields) \
         VALUES ('pending', 2, 'level.update', '[]'::jsonb)",
    )
    .execute(&env.pool)
    .await;
    assert!(dup.is_ok(), "此时无活动运行，手工插入 pending 应成功");
    let dup2 = sqlx::query(
        "INSERT INTO growth_level_recalc_run (status, trigger_level_id, trigger_action, changed_fields) \
         VALUES ('running', 2, 'level.update', '[]'::jsonb)",
    )
    .execute(&env.pool)
    .await;
    let err = dup2.expect_err("部分唯一索引必须阻止第二条活动运行记录");
    assert_eq!(
        err.as_database_error().and_then(|d| d.code()).as_deref(),
        Some("23505")
    );
    sqlx::query("DELETE FROM growth_level_recalc_run WHERE status IN ('pending','running')")
        .execute(&env.pool)
        .await
        .unwrap();

    env.cleanup().await;
}

// -------------------------------------------------------------------------
// 5. 失败可重入 + 全等级停用回退一致 + 迁移 up/down/up 可逆
// -------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn g07_failure_retry_reentrant_and_migration_reversible() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();

    // 先验证迁移 down → up 可逆（新表删除不影响 member_level，再 up 恢复约束与索引）
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    let down_sql = std::fs::read_to_string(dir.join(format!("{MIGRATION_NAME}.down.sql")))
        .expect("down migration file");
    let up_sql = std::fs::read_to_string(dir.join(format!("{MIGRATION_NAME}.up.sql")))
        .expect("up migration file");
    sqlx::raw_sql(&down_sql).execute(&env.pool).await.unwrap();
    let exists_after_down: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM information_schema.tables WHERE table_schema = $1 AND table_name = 'growth_level_recalc_run')",
    )
    .bind(&env.schema)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(
        !exists_after_down,
        "down 迁移应删除 growth_level_recalc_run"
    );
    sqlx::raw_sql(&up_sql).execute(&env.pool).await.unwrap();
    let exists_after_up: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM information_schema.tables WHERE table_schema = $1 AND table_name = 'growth_level_recalc_run')",
    )
    .bind(&env.schema)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(exists_after_up, "up 迁移应重建 growth_level_recalc_run");

    // 准备 20 个用户（余额 600..790 均在银卡区间；调银卡阈值为 1500 后均降普通会员）
    let levels = load_levels_tuple(&env).await;
    for i in 1..=20_i64 {
        let balance = 600 + (i as i32 - 1) * 10;
        let (lid, _, lval) = expected_level(&levels, balance);
        let lname: String = levels.iter().find(|l| l.0 == lid).unwrap().1.clone();
        seed_user_at(&env, 600 + i, balance, lid, lval, &lname).await;
    }

    // 持 worker 锁设置 batch_size=4 并注入“第 6 个用户更新时报错”触发器（P0001 快速失败）
    let mut holder = env.pool.acquire().await.unwrap();
    acquire_worker_lock(&mut holder).await;
    let (st, _) = mkt_req(
        &env,
        Method::PATCH,
        "/admin/marketing/levels/2",
        MKT_CONFIG,
        Some(json!({ "threshold": 1500 })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let run_id = latest_run_id(&env).await;
    sqlx::query("UPDATE growth_level_recalc_run SET batch_size = 4 WHERE id = $1")
        .bind(run_id)
        .execute(&env.pool)
        .await
        .unwrap();

    let sixth_user: i64 = sqlx::query_scalar(
        "SELECT user_id FROM growth_account ORDER BY user_id ASC OFFSET 5 LIMIT 1",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE OR REPLACE FUNCTION test_fail_g07_recalc() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN RAISE EXCEPTION 'injected level recalc failure'; END; $$",
    )
    .execute(&env.pool)
    .await
    .unwrap();
    sqlx::query(&format!(
        "CREATE TRIGGER trg_test_fail_g07 BEFORE UPDATE ON growth_account \
         FOR EACH ROW WHEN (NEW.user_id = {sixth_user} AND OLD.level_id <> NEW.level_id) \
         EXECUTE FUNCTION test_fail_g07_recalc()"
    ))
    .execute(&env.pool)
    .await
    .unwrap();

    release_worker_lock(&mut holder).await;
    holder.close().await.unwrap();

    // retry 驱动执行 → 第 1 批 4 个账户成功提交，第 2 批触发器报错 → failed
    let (st, _) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/growth-level-recalc/{run_id}/retry"),
        MKT_CONFIG,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let failed = wait_run_terminal(&env, run_id).await;
    assert_eq!(
        failed["status"], "failed",
        "注入失败应落 failed 状态: {failed}"
    );
    assert_eq!(
        failed["processed_count"], 4,
        "已成功批次游标不回退: {failed}"
    );
    assert_eq!(failed["batch_count"], 1);
    assert_eq!(
        failed["failed_count"], 16,
        "failed_count 记未成功处理的账户数: {failed}"
    );
    assert!(failed["last_error"].as_str().unwrap().len() <= 200);
    assert_no_user_details(&failed);

    let failed_audit: Vec<(i16, Option<String>, serde_json::Value)> = sqlx::query_as(
        "SELECT result, error_code, after_json FROM operation_log \
         WHERE module = 'marketing' AND action = 'level.recalc_finish' AND result = 0",
    )
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(failed_audit.len(), 1, "失败运行应落 result=0 审计日志");
    assert_no_user_details(&failed_audit[0].2);

    // 移除故障触发器后重入（retry）：从失败状态重跑成功，且不重复扣/写
    sqlx::query("DROP TRIGGER trg_test_fail_g07 ON growth_account")
        .execute(&env.pool)
        .await
        .unwrap();
    sqlx::query("DROP FUNCTION test_fail_g07_recalc()")
        .execute(&env.pool)
        .await
        .unwrap();

    let (st, _) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/growth-level-recalc/{run_id}/retry"),
        MKT_CONFIG,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let recovered = wait_run_terminal(&env, run_id).await;
    assert_eq!(
        recovered["status"], "succeeded",
        "重入后应成功: {recovered}"
    );
    assert_eq!(recovered["processed_count"], 20);
    assert_eq!(recovered["failed_count"], 0);
    assert!(recovered["retry_count"].as_i64().unwrap() >= 2);
    // 不重复写：首轮已改的 4 个账户本趟 unchanged，只改写剩余 16 个；全部 version 仍为 1
    assert_eq!(
        recovered["changed_count"], 16,
        "首轮已改 4 个账户不得重复改写: {recovered}"
    );
    assert_eq!(recovered["unchanged_count"], 4, "{recovered}");
    let versions: Vec<i32> =
        sqlx::query_scalar("SELECT version FROM growth_account ORDER BY version DESC")
            .fetch_all(&env.pool)
            .await
            .unwrap();
    assert!(
        versions.iter().all(|v| *v == 1),
        "每个账户等级只被实际改写一次，version 均为 1: {versions:?}"
    );
    assert_all_accounts_consistent(&env).await;

    // 边界一致性：全部等级停用时，重算结果与支付入账 change_growth 回退等级一致
    for lid in [1_i64, 3, 4] {
        let (st, _) = mkt_req(
            &env,
            Method::PATCH,
            &format!("/admin/marketing/levels/{lid}"),
            MKT_CONFIG,
            Some(json!({ "status": "disabled" })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let r = wait_run_terminal(&env, latest_run_id(&env).await).await;
        assert_eq!(r["status"], "succeeded", "{r}");
    }
    let (st, _) = mkt_req(
        &env,
        Method::PATCH,
        "/admin/marketing/levels/2",
        MKT_CONFIG,
        Some(json!({ "status": "disabled" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let r = wait_run_terminal(&env, latest_run_id(&env).await).await;
    assert_eq!(r["status"], "succeeded", "{r}");
    let any_uid: i64 =
        sqlx::query_scalar("SELECT user_id FROM growth_account ORDER BY user_id LIMIT 1")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    let (st, body) = internal_req(
        &env,
        "/internal/marketing/paid",
        json!({
            "idempotency_key": "paid:G07ALLDISABLED",
            "order_no": "G07ALLDISABLED",
            "user_id": any_uid,
            "pay_amount": 20000
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_all_accounts_consistent(&env).await;

    env.cleanup().await;
}

// -------------------------------------------------------------------------
// 6. 与支付成功入账、退款回退并发：不丢成长值、不重复流水、不互踩等级
// -------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
async fn g07_paid_refund_concurrent_no_interference() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();

    // 20 个用户通过真实支付入账建立成长值（每人付 100 元 → 100 成长值，普通会员）
    let mut user_ids = Vec::new();
    let mut base_orders = Vec::new();
    for i in 1..=20_i64 {
        let (_token, uid) =
            mp_login_user(&env, &format!("g07-conc-{i}"), &format!("13910076{i:03}")).await;
        let order_no = format!("G07BASE{i:03}");
        let (st, body) = internal_req(
            &env,
            "/internal/marketing/paid",
            json!({
                "idempotency_key": format!("paid:{order_no}"),
                "order_no": order_no,
                "user_id": uid,
                "pay_amount": 10000
            }),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "{body}");
        user_ids.push(uid);
        base_orders.push(order_no);
    }

    // 后台小批次重算与 8 路支付入账 + 8 路退款回退并发执行，同时穿插阈值调整
    let mut holder = env.pool.acquire().await.unwrap();
    acquire_worker_lock(&mut holder).await;
    let (st, _) = mkt_req(
        &env,
        Method::PATCH,
        "/admin/marketing/levels/2",
        MKT_CONFIG,
        Some(json!({ "threshold": 150 })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let run_id = latest_run_id(&env).await;
    sqlx::query("UPDATE growth_level_recalc_run SET batch_size = 2 WHERE id = $1")
        .bind(run_id)
        .execute(&env.pool)
        .await
        .unwrap();
    release_worker_lock(&mut holder).await;
    holder.close().await.unwrap();

    let (st, _) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/growth-level-recalc/{run_id}/retry"),
        MKT_CONFIG,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    // 16 路真实 HTTP 并发：8 路支付入账（+250 成长值）+ 8 路部分退款（-20 成长值）
    let mut handles = Vec::new();
    for i in 0..8_i64 {
        let uid = user_ids[i as usize];
        let order_no = format!("G07P{i:03}");
        handles.push(spawn_with_token(
            env.router.clone(),
            Some(SERVICE_TOKEN.to_string()),
            true,
            Method::POST,
            "/internal/marketing/paid".to_string(),
            Some(json!({
                "idempotency_key": format!("paid:{order_no}"),
                "order_no": order_no,
                "user_id": uid,
                "pay_amount": 25000
            })),
        ));
        let base_order = base_orders[i as usize].clone();
        let refund_no = format!("G07R{i:03}");
        handles.push(spawn_with_token(
            env.router.clone(),
            Some(SERVICE_TOKEN.to_string()),
            true,
            Method::POST,
            "/internal/marketing/refund".to_string(),
            Some(json!({
                "idempotency_key": format!("refund:{refund_no}"),
                "order_no": base_order,
                "refund_no": refund_no,
                "user_id": uid,
                "amount": 2000,
                "pay_amount": 10000
            })),
        ));
    }
    // 同时后台再触发一次阈值变更（220）
    let patch_token = env.auth_token(MKT_OPS, MKT_CONFIG).await;
    handles.push(spawn_with_token(
        env.router.clone(),
        Some(patch_token),
        false,
        Method::PATCH,
        "/admin/marketing/levels/2".to_string(),
        Some(json!({ "threshold": 220 })),
    ));

    for h in handles {
        let (st, body) = h.await.unwrap();
        assert_eq!(
            st,
            StatusCode::OK,
            "并发入账/退款/阈值保存应全部成功: {body}"
        );
    }

    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let active: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM growth_level_recalc_run WHERE status IN ('pending', 'running')",
        )
        .fetch_one(&env.pool)
        .await
        .unwrap();
        if active == 0 {
            break;
        }
        assert!(Instant::now() < deadline, "并发下重算运行未收敛");
        tokio::time::sleep(Duration::from_millis(30)).await;
    }

    // 账实守恒：每个用户 balance == SUM(growth_ledger.change_value)，无重算写入的非流水来源
    let mismatched: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM growth_account g \
         WHERE g.balance <> (SELECT COALESCE(SUM(change_value), 0)::int FROM growth_ledger l WHERE l.user_id = g.user_id)",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        mismatched, 0,
        "重算与支付/退款并发后成长值余额必须与只追加流水之和一致"
    );

    let non_biz_rows: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM growth_ledger WHERE source NOT IN ('order', 'refund') OR (idempotency_key NOT LIKE 'growth:%' AND idempotency_key NOT LIKE 'growth_refund:%')",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(non_biz_rows, 0, "重算不得写入任何成长值流水");

    assert_all_accounts_consistent(&env).await;
    env.cleanup().await;
}
