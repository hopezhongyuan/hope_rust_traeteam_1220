//! 积分兑换商品绑定 SKU：后台绑定与检索、SKU 校验、重复约束、原子扣积分/扣库存、
//! 幂等与并发防超卖、legacy 存量兼容、上下架/缺货错误码与迁移可逆。

mod common;

use std::sync::atomic::{AtomicU64, Ordering};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::Router;
use common::*;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

const MKT_READ: &str = "marketing:read";
const MKT_CONFIG: &str = "marketing:config";
const UP_FILE: &str = "20261228180000_exchange_goods_sku_binding.up.sql";
const DOWN_FILE: &str = "20261228180000_exchange_goods_sku_binding.down.sql";

static SEQ: AtomicU64 = AtomicU64::new(0);

fn uniq(prefix: &str) -> String {
    format!("{prefix}{}", SEQ.fetch_add(1, Ordering::SeqCst))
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

const MKT_OPS: i64 = 970;

async fn create_goods(env: &TestEnv, body: Value) -> (StatusCode, Value) {
    mkt_req(
        env,
        Method::POST,
        "/admin/marketing/exchange-goods",
        MKT_CONFIG,
        Some(body),
    )
    .await
}

async fn exchange(env: &TestEnv, token: &str, goods_id: i64, key: &str) -> (StatusCode, Value) {
    mp_authed(
        env,
        Method::POST,
        "/api/points/exchanges",
        token,
        Some(json!({ "goods_id": goods_id, "idempotency_key": key })),
    )
    .await
}

struct SkuSeed {
    product_id: i64,
    sku_id: i64,
    spu_code: String,
    product_name: String,
}

#[allow(clippy::too_many_arguments)]
async fn seed_sku(
    env: &TestEnv,
    product_name: &str,
    spec_text: &str,
    product_status: &str,
    on_hand: i32,
    locked: i32,
    deleted: bool,
) -> SkuSeed {
    let tag = uniq("sku-");
    let spu_code = format!("SPU-{tag}");
    let sku_code = format!("CODE-{tag}");
    let deleted_at = if deleted {
        Some(chrono::Utc::now())
    } else {
        None
    };
    let product_id: i64 = sqlx::query_scalar(
        "INSERT INTO product (spu_code, name, status, price_min_cents, price_max_cents, sku_count, \
         created_by, updated_by, deleted_at) \
         VALUES ($1, $2, $3, 1000, 1000, 1, 1, 1, $4) RETURNING id",
    )
    .bind(&spu_code)
    .bind(product_name)
    .bind(product_status)
    .bind(deleted_at)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let sku_id: i64 = sqlx::query_scalar(
        "INSERT INTO sku (product_id, code, price_cents, spec_text, created_by, updated_by, deleted_at) \
         VALUES ($1, $2, 1000, $3, 1, 1, $4) RETURNING id",
    )
    .bind(product_id)
    .bind(&sku_code)
    .bind(spec_text)
    .bind(deleted_at)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO inventory_balance (sku_id, on_hand, locked, version) VALUES ($1, $2, $3, 0)",
    )
    .bind(sku_id)
    .bind(on_hand)
    .bind(locked)
    .execute(&env.pool)
    .await
    .unwrap();
    SkuSeed {
        product_id,
        sku_id,
        spu_code,
        product_name: product_name.to_string(),
    }
}

async fn set_points(env: &TestEnv, user_id: i64, balance: i32) {
    sqlx::query(
        "INSERT INTO point_account (user_id, balance, total_earned, total_spent) \
         VALUES ($1, $2, $2, 0) \
         ON CONFLICT (user_id) DO UPDATE SET balance = EXCLUDED.balance, \
         total_earned = EXCLUDED.balance, total_spent = 0",
    )
    .bind(user_id)
    .bind(balance)
    .execute(&env.pool)
    .await
    .unwrap();
}

async fn point_balance(env: &TestEnv, user_id: i64) -> i32 {
    sqlx::query_scalar::<_, i32>("SELECT balance FROM point_account WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&env.pool)
        .await
        .unwrap_or(0)
}

async fn balance_row(env: &TestEnv, sku_id: i64) -> (i32, i32) {
    sqlx::query_as("SELECT on_hand, locked FROM inventory_balance WHERE sku_id = $1")
        .bind(sku_id)
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

async fn seed_legacy_goods(
    env: &TestEnv,
    name: &str,
    kind: &str,
    points: i32,
    stock: i32,
    coupon_template_id: Option<i64>,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO exchange_goods (name, \"type\", points, stock, coupon_template_id, status) \
         VALUES ($1, $2, $3, $4, $5, 'enabled') RETURNING id",
    )
    .bind(name)
    .bind(kind)
    .bind(points)
    .bind(stock)
    .bind(coupon_template_id)
    .fetch_one(&env.pool)
    .await
    .unwrap()
}

fn spawn_exchange(
    router: Router,
    token: String,
    goods_id: i64,
    key: String,
) -> tokio::task::JoinHandle<(StatusCode, Value)> {
    tokio::spawn(async move {
        let req = Request::builder()
            .method(Method::POST)
            .uri("/api/points/exchanges")
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(Body::from(
                json!({ "goods_id": goods_id, "idempotency_key": key }).to_string(),
            ))
            .unwrap();
        let response = router.oneshot(req).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, body)
    })
}

fn spawn_create(
    router: Router,
    token: String,
    body: Value,
) -> tokio::task::JoinHandle<(StatusCode, Value)> {
    tokio::spawn(async move {
        let req = Request::builder()
            .method(Method::POST)
            .uri("/admin/marketing/exchange-goods")
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let response = router.oneshot(req).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, body)
    })
}

