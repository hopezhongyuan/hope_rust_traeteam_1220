mod common;

use std::collections::HashMap;
use std::path::Path;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use chrono::{DateTime, Duration, FixedOffset, NaiveDate, TimeZone, Utc};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use shop_infra::settings::sha256_hex;
use sqlx::Row;
use tower::ServiceExt;

use common::*;

const READ: &str = "analytics:read";
const READ_EXPORT: &str = "analytics:read,analytics:export";
const OP: i64 = 700;
const OP2: i64 = 701;

// ---------------- 时间与请求辅助 ----------------

fn sh_at(y: i32, m: u32, d: u32, hh: u32, mm: u32, ss: u32) -> DateTime<Utc> {
    let offset = FixedOffset::east_opt(8 * 3600).unwrap();
    offset
        .with_ymd_and_hms(y, m, d, hh, mm, ss)
        .unwrap()
        .with_timezone(&Utc)
}

fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

async fn setup_env() -> Option<TestEnv> {
    if !require_env() {
        return None;
    }
    TestEnv::new().await
}

async fn api(
    env: &TestEnv,
    operator: i64,
    perms: &str,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    request(env, method, uri, Some((operator, perms)), body).await
}

async fn get(env: &TestEnv, operator: i64, perms: &str, uri: &str) -> (StatusCode, Value) {
    api(env, operator, perms, Method::GET, uri, None).await
}

async fn raw_get(
    env: &TestEnv,
    operator: i64,
    perms: &str,
    uri: &str,
) -> (StatusCode, HashMap<String, String>, Vec<u8>, Value) {
    let token = env.auth_token(operator, perms).await;
    let req = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    let resp = env.router.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let mut headers = HashMap::new();
    for (key, value) in resp.headers() {
        headers.insert(
            key.as_str().to_string(),
            value.to_str().unwrap_or_default().to_string(),
        );
    }
    let bytes = resp
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    let value = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
    (status, headers, bytes, value)
}

#[derive(Debug, Clone)]
struct LogRow {
    module: String,
    result: i16,
    error_code: Option<String>,
    before: Option<Value>,
    after: Option<Value>,
    object_id: Option<String>,
}

async fn logs_for(env: &TestEnv, actor_id: i64, action: &str) -> Vec<LogRow> {
    let rows = sqlx::query(
        "SELECT module, result, error_code, before_json, after_json, object_id \
         FROM operation_log WHERE actor_id = $1 AND action = $2 ORDER BY id",
    )
    .bind(actor_id)
    .bind(action)
    .fetch_all(&env.pool)
    .await
    .expect("query operation log");
    rows.into_iter()
        .map(|row| LogRow {
            module: row.get("module"),
            result: row.get("result"),
            error_code: row.get("error_code"),
            before: row.try_get("before_json").ok().flatten(),
            after: row.try_get("after_json").ok().flatten(),
            object_id: row.get("object_id"),
        })
        .collect()
}

// ---------------- 业务表 fixture ----------------

async fn insert_user_at(env: &TestEnv, id: i64, nickname: &str, registered_at: DateTime<Utc>) {
    let phone_hash = sha256_hex(&format!("analytics-phone-{}-{id}", env.schema));
    sqlx::query(
        "INSERT INTO \"user\" (id, user_no, nickname, phone_cipher, phone_hash, phone_masked, \
         registered_at, created_at, updated_at) \
         VALUES ($1, $2, $3, 'cipher', $4, '138****0000', $5, $5, $5)",
    )
    .bind(id)
    .bind(format!("U{id:06}"))
    .bind(nickname)
    .bind(phone_hash)
    .bind(registered_at)
    .execute(&env.pool)
    .await
    .expect("insert user fixture");
}

async fn insert_category_node(
    env: &TestEnv,
    id: i64,
    name: &str,
    level: i16,
    parent_id: Option<i64>,
) {
    sqlx::query(
        "INSERT INTO category (id, parent_id, level, name, sort_no, created_by, updated_by) \
         VALUES ($1, $2, $3, $4, 100, 1, 1)",
    )
    .bind(id)
    .bind(parent_id)
    .bind(level)
    .bind(name)
    .execute(&env.pool)
    .await
    .expect("insert category fixture");
}

async fn insert_product_sku(
    env: &TestEnv,
    id: i64,
    name: &str,
    spu_code: &str,
    category_id: Option<i64>,
) -> (i64, i64) {
    sqlx::query(
        "INSERT INTO product (id, spu_code, name, category_id, status, created_by, updated_by) \
         VALUES ($1, $2, $3, $4, 'on_sale', 1, 1)",
    )
    .bind(id)
    .bind(spu_code)
    .bind(name)
    .bind(category_id)
    .execute(&env.pool)
    .await
    .expect("insert product fixture");
    sqlx::query(
        "INSERT INTO sku (id, product_id, code, price_cents, created_by, updated_by) \
         VALUES ($1, $2, $3, 1000, 1, 1)",
    )
    .bind(id)
    .bind(id)
    .bind(format!("SKU{id}"))
    .execute(&env.pool)
    .await
    .expect("insert sku fixture");
    (id, id)
}

#[derive(Debug, Clone)]
struct OrderFixture {
    id: i64,
    order_no: String,
    pay_amount: i32,
}

fn order_no_for(seq: i64) -> String {
    format!("HP{:016}", 1_000_000_000_000_000i64 + seq)
}

/// 插入订单与明细；items 为 (spu_id, sku_id, unit_price 分, qty)，实付 = 明细合计（无优惠/运费）。
async fn insert_order(
    env: &TestEnv,
    seq: i64,
    user_id: i64,
    status: &str,
    created_at: DateTime<Utc>,
    paid_at: Option<DateTime<Utc>>,
    items: &[(i64, i64, i32, i32)],
) -> OrderFixture {
    let order_no = order_no_for(seq);
    let item_amount: i32 = items.iter().map(|(_, _, price, qty)| price * qty).sum();
    let pay_amount = item_amount;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO orders (order_no, user_id, status, item_amount, pay_amount, \
         create_idempotency_key, paid_at, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $4, $5, $6, $7, $7) RETURNING id",
    )
    .bind(&order_no)
    .bind(user_id)
    .bind(status)
    .bind(item_amount)
    .bind(format!("anl-idem-{seq}"))
    .bind(paid_at)
    .bind(created_at)
    .fetch_one(&env.pool)
    .await
    .expect("insert order fixture");
    for (spu_id, sku_id, price, qty) in items {
        let line_amount = price * qty;
        sqlx::query(
            "INSERT INTO order_item (order_id, spu_id, sku_id, product_name, sku_code, unit_price, \
             qty, item_amount, paid_amount, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8, $9)",
        )
        .bind(id)
        .bind(spu_id)
        .bind(sku_id)
        .bind(format!("商品{spu_id}"))
        .bind(format!("SKU{sku_id}"))
        .bind(price)
        .bind(qty)
        .bind(line_amount)
        .bind(created_at)
        .execute(&env.pool)
        .await
        .expect("insert order item fixture");
    }
    OrderFixture {
        id,
        order_no,
        pay_amount,
    }
}

async fn insert_whole_refund(
    env: &TestEnv,
    seq: i64,
    order_id: i64,
    amount: i32,
    refunded_at: DateTime<Utc>,
) {
    sqlx::query(
        "INSERT INTO refund (refund_no, order_id, amount, status, idempotency_key, refunded_at, created_at) \
         VALUES ($1, $2, $3, 'success', $4, $5, $5)",
    )
    .bind(format!("RF{:022}", seq))
    .bind(order_id)
    .bind(amount)
    .bind(format!("anl-whole-refund-{seq}"))
    .bind(refunded_at)
    .execute(&env.pool)
    .await
    .expect("insert whole refund fixture");
}

/// 售后明细退款：用于商品/分类维度退款归属。
#[allow(clippy::too_many_arguments)]
async fn insert_after_sale_refund(
    env: &TestEnv,
    seq: i64,
    order_id: i64,
    user_id: i64,
    order_item_id: i64,
    sku_id: i64,
    qty: i32,
    amount: i32,
    refunded_at: DateTime<Utc>,
) -> i64 {
    let after_sale_id: i64 = sqlx::query_scalar(
        "INSERT INTO after_sale (after_sale_no, order_id, user_id, type, reason, amount, status, \
         item_count, approved_at, completed_at, created_at, updated_at) \
         VALUES ($1, $2, $3, 'refund_only', '七天无理由', $4, 'completed', 1, $5, $5, $5, $5) \
         RETURNING id",
    )
    .bind(format!("AS{:014}", seq))
    .bind(order_id)
    .bind(user_id)
    .bind(amount)
    .bind(refunded_at)
    .fetch_one(&env.pool)
    .await
    .expect("insert after_sale fixture");
    sqlx::query(
        "INSERT INTO after_sale_item (after_sale_id, order_item_id, sku_id, qty, refund_amount) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(after_sale_id)
    .bind(order_item_id)
    .bind(sku_id)
    .bind(qty)
    .bind(amount)
    .execute(&env.pool)
    .await
    .expect("insert after_sale_item fixture");
    sqlx::query(
        "INSERT INTO refund (refund_no, order_id, after_sale_id, amount, status, idempotency_key, \
         refunded_at, created_at) VALUES ($1, $2, $3, $4, 'success', $5, $6, $6)",
    )
    .bind(format!("RF{:022}", seq))
    .bind(order_id)
    .bind(after_sale_id)
    .bind(amount)
    .bind(format!("anl-as-refund-{seq}"))
    .bind(refunded_at)
    .execute(&env.pool)
    .await
    .expect("insert refund fixture");
    after_sale_id
}

async fn order_item_of(env: &TestEnv, order_id: i64, sku_id: i64) -> i64 {
    sqlx::query_scalar("SELECT id FROM order_item WHERE order_id = $1 AND sku_id = $2")
        .bind(order_id)
        .bind(sku_id)
        .fetch_one(&env.pool)
        .await
        .expect("find order item")
}

async fn insert_distributor(
    env: &TestEnv,
    id: i64,
    user_id: i64,
    dist_code: &str,
    created_at: DateTime<Utc>,
) {
    sqlx::query(
        "INSERT INTO distributor (id, user_id, dist_code, status, created_at, updated_at) \
         VALUES ($1, $2, $3, 'active', $4, $4)",
    )
    .bind(id)
    .bind(user_id)
    .bind(dist_code)
    .bind(created_at)
    .execute(&env.pool)
    .await
    .expect("insert distributor fixture");
}

#[allow(clippy::too_many_arguments)]
async fn insert_commission(
    env: &TestEnv,
    seq: i64,
    order_no: &str,
    distributor_id: i64,
    user_id: i64,
    level: i16,
    amount: i32,
    status: &str,
    reversed_amount: i32,
    pending_offset: i32,
    offset_amount: i32,
    created_at: DateTime<Utc>,
) {
    let settled_at = if status == "settled" {
        Some(created_at)
    } else {
        None
    };
    sqlx::query(
        "INSERT INTO commission_ledger (order_no, distributor_id, user_id, level, base_amount, \
         rate_bps, amount, status, reversed_amount, pending_offset, offset_amount, idempotency_key, \
         settled_at, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, 0, $5, $6, $7, $8, $9, $10, $11, $12, $12)",
    )
    .bind(order_no)
    .bind(distributor_id)
    .bind(user_id)
    .bind(level)
    .bind(amount)
    .bind(status)
    .bind(reversed_amount)
    .bind(pending_offset)
    .bind(offset_amount)
    .bind(format!("anl-comm-{seq}"))
    .bind(settled_at)
    .bind(created_at)
    .execute(&env.pool)
    .await
    .expect("insert commission ledger fixture");
}

#[allow(clippy::too_many_arguments)]
async fn insert_inventory_ledger(
    env: &TestEnv,
    seq: i64,
    sku_id: i64,
    biz_type: &str,
    change_qty: i32,
    on_hand_before: i32,
    on_hand_after: i32,
    locked_before: i32,
    locked_after: i32,
    created_at: DateTime<Utc>,
) {
    sqlx::query(
        "INSERT INTO inventory_ledger (sku_id, biz_type, change_qty, on_hand_before, on_hand_after, \
         locked_before, locked_after, doc_type, doc_no, idempotency_key, operator_id, operator_name, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, 'order', $8, $9, 1, '测试操作员', $10)",
    )
    .bind(sku_id)
    .bind(biz_type)
    .bind(change_qty)
    .bind(on_hand_before)
    .bind(on_hand_after)
    .bind(locked_before)
    .bind(locked_after)
    .bind(format!("DOC{seq:06}"))
    .bind(format!("anl-ledger-{seq}"))
    .bind(created_at)
    .execute(&env.pool)
    .await
    .expect("insert inventory ledger fixture");
}

async fn set_role_scope(
    env: &TestEnv,
    operator_id: i64,
    perms: &str,
    data_scope: &str,
    category_ids: Vec<i64>,
) -> i64 {
    env.auth_token(operator_id, perms).await;
    let role_id: i64 = sqlx::query_scalar("SELECT id FROM role WHERE code = $1")
        .bind(format!("test_role_{operator_id}"))
        .fetch_one(&env.pool)
        .await
        .expect("find test role");
    let ids = serde_json::to_string(&category_ids).unwrap();
    sqlx::query(
        "INSERT INTO analytics_role_scope (role_id, data_scope, category_ids, updated_by, updated_at) \
         VALUES ($1, $2, $3::jsonb, 1, now()) \
         ON CONFLICT (role_id) DO UPDATE SET data_scope = EXCLUDED.data_scope, \
           category_ids = EXCLUDED.category_ids, updated_by = EXCLUDED.updated_by, updated_at = now()",
    )
    .bind(role_id)
    .bind(data_scope)
    .bind(ids)
    .execute(&env.pool)
    .await
    .expect("set role scope fixture");
    role_id
}

async fn row_count(env: &TestEnv, table: &str) -> i64 {
    sqlx::query_scalar(&format!("SELECT COUNT(*)::bigint FROM {table}"))
        .fetch_one(&env.pool)
        .await
        .expect("count rows")
}

async fn table_digest(env: &TestEnv, table: &str) -> String {
    sqlx::query_scalar(&format!(
        "SELECT COALESCE(md5(string_agg(t::text, '|' ORDER BY t.id)), '') FROM {table} t"
    ))
    .fetch_one(&env.pool)
    .await
    .expect("table digest")
}

// ---------------- ANL-N-01..06 / N-15 核心口径 + 跨页同口径 ----------------

#[tokio::test]
async fn anl_n01_n06_core_caliber_and_cross_page() {
    let Some(env) = setup_env().await else { return };
    let paid_at = sh_at(2026, 12, 19, 9, 0, 0);
    insert_category_node(&env, 9001, "服饰", 1, None).await;
    insert_category_node(&env, 9002, "外套", 2, Some(9001)).await;
    insert_category_node(&env, 9003, "衬衫", 2, Some(9001)).await;
    let (product_id, sku_id) =
        insert_product_sku(&env, 9101, "经典大衣", "SPU9101", Some(9002)).await;

    // 02：当日新增 320 人
    for id in 1..=320i64 {
        insert_user_at(
            &env,
            id,
            &format!("用户{id}"),
            sh_at(2026, 12, 19, 8, 30, 0),
        )
        .await;
    }

    // 03：当日支付成功 800 单，每单 1250.00 元 = 125000 分，合计 100.00 万 = 100,000,000 分
    sqlx::query(
        "INSERT INTO orders (order_no, user_id, status, item_amount, pay_amount, \
         create_idempotency_key, paid_at, created_at, updated_at) \
         SELECT 'HP' || lpad((1000000000000000 + g)::text, 16, '0'), g, 'paid', 125000, 125000, \
                'bulk-paid-' || g, $1, $1, $1 \
         FROM generate_series(1, 800) g",
    )
    .bind(paid_at)
    .execute(&env.pool)
    .await
    .expect("bulk paid orders");
    sqlx::query(
        "INSERT INTO order_item (order_id, spu_id, sku_id, product_name, sku_code, unit_price, \
         qty, item_amount, paid_amount, created_at) \
         SELECT o.id, $1, $2, '经典大衣', 'SKU9101', 125000, 1, 125000, 125000, $3 \
         FROM orders o WHERE o.user_id BETWEEN 1 AND 800",
    )
    .bind(product_id)
    .bind(sku_id)
    .bind(paid_at)
    .execute(&env.pool)
    .await
    .expect("bulk paid items");

    // 200 个未支付下单用户（下单 1000 人，支付 800 单 → 转化 80%）
    let unpaid_at = sh_at(2026, 12, 19, 9, 30, 0);
    sqlx::query(
        "INSERT INTO orders (order_no, user_id, status, item_amount, pay_amount, \
         create_idempotency_key, paid_at, created_at, updated_at) \
         SELECT 'HP' || lpad((1000000000000000 + g)::text, 16, '0'), g, 'pending_pay', 125000, 125000, \
                'bulk-unpaid-' || g, NULL, $1, $1 \
         FROM generate_series(801, 1000) g",
    )
    .bind(unpaid_at)
    .execute(&env.pool)
    .await
    .expect("bulk unpaid orders");
    sqlx::query(
        "INSERT INTO order_item (order_id, spu_id, sku_id, product_name, sku_code, unit_price, \
         qty, item_amount, paid_amount, created_at) \
         SELECT o.id, $1, $2, '经典大衣', 'SKU9101', 125000, 1, 125000, 125000, $3 \
         FROM orders o WHERE o.user_id BETWEEN 801 AND 1000",
    )
    .bind(product_id)
    .bind(sku_id)
    .bind(unpaid_at)
    .execute(&env.pool)
    .await
    .expect("bulk unpaid items");

    // 48 笔整单退款 * 125000 = 6,000,000 分 = 6.00 万
    let refunded_at = sh_at(2026, 12, 19, 9, 40, 0);
    sqlx::query(
        "INSERT INTO refund (refund_no, order_id, amount, status, idempotency_key, refunded_at, created_at) \
         SELECT 'RF' || lpad((g + 100)::text, 22, '0'), o.id, 125000, 'success', \
                'bulk-refund-' || g, $1, $1 \
         FROM generate_series(1, 48) g JOIN orders o ON o.user_id = g",
    )
    .bind(refunded_at)
    .execute(&env.pool)
    .await
    .expect("bulk refunds");

    // 04：一级 12,000 元 + 二级 3,500 元（分：1,200,000 + 350,000）
    insert_distributor(&env, 9501, 1, "DIST9501", sh_at(2026, 12, 19, 8, 0, 0)).await;
    insert_distributor(&env, 9502, 2, "DIST9502", sh_at(2026, 12, 19, 8, 5, 0)).await;
    let first_order_no = order_no_for(1);
    insert_commission(
        &env,
        1,
        &first_order_no,
        9501,
        1,
        1,
        1_200_000,
        "settled",
        0,
        0,
        0,
        sh_at(2026, 12, 19, 9, 5, 0),
    )
    .await;
    insert_commission(
        &env,
        2,
        &first_order_no,
        9502,
        1,
        2,
        350_000,
        "pending",
        0,
        0,
        0,
        sh_at(2026, 12, 19, 9, 6, 0),
    )
    .await;

    let uri = "/admin/analytics/overview?start=2026-12-19&end=2026-12-19";
    let (status, body) = get(&env, OP, READ, uri).await;
    assert_eq!(status, StatusCode::OK, "overview failed: {body}");
    assert_eq!(body["scope"], "all");
    assert_eq!(body["scope_locked"], false);
    assert_eq!(body["range"]["start"], "2026-12-19");
    assert_eq!(body["range"]["end"], "2026-12-19");
    assert_eq!(body["range"]["days"], 1);
    assert_eq!(body["empty"], false, "body={body}");
    assert_eq!(body["degraded"], false);

    let metrics = &body["metrics"];
    // ANL-N-01：GMV 100.00 万 / 800 单，与 03 汇总一致
    assert_eq!(metrics["gmv"].as_i64(), Some(100_000_000));
    assert_eq!(metrics["paid_orders"].as_i64(), Some(800));
    // ANL-N-02：退款 6.00 万，净 GMV 94.00 万
    assert_eq!(metrics["refund_amount"].as_i64(), Some(6_000_000));
    assert_eq!(metrics["refund_orders"].as_i64(), Some(48));
    assert_eq!(metrics["net_gmv"].as_i64(), Some(94_000_000));
    // ANL-N-03：客单价 1,250.00 元（125000 分，保留到分）
    assert_eq!(metrics["avg_order_amount"].as_i64(), Some(125_000));
    // ANL-N-04：退款率 6.00% = 600 bps
    assert_eq!(metrics["refund_rate_bps"].as_i64(), Some(600));
    // ANL-N-06：新增用户 320
    assert_eq!(metrics["new_users"].as_i64(), Some(320));
    // 下单转化：800 / 1000 = 80%（含未支付下单用户，注册未下单不计入）
    assert_eq!(metrics["order_users"].as_i64(), Some(1000));
    assert_eq!(metrics["conversion_rate_bps"].as_i64(), Some(8000));
    // ANL-N-05：佣金支出 1,200,000 + 350,000 = 1,550,000 分（12,000 + 3,500 元）
    assert_eq!(metrics["commission_l1"].as_i64(), Some(1_200_000));
    assert_eq!(metrics["commission_l2"].as_i64(), Some(350_000));
    assert_eq!(metrics["commission_settled"].as_i64(), Some(1_200_000));
    assert_eq!(metrics["commission_pending"].as_i64(), Some(350_000));
    assert_eq!(metrics["commission_total"].as_i64(), Some(1_550_000));
    assert_eq!(metrics["commission_reversal"].as_i64(), Some(0));

    // 趋势单点与指标同口径
    let trend = body["trend"].as_array().unwrap();
    assert_eq!(trend.len(), 1);
    assert_eq!(trend[0]["date"], "2026-12-19");
    assert_eq!(trend[0]["gmv"].as_i64(), Some(100_000_000));
    assert_eq!(trend[0]["refund_amount"].as_i64(), Some(6_000_000));
    assert_eq!(trend[0]["net_gmv"].as_i64(), Some(94_000_000));
    assert_eq!(trend[0]["has_data"], true);
    assert_eq!(trend[0]["missing"], false);
    assert_eq!(trend[0]["archived"], false);
    assert_eq!(trend[0]["cal_version"], "v1");

    // 数据新鲜度：今日实时缓存 + 口径版本
    let freshness = &body["freshness"];
    assert_eq!(freshness["status"], "today_cache");
    assert_eq!(freshness["status_label"], "实时缓存");
    assert_eq!(freshness["cache_mode"], "live_cache");
    assert_eq!(freshness["delayed"], false);
    assert_eq!(freshness["partial_missing"], false);
    assert_eq!(freshness["cache"]["hit"], false);
    assert_eq!(freshness["cache"]["ttl_seconds"], 300);
    assert_eq!(freshness["cal_version"], "v1");
    assert_eq!(freshness["cal_versions"], json!(["v1"]));
    assert_eq!(freshness["legacy_cal_version"], false);
    assert_eq!(body["cal_version"], "v1");

    // 口径定义随响应返回（前端页脚展示）
    let definitions = body["definitions"].as_array().unwrap();
    let def_of = |code: &str| {
        definitions
            .iter()
            .find(|item| item["code"] == code)
            .cloned()
            .unwrap_or(Value::Null)
    };
    assert!(def_of("gmv")["definition"]
        .as_str()
        .unwrap()
        .contains("按支付时间归日"));
    assert!(def_of("refund_rate")["definition"]
        .as_str()
        .unwrap()
        .contains("维度退款额 ÷ 维度销售额"));
    assert!(def_of("commission")["definition"]
        .as_str()
        .unwrap()
        .contains("已入账净额 + 待结算净额"));
    assert!(def_of("dedup_rules")["definition"]
        .as_str()
        .unwrap()
        .contains("用户按 user_id"));

    // 当日 5 分钟缓存：5 分钟内重复查询命中缓存且口径不变
    let (status, cached) = get(&env, OP, READ, uri).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(cached["freshness"]["cache"]["hit"], true);
    assert_eq!(cached["metrics"], body["metrics"]);

    // 与 03 / 02 / 04 原表对账
    let (start_ts, end_ts) = (sh_at(2026, 12, 19, 0, 0, 0), sh_at(2026, 12, 20, 0, 0, 0));
    let (paid_count, paid_sum): (i64, i64) = sqlx::query_as(
        "SELECT COUNT(*)::bigint, COALESCE(SUM(pay_amount), 0)::bigint FROM orders \
         WHERE paid_at IS NOT NULL AND paid_at >= $1 AND paid_at < $2",
    )
    .bind(start_ts)
    .bind(end_ts)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(paid_count, 800);
    assert_eq!(paid_sum, 100_000_000);
    let user_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM \"user\" WHERE registered_at >= $1 AND registered_at < $2",
    )
    .bind(start_ts)
    .bind(end_ts)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(user_count, 320);
    let commission_sum: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(CASE WHEN status = 'settled' THEN amount - offset_amount \
                                  WHEN status = 'pending' THEN amount - reversed_amount ELSE 0 END), 0)::bigint \
         FROM commission_ledger WHERE created_at >= $1 AND created_at < $2",
    )
    .bind(start_ts)
    .bind(end_ts)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(commission_sum, 1_550_000);

    // 商品分析页同口径：GMV = 商品销售额合计、支付订单数、下单用户、维度退款率
    let (status, goods_body) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/goods?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "goods failed: {goods_body}");
    assert_eq!(goods_body["total"].as_i64(), Some(1));
    let item = &goods_body["items"][0];
    assert_eq!(item["goods_id"].as_i64(), Some(product_id));
    assert_eq!(item["name"], "经典大衣");
    assert_eq!(item["category_name"], "外套");
    assert_eq!(item["sales_qty"].as_i64(), Some(800));
    assert_eq!(item["sales_amount"].as_i64(), Some(100_000_000));
    assert_eq!(item["refund_amount"].as_i64(), Some(6_000_000));
    assert_eq!(item["refund_qty"].as_i64(), Some(48));
    assert_eq!(item["refund_rate_bps"].as_i64(), Some(600));
    assert_eq!(item["order_users"].as_i64(), Some(1000));
    assert_eq!(item["paid_orders"].as_i64(), Some(800));
    assert_eq!(item["conversion_rate_bps"].as_i64(), Some(8000));
    assert!(item["has_data"].as_bool().unwrap());
    assert!(goods_body["note"]
        .as_str()
        .unwrap()
        .contains("商品退款额 ÷ 商品销售额"));

    // 分类分析页同口径：外套=商品合计；服饰=子分类合计不重复
    let (status, cat_body) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/category?start=2026-12-19&end=2026-12-19&level=2&parent_id=9001",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "category failed: {cat_body}");
    // 二级分类列表包含两个子分类（无数据的衬衫 has_data=false）
    assert_eq!(cat_body["total"].as_i64(), Some(2));
    let cat = &cat_body["items"][0];
    assert_eq!(cat["category_id"].as_i64(), Some(9002));
    assert_eq!(cat["name"], "外套");
    assert_eq!(cat["goods_count"].as_i64(), Some(1));
    assert_eq!(cat["sales_amount"].as_i64(), Some(100_000_000));
    assert_eq!(cat["sales_qty"].as_i64(), Some(800));
    assert_eq!(cat["refund_amount"].as_i64(), Some(6_000_000));
    assert_eq!(cat["refund_rate_bps"].as_i64(), Some(600));
    assert_eq!(cat["paid_orders"].as_i64(), Some(800));
    assert_eq!(cat["order_users"].as_i64(), Some(1000));
    assert_eq!(cat["conversion_rate_bps"].as_i64(), Some(8000));
    let empty_cat = &cat_body["items"][1];
    assert_eq!(empty_cat["category_id"].as_i64(), Some(9003));
    assert_eq!(empty_cat["name"], "衬衫");
    assert_eq!(empty_cat["has_data"], false);
    assert_eq!(empty_cat["sales_amount"].as_i64(), Some(0));
    let (status, root_body) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/category?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "root category failed: {root_body}");
    let root = &root_body["items"][0];
    assert_eq!(root["category_id"].as_i64(), Some(9001));
    assert_eq!(root["name"], "服饰");
    assert_eq!(root["sub_category_count"].as_i64(), Some(2));
    assert_eq!(root["sales_amount"].as_i64(), Some(100_000_000));

    // 分销页同口径：佣金支出与总览一致
    let (status, dist_body) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/distributors?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "distributors failed: {dist_body}");
    let summary = &dist_body["summary"];
    assert_eq!(summary["distributor_total"].as_i64(), Some(2));
    assert_eq!(summary["distributor_new"].as_i64(), Some(2));
    assert_eq!(summary["commission_l1"].as_i64(), Some(1_200_000));
    assert_eq!(summary["commission_l2"].as_i64(), Some(350_000));
    assert_eq!(summary["commission_total"].as_i64(), Some(1_550_000));
    assert_eq!(summary["settled_amount"].as_i64(), Some(1_200_000));
    assert_eq!(summary["pending_amount"].as_i64(), Some(350_000));
    assert_eq!(summary["orders"].as_i64(), Some(2));
    let top = dist_body["top"].as_array().unwrap();
    assert_eq!(top.len(), 2);
    assert_eq!(top[0]["rank"], 1);
    assert_eq!(top[0]["distributor_id"].as_i64(), Some(9501));
    assert_eq!(top[0]["name"], "用户1");
    assert_eq!(top[0]["dist_code"], "DIST9501");
    assert_eq!(top[0]["commission"].as_i64(), Some(1_200_000));
    assert_eq!(top[0]["orders"].as_i64(), Some(1));
    assert_eq!(top[0]["avg_order_amount"].as_i64(), Some(125_000));
    assert_eq!(top[1]["distributor_id"].as_i64(), Some(9502));
    assert_eq!(top[1]["commission"].as_i64(), Some(350_000));

    // 用户分析页同口径：新增用户/支付订单/GMV 与总览一致
    let (status, users_body) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/users?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "users failed: {users_body}");
    assert_eq!(users_body["summary"]["new_users"].as_i64(), Some(320));
    assert_eq!(users_body["summary"]["gmv"].as_i64(), Some(100_000_000));
    assert_eq!(users_body["summary"]["paid_orders"].as_i64(), Some(800));
    assert_eq!(users_body["summary"]["paying_users"].as_i64(), Some(800));
    assert_eq!(users_body["summary"]["new_customers"].as_i64(), Some(800));
    assert_eq!(users_body["summary"]["old_customers"].as_i64(), Some(0));
    assert_eq!(
        users_body["summary"]["avg_order_amount"].as_i64(),
        Some(125_000)
    );
    assert_eq!(users_body["reconciliation_with_user_table"], true);
    assert_eq!(
        users_body["summary"]["new_users"].as_i64(),
        metrics["new_users"].as_i64()
    );
}

