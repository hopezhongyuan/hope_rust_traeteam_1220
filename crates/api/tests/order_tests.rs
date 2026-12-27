mod common;

use std::sync::atomic::{AtomicU64, Ordering};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use chrono::{DateTime, Duration, FixedOffset, TimeZone, Utc};
use common::*;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use shop_domain::order::*;
use tower::ServiceExt;

const ORDER_OPS: i64 = 500;
const ORDER_READ: &str = "order:read";
const ORDER_SHIP: &str = "order:read,order:ship";
const ORDER_REFUND: &str = "order:read,order:refund";
const ORDER_AFTERSALE: &str = "order:read,order:aftersale";
const ORDER_ALL: &str = "order:read,order:ship,order:refund,order:aftersale";

static SEQ: AtomicU64 = AtomicU64::new(0);

fn uniq(prefix: &str) -> String {
    format!("{prefix}{}", SEQ.fetch_add(1, Ordering::SeqCst))
}

fn beijing_utc(year: i32, month: u32, day: u32, hour: u32, min: u32, sec: u32) -> DateTime<Utc> {
    FixedOffset::east_opt(8 * 3600)
        .unwrap()
        .with_ymd_and_hms(year, month, day, hour, min, sec)
        .unwrap()
        .with_timezone(&Utc)
}

async fn admin_order_req(
    env: &TestEnv,
    method: Method,
    uri: &str,
    perms: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    request(env, method, uri, Some((ORDER_OPS, perms)), body).await
}

