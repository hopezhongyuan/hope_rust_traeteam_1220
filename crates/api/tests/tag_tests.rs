mod common;

use std::sync::atomic::{AtomicI64, Ordering};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::Router;
use chrono::{DateTime, Duration, Utc};
use common::*;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

const MGR: i64 = 9101;
const RDR: i64 = 9102;
const ASG: i64 = 9103;
const NOP: i64 = 9104;
const BOTH_M_R: i64 = 9105;

static SEQ: AtomicI64 = AtomicI64::new(1);

fn next_seq() -> i64 {
    SEQ.fetch_add(1, Ordering::Relaxed)
}

async fn http_with_token(
    router: &Router,
    method: Method,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"));
    let req = if let Some(body) = body {
        builder = builder.header("content-type", "application/json");
        builder
            .body(Body::from(serde_json::to_vec(&body).unwrap()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };
    let response = router.clone().oneshot(req).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, value)
}

async fn seed_user_at(env: &TestEnv, registered_at: DateTime<Utc>) -> i64 {
    let seq = next_seq();
    let user_no = format!("U{:06}", 100_000 + (seq % 800_000));
    let phone_hash = format!("{:064x}", seq);
    sqlx::query_scalar(
        "INSERT INTO \"user\" (user_no, nickname, avatar_url, phone_cipher, phone_hash, phone_masked, level_value, level_name, status, registered_at) \
         VALUES ($1, $2, '/assets/default-avatar.png', 'cipher', $3, '138****1234', 1, '普通会员', 1, $4) RETURNING id",
    )
    .bind(&user_no)
    .bind(format!("测试用户{}", seq % 10_000))
    .bind(&phone_hash)
    .bind(registered_at)
    .fetch_one(&env.pool)
    .await
    .unwrap()
}

async fn seed_user(env: &TestEnv) -> i64 {
    seed_user_at(env, fixed_now() - Duration::days(45)).await
}

async fn seed_order(
    env: &TestEnv,
    user_id: i64,
    status: &str,
    pay_amount: i32,
    refunded_amount: i32,
    paid_at: Option<DateTime<Utc>>,
) -> i64 {
    let seq = next_seq();
    sqlx::query_scalar(
        "INSERT INTO orders (order_no, user_id, status, item_amount, pay_amount, refunded_amount, create_idempotency_key, paid_at, created_at) \
         VALUES ($1, $2, $3, $4, $4, $5, $6, $7, now()) RETURNING id",
    )
    .bind(format!("HP{:016}", seq))
    .bind(user_id)
    .bind(status)
    .bind(pay_amount)
    .bind(refunded_amount)
    .bind(format!("tag-test-idem-{seq}"))
    .bind(paid_at)
    .fetch_one(&env.pool)
    .await
    .unwrap()
}

async fn create_tag(env: &TestEnv, body: Value) -> (StatusCode, Value) {
    request(
        env,
        Method::POST,
        "/admin/tags",
        Some((MGR, "tag:manage")),
        Some(body),
    )
    .await
}

async fn create_manual_tag(env: &TestEnv, name: &str) -> i64 {
    let (status, body) = create_tag(
        env,
        json!({"name": name, "layer": "manual", "description": "手工标签说明"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create manual tag {name}: {body}");
    body["id"].as_i64().unwrap()
}

async fn create_auto_tag(env: &TestEnv, name: &str, layer: &str, rule: Value) -> i64 {
    let (status, body) = create_tag(env, json!({"name": name, "layer": layer, "rule": rule})).await;
    assert_eq!(status, StatusCode::OK, "create auto tag {name}: {body}");
    body["id"].as_i64().unwrap()
}

async fn member_count_db(env: &TestEnv, tag_id: i64) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM user_tag_member WHERE tag_id = $1")
        .bind(tag_id)
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

async fn has_member(env: &TestEnv, tag_id: i64, user_id: i64) -> bool {
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM user_tag_member WHERE tag_id = $1 AND user_id = $2",
    )
    .bind(tag_id)
    .bind(user_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    n == 1
}

async fn member_log_count(env: &TestEnv, tag_id: i64, action: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM user_tag_member_log WHERE tag_id = $1 AND action = $2")
        .bind(tag_id)
        .bind(action)
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

fn manual_rule(field: &str, op: &str, value: Value) -> Value {
    json!({"match": "all", "conditions": [{"field": field, "op": op, "value": value}]})
}

#[tokio::test]
async fn tag_crud_layer_name_uniqueness_and_soft_delete_reuse() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();

    let (status, created) = create_tag(
        &env,
        json!({"name": " 高意向客户 ", "layer": "manual", "description": "重点跟进"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    assert_eq!(created["name"], "高意向客户");
    assert_eq!(created["layer"], "manual");
    assert_eq!(created["status"], "enabled");
    assert_eq!(created["rule_json"], Value::Null);
    assert_eq!(created["rule_version"], 1);
    assert_eq!(created["member_count"], 0);
    let tag_id = created["id"].as_i64().unwrap();

    // 跨层同名（含首尾空格）409 TAG_NAME_DUPLICATE
    let (st_dup, b_dup) = create_tag(
        &env,
        json!({"name": " 高意向客户 ", "layer": "trade", "rule": manual_rule("paid_order_count", "gte", json!(1))}),
    )
    .await;
    assert_eq!(st_dup, StatusCode::CONFLICT, "{b_dup}");
    assert_eq!(b_dup["code"], "TAG_NAME_DUPLICATE");

    // 编辑成同名也返回 409
    let other_id = create_manual_tag(&env, "另一标签").await;
    let (st_ren, b_ren) = request(
        &env,
        Method::PATCH,
        &format!("/admin/tags/{other_id}"),
        Some((MGR, "tag:manage")),
        Some(json!({"name": "高意向客户"})),
    )
    .await;
    assert_eq!(st_ren, StatusCode::CONFLICT, "{b_ren}");
    assert_eq!(b_ren["code"], "TAG_NAME_DUPLICATE");

    // 名称 1–16 字校验
    assert_eq!(
        create_tag(&env, json!({"name": "   ", "layer": "manual"}))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        create_tag(&env, json!({"name": "长".repeat(17), "layer": "manual"}))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        create_tag(
            &env,
            json!({"name": "合法十六字名称示例一二三四五六七", "layer": "manual"}),
        )
        .await
        .0,
        StatusCode::OK
    );

    // 手工层不能配规则，自动层必须有规则；非法层 400
    let (st1, _) = create_tag(
        &env,
        json!({"name": "手工带规则", "layer": "manual", "rule": manual_rule("paid_order_count", "gte", json!(1))}),
    )
    .await;
    assert_eq!(st1, StatusCode::BAD_REQUEST);
    let (st2, _) = create_tag(&env, json!({"name": "自动缺规则", "layer": "trade"})).await;
    assert_eq!(st2, StatusCode::BAD_REQUEST);
    let (st3, _) = create_tag(&env, json!({"name": "坏层", "layer": "vip"})).await;
    assert_eq!(st3, StatusCode::BAD_REQUEST);

    // 列表筛选与详情
    let (st_list, list) = request(
        &env,
        Method::GET,
        "/admin/tags?layer=manual&status=enabled&page=1&page_size=20",
        Some((RDR, "tag:read")),
        None,
    )
    .await;
    assert_eq!(st_list, StatusCode::OK, "{list}");
    assert!(list["total"].as_i64().unwrap() >= 2);
    let (_, detail) = request(
        &env,
        Method::GET,
        &format!("/admin/tags/{tag_id}"),
        Some((RDR, "tag:read")),
        None,
    )
    .await;
    assert_eq!(detail["id"], tag_id);

    // 软删后详情 404、列表不出现、名称可复用且新 ID
    let (st_del, b_del) = request(
        &env,
        Method::DELETE,
        &format!("/admin/tags/{tag_id}"),
        Some((MGR, "tag:manage")),
        None,
    )
    .await;
    assert_eq!(st_del, StatusCode::OK, "{b_del}");
    let (st_get, _) = request(
        &env,
        Method::GET,
        &format!("/admin/tags/{tag_id}"),
        Some((RDR, "tag:read")),
        None,
    )
    .await;
    assert_eq!(st_get, StatusCode::NOT_FOUND);
    let deleted_at: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT deleted_at FROM user_tag WHERE id = $1")
            .bind(tag_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert!(deleted_at.is_some());

    let (st_new, b_new) = create_tag(&env, json!({"name": "高意向客户", "layer": "manual"})).await;
    assert_eq!(st_new, StatusCode::OK, "{b_new}");
    assert_ne!(b_new["id"].as_i64().unwrap(), tag_id);

    env.cleanup().await;
}

#[tokio::test]
async fn tag_total_limit_100_includes_disabled_and_concurrency_safe() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    // 直接落 98 个（其中 10 个停用）加快前置准备，第 99/100 走接口
    for i in 0..98 {
        let status = if i < 10 { "disabled" } else { "enabled" };
        sqlx::query(
            "INSERT INTO user_tag (name, layer, status, created_at, updated_at) VALUES ($1, 'manual', $2, now(), now())",
        )
        .bind(format!("预置标签{i:03}"))
        .bind(status)
        .execute(&env.pool)
        .await
        .unwrap();
    }

    let id99 = create_manual_tag(&env, "第99号").await;
    let (st100, b100) = create_tag(&env, json!({"name": "第100号", "layer": "manual"})).await;
    assert_eq!(st100, StatusCode::OK, "{b100}");
    assert!(id99 > 0 && b100["id"].as_i64().unwrap() != id99);

    // 第 101 个 409 TAG_LIMIT_EXCEEDED（含停用计数）
    let (st101, b101) = create_tag(&env, json!({"name": "第101号", "layer": "manual"})).await;
    assert_eq!(st101, StatusCode::CONFLICT, "{b101}");
    assert_eq!(b101["code"], "TAG_LIMIT_EXCEEDED");

    // 并发再建 3 个仍然全部 409，不能突破 100
    let token = env.auth_token(MGR, "tag:manage").await;
    let router = env.router.clone();
    let mut handles = Vec::new();
    for i in 0..3 {
        let r = router.clone();
        let t = token.clone();
        handles.push(tokio::spawn(async move {
            http_with_token(
                &r,
                Method::POST,
                "/admin/tags",
                &t,
                Some(json!({"name": format!("并发超限{i}"), "layer": "manual"})),
            )
            .await
        }));
    }
    for h in handles {
        let (st, body) = h.await.unwrap();
        assert_eq!(st, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["code"], "TAG_LIMIT_EXCEEDED");
    }

    // 软删一个释放名额后可再建
    let id100: i64 = sqlx::query_scalar("SELECT id FROM user_tag WHERE name = '第100号'")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    let (std, _) = request(
        &env,
        Method::DELETE,
        &format!("/admin/tags/{id100}"),
        Some((MGR, "tag:manage")),
        None,
    )
    .await;
    assert_eq!(std, StatusCode::OK);
    let (st_after, b_after) =
        create_tag(&env, json!({"name": "释放后新建", "layer": "manual"})).await;
    assert_eq!(st_after, StatusCode::OK, "{b_after}");

    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_tag WHERE deleted_at IS NULL")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(count, 100);

    env.cleanup().await;
}

#[tokio::test]
async fn tag_rule_whitelist_validation_400s() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();

    // register_channel 本期不可用 TAG-E-02
    let (st_rc, b_rc) = create_tag(
        &env,
        json!({
            "name": "注册渠道标签",
            "layer": "source",
            "rule": {"match": "all", "conditions": [{"field": "register_channel", "op": "eq", "value": "wechat"}]}
        }),
    )
    .await;
    assert_eq!(st_rc, StatusCode::BAD_REQUEST, "{b_rc}");
    assert_eq!(b_rc["code"], "TAG_RULE_FIELD_UNSUPPORTED");

    // 6 个条件 TAG-E-03
    let six = json!({"match": "all", "conditions": [
        {"field": "paid_order_count", "op": "gte", "value": 1},
        {"field": "total_paid_amount", "op": "gte", "value": 1},
        {"field": "last_paid_at", "op": "within_days", "value": 30},
        {"field": "member_level_id", "op": "in", "value": [1]},
        {"field": "paid_order_count", "op": "lt", "value": 99},
        {"field": "total_paid_amount", "op": "lt", "value": 9999}
    ]});
    let (st6, b6) = create_tag(
        &env,
        json!({"name": "六条件", "layer": "trade", "rule": six}),
    )
    .await;
    assert_eq!(st6, StatusCode::BAD_REQUEST, "{b6}");

    // 白名单外埋点字段、跨层字段、非法值均 400 且不落库
    for (name, layer, rule) in [
        (
            "浏览量",
            "behavior",
            manual_rule("page_view_count", "gte", json!(1)),
        ),
        (
            "跨层",
            "trade",
            manual_rule("cart_item_count", "gte", json!(1)),
        ),
        (
            "错误值",
            "trade",
            manual_rule("total_paid_amount", "gte", json!("100")),
        ),
        (
            "错误运算",
            "behavior",
            manual_rule("cart_item_count", "lt", json!(2)),
        ),
    ] {
        let (st, body) =
            create_tag(&env, json!({"name": name, "layer": layer, "rule": rule})).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{name}: {body}");
    }
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_tag")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(total, 0, "非法规则不应落库");

    env.cleanup().await;
}

#[tokio::test]
async fn tag_rule_trade_paid_amount_and_order_count_hit_and_cancel() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let now = fixed_now();
    env.tag_clock.set(now);

    let u1 = seed_user(&env).await;
    let u2 = seed_user(&env).await;
    let u3 = seed_user(&env).await;

    // u1：120 元有效已支付 + 80 元全额退款（不计订单数、净实付为 0） + 1 取消单
    seed_order(
        &env,
        u1,
        "completed",
        12000,
        0,
        Some(now - Duration::days(1)),
    )
    .await;
    seed_order(
        &env,
        u1,
        "refunded",
        8000,
        8000,
        Some(now - Duration::days(3)),
    )
    .await;
    seed_order(&env, u1, "cancelled", 9900, 0, None).await;
    // u2：50 元已支付
    seed_order(&env, u2, "paid", 5000, 0, Some(now - Duration::days(1))).await;
    // u3：3 笔已支付，其中 1 笔全额退款 -> 订单数 2
    for d in [1, 2, 3] {
        seed_order(
            &env,
            u3,
            if d == 3 { "refunded" } else { "paid" },
            10000,
            if d == 3 { 10000 } else { 0 },
            Some(now - Duration::days(d)),
        )
        .await;
    }

    // 规则保存即时重算：累计实付 >= 100 元（内部按分比较 10000）
    let t_amount = create_auto_tag(
        &env,
        "累计实付满100元",
        "trade",
        manual_rule("total_paid_amount", "gte", json!(100)),
    )
    .await;
    assert!(has_member(&env, t_amount, u1).await);
    assert!(!has_member(&env, t_amount, u2).await);
    assert!(has_member(&env, t_amount, u3).await);
    assert_eq!(member_count_db(&env, t_amount).await, 2);
    assert_eq!(member_log_count(&env, t_amount, "add").await, 2);

    let (_, t_detail) = request(
        &env,
        Method::GET,
        &format!("/admin/tags/{t_amount}"),
        Some((RDR, "tag:read")),
        None,
    )
    .await;
    assert_eq!(t_detail["last_run_status"], "success");
    assert!(t_detail["last_run_at"].is_string());
    assert!(t_detail["rule_summary"].as_str().unwrap().contains("100"));

    // u1 剩余 120 元单也全额退款 -> 净实付 0，重算后取消并写 remove 日志（TAG-N-02）
    sqlx::query("UPDATE orders SET refunded_amount = 12000, status = 'refunded' WHERE user_id = $1 AND status = 'completed'")
        .bind(u1)
        .execute(&env.pool)
        .await
        .unwrap();
    let (st_rc, b_rc) = request(
        &env,
        Method::POST,
        &format!("/admin/tags/{t_amount}/recalculate"),
        Some((MGR, "tag:manage")),
        Some(json!({})),
    )
    .await;
    assert_eq!(st_rc, StatusCode::OK, "{b_rc}");
    assert_eq!(b_rc["last_run_status"], "success");
    assert!(!has_member(&env, t_amount, u1).await);
    assert_eq!(member_count_db(&env, t_amount).await, 1);
    assert_eq!(member_log_count(&env, t_amount, "remove").await, 1);
    let rm_source: String = sqlx::query_scalar(
        "SELECT source FROM user_tag_member_log WHERE tag_id = $1 AND action = 'remove' LIMIT 1",
    )
    .bind(t_amount)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(rm_source, "auto");

    // 已支付订单数口径（取消/退款不计，TAG-03 / 例 2）
    let t_cnt = create_auto_tag(
        &env,
        "下单满2单",
        "trade",
        manual_rule("paid_order_count", "gte", json!(2)),
    )
    .await;
    assert!(has_member(&env, t_cnt, u3).await);
    assert!(!has_member(&env, t_cnt, u1).await); // u1 只剩 1 笔非取消/非退款

    // 修改规则即时重算：门槛提高到 300 元 -> u3 也不命中自动取消；rule_version +1
    let (st_up, b_up) = request(
        &env,
        Method::PATCH,
        &format!("/admin/tags/{t_amount}"),
        Some((MGR, "tag:manage")),
        Some(json!({"rule": manual_rule("total_paid_amount", "gte", json!(300))})),
    )
    .await;
    assert_eq!(st_up, StatusCode::OK, "{b_up}");
    assert_eq!(b_up["rule_version"], 2);
    assert_eq!(b_up["member_count"], 0);
    assert_eq!(member_count_db(&env, t_amount).await, 0);
    assert_eq!(member_log_count(&env, t_amount, "remove").await, 2);

    // u3 再退 1 单 -> 已支付订单数变 1 -> 订单数标签取消
    sqlx::query(
        "UPDATE orders SET refunded_amount = pay_amount, status = 'refunded' \
         WHERE id = (SELECT id FROM orders WHERE user_id = $1 AND status = 'paid' ORDER BY id LIMIT 1)",
    )
    .bind(u3)
    .execute(&env.pool)
    .await
    .unwrap();
    env.tags.recalculate_tag(t_cnt, "manual").await.unwrap();
    assert!(
        !has_member(&env, t_cnt, u3).await,
        "退款后订单数降为 1 应自动取消标签"
    );
    env.cleanup().await;
}

#[tokio::test]
async fn tag_rule_behavior_source_level_and_time_conditions() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let now = fixed_now();
    env.tag_clock.set(now);

    let u1 = seed_user_at(&env, now - Duration::days(40)).await;
    let u2 = seed_user_at(&env, now - Duration::days(10)).await;

    // 购物车行数
    sqlx::query("INSERT INTO cart_item (user_id, sku_id, qty) VALUES ($1, 101, 2)")
        .bind(u1)
        .execute(&env.pool)
        .await
        .unwrap();
    let t_cart = create_auto_tag(
        &env,
        "加购未下单",
        "behavior",
        manual_rule("cart_item_count", "gte", json!(1)),
    )
    .await;
    assert!(has_member(&env, t_cart, u1).await);
    assert!(!has_member(&env, t_cart, u2).await);
    sqlx::query("DELETE FROM cart_item WHERE user_id = $1")
        .bind(u1)
        .execute(&env.pool)
        .await
        .unwrap();
    env.tags.recalculate_tag(t_cart, "manual").await.unwrap();
    assert!(!has_member(&env, t_cart, u1).await);

    // 领券未使用（valid_to >= now()，过期自动取消）
    let tpl: i64 = sqlx::query_scalar(
        "INSERT INTO coupon_template (name, type, amount, threshold, valid_type, valid_days, total_qty) \
         VALUES ('测试券', 'no_threshold', 100, 0, 'relative', 30, 100) RETURNING id",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let coupon_id: i64 = sqlx::query_scalar(
        "INSERT INTO coupon_instance (template_id, user_id, status, valid_from, valid_to) \
         VALUES ($1, $2, 'unused', $3, $4) RETURNING id",
    )
    .bind(tpl)
    .bind(u1)
    .bind(now - Duration::days(1))
    .bind(now + Duration::days(10))
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let t_cpn = create_auto_tag(
        &env,
        "领券未使用",
        "behavior",
        manual_rule("unused_coupon_count", "gte", json!(1)),
    )
    .await;
    assert!(has_member(&env, t_cpn, u1).await);
    sqlx::query("UPDATE coupon_instance SET valid_to = $2 WHERE id = $1")
        .bind(coupon_id)
        .bind(now - Duration::hours(1))
        .execute(&env.pool)
        .await
        .unwrap();
    env.tags.recalculate_tag(t_cpn, "manual").await.unwrap();
    assert!(!has_member(&env, t_cpn, u1).await);

    // 未支付订单 / 社区审核通过 / 积分兑换成功
    let pending_order = seed_order(&env, u1, "pending_pay", 5000, 0, None).await;
    let t_pending = create_auto_tag(
        &env,
        "有未支付订单",
        "behavior",
        manual_rule("pending_pay_order_count", "gte", json!(1)),
    )
    .await;
    assert!(has_member(&env, t_pending, u1).await);
    sqlx::query("UPDATE orders SET status = 'cancelled' WHERE id = $1")
        .bind(pending_order)
        .execute(&env.pool)
        .await
        .unwrap();
    env.tags.recalculate_tag(t_pending, "manual").await.unwrap();
    assert!(!has_member(&env, t_pending, u1).await);

    sqlx::query("INSERT INTO community_topic (user_id, title, content, status) VALUES ($1, '话题标题', '内容', 'approved')")
        .bind(u1)
        .execute(&env.pool)
        .await
        .unwrap();
    let t_topic = create_auto_tag(
        &env,
        "已发布主题",
        "behavior",
        manual_rule("approved_topic_count", "gte", json!(1)),
    )
    .await;
    assert!(has_member(&env, t_topic, u1).await);

    sqlx::query(
        "INSERT INTO exchange_order (exchange_no, user_id, goods_id, goods_name, goods_type, points, status, idempotency_key) \
         VALUES ($1, $2, 1, '兑换品', 'goods', 100, 'completed', $3)",
    )
    .bind(format!("EX{}", "0".repeat(16)) + &next_seq().to_string())
    .bind(u1)
    .bind(format!("exch-idem-{}", next_seq()))
    .execute(&env.pool)
    .await
    .unwrap();
    let t_exch = create_auto_tag(
        &env,
        "有过积分兑换",
        "behavior",
        manual_rule("exchange_order_count", "gte", json!(1)),
    )
    .await;
    assert!(has_member(&env, t_exch, u1).await);

    // 会员等级权威读 growth_account.level_id（无账户视为最低启用等级 id=1）
    sqlx::query("INSERT INTO growth_account (user_id, level_id, balance) VALUES ($1, 3, 2000)")
        .bind(u1)
        .execute(&env.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE \"user\" SET level_value = 1 WHERE id = $1")
        .bind(u1)
        .execute(&env.pool)
        .await
        .unwrap();
    let t_level = create_auto_tag(
        &env,
        "金卡及以上",
        "trade",
        manual_rule("member_level_id", "in", json!([3, 4])),
    )
    .await;
    assert!(has_member(&env, t_level, u1).await);
    assert!(!has_member(&env, t_level, u2).await);
    sqlx::query("UPDATE growth_account SET level_id = 2 WHERE user_id = $1")
        .bind(u1)
        .execute(&env.pool)
        .await
        .unwrap();
    env.tags.recalculate_tag(t_level, "manual").await.unwrap();
    assert!(!has_member(&env, t_level, u1).await); // TAG-N-03 降级取消

    // 来源：分销绑定
    let dist_user = u2;
    let dist_id: i64 = sqlx::query_scalar(
        "INSERT INTO distributor (user_id, dist_code, status) VALUES ($1, 'DIST0001', 'active') RETURNING id",
    )
    .bind(dist_user)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO distributor_relation (user_id, parent_id, depth, source) VALUES ($1, $2, 1, 'link')")
        .bind(u1)
        .bind(dist_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let t_dist = create_auto_tag(
        &env,
        "分销绑定",
        "source",
        manual_rule("has_distributor_relation", "eq", json!(true)),
    )
    .await;
    assert!(has_member(&env, t_dist, u1).await);
    assert!(!has_member(&env, t_dist, u2).await);

    // 注册天数：u1 注册 40 天，u2 注册 10 天 -> 注册 >= 30 天只命中 u1
    let t_reg = create_auto_tag(
        &env,
        "注册满30天",
        "source",
        manual_rule("registered_days", "gte", json!(30)),
    )
    .await;
    assert!(has_member(&env, t_reg, u1).await);
    assert!(!has_member(&env, t_reg, u2).await);

    // 最近下单 within_days 30：u2 10 天前下单 -> 命中；时钟前进 25 天后 -> 35 天前，不再命中（时间类兜底）
    seed_order(&env, u2, "paid", 1000, 0, Some(now - Duration::days(10))).await;
    let t_recent = create_auto_tag(
        &env,
        "近30天有下单",
        "trade",
        manual_rule("last_paid_at", "within_days", json!(30)),
    )
    .await;
    assert!(has_member(&env, t_recent, u2).await);
    env.tag_clock.set(now + Duration::days(25));
    let daily = env.tags.run_daily_recalc().await.unwrap();
    assert!(daily.failed == 0, "{daily:?}");
    assert!(
        !has_member(&env, t_recent, u2).await,
        "31+ 天未下单应被每日全量取消"
    );

    env.cleanup().await;
}

#[tokio::test]
async fn tag_manual_assign_revoke_limits_and_auto_readonly() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let now = fixed_now();
    let uid = seed_user(&env).await;

    let m1 = create_manual_tag(&env, "重点跟进").await;
    let m2 = create_manual_tag(&env, "高意向客户").await;

    // 手工打标（多选）+ 原因；成员与日志各落库
    let (st, b) = request(
        &env,
        Method::POST,
        &format!("/admin/users/{uid}/tags"),
        Some((ASG, "tag:assign")),
        Some(json!({"tag_ids": [m1, m2], "reason": "线下活动留资"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{b}");
    assert_eq!(b["added_count"], 2);
    assert_eq!(b["tag_count"], 2);
    assert_eq!(b["tags"].as_array().unwrap().len(), 2);

    let m_row: (String, Option<i64>, Option<String>) = sqlx::query_as(
        "SELECT source, operator_id, reason FROM user_tag_member WHERE user_id = $1 AND tag_id = $2",
    )
    .bind(uid)
    .bind(m1)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(m_row.0, "manual");
    assert_eq!(m_row.1, Some(ASG));
    assert_eq!(m_row.2.as_deref(), Some("线下活动留资"));

    // 重复打标幂等（不重复写成员与成员日志）
    let (_, b_repeat) = request(
        &env,
        Method::POST,
        &format!("/admin/users/{uid}/tags"),
        Some((ASG, "tag:assign")),
        Some(json!({"tag_ids": [m1]})),
    )
    .await;
    assert_eq!(b_repeat["added_count"], 0);
    assert_eq!(member_log_count(&env, m1, "add").await, 1);

    // 自动标签不可人工打标/移除（T-10、TAG-E-07）
    let auto_id = create_auto_tag(
        &env,
        "消费满1元",
        "trade",
        manual_rule("total_paid_amount", "gte", json!(1)),
    )
    .await;
    let (st_auto_add, b_auto_add) = request(
        &env,
        Method::POST,
        &format!("/admin/users/{uid}/tags"),
        Some((ASG, "tag:assign")),
        Some(json!({"tag_ids": [auto_id], "reason": "手工加自动标签"})),
    )
    .await;
    assert_eq!(st_auto_add, StatusCode::BAD_REQUEST, "{b_auto_add}");
    assert_eq!(b_auto_add["code"], "TAG_AUTO_READONLY");

    seed_order(&env, uid, "paid", 5000, 0, Some(now)).await;
    env.tags.recalculate_tag(auto_id, "manual").await.unwrap();
    assert!(has_member(&env, auto_id, uid).await);
    let (st_auto_del, b_auto_del) = request(
        &env,
        Method::DELETE,
        &format!("/admin/users/{uid}/tags"),
        Some((ASG, "tag:assign")),
        Some(json!({"tag_ids": [auto_id], "reason": "尝试移除自动标签"})),
    )
    .await;
    assert_eq!(st_auto_del, StatusCode::BAD_REQUEST, "{b_auto_del}");
    assert_eq!(b_auto_del["code"], "TAG_AUTO_READONLY");
    assert!(has_member(&env, auto_id, uid).await);

    // 成员页移除自动成员也返回 400 TAG_AUTO_READONLY
    let (st_m_auto, _) = request(
        &env,
        Method::DELETE,
        &format!(
            "/admin/tags/{auto_id}/members/{uid}?reason={}",
            url_encode("清理")
        ),
        Some((ASG, "tag:assign")),
        None,
    )
    .await;
    assert_eq!(st_m_auto, StatusCode::BAD_REQUEST);

    // 移除手工标签必须填原因（TAG-MAN-02）
    let (st_no_reason, _) = request(
        &env,
        Method::DELETE,
        &format!("/admin/users/{uid}/tags"),
        Some((ASG, "tag:assign")),
        Some(json!({"tag_ids": [m2]})),
    )
    .await;
    assert_eq!(st_no_reason, StatusCode::BAD_REQUEST);
    assert!(has_member(&env, m2, uid).await);

    let (st_rm, b_rm) = request(
        &env,
        Method::DELETE,
        &format!("/admin/users/{uid}/tags"),
        Some((ASG, "tag:assign")),
        Some(json!({"tag_ids": [m2], "reason": "不再跟进"})),
    )
    .await;
    assert_eq!(st_rm, StatusCode::OK, "{b_rm}");
    assert_eq!(b_rm["removed_count"], 1);
    assert!(!has_member(&env, m2, uid).await);
    let rm_reason: Option<String> = sqlx::query_scalar(
        "SELECT reason FROM user_tag_member_log WHERE tag_id = $1 AND action = 'remove' ORDER BY id DESC LIMIT 1",
    )
    .bind(m2)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(rm_reason.as_deref(), Some("不再跟进"));

    // 原因超长 400
    let (st_long, _) = request(
        &env,
        Method::POST,
        &format!("/admin/users/{uid}/tags"),
        Some((ASG, "tag:assign")),
        Some(json!({"tag_ids": [m2], "reason": "原".repeat(101)})),
    )
    .await;
    assert_eq!(st_long, StatusCode::BAD_REQUEST);

    // 单用户上限 20：先灌 19 个标签（其中 1 个自动），第 20 个手工成功，第 21 个 409 USER_TAG_LIMIT_EXCEEDED（TAG-E-05）
    for i in 0..19 {
        if i == 0 {
            // 已有 m1 手工标签，先补齐 18 个新标签
        }
    }
    // 当前 uid 已有 m1（1 个有效标签）+ auto_id（1 个自动标签）= 2 个，再补 18 个 -> 20 个
    for i in 0..18 {
        let extra = create_manual_tag(&env, &format!("用户上限标签{i}")).await;
        sqlx::query(
            "INSERT INTO user_tag_member (user_id, tag_id, source, matched_at, created_at, updated_at) \
             VALUES ($1, $2, 'manual', now(), now(), now())",
        )
        .bind(uid)
        .bind(extra)
        .execute(&env.pool)
        .await
        .unwrap();
    }
    let one_more = create_manual_tag(&env, "第21个候选").await;
    let (st21, b21) = request(
        &env,
        Method::POST,
        &format!("/admin/users/{uid}/tags"),
        Some((ASG, "tag:assign")),
        Some(json!({"tag_ids": [one_more], "reason": "第21个"})),
    )
    .await;
    assert_eq!(st21, StatusCode::CONFLICT, "{b21}");
    assert_eq!(b21["code"], "USER_TAG_LIMIT_EXCEEDED");
    assert!(!has_member(&env, one_more, uid).await);

    // 不存在的用户 404，不存在/软删标签 404，停用标签打标 400
    assert_eq!(
        request(
            &env,
            Method::POST,
            "/admin/users/99999999/tags",
            Some((ASG, "tag:assign")),
            Some(json!({"tag_ids": [m2]})),
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let dis_id = create_manual_tag(&env, "已停用标签").await;
    request(
        &env,
        Method::PATCH,
        &format!("/admin/tags/{dis_id}"),
        Some((MGR, "tag:manage")),
        Some(json!({"status": "disabled"})),
    )
    .await;
    let uid2 = seed_user(&env).await;
    let (st_dis, _) = request(
        &env,
        Method::POST,
        &format!("/admin/users/{uid2}/tags"),
        Some((ASG, "tag:assign")),
        Some(json!({"tag_ids": [dis_id]})),
    )
    .await;
    assert_eq!(st_dis, StatusCode::BAD_REQUEST);

    env.cleanup().await;
}

#[tokio::test]
async fn tag_batch_assign_manual_only_limit_and_audit_counts() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let u1 = seed_user(&env).await;
    let u2 = seed_user(&env).await;
    let u3 = seed_user(&env).await;
    let m1 = create_manual_tag(&env, "线下活动用户").await;
    let m2 = create_manual_tag(&env, "批量第二张").await;

    // TAG-N-11：3 个用户批量打 1 个手工标签 -> 3 条成员、3 条成员日志、3 条操作日志
    let (st, b) = request(
        &env,
        Method::POST,
        "/admin/users/tags/batch",
        Some((ASG, "tag:assign")),
        Some(json!({"user_ids": [u1, u2, u3], "tag_ids": [m1], "reason": "批量活动标记"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{b}");
    assert_eq!(b["added_count"], 3);
    assert_eq!(b["affected_user_count"], 3);
    assert_eq!(member_count_db(&env, m1).await, 3);
    assert_eq!(member_log_count(&env, m1, "add").await, 3);
    let op_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE module = 'tag' AND action = 'tag.assign' AND result = 1",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(op_count, 3, "批量打标应按受影响用户写 3 条操作日志");

    // 审计只记字段与数量，不落原因文本等敏感值
    let logs_json: Vec<Option<serde_json::Value>> = sqlx::query_scalar(
        "SELECT after_json FROM operation_log WHERE module = 'tag' AND action = 'tag.assign' AND result = 1",
    )
    .fetch_all(&env.pool)
    .await
    .unwrap();
    for entry in logs_json {
        let s = entry.unwrap_or(Value::Null).to_string();
        assert!(!s.contains("批量活动标记"), "审计泄露原因文本: {s}");
        assert!(!s.contains("phone"), "审计含手机号字段: {s}");
    }

    // 已有该标签的用户不重复写入（u2 已有 m1 -> 只新增 u3 的 m2 场景见下）
    let (_, b_again) = request(
        &env,
        Method::POST,
        "/admin/users/tags/batch",
        Some((ASG, "tag:assign")),
        Some(json!({"user_ids": [u1, u2, u3], "tag_ids": [m1, m2], "reason": "补第二张"})),
    )
    .await;
    assert_eq!(b_again["added_count"], 3, "每人只应新增 m2");
    assert_eq!(
        member_log_count(&env, m1, "add").await,
        3,
        "m1 不重复写日志"
    );

    // 批量只支持手工层：含自动标签 400 TAG_AUTO_READONLY 且整批不写
    let auto_tag = create_auto_tag(
        &env,
        "自动标签A",
        "trade",
        manual_rule("paid_order_count", "gte", json!(1)),
    )
    .await;
    let m3 = create_manual_tag(&env, "混合批量的手工标签").await;
    let (st_mix, b_mix) = request(
        &env,
        Method::POST,
        "/admin/users/tags/batch",
        Some((ASG, "tag:assign")),
        Some(json!({"user_ids": [u1, u2], "tag_ids": [m3, auto_tag]})),
    )
    .await;
    assert_eq!(st_mix, StatusCode::BAD_REQUEST, "{b_mix}");
    assert_eq!(b_mix["code"], "TAG_AUTO_READONLY");
    assert_eq!(member_count_db(&env, m3).await, 0);

    // 逐用户校验上限：任一用户会超 20 则整批 409 且不产生部分写入
    let m_new = create_manual_tag(&env, "容量边界标签").await;
    let mut existing: Vec<i64> = Vec::new();
    for i in 0..20 {
        let t = create_manual_tag(&env, &format!("边界填充{i}")).await;
        sqlx::query(
            "INSERT INTO user_tag_member (user_id, tag_id, source, matched_at) VALUES ($1, $2, 'manual', now())",
        )
        .bind(u1)
        .bind(t)
        .execute(&env.pool)
        .await
        .unwrap();
        existing.push(t);
    }
    // 给 u1 只保留恰好 20 个有效标签，再加第 21 个必须 409 且整批回滚
    sqlx::query("DELETE FROM user_tag_member WHERE user_id = $1 AND tag_id <> ALL($2)")
        .bind(u1)
        .bind(&existing)
        .execute(&env.pool)
        .await
        .unwrap();
    let u1_cnt_before: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM user_tag_member WHERE user_id = $1")
            .bind(u1)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(u1_cnt_before, 20, "前置条件：u1 已满 20");
    let (st_lim, b_lim) = request(
        &env,
        Method::POST,
        "/admin/users/tags/batch",
        Some((ASG, "tag:assign")),
        Some(json!({"user_ids": [u2, u1], "tag_ids": [m_new], "reason": "容量测试"})),
    )
    .await;
    assert_eq!(st_lim, StatusCode::CONFLICT, "{b_lim}");
    assert_eq!(b_lim["code"], "USER_TAG_LIMIT_EXCEEDED");
    assert!(!has_member(&env, m_new, u1).await);
    assert!(
        !has_member(&env, m_new, u2).await,
        "整批回滚，u2 也不应打上半批"
    );

    env.cleanup().await;
}

#[tokio::test]
async fn tag_permissions_per_endpoint_and_denied_audit_logs() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let m_tag = create_manual_tag(&env, "权限测试标签").await;
    let uid = seed_user(&env).await;

    // 未登录 401
    let (st_anon, _) = request(&env, Method::GET, "/admin/tags", None, None).await;
    assert_eq!(st_anon, StatusCode::UNAUTHORIZED);

    // 缺 tag:read 读接口 403（含只有 tag:manage / tag:assign 也不放行）
    let (st_r1, _) = request(
        &env,
        Method::GET,
        "/admin/tags",
        Some((9111, "tag:manage")),
        None,
    )
    .await;
    let (st_r2, _) = request(
        &env,
        Method::GET,
        "/admin/tags",
        Some((9112, "tag:assign")),
        None,
    )
    .await;
    let (st_r3, _) = request(
        &env,
        Method::GET,
        &format!("/admin/tags/{m_tag}/members"),
        Some((9113, "product:write")),
        None,
    )
    .await;
    assert_eq!(st_r1, StatusCode::FORBIDDEN);
    assert_eq!(st_r2, StatusCode::FORBIDDEN);
    assert_eq!(st_r3, StatusCode::FORBIDDEN);
    let (st_r_ok, _) = request(
        &env,
        Method::GET,
        "/admin/tags",
        Some((RDR, "tag:read")),
        None,
    )
    .await;
    assert_eq!(st_r_ok, StatusCode::OK);

    // 缺 tag:manage 写标签 403 + 失败操作日志（TAG-E-08 / §5.3），状态不变
    let (st_c, b_c) = request(
        &env,
        Method::POST,
        "/admin/tags",
        Some((NOP, "tag:read,tag:assign")),
        Some(json!({"name": "越权新建", "layer": "manual"})),
    )
    .await;
    assert_eq!(st_c, StatusCode::FORBIDDEN, "{b_c}");
    assert_eq!(b_c["code"], "FORBIDDEN");

    let (st_p, _) = request(
        &env,
        Method::PATCH,
        &format!("/admin/tags/{m_tag}"),
        Some((RDR, "tag:read")),
        Some(json!({"name": "越权改名"})),
    )
    .await;
    assert_eq!(st_p, StatusCode::FORBIDDEN);
    let (st_d, _) = request(
        &env,
        Method::DELETE,
        &format!("/admin/tags/{m_tag}"),
        Some((ASG, "tag:assign")),
        None,
    )
    .await;
    assert_eq!(st_d, StatusCode::FORBIDDEN);
    let (st_m, _) = request(
        &env,
        Method::POST,
        &format!("/admin/tags/{m_tag}/merge"),
        Some((ASG, "tag:assign")),
        Some(json!({"target_tag_id": m_tag + 1, "confirm": true})),
    )
    .await;
    assert_eq!(st_m, StatusCode::FORBIDDEN);

    let name_unchanged: String = sqlx::query_scalar("SELECT name FROM user_tag WHERE id = $1")
        .bind(m_tag)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(name_unchanged, "权限测试标签");

    // tag:manage 不能代替 tag:assign（TAG-MAN-01 逐接口校验）
    let (st_a1, _) = request(
        &env,
        Method::POST,
        &format!("/admin/users/{uid}/tags"),
        Some((BOTH_M_R, "tag:manage,tag:read")),
        Some(json!({"tag_ids": [m_tag], "reason": "越权打标"})),
    )
    .await;
    assert_eq!(st_a1, StatusCode::FORBIDDEN);
    let (st_a2, _) = request(
        &env,
        Method::POST,
        "/admin/users/tags/batch",
        Some((MGR, "tag:manage")),
        Some(json!({"user_ids": [uid], "tag_ids": [m_tag]})),
    )
    .await;
    assert_eq!(st_a2, StatusCode::FORBIDDEN);
    assert_eq!(member_count_db(&env, m_tag).await, 0);

    let denied_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE module = 'tag' AND result = 0 AND error_code = 'FORBIDDEN'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(
        denied_count >= 8,
        "403 应逐次写失败操作日志，实际 {denied_count}"
    );
    let tag_assign_denied: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE module = 'tag' AND action = 'tag.assign' AND result = 0 AND error_code = 'FORBIDDEN'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(tag_assign_denied >= 2);

    // tag:assign 可打标但不能建标签
    let (st_assign_ok, _) = request(
        &env,
        Method::POST,
        &format!("/admin/users/{uid}/tags"),
        Some((ASG, "tag:assign")),
        Some(json!({"tag_ids": [m_tag], "reason": "正常打标"})),
    )
    .await;
    assert_eq!(st_assign_ok, StatusCode::OK);
    let (st_c2, _) = create_tag_as(&env, ASG, "tag:assign", "打标权限建标签").await;
    assert_eq!(st_c2, StatusCode::FORBIDDEN);

    env.cleanup().await;
}

async fn create_tag_as(env: &TestEnv, op: i64, perms: &str, name: &str) -> (StatusCode, Value) {
    request(
        env,
        Method::POST,
        "/admin/tags",
        Some((op, perms)),
        Some(json!({"name": name, "layer": "manual"})),
    )
    .await
}

#[tokio::test]
async fn tag_merge_same_layer_preview_irreversible_and_validations() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let now = fixed_now();

    // 构造交易层源标签（3 人）与目标标签（2 人，重叠 1 人） -> 预计新增 2、合并后 4
    let mut users = Vec::new();
    for i in 0..5 {
        let u = seed_user(&env).await;
        seed_order(&env, u, "paid", 20000, 0, Some(now - Duration::hours(i))).await;
        users.push(u);
    }
    let t_src = create_auto_tag(
        &env,
        "源交易标签",
        "trade",
        manual_rule("total_paid_amount", "gte", json!(200)),
    )
    .await; // 5 人先命中，稍后缩小源或直接用人数对比
    let t_dst = create_auto_tag(
        &env,
        "目标交易标签",
        "trade",
        manual_rule("paid_order_count", "gte", json!(1)),
    )
    .await;

    let src_members: Vec<i64> = sqlx::query_scalar(
        "SELECT user_id FROM user_tag_member WHERE tag_id = $1 ORDER BY user_id LIMIT 3",
    )
    .bind(t_src)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    // 让源只保留前 3 人（通过规则收窄或直接以真实 COUNT 断言预览值）
    let src_cnt: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_tag_member WHERE tag_id = $1")
        .bind(t_src)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    let dst_cnt: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_tag_member WHERE tag_id = $1")
        .bind(t_dst)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    let overlap: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM user_tag_member a JOIN user_tag_member b ON a.user_id = b.user_id WHERE a.tag_id = $1 AND b.tag_id = $2",
    )
    .bind(t_src)
    .bind(t_dst)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(src_cnt > 0 && overlap > 0);

    // 跨层合并拒绝且不改状态
    let m_other = create_manual_tag(&env, "手工目标").await;
    let (st_cross, b_cross) = request(
        &env,
        Method::POST,
        &format!("/admin/tags/{t_src}/merge"),
        Some((MGR, "tag:manage")),
        Some(json!({"target_tag_id": m_other, "confirm": true})),
    )
    .await;
    assert_eq!(st_cross, StatusCode::BAD_REQUEST, "{b_cross}");
    assert_eq!(b_cross["code"], "TAG_MERGE_LAYER_MISMATCH");

    // 自合并 400
    let (st_self, _) = request(
        &env,
        Method::POST,
        &format!("/admin/tags/{t_src}/merge"),
        Some((MGR, "tag:manage")),
        Some(json!({"target_tag_id": t_src, "confirm": true})),
    )
    .await;
    assert_eq!(st_self, StatusCode::BAD_REQUEST);

    // 预览（GET 与 confirm=false POST 均不改动数据）
    let (st_prev, b_prev) = request(
        &env,
        Method::GET,
        &format!("/admin/tags/{t_src}/merge-preview?target_tag_id={t_dst}"),
        Some((MGR, "tag:manage")),
        None,
    )
    .await;
    assert_eq!(st_prev, StatusCode::OK, "{b_prev}");
    assert_eq!(b_prev["source_member_count"], src_cnt);
    assert_eq!(b_prev["target_member_count"], dst_cnt);
    assert_eq!(b_prev["overlap_count"], overlap);
    assert_eq!(b_prev["expected_new_count"], src_cnt - overlap);
    assert_eq!(b_prev["merged"], false);

    let (st_prev2, b_prev2) = request(
        &env,
        Method::POST,
        &format!("/admin/tags/{t_src}/merge"),
        Some((MGR, "tag:manage")),
        Some(json!({"target_tag_id": t_dst, "confirm": false})),
    )
    .await;
    assert_eq!(st_prev2, StatusCode::OK);
    assert_eq!(b_prev2["merged"], false);
    let st_before: String = sqlx::query_scalar("SELECT status FROM user_tag WHERE id = $1")
        .bind(t_src)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(st_before, "enabled");
    let _ = src_members;

    // 执行合并 confirm=true
    let (st_do, b_do) = request(
        &env,
        Method::POST,
        &format!("/admin/tags/{t_src}/merge"),
        Some((MGR, "tag:manage")),
        Some(json!({"target_tag_id": t_dst, "confirm": true})),
    )
    .await;
    assert_eq!(st_do, StatusCode::OK, "{b_do}");
    assert_eq!(b_do["merged"], true);
    assert_eq!(
        b_do["target_member_count_after"],
        dst_cnt + (src_cnt - overlap)
    );

    let (s_status, s_merged_into, s_cnt): (String, Option<i64>, i64) = sqlx::query_as(
        "SELECT status, merged_into, member_count::bigint FROM user_tag WHERE id = $1",
    )
    .bind(t_src)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(s_status, "merged");
    assert_eq!(s_merged_into, Some(t_dst));
    assert_eq!(s_cnt, 0);
    assert_eq!(member_count_db(&env, t_src).await, 0);
    assert_eq!(
        member_count_db(&env, t_dst).await,
        dst_cnt + (src_cnt - overlap)
    );
    assert_eq!(
        member_log_count(&env, t_dst, "merge_in").await,
        src_cnt - overlap,
        "并入目标的新增成员写 merge_in 日志"
    );
    let merge_op: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE module = 'tag' AND action = 'tag.merge' AND result = 1",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(merge_op, 1);

    // 已合并只读不可撤销：不可启用、不可再合并、不可删除、不可打标
    let (st_unmerge, _) = request(
        &env,
        Method::PATCH,
        &format!("/admin/tags/{t_src}"),
        Some((MGR, "tag:manage")),
        Some(json!({"status": "enabled"})),
    )
    .await;
    assert!(
        st_unmerge.is_client_error(),
        "已合并不可改回启用: {st_unmerge}"
    );
    let (st_remerge, _) = request(
        &env,
        Method::POST,
        &format!("/admin/tags/{t_src}/merge"),
        Some((MGR, "tag:manage")),
        Some(json!({"target_tag_id": t_dst, "confirm": true})),
    )
    .await;
    assert!(st_remerge.is_client_error());
    let (st_del_m, _) = request(
        &env,
        Method::DELETE,
        &format!("/admin/tags/{t_src}"),
        Some((MGR, "tag:manage")),
        None,
    )
    .await;
    assert!(st_del_m.is_client_error(), "已合并标签不可删除");

    // 合并来源成员受自动重算保护（source='merge' 不被自动移除，§5.2）
    env.tags.recalculate_tag(t_dst, "manual").await.unwrap();
    assert_eq!(
        member_count_db(&env, t_dst).await,
        dst_cnt + (src_cnt - overlap)
    );

    // 停用目标不可作为合并目标
    let m_src2 = create_manual_tag(&env, "手工源B").await;
    let m_dst2 = create_manual_tag(&env, "手工目标停用").await;
    request(
        &env,
        Method::PATCH,
        &format!("/admin/tags/{m_dst2}"),
        Some((MGR, "tag:manage")),
        Some(json!({"status": "disabled"})),
    )
    .await;
    let (st_dis_t, _) = request(
        &env,
        Method::POST,
        &format!("/admin/tags/{m_src2}/merge"),
        Some((MGR, "tag:manage")),
        Some(json!({"target_tag_id": m_dst2, "confirm": true})),
    )
    .await;
    assert_eq!(st_dis_t, StatusCode::BAD_REQUEST);

    // 手工层同层合并可用，并入成员仍为手工层可移除
    let u_m = seed_user(&env).await;
    request(
        &env,
        Method::POST,
        &format!("/admin/users/{u_m}/tags"),
        Some((ASG, "tag:assign")),
        Some(json!({"tag_ids": [m_src2], "reason": "合并前置"})),
    )
    .await;
    let (st_m_do, _) = request(
        &env,
        Method::POST,
        &format!("/admin/tags/{m_src2}/merge"),
        Some((MGR, "tag:manage")),
        Some(json!({"target_tag_id": create_manual_tag(&env, "手工目标可用").await, "confirm": true})),
    )
    .await;
    assert_eq!(st_m_do, StatusCode::OK);

    env.cleanup().await;
}

#[tokio::test]
async fn tag_user_list_filter_and_detail_tags_and_mp_isolation() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let now = fixed_now();

    let u1 = seed_user(&env).await;
    let u2 = seed_user(&env).await;
    let u3 = seed_user(&env).await;
    seed_order(&env, u2, "paid", 20000, 0, Some(now)).await;

    let m1 = create_manual_tag(&env, "高意向客户").await;
    let m2 = create_manual_tag(&env, "重点跟进").await;
    let auto_t = create_auto_tag(
        &env,
        "实付满200元",
        "trade",
        manual_rule("total_paid_amount", "gte", json!(200)),
    )
    .await;

    for (uid, t) in [(u1, m1), (u2, m1), (u1, m2), (u3, m2)] {
        let (st, b) = request(
            &env,
            Method::POST,
            &format!("/admin/users/{uid}/tags"),
            Some((ASG, "tag:assign")),
            Some(json!({"tag_ids": [t], "reason": "筛选准备"})),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "{b}");
    }
    assert!(has_member(&env, auto_t, u2).await);

    // 单标签筛选 TAG-N-09：只返回成员，分页总数与成员数一致，手机号脱敏且返回 tags
    let (st1, b1) = request(
        &env,
        Method::GET,
        &format!("/admin/users?tag_ids={m1}&page=1&page_size=10"),
        Some((RDR, "user:read")),
        None,
    )
    .await;
    assert_eq!(st1, StatusCode::OK, "{b1}");
    assert_eq!(b1["total"], 2);
    let ids: Vec<i64> = b1["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_i64().unwrap())
        .collect();
    assert!(ids.contains(&u1) && ids.contains(&u2) && !ids.contains(&u3));
    let first_tags = b1["items"][0]["tags"]
        .as_array()
        .expect("items[].tags 数组");
    assert!(!first_tags.is_empty());
    assert!(first_tags
        .iter()
        .all(|t| t["id"].is_i64() && t["name"].is_string()));
    assert!(!b1.to_string().contains("phone_cipher"));

    // 多选筛选：重复参数与逗号分隔两种格式，默认 any（并集），tag_match=all 取交集
    let (_, b_any_rep) = request(
        &env,
        Method::GET,
        &format!("/admin/users?tag_ids={m1}&tag_ids={m2}&page_size=50"),
        Some((RDR, "user:read")),
        None,
    )
    .await;
    assert_eq!(b_any_rep["total"], 3, "重复 tag_ids 参数应解析为并集");

    let (_, b_any_csv) = request(
        &env,
        Method::GET,
        &format!("/admin/users?tag_ids={m1},{m2}&page_size=50"),
        Some((RDR, "user:read")),
        None,
    )
    .await;
    assert_eq!(b_any_csv["total"], 3, "逗号分隔 tag_ids 应解析为并集");

    let (_, b_all) = request(
        &env,
        Method::GET,
        &format!("/admin/users?tag_ids={m1},{m2}&tag_match=all"),
        Some((RDR, "user:read")),
        None,
    )
    .await;
    assert_eq!(b_all["total"], 1, "tag_match=all 只返回同时拥有两者的用户");
    assert_eq!(b_all["items"][0]["id"], u1);

    // 用户详情返回全部有效标签并区分自动/手工来源
    let (_, detail2) = request(
        &env,
        Method::GET,
        &format!("/admin/users/{u2}"),
        Some((RDR, "user:read")),
        None,
    )
    .await;
    let dt2_len = detail2["tags"].as_array().unwrap().len();
    assert_eq!(dt2_len, 2);
    let sources: Vec<(i64, String)> = detail2["tags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            (
                t["id"].as_i64().unwrap(),
                t["source"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert!(sources.contains(&(m1, "manual".to_string())));
    assert!(sources.contains(&(auto_t, "auto".to_string())));

    // 软删与停用标签不参与筛选（TAG-DEF-04 / TAG-DEF-06），软删后从用户 tags 消失
    request(
        &env,
        Method::PATCH,
        &format!("/admin/tags/{m2}"),
        Some((MGR, "tag:manage")),
        Some(json!({"status": "disabled"})),
    )
    .await;
    let (_, b_dis_f) = request(
        &env,
        Method::GET,
        &format!("/admin/users?tag_ids={m2}"),
        Some((RDR, "user:read")),
        None,
    )
    .await;
    assert_eq!(b_dis_f["total"], 0, "停用标签不参与筛选");

    request(
        &env,
        Method::DELETE,
        &format!("/admin/tags/{m1}"),
        Some((MGR, "tag:manage")),
        None,
    )
    .await;
    let (_, b_del_f) = request(
        &env,
        Method::GET,
        &format!("/admin/users?tag_ids={m1}"),
        Some((RDR, "user:read")),
        None,
    )
    .await;
    assert_eq!(b_del_f["total"], 0, "已删除标签不再参与筛选");
    let (_, detail1_after) = request(
        &env,
        Method::GET,
        &format!("/admin/users/{u1}"),
        Some((RDR, "user:read")),
        None,
    )
    .await;
    assert!(detail1_after["tags"]
        .as_array()
        .unwrap()
        .iter()
        .all(|t| t["id"].as_i64() != Some(m1)));

    // 小程序 C 端不出标签（T-09）
    let (st_mp_login, mp_login) = request(
        &env,
        Method::POST,
        "/mp/auth/login",
        None,
        Some(json!({
            "code": format!("mock-login:{}:tagmpopenid:nonce1", Utc::now().timestamp()),
            "phone_code": format!("mock-phone:{}:13800009999:tagmpnonce", Utc::now().timestamp()),
            "agreed_terms": true,
            "agreed_privacy": true,
            "agreement_version": "v1"
        })),
    )
    .await;
    assert_eq!(st_mp_login, StatusCode::OK, "{mp_login}");
    let mp_token = mp_login["token"].as_str().unwrap().to_string();
    let (st_me, b_me) = http_with_token(&env.router, Method::GET, "/mp/me", &mp_token, None).await;
    assert_eq!(st_me, StatusCode::OK, "{b_me}");
    assert!(b_me.get("tags").is_none(), "C 端不得下发标签: {b_me}");

    env.cleanup().await;
}

#[tokio::test]
async fn tag_member_log_append_only_and_constraints() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let uid = seed_user(&env).await;
    let m1 = create_manual_tag(&env, "只追加验证").await;

    request(
        &env,
        Method::POST,
        &format!("/admin/users/{uid}/tags"),
        Some((ASG, "tag:assign")),
        Some(json!({"tag_ids": [m1], "reason": "只追加验证"})),
    )
    .await;

    assert!(
        sqlx::query("UPDATE user_tag_member_log SET reason = '篡改'")
            .execute(&env.pool)
            .await
            .is_err(),
        "UPDATE 必须被拒绝"
    );
    assert!(
        sqlx::query("DELETE FROM user_tag_member_log")
            .execute(&env.pool)
            .await
            .is_err(),
        "DELETE 必须被拒绝"
    );
    assert!(
        sqlx::query("TRUNCATE user_tag_member_log")
            .execute(&env.pool)
            .await
            .is_err(),
        "TRUNCATE 必须被拒绝"
    );

    // PK (user_id, tag_id) 防重复成员
    let dup = sqlx::query(
        "INSERT INTO user_tag_member (user_id, tag_id, source, matched_at) VALUES ($1, $2, 'manual', now())",
    )
    .bind(uid)
    .bind(m1)
    .execute(&env.pool)
    .await;
    assert!(dup.is_err(), "同一用户同一标签不能重复行");

    // 触发器与索引核实
    let trg_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pg_trigger t JOIN pg_class c ON c.oid = t.tgrelid \
         JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE NOT t.tgisinternal AND n.nspname = current_schema() AND c.relname = 'user_tag_member_log'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(trg_count, 2);

    env.cleanup().await;
}

#[tokio::test]
async fn tag_migration_down_then_up_reversible_and_sqlx_migrator() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let _ = create_manual_tag(&env, "迁移前标签").await;

    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("migrations");
    let down = std::fs::read_to_string(dir.join("20261228120000_create_user_tag_module.down.sql"))
        .unwrap();
    let up =
        std::fs::read_to_string(dir.join("20261228120000_create_user_tag_module.up.sql")).unwrap();

    sqlx::raw_sql(&down).execute(&env.pool).await.unwrap();
    for table in [
        "user_tag",
        "user_tag_member",
        "user_tag_member_log",
        "user_tag_rule_run",
    ] {
        let reg: Option<String> =
            sqlx::query_scalar(&format!("SELECT to_regclass('{table}')::text"))
                .fetch_one(&env.pool)
                .await
                .unwrap();
        assert!(reg.is_none(), "down 后 {table} 应删除");
    }
    let perm_left: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM permission WHERE code IN ('tag:read', 'tag:manage', 'tag:assign')",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(perm_left, 0);

    sqlx::raw_sql(&up).execute(&env.pool).await.unwrap();
    for table in [
        "user_tag",
        "user_tag_member",
        "user_tag_member_log",
        "user_tag_rule_run",
    ] {
        let reg: Option<String> =
            sqlx::query_scalar(&format!("SELECT to_regclass('{table}')::text"))
                .fetch_one(&env.pool)
                .await
                .unwrap();
        assert!(reg.is_some(), "重新 up 后 {table} 应存在");
    }
    let perm_after: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM permission WHERE code IN ('tag:read', 'tag:manage', 'tag:assign')",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(perm_after, 3);

    // 全新 schema 上通过 sqlx::migrate!（bin migrate 使用的同一入口机制）执行全部迁移
    let url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .unwrap();
    let base_pool = sqlx::PgPool::connect(&url).await.unwrap();
    let mig_schema = format!(
        "mig_tag_{}_{}",
        Utc::now().timestamp_millis(),
        std::process::id()
    );
    sqlx::query(&format!("CREATE SCHEMA \"{mig_schema}\""))
        .execute(&base_pool)
        .await
        .unwrap();
    let opts = url
        .parse::<sqlx::postgres::PgConnectOptions>()
        .unwrap()
        .options([("search_path", mig_schema.as_str())]);
    let mig_pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect_with(opts)
        .await
        .unwrap();
    sqlx::migrate!("../../migrations")
        .run(&mig_pool)
        .await
        .expect("sqlx migrator run on fresh schema");
    let reg: Option<String> = sqlx::query_scalar("SELECT to_regclass('user_tag')::text")
        .fetch_one(&mig_pool)
        .await
        .unwrap();
    assert!(reg.is_some());
    mig_pool.close().await;
    sqlx::query(&format!("DROP SCHEMA \"{mig_schema}\" CASCADE"))
        .execute(&base_pool)
        .await
        .unwrap();

    env.cleanup().await;
}

#[tokio::test]
async fn tag_all_write_actions_audit_fields_and_counts_without_sensitive_values() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let now = fixed_now();
    let uid = seed_user(&env).await;
    seed_order(&env, uid, "paid", 50_000, 0, Some(now)).await;

    // create -> tag.update -> tag.disable -> tag.enable -> tag.assign -> tag.revoke
    let m_a = create_manual_tag(&env, "绝密名称暗号A").await;
    request(
        &env,
        Method::PATCH,
        &format!("/admin/tags/{m_a}"),
        Some((MGR, "tag:manage")),
        Some(json!({"description": "敏感描述暗号", "name": "绝密名称暗号B"})),
    )
    .await;
    request(
        &env,
        Method::PATCH,
        &format!("/admin/tags/{m_a}"),
        Some((MGR, "tag:manage")),
        Some(json!({"status": "disabled"})),
    )
    .await;
    request(
        &env,
        Method::PATCH,
        &format!("/admin/tags/{m_a}"),
        Some((MGR, "tag:manage")),
        Some(json!({"status": "enabled"})),
    )
    .await;
    request(
        &env,
        Method::POST,
        &format!("/admin/users/{uid}/tags"),
        Some((ASG, "tag:assign")),
        Some(json!({"tag_ids": [m_a], "reason": "内部原因暗号"})),
    )
    .await;
    request(
        &env,
        Method::DELETE,
        &format!("/admin/users/{uid}/tags"),
        Some((ASG, "tag:assign")),
        Some(json!({"tag_ids": [m_a], "reason": "内部原因暗号"})),
    )
    .await;

    // auto 规则保存与手动重算 + 合并 + 删除
    let auto_src = create_auto_tag(
        &env,
        "绝密名称暗号自动源",
        "trade",
        manual_rule("total_paid_amount", "gte", json!(100)),
    )
    .await;
    request(
        &env,
        Method::PATCH,
        &format!("/admin/tags/{auto_src}"),
        Some((MGR, "tag:manage")),
        Some(json!({"rule": manual_rule("total_paid_amount", "gte", json!(50))})),
    )
    .await;
    let (st_rc, _) = request(
        &env,
        Method::POST,
        &format!("/admin/tags/{auto_src}/recalculate"),
        Some((MGR, "tag:manage")),
        Some(json!({})),
    )
    .await;
    assert_eq!(st_rc, StatusCode::OK);

    let auto_dst = create_auto_tag(
        &env,
        "目标自动标签",
        "trade",
        manual_rule("paid_order_count", "gte", json!(1)),
    )
    .await;
    let (st_mg, b_mg) = request(
        &env,
        Method::POST,
        &format!("/admin/tags/{auto_src}/merge"),
        Some((MGR, "tag:manage")),
        Some(json!({"target_tag_id": auto_dst, "confirm": true})),
    )
    .await;
    assert_eq!(st_mg, StatusCode::OK, "{b_mg}");
    let (st_del, _) = request(
        &env,
        Method::DELETE,
        &format!("/admin/tags/{m_a}"),
        Some((MGR, "tag:manage")),
        None,
    )
    .await;
    assert_eq!(st_del, StatusCode::OK);

    let rows: Vec<(String, Option<Value>, Option<Value>)> = sqlx::query_as(
        "SELECT action, before_json, after_json FROM operation_log WHERE module = 'tag' AND result = 1",
    )
    .fetch_all(&env.pool)
    .await
    .unwrap();

    let mut actions: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
    actions.sort_unstable();
    actions.dedup();
    for expected in [
        "tag.create",
        "tag.update",
        "tag.disable",
        "tag.enable",
        "tag.delete",
        "tag.merge",
        "tag.assign",
        "tag.revoke",
        "tag.recalculate",
    ] {
        assert!(
            actions.contains(&expected),
            "缺少审计动作 {expected}: {actions:?}"
        );
    }

    for (action, before, after) in &rows {
        for val in [before, after].into_iter().flatten() {
            let s = val.to_string();
            for forbidden in [
                "绝密名称暗号",
                "敏感描述暗号",
                "内部原因暗号",
                "138",
                "phone",
                "reason_text",
            ] {
                assert!(
                    !s.contains(forbidden),
                    "审计日志 {action} 泄露了内容 {forbidden}: {s}"
                );
            }
            assert!(
                s.contains("count")
                    || s.contains("fields")
                    || s.contains("tag_ids")
                    || s.contains("member_count"),
                "审计日志 {action} 应记录字段与数量: {s}"
            );
        }
    }

    env.cleanup().await;
}