// ---------------- ANL-N-07 T+1 跑批切换汇总值 + 幂等重跑 ----------------

#[tokio::test]
async fn anl_n07_t_plus_1_batch_switch_and_idempotent_rerun() {
    let Some(env) = setup_env().await else { return };
    insert_category_node(&env, 9001, "服饰", 1, None).await;
    let (spu, sku) = insert_product_sku(&env, 9601, "跑批商品", "SPU9601", Some(9001)).await;
    let order = insert_order(
        &env,
        1,
        21,
        "paid",
        sh_at(2026, 12, 18, 10, 0, 0),
        Some(sh_at(2026, 12, 18, 10, 0, 0)),
        &[(spu, sku, 500_000, 1)],
    )
    .await;
    assert_eq!(order.pay_amount, 500_000);

    // 02:30 T+1 跑批：2026-12-18 → 批次 20261218
    let batch = env
        .analytics
        .run_daily_batch_for(day(2026, 12, 18))
        .await
        .expect("run daily batch");
    assert_eq!(batch.batch_no, "20261218");
    assert_eq!(batch.stat_date, day(2026, 12, 18));
    assert_eq!(
        batch.status, "success",
        "batch error: {:?}",
        batch.error_message
    );
    assert_eq!(batch.attempts, 1);
    assert!(batch.finished_at.is_some());

    let uri = "/admin/analytics/overview?start=2026-12-18&end=2026-12-18";
    let (status, body) = get(&env, OP, READ, uri).await;
    assert_eq!(status, StatusCode::OK, "overview failed: {body}");
    assert_eq!(body["metrics"]["gmv"].as_i64(), Some(500_000));
    assert_eq!(body["metrics"]["paid_orders"].as_i64(), Some(1));
    let freshness = &body["freshness"];
    assert_eq!(freshness["status"], "summary");
    assert_eq!(freshness["status_label"], "已汇总 · 批次 20261218");
    assert_eq!(freshness["batch_no"], "20261218");
    assert_eq!(freshness["batch_date"], "2026-12-18");
    assert_eq!(freshness["cache_mode"], "summary");
    assert_eq!(freshness["delayed"], false);
    assert_eq!(freshness["cache"]["hit"], false);
    assert_eq!(freshness["data_updated_to_label"], "2026-12-19 10:00:00");
    assert_eq!(body["trend"][0]["batch_no"], "20261218");
    assert_eq!(body["trend"][0]["cal_version"], "v1");

    // 批后新增订单不改变汇总值（昨日及更早读 T+1 汇总表）
    insert_order(
        &env,
        2,
        22,
        "paid",
        sh_at(2026, 12, 18, 11, 0, 0),
        Some(sh_at(2026, 12, 18, 11, 0, 0)),
        &[(spu, sku, 300_000, 1)],
    )
    .await;
    let (_, before_rerun) = get(&env, OP, READ, uri).await;
    assert_eq!(before_rerun["metrics"]["gmv"].as_i64(), Some(500_000));

    // 幂等重跑覆盖同日结果（不新增行、批次号不变）
    let rerun = env
        .analytics
        .run_daily_batch_for(day(2026, 12, 18))
        .await
        .expect("rerun daily batch");
    assert_eq!(rerun.status, "success");
    assert_eq!(rerun.batch_no, "20261218");
    assert_eq!(row_count(&env, "stat_daily").await, 1);
    assert_eq!(row_count(&env, "stat_goods_daily").await, 1);
    assert_eq!(row_count(&env, "stat_etl_batch").await, 1);
    let (gmv, paid_orders, batch_no): (i64, i64, String) = sqlx::query_as(
        "SELECT gmv, paid_orders, batch_no FROM stat_daily WHERE stat_date = '2026-12-18'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(gmv, 800_000);
    assert_eq!(paid_orders, 2);
    assert_eq!(batch_no, "20261218");

    let (status, after_rerun) = get(&env, OP, READ, uri).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(after_rerun["metrics"]["gmv"].as_i64(), Some(800_000));
    assert_eq!(after_rerun["metrics"]["paid_orders"].as_i64(), Some(2));

    // meta：数据更新时间、批次号、口径版本、缺失日期、保留策略
    let (status, meta) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/meta?start=2026-12-18&end=2026-12-18",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "meta failed: {meta}");
    assert_eq!(meta["last_batch_no"], "20261218");
    assert_eq!(meta["last_batch_date"], "2026-12-18");
    assert_eq!(meta["data_updated_to_label"], "2026-12-19 10:00:00");
    assert_eq!(meta["batch_status"], "success");
    assert_eq!(meta["status_label"], "已汇总 · 批次 20261218");
    assert_eq!(meta["delayed"], false);
    assert_eq!(meta["missing_dates"], json!([]));
    assert_eq!(meta["partial_missing"], false);
    assert_eq!(meta["cal_version"], "v1");
    assert_eq!(meta["retention"]["stat_days"], 1095);
    assert_eq!(meta["retention"]["export_days"], 7);
    assert_eq!(meta["retention"]["max_range_days"], 366);
    assert_eq!(meta["retention"]["max_export_rows"], 100_000);
    assert_eq!(meta["retention"]["max_concurrent_exports"], 3);
    assert_eq!(meta["retention"]["today_cache_seconds"], 300);
    assert!(meta["notes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|note| note.as_str().unwrap().contains("Asia/Shanghai")));
    assert!(meta["definitions"].as_array().unwrap().len() >= 10);
}

// ---------------- ANL-N-08 / N-09 时间范围与环比 + E-03 / E-04 ----------------

#[tokio::test]
async fn anl_n08_n09_ranges_comparison_and_validation() {
    let Some(env) = setup_env().await else { return };
    insert_category_node(&env, 9001, "服饰", 1, None).await;
    let (spu, sku) = insert_product_sku(&env, 9701, "区间商品", "SPU9701", Some(9001)).await;
    insert_order(
        &env,
        1,
        31,
        "paid",
        sh_at(2026, 12, 10, 10, 0, 0),
        Some(sh_at(2026, 12, 10, 10, 0, 0)),
        &[(spu, sku, 100_000, 1)],
    )
    .await;
    insert_order(
        &env,
        2,
        32,
        "paid",
        sh_at(2026, 12, 17, 10, 0, 0),
        Some(sh_at(2026, 12, 17, 10, 0, 0)),
        &[(spu, sku, 200_000, 1)],
    )
    .await;
    env.analytics
        .run_daily_batch_for(day(2026, 12, 10))
        .await
        .expect("batch 12-10");
    env.analytics
        .run_daily_batch_for(day(2026, 12, 17))
        .await
        .expect("batch 12-17");

    // 默认今日
    let (status, default_body) = get(&env, OP, READ, "/admin/analytics/overview").await;
    assert_eq!(
        status,
        StatusCode::OK,
        "default overview failed: {default_body}"
    );
    assert_eq!(default_body["range"]["start"], "2026-12-19");
    assert_eq!(default_body["range"]["end"], "2026-12-19");
    assert_eq!(default_body["range"]["days"], 1);
    assert_eq!(default_body["empty"], true);
    assert_eq!(default_body["metrics"]["gmv"], Value::Null);
    assert_eq!(default_body["trend"][0]["has_data"], false);
    assert_eq!(default_body["trend"][0]["gmv"], Value::Null);
    assert_eq!(default_body["compare_range"]["start"], "2026-12-18");
    assert_eq!(default_body["compare_range"]["end"], "2026-12-18");
    assert_eq!(default_body["comparison"]["gmv"]["current"], Value::Null);
    assert_eq!(default_body["comparison"]["gmv"]["previous"], Value::Null);
    assert_eq!(default_body["comparison"]["gmv"]["direction"], Value::Null);

    // ANL-N-08：切换近 7 天（12-13..12-19），指标卡、趋势、环比同步为 7 天口径
    let (status, week) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-13&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "7-day overview failed: {week}");
    assert_eq!(week["range"]["start"], "2026-12-13");
    assert_eq!(week["range"]["end"], "2026-12-19");
    assert_eq!(week["range"]["days"], 7);
    let trend = week["trend"].as_array().unwrap();
    assert_eq!(trend.len(), 7);
    assert_eq!(trend[0]["date"], "2026-12-13");
    assert_eq!(trend[6]["date"], "2026-12-19");
    let point_17 = trend.iter().find(|p| p["date"] == "2026-12-17").unwrap();
    assert_eq!(point_17["gmv"].as_i64(), Some(200_000));
    assert_eq!(point_17["has_data"], true);
    let point_13 = trend.iter().find(|p| p["date"] == "2026-12-13").unwrap();
    assert_eq!(point_13["gmv"], Value::Null);
    assert_eq!(point_13["has_data"], false);
    assert_eq!(week["metrics"]["gmv"].as_i64(), Some(200_000));
    assert_eq!(week["metrics"]["paid_orders"].as_i64(), Some(1));
    assert_eq!(week["metrics"]["order_users"].as_i64(), Some(1));
    assert_eq!(
        week["metrics"]["conversion_rate_bps"].as_i64(),
        Some(10_000)
    );
    assert_eq!(week["metrics"]["refund_rate_bps"].as_i64(), Some(0));
    // 环比：上一周期同长度 12-06..12-12
    assert_eq!(week["compare_range"]["start"], "2026-12-06");
    assert_eq!(week["compare_range"]["end"], "2026-12-12");
    assert_eq!(week["compare_range"]["days"], 7);
    let cmp = &week["comparison"]["gmv"];
    assert_eq!(cmp["current"].as_i64(), Some(200_000));
    assert_eq!(cmp["previous"].as_i64(), Some(100_000));
    assert_eq!(cmp["delta"].as_i64(), Some(100_000));
    assert_eq!(cmp["change_rate_bps"].as_i64(), Some(10_000));
    assert_eq!(cmp["direction"], "up");
    assert_eq!(week["comparison"]["paid_orders"]["delta"].as_i64(), Some(0));
    assert_eq!(week["comparison"]["paid_orders"]["direction"], "flat");
    assert_eq!(
        week["comparison"]["refund_rate"]["current"].as_i64(),
        Some(0)
    );
    assert_eq!(
        week["comparison"]["refund_rate"]["change_pp_bps"].as_i64(),
        Some(0)
    );

    // ANL-N-09：自定义 2026-01-01 至 2026-12-31（365 天）允许查询
    let (status, year_body) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-01-01&end=2026-12-31",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "custom range failed: {year_body}");
    assert_eq!(year_body["range"]["start"], "2026-01-01");
    assert_eq!(year_body["range"]["end"], "2026-12-31");
    assert_eq!(year_body["range"]["days"], 365);
    assert_eq!(year_body["trend"].as_array().unwrap().len(), 365);
    assert_eq!(year_body["metrics"]["gmv"].as_i64(), Some(300_000));

    // 366 天（含首尾）允许；367 天拒绝
    let (status, ok366) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-01-01&end=2027-01-01",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "366 days should pass: {ok366}");
    assert_eq!(ok366["range"]["days"], 366);
    let (status, too_long) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-01-01&end=2027-01-02",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(too_long["code"], "RANGE_TOO_LONG");
    assert_eq!(too_long["details"]["max_days"], 366);
    assert_eq!(too_long["details"]["days"], 367);

    // ANL-E-03：2025-01-01 至 2026-12-31 → 400 RANGE_TOO_LONG
    let (status, e03) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2025-01-01&end=2026-12-31",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(e03["code"], "RANGE_TOO_LONG");
    assert_eq!(e03["field"], "end");
    assert_eq!(e03["details"]["days"], 730);
    assert!(e03["message"].as_str().unwrap().contains("366"));
    assert!(e03.get("metrics").is_none());

    // ANL-E-04：结束早于开始 → 400 RANGE_INVALID（全部看板接口）
    for path in [
        "overview",
        "goods",
        "category",
        "distributors",
        "users",
        "meta",
    ] {
        let uri = format!("/admin/analytics/{path}?start=2026-12-19&end=2026-12-18");
        let (status, body) = get(&env, OP, READ, &uri).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path}: {body}");
        assert_eq!(body["code"], "RANGE_INVALID", "{path}: {body}");
        assert_eq!(body["field"], "start", "{path}: {body}");
    }
    let (status, bad_date) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-13-01&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_date["field"], "start");

    // 导出创建同样执行跨度/区间校验且不创建任务
    let (status, exp_long) = api(
        &env,
        OP,
        READ_EXPORT,
        Method::POST,
        "/admin/analytics/exports",
        Some(json!({ "data_scope": "overview", "start": "2025-01-01", "end": "2026-12-31" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(exp_long["code"], "RANGE_TOO_LONG");
    let (status, exp_rev) = api(
        &env,
        OP,
        READ_EXPORT,
        Method::POST,
        "/admin/analytics/exports",
        Some(json!({ "data_scope": "overview", "start": "2026-12-19", "end": "2026-12-18" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(exp_rev["code"], "RANGE_INVALID");
    assert_eq!(row_count(&env, "export_task").await, 0);
}

// ---------------- ANL-N-10 分类「外套」12 个商品下钻 ----------------

#[tokio::test]
async fn anl_n10_category_drilldown_and_sort_paging() {
    let Some(env) = setup_env().await else { return };
    insert_category_node(&env, 9301, "服饰", 1, None).await;
    insert_category_node(&env, 9302, "外套", 2, Some(9301)).await;
    insert_category_node(&env, 9303, "衬衫", 2, Some(9301)).await;
    let mut outer_ids = Vec::new();
    for i in 1..=12i64 {
        let id = 9400 + i;
        let (spu, sku) = insert_product_sku(
            &env,
            id,
            &format!("外套商品{i}"),
            &format!("SPU94{i:02}"),
            Some(9302),
        )
        .await;
        outer_ids.push(spu);
        // 销量 = i，单价 1000 分 → 销售额 = 1000*i
        insert_order(
            &env,
            i,
            60 + i,
            "paid",
            sh_at(2026, 12, 19, 9, 0, 0),
            Some(sh_at(2026, 12, 19, 9, 0, 0)),
            &[(spu, sku, 1000, i as i32)],
        )
        .await;
    }
    let (shirt_spu, shirt_sku) =
        insert_product_sku(&env, 9420, "衬衫商品", "SPU9420", Some(9303)).await;
    insert_order(
        &env,
        13,
        80,
        "paid",
        sh_at(2026, 12, 19, 9, 0, 0),
        Some(sh_at(2026, 12, 19, 9, 0, 0)),
        &[(shirt_spu, shirt_sku, 1000, 3)],
    )
    .await;

    // 一级分类汇总子树且不重复
    let (status, root_body) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/category?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "root category failed: {root_body}");
    assert_eq!(root_body["level"], 1);
    assert_eq!(root_body["total"].as_i64(), Some(1));
    let root = &root_body["items"][0];
    assert_eq!(root["category_id"].as_i64(), Some(9301));
    assert_eq!(root["sub_category_count"].as_i64(), Some(2));
    assert_eq!(root["goods_count"].as_i64(), Some(13));
    assert_eq!(root["sales_amount"].as_i64(), Some(81_000));
    assert_eq!(root["sales_qty"].as_i64(), Some(81));
    assert_eq!(root["paid_orders"].as_i64(), Some(13));
    assert_eq!(root["order_users"].as_i64(), Some(13));
    assert_eq!(root["conversion_rate_bps"].as_i64(), Some(10_000));
    assert_eq!(root["refund_rate_bps"].as_i64(), Some(0));

    // 分类表 level=2 parent_id=9301：外套 12 个商品 / 衬衫 1 个商品
    let (status, cat_body) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/category?start=2026-12-19&end=2026-12-19&level=2&parent_id=9301&sort=sales_amount&order=desc",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "category level2 failed: {cat_body}");
    assert_eq!(cat_body["total"].as_i64(), Some(2));
    let cats = cat_body["items"].as_array().unwrap();
    assert_eq!(cats[0]["category_id"].as_i64(), Some(9302));
    assert_eq!(cats[0]["name"], "外套");
    assert_eq!(cats[0]["parent_id"].as_i64(), Some(9301));
    assert_eq!(cats[0]["goods_count"].as_i64(), Some(12));
    assert_eq!(cats[0]["sales_amount"].as_i64(), Some(78_000));
    assert_eq!(cats[0]["sales_qty"].as_i64(), Some(78));
    assert_eq!(cats[0]["sub_category_count"].as_i64(), Some(0));
    assert_eq!(cats[1]["category_id"].as_i64(), Some(9303));
    assert_eq!(cats[1]["goods_count"].as_i64(), Some(1));
    assert_eq!(cats[1]["sales_amount"].as_i64(), Some(3_000));
    assert!(cat_body["note"]
        .as_str()
        .unwrap()
        .contains("分类退款率 = 分类退款额 ÷ 分类销售额"));

    // ANL-N-10：点击「外套」下钻 → 仅 12 个商品，分页与面包屑字段可返回
    let (status, page1) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/goods?start=2026-12-19&end=2026-12-19&category_id=9302&sort=sales_amount&order=desc&page=1&page_size=10",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "drilldown page1 failed: {page1}");
    assert_eq!(page1["total"].as_i64(), Some(12));
    assert_eq!(page1["page"], 1);
    assert_eq!(page1["page_size"], 10);
    assert_eq!(page1["has_more"], true);
    assert_eq!(page1["sort"], "sales_amount");
    assert_eq!(page1["order"], "desc");
    let items = page1["items"].as_array().unwrap();
    assert_eq!(items.len(), 10);
    assert_eq!(items[0]["goods_id"].as_i64(), Some(9412));
    assert_eq!(items[0]["name"], "外套商品12");
    assert_eq!(items[0]["category_id"].as_i64(), Some(9302));
    assert_eq!(items[0]["category_name"], "外套");
    assert_eq!(items[0]["sales_amount"].as_i64(), Some(12_000));
    assert_eq!(items[1]["goods_id"].as_i64(), Some(9411));
    assert_eq!(items[9]["goods_id"].as_i64(), Some(9403));
    assert!(items.iter().all(|item| item["category_id"] == 9302));

    let (status, page2) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/goods?start=2026-12-19&end=2026-12-19&category_id=9302&sort=sales_amount&order=desc&page=2&page_size=10",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items2 = page2["items"].as_array().unwrap();
    assert_eq!(items2.len(), 2);
    assert_eq!(items2[0]["goods_id"].as_i64(), Some(9402));
    assert_eq!(items2[1]["goods_id"].as_i64(), Some(9401));
    assert_eq!(page2["has_more"], false);
    assert_eq!(page2["total"].as_i64(), Some(12));

    // 面包屑返回上一级（根分类）→ 子分类全部 13 个商品
    let (status, root_goods) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/goods?start=2026-12-19&end=2026-12-19&category_id=9301&page_size=50",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(root_goods["total"].as_i64(), Some(13));
    let ids: Vec<i64> = root_goods["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["goods_id"].as_i64().unwrap())
        .collect();
    for id in &outer_ids {
        assert!(ids.contains(id));
    }
    assert!(ids.contains(&shirt_spu));

    // 按销量升序分页 + 退款率排序 + 关键字
    let (status, qty_asc) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/goods?start=2026-12-19&end=2026-12-19&category_id=9302&sort=sales_qty&order=asc&page_size=5",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let qty_items = qty_asc["items"].as_array().unwrap();
    assert_eq!(qty_items.len(), 5);
    assert_eq!(qty_items[0]["goods_id"].as_i64(), Some(9401));
    assert_eq!(qty_items[0]["sales_qty"].as_i64(), Some(1));
    assert_eq!(qty_items[4]["goods_id"].as_i64(), Some(9405));
    assert_eq!(qty_items[4]["sales_qty"].as_i64(), Some(5));

    let (status, rate_sort) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/goods?start=2026-12-19&end=2026-12-19&category_id=9302&sort=refund_rate&order=desc",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(rate_sort["sort"], "refund_rate");
    assert_eq!(rate_sort["total"].as_i64(), Some(12));

    let (status, keyword_body) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/goods?start=2026-12-19&end=2026-12-19&category_id=9302&keyword=外套商品11",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(keyword_body["total"].as_i64(), Some(1));
    assert_eq!(keyword_body["items"][0]["goods_id"].as_i64(), Some(9411));

    let (status, no_data) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/goods?start=2026-12-19&end=2026-12-19&keyword=不存在的商品",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(no_data["total"].as_i64(), Some(0));
    assert_eq!(no_data["empty"], true);
    assert_eq!(no_data["items"], json!([]));

    let (status, clamp_body) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/goods?start=2026-12-19&end=2026-12-19&page_size=1000",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(clamp_body["page_size"], 100);

    // 参数校验
    let (status, bad_sort) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/goods?start=2026-12-19&end=2026-12-19&sort=unknown",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_sort["field"], "sort");
    let (status, bad_order) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/goods?start=2026-12-19&end=2026-12-19&order=sideways",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_order["field"], "order");
    let (status, bad_level) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/category?start=2026-12-19&end=2026-12-19&level=3",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_level["field"], "level");
}

// ---------------- ANL-N-11 分类范围 + 仅本人范围 + ANL-E-11 越权 ----------------

#[tokio::test]
async fn anl_n11_category_and_self_scope_with_e11_forbidden() {
    let Some(env) = setup_env().await else { return };
    insert_category_node(&env, 9001, "服饰", 1, None).await;
    insert_category_node(&env, 9002, "外套", 2, Some(9001)).await;
    insert_category_node(&env, 9003, "衬衫", 2, Some(9001)).await;
    let (p1, s1) = insert_product_sku(&env, 9201, "外套A", "SPU9201", Some(9002)).await;
    let (p2, s2) = insert_product_sku(&env, 9202, "外套B", "SPU9202", Some(9002)).await;
    let (p3, s3) = insert_product_sku(&env, 9203, "衬衫C", "SPU9203", Some(9003)).await;
    insert_user_at(&env, 51, "用户51", sh_at(2026, 12, 19, 8, 0, 0)).await;
    insert_user_at(&env, 52, "用户52", sh_at(2026, 12, 18, 8, 0, 0)).await;
    insert_user_at(&env, 54, "用户54", sh_at(2026, 12, 18, 8, 5, 0)).await;

    let order1 = insert_order(
        &env,
        1,
        51,
        "paid",
        sh_at(2026, 12, 19, 9, 0, 0),
        Some(sh_at(2026, 12, 19, 9, 0, 0)),
        &[(p1, s1, 100_000, 1)],
    )
    .await;
    let order2 = insert_order(
        &env,
        2,
        52,
        "paid",
        sh_at(2026, 12, 19, 9, 10, 0),
        Some(sh_at(2026, 12, 19, 9, 10, 0)),
        &[(p3, s3, 200_000, 1)],
    )
    .await;
    let order4 = insert_order(
        &env,
        4,
        54,
        "paid",
        sh_at(2026, 12, 19, 9, 20, 0),
        Some(sh_at(2026, 12, 19, 9, 20, 0)),
        &[(p2, s2, 80_000, 1)],
    )
    .await;

    // 全量角色基线：380,000
    let (status, all_body) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "all overview failed: {all_body}");
    assert_eq!(all_body["scope"], "all");
    assert_eq!(all_body["scope_locked"], false);
    assert_eq!(all_body["metrics"]["gmv"].as_i64(), Some(380_000));

    // 角色授权仅「外套」分类
    let cat_op = 702i64;
    set_role_scope(&env, cat_op, READ, "category", vec![9002]).await;

    let (status, cat_body) = get(
        &env,
        cat_op,
        READ,
        "/admin/analytics/overview?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "cat overview failed: {cat_body}");
    assert_eq!(cat_body["scope"], "category");
    assert_eq!(cat_body["scope_label"], "指定分类");
    assert_eq!(cat_body["scope_locked"], true);
    assert_eq!(cat_body["scope_category_ids"], json!([9002]));
    // 仅外套订单：100,000 + 80,000 = 180,000
    assert_eq!(cat_body["metrics"]["gmv"].as_i64(), Some(180_000));
    assert_eq!(cat_body["metrics"]["paid_orders"].as_i64(), Some(2));
    assert_eq!(cat_body["metrics"]["order_users"].as_i64(), Some(2));
    assert_eq!(
        cat_body["metrics"]["conversion_rate_bps"].as_i64(),
        Some(10_000)
    );
    assert_eq!(cat_body["metrics"]["new_users"].as_i64(), Some(1));
    assert_eq!(cat_body["freshness"]["cache_mode"], "scoped_live");
    assert_eq!(cat_body["freshness"]["status"], "summary");
    assert_eq!(cat_body["freshness"]["status_label"], "实时缓存");
    assert_eq!(cat_body["trend"][0]["gmv"].as_i64(), Some(180_000));

    // 显式携带与角色一致的 scope 参数允许
    let (status, same_scope) = get(
        &env,
        cat_op,
        READ,
        "/admin/analytics/overview?start=2026-12-19&end=2026-12-19&scope=category",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "same scope failed: {same_scope}");
    assert_eq!(same_scope["scope"], "category");

    // ANL-E-11：指定分类角色切换范围=全部 → 403，不返回部分数据
    let (status, e11) = get(
        &env,
        cat_op,
        READ,
        "/admin/analytics/overview?start=2026-12-19&end=2026-12-19&scope=all",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "e11 should be 403: {e11}");
    assert_eq!(e11["code"], "FORBIDDEN");
    assert!(e11["message"].as_str().unwrap().contains("越权"));
    assert_eq!(e11["details"]["requested_scope"], "all");
    assert_eq!(e11["details"]["allowed_scope"], "category");
    assert!(e11.get("metrics").is_none());
    assert!(e11.get("trend").is_none());
    let denied = logs_for(&env, cat_op, "analytics.overview").await;
    assert_eq!(denied.len(), 1);
    assert_eq!(denied[0].module, "analytics");
    assert_eq!(denied[0].result, 0);
    assert_eq!(denied[0].error_code.as_deref(), Some("FORBIDDEN"));
    assert_eq!(denied[0].after.as_ref().unwrap()["reason"], "scope_denied");

    // 商品页同范围：仅外套 2 个商品，销售额合计 = 180,000
    let (status, cat_goods) = get(
        &env,
        cat_op,
        READ,
        "/admin/analytics/goods?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "cat goods failed: {cat_goods}");
    assert_eq!(cat_goods["total"].as_i64(), Some(2));
    assert_eq!(cat_goods["scope"], "category");
    let goods_items = cat_goods["items"].as_array().unwrap();
    assert!(goods_items.iter().all(|item| item["category_id"] == 9002));
    let goods_sum: i64 = goods_items
        .iter()
        .map(|item| item["sales_amount"].as_i64().unwrap())
        .sum();
    assert_eq!(goods_sum, 180_000);
    let goods_ids: Vec<i64> = goods_items
        .iter()
        .map(|item| item["goods_id"].as_i64().unwrap())
        .collect();
    assert!(goods_ids.contains(&p1));
    assert!(goods_ids.contains(&p2));
    assert!(!goods_ids.contains(&p3));

    // 下钻未授权分类 → 403；商品范围越权同样 403
    let (status, denied_goods) = get(
        &env,
        cat_op,
        READ,
        "/admin/analytics/goods?start=2026-12-19&end=2026-12-19&category_id=9003",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(denied_goods["code"], "FORBIDDEN");
    let denied_goods_logs = logs_for(&env, cat_op, "analytics.goods").await;
    assert!(denied_goods_logs.iter().any(|row| row.result == 0
        && row
            .after
            .as_ref()
            .map(|v| v["reason"] == "category_scope_denied")
            .unwrap_or(false)));
    let (status, _) = get(
        &env,
        cat_op,
        READ,
        "/admin/analytics/goods?start=2026-12-19&end=2026-12-19&scope=all",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, cat_drill) = get(
        &env,
        cat_op,
        READ,
        "/admin/analytics/goods?start=2026-12-19&end=2026-12-19&category_id=9002",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(cat_drill["total"].as_i64(), Some(2));

    // 分类页范围过滤：一级仅返回祖先根（scope_limited），二级仅授权分类
    let (status, cat_list) = get(
        &env,
        cat_op,
        READ,
        "/admin/analytics/category?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "cat list failed: {cat_list}");
    assert_eq!(cat_list["total"].as_i64(), Some(1));
    let cat_row = &cat_list["items"][0];
    assert_eq!(cat_row["category_id"].as_i64(), Some(9001));
    assert_eq!(cat_row["scope_limited"], true);
    assert_eq!(cat_row["sales_amount"].as_i64(), Some(180_000));
    assert_eq!(cat_row["goods_count"].as_i64(), Some(2));
    let (status, cat_l2) = get(
        &env,
        cat_op,
        READ,
        "/admin/analytics/category?start=2026-12-19&end=2026-12-19&level=2&parent_id=9001",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(cat_l2["total"].as_i64(), Some(1));
    assert_eq!(cat_l2["items"][0]["category_id"].as_i64(), Some(9002));
    assert_eq!(cat_l2["items"][0]["sales_amount"].as_i64(), Some(180_000));
    assert_eq!(cat_l2["items"][0]["scope_limited"], false);
    let (status, cat_denied) = get(
        &env,
        cat_op,
        READ,
        "/admin/analytics/category?start=2026-12-19&end=2026-12-19&level=2&parent_id=9003",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(cat_denied["code"], "FORBIDDEN");

    // 用户分析页范围一致
    let (status, cat_users) = get(
        &env,
        cat_op,
        READ,
        "/admin/analytics/users?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "cat users failed: {cat_users}");
    assert_eq!(cat_users["summary"]["new_users"].as_i64(), Some(1));
    assert_eq!(cat_users["summary"]["gmv"].as_i64(), Some(180_000));
    assert_eq!(cat_users["summary"]["paying_users"].as_i64(), Some(2));

    // 仅本人范围：凭发货人 / 操作日志归属订单
    let self_op = 703i64;
    set_role_scope(&env, self_op, READ, "self", vec![]).await;
    sqlx::query(
        "INSERT INTO shipment (order_id, company, tracking_no, shipped_by, shipped_at) \
         VALUES ($1, 'SF', 'SF1234567890', $2, $3)",
    )
    .bind(order2.id)
    .bind(self_op)
    .bind(sh_at(2026, 12, 19, 9, 30, 0))
    .execute(&env.pool)
    .await
    .expect("insert shipment fixture");
    sqlx::query(
        "INSERT INTO order_log (order_id, action, operator_type, operator_id, operator_name, created_at) \
         VALUES ($1, 'ship', 'admin', $2, '本人操作人', $3)",
    )
    .bind(order4.id)
    .bind(self_op)
    .bind(sh_at(2026, 12, 19, 9, 35, 0))
    .execute(&env.pool)
    .await
    .expect("insert order_log fixture");

    let (status, self_body) = get(
        &env,
        self_op,
        READ,
        "/admin/analytics/overview?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "self overview failed: {self_body}");
    assert_eq!(self_body["scope"], "self");
    assert_eq!(self_body["scope_label"], "仅本人");
    assert_eq!(self_body["scope_locked"], true);
    assert_eq!(self_body["metrics"]["gmv"].as_i64(), Some(280_000));
    assert_eq!(self_body["metrics"]["paid_orders"].as_i64(), Some(2));
    assert_eq!(self_body["metrics"]["order_users"].as_i64(), Some(2));
    assert_eq!(self_body["stock_turnover"]["available"], false);
    assert_eq!(
        self_body["stock_turnover"]["source"],
        "unavailable_for_self_scope"
    );
    assert_eq!(self_body["freshness"]["cache_mode"], "scoped_live");

    let (status, self_goods) = get(
        &env,
        self_op,
        READ,
        "/admin/analytics/goods?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "self goods failed: {self_goods}");
    assert_eq!(self_goods["total"].as_i64(), Some(2));
    let self_ids: Vec<i64> = self_goods["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["goods_id"].as_i64().unwrap())
        .collect();
    assert!(self_ids.contains(&p2));
    assert!(self_ids.contains(&p3));
    assert!(!self_ids.contains(&p1));
    let self_sum: i64 = self_goods["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["sales_amount"].as_i64().unwrap())
        .sum();
    assert_eq!(self_sum, 280_000);

    let (status, self_e11) = get(
        &env,
        self_op,
        READ,
        "/admin/analytics/overview?start=2026-12-19&end=2026-12-19&scope=category",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(self_e11["details"]["allowed_scope"], "self");

    // 非法的 scope 参数 → 400 SCOPE_INVALID
    let (status, bad_scope) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-19&end=2026-12-19&scope=team",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_scope["code"], "SCOPE_INVALID");
    assert_eq!(bad_scope["field"], "scope");

    // 订购单归属数据自检
    assert_eq!(all_body["metrics"]["gmv"].as_i64(), Some(380_000));
    assert_ne!(order1.id, order2.id);
    assert_ne!(order2.id, order4.id);
}

// ---------------- ANL-E-18 角色范围配置与日志（不支持行级自定义） ----------------

#[tokio::test]
async fn anl_e18_role_scope_config_and_audit_logs() {
    let Some(env) = setup_env().await else { return };
    insert_category_node(&env, 9901, "服饰", 1, None).await;
    insert_category_node(&env, 9902, "外套", 2, Some(9901)).await;
    let admin_op = 706i64;
    let admin_perms = "role:write,analytics:read";
    let target_op = 708i64;
    let role_id = set_role_scope(&env, target_op, READ, "all", vec![]).await;
    // 清掉 fixture 行以验证未配置默认全部
    sqlx::query("DELETE FROM analytics_role_scope WHERE role_id = $1")
        .bind(role_id)
        .execute(&env.pool)
        .await
        .unwrap();

    // 列表：未配置默认 all；超管固定全部；说明不支持行级自定义
    let (status, scopes) = get(&env, target_op, READ, "/admin/analytics/scopes").await;
    assert_eq!(status, StatusCode::OK, "scopes failed: {scopes}");
    let items = scopes["items"].as_array().unwrap();
    let super_item = items
        .iter()
        .find(|item| item["role_code"] == "super_admin")
        .unwrap();
    assert_eq!(super_item["data_scope"], "all");
    assert_eq!(super_item["locked"], false);
    assert_eq!(super_item["configured"], false);
    let target_item = items
        .iter()
        .find(|item| item["role_id"].as_i64() == Some(role_id))
        .unwrap();
    assert_eq!(target_item["data_scope"], "all");
    assert_eq!(target_item["configured"], false);
    assert!(scopes["notes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|note| note.as_str().unwrap().contains("不支持行级自定义")));
    assert!(scopes["notes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|note| note.as_str().unwrap().contains("超管固定为全部范围")));

    // 无 read/role:write 的账号访问范围配置 → 403
    let (status, _) = get(&env, 709, "", "/admin/analytics/scopes").await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // ANL-E-18：行级自定义字段 / row 范围一律拒绝，范围不变
    for body in [
        json!({ "data_scope": "row", "user_ids": [1, 2] }),
        json!({ "data_scope": "category", "category_ids": [9902], "user_ids": [1] }),
        json!({ "data_scope": "custom", "order_ids": [1] }),
    ] {
        let (status, rejected) = api(
            &env,
            admin_op,
            admin_perms,
            Method::PUT,
            &format!("/admin/analytics/roles/{role_id}/scope"),
            Some(body.clone()),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "body={body} resp={rejected}"
        );
        assert_eq!(rejected["code"], "ROW_LEVEL_SCOPE_NOT_SUPPORTED");
        assert!(rejected["message"]
            .as_str()
            .unwrap()
            .contains("不支持行级自定义"));
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*)::bigint FROM analytics_role_scope WHERE role_id = $1"
        )
        .bind(role_id)
        .fetch_one(&env.pool)
        .await
        .unwrap(),
        0
    );

    // 缺少 role:write 的账号提交范围配置 → 403 并写失败日志
    let (status, no_perm) = api(
        &env,
        target_op,
        READ,
        Method::PUT,
        &format!("/admin/analytics/roles/{role_id}/scope"),
        Some(json!({ "data_scope": "all" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{no_perm}");
    let denied = logs_for(&env, target_op, "analytics.scope_change").await;
    assert_eq!(denied.len(), 1);
    assert_eq!(denied[0].result, 0);
    assert_eq!(denied[0].error_code.as_deref(), Some("FORBIDDEN"));

    // 合法切换为指定分类：写范围变更日志（含变更前后范围）
    let (status, updated) = api(
        &env,
        admin_op,
        admin_perms,
        Method::PUT,
        &format!("/admin/analytics/roles/{role_id}/scope"),
        Some(
            json!({ "data_scope": "category", "category_ids": [9902], "reason": "类目运营仅外套" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "update scope failed: {updated}");
    assert_eq!(updated["changed"], true);
    assert_eq!(updated["before_scope"], "all");
    assert_eq!(updated["before_category_ids"], json!([]));
    assert_eq!(updated["role"]["role_id"].as_i64(), Some(role_id));
    assert_eq!(updated["role"]["data_scope"], "category");
    assert_eq!(updated["role"]["data_scope_label"], "指定分类");
    assert_eq!(updated["role"]["category_ids"], json!([9902]));
    assert_eq!(updated["role"]["locked"], true);
    assert_eq!(updated["role"]["configured"], true);
    assert_eq!(updated["role"]["updated_by"].as_i64(), Some(admin_op));

    let change_logs = logs_for(&env, admin_op, "analytics.scope_change").await;
    assert_eq!(change_logs.len(), 1);
    assert_eq!(change_logs[0].result, 1);
    assert_eq!(change_logs[0].module, "analytics");
    assert_eq!(
        change_logs[0].object_id.as_deref(),
        Some(role_id.to_string().as_str())
    );
    let before = change_logs[0].before.as_ref().unwrap();
    let after = change_logs[0].after.as_ref().unwrap();
    assert_eq!(before["data_scope"], "all");
    assert_eq!(before["category_ids"], json!([]));
    assert_eq!(after["data_scope"], "category");
    assert_eq!(after["category_ids"], json!([9902]));
    assert_eq!(after["reason"], "类目运营仅外套");

    // 生效：目标角色按分类范围查看
    let (status, scoped) = get(
        &env,
        target_op,
        READ,
        "/admin/analytics/overview?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "scoped overview failed: {scoped}");
    assert_eq!(scoped["scope"], "category");
    assert_eq!(scoped["scope_category_ids"], json!([9902]));
    let (status, denied_all) = get(
        &env,
        target_op,
        READ,
        "/admin/analytics/overview?start=2026-12-19&end=2026-12-19&scope=all",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(denied_all["details"]["allowed_scope"], "category");

    // 切回全部：changed=true，before=category / after=all，写第二条日志
    let (status, restored) = api(
        &env,
        admin_op,
        admin_perms,
        Method::PUT,
        &format!("/admin/analytics/roles/{role_id}/scope"),
        Some(json!({ "data_scope": "all", "reason": "恢复全部" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "restore scope failed: {restored}");
    assert_eq!(restored["changed"], true);
    assert_eq!(restored["before_scope"], "category");
    assert_eq!(restored["before_category_ids"], json!([9902]));
    assert_eq!(restored["role"]["data_scope"], "all");
    assert_eq!(restored["role"]["locked"], false);
    let change_logs = logs_for(&env, admin_op, "analytics.scope_change").await;
    assert_eq!(change_logs.len(), 2);
    let second_after = change_logs[1].after.as_ref().unwrap();
    assert_eq!(
        change_logs[1].before.as_ref().unwrap()["data_scope"],
        "category"
    );
    assert_eq!(second_after["data_scope"], "all");
    assert_eq!(second_after["reason"], "恢复全部");

    let (status, unscoped) = get(
        &env,
        target_op,
        READ,
        "/admin/analytics/overview?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(unscoped["scope"], "all");

    // 切换为仅本人
    let (status, self_body) = api(
        &env,
        admin_op,
        admin_perms,
        Method::PUT,
        &format!("/admin/analytics/roles/{role_id}/scope"),
        Some(json!({ "data_scope": "self", "reason": "仅本人" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "self scope failed: {self_body}");
    assert_eq!(self_body["role"]["data_scope"], "self");
    assert_eq!(self_body["role"]["locked"], true);
    assert_eq!(self_body["role"]["category_ids"], json!([]));

    // 参数与边界校验
    let (status, missing_cats) = api(
        &env,
        admin_op,
        admin_perms,
        Method::PUT,
        &format!("/admin/analytics/roles/{role_id}/scope"),
        Some(json!({ "data_scope": "category" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(missing_cats["field"], "category_ids");
    let (status, empty_cats) = api(
        &env,
        admin_op,
        admin_perms,
        Method::PUT,
        &format!("/admin/analytics/roles/{role_id}/scope"),
        Some(json!({ "data_scope": "category", "category_ids": [] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(empty_cats["field"], "category_ids");
    let (status, unknown_cat) = api(
        &env,
        admin_op,
        admin_perms,
        Method::PUT,
        &format!("/admin/analytics/roles/{role_id}/scope"),
        Some(json!({ "data_scope": "category", "category_ids": [999_999] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(unknown_cat["message"], "包含不存在的分类");
    let (status, all_with_cats) = api(
        &env,
        admin_op,
        admin_perms,
        Method::PUT,
        &format!("/admin/analytics/roles/{role_id}/scope"),
        Some(json!({ "data_scope": "all", "category_ids": [9902] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(all_with_cats["field"], "category_ids");
    let (status, bad_scope) = api(
        &env,
        admin_op,
        admin_perms,
        Method::PUT,
        &format!("/admin/analytics/roles/{role_id}/scope"),
        Some(json!({ "data_scope": "team" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_scope["code"], "SCOPE_INVALID");
    let (status, super_fixed) = api(
        &env,
        admin_op,
        admin_perms,
        Method::PUT,
        "/admin/analytics/roles/1/scope",
        Some(json!({ "data_scope": "category", "category_ids": [9902] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(super_fixed["field"], "role_id");
    assert!(super_fixed["message"]
        .as_str()
        .unwrap()
        .contains("超管固定为全部数据范围"));
    let (status, not_found) = api(
        &env,
        admin_op,
        admin_perms,
        Method::PUT,
        "/admin/analytics/roles/999999/scope",
        Some(json!({ "data_scope": "all" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(not_found["code"], "ROLE_NOT_FOUND");

    // 列表反映最新配置
    let (status, scopes_after) = get(&env, admin_op, admin_perms, "/admin/analytics/scopes").await;
    assert_eq!(status, StatusCode::OK);
    let target_item = scopes_after["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["role_id"].as_i64() == Some(role_id))
        .unwrap()
        .clone();
    assert_eq!(target_item["data_scope"], "self");
    assert_eq!(target_item["configured"], true);
    assert_eq!(target_item["updated_by"].as_i64(), Some(admin_op));
    assert_eq!(target_item["locked"], true);

    // 超管始终全部范围
    let super_token = env.auth_token(710, "super_admin").await;
    let _ = super_token;
    let (status, super_view) = get(
        &env,
        710,
        "super_admin",
        "/admin/analytics/overview?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(super_view["scope"], "all");
}

// ---------------- ANL-N-13 空日空态 + ANL-E-10 分母为 0 ----------------

#[tokio::test]
async fn anl_n13_empty_day_and_e10_zero_denominator() {
    let Some(env) = setup_env().await else { return };
    insert_category_node(&env, 9001, "服饰", 1, None).await;
    let (spu, sku) = insert_product_sku(&env, 9701, "空态商品", "SPU9701", Some(9001)).await;
    let order = insert_order(
        &env,
        1,
        61,
        "paid",
        sh_at(2026, 12, 18, 10, 0, 0),
        Some(sh_at(2026, 12, 18, 10, 0, 0)),
        &[(spu, sku, 100_000, 1)],
    )
    .await;
    let empty_batch = env
        .analytics
        .run_daily_batch_for(day(2026, 12, 17))
        .await
        .expect("batch empty day");
    assert_eq!(empty_batch.status, "success");
    let batch_18 = env
        .analytics
        .run_daily_batch_for(day(2026, 12, 18))
        .await
        .expect("batch 12-18");
    assert_eq!(batch_18.status, "success");
    // 当日无支付，仅有对历史订单的退款（退款成功时间归今日）
    insert_whole_refund(&env, 1, order.id, 20_000, sh_at(2026, 12, 19, 9, 0, 0)).await;

    // ANL-E-10：当日无支付 → 客单价与退款率分母为 0 → null（前端显示「—」），无 NaN / ∞
    let (status, today_body) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "today overview failed: {today_body}"
    );
    let metrics = &today_body["metrics"];
    assert_eq!(today_body["empty"], false);
    assert_eq!(metrics["gmv"].as_i64(), Some(0));
    assert_eq!(metrics["paid_orders"].as_i64(), Some(0));
    assert_eq!(metrics["refund_amount"].as_i64(), Some(20_000));
    assert_eq!(metrics["refund_orders"].as_i64(), Some(1));
    assert_eq!(metrics["net_gmv"].as_i64(), Some(-20_000));
    assert_eq!(metrics["avg_order_amount"], Value::Null);
    assert_eq!(metrics["refund_rate_bps"], Value::Null);
    assert_eq!(metrics["conversion_rate_bps"], Value::Null);
    let serialized = today_body.to_string();
    assert!(!serialized.contains("NaN"));
    assert!(!serialized.contains("Infinity"));
    assert_eq!(today_body["trend"][0]["has_data"], true);
    assert_eq!(today_body["trend"][0]["gmv"].as_i64(), Some(0));
    assert_eq!(today_body["trend"][0]["net_gmv"].as_i64(), Some(-20_000));

    // ANL-N-13：区间内某日无订单 → 该日空态（has_data=false、指标 null 而非 0）
    let (status, empty_day) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-17&end=2026-12-17",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "empty day failed: {empty_day}");
    assert_eq!(empty_day["empty"], true);
    let empty_metrics = empty_day["metrics"].as_object().unwrap();
    assert!(empty_metrics.len() >= 16);
    assert!(
        empty_metrics.values().all(Value::is_null),
        "空态指标应全部为 null: {empty_metrics:?}"
    );
    assert_eq!(empty_day["trend"][0]["date"], "2026-12-17");
    assert_eq!(empty_day["trend"][0]["has_data"], false);
    assert_eq!(empty_day["trend"][0]["gmv"], Value::Null);
    assert_eq!(empty_day["trend"][0]["refund_amount"], Value::Null);
    assert_eq!(empty_day["trend"][0]["net_gmv"], Value::Null);
    assert_eq!(empty_day["trend"][0]["missing"], false);
    assert_eq!(empty_day["freshness"]["status"], "summary");
    // 顶部标签展示最新成功批次（12-18），趋势点批次为当日 20261217
    assert_eq!(
        empty_day["freshness"]["status_label"],
        "已汇总 · 批次 20261218"
    );
    assert_eq!(empty_day["trend"][0]["batch_no"], "20261217");
    assert_eq!(empty_day["freshness"]["partial_missing"], false);
    // T+1 跑批确实为无订单日写入零值行（非缺数）
    let zero_day: (i64, i64) =
        sqlx::query_as("SELECT gmv, paid_orders FROM stat_daily WHERE stat_date = '2026-12-17'")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(zero_day, (0, 0));

    // 区间同时包含无订单日与有订单日：无订单日仍为 null，有订单日展示真实值
    let (status, mixed) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-17&end=2026-12-18",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "mixed range failed: {mixed}");
    let trend = mixed["trend"].as_array().unwrap();
    assert_eq!(trend.len(), 2);
    assert_eq!(trend[0]["date"], "2026-12-17");
    assert_eq!(trend[0]["has_data"], false);
    assert_eq!(trend[0]["gmv"], Value::Null);
    assert_eq!(trend[1]["date"], "2026-12-18");
    assert_eq!(trend[1]["has_data"], true);
    assert_eq!(trend[1]["gmv"].as_i64(), Some(100_000));
    assert_eq!(mixed["metrics"]["gmv"].as_i64(), Some(100_000));
    assert_eq!(mixed["metrics"]["paid_orders"].as_i64(), Some(1));
    assert_eq!(mixed["metrics"]["avg_order_amount"].as_i64(), Some(100_000));
    assert_eq!(mixed["metrics"]["refund_amount"].as_i64(), Some(0));
    assert_eq!(mixed["metrics"]["refund_rate_bps"].as_i64(), Some(0));
    assert_eq!(mixed["metrics"]["order_users"].as_i64(), Some(1));
    assert_eq!(
        mixed["metrics"]["conversion_rate_bps"].as_i64(),
        Some(10_000)
    );
    assert_eq!(mixed["freshness"]["partial_missing"], false);
    assert_eq!(mixed["freshness"]["missing_dates"], json!([]));
}

// ---------------- ANL-N-14 口径版本：历史不自动重算并标注旧版本 ----------------

#[tokio::test]
async fn anl_n14_cal_version_history_not_recomputed() {
    let Some(mut env) = setup_env().await else {
        return;
    };
    insert_category_node(&env, 9001, "服饰", 1, None).await;
    let (spu, sku) = insert_product_sku(&env, 9801, "口径商品", "SPU9801", Some(9001)).await;
    insert_order(
        &env,
        1,
        71,
        "paid",
        sh_at(2026, 12, 10, 10, 0, 0),
        Some(sh_at(2026, 12, 10, 10, 0, 0)),
        &[(spu, sku, 500_000, 1)],
    )
    .await;
    let batch = env
        .analytics
        .run_daily_batch_for(day(2026, 12, 10))
        .await
        .expect("batch v1");
    assert_eq!(batch.status, "success");
    // 批后再补一笔 12-10 订单，v2 上线后历史 v1 不自动重算
    insert_order(
        &env,
        2,
        72,
        "paid",
        sh_at(2026, 12, 10, 12, 0, 0),
        Some(sh_at(2026, 12, 10, 12, 0, 0)),
        &[(spu, sku, 100_000, 1)],
    )
    .await;

    // 口径升级到 v2
    env.set_analytics_cal_version("v2");

    let (status, hist) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-10&end=2026-12-10",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "hist failed: {hist}");
    assert_eq!(hist["metrics"]["gmv"].as_i64(), Some(500_000));
    assert_eq!(hist["cal_version"], "v2");
    assert_eq!(hist["cal_versions"], json!(["v1"]));
    assert_eq!(hist["legacy_cal_version"], true);
    assert_eq!(hist["trend"][0]["cal_version"], "v1");
    assert_eq!(hist["trend"][0]["gmv"].as_i64(), Some(500_000));
    assert_eq!(hist["freshness"]["cal_version"], "v2");
    assert_eq!(hist["freshness"]["cal_versions"], json!(["v1"]));
    assert_eq!(hist["freshness"]["legacy_cal_version"], true);
    assert_eq!(hist["freshness"]["batch_no"], "20261210");
    let row: (i64, String) =
        sqlx::query_as("SELECT gmv, cal_version FROM stat_daily WHERE stat_date = '2026-12-10'")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(row, (500_000, "v1".to_string()));

    // v2 新数据（12-11）按新版本落表，v1 历史行保持不变
    insert_order(
        &env,
        3,
        73,
        "paid",
        sh_at(2026, 12, 11, 10, 0, 0),
        Some(sh_at(2026, 12, 11, 10, 0, 0)),
        &[(spu, sku, 700_000, 1)],
    )
    .await;
    let batch_v2 = env
        .analytics
        .run_daily_batch_for(day(2026, 12, 11))
        .await
        .expect("batch v2");
    assert_eq!(batch_v2.status, "success");
    let v2_row: (i64, String) =
        sqlx::query_as("SELECT gmv, cal_version FROM stat_daily WHERE stat_date = '2026-12-11'")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(v2_row, (700_000, "v2".to_string()));

    let (status, mixed) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-10&end=2026-12-11",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "mixed versions failed: {mixed}");
    assert_eq!(mixed["metrics"]["gmv"].as_i64(), Some(1_200_000));
    assert_eq!(mixed["cal_versions"], json!(["v1", "v2"]));
    assert_eq!(mixed["legacy_cal_version"], true);
    assert_eq!(mixed["freshness"]["cal_versions"], json!(["v1", "v2"]));
    assert_eq!(mixed["freshness"]["legacy_cal_version"], true);
    assert_eq!(mixed["trend"][0]["cal_version"], "v1");
    assert_eq!(mixed["trend"][0]["gmv"].as_i64(), Some(500_000));
    assert_eq!(mixed["trend"][1]["cal_version"], "v2");
    assert_eq!(mixed["trend"][1]["gmv"].as_i64(), Some(700_000));

    // 纯 v2 区间不标旧版本
    let (status, only_v2) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-11&end=2026-12-11",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(only_v2["cal_versions"], json!(["v2"]));
    assert_eq!(only_v2["legacy_cal_version"], false);
    assert_eq!(only_v2["freshness"]["legacy_cal_version"], false);
    assert_eq!(only_v2["trend"][0]["cal_version"], "v2");

    // 今日实时查询按当前版本 v2 计算
    let (status, today_body) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(today_body["cal_version"], "v2");
    assert_eq!(today_body["freshness"]["cal_versions"], json!(["v2"]));
    assert_eq!(today_body["freshness"]["legacy_cal_version"], false);
    assert_eq!(today_body["trend"][0]["cal_version"], "v2");

    // 历史 v1 行仍未重算
    let still: (i64, String) =
        sqlx::query_as("SELECT gmv, cal_version FROM stat_daily WHERE stat_date = '2026-12-10'")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(still, (500_000, "v1".to_string()));
}

// ---------------- ANL-N-15 佣金口径 + ANL-DST-01..05 ----------------

#[tokio::test]
async fn anl_n15_and_dst01_dst05_commission_and_distributors() {
    let Some(env) = setup_env().await else { return };
    insert_category_node(&env, 8801, "服饰", 1, None).await;
    let (spu, sku) = insert_product_sku(&env, 8802, "分销商品", "SPU8802", Some(8801)).await;
    insert_user_at(&env, 11, "分销员甲", sh_at(2026, 12, 1, 8, 0, 0)).await;
    insert_user_at(&env, 12, "分销员乙", sh_at(2026, 12, 1, 8, 5, 0)).await;
    insert_distributor(&env, 21, 11, "DIST0001", sh_at(2026, 12, 17, 10, 0, 0)).await;
    insert_distributor(&env, 22, 12, "DIST0002", sh_at(2026, 12, 18, 11, 0, 0)).await;

    let order_a = insert_order(
        &env,
        21,
        31,
        "paid",
        sh_at(2026, 12, 18, 10, 0, 0),
        Some(sh_at(2026, 12, 18, 10, 0, 0)),
        &[(spu, sku, 1_000_000, 1)],
    )
    .await;
    let order_b = insert_order(
        &env,
        22,
        32,
        "paid",
        sh_at(2026, 12, 18, 11, 0, 0),
        Some(sh_at(2026, 12, 18, 11, 0, 0)),
        &[(spu, sku, 500_000, 1)],
    )
    .await;
    let order_c1 = insert_order(
        &env,
        23,
        33,
        "paid",
        sh_at(2026, 12, 19, 9, 0, 0),
        Some(sh_at(2026, 12, 19, 9, 0, 0)),
        &[(spu, sku, 600_000, 1)],
    )
    .await;
    let order_c2 = insert_order(
        &env,
        24,
        34,
        "paid",
        sh_at(2026, 12, 19, 9, 5, 0),
        Some(sh_at(2026, 12, 19, 9, 5, 0)),
        &[(spu, sku, 200_000, 1)],
    )
    .await;
    let order_c3 = insert_order(
        &env,
        25,
        35,
        "paid",
        sh_at(2026, 12, 19, 9, 10, 0),
        Some(sh_at(2026, 12, 19, 9, 10, 0)),
        &[(spu, sku, 100_000, 1)],
    )
    .await;
    let order_c4 = insert_order(
        &env,
        26,
        36,
        "paid",
        sh_at(2026, 12, 19, 9, 15, 0),
        Some(sh_at(2026, 12, 19, 9, 15, 0)),
        &[(spu, sku, 100_000, 1)],
    )
    .await;

    // 12-18（汇总表路径）
    insert_commission(
        &env,
        1,
        &order_a.order_no,
        21,
        31,
        1,
        200_000,
        "settled",
        0,
        0,
        0,
        sh_at(2026, 12, 18, 10, 5, 0),
    )
    .await;
    insert_commission(
        &env,
        2,
        &order_b.order_no,
        22,
        32,
        2,
        100_000,
        "pending",
        0,
        0,
        0,
        sh_at(2026, 12, 18, 11, 5, 0),
    )
    .await;
    // 12-19（今日实时路径）：已入账 2,419,000 / 待结算 324,000 / 回冲 62,000+50,000=112,000
    insert_commission(
        &env,
        3,
        &order_c1.order_no,
        21,
        33,
        1,
        2_419_000,
        "settled",
        0,
        0,
        0,
        sh_at(2026, 12, 19, 9, 1, 0),
    )
    .await;
    insert_commission(
        &env,
        4,
        &order_c2.order_no,
        22,
        34,
        2,
        324_000,
        "pending",
        0,
        0,
        0,
        sh_at(2026, 12, 19, 9, 6, 0),
    )
    .await;
    insert_commission(
        &env,
        5,
        &order_c3.order_no,
        21,
        35,
        1,
        62_000,
        "reversed",
        62_000,
        0,
        0,
        sh_at(2026, 12, 19, 9, 11, 0),
    )
    .await;
    // 待抵扣（offset）：只进回冲单列，不重复计入已入账/待结算/佣金支出
    insert_commission(
        &env,
        6,
        &order_c4.order_no,
        21,
        36,
        1,
        50_000,
        "offset",
        0,
        50_000,
        0,
        sh_at(2026, 12, 19, 9, 16, 0),
    )
    .await;

    let batch = env
        .analytics
        .run_daily_batch_for(day(2026, 12, 18))
        .await
        .expect("batch 12-18");
    assert_eq!(batch.status, "success");
    assert_eq!(
        row_count(&env, "stat_distributor_daily").await,
        2,
        "12-18 应写入 2 条分销员汇总（21/l1、22/l2）"
    );

    // 昨日（汇总表）：一级 200,000 + 二级 100,000
    let (status, yesterday) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-18&end=2026-12-18",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "yesterday failed: {yesterday}");
    assert_eq!(
        yesterday["metrics"]["commission_l1"].as_i64(),
        Some(200_000)
    );
    assert_eq!(
        yesterday["metrics"]["commission_l2"].as_i64(),
        Some(100_000)
    );
    assert_eq!(
        yesterday["metrics"]["commission_total"].as_i64(),
        Some(300_000)
    );
    assert_eq!(
        yesterday["metrics"]["commission_settled"].as_i64(),
        Some(200_000)
    );
    assert_eq!(
        yesterday["metrics"]["commission_pending"].as_i64(),
        Some(100_000)
    );
    assert_eq!(
        yesterday["metrics"]["commission_reversal"].as_i64(),
        Some(0)
    );

    // ANL-N-15：今日实时
    let (status, today_body) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "today failed: {today_body}");
    let m = &today_body["metrics"];
    assert_eq!(m["commission_settled"].as_i64(), Some(2_419_000));
    assert_eq!(m["commission_pending"].as_i64(), Some(324_000));
    assert_eq!(m["commission_l1"].as_i64(), Some(2_419_000));
    assert_eq!(m["commission_l2"].as_i64(), Some(324_000));
    assert_eq!(m["commission_reversal"].as_i64(), Some(112_000));
    assert_eq!(m["commission_total"].as_i64(), Some(2_743_000));
    assert_eq!(
        m["commission_total"].as_i64().unwrap(),
        m["commission_settled"].as_i64().unwrap() + m["commission_pending"].as_i64().unwrap()
    );
    assert_eq!(
        m["commission_total"].as_i64().unwrap(),
        m["commission_l1"].as_i64().unwrap() + m["commission_l2"].as_i64().unwrap()
    );

    // 与 04 佣金台账原表公式对账
    let (start_ts, end_ts) = (sh_at(2026, 12, 19, 0, 0, 0), sh_at(2026, 12, 20, 0, 0, 0));
    let ledger: (i64, i64, i64) = sqlx::query_as(
        "SELECT COALESCE(SUM(CASE WHEN status = 'settled' THEN amount - offset_amount ELSE 0 END), 0)::bigint, \
                COALESCE(SUM(CASE WHEN status = 'pending' THEN amount - reversed_amount ELSE 0 END), 0)::bigint, \
                COALESCE(SUM(reversed_amount + pending_offset), 0)::bigint \
         FROM commission_ledger WHERE created_at >= $1 AND created_at < $2",
    )
    .bind(start_ts)
    .bind(end_ts)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(ledger, (2_419_000, 324_000, 112_000));

    // 分销分析页（12-18 汇总表 + 12-19 实时）
    let (status, dist) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/distributors?start=2026-12-18&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "distributors failed: {dist}");
    let summary = &dist["summary"];
    // DST-01：分销员新增/累计
    assert_eq!(summary["distributor_total"].as_i64(), Some(2));
    assert_eq!(summary["distributor_new"].as_i64(), Some(1));
    // DST-02：一级/二级分列
    assert_eq!(summary["commission_l1"].as_i64(), Some(2_619_000));
    assert_eq!(summary["commission_l2"].as_i64(), Some(424_000));
    assert_eq!(summary["commission_total"].as_i64(), Some(3_043_000));
    // DST-03：已入账/待结算分列，待抵扣不重复计入
    assert_eq!(summary["settled_amount"].as_i64(), Some(2_619_000));
    assert_eq!(summary["pending_amount"].as_i64(), Some(424_000));
    assert_eq!(summary["pending_offset"].as_i64(), Some(50_000));
    assert_eq!(summary["reversal_amount"].as_i64(), Some(112_000));
    assert_eq!(summary["orders"].as_i64(), Some(6));
    assert_eq!(
        summary["commission_total"].as_i64().unwrap(),
        summary["settled_amount"].as_i64().unwrap() + summary["pending_amount"].as_i64().unwrap()
    );
    // 与总览同范围同口径
    let (status, range_overview) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-18&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        range_overview["metrics"]["commission_total"].as_i64(),
        summary["commission_total"].as_i64()
    );
    assert_eq!(
        range_overview["metrics"]["commission_reversal"].as_i64(),
        summary["reversal_amount"].as_i64()
    );
    assert_eq!(
        range_overview["metrics"]["commission_l1"].as_i64(),
        summary["commission_l1"].as_i64()
    );

    // DST-04：Top 榜（佣金、订单数、客单价）
    let top = dist["top"].as_array().unwrap();
    assert_eq!(top.len(), 2);
    assert_eq!(top[0]["rank"], 1);
    assert_eq!(top[0]["distributor_id"].as_i64(), Some(21));
    assert_eq!(top[0]["name"], "分销员甲");
    assert_eq!(top[0]["phone_masked"], "138****0000");
    assert_eq!(top[0]["dist_code"], "DIST0001");
    assert_eq!(top[0]["commission"].as_i64(), Some(2_619_000));
    assert_eq!(top[0]["orders"].as_i64(), Some(4));
    assert_eq!(top[0]["avg_order_amount"].as_i64(), Some(450_000));
    assert_eq!(top[0]["settled_amount"].as_i64(), Some(2_619_000));
    assert_eq!(top[0]["pending_amount"].as_i64(), Some(0));
    // DST-05：净额展示并标注回冲金额
    assert_eq!(top[0]["reversal_amount"].as_i64(), Some(112_000));
    assert_eq!(top[1]["rank"], 2);
    assert_eq!(top[1]["distributor_id"].as_i64(), Some(22));
    assert_eq!(top[1]["name"], "分销员乙");
    assert_eq!(top[1]["commission"].as_i64(), Some(424_000));
    assert_eq!(top[1]["orders"].as_i64(), Some(2));
    assert_eq!(top[1]["avg_order_amount"].as_i64(), Some(350_000));
    assert_eq!(top[1]["pending_amount"].as_i64(), Some(424_000));
    assert_eq!(top[1]["reversal_amount"].as_i64(), Some(0));

    // 明细行：净额与回冲字段
    let items = dist["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    let item_21 = items
        .iter()
        .find(|item| item["distributor_id"] == 21)
        .unwrap();
    assert_eq!(item_21["name"], "分销员甲");
    assert_eq!(item_21["levels"], json!([1]));
    assert_eq!(item_21["commission"].as_i64(), Some(2_619_000));
    assert_eq!(item_21["settled_amount"].as_i64(), Some(2_619_000));
    assert_eq!(item_21["pending_amount"].as_i64(), Some(0));
    assert_eq!(item_21["pending_offset"].as_i64(), Some(50_000));
    assert_eq!(item_21["reversal_amount"].as_i64(), Some(112_000));
    assert_eq!(item_21["orders"].as_i64(), Some(4));
    assert_eq!(item_21["gmv"].as_i64(), Some(1_800_000));
    assert_eq!(item_21["avg_order_amount"].as_i64(), Some(450_000));
    assert_eq!(item_21["has_data"], true);
    assert_eq!(item_21["cal_versions"], json!(["v1"]));
    let item_22 = items
        .iter()
        .find(|item| item["distributor_id"] == 22)
        .unwrap();
    assert_eq!(item_22["levels"], json!([2]));
    assert_eq!(item_22["commission"].as_i64(), Some(424_000));
    assert_eq!(item_22["pending_amount"].as_i64(), Some(424_000));
    assert_eq!(item_22["settled_amount"].as_i64(), Some(0));
    assert_eq!(item_22["gmv"].as_i64(), Some(700_000));
    assert_eq!(item_22["avg_order_amount"].as_i64(), Some(350_000));

    // 趋势逐日
    let trend = dist["trend"].as_array().unwrap();
    assert_eq!(trend.len(), 2);
    assert_eq!(trend[0]["date"], "2026-12-18");
    assert_eq!(trend[0]["commission_l1"].as_i64(), Some(200_000));
    assert_eq!(trend[0]["commission_l2"].as_i64(), Some(100_000));
    assert_eq!(trend[0]["commission_total"].as_i64(), Some(300_000));
    assert_eq!(trend[0]["settled_amount"].as_i64(), Some(200_000));
    assert_eq!(trend[0]["pending_amount"].as_i64(), Some(100_000));
    assert_eq!(trend[0]["reversal_amount"].as_i64(), Some(0));
    assert_eq!(trend[0]["has_data"], true);
    assert_eq!(trend[1]["date"], "2026-12-19");
    assert_eq!(trend[1]["commission_l1"].as_i64(), Some(2_419_000));
    assert_eq!(trend[1]["commission_l2"].as_i64(), Some(324_000));
    assert_eq!(trend[1]["commission_total"].as_i64(), Some(2_743_000));
    assert_eq!(trend[1]["settled_amount"].as_i64(), Some(2_419_000));
    assert_eq!(trend[1]["pending_amount"].as_i64(), Some(324_000));
    assert_eq!(trend[1]["reversal_amount"].as_i64(), Some(112_000));

    // top_limit / 关键字过滤
    let (status, top1) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/distributors?start=2026-12-18&end=2026-12-19&top_limit=1",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(top1["top"].as_array().unwrap().len(), 1);
    assert_eq!(top1["top"][0]["distributor_id"].as_i64(), Some(21));
    let (status, by_name) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/distributors?start=2026-12-18&end=2026-12-19&keyword=乙",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(by_name["total"].as_i64(), Some(1));
    assert_eq!(by_name["items"][0]["distributor_id"].as_i64(), Some(22));
    let (status, by_code) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/distributors?start=2026-12-18&end=2026-12-19&keyword=DIST0001",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(by_code["total"].as_i64(), Some(1));
    assert_eq!(by_code["items"][0]["distributor_id"].as_i64(), Some(21));
    let _ = order_c3.pay_amount;
}

// ---------------- ANL-N-16 归档数据仍可查并标注 ----------------

#[tokio::test]
async fn anl_n16_archived_data_queryable_with_label() {
    let Some(env) = setup_env().await else { return };
    insert_category_node(&env, 9702, "历史分类", 1, None).await;
    sqlx::query(
        "INSERT INTO stat_daily (stat_date, gmv, paid_orders, refund_amount, refund_orders, new_users, \
         order_users, batch_no, cal_version, created_at, updated_at) \
         VALUES (DATE '2023-01-15', 123456, 3, 0, 0, 0, 3, '20230115', 'v1', now(), now())",
    )
    .execute(&env.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO stat_daily (stat_date, gmv, paid_orders, refund_amount, refund_orders, new_users, \
         order_users, batch_no, cal_version, created_at, updated_at) \
         VALUES (DATE '2026-12-18', 999, 1, 0, 0, 0, 1, '20261218', 'v1', now(), now())",
    )
    .execute(&env.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO stat_goods_daily (stat_date, goods_id, sales_qty, sales_amount, refund_amount, \
         refund_qty, order_users, paid_orders, cal_version, updated_at) \
         VALUES (DATE '2023-01-15', 9701, 3, 123456, 0, 0, 3, 3, 'v1', now())",
    )
    .execute(&env.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO stat_category_daily (stat_date, category_id, sales_qty, sales_amount, refund_amount, \
         refund_qty, order_users, paid_orders, cal_version, updated_at) \
         VALUES (DATE '2023-01-15', 9702, 3, 123456, 0, 0, 3, 3, 'v1', now())",
    )
    .execute(&env.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO stat_user_daily (stat_date, new_users, active_users, repeat_users, new_gmv, old_gmv, \
         cal_version, updated_at) VALUES (DATE '2023-01-15', 2, 1, 0, 100, 0, 'v1', now())",
    )
    .execute(&env.pool)
    .await
    .unwrap();

    let archived = env
        .analytics
        .archive_expired_stats(fixed_now())
        .await
        .expect("archive stats");
    assert!(archived >= 4, "至少归档 4 张表的历史行，实际 {archived}");
    let cutoff: NaiveDate = sqlx::query_scalar("SELECT (DATE '2026-12-19' - 1095)::date")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(cutoff, day(2023, 12, 20));
    let old_archived: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT archived_at FROM stat_daily WHERE stat_date = '2023-01-15'")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert!(old_archived.is_some());
    let recent_archived: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT archived_at FROM stat_daily WHERE stat_date = '2026-12-18'")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert!(recent_archived.is_none());

    // 归档数据仍可查并标注
    let (status, body) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2023-01-15&end=2023-01-15",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "archived overview failed: {body}");
    assert_eq!(body["metrics"]["gmv"].as_i64(), Some(123_456));
    assert_eq!(body["metrics"]["paid_orders"].as_i64(), Some(3));
    assert_eq!(body["trend"][0]["archived"], true);
    assert_eq!(body["trend"][0]["gmv"].as_i64(), Some(123_456));
    assert_eq!(body["freshness"]["archived"], true);
    assert_eq!(body["freshness"]["archived_dates"], json!(["2023-01-15"]));

    let (status, goods) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/goods?start=2023-01-15&end=2023-01-15",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "archived goods failed: {goods}");
    assert_eq!(goods["items"][0]["goods_id"].as_i64(), Some(9701));
    assert_eq!(goods["items"][0]["archived"], true);
    assert_eq!(goods["items"][0]["cal_versions"], json!(["v1"]));

    let (status, category) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/category?start=2023-01-15&end=2023-01-15",
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "archived category failed: {category}"
    );
    assert_eq!(category["items"][0]["category_id"].as_i64(), Some(9702));
    assert_eq!(category["items"][0]["archived"], true);

    // 近期未过期数据不标注归档
    let (status, recent) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-18&end=2026-12-18",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(recent["freshness"]["archived"], false);
    assert_eq!(recent["freshness"]["archived_dates"], json!([]));
    assert_eq!(recent["trend"][0]["archived"], false);

    // meta 暴露归档边界与归档日期
    let (status, meta) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/meta?start=2023-01-15&end=2023-01-15",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "meta failed: {meta}");
    assert_eq!(meta["archived_dates"], json!(["2023-01-15"]));
    assert_eq!(meta["archive_cutoff_date"], "2023-12-20");
    assert_eq!(meta["retention"]["stat_days"], 1095);
}

// ---------------- ANL-N-17 商品维度退款率独立回归（维度退款额 ÷ 维度销售额） ----------------

#[tokio::test]
async fn anl_n17_goods_dimension_refund_rate() {
    let Some(env) = setup_env().await else { return };
    insert_user_at(&env, 111, "退款率用户甲", sh_at(2026, 12, 19, 8, 0, 0)).await;
    insert_user_at(&env, 112, "退款率用户乙", sh_at(2026, 12, 19, 8, 5, 0)).await;
    insert_category_node(&env, 7701, "服饰", 1, None).await;
    insert_category_node(&env, 7702, "外套", 2, Some(7701)).await;
    let (spu_a, sku_a) = insert_product_sku(&env, 7704, "商品A", "SPU7704", Some(7702)).await;
    let (spu_b, sku_b) = insert_product_sku(&env, 7705, "商品B", "SPU7705", Some(7701)).await;
    // 商品 A：销售额 1,000,000 分（10,000 元），退款 60,000 分；商品 B：销售额 500,000 分，无退款
    let order_a = insert_order(
        &env,
        501,
        111,
        "paid",
        sh_at(2026, 12, 19, 10, 0, 0),
        Some(sh_at(2026, 12, 19, 10, 0, 0)),
        &[(spu_a, sku_a, 1_000_000, 1)],
    )
    .await;
    insert_order(
        &env,
        502,
        112,
        "paid",
        sh_at(2026, 12, 19, 10, 5, 0),
        Some(sh_at(2026, 12, 19, 10, 5, 0)),
        &[(spu_b, sku_b, 500_000, 1)],
    )
    .await;
    let item_a = order_item_of(&env, order_a.id, sku_a).await;
    insert_after_sale_refund(
        &env,
        501,
        order_a.id,
        111,
        item_a,
        sku_a,
        1,
        60_000,
        sh_at(2026, 12, 19, 11, 0, 0),
    )
    .await;

    // 与 03 订单/退款原表对账：销售额 1,500,000、成功退款 60,000
    let raw_sales: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(oi.paid_amount), 0)::bigint FROM order_item oi \
         JOIN orders o ON o.id = oi.order_id \
         WHERE o.paid_at IS NOT NULL AND o.paid_at >= $1 AND o.paid_at < $2",
    )
    .bind(sh_at(2026, 12, 19, 0, 0, 0))
    .bind(sh_at(2026, 12, 20, 0, 0, 0))
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(raw_sales, 1_500_000);
    let raw_refund: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(amount), 0)::bigint FROM refund \
         WHERE status = 'success' AND refunded_at >= $1 AND refunded_at < $2",
    )
    .bind(sh_at(2026, 12, 19, 0, 0, 0))
    .bind(sh_at(2026, 12, 20, 0, 0, 0))
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(raw_refund, 60_000);

    // 商品分析：维度退款率按退款率降序，A = 600 bps（6.00%），B = 0 bps
    let (status, goods) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/goods?start=2026-12-19&end=2026-12-19&sort=refund_rate&order=desc",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "goods failed: {goods}");
    assert_eq!(goods["total"].as_i64(), Some(2));
    let items = goods["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["goods_id"].as_i64(), Some(7704));
    assert_eq!(items[0]["sales_amount"].as_i64(), Some(1_000_000));
    assert_eq!(items[0]["refund_amount"].as_i64(), Some(60_000));
    assert_eq!(items[0]["refund_qty"].as_i64(), Some(1));
    assert_eq!(items[0]["refund_rate_bps"].as_i64(), Some(600));
    assert_eq!(items[1]["goods_id"].as_i64(), Some(7705));
    assert_eq!(items[1]["sales_amount"].as_i64(), Some(500_000));
    assert_eq!(items[1]["refund_amount"].as_i64(), Some(0));
    assert_eq!(items[1]["refund_qty"].as_i64(), Some(0));
    assert_eq!(items[1]["refund_rate_bps"].as_i64(), Some(0));
    let goods_note = goods["note"].as_str().unwrap();
    assert!(goods_note.contains("商品退款率 = 商品退款额 ÷ 商品销售额"));
    assert!(goods_note.contains("与整体退款率口径不同"));
    let goods_defs = goods["definitions"].as_array().unwrap();
    let goods_rate_def = goods_defs
        .iter()
        .find(|item| item["code"] == "refund_rate")
        .expect("goods refund_rate definition");
    let goods_rate_text = goods_rate_def["definition"].as_str().unwrap();
    assert!(goods_rate_text.contains("退款金额 ÷ GMV"));
    assert!(goods_rate_text.contains("维度退款额 ÷ 维度销售额"));
    // 下钻外套分类仅含 A，仍为 600 bps
    let (status, drilled) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/goods?start=2026-12-19&end=2026-12-19&category_id=7702&sort=refund_rate&order=desc",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "drill failed: {drilled}");
    assert_eq!(drilled["total"].as_i64(), Some(1));
    assert_eq!(drilled["items"][0]["goods_id"].as_i64(), Some(7704));
    assert_eq!(drilled["items"][0]["refund_rate_bps"].as_i64(), Some(600));

    // 同一区间总览：整体退款率 = 60,000 ÷ 1,500,000 = 400 bps，不得用商品 A 的 600 bps 替代
    let (status, overview) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "overview failed: {overview}");
    assert_eq!(overview["metrics"]["gmv"].as_i64(), Some(1_500_000));
    assert_eq!(overview["metrics"]["refund_amount"].as_i64(), Some(60_000));
    assert_eq!(overview["metrics"]["net_gmv"].as_i64(), Some(1_440_000));
    assert_eq!(overview["metrics"]["refund_rate_bps"].as_i64(), Some(400));
    assert_ne!(
        overview["metrics"]["refund_rate_bps"].as_i64(),
        items[0]["refund_rate_bps"].as_i64()
    );
    let overview_defs = overview["definitions"].as_array().unwrap();
    let overview_rate_def = overview_defs
        .iter()
        .find(|item| item["code"] == "refund_rate")
        .expect("overview refund_rate definition");
    assert!(overview_rate_def["definition"]
        .as_str()
        .unwrap()
        .contains("维度退款额 ÷ 维度销售额"));

    // 分类页同口径：服饰（A+B）400 bps，外套（仅 A）600 bps，与商品/总览一致
    let (status, cat_l1) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/category?start=2026-12-19&end=2026-12-19&level=1",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "cat l1 failed: {cat_l1}");
    let root = cat_l1["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["category_id"].as_i64() == Some(7701))
        .expect("root category row")
        .clone();
    assert_eq!(root["sales_amount"].as_i64(), Some(1_500_000));
    assert_eq!(root["refund_amount"].as_i64(), Some(60_000));
    assert_eq!(root["refund_rate_bps"].as_i64(), Some(400));
    assert!(cat_l1["note"]
        .as_str()
        .unwrap()
        .contains("分类退款率 = 分类退款额 ÷ 分类销售额"));
    let (status, cat_l2) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/category?start=2026-12-19&end=2026-12-19&level=2&parent_id=7701",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "cat l2 failed: {cat_l2}");
    assert_eq!(cat_l2["items"][0]["category_id"].as_i64(), Some(7702));
    assert_eq!(cat_l2["items"][0]["sales_amount"].as_i64(), Some(1_000_000));
    assert_eq!(cat_l2["items"][0]["refund_amount"].as_i64(), Some(60_000));
    assert_eq!(cat_l2["items"][0]["refund_rate_bps"].as_i64(), Some(600));
}

// ---------------- ANL-OV-03 库存周转 ----------------

#[tokio::test]
async fn anl_ov03_stock_turnover_live_and_summary() {
    let Some(env) = setup_env().await else { return };
    insert_category_node(&env, 8601, "服饰", 1, None).await;
    let (_spu, sku) = insert_product_sku(&env, 8602, "库存商品", "SPU8602", Some(8601)).await;
    // 期初：12-01 入库 1000
    insert_inventory_ledger(
        &env,
        1,
        sku,
        "initial",
        1000,
        0,
        1000,
        0,
        0,
        sh_at(2026, 12, 1, 10, 0, 0),
    )
    .await;
    // 锁定 50（lock 不计入出库）；扣减 240（deduct 计入出库）
    insert_inventory_ledger(
        &env,
        2,
        sku,
        "lock",
        -50,
        1000,
        1000,
        0,
        50,
        sh_at(2026, 12, 19, 9, 0, 0),
    )
    .await;
    insert_inventory_ledger(
        &env,
        3,
        sku,
        "deduct",
        -240,
        1000,
        760,
        50,
        0,
        sh_at(2026, 12, 19, 9, 5, 0),
    )
    .await;

    let (status, body) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "overview failed: {body}");
    let turnover = &body["stock_turnover"];
    assert_eq!(turnover["available"], true);
    assert_eq!(turnover["period_days"].as_i64(), Some(14));
    assert_eq!(turnover["start"], "2026-12-06");
    assert_eq!(turnover["end"], "2026-12-19");
    assert_eq!(turnover["label"], "近 14 天");
    assert_eq!(turnover["out_qty"].as_i64(), Some(240));
    assert_eq!(turnover["begin_stock"].as_i64(), Some(1000));
    assert_eq!(turnover["end_stock"].as_i64(), Some(760));
    assert_eq!(turnover["avg_stock"].as_i64(), Some(880));
    // 周转率 = 240 / 880 = 27.27% → 2727 bps；周转天数 = 14 / 0.2727 = 51.33 天 → 513333
    assert_eq!(turnover["turnover_ratio_bps"].as_i64(), Some(2727));
    assert_eq!(turnover["turnover_days_bps"].as_i64(), Some(513_333));
    assert_eq!(turnover["source"], "inventory_ledger");
    // 口径定义随响应给出
    let definitions = body["definitions"].as_array().unwrap();
    let stock_def = definitions
        .iter()
        .find(|item| item["code"] == "stock_turnover")
        .unwrap();
    assert!(stock_def["definition"]
        .as_str()
        .unwrap()
        .contains("平均库存 =（期初库存 + 期末库存）÷ 2"));

    // 历史日期（T+1 汇总表路径）：12-18 期初/期末均为 1000，出库 0
    let batch = env
        .analytics
        .run_daily_batch_for(day(2026, 12, 18))
        .await
        .expect("batch 12-18");
    assert_eq!(batch.status, "success");
    let stat_stock: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT stock_out_qty, stock_avg, stock_begin, stock_end FROM stat_daily WHERE stat_date = '2026-12-18'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(stat_stock, (0, 1000, 1000, 1000));
    let (status, hist) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-18&end=2026-12-18",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "hist overview failed: {hist}");
    let hist_turnover = &hist["stock_turnover"];
    assert_eq!(hist_turnover["available"], true);
    assert_eq!(hist_turnover["source"], "stat_daily");
    assert_eq!(hist_turnover["start"], "2026-12-05");
    assert_eq!(hist_turnover["end"], "2026-12-18");
    assert_eq!(hist_turnover["period_days"].as_i64(), Some(14));
    assert_eq!(hist_turnover["out_qty"].as_i64(), Some(0));
    assert_eq!(hist_turnover["begin_stock"].as_i64(), Some(1000));
    assert_eq!(hist_turnover["end_stock"].as_i64(), Some(1000));
    assert_eq!(hist_turnover["avg_stock"].as_i64(), Some(1000));
    assert_eq!(hist_turnover["turnover_ratio_bps"].as_i64(), Some(0));
    assert_eq!(hist_turnover["turnover_days_bps"], Value::Null);
}

// ---------------- ANL-BR-CAL-08 时区与自然日/自然月边界 ----------------

#[tokio::test]
async fn anl_br_cal08_timezone_day_and_month_boundaries() {
    let Some(env) = setup_env().await else {
        return;
    };
    insert_category_node(&env, 8501, "服饰", 1, None).await;
    let (spu, sku) = insert_product_sku(&env, 8502, "时区商品", "SPU8502", Some(8501)).await;
    // 12-18 23:59:59+08（=15:59:59Z）
    insert_order(
        &env,
        31,
        41,
        "paid",
        sh_at(2026, 12, 18, 23, 59, 59),
        Some(sh_at(2026, 12, 18, 23, 59, 59)),
        &[(spu, sku, 111, 1)],
    )
    .await;
    // 12-19 00:00:00+08（=12-18 16:00Z，自然日边界进入 12-19）
    insert_order(
        &env,
        32,
        42,
        "paid",
        sh_at(2026, 12, 19, 0, 0, 0),
        Some(sh_at(2026, 12, 19, 0, 0, 0)),
        &[(spu, sku, 222, 1)],
    )
    .await;
    // 12-19 23:59:59+08 仍计入 12-19
    insert_order(
        &env,
        33,
        43,
        "paid",
        sh_at(2026, 12, 19, 23, 59, 59),
        Some(sh_at(2026, 12, 19, 23, 59, 59)),
        &[(spu, sku, 333, 1)],
    )
    .await;
    // 12-20 00:00:00+08 计入 12-20
    insert_order(
        &env,
        34,
        44,
        "paid",
        sh_at(2026, 12, 20, 0, 0, 0),
        Some(sh_at(2026, 12, 20, 0, 0, 0)),
        &[(spu, sku, 444, 1)],
    )
    .await;
    // 自然月边界：11-30 23:59:59+08 属 11 月；12-01 00:00:00+08 属 12 月
    insert_order(
        &env,
        35,
        45,
        "paid",
        sh_at(2026, 11, 30, 23, 59, 59),
        Some(sh_at(2026, 11, 30, 23, 59, 59)),
        &[(spu, sku, 50, 1)],
    )
    .await;
    insert_order(
        &env,
        36,
        46,
        "paid",
        sh_at(2026, 12, 1, 0, 0, 0),
        Some(sh_at(2026, 12, 1, 0, 0, 0)),
        &[(spu, sku, 60, 1)],
    )
    .await;

    // 今日（12-19）实时：仅 12-19 00:00:00 与 23:59:59 两单 → 222 + 333 = 555
    let (status, live) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "live failed: {live}");
    assert_eq!(live["metrics"]["gmv"].as_i64(), Some(555));
    assert_eq!(live["metrics"]["paid_orders"].as_i64(), Some(2));

    // 推进到 12-21，历史日全部通过 T+1 跑批读取
    env.analytics_clock.set(sh_at(2026, 12, 21, 10, 0, 0));
    for date in [
        day(2026, 11, 30),
        day(2026, 12, 1),
        day(2026, 12, 18),
        day(2026, 12, 19),
        day(2026, 12, 20),
    ] {
        let batch = env
            .analytics
            .run_daily_batch_for(date)
            .await
            .expect("run batch boundary day");
        assert_eq!(batch.status, "success", "{date}: {:?}", batch.error_message);
        assert_eq!(batch.batch_no, format!("{}", date.format("%Y%m%d")));
        assert!(batch.finished_at.is_some());
    }
    let rows: Vec<(NaiveDate, i64, i64, String)> = sqlx::query_as(
        "SELECT stat_date, gmv, paid_orders, batch_no FROM stat_daily \
         WHERE stat_date IN (DATE '2026-11-30', DATE '2026-12-01', DATE '2026-12-18', DATE '2026-12-19', DATE '2026-12-20') \
         ORDER BY stat_date",
    )
    .fetch_all(&env.pool)
    .await
    .unwrap();
    let by_date: HashMap<NaiveDate, (i64, i64, String)> = rows
        .into_iter()
        .map(|(d, gmv, orders, batch_no)| (d, (gmv, orders, batch_no)))
        .collect();
    assert_eq!(by_date[&day(2026, 11, 30)].0, 50);
    assert_eq!(by_date[&day(2026, 12, 1)].0, 60);
    assert_eq!(by_date[&day(2026, 12, 18)].0, 111);
    assert_eq!(by_date[&day(2026, 12, 18)].1, 1);
    assert_eq!(by_date[&day(2026, 12, 19)].0, 555);
    assert_eq!(by_date[&day(2026, 12, 19)].1, 2);
    assert_eq!(by_date[&day(2026, 12, 20)].0, 444);
    assert_eq!(by_date[&day(2026, 12, 18)].2, "20261218");
    // ANL-API-03：批次号与完成时间写入批次表
    let batches: Vec<(NaiveDate, String, String, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT stat_date, batch_no, status, finished_at FROM stat_etl_batch ORDER BY stat_date",
    )
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(batches.len(), 5);
    for (date, batch_no, status, finished) in &batches {
        assert_eq!(*status, "success");
        assert_eq!(batch_no, &format!("{}", date.format("%Y%m%d")));
        assert!(finished.is_some());
    }

    // 12-18 23:59:59+08 归 12-18
    let (status, body_18) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-18&end=2026-12-18",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body_18["metrics"]["gmv"].as_i64(), Some(111));
    let (status, body_20) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-20&end=2026-12-20",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body_20["metrics"]["gmv"].as_i64(), Some(444));

    // 自然月边界：11 月合计 50，12 月合计 60 + 111 + 555 + 444 = 1170
    let (status, nov) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-11-01&end=2026-11-30",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "nov failed: {nov}");
    assert_eq!(nov["range"]["days"], 30);
    assert_eq!(nov["metrics"]["gmv"].as_i64(), Some(50));
    assert_eq!(nov["metrics"]["paid_orders"].as_i64(), Some(1));
    let nov_trend = nov["trend"].as_array().unwrap();
    assert_eq!(nov_trend.len(), 30);
    assert_eq!(nov_trend[29]["date"], "2026-11-30");
    assert_eq!(nov_trend[29]["gmv"].as_i64(), Some(50));

    let (status, dec) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-01&end=2026-12-31",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "dec failed: {dec}");
    assert_eq!(dec["range"]["days"], 31);
    assert_eq!(dec["metrics"]["gmv"].as_i64(), Some(1170));
    assert_eq!(dec["metrics"]["paid_orders"].as_i64(), Some(5));
    let dec_trend = dec["trend"].as_array().unwrap();
    assert_eq!(dec_trend.len(), 31);
    assert_eq!(dec_trend[0]["date"], "2026-12-01");
    assert_eq!(dec_trend[0]["gmv"].as_i64(), Some(60));
    assert_eq!(dec_trend[17]["date"], "2026-12-18");
    assert_eq!(dec_trend[17]["gmv"].as_i64(), Some(111));
    assert_eq!(dec_trend[18]["gmv"].as_i64(), Some(555));
    assert_eq!(dec_trend[19]["gmv"].as_i64(), Some(444));
    // 今日 12-21 无订单 → 空态 null
    assert_eq!(dec_trend[20]["date"], "2026-12-21");
    assert_eq!(dec_trend[20]["has_data"], false);
    assert_eq!(dec_trend[20]["gmv"], Value::Null);
}

// ---------------- ANL-USR-01..05 用户分析 ----------------

#[tokio::test]
async fn anl_usr01_usr05_user_analytics() {
    let Some(env) = setup_env().await else { return };
    insert_category_node(&env, 8901, "服饰", 1, None).await;
    let (spu, sku) = insert_product_sku(&env, 8902, "用户商品", "SPU8902", Some(8901)).await;
    insert_user_at(&env, 41, "用户甲", sh_at(2026, 12, 19, 9, 0, 0)).await;
    insert_user_at(&env, 42, "用户乙", sh_at(2026, 12, 19, 9, 0, 0)).await;
    insert_user_at(&env, 43, "用户丙", sh_at(2026, 12, 19, 9, 0, 0)).await;
    insert_user_at(&env, 44, "用户丁", sh_at(2026, 12, 18, 9, 0, 0)).await;

    // 41：今日 2 单（100,000 + 50,000）→ 新客、复购
    insert_order(
        &env,
        51,
        41,
        "paid",
        sh_at(2026, 12, 19, 9, 10, 0),
        Some(sh_at(2026, 12, 19, 9, 10, 0)),
        &[(spu, sku, 100_000, 1)],
    )
    .await;
    insert_order(
        &env,
        52,
        41,
        "paid",
        sh_at(2026, 12, 19, 9, 20, 0),
        Some(sh_at(2026, 12, 19, 9, 20, 0)),
        &[(spu, sku, 50_000, 1)],
    )
    .await;
    // 42：今日 1 单 → 新客
    insert_order(
        &env,
        53,
        42,
        "paid",
        sh_at(2026, 12, 19, 9, 30, 0),
        Some(sh_at(2026, 12, 19, 9, 30, 0)),
        &[(spu, sku, 80_000, 1)],
    )
    .await;
    // 44：12-18 首单 + 今日 1 单 → 今日为老客
    insert_order(
        &env,
        54,
        44,
        "paid",
        sh_at(2026, 12, 18, 9, 0, 0),
        Some(sh_at(2026, 12, 18, 9, 0, 0)),
        &[(spu, sku, 70_000, 1)],
    )
    .await;
    insert_order(
        &env,
        55,
        44,
        "paid",
        sh_at(2026, 12, 19, 9, 40, 0),
        Some(sh_at(2026, 12, 19, 9, 40, 0)),
        &[(spu, sku, 90_000, 1)],
    )
    .await;

    let (status, body) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/users?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "users failed: {body}");
    assert_eq!(body["scope"], "all");
    assert_eq!(body["range"]["days"], 1);
    let summary = &body["summary"];
    // USR-05：新增用户与 02 用户表对账（注册 3 人；43 注册未支付不计入新客）
    assert_eq!(summary["new_users"].as_i64(), Some(3));
    assert_eq!(body["reconciliation_with_user_table"], true);
    let registered_today: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM \"user\" WHERE registered_at >= $1 AND registered_at < $2",
    )
    .bind(sh_at(2026, 12, 19, 0, 0, 0))
    .bind(sh_at(2026, 12, 20, 0, 0, 0))
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(summary["new_users"].as_i64(), Some(registered_today));
    // 支付用户 3（41/42/44，注册未支付的 43 不计入）
    assert_eq!(summary["paying_users"].as_i64(), Some(3));
    assert_eq!(summary["new_customers"].as_i64(), Some(2));
    assert_eq!(summary["old_customers"].as_i64(), Some(1));
    // USR-03：复购用户 1（41 今日 2 单）/ 3 → 33.33%
    assert_eq!(summary["repeat_users"].as_i64(), Some(1));
    assert_eq!(summary["repeat_rate_bps"].as_i64(), Some(3333));
    assert_eq!(summary["paid_orders"].as_i64(), Some(4));
    assert_eq!(summary["gmv"].as_i64(), Some(320_000));
    assert_eq!(summary["avg_order_amount"].as_i64(), Some(80_000));
    // USR-02：新老客构成（按 GMV）
    assert_eq!(summary["new_orders"].as_i64(), Some(3));
    assert_eq!(summary["old_orders"].as_i64(), Some(1));
    assert_eq!(summary["new_gmv"].as_i64(), Some(230_000));
    assert_eq!(summary["old_gmv"].as_i64(), Some(90_000));
    assert_eq!(summary["new_gmv_ratio_bps"].as_i64(), Some(7188));
    assert_eq!(summary["old_gmv_ratio_bps"].as_i64(), Some(2813));
    // USR-04：客单价按新老客拆分
    assert_eq!(summary["new_avg_order_amount"].as_i64(), Some(76_667));
    assert_eq!(summary["old_avg_order_amount"].as_i64(), Some(90_000));
    let composition = &body["composition"];
    assert_eq!(composition["by"], "gmv");
    assert_eq!(composition["new_gmv"].as_i64(), Some(230_000));
    assert_eq!(composition["old_gmv"].as_i64(), Some(90_000));
    assert_eq!(composition["new_ratio_bps"].as_i64(), Some(7188));
    assert_eq!(composition["old_ratio_bps"].as_i64(), Some(2813));
    // 分层明细
    let segments = body["segments"].as_array().unwrap();
    assert_eq!(segments.len(), 3);
    let seg = |name: &str| {
        segments
            .iter()
            .find(|item| item["segment"] == name)
            .cloned()
            .unwrap()
    };
    let new_seg = seg("new");
    assert_eq!(new_seg["paying_users"].as_i64(), Some(2));
    assert_eq!(new_seg["paid_orders"].as_i64(), Some(3));
    assert_eq!(new_seg["repeat_users"].as_i64(), Some(1));
    assert_eq!(new_seg["repeat_rate_bps"].as_i64(), Some(5000));
    assert_eq!(new_seg["gmv"].as_i64(), Some(230_000));
    assert_eq!(new_seg["avg_order_amount"].as_i64(), Some(76_667));
    let old_seg = seg("old");
    assert_eq!(old_seg["paying_users"].as_i64(), Some(1));
    assert_eq!(old_seg["paid_orders"].as_i64(), Some(1));
    assert_eq!(old_seg["repeat_users"].as_i64(), Some(0));
    assert_eq!(old_seg["repeat_rate_bps"].as_i64(), Some(0));
    assert_eq!(old_seg["gmv"].as_i64(), Some(90_000));
    assert_eq!(old_seg["avg_order_amount"].as_i64(), Some(90_000));
    let total_seg = seg("total");
    assert_eq!(total_seg["paying_users"].as_i64(), Some(3));
    assert_eq!(total_seg["paid_orders"].as_i64(), Some(4));
    assert_eq!(total_seg["gmv"].as_i64(), Some(320_000));
    assert_eq!(total_seg["avg_order_amount"].as_i64(), Some(80_000));
    // USR-01：新增趋势
    let trend = body["new_users_trend"].as_array().unwrap();
    assert_eq!(trend.len(), 1);
    assert_eq!(trend[0]["date"], "2026-12-19");
    assert_eq!(trend[0]["new_users"].as_i64(), Some(3));
    assert_eq!(trend[0]["has_data"], true);
    assert_eq!(trend[0]["archived"], false);
    assert!(body["note"].as_str().unwrap().contains("注册未支付不计入"));

    // 跨日区间：12-18..12-19 → 新增趋势 1 + 3；期内支付满 2 次复购用户 = 2（41 与 44）
    let (status, range_body) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/users?start=2026-12-18&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "range users failed: {range_body}");
    let range_trend = range_body["new_users_trend"].as_array().unwrap();
    assert_eq!(range_trend.len(), 2);
    assert_eq!(range_trend[0]["date"], "2026-12-18");
    assert_eq!(range_trend[0]["new_users"].as_i64(), Some(1));
    assert_eq!(range_trend[1]["date"], "2026-12-19");
    assert_eq!(range_trend[1]["new_users"].as_i64(), Some(3));
    assert_eq!(range_body["summary"]["new_users"].as_i64(), Some(4));
    assert_eq!(range_body["summary"]["gmv"].as_i64(), Some(390_000));
    assert_eq!(range_body["summary"]["paid_orders"].as_i64(), Some(5));
    assert_eq!(range_body["summary"]["repeat_users"].as_i64(), Some(2));
    assert_eq!(
        range_body["summary"]["repeat_rate_bps"].as_i64(),
        Some(6667)
    );

    // 同一指标跨页面同口径：用户页 summary 与总览 metrics 一致
    let (status, overview) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(overview["metrics"]["gmv"].as_i64(), summary["gmv"].as_i64());
    assert_eq!(
        overview["metrics"]["paid_orders"].as_i64(),
        summary["paid_orders"].as_i64()
    );
    assert_eq!(
        overview["metrics"]["new_users"].as_i64(),
        summary["new_users"].as_i64()
    );
    // 下单用户 = 3（41/42/44），支付订单 4 → 转化 4/3 = 13333 bps
    assert_eq!(overview["metrics"]["order_users"].as_i64(), Some(3));
    assert_eq!(
        overview["metrics"]["conversion_rate_bps"].as_i64(),
        Some(13_333)
    );
    // 跑批补齐 12-18 后，总览与用户页同范围同口径（390,000）
    let batch = env
        .analytics
        .run_daily_batch_for(day(2026, 12, 18))
        .await
        .expect("batch 12-18 for users");
    assert_eq!(batch.status, "success");
    let (status, overview_range) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-18&end=2026-12-19",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        overview_range["metrics"]["gmv"].as_i64(),
        range_body["summary"]["gmv"].as_i64()
    );
    assert_eq!(range_body["summary"]["gmv"].as_i64(), Some(390_000));
}

// ---------------- ANL-N-12 导出全流程（创建→异步生成→列表→签名 URL→下载→日志） ----------------

#[tokio::test]
async fn anl_n12_export_full_flow_and_ownership() {
    let Some(env) = setup_env().await else {
        return;
    };
    insert_category_node(&env, 8401, "服饰", 1, None).await;
    let (spu, sku) = insert_product_sku(&env, 8402, "导出商品", "SPU8402", Some(8401)).await;
    insert_order(
        &env,
        61,
        81,
        "paid",
        sh_at(2026, 12, 18, 10, 0, 0),
        Some(sh_at(2026, 12, 18, 10, 0, 0)),
        &[(spu, sku, 70_000, 1)],
    )
    .await;
    let batch = env
        .analytics
        .run_daily_batch_for(day(2026, 12, 18))
        .await
        .expect("batch 12-18");
    assert_eq!(batch.status, "success");
    insert_order(
        &env,
        62,
        82,
        "paid",
        sh_at(2026, 12, 19, 9, 0, 0),
        Some(sh_at(2026, 12, 19, 9, 0, 0)),
        &[(spu, sku, 100_000, 1)],
    )
    .await;
    insert_order(
        &env,
        63,
        83,
        "paid",
        sh_at(2026, 12, 19, 9, 5, 0),
        Some(sh_at(2026, 12, 19, 9, 5, 0)),
        &[(spu, sku, 50_000, 1)],
    )
    .await;

    // 创建导出任务
    let (status, created) = api(
        &env,
        OP,
        READ_EXPORT,
        Method::POST,
        "/admin/analytics/exports",
        Some(json!({ "data_scope": "overview", "start": "2026-12-18", "end": "2026-12-19", "scope": "all" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create export failed: {created}");
    let task_id = created["id"].as_i64().unwrap();
    let task_no = created["task_no"].as_str().unwrap().to_string();
    assert!(task_no.starts_with("EXP-20261219-"), "task_no={task_no}");
    assert_eq!(task_no.len(), "EXP-20261219-0001".len());
    assert_eq!(created["status"], "queued");
    assert_eq!(created["status_label"], "排队中");
    assert_eq!(created["data_scope"], "overview");
    assert_eq!(created["data_scope_label"], "经营总览");
    assert_eq!(created["range_start"], "2026-12-18");
    assert_eq!(created["range_end"], "2026-12-19");
    assert_eq!(created["user_id"].as_i64(), Some(OP));
    assert_eq!(created["row_count"].as_i64(), Some(0));
    assert_eq!(created["downloadable"], false);
    assert_eq!(created["retryable"], false);
    assert_eq!(created["expired"], false);
    assert_eq!(created["idempotent"], false);
    assert_eq!(created["expire_at"], Value::Null);
    assert_eq!(created["scope_filter"]["kind"], "all");
    assert_eq!(row_count(&env, "export_task").await, 1);

    // 生成中/排队不可获取下载链接
    let (status, not_ready) = get(
        &env,
        OP,
        READ_EXPORT,
        &format!("/admin/analytics/exports/{task_id}/url"),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(not_ready["code"], "EXPORT_NOT_READY");
    assert_eq!(not_ready["details"]["status"], "queued");

    // 创建日志：含数据范围、时间区间与范围过滤
    let create_logs = logs_for(&env, OP, "export.create").await;
    assert_eq!(create_logs.len(), 1);
    assert_eq!(create_logs[0].module, "analytics");
    assert_eq!(create_logs[0].result, 1);
    assert_eq!(
        create_logs[0].object_id.as_deref(),
        Some(task_id.to_string().as_str())
    );
    let after = create_logs[0].after.as_ref().unwrap();
    assert_eq!(after["data_scope"], "overview");
    assert_eq!(after["range_start"], "2026-12-18");
    assert_eq!(after["range_end"], "2026-12-19");
    assert_eq!(after["scope_filter"]["kind"], "all");
    assert_eq!(after["estimated_rows"].as_i64(), Some(2));
    assert!(after["estimated_rows"].is_number());

    // 异步 worker 生成
    let processed = env
        .analytics
        .process_pending_exports(10)
        .await
        .expect("process exports");
    assert_eq!(processed, 1);

    // 列表状态、7 天有效、行数、file_key
    let (status, list) = get(
        &env,
        OP,
        READ_EXPORT,
        "/admin/analytics/exports?status=success",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "list failed: {list}");
    assert_eq!(list["total"].as_i64(), Some(1));
    assert_eq!(list["concurrency_limit"].as_i64(), Some(3));
    assert_eq!(list["row_limit"].as_i64(), Some(100_000));
    assert_eq!(list["file_ttl_days"].as_i64(), Some(7));
    assert_eq!(list["download_url_ttl_seconds"].as_i64(), Some(600));
    assert_eq!(list["counts"]["success"].as_i64(), Some(1));
    assert_eq!(list["counts"]["failed"].as_i64(), Some(0));
    assert_eq!(list["active_count"].as_i64(), Some(0));
    let item = &list["items"][0];
    assert_eq!(item["id"].as_i64(), Some(task_id));
    assert_eq!(item["status"], "success");
    assert_eq!(item["status_label"], "已完成");
    assert_eq!(item["row_count"].as_i64(), Some(2));
    assert_eq!(item["downloadable"], true);
    assert_eq!(item["retryable"], false);
    assert_eq!(
        item["file_key"],
        format!("analytics/exports/{task_no}.csv").as_str()
    );
    let finished: DateTime<Utc> = item["finished_at"].as_str().unwrap().parse().unwrap();
    let expire: DateTime<Utc> = item["expire_at"].as_str().unwrap().parse().unwrap();
    assert_eq!(expire - finished, Duration::days(7));

    // 列表筛选与非法状态
    let (_, list_scope) = get(
        &env,
        OP,
        READ_EXPORT,
        "/admin/analytics/exports?data_scope=overview",
    )
    .await;
    assert_eq!(list_scope["total"].as_i64(), Some(1));
    let (_, list_kw) = get(
        &env,
        OP,
        READ_EXPORT,
        &format!("/admin/analytics/exports?keyword={task_no}"),
    )
    .await;
    assert_eq!(list_kw["total"].as_i64(), Some(1));
    let (_, list_none) = get(
        &env,
        OP,
        READ_EXPORT,
        "/admin/analytics/exports?status=failed",
    )
    .await;
    assert_eq!(list_none["total"].as_i64(), Some(0));
    let (status, bad_status) = get(
        &env,
        OP,
        READ_EXPORT,
        "/admin/analytics/exports?status=unknown",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_status["field"], "status");

    // 签名 URL：10 分钟有效
    let (status, url_body) = get(
        &env,
        OP,
        READ_EXPORT,
        &format!("/admin/analytics/exports/{task_id}/url"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "url failed: {url_body}");
    assert_eq!(url_body["export_id"].as_i64(), Some(task_id));
    assert_eq!(url_body["task_no"], task_no.as_str());
    assert_eq!(url_body["expires_in_seconds"].as_i64(), Some(600));
    assert_eq!(url_body["filename"], format!("{task_no}.csv"));
    let expires_at: DateTime<Utc> = url_body["expires_at"].as_str().unwrap().parse().unwrap();
    assert_eq!(expires_at, fixed_now() + Duration::seconds(600));
    let download_url = url_body["url"].as_str().unwrap().to_string();
    assert!(download_url.starts_with(&format!(
        "/admin/analytics/exports/{task_id}/download?token="
    )));
    assert!(download_url.contains("&expires="));
    let url_logs = logs_for(&env, OP, "export.download_url").await;
    assert_eq!(url_logs.len(), 1);
    let url_after = url_logs[0].after.as_ref().unwrap();
    assert_eq!(url_after["data_scope"], "overview");
    assert_eq!(url_after["range_start"], "2026-12-18");
    assert_eq!(url_after["range_end"], "2026-12-19");
    assert!(url_after["expires_at"].is_string());
    assert!(url_after["requested_at"].is_string());

    // 下载 CSV：响应头 + 内容 + 日志
    let (status, headers, bytes, _) = raw_get(&env, OP, READ_EXPORT, &download_url).await;
    assert_eq!(status, StatusCode::OK);
    assert!(headers.get("content-type").unwrap().starts_with("text/csv"));
    let disposition = headers.get("content-disposition").unwrap().clone();
    assert!(disposition.contains("attachment"));
    assert!(disposition.contains(&format!("{task_no}.csv")));
    let csv = String::from_utf8(bytes.clone()).unwrap();
    let lines: Vec<&str> = csv.trim_end().lines().collect();
    assert_eq!(lines.len(), 3, "csv={csv}");
    assert!(lines[0].starts_with("stat_date,gmv,paid_orders,refund_amount"));
    assert!(lines[0].contains("commission_total"));
    assert!(lines[0].ends_with("archived"));
    assert!(
        lines[1].starts_with("2026-12-18,70000,1,"),
        "line1={}",
        lines[1]
    );
    assert!(lines[1].contains("20261218"));
    assert!(lines[1].ends_with(",false"));
    assert!(
        lines[2].starts_with("2026-12-19,150000,2,"),
        "line2={}",
        lines[2]
    );
    assert!(lines[2].ends_with(",false"));
    let download_logs = logs_for(&env, OP, "export.download").await;
    assert_eq!(download_logs.len(), 1);
    assert_eq!(download_logs[0].result, 1);
    assert_eq!(
        download_logs[0].object_id.as_deref(),
        Some(task_id.to_string().as_str())
    );
    let dl_after = download_logs[0].after.as_ref().unwrap();
    assert_eq!(dl_after["data_scope"], "overview");
    assert_eq!(dl_after["range_start"], "2026-12-18");
    assert_eq!(dl_after["range_end"], "2026-12-19");
    assert_eq!(dl_after["filename"], format!("{task_no}.csv"));
    assert_eq!(dl_after["bytes"].as_i64(), Some(bytes.len() as i64));
    assert!(dl_after["downloaded_at"].is_string());

    // ANL-BR-AUTH-04：他人访问 URL / 下载 / 列表 → 403 或不可见
    let (status, other_url) = get(
        &env,
        OP2,
        READ_EXPORT,
        &format!("/admin/analytics/exports/{task_id}/url"),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(other_url["code"], "FORBIDDEN");
    let (status, _, _, other_dl) = raw_get(&env, OP2, READ_EXPORT, &download_url).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(other_dl["code"], "FORBIDDEN");
    assert!(other_dl.get("content").is_none());
    let denied = logs_for(&env, OP2, "analytics.export.download").await;
    assert!(!denied.is_empty());
    assert!(denied.iter().all(|row| row.result == 0));
    assert!(denied.iter().any(|row| row
        .after
        .as_ref()
        .map(|v| v["reason"] == "export_owner_only")
        .unwrap_or(false)));
    let (status, other_list) = get(&env, OP2, READ_EXPORT, "/admin/analytics/exports").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(other_list["total"].as_i64(), Some(0));
    assert_eq!(other_list["items"], json!([]));
    let (status, other_kw) = get(
        &env,
        OP2,
        READ_EXPORT,
        &format!("/admin/analytics/exports?keyword={task_no}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(other_kw["total"].as_i64(), Some(0));

    // 签名 10 分钟过期需重新获取；错误签名拒绝
    env.analytics_clock.set(fixed_now() + Duration::minutes(11));
    let (status, _, _, expired_url_body) = raw_get(&env, OP, READ_EXPORT, &download_url).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(expired_url_body["code"], "EXPORT_URL_EXPIRED");
    let (status, refreshed) = get(
        &env,
        OP,
        READ_EXPORT,
        &format!("/admin/analytics/exports/{task_id}/url"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "refresh url failed: {refreshed}");
    let new_url = refreshed["url"].as_str().unwrap().to_string();
    assert_ne!(new_url, download_url);
    let (status, _, bytes_again, _) = raw_get(&env, OP, READ_EXPORT, &new_url).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes_again, bytes);
    let forged = format!(
        "/admin/analytics/exports/{task_id}/download?token=deadbeef&expires={}",
        (fixed_now() + Duration::minutes(20)).timestamp()
    );
    let (status, _, _, forged_body) = raw_get(&env, OP, READ_EXPORT, &forged).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(forged_body["code"], "EXPORT_URL_INVALID");

    // 商品分析导出（CSV 表头与数据行）
    let (status, goods_created) = api(
        &env,
        OP,
        READ_EXPORT,
        Method::POST,
        "/admin/analytics/exports",
        Some(json!({ "data_scope": "goods", "start": "2026-12-19", "end": "2026-12-19" })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "goods export failed: {goods_created}"
    );
    let goods_id = goods_created["id"].as_i64().unwrap();
    assert_eq!(goods_created["status"], "queued");
    assert_eq!(goods_created["data_scope_label"], "商品分析");
    assert_eq!(
        env.analytics
            .process_pending_exports(10)
            .await
            .expect("process goods export"),
        1
    );
    let (status, goods_list) = get(
        &env,
        OP,
        READ_EXPORT,
        "/admin/analytics/exports?data_scope=goods",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(goods_list["total"].as_i64(), Some(1));
    assert_eq!(goods_list["items"][0]["id"].as_i64(), Some(goods_id));
    assert_eq!(goods_list["items"][0]["status"], "success");
    assert_eq!(goods_list["items"][0]["row_count"].as_i64(), Some(1));
    let (status, goods_url) = get(
        &env,
        OP,
        READ_EXPORT,
        &format!("/admin/analytics/exports/{goods_id}/url"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, goods_bytes, _) =
        raw_get(&env, OP, READ_EXPORT, goods_url["url"].as_str().unwrap()).await;
    assert_eq!(status, StatusCode::OK);
    let goods_csv = String::from_utf8(goods_bytes).unwrap();
    assert!(goods_csv.starts_with("stat_date,goods_id,name,spu_code,category_id"));
    assert!(goods_csv.contains("2026-12-19,8402,导出商品,SPU8402,8401,服饰"));
}

// ---------------- ANL-E-05 并发上限 / ANL-E-07 行数上限 / ANL-E-16 幂等去重 ----------------

#[tokio::test]
async fn anl_e05_e07_e16_export_limits_and_idempotency() {
    let Some(env) = setup_env().await else { return };
    // E-05：单账号并发上限 3
    let mut ids = Vec::new();
    for (start, end) in [
        ("2026-12-19", "2026-12-19"),
        ("2026-12-18", "2026-12-19"),
        ("2026-12-17", "2026-12-19"),
    ] {
        let (status, created) = api(
            &env,
            OP,
            READ_EXPORT,
            Method::POST,
            "/admin/analytics/exports",
            Some(json!({ "data_scope": "overview", "start": start, "end": end })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "create {start}..{end}: {created}");
        assert_eq!(created["status"], "queued");
        assert_eq!(created["idempotent"], false);
        ids.push(created["id"].as_i64().unwrap());
    }
    let (status, limit_body) = api(
        &env,
        OP,
        READ_EXPORT,
        Method::POST,
        "/admin/analytics/exports",
        Some(json!({ "data_scope": "overview", "start": "2026-12-16", "end": "2026-12-19" })),
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(limit_body["code"], "EXPORT_CONCURRENCY_LIMIT");
    assert!(limit_body["message"].as_str().unwrap().contains("3"));
    assert_eq!(limit_body["details"]["limit"], 3);
    assert_eq!(limit_body["details"]["active_count"], 3);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*)::bigint FROM export_task WHERE user_id = $1 AND status = 'queued'"
        )
        .bind(OP)
        .fetch_one(&env.pool)
        .await
        .unwrap(),
        3
    );
    // 前 3 个任务保持排队不受影响
    let queued_ids: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM export_task WHERE user_id = $1 AND status = 'queued' ORDER BY id",
    )
    .bind(OP)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(queued_ids, ids);

    // 清理队列，后续验证幂等
    assert_eq!(env.analytics.process_pending_exports(10).await.unwrap(), 3);

    // E-16：连续创建相同导出 3 次 → 幂等去重，仅 1 个任务
    let body = json!({ "data_scope": "overview", "start": "2026-12-10", "end": "2026-12-10" });
    let (status, first) = api(
        &env,
        OP,
        READ_EXPORT,
        Method::POST,
        "/admin/analytics/exports",
        Some(body.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(first["idempotent"], false);
    let first_id = first["id"].as_i64().unwrap();
    for _ in 0..2 {
        let (status, dup) = api(
            &env,
            OP,
            READ_EXPORT,
            Method::POST,
            "/admin/analytics/exports",
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "dup failed: {dup}");
        assert_eq!(dup["idempotent"], true);
        assert_eq!(dup["id"].as_i64(), Some(first_id));
        assert_eq!(dup["task_no"], first["task_no"]);
    }
    assert_eq!(row_count(&env, "export_task").await, 4);
    let first_logs = logs_for(&env, OP, "export.create").await;
    assert_eq!(
        first_logs
            .iter()
            .filter(|row| row.object_id.as_deref() == Some(first_id.to_string().as_str()))
            .count(),
        1,
        "幂等重复请求不重复写创建日志"
    );

    // 显式 idempotency_key：相同参数返回同一任务；不同参数 409
    let keyed_body = json!({
        "data_scope": "user", "start": "2026-12-19", "end": "2026-12-19", "idempotency_key": "nightly-001"
    });
    let (status, keyed) = api(
        &env,
        OP,
        READ_EXPORT,
        Method::POST,
        "/admin/analytics/exports",
        Some(keyed_body.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "keyed create failed: {keyed}");
    assert_eq!(keyed["idempotent"], false);
    let keyed_id = keyed["id"].as_i64().unwrap();
    let (status, keyed_dup) = api(
        &env,
        OP,
        READ_EXPORT,
        Method::POST,
        "/admin/analytics/exports",
        Some(keyed_body),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(keyed_dup["idempotent"], true);
    assert_eq!(keyed_dup["id"].as_i64(), Some(keyed_id));
    let (status, conflict) = api(
        &env,
        OP,
        READ_EXPORT,
        Method::POST,
        "/admin/analytics/exports",
        Some(json!({
            "data_scope": "user", "start": "2026-12-18", "end": "2026-12-19", "idempotency_key": "nightly-001"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(conflict["code"], "IDEMPOTENCY_CONFLICT");
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*)::bigint FROM export_task WHERE idempotency_key = 'nightly-001'"
        )
        .fetch_one(&env.pool)
        .await
        .unwrap(),
        1
    );
    assert_eq!(row_count(&env, "export_task").await, 5);

    // E-07：导出结果 12 万行 → 创建拒绝并提示收窄范围
    sqlx::query(
        "INSERT INTO stat_goods_daily (stat_date, goods_id, sales_qty, sales_amount, refund_amount, \
         refund_qty, order_users, paid_orders, cal_version) \
         SELECT DATE '2026-12-18', g, 1, 100, 0, 0, 1, 1, 'v1' \
         FROM generate_series(1, 120000) g",
    )
    .execute(&env.pool)
    .await
    .expect("bulk stat_goods_daily");
    let goods_before = row_count(&env, "export_task").await;
    let (status, row_limit) = api(
        &env,
        OP,
        READ_EXPORT,
        Method::POST,
        "/admin/analytics/exports",
        Some(json!({ "data_scope": "goods", "start": "2026-12-18", "end": "2026-12-18" })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "row limit failed: {row_limit}"
    );
    assert_eq!(row_limit["code"], "EXPORT_ROW_LIMIT");
    assert_eq!(row_limit["field"], "range_end");
    assert!(row_limit["message"].as_str().unwrap().contains("收窄"));
    assert_eq!(row_limit["details"]["row_count"].as_i64(), Some(120_000));
    assert_eq!(row_limit["details"]["limit"].as_i64(), Some(100_000));
    assert_eq!(row_count(&env, "export_task").await, goods_before);
}

// ---------------- ANL-E-06 7 天过期 410 + ANL-E-15 失败重试 ----------------

#[tokio::test]
async fn anl_e06_expiry_and_e15_failure_retry() {
    let Some(env) = setup_env().await else {
        return;
    };
    insert_category_node(&env, 8301, "服饰", 1, None).await;
    let (spu, sku) = insert_product_sku(&env, 8302, "导出商品", "SPU8302", Some(8301)).await;
    insert_order(
        &env,
        71,
        91,
        "paid",
        sh_at(2026, 12, 18, 10, 0, 0),
        Some(sh_at(2026, 12, 18, 10, 0, 0)),
        &[(spu, sku, 60_000, 1)],
    )
    .await;
    assert_eq!(
        env.analytics
            .run_daily_batch_for(day(2026, 12, 18))
            .await
            .unwrap()
            .status,
        "success"
    );

    // ANL-E-15：预置失败任务（含失败原因）
    let failed_id: i64 = sqlx::query_scalar(
        "INSERT INTO export_task (task_no, user_id, user_name, data_scope, range_start, range_end, \
         scope_filter, request_params, request_hash, status, row_count, error_message, \
         created_at, updated_at, finished_at) \
         VALUES ('EXP-20261219-9001', $1, '数据分析员', 'overview', DATE '2026-12-18', DATE '2026-12-19', \
                 '{\"kind\":\"all\"}'::jsonb, '{}'::jsonb, 'failed-hash-1', 'failed', 0, \
                 'EXPORT_ROW_LIMIT: 导出结果超过 100000 行上限，请收窄时间范围', $2, $2, $2) \
         RETURNING id",
    )
    .bind(OP)
    .bind(fixed_now())
    .fetch_one(&env.pool)
    .await
    .expect("insert failed task");

    let (status, failed_list) = get(
        &env,
        OP,
        READ_EXPORT,
        "/admin/analytics/exports?status=failed",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "failed list: {failed_list}");
    assert_eq!(failed_list["total"].as_i64(), Some(1));
    let failed_item = &failed_list["items"][0];
    assert_eq!(failed_item["id"].as_i64(), Some(failed_id));
    assert_eq!(failed_item["status"], "failed");
    assert_eq!(failed_item["status_label"], "失败");
    assert!(failed_item["error_message"]
        .as_str()
        .unwrap()
        .contains("EXPORT_ROW_LIMIT"));
    assert!(failed_item["error_message"]
        .as_str()
        .unwrap()
        .contains("上限"));
    assert_eq!(failed_item["retryable"], true);
    assert_eq!(failed_item["downloadable"], false);
    assert_eq!(failed_list["counts"]["failed"].as_i64(), Some(1));

    // 失败任务重试 → 新建排队任务
    let (status, retried) = api(
        &env,
        OP,
        READ_EXPORT,
        Method::POST,
        &format!("/admin/analytics/exports/{failed_id}/retry"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "retry failed: {retried}");
    let retry_id = retried["id"].as_i64().unwrap();
    assert_ne!(retry_id, failed_id);
    assert_eq!(retried["status"], "queued");
    assert_eq!(retried["status_label"], "排队中");
    assert_eq!(retried["data_scope"], "overview");
    assert_eq!(retried["range_start"], "2026-12-18");
    assert_eq!(retried["range_end"], "2026-12-19");
    assert_eq!(retried["row_count"].as_i64(), Some(0));
    assert_eq!(retried["retryable"], false);
    let retry_logs = logs_for(&env, OP, "export.retry").await;
    assert_eq!(retry_logs.len(), 1);
    let retry_after = retry_logs[0].after.as_ref().unwrap();
    assert_eq!(retry_after["retry_of_id"].as_i64(), Some(failed_id));
    assert_eq!(retry_after["retry_of"], "EXP-20261219-9001");
    assert_eq!(retry_after["range_start"], "2026-12-18");
    assert_eq!(retry_after["range_end"], "2026-12-19");
    // 原失败任务保留
    let old_status: String = sqlx::query_scalar("SELECT status FROM export_task WHERE id = $1")
        .bind(failed_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(old_status, "failed");
    // 非失败任务不可重试
    let (status, not_retryable) = api(
        &env,
        OP,
        READ_EXPORT,
        Method::POST,
        &format!("/admin/analytics/exports/{retry_id}/retry"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(not_retryable["code"], "EXPORT_NOT_RETRYABLE");

    // 重试任务生成成功并可下载
    assert_eq!(env.analytics.process_pending_exports(10).await.unwrap(), 1);
    let (status, retried_list) = get(
        &env,
        OP,
        READ_EXPORT,
        "/admin/analytics/exports?status=success",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(retried_list["total"].as_i64(), Some(1));
    assert_eq!(retried_list["items"][0]["id"].as_i64(), Some(retry_id));
    assert_eq!(retried_list["items"][0]["status"], "success");
    assert_eq!(retried_list["items"][0]["row_count"].as_i64(), Some(2));
    let (status, url_body) = get(
        &env,
        OP,
        READ_EXPORT,
        &format!("/admin/analytics/exports/{retry_id}/url"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let old_url = url_body["url"].as_str().unwrap().to_string();
    let expire_at: DateTime<Utc> = retried_list["items"][0]["expire_at"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let finished_at: DateTime<Utc> = retried_list["items"][0]["finished_at"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(expire_at - finished_at, Duration::days(7));
    let (status, _, bytes, _) = raw_get(&env, OP, READ_EXPORT, &old_url).await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8(bytes)
        .unwrap()
        .contains("2026-12-18,60000,1,"));

    // ANL-E-06：第 8 天（7 天有效期后）下载返回 410 EXPORT_EXPIRED
    env.analytics_clock.set(fixed_now() + Duration::days(8));
    let (status, _, _, old_link_body) = raw_get(&env, OP, READ_EXPORT, &old_url).await;
    assert_eq!(status, StatusCode::GONE, "day8 download: {old_link_body}");
    assert_eq!(old_link_body["code"], "EXPORT_EXPIRED");
    assert!(old_link_body["message"]
        .as_str()
        .unwrap()
        .contains("重新创建导出任务"));
    let (status, gone_url) = get(
        &env,
        OP,
        READ_EXPORT,
        &format!("/admin/analytics/exports/{retry_id}/url"),
    )
    .await;
    assert_eq!(status, StatusCode::GONE);
    assert_eq!(gone_url["code"], "EXPORT_EXPIRED");
    assert_eq!(gone_url["details"]["export_id"].as_i64(), Some(retry_id));
    assert!(gone_url["details"]["expire_at"].is_string());

    // 列表展示已过期，文件清理
    let (status, after_expire) = get(&env, OP, READ_EXPORT, "/admin/analytics/exports").await;
    assert_eq!(status, StatusCode::OK);
    let item = after_expire["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"].as_i64() == Some(retry_id))
        .unwrap()
        .clone();
    assert_eq!(item["status"], "expired");
    assert_eq!(item["status_label"], "已过期");
    assert_eq!(item["expired"], true);
    assert_eq!(item["downloadable"], false);
    assert_eq!(item["retryable"], false);
    assert_eq!(after_expire["counts"]["expired"].as_i64(), Some(1));
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*)::bigint FROM export_file WHERE export_id = $1"
        )
        .bind(retry_id)
        .fetch_one(&env.pool)
        .await
        .unwrap(),
        0
    );
    let task_status: String = sqlx::query_scalar("SELECT status FROM export_task WHERE id = $1")
        .bind(retry_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(task_status, "expired");
}

// ---------------- ANL-E-08 / E-17 跑批失败重试 3 次告警、保留上一版并标注数据延迟 ----------------

#[tokio::test]
async fn anl_e08_e17_batch_failure_retry_and_delay_label() {
    let Some(env) = setup_env().await else { return };
    insert_category_node(&env, 8201, "服饰", 1, None).await;
    let (spu, sku) = insert_product_sku(&env, 8202, "跑批商品", "SPU8202", Some(8201)).await;
    insert_order(
        &env,
        81,
        95,
        "paid",
        sh_at(2026, 12, 17, 10, 0, 0),
        Some(sh_at(2026, 12, 17, 10, 0, 0)),
        &[(spu, sku, 50_000, 1)],
    )
    .await;
    let prev_batch = env
        .analytics
        .run_daily_batch_for(day(2026, 12, 17))
        .await
        .expect("batch 12-17");
    assert_eq!(prev_batch.status, "success");
    assert_eq!(env.analytics_alerts.batch_failed_calls().len(), 0);

    // 注入 12-18 跑批失败
    sqlx::query(
        "CREATE OR REPLACE FUNCTION analytics_fail_1218() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN IF NEW.stat_date = DATE '2026-12-18' THEN RAISE EXCEPTION 'simulated stat_daily insert failure'; \
         END IF; RETURN NEW; END; $$",
    )
    .execute(&env.pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE TRIGGER trg_analytics_fail_1218 BEFORE INSERT ON stat_daily \
         FOR EACH ROW EXECUTE FUNCTION analytics_fail_1218()",
    )
    .execute(&env.pool)
    .await
    .unwrap();

    let failed = env
        .analytics
        .run_daily_batch_for(day(2026, 12, 18))
        .await
        .expect("batch returns failed row");
    assert_eq!(failed.batch_no, "20261218");
    assert_eq!(failed.status, "failed");
    assert_eq!(failed.attempts, 3, "自动重试 3 次");
    assert!(failed.finished_at.is_none());
    assert!(failed
        .error_message
        .as_deref()
        .unwrap_or_default()
        .contains("simulated stat_daily insert failure"));
    // 批次表记录失败与尝试次数
    let row: (String, i32, Option<DateTime<Utc>>, Option<String>) = sqlx::query_as(
        "SELECT status, attempts, finished_at, error_message FROM stat_etl_batch WHERE stat_date = '2026-12-18'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(row.0, "failed");
    assert_eq!(row.1, 3);
    assert!(row.2.is_none());
    assert!(row.3.unwrap_or_default().contains("simulated"));
    // ANL-E-17：告警发出（仅 3 次重试后告警一次）
    let alerts = env.analytics_alerts.batch_failed_calls();
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0].0, day(2026, 12, 18));
    assert_eq!(alerts[0].1, 3);
    assert!(alerts[0].2.contains("simulated stat_daily insert failure"));
    // 保留上一版数据：12-17 未被覆盖，12-18 无汇总行
    let preserved: (i64, String) =
        sqlx::query_as("SELECT gmv, batch_no FROM stat_daily WHERE stat_date = '2026-12-17'")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(preserved, (50_000, "20261217".to_string()));
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*)::bigint FROM stat_daily WHERE stat_date = '2026-12-18'"
        )
        .fetch_one(&env.pool)
        .await
        .unwrap(),
        0
    );
    assert_eq!(row_count(&env, "stat_daily").await, 1);

    // ANL-E-08：看板黄条「数据延迟 · 数据更新至 12-17」，保留上一版数据
    let (status, body) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-17&end=2026-12-18",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "delayed overview: {body}");
    let freshness = &body["freshness"];
    assert_eq!(freshness["status"], "delayed");
    assert_eq!(freshness["status_label"], "数据延迟");
    assert_eq!(freshness["delayed"], true);
    assert_eq!(freshness["retry_count"].as_i64(), Some(3));
    let delay_message = freshness["delay_message"].as_str().unwrap();
    assert!(
        delay_message.contains("数据更新至 2026-12-17"),
        "{delay_message}"
    );
    assert!(
        delay_message.contains("保留上一版汇总值"),
        "{delay_message}"
    );
    assert!(delay_message.contains("已重试 3 次"), "{delay_message}");
    assert_eq!(freshness["message"], freshness["delay_message"]);
    assert_eq!(freshness["data_updated_to_label"], "2026-12-19 10:00:00");
    let trend = body["trend"].as_array().unwrap();
    assert_eq!(trend.len(), 2);
    assert_eq!(trend[0]["date"], "2026-12-17");
    assert_eq!(trend[0]["gmv"].as_i64(), Some(50_000));
    assert_eq!(trend[1]["date"], "2026-12-18");
    assert_eq!(trend[1]["has_data"], false);
    assert_eq!(trend[1]["gmv"], Value::Null);
    assert_eq!(trend[1]["missing"], true);
    // 上一版数据仍展示
    assert_eq!(body["metrics"]["gmv"].as_i64(), Some(50_000));
    assert_eq!(body["metrics"]["paid_orders"].as_i64(), Some(1));

    let (status, meta) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/meta?start=2026-12-17&end=2026-12-18",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "meta delayed: {meta}");
    assert_eq!(meta["delayed"], true);
    assert_eq!(meta["status_label"], "数据延迟");
    assert_eq!(meta["batch_status"], "failed");
    assert_eq!(meta["retry_count"].as_i64(), Some(3));
    assert_eq!(meta["last_batch_no"], "20261217");
    assert_eq!(meta["last_batch_date"], "2026-12-17");
    assert_eq!(meta["data_updated_to_label"], "2026-12-19 10:00:00");
    assert!(meta["delay_message"]
        .as_str()
        .unwrap()
        .contains("数据更新至 2026-12-17"));
    assert_eq!(meta["missing_dates"], json!(["2026-12-18"]));
    assert_eq!(meta["partial_missing"], true);

    // 恢复：移除故障并补齐 12-18 数据后重跑成功
    sqlx::query("DROP TRIGGER trg_analytics_fail_1218 ON stat_daily")
        .execute(&env.pool)
        .await
        .unwrap();
    sqlx::query("DROP FUNCTION analytics_fail_1218()")
        .execute(&env.pool)
        .await
        .unwrap();
    insert_order(
        &env,
        82,
        96,
        "paid",
        sh_at(2026, 12, 18, 10, 0, 0),
        Some(sh_at(2026, 12, 18, 10, 0, 0)),
        &[(spu, sku, 30_000, 1)],
    )
    .await;
    let recovered = env
        .analytics
        .run_daily_batch_for(day(2026, 12, 18))
        .await
        .expect("recovered batch");
    assert_eq!(recovered.status, "success");
    assert_eq!(recovered.attempts, 1);
    assert!(recovered.error_message.is_none());
    let (status, after) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-17&end=2026-12-18",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(after["freshness"]["delayed"], false);
    assert_eq!(after["freshness"]["status"], "summary");
    assert_eq!(after["freshness"]["status_label"], "已汇总 · 批次 20261218");
    assert_eq!(after["trend"][1]["gmv"].as_i64(), Some(30_000));
    assert_eq!(after["metrics"]["gmv"].as_i64(), Some(80_000));
}

// ---------------- ANL-E-09 部分日期缺失提示 ----------------

#[tokio::test]
async fn anl_e09_partial_missing_dates_notice() {
    let Some(env) = setup_env().await else { return };
    insert_category_node(&env, 8101, "服饰", 1, None).await;
    let (spu, sku) = insert_product_sku(&env, 8102, "缺数商品", "SPU8102", Some(8101)).await;
    insert_order(
        &env,
        91,
        97,
        "paid",
        sh_at(2026, 12, 16, 10, 0, 0),
        Some(sh_at(2026, 12, 16, 10, 0, 0)),
        &[(spu, sku, 40_000, 1)],
    )
    .await;
    insert_order(
        &env,
        92,
        98,
        "paid",
        sh_at(2026, 12, 18, 10, 0, 0),
        Some(sh_at(2026, 12, 18, 10, 0, 0)),
        &[(spu, sku, 60_000, 1)],
    )
    .await;
    // 只跑 12-16 与 12-18，跳过 12-17
    for date in [day(2026, 12, 16), day(2026, 12, 18)] {
        assert_eq!(
            env.analytics
                .run_daily_batch_for(date)
                .await
                .unwrap()
                .status,
            "success"
        );
    }
    assert_eq!(row_count(&env, "stat_daily").await, 2);

    let (status, body) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-16&end=2026-12-18",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "missing overview: {body}");
    let freshness = &body["freshness"];
    assert_eq!(freshness["delayed"], false);
    assert_eq!(freshness["status"], "summary");
    assert_eq!(freshness["status_label"], "已汇总 · 批次 20261218");
    assert_eq!(freshness["partial_missing"], true);
    assert_eq!(freshness["missing_dates"], json!(["2026-12-17"]));
    let notice = freshness["missing_notice"].as_str().unwrap();
    assert!(notice.contains("部分数据缺失"), "{notice}");
    assert!(notice.contains("2026-12-17"), "{notice}");
    assert!(notice.contains("1 天"), "{notice}");
    assert_eq!(freshness["message"], freshness["missing_notice"]);
    // 其余日期正常展示
    let trend = body["trend"].as_array().unwrap();
    assert_eq!(trend.len(), 3);
    assert_eq!(trend[0]["date"], "2026-12-16");
    assert_eq!(trend[0]["gmv"].as_i64(), Some(40_000));
    assert_eq!(trend[0]["has_data"], true);
    assert_eq!(trend[0]["missing"], false);
    assert_eq!(trend[1]["date"], "2026-12-17");
    assert_eq!(trend[1]["has_data"], false);
    assert_eq!(trend[1]["gmv"], Value::Null);
    assert_eq!(trend[1]["missing"], true);
    assert_eq!(trend[2]["date"], "2026-12-18");
    assert_eq!(trend[2]["gmv"].as_i64(), Some(60_000));
    assert_eq!(trend[2]["has_data"], true);
    assert_eq!(trend[2]["missing"], false);
    assert_eq!(body["metrics"]["gmv"].as_i64(), Some(100_000));
    assert_eq!(body["metrics"]["paid_orders"].as_i64(), Some(2));

    let (status, meta) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/meta?start=2026-12-16&end=2026-12-18",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(meta["partial_missing"], true);
    assert_eq!(meta["missing_dates"], json!(["2026-12-17"]));
    assert_eq!(meta["delayed"], false);
}

// ---------------- ANL-E-13 查询超时降级 ----------------

#[tokio::test]
async fn anl_e13_query_timeout_degradation() {
    let Some(mut env) = setup_env().await else {
        return;
    };
    insert_category_node(&env, 8001, "服饰", 1, None).await;
    let (spu, sku) = insert_product_sku(&env, 8002, "超时商品", "SPU8002", Some(8001)).await;
    insert_order(
        &env,
        101,
        99,
        "paid",
        sh_at(2026, 12, 19, 9, 0, 0),
        Some(sh_at(2026, 12, 19, 9, 0, 0)),
        &[(spu, sku, 90_000, 1)],
    )
    .await;
    env.set_analytics_timeout(0);
    let range = "start=2026-11-20&end=2026-12-19";

    let (status, overview) = get(
        &env,
        OP,
        READ,
        &format!("/admin/analytics/overview?{range}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "degraded overview: {overview}");
    assert_eq!(overview["degraded"], true);
    assert_eq!(overview["empty"], true);
    assert_eq!(overview["metrics"]["gmv"], Value::Null);
    assert_eq!(overview["trend"], json!([]));
    assert_eq!(overview["comparison"], Value::Null);
    assert!(overview["degradation_tip"]
        .as_str()
        .unwrap()
        .contains("收窄时间"));
    assert_eq!(overview["stock_turnover"]["source"], "degraded");
    // 区间含今日与历史日 → 新鲜度状态 mixed；仍返回口径版本与定义
    assert_eq!(overview["freshness"]["status"], "mixed");
    assert!(!overview["definitions"].as_array().unwrap().is_empty());

    let (status, goods) = get(&env, OP, READ, &format!("/admin/analytics/goods?{range}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(goods["degraded"], true);
    assert_eq!(goods["items"], json!([]));
    assert_eq!(goods["total"].as_i64(), Some(0));
    assert_eq!(goods["empty"], true);
    assert!(goods["degradation_tip"]
        .as_str()
        .unwrap()
        .contains("收窄时间"));
    assert!(!goods["note"].as_str().unwrap().is_empty());

    let (status, category) = get(
        &env,
        OP,
        READ,
        &format!("/admin/analytics/category?{range}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(category["degraded"], true);
    assert_eq!(category["items"], json!([]));
    assert!(category["degradation_tip"]
        .as_str()
        .unwrap()
        .contains("收窄时间"));

    let (status, distributors) = get(
        &env,
        OP,
        READ,
        &format!("/admin/analytics/distributors?{range}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(distributors["degraded"], true);
    assert_eq!(distributors["items"], json!([]));
    assert_eq!(distributors["top"], json!([]));
    assert_eq!(distributors["trend"], json!([]));
    assert!(distributors["degradation_tip"]
        .as_str()
        .unwrap()
        .contains("收窄时间"));

    let (status, users) = get(&env, OP, READ, &format!("/admin/analytics/users?{range}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(users["degraded"], true);
    assert_eq!(users["segments"], json!([]));
    assert_eq!(users["new_users_trend"], json!([]));
    assert_eq!(users["reconciliation_with_user_table"], false);
    assert!(users["degradation_tip"]
        .as_str()
        .unwrap()
        .contains("收窄时间"));

    // 权限与区间校验仍先于降级执行
    let (status, denied) = get(&env, 709, "", &format!("/admin/analytics/overview?{range}")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(denied["code"], "FORBIDDEN");
    let (status, bad_range) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-19&end=2026-12-18",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_range["code"], "RANGE_INVALID");
    let (status, bad_long) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2025-01-01&end=2026-12-31",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_long["code"], "RANGE_TOO_LONG");
}

// ---------------- ANL-E-14 对账差异 0.6% 触发告警与页面提示 ----------------

#[tokio::test]
async fn anl_e14_reconciliation_diff_alert() {
    let Some(env) = setup_env().await else { return };
    insert_category_node(&env, 7901, "服饰", 1, None).await;
    let (spu, sku) = insert_product_sku(&env, 7902, "对账商品", "SPU7902", Some(7901)).await;
    insert_order(
        &env,
        111,
        100,
        "paid",
        sh_at(2026, 12, 18, 10, 0, 0),
        Some(sh_at(2026, 12, 18, 10, 0, 0)),
        &[(spu, sku, 100_000, 1)],
    )
    .await;
    let batch = env
        .analytics
        .run_daily_batch_for(day(2026, 12, 18))
        .await
        .expect("batch 12-18");
    assert_eq!(batch.status, "success");
    // 跑批后自动对账无差异
    let first_rows: (i64, i32) = sqlx::query_as(
        "SELECT COUNT(*)::bigint, COALESCE(MAX(max_diff_bps), 0)::int FROM stat_reconciliation WHERE stat_date = '2026-12-18' AND alerted = false",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(first_rows.0 >= 1);
    assert_eq!(first_rows.1, 0);
    assert_eq!(env.analytics_alerts.reconciliation_calls().len(), 0);

    // 边界：汇总 100,500 vs 明细 100,000 → 50 bps（0.5%）不告警
    sqlx::query("UPDATE stat_daily SET gmv = 100500 WHERE stat_date = '2026-12-18'")
        .execute(&env.pool)
        .await
        .unwrap();
    let boundary = env
        .analytics
        .run_reconciliation(day(2026, 12, 18))
        .await
        .expect("reconcile boundary");
    assert!(!boundary.alerted);
    assert_eq!(boundary.max_diff_bps, 50);
    assert_eq!(boundary.threshold_bps, 50);
    assert_eq!(boundary.message, None);
    assert_eq!(env.analytics_alerts.reconciliation_calls().len(), 0);
    let gmv_item = boundary
        .items
        .iter()
        .find(|item| item.metric == "gmv")
        .unwrap();
    assert_eq!(gmv_item.stat_value, 100_500);
    assert_eq!(gmv_item.live_value, 100_000);
    assert_eq!(gmv_item.diff_bps, 50);
    assert!(!gmv_item.exceeded);

    // 汇总 100,600 vs 明细 100,000 → 60 bps（0.6%）> 0.5% → 告警并记录
    sqlx::query("UPDATE stat_daily SET gmv = 100600 WHERE stat_date = '2026-12-18'")
        .execute(&env.pool)
        .await
        .unwrap();
    let view = env
        .analytics
        .run_reconciliation(day(2026, 12, 18))
        .await
        .expect("reconcile alert");
    assert!(view.alerted);
    assert_eq!(view.max_diff_bps, 60);
    assert_eq!(view.threshold_bps, 50);
    assert_eq!(view.stat_date, Some(day(2026, 12, 18)));
    let gmv_item = view.items.iter().find(|item| item.metric == "gmv").unwrap();
    assert_eq!(gmv_item.stat_value, 100_600);
    assert_eq!(gmv_item.live_value, 100_000);
    assert_eq!(gmv_item.diff_bps, 60);
    assert!(gmv_item.exceeded);
    assert!(view
        .items
        .iter()
        .filter(|item| item.metric != "gmv")
        .all(|item| !item.exceeded));
    let message = view.message.as_deref().unwrap();
    assert!(message.contains("口径差异告警"), "{message}");
    assert!(message.contains("2026-12-18"), "{message}");
    assert!(message.contains("0.60%"), "{message}");
    assert!(message.contains("0.50%"), "{message}");
    let alerts = env.analytics_alerts.reconciliation_calls();
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0].0, day(2026, 12, 18));
    assert_eq!(alerts[0].1, 60);
    let alert_detail = alerts[0].2.as_array().unwrap();
    assert!(alert_detail
        .iter()
        .any(|item| item["metric"] == "gmv" && item["exceeded"] == true));
    let latest: (bool, i32) = sqlx::query_as(
        "SELECT alerted, max_diff_bps FROM stat_reconciliation WHERE stat_date = '2026-12-18' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(latest, (true, 60));

    // 页面标注口径差异提示（总览 + meta）
    let (status, body) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-18&end=2026-12-18",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "overview alert: {body}");
    assert_eq!(body["freshness"]["reconciliation_alerted"], true);
    let recon_msg = body["freshness"]["reconciliation_message"]
        .as_str()
        .unwrap();
    assert!(recon_msg.contains("口径差异告警"));
    assert!(recon_msg.contains("0.60%"));
    assert_eq!(body["reconciliation"]["alerted"], true);
    assert_eq!(body["reconciliation"]["max_diff_bps"].as_i64(), Some(60));
    assert_eq!(body["reconciliation"]["threshold_bps"].as_i64(), Some(50));
    assert_eq!(body["reconciliation"]["stat_date"], "2026-12-18");
    let item = body["reconciliation"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["metric"] == "gmv")
        .unwrap();
    assert_eq!(item["stat_value"].as_i64(), Some(100_600));
    assert_eq!(item["live_value"].as_i64(), Some(100_000));
    assert_eq!(item["diff_bps"].as_i64(), Some(60));
    assert_eq!(item["exceeded"], true);
    assert_eq!(body["metrics"]["gmv"].as_i64(), Some(100_600));

    let (status, meta) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/meta?start=2026-12-18&end=2026-12-18",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(meta["reconciliation"]["alerted"], true);
    assert!(meta["reconciliation"]["message"]
        .as_str()
        .unwrap()
        .contains("口径差异告警"));
}

// ---------------- ANL-E-01 / E-02 权限拒绝且不返回指标 ----------------

#[tokio::test]
async fn anl_e01_e02_permission_denied_and_logged() {
    let Some(env) = setup_env().await else { return };
    let no_read = 704i64;
    let no_export = 705i64;
    let range = "start=2026-12-19&end=2026-12-19";

    // 未登录
    let (status, unauth) = request(
        &env,
        Method::GET,
        &format!("/admin/analytics/overview?{range}"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(unauth.get("metrics").is_none());

    // ANL-E-01：无 analytics:read → 403 且不返回任何指标
    for (path, action) in [
        ("overview", "analytics.overview"),
        ("goods", "analytics.goods"),
        ("category", "analytics.category"),
        ("distributors", "analytics.distributors"),
        ("users", "analytics.users"),
        ("meta", "analytics.meta"),
        ("exports", "analytics.exports"),
    ] {
        let (status, body) = get(
            &env,
            no_read,
            "",
            &format!("/admin/analytics/{path}?{range}"),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {body}");
        assert_eq!(body["code"], "FORBIDDEN", "{path}");
        assert!(body.get("metrics").is_none(), "{path}");
        assert!(body.get("items").is_none(), "{path}");
        assert!(body.get("trend").is_none(), "{path}");
        assert!(!body.to_string().contains("gmv"), "{path}: {body}");
        let logs = logs_for(&env, no_read, action).await;
        assert_eq!(logs.len(), 1, "{path} denied log");
        assert_eq!(logs[0].module, "analytics");
        assert_eq!(logs[0].result, 0);
        assert_eq!(logs[0].error_code.as_deref(), Some("FORBIDDEN"));
    }

    // ANL-E-02：有 analytics:read 但无 analytics:export → 创建导出 403 且不建任务
    let (status, denied) = api(
        &env,
        no_export,
        READ,
        Method::POST,
        "/admin/analytics/exports",
        Some(json!({ "data_scope": "overview", "start": "2026-12-19", "end": "2026-12-19" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "export denied: {denied}");
    assert_eq!(denied["code"], "FORBIDDEN");
    assert_eq!(row_count(&env, "export_task").await, 0);
    let export_logs = logs_for(&env, no_export, "analytics.export.create").await;
    assert_eq!(export_logs.len(), 1);
    assert_eq!(export_logs[0].result, 0);
    assert_eq!(export_logs[0].error_code.as_deref(), Some("FORBIDDEN"));

    // D-07-01：仅 analytics:read 不可读导出列表，同样要求 analytics:export
    let (status, list_denied) = get(&env, no_export, READ, "/admin/analytics/exports").await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "read-only list: {list_denied}"
    );
    assert_eq!(list_denied["code"], "FORBIDDEN");
    assert!(list_denied.get("items").is_none());
    let list_logs = logs_for(&env, no_export, "analytics.exports").await;
    assert_eq!(list_logs.len(), 1);
    assert_eq!(list_logs[0].module, "analytics");
    assert_eq!(list_logs[0].result, 0);
    assert_eq!(list_logs[0].error_code.as_deref(), Some("FORBIDDEN"));
    // 重试/URL 同样要求 analytics:export
    let (status, retry_denied) = api(
        &env,
        no_export,
        READ,
        Method::POST,
        "/admin/analytics/exports/1/retry",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(retry_denied["code"], "FORBIDDEN");
    let (status, url_denied) = get(&env, no_export, READ, "/admin/analytics/exports/1/url").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(url_denied["code"], "FORBIDDEN");
}

// ---------------- D-07-01 导出列表需 analytics:export ----------------

#[tokio::test]
async fn anl_d07_01_export_list_requires_export_permission() {
    let Some(env) = setup_env().await else {
        return;
    };
    let read_only = 760i64;
    let export_only = 761i64;
    let super_op = 762i64;

    // 仅 analytics:read：读导出列表 403、不返回任务、写失败日志
    let (status, denied) = get(&env, read_only, READ, "/admin/analytics/exports").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "read-only list: {denied}");
    assert_eq!(denied["code"], "FORBIDDEN");
    assert!(
        denied.get("items").is_none(),
        "must not leak items: {denied}"
    );
    let logs = logs_for(&env, read_only, "analytics.exports").await;
    assert_eq!(logs.len(), 1, "read-only denied log");
    assert_eq!(logs[0].module, "analytics");
    assert_eq!(logs[0].result, 0);
    assert_eq!(logs[0].error_code.as_deref(), Some("FORBIDDEN"));

    // 仅 analytics:export（不含 analytics:read）：可创建且可读列表
    let (status, created) = api(
        &env,
        export_only,
        "analytics:export",
        Method::POST,
        "/admin/analytics/exports",
        Some(json!({
            "data_scope": "overview",
            "start": "2026-12-18",
            "end": "2026-12-19",
            "scope": "all"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "export-only create: {created}");
    let task_id = created["id"].as_i64().unwrap();
    assert_eq!(created["status"], "queued");
    assert_eq!(created["user_id"].as_i64(), Some(export_only));
    env.analytics
        .process_pending_exports(10)
        .await
        .expect("process exports");

    let (status, list) = get(
        &env,
        export_only,
        "analytics:export",
        "/admin/analytics/exports",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "export-only list: {list}");
    assert_eq!(list["total"].as_i64(), Some(1));
    assert_eq!(list["items"][0]["id"].as_i64(), Some(task_id));
    assert_eq!(list["items"][0]["status"], "success");
    let (status, url) = get(
        &env,
        export_only,
        "analytics:export",
        &format!("/admin/analytics/exports/{task_id}/url"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "export-only url: {url}");
    assert!(url["url"]
        .as_str()
        .unwrap_or_default()
        .contains("/download"));

    // 超管：可读列表且可创建（仅看本人任务）
    let (status, super_list) = get(&env, super_op, "super_admin", "/admin/analytics/exports").await;
    assert_eq!(status, StatusCode::OK, "super list: {super_list}");
    assert_eq!(super_list["total"].as_i64(), Some(0));
    let (status, super_created) = api(
        &env,
        super_op,
        "super_admin",
        Method::POST,
        "/admin/analytics/exports",
        Some(json!({
            "data_scope": "overview",
            "start": "2026-12-19",
            "end": "2026-12-19",
            "scope": "all"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "super create: {super_created}");
    let (status, super_list) = get(&env, super_op, "super_admin", "/admin/analytics/exports").await;
    assert_eq!(
        status,
        StatusCode::OK,
        "super list after create: {super_list}"
    );
    assert_eq!(super_list["total"].as_i64(), Some(1));
    assert_eq!(
        super_list["items"][0]["id"].as_i64(),
        super_created["id"].as_i64()
    );
}

// ---------------- 只读分析：不写业务表 ----------------

#[tokio::test]
async fn analytics_readonly_does_not_modify_business_tables() {
    let Some(env) = setup_env().await else {
        return;
    };
    insert_category_node(&env, 7801, "服饰", 1, None).await;
    insert_category_node(&env, 7802, "外套", 2, Some(7801)).await;
    let (spu, sku) = insert_product_sku(&env, 7803, "只读商品", "SPU7803", Some(7802)).await;
    insert_user_at(&env, 101, "只读用户甲", sh_at(2026, 12, 19, 8, 0, 0)).await;
    insert_user_at(&env, 102, "只读用户乙", sh_at(2026, 12, 19, 8, 5, 0)).await;
    insert_distributor(&env, 7810, 101, "DIST7810", sh_at(2026, 12, 1, 8, 0, 0)).await;
    let order = insert_order(
        &env,
        121,
        101,
        "paid",
        sh_at(2026, 12, 19, 9, 0, 0),
        Some(sh_at(2026, 12, 19, 9, 0, 0)),
        &[(spu, sku, 120_000, 1)],
    )
    .await;
    let order2 = insert_order(
        &env,
        122,
        102,
        "paid",
        sh_at(2026, 12, 19, 9, 5, 0),
        Some(sh_at(2026, 12, 19, 9, 5, 0)),
        &[(spu, sku, 80_000, 1)],
    )
    .await;
    let item_id = order_item_of(&env, order.id, sku).await;
    insert_after_sale_refund(
        &env,
        1,
        order.id,
        101,
        item_id,
        sku,
        1,
        20_000,
        sh_at(2026, 12, 19, 9, 10, 0),
    )
    .await;
    insert_whole_refund(&env, 2, order2.id, 5_000, sh_at(2026, 12, 19, 9, 15, 0)).await;
    insert_commission(
        &env,
        1,
        &order.order_no,
        7810,
        101,
        1,
        12_000,
        "settled",
        0,
        0,
        0,
        sh_at(2026, 12, 19, 9, 1, 0),
    )
    .await;
    insert_inventory_ledger(
        &env,
        1,
        sku,
        "initial",
        500,
        0,
        500,
        0,
        0,
        sh_at(2026, 12, 1, 8, 0, 0),
    )
    .await;
    insert_inventory_ledger(
        &env,
        2,
        sku,
        "deduct",
        -10,
        500,
        490,
        0,
        0,
        sh_at(2026, 12, 19, 9, 1, 0),
    )
    .await;

    let tables = [
        "orders",
        "order_item",
        "refund",
        "after_sale",
        "after_sale_item",
        "commission_ledger",
        "distributor",
        "inventory_ledger",
        "\"user\"",
        "category",
        "product",
        "sku",
        "shipment",
        "order_log",
    ];
    let mut before = HashMap::new();
    for table in tables {
        before.insert(table, table_digest(&env, table).await);
    }
    let op_log_before = row_count(&env, "operation_log").await;

    // 执行全部只读分析 + 跑批 + 对账 + 归档 + 导出 + 范围配置
    let range = "start=2026-12-19&end=2026-12-19";
    for path in [
        "overview",
        "goods",
        "category",
        "distributors",
        "users",
        "meta",
        "scopes",
    ] {
        let (status, body) = get(
            &env,
            OP,
            READ_EXPORT,
            &format!("/admin/analytics/{path}?{range}"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
    }
    assert_eq!(
        env.analytics
            .run_daily_batch_for(day(2026, 12, 18))
            .await
            .unwrap()
            .status,
        "success"
    );
    env.analytics
        .run_reconciliation(day(2026, 12, 18))
        .await
        .unwrap();
    env.analytics
        .archive_expired_stats(fixed_now())
        .await
        .unwrap();
    let (status, created) = api(
        &env,
        OP,
        READ_EXPORT,
        Method::POST,
        "/admin/analytics/exports",
        Some(json!({ "data_scope": "overview", "start": "2026-12-18", "end": "2026-12-19" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "export create: {created}");
    let task_id = created["id"].as_i64().unwrap();
    assert_eq!(env.analytics.process_pending_exports(10).await.unwrap(), 1);
    let (_, url_body) = get(
        &env,
        OP,
        READ_EXPORT,
        &format!("/admin/analytics/exports/{task_id}/url"),
    )
    .await;
    let (status, _, _, _) = raw_get(&env, OP, READ_EXPORT, url_body["url"].as_str().unwrap()).await;
    assert_eq!(status, StatusCode::OK);
    // 越权访问同样只写操作日志
    let (status, _) = get(&env, 709, "", &format!("/admin/analytics/overview?{range}")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 业务表任何值均未改变
    for table in tables {
        let after = table_digest(&env, table).await;
        assert_eq!(
            before.get(table),
            Some(&after),
            "业务表 {table} 被分析模块改写"
        );
    }
    // 08/03 等业务表计数同样不变
    assert_eq!(row_count(&env, "orders").await, 2);
    assert_eq!(row_count(&env, "refund").await, 2);
    // 分析自有表与操作日志有写入（只读分析允许写操作日志）
    assert_eq!(row_count(&env, "stat_daily").await, 1);
    assert_eq!(row_count(&env, "export_task").await, 1);
    assert!(row_count(&env, "operation_log").await > op_log_before);
    // 跑批前后同一响应指标与实时口径一致
    let (_, overview) = get(
        &env,
        OP,
        READ_EXPORT,
        "/admin/analytics/overview?start=2026-12-19&end=2026-12-19",
    )
    .await;
    assert_eq!(overview["metrics"]["gmv"].as_i64(), Some(200_000));
    assert_eq!(overview["metrics"]["refund_amount"].as_i64(), Some(25_000));
    assert_eq!(overview["metrics"]["net_gmv"].as_i64(), Some(175_000));
}

// ---------------- 迁移 up/down 可逆（独立时间戳） ----------------

#[tokio::test]
async fn analytics_migration_up_down_is_reversible() {
    let Some(env) = setup_env().await else { return };
    let analytics_tables = [
        "stat_daily",
        "stat_goods_daily",
        "stat_category_daily",
        "stat_distributor_daily",
        "stat_user_daily",
        "stat_etl_batch",
        "stat_reconciliation",
        "analytics_role_scope",
        "export_task",
        "export_file",
    ];
    let analytics_indexes = [
        "idx_stat_daily_archived",
        "idx_stat_goods_amount",
        "idx_stat_goods_id_date",
        "idx_stat_category_amount",
        "idx_stat_distributor_id_date",
        "idx_orders_paid_at",
        "idx_orders_paid_user",
        "idx_order_item_spu",
        "idx_refund_success_time",
        "idx_commission_ledger_created",
        "idx_order_log_operator",
        "idx_inventory_ledger_biz_time",
        "idx_distributor_created_at",
    ];
    let schema = env.schema.clone();
    let table_exists = |schema: String, name: &'static str, pool: sqlx::PgPool| async move {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*)::bigint FROM information_schema.tables \
             WHERE table_schema = $1 AND table_name = $2",
        )
        .bind(schema)
        .bind(name)
        .fetch_one(&pool)
        .await
        .unwrap()
            > 0
    };
    let index_exists = |schema: String, name: &'static str, pool: sqlx::PgPool| async move {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*)::bigint FROM pg_indexes WHERE schemaname = $1 AND indexname = $2",
        )
        .bind(schema)
        .bind(name)
        .fetch_one(&pool)
        .await
        .unwrap()
            > 0
    };

    for table in analytics_tables {
        assert!(
            table_exists(schema.clone(), table, env.pool.clone()).await,
            "迁移后应存在表 {table}"
        );
    }
    for index in analytics_indexes {
        assert!(
            index_exists(schema.clone(), index, env.pool.clone()).await,
            "迁移后应存在索引 {index}"
        );
    }

    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("migrations");
    let down_sql =
        std::fs::read_to_string(dir.join("20261225220000_create_analytics_module.down.sql"))
            .expect("read analytics down migration");
    let up_sql = std::fs::read_to_string(dir.join("20261225220000_create_analytics_module.up.sql"))
        .expect("read analytics up migration");

    // down：移除 07 表、索引与序列；既有业务表保持完整
    {
        let mut conn = env.pool.acquire().await.unwrap();
        sqlx::raw_sql(&down_sql)
            .execute(&mut *conn)
            .await
            .expect("apply analytics down migration");
    }
    for table in analytics_tables {
        assert!(
            !table_exists(schema.clone(), table, env.pool.clone()).await,
            "down 后表 {table} 应被删除"
        );
    }
    for index in analytics_indexes {
        assert!(
            !index_exists(schema.clone(), index, env.pool.clone()).await,
            "down 后索引 {index} 应被删除"
        );
    }
    let seq_exists: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = $1 AND c.relname = 'export_task_no_seq'",
    )
    .bind(&schema)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(seq_exists, 0);
    for kept in [
        "orders",
        "order_item",
        "refund",
        "commission_ledger",
        "inventory_ledger",
        "distributor",
        "order_log",
    ] {
        assert!(
            table_exists(schema.clone(), kept, env.pool.clone()).await,
            "down 不应影响业务表 {kept}"
        );
    }
    // 既有数据可继续访问
    let orders_left: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM orders")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(orders_left, 0);

    // up：完整恢复
    {
        let mut conn = env.pool.acquire().await.unwrap();
        sqlx::raw_sql(&up_sql)
            .execute(&mut *conn)
            .await
            .expect("re-apply analytics up migration");
    }
    for table in analytics_tables {
        assert!(
            table_exists(schema.clone(), table, env.pool.clone()).await,
            "重新 up 后表 {table} 应恢复"
        );
    }
    for index in analytics_indexes {
        assert!(
            index_exists(schema.clone(), index, env.pool.clone()).await,
            "重新 up 后索引 {index} 应恢复"
        );
    }
    let seq_exists: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = $1 AND c.relname = 'export_task_no_seq'",
    )
    .bind(&schema)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(seq_exists, 1);
    // 恢复后分析表可正常写入查询
    sqlx::query(
        "INSERT INTO stat_daily (stat_date, gmv, paid_orders, refund_amount, refund_orders, new_users, \
         order_users, batch_no, cal_version) VALUES (DATE '2026-12-18', 100, 1, 0, 0, 0, 1, '20261218', 'v1')",
    )
    .execute(&env.pool)
    .await
    .expect("insert stat_daily after re-up");
    let (status, body) = get(
        &env,
        OP,
        READ,
        "/admin/analytics/overview?start=2026-12-18&end=2026-12-18",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "overview after re-up: {body}");
    assert_eq!(body["metrics"]["gmv"].as_i64(), Some(100));
}

// ---------------- 性能 2-4：分析接口同键在途请求合并（single-flight） ----------------

/// 抹掉 `freshness.cache` 中随请求路径变化的字段，用于跨「合并 / 缓存命中」比较口径。
fn normalize_freshness_cache(value: &Value) -> Value {
    let mut cloned = value.clone();
    if let Some(freshness) = cloned.get_mut("freshness") {
        if let Some(cache) = freshness.get_mut("cache") {
            if let Some(map) = cache.as_object_mut() {
                map.insert("hit".to_string(), Value::Null);
                map.insert("refreshed_at".to_string(), Value::Null);
            }
        }
    }
    cloned
}

/// 并发发起 `times` 个完全相同的 GET，返回状态码与原始响应字节。
async fn burst_get(
    env: &TestEnv,
    token: &str,
    uri: &str,
    times: usize,
) -> Vec<(StatusCode, Vec<u8>)> {
    let router = env.router.clone();
    let mut handles = Vec::with_capacity(times);
    for _ in 0..times {
        let router = router.clone();
        let token = token.to_string();
        let uri = uri.to_string();
        handles.push(tokio::spawn(async move {
            let req = Request::builder()
                .method(Method::GET)
                .uri(uri)
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap();
            let resp = router.oneshot(req).await.unwrap();
            let status = resp.status();
            let bytes = resp
                .into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes()
                .to_vec();
            (status, bytes)
        }));
    }
    let mut out = Vec::with_capacity(times);
    for handle in handles {
        out.push(handle.await.unwrap());
    }
    out
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn anl_perf_2_4_t1_64_concurrent_same_params_single_compute() {
    let Some(env) = setup_env().await else { return };
    env.analytics_cache.clear();
    let token = env.auth_token(OP, READ).await;
    let uri = "/admin/analytics/overview?start=2026-12-19&end=2026-12-19";
    let before = env.analytics.compute_calls();

    let responses = burst_get(&env, &token, uri, 64).await;

    assert_eq!(
        env.analytics.compute_calls() - before,
        1,
        "冷缓存 64 并发同参只允许 1 次回源（改前 64）"
    );
    assert_eq!(env.analytics.in_flight_len(), 0, "在途登记必须清空");

    let mut miss_bytes: Option<Vec<u8>> = None;
    for (status, bytes) in &responses {
        assert_eq!(*status, StatusCode::OK);
        let value: Value = serde_json::from_slice(bytes).unwrap();
        if value["freshness"]["cache"]["hit"] == Value::Bool(false) {
            match &miss_bytes {
                None => miss_bytes = Some(bytes.clone()),
                Some(first) => {
                    assert_eq!(first, bytes, "合并等待方与领跑者响应必须逐字节一致")
                }
            }
        }
    }
    assert!(miss_bytes.is_some(), "至少应有 1 个未命中（合并）响应");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn anl_perf_2_4_t2_64_concurrent_8_param_groups() {
    let Some(env) = setup_env().await else { return };
    let uris: Vec<String> = (0..8)
        .map(|i| {
            format!(
                "/admin/analytics/goods?start=2026-12-19&end=2026-12-19&page=1&page_size={}",
                10 + i * 5
            )
        })
        .collect();
    let token = env.auth_token(OP, READ).await;

    // 先各自单独请求，记录每组基线。
    let mut solo: Vec<Value> = Vec::with_capacity(uris.len());
    for uri in &uris {
        let (status, body) = get(&env, OP, READ, uri).await;
        assert_eq!(status, StatusCode::OK, "solo failed: {body}");
        solo.push(body);
    }

    env.analytics_cache.clear();
    let before = env.analytics.compute_calls();

    let router = env.router.clone();
    let mut handles = Vec::with_capacity(uris.len() * 8);
    for uri in &uris {
        for _ in 0..8 {
            let router = router.clone();
            let token = token.clone();
            let uri = uri.clone();
            handles.push(tokio::spawn(async move {
                let req = Request::builder()
                    .method(Method::GET)
                    .uri(uri.clone())
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap();
                let resp = router.oneshot(req).await.unwrap();
                let status = resp.status();
                let bytes = resp
                    .into_body()
                    .collect()
                    .await
                    .unwrap()
                    .to_bytes()
                    .to_vec();
                (uri, status, bytes)
            }));
        }
    }

    for handle in handles {
        let (uri, status, bytes) = handle.await.unwrap();
        assert_eq!(status, StatusCode::OK);
        let group = uris.iter().position(|item| item == &uri).unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            normalize_freshness_cache(&value),
            normalize_freshness_cache(&solo[group]),
            "各组结果必须与单独请求一致，且不得跨组串数据：{uri}"
        );
    }
    assert_eq!(
        env.analytics.compute_calls() - before,
        8,
        "8 组不同参数只允许 8 次回源"
    );
    assert_eq!(env.analytics.in_flight_len(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn anl_perf_2_4_t3_scoped_actor_not_shared() {
    let Some(env) = setup_env().await else { return };
    insert_category_node(&env, 9001, "服饰", 1, None).await;
    insert_category_node(&env, 9002, "外套", 2, Some(9001)).await;
    let cat_op = 702i64;
    set_role_scope(&env, cat_op, READ, "category", vec![9002]).await;
    env.analytics_cache.clear();

    let token_all = env.auth_token(OP, READ).await;
    let token_cat = env.auth_token(cat_op, READ).await;
    let uri = "/admin/analytics/overview?start=2026-12-19&end=2026-12-19".to_string();
    let before = env.analytics.compute_calls();

    let router_a = env.router.clone();
    let router_b = env.router.clone();
    let uri_a = uri.clone();
    let uri_b = uri.clone();
    let a = tokio::spawn(async move {
        let req = Request::builder()
            .method(Method::GET)
            .uri(uri_a)
            .header("authorization", format!("Bearer {token_all}"))
            .body(Body::empty())
            .unwrap();
        let resp = router_a.oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = resp
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec();
        (status, bytes)
    });
    let b = tokio::spawn(async move {
        let req = Request::builder()
            .method(Method::GET)
            .uri(uri_b)
            .header("authorization", format!("Bearer {token_cat}"))
            .body(Body::empty())
            .unwrap();
        let resp = router_b.oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = resp
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec();
        (status, bytes)
    });

    let (status_a, bytes_a) = a.await.unwrap();
    let (status_b, bytes_b) = b.await.unwrap();
    assert_eq!(status_a, StatusCode::OK);
    assert_eq!(status_b, StatusCode::OK);
    let body_a: Value = serde_json::from_slice(&bytes_a).unwrap();
    let body_b: Value = serde_json::from_slice(&bytes_b).unwrap();
    assert_eq!(body_a["scope"], "all");
    assert_eq!(body_b["scope"], "category");
    assert_eq!(
        env.analytics.compute_calls() - before,
        2,
        "不同 actor / 数据范围不得共享在途结果"
    );
    assert_eq!(env.analytics.in_flight_len(), 0);
}

#[tokio::test]
async fn anl_perf_2_4_t8_cache_hit_path_no_regression() {
    let Some(env) = setup_env().await else { return };
    env.analytics_cache.clear();
    let uri = "/admin/analytics/overview?start=2026-12-19&end=2026-12-19";

    let (status, first) = get(&env, OP, READ, uri).await;
    assert_eq!(status, StatusCode::OK, "first overview failed: {first}");
    assert_eq!(first["freshness"]["cache"]["hit"], false);
    assert_eq!(first["freshness"]["cache"]["ttl_seconds"], 300);
    let after_first = env.analytics.compute_calls();
    let sets_after_first = env.analytics_cache.sets();
    assert_eq!(sets_after_first, 1, "仅领跑者写一次缓存");

    for _ in 0..5 {
        let (status, body) = get(&env, OP, READ, uri).await;
        assert_eq!(status, StatusCode::OK, "cached overview failed: {body}");
        assert_eq!(body["freshness"]["cache"]["hit"], true, "命中必须直接返回");
        assert_eq!(body["freshness"]["cache"]["ttl_seconds"], 300);
        assert_eq!(body["metrics"], first["metrics"], "命中口径不得变化");
    }

    assert_eq!(
        env.analytics.compute_calls(),
        after_first,
        "命中路径不得触发回源"
    );
    assert_eq!(env.analytics.in_flight_len(), 0);
    assert_eq!(
        env.analytics_cache.sets(),
        sets_after_first,
        "命中路径不得重复写缓存"
    );
}

#[tokio::test]
async fn anl_perf_2_4_t9_history_range_not_merged_or_cached() {
    let Some(env) = setup_env().await else { return };
    env.analytics_cache.clear();
    // 区间不含今天：现状不读不写缓存，因此也不合并。
    let uri = "/admin/analytics/overview?start=2026-12-01&end=2026-12-10";
    let before = env.analytics.compute_calls();
    let sets_before = env.analytics_cache.sets();

    for _ in 0..3 {
        let (status, body) = get(&env, OP, READ, uri).await;
        assert_eq!(status, StatusCode::OK, "history overview failed: {body}");
    }

    assert_eq!(
        env.analytics.compute_calls() - before,
        3,
        "纯历史区间不合并"
    );
    assert_eq!(
        env.analytics_cache.sets(),
        sets_before,
        "纯历史区间不得落缓存"
    );
    assert_eq!(env.analytics.in_flight_len(), 0);
}
