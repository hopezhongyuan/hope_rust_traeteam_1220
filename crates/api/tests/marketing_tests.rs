//! 10 营销模块集成测试：覆盖 MKT-N-01..N-16 与 MKT-E-01..E-23 全部断言，
//! 以及 03 → 10 真实契约网关、02 积分同事务、05 素材引用、06 优惠券网关、并发与迁移可逆。

mod common;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::Router;
use chrono::{DateTime, FixedOffset, TimeZone, Utc};
use common::*;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use shop_domain::decoration::CouponGateway;
use shop_domain::order::*;
use shop_infra::marketing::MarketingCouponGateway;
use shop_infra::order::{OrderService, OrderServiceDeps};
use shop_infra::settings::SqlOperationLogGateway;
use tower::ServiceExt;

const MKT_OPS: i64 = 700;
const MKT_READ: &str = "marketing:read";
const MKT_CONFIG: &str = "marketing:config";
const MKT_COUPON: &str = "marketing:coupon";
const MKT_COMMUNITY: &str = "marketing:community";

const ORDER_OPS: i64 = 701;
const ORDER_REFUND: &str = "order:read,order:refund";
const ORDER_SHIP: &str = "order:read,order:ship";

static SEQ: AtomicU64 = AtomicU64::new(0);

fn uniq(prefix: &str) -> String {
    format!("{prefix}{}", SEQ.fetch_add(1, Ordering::SeqCst))
}

fn utc(year: i32, month: u32, day: u32, hour: u32, min: u32, sec: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(year, month, day, hour, min, sec)
        .unwrap()
}

fn beijing(year: i32, month: u32, day: u32, hour: u32, min: u32, sec: u32) -> DateTime<Utc> {
    FixedOffset::east_opt(8 * 3600)
        .unwrap()
        .with_ymd_and_hms(year, month, day, hour, min, sec)
        .unwrap()
        .with_timezone(&Utc)
}

async fn setup_env() -> Option<TestEnv> {
    let env = TestEnv::new().await?;
    env.assets
        .add_asset(501, "https://cdn.example.com/ads/a.png");
    env.assets
        .add_asset(502, "https://cdn.example.com/ads/b.png");
    env.assets
        .add_asset(601, "https://cdn.example.com/community/1.png");
    env.assets
        .add_asset(602, "https://cdn.example.com/community/2.png");
    Some(env)
}

async fn mkt_req(
    env: &TestEnv,
    method: Method,
    uri: &str,
    perms: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    request(env, method, uri, Some((MKT_OPS, perms)), body).await
}

async fn mkt_internal(env: &TestEnv, path: &str, body: Value) -> (StatusCode, Value) {
    internal_request(
        env,
        Method::POST,
        &format!("/internal/marketing/{path}"),
        Some(SERVICE_TOKEN),
        Some(body),
    )
    .await
}

async fn quote(env: &TestEnv, body: Value) -> (StatusCode, Value) {
    mkt_internal(env, "quote", body).await
}

fn quote_body(order_no: &str, user_id: i64, amount: i32, coupon: Option<i64>) -> Value {
    let mut body = json!({
        "idempotency_key": format!("quote:{order_no}"),
        "order_no": order_no,
        "user_id": user_id,
        "items": [{
            "sku_id": 1,
            "product_id": 1,
            "product_name": "测试商品",
            "qty": 1,
            "unit_price_cents": amount,
            "item_amount_cents": amount,
            "exclude_member_discount": false
        }],
        "address": { "receiver": "林小满" }
    });
    if let Some(coupon) = coupon {
        body["coupon_instance_id"] = json!(coupon);
    }
    body
}

async fn paid_req(
    env: &TestEnv,
    order_no: &str,
    user_id: i64,
    pay_amount: i32,
) -> (StatusCode, Value) {
    mkt_internal(
        env,
        "paid",
        json!({
            "idempotency_key": format!("paid:{order_no}"),
            "order_no": order_no,
            "user_id": user_id,
            "pay_amount": pay_amount,
        }),
    )
    .await
}

async fn refund_req(
    env: &TestEnv,
    order_no: &str,
    refund_no: &str,
    user_id: i64,
    amount: i32,
    pay_amount: i32,
    coupon_instance_id: Option<i64>,
) -> (StatusCode, Value) {
    let mut body = json!({
        "idempotency_key": format!("refund:{refund_no}"),
        "order_no": order_no,
        "refund_no": refund_no,
        "after_sale_no": refund_no,
        "user_id": user_id,
        "amount": amount,
        "pay_amount": pay_amount,
    });
    if let Some(coupon) = coupon_instance_id {
        body["coupon_instance_id"] = json!(coupon);
    }
    mkt_internal(env, "refund", body).await
}

