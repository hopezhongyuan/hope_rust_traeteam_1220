//! 04 分销员模块集成测试：逐条映射 D-N-01..17 / D-E-01..20，覆盖幂等、并发、
//! 退款冲正与待抵扣、T+7 结算、提现审核/打款/失败、权限、令牌隔离、数据库约束与迁移可逆。

mod common;

use std::sync::atomic::{AtomicU64, Ordering};

use axum::http::{Method, StatusCode};
use chrono::{DateTime, TimeZone, Utc};
use serde_json::{json, Value};
use sqlx::FromRow;

use common::*;
use shop_domain::distribution::withdrawable_amount;
use shop_domain::order::{
    CommissionGateway, CommissionReversalRequest, CommissionSnapshotRequest, DistributorResolver,
};
use shop_infra::distribution::{DistributionCommissionGateway, SqlDistributorResolver};

const DIST_READ: &str = "distribution:read";
const DIST_CONFIG: &str = "distribution:config";
const DIST_MANAGE: &str = "distribution:manage";
const DIST_WITHDRAW: &str = "distribution:withdraw";
const DIST_ALL: &str =
    "distribution:read,distribution:config,distribution:manage,distribution:withdraw";
const DIST_OPERATOR: i64 = 400;

static USER_SEQ: AtomicU64 = AtomicU64::new(1);

fn uniq(prefix: &str) -> String {
    format!("{prefix}{}", USER_SEQ.fetch_add(1, Ordering::SeqCst))
}

async fn new_mp_user(env: &TestEnv, tag: &str) -> (String, i64) {
    let seq = USER_SEQ.fetch_add(1, Ordering::SeqCst);
    let phone = format!("13{:09}", (seq + 100_000_000) % 1_000_000_000);
    let openid = format!("openid-{tag}-{}-{seq}", unique_nonce());
    mp_login_user(env, &openid, &phone).await
}

async fn dist_request(
    env: &TestEnv,
    method: Method,
    uri: &str,
    permissions: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    request(env, method, uri, Some((DIST_OPERATOR, permissions)), body).await
}

async fn seed_distributor(env: &TestEnv, user_id: i64, status: &str) -> (i64, String) {
    let code: String =
        sqlx::query_scalar("SELECT 'D' || lpad(nextval('dist_code_seq')::text, 6, '0')")
            .fetch_one(&env.pool)
            .await
            .expect("next dist code");
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO distributor (user_id, dist_code, status, bound_at, created_at, updated_at) \
         VALUES ($1, $2, $3, now(), now(), now()) RETURNING id",
    )
    .bind(user_id)
    .bind(&code)
    .bind(status)
    .fetch_one(&env.pool)
    .await
    .expect("insert distributor");
    (id, code)
}

async fn new_distributor(env: &TestEnv, tag: &str) -> (String, i64, i64, String) {
    let (token, user_id) = new_mp_user(env, tag).await;
    let (dist_id, code) = seed_distributor(env, user_id, "active").await;
    (token, user_id, dist_id, code)
}

async fn set_distributor_counters(
    env: &TestEnv,
    dist_id: i64,
    total: i32,
    settled: i32,
    frozen: i32,
    withdrawn: i32,
) {
    sqlx::query(
        "UPDATE distributor SET total_commission = $2, settled_commission = $3, \
                frozen_amount = $4, withdrawn_amount = $5 WHERE id = $1",
    )
    .bind(dist_id)
    .bind(total)
    .bind(settled)
    .bind(frozen)
    .bind(withdrawn)
    .execute(&env.pool)
    .await
    .expect("set distributor counters");
}

