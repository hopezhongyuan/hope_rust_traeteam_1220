mod common;

use axum::http::{Method, StatusCode};
use chrono::{TimeZone, Utc};
use common::*;
use serde_json::json;

#[tokio::test]
async fn ac_n_07_scheduled_off_sale_executes_at_due_time() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "针织衫", "女装").await;
    let (product_id, _) = create_publishable_product(
        &env,
        "定时下架商品",
        "SPU-20261219-901",
        category,
        "SKU-901",
        8900,
    )
    .await;
    let due = Utc.with_ymd_and_hms(2026, 12, 19, 16, 0, 0).unwrap(); // 2026-12-20 00:00 +08:00
    let (status, scheduled) = admin_schedule(
        &env,
        Method::POST,
        &format!("/admin/products/{product_id}/schedule"),
        Some(json!({ "action": "off_sale", "scheduled_at": due })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{scheduled}");
    assert_eq!(scheduled["scheduled_action"], "off_sale");

    let (_, list) = admin_read(&env, "/admin/products").await;
    let item = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == product_id)
        .unwrap();
    assert_eq!(item["scheduled_action"], "off_sale");
    assert!(!item["scheduled_at"].is_null());

    let report = env
        .service
        .execute_due_schedules(due + chrono::Duration::seconds(1))
        .await
        .unwrap();
    assert_eq!(report.processed, 1);
    assert_eq!(report.succeeded, 1);
    assert_eq!(report.failed, 0);

    let (_, detail) = admin_read(&env, &format!("/admin/products/{product_id}")).await;
    assert_eq!(detail["status"], "off_sale");
    assert!(detail["scheduled_action"].is_null());
    assert!(!detail["off_shelf_at"].is_null());
    let (status, mp_detail) = mp_get(&env, &format!("/mp/products/{product_id}")).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(mp_detail["message"], "商品已下架");
    env.cleanup().await;
}