#[tokio::test]
async fn exchange_sku_search_and_binding_validation() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let tag = uniq("SearchKeyword");
    let name = format!("{tag}-帆布包");
    let main = seed_sku(&env, &name, "红色 / 大号", "on_sale", 8, 3, false).await;
    let zero = seed_sku(
        &env,
        &format!("{name}-零库存"),
        "蓝色",
        "on_sale",
        2,
        2,
        false,
    )
    .await;
    let deleted = seed_sku(&env, &format!("{name}-已删"), "绿色", "on_sale", 5, 0, true).await;
    let draft = seed_sku(&env, &format!("{tag}-草稿"), "默认", "draft", 10, 0, false).await;
    let off = seed_sku(
        &env,
        &format!("{tag}-下架"),
        "默认",
        "off_sale",
        10,
        0,
        false,
    )
    .await;

    let (status, products) = mkt_req(
        &env,
        Method::GET,
        &format!("/admin/marketing/exchange-goods/products?keyword={tag}&page=1&page_size=50"),
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{products}");
    let ids: Vec<i64> = products["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["product_id"].as_i64().unwrap())
        .collect();
    assert!(ids.contains(&main.product_id), "{products}");
    assert!(!ids.contains(&draft.product_id), "{products}");
    assert!(!ids.contains(&off.product_id), "{products}");
    let (status, by_spu) = mkt_req(
        &env,
        Method::GET,
        &format!(
            "/admin/marketing/exchange-goods/products?keyword={}",
            main.spu_code
        ),
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{by_spu}");
    assert_eq!(by_spu["total"], 1, "{by_spu}");
    assert_eq!(by_spu["items"][0]["product_id"], main.product_id);
    let (status, chinese) = mkt_req(
        &env,
        Method::GET,
        "/admin/marketing/exchange-goods/products?keyword=%E5%B8%86%E5%B8%83",
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{chinese}");
    assert!(chinese["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["product_id"] == main.product_id));
    let (status, percent) = mkt_req(
        &env,
        Method::GET,
        "/admin/marketing/exchange-goods/products?keyword=%25",
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{percent}");
    assert_eq!(percent["total"], 0, "LIKE 通配符 % 应按字面匹配：{percent}");

    let (status, skus) = mkt_req(
        &env,
        Method::GET,
        &format!(
            "/admin/marketing/exchange-goods/products/{}/skus",
            main.product_id
        ),
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{skus}");
    let sku_items = skus["items"].as_array().unwrap();
    assert_eq!(sku_items.len(), 1, "只列出可售 SKU：{skus}");
    assert_eq!(sku_items[0]["sku_id"], main.sku_id);
    assert_eq!(sku_items[0]["product_id"], main.product_id);
    assert_eq!(sku_items[0]["available_stock"], 5);

    // 同商品零库存 SKU 与已删 SKU 不出现在可售列表，也不可绑定。
    for hidden in [&zero, &deleted] {
        let (status, body) = mkt_req(
            &env,
            Method::GET,
            &format!(
                "/admin/marketing/exchange-goods/products/{}/skus",
                hidden.product_id
            ),
            MKT_READ,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["items"], json!([]), "{body}");
        let (create_status, create_body) = create_goods(
            &env,
            json!({ "type": "goods", "sku_id": hidden.sku_id, "points": 10 }),
        )
        .await;
        if hidden.sku_id == zero.sku_id {
            assert_eq!(create_status, StatusCode::CONFLICT, "{create_body}");
            assert_eq!(create_body["code"], "EXCHANGE_STOCK_INSUFFICIENT");
        } else {
            assert_eq!(create_status, StatusCode::NOT_FOUND, "{create_body}");
            assert_eq!(create_body["code"], "SKU_NOT_FOUND");
        }
    }

    let (status, denied) = mkt_req(
        &env,
        Method::GET,
        "/admin/marketing/exchange-goods/products?keyword=x",
        "",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");

    // 实物类新建必须绑定 SKU；禁止伪造 legacy 新建未绑定实物。
    for body in [
        json!({ "name": "未绑定", "type": "goods", "points": 10, "stock": 5 }),
        json!({ "name": "伪造存量", "type": "goods", "points": 10, "stock": 5, "legacy": true }),
    ] {
        let (status, body) = create_goods(&env, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["code"], "VALIDATION_ERROR", "{body}");
        assert_eq!(body["field"], "sku_id", "{body}");
    }

    // 券类不强制 sku_id，但仍强制 coupon_template_id（缺失报 coupon_template_id 而非 sku_id）。
    let (status, body) = create_goods(
        &env,
        json!({ "name": "券类缺模板", "type": "coupon", "points": 10 }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "VALIDATION_ERROR", "{body}");
    assert_eq!(body["field"], "coupon_template_id", "{body}");
    let (status, body) = create_goods(
        &env,
        json!({ "name": "券类模板不存在", "type": "coupon", "points": 10, "coupon_template_id": 999_999_999 }),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "COUPON_TEMPLATE_NOT_FOUND", "{body}");

    let (status, bad_points) = create_goods(
        &env,
        json!({ "type": "goods", "sku_id": main.sku_id, "points": 0 }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad_points}");
    assert_eq!(bad_points["field"], "points");

    let (status, missing) = create_goods(
        &env,
        json!({ "type": "goods", "sku_id": 999_999_999, "points": 10 }),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");
    assert_eq!(missing["code"], "SKU_NOT_FOUND");

    for (fixture, expected_code) in [
        (&draft, "PRODUCT_NOT_ON_SALE"),
        (&off, "PRODUCT_NOT_ON_SALE"),
    ] {
        let (status, body) = create_goods(
            &env,
            json!({ "type": "goods", "sku_id": fixture.sku_id, "points": 10 }),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["code"], expected_code, "{body}");
    }

    let (status, mismatch) = create_goods(
        &env,
        json!({
            "type": "goods", "product_id": zero.product_id, "sku_id": main.sku_id, "points": 10
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{mismatch}");
    assert_eq!(mismatch["code"], "SKU_PRODUCT_MISMATCH");

    // 名称省略时默认商品名 + 规格名；显式名称优先；product_id 可省略并由 SKU 推导。
    let (status, default_named) = create_goods(
        &env,
        json!({ "type": "goods", "sku_id": main.sku_id, "points": 120, "stock": 999 }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{default_named}");
    let default_name = default_named["name"].as_str().unwrap();
    assert!(default_name.contains(&main.product_name), "{default_named}");
    assert!(default_name.contains("红色 / 大号"), "{default_named}");
    assert_eq!(default_named["product_id"], main.product_id);
    assert_eq!(default_named["sku_id"], main.sku_id);
    assert_eq!(default_named["legacy"], false);
    assert_eq!(default_named["stock"], 5, "绑定项展示 SKU 实时可售库存");

    // 列表、C 端列表均返回绑定信息。
    let (status, admin_list) = mkt_req(
        &env,
        Method::GET,
        "/admin/marketing/exchange-goods?keyword=帆布",
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{admin_list}");
    assert!(admin_list["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == default_named["id"]
            && item["product_id"] == main.product_id
            && item["sku_id"] == main.sku_id
            && item["legacy"] == false));

    env.cleanup().await;
}

#[tokio::test]
async fn exchange_sku_duplicate_binding_concurrent_and_lifecycle() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = seed_sku(&env, "重复绑定测试品", "均码", "on_sale", 20, 0, false).await;
    let token = env
        .auth_token(MKT_OPS + 1, "marketing:config,marketing:read")
        .await;

    // 并发新建同 SKU：数据库部分唯一索引兜底，只允许一个启用项成功。
    let mut handles = Vec::new();
    for idx in 0..6 {
        handles.push(spawn_create(
            env.router.clone(),
            token.clone(),
            json!({
                "name": format!("并发绑定-{idx}"),
                "type": "goods",
                "product_id": fixture.product_id,
                "sku_id": fixture.sku_id,
                "points": 50
            }),
        ));
    }
    let mut created = Vec::new();
    for handle in handles {
        let (status, body) = handle.await.unwrap();
        if status == StatusCode::OK {
            created.push(body);
        } else {
            assert_eq!(status, StatusCode::CONFLICT, "{body}");
            assert_eq!(body["code"], "EXCHANGE_SKU_DUPLICATE", "{body}");
        }
    }
    assert_eq!(created.len(), 1, "并发只能创建一个有效绑定");
    let first_id = created[0]["id"].as_i64().unwrap();

    // 已有启用绑定时，停用项启用也受唯一约束保护。
    let second_id = seed_disabled_bound_goods(&env, &fixture, "停用重复项").await;
    let (status, conflict) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/exchange-goods/{second_id}"),
        MKT_CONFIG,
        Some(json!({ "status": "enabled" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{conflict}");
    assert_eq!(conflict["code"], "EXCHANGE_SKU_DUPLICATE");

    // 原绑定停用后不再占用“有效”名额，可重新建立启用绑定。
    let (status, disabled) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/exchange-goods/{first_id}"),
        MKT_CONFIG,
        Some(json!({ "status": "disabled" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{disabled}");
    assert_eq!(disabled["status"], "disabled");

    let (status, rebound) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/exchange-goods/{second_id}"),
        MKT_CONFIG,
        Some(json!({ "status": "enabled" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rebound}");
    assert_eq!(rebound["legacy"], false);
    assert_eq!(rebound["sku_id"], fixture.sku_id);

    // 显式自定义名称可修改，积分 <= 0 拒绝。
    let (status, renamed) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/exchange-goods/{second_id}"),
        MKT_CONFIG,
        Some(json!({ "name": "自定义积分礼", "points": 88 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{renamed}");
    assert_eq!(renamed["name"], "自定义积分礼");
    assert_eq!(renamed["points"], 88);
    assert_eq!(renamed["product_id"], fixture.product_id);

    let (status, bad_points) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/exchange-goods/{second_id}"),
        MKT_CONFIG,
        Some(json!({ "points": -1 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad_points}");
    assert_eq!(bad_points["field"], "points");

    env.cleanup().await;
}

async fn seed_disabled_bound_goods(env: &TestEnv, fixture: &SkuSeed, name: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO exchange_goods \
         (name, \"type\", points, stock, product_id, sku_id, status) \
         VALUES ($1, 'goods', 50, 0, $2, $3, 'disabled') RETURNING id",
    )
    .bind(name)
    .bind(fixture.product_id)
    .bind(fixture.sku_id)
    .fetch_one(&env.pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn exchange_sku_atomic_deduction_traceability_and_idempotency() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    // on_hand=3、locked=1 => 可售 2；传 stock=999 也不得以兑换商品自管库存为准。
    let fixture = seed_sku(&env, "可溯源兑换品", "黑色 / XL", "on_sale", 3, 1, false).await;
    let item = create_goods(
        &env,
        json!({
            "name": "自定义兑换名称",
            "type": "goods",
            "product_id": fixture.product_id,
            "sku_id": fixture.sku_id,
            "points": 30,
            "stock": 999
        }),
    )
    .await;
    assert_eq!(item.0, StatusCode::OK, "{}", item.1);
    let goods_id = item.1["id"].as_i64().unwrap();

    let (token, user_id) = mp_login_user(&env, "sku-atomic-a", "13900008101").await;
    set_points(&env, user_id, 100).await;
    let key = uniq("SKU-IDEM-");
    let (status, result) = exchange(&env, &token, goods_id, &key).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["points_spent"], 30);
    assert_eq!(result["points_balance"], 70);
    assert_eq!(point_balance(&env, user_id).await, 70);
    assert_eq!(balance_row(&env, fixture.sku_id).await, (2, 1));

    let order = &result["order"];
    assert_eq!(order["product_id"], fixture.product_id);
    assert_eq!(order["sku_id"], fixture.sku_id);
    assert_eq!(order["legacy"], false);
    assert_eq!(order["goods_name"], "自定义兑换名称");
    assert_eq!(order["status"], "completed");
    let exchange_no = order["exchange_no"].as_str().unwrap().to_string();

    // 重放同幂等键：返回同一记录且不重复扣积分、库存或写流水。
    for _ in 0..3 {
        let (replay_status, replay) = exchange(&env, &token, goods_id, &key).await;
        assert_eq!(replay_status, StatusCode::OK, "{replay}");
        assert_eq!(replay["order"]["id"], order["id"]);
        assert_eq!(replay["order"]["exchange_no"], exchange_no);
    }
    assert_eq!(point_balance(&env, user_id).await, 70);
    assert_eq!(balance_row(&env, fixture.sku_id).await, (2, 1));

    let point_ledgers: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM point_ledger WHERE user_id = $1 AND biz_type = 'exchange' AND biz_id = $2",
    )
    .bind(user_id)
    .bind(&exchange_no)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let stock_ledgers: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_ledger WHERE sku_id = $1 AND doc_no = $2 AND change_qty = -1",
    )
    .bind(fixture.sku_id)
    .bind(&exchange_no)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!((point_ledgers, stock_ledgers), (1, 1));

    // 同幂等键改投其他商品拒绝，不静默返回错误商品结果也不重复扣减。
    let other_fixture = seed_sku(&env, "另一兑换品", "小号", "on_sale", 5, 0, false).await;
    let other = create_goods(
        &env,
        json!({ "type": "goods", "sku_id": other_fixture.sku_id, "points": 20 }),
    )
    .await;
    assert_eq!(other.0, StatusCode::OK, "{}", other.1);
    let (conflict_status, conflict) =
        exchange(&env, &token, other.1["id"].as_i64().unwrap(), &key).await;
    assert_eq!(conflict_status, StatusCode::CONFLICT, "{conflict}");
    assert_eq!(conflict["code"], "IDEMPOTENCY_CONFLICT");
    assert_eq!(point_balance(&env, user_id).await, 70);
    assert_eq!(balance_row(&env, other_fixture.sku_id).await, (5, 0));

    // 后台与用户侧兑换记录均可追溯 product_id / sku_id。
    let (status, admin_exchanges) = mkt_req(
        &env,
        Method::GET,
        &format!("/admin/marketing/exchanges?goods_id={goods_id}"),
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{admin_exchanges}");
    assert_eq!(admin_exchanges["total"], 1);
    assert_eq!(admin_exchanges["items"][0]["sku_id"], fixture.sku_id);
    let (status, detail) = mp_authed(
        &env,
        Method::GET,
        &format!("/api/points/exchanges/{exchange_no}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["product_id"], fixture.product_id);
    assert_eq!(detail["sku_id"], fixture.sku_id);

    // C 端列表对绑定项返回 SKU 可售库存与绑定字段。
    let (status, mall) = mp_authed(&env, Method::GET, "/api/points/goods", &token, None).await;
    assert_eq!(status, StatusCode::OK, "{mall}");
    let listed = mall["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == goods_id)
        .unwrap();
    assert_eq!(listed["sku_id"], fixture.sku_id);
    assert_eq!(listed["stock"], 1);
    assert_eq!(listed["exchangeable"], true);

    env.cleanup().await;
}

#[tokio::test]
async fn exchange_sku_concurrent_no_oversell_and_concurrent_replay() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    // 可售 3（on_hand 5 - locked 2），12 个不同用户并发兑换 12 件：至多 3 人成功。
    let fixture = seed_sku(&env, "并发防超卖品", "标准", "on_sale", 5, 2, false).await;
    let item = create_goods(
        &env,
        json!({ "type": "goods", "sku_id": fixture.sku_id, "points": 50 }),
    )
    .await;
    assert_eq!(item.0, StatusCode::OK, "{}", item.1);
    let goods_id = item.1["id"].as_i64().unwrap();

    let mut users = Vec::new();
    for idx in 0..12 {
        let phone = format!("1380001{:04}", idx);
        let (token, user_id) = mp_login_user(&env, &uniq("conc-sku"), &phone).await;
        set_points(&env, user_id, 1_000).await;
        users.push((token, user_id));
    }
    let mut handles = Vec::new();
    for (idx, (token, _)) in users.iter().enumerate() {
        handles.push(spawn_exchange(
            env.router.clone(),
            token.clone(),
            goods_id,
            format!("conc-stock-{goods_id}-{idx}"),
        ));
    }
    let mut ok_count = 0;
    let mut stock_fail_count = 0;
    for handle in handles {
        let (status, body) = handle.await.unwrap();
        if status == StatusCode::OK {
            ok_count += 1;
        } else {
            assert_eq!(status, StatusCode::CONFLICT, "{body}");
            assert_eq!(body["code"], "EXCHANGE_STOCK_INSUFFICIENT", "{body}");
            stock_fail_count += 1;
        }
    }
    assert_eq!((ok_count, stock_fail_count), (3, 9));
    assert_eq!(
        balance_row(&env, fixture.sku_id).await,
        (2, 2),
        "只扣可售库存，锁定量不变"
    );
    let mut total_balance = 0;
    for (_, user_id) in &users {
        total_balance += point_balance(&env, *user_id).await;
    }
    assert_eq!(total_balance, 12 * 1_000 - 3 * 50);
    let completed_orders: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM exchange_order WHERE goods_id = $1 AND status = 'completed'",
    )
    .bind(goods_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(completed_orders, 3);

    // 同一用户同一幂等键 10 路并发重放：全部返回同一单，只扣一次。
    let replay_sku = seed_sku(&env, "并发幂等品", "均码", "on_sale", 10, 0, false).await;
    let replay_item = create_goods(
        &env,
        json!({ "type": "goods", "sku_id": replay_sku.sku_id, "points": 40 }),
    )
    .await;
    assert_eq!(replay_item.0, StatusCode::OK, "{}", replay_item.1);
    let replay_goods_id = replay_item.1["id"].as_i64().unwrap();
    let (token, user_id) = mp_login_user(&env, "sku-conc-idem", "13900008202").await;
    set_points(&env, user_id, 500).await;
    let idem_key = uniq("SAME-KEY-");
    let mut replay_handles = Vec::new();
    for _ in 0..10 {
        replay_handles.push(spawn_exchange(
            env.router.clone(),
            token.clone(),
            replay_goods_id,
            idem_key.clone(),
        ));
    }
    let mut first_order_id = None;
    for handle in replay_handles {
        let (status, body) = handle.await.unwrap();
        assert_eq!(status, StatusCode::OK, "{body}");
        let id = body["order"]["id"].as_i64().unwrap();
        if let Some(expected) = first_order_id {
            assert_eq!(id, expected);
        } else {
            first_order_id = Some(id);
        }
    }
    assert_eq!(point_balance(&env, user_id).await, 460);
    assert_eq!(balance_row(&env, replay_sku.sku_id).await, (9, 0));
    let user_orders: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM exchange_order WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(user_orders, 1);

    env.cleanup().await;
}

#[tokio::test]
async fn exchange_sku_failure_codes_and_transaction_rollback() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    // 积分不足：先扣库存再扣积分的设计也必须整单回滚库存。
    let low_points_sku = seed_sku(&env, "积分不足绑定品", "M", "on_sale", 4, 0, false).await;
    let low_points_item = create_goods(
        &env,
        json!({ "type": "goods", "sku_id": low_points_sku.sku_id, "points": 200 }),
    )
    .await;
    assert_eq!(low_points_item.0, StatusCode::OK, "{}", low_points_item.1);
    let low_points_goods_id = low_points_item.1["id"].as_i64().unwrap();
    let (token, user_id) = mp_login_user(&env, "sku-err-user", "13900008303").await;
    set_points(&env, user_id, 50).await;

    let (status, insufficient) =
        exchange(&env, &token, low_points_goods_id, &uniq("LOW-POINTS-")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{insufficient}");
    assert_eq!(insufficient["code"], "POINTS_INSUFFICIENT");
    assert_eq!(point_balance(&env, user_id).await, 50);
    assert_eq!(balance_row(&env, low_points_sku.sku_id).await, (4, 0));

    // 商品/SKU 下架：绑定商品停用、SPU 下架、SKU 软删均明确返回下架不可用且不扣任何资产。
    set_points(&env, user_id, 1_000).await;
    let off_shelf_sku = seed_sku(&env, "会下架的绑定品", "L", "on_sale", 5, 0, false).await;
    let off_item = create_goods(
        &env,
        json!({ "type": "goods", "sku_id": off_shelf_sku.sku_id, "points": 100 }),
    )
    .await;
    assert_eq!(off_item.0, StatusCode::OK, "{}", off_item.1);
    let off_goods_id = off_item.1["id"].as_i64().unwrap();

    sqlx::query("UPDATE product SET status = 'off_sale' WHERE id = $1")
        .bind(off_shelf_sku.product_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, off_shelf) = exchange(&env, &token, off_goods_id, &uniq("OFF-SPU-")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{off_shelf}");
    assert_eq!(off_shelf["code"], "EXCHANGE_GOODS_UNAVAILABLE");
    assert_eq!(balance_row(&env, off_shelf_sku.sku_id).await, (5, 0));

    sqlx::query("UPDATE product SET status = 'on_sale' WHERE id = $1")
        .bind(off_shelf_sku.product_id)
        .execute(&env.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE sku SET deleted_at = now() WHERE id = $1")
        .bind(off_shelf_sku.sku_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, deleted_sku) = exchange(&env, &token, off_goods_id, &uniq("DEL-SKU-")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{deleted_sku}");
    assert_eq!(deleted_sku["code"], "EXCHANGE_GOODS_UNAVAILABLE");

    let (status, _) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/exchange-goods/{low_points_goods_id}"),
        MKT_CONFIG,
        Some(json!({ "status": "disabled" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, disabled_goods) =
        exchange(&env, &token, low_points_goods_id, &uniq("DISABLED-GOODS-")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{disabled_goods}");
    assert_eq!(disabled_goods["code"], "EXCHANGE_GOODS_UNAVAILABLE");

    // 创建后全部被普通订单锁定（on_hand=3, locked=3）→ 可售库存 0 → 库存不足，积分不动。
    let locked_sku = seed_sku(&env, "后被锁库存品", "S", "on_sale", 3, 0, false).await;
    let locked_item = create_goods(
        &env,
        json!({ "type": "goods", "sku_id": locked_sku.sku_id, "points": 100 }),
    )
    .await;
    assert_eq!(locked_item.0, StatusCode::OK, "{}", locked_item.1);
    sqlx::query("UPDATE inventory_balance SET locked = on_hand WHERE sku_id = $1")
        .bind(locked_sku.sku_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, no_stock) = exchange(
        &env,
        &token,
        locked_item.1["id"].as_i64().unwrap(),
        &uniq("NO-STOCK-"),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{no_stock}");
    assert_eq!(no_stock["code"], "EXCHANGE_STOCK_INSUFFICIENT");
    assert_eq!(point_balance(&env, user_id).await, 1_000);
    assert_eq!(balance_row(&env, locked_sku.sku_id).await, (3, 3));

    let user_orders: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM exchange_order WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    let exchange_ledgers: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM point_ledger WHERE user_id = $1 AND biz_type = 'exchange'",
    )
    .bind(user_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        (user_orders, exchange_ledgers),
        (0, 0),
        "所有失败均不落单/流水"
    );

    env.cleanup().await;
}

#[tokio::test]
async fn exchange_legacy_unbound_keeps_original_behavior_and_marked_legacy() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let legacy_id = seed_legacy_goods(&env, "历史自管帆布袋", "goods", 40, 2, None).await;

    let (status, admin_list) = mkt_req(
        &env,
        Method::GET,
        "/admin/marketing/exchange-goods?keyword=历史自管",
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{admin_list}");
    let legacy_item = &admin_list["items"][0];
    assert_eq!(legacy_item["id"], legacy_id);
    assert_eq!(legacy_item["legacy"], true);
    assert_eq!(legacy_item["product_id"], Value::Null);
    assert_eq!(legacy_item["sku_id"], Value::Null);

    let (token, user_id) = mp_login_user(&env, "legacy-user", "13900008404").await;
    set_points(&env, user_id, 100).await;
    let (status, mall) = mp_authed(&env, Method::GET, "/api/points/goods", &token, None).await;
    assert_eq!(status, StatusCode::OK, "{mall}");
    assert_eq!(mall["items"][0]["legacy"], true);

    for expected_stock in [1, 0] {
        let (status, body) = exchange(&env, &token, legacy_id, &uniq("LEGACY-")).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["points_balance"], 100 - (2 - expected_stock) * 40);
        assert_eq!(body["order"]["legacy"], true);
        assert_eq!(body["order"]["sku_id"], Value::Null);
        let stock: i32 = sqlx::query_scalar("SELECT stock FROM exchange_goods WHERE id = $1")
            .bind(legacy_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
        assert_eq!(stock, expected_stock);
    }

    // legacy 自管库存耗尽：沿用 EXCHANGE_STOCK_INSUFFICIENT。
    let (status, sold_out) = exchange(&env, &token, legacy_id, &uniq("LEGACY-")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{sold_out}");
    assert_eq!(sold_out["code"], "EXCHANGE_STOCK_INSUFFICIENT");
    assert_eq!(point_balance(&env, user_id).await, 20);

    // legacy 行仍可后台改名称/库存/上下架；但不能改出新的未绑定行或转成其他 SKU 后不校验。
    let (status, updated) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/exchange-goods/{legacy_id}"),
        MKT_CONFIG,
        Some(json!({ "stock": 3, "status": "disabled", "name": "存量改名" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["legacy"], true);
    assert_eq!(updated["stock"], 3);

    let (status, unavailable) = exchange(&env, &token, legacy_id, &uniq("LEGACY-OFF-")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{unavailable}");
    assert_eq!(unavailable["code"], "EXCHANGE_GOODS_UNAVAILABLE");

    env.cleanup().await;
}

#[tokio::test]
async fn exchange_legacy_coupon_still_issues_coupon_without_sku() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let template_id: i64 = sqlx::query_scalar(
        "INSERT INTO coupon_template \
         (name, \"type\", amount, threshold, valid_type, valid_days, total_qty, per_user_limit) \
         VALUES ('存量兑换券', 'no_threshold', 500, 0, 'relative', 7, 10, 5) RETURNING id",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let legacy_coupon_id =
        seed_legacy_goods(&env, "存量 5 元券", "coupon", 60, 3, Some(template_id)).await;
    let (token, user_id) = mp_login_user(&env, "legacy-coupon", "13900008505").await;
    set_points(&env, user_id, 100).await;

    let (status, body) = exchange(&env, &token, legacy_coupon_id, &uniq("LEGACY-CPN-")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["order"]["legacy"], true);
    assert_eq!(body["order"]["sku_id"], Value::Null);
    assert_eq!(body["order"]["coupon"]["template_id"], template_id);
    assert_eq!(body["points_balance"], 40);

    // 未绑定券类库存占用改为按券模板计算：issued_qty +1，券模板可发余量 10→9，
    // exchange_goods.stock 自管列不再作为券类库存计数器（保留原列值便于回退）。
    let (issued, compat_stock): (i32, i32) = sqlx::query_as(
        "SELECT (SELECT issued_qty FROM coupon_template WHERE id = $2), g.stock \
         FROM exchange_goods g WHERE g.id = $1",
    )
    .bind(legacy_coupon_id)
    .bind(template_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!((issued, compat_stock), (1, 3));

    let listed = find_admin_goods(&env, legacy_coupon_id).await;
    assert_eq!(listed["stock"], 9, "库存展示券模板剩余可发量：{listed}");
    assert_eq!(listed["exchangeable"], true, "{listed}");
    assert_eq!(listed["sku_available_stock"], Value::Null);

    env.cleanup().await;
}

#[tokio::test]
async fn exchange_sku_migration_reversible_and_preserves_existing_unbound_rows() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let schema = format!("mig_exchange_sku_{}", uniq(""));
    let migrations_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("migrations");
    let mut files: Vec<_> = std::fs::read_dir(&migrations_dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .map(|name| name.ends_with(".up.sql") && name != UP_FILE)
                .unwrap_or(false)
        })
        .collect();
    files.sort();

    let mut conn = env.pool.acquire().await.unwrap();
    sqlx::query(&format!("CREATE SCHEMA \"{schema}\""))
        .execute(&mut *conn)
        .await
        .unwrap();
    sqlx::query(&format!("SET search_path TO \"{schema}\""))
        .execute(&mut *conn)
        .await
        .unwrap();
    for file in files {
        let sql = std::fs::read_to_string(&file).unwrap();
        sqlx::raw_sql(&sql).execute(&mut *conn).await.unwrap();
    }

    // 模拟迁移前已经存在的未绑定兑换商品（goods 与 coupon 各一）。
    sqlx::query(
        "INSERT INTO exchange_goods (name, \"type\", points, stock, status) \
         VALUES ('迁移前实物', 'goods', 15, 7, 'enabled')",
    )
    .execute(&mut *conn)
    .await
    .unwrap();

    let up_sql = std::fs::read_to_string(migrations_dir.join(UP_FILE)).unwrap();
    let down_sql = std::fs::read_to_string(migrations_dir.join(DOWN_FILE)).unwrap();
    sqlx::raw_sql(&up_sql).execute(&mut *conn).await.unwrap();

    let legacy_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM exchange_goods WHERE sku_id IS NULL AND product_id IS NULL \
         AND name = '迁移前实物' AND stock = 7 AND points = 15",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(legacy_count, 1, "迁移不得回填猜测或破坏存量未绑定行");

    // 数据库层兜底：同一 SKU 只能有一个 enabled 绑定；disabled 不占用。
    for status in ["enabled", "disabled"] {
        sqlx::query(
            "INSERT INTO exchange_goods (name, \"type\", points, stock, product_id, sku_id, status) \
             VALUES ('直插测试', 'goods', 10, 1, 99, $1, $2)",
        )
        .bind(88_801_i64)
        .bind(status)
        .execute(&mut *conn)
        .await
        .unwrap();
    }
    let dup = sqlx::query(
        "INSERT INTO exchange_goods (name, \"type\", points, stock, product_id, sku_id, status) \
         VALUES ('直插重复', 'goods', 10, 1, 99, 88801, 'enabled')",
    )
    .execute(&mut *conn)
    .await;
    let dup_err = dup.expect_err("第二个启用绑定必须触发部分唯一索引");
    assert_eq!(
        dup_err
            .as_database_error()
            .and_then(|err| err.code())
            .as_deref(),
        Some("23505")
    );

    // down：列/约束/索引清理，原表与存量行保留；再 up：结构与 legacy 行恢复可用。
    sqlx::raw_sql(&down_sql).execute(&mut *conn).await.unwrap();
    let sku_columns_after_down: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.columns \
         WHERE table_schema = $1 AND ((table_name = 'exchange_goods' AND column_name IN ('product_id', 'sku_id')) \
            OR (table_name = 'exchange_order' AND column_name IN ('product_id', 'sku_id')))",
    )
    .bind(&schema)
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(sku_columns_after_down, 0);
    let stock_after_down: i32 =
        sqlx::query_scalar("SELECT stock FROM exchange_goods WHERE name = '迁移前实物'")
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    assert_eq!(stock_after_down, 7);

    sqlx::raw_sql(&up_sql).execute(&mut *conn).await.unwrap();
    let sku_columns_after_reup: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.columns \
         WHERE table_schema = $1 AND is_nullable = 'YES' \
           AND ((table_name = 'exchange_goods' AND column_name IN ('product_id', 'sku_id')) \
             OR (table_name = 'exchange_order' AND column_name IN ('product_id', 'sku_id')))",
    )
    .bind(&schema)
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(sku_columns_after_reup, 4);

    sqlx::query(&format!("SET search_path TO \"{}\"", env.schema))
        .execute(&mut *conn)
        .await
        .unwrap();
    drop(conn);
    sqlx::query(&format!("DROP SCHEMA \"{schema}\" CASCADE"))
        .execute(&env.pool)
        .await
        .unwrap();
    env.cleanup().await;
}

#[tokio::test]
async fn exchange_sku_update_disable_unavailable_and_legacy_rebind() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = seed_sku(&env, "可停用运营绑定品", "均码", "on_sale", 2, 0, false).await;
    let (status, created) = create_goods(
        &env,
        json!({ "type": "goods", "sku_id": fixture.sku_id, "points": 50 }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let goods_id = created["id"].as_i64().unwrap();

    // 商品下架且 SKU 可售为 0 后，后台带完整表单停用必须成功；保持启用仅改非绑定字段也可保存。
    sqlx::query("UPDATE product SET status = 'off_sale' WHERE id = $1")
        .bind(fixture.product_id)
        .execute(&env.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE inventory_balance SET locked = on_hand WHERE sku_id = $1")
        .bind(fixture.sku_id)
        .execute(&env.pool)
        .await
        .unwrap();

    let (status, renamed) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/exchange-goods/{goods_id}"),
        MKT_CONFIG,
        Some(json!({
            "product_id": fixture.product_id,
            "sku_id": fixture.sku_id,
            "name": "缺货商品改名",
            "points": 60,
            "status": "enabled"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{renamed}");
    assert_eq!(renamed["name"], "缺货商品改名");

    let (status, disabled) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/exchange-goods/{goods_id}"),
        MKT_CONFIG,
        Some(json!({
            "product_id": fixture.product_id,
            "sku_id": fixture.sku_id,
            "status": "disabled"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{disabled}");
    assert_eq!(disabled["status"], "disabled");

    // 重新启用必须重新满足 SKU 上架且可售库存 > 0。
    let (status, cannot_enable) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/exchange-goods/{goods_id}"),
        MKT_CONFIG,
        Some(json!({ "status": "enabled" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{cannot_enable}");
    assert_eq!(cannot_enable["code"], "PRODUCT_NOT_ON_SALE");

    sqlx::query("UPDATE product SET status = 'on_sale' WHERE id = $1")
        .bind(fixture.product_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, zero_stock) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/exchange-goods/{goods_id}"),
        MKT_CONFIG,
        Some(json!({ "status": "enabled" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{zero_stock}");
    assert_eq!(zero_stock["code"], "EXCHANGE_STOCK_INSUFFICIENT");

    sqlx::query("UPDATE inventory_balance SET locked = 0 WHERE sku_id = $1")
        .bind(fixture.sku_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, enabled) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/exchange-goods/{goods_id}"),
        MKT_CONFIG,
        Some(json!({ "status": "enabled" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{enabled}");
    assert_eq!(enabled["status"], "enabled");
    assert_eq!(enabled["legacy"], false);

    // 存量 legacy 也可经显式合法 sku_id 升级为绑定项。
    let legacy_id = seed_legacy_goods(&env, "待迁移存量", "goods", 30, 4, None).await;
    let (status, rebound) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/exchange-goods/{legacy_id}"),
        MKT_CONFIG,
        Some(json!({ "product_id": fixture.product_id, "sku_id": fixture.sku_id })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "同 SKU 已有启用项时不能重复绑定：{rebound}"
    );
    assert_eq!(rebound["code"], "EXCHANGE_SKU_DUPLICATE");

    sqlx::query("UPDATE exchange_goods SET status = 'disabled' WHERE id = $1")
        .bind(goods_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, rebound) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/exchange-goods/{legacy_id}"),
        MKT_CONFIG,
        Some(json!({ "product_id": fixture.product_id, "sku_id": fixture.sku_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rebound}");
    assert_eq!(rebound["legacy"], false);
    assert_eq!(rebound["product_id"], fixture.product_id);
    assert_eq!(rebound["sku_id"], fixture.sku_id);

    env.cleanup().await;
}

async fn seed_coupon_template(
    env: &TestEnv,
    name: &str,
    total_qty: i32,
    per_user_limit: i32,
    valid_type: &str,
) -> i64 {
    let (valid_from, valid_to, valid_days) = if valid_type == "fixed" {
        (
            Some(
                chrono::DateTime::parse_from_rfc3339("2026-12-01T00:00:00Z")
                    .unwrap()
                    .with_timezone(&chrono::Utc),
            ),
            Some(
                chrono::DateTime::parse_from_rfc3339("2026-12-31T15:59:59Z")
                    .unwrap()
                    .with_timezone(&chrono::Utc),
            ),
            None,
        )
    } else {
        (None, None, Some(7))
    };
    sqlx::query_scalar(
        "INSERT INTO coupon_template \
         (name, \"type\", amount, threshold, valid_type, valid_from, valid_to, valid_days, \
          total_qty, per_user_limit, status) \
         VALUES ($1, 'no_threshold', 500, 0, $2, $3, $4, $5, $6, $7, 'enabled') RETURNING id",
    )
    .bind(name)
    .bind(valid_type)
    .bind(valid_from)
    .bind(valid_to)
    .bind(valid_days)
    .bind(total_qty)
    .bind(per_user_limit)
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

async fn find_admin_goods(env: &TestEnv, id: i64) -> Value {
    let (status, list) = mkt_req(
        env,
        Method::GET,
        "/admin/marketing/exchange-goods?page=1&page_size=100",
        MKT_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == id)
        .unwrap_or_else(|| panic!("goods {id} not found in {list}"))
        .clone()
}

#[tokio::test]
async fn exchange_coupon_without_sku_create_and_edit_by_template() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let tpl = seed_coupon_template(&env, "无门槛5元券模板", 20, 5, "relative").await;
    // 预置已发 4 张：可兑换量应直接取模板余量 20-4=16，而非入参 stock。
    sqlx::query("UPDATE coupon_template SET issued_qty = 4 WHERE id = $1")
        .bind(tpl)
        .execute(&env.pool)
        .await
        .unwrap();

    let (status, created) = create_goods(
        &env,
        json!({
            "type": "coupon",
            "points": 30,
            "stock": 999,
            "coupon_template_id": tpl,
            "sku_id": null
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let goods_id = created["id"].as_i64().unwrap();
    assert_eq!(created["type"], "coupon", "{created}");
    assert_eq!(
        created["name"], "无门槛5元券模板",
        "券类名留空默认取券模板名：{created}"
    );
    assert_eq!(created["points"], 30);
    assert_eq!(created["stock"], 16, "券类可兑换量取模板剩余：{created}");
    assert_eq!(created["sku_id"], Value::Null);
    assert_eq!(created["product_id"], Value::Null);
    assert_eq!(created["sku_available_stock"], Value::Null);
    assert_eq!(created["coupon_template_id"], tpl);
    assert_eq!(created["exchangeable"], true);

    // 列表与 C 端积分商城均展示模板余量 16。
    let listed = find_admin_goods(&env, goods_id).await;
    assert_eq!(listed["stock"], 16, "{listed}");
    assert_eq!(listed["exchangeable"], true);
    let (token, _user_id) = mp_login_user(&env, "cpn-nosku-create", "13900008601").await;
    let (status, mall) = mp_authed(
        &env,
        Method::GET,
        "/api/points/goods?type=coupon",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{mall}");
    let mall_item = mall["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == goods_id)
        .unwrap();
    assert_eq!(mall_item["stock"], 16, "{mall_item}");
    assert_eq!(mall_item["exchangeable"], true);

    // 编辑（改名、积分、启停、带完整表单不传 sku_id）均正常。
    let (status, disabled) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/exchange-goods/{goods_id}"),
        MKT_CONFIG,
        Some(json!({ "name": "改名券", "points": 40, "status": "disabled" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{disabled}");
    assert_eq!(disabled["status"], "disabled");
    assert_eq!(disabled["exchangeable"], false);
    assert_eq!(disabled["stock"], 16);

    let (status, full_edit) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/exchange-goods/{goods_id}"),
        MKT_CONFIG,
        Some(json!({ "name": "改名券", "points": 45, "stock": 777, "status": "enabled" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{full_edit}");
    assert_eq!(full_edit["status"], "enabled");
    assert_eq!(
        full_edit["stock"], 16,
        "未绑 SKU 券类库存始终以模板余量展示"
    );
    assert_eq!(full_edit["sku_id"], Value::Null);
    assert_eq!(full_edit["exchangeable"], true);

    // 仅传 product_id 而不传 sku_id 拒绝，不产生违反 ck_exchange_goods_sku_binding 的半绑定数据。
    let (status, orphan_product) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/exchange-goods/{goods_id}"),
        MKT_CONFIG,
        Some(json!({ "product_id": 12345 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{orphan_product}");
    assert_eq!(
        orphan_product["code"], "VALIDATION_ERROR",
        "{orphan_product}"
    );
    assert_eq!(orphan_product["field"], "sku_id", "{orphan_product}");

    // 券类无 sku_id 也可补绑到合法 SKU（升级为 SKU 绑定项）。
    let bind_sku = seed_sku(&env, "券类补绑专用实物", "均码", "on_sale", 5, 0, false).await;
    let (status, rebound) = mkt_req(
        &env,
        Method::PATCH,
        &format!("/admin/marketing/exchange-goods/{goods_id}"),
        MKT_CONFIG,
        Some(json!({ "sku_id": bind_sku.sku_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rebound}");
    assert_eq!(rebound["sku_id"], bind_sku.sku_id);
    assert_eq!(rebound["product_id"], bind_sku.product_id);
    assert_eq!(rebound["legacy"], false);

    env.cleanup().await;
}

#[tokio::test]
async fn exchange_coupon_without_sku_exchange_and_occupancy_traceability() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let unrelated_sku = seed_sku(&env, "无关实物库存", "S", "on_sale", 50, 0, false).await;
    let tpl = seed_coupon_template(&env, "积分专用10元券", 3, 10, "relative").await;

    let (status, created) = create_goods(
        &env,
        json!({
            "name": "积分换10元券",
            "type": "coupon",
            "points": 30,
            "stock": 999,
            "coupon_template_id": tpl
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let goods_id = created["id"].as_i64().unwrap();
    assert_eq!(created["stock"], 3);

    let (token, user_id) = mp_login_user(&env, "cpn-nosku-ex", "13900008611").await;
    set_points(&env, user_id, 100).await;
    let key = uniq("CPN-NOSKU-IDEM-");
    let (status, result) = exchange(&env, &token, goods_id, &key).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["points_spent"], 30);
    assert_eq!(result["points_balance"], 70);
    assert_eq!(result["order"]["goods_type"], "coupon");
    assert_eq!(result["order"]["sku_id"], Value::Null);
    assert_eq!(result["order"]["product_id"], Value::Null);
    assert_eq!(result["order"]["legacy"], true);
    assert_eq!(result["order"]["status"], "completed");
    assert_eq!(result["order"]["coupon"]["template_id"], tpl);
    let instance_id = result["order"]["coupon"]["instance_id"].as_i64().unwrap();
    assert!(instance_id > 0);
    let exchange_no = result["order"]["exchange_no"].as_str().unwrap().to_string();
    let order_id = result["order"]["id"].as_i64().unwrap();

    assert_eq!(template_issued(&env, tpl).await, 1, "占用券模板 issued_qty");
    assert_eq!(balance_row(&env, unrelated_sku.sku_id).await, (50, 0));
    let stock_ledgers: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM inventory_ledger WHERE doc_no = $1")
            .bind(&exchange_no)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(stock_ledgers, 0, "券类无 SKU 兑换不得写 SKU 出入库台账");
    let point_ledgers: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM point_ledger WHERE user_id = $1 AND biz_type = 'exchange' AND biz_id = $2",
    )
    .bind(user_id)
    .bind(&exchange_no)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(point_ledgers, 1);
    let grants: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM coupon_grant WHERE instance_id = $1 AND template_id = $2 AND channel = 'exchange'",
    )
    .bind(instance_id)
    .bind(tpl)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(grants, 1);

    // exchange_goods.stock 兼容列不被扣减，展示 stock 取模板余量 3-1=2。
    let compat_stock: i32 = sqlx::query_scalar("SELECT stock FROM exchange_goods WHERE id = $1")
        .bind(goods_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(compat_stock, 999);
    let listed = find_admin_goods(&env, goods_id).await;
    assert_eq!(listed["stock"], 2);
    assert_eq!(listed["exchangeable"], true);

    // 同幂等键重放不重复发券、不占模板额度、不扣积分。
    for _ in 0..3 {
        let (replay_status, replay) = exchange(&env, &token, goods_id, &key).await;
        assert_eq!(replay_status, StatusCode::OK, "{replay}");
        assert_eq!(replay["order"]["id"], order_id);
        assert_eq!(replay["points_balance"], 70);
    }
    assert_eq!(template_issued(&env, tpl).await, 1);
    assert_eq!(point_balance(&env, user_id).await, 70);
    let user_instances: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM coupon_instance WHERE template_id = $1 AND user_id = $2",
    )
    .bind(tpl)
    .bind(user_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(user_instances, 1);

    env.cleanup().await;
}

#[tokio::test]
async fn exchange_coupon_without_sku_stock_limits_and_rollback() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();

    // 1) 积分不足：券发放量、限领计数、券实例、兑换单全部回滚，展示库存不变。
    let tpl_low = seed_coupon_template(&env, "积分不足回滚券", 5, 5, "relative").await;
    let low_item = create_goods(
        &env,
        json!({ "type": "coupon", "name": "高分券", "points": 100, "coupon_template_id": tpl_low }),
    )
    .await;
    assert_eq!(low_item.0, StatusCode::OK, "{}", low_item.1);
    let low_goods_id = low_item.1["id"].as_i64().unwrap();
    let (token_c, user_c) = mp_login_user(&env, "cpn-low-pts", "13900008621").await;
    set_points(&env, user_c, 20).await;
    let (status, err) = exchange(&env, &token_c, low_goods_id, &uniq("CPN-LOW-")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{err}");
    assert_eq!(err["code"], "POINTS_INSUFFICIENT", "{err}");
    assert_eq!(
        template_issued(&env, tpl_low).await,
        0,
        "积分不足必须回滚 issued_qty"
    );
    assert_eq!(point_balance(&env, user_c).await, 20);
    let (instances_c, orders_c, claims_c): (i64, i64, i64) = sqlx::query_as(
        "SELECT \
            (SELECT COUNT(*) FROM coupon_instance WHERE template_id = $1 AND user_id = $2), \
            (SELECT COUNT(*) FROM exchange_order WHERE goods_id = $3), \
            (SELECT COUNT(*) FROM coupon_claim_counter WHERE template_id = $1 AND user_id = $2)",
    )
    .bind(tpl_low)
    .bind(user_c)
    .bind(low_goods_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!((instances_c, orders_c, claims_c), (0, 0, 0));
    assert_eq!(find_admin_goods(&env, low_goods_id).await["stock"], 5);

    // 2) 每人限领：第二次兑换触发 COUPON_LIMIT_EXCEEDED 且不回增已占用额度或重复扣分。
    let tpl_limit = seed_coupon_template(&env, "每人限领1张券", 10, 1, "relative").await;
    let limit_item = create_goods(
        &env,
        json!({ "type": "coupon", "name": "限领券", "points": 10, "coupon_template_id": tpl_limit }),
    )
    .await;
    assert_eq!(limit_item.0, StatusCode::OK);
    let limit_goods_id = limit_item.1["id"].as_i64().unwrap();
    let (token_d, user_d) = mp_login_user(&env, "cpn-limit-user", "13900008622").await;
    set_points(&env, user_d, 100).await;
    let (status, first) = exchange(&env, &token_d, limit_goods_id, &uniq("CPN-L1-")).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(find_admin_goods(&env, limit_goods_id).await["stock"], 9);
    let (status, second) = exchange(&env, &token_d, limit_goods_id, &uniq("CPN-L2-")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{second}");
    assert_eq!(second["code"], "COUPON_LIMIT_EXCEEDED", "{second}");
    assert_eq!(template_issued(&env, tpl_limit).await, 1);
    assert_eq!(point_balance(&env, user_d).await, 90);

    // 3) 多兑换项共享同一模板发放额度 + 模板发完报 COUPON_SOLD_OUT。
    let tpl_shared = seed_coupon_template(&env, "共享额度券", 1, 10, "relative").await;
    let item_a = create_goods(
        &env,
        json!({ "type": "coupon", "points": 10, "coupon_template_id": tpl_shared }),
    )
    .await;
    let item_b = create_goods(
        &env,
        json!({ "type": "coupon", "points": 10, "coupon_template_id": tpl_shared }),
    )
    .await;
    assert_eq!(item_a.0, StatusCode::OK, "{}", item_a.1);
    assert_eq!(item_b.0, StatusCode::OK, "{}", item_b.1);
    let id_a = item_a.1["id"].as_i64().unwrap();
    let id_b = item_b.1["id"].as_i64().unwrap();
    assert_eq!(find_admin_goods(&env, id_b).await["stock"], 1);
    let (token_e, user_e) = mp_login_user(&env, "cpn-share-e", "13900008623").await;
    set_points(&env, user_e, 100).await;
    let (status, ex_a) = exchange(&env, &token_e, id_a, &uniq("CPN-A-")).await;
    assert_eq!(status, StatusCode::OK, "{ex_a}");
    let after_a = find_admin_goods(&env, id_b).await;
    assert_eq!(
        after_a["stock"], 0,
        "同模板其他兑换项库存同步归零：{after_a}"
    );
    assert_eq!(after_a["exchangeable"], false);
    let (token_f, user_f) = mp_login_user(&env, "cpn-share-f", "13900008624").await;
    set_points(&env, user_f, 100).await;
    let (status, sold_out) = exchange(&env, &token_f, id_b, &uniq("CPN-B-")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{sold_out}");
    assert_eq!(sold_out["code"], "COUPON_SOLD_OUT", "{sold_out}");
    assert_eq!(point_balance(&env, user_f).await, 100);
    assert_eq!(template_issued(&env, tpl_shared).await, 1);

    // 4) 模板停用 / 模板过期 / 兑换商品停用均使 exchangeable=false 并在下单端拒绝且不扣分不占券额。
    let tpl_off = seed_coupon_template(&env, "可停用模板券", 10, 10, "relative").await;
    let off_item = create_goods(
        &env,
        json!({ "type": "coupon", "points": 10, "coupon_template_id": tpl_off }),
    )
    .await;
    let off_goods_id = off_item.1["id"].as_i64().unwrap();
    assert_eq!(
        find_admin_goods(&env, off_goods_id).await["exchangeable"],
        true
    );
    sqlx::query("UPDATE coupon_template SET status = 'disabled' WHERE id = $1")
        .bind(tpl_off)
        .execute(&env.pool)
        .await
        .unwrap();
    let off_view = find_admin_goods(&env, off_goods_id).await;
    assert_eq!(
        off_view["exchangeable"], false,
        "模板停用则不可兑换：{off_view}"
    );
    assert_eq!(off_view["stock"], 10);
    let (status, off_res) = exchange(&env, &token_f, off_goods_id, &uniq("CPN-OFF-")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{off_res}");
    assert_eq!(off_res["code"], "COUPON_TEMPLATE_UNAVAILABLE", "{off_res}");
    assert_eq!(template_issued(&env, tpl_off).await, 0);
    assert_eq!(point_balance(&env, user_f).await, 100);

    let tpl_exp = seed_coupon_template(&env, "已过期固定券", 10, 10, "fixed").await;
    sqlx::query(
        "UPDATE coupon_template SET valid_from = '2026-12-01T00:00:00Z', valid_to = '2026-12-18T00:00:00Z' WHERE id = $1",
    )
    .bind(tpl_exp)
    .execute(&env.pool)
    .await
    .unwrap();
    let exp_item = create_goods(
        &env,
        json!({ "type": "coupon", "points": 10, "coupon_template_id": tpl_exp }),
    )
    .await;
    assert_eq!(exp_item.0, StatusCode::OK, "{}", exp_item.1);
    let exp_goods_id = exp_item.1["id"].as_i64().unwrap();
    assert_eq!(
        find_admin_goods(&env, exp_goods_id).await["exchangeable"],
        false
    );
    let (status, exp_res) = exchange(&env, &token_f, exp_goods_id, &uniq("CPN-EXP-")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{exp_res}");
    assert_eq!(exp_res["code"], "COUPON_EXPIRED", "{exp_res}");
    assert_eq!(template_issued(&env, tpl_exp).await, 0);
    assert_eq!(point_balance(&env, user_f).await, 100);

    env.cleanup().await;
}

#[tokio::test]
async fn exchange_coupon_without_sku_concurrent_quota_no_oversell() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let tpl = seed_coupon_template(&env, "并发限量3张券", 3, 10, "relative").await;
    let item = create_goods(
        &env,
        json!({ "type": "coupon", "points": 20, "coupon_template_id": tpl }),
    )
    .await;
    assert_eq!(item.0, StatusCode::OK, "{}", item.1);
    let goods_id = item.1["id"].as_i64().unwrap();

    let mut users = Vec::new();
    for idx in 0..12 {
        let phone = format!("1380002{:04}", idx);
        let (token, user_id) = mp_login_user(&env, &uniq("conc-cpn-nosku"), &phone).await;
        set_points(&env, user_id, 100).await;
        users.push((token, user_id));
    }
    let mut handles = Vec::new();
    for (idx, (token, _)) in users.iter().enumerate() {
        handles.push(spawn_exchange(
            env.router.clone(),
            token.clone(),
            goods_id,
            format!("conc-cpn-nosku-{goods_id}-{idx}"),
        ));
    }
    let mut ok_count = 0;
    let mut sold_out_count = 0;
    for handle in handles {
        let (status, body) = handle.await.unwrap();
        if status == StatusCode::OK {
            ok_count += 1;
        } else {
            assert_eq!(status, StatusCode::CONFLICT, "{body}");
            assert_eq!(body["code"], "COUPON_SOLD_OUT", "{body}");
            sold_out_count += 1;
        }
    }
    assert_eq!((ok_count, sold_out_count), (3, 9));
    assert_eq!(template_issued(&env, tpl).await, 3);
    let instances: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM coupon_instance WHERE template_id = $1")
            .bind(tpl)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(instances, 3);
    let completed_orders: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM exchange_order WHERE goods_id = $1 AND status = 'completed'",
    )
    .bind(goods_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(completed_orders, 3);
    let mut total_balance = 0;
    for (_, user_id) in &users {
        total_balance += point_balance(&env, *user_id).await;
    }
    assert_eq!(total_balance, 12 * 100 - 3 * 20);
    let listed = find_admin_goods(&env, goods_id).await;
    assert_eq!(listed["stock"], 0);
    assert_eq!(listed["exchangeable"], false);

    env.cleanup().await;
}

#[tokio::test]
async fn exchange_goods_and_sku_bound_coupon_keep_sku_inventory_rules() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();

    // 实物商品仍强制绑定 SKU；绑定后仍按 SKU 可售库存扣减并写库存台账。
    let (status, no_sku) =
        create_goods(&env, json!({ "type": "goods", "points": 10, "stock": 5 })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{no_sku}");
    assert_eq!(no_sku["field"], "sku_id");

    let goods_sku = seed_sku(&env, "实物未受影响商品", "M", "on_sale", 5, 2, false).await;
    let goods_item = create_goods(
        &env,
        json!({ "type": "goods", "sku_id": goods_sku.sku_id, "points": 40, "stock": 999 }),
    )
    .await;
    assert_eq!(goods_item.0, StatusCode::OK, "{}", goods_item.1);
    assert_eq!(goods_item.1["stock"], 3);
    assert_eq!(goods_item.1["sku_available_stock"], 3);
    assert_eq!(goods_item.1["legacy"], false);
    let goods_id = goods_item.1["id"].as_i64().unwrap();

    let (token, user_id) = mp_login_user(&env, "goods-reg-user", "13900008631").await;
    set_points(&env, user_id, 200).await;
    let (status, res) = exchange(&env, &token, goods_id, &uniq("GOODS-REG-")).await;
    assert_eq!(status, StatusCode::OK, "{res}");
    assert_eq!(
        balance_row(&env, goods_sku.sku_id).await,
        (4, 2),
        "实物仍扣 on_hand、不动 locked"
    );
    assert_eq!(find_admin_goods(&env, goods_id).await["stock"], 2);
    let goods_order_no = res["order"]["exchange_no"].as_str().unwrap();
    let ledgers: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_ledger WHERE sku_id = $1 AND doc_no = $2 AND change_qty = -1",
    )
    .bind(goods_sku.sku_id)
    .bind(goods_order_no)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(ledgers, 1);

    // 券类显式传 sku_id 时保持原绑定语义：同时扣 SKU 可售库存并发券。
    let cpn_sku = seed_sku(&env, "券类仍绑SKU专用实物", "L", "on_sale", 6, 0, false).await;
    let tpl = seed_coupon_template(&env, "绑SKU券模板", 10, 5, "relative").await;
    let bound_cpn = create_goods(
        &env,
        json!({
            "type": "coupon",
            "sku_id": cpn_sku.sku_id,
            "coupon_template_id": tpl,
            "points": 25
        }),
    )
    .await;
    assert_eq!(bound_cpn.0, StatusCode::OK, "{}", bound_cpn.1);
    assert_eq!(bound_cpn.1["sku_id"], cpn_sku.sku_id);
    assert_eq!(bound_cpn.1["legacy"], false);
    assert_eq!(bound_cpn.1["stock"], 6);
    let bound_goods_id = bound_cpn.1["id"].as_i64().unwrap();

    let (status, b_res) = exchange(&env, &token, bound_goods_id, &uniq("CPN-SKU-")).await;
    assert_eq!(status, StatusCode::OK, "{b_res}");
    assert_eq!(b_res["order"]["sku_id"], cpn_sku.sku_id);
    assert_eq!(b_res["order"]["coupon"]["template_id"], tpl);
    assert_eq!(
        balance_row(&env, cpn_sku.sku_id).await,
        (5, 0),
        "显式绑 SKU 券类仍扣 SKU 库存"
    );
    assert_eq!(template_issued(&env, tpl).await, 1);
    let b_no = b_res["order"]["exchange_no"].as_str().unwrap();
    let b_ledgers: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_ledger WHERE sku_id = $1 AND doc_no = $2 AND change_qty = -1",
    )
    .bind(cpn_sku.sku_id)
    .bind(b_no)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(b_ledgers, 1);

    env.cleanup().await;
}