async fn create_product_with_rule(env: &TestEnv, name: &str, l1: i32, l2: i32) -> i64 {
    let sku = uniq("SKU-");
    let (product_id, _skus) = create_inventory_product(env, name, None, &[&sku]).await;
    if l1 > 0 || l2 > 0 {
        let (status, body) = dist_request(
            env,
            Method::PUT,
            &format!("/admin/distribution/rules/{product_id}"),
            DIST_CONFIG,
            Some(json!({ "level1_bps": l1, "level2_bps": l2 })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "save rule failed: {body}");
    }
    product_id
}

async fn snapshot(
    env: &TestEnv,
    order_no: &str,
    buyer_user_id: i64,
    pay_amount: i32,
    distributor_id: Option<i64>,
    product_id: Option<i64>,
) -> (StatusCode, Value) {
    internal_request(
        env,
        Method::POST,
        "/internal/commission/snapshot",
        Some(SERVICE_TOKEN),
        Some(json!({
            "idempotency_key": format!("snapshot:{order_no}"),
            "order_no": order_no,
            "user_id": buyer_user_id,
            "pay_amount": pay_amount,
            "distributor_id": distributor_id,
            "product_id": product_id,
        })),
    )
    .await
}

async fn snapshot_ok(
    env: &TestEnv,
    order_no: &str,
    buyer_user_id: i64,
    pay_amount: i32,
    distributor_id: Option<i64>,
    product_id: Option<i64>,
) -> Value {
    let (status, body) = snapshot(
        env,
        order_no,
        buyer_user_id,
        pay_amount,
        distributor_id,
        product_id,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "snapshot failed: {body}");
    body
}

async fn reverse(
    env: &TestEnv,
    order_no: &str,
    refund_no: &str,
    refund_amount: i32,
    pay_amount: i32,
) -> (StatusCode, Value) {
    internal_request(
        env,
        Method::POST,
        "/internal/commission/reversal",
        Some(SERVICE_TOKEN),
        Some(json!({
            "idempotency_key": format!("refund:{refund_no}"),
            "order_no": order_no,
            "after_sale_no": Value::Null,
            "refund_no": refund_no,
            "refund_amount": refund_amount,
            "pay_amount": pay_amount,
            "refunded_at": Utc::now().to_rfc3339(),
        })),
    )
    .await
}

async fn reverse_ok(
    env: &TestEnv,
    order_no: &str,
    refund_no: &str,
    refund_amount: i32,
    pay_amount: i32,
) {
    let (status, body) = reverse(env, order_no, refund_no, refund_amount, pay_amount).await;
    assert_eq!(status, StatusCode::OK, "reversal failed: {body}");
}

async fn insert_completed_order(
    env: &TestEnv,
    order_no: &str,
    user_id: i64,
    pay_amount: i32,
    completed_at: DateTime<Utc>,
) {
    sqlx::query(
        "INSERT INTO orders \
         (order_no, user_id, status, item_amount, member_discount_amount, coupon_discount_amount, \
          discount_amount, shipping_fee, pay_amount, create_idempotency_key, completed_at, created_at, updated_at) \
         VALUES ($1, $2, 'completed', $3, 0, 0, 0, 0, $3, $4, $5, $5, $5)",
    )
    .bind(order_no)
    .bind(user_id)
    .bind(pay_amount)
    .bind(format!("create:{order_no}"))
    .bind(completed_at)
    .execute(&env.pool)
    .await
    .expect("insert completed order");
}

#[derive(Debug, Clone, FromRow)]
struct LedgerCheck {
    level: i16,
    rate_bps: i32,
    amount: i32,
    status: String,
    reversed_amount: i32,
    pending_offset: i32,
    offset_amount: i32,
    settled_at: Option<DateTime<Utc>>,
    idempotency_key: String,
}

async fn ledger_rows(env: &TestEnv, order_no: &str) -> Vec<LedgerCheck> {
    sqlx::query_as::<_, LedgerCheck>(
        "SELECT level, rate_bps, amount, status, reversed_amount, pending_offset, \
                offset_amount, settled_at, idempotency_key \
         FROM commission_ledger WHERE order_no = $1 ORDER BY level",
    )
    .bind(order_no)
    .fetch_all(&env.pool)
    .await
    .expect("load ledger rows")
}

async fn balance_cents(env: &TestEnv, user_id: i64) -> i64 {
    sqlx::query_scalar::<_, Option<i64>>(
        "SELECT balance_cents FROM balance_account WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_optional(&env.pool)
    .await
    .expect("query balance")
    .flatten()
    .unwrap_or(0)
}

#[derive(Debug, Clone, FromRow)]
struct CounterCheck {
    total_commission: i32,
    settled_commission: i32,
    withdrawn_amount: i32,
    frozen_amount: i32,
}

async fn counters(env: &TestEnv, dist_id: i64) -> CounterCheck {
    sqlx::query_as::<_, CounterCheck>(
        "SELECT total_commission, settled_commission, withdrawn_amount, frozen_amount \
         FROM distributor WHERE id = $1",
    )
    .bind(dist_id)
    .fetch_one(&env.pool)
    .await
    .expect("query distributor counters")
}

#[derive(Debug, Clone, FromRow)]
struct OpLogCheck {
    result: i16,
    error_code: Option<String>,
}

async fn op_logs(env: &TestEnv, action: &str) -> Vec<OpLogCheck> {
    sqlx::query_as::<_, OpLogCheck>(
        "SELECT result, error_code FROM operation_log \
         WHERE module = 'distribution' AND action = $1 ORDER BY id",
    )
    .bind(action)
    .fetch_all(&env.pool)
    .await
    .expect("query operation_log")
}

async fn withdraw_log_actions(env: &TestEnv, withdraw_id: i64) -> Vec<String> {
    sqlx::query_scalar("SELECT action FROM withdraw_log WHERE withdraw_id = $1 ORDER BY id")
        .bind(withdraw_id)
        .fetch_all(&env.pool)
        .await
        .expect("query withdraw_log")
}

struct TwoLevelFixture {
    buyer_token: String,
    buyer_user: i64,
    l1_token: String,
    l1_user: i64,
    l1_dist: i64,
    l2_token: String,
    l2_user: i64,
    l2_dist: i64,
    product_id: i64,
    order_no: String,
}

async fn setup_two_level(
    env: &TestEnv,
    l1_bps: i32,
    l2_bps: i32,
    pay_amount: i32,
) -> TwoLevelFixture {
    let (l2_token, l2_user, l2_dist, l2_code) = new_distributor(env, "l2").await;
    let (l1_token, l1_user, l1_dist, _l1_code) = new_distributor(env, "l1").await;
    let (status, body) = mp_authed(
        env,
        Method::POST,
        "/mp/distribution/bind",
        &l1_token,
        Some(json!({ "dist": l2_code })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "bind l1 to l2 failed: {body}");
    let (buyer_token, buyer_user) = new_mp_user(env, "buyer").await;
    let product_id = create_product_with_rule(env, &uniq("分销商品"), l1_bps, l2_bps).await;
    let order_no = format!("HP20261219{:08}", USER_SEQ.fetch_add(1, Ordering::SeqCst));
    let _ = snapshot_ok(
        env,
        &order_no,
        buyer_user,
        pay_amount,
        Some(l1_dist),
        Some(product_id),
    )
    .await;
    TwoLevelFixture {
        buyer_token,
        buyer_user,
        l1_token,
        l1_user,
        l1_dist,
        l2_token,
        l2_user,
        l2_dist,
        product_id,
        order_no,
    }
}

async fn setup_one_level(env: &TestEnv, l1_bps: i32, pay_amount: i32) -> TwoLevelFixture {
    let (l1_token, l1_user, l1_dist, _code) = new_distributor(env, "l1").await;
    let (buyer_token, buyer_user) = new_mp_user(env, "buyer").await;
    let product_id = create_product_with_rule(env, &uniq("分销商品"), l1_bps, 0).await;
    let order_no = format!("HP20261219{:08}", USER_SEQ.fetch_add(1, Ordering::SeqCst));
    let _ = snapshot_ok(
        env,
        &order_no,
        buyer_user,
        pay_amount,
        Some(l1_dist),
        Some(product_id),
    )
    .await;
    TwoLevelFixture {
        buyer_token,
        buyer_user,
        l1_token,
        l1_user,
        l1_dist,
        l2_token: String::new(),
        l2_user: 0,
        l2_dist: 0,
        product_id,
        order_no,
    }
}

fn completed_1201() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 1, 2, 0, 0).unwrap()
}

fn settle_1208_0200() -> DateTime<Utc> {
    // 2026-12-08 02:00 Asia/Shanghai = 2026-12-07 18:00 UTC
    Utc.with_ymd_and_hms(2026, 12, 7, 18, 0, 0).unwrap()
}

async fn settle_fixture(env: &TestEnv, fixture: &TwoLevelFixture, pay_amount: i32) {
    insert_completed_order(
        env,
        &fixture.order_no,
        fixture.buyer_user,
        pay_amount,
        completed_1201(),
    )
    .await;
    let result = env
        .distribution
        .run_settlement(settle_1208_0200())
        .await
        .expect("run settlement");
    assert!(result.failed == 0, "settlement failed: {result:?}");
}

// ======================= 佣金配置 =======================

#[tokio::test]
async fn dist_n_05_rule_save_and_list() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let product_id = create_product_with_rule(&env, "比例配置商品", 1000, 500).await;
    let (status, list) = dist_request(
        &env,
        Method::GET,
        "/admin/distribution/rules?keyword=比例配置商品",
        DIST_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], 1, "{list}");
    let item = &list["items"][0];
    assert_eq!(item["product_id"], product_id);
    assert_eq!(item["level1_bps"], 1000);
    assert_eq!(item["level2_bps"], 500);
    assert_eq!(item["configured"], true);
    let logs = op_logs(&env, "distribution.rule_update").await;
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0].result, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_e_01_rule_sum_exceeds_rejected() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let sku = uniq("SKU-");
    let (product_id, _) = create_inventory_product(&env, "超限商品", None, &[&sku]).await;
    let (status, body) = dist_request(
        &env,
        Method::PUT,
        &format!("/admin/distribution/rules/{product_id}"),
        DIST_CONFIG,
        Some(json!({ "level1_bps": 6000, "level2_bps": 5000 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "RATE_SUM_EXCEEDS");
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM product_commission_rule WHERE product_id = $1")
            .bind(product_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(count, 0, "超限配置不得保存");
    assert!(op_logs(&env, "distribution.rule_update").await.is_empty());
    env.cleanup().await;
}

#[tokio::test]
async fn dist_e_19_rule_sum_exceeds_isolated_per_product() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let product_a = create_product_with_rule(&env, "商品A", 0, 0).await;
    let product_b = create_product_with_rule(&env, "商品B", 1000, 500).await;
    let (status, body) = dist_request(
        &env,
        Method::PUT,
        &format!("/admin/distribution/rules/{product_a}"),
        DIST_CONFIG,
        Some(json!({ "level1_bps": 9000, "level2_bps": 2000 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "RATE_SUM_EXCEEDS");
    let rule_a: Option<(i32, i32)> = sqlx::query_as(
        "SELECT level1_bps, level2_bps FROM product_commission_rule WHERE product_id = $1",
    )
    .bind(product_a)
    .fetch_optional(&env.pool)
    .await
    .unwrap();
    assert!(rule_a.is_none(), "A 商品不保存");
    let rule_b: (i32, i32) = sqlx::query_as(
        "SELECT level1_bps, level2_bps FROM product_commission_rule WHERE product_id = $1",
    )
    .bind(product_b)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(rule_b, (1000, 500), "B 商品配置不受影响");
    env.cleanup().await;
}

#[tokio::test]
async fn dist_n_11_category_batch_rules_updates_all_and_single_log() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category_id: i64 = sqlx::query_scalar(
        "INSERT INTO category (parent_id, level, name, status, sort_no, created_by, updated_by) \
         VALUES (NULL, 1, '批量分类', 1, 100, 1, 1) RETURNING id",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    for index in 0..42 {
        sqlx::query(
            "INSERT INTO product (name, category_id, status, created_by, updated_by) \
             VALUES ($1, $2, 'on_sale', 1, 1)",
        )
        .bind(format!("批量商品{index}"))
        .bind(category_id)
        .execute(&env.pool)
        .await
        .unwrap();
    }
    let (status, body) = dist_request(
        &env,
        Method::POST,
        "/admin/distribution/rules/batch-by-category",
        DIST_CONFIG,
        Some(json!({
            "category_id": category_id,
            "level1_bps": 800,
            "level2_bps": 400,
            "confirm": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["updated_count"], 42);
    assert_eq!(body["level1_bps"], 800);
    assert_eq!(body["level2_bps"], 400);
    let rule_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM product_commission_rule r JOIN product p ON p.id = r.product_id \
         WHERE p.category_id = $1 AND r.level1_bps = 800 AND r.level2_bps = 400",
    )
    .bind(category_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(rule_count, 42);
    let logs = op_logs(&env, "distribution.rule_batch_update").await;
    assert_eq!(logs.len(), 1, "批量更新只写 1 条日志");
    assert_eq!(logs[0].result, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_cfg_batch_requires_confirm_and_validation() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category_id: i64 = sqlx::query_scalar(
        "INSERT INTO category (parent_id, level, name, status, sort_no, created_by, updated_by) \
         VALUES (NULL, 1, '确认分类', 1, 100, 1, 1) RETURNING id",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let (status, body) = dist_request(
        &env,
        Method::POST,
        "/admin/distribution/rules/batch-by-category",
        DIST_CONFIG,
        Some(json!({ "category_id": category_id, "level1_bps": 800, "level2_bps": 400 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "CONFIRM_REQUIRED");
    let (status, body) = dist_request(
        &env,
        Method::POST,
        "/admin/distribution/rules/batch-by-category",
        DIST_CONFIG,
        Some(json!({
            "category_id": category_id,
            "level1_bps": 9000,
            "level2_bps": 2000,
            "confirm": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "RATE_SUM_EXCEEDS");
    let (status, body) = dist_request(
        &env,
        Method::POST,
        "/admin/distribution/rules/batch-by-category",
        DIST_CONFIG,
        Some(json!({
            "category_id": 999999,
            "level1_bps": 800,
            "level2_bps": 400,
            "confirm": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "CATEGORY_NOT_FOUND");
    env.cleanup().await;
}

#[tokio::test]
async fn dist_e_11_no_config_permission_forbidden_and_failed_log() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let sku = uniq("SKU-");
    let (product_id, _) = create_inventory_product(&env, "无权限商品", None, &[&sku]).await;
    let (status, body) = dist_request(
        &env,
        Method::PUT,
        &format!("/admin/distribution/rules/{product_id}"),
        DIST_READ,
        Some(json!({ "level1_bps": 1000, "level2_bps": 500 })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "FORBIDDEN");
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM product_commission_rule WHERE product_id = $1")
            .bind(product_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(count, 0, "无权限不得保存");
    let logs = op_logs(&env, "distribution.rule_update").await;
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0].result, 0);
    assert_eq!(logs[0].error_code.as_deref(), Some("FORBIDDEN"));
    env.cleanup().await;
}

#[tokio::test]
async fn dist_cfg_change_does_not_affect_paid_snapshot() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = setup_one_level(&env, 1000, 19800).await;
    // 修改规则为 800/400
    let (status, body) = dist_request(
        &env,
        Method::PUT,
        &format!("/admin/distribution/rules/{}", fixture.product_id),
        DIST_CONFIG,
        Some(json!({ "level1_bps": 800, "level2_bps": 400 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // 同订单重放仍返回首次快照
    let replay = snapshot_ok(
        &env,
        &fixture.order_no,
        fixture.buyer_user,
        19800,
        Some(fixture.l1_dist),
        Some(fixture.product_id),
    )
    .await;
    assert_eq!(replay["l1_bps"], 1000);
    assert_eq!(replay["l1_amount"], 1980);
    let ledgers = ledger_rows(&env, &fixture.order_no).await;
    assert_eq!(ledgers.len(), 1);
    assert_eq!(ledgers[0].rate_bps, 1000);
    assert_eq!(ledgers[0].amount, 1980);
    env.cleanup().await;
}

// ======================= 绑定与关系 =======================

#[tokio::test]
async fn dist_n_06_first_bind_creates_relation_log_and_distributor() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_p_token, _p_user, p_dist, p_code) = new_distributor(&env, "parent").await;
    let (token, user_id) = new_mp_user(&env, "child").await;
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &token,
        Some(json!({ "dist": p_code })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["bound"], true);
    assert_eq!(body["already_bound"], false);
    assert_eq!(body["depth"], 1);
    assert_eq!(body["parent"]["id"], p_dist);
    assert!(body["distributor"].is_null(), "仅绑定关系不自动成为分销员");
    let relation_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM distributor_relation WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(relation_count, 1);
    let log_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM bind_log WHERE user_id = $1 AND action = 'bind'")
            .bind(user_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(log_count, 1);
    let child_dist_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM distributor WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(child_dist_count, 0, "仅绑定关系不创建分销员记录");
    env.cleanup().await;
}

#[tokio::test]
async fn dist_e_04_repeated_same_link_idempotent_single_relation_log() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_p_token, _p_user, p_dist, p_code) = new_distributor(&env, "parent").await;
    let (token, user_id) = new_mp_user(&env, "child").await;
    for round in 0..3 {
        let (status, body) = mp_authed(
            &env,
            Method::POST,
            "/mp/distribution/bind",
            &token,
            Some(json!({ "dist": p_code })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        if round == 0 {
            assert_eq!(body["bound"], true);
        } else {
            assert_eq!(body["bound"], false);
            assert_eq!(body["already_bound"], true);
            assert_eq!(body["reason"], "already_bound");
        }
        assert_eq!(body["parent"]["id"], p_dist);
    }
    let relation_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM distributor_relation WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(relation_count, 1);
    let log_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bind_log WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(log_count, 1, "重复进入不重复写绑定日志");
    env.cleanup().await;
}

#[tokio::test]
async fn dist_e_03_already_bound_other_link_no_rebind() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_a_token, _a_user, a_dist, a_code) = new_distributor(&env, "a").await;
    let (_b_token, _b_user, _b_dist, b_code) = new_distributor(&env, "b").await;
    let (token, user_id) = new_mp_user(&env, "child").await;
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &token,
        Some(json!({ "dist": a_code })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &token,
        Some(json!({ "dist": b_code })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["bound"], false);
    assert_eq!(body["already_bound"], true);
    assert_eq!(body["reason"], "already_bound_to_other");
    assert_eq!(body["parent"]["id"], a_dist);
    let parent_id: i64 =
        sqlx::query_scalar("SELECT parent_id FROM distributor_relation WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(parent_id, a_dist, "不换绑，关系仍为 A");
    env.cleanup().await;
}

#[tokio::test]
async fn dist_e_14_cycle_bind_rejected_and_depth_limited() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_a_token, _a_user, a_dist, a_code) = new_distributor(&env, "a").await;
    let (b_token, _b_user, _b_dist, b_code) = new_distributor(&env, "b").await;
    let (c_token, c_user, _c_dist, c_code) = new_distributor(&env, "c").await;
    // A 为 B 上级
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &b_token,
        Some(json!({ "dist": a_code })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // B 为 C 上级
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &c_token,
        Some(json!({ "dist": b_code })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["depth"], 2);
    // C 访问 A 的链接 → 循环绑定拒绝
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &c_token,
        Some(json!({ "dist": a_code })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "CYCLE_BINDING");
    let c_parent: i64 =
        sqlx::query_scalar("SELECT parent_id FROM distributor_relation WHERE user_id = $1")
            .bind(c_user)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_ne!(c_parent, a_dist);
    // 新用户 D 访问 C 的链接 → 超过两级
    let (d_token, _d_user) = new_mp_user(&env, "d").await;
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &d_token,
        Some(json!({ "dist": c_code })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "DEPTH_EXCEEDED");
    env.cleanup().await;
}

#[tokio::test]
async fn dist_e_15_self_bind_rejected() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, user_id, _dist, code) = new_distributor(&env, "self").await;
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &token,
        Some(json!({ "dist": code })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "SELF_BIND");
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM distributor_relation WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(count, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_e_14_reverse_cycle_direct_and_indirect_downline_rejected() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (a_token, _a_user, a_dist, a_code) = new_distributor(&env, "rev-a").await;
    let (b_token, _b_user, _b_dist, b_code) = new_distributor(&env, "rev-b").await;
    let (c_token, _c_user, c_dist, c_code) = new_distributor(&env, "rev-c").await;
    // A 为 B 上级（B 直属下级）
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &b_token,
        Some(json!({ "dist": a_code })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // B 为 C 上级（C 为 A 的间接下级，depth=2）
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &c_token,
        Some(json!({ "dist": b_code })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["depth"], 2);
    // 上级 A 反向绑定直属下级 B → 400 CYCLE_BINDING，不写入关系与绑定日志
    for (target_code, tag) in [(b_code.as_str(), "直接下级"), (c_code.as_str(), "间接下级")]
    {
        let (status, body) = mp_authed(
            &env,
            Method::POST,
            "/mp/distribution/bind",
            &a_token,
            Some(json!({ "dist": target_code })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{tag}: {body}");
        assert_eq!(body["code"], "CYCLE_BINDING", "{tag}: {body}");
    }
    let a_rel_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM distributor_relation WHERE user_id = $1")
            .bind(_a_user)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(a_rel_count, 0, "反向绑定被拒后不生成环关系");
    let a_log_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM bind_log WHERE user_id = $1 AND action = 'bind'")
            .bind(_a_user)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(a_log_count, 0, "被拒绑定不写绑定日志");
    let b_parent: i64 =
        sqlx::query_scalar("SELECT parent_id FROM distributor_relation WHERE user_id = $1")
            .bind(_b_user)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(b_parent, a_dist, "原关系保持不变");
    let c_parent: i64 =
        sqlx::query_scalar("SELECT parent_id FROM distributor_relation WHERE user_id = $1")
            .bind(_c_user)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(c_parent, _b_dist, "原关系保持不变");
    // 正常绑定与层级上限不回归
    let (e_token, _e_user) = new_mp_user(&env, "rev-e").await;
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &e_token,
        Some(json!({ "dist": a_code })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["bound"], true);
    assert_eq!(body["depth"], 1);
    let (f_token, _f_user) = new_mp_user(&env, "rev-f").await;
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &f_token,
        Some(json!({ "dist": c_code })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "DEPTH_EXCEEDED");
    let _ = (a_dist, c_dist);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_bind_disabled_parent_and_invalid_dist_rejected() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, user_id) = new_mp_user(&env, "child").await;
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &token,
        Some(json!({ "dist": "bad-code" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "VALIDATION_ERROR");
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &token,
        Some(json!({ "dist": "D999999" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "DISTRIBUTOR_NOT_FOUND");
    let (_p_token, _p_user, _p_dist, p_code) = new_distributor(&env, "disabled").await;
    sqlx::query("UPDATE distributor SET status = 'disabled' WHERE dist_code = $1")
        .bind(&p_code)
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &token,
        Some(json!({ "dist": p_code })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "DISTRIBUTOR_DISABLED");
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM distributor_relation WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(count, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_n_14_unbind_keeps_history_and_stops_new_attribution() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_l2_token, _l2_user, l2_dist, l2_code) = new_distributor(&env, "l2").await;
    let (l1_token, _l1_user, l1_dist, l1_code) = new_distributor(&env, "l1").await;
    // l1 绑定到 l2（深度 1）
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &l1_token,
        Some(json!({ "dist": l2_code })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // 普通买家绑定到 l1（买家不是分销员，不触发自购）
    let (buyer_token, buyer_user) = new_mp_user(&env, "buyer").await;
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &buyer_token,
        Some(json!({ "dist": l1_code })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let product_id = create_product_with_rule(&env, &uniq("解绑商品"), 500, 500).await;
    let order_no = format!("HP20261219{:08}", USER_SEQ.fetch_add(1, Ordering::SeqCst));
    let snap = snapshot_ok(
        &env,
        &order_no,
        buyer_user,
        19800,
        Some(l1_dist),
        Some(product_id),
    )
    .await;
    assert_eq!(snap["l1_amount"], 990);
    assert_eq!(snap["l2_amount"], 990);
    // 后台解绑 l1 与其上级 l2 的关系
    let (status, detail) = dist_request(
        &env,
        Method::POST,
        &format!("/admin/distribution/distributors/{l1_dist}/unbind"),
        DIST_MANAGE,
        Some(json!({ "reason": "用户申请", "note": "测试解绑" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert!(detail["parent"].is_null());
    let bind_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM bind_log WHERE user_id = $1 AND action = 'unbind' AND source = 'admin'",
    )
    .bind(sqlx::query_scalar::<_, i64>("SELECT user_id FROM distributor WHERE id = $1")
        .bind(l1_dist)
        .fetch_one(&env.pool)
        .await
        .unwrap())
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(bind_logs, 1);
    // 解绑前已产生的待结算佣金（含 l2 的 990）照常 T+7 入账
    insert_completed_order(&env, &order_no, buyer_user, 19800, completed_1201()).await;
    let result = env
        .distribution
        .run_settlement(settle_1208_0200())
        .await
        .unwrap();
    assert_eq!(result.settled, 2, "{result:?}");
    assert_eq!(
        balance_cents(&env, fixture_user(&env, l1_dist).await).await,
        990
    );
    assert_eq!(
        balance_cents(&env, fixture_user(&env, l2_dist).await).await,
        990
    );
    let ledgers = ledger_rows(&env, &order_no).await;
    assert_eq!(ledgers.len(), 2);
    assert!(ledgers.iter().all(|ledger| ledger.status == "settled"));
    // 解绑后新订单：l1 仍为买家直接上级（l1 得 990），但不再归属 l2（l2 无佣金流水）
    let resolver = SqlDistributorResolver::new(env.pool.clone());
    assert_eq!(
        resolver.resolve_distributor(buyer_user).await.unwrap(),
        Some(l1_dist)
    );
    let order_no_2 = format!("HP20261219{:08}", USER_SEQ.fetch_add(1, Ordering::SeqCst));
    let snap2 = snapshot_ok(
        &env,
        &order_no_2,
        buyer_user,
        19800,
        Some(l1_dist),
        Some(product_id),
    )
    .await;
    assert_eq!(snap2["l1_amount"], 990);
    assert_eq!(snap2["l2_bps"], 0);
    assert_eq!(snap2["l2_amount"], 0);
    let ledgers2 = ledger_rows(&env, &order_no_2).await;
    assert_eq!(ledgers2.len(), 1);
    assert_eq!(ledgers2[0].level, 1);
    env.cleanup().await;
}

async fn fixture_user(env: &TestEnv, dist_id: i64) -> i64 {
    sqlx::query_scalar("SELECT user_id FROM distributor WHERE id = $1")
        .bind(dist_id)
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn dist_admin_unbind_permissions_and_missing_relation() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_token, _user, dist_id, _code) = new_distributor(&env, "root").await;
    let (status, body) = dist_request(
        &env,
        Method::POST,
        &format!("/admin/distribution/distributors/{dist_id}/unbind"),
        DIST_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "FORBIDDEN");
    let logs = op_logs(&env, "distribution.distributor_unbind").await;
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0].result, 0);
    let (status, body) = dist_request(
        &env,
        Method::POST,
        &format!("/admin/distribution/distributors/{dist_id}/unbind"),
        DIST_MANAGE,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "RELATION_NOT_FOUND");
    env.cleanup().await;
}

// ======================= 分销员后台 =======================

#[tokio::test]
async fn dist_n_12_disabled_distributor_history_readable() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = setup_two_level(&env, 1000, 500, 19800).await;
    // 生成一条提现记录
    set_distributor_counters(&env, fixture.l1_dist, 1980, 1980, 0, 0).await;
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/withdrawals",
        &fixture.l1_token,
        Some(json!({ "amount": 1000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // 停用
    let (status, detail) = dist_request(
        &env,
        Method::POST,
        &format!(
            "/admin/distribution/distributors/{}/disable",
            fixture.l1_dist
        ),
        DIST_MANAGE,
        Some(json!({ "reason": "违规推广" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["status"], "disabled");
    assert_eq!(detail["ledger_items"].as_array().unwrap().len(), 1);
    assert_eq!(detail["withdrawals"].as_array().unwrap().len(), 1);
    let logs = op_logs(&env, "distribution.distributor_disable").await;
    assert_eq!(logs.len(), 1);
    // 停用后历史仍可读
    let (status, detail) = dist_request(
        &env,
        Method::GET,
        &format!("/admin/distribution/distributors/{}", fixture.l1_dist),
        DIST_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["status"], "disabled");
    assert_eq!(detail["ledger_items"].as_array().unwrap().len(), 1);
    let (status, center) = mp_authed(
        &env,
        Method::GET,
        "/mp/distribution/center",
        &fixture.l1_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{center}");
    assert_eq!(center["status"], "disabled");
    assert_eq!(center["total_commission"], 1980);
    // 恢复启用
    let (status, detail) = dist_request(
        &env,
        Method::POST,
        &format!(
            "/admin/distribution/distributors/{}/enable",
            fixture.l1_dist
        ),
        DIST_MANAGE,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["status"], "active");
    env.cleanup().await;
}

#[tokio::test]
async fn dist_n_13_disabled_distributor_pending_commission_still_settles() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = setup_one_level(&env, 1000, 19800).await;
    let (status, body) = dist_request(
        &env,
        Method::POST,
        &format!(
            "/admin/distribution/distributors/{}/disable",
            fixture.l1_dist
        ),
        DIST_MANAGE,
        Some(json!({ "reason": "用户申请" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    insert_completed_order(
        &env,
        &fixture.order_no,
        fixture.buyer_user,
        19800,
        completed_1201(),
    )
    .await;
    let result = env
        .distribution
        .run_settlement(settle_1208_0200())
        .await
        .unwrap();
    assert_eq!(result.settled, 1, "{result:?}");
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 1980);
    let ledgers = ledger_rows(&env, &fixture.order_no).await;
    assert_eq!(ledgers[0].status, "settled");
    let c = counters(&env, fixture.l1_dist).await;
    assert_eq!(c.settled_commission, 1980);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_e_09_disabled_distributor_new_commission_not_created() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = setup_one_level(&env, 1000, 19800).await;
    let (status, body) = dist_request(
        &env,
        Method::POST,
        &format!(
            "/admin/distribution/distributors/{}/disable",
            fixture.l1_dist
        ),
        DIST_MANAGE,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let order_no = format!("HP20261219{:08}", USER_SEQ.fetch_add(1, Ordering::SeqCst));
    let snap = snapshot_ok(
        &env,
        &order_no,
        fixture.buyer_user,
        19800,
        Some(fixture.l1_dist),
        Some(fixture.product_id),
    )
    .await;
    assert_eq!(snap["l1_bps"], 0);
    assert_eq!(snap["l1_amount"], 0);
    assert!(ledger_rows(&env, &order_no).await.is_empty());
    env.cleanup().await;
}

#[tokio::test]
async fn dist_admin_list_distributors_search_and_status_filter() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_t1, u1, d1, code1) = new_distributor(&env, "alpha").await;
    let (_t2, u2, d2, _code2) = new_distributor(&env, "beta").await;
    sqlx::query("UPDATE distributor SET status = 'disabled' WHERE id = $1")
        .bind(d2)
        .execute(&env.pool)
        .await
        .unwrap();
    // 建立 d1 的下级，验证团队人数
    let (child_token, _child_user) = new_mp_user(&env, "child").await;
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &child_token,
        Some(json!({ "dist": code1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, list) = dist_request(
        &env,
        Method::GET,
        "/admin/distribution/distributors",
        DIST_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], 2);
    let (status, list) = dist_request(
        &env,
        Method::GET,
        "/admin/distribution/distributors?status=disabled",
        DIST_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], 1);
    assert_eq!(list["items"][0]["id"], d2);
    let (status, list) = dist_request(
        &env,
        Method::GET,
        &format!("/admin/distribution/distributors?keyword={code1}"),
        DIST_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], 1);
    assert_eq!(list["items"][0]["id"], d1);
    assert_eq!(list["items"][0]["direct_count"], 1);
    assert_eq!(list["items"][0]["team_count"], 1);
    let (status, list) = dist_request(
        &env,
        Method::GET,
        &format!("/admin/distribution/distributors?keyword={u2}"),
        DIST_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert!(list["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == d2));
    let (status, list) = dist_request(
        &env,
        Method::GET,
        "/admin/distribution/distributors?team_size=none",
        DIST_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert!(list["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|item| item["team_count"] == 0));
    let _ = (u1, d1);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_admin_search_full_phone_exact_and_boundaries() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let phone = "13912345678";
    let (token, user_id) =
        mp_login_user(&env, &format!("openid-search-a-{}", unique_nonce()), phone).await;
    sqlx::query("UPDATE \"user\" SET nickname = $2 WHERE id = $1")
        .bind(user_id)
        .bind("搜索分销甲")
        .execute(&env.pool)
        .await
        .unwrap();
    let (dist_id, _code) = seed_distributor(&env, user_id, "active").await;
    let (_other_token, other_user) = mp_login_user(
        &env,
        &format!("openid-search-b-{}", unique_nonce()),
        "13700002222",
    )
    .await;
    sqlx::query("UPDATE \"user\" SET nickname = $2 WHERE id = $1")
        .bind(other_user)
        .bind("搜索分销乙")
        .execute(&env.pool)
        .await
        .unwrap();
    let (other_dist_id, _other_code) = seed_distributor(&env, other_user, "active").await;

    let product_id = create_product_with_rule(&env, &uniq("搜索商品"), 1000, 0).await;
    let (_buyer_token, buyer_user) = new_mp_user(&env, "search-buyer").await;
    let order_no = format!("HP20261219{:08}", USER_SEQ.fetch_add(1, Ordering::SeqCst));
    let snap = snapshot_ok(
        &env,
        &order_no,
        buyer_user,
        19800,
        Some(dist_id),
        Some(product_id),
    )
    .await;
    assert_eq!(snap["l1_amount"], 1980);
    set_distributor_counters(&env, dist_id, 5000, 5000, 0, 0).await;
    let (status, withdraw) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/withdrawals",
        &token,
        Some(json!({ "amount": 1000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{withdraw}");

    let cases = [
        (phone, true, "完整 11 位手机号"),
        ("搜索分销甲", true, "姓名"),
        ("139****5678", true, "脱敏号"),
        ("5678", true, "部分数字"),
        ("1391234567", false, "10 位边界"),
        ("139123456789", false, "12 位边界"),
    ];
    let endpoints = [
        ("/admin/distribution/distributors", "id", dist_id),
        ("/admin/distribution/commissions", "distributor_id", dist_id),
        ("/admin/distribution/withdrawals", "distributor_id", dist_id),
    ];
    for (base, id_field, target_id) in endpoints {
        for (keyword, expect_hit, label) in cases {
            let (status, body) = dist_request(
                &env,
                Method::GET,
                &format!("{base}?keyword={keyword}"),
                DIST_READ,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{base} {label}: {body}");
            if expect_hit {
                assert_eq!(body["total"], 1, "{base} {label}: {body}");
                assert_eq!(
                    body["items"][0][id_field], target_id,
                    "{base} {label}: {body}"
                );
            } else {
                assert_eq!(body["total"], 0, "{base} {label}: {body}");
            }
            assert!(
                !body.to_string().contains(phone),
                "{base} {label} 不应泄漏完整手机号: {body}"
            );
        }
        // 另一分销员按完整手机号精确匹配，验证非目标命中隔离（仅分销员列表）
        if base == "/admin/distribution/distributors" {
            let (status, body) = dist_request(
                &env,
                Method::GET,
                &format!("{base}?keyword=13700002222"),
                DIST_READ,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{base} 另一手机号: {body}");
            assert_eq!(body["total"], 1, "{base} 另一手机号: {body}");
            assert_eq!(
                body["items"][0][id_field], other_dist_id,
                "{base} 另一手机号: {body}"
            );
        }
    }
    env.cleanup().await;
}

#[tokio::test]
async fn dist_permission_matrix_and_token_isolation() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    // 只读可读所有后台列表
    for uri in [
        "/admin/distribution/rules",
        "/admin/distribution/distributors",
        "/admin/distribution/commissions",
        "/admin/distribution/settlements",
        "/admin/distribution/withdrawals",
    ] {
        let (status, body) = dist_request(&env, Method::GET, uri, DIST_READ, None).await;
        assert_eq!(status, StatusCode::OK, "{uri} {body}");
    }
    // 只读不能写
    let (status, body) = dist_request(
        &env,
        Method::POST,
        "/admin/distribution/rules/batch-by-category",
        DIST_READ,
        Some(json!({ "category_id": 1, "level1_bps": 100, "level2_bps": 0, "confirm": true })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    // 无登录 401
    let (status, _) = request(&env, Method::GET, "/admin/distribution/rules", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // C 端令牌访问后台 401
    let (token, _user) = new_mp_user(&env, "c").await;
    let headers = [("authorization", format!("Bearer {token}"))];
    let (status, _) = request_with_headers(
        &env,
        Method::GET,
        "/admin/distribution/rules",
        &headers,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // 后台令牌访问 C 端 401
    let admin_token = env.auth_token(DIST_OPERATOR, DIST_ALL).await;
    let headers = [("authorization", format!("Bearer {admin_token}"))];
    let (status, _) =
        request_with_headers(&env, Method::GET, "/mp/distribution/center", &headers, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // 无令牌访问 C 端 401
    let (status, _) = request(&env, Method::GET, "/mp/distribution/center", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    env.cleanup().await;
}

// ======================= 佣金计算与结算 =======================

#[tokio::test]
async fn dist_n_01_snapshot_two_levels_pending() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = setup_two_level(&env, 1000, 500, 19800).await;
    let snap = snapshot_ok(
        &env,
        &fixture.order_no,
        fixture.buyer_user,
        19800,
        Some(fixture.l1_dist),
        Some(fixture.product_id),
    )
    .await;
    assert_eq!(snap["l1_bps"], 1000);
    assert_eq!(snap["l1_amount"], 1980);
    assert_eq!(snap["l2_bps"], 500);
    assert_eq!(snap["l2_amount"], 990);
    let ledgers = ledger_rows(&env, &fixture.order_no).await;
    assert_eq!(ledgers.len(), 2);
    assert_eq!(ledgers[0].level, 1);
    assert_eq!(ledgers[0].amount, 1980);
    assert_eq!(ledgers[0].status, "pending");
    assert_eq!(
        ledgers[0].idempotency_key,
        format!("commission:{}:1", fixture.order_no)
    );
    assert_eq!(ledgers[1].level, 2);
    assert_eq!(ledgers[1].amount, 990);
    assert_eq!(ledgers[1].status, "pending");
    assert_eq!(
        ledgers[1].idempotency_key,
        format!("commission:{}:2", fixture.order_no)
    );
    assert_eq!(counters(&env, fixture.l1_dist).await.total_commission, 1980);
    assert_eq!(counters(&env, fixture.l2_dist).await.total_commission, 990);
    let (status, list) = dist_request(
        &env,
        Method::GET,
        &format!(
            "/admin/distribution/commissions?order_no={}",
            fixture.order_no
        ),
        DIST_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], 2);
    assert_eq!(list["summary"]["pending_count"], 2);
    assert_eq!(list["summary"]["pending_amount"], 2970);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_n_02_t_plus_7_settlement_credits_balance() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = setup_two_level(&env, 1000, 500, 19800).await;
    settle_fixture(&env, &fixture, 19800).await;
    let ledgers = ledger_rows(&env, &fixture.order_no).await;
    assert_eq!(ledgers.len(), 2);
    for ledger in &ledgers {
        assert_eq!(ledger.status, "settled");
        assert!(ledger.settled_at.is_some());
    }
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 1980);
    assert_eq!(balance_cents(&env, fixture.l2_user).await, 990);
    assert_eq!(
        counters(&env, fixture.l1_dist).await.settled_commission,
        1980
    );
    assert_eq!(
        counters(&env, fixture.l2_dist).await.settled_commission,
        990
    );
    let (status, settlements) = dist_request(
        &env,
        Method::GET,
        &format!(
            "/admin/distribution/settlements?distributor_id={}",
            fixture.l1_dist
        ),
        DIST_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{settlements}");
    assert_eq!(settlements["total"], 1);
    assert_eq!(settlements["items"][0]["amount"], 1980);
    assert_eq!(settlements["items"][0]["period"], "2026-12-08");
    // 02 余额流水为佣金入账
    let balance_ledger_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM balance_ledger WHERE user_id = $1 AND biz_type = 'commission'",
    )
    .bind(fixture.l1_user)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(balance_ledger_count, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_n_03_self_purchase_no_ledger() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (l1_token, _l1_user, l1_dist, l1_code) = new_distributor(&env, "l1").await;
    let (buyer_token, buyer_user, _buyer_dist, _buyer_code) = new_distributor(&env, "buyer").await;
    // 买家本人是分销员，同时绑定在 l1 下
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &buyer_token,
        Some(json!({ "dist": l1_code })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let product_id = create_product_with_rule(&env, &uniq("自购商品"), 1000, 500).await;
    let order_no = format!("HP20261219{:08}", USER_SEQ.fetch_add(1, Ordering::SeqCst));
    let snap = snapshot_ok(
        &env,
        &order_no,
        buyer_user,
        19800,
        Some(l1_dist),
        Some(product_id),
    )
    .await;
    assert_eq!(snap["l1_bps"], 0);
    assert_eq!(snap["l1_amount"], 0);
    assert_eq!(snap["l2_bps"], 0);
    assert_eq!(snap["l2_amount"], 0);
    assert!(ledger_rows(&env, &order_no).await.is_empty());
    assert_eq!(counters(&env, l1_dist).await.total_commission, 0);
    let _ = (l1_token, buyer_token);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_e_02_self_purchase_no_upline_or_grandparent_ledger() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_l2_token, _l2_user, l2_dist, l2_code) = new_distributor(&env, "l2").await;
    let (_l1_token, _l1_user, l1_dist, l1_code) = new_distributor(&env, "l1").await;
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &_l1_token,
        Some(json!({ "dist": l2_code })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (buyer_token, buyer_user, _buyer_dist, _buyer_code) = new_distributor(&env, "buyer").await;
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &buyer_token,
        Some(json!({ "dist": l1_code })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let product_id = create_product_with_rule(&env, &uniq("自购两级商品"), 1000, 500).await;
    let order_no = format!("HP20261219{:08}", USER_SEQ.fetch_add(1, Ordering::SeqCst));
    let snap = snapshot_ok(
        &env,
        &order_no,
        buyer_user,
        19800,
        Some(l1_dist),
        Some(product_id),
    )
    .await;
    assert_eq!(snap["l1_amount"], 0);
    assert_eq!(snap["l2_amount"], 0);
    assert!(ledger_rows(&env, &order_no).await.is_empty());
    assert_eq!(counters(&env, l1_dist).await.total_commission, 0);
    assert_eq!(counters(&env, l2_dist).await.total_commission, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_n_10_unconfigured_product_zero_no_ledger() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_l1_token, _l1_user, l1_dist, _code) = new_distributor(&env, "l1").await;
    let (_buyer_token, buyer_user) = new_mp_user(&env, "buyer").await;
    let sku = uniq("SKU-");
    let (product_id, _) = create_inventory_product(&env, "未配置商品", None, &[&sku]).await;
    let order_no = format!("HP20261219{:08}", USER_SEQ.fetch_add(1, Ordering::SeqCst));
    let snap = snapshot_ok(
        &env,
        &order_no,
        buyer_user,
        19800,
        Some(l1_dist),
        Some(product_id),
    )
    .await;
    assert_eq!(snap["l1_bps"], 0);
    assert_eq!(snap["l1_amount"], 0);
    assert_eq!(snap["l2_amount"], 0);
    assert!(ledger_rows(&env, &order_no).await.is_empty());
    env.cleanup().await;
}

#[tokio::test]
async fn dist_e_12_snapshot_replay_and_concurrent_single_ledger() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (l1_token, _l1_user, l1_dist, _code) = new_distributor(&env, "l1").await;
    let (buyer_token, buyer_user) = new_mp_user(&env, "buyer").await;
    let product_id = create_product_with_rule(&env, &uniq("幂等商品"), 1000, 0).await;
    let order_no = format!("HP20261219{:08}", USER_SEQ.fetch_add(1, Ordering::SeqCst));
    for _ in 0..3 {
        let snap = snapshot_ok(
            &env,
            &order_no,
            buyer_user,
            19800,
            Some(l1_dist),
            Some(product_id),
        )
        .await;
        assert_eq!(snap["l1_amount"], 1980);
    }
    let ledgers = ledger_rows(&env, &order_no).await;
    assert_eq!(ledgers.len(), 1);
    assert_eq!(
        counters(&env, l1_dist).await.total_commission,
        1980,
        "重复回调只记一次"
    );
    // 并发 4 次快照
    let order_no2 = format!("HP20261219{:08}", USER_SEQ.fetch_add(1, Ordering::SeqCst));
    let (r1, r2, r3, r4) = tokio::join!(
        snapshot(
            &env,
            &order_no2,
            buyer_user,
            19800,
            Some(l1_dist),
            Some(product_id)
        ),
        snapshot(
            &env,
            &order_no2,
            buyer_user,
            19800,
            Some(l1_dist),
            Some(product_id)
        ),
        snapshot(
            &env,
            &order_no2,
            buyer_user,
            19800,
            Some(l1_dist),
            Some(product_id)
        ),
        snapshot(
            &env,
            &order_no2,
            buyer_user,
            19800,
            Some(l1_dist),
            Some(product_id)
        ),
    );
    for (status, body) in [r1, r2, r3, r4] {
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["l1_amount"], 1980);
    }
    assert_eq!(ledger_rows(&env, &order_no2).await.len(), 1);
    assert_eq!(counters(&env, l1_dist).await.total_commission, 3960);
    // 同订单不同金额 → 幂等冲突
    let (status, body) = snapshot(
        &env,
        &order_no2,
        buyer_user,
        100,
        Some(l1_dist),
        Some(product_id),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "IDEMPOTENCY_CONFLICT");
    let _ = (l1_token, buyer_token);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_n_04_partial_refund_after_settled_reverses_and_debits() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = setup_one_level(&env, 1000, 19800).await;
    settle_fixture(&env, &fixture, 19800).await;
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 1980);
    reverse_ok(&env, &fixture.order_no, "RF202612190001", 9900, 19800).await;
    let ledgers = ledger_rows(&env, &fixture.order_no).await;
    assert_eq!(ledgers[0].status, "reversed");
    assert_eq!(ledgers[0].reversed_amount, 990);
    assert_eq!(ledgers[0].pending_offset, 0);
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 990);
    let c = counters(&env, fixture.l1_dist).await;
    assert_eq!(c.settled_commission, 990);
    assert_eq!(c.total_commission, 990);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_e_13_reversal_replay_three_times_idempotent() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = setup_one_level(&env, 1000, 19800).await;
    settle_fixture(&env, &fixture, 19800).await;
    for _ in 0..3 {
        reverse_ok(&env, &fixture.order_no, "AS20261219000001", 9900, 19800).await;
    }
    let ledgers = ledger_rows(&env, &fixture.order_no).await;
    assert_eq!(ledgers[0].reversed_amount, 990, "只回冲一次");
    assert_eq!(
        balance_cents(&env, fixture.l1_user).await,
        990,
        "余额只扣一次"
    );
    let reversal_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM commission_reversal WHERE order_no = $1")
            .bind(&fixture.order_no)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(reversal_count, 1, "幂等键命中只留 1 条回冲事件");
    let balance_ledger_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM balance_ledger WHERE user_id = $1 AND biz_type = 'commission_reversal'",
    )
    .bind(fixture.l1_user)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(balance_ledger_count, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_e_17_partial_refunds_cumulative_cap_and_final_topup() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = setup_one_level(&env, 1000, 19800).await;
    settle_fixture(&env, &fixture, 19800).await;
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 1980);
    reverse_ok(&env, &fixture.order_no, "RF202612190101", 5000, 19800).await;
    let l = ledger_rows(&env, &fixture.order_no).await;
    assert_eq!(l[0].reversed_amount, 500);
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 1480);
    reverse_ok(&env, &fixture.order_no, "RF202612190102", 5000, 19800).await;
    let l = ledger_rows(&env, &fixture.order_no).await;
    assert_eq!(l[0].reversed_amount, 1000);
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 980);
    // 最后差额补足：累计退款到实付 19800 → 累计回冲恰为原佣金 1980
    reverse_ok(&env, &fixture.order_no, "RF202612190103", 9800, 19800).await;
    let l = ledger_rows(&env, &fixture.order_no).await;
    assert_eq!(l[0].reversed_amount, 1980);
    assert_eq!(l[0].amount, 1980);
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 0);
    // 再推送超额退款不超原佣金
    reverse_ok(&env, &fixture.order_no, "RF202612190104", 100, 19800).await;
    let l = ledger_rows(&env, &fixture.order_no).await;
    assert_eq!(l[0].reversed_amount, 1980, "多次退款累计不超过原佣金");
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_e_10_insufficient_balance_partial_offset() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = setup_one_level(&env, 500, 19800).await;
    settle_fixture(&env, &fixture, 19800).await;
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 990);
    // 将余额调整为 500（模拟其余资金已被占用）
    let (status, body) = internal_request(
        &env,
        Method::POST,
        &format!("/internal/users/{}/balance/reversal", fixture.l1_user),
        Some(SERVICE_TOKEN),
        Some(json!({
            "amount_cents": 490,
            "biz_id": "test-occupy",
            "idempotency_key": "test-occupy:1"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 500);
    // 全额退款 19800 → 需回冲 990：扣 500，待抵扣 490，不写负余额
    reverse_ok(&env, &fixture.order_no, "RF202612190201", 19800, 19800).await;
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 0);
    let ledgers = ledger_rows(&env, &fixture.order_no).await;
    assert_eq!(ledgers[0].status, "offset");
    assert_eq!(ledgers[0].reversed_amount, 500);
    assert_eq!(ledgers[0].pending_offset, 490);
    let c = counters(&env, fixture.l1_dist).await;
    assert_eq!(c.settled_commission, 0);
    assert_eq!(c.total_commission, 0);
    let negative: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM balance_account WHERE user_id = $1 AND balance_cents < 0",
    )
    .bind(fixture.l1_user)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(negative, 0, "不写负余额");
    env.cleanup().await;
}

#[tokio::test]
async fn dist_n_15_pending_offset_cleared_by_next_commission() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = setup_one_level(&env, 500, 19800).await;
    settle_fixture(&env, &fixture, 19800).await;
    // 余额调为 500 并全额退款 → 待抵扣 490
    let (status, body) = internal_request(
        &env,
        Method::POST,
        &format!("/internal/users/{}/balance/reversal", fixture.l1_user),
        Some(SERVICE_TOKEN),
        Some(json!({
            "amount_cents": 490,
            "biz_id": "test-occupy",
            "idempotency_key": "test-occupy:1"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    reverse_ok(&env, &fixture.order_no, "RF202612190301", 19800, 19800).await;
    // 新佣金 990 入账 → 先抵扣 490，实入 500
    let order_no2 = format!("HP20261219{:08}", USER_SEQ.fetch_add(1, Ordering::SeqCst));
    let snap = snapshot_ok(
        &env,
        &order_no2,
        fixture.buyer_user,
        19800,
        Some(fixture.l1_dist),
        Some(fixture.product_id),
    )
    .await;
    assert_eq!(snap["l1_amount"], 990);
    insert_completed_order(
        &env,
        &order_no2,
        fixture.buyer_user,
        19800,
        completed_1201(),
    )
    .await;
    let result = env
        .distribution
        .run_settlement(settle_1208_0200())
        .await
        .unwrap();
    assert_eq!(result.settled, 1, "{result:?}");
    assert_eq!(result.offset_amount, 490);
    assert_eq!(result.credited_amount, 500);
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 500);
    let old = ledger_rows(&env, &fixture.order_no).await;
    assert_eq!(old[0].status, "reversed");
    assert_eq!(old[0].reversed_amount, 990);
    assert_eq!(old[0].pending_offset, 0);
    let new = ledger_rows(&env, &order_no2).await;
    assert_eq!(new[0].status, "settled");
    assert_eq!(new[0].offset_amount, 490);
    assert_eq!(new[0].credited_amount_for_test(), 500);
    let offsets: Vec<(i64, i64, i32)> =
        sqlx::query_as("SELECT from_ledger_id, to_ledger_id, amount FROM commission_offset")
            .fetch_all(&env.pool)
            .await
            .unwrap();
    assert_eq!(offsets.len(), 1);
    assert_eq!(offsets[0].2, 490);
    let c = counters(&env, fixture.l1_dist).await;
    assert_eq!(c.settled_commission, 500);
    assert_eq!(c.total_commission, 990);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_refund_offset_ledger_full_refund_zeroes_and_is_idempotent() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = setup_one_level(&env, 500, 19800).await;
    settle_fixture(&env, &fixture, 19800).await;
    // 余额占用 490 → 500，首单全额退款后待抵扣 490
    let (status, body) = internal_request(
        &env,
        Method::POST,
        &format!("/internal/users/{}/balance/reversal", fixture.l1_user),
        Some(SERVICE_TOKEN),
        Some(json!({
            "amount_cents": 490,
            "biz_id": "test-occupy-offset-refund",
            "idempotency_key": "test-occupy-offset-refund:1"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    reverse_ok(&env, &fixture.order_no, "RF202612190501", 19800, 19800).await;
    // 新佣金 990 入账时抵扣 490，实入 500
    let order_no2 = format!("HP20261219{:08}", USER_SEQ.fetch_add(1, Ordering::SeqCst));
    let snap = snapshot_ok(
        &env,
        &order_no2,
        fixture.buyer_user,
        19800,
        Some(fixture.l1_dist),
        Some(fixture.product_id),
    )
    .await;
    assert_eq!(snap["l1_amount"], 990);
    insert_completed_order(
        &env,
        &order_no2,
        fixture.buyer_user,
        19800,
        completed_1201(),
    )
    .await;
    let result = env
        .distribution
        .run_settlement(settle_1208_0200())
        .await
        .unwrap();
    assert_eq!(result.settled, 1, "{result:?}");
    assert_eq!(result.offset_amount, 490);
    assert_eq!(result.credited_amount, 500);
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 500);
    let before = ledger_rows(&env, &order_no2).await;
    assert_eq!(before[0].status, "settled");
    assert_eq!(before[0].offset_amount, 490);
    assert_eq!(before[0].reversed_amount, 0);
    let c = counters(&env, fixture.l1_dist).await;
    assert_eq!(c.settled_commission, 500);
    assert_eq!(c.total_commission, 990);

    // 对已抵扣流水再次全额退款：仅需回冲实入 500，total_commission 扣至 0
    reverse_ok(&env, &order_no2, "RF202612190502", 19800, 19800).await;
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 0);
    let after = ledger_rows(&env, &order_no2).await;
    assert_eq!(after[0].status, "reversed");
    assert_eq!(after[0].reversed_amount, 500);
    assert_eq!(after[0].pending_offset, 0);
    assert_eq!(after[0].offset_amount, 490);
    let c = counters(&env, fixture.l1_dist).await;
    assert_eq!(c.settled_commission, 0);
    assert_eq!(c.total_commission, 0);
    let reversal_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM commission_reversal WHERE order_no = $1")
            .bind(&order_no2)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(reversal_count, 1);
    let reversal_amts: (i32, i32, i32, i32) = sqlx::query_as(
        "SELECT l1_reversed, l2_reversed, l1_debited, l2_debited \
         FROM commission_reversal WHERE order_no = $1",
    )
    .bind(&order_no2)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(reversal_amts, (500, 0, 500, 0));
    let anomaly_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM order_anomaly WHERE type = 'commission_reversal_failed' AND order_no = $1",
    )
    .bind(&order_no2)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(anomaly_count, 0, "回冲不应产生异常单");

    // 重复退款事件幂等：余额、流水与计数器不再变化
    reverse_ok(&env, &order_no2, "RF202612190502", 19800, 19800).await;
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 0);
    let replay = ledger_rows(&env, &order_no2).await;
    assert_eq!(replay[0].status, "reversed");
    assert_eq!(replay[0].reversed_amount, 500);
    let c = counters(&env, fixture.l1_dist).await;
    assert_eq!(c.settled_commission, 0);
    assert_eq!(c.total_commission, 0);
    let reversal_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM commission_reversal WHERE order_no = $1")
            .bind(&order_no2)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(reversal_count, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_refund_offset_ledger_partial_refunds_top_up_without_negatives() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = setup_one_level(&env, 500, 19800).await;
    settle_fixture(&env, &fixture, 19800).await;
    let (status, body) = internal_request(
        &env,
        Method::POST,
        &format!("/internal/users/{}/balance/reversal", fixture.l1_user),
        Some(SERVICE_TOKEN),
        Some(json!({
            "amount_cents": 490,
            "biz_id": "test-occupy-offset-partial",
            "idempotency_key": "test-occupy-offset-partial:1"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    reverse_ok(&env, &fixture.order_no, "RF202612190601", 19800, 19800).await;
    let order_no2 = format!("HP20261219{:08}", USER_SEQ.fetch_add(1, Ordering::SeqCst));
    let _ = snapshot_ok(
        &env,
        &order_no2,
        fixture.buyer_user,
        19800,
        Some(fixture.l1_dist),
        Some(fixture.product_id),
    )
    .await;
    insert_completed_order(
        &env,
        &order_no2,
        fixture.buyer_user,
        19800,
        completed_1201(),
    )
    .await;
    let result = env
        .distribution
        .run_settlement(settle_1208_0200())
        .await
        .unwrap();
    assert_eq!(result.settled, 1, "{result:?}");
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 500);

    // 第一次退 50%：目标 495，已抵扣 490 覆盖大部分，仅从余额回冲 5
    reverse_ok(&env, &order_no2, "RF202612190602", 9900, 19800).await;
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 495);
    let l = ledger_rows(&env, &order_no2).await;
    assert_eq!(l[0].status, "reversed");
    assert_eq!(l[0].reversed_amount, 5);
    assert_eq!(l[0].pending_offset, 0);
    assert_eq!(l[0].offset_amount, 490);
    let c = counters(&env, fixture.l1_dist).await;
    assert_eq!(c.total_commission, 495);
    assert_eq!(c.settled_commission, 495);

    // 第二次退剩余 50%：累计目标 990，差额补足 495，余额与统计归零
    reverse_ok(&env, &order_no2, "RF202612190603", 9900, 19800).await;
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 0);
    let l = ledger_rows(&env, &order_no2).await;
    assert_eq!(l[0].status, "reversed");
    assert_eq!(l[0].reversed_amount, 500);
    assert_eq!(l[0].pending_offset, 0);
    assert_eq!(l[0].offset_amount, 490);
    let c = counters(&env, fixture.l1_dist).await;
    assert_eq!(c.total_commission, 0);
    assert_eq!(c.settled_commission, 0);
    let reversal_amts: Vec<(i32, i32)> = sqlx::query_as(
        "SELECT l1_reversed, l1_debited FROM commission_reversal \
         WHERE order_no = $1 ORDER BY id",
    )
    .bind(&order_no2)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(reversal_amts, vec![(5, 5), (495, 495)]);
    env.cleanup().await;
}

trait LedgerCheckExt {
    fn credited_amount_for_test(&self) -> i32;
}

impl LedgerCheckExt for LedgerCheck {
    fn credited_amount_for_test(&self) -> i32 {
        if self.settled_at.is_some() {
            (self.amount - self.offset_amount).max(0)
        } else {
            0
        }
    }
}

#[tokio::test]
async fn dist_settlement_pre_refund_before_settle_credits_net_and_full_refund_voids() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = setup_one_level(&env, 1000, 19800).await;
    // 入账前部分退款 50% → 待结算流水回冲 990，剩余 990 仍可结算
    reverse_ok(&env, &fixture.order_no, "RF202612190401", 9900, 19800).await;
    let l = ledger_rows(&env, &fixture.order_no).await;
    assert_eq!(l[0].status, "pending");
    assert_eq!(l[0].reversed_amount, 990);
    assert_eq!(counters(&env, fixture.l1_dist).await.total_commission, 990);
    insert_completed_order(
        &env,
        &fixture.order_no,
        fixture.buyer_user,
        19800,
        completed_1201(),
    )
    .await;
    let result = env
        .distribution
        .run_settlement(settle_1208_0200())
        .await
        .unwrap();
    assert_eq!(result.settled, 1);
    assert_eq!(result.credited_amount, 990);
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 990);
    let l = ledger_rows(&env, &fixture.order_no).await;
    assert_eq!(l[0].status, "settled");
    assert_eq!(
        counters(&env, fixture.l1_dist).await.settled_commission,
        990
    );

    // 另一单：入账前全额退款 → 直接作废，不结算不入账
    let order_no2 = format!("HP20261219{:08}", USER_SEQ.fetch_add(1, Ordering::SeqCst));
    let _ = snapshot_ok(
        &env,
        &order_no2,
        fixture.buyer_user,
        19800,
        Some(fixture.l1_dist),
        Some(fixture.product_id),
    )
    .await;
    reverse_ok(&env, &order_no2, "RF202612190402", 19800, 19800).await;
    let l2 = ledger_rows(&env, &order_no2).await;
    assert_eq!(l2[0].status, "reversed");
    assert_eq!(l2[0].reversed_amount, 1980);
    insert_completed_order(
        &env,
        &order_no2,
        fixture.buyer_user,
        19800,
        completed_1201(),
    )
    .await;
    let result = env
        .distribution
        .run_settlement(settle_1208_0200())
        .await
        .unwrap();
    assert_eq!(result.settled, 0, "已作废流水不再结算");
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 990);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_n_16_settlement_day_boundary_and_same_day_replay() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = setup_two_level(&env, 1000, 500, 19800).await;
    insert_completed_order(
        &env,
        &fixture.order_no,
        fixture.buyer_user,
        19800,
        completed_1201(),
    )
    .await;
    // 12-07 23:59 上海：未满 7 天，不结算
    let day6 = Utc.with_ymd_and_hms(2026, 12, 7, 15, 59, 0).unwrap();
    let result = env.distribution.run_settlement(day6).await.unwrap();
    assert_eq!(result.scanned, 0);
    assert_eq!(result.settled, 0);
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 0);
    // 12-08 02:00 上海：两笔入账
    let result = env
        .distribution
        .run_settlement(settle_1208_0200())
        .await
        .unwrap();
    assert_eq!(result.scanned, 2);
    assert_eq!(result.settled, 2);
    assert_eq!(result.credited_amount, 2970);
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 1980);
    assert_eq!(balance_cents(&env, fixture.l2_user).await, 990);
    // 同日重复执行不再入账
    let result = env
        .distribution
        .run_settlement(settle_1208_0200())
        .await
        .unwrap();
    assert_eq!(result.scanned, 0);
    assert_eq!(result.settled, 0);
    assert_eq!(balance_cents(&env, fixture.l1_user).await, 1980);
    let settlement_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM settlement")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(settlement_count, 2);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_settlement_retry_three_times_and_alert_on_failure() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = setup_one_level(&env, 1000, 19800).await;
    // 将受益人改为不存在的用户，模拟入账失败（重试 3 次并告警）
    sqlx::query("UPDATE commission_ledger SET user_id = 999999 WHERE order_no = $1")
        .bind(&fixture.order_no)
        .execute(&env.pool)
        .await
        .unwrap();
    insert_completed_order(
        &env,
        &fixture.order_no,
        fixture.buyer_user,
        19800,
        completed_1201(),
    )
    .await;
    let result = env
        .distribution
        .run_settlement(settle_1208_0200())
        .await
        .unwrap();
    assert_eq!(result.scanned, 1);
    assert_eq!(result.failed, 1);
    assert_eq!(result.settled, 0);
    let failures = env.distribution_alert.failures();
    assert_eq!(failures.len(), 1, "失败重试 3 次后仅告警一次");
    assert_eq!(failures[0].0, fixture.order_no);
    let ledgers = ledger_rows(&env, &fixture.order_no).await;
    assert_eq!(
        ledgers[0].status, "pending",
        "失败保持待结算，等待下次任务重试"
    );
    env.cleanup().await;
}

#[tokio::test]
async fn dist_admin_commissions_filters_and_summary() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = setup_one_level(&env, 1000, 19800).await;
    settle_fixture(&env, &fixture, 19800).await;
    let order_no2 = format!("HP20261219{:08}", USER_SEQ.fetch_add(1, Ordering::SeqCst));
    let _ = snapshot_ok(
        &env,
        &order_no2,
        fixture.buyer_user,
        19800,
        Some(fixture.l1_dist),
        Some(fixture.product_id),
    )
    .await;
    let prefix = &fixture.order_no[..15];
    let (status, list) = dist_request(
        &env,
        Method::GET,
        &format!("/admin/distribution/commissions?status=pending&level=1&keyword={prefix}"),
        DIST_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    // keyword 为订单号模糊匹配，两个订单均含前缀；status=pending 仅第二单
    assert_eq!(list["total"], 1, "{list}");
    assert_eq!(list["items"][0]["order_no"], order_no2);
    let (status, all) = dist_request(
        &env,
        Method::GET,
        &format!("/admin/distribution/commissions?keyword={prefix}"),
        DIST_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{all}");
    assert_eq!(all["total"], 2);
    assert_eq!(all["summary"]["pending_count"], 1);
    assert_eq!(all["summary"]["settled_count"], 1);
    assert_eq!(all["summary"]["settled_amount"], 1980);
    let (status, list) = dist_request(
        &env,
        Method::GET,
        &format!(
            "/admin/distribution/commissions?distributor_id={}&status=settled",
            fixture.l1_dist
        ),
        DIST_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], 1);
    assert_eq!(list["items"][0]["status"], "settled");
    assert!(list["items"][0]["note"]
        .as_str()
        .unwrap()
        .contains("02 余额已入账"));
    env.cleanup().await;
}

// ======================= 提现 =======================

#[tokio::test]
async fn dist_n_07_withdraw_apply_freezes_amount() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, user_id, dist_id, _code) = new_distributor(&env, "wd").await;
    set_distributor_counters(&env, dist_id, 5000, 5000, 0, 0).await;
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/withdrawals",
        &token,
        Some(json!({ "amount": 5000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "pending");
    assert_eq!(body["amount"], 5000);
    let withdraw_no = body["withdraw_no"].as_str().unwrap();
    assert!(withdraw_no.starts_with("WD"));
    assert_eq!(withdraw_no.len(), 14);
    let c = counters(&env, dist_id).await;
    assert_eq!(c.frozen_amount, 5000);
    assert_eq!(c.withdrawn_amount, 0);
    assert_eq!(
        withdrawable_amount(c.settled_commission, c.frozen_amount, c.withdrawn_amount),
        0
    );
    let logs = withdraw_log_actions(&env, body["id"].as_i64().unwrap()).await;
    assert_eq!(logs, vec!["submit".to_string()]);
    let op_logs_c: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE module = 'distribution' AND action = 'distribution.withdraw_apply' AND actor_role = 'C端用户'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(op_logs_c, 1);
    let _ = user_id;
    env.cleanup().await;
}

#[tokio::test]
async fn dist_n_08_approve_and_payout_success() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, _user, dist_id, _code) = new_distributor(&env, "wd").await;
    set_distributor_counters(&env, dist_id, 5000, 5000, 0, 0).await;
    let (status, created) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/withdrawals",
        &token,
        Some(json!({ "amount": 5000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_i64().unwrap();
    let (status, approved) = dist_request(
        &env,
        Method::POST,
        &format!("/admin/distribution/withdrawals/{id}/approve"),
        DIST_WITHDRAW,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{approved}");
    assert_eq!(approved["status"], "approved");
    assert_eq!(approved["reviewed_by"], DIST_OPERATOR);
    let (status, paid) = dist_request(
        &env,
        Method::POST,
        &format!("/admin/distribution/withdrawals/{id}/payout"),
        DIST_WITHDRAW,
        Some(json!({ "payout_ref": "PAY202612190001", "note": "微信零钱人工打款" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{paid}");
    assert_eq!(paid["status"], "completed");
    assert_eq!(paid["payout_ref"], "PAY202612190001");
    assert!(paid["paid_at"].is_string());
    let c = counters(&env, dist_id).await;
    assert_eq!(c.frozen_amount, 0);
    assert_eq!(c.withdrawn_amount, 5000);
    assert_eq!(c.settled_commission, 5000);
    assert_eq!(
        c.settled_commission - c.withdrawn_amount,
        0,
        "余额（已入账-已提现）与冻结各减 5000"
    );
    let logs = withdraw_log_actions(&env, id).await;
    assert_eq!(logs, vec!["submit", "approve", "payout_success"]);
    assert_eq!(
        op_logs(&env, "distribution.withdraw_approve").await.len(),
        1
    );
    assert_eq!(op_logs(&env, "distribution.withdraw_payout").await.len(), 1);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_n_09_reject_unfreezes_amount() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, _user, dist_id, _code) = new_distributor(&env, "wd").await;
    set_distributor_counters(&env, dist_id, 5000, 5000, 0, 0).await;
    let (status, created) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/withdrawals",
        &token,
        Some(json!({ "amount": 5000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_i64().unwrap();
    let (status, rejected) = dist_request(
        &env,
        Method::POST,
        &format!("/admin/distribution/withdrawals/{id}/reject"),
        DIST_WITHDRAW,
        Some(json!({ "reason": "收款信息与实名不一致" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rejected}");
    assert_eq!(rejected["status"], "rejected");
    assert_eq!(rejected["reject_reason"], "收款信息与实名不一致");
    let c = counters(&env, dist_id).await;
    assert_eq!(c.frozen_amount, 0);
    assert_eq!(
        withdrawable_amount(c.settled_commission, c.frozen_amount, c.withdrawn_amount),
        5000
    );
    let logs = withdraw_log_actions(&env, id).await;
    assert_eq!(logs, vec!["submit", "reject"]);
    // 重复拒绝幂等，不重复写日志
    let (status, rejected2) = dist_request(
        &env,
        Method::POST,
        &format!("/admin/distribution/withdrawals/{id}/reject"),
        DIST_WITHDRAW,
        Some(json!({ "reason": "收款信息与实名不一致" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rejected2}");
    assert_eq!(withdraw_log_actions(&env, id).await.len(), 2);
    // 拒绝后可以重新申请
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/withdrawals",
        &token,
        Some(json!({ "amount": 5000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    env.cleanup().await;
}

#[tokio::test]
async fn dist_e_05_apply_when_pending_exists_409() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, _user, dist_id, _code) = new_distributor(&env, "wd").await;
    set_distributor_counters(&env, dist_id, 7000, 7000, 0, 0).await;
    let (status, first) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/withdrawals",
        &token,
        Some(json!({ "amount": 2000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/withdrawals",
        &token,
        Some(json!({ "amount": 3000 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "WITHDRAW_PENDING");
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM withdraw_order WHERE distributor_id = $1")
            .bind(dist_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(count, 1);
    assert_eq!(counters(&env, dist_id).await.frozen_amount, 2000);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_e_06_concurrent_apply_only_one_succeeds() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, _user, dist_id, _code) = new_distributor(&env, "wd").await;
    set_distributor_counters(&env, dist_id, 5000, 5000, 0, 0).await;
    let (r1, r2) = tokio::join!(
        mp_authed(
            &env,
            Method::POST,
            "/mp/distribution/withdrawals",
            &token,
            Some(json!({ "amount": 5000 }))
        ),
        mp_authed(
            &env,
            Method::POST,
            "/mp/distribution/withdrawals",
            &token,
            Some(json!({ "amount": 5000 }))
        ),
    );
    let statuses = [r1.0, r2.0];
    assert_eq!(
        statuses.iter().filter(|s| **s == StatusCode::OK).count(),
        1,
        "{r1:?} {r2:?}"
    );
    let failed = if r1.0 == StatusCode::OK { &r2 } else { &r1 };
    assert_eq!(failed.0, StatusCode::CONFLICT, "{failed:?}");
    assert_eq!(failed.1["code"], "WITHDRAW_PENDING");
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM withdraw_order WHERE distributor_id = $1")
            .bind(dist_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(count, 1);
    assert_eq!(counters(&env, dist_id).await.frozen_amount, 5000);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_e_07_apply_exceeds_409() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, _user, dist_id, _code) = new_distributor(&env, "wd").await;
    set_distributor_counters(&env, dist_id, 5000, 5000, 0, 0).await;
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/withdrawals",
        &token,
        Some(json!({ "amount": 6000 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "WITHDRAW_EXCEEDS");
    assert_eq!(counters(&env, dist_id).await.frozen_amount, 0);
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM withdraw_order WHERE distributor_id = $1")
            .bind(dist_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(count, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_e_08_apply_below_min_400() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, _user, dist_id, _code) = new_distributor(&env, "wd").await;
    set_distributor_counters(&env, dist_id, 50, 50, 0, 0).await;
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/withdrawals",
        &token,
        Some(json!({ "amount": 50 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "WITHDRAW_BELOW_MIN");
    set_distributor_counters(&env, dist_id, 5000, 5000, 0, 0).await;
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/withdrawals",
        &token,
        Some(json!({ "amount": 99 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "WITHDRAW_BELOW_MIN");
    assert_eq!(counters(&env, dist_id).await.frozen_amount, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_e_18_no_withdraw_permission_403_no_state_change() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, _user, dist_id, _code) = new_distributor(&env, "wd").await;
    set_distributor_counters(&env, dist_id, 5000, 5000, 0, 0).await;
    let (status, created) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/withdrawals",
        &token,
        Some(json!({ "amount": 5000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_i64().unwrap();
    let (status, body) = dist_request(
        &env,
        Method::POST,
        &format!("/admin/distribution/withdrawals/{id}/approve"),
        DIST_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "FORBIDDEN");
    let (status, body) = dist_request(
        &env,
        Method::POST,
        &format!("/admin/distribution/withdrawals/{id}/reject"),
        DIST_MANAGE,
        Some(json!({ "reason": "无权限" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let status_db: String = sqlx::query_scalar("SELECT status FROM withdraw_order WHERE id = $1")
        .bind(id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(status_db, "pending", "无权限不改变提现状态");
    assert_eq!(counters(&env, dist_id).await.frozen_amount, 5000);
    let denied: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE module = 'distribution' AND result = 0 AND error_code = 'FORBIDDEN'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(denied, 2);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_e_16_duplicate_payout_idempotent() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, _user, dist_id, _code) = new_distributor(&env, "wd").await;
    set_distributor_counters(&env, dist_id, 5000, 5000, 0, 0).await;
    let (status, created) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/withdrawals",
        &token,
        Some(json!({ "amount": 5000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_i64().unwrap();
    let (status, _) = dist_request(
        &env,
        Method::POST,
        &format!("/admin/distribution/withdrawals/{id}/approve"),
        DIST_WITHDRAW,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let payout_uri = format!("/admin/distribution/withdrawals/{id}/payout");
    let (r1, r2) = tokio::join!(
        dist_request(
            &env,
            Method::POST,
            &payout_uri,
            DIST_WITHDRAW,
            Some(json!({ "payout_ref": "PAY202612190002" })),
        ),
        dist_request(
            &env,
            Method::POST,
            &payout_uri,
            DIST_WITHDRAW,
            Some(json!({ "payout_ref": "PAY202612190002" })),
        ),
    );
    assert_eq!(r1.0, StatusCode::OK, "{r1:?}");
    assert_eq!(r2.0, StatusCode::OK, "{r2:?}");
    assert_eq!(r1.1["status"], "completed");
    assert_eq!(r2.1["status"], "completed");
    let logs = withdraw_log_actions(&env, id).await;
    assert_eq!(
        logs.iter()
            .filter(|action| *action == "payout_success")
            .count(),
        1,
        "只 1 条打款记录"
    );
    let c = counters(&env, dist_id).await;
    assert_eq!(c.frozen_amount, 0);
    assert_eq!(c.withdrawn_amount, 5000, "余额只扣一次");
    env.cleanup().await;
}

#[tokio::test]
async fn dist_e_20_payout_fail_three_times_no_auto_retry() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, _user, dist_id, _code) = new_distributor(&env, "wd").await;
    set_distributor_counters(&env, dist_id, 5000, 5000, 0, 0).await;
    let (status, created) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/withdrawals",
        &token,
        Some(json!({ "amount": 5000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_i64().unwrap();
    let (status, _) = dist_request(
        &env,
        Method::POST,
        &format!("/admin/distribution/withdrawals/{id}/approve"),
        DIST_WITHDRAW,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for _ in 0..3 {
        let (status, body) = dist_request(
            &env,
            Method::POST,
            &format!("/admin/distribution/withdrawals/{id}/payout-fail"),
            DIST_WITHDRAW,
            Some(json!({ "reason": "银行卡信息有误" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["status"], "approved");
        assert_eq!(body["fail_reason"], "银行卡信息有误");
    }
    let logs = withdraw_log_actions(&env, id).await;
    assert_eq!(
        logs.iter()
            .filter(|action| *action == "payout_fail")
            .count(),
        1,
        "仅记 1 条失败原因"
    );
    let op_fail = op_logs(&env, "distribution.withdraw_payout_fail").await;
    assert_eq!(op_fail.len(), 1);
    let c = counters(&env, dist_id).await;
    assert_eq!(c.frozen_amount, 5000, "失败不解冻不扣款");
    assert_eq!(c.withdrawn_amount, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_n_17_payout_fail_then_manual_repayout_success() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, _user, dist_id, _code) = new_distributor(&env, "wd").await;
    set_distributor_counters(&env, dist_id, 5000, 5000, 0, 0).await;
    let (status, created) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/withdrawals",
        &token,
        Some(json!({ "amount": 5000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_i64().unwrap();
    // 待审核不可直接打款
    let (status, body) = dist_request(
        &env,
        Method::POST,
        &format!("/admin/distribution/withdrawals/{id}/payout"),
        DIST_WITHDRAW,
        Some(json!({ "payout_ref": "PAY-EARLY" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "WITHDRAW_NOT_APPROVED");
    let (status, _) = dist_request(
        &env,
        Method::POST,
        &format!("/admin/distribution/withdrawals/{id}/approve"),
        DIST_WITHDRAW,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // 打款单号必填
    let (status, body) = dist_request(
        &env,
        Method::POST,
        &format!("/admin/distribution/withdrawals/{id}/payout"),
        DIST_WITHDRAW,
        Some(json!({ "payout_ref": "  " })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    // 首次失败
    let (status, failed) = dist_request(
        &env,
        Method::POST,
        &format!("/admin/distribution/withdrawals/{id}/payout-fail"),
        DIST_WITHDRAW,
        Some(json!({ "reason": "收款账户已冻结" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{failed}");
    assert_eq!(failed["status"], "approved");
    assert_eq!(failed["fail_reason"], "收款账户已冻结");
    assert_eq!(counters(&env, dist_id).await.frozen_amount, 5000);
    // 人工重打成功
    let (status, paid) = dist_request(
        &env,
        Method::POST,
        &format!("/admin/distribution/withdrawals/{id}/payout"),
        DIST_WITHDRAW,
        Some(json!({ "payout_ref": "PAY202612190003", "note": "人工重打" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{paid}");
    assert_eq!(paid["status"], "completed");
    assert!(paid["fail_reason"].is_null());
    assert_eq!(paid["payout_ref"], "PAY202612190003");
    let c = counters(&env, dist_id).await;
    assert_eq!(c.frozen_amount, 0);
    assert_eq!(c.withdrawn_amount, 5000);
    let logs = withdraw_log_actions(&env, id).await;
    assert_eq!(
        logs,
        vec!["submit", "approve", "payout_fail", "payout_success"]
    );
    env.cleanup().await;
}

// ======================= 小程序接口 =======================

#[tokio::test]
async fn dist_mini_01_center_overview() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = setup_two_level(&env, 1000, 500, 19800).await;
    settle_fixture(&env, &fixture, 19800).await;
    // 再加一单待结算
    let order_no2 = format!("HP20261219{:08}", USER_SEQ.fetch_add(1, Ordering::SeqCst));
    let _ = snapshot_ok(
        &env,
        &order_no2,
        fixture.buyer_user,
        19800,
        Some(fixture.l1_dist),
        Some(fixture.product_id),
    )
    .await;
    // l1 有下级（再绑一个）
    let (child_token, _child_user) = new_mp_user(&env, "child").await;
    let l1_code: String = sqlx::query_scalar("SELECT dist_code FROM distributor WHERE id = $1")
        .bind(fixture.l1_dist)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &child_token,
        Some(json!({ "dist": l1_code })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, center) = mp_authed(
        &env,
        Method::GET,
        "/mp/distribution/center",
        &fixture.l1_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{center}");
    assert_eq!(center["is_distributor"], true);
    assert_eq!(center["status"], "active");
    assert_eq!(center["total_commission"], 3960);
    assert_eq!(center["settled_commission"], 1980);
    assert_eq!(center["pending_commission"], 1980);
    assert_eq!(center["withdrawable_amount"], 1980);
    assert_eq!(center["direct_count"], 1);
    assert_eq!(center["second_level_count"], 0);
    assert_eq!(center["team_count"], 1);
    assert_eq!(center["parent"]["id"], fixture.l2_dist);
    assert_eq!(center["recent_commissions"].as_array().unwrap().len(), 2);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_mini_02_team_lists() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (a_token, _a_user, a_dist, a_code) = new_distributor(&env, "a").await;
    let (b_token, _b_user, _b_dist, b_code) = new_distributor(&env, "b").await;
    let (c_token, _c_user, _c_dist, _c_code) = new_distributor(&env, "c").await;
    // b、c 绑定 a（深度 1）
    for token in [&b_token, &c_token] {
        let (status, body) = mp_authed(
            &env,
            Method::POST,
            "/mp/distribution/bind",
            token,
            Some(json!({ "dist": a_code })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    // 新用户 d 绑定 b（深度 2）→ a 的二级下级
    let (d_token, _d_user) = new_mp_user(&env, "d").await;
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &d_token,
        Some(json!({ "dist": b_code })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, team) =
        mp_authed(&env, Method::GET, "/mp/distribution/team", &a_token, None).await;
    assert_eq!(status, StatusCode::OK, "{team}");
    assert!(team["parent"].is_null());
    assert_eq!(team["direct_count"], 2);
    assert_eq!(team["second_level_count"], 1);
    assert_eq!(team["team_count"], 3);
    assert_eq!(team["direct_downlines"].as_array().unwrap().len(), 2);
    assert_eq!(team["second_level_downlines"].as_array().unwrap().len(), 1);
    // b 的上级是 a
    let (status, team_b) =
        mp_authed(&env, Method::GET, "/mp/distribution/team", &b_token, None).await;
    assert_eq!(status, StatusCode::OK, "{team_b}");
    assert_eq!(team_b["parent"]["id"], a_dist);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_mini_03_commission_filters() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = setup_one_level(&env, 1000, 19800).await;
    settle_fixture(&env, &fixture, 19800).await;
    // 已入账流水
    let (status, list) = mp_authed(
        &env,
        Method::GET,
        "/mp/distribution/commissions?status=settled",
        &fixture.l1_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], 1);
    assert_eq!(list["items"][0]["status"], "settled");
    // 退款后 status=reversed 命中
    reverse_ok(&env, &fixture.order_no, "RF202612190501", 9900, 19800).await;
    let (status, list) = mp_authed(
        &env,
        Method::GET,
        "/mp/distribution/commissions?status=reversed",
        &fixture.l1_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], 1);
    assert_eq!(list["items"][0]["reversed_amount"], 990);
    let (status, list) = mp_authed(
        &env,
        Method::GET,
        "/mp/distribution/commissions?status=pending",
        &fixture.l1_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], 0);
    let (status, list) = mp_authed(
        &env,
        Method::GET,
        "/mp/distribution/commissions?level=2",
        &fixture.l1_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], 0);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_mini_04_withdrawals_list() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, _user, dist_id, _code) = new_distributor(&env, "wd").await;
    set_distributor_counters(&env, dist_id, 5000, 5000, 0, 0).await;
    let (status, created) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/withdrawals",
        &token,
        Some(json!({ "amount": 1200 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let (status, list) = mp_authed(
        &env,
        Method::GET,
        "/mp/distribution/withdrawals",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], 1);
    assert_eq!(list["items"][0]["withdraw_no"], created["withdraw_no"]);
    assert_eq!(list["items"][0]["status"], "pending");
    assert_eq!(list["withdrawable_amount"], 3800);
    assert_eq!(list["frozen_amount"], 1200);
    env.cleanup().await;
}

#[tokio::test]
async fn dist_mini_05_share_link_and_boundaries() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, _user, _dist, code) = new_distributor(&env, "share").await;
    let root = create_category(&env, &uniq("分享根类"), None).await;
    let leaf = create_category(&env, &uniq("分享叶类"), Some(root)).await;
    let spu = uniq("SPU-");
    let (product_id, _sku) =
        create_publishable_product(&env, &uniq("分享商品"), &spu, leaf, &uniq("SKU-"), 54020).await;
    let (status, body) = dist_request(
        &env,
        Method::PUT,
        &format!("/admin/distribution/rules/{product_id}"),
        DIST_CONFIG,
        Some(json!({ "level1_bps": 1000, "level2_bps": 500 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, share) = mp_authed(
        &env,
        Method::GET,
        &format!("/mp/distribution/share?product_id={product_id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{share}");
    assert_eq!(share["dist_code"], code);
    assert_eq!(share["path"], format!("/p/{spu}"));
    assert_eq!(share["query"], format!("dist={code}"));
    assert_eq!(
        share["link"],
        format!("https://mock.hopemall.local/p/{spu}?dist={code}")
    );
    assert_eq!(share["adapter"], "mock");
    assert_eq!(share["l1_bps"], 1000);
    assert_eq!(share["l2_bps"], 500);
    // 缺 product_id
    let (status, body) = mp_authed(&env, Method::GET, "/mp/distribution/share", &token, None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    // 商品不存在
    let (status, body) = mp_authed(
        &env,
        Method::GET,
        "/mp/distribution/share?product_id=999999",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "PRODUCT_NOT_FOUND");
    // 非分销员首次生成推广链接：自动成为启用分销员并分配推广码
    let (other_token, other_user) = new_mp_user(&env, "other").await;
    let (status, other_share) = mp_authed(
        &env,
        Method::GET,
        &format!("/mp/distribution/share?product_id={product_id}"),
        &other_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{other_share}");
    assert!(other_share["dist_code"].as_str().unwrap().len() >= 4);
    let enrolled: (String, String) =
        sqlx::query_as("SELECT status, dist_code FROM distributor WHERE user_id = $1")
            .bind(other_user)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(enrolled.0, "active");
    assert_eq!(Some(enrolled.1.as_str()), other_share["dist_code"].as_str());
    // 停用分销员
    sqlx::query("UPDATE distributor SET status = 'disabled' WHERE dist_code = $1")
        .bind(&code)
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, body) = mp_authed(
        &env,
        Method::GET,
        &format!("/mp/distribution/share?product_id={product_id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "DISTRIBUTOR_DISABLED");
    env.cleanup().await;
}

#[tokio::test]
async fn dist_c_end_non_distributor_center_and_errors() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, _user) = new_mp_user(&env, "plain").await;
    let (status, center) =
        mp_authed(&env, Method::GET, "/mp/distribution/center", &token, None).await;
    assert_eq!(status, StatusCode::OK, "{center}");
    assert_eq!(center["is_distributor"], false);
    assert_eq!(center["withdrawable_amount"], 0);
    assert!(center["parent"].is_null(), "未绑定用户无上级");
    for (method, uri, body) in [
        (Method::GET, "/mp/distribution/team", None),
        (Method::GET, "/mp/distribution/commissions", None),
        (Method::GET, "/mp/distribution/withdrawals", None),
        (
            Method::POST,
            "/mp/distribution/withdrawals",
            Some(json!({ "amount": 100 })),
        ),
    ] {
        let (status, response) = mp_authed(&env, method, uri, &token, body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri} {response}");
        assert_eq!(response["code"], "NOT_A_DISTRIBUTOR", "{uri}");
    }
    env.cleanup().await;
}

#[tokio::test]
async fn dist_center_bound_non_distributor_returns_parent_only() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_parent_token, parent_user, parent_dist, parent_code) =
        new_distributor(&env, "center-parent").await;
    sqlx::query("UPDATE \"user\" SET nickname = $2 WHERE id = $1")
        .bind(parent_user)
        .bind("中心上级昵称")
        .execute(&env.pool)
        .await
        .unwrap();
    let (child_token, child_user) = new_mp_user(&env, "center-child").await;
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &child_token,
        Some(json!({ "dist": parent_code })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["distributor"].is_null(), "绑定不等于开通分销员");

    let (status, center) = mp_authed(
        &env,
        Method::GET,
        "/mp/distribution/center",
        &child_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{center}");
    assert_eq!(center["is_distributor"], false);
    assert!(center["distributor_id"].is_null());
    assert_eq!(center["withdrawable_amount"], 0);
    assert_eq!(center["parent"]["id"], parent_dist);
    assert_eq!(center["parent"]["user_id"], parent_user);
    assert_eq!(center["parent"]["nickname"], "中心上级昵称");
    assert_eq!(center["parent"]["depth"], 1);
    let child_dist_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM distributor WHERE user_id = $1")
            .bind(child_user)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(child_dist_count, 0, "查询中心不自动开通分销员");

    for (method, uri, body) in [
        (Method::GET, "/mp/distribution/team", None),
        (Method::GET, "/mp/distribution/commissions", None),
        (Method::GET, "/mp/distribution/withdrawals", None),
        (
            Method::POST,
            "/mp/distribution/withdrawals",
            Some(json!({ "amount": 100 })),
        ),
    ] {
        let (status, response) = mp_authed(&env, method, uri, &child_token, body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri} {response}");
        assert_eq!(response["code"], "NOT_A_DISTRIBUTOR", "{uri}");
    }
    env.cleanup().await;
}

// ======================= 03 内部契约与 04 进程内适配 =======================

#[tokio::test]
async fn dist_03_contract_inprocess_gateway_and_resolver() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = setup_one_level(&env, 1000, 19800).await;
    let resolver = SqlDistributorResolver::new(env.pool.clone());
    // buyer 未绑定上级 → None
    assert_eq!(
        resolver
            .resolve_distributor(fixture.buyer_user)
            .await
            .unwrap(),
        None
    );
    // 给 buyer 绑定 l1 后 → 返回 l1 分销员 ID
    let l1_code: String = sqlx::query_scalar("SELECT dist_code FROM distributor WHERE id = $1")
        .bind(fixture.l1_dist)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/distribution/bind",
        &fixture.buyer_token,
        Some(json!({ "dist": l1_code })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        resolver
            .resolve_distributor(fixture.buyer_user)
            .await
            .unwrap(),
        Some(fixture.l1_dist)
    );
    // 进程内佣金网关：snapshot 幂等 + reversal
    let gateway = DistributionCommissionGateway::new(env.distribution.clone());
    let order_no = format!("HP20261219{:08}", USER_SEQ.fetch_add(1, Ordering::SeqCst));
    let request = CommissionSnapshotRequest {
        idempotency_key: format!("snapshot:{order_no}"),
        order_no: order_no.clone(),
        user_id: fixture.buyer_user,
        pay_amount: 19800,
        distributor_id: Some(fixture.l1_dist),
        product_id: Some(fixture.product_id),
    };
    let snap = gateway.snapshot(request.clone()).await.unwrap();
    assert_eq!(snap.l1_amount, 1980);
    let snap2 = gateway.snapshot(request).await.unwrap();
    assert_eq!(snap2.l1_amount, 1980);
    assert_eq!(ledger_rows(&env, &order_no).await.len(), 1);
    gateway
        .reversal(CommissionReversalRequest {
            idempotency_key: "refund:RF-INPROC-1".to_string(),
            order_no: order_no.clone(),
            after_sale_no: None,
            refund_no: "RF-INPROC-1".to_string(),
            refund_amount: 19800,
            pay_amount: 19800,
            refunded_at: Utc::now(),
        })
        .await
        .unwrap();
    let ledgers = ledger_rows(&env, &order_no).await;
    assert_eq!(ledgers[0].status, "reversed");
    assert_eq!(ledgers[0].reversed_amount, 1980);
    let _ = fixture.l2_token;
    env.cleanup().await;
}

#[tokio::test]
async fn dist_internal_endpoints_require_service_token() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let body = json!({
        "idempotency_key": "snapshot:HP2026121900000099",
        "order_no": "HP2026121900000099",
        "user_id": 1,
        "pay_amount": 100,
        "distributor_id": null,
        "product_id": null
    });
    let (status, response) = internal_request(
        &env,
        Method::POST,
        "/internal/commission/snapshot",
        None,
        Some(body.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{response}");
    let (status, response) = internal_request(
        &env,
        Method::POST,
        "/internal/commission/snapshot",
        Some("wrong"),
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{response}");
    let reversal = json!({
        "idempotency_key": "refund:RF-X",
        "order_no": "HP2026121900000099",
        "after_sale_no": null,
        "refund_no": "RF-X",
        "refund_amount": 100,
        "pay_amount": 100,
        "refunded_at": Utc::now().to_rfc3339()
    });
    let (status, response) = internal_request(
        &env,
        Method::POST,
        "/internal/commission/reversal",
        None,
        Some(reversal),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{response}");
    env.cleanup().await;
}

// ======================= 数据库约束与迁移 =======================

#[tokio::test]
async fn dist_db_constraints_and_append_only_logs() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    // ck_rule_sum
    let err = sqlx::query(
        "INSERT INTO product_commission_rule (product_id, level1_bps, level2_bps, updated_by) \
         VALUES (1, 6000, 5000, 1)",
    )
    .execute(&env.pool)
    .await
    .unwrap_err();
    assert!(err.to_string().contains("ck_rule_sum"), "{err}");
    // 创建分销员与关系
    let (_t1, u1, d1, _c1) = new_distributor(&env, "db1").await;
    let (_t2, u2, d2, _c2) = new_distributor(&env, "db2").await;
    // 自绑触发器
    let err = sqlx::query(
        "INSERT INTO distributor_relation (user_id, parent_id, depth, source) VALUES ($1, $2, 1, 'link')",
    )
    .bind(u2)
    .bind(d2)
    .execute(&env.pool)
    .await
    .unwrap_err();
    assert!(err.to_string().contains("self binding"), "{err}");
    // uk_relation_user
    sqlx::query("INSERT INTO distributor_relation (user_id, parent_id, depth, source) VALUES ($1, $2, 1, 'link')")
        .bind(u1)
        .bind(d2)
        .execute(&env.pool)
        .await
        .unwrap();
    let err = sqlx::query("INSERT INTO distributor_relation (user_id, parent_id, depth, source) VALUES ($1, $2, 1, 'link')")
        .bind(u1)
        .bind(d2)
        .execute(&env.pool)
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("uk_relation_user")
            || err.to_string().contains("distributor_relation_pkey"),
        "{err}"
    );
    // depth 只能 1/2
    let (_t3, u3, _d3, _c3) = new_distributor(&env, "db3").await;
    let err = sqlx::query("INSERT INTO distributor_relation (user_id, parent_id, depth, source) VALUES ($1, $2, 3, 'link')")
        .bind(u3)
        .bind(d1)
        .execute(&env.pool)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("ck_relation_depth"), "{err}");
    // uk_commission_key
    sqlx::query(
        "INSERT INTO commission_ledger (order_no, distributor_id, user_id, level, base_amount, rate_bps, amount, idempotency_key) \
         VALUES ('HP2026121900000777', $1, $2, 1, 100, 1000, 10, 'commission:HP2026121900000777:1')",
    )
    .bind(d1)
    .bind(u1)
    .execute(&env.pool)
    .await
    .unwrap();
    let err = sqlx::query(
        "INSERT INTO commission_ledger (order_no, distributor_id, user_id, level, base_amount, rate_bps, amount, idempotency_key) \
         VALUES ('HP2026121900000778', $1, $2, 1, 100, 1000, 10, 'commission:HP2026121900000777:1')",
    )
    .bind(d1)
    .bind(u1)
    .execute(&env.pool)
    .await
    .unwrap_err();
    assert!(err.to_string().contains("uk_commission_key"), "{err}");
    // 提现最低金额与在审唯一
    let err = sqlx::query(
        "INSERT INTO withdraw_order (withdraw_no, distributor_id, user_id, amount, status) \
         VALUES ('WD202612190001', $1, $2, 50, 'pending')",
    )
    .bind(d1)
    .bind(u1)
    .execute(&env.pool)
    .await
    .unwrap_err();
    assert!(err.to_string().contains("ck_withdraw_min"), "{err}");
    sqlx::query(
        "INSERT INTO withdraw_order (withdraw_no, distributor_id, user_id, amount, status) \
         VALUES ('WD202612190002', $1, $2, 500, 'pending')",
    )
    .bind(d1)
    .bind(u1)
    .execute(&env.pool)
    .await
    .unwrap();
    let err = sqlx::query(
        "INSERT INTO withdraw_order (withdraw_no, distributor_id, user_id, amount, status) \
         VALUES ('WD202612190003', $1, $2, 500, 'pending')",
    )
    .bind(d1)
    .bind(u1)
    .execute(&env.pool)
    .await
    .unwrap_err();
    assert!(err.to_string().contains("uk_withdraw_pending"), "{err}");
    // 日志只追加
    let withdraw_id: i64 =
        sqlx::query_scalar("SELECT id FROM withdraw_order WHERE withdraw_no = 'WD202612190002'")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    sqlx::query(
        "INSERT INTO withdraw_log (withdraw_id, action, operator) VALUES ($1, 'submit', 'system')",
    )
    .bind(withdraw_id)
    .execute(&env.pool)
    .await
    .unwrap();
    let err = sqlx::query("UPDATE withdraw_log SET action = 'approve'")
        .execute(&env.pool)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("append-only"), "{err}");
    let err = sqlx::query("DELETE FROM withdraw_log")
        .execute(&env.pool)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("append-only"), "{err}");
    sqlx::query("INSERT INTO bind_log (user_id, parent_id, action, source, operator) VALUES ($1, $2, 'bind', 'link', 'system')")
        .bind(u1)
        .bind(d2)
        .execute(&env.pool)
        .await
        .unwrap();
    let err = sqlx::query("UPDATE bind_log SET operator = 'x'")
        .execute(&env.pool)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("append-only"), "{err}");
    let err = sqlx::query("DELETE FROM bind_log")
        .execute(&env.pool)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("append-only"), "{err}");
    env.cleanup().await;
}

#[tokio::test]
async fn dist_migration_down_then_up_reversible() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let migrations_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("migrations");
    let down = std::fs::read_to_string(
        migrations_dir.join("20261225180000_create_distribution_module.down.sql"),
    )
    .expect("read down migration");
    let up = std::fs::read_to_string(
        migrations_dir.join("20261225180000_create_distribution_module.up.sql"),
    )
    .expect("read up migration");
    let tables = [
        "distributor",
        "distributor_relation",
        "product_commission_rule",
        "commission_snapshot",
        "commission_ledger",
        "commission_reversal",
        "commission_offset",
        "settlement",
        "withdraw_order",
        "withdraw_log",
        "bind_log",
    ];
    sqlx::raw_sql(&down)
        .execute(&env.pool)
        .await
        .expect("execute distribution down migration");
    for table in tables {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM information_schema.tables WHERE table_schema = current_schema() AND table_name = $1)",
        )
        .bind(table)
        .fetch_one(&env.pool)
        .await
        .unwrap();
        assert!(!exists, "down 后表 {table} 应已删除");
    }
    let seq_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = current_schema() AND c.relname = 'withdraw_no_seq')",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(!seq_exists, "down 后序列应已删除");
    sqlx::raw_sql(&up)
        .execute(&env.pool)
        .await
        .expect("execute distribution up migration");
    for table in tables {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM information_schema.tables WHERE table_schema = current_schema() AND table_name = $1)",
        )
        .bind(table)
        .fetch_one(&env.pool)
        .await
        .unwrap();
        assert!(exists, "up 后表 {table} 应存在");
    }
    let trigger_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pg_trigger t JOIN pg_class c ON c.oid = t.tgrelid \
         JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = current_schema() AND NOT t.tgisinternal \
           AND t.tgname IN ('trg_relation_no_self', 'trg_withdraw_log_append_only', \
                            'trg_withdraw_log_no_truncate', 'trg_bind_log_append_only', \
                            'trg_bind_log_no_truncate')",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(trigger_count, 5, "触发器应随 up 恢复");
    let seq_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = current_schema() AND c.relname = 'withdraw_no_seq')",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(seq_exists, "序列应随 up 恢复");
    env.cleanup().await;
}