#[tokio::test]
async fn ac_n_23_e_07_scheduled_on_sale_failure_notifies_and_marks_failed() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "针织衫", "女装").await;
    let (status, created) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "定时失败商品",
            "spu_code": "SPU-20261219-911",
            "category_id": category,
            "main_image": { "url": "https://oss.example.com/main.jpg" },
            "detail_html": "<p>详情</p>",
            "skus": [{ "code": "SKU-911", "price_cents": 8900 }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let product_id = created["id"].as_i64().unwrap();
    // 模拟定时上架前主图被删除。
    sqlx::query("UPDATE product SET main_image_url = NULL WHERE id = $1")
        .bind(product_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let due = Utc.with_ymd_and_hms(2026, 12, 19, 16, 0, 0).unwrap();
    let (status, scheduled) = admin_schedule(
        &env,
        Method::POST,
        &format!("/admin/products/{product_id}/schedule"),
        Some(json!({ "action": "on_sale", "scheduled_at": due })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{scheduled}");

    let report = env
        .service
        .execute_due_schedules(due + chrono::Duration::seconds(1))
        .await
        .unwrap();
    assert_eq!(report.processed, 1);
    assert_eq!(report.succeeded, 0);
    assert_eq!(report.failed, 1);

    let (_, detail) = admin_read(&env, &format!("/admin/products/{product_id}")).await;
    assert_eq!(detail["status"], "draft");
    assert!(detail["scheduled_action"].is_null());
    assert!(detail["scheduled_at"].is_null());
    assert_eq!(detail["schedule_failed"], true);
    let reason = detail["schedule_fail_reason"].as_str().unwrap();
    assert!(reason.contains("主图"), "reason={reason}");

    let (_, list) = admin_read(&env, "/admin/products").await;
    let item = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == product_id)
        .unwrap();
    assert_eq!(item["schedule_failed"], true);

    let messages = env.notifications.messages();
    assert_eq!(messages.len(), 2, "messages={messages:?}");
    let mut recipients: Vec<i64> = messages.iter().map(|(user, _, _)| *user).collect();
    recipients.sort();
    assert_eq!(recipients, vec![OPERATOR, ADMIN_USER]);
    for (_, title, content) in &messages {
        assert!(title.contains("定时上架失败"));
        assert!(content.contains("定时上架失败"));
    }

    let entries = env.operation_log.entries();
    assert!(entries
        .iter()
        .any(|entry| entry.action == "product.schedule_failed.on_sale"));

    // 同一任务只生效一次。
    let report = env
        .service
        .execute_due_schedules(due + chrono::Duration::seconds(2))
        .await
        .unwrap();
    assert_eq!(report.processed, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn ac_e_06_schedule_time_and_state_rules() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "针织衫", "女装").await;
    let (product_id, _) = create_publishable_product(
        &env,
        "定时规则商品",
        "SPU-20261219-921",
        category,
        "SKU-921",
        8900,
    )
    .await;
    let too_soon = fixed_now() + chrono::Duration::minutes(3);
    let (status, body) = admin_schedule(
        &env,
        Method::POST,
        &format!("/admin/products/{product_id}/schedule"),
        Some(json!({ "action": "off_sale", "scheduled_at": too_soon })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "SCHEDULE_TIME_TOO_SOON");
    assert_eq!(body["message"], "定时时间需晚于当前时间 5 分钟以上");

    let future = fixed_now() + chrono::Duration::minutes(30);
    let (status, body) = admin_schedule(
        &env,
        Method::POST,
        &format!("/admin/products/{product_id}/schedule"),
        Some(json!({ "action": "on_sale", "scheduled_at": future })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "SCHEDULE_ACTION_NOT_ALLOWED");
    assert!(body["message"].as_str().unwrap().contains("已上架"));

    let (_, draft) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({ "name": "草稿定时规则" })),
    )
    .await;
    let draft_id = draft["id"].as_i64().unwrap();
    let (status, body) = admin_schedule(
        &env,
        Method::POST,
        &format!("/admin/products/{draft_id}/schedule"),
        Some(json!({ "action": "off_sale", "scheduled_at": future })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "SCHEDULE_ACTION_NOT_ALLOWED");
    assert!(body["message"].as_str().unwrap().contains("未上架"));
    env.cleanup().await;
}

#[tokio::test]
async fn schedule_overwrite_cancel_and_permission_boundary() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, draft) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({ "name": "定时覆盖草稿" })),
    )
    .await;
    let product_id = draft["id"].as_i64().unwrap();
    let first = fixed_now() + chrono::Duration::minutes(10);
    let second = fixed_now() + chrono::Duration::minutes(20);

    // 仅有 product:write 不能设置定时。
    let (status, body) = request(
        &env.router,
        Method::POST,
        &format!("/admin/products/{product_id}/schedule"),
        Some((OPERATOR, WRITE)),
        Some(json!({ "action": "on_sale", "scheduled_at": first })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "FORBIDDEN");

    let (status, _) = admin_schedule(
        &env,
        Method::POST,
        &format!("/admin/products/{product_id}/schedule"),
        Some(json!({ "action": "on_sale", "scheduled_at": first })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, overwritten) = admin_schedule(
        &env,
        Method::POST,
        &format!("/admin/products/{product_id}/schedule"),
        Some(json!({ "action": "on_sale", "scheduled_at": second })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{overwritten}");
    let scheduled_at = overwritten["scheduled_at"].as_str().unwrap().to_string();
    assert!(scheduled_at.starts_with("2026-12-19T02:20:00"));

    let (status, cancelled) = admin_schedule(
        &env,
        Method::DELETE,
        &format!("/admin/products/{product_id}/schedule"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cancelled}");
    assert!(cancelled["scheduled_action"].is_null());
    let report = env
        .service
        .execute_due_schedules(second + chrono::Duration::minutes(1))
        .await
        .unwrap();
    assert_eq!(report.processed, 0);
    let (_, detail) = admin_read(&env, &format!("/admin/products/{product_id}")).await;
    assert_eq!(detail["status"], "draft");
    env.cleanup().await;
}
