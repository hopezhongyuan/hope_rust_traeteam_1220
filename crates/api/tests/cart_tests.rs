//! 11 购物车与商品级限购集成测试。

mod common;

use std::sync::atomic::{AtomicU64, Ordering};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use common::*;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use shop_domain::order::*;
use tower::ServiceExt;

const ORDER_REFUND: &str = "order:read,order:refund";
const ORDER_SHIP: &str = "order:read,order:ship";

static SEQ: AtomicU64 = AtomicU64::new(0);

fn uniq(prefix: &str) -> String {
    format!("{prefix}{}", SEQ.fetch_add(1, Ordering::SeqCst))
}

async fn setup_product(
    env: &TestEnv,
    price_cents: i32,
    stock: i32,
    purchase_limit: Option<i32>,
) -> (i64, i64) {
    let root = create_category(env, &uniq("购物车根类"), None).await;
    let leaf = create_category(env, &uniq("购物车叶类"), Some(root)).await;
    let (product_id, sku_id) = create_publishable_product(
        env,
        &uniq("购物车测试商品"),
        &uniq("SPU-"),
        leaf,
        &uniq("SKU-"),
        price_cents,
    )
    .await;
    if stock > 0 {
        seed_inventory(env, sku_id, stock).await;
    }
    if let Some(limit) = purchase_limit {
        let (status, body) = admin_write(
            env,
            Method::PUT,
            &format!("/admin/products/{product_id}/purchase-limit"),
            Some(json!({ "purchase_limit": limit })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "set purchase limit failed: {body}");
    }
    (product_id, sku_id)
}

async fn setup_multi_sku_product(
    env: &TestEnv,
    price_cents: i32,
    stock: i32,
    purchase_limit: Option<i32>,
) -> (i64, Vec<i64>) {
    let root = create_category(env, &uniq("多规格根类"), None).await;
    let leaf = create_category(env, &uniq("多规格叶类"), Some(root)).await;
    let mut payload = json!({
        "name": uniq("多规格商品"),
        "spu_code": uniq("SPU-"),
        "category_id": leaf,
        "main_image": { "url": "https://oss.example.com/main.jpg" },
        "images": [{ "url": "https://oss.example.com/banner.jpg" }],
        "detail_html": "<p>多规格</p>",
        "spec_groups": [{ "name": "颜色", "values": ["红", "蓝"] }],
        "skus": [
            { "code": uniq("SKU-"), "price_cents": price_cents, "spec_values": ["红"] },
            { "code": uniq("SKU-"), "price_cents": price_cents, "spec_values": ["蓝"] }
        ]
    });
    if let Some(limit) = purchase_limit {
        payload["purchase_limit"] = json!(limit);
    }
    let (status, body) = admin_write(env, Method::POST, "/admin/products", Some(payload)).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "create multi sku product failed: {body}"
    );
    let product_id = body["id"].as_i64().unwrap();
    let sku_ids: Vec<i64> = body["skus"]
        .as_array()
        .unwrap()
        .iter()
        .map(|sku| sku["id"].as_i64().unwrap())
        .collect();
    let (status, body) = admin_write(
        env,
        Method::POST,
        &format!("/admin/products/{product_id}/publish"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "publish failed: {body}");
    for sku_id in &sku_ids {
        seed_inventory(env, *sku_id, stock).await;
    }
    (product_id, sku_ids)
}

async fn create_address_ok(env: &TestEnv, token: &str) -> i64 {
    let (status, body) = mp_authed(
        env,
        Method::POST,
        "/mp/addresses",
        token,
        Some(json!({
            "receiver": "林小满",
            "phone": "13800000001",
            "province": "浙江省",
            "city": "杭州市",
            "district": "西湖区",
            "detail": "文三路 90 号 3 幢 502",
            "is_default": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create address failed: {body}");
    body["id"].as_i64().unwrap()
}

async fn cart_get(env: &TestEnv, token: &str) -> (StatusCode, Value) {
    mp_authed(env, Method::GET, "/mp/cart", token, None).await
}

async fn cart_add(env: &TestEnv, token: &str, sku_id: i64, qty: Value) -> (StatusCode, Value) {
    mp_authed(
        env,
        Method::POST,
        "/mp/cart/items",
        token,
        Some(json!({ "sku_id": sku_id, "qty": qty })),
    )
    .await
}

async fn cart_update(env: &TestEnv, token: &str, sku_id: i64, qty: Value) -> (StatusCode, Value) {
    mp_authed(
        env,
        Method::PATCH,
        &format!("/mp/cart/items/{sku_id}"),
        token,
        Some(json!({ "qty": qty })),
    )
    .await
}

async fn cart_remove(env: &TestEnv, token: &str, sku_ids: Vec<i64>) -> (StatusCode, Value) {
    mp_authed(
        env,
        Method::POST,
        "/mp/cart/items/remove",
        token,
        Some(json!({ "sku_ids": sku_ids })),
    )
    .await
}

async fn cart_merge(
    env: &TestEnv,
    token: &str,
    batch_id: &str,
    items: Value,
) -> (StatusCode, Value) {
    mp_authed(
        env,
        Method::POST,
        "/mp/cart/merge",
        token,
        Some(json!({ "batch_id": batch_id, "items": items })),
    )
    .await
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

async fn pay_order_ok(env: &TestEnv, order: &Value, transaction_id: &str) {
    let event = PaymentNotifyEvent {
        transaction_id: transaction_id.to_string(),
        out_trade_no: order["order_no"].as_str().unwrap().to_string(),
        amount_cents: order["pay_amount"].as_i64().unwrap() as i32,
        trade_state: "SUCCESS".to_string(),
        success_time: None,
        app_id: None,
        mch_id: None,
    };
    let (headers, body) = env.payment_gateway.notification_request(&event);
    let (status, response) = request_raw_headers(
        env,
        Method::POST,
        "/mp/payments/wechat/notify",
        &headers,
        Some(&body),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "pay callback failed: {response}");
    assert_eq!(response["order_status"], "paid", "{response}");
}

async fn item_ids_of_cart(cart: &Value) -> Vec<i64> {
    cart["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["sku_id"].as_i64().unwrap())
        .collect()
}

#[tokio::test]
async fn cart_add_accumulates_truncates_and_rejects_invalid_input() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (product_a, sku_a) = setup_product(&env, 1234, 5, None).await;
    let (_product_b, sku_b) = setup_product(&env, 2000, 0, None).await;
    let (product_c, sku_c) = setup_product(&env, 3000, 8, None).await;
    sqlx::query("UPDATE product SET status = 'off_sale', off_shelf_at = now() WHERE id = $1")
        .bind(product_c)
        .execute(&env.pool)
        .await
        .unwrap();
    let (token, _user_id) = mp_login_user(
        &env,
        &uniq("cart-add-openid"),
        &format!(
            "139{}",
            10000000 + SEQ.fetch_add(1, Ordering::SeqCst) % 89999999
        ),
    )
    .await;

    // 未登录 401
    let (status, _) = cart_get(&env, "").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, body) = cart_add(&env, &token, sku_a, json!(2)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["qty"], 2);
    assert_eq!(body["adjusted"], false);
    assert_eq!(body["created"], true);
    assert_eq!(body["item"]["price_cents"], 1234);

    // 同 SKU 相加
    let (status, body) = cart_add(&env, &token, sku_a, json!(2)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["qty"], 4);
    assert_eq!(body["adjusted"], false);

    // 超可售库存截断到可售并返回实际数量
    let (status, body) = cart_add(&env, &token, sku_a, json!(4)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["requested_qty"], 8);
    assert_eq!(body["qty"], 5);
    assert_eq!(body["adjusted"], true);
    assert_eq!(body["adjusted_reason"], "stock");
    assert_eq!(body["available_stock"], 5);
    let db_qty: i32 =
        sqlx::query_scalar("SELECT qty FROM cart_item WHERE sku_id = $1 ORDER BY id DESC LIMIT 1")
            .bind(sku_a)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(db_qty, 5);

    // 非法数量 400
    let (status, body) = cart_add(&env, &token, sku_a, json!(0)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "VALIDATION_ERROR");
    let (status, body) = cart_add(&env, &token, sku_a, json!(1.5)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "VALIDATION_ERROR");
    let (status, body) = cart_add(&env, &token, sku_a, json!(100)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "CART_QTY_LIMIT_EXCEEDED");

    // 售罄 / 下架 / 不存在
    let (status, body) = cart_add(&env, &token, sku_b, json!(1)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "CART_SKU_SOLD_OUT");
    let (status, body) = cart_add(&env, &token, sku_c, json!(1)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "CART_SKU_OFF_SHELF");
    let (status, body) = cart_add(&env, &token, 999_999, json!(1)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "SKU_NOT_FOUND");

    // 列表汇总按分计算
    let (status, cart) = cart_get(&env, &token).await;
    assert_eq!(status, StatusCode::OK, "{cart}");
    assert_eq!(cart["valid_items"].as_array().unwrap().len(), 1);
    assert_eq!(cart["summary"]["valid_count"], 1);
    assert_eq!(cart["summary"]["invalid_count"], 0);
    assert_eq!(cart["summary"]["selected_qty"], 5);
    assert_eq!(cart["summary"]["selected_amount_cents"], 6170);
    assert_eq!(cart["summary"]["selected_amount"], "61.70");
    assert_eq!(cart["summary"]["all_selected"], true);
    let _ = product_a;
    env.cleanup().await;
}

#[tokio::test]
async fn cart_list_invalid_grouping_auto_truncation_and_selection() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_a, sku_a) = setup_product(&env, 1000, 10, None).await;
    let (_product_b, sku_b) = setup_product(&env, 2000, 10, None).await;
    let (product_c, sku_c) = setup_product(&env, 3000, 10, None).await;
    let (token, user_id) = mp_login_user(
        &env,
        &uniq("cart-list-openid"),
        &format!(
            "139{}",
            20000000 + SEQ.fetch_add(1, Ordering::SeqCst) % 79999999
        ),
    )
    .await;

    for (sku_id, qty) in [(sku_a, 3), (sku_b, 2), (sku_c, 1)] {
        let (status, body) = cart_add(&env, &token, sku_id, json!(qty)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    // A 库存降为 1，C 下架
    sqlx::query("UPDATE inventory_balance SET on_hand = 1 WHERE sku_id = $1")
        .bind(sku_a)
        .execute(&env.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE product SET status = 'off_sale', off_shelf_at = now() WHERE id = $1")
        .bind(product_c)
        .execute(&env.pool)
        .await
        .unwrap();

    let (status, cart) = cart_get(&env, &token).await;
    assert_eq!(status, StatusCode::OK, "{cart}");
    assert_eq!(cart["summary"]["valid_count"], 2);
    assert_eq!(cart["summary"]["invalid_count"], 1);
    // 有效项在前、失效项置底
    let skus = item_ids_of_cart(&cart).await;
    assert_eq!(skus, vec![sku_b, sku_a, sku_c]);
    let invalid = &cart["invalid_items"][0];
    assert_eq!(invalid["sku_id"], sku_c);
    assert_eq!(invalid["valid"], false);
    assert_eq!(invalid["status"], "off_shelf");
    assert_eq!(invalid["invalid_reason"], "off_shelf");
    assert_eq!(invalid["invalid_label"], "已下架");
    assert_eq!(invalid["selected"], false);
    // A 自动截断写回 1，并返回调整提示
    let adjustments = cart["adjustments"].as_array().unwrap();
    assert_eq!(adjustments.len(), 1);
    assert_eq!(adjustments[0]["sku_id"], sku_a);
    assert_eq!(adjustments[0]["previous_qty"], 3);
    assert_eq!(adjustments[0]["qty"], 1);
    assert_eq!(adjustments[0]["reason"], "stock");
    let db_qty: i32 =
        sqlx::query_scalar("SELECT qty FROM cart_item WHERE user_id = $1 AND sku_id = $2")
            .bind(user_id)
            .bind(sku_a)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(db_qty, 1);
    // 汇总：A1*1000 + B2*2000 = 5000 分
    assert_eq!(cart["summary"]["selected_qty"], 3);
    assert_eq!(cart["summary"]["selected_amount_cents"], 5000);
    assert_eq!(cart["summary"]["selected_amount"], "50.00");

    // 单项取消勾选
    let (status, res) = mp_authed(
        &env,
        Method::PATCH,
        &format!("/mp/cart/items/{sku_b}/selected"),
        &token,
        Some(json!({ "selected": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{res}");
    assert_eq!(res["summary"]["selected_qty"], 1);
    assert_eq!(res["summary"]["selected_amount_cents"], 1000);
    assert_eq!(res["summary"]["all_selected"], false);

    // 全选/取消全选仅作用于有效项
    let invalid_updated_before: String = sqlx::query_scalar(
        "SELECT updated_at::text FROM cart_item WHERE user_id = $1 AND sku_id = $2",
    )
    .bind(user_id)
    .bind(sku_c)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let (status, res) = mp_authed(
        &env,
        Method::POST,
        "/mp/cart/select-all",
        &token,
        Some(json!({ "selected": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{res}");
    assert_eq!(res["updated_count"], 2);
    assert_eq!(res["summary"]["selected_qty"], 3);
    assert_eq!(res["summary"]["all_selected"], true);
    let (status, res) = mp_authed(
        &env,
        Method::POST,
        "/mp/cart/select-all",
        &token,
        Some(json!({ "selected": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{res}");
    assert_eq!(res["updated_count"], 2);
    assert_eq!(res["summary"]["selected_qty"], 0);
    assert_eq!(res["summary"]["selected_amount_cents"], 0);
    let invalid_updated_after: String = sqlx::query_scalar(
        "SELECT updated_at::text FROM cart_item WHERE user_id = $1 AND sku_id = $2",
    )
    .bind(user_id)
    .bind(sku_c)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        invalid_updated_after, invalid_updated_before,
        "失效行 updated_at 不应被全选/取消全选改写"
    );
    let (_, cart) = cart_get(&env, &token).await;
    assert_eq!(cart["invalid_items"][0]["sku_id"], sku_c);
    assert_eq!(cart["invalid_items"][0]["selected"], false);

    // 勾选批量接口
    let (status, res) = mp_authed(
        &env,
        Method::POST,
        "/mp/cart/select",
        &token,
        Some(json!({ "selected": true, "sku_ids": [sku_a] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{res}");
    assert_eq!(res["summary"]["selected_qty"], 1);

    // 失效项不可勾选
    let (status, body) = mp_authed(
        &env,
        Method::PATCH,
        &format!("/mp/cart/items/{sku_c}/selected"),
        &token,
        Some(json!({ "selected": true })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "CART_ITEM_INVALID");

    // 一键清理失效项
    let (status, cleared) =
        mp_authed(&env, Method::POST, "/mp/cart/invalid/clear", &token, None).await;
    assert_eq!(status, StatusCode::OK, "{cleared}");
    assert_eq!(cleared["removed"], 1);
    assert_eq!(cleared["sku_ids"], json!([sku_c]));
    let (_, cart) = cart_get(&env, &token).await;
    assert_eq!(cart["summary"]["invalid_count"], 0);
    env.cleanup().await;
}

#[tokio::test]
async fn cart_update_delete_capacity_and_errors() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_a, sku_a) = setup_product(&env, 500, 8, None).await;
    let (product_x, sku_x) = setup_product(&env, 600, 8, None).await;
    let (token, user_id) = mp_login_user(
        &env,
        &uniq("cart-update-openid"),
        &format!(
            "139{}",
            30000000 + SEQ.fetch_add(1, Ordering::SeqCst) % 69999999
        ),
    )
    .await;

    let (status, body) = cart_update(&env, &token, sku_a, json!(2)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "CART_ITEM_NOT_FOUND");

    let (status, body) = cart_add(&env, &token, sku_a, json!(2)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = cart_update(&env, &token, sku_a, json!(10)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["requested_qty"], 10);
    assert_eq!(body["qty"], 8);
    assert_eq!(body["adjusted"], true);
    assert_eq!(body["adjusted_reason"], "stock");
    let (status, body) = cart_update(&env, &token, sku_a, json!(100)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "CART_QTY_LIMIT_EXCEEDED");
    let (status, body) = cart_update(&env, &token, sku_a, json!(1.5)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "VALIDATION_ERROR");
    let (status, body) = cart_update(&env, &token, sku_a, json!(0)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "VALIDATION_ERROR");
    let (status, body) = cart_update(&env, &token, sku_a, json!(5)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["qty"], 5);
    assert_eq!(body["adjusted"], false);

    // 失效项不可改量
    let (status, body) = cart_add(&env, &token, sku_x, json!(1)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    sqlx::query("UPDATE product SET status = 'off_sale', off_shelf_at = now() WHERE id = $1")
        .bind(product_x)
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, body) = cart_update(&env, &token, sku_x, json!(2)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "CART_SKU_OFF_SHELF");

    // 删除去重且幂等
    let (status, body) = cart_remove(&env, &token, vec![sku_a, sku_a]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["removed"], 1);
    assert_eq!(body["removed_count"], 1);
    assert_eq!(body["sku_ids"], json!([sku_a]));
    let (status, body) = cart_remove(&env, &token, vec![sku_a]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["removed"], 0);

    // 容量 100 件：已有 100 项时加购第 101 件 409
    let _ = cart_remove(&env, &token, vec![sku_x]).await;
    for index in 0..100 {
        sqlx::query(
            "INSERT INTO cart_item (user_id, sku_id, qty, selected) VALUES ($1, $2, 1, true)",
        )
        .bind(user_id)
        .bind(9_000_000 + index)
        .execute(&env.pool)
        .await
        .unwrap();
    }
    let (status, body) = cart_add(&env, &token, sku_a, json!(1)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "CART_LIMIT_EXCEEDED");
    env.cleanup().await;
}

#[tokio::test]
async fn cart_merge_rules_invalid_keep_existing_and_idempotent_batch() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_a, sku_a) = setup_product(&env, 1500, 10, None).await;
    let (_product_b, sku_b) = setup_product(&env, 2500, 5, None).await;
    let (_product_d, sku_d) = setup_product(&env, 999, 8, None).await;
    let (product_e, sku_e) = setup_product(&env, 100, 5, None).await;
    let (_product_h, sku_h) = setup_product(&env, 300, 0, None).await;
    let (token, user_id) = mp_login_user(
        &env,
        &uniq("cart-merge-openid"),
        &format!(
            "139{}",
            40000000 + SEQ.fetch_add(1, Ordering::SeqCst) % 59999999
        ),
    )
    .await;

    // 服务端已有 A3、B3、E2，E 随后下架（服务端失效项保持原样）
    for (sku_id, qty) in [(sku_a, 3), (sku_b, 3), (sku_e, 2)] {
        let (status, body) = cart_add(&env, &token, sku_id, json!(qty)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    sqlx::query("UPDATE product SET status = 'off_sale', off_shelf_at = now() WHERE id = $1")
        .bind(product_e)
        .execute(&env.pool)
        .await
        .unwrap();

    let local_items = json!([
        { "sku_id": sku_a, "qty": 2 },
        { "sku_id": sku_b, "qty": 4 },
        { "sku_id": sku_d, "qty": 2 },
        { "sku_id": sku_e, "qty": 4 },
        { "sku_id": sku_h, "qty": 2 },
        { "sku_id": 999_999, "qty": 1 }
    ]);
    let (status, first) = cart_merge(&env, &token, "batch-001", local_items.clone()).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["merged_qty"], 6);
    assert_eq!(first["clamped_qty"], 2);
    assert_eq!(first["invalid_items"], 3);
    assert_eq!(first["merge_summary"]["merged_qty"], 6);
    assert_eq!(first["merge_summary"]["clamped_qty"], 2);
    assert_eq!(first["merge_summary"]["invalid_items"], 3);
    let invalid_ids: Vec<i64> = first["merge_summary"]["invalid_sku_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_i64().unwrap())
        .collect();
    assert!(invalid_ids.contains(&sku_e));
    assert!(invalid_ids.contains(&sku_h));
    assert!(invalid_ids.contains(&999_999));

    let qty_of = |cart: &Value, sku_id: i64| -> Option<i64> {
        cart["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["sku_id"].as_i64() == Some(sku_id))
            .and_then(|item| item["qty"].as_i64())
    };
    assert_eq!(qty_of(&first, sku_a), Some(5));
    assert_eq!(qty_of(&first, sku_b), Some(5));
    assert_eq!(qty_of(&first, sku_d), Some(2));
    // 服务端已有失效项 E 保持 qty=2，不被本地 qty=4 覆盖
    assert_eq!(qty_of(&first, sku_e), Some(2));
    // 价格以服务端为准（A item price 1500）
    let item_a = first["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["sku_id"].as_i64() == Some(sku_a))
        .unwrap()
        .clone();
    assert_eq!(item_a["price_cents"], 1500);
    assert_eq!(item_a["line_amount_cents"], 7500);

    // 同 batch_id 重放返回相同快照，不重复累加
    let (status, replay) = cart_merge(&env, &token, "batch-001", local_items).await;
    assert_eq!(status, StatusCode::OK, "{replay}");
    assert_eq!(replay, first);
    let a_qty: i32 =
        sqlx::query_scalar("SELECT qty FROM cart_item WHERE user_id = $1 AND sku_id = $2")
            .bind(user_id)
            .bind(sku_a)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(a_qty, 5);

    // 另一用户相同 batch_id 不冲突
    let (token2, _user2) = mp_login_user(
        &env,
        &uniq("cart-merge-openid2"),
        &format!(
            "139{}",
            50000000 + SEQ.fetch_add(1, Ordering::SeqCst) % 49999999
        ),
    )
    .await;
    let (status, other) = cart_merge(
        &env,
        &token2,
        "batch-001",
        json!([{ "sku_id": sku_a, "qty": 1 }]),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{other}");
    assert_eq!(other["merged_qty"], 1);
    assert_eq!(qty_of(&other, sku_a), Some(1));

    // 非法 batch_id/数量 400
    let (status, bad) = cart_merge(&env, &token, " ", json!([{ "sku_id": sku_a, "qty": 1 }])).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    assert_eq!(bad["code"], "VALIDATION_ERROR");
    let (status, bad) = cart_merge(
        &env,
        &token,
        "batch-002",
        json!([{ "sku_id": sku_a, "qty": 0 }]),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    assert_eq!(bad["code"], "VALIDATION_ERROR");
    env.cleanup().await;
}

#[tokio::test]
async fn cart_merge_clamps_by_purchase_limit_and_99() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_l, sku_l) = setup_product(&env, 100, 200, Some(5)).await;
    let (_product_p, sku_p) = setup_product(&env, 200, 200, None).await;
    let (token, _user_id) = mp_login_user(
        &env,
        &uniq("cart-merge-limit-openid"),
        &format!(
            "139{}",
            60000000 + SEQ.fetch_add(1, Ordering::SeqCst) % 39999999
        ),
    )
    .await;

    let (status, body) = cart_add(&env, &token, sku_l, json!(2)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = cart_add(&env, &token, sku_p, json!(98)).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, merged) = cart_merge(
        &env,
        &token,
        "batch-clamp",
        json!([
            { "sku_id": sku_l, "qty": 10 },
            { "sku_id": sku_p, "qty": 5 }
        ]),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{merged}");
    // L: 2+10=12，限购 5 → 5，并入 3，截断 7（全部来自限购）
    // P: 98+5=103，单件上限 99 → 99，并入 1，截断 4
    assert_eq!(merged["merged_qty"], 4);
    assert_eq!(merged["clamped_qty"], 11);
    assert_eq!(merged["invalid_items"], 0);
    assert_eq!(merged["limit_clamped_qty"], 7);
    let qty_of = |cart: &Value, sku_id: i64| -> i64 {
        cart["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["sku_id"].as_i64() == Some(sku_id))
            .unwrap()["qty"]
            .as_i64()
            .unwrap()
    };
    assert_eq!(qty_of(&merged, sku_l), 5);
    assert_eq!(qty_of(&merged, sku_p), 99);
    assert_eq!(merged["limit_rejected_sku_ids"], json!([sku_l]));
    env.cleanup().await;
}

#[tokio::test]
async fn purchase_limit_admin_read_write_and_cart_checks() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (product_id, sku_id) = setup_product(&env, 1000, 50, None).await;

    // 后台读写限购字段
    let (status, body) = admin_read(
        &env,
        &format!("/admin/products/{product_id}/purchase-limit"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["purchase_limit"], 0);
    let (status, body) = admin_write(
        &env,
        Method::PUT,
        &format!("/admin/products/{product_id}/purchase-limit"),
        Some(json!({ "purchase_limit": 5 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["purchase_limit"], 5);
    let (status, body) = admin_read(
        &env,
        &format!("/admin/products/{product_id}/purchase-limit"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["purchase_limit"], 5);
    let (status, body) = admin_write(
        &env,
        Method::PUT,
        &format!("/admin/products/{product_id}/purchase-limit"),
        Some(json!({ "purchase_limit": -1 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "VALIDATION_ERROR");
    let (status, body) = admin_write(
        &env,
        Method::PUT,
        &format!("/admin/products/{product_id}/purchase-limit"),
        Some(json!({ "purchase_limit": 10000 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "VALIDATION_ERROR");
    // 商品后台详情与小程序详情回读
    let (status, detail) = admin_read(&env, &format!("/admin/products/{product_id}")).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["purchase_limit"], 5);
    let (status, mp_detail) = mp_get(&env, &format!("/mp/products/{product_id}")).await;
    assert_eq!(status, StatusCode::OK, "{mp_detail}");
    assert_eq!(mp_detail["purchase_limit"], 5);

    // 创建商品时直接带限购字段
    let root = create_category(&env, &uniq("限购根类"), None).await;
    let leaf = create_category(&env, &uniq("限购叶类"), Some(root)).await;
    let (status, created) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": uniq("限购创建商品"),
            "category_id": leaf,
            "purchase_limit": 3,
            "spec_groups": [],
            "skus": [{ "code": uniq("SKU-"), "price_cents": 500 }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    assert_eq!(created["purchase_limit"], 3);
    let created_id = created["id"].as_i64().unwrap();
    let (_, limit_view) = admin_read(
        &env,
        &format!("/admin/products/{created_id}/purchase-limit"),
    )
    .await;
    assert_eq!(limit_view["purchase_limit"], 3);

    let (token, _user_id) = mp_login_user(
        &env,
        &uniq("limit-cart-openid"),
        &format!(
            "139{}",
            70000000 + SEQ.fetch_add(1, Ordering::SeqCst) % 29999999
        ),
    )
    .await;
    let (status, body) = cart_add(&env, &token, sku_id, json!(3)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // 再加 3 共 6 > 5：明确错误 + 剩余可购 2（5 - 已占 0 - 购物车已有 3）
    let (status, body) = cart_add(&env, &token, sku_id, json!(3)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "PURCHASE_LIMIT_EXCEEDED");
    assert_eq!(body["details"]["remaining_qty"], 2);
    assert_eq!(body["details"]["remaining_purchasable"], 2);
    assert_eq!(body["details"]["purchase_limit"], 5);
    // 改量到 6 > 5：剩余可购 5
    let (status, body) = cart_update(&env, &token, sku_id, json!(6)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "PURCHASE_LIMIT_EXCEEDED");
    assert_eq!(body["details"]["remaining_qty"], 5);
    // 改为 2 成功（合计 2）
    let (status, body) = cart_update(&env, &token, sku_id, json!(2)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["qty"], 2);
    assert_eq!(body["purchase_limit"], 5);
    // 加回 3 合计 5 成功
    let (status, body) = cart_add(&env, &token, sku_id, json!(3)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["qty"], 5);
    env.cleanup().await;
}

#[tokio::test]
async fn purchase_limit_order_enforced_accumulates_and_releases_on_refund() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (product_id, sku_id) = setup_product(&env, 1000, 50, Some(5)).await;
    let (token, user_id) = mp_login_user(
        &env,
        &uniq("limit-order-openid"),
        &format!(
            "139{}",
            80000000 + SEQ.fetch_add(1, Ordering::SeqCst) % 19999999
        ),
    )
    .await;
    let address_id = create_address_ok(&env, &token).await;
    let _ = product_id;

    // 直接购买/下单强校验：单笔 6 > 5
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/orders",
        &token,
        Some(json!({ "sku_id": sku_id, "qty": 6, "address_id": address_id, "nonce": uniq("n") })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "PURCHASE_LIMIT_EXCEEDED");
    assert_eq!(body["details"]["remaining_qty"], 5);

    // 待支付订单预占 1 件，再下 5 件超额（剩余 4）
    let (status, order1) = mp_authed(
        &env,
        Method::POST,
        "/mp/orders",
        &token,
        Some(json!({ "sku_id": sku_id, "qty": 1, "address_id": address_id, "nonce": uniq("n") })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order1}");
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/orders",
        &token,
        Some(json!({ "sku_id": sku_id, "qty": 5, "address_id": address_id, "nonce": uniq("n") })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "PURCHASE_LIMIT_EXCEEDED");
    assert_eq!(body["details"]["remaining_qty"], 4);

    // 支付并完成订单 1 后仍占 1（已完成计入限购），允许再下 4（累计 5）
    pay_order_ok(&env, &order1, "4200000000000000000000001101").await;
    let (status, shipped1) = request(
        &env,
        Method::POST,
        &format!("/admin/orders/{}/ship", order1["id"].as_i64().unwrap()),
        Some((500, ORDER_SHIP)),
        Some(json!({ "company": "顺丰速运", "tracking_no": "SFLIMIT0000" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{shipped1}");
    let (status, confirmed1) = mp_authed(
        &env,
        Method::POST,
        &format!(
            "/mp/orders/{}/confirm-receipt",
            order1["id"].as_i64().unwrap()
        ),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{confirmed1}");
    assert_eq!(confirmed1["status"], "completed");
    let (status, order2) = mp_authed(
        &env,
        Method::POST,
        "/mp/orders",
        &token,
        Some(json!({ "sku_id": sku_id, "qty": 4, "address_id": address_id, "nonce": uniq("n") })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order2}");
    pay_order_ok(&env, &order2, "4200000000000000000000001102").await;

    // 待发货 paid 累计 5 件：加购 1 件被拒，剩余可购 0
    let (status, body) = cart_add(&env, &token, sku_id, json!(1)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "PURCHASE_LIMIT_EXCEEDED");
    assert_eq!(body["details"]["remaining_qty"], 0);
    assert_eq!(body["details"]["purchased_qty"], 5);

    // 已发货仍计入：发货订单 2 后仍超限
    let (status, shipped) = request(
        &env,
        Method::POST,
        &format!("/admin/orders/{}/ship", order2["id"].as_i64().unwrap()),
        Some((500, ORDER_SHIP)),
        Some(json!({ "company": "顺丰速运", "tracking_no": "SFLIMIT0001" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{shipped}");
    assert_eq!(shipped["status"], "shipped");
    let (status, body) = cart_add(&env, &token, sku_id, json!(1)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "PURCHASE_LIMIT_EXCEEDED");

    // 退款成功释放 1 件：订单 1 仅 1 件，退款后占用 4
    let item1_id = order1["items"][0]["id"].as_i64().unwrap();
    let item1_paid = order1["items"][0]["paid_amount"].as_i64().unwrap();
    let (status, after_sale) = mp_authed(
        &env,
        Method::POST,
        &format!("/mp/orders/{}/after-sales", order1["id"].as_i64().unwrap()),
        &token,
        Some(json!({
            "type": "refund_only",
            "reason": "商品与描述不符",
            "description": "限购退款释放验证",
            "items": [{ "order_item_id": item1_id, "qty": 1, "refund_amount": item1_paid }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{after_sale}");
    let (status, approved) = request(
        &env,
        Method::POST,
        &format!(
            "/admin/after-sales/{}/approve",
            after_sale["after_sale_no"].as_str().unwrap()
        ),
        Some((500, ORDER_REFUND)),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{approved}");

    // 释放后可加购 1 件，再改 2 超限（剩余可购 1）
    let (status, added) = cart_add(&env, &token, sku_id, json!(1)).await;
    assert_eq!(status, StatusCode::OK, "{added}");
    assert_eq!(added["purchased_qty"], 4);
    assert_eq!(added["remaining_purchasable"], 1);
    let (status, body) = cart_update(&env, &token, sku_id, json!(2)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "PURCHASE_LIMIT_EXCEEDED");
    assert_eq!(body["details"]["remaining_qty"], 1);

    // 跨 SKU 累计：同一商品另一 SKU 也受同一商品级限购
    let (product_multi, sku_pair) = setup_multi_sku_product(&env, 1000, 50, Some(3)).await;
    let _ = product_multi;
    let (status, body) = cart_add(&env, &token, sku_pair[0], json!(2)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = cart_add(&env, &token, sku_pair[1], json!(2)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "PURCHASE_LIMIT_EXCEEDED");
    assert_eq!(body["details"]["remaining_qty"], 1);

    // 多明细下单按商品聚合校验：两 SKU 各 1 件合计 2 ≤ 3 成功；再来 2 件超限
    let (status, multi_order) = mp_authed(
        &env,
        Method::POST,
        "/mp/orders",
        &token,
        Some(json!({
            "address_id": address_id,
            "items": [
                { "sku_id": sku_pair[0], "qty": 1 },
                { "sku_id": sku_pair[1], "qty": 1 }
            ],
            "nonce": uniq("multi-limit-ok")
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{multi_order}");
    assert_eq!(multi_order["items"].as_array().unwrap().len(), 2);
    let (status, body) = mp_authed(
        &env,
        Method::POST,
        "/mp/orders",
        &token,
        Some(json!({
            "address_id": address_id,
            "items": [
                { "sku_id": sku_pair[0], "qty": 1 },
                { "sku_id": sku_pair[1], "qty": 1 }
            ],
            "nonce": uniq("multi-limit-over")
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "PURCHASE_LIMIT_EXCEEDED");
    assert_eq!(body["details"]["remaining_qty"], 1);
    let _ = user_id;
    env.cleanup().await;
}

#[tokio::test]
async fn multi_item_order_quotes_once_locks_each_sku_and_clears_cart() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_a, sku_a) = setup_product(&env, 1000, 10, None).await;
    let (_product_b, sku_b) = setup_product(&env, 2500, 10, None).await;
    let (_product_c, sku_c) = setup_product(&env, 500, 1, None).await;
    let (token, user_id) = mp_login_user(
        &env,
        &uniq("multi-order-openid"),
        &format!(
            "139{}",
            90000000 + SEQ.fetch_add(1, Ordering::SeqCst) % 9999999
        ),
    )
    .await;
    let address_id = create_address_ok(&env, &token).await;

    let (status, body) = cart_add(&env, &token, sku_a, json!(2)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = cart_add(&env, &token, sku_b, json!(1)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, cart) = cart_get(&env, &token).await;
    assert_eq!(cart["summary"]["selected_amount_cents"], 4500);
    assert_eq!(cart["summary"]["selected_amount"], "45.00");

    let payload = json!({
        "address_id": address_id,
        "items": [
            { "sku_id": sku_a, "qty": 2 },
            { "sku_id": sku_b, "qty": 1 }
        ],
        "nonce": "multi-order-001"
    });
    let (status, order) = mp_authed(
        &env,
        Method::POST,
        "/mp/orders",
        &token,
        Some(payload.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order}");
    assert_eq!(order["status"], "pending_pay");
    assert_eq!(order["item_amount"], 4500);
    assert_eq!(order["pay_amount"], 4500);
    let items = order["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    let order_item_rows: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM order_item WHERE order_id = $1")
            .bind(order["id"].as_i64().unwrap())
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(order_item_rows, 2);
    let amounts: Vec<i64> = items
        .iter()
        .map(|item| item["item_amount"].as_i64().unwrap())
        .collect();
    assert_eq!(amounts, vec![2000, 2500]);
    let paid_sum: i64 = items
        .iter()
        .map(|item| item["paid_amount"].as_i64().unwrap())
        .sum();
    assert_eq!(paid_sum, 4500);

    // 一笔订单只调用 10 营销报价一次，且含两条明细
    assert_eq!(env.marketing.quote_call_count(), 1);
    let quote_calls = env.marketing.quote_calls();
    assert_eq!(quote_calls.len(), 1);
    assert_eq!(quote_calls[0].items.len(), 2);
    assert_eq!(quote_calls[0].items[0].sku_id, sku_a);
    assert_eq!(quote_calls[0].items[0].qty, 2);
    assert_eq!(quote_calls[0].items[0].item_amount_cents, 2000);
    assert_eq!(quote_calls[0].items[1].sku_id, sku_b);
    assert_eq!(quote_calls[0].items[1].qty, 1);
    assert_eq!(quote_calls[0].items[1].item_amount_cents, 2500);

    // 08 按 SKU 逐条锁库
    let balance_a: (i32, i32) =
        sqlx::query_as("SELECT on_hand, locked FROM inventory_balance WHERE sku_id = $1")
            .bind(sku_a)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    let balance_b: (i32, i32) =
        sqlx::query_as("SELECT on_hand, locked FROM inventory_balance WHERE sku_id = $1")
            .bind(sku_b)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(balance_a, (10, 2));
    assert_eq!(balance_b, (10, 1));

    // 订单创建后幂等清理购物车
    let (_, cart_after) = cart_get(&env, &token).await;
    assert_eq!(cart_after["items"].as_array().unwrap().len(), 0);
    assert_eq!(cart_after["summary"]["valid_count"], 0);
    let clear_log_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM cart_clear_log WHERE order_no = $1")
            .bind(order["order_no"].as_str().unwrap())
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(clear_log_count, 1);

    // 幂等重放同 nonce 返回原订单，不再 quote、不重复锁库、不误删重新加购项
    let (status, added) = cart_add(&env, &token, sku_a, json!(1)).await;
    assert_eq!(status, StatusCode::OK, "{added}");
    let (status, replay) = mp_authed(&env, Method::POST, "/mp/orders", &token, Some(payload)).await;
    assert_eq!(status, StatusCode::OK, "{replay}");
    assert_eq!(replay["id"], order["id"]);
    assert_eq!(replay["order_no"], order["order_no"]);
    assert_eq!(env.marketing.quote_call_count(), 1);
    let (_, cart_replay) = cart_get(&env, &token).await;
    assert_eq!(item_ids_of_cart(&cart_replay).await, vec![sku_a]);
    let balance_a_again: (i32, i32) =
        sqlx::query_as("SELECT on_hand, locked FROM inventory_balance WHERE sku_id = $1")
            .bind(sku_a)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(balance_a_again, (10, 2));

    // 旧版单 SKU 入参继续兼容
    let (status, legacy) = mp_authed(
        &env,
        Method::POST,
        "/mp/orders",
        &token,
        Some(json!({
            "sku_id": sku_a,
            "qty": 1,
            "address_id": address_id,
            "nonce": "legacy-001"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{legacy}");
    assert_eq!(legacy["items"].as_array().unwrap().len(), 1);
    assert_eq!(legacy["items"][0]["sku_id"], sku_a);
    assert_eq!(legacy["item_amount"], 1000);
    assert_eq!(env.marketing.quote_call_count(), 2);

    // 明细重复 SKU / 非法数量 400
    let (status, bad) = mp_authed(
        &env,
        Method::POST,
        "/mp/orders",
        &token,
        Some(json!({
            "address_id": address_id,
            "items": [{ "sku_id": sku_a, "qty": 1 }, { "sku_id": sku_a, "qty": 1 }],
            "nonce": "dup-item-001"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    assert_eq!(bad["code"], "VALIDATION_ERROR");
    let (status, bad) = mp_authed(
        &env,
        Method::POST,
        "/mp/orders",
        &token,
        Some(json!({
            "address_id": address_id,
            "items": [{ "sku_id": sku_a, "qty": 0 }],
            "nonce": "bad-qty-001"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    assert_eq!(bad["code"], "VALIDATION_ERROR");

    // 多明细中任一 SKU 库存不足：整单回滚，不产生订单，也不留下部分锁库
    let locked_a_before: i32 =
        sqlx::query_scalar("SELECT locked FROM inventory_balance WHERE sku_id = $1")
            .bind(sku_a)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    let orders_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM orders")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    let (status, bad) = mp_authed(
        &env,
        Method::POST,
        "/mp/orders",
        &token,
        Some(json!({
            "address_id": address_id,
            "items": [
                { "sku_id": sku_a, "qty": 1 },
                { "sku_id": sku_c, "qty": 2 }
            ],
            "nonce": "multi-stock-001"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{bad}");
    assert_eq!(bad["code"], "INSUFFICIENT_STOCK");
    let orders_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM orders")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(orders_after, orders_before);
    let locked_a_after: i32 =
        sqlx::query_scalar("SELECT locked FROM inventory_balance WHERE sku_id = $1")
            .bind(sku_a)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(locked_a_after, locked_a_before);
    let locked_c: i32 =
        sqlx::query_scalar("SELECT locked FROM inventory_balance WHERE sku_id = $1")
            .bind(sku_c)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(locked_c, 0);
    let _ = user_id;
    env.cleanup().await;
}

#[tokio::test]
async fn multi_item_order_discount_allocated_across_lines_without_float() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_a, sku_a) = setup_product(&env, 1000, 10, None).await;
    let (_product_b, sku_b) = setup_product(&env, 2500, 10, None).await;
    env.marketing.set_quote_override(MarketingQuoteResult {
        item_amount: 4500,
        member_discount_amount: 500,
        coupon_discount_amount: 300,
        pay_amount: 3700,
        coupon_instance_id: Some(77),
    });
    let (token, _user_id) = mp_login_user(
        &env,
        &uniq("multi-discount-openid"),
        &format!(
            "139{}",
            95000000 + SEQ.fetch_add(1, Ordering::SeqCst) % 4999999
        ),
    )
    .await;
    let address_id = create_address_ok(&env, &token).await;

    let (status, order) = mp_authed(
        &env,
        Method::POST,
        "/mp/orders",
        &token,
        Some(json!({
            "address_id": address_id,
            "items": [
                { "sku_id": sku_a, "qty": 2 },
                { "sku_id": sku_b, "qty": 1 }
            ],
            "nonce": "multi-discount-001"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{order}");
    assert_eq!(order["item_amount"], 4500);
    assert_eq!(order["member_discount_amount"], 500);
    assert_eq!(order["coupon_discount_amount"], 300);
    assert_eq!(order["discount_amount"], 800);
    assert_eq!(order["pay_amount"], 3700);
    assert_eq!(order["coupon_instance_id"], 77);
    let items = order["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    let paid: Vec<i64> = items
        .iter()
        .map(|item| item["paid_amount"].as_i64().unwrap())
        .collect();
    assert_eq!(paid.iter().sum::<i64>(), 3700);
    for (index, item) in items.iter().enumerate() {
        let paid_amount = paid[index];
        let item_amount = item["item_amount"].as_i64().unwrap();
        assert!(paid_amount >= 0 && paid_amount <= item_amount);
    }
    assert_eq!(paid, vec![1644, 2056]);
    env.cleanup().await;
}

#[tokio::test]
async fn purchase_limit_concurrent_orders_never_exceed() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 1000, 100, Some(2)).await;
    let (token, user_id) = mp_login_user(
        &env,
        &uniq("limit-concurrent-openid"),
        &format!(
            "139{}",
            97000000 + SEQ.fetch_add(1, Ordering::SeqCst) % 2999999
        ),
    )
    .await;
    let address_id = create_address_ok(&env, &token).await;

    let mut handles = Vec::new();
    for index in 0..4 {
        let router = env.router.clone();
        let token = token.clone();
        handles.push(tokio::spawn(async move {
            let body = json!({
                "sku_id": sku_id,
                "qty": 1,
                "address_id": address_id,
                "nonce": format!("limit-concurrent-{index}")
            });
            let request = Request::builder()
                .method(Method::POST)
                .uri("/mp/orders")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(serde_json::to_vec(&body).unwrap()))
                .unwrap();
            let response = router.oneshot(request).await.unwrap();
            let status = response.status();
            let bytes = response.into_body().collect().await.unwrap().to_bytes();
            let value: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            (status, value)
        }));
    }
    let mut ok_count = 0;
    let mut limit_conflicts = 0;
    for handle in handles {
        let (status, body) = handle.await.unwrap();
        if status == StatusCode::OK {
            ok_count += 1;
        } else if status == StatusCode::CONFLICT && body["code"] == "PURCHASE_LIMIT_EXCEEDED" {
            limit_conflicts += 1;
        } else {
            panic!("unexpected concurrent order response: {status} {body}");
        }
    }
    assert_eq!(ok_count, 2);
    assert_eq!(limit_conflicts, 2);

    let (orders_count, qty_sum): (i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(SUM(oi.qty), 0)::bigint \
         FROM orders o JOIN order_item oi ON oi.order_id = o.id \
         WHERE o.user_id = $1 AND oi.spu_id = $2 AND o.status <> 'cancelled'",
    )
    .bind(user_id)
    .bind(_product_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(orders_count, 2);
    assert_eq!(qty_sum, 2);
    let balance: (i32, i32) =
        sqlx::query_as("SELECT on_hand, locked FROM inventory_balance WHERE sku_id = $1")
            .bind(sku_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(balance, (100, 2));
    env.cleanup().await;
}

#[tokio::test]
async fn cart_write_rate_limit_returns_429() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_product_id, sku_id) = setup_product(&env, 100, 50, None).await;
    let (token, _user_id) = mp_login_user(
        &env,
        &uniq("cart-rate-openid"),
        &format!(
            "139{}",
            98000000 + SEQ.fetch_add(1, Ordering::SeqCst) % 1999999
        ),
    )
    .await;
    // 30 次写操作成功（前 15 次加购 + 后 15 次改量）
    for _ in 0..15 {
        let (status, body) = cart_add(&env, &token, sku_id, json!(1)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let (_, cart) = cart_get(&env, &token).await;
    let qty = cart["items"][0]["qty"].as_i64().unwrap() as i32;
    assert_eq!(qty, 15);
    // 改量会累加数量，这里每次改为 1 再改回，均消耗额度
    let (status, body) = cart_update(&env, &token, sku_id, json!(1)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    for _ in 0..14 {
        let (status, body) = cart_update(&env, &token, sku_id, json!(1)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    // 第 31 次写操作 429
    let (status, body) = cart_update(&env, &token, sku_id, json!(1)).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert_eq!(body["code"], "CART_RATE_LIMITED");
    env.cleanup().await;
}

#[tokio::test]
async fn cart_migration_down_and_up_reversible() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let migrations_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("migrations");
    let down = std::fs::read_to_string(
        migrations_dir.join("20261227210000_cart_and_purchase_limit.down.sql"),
    )
    .unwrap();
    let up = std::fs::read_to_string(
        migrations_dir.join("20261227210000_cart_and_purchase_limit.up.sql"),
    )
    .unwrap();
    let mut conn = env.pool.acquire().await.unwrap();
    sqlx::raw_sql(&down).execute(&mut *conn).await.unwrap();
    for table in ["cart_item", "cart_merge_batch", "cart_clear_log"] {
        let reg: Option<String> =
            sqlx::query_scalar(&format!("SELECT to_regclass('{table}')::text"))
                .fetch_one(&mut *conn)
                .await
                .unwrap();
        assert!(reg.is_none(), "{table} should be dropped after down");
    }
    let column_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.columns \
         WHERE table_schema = current_schema() AND table_name = 'product' AND column_name = 'purchase_limit'",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(column_count, 0);

    sqlx::raw_sql(&up).execute(&mut *conn).await.unwrap();
    for table in ["cart_item", "cart_merge_batch", "cart_clear_log"] {
        let reg: Option<String> =
            sqlx::query_scalar(&format!("SELECT to_regclass('{table}')::text"))
                .fetch_one(&mut *conn)
                .await
                .unwrap();
        assert!(reg.is_some(), "{table} should exist after up");
    }
    let column_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.columns \
         WHERE table_schema = current_schema() AND table_name = 'product' AND column_name = 'purchase_limit'",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(column_count, 1);
    for index in [
        "uk_cart_user_sku",
        "idx_cart_user_updated",
        "uk_cart_merge_user_batch",
        "idx_cart_merge_user_created",
    ] {
        let reg: Option<String> =
            sqlx::query_scalar(&format!("SELECT to_regclass('{index}')::text"))
                .fetch_one(&mut *conn)
                .await
                .unwrap();
        assert!(reg.is_some(), "{index} should exist after up");
    }
    env.cleanup().await;
}