async fn request_raw_headers(
    env: &TestEnv,
    method: Method,
    uri: &str,
    headers: &[(String, String)],
    body: Option<&str>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    let request = match body {
        Some(raw) => builder
            .header("content-type", "application/json")
            .body(Body::from(raw.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    };
    let response = env.router.clone().oneshot(request).await.unwrap();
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

async fn setup_product(env: &TestEnv, price_cents: i32, stock: i32) -> (i64, i64) {
    let root = create_category(env, &uniq("订单根类"), None).await;
    let leaf = create_category(env, &uniq("订单叶类"), Some(root)).await;
    let (product_id, sku_id) = create_publishable_product(
        env,
        &uniq("订单测试商品"),
        &uniq("SPU-"),
        leaf,
        &uniq("SKU-"),
        price_cents,
    )
    .await;
    if stock > 0 {
        seed_inventory(env, sku_id, stock).await;
    }
    (product_id, sku_id)
}

async fn create_address_ok(
    env: &TestEnv,
    token: &str,
    receiver: &str,
    phone: &str,
    is_default: bool,
) -> i64 {
    let (status, body) = mp_authed(
        env,
        Method::POST,
        "/mp/addresses",
        token,
        Some(json!({
            "receiver": receiver,
            "phone": phone,
            "province": "浙江省",
            "city": "杭州市",
            "district": "西湖区",
            "detail": "文三路 90 号 3 幢 502",
            "is_default": is_default
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create address failed: {body}");
    body["id"].as_i64().unwrap()
}

async fn new_user_with_address(env: &TestEnv, openid: &str, phone: &str) -> (String, i64, i64) {
    let (token, user_id) = mp_login_user(env, openid, phone).await;
    let address_id = create_address_ok(env, &token, "林小满", phone, true).await;
    (token, user_id, address_id)
}

async fn submit_order(
    env: &TestEnv,
    token: &str,
    sku_id: i64,
    qty: i32,
    address_id: i64,
    coupon_instance_id: Option<i64>,
    nonce: Option<&str>,
) -> (StatusCode, Value) {
    let nonce = nonce.map(str::to_string).unwrap_or_else(unique_nonce);
    let mut body = json!({
        "sku_id": sku_id,
        "qty": qty,
        "address_id": address_id,
        "nonce": nonce,
    });
    if let Some(coupon) = coupon_instance_id {
        body["coupon_instance_id"] = json!(coupon);
    }
    mp_authed(env, Method::POST, "/mp/orders", token, Some(body)).await
}

async fn order_ok(env: &TestEnv, token: &str, sku_id: i64, qty: i32, address_id: i64) -> Value {
    let (status, body) = submit_order(env, token, sku_id, qty, address_id, None, None).await;
    assert_eq!(status, StatusCode::OK, "submit order failed: {body}");
    body
}

async fn order_ok_with(
    env: &TestEnv,
    token: &str,
    sku_id: i64,
    qty: i32,
    address_id: i64,
    coupon_instance_id: Option<i64>,
) -> Value {
    let (status, body) = submit_order(
        env,
        token,
        sku_id,
        qty,
        address_id,
        coupon_instance_id,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "submit order failed: {body}");
    body
}

async fn prepay_ok(env: &TestEnv, token: &str, order_id: i64) -> Value {
    let (status, body) = mp_authed(
        env,
        Method::POST,
        &format!("/mp/orders/{order_id}/pay"),
        token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "prepay failed: {body}");
    body
}

async fn send_notify_event(env: &TestEnv, event: &PaymentNotifyEvent) -> (StatusCode, Value) {
    let (headers, body) = env.payment_gateway.notification_request(event);
    request_raw_headers(
        env,
        Method::POST,
        "/mp/payments/wechat/notify",
        &headers,
        Some(&body),
    )
    .await
}

async fn notify_paid(
    env: &TestEnv,
    transaction_id: &str,
    order_no: &str,
    amount_cents: i32,
) -> (StatusCode, Value) {
    let event = PaymentNotifyEvent {
        transaction_id: transaction_id.to_string(),
        out_trade_no: order_no.to_string(),
        amount_cents,
        trade_state: "SUCCESS".to_string(),
        success_time: None,
        app_id: None,
        mch_id: None,
    };
    send_notify_event(env, &event).await
}

async fn pay_order_ok(env: &TestEnv, order: &Value, transaction_id: &str) {
    let order_no = order["order_no"].as_str().unwrap();
    let pay_amount = order["pay_amount"].as_i64().unwrap() as i32;
    let (status, body) = notify_paid(env, transaction_id, order_no, pay_amount).await;
    assert_eq!(status, StatusCode::OK, "payment callback failed: {body}");
    assert_eq!(body["result"], "success", "{body}");
    assert_eq!(body["order_status"], "paid", "{body}");
}

async fn ship_ok(env: &TestEnv, order_id: i64, tracking_no: &str) -> Value {
    let (status, body) = admin_order_req(
        env,
        Method::POST,
        &format!("/admin/orders/{order_id}/ship"),
        ORDER_SHIP,
        Some(json!({ "company": "顺丰速运", "tracking_no": tracking_no })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "ship failed: {body}");
    body
}

async fn confirm_receipt_ok(env: &TestEnv, token: &str, order_id: i64) -> Value {
    let (status, body) = mp_authed(
        env,
        Method::POST,
        &format!("/mp/orders/{order_id}/confirm-receipt"),
        token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "confirm receipt failed: {body}");
    body
}

async fn complete_order_ok(
    env: &TestEnv,
    token: &str,
    order: &Value,
    transaction_id: &str,
) -> Value {
    pay_order_ok(env, order, transaction_id).await;
    let order_id = order["id"].as_i64().unwrap();
    ship_ok(env, order_id, &format!("SF{:010}", order_id)).await;
    confirm_receipt_ok(env, token, order_id).await
}

async fn set_order_timestamps(
    env: &TestEnv,
    order_id: i64,
    created_at: Option<DateTime<Utc>>,
    shipped_at: Option<DateTime<Utc>>,
    completed_at: Option<DateTime<Utc>>,
) {
    sqlx::query(
        "UPDATE orders SET created_at = COALESCE($2, created_at), \
                shipped_at = COALESCE($3, shipped_at), \
                completed_at = COALESCE($4, completed_at) WHERE id = $1",
    )
    .bind(order_id)
    .bind(created_at)
    .bind(shipped_at)
    .bind(completed_at)
    .execute(&env.pool)
    .await
    .unwrap();
}

async fn apply_after_sale(
    env: &TestEnv,
    token: &str,
    order_ref: &str,
    body: Value,
) -> (StatusCode, Value) {
    mp_authed(
        env,
        Method::POST,
        &format!("/mp/orders/{order_ref}/after-sales"),
        token,
        Some(body),
    )
    .await
}

async fn apply_refund_only_ok(
    env: &TestEnv,
    token: &str,
    order_id: i64,
    item_id: i64,
    qty: i32,
    amount: i32,
) -> Value {
    let (status, body) = apply_after_sale(
        env,
        token,
        &order_id.to_string(),
        json!({
            "type": "refund_only",
            "reason": "商品与描述不符",
            "description": "收到后有明显色差",
            "items": [{ "order_item_id": item_id, "qty": qty, "refund_amount": amount }]
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "apply after-sale failed: {body}");
    body
}

async fn approve_after_sale(
    env: &TestEnv,
    after_sale_ref: &str,
    perms: &str,
) -> (StatusCode, Value) {
    admin_order_req(
        env,
        Method::POST,
        &format!("/admin/after-sales/{after_sale_ref}/approve"),
        perms,
        None,
    )
    .await
}

async fn balance_of(env: &TestEnv, sku_id: i64) -> (i32, i32) {
    sqlx::query_as("SELECT on_hand, locked FROM inventory_balance WHERE sku_id = $1")
        .bind(sku_id)
        .fetch_optional(&env.pool)
        .await
        .unwrap()
        .unwrap_or((0, 0))
}

async fn ledger_count(env: &TestEnv, sku_id: i64, biz_type: &str, doc_no: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_ledger WHERE sku_id = $1 AND biz_type = $2 AND doc_no = $3",
    )
    .bind(sku_id)
    .bind(biz_type)
    .bind(doc_no)
    .fetch_one(&env.pool)
    .await
    .unwrap()
}

async fn order_count(env: &TestEnv) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM orders")
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

async fn payment_count(env: &TestEnv, order_id: i64) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM payment WHERE order_id = $1")
        .bind(order_id)
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

async fn refund_count(env: &TestEnv, order_id: i64) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM refund WHERE order_id = $1")
        .bind(order_id)
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

async fn anomaly_count(env: &TestEnv, order_no: &str, kind: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM order_anomaly WHERE order_no = $1 AND type = $2")
        .bind(order_no)
        .bind(kind)
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

// ======================= 正常路径（18 条） =======================

#[tokio::test]
async fn ord_n_01_submit_order_locks_stock_and_snapshots() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-n01", "13800000001").await;

    let (status, order) = submit_order(&env, &token, sku_id, 2, address_id, None, None).await;
    assert_eq!(status, StatusCode::OK, "{order}");
    assert_eq!(order["status"], "pending_pay");
    assert_eq!(order["item_amount"], 19800);
    assert_eq!(order["pay_amount"], 19800);
    assert_eq!(order["shipping_fee"], 0);
    assert_eq!(order["discount_amount"], 0);
    assert!(order["order_no"]
        .as_str()
        .unwrap()
        .starts_with("HP20261219"));
    assert_eq!(order["order_no"].as_str().unwrap().len(), 18);
    assert_eq!(order["items"][0]["qty"], 2);
    assert_eq!(order["items"][0]["unit_price"], 9900);
    assert_eq!(order["items"][0]["item_amount"], 19800);
    assert!(order["items"][0]["product_name"]
        .as_str()
        .unwrap()
        .starts_with("订单测试商品"));
    assert_eq!(order["address"]["receiver"], "林小满");
    assert_eq!(order["address"]["phone"], "13800000001");

    let order_no = order["order_no"].as_str().unwrap();
    assert_eq!(balance_of(&env, sku_id).await, (5, 2));
    assert_eq!(ledger_count(&env, sku_id, "lock", order_no).await, 1);
    assert_eq!(ledger_count(&env, sku_id, "deduct", order_no).await, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_n_02_payment_callback_paid_deducts_and_snapshots_commission() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    env.distributor.set(Some(9001));
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, user_id, address_id) = new_user_with_address(&env, "ord-n02", "13800000002").await;
    let order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();

    // 预支付返回 JSAPI 调起参数且复用同一订单号
    let prepay = prepay_ok(&env, &token, order_id).await;
    assert_eq!(prepay["order_no"], order_no);
    assert_eq!(prepay["pay_amount"], 19800);
    assert_eq!(prepay["sign_type"], "RSA");
    assert_eq!(prepay["app_id"], "wxmockappid000001");
    assert!(prepay["package"]
        .as_str()
        .unwrap()
        .starts_with("prepay_id="));
    assert!(!prepay["pay_sign"].as_str().unwrap().is_empty());
    assert_eq!(env.payment_gateway.prepay_call_count(), 1);

    let (status, body) = notify_paid(&env, "4200000000000000000000000002", &order_no, 19800).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["result"], "success");
    assert_eq!(body["order_status"], "paid");

    let detail = env
        .order
        .mp_get_order(user_id, &order_id.to_string())
        .await
        .unwrap();
    assert_eq!(detail.status, "paid");
    assert_eq!(
        detail.payment.as_ref().unwrap().transaction_id,
        "4200000000000000000000000002"
    );
    assert_eq!(detail.l1_bps, 1000);
    assert_eq!(detail.l1_amount, 1980);
    assert_eq!(detail.l2_bps, 500);
    assert_eq!(detail.l2_amount, 990);
    assert_eq!(detail.point_awarded, 198);
    assert!(detail.paid_at.is_some());

    assert_eq!(payment_count(&env, order_id).await, 1);
    assert_eq!(balance_of(&env, sku_id).await, (3, 0));
    assert_eq!(ledger_count(&env, sku_id, "deduct", &order_no).await, 1);
    assert_eq!(env.marketing.paid_call_count(), 1);
    assert_eq!(env.commission.snapshot_call_count(), 1);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_n_03_admin_ship_creates_shipment_and_log() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-n03", "13800000003").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    pay_order_ok(&env, &order, "4200000000000000000000000003").await;

    let (status, body) = admin_order_req(
        &env,
        Method::POST,
        &format!("/admin/orders/{order_id}/ship"),
        ORDER_SHIP,
        Some(json!({ "company": "顺丰速运", "tracking_no": "SF1234567890" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "shipped");
    assert_eq!(body["shipment"]["company"], "顺丰速运");
    assert_eq!(body["shipment"]["tracking_no"], "SF1234567890");
    assert_eq!(body["shipment"]["tracking_change_count"], 0);

    let shipment_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM shipment WHERE order_id = $1")
            .bind(order_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(shipment_count, 1);
    let ship_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM order_log WHERE order_id = $1 AND action = 'ship'",
    )
    .bind(order_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(ship_logs, 1);
    let op_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE module = 'order' AND action = 'order.ship' AND result = 1",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(op_logs, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_n_04_auto_confirm_after_10_days_idempotent() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-n04", "13800000004").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    pay_order_ok(&env, &order, "4200000000000000000000000004").await;
    ship_ok(&env, order_id, "SF202612190004").await;
    let shipped_at = fixed_now() - Duration::days(10);
    set_order_timestamps(&env, order_id, None, Some(shipped_at), None).await;

    let result = env.order.run_auto_confirm(fixed_now()).await.unwrap();
    assert_eq!(result.confirmed, 1);
    let detail = env.order.mp_get_order(999_999, &order_id.to_string()).await;
    assert!(detail.is_err(), "ownership check must reject other user");
    let detail = env
        .order
        .admin_get_order(
            &AdminOrderActor {
                operator_id: ORDER_OPS,
                operator_name: "测试".into(),
                role_name: "测试".into(),
                is_super: true,
                can_read: true,
                can_ship: true,
                can_refund: true,
                can_aftersale: true,
            },
            &order_id.to_string(),
        )
        .await
        .unwrap();
    assert_eq!(detail.status, "completed");
    let completed_at = detail.completed_at.unwrap();
    assert_eq!(completed_at, fixed_now());

    let again = env.order.run_auto_confirm(fixed_now()).await.unwrap();
    assert_eq!(again.confirmed, 0);
    let detail_again = env
        .order
        .admin_get_order(
            &AdminOrderActor {
                operator_id: ORDER_OPS,
                operator_name: "测试".into(),
                role_name: "测试".into(),
                is_super: true,
                can_read: true,
                can_ship: true,
                can_refund: true,
                can_aftersale: true,
            },
            &order_id.to_string(),
        )
        .await
        .unwrap();
    assert_eq!(detail_again.completed_at, Some(completed_at));
    env.cleanup().await;
}

#[tokio::test]
async fn ord_n_05_after_sale_apply_pending_partial_line() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-n05", "13800000005").await;
    let order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let completed = complete_order_ok(&env, &token, &order, "4200000000000000000000000005").await;
    let completed_at = fixed_now() - Duration::days(6);
    set_order_timestamps(&env, order_id, None, None, Some(completed_at)).await;
    let item_id = completed["items"][0]["id"].as_i64().unwrap();

    let (status, after_sale) = apply_after_sale(
        &env,
        &token,
        &order_id.to_string(),
        json!({
            "type": "refund_only",
            "reason": "尺码不合适",
            "description": "未拆封",
            "items": [{ "order_item_id": item_id, "qty": 1, "refund_amount": 9900 }]
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{after_sale}");
    assert_eq!(after_sale["status"], "pending");
    assert_eq!(after_sale["amount"], 9900);
    assert_eq!(after_sale["item_count"], 1);
    assert_eq!(after_sale["items"].as_array().unwrap().len(), 1);
    assert_eq!(after_sale["items"][0]["qty"], 1);
    assert_eq!(after_sale["items"][0]["refund_amount"], 9900);
    assert!(after_sale["after_sale_no"]
        .as_str()
        .unwrap()
        .starts_with("AS20261219"));
    assert_eq!(after_sale["after_sale_no"].as_str().unwrap().len(), 16);

    let detail = env.order.mp_get_order(999_999, &order_id.to_string()).await;
    assert!(detail.is_err());
    let detail = env
        .order
        .mp_get_order(
            sqlx::query_scalar::<_, i64>("SELECT id FROM \"user\" WHERE phone_hash = $1")
                .bind(shop_infra::settings::hash_phone("13800000005"))
                .fetch_one(&env.pool)
                .await
                .unwrap(),
            &order_id.to_string(),
        )
        .await
        .unwrap();
    assert_eq!(detail.status, "completed");
    assert_eq!(detail.refunded_amount, 0);
    let apply_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM order_log WHERE order_id = $1 AND action = 'after_sale_apply'",
    )
    .bind(order_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(apply_logs, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_n_06_user_cancel_pending_releases_stock() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-n06", "13800000006").await;
    let order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap();
    assert_eq!(balance_of(&env, sku_id).await, (5, 2));

    let (status, body) = mp_authed(
        &env,
        Method::POST,
        &format!("/mp/orders/{order_id}/cancel"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "cancelled");
    assert_eq!(body["close_reason"], "user");
    assert_eq!(balance_of(&env, sku_id).await, (5, 0));
    assert_eq!(ledger_count(&env, sku_id, "unlock", order_no).await, 1);

    // 幂等重复取消不重复释放
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        &format!("/mp/orders/{order_id}/cancel"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ledger_count(&env, sku_id, "unlock", order_no).await, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_n_07_timeout_cancel_releases_stock_and_logs() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-n07", "13800000007").await;
    let order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();
    // 一个未超时的订单不应被取消
    let fresh = order_ok(&env, &token, sku_id, 1, address_id).await;
    let fresh_id = fresh["id"].as_i64().unwrap();

    set_order_timestamps(
        &env,
        order_id,
        Some(fixed_now() - Duration::minutes(31)),
        None,
        None,
    )
    .await;
    let result = env.order.run_timeout_cancel(fixed_now()).await.unwrap();
    assert_eq!(result.cancelled, 1);
    assert_eq!(result.released, 1);
    assert_eq!(result.failed, 0);

    let row: (String, Option<String>) =
        sqlx::query_as("SELECT status, close_reason FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(row, ("cancelled".to_string(), Some("timeout".to_string())));
    assert_eq!(balance_of(&env, sku_id).await, (5, 1));
    assert_eq!(ledger_count(&env, sku_id, "unlock", &order_no).await, 1);
    let timeout_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM order_log WHERE order_id = $1 AND action = 'timeout_cancel'",
    )
    .bind(order_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(timeout_logs, 1);

    let fresh_status: String = sqlx::query_scalar("SELECT status FROM orders WHERE id = $1")
        .bind(fresh_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(fresh_status, "pending_pay");

    // 重复执行不再变更
    let again = env.order.run_timeout_cancel(fixed_now()).await.unwrap();
    assert_eq!(again.cancelled, 0);
    assert_eq!(ledger_count(&env, sku_id, "unlock", &order_no).await, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_n_08_after_sale_approve_refunds_partial_and_notifies() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-n08", "13800000008").await;
    let order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let completed = complete_order_ok(&env, &token, &order, "4200000000000000000000000008").await;
    let item_id = completed["items"][0]["id"].as_i64().unwrap();
    let after_sale = apply_refund_only_ok(&env, &token, order_id, item_id, 1, 9900).await;
    let after_sale_no = after_sale["after_sale_no"].as_str().unwrap().to_string();

    let (status, approved) = approve_after_sale(&env, &after_sale_no, ORDER_REFUND).await;
    assert_eq!(status, StatusCode::OK, "{approved}");
    assert_eq!(approved["status"], "completed");
    assert_eq!(approved["refund"]["status"], "success");
    assert_eq!(approved["refund"]["amount"], 9900);
    assert_eq!(
        approved["refund"]["idempotency_key"],
        format!("refund:{after_sale_no}")
    );
    assert_eq!(approved["refund"]["refund_no"], after_sale_no);

    let detail = env
        .order
        .mp_get_order(
            sqlx::query_scalar::<_, i64>("SELECT id FROM \"user\" WHERE phone_hash = $1")
                .bind(shop_infra::settings::hash_phone("13800000008"))
                .fetch_one(&env.pool)
                .await
                .unwrap(),
            &order_id.to_string(),
        )
        .await
        .unwrap();
    assert_eq!(detail.status, "completed");
    assert_eq!(detail.refunded_amount, 9900);
    assert_eq!(detail.items[0].refunded_qty, 1);
    assert_eq!(detail.items[0].refunded_amount, 9900);
    assert_eq!(detail.items[0].refundable_qty, 1);
    assert_eq!(detail.items[0].refundable_amount, 9900);

    assert_eq!(refund_count(&env, order_id).await, 1);
    assert_eq!(env.payment_gateway.refund_call_count(), 1);
    assert_eq!(env.marketing.refund_call_count(), 1);
    assert_eq!(env.marketing.refund_effective_count(), 1);
    let reversal_calls = env.commission.reversal_calls();
    assert_eq!(reversal_calls.len(), 1);
    assert_eq!(reversal_calls[0].refund_amount, 9900);
    assert_eq!(env.commission.reversal_effective_count(), 1);
    let refund_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM order_log WHERE order_id = $1 AND action = 'refund_success'",
    )
    .bind(order_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(refund_logs, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_n_09_order_detail_snapshot_unaffected_by_product_price_change() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, user_id, address_id) = new_user_with_address(&env, "ord-n09", "13800000009").await;
    let order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let original_name = order["items"][0]["product_name"]
        .as_str()
        .unwrap()
        .to_string();

    sqlx::query("UPDATE product SET name = '改名后的商品' WHERE id = $1")
        .bind(product_id)
        .execute(&env.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE sku SET price_cents = 12345, spec_text = '新规格' WHERE id = $1")
        .bind(sku_id)
        .execute(&env.pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE user_address SET receiver = '新收货人', detail = '新地址 123 号' WHERE id = $1",
    )
    .bind(address_id)
    .execute(&env.pool)
    .await
    .unwrap();

    let detail = env
        .order
        .mp_get_order(user_id, &order_id.to_string())
        .await
        .unwrap();
    assert_eq!(detail.items[0].product_name, original_name);
    assert_eq!(detail.items[0].unit_price, 9900);
    assert_eq!(detail.items[0].item_amount, 19800);
    assert_eq!(detail.address.as_ref().unwrap().receiver, "林小满");
    assert_eq!(
        detail.address.as_ref().unwrap().detail,
        "文三路 90 号 3 幢 502"
    );
    env.cleanup().await;
}

#[tokio::test]
async fn ord_n_10_set_default_address_unique() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, _user_id) = mp_login_user(&env, "ord-n10", "13800000010").await;
    let first = create_address_ok(&env, &token, "林小满", "13800000010", true).await;
    let second = create_address_ok(&env, &token, "周予涵", "13700000010", false).await;

    let (status, list) = mp_authed(&env, Method::GET, "/mp/addresses", &token, None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], 2);
    let items = list["items"].as_array().unwrap();
    assert_eq!(items[0]["id"], first);
    assert_eq!(items[0]["is_default"], true);
    assert_eq!(items[1]["is_default"], false);

    let (status, body) = mp_authed(
        &env,
        Method::POST,
        &format!("/mp/addresses/{second}/default"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["is_default"], true);

    let (_, list) = mp_authed(&env, Method::GET, "/mp/addresses", &token, None).await;
    let items = list["items"].as_array().unwrap();
    let defaults: Vec<i64> = items
        .iter()
        .filter(|item| item["is_default"].as_bool() == Some(true))
        .map(|item| item["id"].as_i64().unwrap())
        .collect();
    assert_eq!(defaults, vec![second]);
    let old_default = items.iter().find(|item| item["id"] == first).unwrap();
    assert_eq!(old_default["is_default"], false);

    // 删除默认地址后不自动指定
    let (status, body) = mp_authed(
        &env,
        Method::DELETE,
        &format!("/mp/addresses/{second}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, list) = mp_authed(&env, Method::GET, "/mp/addresses", &token, None).await;
    let items = list["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["is_default"], false);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_n_11_cancel_after_sale_reopens_application() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-n11", "13800000011").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let completed = complete_order_ok(&env, &token, &order, "4200000000000000000000000011").await;
    let item_id = completed["items"][0]["id"].as_i64().unwrap();
    let after_sale = apply_refund_only_ok(&env, &token, order_id, item_id, 1, 9900).await;
    let after_sale_id = after_sale["id"].as_i64().unwrap();

    let (status, closed) = mp_authed(
        &env,
        Method::POST,
        &format!("/mp/after-sales/{after_sale_id}/cancel"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{closed}");
    assert_eq!(closed["status"], "closed");

    let (status, again) = apply_refund_only_status(&env, &token, order_id, item_id, 1, 9900).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["status"], "pending");
    assert_ne!(again["after_sale_no"], after_sale["after_sale_no"]);
    env.cleanup().await;
}

async fn apply_refund_only_status(
    env: &TestEnv,
    token: &str,
    order_id: i64,
    item_id: i64,
    qty: i32,
    amount: i32,
) -> (StatusCode, Value) {
    apply_after_sale(
        env,
        token,
        &order_id.to_string(),
        json!({
            "type": "refund_only",
            "reason": "商品与描述不符",
            "items": [{ "order_item_id": item_id, "qty": qty, "refund_amount": amount }]
        }),
    )
    .await
}

#[tokio::test]
async fn ord_n_12_after_sale_allowed_on_day_7_deadline() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-n12", "13800000012").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let completed = complete_order_ok(&env, &token, &order, "4200000000000000000000000012").await;
    let item_id = completed["items"][0]["id"].as_i64().unwrap();
    // fixed_now = 2026-12-19 10:00 +08；完成于 12-12 23:59:59 → 截止 12-19 23:59:59
    set_order_timestamps(
        &env,
        order_id,
        None,
        None,
        Some(beijing_utc(2026, 12, 12, 23, 59, 59)),
    )
    .await;
    let (status, body) = apply_refund_only_status(&env, &token, order_id, item_id, 1, 9900).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "pending");
    env.cleanup().await;
}

#[tokio::test]
async fn ord_n_13_multi_line_after_sale_full_amount_no_shipping() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_shoe_pid, shoe_sku) = setup_product(&env, 21200, 5).await;
    let (tee_pid, tee_sku) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-n13", "13800000013").await;
    let order = order_ok(&env, &token, shoe_sku, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    pay_order_ok(&env, &order, "4200000000000000000000000013").await;
    // 追加第二行并同步订单金额（两行：鞋 21200、T 恤 9900）
    let tee_item_id: i64 = sqlx::query_scalar(
        "INSERT INTO order_item \
         (order_id, spu_id, sku_id, product_name, sku_code, sku_spec, image_url, unit_price, qty, \
          item_amount, paid_amount, created_at) \
         VALUES ($1, $2, $3, '基础纯棉 T 恤', 'TEE-1', '黑/M', '', 9900, 1, 9900, 9900, $4) RETURNING id",
    )
    .bind(order_id)
    .bind(tee_pid)
    .bind(tee_sku)
    .bind(fixed_now())
    .fetch_one(&env.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE orders SET item_amount = 31100, pay_amount = 31100 WHERE id = $1")
        .bind(order_id)
        .execute(&env.pool)
        .await
        .unwrap();
    ship_ok(&env, order_id, "SF202612190013").await;
    confirm_receipt_ok(&env, &token, order_id).await;
    let (status, after_sale) = apply_after_sale(
        &env,
        &token,
        &order_id.to_string(),
        json!({
            "type": "refund_only",
            "reason": "多行商品问题",
            "items": [
                { "order_item_id": order["items"][0]["id"].as_i64().unwrap(), "qty": 1 },
                { "order_item_id": tee_item_id, "qty": 1 }
            ]
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{after_sale}");
    assert_eq!(after_sale["amount"], 31100);
    assert_eq!(after_sale["item_count"], 2);
    assert_eq!(after_sale["items"].as_array().unwrap().len(), 2);
    let amounts: Vec<i64> = after_sale["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["refund_amount"].as_i64().unwrap())
        .collect();
    assert_eq!(amounts, vec![21200, 9900]);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_n_14_partial_refund_then_remaining_item_and_order_refunded() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, user_id, address_id) = new_user_with_address(&env, "ord-n14", "13800000014").await;
    let order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let completed = complete_order_ok(&env, &token, &order, "4200000000000000000000000014").await;
    let item_id = completed["items"][0]["id"].as_i64().unwrap();

    let first = apply_refund_only_ok(&env, &token, order_id, item_id, 1, 9900).await;
    let (status, body) =
        approve_after_sale(&env, first["after_sale_no"].as_str().unwrap(), ORDER_REFUND).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "completed");
    let detail = env
        .order
        .mp_get_order(user_id, &order_id.to_string())
        .await
        .unwrap();
    assert_eq!(detail.status, "completed");
    assert_eq!(detail.refunded_amount, 9900);

    // 7 天内再申请剩余 1 件
    let second = apply_refund_only_ok(&env, &token, order_id, item_id, 1, 9900).await;
    let (status, body) = approve_after_sale(
        &env,
        second["after_sale_no"].as_str().unwrap(),
        ORDER_REFUND,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "completed");
    let detail = env
        .order
        .mp_get_order(user_id, &order_id.to_string())
        .await
        .unwrap();
    assert_eq!(detail.status, "refunded");
    assert_eq!(detail.refunded_amount, 19800);
    assert_eq!(detail.close_reason.as_deref(), Some("refund"));
    assert_eq!(detail.items[0].refunded_qty, 2);
    assert_eq!(detail.items[0].refundable_qty, 0);
    assert_eq!(refund_count(&env, order_id).await, 2);
    // 退款不回补库存
    assert_eq!(balance_of(&env, sku_id).await, (3, 0));
    env.cleanup().await;
}

#[tokio::test]
async fn ord_n_15_quote_discounts_and_coupon_snapshot() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    env.marketing.set_quote_override(MarketingQuoteResult {
        item_amount: 10000,
        member_discount_amount: 1000,
        coupon_discount_amount: 1000,
        pay_amount: 8000,
        coupon_instance_id: Some(77),
    });
    let (_product_id, sku_id) = setup_product(&env, 10000, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-n15", "13800000015").await;
    let order = order_ok_with(&env, &token, sku_id, 1, address_id, Some(66)).await;
    assert_eq!(order["item_amount"], 10000);
    assert_eq!(order["member_discount_amount"], 1000);
    assert_eq!(order["coupon_discount_amount"], 1000);
    assert_eq!(order["discount_amount"], 2000);
    assert_eq!(order["pay_amount"], 8000);
    assert_eq!(order["shipping_fee"], 0);
    assert_eq!(order["coupon_instance_id"], 77);
    let order_no = order["order_no"].as_str().unwrap().to_string();
    let quote_calls = env.marketing.quote_calls();
    assert_eq!(quote_calls.len(), 1);
    assert_eq!(quote_calls[0].idempotency_key, format!("quote:{order_no}"));
    assert_eq!(quote_calls[0].coupon_instance_id, Some(66));
    assert_eq!(quote_calls[0].order_no, order_no);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_n_16_payment_calls_paid_points_and_commission_snapshot() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    env.distributor.set(Some(9002));
    env.marketing.set_points_awarded(80);
    env.commission.set_snapshot(CommissionSnapshot {
        l1_bps: 1000,
        l1_amount: 800,
        l2_bps: 500,
        l2_amount: 400,
    });
    let (_product_id, sku_id) = setup_product(&env, 8000, 5).await;
    let (token, user_id, address_id) = new_user_with_address(&env, "ord-n16", "13800000016").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    assert_eq!(order["pay_amount"], 8000);
    pay_order_ok(&env, &order, "4200000000000000000000000016").await;
    let detail = env
        .order
        .mp_get_order(user_id, &order["id"].as_i64().unwrap().to_string())
        .await
        .unwrap();
    assert_eq!(detail.point_awarded, 80);
    assert_eq!(detail.l1_bps, 1000);
    assert_eq!(detail.l1_amount, 800);
    assert_eq!(detail.l2_bps, 500);
    assert_eq!(detail.l2_amount, 400);
    let paid_calls = env.marketing.paid_call_count();
    assert_eq!(paid_calls, 1);
    let paid_req = env.commission.snapshot_calls();
    assert_eq!(paid_req[0].distributor_id, Some(9002));
    assert_eq!(paid_req[0].pay_amount, 8000);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_n_17_admin_cancel_paid_refunds_without_release() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-n17", "13800000017").await;
    let order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();
    pay_order_ok(&env, &order, "4200000000000000000000000017").await;
    assert_eq!(balance_of(&env, sku_id).await, (3, 0));

    let (status, body) = admin_order_req(
        &env,
        Method::POST,
        &format!("/admin/orders/{order_id}/cancel"),
        ORDER_REFUND,
        Some(json!({ "reason": "用户要求取消" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "cancelled");
    assert_eq!(body["close_reason"], "admin");
    assert_eq!(body["refunds"].as_array().unwrap().len(), 1);
    assert_eq!(body["refunds"][0]["status"], "success");
    assert_eq!(body["refunds"][0]["amount"], 19800);
    assert_eq!(body["refunded_amount"], 19800);
    // 不调用 08 release，库存不回补（支付扣减后 on_hand=3, locked=0）
    assert_eq!(balance_of(&env, sku_id).await, (3, 0));
    assert_eq!(ledger_count(&env, sku_id, "unlock", &order_no).await, 0);
    assert_eq!(ledger_count(&env, sku_id, "release", &order_no).await, 0);
    assert_eq!(env.payment_gateway.refund_call_count(), 1);
    assert_eq!(env.marketing.refund_call_count(), 1);
    assert_eq!(env.commission.reversal_call_count(), 1);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_n_18_after_sale_timeout_48h_reminder_keeps_pending() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-n18", "13800000018").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let completed = complete_order_ok(&env, &token, &order, "4200000000000000000000000018").await;
    let item_id = completed["items"][0]["id"].as_i64().unwrap();
    let after_sale = apply_refund_only_ok(&env, &token, order_id, item_id, 1, 9900).await;
    let after_sale_id = after_sale["id"].as_i64().unwrap();

    // 未满 48 小时不提醒
    let early = env
        .order
        .run_after_sale_reminders(fixed_now())
        .await
        .unwrap();
    assert_eq!(early.reminded, 0);

    // 已超过 48 小时：提醒并记日志，状态仍为待处理
    sqlx::query("UPDATE after_sale SET created_at = $2 WHERE id = $1")
        .bind(after_sale_id)
        .bind(fixed_now() - Duration::hours(49))
        .execute(&env.pool)
        .await
        .unwrap();
    let result = env
        .order
        .run_after_sale_reminders(fixed_now())
        .await
        .unwrap();
    assert_eq!(result.reminded, 1);
    assert_eq!(env.order_alert.after_sale_timeout_count(), 1);
    let (status, reminded_at): (String, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT status, reminded_at FROM after_sale WHERE id = $1")
            .bind(after_sale_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(status, "pending");
    assert!(reminded_at.is_some());
    let log_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM order_log WHERE order_id = $1 AND action = 'after_sale_reminder'",
    )
    .bind(order_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(log_count, 1);
    let again = env
        .order
        .run_after_sale_reminders(fixed_now())
        .await
        .unwrap();
    assert_eq!(again.reminded, 0);
    env.cleanup().await;
}

// ======================= 异常与边界（23 条） =======================

#[tokio::test]
async fn ord_e_02_insufficient_stock_no_order_no_lock() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 1).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e02", "13800000022").await;
    let (status, body) = submit_order(&env, &token, sku_id, 2, address_id, None, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "INSUFFICIENT_STOCK");
    assert_eq!(body["details"]["available"], 1);
    assert_eq!(body["details"]["requested"], 2);
    assert_eq!(order_count(&env).await, 0);
    assert_eq!(balance_of(&env, sku_id).await, (1, 0));
    let lock_ledgers: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_ledger WHERE sku_id = $1 AND biz_type = 'lock'",
    )
    .bind(sku_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(lock_ledgers, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_03_timeout_cancel_and_callback_concurrent_one_wins() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e03", "13800000023").await;
    let order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();
    set_order_timestamps(
        &env,
        order_id,
        Some(fixed_now() - Duration::minutes(31)),
        None,
        None,
    )
    .await;

    let (notify_result, cancel_result) = tokio::join!(
        notify_paid(&env, "4200000000000000000000000023", &order_no, 19800),
        env.order.run_timeout_cancel(fixed_now())
    );
    let (notify_status, notify_body) = notify_result;
    let cancel_result = cancel_result.unwrap();
    let status: String = sqlx::query_scalar("SELECT status FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    let payments = payment_count(&env, order_id).await;
    let deducts = ledger_count(&env, sku_id, "deduct", &order_no).await;
    let unlocks = ledger_count(&env, sku_id, "unlock", &order_no).await;
    let cancelled_anomaly = anomaly_count(&env, &order_no, "cancelled_order_paid").await;

    match status.as_str() {
        "cancelled" => {
            assert_eq!(notify_status, StatusCode::OK, "{notify_body}");
            assert_eq!(notify_body["result"], "anomaly_refund", "{notify_body}");
            assert_eq!(cancel_result.cancelled, 1);
            assert_eq!(payments, 0);
            assert_eq!(deducts, 0);
            assert_eq!(unlocks, 1);
            assert_eq!(cancelled_anomaly, 1);
            assert_eq!(balance_of(&env, sku_id).await, (5, 0));
            assert_eq!(env.marketing.paid_call_count(), 0);
            assert_eq!(env.commission.snapshot_call_count(), 0);
            // 异常退款：已取消订单收到支付回调记为异常并退款
            let refund_status: Option<String> =
                sqlx::query_scalar("SELECT status FROM refund WHERE order_id = $1")
                    .bind(order_id)
                    .fetch_optional(&env.pool)
                    .await
                    .unwrap();
            assert_eq!(refund_status.as_deref(), Some("success"));
        }
        "paid" => {
            assert_eq!(notify_status, StatusCode::OK, "{notify_body}");
            assert_eq!(notify_body["result"], "success", "{notify_body}");
            assert_eq!(cancel_result.cancelled, 0);
            assert_eq!(payments, 1);
            assert_eq!(deducts, 1);
            assert_eq!(unlocks, 0);
            assert_eq!(cancelled_anomaly, 0);
            assert_eq!(balance_of(&env, sku_id).await, (3, 0));
        }
        other => panic!("unexpected concurrent result status: {other}"),
    }
    assert!(!(payments > 0 && cancelled_anomaly > 0));
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_04_refund_exceeds_line_paid() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e04", "13800000024").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let completed = complete_order_ok(&env, &token, &order, "4200000000000000000000000024").await;
    let item_id = completed["items"][0]["id"].as_i64().unwrap();
    let (status, body) = apply_refund_only_status(&env, &token, order_id, item_id, 1, 10000).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "REFUND_EXCEEDS_PAID");
    let after_sale_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM after_sale")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(after_sale_count, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_05_concurrent_after_sale_approve_only_one_refund() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e05", "13800000025").await;
    let order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let completed = complete_order_ok(&env, &token, &order, "4200000000000000000000000025").await;
    let item_id = completed["items"][0]["id"].as_i64().unwrap();
    let after_sale = apply_refund_only_ok(&env, &token, order_id, item_id, 1, 9900).await;
    let after_sale_id = after_sale["id"].as_i64().unwrap();
    let auth = env.auth_token(ORDER_OPS, ORDER_REFUND).await;
    let headers = [("authorization", format!("Bearer {auth}"))];
    let uri = format!("/admin/after-sales/{after_sale_id}/approve");
    let (first, second) = tokio::join!(
        request_with_headers(&env, Method::POST, &uri, &headers, None),
        request_with_headers(&env, Method::POST, &uri, &headers, None)
    );
    let mut statuses = vec![first.0, second.0];
    statuses.sort();
    assert_eq!(
        statuses,
        vec![StatusCode::OK, StatusCode::CONFLICT],
        "first={} second={}",
        first.1,
        second.1
    );
    let conflict_body = if first.0 == StatusCode::CONFLICT {
        &first.1
    } else {
        &second.1
    };
    assert_eq!(conflict_body["code"], "AFTER_SALE_ALREADY_PROCESSED");
    assert_eq!(refund_count(&env, order_id).await, 1);
    assert_eq!(env.payment_gateway.refund_call_count(), 1);
    let (after_sale_status, refunded_amount): (String, i32) = sqlx::query_as(
        "SELECT a.status, o.refunded_amount FROM after_sale a JOIN orders o ON o.id = a.order_id WHERE a.id = $1",
    )
    .bind(after_sale_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(after_sale_status, "completed");
    assert_eq!(refunded_amount, 9900);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_06_after_sale_expired_day_8() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e06", "13800000026").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let completed = complete_order_ok(&env, &token, &order, "4200000000000000000000000026").await;
    let item_id = completed["items"][0]["id"].as_i64().unwrap();
    // fixed_now = 2026-12-19 10:00 +08；完成于 12-11 23:59:59 → 截止 12-18 23:59:59，第 8 天已超期
    set_order_timestamps(
        &env,
        order_id,
        None,
        None,
        Some(beijing_utc(2026, 12, 11, 23, 59, 59)),
    )
    .await;
    let (status, body) = apply_refund_only_status(&env, &token, order_id, item_id, 1, 9900).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "AFTER_SALE_EXPIRED");
    assert!(body["message"].as_str().unwrap().contains("7 天"));
    let after_sale_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM after_sale")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(after_sale_count, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_07_shipped_order_user_cancel_conflict() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e07", "13800000027").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    pay_order_ok(&env, &order, "4200000000000000000000000027").await;
    ship_ok(&env, order_id, "SF202612190027").await;
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        &format!("/mp/orders/{order_id}/cancel"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "ORDER_NOT_CANCELABLE");
    let current: String = sqlx::query_scalar("SELECT status FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(current, "shipped");
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_08_pending_order_admin_ship_conflict() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e08", "13800000028").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let (status, body) = admin_order_req(
        &env,
        Method::POST,
        &format!("/admin/orders/{order_id}/ship"),
        ORDER_SHIP,
        Some(json!({ "company": "顺丰速运", "tracking_no": "SF202612190028" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "ORDER_NOT_SHIPPABLE");
    let shipment_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM shipment WHERE order_id = $1")
            .bind(order_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(shipment_count, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_09_duplicate_confirm_receipt_returns_original() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e09", "13800000029").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    pay_order_ok(&env, &order, "4200000000000000000000000029").await;
    ship_ok(&env, order_id, "SF202612190029").await;
    let first = confirm_receipt_ok(&env, &token, order_id).await;
    let second = confirm_receipt_ok(&env, &token, order_id).await;
    assert_eq!(first["status"], "completed");
    assert_eq!(second["status"], "completed");
    assert_eq!(first["completed_at"], second["completed_at"]);
    let confirm_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM order_log WHERE order_id = $1 AND action = 'confirm_receipt'",
    )
    .bind(order_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(confirm_logs, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_10_after_sale_exists_conflict() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e10", "13800000030").await;
    let order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let completed = complete_order_ok(&env, &token, &order, "4200000000000000000000000030").await;
    let item_id = completed["items"][0]["id"].as_i64().unwrap();
    apply_refund_only_ok(&env, &token, order_id, item_id, 1, 9900).await;
    let (status, body) = apply_refund_only_status(&env, &token, order_id, item_id, 1, 9900).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "AFTER_SALE_EXISTS");
    let after_sale_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM after_sale")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(after_sale_count, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_11_amount_mismatch_rejects_and_records_anomaly() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e11", "13800000031").await;
    let order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();
    let (status, body) = notify_paid(&env, "4200000000000000000000000031", &order_no, 19700).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "PAYMENT_AMOUNT_MISMATCH");
    let current: String = sqlx::query_scalar("SELECT status FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(current, "pending_pay");
    assert_eq!(payment_count(&env, order_id).await, 0);
    assert_eq!(anomaly_count(&env, &order_no, "amount_mismatch").await, 1);
    assert_eq!(
        env.order_alert.anomaly_kinds(),
        vec!["amount_mismatch".to_string()]
    );
    assert_eq!(balance_of(&env, sku_id).await, (5, 2));
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_12_forged_signature_returns_401_no_writes() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e12", "13800000032").await;
    let order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();
    let event = PaymentNotifyEvent {
        transaction_id: "4200000000000000000000000032".to_string(),
        out_trade_no: order_no.clone(),
        amount_cents: 19800,
        trade_state: "SUCCESS".to_string(),
        success_time: None,
        app_id: None,
        mch_id: None,
    };
    let (headers, body) = env.payment_gateway.notification_request(&event);

    // 伪造签名
    let mut forged_headers = headers.clone();
    for (name, value) in &mut forged_headers {
        if name.eq_ignore_ascii_case("Wechatpay-Signature") {
            *value = "Zm9yZ2VkLXNpZ25hdHVyZQ==".to_string();
        }
    }
    let (status, response) = request_raw_headers(
        &env,
        Method::POST,
        "/mp/payments/wechat/notify",
        &forged_headers,
        Some(&body),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{response}");
    assert_eq!(response["code"], "PAYMENT_SIGNATURE_INVALID");

    // 篡改报文
    let tampered_body = body.replace("支付成功", "支付失败");
    let (status, response) = request_raw_headers(
        &env,
        Method::POST,
        "/mp/payments/wechat/notify",
        &headers,
        Some(&tampered_body),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{response}");

    // 缺少签名头
    let (status, response) = request_raw_headers(
        &env,
        Method::POST,
        "/mp/payments/wechat/notify",
        &[],
        Some(&body),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{response}");

    let current: String = sqlx::query_scalar("SELECT status FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(current, "pending_pay");
    assert_eq!(payment_count(&env, order_id).await, 0);
    let anomaly_total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM order_anomaly")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(anomaly_total, 0);
    // 伪造回调未进入业务校验，仅验签计数不增加
    assert_eq!(env.payment_gateway.verified_callback_count(), 0);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_13_duplicate_ship_conflict_single_shipment() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e13", "13800000033").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    pay_order_ok(&env, &order, "4200000000000000000000000033").await;
    ship_ok(&env, order_id, "SF202612190033").await;
    let (status, body) = admin_order_req(
        &env,
        Method::POST,
        &format!("/admin/orders/{order_id}/ship"),
        ORDER_SHIP,
        Some(json!({ "company": "顺丰速运", "tracking_no": "SF202612190034" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "ALREADY_SHIPPED");
    let shipment_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM shipment WHERE order_id = $1")
            .bind(order_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(shipment_count, 1);
    let ship_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM order_log WHERE order_id = $1 AND action = 'ship'",
    )
    .bind(order_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(ship_logs, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_14_missing_refund_permission_403_and_failed_log() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e14", "13800000034").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let completed = complete_order_ok(&env, &token, &order, "4200000000000000000000000034").await;
    let item_id = completed["items"][0]["id"].as_i64().unwrap();
    let after_sale = apply_refund_only_ok(&env, &token, order_id, item_id, 1, 9900).await;
    let after_sale_id = after_sale["id"].as_i64().unwrap();

    let (status, body) =
        approve_after_sale(&env, &after_sale_id.to_string(), ORDER_AFTERSALE).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "FORBIDDEN");
    assert_eq!(refund_count(&env, order_id).await, 0);
    assert_eq!(env.payment_gateway.refund_call_count(), 0);
    let after_sale_status: String =
        sqlx::query_scalar("SELECT status FROM after_sale WHERE id = $1")
            .bind(after_sale_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(after_sale_status, "pending");
    let failed_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE module = 'order' AND action = 'order.aftersale_approve' AND result = 0 AND error_code = 'FORBIDDEN'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(failed_logs, 1);
    let success_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE module = 'order' AND action = 'order.aftersale_approve' AND result = 1",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(success_logs, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_15_after_sale_zero_amount_validation() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e15", "13800000035").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let completed = complete_order_ok(&env, &token, &order, "4200000000000000000000000035").await;
    let item_id = completed["items"][0]["id"].as_i64().unwrap();

    let (status, body) = apply_refund_only_status(&env, &token, order_id, item_id, 1, 0).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["field"], "refund_amount");

    let (status, body) = apply_after_sale(
        &env,
        &token,
        &order_id.to_string(),
        json!({
            "type": "refund_only",
            "reason": "商品问题",
            "amount": 0,
            "items": [{ "order_item_id": item_id, "qty": 1 }]
        }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["field"], "amount");

    // 凭证超过 3 张
    let (status, body) = apply_after_sale(
        &env,
        &token,
        &order_id.to_string(),
        json!({
            "type": "refund_only",
            "reason": "商品问题",
            "evidence_urls": ["https://a/1.png", "https://a/2.png", "https://a/3.png", "https://a/4.png"],
            "items": [{ "order_item_id": item_id, "qty": 1, "refund_amount": 9900 }]
        }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["field"], "evidence_urls");

    let after_sale_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM after_sale")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(after_sale_count, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_16_address_limit_20() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token, _user_id) = mp_login_user(&env, "ord-e16", "13800000036").await;
    for index in 0..20 {
        let address_id = create_address_ok(
            &env,
            &token,
            &format!("收货人{index:02}"),
            "13800000036",
            index == 0,
        )
        .await;
        assert!(address_id > 0);
    }
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/addresses",
        &token,
        Some(json!({
            "receiver": "第21条",
            "phone": "13800000036",
            "province": "浙江省",
            "city": "杭州市",
            "district": "西湖区",
            "detail": "文三路 90 号 3 幢 502"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "ADDRESS_LIMIT");
    let (_, list) = mp_authed(&env, Method::GET, "/mp/addresses", &token, None).await;
    assert_eq!(list["total"], 20);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_17_duplicate_submit_returns_original_no_relock() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e17", "13800000037").await;
    let nonce = "same-nonce-e17";
    let (s1, first) = submit_order(&env, &token, sku_id, 2, address_id, None, Some(nonce)).await;
    assert_eq!(s1, StatusCode::OK, "{first}");
    let (s2, second) = submit_order(&env, &token, sku_id, 2, address_id, None, Some(nonce)).await;
    let (s3, third) = submit_order(&env, &token, sku_id, 2, address_id, None, Some(nonce)).await;
    assert_eq!(s2, StatusCode::OK, "{second}");
    assert_eq!(s3, StatusCode::OK, "{third}");
    assert_eq!(first["order_no"], second["order_no"]);
    assert_eq!(first["order_no"], third["order_no"]);
    assert_eq!(order_count(&env).await, 1);
    let order_no = first["order_no"].as_str().unwrap();
    assert_eq!(ledger_count(&env, sku_id, "lock", order_no).await, 1);
    assert_eq!(balance_of(&env, sku_id).await, (5, 2));
    assert_eq!(env.marketing.quote_call_count(), 1);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_18_refunded_order_refund_again_conflict() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e18", "13800000038").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let completed = complete_order_ok(&env, &token, &order, "4200000000000000000000000038").await;
    let item_id = completed["items"][0]["id"].as_i64().unwrap();
    let after_sale = apply_refund_only_ok(&env, &token, order_id, item_id, 1, 9900).await;
    let after_sale_no = after_sale["after_sale_no"].as_str().unwrap().to_string();
    let (status, body) = approve_after_sale(&env, &after_sale_no, ORDER_REFUND).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(refund_count(&env, order_id).await, 1);

    // 已退款订单再次发起退款：后台取消 / 再次审核均 409，退款记录仍 1 条
    let (status, body) = admin_order_req(
        &env,
        Method::POST,
        &format!("/admin/orders/{order_id}/cancel"),
        ORDER_REFUND,
        Some(json!({ "reason": "重复退款" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "ORDER_NOT_CANCELABLE");

    let (status, body) = approve_after_sale(&env, &after_sale_no, ORDER_REFUND).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "AFTER_SALE_ALREADY_PROCESSED");

    let (status, body) = apply_refund_only_status(&env, &token, order_id, item_id, 1, 9900).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "ORDER_NOT_AFTER_SALEABLE");

    assert_eq!(refund_count(&env, order_id).await, 1);
    assert_eq!(env.payment_gateway.refund_call_count(), 1);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_19_qty_exceeds_refundable() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e19", "13800000039").await;
    let order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let completed = complete_order_ok(&env, &token, &order, "4200000000000000000000000039").await;
    let item_id = completed["items"][0]["id"].as_i64().unwrap();
    let first = apply_refund_only_ok(&env, &token, order_id, item_id, 1, 9900).await;
    let (status, body) =
        approve_after_sale(&env, first["after_sale_no"].as_str().unwrap(), ORDER_REFUND).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = apply_refund_only_status(&env, &token, order_id, item_id, 2, 9900).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "QTY_EXCEEDS_REFUNDABLE");
    assert_eq!(body["field"], "qty");
    let after_sale_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM after_sale")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(after_sale_count, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_20_line_fully_refunded_refund_exceeds_paid() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (tee_pid, tee_sku) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e20", "13800000040").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    pay_order_ok(&env, &order, "4200000000000000000000000040").await;
    let tee_item_id: i64 = sqlx::query_scalar(
        "INSERT INTO order_item \
         (order_id, spu_id, sku_id, product_name, sku_code, sku_spec, image_url, unit_price, qty, \
          item_amount, paid_amount, created_at) \
         VALUES ($1, $2, $3, '第二件商品', 'TEE-E20', '黑/M', '', 9900, 1, 9900, 9900, $4) RETURNING id",
    )
    .bind(order_id)
    .bind(tee_pid)
    .bind(tee_sku)
    .bind(fixed_now())
    .fetch_one(&env.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE orders SET item_amount = 19800, pay_amount = 19800 WHERE id = $1")
        .bind(order_id)
        .execute(&env.pool)
        .await
        .unwrap();
    ship_ok(&env, order_id, "SF202612190040").await;
    confirm_receipt_ok(&env, &token, order_id).await;
    let _ = tee_item_id;

    let line_a = order["items"][0]["id"].as_i64().unwrap();
    let first = apply_refund_only_ok(&env, &token, order_id, line_a, 1, 9900).await;
    let (status, body) =
        approve_after_sale(&env, first["after_sale_no"].as_str().unwrap(), ORDER_REFUND).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["order_status"], "completed");
    assert_eq!(body["order_refunded_amount"], 9900);

    // 该行已全部退完，再次申请该行返回 409 REFUND_EXCEEDS_PAID
    let (status, body) = apply_refund_only_status(&env, &token, order_id, line_a, 1, 9900).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "REFUND_EXCEEDS_PAID");
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_21_coupon_unavailable_no_order_no_lock() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    env.marketing.set_coupon_unavailable();
    let (_product_id, sku_id) = setup_product(&env, 10000, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e21", "13800000041").await;
    let (status, body) = submit_order(&env, &token, sku_id, 1, address_id, Some(88), None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "COUPON_UNAVAILABLE");
    assert_eq!(order_count(&env).await, 0);
    assert_eq!(balance_of(&env, sku_id).await, (5, 0));
    let lock_ledgers: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_ledger WHERE sku_id = $1 AND biz_type = 'lock'",
    )
    .bind(sku_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(lock_ledgers, 0);
    assert_eq!(env.marketing.quote_call_count(), 1);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_22_payment_side_effects_replayed_3_times_effective_once() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    env.distributor.set(Some(9003));
    env.marketing.set_points_awarded(80);
    env.commission.set_snapshot(CommissionSnapshot {
        l1_bps: 1000,
        l1_amount: 800,
        l2_bps: 500,
        l2_amount: 400,
    });
    let (_product_id, sku_id) = setup_product(&env, 8000, 5).await;
    let (token, user_id, address_id) = new_user_with_address(&env, "ord-e22", "13800000042").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();

    for index in 0..3 {
        let (status, body) =
            notify_paid(&env, "4200000000000000000000000042", &order_no, 8000).await;
        assert_eq!(status, StatusCode::OK, "push {index}: {body}");
        if index == 0 {
            assert_eq!(body["result"], "success", "{body}");
        } else {
            assert_eq!(body["result"], "idempotent_success", "{body}");
        }
    }
    assert_eq!(payment_count(&env, order_id).await, 1);
    assert_eq!(ledger_count(&env, sku_id, "deduct", &order_no).await, 1);
    assert_eq!(env.marketing.paid_call_count(), 3);
    assert_eq!(env.marketing.paid_effective_count(), 1);
    assert_eq!(env.commission.snapshot_call_count(), 3);
    assert_eq!(env.commission.snapshot_effective_count(), 1);
    let detail = env
        .order
        .mp_get_order(user_id, &order_id.to_string())
        .await
        .unwrap();
    assert_eq!(detail.point_awarded, 80);
    assert_eq!(detail.l1_bps, 1000);
    assert_eq!(detail.l1_amount, 800);
    assert_eq!(detail.l2_bps, 500);
    assert_eq!(detail.l2_amount, 400);
    assert_eq!(payment_count(&env, order_id).await, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_23_release_missing_sku_id_400_then_valid_release() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e23", "13800000043").await;
    let order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();

    let (status, body) = internal_request(
        &env,
        Method::POST,
        "/internal/inventory/release",
        Some(SERVICE_TOKEN),
        Some(json!({ "biz_no": order_no.clone(), "qty": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "VALIDATION_ERROR");
    assert_eq!(body["field"], "sku_id");
    assert_eq!(balance_of(&env, sku_id).await, (5, 2));

    let (status, body) = internal_request(
        &env,
        Method::POST,
        "/internal/inventory/release",
        Some(SERVICE_TOKEN),
        Some(json!({ "biz_no": order_no.clone(), "sku_id": sku_id, "qty": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["available"], 5);
    assert_eq!(balance_of(&env, sku_id).await, (5, 0));
    assert_eq!(ledger_count(&env, sku_id, "unlock", &order_no).await, 1);

    // 补齐后按 SKU 释放成功；随后用户取消走同一幂等键不重复释放
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        &format!("/mp/orders/{order_id}/cancel"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "cancelled");
    assert_eq!(ledger_count(&env, sku_id, "unlock", &order_no).await, 1);
    env.cleanup().await;
}

// ======================= 补充业务规则与安全用例 =======================

#[tokio::test]
async fn ord_after_sale_reject_requires_reason_and_user_can_reapply() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, user_id, address_id) =
        new_user_with_address(&env, "ord-reject", "13800000044").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let completed = complete_order_ok(&env, &token, &order, "4200000000000000000000000044").await;
    let item_id = completed["items"][0]["id"].as_i64().unwrap();
    let after_sale = apply_refund_only_ok(&env, &token, order_id, item_id, 1, 9900).await;
    let after_sale_id = after_sale["id"].as_i64().unwrap();

    // 拒绝理由为空 → 400 字段级错误
    let (status, body) = admin_order_req(
        &env,
        Method::POST,
        &format!("/admin/after-sales/{after_sale_id}/reject"),
        ORDER_AFTERSALE,
        Some(json!({ "reason": "  " })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["field"], "reason");

    // 无 order:aftersale 权限 → 403 并写失败日志
    let (status, body) = admin_order_req(
        &env,
        Method::POST,
        &format!("/admin/after-sales/{after_sale_id}/reject"),
        ORDER_REFUND,
        Some(json!({ "reason": "不符合条件" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let denied: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE module = 'order' AND action = 'order.aftersale_reject' AND result = 0",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(denied, 1);

    // 正常拒绝
    let (status, rejected) = admin_order_req(
        &env,
        Method::POST,
        &format!("/admin/after-sales/{after_sale_id}/reject"),
        ORDER_AFTERSALE,
        Some(json!({ "reason": "商品已正常签收，色差在说明范围内" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rejected}");
    assert_eq!(rejected["status"], "rejected");
    assert_eq!(
        rejected["reject_reason"],
        "商品已正常签收，色差在说明范围内"
    );
    let detail = env
        .order
        .mp_get_after_sale(user_id, &after_sale_id.to_string())
        .await
        .unwrap();
    assert_eq!(detail.status, "rejected");
    assert_eq!(
        detail.reject_reason.as_deref(),
        Some("商品已正常签收，色差在说明范围内")
    );
    let order_status: String = sqlx::query_scalar("SELECT status FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(order_status, "completed");

    // 拒绝后仍可在窗口内重新申请
    let (status, again) = apply_refund_only_status(&env, &token, order_id, item_id, 1, 9900).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["status"], "pending");
    env.cleanup().await;
}

#[tokio::test]
async fn ord_return_refund_requires_return_confirm_before_refund() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, user_id, address_id) =
        new_user_with_address(&env, "ord-return", "13800000045").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let completed = complete_order_ok(&env, &token, &order, "4200000000000000000000000045").await;
    let item_id = completed["items"][0]["id"].as_i64().unwrap();
    let (status, after_sale) = apply_after_sale(
        &env,
        &token,
        &order_id.to_string(),
        json!({
            "type": "return_refund",
            "reason": "质量问题",
            "description": "需要退货",
            "items": [{ "order_item_id": item_id, "qty": 1, "refund_amount": 9900 }]
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{after_sale}");
    let after_sale_id = after_sale["id"].as_i64().unwrap();

    // 无 order:refund 权限不可同意退款
    let (status, body) =
        approve_after_sale(&env, &after_sale_id.to_string(), ORDER_AFTERSALE).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // 同意（退货退款）：进入退货中，不发起退款
    let (status, approved) =
        approve_after_sale(&env, &after_sale_id.to_string(), ORDER_REFUND).await;
    assert_eq!(status, StatusCode::OK, "{approved}");
    assert_eq!(approved["status"], "returning");
    assert!(approved.get("refund").map(|v| v.is_null()).unwrap_or(true));
    assert_eq!(refund_count(&env, order_id).await, 0);
    assert_eq!(env.payment_gateway.refund_call_count(), 0);

    // 退货中用户不可撤销
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        &format!("/mp/after-sales/{after_sale_id}/cancel"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "AFTER_SALE_NOT_CANCELABLE");

    // 未确认退货不能完成退款；确认退货后触发退款
    let (status, body) = admin_order_req(
        &env,
        Method::POST,
        &format!("/admin/after-sales/{after_sale_id}/confirm-return"),
        ORDER_AFTERSALE,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = admin_order_req(
        &env,
        Method::POST,
        &format!("/admin/after-sales/{after_sale_id}/confirm-return"),
        ORDER_REFUND,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "completed");
    assert_eq!(body["refund"]["status"], "success");
    assert_eq!(body["order_status"], "refunded");
    assert_eq!(body["order_refunded_amount"], 9900);
    assert_eq!(env.payment_gateway.refund_call_count(), 1);
    // 退款不回补库存
    assert_eq!(balance_of(&env, sku_id).await, (4, 0));

    // 重复退货确认 409
    let (status, body) = admin_order_req(
        &env,
        Method::POST,
        &format!("/admin/after-sales/{after_sale_id}/confirm-return"),
        ORDER_REFUND,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "AFTER_SALE_NOT_RETURNABLE");

    let detail = env
        .order
        .mp_get_after_sale(user_id, &after_sale_id.to_string())
        .await
        .unwrap();
    assert_eq!(detail.status, "completed");
    env.cleanup().await;
}

#[tokio::test]
async fn ord_admin_cancel_pending_releases_without_refund() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) =
        new_user_with_address(&env, "ord-admin-cancel-pending", "13800000046").await;
    let order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();
    let (status, body) = admin_order_req(
        &env,
        Method::POST,
        &format!("/admin/orders/{order_id}/cancel"),
        ORDER_REFUND,
        Some(json!({ "reason": "库存不足" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "cancelled");
    assert_eq!(body["close_reason"], "admin");
    assert_eq!(body["refunds"].as_array().unwrap().len(), 0);
    assert_eq!(balance_of(&env, sku_id).await, (5, 0));
    assert_eq!(ledger_count(&env, sku_id, "unlock", &order_no).await, 1);
    assert_eq!(refund_count(&env, order_id).await, 0);
    assert_eq!(env.payment_gateway.refund_call_count(), 0);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_tracking_correction_once_within_24h() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) =
        new_user_with_address(&env, "ord-tracking", "13800000047").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    pay_order_ok(&env, &order, "4200000000000000000000000047").await;
    ship_ok(&env, order_id, "SF1111111111").await;

    let (status, body) = admin_order_req(
        &env,
        Method::PATCH,
        &format!("/admin/orders/{order_id}/shipment"),
        ORDER_SHIP,
        Some(json!({ "tracking_no": "SF2222222222", "reason": "录入错误" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["shipment"]["tracking_no"], "SF2222222222");
    assert_eq!(body["shipment"]["original_tracking_no"], "SF1111111111");
    assert_eq!(body["shipment"]["tracking_change_count"], 1);

    // 24 小时内只能更正一次
    let (status, body) = admin_order_req(
        &env,
        Method::PATCH,
        &format!("/admin/orders/{order_id}/shipment"),
        ORDER_SHIP,
        Some(json!({ "tracking_no": "SF3333333333" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "TRACKING_CHANGE_LIMIT");

    // 超过 24 小时不可更正
    let order2 = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order2_id = order2["id"].as_i64().unwrap();
    pay_order_ok(&env, &order2, "420000000000000000000000047b").await;
    ship_ok(&env, order2_id, "SF4444444444").await;
    set_order_timestamps(
        &env,
        order2_id,
        None,
        Some(fixed_now() - Duration::hours(25)),
        None,
    )
    .await;
    let (status, body) = admin_order_req(
        &env,
        Method::PATCH,
        &format!("/admin/orders/{order2_id}/shipment"),
        ORDER_SHIP,
        Some(json!({ "tracking_no": "SF5555555555" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "TRACKING_CHANGE_EXPIRED");

    let log_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM order_log WHERE order_id = $1 AND action = 'tracking_update'",
    )
    .bind(order_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(log_count, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_admin_remark_internal_only_and_logged() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, user_id, address_id) =
        new_user_with_address(&env, "ord-remark", "13800000048").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();

    // 只读权限不可写备注
    let (status, body) = admin_order_req(
        &env,
        Method::POST,
        &format!("/admin/orders/{order_id}/remark"),
        ORDER_READ,
        Some(json!({ "remark": "用户要求尽快发货" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    let (status, body) = admin_order_req(
        &env,
        Method::POST,
        &format!("/admin/orders/{order_id}/remark"),
        ORDER_SHIP,
        Some(json!({ "remark": "用户要求尽快发货，仓库优先处理。" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["remark"], "用户要求尽快发货，仓库优先处理。");

    // C 端不可见内部备注
    let mp_detail = env
        .order
        .mp_get_order(user_id, &order_id.to_string())
        .await
        .unwrap();
    assert!(mp_detail.remark.is_none());
    let op_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE module = 'order' AND action = 'order.remark' AND result = 1",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(op_count, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_cancelled_order_callback_records_anomaly_refund() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) =
        new_user_with_address(&env, "ord-cancel-notify", "13800000049").await;
    let order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        &format!("/mp/orders/{order_id}/cancel"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(balance_of(&env, sku_id).await, (5, 0));

    let (status, body) = notify_paid(&env, "4200000000000000000000000049", &order_no, 19800).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["result"], "anomaly_refund");
    assert_eq!(body["anomaly"], "cancelled_order_paid");
    assert_eq!(body["order_status"], "cancelled");

    let current: String = sqlx::query_scalar("SELECT status FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(current, "cancelled");
    assert_eq!(payment_count(&env, order_id).await, 0);
    assert_eq!(ledger_count(&env, sku_id, "deduct", &order_no).await, 0);
    assert_eq!(env.marketing.paid_call_count(), 0);
    assert_eq!(env.commission.snapshot_call_count(), 0);
    assert_eq!(env.payment_gateway.refund_call_count(), 1);
    assert_eq!(refund_count(&env, order_id).await, 1);
    let (refund_status, amount): (String, i32) =
        sqlx::query_as("SELECT status, amount FROM refund WHERE order_id = $1")
            .bind(order_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(refund_status, "success");
    assert_eq!(amount, 19800);
    let anomaly: (String, String) = sqlx::query_as(
        "SELECT status, type FROM order_anomaly WHERE order_no = $1 ORDER BY id DESC LIMIT 1",
    )
    .bind(&order_no)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        anomaly,
        ("resolved".to_string(), "cancelled_order_paid".to_string())
    );
    env.cleanup().await;
}

#[tokio::test]
async fn ord_cancelled_order_callback_replay_is_idempotent() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) =
        new_user_with_address(&env, "ord-cancel-replay", "13800000061").await;
    let order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        &format!("/mp/orders/{order_id}/cancel"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(balance_of(&env, sku_id).await, (5, 0));

    let transaction_id = "4200000000000000000000000061";
    for index in 0..3 {
        let (status, body) = notify_paid(&env, transaction_id, &order_no, 19800).await;
        assert_eq!(status, StatusCode::OK, "push {index}: {body}");
        assert_eq!(body["result"], "anomaly_refund", "push {index}: {body}");
        assert_eq!(
            body["anomaly"], "cancelled_order_paid",
            "push {index}: {body}"
        );
        assert_eq!(body["order_status"], "cancelled", "push {index}: {body}");
    }

    assert_eq!(payment_count(&env, order_id).await, 0);
    assert_eq!(refund_count(&env, order_id).await, 1);
    assert_eq!(
        anomaly_count(&env, &order_no, "cancelled_order_paid").await,
        1
    );
    let (refund_status, refund_amount): (String, i32) =
        sqlx::query_as("SELECT status, amount FROM refund WHERE order_id = $1")
            .bind(order_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(refund_status, "success");
    assert_eq!(refund_amount, 19800);
    let (order_status, refunded_amount): (String, i32) =
        sqlx::query_as("SELECT status, refunded_amount FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(order_status, "cancelled");
    assert_eq!(refunded_amount, 19800);
    let anomaly_status: String = sqlx::query_scalar(
        "SELECT status FROM order_anomaly WHERE order_no = $1 AND type = 'cancelled_order_paid'",
    )
    .bind(&order_no)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(anomaly_status, "resolved");
    let anomaly_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM order_log WHERE order_id = $1 AND action = 'payment_anomaly_refund'",
    )
    .bind(order_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(anomaly_logs, 1);
    assert_eq!(env.payment_gateway.refund_call_count(), 1);
    assert_eq!(env.marketing.paid_call_count(), 0);
    assert_eq!(env.commission.snapshot_call_count(), 0);
    assert_eq!(env.marketing.refund_call_count(), 0);
    assert_eq!(env.commission.reversal_call_count(), 0);
    assert_eq!(ledger_count(&env, sku_id, "deduct", &order_no).await, 0);

    // 同一交易号用于另一张已取消订单：409 冲突并记异常，不为第二单退款。
    let order2 = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order2_id = order2["id"].as_i64().unwrap();
    let order2_no = order2["order_no"].as_str().unwrap().to_string();
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        &format!("/mp/orders/{order2_id}/cancel"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = notify_paid(&env, transaction_id, &order2_no, 9900).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "PAYMENT_TRANSACTION_CONFLICT");
    assert_eq!(refund_count(&env, order2_id).await, 0);
    assert_eq!(
        anomaly_count(&env, &order2_no, "duplicate_txn_conflict").await,
        1
    );
    assert_eq!(env.payment_gateway.refund_call_count(), 1);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_cancelled_order_callback_concurrent_replay_processed_once() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) =
        new_user_with_address(&env, "ord-cancel-concurrent", "13800000062").await;
    let order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        &format!("/mp/orders/{order_id}/cancel"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let transaction_id = "4200000000000000000000000062";
    let results = tokio::join!(
        notify_paid(&env, transaction_id, &order_no, 19800),
        notify_paid(&env, transaction_id, &order_no, 19800),
        notify_paid(&env, transaction_id, &order_no, 19800),
        notify_paid(&env, transaction_id, &order_no, 19800),
    );
    for (index, (status, body)) in [results.0, results.1, results.2, results.3]
        .into_iter()
        .enumerate()
    {
        assert_eq!(status, StatusCode::OK, "push {index}: {body}");
        assert_eq!(body["result"], "anomaly_refund", "push {index}: {body}");
        assert_eq!(
            body["anomaly"], "cancelled_order_paid",
            "push {index}: {body}"
        );
    }

    assert_eq!(refund_count(&env, order_id).await, 1);
    assert_eq!(
        anomaly_count(&env, &order_no, "cancelled_order_paid").await,
        1
    );
    assert_eq!(env.payment_gateway.refund_call_count(), 1);
    let (refund_status, refunded_amount): (String, i32) = sqlx::query_as(
        "SELECT r.status, o.refunded_amount FROM refund r JOIN orders o ON o.id = r.order_id \
         WHERE r.order_id = $1",
    )
    .bind(order_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(refund_status, "success");
    assert_eq!(refunded_amount, 19800);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_paid_then_cancel_callback_replay_is_idempotent() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) =
        new_user_with_address(&env, "ord-paid-cancel-replay", "13800000063").await;
    let order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();
    let transaction_id = "4200000000000000000000000063";
    pay_order_ok(&env, &order, transaction_id).await;
    assert_eq!(balance_of(&env, sku_id).await, (3, 0));

    let (status, body) = admin_order_req(
        &env,
        Method::POST,
        &format!("/admin/orders/{order_id}/cancel"),
        ORDER_REFUND,
        Some(json!({ "reason": "已支付后取消" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "cancelled");
    assert_eq!(body["refunds"].as_array().unwrap().len(), 1);
    assert_eq!(body["refunds"][0]["status"], "success");
    assert_eq!(body["refunded_amount"], 19800);
    assert_eq!(env.payment_gateway.refund_call_count(), 1);
    assert_eq!(env.marketing.refund_call_count(), 1);
    assert_eq!(env.commission.reversal_call_count(), 1);
    let paid_calls = env.marketing.paid_call_count();
    let snapshot_calls = env.commission.snapshot_call_count();

    for index in 0..3 {
        let (status, body) = notify_paid(&env, transaction_id, &order_no, 19800).await;
        assert_eq!(status, StatusCode::OK, "push {index}: {body}");
        assert_eq!(body["result"], "idempotent_success", "push {index}: {body}");
        assert_eq!(body["order_status"], "cancelled", "push {index}: {body}");
        assert!(body.get("anomaly").is_none(), "push {index}: {body}");
    }

    assert_eq!(payment_count(&env, order_id).await, 1);
    assert_eq!(refund_count(&env, order_id).await, 1);
    assert_eq!(
        anomaly_count(&env, &order_no, "cancelled_order_paid").await,
        0
    );
    assert_eq!(env.payment_gateway.refund_call_count(), 1);
    assert_eq!(env.marketing.paid_call_count(), paid_calls);
    assert_eq!(env.commission.snapshot_call_count(), snapshot_calls);
    assert_eq!(balance_of(&env, sku_id).await, (3, 0));
    let (order_status, refunded_amount): (String, i32) =
        sqlx::query_as("SELECT status, refunded_amount FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(order_status, "cancelled");
    assert_eq!(refunded_amount, 19800);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_pay_01_06_prepay_jsapi_retry_same_order_and_status_guard() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) =
        new_user_with_address(&env, "ord-prepay", "13800000050").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap();

    let first = prepay_ok(&env, &token, order_id).await;
    let second = prepay_ok(&env, &token, order_id).await;
    assert_eq!(first["order_no"], order_no);
    assert_eq!(second["order_no"], order_no);
    assert_eq!(first["app_id"], "wxmockappid000001");
    assert_eq!(first["sign_type"], "RSA");
    assert!(!first["pay_sign"].as_str().unwrap().is_empty());
    assert_eq!(env.payment_gateway.prepay_call_count(), 2);

    pay_order_ok(&env, &order, "4200000000000000000000000050").await;
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        &format!("/mp/orders/{order_id}/pay"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "ORDER_NOT_PAYABLE");

    // 他人订单不可发起支付
    let (other_token, _other_id) = mp_login_user(&env, "ord-prepay-other", "13800000051").await;
    let order2 = order_ok(&env, &token, sku_id, 1, address_id).await;
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        &format!("/mp/orders/{}/pay", order2["id"].as_i64().unwrap()),
        &other_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    env.cleanup().await;
}

#[tokio::test]
async fn ord_admin_list_filters_masks_phone_and_object_auth() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token_a, _user_a, address_a) =
        new_user_with_address(&env, "ord-list-a", "13800000052").await;
    let (token_b, _user_b, address_b) =
        new_user_with_address(&env, "ord-list-b", "13700000053").await;
    let order_a = order_ok(&env, &token_a, sku_id, 1, address_a).await;
    let order_b = order_ok(&env, &token_b, sku_id, 2, address_b).await;
    let order_a_id = order_a["id"].as_i64().unwrap();
    let order_b_no = order_b["order_no"].as_str().unwrap();

    let (status, list) =
        admin_order_req(&env, Method::GET, "/admin/orders", ORDER_READ, None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], 2);
    let first = &list["items"][0];
    assert!(first["address"]["phone"].as_str().unwrap().contains("****"));
    assert!(first["user"]["phone_masked"]
        .as_str()
        .unwrap()
        .contains("****"));

    let (_, filtered) = admin_order_req(
        &env,
        Method::GET,
        &format!("/admin/orders?order_no={order_b_no}"),
        ORDER_READ,
        None,
    )
    .await;
    assert_eq!(filtered["total"], 1);
    assert_eq!(filtered["items"][0]["order_no"], order_b_no);

    let (_, by_phone) = admin_order_req(
        &env,
        Method::GET,
        "/admin/orders?phone=13700000053",
        ORDER_READ,
        None,
    )
    .await;
    assert_eq!(by_phone["total"], 1);
    assert_eq!(by_phone["items"][0]["order_no"], order_b_no);

    let (_, by_status) = admin_order_req(
        &env,
        Method::GET,
        "/admin/orders?status=paid",
        ORDER_READ,
        None,
    )
    .await;
    assert_eq!(by_status["total"], 0);

    // 无 order:read 权限 → 403
    let (status, body) = admin_order_req(&env, Method::GET, "/admin/orders", "", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // 逐对象鉴权：用户 B 不能查看/取消用户 A 的订单
    let (status, body) = mp_authed(
        &env,
        Method::GET,
        &format!("/mp/orders/{order_a_id}"),
        &token_b,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        &format!("/mp/orders/{order_a_id}/cancel"),
        &token_b,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // 令牌隔离：后台令牌访问 C 端 401；C 端令牌访问后台 401
    let admin_token = env.auth_token(ORDER_OPS, ORDER_ALL).await;
    let (status, _) = request_raw_headers(
        &env,
        Method::GET,
        "/mp/orders",
        &[("authorization".to_string(), format!("Bearer {admin_token}"))],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = request_raw_headers(
        &env,
        Method::GET,
        "/admin/orders",
        &[("authorization".to_string(), format!("Bearer {token_a}"))],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_address_validation_and_ownership() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (token_a, _user_a) = mp_login_user(&env, "ord-addr-a", "13800000054").await;
    let (token_b, _user_b) = mp_login_user(&env, "ord-addr-b", "13700000055").await;

    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/addresses",
        &token_a,
        Some(json!({
            "receiver": "林小满",
            "phone": "1380000005",
            "province": "浙江省",
            "city": "杭州市",
            "district": "西湖区",
            "detail": "文三路 90 号 3 幢 502"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["field"], "phone");

    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/addresses",
        &token_a,
        Some(json!({
            "receiver": "林",
            "phone": "13800000054",
            "province": "浙江省",
            "city": "杭州市",
            "district": "西湖区",
            "detail": "文三路 90 号 3 幢 502"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["field"], "receiver");

    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/addresses",
        &token_a,
        Some(json!({
            "receiver": "林小满",
            "phone": "13800000054",
            "province": "浙江省",
            "city": "杭州市",
            "district": "西湖区",
            "detail": "短地址"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["field"], "detail");

    let address_id = create_address_ok(&env, &token_a, "林小满", "13800000054", true).await;
    let (status, body) = mp_authed(
        &env,
        Method::PATCH,
        &format!("/mp/addresses/{address_id}"),
        &token_b,
        Some(json!({ "receiver": "越权修改" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let (status, body) = mp_authed(
        &env,
        Method::DELETE,
        &format!("/mp/addresses/{address_id}"),
        &token_b,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        &format!("/mp/addresses/{address_id}/default"),
        &token_b,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    env.cleanup().await;
}

#[tokio::test]
async fn ord_payment_callback_unknown_order_and_non_pending_ignored() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) =
        new_user_with_address(&env, "ord-unknown", "13800000056").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();
    pay_order_ok(&env, &order, "4200000000000000000000000056").await;

    // 已支付订单收到不同交易号回调：200 忽略并记录异常
    let (status, body) = notify_paid(&env, "420000000000000000000000056b", &order_no, 9900).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["result"], "ignored");
    assert_eq!(body["anomaly"], "non_pending_order_paid");
    assert_eq!(payment_count(&env, order_id).await, 1);
    assert_eq!(
        anomaly_count(&env, &order_no, "non_pending_order_paid").await,
        1
    );

    // 不存在的订单：404 并记录异常
    let (status, body) = notify_paid(
        &env,
        "420000000000000000000000056c",
        "HP2026121900009999",
        9900,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "ORDER_NOT_FOUND");
    assert_eq!(
        anomaly_count(&env, "HP2026121900009999", "order_not_found").await,
        1
    );
    env.cleanup().await;
}

#[tokio::test]
async fn ord_db_constraints_enforced() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, user_id, address_id) = new_user_with_address(&env, "ord-db", "13800000057").await;
    let order = order_ok(&env, &token, sku_id, 1, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let item_id = order["items"][0]["id"].as_i64().unwrap();
    let _ = product_id;

    // 金额勾稽关系与实付 >= 1 分
    assert!(
        sqlx::query("UPDATE orders SET pay_amount = pay_amount + 1 WHERE id = $1")
            .bind(order_id)
            .execute(&env.pool)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("UPDATE orders SET member_discount_amount = 100 WHERE id = $1")
            .bind(order_id)
            .execute(&env.pool)
            .await
            .is_err()
    );
    // 状态机枚举、订单号格式
    assert!(
        sqlx::query("UPDATE orders SET status = 'bogus' WHERE id = $1")
            .bind(order_id)
            .execute(&env.pool)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("UPDATE orders SET order_no = 'BAD-NO' WHERE id = $1")
            .bind(order_id)
            .execute(&env.pool)
            .await
            .is_err()
    );
    // 退款数量/金额不得超过行上限
    assert!(
        sqlx::query("UPDATE order_item SET refunded_qty = qty + 1 WHERE id = $1")
            .bind(item_id)
            .execute(&env.pool)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("UPDATE order_item SET refunded_amount = paid_amount + 1 WHERE id = $1")
            .bind(item_id)
            .execute(&env.pool)
            .await
            .is_err()
    );
    // 订单日志只追加
    assert!(
        sqlx::query("UPDATE order_log SET action = 'x' WHERE order_id = $1")
            .bind(order_id)
            .execute(&env.pool)
            .await
            .is_err()
    );
    assert!(sqlx::query("DELETE FROM order_log WHERE order_id = $1")
        .bind(order_id)
        .execute(&env.pool)
        .await
        .is_err());
    // 默认地址唯一
    let second = create_address_ok(&env, &token, "第二默认", "13800000057", false).await;
    assert!(
        sqlx::query("UPDATE user_address SET is_default = true WHERE id = $1")
            .bind(second)
            .execute(&env.pool)
            .await
            .is_err()
    );

    // 进行中售后唯一（部分唯一索引）
    complete_order_ok(&env, &token, &order, "4200000000000000000000000057").await;
    let completed_at = fixed_now();
    set_order_timestamps(&env, order_id, None, None, Some(completed_at)).await;
    let _after = apply_refund_only_ok(&env, &token, order_id, item_id, 1, 9900).await;
    let dup_insert = sqlx::query(
        "INSERT INTO after_sale \
         (after_sale_no, order_id, user_id, type, reason, description, amount, status, evidence_urls, item_count) \
         VALUES ('AS20261219000099', $1, $2, 'refund_only', '重复', '', 9900, 'pending', '[]'::jsonb, 1)",
    )
    .bind(order_id)
    .bind(user_id)
    .execute(&env.pool)
    .await;
    assert!(
        dup_insert.is_err(),
        "uk_after_sale_active must reject second active"
    );
    // 支付交易号唯一
    let dup_payment = sqlx::query(
        "INSERT INTO payment (order_id, transaction_id, pay_amount, status, idempotency_key, paid_at) \
         VALUES ($1, '4200000000000000000000000057', 9900, 'success', 'pay:dup-test', now())",
    )
    .bind(order_id)
    .execute(&env.pool)
    .await;
    assert!(
        dup_payment.is_err(),
        "uk_payment_txn must reject duplicate transaction"
    );
    env.cleanup().await;
}

#[tokio::test]
async fn ord_doc_no_not_reused_after_failed_order_and_retry_succeeds() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 1).await;
    let (token, _user_id, address_id) =
        new_user_with_address(&env, "ord-docno", "13800000061").await;
    let nonce = "doc-no-retry";

    // 第一次：库存不足导致业务事务回滚
    let (status, body) = submit_order(&env, &token, sku_id, 2, address_id, None, Some(nonce)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "INSUFFICIENT_STOCK");
    assert_eq!(order_count(&env).await, 0);
    let failed_quotes = env.marketing.quote_calls();
    assert_eq!(failed_quotes.len(), 1);
    let failed_order_no = failed_quotes[0].order_no.clone();
    assert_eq!(
        failed_quotes[0].idempotency_key,
        format!("quote:{failed_order_no}")
    );

    // 补货后同 nonce 重试成功：单号与 quote 幂等键都不得复用
    seed_inventory(&env, sku_id, 2).await;
    let (status, order) =
        submit_order(&env, &token, sku_id, 2, address_id, None, Some(nonce)).await;
    assert_eq!(status, StatusCode::OK, "{order}");
    let order_no = order["order_no"].as_str().unwrap().to_string();
    assert_eq!(order_no.len(), 18);
    assert!(order_no.starts_with("HP20261219"));
    assert_ne!(order_no, failed_order_no);
    let quotes = env.marketing.quote_calls();
    assert_eq!(quotes.len(), 2);
    assert_eq!(quotes[1].order_no, order_no);
    assert_eq!(quotes[1].idempotency_key, format!("quote:{order_no}"));
    assert_ne!(quotes[1].idempotency_key, failed_quotes[0].idempotency_key);
    assert_eq!(order_count(&env).await, 1);

    // 报价非法导致回滚后再次下单，同样不复用单号
    env.marketing.set_quote_override(MarketingQuoteResult {
        item_amount: 9900,
        member_discount_amount: 0,
        coupon_discount_amount: 0,
        pay_amount: 9800,
        coupon_instance_id: None,
    });
    let (status, body) = submit_order(&env, &token, sku_id, 1, address_id, None, None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["code"], "QUOTE_AMOUNT_INVALID");
    let quotes = env.marketing.quote_calls();
    let invalid_order_no = quotes.last().unwrap().order_no.clone();
    assert_ne!(invalid_order_no, order_no);
    env.marketing.clear_quote_override();
    let second = order_ok(&env, &token, sku_id, 1, address_id).await;
    let second_no = second["order_no"].as_str().unwrap().to_string();
    assert_ne!(second_no, invalid_order_no);
    assert_ne!(second_no, order_no);
    assert_eq!(order_count(&env).await, 2);

    // 原有幂等语义不回归：同 nonce 重复提交返回原订单，不再调用 quote
    let quote_calls_before = env.marketing.quote_call_count();
    let (status, again) =
        submit_order(&env, &token, sku_id, 2, address_id, None, Some(nonce)).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["order_no"], order_no);
    assert_eq!(env.marketing.quote_call_count(), quote_calls_before);
    assert_eq!(order_count(&env).await, 2);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_doc_no_unique_under_concurrent_orders() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 1000, 20).await;
    let (_token, user_id, address_id) =
        new_user_with_address(&env, "ord-docno-concurrent", "13800000062").await;
    let mut order_nos = std::collections::HashSet::new();
    // 测试连接池上限 5，每次下单事务内还会经 08 内部契约再借 1 条连接，故每轮 4 并发。
    for round in 0..2 {
        let mut handles = Vec::new();
        for index in 0..4 {
            let service = env.order.clone();
            handles.push(tokio::spawn(async move {
                service
                    .mp_create_order(
                        user_id,
                        OrderCreateRequest {
                            sku_id,
                            qty: 1,
                            address_id,
                            items: Vec::new(),
                            coupon_instance_id: None,
                            nonce: Some(format!("concurrent-{round}-{index}")),
                            buyer_note: None,
                        },
                    )
                    .await
            }));
        }
        for handle in handles {
            let detail = handle.await.unwrap().expect("concurrent order failed");
            assert_eq!(detail.order_no.len(), 18);
            assert!(detail.order_no.starts_with("HP20261219"));
            assert!(
                order_nos.insert(detail.order_no.clone()),
                "duplicate order_no {}",
                detail.order_no
            );
        }
    }
    assert_eq!(order_nos.len(), 8);
    assert_eq!(order_count(&env).await, 8);
    assert_eq!(balance_of(&env, sku_id).await, (20, 8));
    env.cleanup().await;
}

#[tokio::test]
async fn order_doc_no_sequence_migration_up_down_up() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let sequences = ["order_no_seq", "after_sale_no_seq", "refund_no_seq"];
    for sequence in sequences {
        let mut tx = env.pool.begin().await.unwrap();
        let first: i64 = sqlx::query_scalar(&format!("SELECT nextval('{sequence}')"))
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        tx.rollback().await.unwrap();
        let second: i64 = sqlx::query_scalar(&format!("SELECT nextval('{sequence}')"))
            .fetch_one(&env.pool)
            .await
            .unwrap();
        assert!(
            second > first,
            "{sequence} must not reuse a rolled back value"
        );
    }

    let migrations_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("migrations");
    let down = std::fs::read_to_string(
        migrations_dir.join("20261225160000_order_doc_no_sequences.down.sql"),
    )
    .unwrap();
    let up = std::fs::read_to_string(
        migrations_dir.join("20261225160000_order_doc_no_sequences.up.sql"),
    )
    .unwrap();
    let mut conn = env.pool.acquire().await.unwrap();
    sqlx::raw_sql(&down).execute(&mut *conn).await.unwrap();
    for sequence in sequences {
        let reg: Option<String> =
            sqlx::query_scalar(&format!("SELECT to_regclass('{sequence}')::text"))
                .fetch_one(&mut *conn)
                .await
                .unwrap();
        assert!(reg.is_none(), "{sequence} should be dropped by down");
    }
    let legacy: Option<String> = sqlx::query_scalar("SELECT to_regclass('order_doc_seq')::text")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert!(legacy.is_some(), "legacy order_doc_seq should remain");

    sqlx::raw_sql(&up).execute(&mut *conn).await.unwrap();
    for sequence in sequences {
        let reg: Option<String> =
            sqlx::query_scalar(&format!("SELECT to_regclass('{sequence}')::text"))
                .fetch_one(&mut *conn)
                .await
                .unwrap();
        assert!(reg.is_some(), "{sequence} should exist after up");
    }
    let value: i64 = sqlx::query_scalar("SELECT nextval('order_no_seq')")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert!(value >= 1);
    env.cleanup().await;
}

#[tokio::test]
async fn order_migration_down_then_up_reversible() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let migrations_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("migrations");
    let down =
        std::fs::read_to_string(migrations_dir.join("20261225150000_create_order_module.down.sql"))
            .unwrap();
    let up =
        std::fs::read_to_string(migrations_dir.join("20261225150000_create_order_module.up.sql"))
            .unwrap();
    let new_down = std::fs::read_to_string(
        migrations_dir.join("20261226230000_order_side_effect_task.down.sql"),
    )
    .unwrap();
    let new_up = std::fs::read_to_string(
        migrations_dir.join("20261226230000_order_side_effect_task.up.sql"),
    )
    .unwrap();
    let mut conn = env.pool.acquire().await.unwrap();
    // 新迁移先回滚，模拟按版本逆序降级。
    sqlx::raw_sql(&new_down).execute(&mut *conn).await.unwrap();
    sqlx::raw_sql(&down).execute(&mut *conn).await.unwrap();
    for table in [
        "order_doc_seq",
        "user_address",
        "orders",
        "order_item",
        "order_address",
        "payment",
        "after_sale",
        "after_sale_item",
        "refund",
        "shipment",
        "order_log",
        "order_anomaly",
    ] {
        let reg: Option<String> =
            sqlx::query_scalar(&format!("SELECT to_regclass('{table}')::text"))
                .fetch_one(&mut *conn)
                .await
                .unwrap();
        assert!(reg.is_none(), "{table} should be dropped");
    }
    let fn_reg: Option<String> =
        sqlx::query_scalar("SELECT to_regprocedure('order_log_append_only()')::text")
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    assert!(fn_reg.is_none());

    sqlx::raw_sql(&up).execute(&mut *conn).await.unwrap();
    sqlx::raw_sql(&new_up).execute(&mut *conn).await.unwrap();
    for table in [
        "orders",
        "order_side_effect_task",
        "after_sale",
        "payment",
        "order_log",
        "user_address",
    ] {
        let reg: Option<String> =
            sqlx::query_scalar(&format!("SELECT to_regclass('{table}')::text"))
                .fetch_one(&mut *conn)
                .await
                .unwrap();
        assert!(reg.is_some(), "{table} should exist after up");
    }
    let fn_reg: Option<String> =
        sqlx::query_scalar("SELECT to_regprocedure('order_log_append_only()')::text")
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    assert!(fn_reg.is_some());
    env.cleanup().await;
}

// =========================================================================
// 压测过载修复回归（03）：支付原子扣减 / 营销入账补偿 / 锁与单据原子 / 超时取消
// =========================================================================

#[tokio::test]
async fn ord_e_24_payment_deduct_failure_rolls_back_paid_and_retries_idempotently() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 1990, 10).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e24", "13800002401").await;
    let order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();
    let pay_amount = order["pay_amount"].as_i64().unwrap() as i32;
    assert_eq!(balance_of(&env, sku_id).await, (10, 2));

    // 故障注入：破坏 locked，令支付事务内扣减失败。
    sqlx::query("UPDATE inventory_balance SET locked = 1 WHERE sku_id = $1")
        .bind(sku_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let txid = "4200000000000000000000002424";
    let (status, body) = notify_paid(&env, txid, &order_no, pay_amount).await;
    assert_ne!(
        status,
        StatusCode::OK,
        "deduct failure must fail callback: {body}"
    );

    // 订单状态、支付流水、扣减流水全部随事务回滚，保持待支付可幂等重试。
    let order_status: String = sqlx::query_scalar("SELECT status FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(order_status, "pending_pay");
    let payment_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM payment WHERE order_id = $1")
        .bind(order_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(payment_count, 0);
    assert_eq!(ledger_count(&env, sku_id, "deduct", &order_no).await, 0);
    assert_eq!(balance_of(&env, sku_id).await, (10, 1));
    assert_eq!(env.marketing.paid_call_count(), 0);
    assert_eq!(env.commission.snapshot_call_count(), 0);
    assert!(env
        .order_alert
        .anomaly_kinds()
        .iter()
        .any(|kind| kind == "inventory_deduct_failed"));
    let anomaly_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM order_anomaly WHERE order_no = $1 AND type = 'inventory_deduct_failed'",
    )
    .bind(&order_no)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(anomaly_count >= 1);

    // 修复后同一微信流水号幂等重试成功。
    sqlx::query("UPDATE inventory_balance SET locked = 2 WHERE sku_id = $1")
        .bind(sku_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, body) = notify_paid(&env, txid, &order_no, pay_amount).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["result"], "success");
    let order_status: String = sqlx::query_scalar("SELECT status FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(order_status, "paid");
    let payment_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM payment WHERE order_id = $1")
        .bind(order_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(payment_count, 1);
    assert_eq!(ledger_count(&env, sku_id, "deduct", &order_no).await, 1);
    assert_eq!(balance_of(&env, sku_id).await, (8, 0));
    assert_eq!(env.marketing.paid_effective_count(), 1);
    let pending_tasks: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM order_side_effect_task WHERE order_no = $1 AND status = 'pending'",
    )
    .bind(&order_no)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(pending_tasks, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_25_marketing_paid_failure_creates_retry_task_and_recovers() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 9900, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e25", "13800002501").await;
    let order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();
    let pay_amount = order["pay_amount"].as_i64().unwrap() as i32;

    env.marketing.set_paid_failing(true);
    let (status, body) =
        notify_paid(&env, "4200000000000000000000002525", &order_no, pay_amount).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "payment callback should succeed: {body}"
    );
    assert_eq!(body["result"], "success");
    assert_eq!(body["order_status"], "paid");

    // 已支付与库存扣减同事务落地，不因营销入账失败分裂。
    assert_eq!(ledger_count(&env, sku_id, "deduct", &order_no).await, 1);
    assert_eq!(balance_of(&env, sku_id).await, (3, 0));
    let (order_status, points): (String, i32) =
        sqlx::query_as("SELECT status, point_awarded FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(order_status, "paid");
    assert_eq!(points, 0);

    // 10 营销入账失败落待重试任务并告警；04 佣金快照成功。
    let (marketing_status, marketing_attempts): (String, i32) = sqlx::query_as(
        "SELECT status, attempts FROM order_side_effect_task \
         WHERE order_no = $1 AND task_type = 'marketing_paid'",
    )
    .bind(&order_no)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(marketing_status, "pending");
    assert!(marketing_attempts >= 1);
    let commission_status: String = sqlx::query_scalar(
        "SELECT status FROM order_side_effect_task \
         WHERE order_no = $1 AND task_type = 'commission_snapshot'",
    )
    .bind(&order_no)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(commission_status, "completed");
    assert_eq!(env.marketing.paid_effective_count(), 0);
    assert!(env
        .order_alert
        .anomaly_kinds()
        .iter()
        .any(|kind| kind == "marketing_paid_failed"));
    let anomaly_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM order_anomaly WHERE order_no = $1 AND type = 'marketing_paid_failed'",
    )
    .bind(&order_no)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(anomaly_count >= 1);

    // 下游恢复后定时补偿重试成功：营销入账入账一次、订单积分回写、任务完成。
    env.marketing.set_paid_failing(false);
    let now = fixed_now() + Duration::seconds(120);
    let report = env
        .order
        .process_side_effect_compensations(now)
        .await
        .unwrap();
    assert_eq!(report.processed, 1, "{report:?}");
    assert_eq!(report.succeeded, 1, "{report:?}");
    assert_eq!(report.failed, 0, "{report:?}");
    assert_eq!(env.marketing.paid_effective_count(), 1);
    let (order_status_after, points_after): (String, i32) =
        sqlx::query_as("SELECT status, point_awarded FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(order_status_after, "paid");
    assert!(points_after > 0);
    let (marketing_status_after, marketing_attempts_after): (String, i32) = sqlx::query_as(
        "SELECT status, attempts FROM order_side_effect_task \
         WHERE order_no = $1 AND task_type = 'marketing_paid'",
    )
    .bind(&order_no)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(marketing_status_after, "completed");
    assert!(marketing_attempts_after >= 2);

    let second = env
        .order
        .process_side_effect_compensations(now + Duration::seconds(1))
        .await
        .unwrap();
    assert_eq!(second.processed, 0, "{second:?}");
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_26_create_failure_after_lock_rolls_back_order_and_lock_atomically() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 1000, 5).await;
    let (token, user_id, address_id) = new_user_with_address(&env, "ord-e26", "13800002601").await;

    sqlx::raw_sql(
        r#"CREATE OR REPLACE FUNCTION fail_order_item_e26() RETURNS trigger AS $$
           BEGIN RAISE EXCEPTION 'injected_order_item_failure'; END $$ LANGUAGE plpgsql;"#,
    )
    .execute(&env.pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TRIGGER trg_fail_order_item_e26 BEFORE INSERT ON order_item \
         FOR EACH ROW EXECUTE FUNCTION fail_order_item_e26()",
    )
    .execute(&env.pool)
    .await
    .unwrap();

    let (status, body) = submit_order(
        &env,
        &token,
        sku_id,
        2,
        address_id,
        None,
        Some("e26-fail-nonce"),
    )
    .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");

    let orders: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM orders WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(orders, 0, "order insert must roll back");
    let locks: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_ledger WHERE sku_id = $1 AND biz_type = 'lock'",
    )
    .bind(sku_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(locks, 0, "lock ledger must roll back with order tx");
    assert_eq!(balance_of(&env, sku_id).await, (5, 0));

    sqlx::raw_sql("DROP TRIGGER trg_fail_order_item_e26 ON order_item")
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, body) = submit_order(
        &env,
        &token,
        sku_id,
        2,
        address_id,
        None,
        Some("e26-fail-nonce"),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "retry after rollback should succeed: {body}"
    );
    assert_eq!(balance_of(&env, sku_id).await, (5, 2));
    assert_eq!(
        ledger_count(&env, sku_id, "lock", body["order_no"].as_str().unwrap()).await,
        1
    );
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_27_cancel_release_atomic_with_status_and_timeout_retry() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 1000, 5).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e27", "13800002701").await;
    let order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let order_id = order["id"].as_i64().unwrap();
    let order_no = order["order_no"].as_str().unwrap().to_string();

    // 故障注入：破坏 locked 使用户取消时释放失败 -> 取消状态与日志一起回滚。
    sqlx::query("UPDATE inventory_balance SET locked = 1 WHERE sku_id = $1")
        .bind(sku_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        &format!("/mp/orders/{order_id}/cancel"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let order_status: String = sqlx::query_scalar("SELECT status FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(order_status, "pending_pay");
    assert_eq!(ledger_count(&env, sku_id, "unlock", &order_no).await, 0);

    // 恢复后用户取消成功且只释放一次。
    sqlx::query("UPDATE inventory_balance SET locked = 2 WHERE sku_id = $1")
        .bind(sku_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        &format!("/mp/orders/{order_id}/cancel"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "cancelled");
    assert_eq!(balance_of(&env, sku_id).await, (5, 0));
    assert_eq!(ledger_count(&env, sku_id, "unlock", &order_no).await, 1);

    // 超时取消失败同样整体回滚，修复后下次重试成功。
    let timeout_order = order_ok(&env, &token, sku_id, 2, address_id).await;
    let timeout_order_id = timeout_order["id"].as_i64().unwrap();
    let timeout_order_no = timeout_order["order_no"].as_str().unwrap().to_string();
    set_order_timestamps(
        &env,
        timeout_order_id,
        Some(fixed_now() - Duration::minutes(30)),
        None,
        None,
    )
    .await;
    sqlx::query("UPDATE inventory_balance SET locked = 1 WHERE sku_id = $1")
        .bind(sku_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let failed = env.order.run_timeout_cancel(fixed_now()).await.unwrap();
    assert_eq!(failed.failed, 1, "{failed:?}");
    assert_eq!(failed.cancelled, 0, "{failed:?}");
    let timeout_status: String = sqlx::query_scalar("SELECT status FROM orders WHERE id = $1")
        .bind(timeout_order_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(timeout_status, "pending_pay");
    assert_eq!(
        ledger_count(&env, sku_id, "unlock", &timeout_order_no).await,
        0
    );

    sqlx::query("UPDATE inventory_balance SET locked = 2 WHERE sku_id = $1")
        .bind(sku_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let retried = env.order.run_timeout_cancel(fixed_now()).await.unwrap();
    assert_eq!(retried.cancelled, 1, "{retried:?}");
    assert_eq!(retried.released, 1, "{retried:?}");
    assert_eq!(retried.failed, 0, "{retried:?}");
    assert_eq!(balance_of(&env, sku_id).await, (5, 0));
    assert_eq!(
        ledger_count(&env, sku_id, "unlock", &timeout_order_no).await,
        1
    );
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_28_concurrent_timeout_cancel_and_user_cancel_release_once() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 1000, 20).await;
    let (token, _user_id, address_id) = new_user_with_address(&env, "ord-e28", "13800002801").await;
    let mut orders = Vec::new();
    for _ in 0..5 {
        let order = order_ok(&env, &token, sku_id, 1, address_id).await;
        let order_id = order["id"].as_i64().unwrap();
        let order_no = order["order_no"].as_str().unwrap().to_string();
        set_order_timestamps(
            &env,
            order_id,
            Some(fixed_now() - Duration::minutes(30)),
            None,
            None,
        )
        .await;
        orders.push((order_id, order_no));
    }
    assert_eq!(balance_of(&env, sku_id).await, (20, 5));

    let user_cancel = async {
        let mut statuses = Vec::new();
        for (order_id, _) in &orders {
            let (status, _) = mp_authed(
                &env,
                Method::POST,
                &format!("/mp/orders/{order_id}/cancel"),
                &token,
                None,
            )
            .await;
            statuses.push(status);
        }
        statuses
    };
    let timeout_cancel = async { env.order.run_timeout_cancel(fixed_now()).await.unwrap() };
    let (statuses, timeout_result) = tokio::join!(user_cancel, timeout_cancel);
    assert!(statuses
        .iter()
        .all(|status| *status == StatusCode::OK || *status == StatusCode::CONFLICT));
    assert_eq!(timeout_result.failed, 0, "{timeout_result:?}");
    assert_eq!(
        timeout_result.cancelled + timeout_result.released,
        timeout_result.cancelled * 2,
        "cancelled must equal released: {timeout_result:?}"
    );

    for (order_id, order_no) in &orders {
        let status: String = sqlx::query_scalar("SELECT status FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
        assert_eq!(status, "cancelled");
        assert_eq!(ledger_count(&env, sku_id, "unlock", order_no).await, 1);
        let logs: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM order_log WHERE order_id = $1 AND action IN ('cancel', 'timeout_cancel')",
        )
        .bind(order_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
        assert_eq!(logs, 1, "exactly one cancel path wins for {order_no}");
        let orphans: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM inventory_ledger l WHERE l.biz_type IN ('lock', 'unlock') \
             AND l.doc_no = $1 AND l.biz_type = 'unlock' \
             AND NOT EXISTS (SELECT 1 FROM inventory_ledger r WHERE r.doc_no = $1 AND r.biz_type = 'lock')",
        )
        .bind(order_no)
        .fetch_one(&env.pool)
        .await
        .unwrap();
        assert_eq!(orphans, 0);
    }
    assert_eq!(balance_of(&env, sku_id).await, (20, 0));
    let orphans_total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_ledger l WHERE l.biz_type = 'lock' \
         AND NOT EXISTS (SELECT 1 FROM orders o WHERE o.order_no = l.doc_no)",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(orphans_total, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn ord_e_29_client_timeout_aborted_creates_leave_no_orphan_lock_and_pool_recovers() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 1000, 100).await;
    let (token, user_id, address_id) = new_user_with_address(&env, "ord-e29", "13800002901").await;

    // 注入慢触发器模拟客户端在锁库存后超时断开（handler future 被取消）。
    sqlx::raw_sql(
        r#"CREATE OR REPLACE FUNCTION slow_order_item_e29() RETURNS trigger AS $$
           BEGIN PERFORM pg_sleep(0.05); RETURN NEW; END $$ LANGUAGE plpgsql;"#,
    )
    .execute(&env.pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TRIGGER trg_slow_order_item_e29 BEFORE INSERT ON order_item \
         FOR EACH ROW EXECUTE FUNCTION slow_order_item_e29()",
    )
    .execute(&env.pool)
    .await
    .unwrap();

    let mut set = tokio::task::JoinSet::new();
    for i in 0..12 {
        let router = env.router.clone();
        let token = token.clone();
        let body = json!({
            "sku_id": sku_id,
            "qty": 1,
            "address_id": address_id,
            "nonce": format!("e29-nonce-{i}"),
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
            let fut = router.oneshot(request);
            tokio::time::timeout(std::time::Duration::from_millis(40), fut)
                .await
                .is_err()
        });
    }
    let mut timed_out = 0;
    while let Some(joined) = set.join_next().await {
        if joined.unwrap() {
            timed_out += 1;
        }
    }
    assert!(
        timed_out > 0,
        "expected client timeouts to abort in-flight creates"
    );
    tokio::time::sleep(std::time::Duration::from_millis(600)).await;
    sqlx::raw_sql("DROP TRIGGER trg_slow_order_item_e29 ON order_item")
        .execute(&env.pool)
        .await
        .unwrap();

    let orders: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM orders WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    let locks: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_ledger WHERE sku_id = $1 AND biz_type = 'lock'",
    )
    .bind(sku_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let orphans: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_ledger l WHERE l.biz_type = 'lock' \
         AND NOT EXISTS (SELECT 1 FROM orders o WHERE o.order_no = l.doc_no)",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        orphans, 0,
        "aborted client requests must not leave orphan locks"
    );
    assert_eq!(
        locks, orders,
        "every committed lock belongs to a committed order"
    );
    assert_eq!(
        balance_of(&env, sku_id).await,
        (100, orders as i32),
        "locked must match pending_pay orders"
    );

    // 连接池未残留事务/死锁，触发器移除后正常下单成功。
    let (status, body) = submit_order(
        &env,
        &token,
        sku_id,
        1,
        address_id,
        None,
        Some("e29-after-recover"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(balance_of(&env, sku_id).await, (100, orders as i32 + 1));
    env.cleanup().await;
}