async fn create_coupon_ok(env: &TestEnv, body: Value) -> Value {
    let (status, response) = mkt_req(
        env,
        Method::POST,
        "/admin/marketing/coupons",
        MKT_COUPON,
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create coupon failed: {response}");
    response
}

fn fixed_coupon_body(name: &str, amount: i32, threshold: i32, total_qty: i32) -> Value {
    json!({
        "name": name,
        "type": if threshold == 0 { "no_threshold" } else { "full_reduction" },
        "amount": amount,
        "threshold": threshold,
        "valid_type": "fixed",
        "valid_from": "2026-12-01T00:00:00Z",
        "valid_to": "2026-12-31T15:59:59Z",
        "total_qty": total_qty,
        "per_user_limit": 1
    })
}

async fn grant_ok(env: &TestEnv, template_id: i64, user_ids: Vec<i64>) -> Value {
    let (status, response) = mkt_req(
        env,
        Method::POST,
        &format!("/admin/marketing/coupons/{template_id}/grant"),
        MKT_COUPON,
        Some(json!({ "target": "users", "user_ids": user_ids })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "grant failed: {response}");
    response
}

async fn claim(env: &TestEnv, token: &str, template_id: i64) -> (StatusCode, Value) {
    mp_authed(
        env,
        Method::POST,
        &format!("/api/coupons/{template_id}/claim"),
        token,
        None,
    )
    .await
}

async fn my_coupons(env: &TestEnv, token: &str, query: &str) -> (StatusCode, Value) {
    mp_authed(
        env,
        Method::GET,
        &format!("/api/coupons/mine{query}"),
        token,
        None,
    )
    .await
}

async fn ensure_points(env: &TestEnv, user_id: i64, target_points: i32) {
    let order_no = uniq("PTS");
    let (status, body) = paid_req(env, &order_no, user_id, target_points * 100).await;
    assert_eq!(status, StatusCode::OK, "seed points failed: {body}");
    let balance: i64 =
        sqlx::query_scalar("SELECT balance::bigint FROM point_account WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&env.pool)
            .await
            .unwrap_or(0);
    assert!(
        balance >= target_points as i64,
        "seed points insufficient: {balance} < {target_points}"
    );
}

async fn point_balance(env: &TestEnv, user_id: i64) -> i64 {
    sqlx::query_scalar(
        "SELECT COALESCE((SELECT balance FROM point_account WHERE user_id = $1), 0)::bigint",
    )
    .bind(user_id)
    .fetch_one(&env.pool)
    .await
    .unwrap()
}

async fn growth_balance(env: &TestEnv, user_id: i64) -> i32 {
    sqlx::query_scalar(
        "SELECT COALESCE((SELECT balance FROM growth_account WHERE user_id = $1), 0)",
    )
    .bind(user_id)
    .fetch_one(&env.pool)
    .await
    .unwrap()
}

/// 将用户置为指定成长值/等级（模拟历史累计），并同步 02 用户等级快照。
async fn seed_growth(
    env: &TestEnv,
    user_id: i64,
    balance: i32,
    level_id: i64,
    level_value: i16,
    level_name: &str,
) {
    sqlx::query(
        "INSERT INTO growth_account (user_id, level_id, balance, version, created_at, updated_at) \
         VALUES ($1, $2, $3, 0, now(), now()) \
         ON CONFLICT (user_id) DO UPDATE SET level_id = EXCLUDED.level_id, \
         balance = EXCLUDED.balance, updated_at = now()",
    )
    .bind(user_id)
    .bind(level_id)
    .bind(balance)
    .execute(&env.pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE \"user\" SET level_value = $2, level_name = $3, updated_at = now() WHERE id = $1",
    )
    .bind(user_id)
    .bind(level_value)
    .bind(level_name)
    .execute(&env.pool)
    .await
    .unwrap();
}

async fn seed_legacy_exchange_goods(env: &TestEnv, body: Value) -> Value {
    let coupon_template_id = body["coupon_template_id"].as_i64();
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO exchange_goods (name, \"type\", points, stock, coupon_template_id, status) \
         VALUES ($1, $2, $3, $4, $5, 'enabled') RETURNING id",
    )
    .bind(body["name"].as_str().unwrap())
    .bind(body["type"].as_str().unwrap_or("goods"))
    .bind(body["points"].as_i64().unwrap())
    .bind(body["stock"].as_i64().unwrap())
    .bind(coupon_template_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    json!({ "id": id })
}

async fn seed_exchange_test_sku(env: &TestEnv) -> (i64, i64) {
    let suffix = uniq("EXSKU");
    let product_id: i64 = sqlx::query_scalar(
        "INSERT INTO product (spu_code, name, status, created_by, updated_by) \
         VALUES ($1, '兑换校验测试商品', 'on_sale', 1, 1) RETURNING id",
    )
    .bind(format!("SPU-{suffix}"))
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let sku_id: i64 = sqlx::query_scalar(
        "INSERT INTO sku (product_id, code, price_cents, spec_text, created_by, updated_by) \
         VALUES ($1, $2, 1000, '默认', 1, 1) RETURNING id",
    )
    .bind(product_id)
    .bind(format!("C-{suffix}"))
    .fetch_one(&env.pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO inventory_balance (sku_id, on_hand) VALUES ($1, 10)")
        .bind(sku_id)
        .execute(&env.pool)
        .await
        .unwrap();
    (product_id, sku_id)
}

async fn exchange(
    env: &TestEnv,
    token: &str,
    goods_id: i64,
    idempotency_key: &str,
) -> (StatusCode, Value) {
    mp_authed(
        env,
        Method::POST,
        "/api/points/exchanges",
        token,
        Some(json!({ "goods_id": goods_id, "idempotency_key": idempotency_key })),
    )
    .await
}

async fn req_on_router(
    env: &TestEnv,
    router: &Router,
    method: Method,
    uri: &str,
    operator: Option<(i64, &str)>,
    bearer: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some((operator_id, perms)) = operator {
        let token = env.auth_token(operator_id, perms).await;
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    if let Some(token) = bearer {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    let request = if let Some(body) = body {
        builder
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_vec(&body).unwrap()))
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
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).to_string()))
    };
    (status, value)
}

/// 构造 03 订单服务使用进程内真实 10 营销网关的路由（订单其余依赖沿用测试替身）。
fn real_marketing_order_router(env: &TestEnv) -> Router {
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

// =========================================================================
// 03 → 10 契约测试：quote（N-01 / N-13 / E-01 / E-12 / E-22 / N-11）
// =========================================================================

#[tokio::test]
async fn mkt_n01_n11_n13_e01_e12_e22_quote_rules() {
    if !require_env() {
        return;
    }
    let env = setup_env().await.unwrap();
    let (_token_a, gold_user) = mp_login_user(&env, "mkt-q-gold", "13900007001").await;
    let (_token_b, normal_user) = mp_login_user(&env, "mkt-q-normal", "13900007002").await;
    let (_token_c, other_user) = mp_login_user(&env, "mkt-q-other", "13900007003").await;
    // 金卡：成长值 2000，9 折
    seed_growth(&env, gold_user, 2000, 3, 3, "金卡会员").await;

    // 两张满 100 减 10 券分别发给金卡用户与普通用户
    let template = create_coupon_ok(&env, fixed_coupon_body("满100减10", 1000, 10000, 50)).await;
    let template_id = template["id"].as_i64().unwrap();
    assert_eq!(template["type"], "full_reduction");
    let grant = grant_ok(&env, template_id, vec![gold_user, normal_user]).await;
    let instance_ids: Vec<i64> = grant["instance_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_i64().unwrap())
        .collect();
    let (gold_coupon, _normal_coupon) = (instance_ids[0], instance_ids[1]);
    // 再发一张给金卡用户用于 E-01 叠加
    let t2 = create_coupon_ok(&env, fixed_coupon_body("满50减5", 500, 5000, 10)).await;
    let grant2 = grant_ok(&env, t2["id"].as_i64().unwrap(), vec![gold_user]).await;
    let second_coupon = grant2["instance_ids"][0].as_i64().unwrap();

    // N-01：商品 100 元，金卡 9 折，满 100 减 10 → 实付 80.00；折扣 10.00、券 10.00
    let order_no = uniq("MKT-N01-");
    let (status, body) = quote(
        &env,
        quote_body(&order_no, gold_user, 10000, Some(gold_coupon)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["item_amount"], 10000, "{body}");
    assert_eq!(body["member_discount_amount"], 1000, "{body}");
    assert_eq!(body["coupon_discount_amount"], 1000, "{body}");
    assert_eq!(body["pay_amount"], 8000, "{body}");
    assert_eq!(body["coupon_instance_id"], gold_coupon, "{body}");

    // 报价幂等：同键同单返回原结果；同键不同单 409 IDEMPOTENCY_CONFLICT
    let (status, replay) = quote(
        &env,
        quote_body(&order_no, gold_user, 10000, Some(gold_coupon)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{replay}");
    assert_eq!(replay["pay_amount"], 8000);
    let conflict_no = uniq("MKT-N01-X-");
    let (status, conflict) = mkt_internal(
        &env,
        "quote",
        json!({
            "idempotency_key": format!("quote:{order_no}"),
            "order_no": conflict_no,
            "user_id": gold_user,
            "items": [{ "sku_id": 1, "product_id": 1, "qty": 1, "unit_price_cents": 10000, "item_amount_cents": 10000 }]
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{conflict}");
    assert_eq!(conflict["code"], "IDEMPOTENCY_CONFLICT");

    // E-01：已选一张券再选第二张 → 409 COUPON_STACK_FORBIDDEN，只保留首张
    let order_no = uniq("MKT-E01-");
    let mut stack_body = quote_body(&order_no, gold_user, 10000, Some(gold_coupon));
    stack_body["coupon_instance_ids"] = json!([gold_coupon, second_coupon]);
    let (status, body) = quote(&env, stack_body).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "COUPON_STACK_FORBIDDEN");
    assert_eq!(body["details"]["kept_coupon_instance_id"], gold_coupon);
    // 叠加失败不落报价：修正为单张后可正常报价
    let (status, body) = quote(
        &env,
        quote_body(&order_no, gold_user, 10000, Some(gold_coupon)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // E-12：门槛 100，商品 99 → 409 COUPON_THRESHOLD（门槛按商品原价判定）
    let order_no = uniq("MKT-E12-");
    let (status, body) = quote(
        &env,
        quote_body(&order_no, gold_user, 9900, Some(gold_coupon)),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "COUPON_THRESHOLD");

    // N-13：券后金额 5 元，10 元券（普通用户无会员折扣）→ 实付 0.01，不找零
    let big_coupon = create_coupon_ok(&env, fixed_coupon_body("10元无门槛", 1000, 0, 10)).await;
    assert_eq!(big_coupon["type"], "no_threshold");
    let grant = grant_ok(&env, big_coupon["id"].as_i64().unwrap(), vec![normal_user]).await;
    let big_coupon_id = grant["instance_ids"][0].as_i64().unwrap();
    let order_no = uniq("MKT-N13-");
    let (status, body) = quote(
        &env,
        quote_body(&order_no, normal_user, 500, Some(big_coupon_id)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["member_discount_amount"], 0, "{body}");
    assert_eq!(body["pay_amount"], 1, "{body}");
    assert_eq!(body["coupon_discount_amount"], 499, "{body}");

    // E-22：折后金额 0.01 元，券面额 10 元 → 实付 0.01，超出 9.99 不找零、不折现
    let order_no = uniq("MKT-E22-");
    let (status, body) = quote(
        &env,
        quote_body(&order_no, normal_user, 1, Some(big_coupon_id)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["pay_amount"], 1, "{body}");
    assert_eq!(body["coupon_discount_amount"], 0, "{body}");

    // N-11：商品标记不参与折扣：金卡下单该商品原价，其它商品 9 折
    let order_no = uniq("MKT-N11-");
    let n11 = json!({
        "idempotency_key": format!("quote:{order_no}"),
        "order_no": order_no,
        "user_id": gold_user,
        "items": [
            { "sku_id": 1, "product_id": 1, "qty": 1, "unit_price_cents": 10000, "item_amount_cents": 10000, "exclude_member_discount": false },
            { "sku_id": 2, "product_id": 2, "qty": 1, "unit_price_cents": 5000, "item_amount_cents": 5000, "exclude_member_discount": true }
        ]
    });
    let (status, body) = quote(&env, n11).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["item_amount"], 15000, "{body}");
    assert_eq!(body["member_discount_amount"], 1000, "{body}");
    assert_eq!(body["pay_amount"], 14000, "{body}");

    // 物料归属：他人券 404；不存在用户 404；参数校验 400
    let order_no = uniq("MKT-OTH-");
    let (status, body) = quote(
        &env,
        quote_body(&order_no, other_user, 10000, Some(gold_coupon)),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "COUPON_NOT_FOUND");
    let order_no = uniq("MKT-NOU-");
    let (status, body) = quote(&env, quote_body(&order_no, 999_999_999, 10000, None)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "USER_NOT_FOUND");
    let (status, body) = quote(
        &env,
        json!({ "idempotency_key": " ", "order_no": "X1", "user_id": gold_user, "items": [] }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "VALIDATION_ERROR");

    env.cleanup().await;
}

// =========================================================================
// 03 订单全链路 + 真实 10 网关：N-01 / N-02 / N-06 / N-07
// =========================================================================

#[tokio::test]
async fn mkt_order_e2e_real_gateway_quote_paid_refund() {
    if !require_env() {
        return;
    }
    let env = setup_env().await.unwrap();
    let router = real_marketing_order_router(&env);
    // 商品 100 元、库存 5
    let root = create_category(&env, &uniq("营销根类"), None).await;
    let leaf = create_category(&env, &uniq("营销叶类"), Some(root)).await;
    let (_product_id, sku_id) = create_publishable_product(
        &env,
        &uniq("营销测试商品"),
        &uniq("MSPU-"),
        leaf,
        &uniq("MSKU-"),
        10000,
    )
    .await;
    seed_inventory(&env, sku_id, 5).await;
    // 金卡用户（9 折，成长值 2000）
    let (token, user_id) = mp_login_user(&env, "mkt-e2e", "13900007101").await;
    seed_growth(&env, user_id, 2000, 3, 3, "金卡会员").await;
    let (status, address) = req_on_router(
        &env,
        &router,
        Method::POST,
        "/mp/addresses",
        None,
        Some(&token),
        Some(json!({
            "receiver": "林小满", "phone": "13900007101", "province": "浙江省",
            "city": "杭州市", "district": "西湖区", "detail": "文三路 90 号", "is_default": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{address}");
    let address_id = address["id"].as_i64().unwrap();

    // 满 100 减 10 券，用户领取
    let template = create_coupon_ok(&env, fixed_coupon_body("满100减10", 1000, 10000, 100)).await;
    let template_id = template["id"].as_i64().unwrap();
    let (status, claimed) = claim(&env, &token, template_id).await;
    assert_eq!(status, StatusCode::OK, "{claimed}");
    let coupon_id = claimed["instance"]["id"].as_i64().unwrap();
    let coupon_valid_to = claimed["instance"]["valid_to"]
        .as_str()
        .unwrap()
        .to_string();

    // 下单：03 调真实 10 quote → 实付 8000，会员折扣 1000，券抵扣 1000（N-01）
    let (status, order) = req_on_router(
        &env,
        &router,
        Method::POST,
        "/mp/orders",
        None,
        Some(&token),
        Some(json!({
            "sku_id": sku_id, "qty": 1, "address_id": address_id,
            "nonce": unique_nonce(), "coupon_instance_id": coupon_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "submit order failed: {order}");
    assert_eq!(order["item_amount"], 10000, "{order}");
    assert_eq!(order["member_discount_amount"], 1000, "{order}");
    assert_eq!(order["coupon_discount_amount"], 1000, "{order}");
    assert_eq!(order["pay_amount"], 8000, "{order}");
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();
    let item_id = order["items"][0]["id"].as_i64().unwrap();
    // 报价不核销：此时券仍未使用
    let (status, mine) = my_coupons(&env, &token, "?status=unused").await;
    assert_eq!(status, StatusCode::OK, "{mine}");
    assert_eq!(mine["counts"]["unused"], 1, "{mine}");

    // 预支付 + 支付成功回调：03 调真实 10 paid → 返 80 积分（N-02）、成长值 +80、券核销（N-06）
    let (status, prepay) = req_on_router(
        &env,
        &router,
        Method::POST,
        &format!("/mp/orders/{order_id}/pay"),
        None,
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{prepay}");
    let event = PaymentNotifyEvent {
        transaction_id: "4200000000000000000000000010".to_string(),
        out_trade_no: order_no.clone(),
        amount_cents: 8000,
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
    let request = builder
        .header("content-type", "application/json")
        .body(Body::from(notify_body))
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let notify_payload: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(status, StatusCode::OK, "{notify_payload}");
    assert_eq!(notify_payload["order_status"], "paid", "{notify_payload}");

    let points: i64 = sqlx::query_scalar(
        "SELECT COALESCE((SELECT balance FROM point_account WHERE user_id = $1), 0)::bigint",
    )
    .bind(user_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(points, 80, "N-02 返 80 积分");
    assert_eq!(growth_balance(&env, user_id).await, 2080, "N-02 成长值 +80");
    let point_ledger: (String, String, i32) = sqlx::query_as(
        "SELECT biz_type, idempotency_key, change_amount FROM point_ledger WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        point_ledger,
        ("order_award".to_string(), format!("point:{order_no}"), 80)
    );
    let (pay_amount_db, point_awarded): (i32, i32) =
        sqlx::query_as("SELECT pay_amount, point_awarded FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!((pay_amount_db, point_awarded), (8000, 80));

    // N-06：券已使用并绑定订单号；一单一券由 uk_coupon_use 保证
    let (coupon_status, used_order_no): (String, Option<String>) =
        sqlx::query_as("SELECT status, used_order_no FROM coupon_instance WHERE id = $1")
            .bind(coupon_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(coupon_status, "used");
    assert_eq!(used_order_no.as_deref(), Some(order_no.as_str()));
    let (status, mine) = my_coupons(&env, &token, "?status=used").await;
    assert_eq!(status, StatusCode::OK, "{mine}");
    assert_eq!(mine["counts"]["used"], 1, "{mine}");
    // 已使用券不可再次下单（E-03）：直接调 quote 返回 COUPON_USED
    let (status, again) = quote(
        &env,
        quote_body(&uniq("MKT-E03-"), user_id, 10000, Some(coupon_id)),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{again}");
    assert_eq!(again["code"], "COUPON_USED");

    // 完成订单（发货 + 确认收货）后全额退款：03 调真实 10 refund → 券退回未使用且有效期不变（N-07）
    let (status, shipped) = req_on_router(
        &env,
        &router,
        Method::POST,
        &format!("/admin/orders/{order_id}/ship"),
        Some((ORDER_OPS, ORDER_SHIP)),
        None,
        Some(json!({ "company": "顺丰速运", "tracking_no": format!("SF{:010}", order_id) })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{shipped}");
    let (status, confirmed) = req_on_router(
        &env,
        &router,
        Method::POST,
        &format!("/mp/orders/{order_id}/confirm-receipt"),
        None,
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{confirmed}");
    let (status, after_sale) = req_on_router(
        &env,
        &router,
        Method::POST,
        &format!("/mp/orders/{order_id}/after-sales"),
        None,
        Some(&token),
        Some(json!({
            "type": "refund_only",
            "reason": "商品与描述不符",
            "description": "收到后有明显色差",
            "items": [{ "order_item_id": item_id, "qty": 1, "refund_amount": 8000 }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{after_sale}");
    let after_sale_no = after_sale["after_sale_no"].as_str().unwrap().to_string();
    let (status, approved) = req_on_router(
        &env,
        &router,
        Method::POST,
        &format!("/admin/after-sales/{after_sale_no}/approve"),
        Some((ORDER_OPS, ORDER_REFUND)),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{approved}");
    assert_eq!(approved["refund"]["status"], "success", "{approved}");

    let (coupon_status, reserved_order, valid_to): (String, Option<String>, DateTime<Utc>) =
        sqlx::query_as("SELECT status, used_order_no, valid_to FROM coupon_instance WHERE id = $1")
            .bind(coupon_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(coupon_status, "unused", "N-07 券退回未使用");
    assert_eq!(reserved_order, None);
    let claimed_valid_to: DateTime<Utc> = coupon_valid_to.parse().unwrap();
    assert_eq!(valid_to, claimed_valid_to, "N-07 有效期不变");
    // 退款扣回积分与成长值：积分 0，成长值回到 2000
    assert_eq!(point_balance(&env, user_id).await, 0);
    assert_eq!(growth_balance(&env, user_id).await, 2000);
    let ledger: Vec<(String, i32)> = sqlx::query_as(
        "SELECT biz_type, change_amount FROM point_ledger WHERE user_id = $1 ORDER BY id ASC",
    )
    .bind(user_id)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        ledger,
        vec![
            ("order_award".to_string(), 80),
            ("refund_reversal".to_string(), -80)
        ]
    );
    let refund_key: String = sqlx::query_scalar(
        "SELECT idempotency_key FROM point_ledger WHERE user_id = $1 AND change_amount < 0",
    )
    .bind(user_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(refund_key, format!("point_refund:{after_sale_no}"));

    env.cleanup().await;
}

// =========================================================================
// 会员等级、积分规则与会员中心：E-16 / E-17 / N-10 / 权限与操作日志
// =========================================================================

#[tokio::test]
async fn mkt_levels_point_rule_member_center() {
    if !require_env() {
        return;
    }
    let env = setup_env().await.unwrap();
    let (status, levels) =
        mkt_req(&env, Method::GET, "/admin/marketing/levels", MKT_READ, None).await;
    assert_eq!(status, StatusCode::OK, "{levels}");
    let items = levels["items"].as_array().unwrap();
    assert_eq!(items.len(), 4);
    assert_eq!(items[0]["name"], "普通会员");
    assert_eq!(items[0]["threshold"], 0);
    assert_eq!(items[0]["discount_rate"], 10000);
    assert_eq!(items[2]["name"], "金卡会员");
    assert_eq!(items[2]["discount_rate"], 9000);
    assert_eq!(items[2]["discount_label"], "9 折");
    assert!(items[0]["member_count"].as_i64().is_some());

    // 新增等级（成长值阈值 12000、8 折）
    let (status, created) = mkt_req(
        &env,
        Method::POST,
        "/admin/marketing/levels",
        MKT_CONFIG,
        Some(json!({ "name": "黑卡会员", "threshold": 12000, "discount_rate": 8000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let new_id = created["id"].as_i64().unwrap();
    assert_eq!(created["discount_label"], "8 折");
    // 名称唯一
    let (status, dup_name) = mkt_req(
        &env,
        Method::POST,
        "/admin/marketing/levels",
        MKT_CONFIG,
        Some(json!({ "name": "金卡会员", "threshold": 13000, "discount_rate": 8000 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{dup_name}");
    assert_eq!(dup_name["code"], "LEVEL_NAME_DUPLICATE");
    // E-16：等级阈值重复 → 409 LEVEL_THRESHOLD_DUPLICATE
    let (status, dup) = mkt_req(
        &env,
        Method::POST,
        "/admin/marketing/levels",
        MKT_CONFIG,
        Some(json!({ "name": "重复阈值", "threshold": 500, "discount_rate": 9500 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{dup}");
    assert_eq!(dup["code"], "LEVEL_THRESHOLD_DUPLICATE");
    // E-17：折扣率 110%（11000 万分比）→ 400，超出 0–100%
    let (status, bad_rate) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/levels/{new_id}"),
        MKT_CONFIG,
        Some(json!({ "discount_rate": 11000 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad_rate}");
    assert_eq!(bad_rate["code"], "VALIDATION_ERROR");
    assert_eq!(bad_rate["field"], "discount_rate");
    // 编辑等级：折扣率与阈值更新
    let (status, updated) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/levels/{new_id}"),
        MKT_CONFIG,
        Some(json!({ "discount_rate": 7500, "threshold": 15000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["discount_rate"], 7500);
    assert_eq!(updated["discount_label"], "7.5 折");
    assert_eq!(updated["threshold"], 15000);

    // 权限：只读账号不能新增等级 → 403 且写失败日志；配置账号不能发券 → 403
    let (status, denied) = mkt_req(
        &env,
        Method::POST,
        "/admin/marketing/levels",
        MKT_READ,
        Some(json!({ "name": "越权等级", "threshold": 30000, "discount_rate": 8000 })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
    assert_eq!(denied["code"], "FORBIDDEN");
    let denied_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE module = 'marketing' AND action = 'level.create' \
         AND result = 0 AND error_code = 'FORBIDDEN'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(denied_logs, 1, "E-11 类：越权写失败日志");
    let cfg_actor = 702;
    let (status, denied_coupon) = request(
        &env,
        Method::POST,
        "/admin/marketing/coupons",
        Some((cfg_actor, MKT_CONFIG)),
        Some(fixed_coupon_body("越权券", 100, 0, 10)),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied_coupon}");
    let read_only_list = request(
        &env,
        Method::GET,
        "/admin/marketing/coupons",
        Some((cfg_actor, MKT_CONFIG)),
        None,
    )
    .await;
    assert_eq!(
        read_only_list.0,
        StatusCode::FORBIDDEN,
        "{}",
        read_only_list.1
    );
    // 成功操作日志（对象、前后值、操作人）
    let op_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE module = 'marketing' AND action = 'level.update' AND result = 1",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(op_logs, 1);

    // 积分规则：默认 1.0；改为 0.5 生效；非法比例 400
    let (status, rule) = mkt_req(
        &env,
        Method::GET,
        "/admin/marketing/points/rule",
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rule}");
    assert_eq!(rule["ratio"], 1.0);
    assert_eq!(rule["ratio_tenths"], 10);
    let (status, bad) = mkt_req(
        &env,
        Method::PUT,
        "/admin/marketing/points/rule",
        MKT_CONFIG,
        Some(json!({ "ratio": 1.25 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    assert_eq!(bad["field"], "ratio");
    let (status, bad) = mkt_req(
        &env,
        Method::PUT,
        "/admin/marketing/points/rule",
        MKT_CONFIG,
        Some(json!({ "ratio": 11 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");

    // N-10：成长值 480（普通），支付 30 元 → 成长值 510，升级银卡，流水 2 条
    let (token, user_id) = mp_login_user(&env, "mkt-n10", "13900007201").await;
    let (status, first) = paid_req(&env, &uniq("N10A-"), user_id, 48000).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(growth_balance(&env, user_id).await, 480);
    // 保持比例 1.0 以核对 30 元 → 30 积分、成长值 +30
    let (status, second) = paid_req(&env, &uniq("N10B-"), user_id, 3000).await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(second["points_awarded"], 30);
    assert_eq!(growth_balance(&env, user_id).await, 510);
    assert_eq!(point_balance(&env, user_id).await, 510);
    let (level_value, level_name): (i16, String) =
        sqlx::query_as("SELECT level_value, level_name FROM \"user\" WHERE id = $1")
            .bind(user_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(
        (level_value, level_name.as_str()),
        (2, "银卡会员"),
        "N-10 升级银卡"
    );
    let (status, ledger) =
        mp_authed(&env, Method::GET, "/api/member/growth-ledger", &token, None).await;
    assert_eq!(status, StatusCode::OK, "{ledger}");
    assert_eq!(ledger["total"], 2);
    assert_eq!(ledger["growth_value"], 510);
    assert_eq!(ledger["level_name"], "银卡会员");
    let rows = ledger["items"].as_array().unwrap();
    assert_eq!(rows[0]["change_value"], 30);
    assert_eq!(rows[0]["balance_after"], 510);
    assert_eq!(rows[0]["level_before"], "普通会员");
    assert_eq!(rows[0]["level_after"], "银卡会员");
    assert_eq!(rows[1]["change_value"], 480);
    assert_eq!(rows[1]["level_after"], "普通会员");
    assert_eq!(rows[0]["source"], "order");

    // 会员中心：等级、折扣、成长值、下一等级与积分余额
    let (status, center) = mp_authed(&env, Method::GET, "/api/member/center", &token, None).await;
    assert_eq!(status, StatusCode::OK, "{center}");
    assert_eq!(center["level"]["name"], "银卡会员");
    assert_eq!(center["level"]["discount_rate"], 9500);
    assert_eq!(center["level"]["discount_label"], "9.5 折");
    assert_eq!(center["growth_value"], 510);
    assert_eq!(center["points_balance"], 510);
    assert_eq!(center["next_level"]["name"], "金卡会员");
    assert_eq!(center["next_level"]["points_needed"], 1490);

    // 积分返还比例调为 0.5 后生效：实付 80 元 → 40 积分
    let (status, rule) = mkt_req(
        &env,
        Method::PUT,
        "/admin/marketing/points/rule",
        MKT_CONFIG,
        Some(json!({ "ratio": 0.5 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rule}");
    assert_eq!(rule["ratio"], 0.5);
    assert_eq!(rule["ratio_tenths"], 5);
    let (status, half) = paid_req(&env, &uniq("N10H-"), user_id, 8000).await;
    assert_eq!(status, StatusCode::OK, "{half}");
    assert_eq!(half["points_awarded"], 40);

    // 普通用户（无成长账户）会员中心默认普通会员
    let (_t2, plain_user) = mp_login_user(&env, "mkt-plain", "13900007202").await;
    let (status, plain_center) =
        mp_authed(&env, Method::GET, "/api/member/center", &_t2, None).await;
    assert_eq!(status, StatusCode::OK, "{plain_center}");
    assert_eq!(plain_center["level"]["name"], "普通会员");
    assert_eq!(plain_center["growth_value"], 0);
    assert_eq!(plain_center["next_level"]["name"], "银卡会员");
    let _ = plain_user;

    env.cleanup().await;
}

// =========================================================================
// 支付回调幂等（E-07）、退款累计扣回/差额补足（E-08）、降级（N-15）与退券幂等（E-13）
// =========================================================================

#[tokio::test]
async fn mkt_paid_idempotency_e07_and_refund_e08_n15() {
    if !require_env() {
        return;
    }
    let env = setup_env().await.unwrap();
    let (_token, user_id) = mp_login_user(&env, "mkt-paid", "13900007301").await;

    // E-07：同一支付回调重复 3 次，积分与成长值只返一次
    let order_no = uniq("MKT-E07-");
    let (status, first) = paid_req(&env, &order_no, user_id, 8000).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["points_awarded"], 80);
    assert_eq!(first["idempotent"], false);
    for _ in 0..2 {
        let (status, replay) = paid_req(&env, &order_no, user_id, 8000).await;
        assert_eq!(status, StatusCode::OK, "{replay}");
        assert_eq!(replay["points_awarded"], 80);
        assert_eq!(replay["idempotent"], true);
    }
    assert_eq!(point_balance(&env, user_id).await, 80);
    assert_eq!(growth_balance(&env, user_id).await, 80);
    let growth_ledger_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM growth_ledger WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    let point_ledger_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM point_ledger WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!((growth_ledger_count, point_ledger_count), (1, 1));
    // 同订单不同幂等键 → 409 IDEMPOTENCY_CONFLICT
    let (status, conflict) = mkt_internal(
        &env,
        "paid",
        json!({
            "idempotency_key": "other-key",
            "order_no": order_no,
            "user_id": user_id,
            "pay_amount": 8000
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{conflict}");
    assert_eq!(conflict["code"], "IDEMPOTENCY_CONFLICT");

    // E-08：退款两次，按退款占实付比例扣回，不超过原返还积分，全额时差额补足
    let order_no = uniq("MKT-E08-");
    let (status, _) = paid_req(&env, &order_no, user_id, 8000).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(point_balance(&env, user_id).await, 160);
    let r1 = uniq("RF1-");
    let (status, refund1) = refund_req(&env, &order_no, &r1, user_id, 3000, 8000, None).await;
    assert_eq!(status, StatusCode::OK, "{refund1}");
    assert_eq!(refund1["idempotent"], false);
    // 3000/8000 × 80 = 30 分
    assert_eq!(refund1["points_reversed"], 30);
    assert_eq!(refund1["growth_reversed"], 30);
    assert_eq!(point_balance(&env, user_id).await, 130);
    // 重复同一退款单号 → 幂等不重复扣回
    let (status, replay) = refund_req(&env, &order_no, &r1, user_id, 3000, 8000, None).await;
    assert_eq!(status, StatusCode::OK, "{replay}");
    assert_eq!(replay["idempotent"], true);
    assert_eq!(point_balance(&env, user_id).await, 130);
    // 第二次退款（非整除金额），最后再退剩余 1 分差额补足至原返还积分
    let r2 = uniq("RF2-");
    let (status, refund2) = refund_req(&env, &order_no, &r2, user_id, 3333, 8000, None).await;
    assert_eq!(status, StatusCode::OK, "{refund2}");
    // 累计退款 6333/8000 × 80 = 63.33 → 63，delta = 63 - 30 = 33
    assert_eq!(refund2["points_reversed"], 33);
    let r3 = uniq("RF3-");
    let (status, refund3) = refund_req(&env, &order_no, &r3, user_id, 1667, 8000, None).await;
    assert_eq!(status, StatusCode::OK, "{refund3}");
    // 全额退款：差额补足至 80，delta = 80 - 63 = 17
    assert_eq!(refund3["points_reversed"], 17);
    assert_eq!(
        point_balance(&env, user_id).await,
        80,
        "退完全部只扣回原返还 80"
    );
    let (status, excess) = refund_req(&env, &order_no, &uniq("RFX-"), user_id, 1, 8000, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{excess}");
    assert_eq!(excess["code"], "REFUND_EXCEEDS_PAID");
    let (status, missing) = refund_req(
        &env,
        &uniq("NOORDER-"),
        &uniq("RFM-"),
        user_id,
        1,
        8000,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");
    assert_eq!(missing["code"], "MARKETING_ORDER_NOT_FOUND");

    // 扣至 0 为止：积分已被消费时退款不扣为负
    let (_t_spend, spender) = mp_login_user(&env, "mkt-spend", "13900007302").await;
    let spend_order = uniq("MKT-SPEND-");
    let (status, _) = paid_req(&env, &spend_order, spender, 8000).await;
    assert_eq!(status, StatusCode::OK);
    sqlx::query("UPDATE point_account SET balance = 10 WHERE user_id = $1")
        .bind(spender)
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, partial) =
        refund_req(&env, &spend_order, &uniq("RFS-"), spender, 8000, 8000, None).await;
    assert_eq!(status, StatusCode::OK, "{partial}");
    // 应扣回 80，但余额仅 10 → 实际扣回 10，余额 0
    assert_eq!(partial["points_reversed"], 10);
    assert_eq!(point_balance(&env, spender).await, 0);

    // N-15：金卡累计成长值 2000，订单退款 200 元 → 成长值 −200 至 1800，重算降为银卡，流水记录前后等级
    let (_t_gold, gold) = mp_login_user(&env, "mkt-n15", "13900007303").await;
    let gold_order = uniq("MKT-N15-");
    let (status, _) = paid_req(&env, &gold_order, gold, 20000).await;
    assert_eq!(status, StatusCode::OK);
    seed_growth(&env, gold, 2000, 3, 3, "金卡会员").await;
    let (status, refunded) =
        refund_req(&env, &gold_order, &uniq("RFN15-"), gold, 20000, 20000, None).await;
    assert_eq!(status, StatusCode::OK, "{refunded}");
    assert_eq!(refunded["growth_reversed"], 200);
    assert_eq!(growth_balance(&env, gold).await, 1800);
    let (level_value, level_name): (i16, String) =
        sqlx::query_as("SELECT level_value, level_name FROM \"user\" WHERE id = $1")
            .bind(gold)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(
        (level_value, level_name.as_str()),
        (2, "银卡会员"),
        "N-15 降级银卡"
    );
    let (change_value, balance_after, before, after): (i32, i32, String, String) = sqlx::query_as(
        "SELECT change_value, balance_after, level_before, level_after FROM growth_ledger \
         WHERE user_id = $1 AND source = 'refund' ORDER BY id DESC LIMIT 1",
    )
    .bind(gold)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(change_value, -200);
    assert_eq!(balance_after, 1800);
    assert_eq!((before.as_str(), after.as_str()), ("金卡会员", "银卡会员"));

    // E-13：券已使用订单退款后再次退券幂等，券不重复退回
    let (_t_e13, e13_user) = mp_login_user(&env, "mkt-e13", "13900007304").await;
    let e13_template = create_coupon_ok(&env, fixed_coupon_body("E13 退券券", 1000, 0, 10)).await;
    let e13_template_id = e13_template["id"].as_i64().unwrap();
    let e13_grant = grant_ok(&env, e13_template_id, vec![e13_user]).await;
    let e13_coupon = e13_grant["instance_ids"][0].as_i64().unwrap();
    let e13_valid_to: DateTime<Utc> =
        sqlx::query_scalar("SELECT valid_to FROM coupon_instance WHERE id = $1")
            .bind(e13_coupon)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    let e13_order = uniq("MKT-E13-");
    let (status, e13_quote) = quote(
        &env,
        quote_body(&e13_order, e13_user, 5000, Some(e13_coupon)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{e13_quote}");
    assert_eq!(e13_quote["pay_amount"], 4000);
    let (status, e13_paid) = paid_req(&env, &e13_order, e13_user, 4000).await;
    assert_eq!(status, StatusCode::OK, "{e13_paid}");
    let e13_status: String = sqlx::query_scalar("SELECT status FROM coupon_instance WHERE id = $1")
        .bind(e13_coupon)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(e13_status, "used", "E-13 前置：券已核销");
    let e13_r1 = uniq("RFE13A-");
    let (status, e13_refund1) = refund_req(
        &env,
        &e13_order,
        &e13_r1,
        e13_user,
        2000,
        4000,
        Some(e13_coupon),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{e13_refund1}");
    assert_eq!(e13_refund1["coupon_returned"], true, "E-13 原券未过期退回");
    // 同一退款单号重放：幂等返回首次结果，券不重复退回
    let (status, e13_replay) = refund_req(
        &env,
        &e13_order,
        &e13_r1,
        e13_user,
        2000,
        4000,
        Some(e13_coupon),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{e13_replay}");
    assert_eq!(e13_replay["idempotent"], true);
    assert_eq!(e13_replay["coupon_returned"], true);
    // 新退款单号再次传入原券：券已非 used，不再退回（coupon_returned=false）
    let e13_r2 = uniq("RFE13B-");
    let (status, e13_refund2) = refund_req(
        &env,
        &e13_order,
        &e13_r2,
        e13_user,
        2000,
        4000,
        Some(e13_coupon),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{e13_refund2}");
    assert_eq!(e13_refund2["coupon_returned"], false, "E-13 券不重复退回");
    let (e13_after, e13_order_no, e13_valid_after): (String, Option<String>, DateTime<Utc>) =
        sqlx::query_as("SELECT status, used_order_no, valid_to FROM coupon_instance WHERE id = $1")
            .bind(e13_coupon)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(e13_after, "unused", "E-13 券保持未使用");
    assert_eq!(e13_order_no, None);
    assert_eq!(e13_valid_after, e13_valid_to, "E-13 有效期不变");
    let e13_grants: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM coupon_grant WHERE instance_id = $1")
            .bind(e13_coupon)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(e13_grants, 1, "E-13 不重复发放");

    env.cleanup().await;
}

// =========================================================================
// D-10-01 回归：已核销券退款时已过期 → 退款成功（不 500）、券 expired 且保留使用痕迹、
// coupon_returned=false、积分/成长值正常扣回、marketing_refund 落库、重放幂等
// =========================================================================

#[tokio::test]
async fn mkt_refund_expired_coupon_d10_01() {
    if !require_env() {
        return;
    }
    let env = setup_env().await.unwrap();
    env.marketing_clock.set(utc(2026, 12, 19, 2, 0, 0));
    let (token, user_id) = mp_login_user(&env, "mkt-d10-01", "13900007305").await;

    // 领取后 1 天有效：2026-12-19 10:00（北京时间）领取并核销，valid_to = 2026-12-20 02:00 UTC
    let template = create_coupon_ok(
        &env,
        json!({
            "name": "D10-01 过期退券券",
            "amount": 1000,
            "threshold": 0,
            "valid_type": "relative",
            "valid_days": 1,
            "total_qty": 10,
            "per_user_limit": 1
        }),
    )
    .await;
    let template_id = template["id"].as_i64().unwrap();
    let (status, claimed) = claim(&env, &token, template_id).await;
    assert_eq!(status, StatusCode::OK, "{claimed}");
    let coupon_id = claimed["instance"]["id"].as_i64().unwrap();
    let coupon_valid_to: DateTime<Utc> =
        sqlx::query_scalar("SELECT valid_to FROM coupon_instance WHERE id = $1")
            .bind(coupon_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();

    // 订单实付 4000 分：成长值 +40、积分 +40，券核销为 used 并绑定订单号
    let order_no = uniq("MKT-D1001-");
    let (status, quoted) = quote(&env, quote_body(&order_no, user_id, 5000, Some(coupon_id))).await;
    assert_eq!(status, StatusCode::OK, "{quoted}");
    assert_eq!(quoted["pay_amount"], 4000);
    let (status, paid) = paid_req(&env, &order_no, user_id, 4000).await;
    assert_eq!(status, StatusCode::OK, "{paid}");
    assert_eq!(paid["points_awarded"], 40);
    let (coupon_status, used_order_no, used_at): (String, Option<String>, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT status, used_order_no, used_at FROM coupon_instance WHERE id = $1")
            .bind(coupon_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(coupon_status, "used", "D-10-01 前置：券已核销");
    assert_eq!(used_order_no.as_deref(), Some(order_no.as_str()));
    assert!(used_at.is_some());
    assert_eq!(growth_balance(&env, user_id).await, 40);
    assert_eq!(point_balance(&env, user_id).await, 40);

    // 推进到券过期后（2026-12-21 10:00 北京时间）发起全额退款：必须 200 成功（修复前撞约束 500 并整笔回滚）
    env.marketing_clock.set(beijing(2026, 12, 21, 10, 0, 0));
    let refund_no = uniq("RFD1001-");
    let (status, refunded) = refund_req(
        &env,
        &order_no,
        &refund_no,
        user_id,
        4000,
        4000,
        Some(coupon_id),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "D-10-01 过期券退款不得 500: {refunded}"
    );
    assert_eq!(refunded["idempotent"], false);
    assert_eq!(refunded["coupon_returned"], false, "过期券不返还");
    assert_eq!(refunded["growth_reversed"], 40, "成长值正常扣回");
    assert_eq!(refunded["points_reversed"], 40, "积分正常扣回");

    // 券落库 expired 且保留 used_order_no/used_at 使用痕迹（审计可追溯）
    let (coupon_status, used_order_no_after, used_at_after, valid_to_after): (
        String,
        Option<String>,
        Option<DateTime<Utc>>,
        DateTime<Utc>,
    ) = sqlx::query_as(
        "SELECT status, used_order_no, used_at, valid_to FROM coupon_instance WHERE id = $1",
    )
    .bind(coupon_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(coupon_status, "expired", "过期券状态为 expired");
    assert_eq!(
        used_order_no_after.as_deref(),
        Some(order_no.as_str()),
        "保留核销订单号审计痕迹"
    );
    assert_eq!(used_at_after, used_at, "保留核销时间审计痕迹");
    assert_eq!(valid_to_after, coupon_valid_to, "有效期不变");

    // 积分与成长值已正常扣回，流水幂等键与退款单号一致
    assert_eq!(growth_balance(&env, user_id).await, 0);
    assert_eq!(point_balance(&env, user_id).await, 0);
    let (g_change, g_balance_after, g_key): (i32, i32, String) = sqlx::query_as(
        "SELECT change_value, balance_after, idempotency_key FROM growth_ledger \
         WHERE user_id = $1 AND source = 'refund'",
    )
    .bind(user_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!((g_change, g_balance_after), (-40, 0));
    assert_eq!(g_key, format!("growth_refund:{refund_no}"));
    let (p_biz, p_change, p_balance_after, p_key): (String, i32, i32, String) = sqlx::query_as(
        "SELECT biz_type, change_amount, balance_after, idempotency_key FROM point_ledger \
         WHERE user_id = $1 AND change_amount < 0",
    )
    .bind(user_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        (p_biz.as_str(), p_change, p_balance_after),
        ("refund_reversal", -40, 0)
    );
    assert_eq!(p_key, format!("point_refund:{refund_no}"));

    // marketing_refund 落库、marketing_order 累计扣回
    let (r_amount, r_growth, r_points, r_returned): (i32, i32, i32, bool) = sqlx::query_as(
        "SELECT amount, growth_reversed, points_reversed, coupon_returned \
         FROM marketing_refund WHERE refund_no = $1",
    )
    .bind(&refund_no)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        (r_amount, r_growth, r_points, r_returned),
        (4000, 40, 40, false)
    );
    let (o_refunded, o_growth, o_points): (i32, i32, i32) = sqlx::query_as(
        "SELECT refunded_amount, growth_reversed, points_reversed \
         FROM marketing_order WHERE order_no = $1",
    )
    .bind(&order_no)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!((o_refunded, o_growth, o_points), (4000, 40, 40));

    // 重放同一退款单号：幂等返回首次结果，不再新增流水/退款记录，券状态与使用痕迹不变
    let (status, replay) = refund_req(
        &env,
        &order_no,
        &refund_no,
        user_id,
        4000,
        4000,
        Some(coupon_id),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "D-10-01 重放应幂等: {replay}");
    assert_eq!(replay["idempotent"], true);
    assert_eq!(replay["coupon_returned"], false);
    assert_eq!(replay["growth_reversed"], 40);
    assert_eq!(replay["points_reversed"], 40);
    let refund_rows: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM marketing_refund WHERE order_no = $1")
            .bind(&order_no)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    let growth_rows: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM growth_ledger WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    let point_rows: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM point_ledger WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!((refund_rows, growth_rows, point_rows), (1, 2, 2));
    let (coupon_status, used_order_no_replay): (String, Option<String>) =
        sqlx::query_as("SELECT status, used_order_no FROM coupon_instance WHERE id = $1")
            .bind(coupon_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(coupon_status, "expired");
    assert_eq!(used_order_no_replay.as_deref(), Some(order_no.as_str()));
    assert_eq!(growth_balance(&env, user_id).await, 0);
    assert_eq!(point_balance(&env, user_id).await, 0);

    env.marketing_clock.set(utc(2026, 12, 19, 2, 0, 0));
    env.cleanup().await;
}

// =========================================================================
// 积分兑换：N-03 / N-04 / N-14 / E-04 / E-23 与幂等
// =========================================================================

#[tokio::test]
async fn mkt_exchange_n03_n04_n14_e04_e23() {
    if !require_env() {
        return;
    }
    let env = setup_env().await.unwrap();
    let template = create_coupon_ok(&env, fixed_coupon_body("10元券", 1000, 0, 100)).await;
    let template_id = template["id"].as_i64().unwrap();
    let coupon_goods = seed_legacy_exchange_goods(
        &env,
        json!({
            "name": "10 元无门槛券",
            "type": "coupon",
            "points": 300,
            "stock": 5,
            "coupon_template_id": template_id
        }),
    )
    .await;
    let goods = seed_legacy_exchange_goods(
        &env,
        json!({ "name": "定制帆布袋", "type": "goods", "points": 200, "stock": 5 }),
    )
    .await;
    let cheap = seed_legacy_exchange_goods(
        &env,
        json!({ "name": "积分小礼品", "type": "goods", "points": 100, "stock": 5 }),
    )
    .await;
    let expensive = seed_legacy_exchange_goods(
        &env,
        json!({ "name": "高分商品", "type": "goods", "points": 200, "stock": 5 }),
    )
    .await;
    // 非法创建：未绑 SKU 400；券类缺模板 400；券模板不存在 404；库存负 400
    let (_product_id, valid_sku_id) = seed_exchange_test_sku(&env).await;
    let (status, unbound) = mkt_req(
        &env,
        Method::POST,
        "/admin/marketing/exchange-goods",
        MKT_CONFIG,
        Some(json!({ "name": "未绑定新品", "type": "goods", "points": 10, "stock": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{unbound}");
    assert_eq!(unbound["field"], "sku_id");
    let (status, bad) = mkt_req(
        &env,
        Method::POST,
        "/admin/marketing/exchange-goods",
        MKT_CONFIG,
        Some(json!({ "name": "缺模板", "type": "coupon", "sku_id": valid_sku_id, "points": 10, "stock": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    assert_eq!(bad["field"], "coupon_template_id", "{bad}");
    let (status, bad) = mkt_req(
        &env,
        Method::POST,
        "/admin/marketing/exchange-goods",
        MKT_CONFIG,
        Some(json!({ "name": "不存在模板", "type": "coupon", "sku_id": valid_sku_id, "points": 10, "stock": 1, "coupon_template_id": 999999 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{bad}");
    let (status, bad) = mkt_req(
        &env,
        Method::POST,
        "/admin/marketing/exchange-goods",
        MKT_CONFIG,
        Some(json!({ "name": "负库存", "type": "goods", "sku_id": valid_sku_id, "points": 10, "stock": -1 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    assert_eq!(bad["field"], "stock", "{bad}");
    // 编辑上下架
    let (status, disabled) = mkt_req(
        &env,
        Method::PATCH,
        &format!(
            "/admin/marketing/exchange-goods/{}",
            expensive["id"].as_i64().unwrap()
        ),
        MKT_CONFIG,
        Some(json!({ "status": "disabled" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{disabled}");
    assert_eq!(disabled["status"], "disabled");
    let (status, reenabled) = mkt_req(
        &env,
        Method::PATCH,
        &format!(
            "/admin/marketing/exchange-goods/{}",
            expensive["id"].as_i64().unwrap()
        ),
        MKT_CONFIG,
        Some(json!({ "status": "enabled" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reenabled}");

    // 用户 A：500 积分
    let (token_a, user_a) = mp_login_user(&env, "mkt-ex-a", "13900007401").await;
    ensure_points(&env, user_a, 500).await;
    // 积分商城展示启用商品（含库存）
    let (status, mall) = mp_authed(&env, Method::GET, "/api/points/goods", &token_a, None).await;
    assert_eq!(status, StatusCode::OK, "{mall}");
    let mall_ids: Vec<i64> = mall["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_i64().unwrap())
        .collect();
    assert!(mall_ids.contains(&goods["id"].as_i64().unwrap()));
    assert!(mall_ids.contains(&coupon_goods["id"].as_i64().unwrap()));
    assert_eq!(mall["items"][0]["exchangeable"], true);

    // N-03：积分 500，兑换 10 元券需 300 分 → 扣 300，剩 200，券发放到我的券
    let key_n03 = uniq("EXN03-");
    let (status, result) = exchange(
        &env,
        &token_a,
        coupon_goods["id"].as_i64().unwrap(),
        &key_n03,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["points_spent"], 300);
    assert_eq!(result["points_balance"], 200);
    let order = &result["order"];
    assert_eq!(order["status"], "completed");
    assert_eq!(order["goods_type"], "coupon");
    assert_eq!(order["points"], 300);
    assert!(order["exchange_no"]
        .as_str()
        .unwrap()
        .starts_with("EX20261219"));
    assert_eq!(order["coupon"]["name"], "10元券");
    assert_eq!(order["coupon"]["status"], "unused");
    assert_eq!(order["coupon"]["valid_from"], "2026-12-01T08:00:00+08:00");
    let exchange_no = order["exchange_no"].as_str().unwrap().to_string();
    let (status, mine) = my_coupons(&env, &token_a, "?status=unused").await;
    assert_eq!(status, StatusCode::OK, "{mine}");
    assert_eq!(mine["counts"]["unused"], 1, "N-03 券发放到我的券");
    assert_eq!(mine["items"][0]["template_name"], "10元券");
    assert_eq!(mine["items"][0]["channel"], "exchange");
    let (issued, template_remaining, compat_stock): (i32, i32, i32) = sqlx::query_as(
        "SELECT t.issued_qty, t.total_qty - t.issued_qty, g.stock \
         FROM coupon_template t, exchange_goods g WHERE t.id = $1 AND g.id = $2",
    )
    .bind(template_id)
    .bind(coupon_goods["id"].as_i64().unwrap())
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        (issued, template_remaining, compat_stock),
        (1, 99, 5),
        "未绑 SKU 券类占用券模板发放量（余量 100→99），不扣 exchange_goods.stock 兼容列"
    );

    // 幂等：同幂等键重复提交返回同一兑换单，不重复扣积分/库存/发券
    let (status, replay) = exchange(
        &env,
        &token_a,
        coupon_goods["id"].as_i64().unwrap(),
        &key_n03,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{replay}");
    assert_eq!(replay["order"]["id"], order["id"]);
    assert_eq!(replay["points_spent"], 300);
    assert_eq!(point_balance(&env, user_a).await, 200);
    let a_coupons: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM coupon_instance WHERE user_id = $1")
            .bind(user_a)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(a_coupons, 1);

    // N-04：积分 500，兑换商品需 200 分、库存 5 → 扣 200，库存 4，兑换单已完成
    let (status, result) = exchange(
        &env,
        &token_a,
        goods["id"].as_i64().unwrap(),
        &uniq("EXN04-"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["points_spent"], 200);
    assert_eq!(result["points_balance"], 0);
    assert_eq!(result["order"]["goods_type"], "goods");
    assert_eq!(result["order"]["status"], "completed");
    assert_eq!(point_balance(&env, user_a).await, 200 - 200);
    let cheap_stock: i32 = sqlx::query_scalar("SELECT stock FROM exchange_goods WHERE id = $1")
        .bind(cheap["id"].as_i64().unwrap())
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(cheap_stock, 5);
    let (goods_stock, template_stock): (i32, i32) = sqlx::query_as(
        "SELECT g.stock, t.issued_qty FROM exchange_goods g, coupon_template t WHERE g.id = $1 AND t.id = $2",
    )
    .bind(goods["id"].as_i64().unwrap())
    .bind(template_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        (goods_stock, template_stock),
        (4, 1),
        "商品兑换不占用券发放量"
    );

    // E-23：兑换单已提交成功 → 撤销 409 EXCHANGE_FINAL，积分、库存、流水均不变
    let points_before = point_balance(&env, user_a).await;
    let (status, cancel) = mp_authed(
        &env,
        Method::POST,
        &format!("/api/points/exchanges/{exchange_no}/cancel"),
        &token_a,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{cancel}");
    assert_eq!(cancel["code"], "EXCHANGE_FINAL");
    assert_eq!(point_balance(&env, user_a).await, points_before);
    let (issued_after, coupon_goods_stock): (i32, i32) = sqlx::query_as(
        "SELECT t.issued_qty, g.stock FROM coupon_template t, exchange_goods g WHERE t.id = $1 AND g.id = $2",
    )
    .bind(template_id)
    .bind(coupon_goods["id"].as_i64().unwrap())
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!((issued_after, coupon_goods_stock), (1, 5));
    let exchange_ledgers: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM point_ledger WHERE user_id = $1 AND biz_type = 'exchange'",
    )
    .bind(user_a)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        exchange_ledgers, 2,
        "两次兑换各一条流水，撤销不产生反向流水"
    );
    let ledger_key: String = sqlx::query_scalar(
        "SELECT idempotency_key FROM point_ledger WHERE user_id = $1 AND biz_type = 'exchange' \
         AND biz_id = $2",
    )
    .bind(user_a)
    .bind(&exchange_no)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(ledger_key, format!("exchange:{exchange_no}"));

    // 兑换记录分页与详情；他人兑换单不可见；撤销不存在的单 404
    let (status, list) =
        mp_authed(&env, Method::GET, "/api/points/exchanges", &token_a, None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], 2);
    assert_eq!(list["items"][0]["goods_name"], "定制帆布袋");
    let (status, detail) = mp_authed(
        &env,
        Method::GET,
        &format!("/api/points/exchanges/{exchange_no}"),
        &token_a,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["coupon"]["name"], "10元券");
    let (token_b, _user_b) = mp_login_user(&env, "mkt-ex-b", "13900007402").await;
    let (status, other_detail) = mp_authed(
        &env,
        Method::GET,
        &format!("/api/points/exchanges/{exchange_no}"),
        &token_b,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{other_detail}");
    let (status, other_cancel) = mp_authed(
        &env,
        Method::POST,
        &format!("/api/points/exchanges/{exchange_no}/cancel"),
        &token_b,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{other_cancel}");

    // N-14：积分 100，兑换 100 分商品 → 扣至 0，兑换成功
    let (token_c, user_c) = mp_login_user(&env, "mkt-ex-c", "13900007403").await;
    ensure_points(&env, user_c, 100).await;
    let (status, result) = exchange(
        &env,
        &token_c,
        cheap["id"].as_i64().unwrap(),
        &uniq("EXN14-"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["points_spent"], 100);
    assert_eq!(result["points_balance"], 0);
    assert_eq!(point_balance(&env, user_c).await, 0);
    let stock: i32 = sqlx::query_scalar("SELECT stock FROM exchange_goods WHERE id = $1")
        .bind(cheap["id"].as_i64().unwrap())
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(stock, 4);

    // E-04：积分 100，兑换 200 分商品 → 409 POINTS_INSUFFICIENT，不生成兑换单、库存与积分不变
    let (token_d, user_d) = mp_login_user(&env, "mkt-ex-d", "13900007404").await;
    ensure_points(&env, user_d, 100).await;
    let (status, insufficient) = exchange(
        &env,
        &token_d,
        expensive["id"].as_i64().unwrap(),
        &uniq("EXE04-"),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{insufficient}");
    assert_eq!(insufficient["code"], "POINTS_INSUFFICIENT");
    assert_eq!(point_balance(&env, user_d).await, 100);
    let orders: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM exchange_order WHERE user_id = $1")
        .bind(user_d)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(orders, 0, "E-04 不生成兑换单");
    let expensive_row: (i32, i32) =
        sqlx::query_as("SELECT stock, points FROM exchange_goods WHERE id = $1")
            .bind(expensive["id"].as_i64().unwrap())
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(expensive_row, (5, 200), "失败不扣库存");
    let failed_rows: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM exchange_order WHERE status = 'failed'")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(failed_rows, 0, "整单回滚，不落半成品");
    // 空幂等键 400；不存在商品 404
    let (status, bad) = exchange(&env, &token_c, expensive["id"].as_i64().unwrap(), "  ").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    let (status, missing) = exchange(&env, &token_c, 999_999_999, &uniq("EXM-")).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");
    assert_eq!(missing["code"], "EXCHANGE_GOODS_NOT_FOUND");

    // 后台兑换记录筛选
    let (status, admin_list) = mkt_req(
        &env,
        Method::GET,
        &format!("/admin/marketing/exchanges?user_id={user_a}"),
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{admin_list}");
    assert_eq!(admin_list["total"], 2);
    assert!(admin_list["items"][0]["user_no"]
        .as_str()
        .unwrap()
        .starts_with('U'));
    let (status, admin_goods) = mkt_req(
        &env,
        Method::GET,
        "/admin/marketing/exchange-goods?type=goods",
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{admin_goods}");
    assert_eq!(admin_goods["total"], 3);

    env.cleanup().await;
}

// =========================================================================
// 兑换并发：E-05（库存 1 两人并发）与 E-06（积分 300 并发两次兑换 300）
// =========================================================================

#[tokio::test]
async fn mkt_exchange_concurrency_e05_e06() {
    if !require_env() {
        return;
    }
    let env = setup_env().await.unwrap();
    let goods = seed_legacy_exchange_goods(
        &env,
        json!({ "name": "限量商品", "type": "goods", "points": 200, "stock": 1 }),
    )
    .await;
    let goods_id = goods["id"].as_i64().unwrap();
    let (token_a, user_a) = mp_login_user(&env, "mkt-e05-a", "13900007501").await;
    let (token_b, user_b) = mp_login_user(&env, "mkt-e05-b", "13900007502").await;
    ensure_points(&env, user_a, 500).await;
    ensure_points(&env, user_b, 500).await;

    // E-05：库存 1，两人并发兑换 → 仅 1 单成功，另 1 单 409，积分只扣一次
    let key_a = uniq("EXE05A-");
    let key_b = uniq("EXE05B-");
    let (res_a, res_b) = tokio::join!(
        exchange(&env, &token_a, goods_id, &key_a),
        exchange(&env, &token_b, goods_id, &key_b)
    );
    let statuses = [res_a.0, res_b.0];
    let ok_count = statuses.iter().filter(|s| **s == StatusCode::OK).count();
    assert_eq!(
        ok_count, 1,
        "E-05 仅 1 单成功: {:?} / {:?}",
        res_a.1, res_b.1
    );
    let loser = if res_a.0 == StatusCode::OK {
        &res_b
    } else {
        &res_a
    };
    assert_eq!(loser.0, StatusCode::CONFLICT, "{}", loser.1);
    assert_eq!(loser.1["code"], "EXCHANGE_STOCK_INSUFFICIENT");
    let orders: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM exchange_order WHERE goods_id = $1")
        .bind(goods_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(orders, 1, "E-05 仅 1 张兑换单");
    let total_points = point_balance(&env, user_a).await + point_balance(&env, user_b).await;
    assert_eq!(total_points, 800, "E-05 积分合计只扣 200");
    let stock: i32 = sqlx::query_scalar("SELECT stock FROM exchange_goods WHERE id = $1")
        .bind(goods_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(stock, 0);

    // E-06：积分 300，并发两次兑换 300 → 仅 1 次成功，积分不为负
    let goods2 = seed_legacy_exchange_goods(
        &env,
        json!({ "name": "并发积分商品", "type": "goods", "points": 300, "stock": 5 }),
    )
    .await;
    let goods2_id = goods2["id"].as_i64().unwrap();
    let (token_c, user_c) = mp_login_user(&env, "mkt-e06", "13900007503").await;
    ensure_points(&env, user_c, 300).await;
    let key_1 = uniq("EXE06A-");
    let key_2 = uniq("EXE06B-");
    let (res_1, res_2) = tokio::join!(
        exchange(&env, &token_c, goods2_id, &key_1),
        exchange(&env, &token_c, goods2_id, &key_2)
    );
    let ok_count = [res_1.0, res_2.0]
        .iter()
        .filter(|s| **s == StatusCode::OK)
        .count();
    assert_eq!(
        ok_count, 1,
        "E-06 仅 1 次成功: {:?} / {:?}",
        res_1.1, res_2.1
    );
    let loser = if res_1.0 == StatusCode::OK {
        &res_2
    } else {
        &res_1
    };
    assert_eq!(loser.0, StatusCode::CONFLICT, "{}", loser.1);
    assert_eq!(loser.1["code"], "POINTS_INSUFFICIENT");
    assert_eq!(
        point_balance(&env, user_c).await,
        0,
        "E-06 积分不为负且扣至 0"
    );
    let c_orders: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM exchange_order WHERE user_id = $1")
            .bind(user_c)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(c_orders, 1);
    let stock2: i32 = sqlx::query_scalar("SELECT stock FROM exchange_goods WHERE id = $1")
        .bind(goods2_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(stock2, 4, "失败单库存回滚");
    let negative_ledgers: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM point_ledger WHERE user_id = $1 AND balance_after < 0",
    )
    .bind(user_c)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(negative_ledgers, 0);

    env.cleanup().await;
}

// =========================================================================
// 优惠券：模板 CRUD、发放、领券中心、我的券、有效期 N-08 / E-02 / E-20 / E-11
// =========================================================================

#[tokio::test]
async fn mkt_coupon_admin_claim_expire_n08_e02_e11_e20() {
    if !require_env() {
        return;
    }
    let env = setup_env().await.unwrap();
    let (token_1, user_1) = mp_login_user(&env, "mkt-cpn-1", "13900007601").await;
    let (token_2, user_2) = mp_login_user(&env, "mkt-cpn-2", "13900007602").await;
    let (token_3, user_3) = mp_login_user(&env, "mkt-cpn-3", "13900007603").await;

    // 创建校验：面额 0 / 有效天数 0 / 总量 0 / 固定日期缺失 / 门槛为负 → 400
    for (body, field) in [
        (
            json!({ "name": "坏券", "amount": 0, "threshold": 0, "valid_type": "relative", "valid_days": 7, "total_qty": 10 }),
            "amount",
        ),
        (
            json!({ "name": "坏券", "amount": 100, "threshold": 0, "valid_type": "relative", "valid_days": 0, "total_qty": 10 }),
            "valid_days",
        ),
        (
            json!({ "name": "坏券", "amount": 100, "threshold": 0, "valid_type": "relative", "valid_days": 7, "total_qty": 0 }),
            "total_qty",
        ),
        (
            json!({ "name": "坏券", "amount": 100, "threshold": 0, "valid_type": "fixed", "total_qty": 10 }),
            "valid_from",
        ),
        (
            json!({ "name": "坏券", "amount": 100, "threshold": -1, "valid_type": "relative", "valid_days": 7, "total_qty": 10 }),
            "threshold",
        ),
    ] {
        let (status, bad) = mkt_req(
            &env,
            Method::POST,
            "/admin/marketing/coupons",
            MKT_COUPON,
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(bad["field"], field, "{bad}");
    }
    // 门槛为 0 即无门槛券：即使传 full_reduction 也归一为 no_threshold
    let normalized = create_coupon_ok(
        &env,
        json!({
            "name": "零门槛", "type": "full_reduction", "amount": 100, "threshold": 0,
            "valid_type": "fixed", "valid_from": "2026-12-01T00:00:00Z",
            "valid_to": "2026-12-31T15:59:59Z", "total_qty": 10
        }),
    )
    .await;
    assert_eq!(normalized["type"], "no_threshold");
    assert_eq!(normalized["state"], "active");

    // N-08：领取后 7 天有效（相对有效期），第 7 天允许使用，第 8 天不可用
    let relative = create_coupon_ok(
        &env,
        json!({
            "name": "领取后7天", "amount": 100, "threshold": 0, "valid_type": "relative",
            "valid_days": 7, "total_qty": 10, "per_user_limit": 1
        }),
    )
    .await;
    let relative_id = relative["id"].as_i64().unwrap();
    assert_eq!(relative["state"], "active");
    let (status, claimed) = claim(&env, &token_1, relative_id).await;
    assert_eq!(status, StatusCode::OK, "{claimed}");
    let relative_coupon = claimed["instance"]["id"].as_i64().unwrap();
    assert_eq!(claimed["instance"]["status"], "unused");
    assert_eq!(
        claimed["instance"]["valid_from"],
        "2026-12-19T10:00:00+08:00"
    );
    assert_eq!(claimed["instance"]["valid_to"], "2026-12-26T10:00:00+08:00");
    assert_eq!(claimed["remaining_qty"], 9);
    // 每人限领 1：再次领取 409 COUPON_LIMIT_EXCEEDED
    let (status, limit) = claim(&env, &token_1, relative_id).await;
    assert_eq!(status, StatusCode::CONFLICT, "{limit}");
    assert_eq!(limit["code"], "COUPON_LIMIT_EXCEEDED");

    // 第 7 天（2026-12-26 10:00 北京时间）：允许使用
    env.marketing_clock.set(beijing(2026, 12, 26, 10, 0, 0));
    let (status, day7) = quote(
        &env,
        quote_body(&uniq("MKT-N08-D7-"), user_1, 1000, Some(relative_coupon)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "第 7 天应允许使用: {day7}");
    assert_eq!(day7["coupon_discount_amount"], 100);
    assert_eq!(day7["pay_amount"], 900);
    // 第 8 天（2026-12-27 10:00 北京时间）：不可用 409 COUPON_EXPIRED，并惰性落库为已过期
    env.marketing_clock.set(beijing(2026, 12, 27, 10, 0, 0));
    let (status, day8) = quote(
        &env,
        quote_body(&uniq("MKT-N08-D8-"), user_1, 1000, Some(relative_coupon)),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "第 8 天不可用: {day8}");
    assert_eq!(day8["code"], "COUPON_EXPIRED");
    let (status, mine) = my_coupons(&env, &token_1, "").await;
    assert_eq!(status, StatusCode::OK, "{mine}");
    assert_eq!(mine["counts"]["expired"], 1, "{mine}");
    assert_eq!(mine["counts"]["unused"], 0, "{mine}");
    let db_status: String = sqlx::query_scalar("SELECT status FROM coupon_instance WHERE id = $1")
        .bind(relative_coupon)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(db_status, "expired");
    // 恢复测试时钟
    env.marketing_clock.set(utc(2026, 12, 19, 2, 0, 0));

    // 已过期固定日期券：E-02 下单使用 → 409 COUPON_EXPIRED，不可选
    let expired_template = create_coupon_ok(
        &env,
        json!({
            "name": "已过期固定券", "amount": 500, "threshold": 0, "valid_type": "fixed",
            "valid_from": "2026-12-01T00:00:00Z", "valid_to": "2026-12-10T15:59:59Z",
            "total_qty": 10
        }),
    )
    .await;
    assert_eq!(expired_template["state"], "ended");
    // 已过期模板不可再发放
    let (status, expired_grant) = mkt_req(
        &env,
        Method::POST,
        &format!(
            "/admin/marketing/coupons/{}/grant",
            expired_template["id"].as_i64().unwrap()
        ),
        MKT_COUPON,
        Some(json!({ "target": "users", "user_ids": [user_2] })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{expired_grant}");
    assert_eq!(expired_grant["code"], "COUPON_EXPIRED");
    // 回到有效期内领取固定日期券，再推进到过期后下单 → E-02 409 COUPON_EXPIRED，不可选
    env.marketing_clock.set(beijing(2026, 12, 5, 10, 0, 0));
    let (status, claimed_expired) =
        claim(&env, &token_2, expired_template["id"].as_i64().unwrap()).await;
    assert_eq!(status, StatusCode::OK, "{claimed_expired}");
    let expired_coupon = claimed_expired["instance"]["id"].as_i64().unwrap();
    env.marketing_clock.set(beijing(2026, 12, 15, 10, 0, 0));
    let (status, expired) = quote(
        &env,
        quote_body(&uniq("MKT-E02-"), user_2, 1000, Some(expired_coupon)),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{expired}");
    assert_eq!(expired["code"], "COUPON_EXPIRED");
    env.marketing_clock.set(utc(2026, 12, 19, 2, 0, 0));

    // 定向发放：指定用户 + 每人限领校验 + 不存在用户 400
    let limited = create_coupon_ok(
        &env,
        json!({
            "name": "限领一张", "amount": 300, "threshold": 0, "valid_type": "fixed",
            "valid_from": "2026-12-01T00:00:00Z", "valid_to": "2026-12-31T15:59:59Z",
            "total_qty": 2, "per_user_limit": 1
        }),
    )
    .await;
    let limited_id = limited["id"].as_i64().unwrap();
    let granted = grant_ok(&env, limited_id, vec![user_1, user_2]).await;
    assert_eq!(granted["granted"], 2);
    assert_eq!(granted["skipped"], 0);
    assert_eq!(granted["instance_ids"].as_array().unwrap().len(), 2);
    // 每人限领：再次定向发放同一用户 → 409 COUPON_LIMIT_EXCEEDED
    let (status, limit) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/coupons/{limited_id}/grant"),
        MKT_COUPON,
        Some(json!({ "target": "users", "user_ids": [user_1] })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{limit}");
    assert_eq!(limit["code"], "COUPON_LIMIT_EXCEEDED");
    // 不存在用户 400 且不产生部分发放
    let (status, missing) = mkt_req(
        &env,
        Method::POST,
        &format!(
            "/admin/marketing/coupons/{}/grant",
            template_id_of(&normalized)
        ),
        MKT_COUPON,
        Some(json!({ "target": "users", "user_ids": [user_1, 999_999_999] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{missing}");
    assert_eq!(missing["field"], "user_ids");
    let normalized_row: (i32, i32) =
        sqlx::query_as("SELECT issued_qty, total_qty FROM coupon_template WHERE id = $1")
            .bind(template_id_of(&normalized))
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(normalized_row.0, 0, "不存在用户整单回滚，不占用发放量");

    // 全部用户发放：仅启用用户且未达每人限领；已发满的模板无剩余可发用户 → 409
    let all_template = create_coupon_ok(
        &env,
        json!({
            "name": "全员券", "amount": 200, "threshold": 0, "valid_type": "relative",
            "valid_days": 3, "total_qty": 100, "per_user_limit": 1
        }),
    )
    .await;
    let all_id = all_template["id"].as_i64().unwrap();
    let (status, all_granted) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/coupons/{all_id}/grant"),
        MKT_COUPON,
        Some(json!({ "target": "all" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{all_granted}");
    assert_eq!(all_granted["granted"], 3, "已登录的 3 个启用用户各发 1 张");
    // 再发一次：全部已达限领 → 409
    let (status, none_left) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/coupons/{all_id}/grant"),
        MKT_COUPON,
        Some(json!({ "target": "all" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{none_left}");

    // 更新：发放总量低于已发放 → 409 TOTAL_QTY_BELOW_ISSUED；正常编辑生效
    let (status, below) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/coupons/{limited_id}"),
        MKT_COUPON,
        Some(json!({ "total_qty": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{below}");
    assert_eq!(below["code"], "TOTAL_QTY_BELOW_ISSUED");
    assert_eq!(below["field"], "total_qty");
    let (status, updated) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/coupons/{limited_id}"),
        MKT_COUPON,
        Some(json!({ "name": "限领一张改名", "total_qty": 2, "amount": 400 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["name"], "限领一张改名");
    assert_eq!(updated["amount"], 400);
    assert_eq!(updated["remaining_qty"], 0);
    assert_eq!(updated["issued_qty"], 2);
    assert_eq!(updated["used_count"], 0);

    // E-20：券发放量领完 → 继续领取 409 COUPON_SOLD_OUT，已领不受影响（领券中心置灰）
    let (status, sold_out) = claim(&env, &token_3, limited_id).await;
    assert_eq!(status, StatusCode::CONFLICT, "{sold_out}");
    assert_eq!(sold_out["code"], "COUPON_SOLD_OUT");
    let (status, center) =
        mp_authed(&env, Method::GET, "/api/coupons/center", &token_3, None).await;
    assert_eq!(status, StatusCode::OK, "{center}");
    let limited_item = center["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["template_id"].as_i64() == Some(limited_id))
        .expect("sold out coupon still listed");
    assert_eq!(limited_item["sold_out"], true);
    assert_eq!(limited_item["claimable"], false);
    assert_eq!(limited_item["remaining_qty"], 0);
    // 已领用户不受影响：券仍为未使用
    let (status, mine) = my_coupons(&env, &token_1, "?status=unused").await;
    assert_eq!(status, StatusCode::OK, "{mine}");
    assert_eq!(
        mine["counts"]["unused"], 2,
        "相对券已过期，限领券与全员券仍可用"
    );

    // 停用/启用：停用后领券中心不可见、领取 409 COUPON_OFF_SHELF、发放 409；启用恢复
    let toggle = create_coupon_ok(
        &env,
        json!({
            "name": "可停用券", "amount": 100, "threshold": 0, "valid_type": "relative",
            "valid_days": 5, "total_qty": 5
        }),
    )
    .await;
    let toggle_id = toggle["id"].as_i64().unwrap();
    let (status, disabled) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/coupons/{toggle_id}/disable"),
        MKT_COUPON,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{disabled}");
    assert_eq!(disabled["status"], "disabled");
    assert_eq!(disabled["state"], "disabled");
    let (status, off_shelf) = claim(&env, &token_3, toggle_id).await;
    assert_eq!(status, StatusCode::CONFLICT, "{off_shelf}");
    assert_eq!(off_shelf["code"], "COUPON_OFF_SHELF");
    let (status, off_shelf) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/coupons/{toggle_id}/grant"),
        MKT_COUPON,
        Some(json!({ "target": "users", "user_ids": [user_3] })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{off_shelf}");
    assert_eq!(off_shelf["code"], "COUPON_OFF_SHELF");
    let (status, center) =
        mp_authed(&env, Method::GET, "/api/coupons/center", &token_3, None).await;
    assert_eq!(status, StatusCode::OK, "{center}");
    assert!(center["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|item| item["template_id"].as_i64() != Some(toggle_id)));
    let (status, enabled) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/coupons/{toggle_id}/enable"),
        MKT_COUPON,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{enabled}");
    assert_eq!(enabled["status"], "enabled");
    // 领券中心展示可领券且剩余量正确
    let (status, center) =
        mp_authed(&env, Method::GET, "/api/coupons/center", &token_3, None).await;
    assert_eq!(status, StatusCode::OK, "{center}");
    let toggle_item = center["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["template_id"].as_i64() == Some(toggle_id))
        .unwrap();
    assert_eq!(toggle_item["claimable"], true);
    assert_eq!(toggle_item["remaining_qty"], 5);
    assert_eq!(toggle_item["claimed_count"], 0);
    let (status, claimed) = claim(&env, &token_3, toggle_id).await;
    assert_eq!(status, StatusCode::OK, "{claimed}");
    assert_eq!(claimed["remaining_qty"], 4);
    let (status, center) =
        mp_authed(&env, Method::GET, "/api/coupons/center", &token_3, None).await;
    assert_eq!(status, StatusCode::OK, "{center}");
    let toggle_item = center["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["template_id"].as_i64() == Some(toggle_id))
        .unwrap();
    assert_eq!(toggle_item["limit_reached"], true);
    assert_eq!(toggle_item["claimable"], false);

    // 发放记录后台筛选：渠道 grant / claim、模板、用户
    let (status, grants) = mkt_req(
        &env,
        Method::GET,
        &format!("/admin/marketing/coupon-grants?template_id={limited_id}&channel=grant"),
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{grants}");
    assert_eq!(grants["total"], 2);
    assert_eq!(grants["items"][0]["channel"], "grant");
    assert_eq!(grants["items"][0]["operator"], "测试账号700");
    assert_eq!(grants["items"][0]["status"], "unused");
    assert!(grants["items"][0]["user_no"]
        .as_str()
        .unwrap()
        .starts_with('U'));
    let (status, claim_grants) = mkt_req(
        &env,
        Method::GET,
        &format!("/admin/marketing/coupon-grants?template_id={toggle_id}&channel=claim"),
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{claim_grants}");
    assert_eq!(claim_grants["total"], 1);
    assert_eq!(claim_grants["items"][0]["operator"], "system");

    // 我的券分栏筛选与非法状态
    let (status, used_tab) = my_coupons(&env, &token_1, "?status=used").await;
    assert_eq!(status, StatusCode::OK, "{used_tab}");
    assert_eq!(used_tab["items"].as_array().unwrap().len(), 0);
    assert_eq!(used_tab["counts"]["total"], 3);
    let (status, bad) = my_coupons(&env, &token_1, "?status=bogus").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");

    // 模板列表筛选与状态
    let (status, list) = mkt_req(
        &env,
        Method::GET,
        "/admin/marketing/coupons?state=ended",
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert!(list["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|item| item["state"] == "ended"));
    let (status, detail) = mkt_req(
        &env,
        Method::GET,
        &format!("/admin/marketing/coupons/{limited_id}"),
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["issued_qty"], 2);

    // E-11：无 marketing:coupon 权限调用发券 → 403，不发放，写失败日志（对象、操作人、错误码）
    let coupon_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM coupon_instance")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    let (status, denied) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/coupons/{toggle_id}/grant"),
        MKT_READ,
        Some(json!({ "target": "users", "user_ids": [user_3] })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
    assert_eq!(denied["code"], "FORBIDDEN");
    let coupon_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM coupon_instance")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(coupon_after, coupon_before, "E-11 不发放");
    let failed_log: (i64, String, String) = sqlx::query_as(
        "SELECT actor_id, action, error_code FROM operation_log \
         WHERE module = 'marketing' AND action = 'coupon.grant' AND result = 0 ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        failed_log,
        (MKT_OPS, "coupon.grant".to_string(), "FORBIDDEN".to_string())
    );
    // 成功发券操作日志也留痕
    let grant_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE module = 'marketing' AND action = 'coupon.grant' AND result = 1",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(grant_logs, 2, "两次成功发放（定向 + 全员）各一条操作日志");

    env.cleanup().await;
}

fn template_id_of(item: &Value) -> i64 {
    item["id"].as_i64().unwrap()
}

// =========================================================================
// 优惠券并发：E-20 超发、同人并发领取、E-21 同券并发核销
// =========================================================================

#[tokio::test]
async fn mkt_coupon_concurrency_overissue_same_user_and_e21() {
    if !require_env() {
        return;
    }
    let env = setup_env().await.unwrap();
    // 1) 券超发：总量 1，两人并发领取 → 仅 1 人成功，另 1 个 409 COUPON_SOLD_OUT
    let one = create_coupon_ok(
        &env,
        json!({
            "name": "仅一张", "amount": 500, "threshold": 0, "valid_type": "relative",
            "valid_days": 7, "total_qty": 1, "per_user_limit": 1
        }),
    )
    .await;
    let one_id = one["id"].as_i64().unwrap();
    let (tok_a, _ua) = mp_login_user(&env, "mkt-c-a", "13900007701").await;
    let (tok_b, _ub) = mp_login_user(&env, "mkt-c-b", "13900007702").await;
    let (ra, rb) = tokio::join!(claim(&env, &tok_a, one_id), claim(&env, &tok_b, one_id));
    assert_eq!(
        [ra.0, rb.0]
            .iter()
            .filter(|s| **s == StatusCode::OK)
            .count(),
        1,
        "并发超发保护: {:?} / {:?}",
        ra.1,
        rb.1
    );
    let loser = if ra.0 == StatusCode::OK { &rb } else { &ra };
    assert_eq!(loser.0, StatusCode::CONFLICT, "{}", loser.1);
    assert_eq!(loser.1["code"], "COUPON_SOLD_OUT");
    let (issued, instance_count): (i32, i64) = sqlx::query_as(
        "SELECT (SELECT issued_qty FROM coupon_template WHERE id = $1), \
         (SELECT COUNT(*) FROM coupon_instance WHERE template_id = $1)",
    )
    .bind(one_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!((issued, instance_count), (1, 1), "不超发、不多发实例");
    let losers_coupons: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM coupon_instance WHERE template_id = $1 AND user_id IN ($2, $3)",
    )
    .bind(one_id)
    .bind(_ua)
    .bind(_ub)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(losers_coupons, 1);

    // 2) 同人并发领取：总量 10、每人限领 1，同一用户并发 3 次 → 仅 1 次成功
    let multi = create_coupon_ok(
        &env,
        json!({
            "name": "同人并发", "amount": 200, "threshold": 0, "valid_type": "relative",
            "valid_days": 7, "total_qty": 10, "per_user_limit": 1
        }),
    )
    .await;
    let multi_id = multi["id"].as_i64().unwrap();
    let (tok_c, user_c) = mp_login_user(&env, "mkt-c-c", "13900007703").await;
    let (r1, r2, r3) = tokio::join!(
        claim(&env, &tok_c, multi_id),
        claim(&env, &tok_c, multi_id),
        claim(&env, &tok_c, multi_id)
    );
    let results = [r1, r2, r3];
    assert_eq!(
        results.iter().filter(|(s, _)| *s == StatusCode::OK).count(),
        1,
        "同人并发只成功一次: {:?}",
        results
            .iter()
            .map(|(s, b)| (*s, b.clone()))
            .collect::<Vec<_>>()
    );
    for (status, body) in &results {
        if *status != StatusCode::OK {
            assert_eq!(*status, StatusCode::CONFLICT, "{body}");
            assert_eq!(body["code"], "COUPON_LIMIT_EXCEEDED");
        }
    }
    let (claimed_qty, my_count): (i32, i64) = sqlx::query_as(
        "SELECT (SELECT claimed_qty FROM coupon_claim_counter WHERE template_id = $1 AND user_id = $2), \
         (SELECT COUNT(*) FROM coupon_instance WHERE template_id = $1 AND user_id = $2)",
    )
    .bind(multi_id)
    .bind(user_c)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!((claimed_qty, my_count), (1, 1));
    let issued_multi: i32 =
        sqlx::query_scalar("SELECT issued_qty FROM coupon_template WHERE id = $1")
            .bind(multi_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(issued_multi, 1);

    // 3) E-21：同一张券被两个订单并发提交核销 → 仅一单成功，另一单 409 COUPON_USED，券不重复使用
    let (tok_u, user_u) = mp_login_user(&env, "mkt-c-use", "13900007704").await;
    let use_template = create_coupon_ok(
        &env,
        json!({
            "name": "并发核销券", "amount": 1000, "threshold": 0, "valid_type": "relative",
            "valid_days": 7, "total_qty": 10, "per_user_limit": 1
        }),
    )
    .await;
    let use_tid = use_template["id"].as_i64().unwrap();
    let (status, claimed) = claim(&env, &tok_u, use_tid).await;
    assert_eq!(status, StatusCode::OK, "{claimed}");
    let coupon_id = claimed["instance"]["id"].as_i64().unwrap();
    let order_1 = uniq("MKT-E21A-");
    let order_2 = uniq("MKT-E21B-");
    for order_no in [&order_1, &order_2] {
        let (status, quoted) =
            quote(&env, quote_body(order_no, user_u, 5000, Some(coupon_id))).await;
        assert_eq!(status, StatusCode::OK, "{quoted}");
        assert_eq!(quoted["pay_amount"], 4000, "{quoted}");
    }
    let (p1, p2) = tokio::join!(
        paid_req(&env, &order_1, user_u, 4000),
        paid_req(&env, &order_2, user_u, 4000)
    );
    let ok_count = [p1.0, p2.0]
        .iter()
        .filter(|s| **s == StatusCode::OK)
        .count();
    assert_eq!(ok_count, 1, "E-21 仅一单核销成功: {:?} / {:?}", p1.1, p2.1);
    let (winner_order, loser) = if p1.0 == StatusCode::OK {
        (&order_1, &p2)
    } else {
        (&order_2, &p1)
    };
    assert_eq!(loser.0, StatusCode::CONFLICT, "{}", loser.1);
    assert_eq!(loser.1["code"], "COUPON_USED");
    let (status_db, used_order_no): (String, Option<String>) =
        sqlx::query_as("SELECT status, used_order_no FROM coupon_instance WHERE id = $1")
            .bind(coupon_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(status_db, "used");
    assert_eq!(used_order_no.as_deref(), Some(winner_order.as_str()));
    // 失败单整单回滚：无营销订单、无成长值流水、未返积分
    let loser_order = if winner_order == &order_1 {
        &order_2
    } else {
        &order_1
    };
    let loser_orders: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM marketing_order WHERE order_no = $1")
            .bind(loser_order)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(loser_orders, 0, "E-21 失败单不落营销记录");
    let growth: i32 = sqlx::query_scalar("SELECT balance FROM growth_account WHERE user_id = $1")
        .bind(user_u)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(growth, 40, "仅成功单加分成长值 40");
    let points = point_balance(&env, user_u).await;
    assert_eq!(points, 40, "仅成功单返积分 40");

    env.cleanup().await;
}

// =========================================================================
// 弹窗广告：N-09 / E-14 / E-15 与素材引用、启停、时段
// =========================================================================

async fn seed_ad_product(env: &TestEnv, name: &str, status: &str) -> i64 {
    let category_id: i64 = sqlx::query_scalar(
        "INSERT INTO category (level, name, status, created_by, updated_by) \
         VALUES (1, $1, 1, 1, 1) RETURNING id",
    )
    .bind(name)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    sqlx::query_scalar(
        "INSERT INTO product (name, category_id, status, created_by, updated_by) \
         VALUES ($1, $2, $3, 1, 1) RETURNING id",
    )
    .bind(format!("{name}商品"))
    .bind(category_id)
    .bind(status)
    .fetch_one(&env.pool)
    .await
    .unwrap()
}

fn ad_body(title: &str, asset_id: i64, target: &str, priority: i32) -> Value {
    json!({
        "title": title,
        "asset_id": asset_id,
        "jump_type": "product",
        "jump_target": target,
        "priority": priority
    })
}

#[tokio::test]
async fn mkt_ads_n09_e14_e15_assets_and_windows() {
    if !require_env() {
        return;
    }
    let env = setup_env().await.unwrap();
    let product_on = seed_ad_product(&env, "在售商品", "on_sale").await;
    let product_off = seed_ad_product(&env, "下架商品", "on_sale").await;

    // 创建校验：缺失素材 404、已删除素材 409、非法跳转 400、时段倒置 400
    let (status, missing) = mkt_req(
        &env,
        Method::POST,
        "/admin/marketing/ads",
        MKT_CONFIG,
        Some(ad_body("缺图", 777_777, &product_on.to_string(), 1)),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");
    assert_eq!(missing["code"], "ASSET_NOT_FOUND");
    {
        let mut assets = env.assets.assets.lock().unwrap();
        let info = assets.get_mut(&602).unwrap();
        info.deleted = true;
    }
    let (status, deleted) = mkt_req(
        &env,
        Method::POST,
        "/admin/marketing/ads",
        MKT_CONFIG,
        Some(ad_body("已删图", 602, &product_on.to_string(), 1)),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{deleted}");
    assert_eq!(deleted["code"], "ASSET_DELETED");
    let (status, ok_asset) = mkt_req(
        &env,
        Method::POST,
        "/admin/marketing/ads",
        MKT_CONFIG,
        Some(ad_body("已删图", 601, &product_on.to_string(), 1)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ok_asset}");
    let cleanup_ad = ok_asset["id"].as_i64().unwrap();
    let (status, disabled) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/ads/{cleanup_ad}/disable"),
        MKT_CONFIG,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{disabled}");
    {
        let mut assets = env.assets.assets.lock().unwrap();
        assets.get_mut(&602).unwrap().deleted = false;
    }
    let (status, bad_jump) = mkt_req(
        &env,
        Method::POST,
        "/admin/marketing/ads",
        MKT_CONFIG,
        Some(json!({ "title": "坏跳转", "asset_id": 501, "jump_type": "product", "jump_target": "abc" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad_jump}");
    assert_eq!(bad_jump["field"], "jump_target");
    let (status, bad_type) = mkt_req(
        &env,
        Method::POST,
        "/admin/marketing/ads",
        MKT_CONFIG,
        Some(json!({ "title": "坏类型", "asset_id": 501, "jump_type": "unknown", "jump_target": "1" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad_type}");
    let (status, bad_window) = mkt_req(
        &env,
        Method::POST,
        "/admin/marketing/ads",
        MKT_CONFIG,
        Some(json!({
            "title": "倒置时段", "asset_id": 501, "jump_type": "product", "jump_target": product_on.to_string(),
            "start_at": "2026-12-20T00:00:00Z", "end_at": "2026-12-19T00:00:00Z"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad_window}");
    assert_eq!(bad_window["field"], "end_at");
    // 只读账号不能配置广告
    let (status, denied) = mkt_req(
        &env,
        Method::POST,
        "/admin/marketing/ads",
        MKT_READ,
        Some(ad_body("越权广告", 501, &product_on.to_string(), 1)),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");

    // 广告 A 优先级 10（商品在售），广告 B 优先级 5（商品将下架）
    let ad_a = {
        let (status, body) = mkt_req(
            &env,
            Method::POST,
            "/admin/marketing/ads",
            MKT_CONFIG,
            Some(ad_body("双旦主弹窗", 501, &product_on.to_string(), 10)),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    };
    let ad_a_id = ad_a["id"].as_i64().unwrap();
    assert_eq!(ad_a["image_url"], "https://cdn.example.com/ads/a.png");
    assert_eq!(ad_a["asset_id"], 501);
    let ad_b = {
        let (status, body) = mkt_req(
            &env,
            Method::POST,
            "/admin/marketing/ads",
            MKT_CONFIG,
            Some(ad_body("次优先弹窗", 502, &product_off.to_string(), 5)),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    };
    let ad_b_id = ad_b["id"].as_i64().unwrap();
    // 未来时段广告（优先级最高）不应展示
    {
        let (status, future) = mkt_req(
            &env,
            Method::POST,
            "/admin/marketing/ads",
            MKT_CONFIG,
            Some(json!({
                "title": "未开始广告", "asset_id": 501, "jump_type": "product",
                "jump_target": product_on.to_string(), "priority": 99,
                "start_at": "2026-12-25T00:00:00Z"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{future}");
    }
    // 05 素材引用登记：module=marketing, target_type=ad, target_id, field=image
    {
        let refs = env.assets.references.lock().unwrap();
        let ref_a = refs
            .iter()
            .find(|r| {
                r.module == "marketing"
                    && r.target_type == "ad"
                    && r.target_id == ad_a_id
                    && r.field == "image"
            })
            .expect("ad asset ref registered");
        assert_eq!(ref_a.asset_id, 501);
        assert_eq!(ref_a.target_no.as_deref(), Some("双旦主弹窗"));
    }
    // 更新广告换图：引用同步为 502
    let (status, updated) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/ads/{ad_a_id}"),
        MKT_CONFIG,
        Some(json!({ "asset_id": 502, "title": "双旦主弹窗v2" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["image_url"], "https://cdn.example.com/ads/b.png");
    {
        let refs = env.assets.references.lock().unwrap();
        let for_ad: Vec<i64> = refs
            .iter()
            .filter(|r| r.module == "marketing" && r.target_type == "ad" && r.target_id == ad_a_id)
            .map(|r| r.asset_id)
            .collect();
        assert_eq!(for_ad, vec![502], "更新换图同步素材引用");
    }
    // 改回 501 便于后续断言
    let (status, _) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/ads/{ad_a_id}"),
        MKT_CONFIG,
        Some(json!({ "asset_id": 501 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // N-09：广告优先级 10 与 5 → 当天首次进入展示优先级 10；关闭后不再展示（E-14）
    let (tok_1, _u1) = mp_login_user(&env, "mkt-ad-1", "13900007801").await;
    let (status, popup) = mp_authed(&env, Method::GET, "/api/popup-ad", &tok_1, None).await;
    assert_eq!(status, StatusCode::OK, "{popup}");
    assert_eq!(popup["ad"]["id"], ad_a_id, "{popup}");
    assert_eq!(popup["ad"]["title"], "双旦主弹窗v2");
    assert_eq!(
        popup["ad"]["image_url"],
        "https://cdn.example.com/ads/a.png"
    );
    // 关闭即计次
    let (status, closed) = mp_authed(
        &env,
        Method::POST,
        &format!("/api/popup-ad/{ad_a_id}/close"),
        &tok_1,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{closed}");
    assert_eq!(closed["closed"], true);
    let display_row: (i64, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT ad_id, closed_at FROM ad_display WHERE user_id = $1")
            .bind(_u1)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(display_row.0, ad_a_id);
    assert!(display_row.1.is_some(), "关闭即计次");
    // E-14：关闭后当天再次进入不展示
    let (status, again) = mp_authed(&env, Method::GET, "/api/popup-ad", &tok_1, None).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert!(again["ad"].is_null(), "E-14 当天不再展示: {again}");
    // 首进即计次：未关闭再次进入同样不展示
    let (tok_2, _u2) = mp_login_user(&env, "mkt-ad-2", "13900007802").await;
    let (status, first_2) = mp_authed(&env, Method::GET, "/api/popup-ad", &tok_2, None).await;
    assert_eq!(status, StatusCode::OK, "{first_2}");
    assert_eq!(first_2["ad"]["id"], ad_a_id);
    let (status, second_2) = mp_authed(&env, Method::GET, "/api/popup-ad", &tok_2, None).await;
    assert_eq!(status, StatusCode::OK, "{second_2}");
    assert!(second_2["ad"].is_null(), "每天每人最多 1 次");
    // 次日（北京时间）恢复展示
    env.marketing_clock.set(beijing(2026, 12, 20, 0, 0, 1));
    let (status, next_day) = mp_authed(&env, Method::GET, "/api/popup-ad", &tok_2, None).await;
    assert_eq!(status, StatusCode::OK, "{next_day}");
    assert_eq!(next_day["ad"]["id"], ad_a_id, "次日恢复展示");
    env.marketing_clock.set(utc(2026, 12, 19, 2, 0, 0));

    // E-15：广告 A 跳转商品已下架 → 跳过该广告，展示次优先的 B（不展示空白页）
    sqlx::query("UPDATE product SET status = 'off_sale' WHERE id = $1")
        .bind(product_on)
        .execute(&env.pool)
        .await
        .unwrap();
    let (tok_3, _u3) = mp_login_user(&env, "mkt-ad-3", "13900007803").await;
    let (status, fallback) = mp_authed(&env, Method::GET, "/api/popup-ad", &tok_3, None).await;
    assert_eq!(status, StatusCode::OK, "{fallback}");
    assert_eq!(
        fallback["ad"]["id"], ad_b_id,
        "E-15 跳过失效广告: {fallback}"
    );
    // 广告 B 的商品也下架 → 无可用广告 → 不展示
    sqlx::query("UPDATE product SET status = 'off_sale' WHERE id = $1")
        .bind(product_off)
        .execute(&env.pool)
        .await
        .unwrap();
    let (tok_4, _u4) = mp_login_user(&env, "mkt-ad-4", "13900007804").await;
    let (status, none) = mp_authed(&env, Method::GET, "/api/popup-ad", &tok_4, None).await;
    assert_eq!(status, StatusCode::OK, "{none}");
    assert!(none["ad"].is_null(), "无有效广告不展示: {none}");
    // 跳转目标恢复在售 + 停用 B：只展示 A（停用立即不再展示）
    sqlx::query("UPDATE product SET status = 'on_sale' WHERE id = $1")
        .bind(product_on)
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, _) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/ads/{ad_b_id}/disable"),
        MKT_CONFIG,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (tok_5, _u5) = mp_login_user(&env, "mkt-ad-5", "13900007805").await;
    let (status, after_disable) = mp_authed(&env, Method::GET, "/api/popup-ad", &tok_5, None).await;
    assert_eq!(status, StatusCode::OK, "{after_disable}");
    assert_eq!(after_disable["ad"]["id"], ad_a_id);
    let (status, _) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/ads/{ad_a_id}/disable"),
        MKT_CONFIG,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (tok_6, _u6) = mp_login_user(&env, "mkt-ad-6", "13900007806").await;
    let (status, all_disabled) = mp_authed(&env, Method::GET, "/api/popup-ad", &tok_6, None).await;
    assert_eq!(status, StatusCode::OK, "{all_disabled}");
    assert!(all_disabled["ad"].is_null(), "全部停用立即不再展示");

    // 后台列表筛选
    let (status, list) = mkt_req(
        &env,
        Method::GET,
        "/admin/marketing/ads?status=disabled",
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert!(list["total"].as_i64().unwrap() >= 3);
    assert!(list["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|item| item["status"] == "disabled"));

    env.cleanup().await;
}

// =========================================================================
// 社区：N-05 / N-12 / N-16 / E-09 / E-10 / E-18 / E-19 与敏感词、素材引用
// =========================================================================

#[tokio::test]
async fn mkt_community_n05_n12_n16_e09_e10_e18_e19() {
    if !require_env() {
        return;
    }
    let env = setup_env().await.unwrap();
    let (tok_a, user_a) = mp_login_user(&env, "mkt-com-a", "13900007901").await;
    let (tok_b, _user_b) = mp_login_user(&env, "mkt-com-b", "13900007902").await;

    // 发布校验：标题空 400、超 9 张图 400、不存在素材 404、已删除素材 409
    let (status, bad) = mp_authed(
        &env,
        Method::POST,
        "/api/community/topics",
        &tok_a,
        Some(json!({ "title": "  ", "content": "正文" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    let (status, bad) = mp_authed(
        &env,
        Method::POST,
        "/api/community/topics",
        &tok_a,
        Some(json!({ "title": "太多图", "content": "正文", "asset_ids": (1..=10).collect::<Vec<i64>>() })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    let (status, missing_asset) = mp_authed(
        &env,
        Method::POST,
        "/api/community/topics",
        &tok_a,
        Some(json!({ "title": "缺素材", "content": "正文", "asset_ids": [999_999] })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{missing_asset}");
    assert_eq!(missing_asset["code"], "ASSET_NOT_FOUND");
    {
        let mut assets = env.assets.assets.lock().unwrap();
        assets.get_mut(&602).unwrap().deleted = true;
    }
    let (status, deleted_asset) = mp_authed(
        &env,
        Method::POST,
        "/api/community/topics",
        &tok_a,
        Some(json!({ "title": "删素材", "content": "正文", "asset_ids": [602] })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{deleted_asset}");
    assert_eq!(deleted_asset["code"], "ASSET_DELETED");
    {
        let mut assets = env.assets.assets.lock().unwrap();
        assets.get_mut(&602).unwrap().deleted = false;
    }

    // 发布主题（含图片与敏感词）：命中敏感词转人工复核，不自动拒绝（Q-08）
    let (status, topic) = mp_authed(
        &env,
        Method::POST,
        "/api/community/topics",
        &tok_a,
        Some(json!({
            "title": "双旦晒单",
            "content": "这是违禁词测试，加微信了解",
            "asset_ids": [601]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{topic}");
    let topic_id = topic["id"].as_i64().unwrap();
    assert_eq!(topic["status"], "pending", "敏感词命中不自动拒绝");
    assert_eq!(topic["hit_words"], json!(["违禁词", "加微信"]));
    assert_eq!(topic["images"][0]["asset_id"], 601);
    assert_eq!(
        topic["images"][0]["url"],
        "https://cdn.example.com/community/1.png"
    );
    assert_eq!(topic["asset_ids"], json!([601]));
    assert_eq!(topic["is_own"], true);
    // 05 素材引用登记（community / topic / images）
    {
        let refs = env.assets.references.lock().unwrap();
        assert!(refs.iter().any(|r| r.module == "community"
            && r.target_type == "topic"
            && r.target_id == topic_id
            && r.field == "images"
            && r.asset_id == 601));
    }

    // E-10：社区待审主题普通用户访问列表不可见，仅作者可见
    let (status, list_b) =
        mp_authed(&env, Method::GET, "/api/community/topics", &tok_b, None).await;
    assert_eq!(status, StatusCode::OK, "{list_b}");
    assert!(
        list_b["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["id"].as_i64() != Some(topic_id)),
        "E-10 列表不可见"
    );
    let (status, detail_b) = mp_authed(
        &env,
        Method::GET,
        &format!("/api/community/topics/{topic_id}"),
        &tok_b,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "E-10 详情不可见: {detail_b}");
    let (status, list_a) =
        mp_authed(&env, Method::GET, "/api/community/topics", &tok_a, None).await;
    assert_eq!(status, StatusCode::OK, "{list_a}");
    let own_item = list_a["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"].as_i64() == Some(topic_id))
        .expect("E-10 仅作者可见");
    assert_eq!(own_item["status"], "pending");
    assert_eq!(own_item["hit_words"], json!(["违禁词", "加微信"]));
    let (status, detail_a) = mp_authed(
        &env,
        Method::GET,
        &format!("/api/community/topics/{topic_id}"),
        &tok_a,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail_a}");
    assert_eq!(detail_a["comments"].as_array().unwrap().len(), 0);
    // 待审主题不可评论
    let (status, not_approved) = mp_authed(
        &env,
        Method::POST,
        &format!("/api/community/topics/{topic_id}/comments"),
        &tok_b,
        Some(json!({ "content": "抢沙发" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{not_approved}");
    assert_eq!(not_approved["code"], "TOPIC_NOT_APPROVED");

    // 后台审核列表：摘要、敏感词标记、类型/状态/关键词筛选
    let (status, admin_list) = mkt_req(
        &env,
        Method::GET,
        "/admin/marketing/community/items?status=pending",
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{admin_list}");
    assert!(admin_list["summary"]["pending_count"].as_i64().unwrap() >= 1);
    assert!(admin_list["summary"]["hit_pending_count"].as_i64().unwrap() >= 1);
    let pending_item = admin_list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["target_type"] == "topic" && item["id"].as_i64() == Some(topic_id))
        .unwrap();
    assert_eq!(pending_item["hit_words"], json!(["违禁词", "加微信"]));
    assert_eq!(pending_item["status"], "pending");
    let (status, keyword_list) = mkt_req(
        &env,
        Method::GET,
        "/admin/marketing/community/items?keyword=双旦晒单",
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{keyword_list}");
    assert_eq!(keyword_list["total"], 1);
    let (status, detail_admin) = mkt_req(
        &env,
        Method::GET,
        &format!("/admin/marketing/community/topics/{topic_id}"),
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail_admin}");
    assert_eq!(detail_admin["hit_words"], json!(["违禁词", "加微信"]));
    assert_eq!(detail_admin["audit_logs"].as_array().unwrap().len(), 1);
    assert_eq!(detail_admin["audit_logs"][0]["action"], "submit");
    assert_eq!(detail_admin["audit_logs"][0]["to_status"], "pending");
    assert!(detail_admin["audit_logs"][0]["operator"]
        .as_str()
        .unwrap()
        .starts_with("user:"));

    // E-09：后台拒绝且未填理由 → 400，必须填写理由；权限不足 403
    let (status, no_reason) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/community/topics/{topic_id}/reject"),
        MKT_COMMUNITY,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{no_reason}");
    assert_eq!(no_reason["code"], "VALIDATION_ERROR");
    assert_eq!(no_reason["field"], "reason");
    let (status, blank_reason) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/community/topics/{topic_id}/reject"),
        MKT_COMMUNITY,
        Some(json!({ "reason": "   " })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{blank_reason}");
    let (status, denied) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/community/topics/{topic_id}/approve"),
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
    assert_eq!(denied["code"], "FORBIDDEN");
    let denied_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE module = 'marketing' \
         AND action = 'community.approve' AND result = 0 AND error_code = 'FORBIDDEN'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(denied_logs, 1);

    // 拒绝（附理由）：作者可见理由；审核日志留痕
    let (status, rejected) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/community/topics/{topic_id}/reject"),
        MKT_COMMUNITY,
        Some(json!({ "reason": "含有营销导流内容" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rejected}");
    assert_eq!(rejected["status"], "rejected");
    assert_eq!(rejected["reject_reason"], "含有营销导流内容");
    let (status, detail_a) = mp_authed(
        &env,
        Method::GET,
        &format!("/api/community/topics/{topic_id}"),
        &tok_a,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail_a}");
    assert_eq!(detail_a["status"], "rejected");
    assert_eq!(detail_a["reject_reason"], "含有营销导流内容");
    let (status, detail_admin) = mkt_req(
        &env,
        Method::GET,
        &format!("/admin/marketing/community/topics/{topic_id}"),
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail_admin}");
    let logs = detail_admin["audit_logs"].as_array().unwrap();
    assert_eq!(logs.len(), 2);
    assert_eq!(logs[1]["action"], "reject");
    assert_eq!(logs[1]["from_status"], "pending");
    assert_eq!(logs[1]["to_status"], "rejected");
    assert_eq!(logs[1]["reason"], "含有营销导流内容");
    assert_eq!(logs[1]["operator"], "测试账号700");
    assert_eq!(logs[1]["operator_id"], MKT_OPS);

    // N-16：作者修改后重新提交 → 生成新的待审记录，旧记录仍为已拒绝且理由保留
    let (status, resubmitted) = mp_authed(
        &env,
        Method::POST,
        &format!("/api/community/topics/{topic_id}/resubmit"),
        &tok_a,
        Some(json!({
            "title": "双旦晒单（已修改）",
            "content": "修改后的正常内容",
            "asset_ids": [601, 602]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{resubmitted}");
    let new_topic_id = resubmitted["id"].as_i64().unwrap();
    assert_ne!(new_topic_id, topic_id, "N-16 生成新的待审记录");
    assert_eq!(resubmitted["status"], "pending");
    assert_eq!(resubmitted["resubmit_of"], topic_id);
    assert!(resubmitted["hit_words"].as_array().unwrap().is_empty());
    // 旧记录仍为已拒绝且理由保留
    let (old_status, old_reason): (String, Option<String>) =
        sqlx::query_as("SELECT status, reject_reason FROM community_topic WHERE id = $1")
            .bind(topic_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(old_status, "rejected");
    assert_eq!(old_reason.as_deref(), Some("含有营销导流内容"));
    // 新记录登记素材引用，旧记录引用保留
    {
        let refs = env.assets.references.lock().unwrap();
        let mut new_refs: Vec<i64> = refs
            .iter()
            .filter(|r| r.module == "community" && r.target_id == new_topic_id)
            .map(|r| r.asset_id)
            .collect();
        new_refs.sort_unstable();
        assert_eq!(new_refs, vec![601, 602]);
        assert!(refs
            .iter()
            .any(|r| r.module == "community" && r.target_id == topic_id && r.asset_id == 601));
    }
    // E-19：已拒绝主题作者再次提交原内容 → 生成新的待审记录，不自动通过
    let (status, original_again) = mp_authed(
        &env,
        Method::POST,
        &format!("/api/community/topics/{topic_id}/resubmit"),
        &tok_a,
        Some(json!({
            "title": "双旦晒单",
            "content": "这是违禁词测试，加微信了解",
            "asset_ids": [601]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{original_again}");
    let again_id = original_again["id"].as_i64().unwrap();
    assert_ne!(again_id, new_topic_id);
    assert_eq!(original_again["status"], "pending", "E-19 不自动通过");
    assert_eq!(original_again["hit_words"], json!(["违禁词", "加微信"]));
    // 非已拒绝主题不可重提；他人主题不可重提
    let (status, not_rejected) = mp_authed(
        &env,
        Method::POST,
        &format!("/api/community/topics/{new_topic_id}/resubmit"),
        &tok_a,
        Some(json!({ "title": "重提待审", "content": "内容" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{not_rejected}");
    assert_eq!(not_rejected["code"], "TOPIC_NOT_REJECTED");
    let (status, other_resubmit) = mp_authed(
        &env,
        Method::POST,
        &format!("/api/community/topics/{topic_id}/resubmit"),
        &tok_b,
        Some(json!({ "title": "越权重提", "content": "内容" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{other_resubmit}");

    // N-05：主题待审核 → 后台通过 → 社区列表与详情可见，审核日志增加
    let (status, approved) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/community/topics/{new_topic_id}/approve"),
        MKT_COMMUNITY,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{approved}");
    assert_eq!(approved["status"], "approved");
    assert!(approved["reviewed_at"].is_string());
    let (status, list_b) =
        mp_authed(&env, Method::GET, "/api/community/topics", &tok_b, None).await;
    assert_eq!(status, StatusCode::OK, "{list_b}");
    let visible = list_b["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"].as_i64() == Some(new_topic_id))
        .expect("N-05 通过后列表可见");
    assert_eq!(visible["status"], "approved");
    assert_eq!(visible["is_own"], false);
    assert!(visible["reject_reason"].is_null());
    assert!(visible["hit_words"].as_array().unwrap().is_empty());
    let (status, detail_b) = mp_authed(
        &env,
        Method::GET,
        &format!("/api/community/topics/{new_topic_id}"),
        &tok_b,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail_b}");
    assert_eq!(detail_b["images"].as_array().unwrap().len(), 2);
    let (status, detail_admin) = mkt_req(
        &env,
        Method::GET,
        &format!("/admin/marketing/community/topics/{new_topic_id}"),
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail_admin}");
    let logs = detail_admin["audit_logs"].as_array().unwrap();
    assert_eq!(logs.len(), 2, "N-05 重提 + 通过共 2 条审核日志");
    assert_eq!(logs[0]["action"], "resubmit");
    assert_eq!(logs[0]["from_status"], "rejected");
    assert_eq!(logs[0]["to_status"], "pending");
    assert_eq!(logs[1]["action"], "approve");
    assert_eq!(logs[1]["from_status"], "pending");
    assert_eq!(logs[1]["to_status"], "approved");
    // 已通过主题不可再次通过/拒绝
    let (status, invalid) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/community/topics/{new_topic_id}/approve"),
        MKT_COMMUNITY,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{invalid}");
    assert_eq!(invalid["code"], "COMMUNITY_STATUS_INVALID");
    // 已拒绝主题不可直接隐藏
    let (status, hide_rejected) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/community/topics/{topic_id}/hide"),
        MKT_COMMUNITY,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{hide_rejected}");

    // N-12：评论待审核 → 后台通过 → 主题详情展示该评论；待审评论仅作者与后台可见
    let (status, comment) = mp_authed(
        &env,
        Method::POST,
        &format!("/api/community/topics/{new_topic_id}/comments"),
        &tok_b,
        Some(json!({ "content": "这个晒单很实用，最低价入手" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{comment}");
    let comment_id = comment["comment"]["id"].as_i64().unwrap();
    assert_eq!(comment["comment"]["status"], "pending");
    assert_eq!(comment["comment"]["hit_words"], json!(["最低价"]));
    // 待审评论：其他用户（主题作者 A）详情不展示
    let (status, detail_a) = mp_authed(
        &env,
        Method::GET,
        &format!("/api/community/topics/{new_topic_id}"),
        &tok_a,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail_a}");
    assert!(
        detail_a["comments"].as_array().unwrap().is_empty(),
        "待审评论不公开"
    );
    // 评论作者自己可见待审评论
    let (status, detail_self) = mp_authed(
        &env,
        Method::GET,
        &format!("/api/community/topics/{new_topic_id}"),
        &tok_b,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail_self}");
    let own_comment = &detail_self["comments"][0];
    assert_eq!(own_comment["id"], comment_id);
    assert_eq!(own_comment["status"], "pending");
    assert_eq!(own_comment["is_own"], true);
    // 后台评论列表与详情
    let (status, comment_list) = mkt_req(
        &env,
        Method::GET,
        "/admin/marketing/community/items?type=comment&status=pending",
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{comment_list}");
    let item = comment_list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["target_type"] == "comment" && item["id"].as_i64() == Some(comment_id))
        .expect("admin comment item");
    assert_eq!(item["topic_id"], new_topic_id);
    assert_eq!(item["title"], "双旦晒单（已修改）");
    assert_eq!(item["hit_words"], json!(["最低价"]));
    let (status, comment_detail) = mkt_req(
        &env,
        Method::GET,
        &format!("/admin/marketing/community/comments/{comment_id}"),
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{comment_detail}");
    assert_eq!(comment_detail["topic"]["id"], new_topic_id);
    assert_eq!(comment_detail["audit_logs"].as_array().unwrap().len(), 1);
    // 评论拒绝同样必须填理由；通过后公开
    let (status, no_reason) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/community/comments/{comment_id}/reject"),
        MKT_COMMUNITY,
        Some(json!({ "reason": "" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{no_reason}");
    let (status, approved_comment) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/community/comments/{comment_id}/approve"),
        MKT_COMMUNITY,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{approved_comment}");
    assert_eq!(approved_comment["status"], "approved");
    let (status, detail_a) = mp_authed(
        &env,
        Method::GET,
        &format!("/api/community/topics/{new_topic_id}"),
        &tok_a,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail_a}");
    let shown = detail_a["comments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"].as_i64() == Some(comment_id))
        .expect("N-12 主题详情展示已通过评论");
    assert_eq!(shown["status"], "approved");
    assert_eq!(shown["is_own"], false);
    assert!(shown["hit_words"].as_array().unwrap().is_empty());
    let (status, list_b) =
        mp_authed(&env, Method::GET, "/api/community/topics", &tok_b, None).await;
    assert_eq!(status, StatusCode::OK, "{list_b}");
    let visible = list_b["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"].as_i64() == Some(new_topic_id))
        .unwrap();
    assert_eq!(visible["comment_count"], 1);

    // 我的主题：含已拒绝与待审，含理由与命中词；隐藏内容不出现
    let (status, mine) =
        mp_authed(&env, Method::GET, "/api/community/my/topics", &tok_a, None).await;
    assert_eq!(status, StatusCode::OK, "{mine}");
    assert_eq!(mine["total"], 3);
    let mine_rejected = mine["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"].as_i64() == Some(topic_id))
        .unwrap();
    assert_eq!(mine_rejected["status"], "rejected");
    assert_eq!(mine_rejected["reject_reason"], "含有营销导流内容");

    // E-18：已通过主题后台隐藏 → 列表与详情不可见，审核日志记录
    let (status, hidden) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/community/topics/{new_topic_id}/hide"),
        MKT_COMMUNITY,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{hidden}");
    assert_eq!(hidden["status"], "hidden");
    for (tok, label) in [(&tok_a, "作者"), (&tok_b, "普通用户")] {
        let (status, list) = mp_authed(&env, Method::GET, "/api/community/topics", tok, None).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        assert!(
            list["items"]
                .as_array()
                .unwrap()
                .iter()
                .all(|item| item["id"].as_i64() != Some(new_topic_id)),
            "E-18 隐藏后{label}列表不可见"
        );
        let (status, detail) = mp_authed(
            &env,
            Method::GET,
            &format!("/api/community/topics/{new_topic_id}"),
            tok,
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::NOT_FOUND,
            "E-18 隐藏后{label}详情不可见: {detail}"
        );
    }
    let (status, mine_after_hide) =
        mp_authed(&env, Method::GET, "/api/community/my/topics", &tok_a, None).await;
    assert_eq!(status, StatusCode::OK, "{mine_after_hide}");
    assert!(mine_after_hide["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|item| item["id"].as_i64() != Some(new_topic_id)));
    let (status, detail_admin) = mkt_req(
        &env,
        Method::GET,
        &format!("/admin/marketing/community/topics/{new_topic_id}"),
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail_admin}");
    let logs = detail_admin["audit_logs"].as_array().unwrap();
    assert_eq!(logs.len(), 3);
    assert_eq!(logs[2]["action"], "hide");
    assert_eq!(logs[2]["from_status"], "approved");
    assert_eq!(logs[2]["to_status"], "hidden");
    // 隐藏主题下不可评论
    let (status, comment_hidden) = mp_authed(
        &env,
        Method::POST,
        &format!("/api/community/topics/{new_topic_id}/comments"),
        &tok_b,
        Some(json!({ "content": "还能评论吗" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{comment_hidden}");

    // 审核日志只追加：UPDATE/DELETE 被数据库触发器拒绝
    let update_audit = sqlx::query("UPDATE audit_log SET action = 'approve' WHERE target_id = $1")
        .bind(new_topic_id)
        .execute(&env.pool)
        .await;
    assert!(update_audit.is_err(), "审核日志只追加");
    sqlx::query(
        "INSERT INTO growth_ledger (user_id, change_value, balance_after, source, idempotency_key) \
         VALUES ($1, 1, 1, 'manual', 'append-only-check')",
    )
    .bind(user_a)
    .execute(&env.pool)
    .await
    .unwrap();
    let delete_growth =
        sqlx::query("DELETE FROM growth_ledger WHERE idempotency_key = 'append-only-check'")
            .execute(&env.pool)
            .await;
    assert!(delete_growth.is_err(), "成长值流水只追加");

    env.cleanup().await;
}

// =========================================================================
// 06 装修优惠券网关接真实 10、鉴权守卫与迁移可逆
// =========================================================================

#[tokio::test]
async fn mkt_decoration_gateway_auth_and_migration_reversible() {
    if !require_env() {
        return;
    }
    let env = setup_env().await.unwrap();
    // 06 优惠券启用态网关接真实 10：仅启用模板有效
    let enabled = create_coupon_ok(&env, fixed_coupon_body("启用券", 100, 0, 10)).await;
    let disabled = create_coupon_ok(&env, fixed_coupon_body("停用券", 100, 0, 10)).await;
    let disabled_id = disabled["id"].as_i64().unwrap();
    let (status, _) = mkt_req(
        &env,
        Method::POST,
        &format!("/admin/marketing/coupons/{disabled_id}/disable"),
        MKT_COUPON,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let gateway = MarketingCouponGateway::new(env.marketing_service.clone());
    assert!(gateway.is_connected());
    let active = gateway
        .active_coupon_ids(&[enabled["id"].as_i64().unwrap(), disabled_id, 999_999])
        .await
        .unwrap();
    assert_eq!(active.len(), 1);
    assert!(active.contains(&enabled["id"].as_i64().unwrap()));

    // 鉴权守卫：内部接口无/错服务凭证 401；C 端无令牌 401；后台无会话 401
    let (status, quote_unauth) = internal_request(
        &env,
        Method::POST,
        "/internal/marketing/quote",
        None,
        Some(quote_body("GUARD1", 1, 100, None)),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{quote_unauth}");
    let (status, paid_bad_token) = internal_request(
        &env,
        Method::POST,
        "/internal/marketing/paid",
        Some("wrong-token"),
        Some(
            json!({ "idempotency_key": "paid:X", "order_no": "X", "user_id": 1, "pay_amount": 1 }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{paid_bad_token}");
    let (status, refund_unauth) = internal_request(
        &env,
        Method::POST,
        "/internal/marketing/refund",
        None,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{refund_unauth}");
    for uri in [
        "/api/member/center",
        "/api/points/goods",
        "/api/coupons/center",
        "/api/coupons/mine",
        "/api/popup-ad",
        "/api/community/topics",
        "/api/community/my/topics",
        "/api/points/exchanges",
    ] {
        let (status, body) = mp_get(&env, uri).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}: {body}");
    }
    for (method, uri) in [
        (Method::GET, "/admin/marketing/levels"),
        (Method::GET, "/admin/marketing/coupons"),
        (Method::GET, "/admin/marketing/ads"),
        (Method::GET, "/admin/marketing/community/items"),
    ] {
        let (status, body) = request(&env, method, uri, None, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}: {body}");
    }
    // 无权限码访问后台读接口 403
    let (status, denied) = mkt_req(&env, Method::GET, "/admin/marketing/levels", "", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
    assert_eq!(denied["code"], "FORBIDDEN");
    // 无权限码访问社区审核 403
    let (status, denied) = mkt_req(
        &env,
        Method::POST,
        "/admin/marketing/community/topics/1/approve",
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");

    // 迁移可逆：10 down → 表与函数移除且其他模块表保留；再 up → 种子与自增可用
    let down_sql = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../migrations/20261225200000_create_marketing_module.down.sql"),
    )
    .unwrap();
    let up_sql = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../migrations/20261225200000_create_marketing_module.up.sql"),
    )
    .unwrap();
    let down_d1001 =
        std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../../migrations/20261225210000_relax_coupon_instance_expired_used_check.down.sql",
        ))
        .unwrap();
    let up_d1001 =
        std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../../migrations/20261225210000_relax_coupon_instance_expired_used_check.up.sql",
        ))
        .unwrap();
    let down_sku_binding = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../migrations/20261228180000_exchange_goods_sku_binding.down.sql"),
    )
    .unwrap();
    let up_sku_binding = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../migrations/20261228180000_exchange_goods_sku_binding.up.sql"),
    )
    .unwrap();
    let down_recalc = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../migrations/20261229100000_growth_level_recalc.down.sql"),
    )
    .unwrap();
    let up_recalc = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../migrations/20261229100000_growth_level_recalc.up.sql"),
    )
    .unwrap();
    // 逆序回退：G-07 重算运行表 → SKU 绑定迁移 → D-10-01 约束放宽 → 10 建表迁移；再正序恢复。
    sqlx::raw_sql(&down_recalc)
        .execute(&env.pool)
        .await
        .expect("apply growth level recalc down migration");
    sqlx::raw_sql(&down_sku_binding)
        .execute(&env.pool)
        .await
        .expect("apply exchange sku binding down migration");
    sqlx::raw_sql(&down_d1001)
        .execute(&env.pool)
        .await
        .expect("apply D-10-01 down migration");
    sqlx::raw_sql(&down_sql)
        .execute(&env.pool)
        .await
        .expect("apply marketing down migration");
    let remaining: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.tables \
         WHERE table_schema = $1 AND table_name IN ('member_level', 'coupon_template', \
         'coupon_instance', 'coupon_grant', 'ad_config', 'community_topic', \
         'community_comment', 'audit_log', 'growth_ledger', 'exchange_order', \
         'marketing_quote', 'marketing_order', 'marketing_refund')",
    )
    .bind(&env.schema)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(remaining, 0, "down 迁移移除 10 全部表");
    let user_table_still_there: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM information_schema.tables \
         WHERE table_schema = $1 AND table_name = 'user')",
    )
    .bind(&env.schema)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(user_table_still_there, "down 不影响 02/其他模块表");
    sqlx::raw_sql(&up_sql)
        .execute(&env.pool)
        .await
        .expect("re-apply marketing up migration");
    sqlx::raw_sql(&up_d1001)
        .execute(&env.pool)
        .await
        .expect("re-apply D-10-01 up migration");
    sqlx::raw_sql(&up_sku_binding)
        .execute(&env.pool)
        .await
        .expect("re-apply exchange sku binding up migration");
    sqlx::raw_sql(&up_recalc)
        .execute(&env.pool)
        .await
        .expect("re-apply growth level recalc up migration");
    let levels: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM member_level")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(levels, 4);
    let rule: (i32, String) =
        sqlx::query_as("SELECT ratio_tenths, status FROM point_rule WHERE id = 1")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(rule, (10, "enabled".to_string()));
    let inserted: i64 = sqlx::query_scalar(
        "INSERT INTO member_level (name, threshold, discount_rate) VALUES ('重跑新增', 50000, 7000) RETURNING id",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(inserted > 4, "重新 up 后等级自增序列可用");

    env.cleanup().await;
}

// =========================================================================
// 03 压测过载修复回归：小连接池下并发下单 + 进程内真实 10 报价不再池饥饿
// =========================================================================

#[tokio::test]
async fn mkt_order_concurrent_create_real_gateway_with_pool_five_no_pool_timeout() {
    if !require_env() {
        return;
    }
    let env = setup_env().await.unwrap();
    let router = real_marketing_order_router(&env);
    let root = create_category(&env, &uniq("并发根类"), None).await;
    let leaf = create_category(&env, &uniq("并发叶类"), Some(root)).await;
    let (_product_id, sku_id) = create_publishable_product(
        &env,
        &uniq("并发测试商品"),
        &uniq("CSPU-"),
        leaf,
        &uniq("CSKU-"),
        1000,
    )
    .await;
    seed_inventory(&env, sku_id, 50).await;
    let (token, _user_id) = mp_login_user(&env, "mkt-concurrent", "13900007901").await;
    let (status, address) = req_on_router(
        &env,
        &router,
        Method::POST,
        "/mp/addresses",
        None,
        Some(&token),
        Some(json!({
            "receiver": "并发用户", "phone": "13900007901", "province": "浙江省",
            "city": "杭州市", "district": "西湖区", "detail": "文三路 90 号", "is_default": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{address}");
    let address_id = address["id"].as_i64().unwrap();

    // 测试连接池上限为 5；20 并发下单同时复用同一事务连接完成报价/锁库存/建单。
    let mut set = tokio::task::JoinSet::new();
    for i in 0..20 {
        let router = router.clone();
        let token = token.clone();
        let body = json!({
            "sku_id": sku_id,
            "qty": 1,
            "address_id": address_id,
            "nonce": format!("mkt-pool5-{i}"),
        })
        .to_string();
        set.spawn(async move {
            let request = Request::builder()
                .method(Method::POST)
                .uri("/mp/orders")
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(Body::from(body))
                .unwrap();
            let response = router.oneshot(request).await.unwrap();
            let status = response.status();
            let bytes = response.into_body().collect().await.unwrap().to_bytes();
            (status, String::from_utf8_lossy(&bytes).to_string())
        });
    }
    let results = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        let mut out = Vec::new();
        while let Some(joined) = set.join_next().await {
            out.push(joined.unwrap());
        }
        out
    })
    .await
    .expect("concurrent order creation must not deadlock/exhaust the 5-connection pool");
    for (status, body) in &results {
        assert_eq!(*status, StatusCode::OK, "concurrent create failed: {body}");
    }

    let (on_hand, locked): (i32, i32) =
        sqlx::query_as("SELECT on_hand, locked FROM inventory_balance WHERE sku_id = $1")
            .bind(sku_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!((on_hand, locked), (50, 20));
    let lock_ledgers: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_ledger WHERE sku_id = $1 AND biz_type = 'lock'",
    )
    .bind(sku_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(lock_ledgers, 20);
    let orphans: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_ledger l WHERE l.biz_type = 'lock' \
         AND NOT EXISTS (SELECT 1 FROM orders o WHERE o.order_no = l.doc_no)",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(orphans, 0);
    let orders: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM orders")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(orders, 20);
    env.cleanup().await;
}

// =========================================================================
// 05 复核回归（OBS-PERF-05 / OBS-PERF-08）：池=5 + 默认 3s 获取超时下的广告并发
// =========================================================================

async fn seed_ad_test_assets(env: &TestEnv, count: usize) -> Vec<i64> {
    let mut ids = Vec::with_capacity(count);
    for idx in 0..count {
        let key = uniq("ad-key-");
        let asset_id: i64 = sqlx::query_scalar(
            "INSERT INTO asset (name, object_key, url, mime, ext, bytes, width, height, \
             ref_count, uploaded_by, status) \
             VALUES ($1, $2, $3, 'image/png', 'png', 1024, 800, 800, 0, 1, 'active') RETURNING id",
        )
        .bind(format!("ad-asset-{idx}.png"))
        .bind(&key)
        .bind(format!("https://oss.test/{key}.png"))
        .fetch_one(&env.pool)
        .await
        .unwrap();
        ids.push(asset_id);
    }
    ids
}

async fn install_asset_ref_delay_trigger(env: &TestEnv, name: &str, delay_ms: u32) {
    let create_fn = format!(
        "CREATE OR REPLACE FUNCTION {name}() RETURNS trigger AS $$ \
         BEGIN PERFORM pg_sleep({delay_ms}::double precision / 1000.0); RETURN NEW; END; $$ \
         LANGUAGE plpgsql"
    );
    sqlx::query(&create_fn).execute(&env.pool).await.unwrap();
    let create_trigger = format!(
        "CREATE TRIGGER {name} BEFORE INSERT ON asset_reference \
         FOR EACH ROW EXECUTE FUNCTION {name}()"
    );
    sqlx::query(&create_trigger)
        .execute(&env.pool)
        .await
        .unwrap();
}

async fn create_ad_ok(
    env: &TestEnv,
    title: &str,
    asset_id: i64,
    product_id: i64,
    priority: i32,
) -> i64 {
    let (status, body) = mkt_req(
        env,
        Method::POST,
        "/admin/marketing/ads",
        MKT_CONFIG,
        Some(ad_body(title, asset_id, &product_id.to_string(), priority)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["id"].as_i64().unwrap()
}

async fn run_ad_concurrent_requests(
    env: &TestEnv,
    ops: Vec<(Method, String, Value)>,
    timeout_secs: u64,
) -> Vec<(StatusCode, String)> {
    let token = env.auth_token(MKT_OPS, MKT_CONFIG).await;
    let mut set = tokio::task::JoinSet::new();
    for (method, uri, body) in ops {
        let router = env.router.clone();
        let token = token.clone();
        set.spawn(async move {
            let request = Request::builder()
                .method(method)
                .uri(uri)
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap();
            let response = router.oneshot(request).await.unwrap();
            let status = response.status();
            let bytes = response.into_body().collect().await.unwrap().to_bytes();
            (status, String::from_utf8_lossy(&bytes).to_string())
        });
    }
    tokio::time::timeout(std::time::Duration::from_secs(timeout_secs), async {
        let mut out = Vec::new();
        while let Some(joined) = set.join_next().await {
            out.push(joined.unwrap());
        }
        out
    })
    .await
    .expect("concurrent ad requests must not deadlock/hang the 5-connection pool")
}

#[tokio::test]
async fn mkt_ad_concurrent_pool_five_independent_assets_no_nesting_timeout() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new_with_real_assets().await.unwrap();
    // 20 个独立素材：10 个给并发新建，10 个给 10 条基线广告（并发标题更新，不触碰共享素材行）。
    let assets = seed_ad_test_assets(&env, 20).await;
    let product_id = seed_ad_product(&env, &uniq("广告独立素材商品"), "on_sale").await;
    let mut baseline_ids = Vec::new();
    for i in 0..10 {
        baseline_ids
            .push(create_ad_ok(&env, &format!("独立基线{i}"), assets[10 + i], product_id, 1).await);
    }
    let mut ops = Vec::new();
    for (i, &asset_id) in assets.iter().take(10).enumerate() {
        ops.push((
            Method::POST,
            "/admin/marketing/ads".to_string(),
            ad_body(
                &format!("独立创建{i}"),
                asset_id,
                &product_id.to_string(),
                i as i32 + 2,
            ),
        ));
    }
    for (i, ad_id) in baseline_ids.iter().enumerate() {
        ops.push((
            Method::PATCH,
            format!("/admin/marketing/ads/{ad_id}"),
            json!({ "title": format!("独立更新{i}") }),
        ));
    }
    let results = run_ad_concurrent_requests(&env, ops, 25).await;
    for (status, body) in &results {
        assert_eq!(
            *status,
            StatusCode::OK,
            "concurrent independent ad write failed: {body}"
        );
    }

    let ads: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ad_config")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(ads, 20, "10 条基线 + 10 条并发新建");
    let refs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM asset_reference \
         WHERE module = 'marketing' AND target_type = 'ad' AND field = 'image'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(refs, 20, "20 条广告各 1 条素材引用");
    let dangling: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM asset_reference r \
         WHERE r.module = 'marketing' AND r.target_type = 'ad' \
           AND NOT EXISTS (SELECT 1 FROM ad_config a WHERE a.id = r.target_id)",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(dangling, 0, "无孤儿引用");
    let wrong_counts: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM asset WHERE id = ANY($1) AND ref_count <> 1")
            .bind(&assets)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(wrong_counts, 0, "20 个独立素材引用计数均为 1");
    for (i, ad_id) in baseline_ids.iter().enumerate() {
        let ref_asset: i64 = sqlx::query_scalar(
            "SELECT asset_id FROM asset_reference \
             WHERE module = 'marketing' AND target_type = 'ad' AND target_id = $1 AND field = 'image'",
        )
        .bind(ad_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
        assert_eq!(ref_asset, assets[10 + i], "标题更新不改变素材引用");
    }
    env.cleanup().await;
}

#[tokio::test]
async fn mkt_ad_concurrent_pool_five_shared_asset_50ms_delay_no_timeout() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new_with_real_assets().await.unwrap();
    let assets = seed_ad_test_assets(&env, 2).await;
    let (asset_a, asset_b) = (assets[0], assets[1]);
    let product_id = seed_ad_product(&env, &uniq("广告共享素材商品"), "on_sale").await;
    let baseline_id = create_ad_ok(&env, "共享基线广告", asset_a, product_id, 1).await;
    // 50ms 贴近真实毫秒级引用延迟：共享素材 A 行锁串行约 20×50ms≈1s，池=5、3s 获取超时下应 20/20 成功。
    install_asset_ref_delay_trigger(&env, "asset_ref_delay_50ms", 50).await;
    let mut ops = Vec::new();
    for i in 0..10 {
        ops.push((
            Method::POST,
            "/admin/marketing/ads".to_string(),
            ad_body(
                &format!("共享创建{i}"),
                asset_a,
                &product_id.to_string(),
                i + 2,
            ),
        ));
    }
    for i in 0..10 {
        ops.push((
            Method::PATCH,
            format!("/admin/marketing/ads/{baseline_id}"),
            json!({ "title": format!("共享更新{i}"), "asset_id": asset_b }),
        ));
    }
    let results = run_ad_concurrent_requests(&env, ops, 25).await;
    for (status, body) in &results {
        assert_eq!(
            *status,
            StatusCode::OK,
            "50ms shared-asset concurrent ad write failed: {body}"
        );
    }

    let ads: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ad_config")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(ads, 11, "基线 1 条 + 并发新建 10 条");
    let baseline_asset: i64 = sqlx::query_scalar(
        "SELECT asset_id FROM asset_reference \
         WHERE module = 'marketing' AND target_type = 'ad' AND target_id = $1 AND field = 'image'",
    )
    .bind(baseline_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        baseline_asset, asset_b,
        "并发更新后基线广告引用应指向新素材"
    );
    let refs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM asset_reference \
         WHERE module = 'marketing' AND target_type = 'ad' AND field = 'image'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(refs, 11, "11 条广告各 1 条素材引用，无重复/悬空");
    let ref_a: i32 = sqlx::query_scalar("SELECT ref_count FROM asset WHERE id = $1")
        .bind(asset_a)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    let ref_b: i32 = sqlx::query_scalar("SELECT ref_count FROM asset WHERE id = $1")
        .bind(asset_b)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!((ref_a, ref_b), (10, 1), "素材引用计数与引用行一致");
    env.cleanup().await;
}

#[tokio::test]
async fn mkt_ad_concurrent_pool_five_shared_asset_500ms_extreme_delay_keeps_data_consistent() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new_with_real_assets().await.unwrap();
    let assets = seed_ad_test_assets(&env, 1).await;
    let asset_a = assets[0];
    let product_id = seed_ad_product(&env, &uniq("广告极端延迟商品"), "on_sale").await;
    // OBS-PERF-08 已知边界：共享素材行锁 + 0.5s 极端慢依赖 + 池=5 + 3s 获取超时允许出现池超时失败；
    // 此用例不作 20/20 通过条件，只断言失败请求全部非 2xx、事务整体回滚、无脏数据且引用计数与成功数一致。
    install_asset_ref_delay_trigger(&env, "asset_ref_delay_500ms", 500).await;
    let mut ops = Vec::new();
    for i in 0..20 {
        ops.push((
            Method::POST,
            "/admin/marketing/ads".to_string(),
            ad_body(
                &format!("极端创建{i}"),
                asset_a,
                &product_id.to_string(),
                i + 1,
            ),
        ));
    }
    let results = run_ad_concurrent_requests(&env, ops, 45).await;
    let mut success_ids = Vec::new();
    let mut failures = 0usize;
    for (status, body) in &results {
        if *status == StatusCode::OK {
            let parsed: Value = serde_json::from_str(body).unwrap_or(Value::Null);
            success_ids.push(parsed["id"].as_i64().expect("created ad id"));
        } else {
            assert!(
                status.is_server_error(),
                "unexpected failure status {status}: {body}"
            );
            failures += 1;
        }
    }
    let success_count = success_ids.len() as i64;
    assert!(success_count >= 1, "首个请求应在 3s 获取超时内成功");
    assert_eq!(failures + success_ids.len(), 20);
    success_ids.sort_unstable();
    let db_ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM ad_config ORDER BY id")
        .fetch_all(&env.pool)
        .await
        .unwrap();
    assert_eq!(
        db_ids, success_ids,
        "成功请求的广告全部落库、失败事务整体回滚"
    );
    let refs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM asset_reference \
         WHERE module = 'marketing' AND target_type = 'ad' AND field = 'image'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(refs, success_count, "引用行数应与成功广告数一致");
    let dangling: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM asset_reference r \
         WHERE r.module = 'marketing' AND r.target_type = 'ad' \
           AND NOT EXISTS (SELECT 1 FROM ad_config a WHERE a.id = r.target_id)",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(dangling, 0, "无孤儿引用");
    let ref_count: i32 = sqlx::query_scalar("SELECT ref_count FROM asset WHERE id = $1")
        .bind(asset_a)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(ref_count as i64, success_count, "ref_count 与成功数一致");
    let wrong_image: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM ad_config \
         WHERE asset_id <> $1 OR image_url NOT LIKE 'https://oss.test/%'",
    )
    .bind(asset_a)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(wrong_image, 0, "成功广告的素材与 URL 一致");
    env.cleanup().await;
}

#[tokio::test]
async fn mkt_coupon_read_permission_b_lite_matrix() {
    let env = match setup_env().await {
        Some(env) => env,
        None => return,
    };
    // 写接口仍由 marketing:coupon 创建
    let created = create_coupon_ok(&env, fixed_coupon_body("B-lite权限券", 500, 5000, 10)).await;
    let id = created["id"].as_i64().unwrap();

    // 1) 仅 decoration:edit（以及同时带 decoration:read）：可读列表与详情；写接口仍 403
    for perms in ["decoration:edit", "decoration:read,decoration:edit"] {
        let (status, list) = request(
            &env,
            Method::GET,
            "/admin/marketing/coupons?keyword=B-lite",
            Some((720, perms)),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "list with [{perms}]: {list}");
        assert!(list["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == id));
        let (status, detail) = request(
            &env,
            Method::GET,
            &format!("/admin/marketing/coupons/{id}"),
            Some((720, perms)),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "detail with [{perms}]: {detail}");
        assert_eq!(detail["id"], id);
        assert_eq!(detail["name"], "B-lite权限券");
        let (status, denied) = request(
            &env,
            Method::POST,
            "/admin/marketing/coupons",
            Some((720, perms)),
            Some(fixed_coupon_body("越权B-lite券", 100, 0, 5)),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
        assert_eq!(denied["code"], "FORBIDDEN");
        let (status, denied) = request(
            &env,
            Method::POST,
            &format!("/admin/marketing/coupons/{id}/disable"),
            Some((720, perms)),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
        assert_eq!(denied["code"], "FORBIDDEN");
    }

    // 2) 两者都无（空 / 仅 decoration:read / 仅 marketing:config）：列表与详情仍 403，且写失败日志
    for perms in ["", "decoration:read", MKT_CONFIG] {
        let (status, denied) = request(
            &env,
            Method::GET,
            "/admin/marketing/coupons",
            Some((721, perms)),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "list with [{perms}]: {denied}"
        );
        assert_eq!(denied["code"], "FORBIDDEN");
        let (status, denied) = request(
            &env,
            Method::GET,
            &format!("/admin/marketing/coupons/{id}"),
            Some((721, perms)),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "detail with [{perms}]: {denied}"
        );
        assert_eq!(denied["code"], "FORBIDDEN");
    }
    let denied_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE module = 'marketing' \
         AND action IN ('coupon.list', 'coupon.read') AND result = 0 AND error_code = 'FORBIDDEN'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(denied_logs, 6, "无权限的 3 组 × 2 个读接口各写一条失败日志");

    // 3) 仅 marketing:read：读行为不变（列表/详情 200），写接口仍 403
    let (status, list) = request(
        &env,
        Method::GET,
        "/admin/marketing/coupons",
        Some((722, MKT_READ)),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let (status, detail) = request(
        &env,
        Method::GET,
        &format!("/admin/marketing/coupons/{id}"),
        Some((722, MKT_READ)),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let (status, denied) = request(
        &env,
        Method::POST,
        &format!("/admin/marketing/coupons/{id}/disable"),
        Some((722, MKT_READ)),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");

    // 4) 写接口不受影响：marketing:coupon 正常停用/启用
    let (status, res) = request(
        &env,
        Method::POST,
        &format!("/admin/marketing/coupons/{id}/disable"),
        Some((723, MKT_COUPON)),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{res}");
    assert_eq!(res["status"], "disabled");
    let (status, res) = request(
        &env,
        Method::POST,
        &format!("/admin/marketing/coupons/{id}/enable"),
        Some((723, MKT_COUPON)),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{res}");
    assert_eq!(res["status"], "enabled");
    env.cleanup().await;
}

// ---------------- UX8 契约四：后台广告 jump_target_product ----------------

#[allow(clippy::too_many_arguments)]
async fn ux8_ad_seed_product(
    env: &TestEnv,
    category_id: i64,
    name: &str,
    status: &str,
    price_min: Option<i32>,
    price_max: Option<i32>,
    specs: &[(&str, bool)],
    deleted: bool,
) -> i64 {
    let spu = uniq("UX8ADSPU-");
    let pid: i64 = sqlx::query_scalar(
        "INSERT INTO product (spu_code, name, category_id, status, price_min_cents, price_max_cents, \
         sku_count, created_by, updated_by, deleted_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, 1, 1, $8) RETURNING id",
    )
    .bind(&spu)
    .bind(name)
    .bind(category_id)
    .bind(status)
    .bind(price_min)
    .bind(price_max)
    .bind(specs.len() as i32)
    .bind(if deleted { Some(Utc::now()) } else { None })
    .fetch_one(&env.pool)
    .await
    .unwrap();
    for (idx, (spec_text, sku_deleted)) in specs.iter().enumerate() {
        sqlx::query(
            "INSERT INTO sku (product_id, code, price_cents, spec_text, created_by, updated_by, deleted_at) \
             VALUES ($1, $2, 1000, $3, 1, 1, $4)",
        )
        .bind(pid)
        .bind(format!("UX8ADSKU-{pid}-{idx}"))
        .bind(spec_text)
        .bind(if *sku_deleted { Some(Utc::now()) } else { None })
        .execute(&env.pool)
        .await
        .unwrap();
    }
    pid
}

async fn ux8_ad_create(
    env: &TestEnv,
    title: &str,
    jump_type: &str,
    jump_target: &str,
    priority: i32,
) -> Value {
    let (status, body) = mkt_req(
        env,
        Method::POST,
        "/admin/marketing/ads",
        MKT_CONFIG,
        Some(json!({
            "title": title,
            "asset_id": 501,
            "jump_type": jump_type,
            "jump_target": jump_target,
            "priority": priority
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

fn assert_jump_unavailable_all_null(jtp: &Value) {
    assert_eq!(jtp["available"], false, "{jtp}");
    assert!(jtp["name"].is_null(), "{jtp}");
    assert!(jtp["price_min_cents"].is_null(), "{jtp}");
    assert!(jtp["price_max_cents"].is_null(), "{jtp}");
    assert!(jtp["spec_summary"].is_null(), "{jtp}");
}

#[tokio::test]
async fn ux8_ads_jump_target_product_states_and_single_endpoints() {
    if !require_env() {
        return;
    }
    let env = setup_env().await.unwrap();
    let cat_id: i64 = sqlx::query_scalar(
        "INSERT INTO category (level, name, status, created_by, updated_by) \
         VALUES (1, 'UX8广告一级', 1, 1, 1) RETURNING id",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();

    let p_on = ux8_ad_seed_product(
        &env,
        cat_id,
        "UX8在售目标商品",
        "on_sale",
        Some(1200),
        Some(3400),
        &[("S", false), ("M", false), ("已删规格", true)],
        false,
    )
    .await;
    let p_zero_sku = ux8_ad_seed_product(
        &env,
        cat_id,
        "UX8在售零规格商品",
        "on_sale",
        Some(500),
        Some(500),
        &[("已删", true)],
        false,
    )
    .await;
    let p_off = ux8_ad_seed_product(
        &env,
        cat_id,
        "UX8下架目标商品",
        "off_sale",
        Some(800),
        Some(900),
        &[("L", false)],
        false,
    )
    .await;
    let p_draft = ux8_ad_seed_product(
        &env,
        cat_id,
        "UX8草稿目标商品",
        "draft",
        Some(100),
        Some(200),
        &[("默认", false)],
        false,
    )
    .await;
    let p_deleted = ux8_ad_seed_product(
        &env,
        cat_id,
        "UX8软删目标商品",
        "on_sale",
        Some(300),
        Some(300),
        &[("X", false)],
        true,
    )
    .await;
    let missing_pid = 98_765_432i64;

    // 单条创建：jump_type=product 直接返回 enriched
    let ad_on = ux8_ad_create(&env, "UX8广告-在售", "product", &p_on.to_string(), 100).await;
    assert_eq!(ad_on["jump_target_product"]["available"], true, "{ad_on}");
    assert_eq!(ad_on["jump_target_product"]["name"], "UX8在售目标商品");
    assert_eq!(ad_on["jump_target_product"]["price_min_cents"], 1200);
    assert_eq!(ad_on["jump_target_product"]["price_max_cents"], 3400);
    assert_eq!(
        ad_on["jump_target_product"]["spec_summary"],
        "2 个规格：S / M"
    );
    let ad_on_id = ad_on["id"].as_i64().unwrap();

    // 构造各状态目标广告（脏 jump_target 直接 UPDATE 模拟历史脏数据）
    let cases: Vec<(String, String, i32, bool)> = vec![
        (
            "UX8状态-零规格".to_string(),
            p_zero_sku.to_string(),
            90,
            true,
        ),
        ("UX8状态-下架".to_string(), p_off.to_string(), 80, true),
        ("UX8状态-草稿".to_string(), p_draft.to_string(), 70, true),
        ("UX8状态-软删".to_string(), p_deleted.to_string(), 60, true),
        (
            "UX8状态-缺失".to_string(),
            missing_pid.to_string(),
            50,
            true,
        ),
        ("UX8状态-脏abc".to_string(), "abc".to_string(), 40, true),
        ("UX8状态-脏负数".to_string(), "-2".to_string(), 30, true),
        ("UX8状态-脏0".to_string(), "0".to_string(), 20, true),
        ("UX8状态-微页面".to_string(), "home".to_string(), 10, false),
        ("UX8状态-分类".to_string(), cat_id.to_string(), 5, false),
    ];
    let mut ad_ids: Vec<i64> = Vec::new();
    for (title, raw_target, priority, is_product) in &cases {
        let jump_type = if *is_product {
            "product"
        } else if raw_target == "home" {
            "page"
        } else {
            "category"
        };
        let initial_target = if jump_type == "product" {
            p_on.to_string()
        } else {
            raw_target.clone()
        };
        let created = ux8_ad_create(&env, title, jump_type, &initial_target, *priority).await;
        let ad_id = created["id"].as_i64().unwrap();
        if *is_product {
            sqlx::query("UPDATE ad_config SET jump_target = $2 WHERE id = $1")
                .bind(ad_id)
                .bind(raw_target)
                .execute(&env.pool)
                .await
                .unwrap();
        }
        ad_ids.push(ad_id);
    }

    let (status, list) = mkt_req(
        &env,
        Method::GET,
        "/admin/marketing/ads?page=1&page_size=50",
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let items = list["items"].as_array().unwrap();
    let by_id: std::collections::HashMap<i64, &Value> = items
        .iter()
        .map(|it| (it["id"].as_i64().unwrap(), it))
        .collect();

    let j0 = &by_id[&ad_ids[0]]["jump_target_product"];
    assert_eq!(j0["available"], true);
    assert_eq!(j0["name"], "UX8在售零规格商品");
    assert_eq!(j0["spec_summary"], "未配置规格");

    for idx in [1usize, 2] {
        let j = &by_id[&ad_ids[idx]]["jump_target_product"];
        assert_eq!(j["available"], false, "idx={idx}: {j}");
        assert!(
            j["name"].as_str().is_some(),
            "off/draft name populated: {j}"
        );
        assert!(j["price_min_cents"].as_i64().is_some(), "{j}");
        assert!(j["price_max_cents"].as_i64().is_some(), "{j}");
        assert!(j["spec_summary"].as_str().is_some(), "{j}");
    }
    assert_eq!(
        by_id[&ad_ids[1]]["jump_target_product"]["name"],
        "UX8下架目标商品"
    );
    assert_eq!(
        by_id[&ad_ids[1]]["jump_target_product"]["price_min_cents"],
        800
    );
    assert_eq!(
        by_id[&ad_ids[1]]["jump_target_product"]["price_max_cents"],
        900
    );
    assert_eq!(
        by_id[&ad_ids[1]]["jump_target_product"]["spec_summary"],
        "1 个规格：L"
    );
    assert_eq!(
        by_id[&ad_ids[2]]["jump_target_product"]["name"],
        "UX8草稿目标商品"
    );
    assert_eq!(
        by_id[&ad_ids[2]]["jump_target_product"]["spec_summary"],
        "默认规格"
    );

    // 软删、不存在、脏 jump_target：available=false 且其余 4 字段全 null
    for idx in 3..=7 {
        assert!(
            !by_id[&ad_ids[idx]]["jump_target_product"].is_null(),
            "jump_type=product 必须出现 jump_target_product 键"
        );
        assert_jump_unavailable_all_null(&by_id[&ad_ids[idx]]["jump_target_product"]);
    }
    // 非 product 跳转（page / category）不出现该键
    for idx in [8usize, 9] {
        assert!(
            by_id[&ad_ids[idx]].get("jump_target_product").is_none(),
            "非 product 不得出现键: {}",
            by_id[&ad_ids[idx]]
        );
    }

    // 单条 enable / disable / 重复 enable（提前返回分支）/ update 到非 product
    for action in ["disable", "enable", "enable"] {
        let (status, body) = mkt_req(
            &env,
            Method::POST,
            &format!("/admin/marketing/ads/{ad_on_id}/{action}"),
            MKT_CONFIG,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["jump_target_product"]["available"], true, "{body}");
        assert_eq!(body["jump_target_product"]["name"], "UX8在售目标商品");
    }

    let (status, patched) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/ads/{ad_on_id}"),
        MKT_CONFIG,
        Some(json!({ "jump_type": "page", "jump_target": "home", "priority": 101 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{patched}");
    assert!(patched.get("jump_target_product").is_none(), "{patched}");

    // 单条 update 到软删目标：仍返回 200 且 jump_target_product 全 null
    let (status, patched_del) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/ads/{ad_on_id}"),
        MKT_CONFIG,
        Some(json!({ "jump_type": "product", "jump_target": p_deleted.to_string() })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{patched_del}");
    assert_jump_unavailable_all_null(&patched_del["jump_target_product"]);

    env.cleanup().await;
}

async fn ux8_pg_stat_view(pool: &sqlx::PgPool) -> Option<String> {
    let schema: Option<String> = sqlx::query_scalar(
        "SELECT n.nspname FROM pg_catalog.pg_extension e \
         JOIN pg_catalog.pg_namespace n ON n.oid = e.extnamespace \
         WHERE e.extname = 'pg_stat_statements'",
    )
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();
    schema.map(|s| format!("\"{}\".pg_stat_statements", s.replace('"', "\"\"")))
}

async fn ux8_sql_calls(pool: &sqlx::PgPool, view: &str, prefix: &str) -> i64 {
    sqlx::query_scalar(&format!(
        "SELECT COALESCE(SUM(calls), 0)::bigint FROM {view} \
         WHERE dbid = (SELECT oid FROM pg_database WHERE datname = current_database()) \
           AND position($1 in query) = 1"
    ))
    .bind(prefix)
    .fetch_one(pool)
    .await
    .unwrap()
}

const UX8_AD_PRODUCT_SQL_PREFIX: &str =
    "SELECT id, name, status, deleted_at, price_min_cents, price_max_cents FROM product WHERE id = ANY(";
const UX8_AD_SKU_SQL_PREFIX: &str = "SELECT product_id, spec_text FROM sku WHERE product_id = ANY(";

#[tokio::test]
async fn ux8_ads_sql_budget_and_mp_popup_ad_bytes_unchanged() {
    if !require_env() {
        return;
    }
    let env = setup_env().await.unwrap();
    let cat_id: i64 = sqlx::query_scalar(
        "INSERT INTO category (level, name, status, created_by, updated_by) \
         VALUES (1, 'UX8预算分类', 1, 1, 1) RETURNING id",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();

    let mut product_ad_ids = Vec::new();
    for i in 0..15 {
        let pid = ux8_ad_seed_product(
            &env,
            cat_id,
            &format!("UX8批量目标商品{i}"),
            "on_sale",
            Some(1000 + i),
            Some(2000 + i),
            &[("S", false), ("M", false)],
            false,
        )
        .await;
        let ad = ux8_ad_create(
            &env,
            &format!("UX8批量商品广告{i}"),
            "product",
            &pid.to_string(),
            100 - i,
        )
        .await;
        product_ad_ids.push(ad["id"].as_i64().unwrap());
    }
    for i in 0..3 {
        ux8_ad_create(
            &env,
            &format!("UX8仅页面跳转广告{i}"),
            "page",
            "home",
            5 - i,
        )
        .await;
    }

    if let Some(view) = ux8_pg_stat_view(&env.pool).await {
        let p0 = ux8_sql_calls(&env.pool, &view, UX8_AD_PRODUCT_SQL_PREFIX).await;
        let s0 = ux8_sql_calls(&env.pool, &view, UX8_AD_SKU_SQL_PREFIX).await;
        for _ in 0..3 {
            let (status, list) = mkt_req(
                &env,
                Method::GET,
                "/admin/marketing/ads?page=1&page_size=50",
                MKT_READ,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{list}");
            assert_eq!(list["items"].as_array().unwrap().len(), 18);
            for item in list["items"].as_array().unwrap() {
                if item["jump_type"] == "product" {
                    assert_eq!(item["jump_target_product"]["available"], true, "{item}");
                    assert_eq!(
                        item["jump_target_product"]["spec_summary"],
                        "2 个规格：S / M"
                    );
                } else {
                    assert!(item.get("jump_target_product").is_none(), "{item}");
                }
            }
        }
        let p1 = ux8_sql_calls(&env.pool, &view, UX8_AD_PRODUCT_SQL_PREFIX).await;
        let s1 = ux8_sql_calls(&env.pool, &view, UX8_AD_SKU_SQL_PREFIX).await;
        assert_eq!(p1 - p0, 3, "3 次列表商品补齐 SQL 应恰好各 1 次（无 N+1）");
        assert_eq!(s1 - s0, 3, "3 次列表 SKU 补齐 SQL 应恰好各 1 次（无 N+1）");

        // 单页没有 product 跳转时额外查询为 0
        for _ in 0..2 {
            let (status, only_page) = mkt_req(
                &env,
                Method::GET,
                "/admin/marketing/ads?keyword=UX8%E4%BB%85%E9%A1%B5%E9%9D%A2%E8%B7%B3%E8%BD%AC%E5%B9%BF%E5%91%8A&page=1&page_size=50",
                MKT_READ,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{only_page}");
            assert_eq!(only_page["items"].as_array().unwrap().len(), 3);
        }
        let p2 = ux8_sql_calls(&env.pool, &view, UX8_AD_PRODUCT_SQL_PREFIX).await;
        let s2 = ux8_sql_calls(&env.pool, &view, UX8_AD_SKU_SQL_PREFIX).await;
        assert_eq!(
            (p2 - p1, s2 - s1),
            (0, 0),
            "无 product 跳转不得发商品/SKU 补齐 SQL"
        );
    } else {
        eprintln!("SKIP pg_stat_statements SQL budget assertion (extension not installed)");
    }

    // 小程序 /api/popup-ad 响应逐字节不变：仅有 ad 与 14 个原始字段、顺序与紧凑编码不变
    sqlx::query("UPDATE ad_config SET priority = -1000 WHERE title LIKE 'UX8仅页面跳转广告%'")
        .execute(&env.pool)
        .await
        .unwrap();
    let (tok, _uid) = mp_login_user(&env, "ux8-ad-mp-1", "13900009991").await;
    let res = env
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/popup-ad")
                .header("authorization", format!("Bearer {tok}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let raw_bytes = res.into_body().collect().await.unwrap().to_bytes();
    let raw = std::str::from_utf8(&raw_bytes).unwrap().to_string();
    let parsed: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(parsed["ad"]["id"].as_i64().unwrap(), product_ad_ids[0]);
    assert!(parsed["ad"].get("jump_target_product").is_none(), "{raw}");
    let ad = &parsed["ad"];
    let keys = [
        "id",
        "title",
        "image_url",
        "asset_id",
        "jump_type",
        "jump_target",
        "start_at",
        "end_at",
        "priority",
        "status",
        "created_at",
        "updated_at",
    ];
    let mut expected_ad = String::from("{");
    for (idx, k) in keys.iter().enumerate() {
        if idx > 0 {
            expected_ad.push(',');
        }
        expected_ad.push_str(&serde_json::to_string(k).unwrap());
        expected_ad.push(':');
        expected_ad.push_str(&serde_json::to_string(&ad[*k]).unwrap());
    }
    expected_ad.push('}');
    let expected_raw = format!("{{\"ad\":{expected_ad}}}");
    assert_eq!(
        raw, expected_raw,
        "MP popup-ad JSON 必须逐字节等于原始 14 字段输出"
    );

    // 当天第二次进入 → {"ad":null} 逐字节不变
    let res2 = env
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/popup-ad")
                .header("authorization", format!("Bearer {tok}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let raw2 = res2.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&raw2[..], b"{\"ad\":null}");

    // 商品软删后 MP 跳过该广告 → 全部不可展示时输出 {"ad":null}
    sqlx::query("UPDATE product SET deleted_at = now() WHERE id IN (SELECT (jump_target)::bigint FROM ad_config WHERE jump_type = 'product')")
        .execute(&env.pool)
        .await
        .unwrap();
    let (tok2, _uid2) = mp_login_user(&env, "ux8-ad-mp-2", "13900009992").await;
    let res3 = env
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/popup-ad")
                .header("authorization", format!("Bearer {tok2}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let raw3 = res3.into_body().collect().await.unwrap().to_bytes();
    let page_raw = std::str::from_utf8(&raw3).unwrap();
    let page_val: Value = serde_json::from_str(page_raw).unwrap();
    assert_eq!(page_val["ad"]["jump_type"], "page", "{page_raw}");
    assert!(
        page_val["ad"].get("jump_target_product").is_none(),
        "{page_raw}"
    );

    // 全部停用后 → 新用户返回 {"ad":null} 逐字节不变
    sqlx::query("UPDATE ad_config SET status = 'disabled'")
        .execute(&env.pool)
        .await
        .unwrap();
    let (tok3, _uid3) = mp_login_user(&env, "ux8-ad-mp-3", "13900009993").await;
    let res4 = env
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/popup-ad")
                .header("authorization", format!("Bearer {tok3}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let raw4 = res4.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&raw4[..], b"{\"ad\":null}");

    env.cleanup().await;
}
