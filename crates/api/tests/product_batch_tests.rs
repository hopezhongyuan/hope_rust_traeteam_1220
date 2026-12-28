mod common;

use axum::http::{Method, StatusCode};
use chrono::Duration;
use common::*;
use serde_json::{json, Value};

async fn create_draft_product(
    env: &TestEnv,
    name: &str,
    spu_code: &str,
    category_id: i64,
    sku_code: &str,
) -> i64 {
    let (status, body) = admin_write(
        env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": name,
            "spu_code": spu_code,
            "category_id": category_id,
            "main_image": { "url": "https://oss.example.com/main.jpg" },
            "detail_html": "<p>商品详情</p>",
            "spec_groups": [],
            "skus": [{ "code": sku_code, "price_cents": 8900 }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create draft failed: {body}");
    body["id"].as_i64().unwrap()
}

async fn admin_detail(env: &TestEnv, product_id: i64) -> Value {
    let (status, body) = admin_read(env, &format!("/admin/products/{product_id}")).await;
    assert_eq!(status, StatusCode::OK, "get detail failed: {body}");
    body
}

#[tokio::test]
async fn batch_limit_100_and_over_100_rejected() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let hundred: Vec<i64> = (0..100).map(|index| 900_000 + index).collect();
    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/products/batch/publish",
        Some(json!({ "product_ids": hundred })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["action"], "publish");
    assert_eq!(body["total"], 100);
    assert_eq!(body["success_count"], 0);
    assert_eq!(body["failure_count"], 100);
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 100);
    assert_eq!(items[0]["product_id"], 900_000);
    assert_eq!(items[0]["success"], false);
    assert_eq!(items[0]["code"], "PRODUCT_NOT_FOUND");
    assert_eq!(items[99]["product_id"], 900_099);

    let over: Vec<i64> = (0..101).map(|index| 900_000 + index).collect();
    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/products/batch/publish",
        Some(json!({ "product_ids": over })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "BATCH_LIMIT");
    assert_eq!(body["details"]["limit"], 100);
    assert_eq!(body["details"]["count"], 101);

    let future = fixed_now() + Duration::minutes(30);
    let (status, body) = admin_schedule(
        &env,
        Method::POST,
        "/admin/products/batch/schedule",
        Some(json!({
            "product_ids": over,
            "action": "on_sale",
            "scheduled_at": future
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "BATCH_LIMIT");

    let (status, body) = admin_schedule(
        &env,
        Method::DELETE,
        "/admin/products/batch/schedule",
        Some(json!({ "product_ids": over })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "BATCH_LIMIT");

    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/products/batch/publish",
        Some(json!({ "product_ids": [] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "VALIDATION_ERROR");

    let (status, body) = admin_schedule(
        &env,
        Method::POST,
        "/admin/products/batch/schedule",
        Some(json!({
            "product_ids": [1],
            "action": "invalid",
            "scheduled_at": future
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "VALIDATION_ERROR");
    assert_eq!(body["field"], "action");

    let too_soon = fixed_now() + Duration::minutes(3);
    let (status, body) = admin_schedule(
        &env,
        Method::POST,
        "/admin/products/batch/schedule",
        Some(json!({
            "product_ids": [1],
            "action": "on_sale",
            "scheduled_at": too_soon
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "SCHEDULE_TIME_TOO_SOON");

    let entries = env.operation_log.entries();
    let batch_entries: Vec<_> = entries
        .iter()
        .filter(|entry| entry.action == "product.batch_publish")
        .collect();
    assert_eq!(batch_entries.len(), 1, "entries={entries:?}");
    let after = batch_entries[0].after.as_ref().unwrap();
    assert_eq!(after["action"], "publish");
    assert_eq!(after["product_count"], 100);
    assert_eq!(after["success_count"], 0);
    assert_eq!(after["failure_count"], 100);
    assert_eq!(batch_entries[0].target_type, "spu_batch");
    env.cleanup().await;
}

#[tokio::test]
async fn batch_publish_and_off_sale_partial_success_and_single_audit() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "针织衫", "女装").await;
    let draft_ok = create_draft_product(&env, "批量可上架", "SPU-B101", category, "SKU-B101").await;
    let (_, draft_bad) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({ "name": "批量缺字段草稿" })),
    )
    .await;
    let draft_bad_id = draft_bad["id"].as_i64().unwrap();
    let (on_sale, _) =
        create_publishable_product(&env, "批量已上架", "SPU-B102", category, "SKU-B102", 8900)
            .await;
    let missing_id = 999_999;

    let before_entries = env.operation_log.entries();
    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/products/batch/publish",
        Some(json!({
            "product_ids": [draft_ok, draft_bad_id, on_sale, missing_id]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["action"], "publish");
    assert_eq!(body["total"], 4);
    assert_eq!(body["success_count"], 1);
    assert_eq!(body["failure_count"], 3);
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 4);
    assert_eq!(items[0]["product_id"], draft_ok);
    assert_eq!(items[0]["success"], true);
    assert!(items[0].get("code").is_none());
    assert_eq!(items[1]["product_id"], draft_bad_id);
    assert_eq!(items[1]["success"], false);
    assert_eq!(items[1]["code"], "PUBLISH_VALIDATION_FAILED");
    assert!(items[1]["message"]
        .as_str()
        .unwrap()
        .contains("上架校验未通过"));
    assert_eq!(items[2]["product_id"], on_sale);
    assert_eq!(items[2]["success"], false);
    assert_eq!(items[2]["code"], "PRODUCT_ALREADY_ON_SALE");
    assert_eq!(items[3]["product_id"], missing_id);
    assert_eq!(items[3]["success"], false);
    assert_eq!(items[3]["code"], "PRODUCT_NOT_FOUND");

    assert_eq!(admin_detail(&env, draft_ok).await["status"], "on_sale");
    assert_eq!(admin_detail(&env, draft_bad_id).await["status"], "draft");
    assert_eq!(admin_detail(&env, on_sale).await["status"], "on_sale");

    let after_entries = env.operation_log.entries();
    let delta = &after_entries[before_entries.len()..];
    assert_eq!(delta.len(), 1, "delta={delta:?}");
    assert_eq!(delta[0].module, "product");
    assert_eq!(delta[0].action, "product.batch_publish");
    assert_eq!(delta[0].operator_id, OPERATOR);
    assert_eq!(delta[0].target_type, "spu_batch");
    let after = delta[0].after.as_ref().unwrap();
    assert_eq!(after["action"], "publish");
    assert_eq!(after["product_count"], 4);
    assert_eq!(after["success_count"], 1);
    assert_eq!(after["failure_count"], 3);

    // 批量下架：部分成功，逐条返回原因。
    let before_entries = env.operation_log.entries();
    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/products/batch/off-sale",
        Some(json!({
            "product_ids": [draft_ok, draft_bad_id, missing_id, on_sale]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["action"], "off_sale");
    assert_eq!(body["total"], 4);
    assert_eq!(body["success_count"], 2);
    assert_eq!(body["failure_count"], 2);
    let items = body["items"].as_array().unwrap();
    assert_eq!(items[0]["product_id"], draft_ok);
    assert_eq!(items[0]["success"], true);
    assert_eq!(items[1]["product_id"], draft_bad_id);
    assert_eq!(items[1]["success"], false);
    assert_eq!(items[1]["code"], "PRODUCT_NOT_ON_SALE");
    assert_eq!(items[2]["product_id"], missing_id);
    assert_eq!(items[2]["success"], false);
    assert_eq!(items[2]["code"], "PRODUCT_NOT_FOUND");
    assert_eq!(items[3]["product_id"], on_sale);
    assert_eq!(items[3]["success"], true);
    assert_eq!(admin_detail(&env, draft_ok).await["status"], "off_sale");
    assert_eq!(admin_detail(&env, on_sale).await["status"], "off_sale");

    let after_entries = env.operation_log.entries();
    let delta = &after_entries[before_entries.len()..];
    assert_eq!(delta.len(), 1, "delta={delta:?}");
    assert_eq!(delta[0].action, "product.batch_off_sale");
    let after = delta[0].after.as_ref().unwrap();
    assert_eq!(after["action"], "off_sale");
    assert_eq!(after["product_count"], 4);
    assert_eq!(after["success_count"], 2);
    assert_eq!(after["failure_count"], 2);

    // 前端仅重试失败项：下架后的商品重新批量上架成功。
    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/products/batch/publish",
        Some(json!({ "product_ids": [on_sale] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total"], 1);
    assert_eq!(body["success_count"], 1);
    assert_eq!(body["failure_count"], 0);
    assert_eq!(admin_detail(&env, on_sale).await["status"], "on_sale");

    // 重复商品 ID 按首次出现去重，上限按提交数组长度校验。
    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/products/batch/off-sale",
        Some(json!({
            "product_ids": [on_sale, on_sale, missing_id, missing_id]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total"], 2);
    assert_eq!(body["success_count"], 1);
    assert_eq!(body["failure_count"], 1);
    assert_eq!(body["items"].as_array().unwrap().len(), 2);
    assert_eq!(body["items"][0]["product_id"], on_sale);
    assert_eq!(body["items"][1]["product_id"], missing_id);

    // 批量接口不逐条写单商品 publish/off_sale 日志。
    let entries = env.operation_log.entries();
    assert!(!entries
        .iter()
        .skip(before_entries.len())
        .any(|entry| entry.action == "product.publish" || entry.action == "product.off_sale"));
    env.cleanup().await;
}

#[tokio::test]
async fn batch_schedule_rules_partial_success_change_time_and_idempotency() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "针织衫", "女装").await;
    let draft = create_draft_product(&env, "批量定时草稿", "SPU-B201", category, "SKU-B201").await;
    let (on_sale, _) = create_publishable_product(
        &env,
        "批量定时已上架",
        "SPU-B202",
        category,
        "SKU-B202",
        8900,
    )
    .await;
    let other_draft =
        create_draft_product(&env, "批量定时未上架", "SPU-B203", category, "SKU-B203").await;
    let missing_id = 999_998;
    let t1 = fixed_now() + Duration::minutes(10);
    let t2 = fixed_now() + Duration::minutes(20);
    let t3 = fixed_now() + Duration::minutes(30);
    let t4 = fixed_now() + Duration::minutes(40);
    let t5 = fixed_now() + Duration::minutes(50);

    // 定时上架：草稿合法；已上架与不存在逐条失败，不整批失败。
    let before_entries = env.operation_log.entries();
    let (status, body) = admin_schedule(
        &env,
        Method::POST,
        "/admin/products/batch/schedule",
        Some(json!({
            "product_ids": [draft, on_sale, missing_id],
            "action": "on_sale",
            "scheduled_at": t1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["action"], "on_sale");
    assert_eq!(body["total"], 3);
    assert_eq!(body["success_count"], 1);
    assert_eq!(body["failure_count"], 2);
    assert!(!body["scheduled_at"].is_null());
    let items = body["items"].as_array().unwrap();
    assert_eq!(items[0]["product_id"], draft);
    assert_eq!(items[0]["success"], true);
    assert_eq!(items[1]["product_id"], on_sale);
    assert_eq!(items[1]["success"], false);
    assert_eq!(items[1]["code"], "SCHEDULE_ACTION_NOT_ALLOWED");
    assert!(items[1]["message"].as_str().unwrap().contains("已上架"));
    assert_eq!(items[2]["product_id"], missing_id);
    assert_eq!(items[2]["success"], false);
    assert_eq!(items[2]["code"], "PRODUCT_NOT_FOUND");

    let detail = admin_detail(&env, draft).await;
    assert_eq!(detail["scheduled_action"], "on_sale");
    assert!(!detail["scheduled_at"].is_null());
    assert_eq!(detail["status"], "draft");

    let after_entries = env.operation_log.entries();
    let delta = &after_entries[before_entries.len()..];
    assert_eq!(delta.len(), 1, "delta={delta:?}");
    assert_eq!(delta[0].action, "product.batch_schedule.on_sale");
    let after = delta[0].after.as_ref().unwrap();
    assert_eq!(after["action"], "on_sale");
    assert_eq!(after["product_count"], 3);
    assert_eq!(after["success_count"], 1);
    assert_eq!(after["failure_count"], 2);
    assert!(!after["scheduled_at"].is_null());

    // 到点执行：仅合法项生效，其他项不受影响。
    let report = env
        .service
        .execute_due_schedules(t1 + Duration::seconds(1))
        .await
        .unwrap();
    assert_eq!(report.processed, 1);
    assert_eq!(report.succeeded, 1);
    assert_eq!(report.failed, 0);
    let detail = admin_detail(&env, draft).await;
    assert_eq!(detail["status"], "on_sale");
    assert!(detail["scheduled_action"].is_null());
    assert!(detail["scheduled_at"].is_null());
    assert_eq!(admin_detail(&env, on_sale).await["status"], "on_sale");

    // 定时下架：未上架商品逐条返回具体原因。
    let (status, body) = admin_schedule(
        &env,
        Method::POST,
        "/admin/products/batch/schedule",
        Some(json!({
            "product_ids": [draft, other_draft],
            "action": "off_sale",
            "scheduled_at": t2
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["success_count"], 1);
    assert_eq!(body["failure_count"], 1);
    assert_eq!(body["items"][0]["product_id"], draft);
    assert_eq!(body["items"][0]["success"], true);
    assert_eq!(body["items"][1]["product_id"], other_draft);
    assert_eq!(body["items"][1]["success"], false);
    assert_eq!(body["items"][1]["code"], "SCHEDULE_ACTION_NOT_ALLOWED");
    assert!(body["items"][1]["message"]
        .as_str()
        .unwrap()
        .contains("未上架"));
    let report = env
        .service
        .execute_due_schedules(t2 + Duration::seconds(1))
        .await
        .unwrap();
    assert_eq!(report.succeeded, 1);
    assert_eq!(admin_detail(&env, draft).await["status"], "off_sale");

    // 到点前改时间：新时间覆盖旧时间，旧时间不触发，新时间到点执行一次。
    let (status, body) = admin_schedule(
        &env,
        Method::POST,
        "/admin/products/batch/schedule",
        Some(json!({
            "product_ids": [draft],
            "action": "on_sale",
            "scheduled_at": t3
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = admin_schedule(
        &env,
        Method::POST,
        "/admin/products/batch/schedule",
        Some(json!({
            "product_ids": [draft],
            "action": "on_sale",
            "scheduled_at": t4
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["success_count"], 1);
    let report = env
        .service
        .execute_due_schedules(t3 + Duration::seconds(1))
        .await
        .unwrap();
    assert_eq!(report.processed, 0);
    assert_eq!(admin_detail(&env, draft).await["status"], "off_sale");
    let report = env
        .service
        .execute_due_schedules(t4 + Duration::seconds(1))
        .await
        .unwrap();
    assert_eq!(report.processed, 1);
    assert_eq!(report.succeeded, 1);
    assert_eq!(admin_detail(&env, draft).await["status"], "on_sale");

    // 重复提交同一批同一时间：状态幂等覆盖，到点只执行一次。
    let before_entries = env.operation_log.entries();
    for _ in 0..2 {
        let (status, body) = admin_schedule(
            &env,
            Method::POST,
            "/admin/products/batch/schedule",
            Some(json!({
                "product_ids": [draft],
                "action": "off_sale",
                "scheduled_at": t5
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["success_count"], 1);
        assert_eq!(body["failure_count"], 0);
    }
    let report = env
        .service
        .execute_due_schedules(t5 + Duration::seconds(1))
        .await
        .unwrap();
    assert_eq!(report.processed, 1);
    assert_eq!(report.succeeded, 1);
    let report = env
        .service
        .execute_due_schedules(t5 + Duration::seconds(2))
        .await
        .unwrap();
    assert_eq!(report.processed, 0);
    let detail = admin_detail(&env, draft).await;
    assert_eq!(detail["status"], "off_sale");
    assert!(detail["scheduled_action"].is_null());

    let after_entries = env.operation_log.entries();
    let delta = &after_entries[before_entries.len()..];
    let schedule_logs: Vec<_> = delta
        .iter()
        .filter(|entry| entry.action == "product.batch_schedule.off_sale")
        .collect();
    assert_eq!(schedule_logs.len(), 2, "delta={delta:?}");
    for entry in schedule_logs {
        let after = entry.after.as_ref().unwrap();
        assert_eq!(after["action"], "off_sale");
        assert_eq!(after["product_count"], 1);
        assert_eq!(after["success_count"], 1);
        assert_eq!(after["failure_count"], 0);
    }
    assert!(!delta
        .iter()
        .any(|entry| entry.action == "product.schedule.off_sale"));
    let execute_logs: Vec<_> = delta
        .iter()
        .filter(|entry| entry.action == "product.schedule_execute.off_sale")
        .collect();
    assert_eq!(execute_logs.len(), 1, "delta={delta:?}");
    env.cleanup().await;
}

#[tokio::test]
async fn batch_schedule_cancel_before_due_and_audit() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "针织衫", "女装").await;
    let draft = create_draft_product(&env, "批量取消草稿", "SPU-B301", category, "SKU-B301").await;
    let (on_sale, _) = create_publishable_product(
        &env,
        "批量取消已上架",
        "SPU-B302",
        category,
        "SKU-B302",
        8900,
    )
    .await;
    let due = fixed_now() + Duration::minutes(30);
    let (status, body) = admin_schedule(
        &env,
        Method::POST,
        "/admin/products/batch/schedule",
        Some(json!({
            "product_ids": [draft],
            "action": "on_sale",
            "scheduled_at": due
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = admin_schedule(
        &env,
        Method::POST,
        "/admin/products/batch/schedule",
        Some(json!({
            "product_ids": [on_sale],
            "action": "off_sale",
            "scheduled_at": due
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let before_entries = env.operation_log.entries();
    let (status, body) = admin_schedule(
        &env,
        Method::DELETE,
        "/admin/products/batch/schedule",
        Some(json!({ "product_ids": [draft, on_sale, 999_997] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["action"], "cancel");
    assert_eq!(body["total"], 3);
    assert_eq!(body["success_count"], 2);
    assert_eq!(body["failure_count"], 1);
    let items = body["items"].as_array().unwrap();
    assert_eq!(items[0]["product_id"], draft);
    assert_eq!(items[0]["success"], true);
    assert_eq!(items[1]["product_id"], on_sale);
    assert_eq!(items[1]["success"], true);
    assert_eq!(items[2]["product_id"], 999_997);
    assert_eq!(items[2]["success"], false);
    assert_eq!(items[2]["code"], "PRODUCT_NOT_FOUND");

    let after_entries = env.operation_log.entries();
    let delta = &after_entries[before_entries.len()..];
    assert_eq!(delta.len(), 1, "delta={delta:?}");
    assert_eq!(delta[0].action, "product.batch_schedule.cancel");
    let after = delta[0].after.as_ref().unwrap();
    assert_eq!(after["action"], "cancel");
    assert_eq!(after["product_count"], 3);
    assert_eq!(after["success_count"], 2);
    assert_eq!(after["failure_count"], 1);

    for product_id in [draft, on_sale] {
        let detail = admin_detail(&env, product_id).await;
        assert!(detail["scheduled_action"].is_null());
        assert!(detail["scheduled_at"].is_null());
    }
    assert_eq!(admin_detail(&env, draft).await["status"], "draft");
    assert_eq!(admin_detail(&env, on_sale).await["status"], "on_sale");

    // 到点后不执行已取消任务。
    let report = env
        .service
        .execute_due_schedules(due + Duration::seconds(1))
        .await
        .unwrap();
    assert_eq!(report.processed, 0);
    assert_eq!(admin_detail(&env, draft).await["status"], "draft");
    assert_eq!(admin_detail(&env, on_sale).await["status"], "on_sale");

    // 取消幂等：无挂起任务再次取消仍成功，且只写 1 条批量审计。
    let before_entries = env.operation_log.entries();
    let (status, body) = admin_schedule(
        &env,
        Method::DELETE,
        "/admin/products/batch/schedule",
        Some(json!({ "product_ids": [draft] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total"], 1);
    assert_eq!(body["success_count"], 1);
    assert_eq!(body["failure_count"], 0);
    let after_entries = env.operation_log.entries();
    let delta = &after_entries[before_entries.len()..];
    assert_eq!(delta.len(), 1, "delta={delta:?}");
    assert_eq!(delta[0].action, "product.batch_schedule.cancel");
    let after = delta[0].after.as_ref().unwrap();
    assert_eq!(after["product_count"], 1);
    assert_eq!(after["success_count"], 1);
    assert_eq!(after["failure_count"], 0);
    env.cleanup().await;
}

#[tokio::test]
async fn batch_permissions_reuse_existing_codes_not_relaxed() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "针织衫", "女装").await;
    let draft = create_draft_product(&env, "批量权限草稿", "SPU-B401", category, "SKU-B401").await;
    let (on_sale, _) = create_publishable_product(
        &env,
        "批量权限已上架",
        "SPU-B402",
        category,
        "SKU-B402",
        8900,
    )
    .await;
    let due = fixed_now() + Duration::minutes(30);

    // product:write 不能操作批量定时上下架。
    let (status, body) = request(
        &env,
        Method::POST,
        "/admin/products/batch/schedule",
        Some((OPERATOR, WRITE)),
        Some(json!({
            "product_ids": [draft],
            "action": "on_sale",
            "scheduled_at": due
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "FORBIDDEN");
    let (status, body) = request(
        &env,
        Method::DELETE,
        "/admin/products/batch/schedule",
        Some((OPERATOR, WRITE)),
        Some(json!({ "product_ids": [draft] })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "FORBIDDEN");

    // product:schedule 不能操作批量上架/下架。
    let (status, body) = request(
        &env,
        Method::POST,
        "/admin/products/batch/publish",
        Some((OPERATOR, SCHEDULE)),
        Some(json!({ "product_ids": [draft] })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "FORBIDDEN");
    let (status, body) = request(
        &env,
        Method::POST,
        "/admin/products/batch/off-sale",
        Some((OPERATOR, SCHEDULE)),
        Some(json!({ "product_ids": [on_sale] })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "FORBIDDEN");

    // 无任何权限同样 403。
    let (status, body) = request(
        &env,
        Method::POST,
        "/admin/products/batch/publish",
        Some((OPERATOR, "")),
        Some(json!({ "product_ids": [draft] })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "FORBIDDEN");

    // 越权请求不改变状态、不写审计。
    assert_eq!(admin_detail(&env, draft).await["status"], "draft");
    assert!(admin_detail(&env, draft).await["scheduled_action"].is_null());
    assert_eq!(admin_detail(&env, on_sale).await["status"], "on_sale");
    let entries = env.operation_log.entries();
    assert!(!entries
        .iter()
        .any(|entry| entry.action.starts_with("product.batch_")));
    env.cleanup().await;
}

#[tokio::test]
async fn batch_due_execution_concurrent_idempotent_no_duplicate_no_loss() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "针织衫", "女装").await;
    let mut product_ids = Vec::new();
    for index in 0..6 {
        let product_id = create_draft_product(
            &env,
            &format!("并发定时商品{index}"),
            &format!("SPU-B50{index}"),
            category,
            &format!("SKU-B50{index}"),
        )
        .await;
        product_ids.push(product_id);
    }
    let due = fixed_now() + Duration::minutes(15);
    let (status, body) = admin_schedule(
        &env,
        Method::POST,
        "/admin/products/batch/schedule",
        Some(json!({
            "product_ids": product_ids,
            "action": "on_sale",
            "scheduled_at": due
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total"], 6);
    assert_eq!(body["success_count"], 6);
    assert_eq!(body["failure_count"], 0);

    let execute_at = due + Duration::seconds(1);
    let service_a = env.service.clone();
    let service_b = env.service.clone();
    let (report_a, report_b) = tokio::join!(
        service_a.execute_due_schedules(execute_at),
        service_b.execute_due_schedules(execute_at)
    );
    let report_a = report_a.unwrap();
    let report_b = report_b.unwrap();
    assert_eq!(report_a.failed + report_b.failed, 0);
    assert_eq!(report_a.succeeded + report_b.succeeded, 6);
    assert_eq!(report_a.processed + report_b.processed, 6);

    for product_id in &product_ids {
        let detail = admin_detail(&env, *product_id).await;
        assert_eq!(detail["status"], "on_sale");
        assert!(detail["scheduled_action"].is_null());
        assert!(detail["scheduled_at"].is_null());
    }

    // 再次执行不重复生效。
    let report = env
        .service
        .execute_due_schedules(execute_at + Duration::seconds(1))
        .await
        .unwrap();
    assert_eq!(report.processed, 0);

    let entries = env.operation_log.entries();
    let execute_logs: Vec<_> = entries
        .iter()
        .filter(|entry| entry.action == "product.schedule_execute.on_sale")
        .collect();
    assert_eq!(execute_logs.len(), 6, "entries={entries:?}");
    let mut executed_ids: Vec<i64> = execute_logs.iter().map(|entry| entry.target_id).collect();
    executed_ids.sort_unstable();
    let mut expected_ids = product_ids.clone();
    expected_ids.sort_unstable();
    assert_eq!(executed_ids, expected_ids);
    env.cleanup().await;
}
