mod common;

use axum::http::{Method, StatusCode};
use chrono::Duration;
use common::*;
use serde_json::{json, Value};

async fn count_rows(env: &TestEnv, table: &str) -> i64 {
    sqlx::query_scalar(&format!("SELECT COUNT(*) FROM {table}"))
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

async fn set_asset_deleted_at(env: &TestEnv, asset_id: i64, days_ago: i64) {
    sqlx::query("UPDATE asset SET deleted_at = $2 WHERE id = $1")
        .bind(asset_id)
        .bind(fixed_now() - Duration::days(days_ago))
        .execute(&env.pool)
        .await
        .unwrap();
}

fn log_actions(env: &TestEnv) -> Vec<(String, i64, Option<Value>, Option<Value>)> {
    env.operation_log
        .entries()
        .into_iter()
        .map(|entry| (entry.action, entry.target_id, entry.before, entry.after))
        .collect()
}

#[tokio::test]
async fn asset_n_01_upload_into_group_and_list_fields() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let group_id = create_asset_group(&env, "商品主图").await;
    let size = 422_195usize; // 412.30 KB
    let asset_id = upload_asset_ok(
        &env,
        "主图.jpg",
        jpeg_image(size, 1240, 1240),
        "image/jpeg",
        1240,
        1240,
        Some(group_id),
    )
    .await;

    let (status, detail) = asset_read(&env, &format!("/admin/assets/{asset_id}")).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["id"], asset_id);
    assert_eq!(detail["width"], 1240);
    assert_eq!(detail["height"], 1240);
    assert_eq!(detail["bytes"], size as i64);
    assert_eq!(detail["ref_count"], 0);
    assert_eq!(detail["group_id"], group_id);
    assert_eq!(detail["group_name"], "商品主图");
    assert_eq!(detail["ext"], "jpg");
    assert_eq!(detail["mime"], "image/jpeg");
    assert_eq!(detail["status"], "active");
    assert!(detail["size_warning"].is_null());

    let (status, list) = asset_read(&env, "/admin/assets?size=24").await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], 1);
    assert_eq!(list["items"][0]["id"], asset_id);

    let (status, groups) = asset_read(&env, "/admin/assets/groups").await;
    assert_eq!(status, StatusCode::OK, "{groups}");
    assert_eq!(groups["items"][0]["asset_count"], 1);

    let actions = log_actions(&env);
    assert!(actions
        .iter()
        .any(|(action, target_id, _, after)| action == "asset.upload"
            && *target_id == asset_id
            && after.as_ref().is_some_and(|v| v["bytes"] == size as i64)));
    env.cleanup().await;
}

#[tokio::test]
async fn asset_n_04_rename_asset_and_audit_log() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let asset_id = upload_asset_ok(
        &env,
        "IMG_2041.jpg",
        jpeg_image(1200, 1200, 1200),
        "image/jpeg",
        1200,
        1200,
        None,
    )
    .await;
    let (_, before) = asset_read(&env, &format!("/admin/assets/{asset_id}")).await;

    let (status, updated) = asset_request(
        &env,
        Method::PATCH,
        &format!("/admin/assets/{asset_id}"),
        ASSET_ALL,
        Some(json!({ "name": "首页主图-01" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["name"], "首页主图-01");
    assert_eq!(updated["url"], before["url"]);
    assert_eq!(updated["object_key"], before["object_key"]);
    assert_eq!(updated["width"], before["width"]);
    assert_eq!(updated["height"], before["height"]);
    assert_eq!(updated["bytes"], before["bytes"]);

    let entries = env.operation_log.entries();
    let log = entries
        .iter()
        .rev()
        .find(|entry| entry.action == "asset.update")
        .expect("asset.update log");
    assert_eq!(log.operator_id, ASSET_OPERATOR);
    assert_eq!(log.before.as_ref().unwrap()["name"], "IMG_2041.jpg");
    assert_eq!(log.after.as_ref().unwrap()["name"], "首页主图-01");
    env.cleanup().await;
}

#[tokio::test]
async fn asset_n_05_batch_move_group_keeps_references() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let old_group = create_asset_group(&env, "未分类").await;
    let new_group = create_asset_group(&env, "商品主图").await;
    let mut ids = Vec::new();
    for index in 0..3 {
        ids.push(
            upload_asset_ok(
                &env,
                &format!("move-{index}.jpg"),
                jpeg_image(1000 + index, 1000, 1000),
                "image/jpeg",
                1000,
                1000,
                Some(old_group),
            )
            .await,
        );
    }
    let (status, _) = register_asset_reference(
        &env,
        ids[0],
        "product",
        "spu",
        1042,
        Some("SPU-1042"),
        "main_image",
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, moved) = asset_request(
        &env,
        Method::POST,
        "/admin/assets/move",
        ASSET_ALL,
        Some(json!({ "ids": ids, "group_id": new_group })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["moved"], 3);
    assert_eq!(moved["group_id"], new_group);

    for id in &ids {
        let (_, detail) = asset_read(&env, &format!("/admin/assets/{id}")).await;
        assert_eq!(detail["group_id"], new_group);
    }
    let (_, detail) = asset_read(&env, &format!("/admin/assets/{}", ids[0])).await;
    assert_eq!(detail["ref_count"], 1);
    assert_eq!(detail["references"].as_array().unwrap().len(), 1);
    assert_eq!(detail["references"][0]["field"], "main_image");

    let (_, groups) = asset_read(&env, "/admin/assets/groups").await;
    let old = groups["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["id"] == old_group)
        .unwrap();
    let new = groups["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["id"] == new_group)
        .unwrap();
    assert_eq!(old["asset_count"], 0);
    assert_eq!(new["asset_count"], 3);
    env.cleanup().await;
}

#[tokio::test]
async fn asset_n_06_delete_empty_group() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let group_id = create_asset_group(&env, "临时素材").await;
    let (_, groups) = asset_read(&env, "/admin/assets/groups").await;
    assert_eq!(groups["items"][0]["asset_count"], 0);

    let (status, deleted) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/groups/{group_id}"),
        ASSET_ALL,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    assert_eq!(deleted["deleted"], true);
    let (_, groups) = asset_read(&env, "/admin/assets/groups").await;
    assert!(groups["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|g| g["id"] != group_id));
    assert!(log_actions(&env)
        .iter()
        .any(|(action, target_id, _, _)| action == "asset_group.delete" && *target_id == group_id));
    env.cleanup().await;
}

#[tokio::test]
async fn asset_n_07_soft_delete_hidden_by_default_visible_in_deleted_filter() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let group_id = create_asset_group(&env, "临时素材").await;
    let asset_id = upload_asset_ok(
        &env,
        "to-delete.jpg",
        jpeg_image(1024, 1000, 1000),
        "image/jpeg",
        1000,
        1000,
        Some(group_id),
    )
    .await;

    let (status, deleted) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/{asset_id}"),
        ASSET_ALL,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    assert_eq!(deleted["deleted"], true);
    assert_eq!(
        deleted["deleted_at"],
        json!(shop_domain::time::format_iso8601_beijing(fixed_now()))
    );

    let (_, list) = asset_read(&env, "/admin/assets").await;
    assert_eq!(list["total"], 0);
    let (_, deleted_list) = asset_read(&env, "/admin/assets?status=deleted").await;
    assert_eq!(deleted_list["total"], 1);
    assert_eq!(deleted_list["items"][0]["id"], asset_id);
    assert_eq!(deleted_list["items"][0]["status"], "deleted");

    let (_, detail) = asset_read(&env, &format!("/admin/assets/{asset_id}")).await;
    assert_eq!(detail["status"], "deleted");
    assert_eq!(detail["deleted_by"], ASSET_OPERATOR);
    let (_, groups) = asset_read(&env, "/admin/assets/groups").await;
    assert_eq!(groups["items"][0]["asset_count"], 0);

    // 仅剩软删素材的分组可删除，软删素材失去分组但记录保留。
    let (status, _) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/groups/{group_id}"),
        ASSET_ALL,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let group_after: Option<i64> = sqlx::query_scalar("SELECT group_id FROM asset WHERE id = $1")
        .bind(asset_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert!(group_after.is_none());
    env.cleanup().await;
}

#[tokio::test]
async fn asset_n_08_preview_shows_ref_count_and_sources() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let asset_id = upload_asset_ok(
        &env,
        "shared.jpg",
        jpeg_image(2048, 1000, 1000),
        "image/jpeg",
        1000,
        1000,
        None,
    )
    .await;
    let (status, _) = register_asset_reference(
        &env,
        asset_id,
        "product",
        "spu",
        1042,
        Some("SPU-1042"),
        "main_image",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = register_asset_reference(
        &env,
        asset_id,
        "decoration",
        "page",
        88,
        Some("PAGE-88"),
        "banner",
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, detail) = asset_read(&env, &format!("/admin/assets/{asset_id}")).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["ref_count"], 2);
    let refs = detail["references"].as_array().unwrap();
    assert_eq!(refs.len(), 2);
    assert_eq!(refs[0]["module"], "product");
    assert_eq!(refs[0]["target_no"], "SPU-1042");
    assert_eq!(refs[0]["field"], "main_image");
    assert_eq!(refs[1]["module"], "decoration");
    assert_eq!(refs[1]["target_type"], "page");
    assert_eq!(refs[1]["field"], "banner");
    env.cleanup().await;
}

#[tokio::test]
async fn asset_n_09_search_and_combined_filters() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let group_id = create_asset_group(&env, "首页").await;
    let a = upload_asset_ok(
        &env,
        "Home-Banner-01.jpg",
        jpeg_image(1500, 1200, 600),
        "image/jpeg",
        1200,
        600,
        Some(group_id),
    )
    .await;
    let b = upload_asset_ok(
        &env,
        "Home-Banner-02.jpg",
        jpeg_image(1500, 1200, 600),
        "image/jpeg",
        1200,
        600,
        Some(group_id),
    )
    .await;
    upload_asset_ok(
        &env,
        "Home-Banner-03.png",
        png_image(1500, 1200, 600),
        "image/png",
        1200,
        600,
        Some(group_id),
    )
    .await;
    upload_asset_ok(
        &env,
        "other.jpg",
        jpeg_image(1500, 800, 800),
        "image/jpeg",
        800,
        800,
        Some(group_id),
    )
    .await;

    let (status, result) = asset_read(
        &env,
        "/admin/assets?keyword=banner&ext=jpg&width=1200&height=600",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["total"], 2);
    let mut ids: Vec<i64> = result["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_i64().unwrap())
        .collect();
    ids.sort();
    let mut expected = vec![a, b];
    expected.sort();
    assert_eq!(ids, expected);

    let (_, by_group) =
        asset_read(&env, &format!("/admin/assets?group_id={group_id}&ext=jpeg")).await;
    assert_eq!(by_group["total"], 3);
    let (_, paged) = asset_read(&env, "/admin/assets?page=2&size=2").await;
    assert_eq!(paged["total"], 4);
    assert_eq!(paged["items"].as_array().unwrap().len(), 2);
    assert_eq!(paged["has_more"], false);
    env.cleanup().await;
}

#[tokio::test]
async fn asset_n_10_retry_reuses_idempotency_key_and_single_record() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let key = "retry-key-001";
    let (status, ticket) = asset_request(
        &env,
        Method::POST,
        "/admin/assets/upload-ticket",
        ASSET_UPLOAD,
        Some(json!({
            "filename": "retry.jpg",
            "size_bytes": 1024,
            "mime": "image/jpeg",
            "idempotency_key": key
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ticket}");
    let object_key = ticket["object_key"].as_str().unwrap().to_string();

    // 模拟网络中断：对象未上传即回调，任务失败且不产生素材记录。
    let (status, failed) = asset_request(
        &env,
        Method::POST,
        "/admin/assets",
        ASSET_UPLOAD,
        Some(json!({
            "object_key": object_key,
            "name": "retry.jpg",
            "width": 1000,
            "height": 1000,
            "idempotency_key": key
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{failed}");
    assert_eq!(failed["code"], "ASSET_OBJECT_MISSING");
    assert_eq!(count_rows(&env, "asset").await, 0);
    let task_status: String =
        sqlx::query_scalar("SELECT status FROM upload_task WHERE idempotency_key = $1")
            .bind(key)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(task_status, "failed");

    // 重试沿用同一幂等键与 object_key，成功后仅 1 条素材记录。
    let (status, retry_ticket) = asset_request(
        &env,
        Method::POST,
        "/admin/assets/upload-ticket",
        ASSET_UPLOAD,
        Some(json!({
            "filename": "retry.jpg",
            "size_bytes": 1024,
            "mime": "image/jpeg",
            "idempotency_key": key
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{retry_ticket}");
    assert_eq!(retry_ticket["object_key"], object_key);
    env.oss
        .put_object(&object_key, "image/jpeg", jpeg_image(1024, 1000, 1000));
    let complete_body = json!({
        "object_key": object_key,
        "name": "retry.jpg",
        "width": 1000,
        "height": 1000,
        "idempotency_key": key
    });
    let (status, created) = asset_request(
        &env,
        Method::POST,
        "/admin/assets",
        ASSET_UPLOAD,
        Some(complete_body.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    assert_eq!(count_rows(&env, "asset").await, 1);
    let (status, replay) = asset_request(
        &env,
        Method::POST,
        "/admin/assets",
        ASSET_UPLOAD,
        Some(complete_body),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{replay}");
    assert_eq!(replay["id"], created["id"]);
    assert_eq!(count_rows(&env, "asset").await, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn asset_n_11_duplicate_names_allowed_with_independent_refs() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let group_id = create_asset_group(&env, "商品主图").await;
    let first = upload_asset_with_operator(
        &env,
        ASSET_OPERATOR,
        ASSET_ALL,
        "banner.jpg",
        jpeg_image(1024, 1000, 1000),
        "image/jpeg",
        1000,
        1000,
        Some(group_id),
        Some("banner.jpg"),
        None,
    )
    .await;
    assert_eq!(first.0, StatusCode::OK, "{}", first.1);
    let second = upload_asset_with_operator(
        &env,
        ASSET_OPERATOR,
        ASSET_ALL,
        "banner.jpg",
        jpeg_image(2048, 1000, 1000),
        "image/jpeg",
        1000,
        1000,
        Some(group_id),
        Some("banner.jpg"),
        None,
    )
    .await;
    assert_eq!(second.0, StatusCode::OK, "{}", second.1);
    let id1 = first.1["id"].as_i64().unwrap();
    let id2 = second.1["id"].as_i64().unwrap();
    assert_ne!(id1, id2);
    assert_eq!(first.1["name"], "banner.jpg");
    assert_eq!(second.1["name"], "banner.jpg");

    let (status, _) =
        register_asset_reference(&env, id1, "product", "spu", 1, Some("SPU-1"), "main_image").await;
    assert_eq!(status, StatusCode::OK);
    let (_, d1) = asset_read(&env, &format!("/admin/assets/{id1}")).await;
    let (_, d2) = asset_read(&env, &format!("/admin/assets/{id2}")).await;
    assert_eq!(d1["ref_count"], 1);
    assert_eq!(d2["ref_count"], 0);
    env.cleanup().await;
}

#[tokio::test]
async fn asset_n_12_superadmin_can_query_soft_deleted_20_days() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let asset_id = upload_asset_ok(
        &env,
        "old.jpg",
        jpeg_image(1000, 1000, 1000),
        "image/jpeg",
        1000,
        1000,
        None,
    )
    .await;
    let (status, _) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/{asset_id}"),
        ASSET_ALL,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    set_asset_deleted_at(&env, asset_id, 20).await;

    let (status, normal_detail) = asset_read(&env, &format!("/admin/assets/{asset_id}")).await;
    assert_eq!(status, StatusCode::OK, "{normal_detail}");
    assert_eq!(normal_detail["status"], "deleted");

    let (status, detail) = asset_request(
        &env,
        Method::GET,
        &format!("/admin/assets/{asset_id}"),
        "asset:read,super_admin",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["id"], asset_id);
    assert_eq!(
        detail["url"],
        "https://oss.test.example.com/".to_string() + detail["object_key"].as_str().unwrap()
    );
    assert_eq!(
        detail["deleted_at"],
        json!(shop_domain::time::format_iso8601_beijing(
            fixed_now() - Duration::days(20)
        ))
    );

    let (_, list) = asset_read(&env, "/admin/assets").await;
    assert_eq!(list["total"], 0);
    let (status, picker) = asset_read(
        &env,
        &format!("/admin/assets/picker?selected_ids={asset_id}"),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{picker}");
    assert_eq!(picker["code"], "ASSET_DELETED");
    env.cleanup().await;
}

#[tokio::test]
async fn asset_e_01_file_too_large_rejected() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, body) = asset_request(
        &env,
        Method::POST,
        "/admin/assets/upload-ticket",
        ASSET_UPLOAD,
        Some(json!({
            "filename": "big.jpg",
            "size_bytes": 6_501_171u64,
            "mime": "image/jpeg"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{body}");
    assert_eq!(body["code"], "ASSET_TOO_LARGE");
    assert!(body["message"].as_str().unwrap().contains("5MB"));
    assert_eq!(count_rows(&env, "upload_task").await, 0);
    assert_eq!(count_rows(&env, "asset").await, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn asset_e_02_gif_extension_rejected() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, body) = asset_request(
        &env,
        Method::POST,
        "/admin/assets/upload-ticket",
        ASSET_UPLOAD,
        Some(json!({
            "filename": "a.gif",
            "size_bytes": 1024,
            "mime": "image/gif"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{body}");
    assert_eq!(body["code"], "ASSET_TYPE_UNSUPPORTED");
    assert_eq!(count_rows(&env, "upload_task").await, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn asset_e_03_fake_jpg_with_gif_content_rejected_by_real_mime() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, body) = upload_asset_with_operator(
        &env,
        ASSET_OPERATOR,
        ASSET_ALL,
        "a.jpg",
        gif_bytes(1024),
        "image/jpeg",
        1000,
        1000,
        None,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{body}");
    assert_eq!(body["code"], "ASSET_MIME_MISMATCH");
    assert_eq!(count_rows(&env, "asset").await, 0);
    let error_code: Option<String> =
        sqlx::query_scalar("SELECT error_code FROM upload_task WHERE status = 'failed'")
            .fetch_optional(&env.pool)
            .await
            .unwrap();
    assert_eq!(error_code.as_deref(), Some("ASSET_MIME_MISMATCH"));
    env.cleanup().await;
}

#[tokio::test]
async fn asset_e_04_referenced_asset_cannot_be_deleted() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let asset_id = upload_asset_ok(
        &env,
        "in-use.jpg",
        jpeg_image(1024, 1000, 1000),
        "image/jpeg",
        1000,
        1000,
        None,
    )
    .await;
    let (status, _) = register_asset_reference(
        &env,
        asset_id,
        "product",
        "spu",
        1042,
        Some("SPU-1042"),
        "main_image",
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/{asset_id}"),
        ASSET_ALL,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "ASSET_IN_USE");
    assert_eq!(body["details"]["references"][0]["module"], "product");
    assert_eq!(body["details"]["references"][0]["field"], "main_image");

    let (status, detail) = asset_read(&env, &format!("/admin/assets/{asset_id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["status"], "active");
    assert_eq!(detail["ref_count"], 1);
    env.cleanup().await;
}

#[tokio::test]
async fn asset_e_05_non_empty_group_cannot_be_deleted() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let group_id = create_asset_group(&env, "商品主图").await;
    sqlx::query(
        "INSERT INTO asset (group_id, name, object_key, url, mime, ext, bytes, width, height, \
         ref_count, uploaded_by, status, created_at, updated_at) \
         SELECT $1, '图' || g::text, 'k-' || g::text, 'https://oss.test/' || g::text, \
                'image/jpeg', 'jpg', 1024, 1000, 1000, 0, $2, 'active', $3, $3 \
         FROM generate_series(1, 42) AS g",
    )
    .bind(group_id)
    .bind(ASSET_OPERATOR)
    .bind(fixed_now())
    .execute(&env.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE asset_group SET asset_count = 42 WHERE id = $1")
        .bind(group_id)
        .execute(&env.pool)
        .await
        .unwrap();

    let (status, body) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/groups/{group_id}"),
        ASSET_ALL,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "GROUP_NOT_EMPTY");
    assert_eq!(body["details"]["asset_count"], 42);
    let still_there: Option<i64> = sqlx::query_scalar("SELECT id FROM asset_group WHERE id = $1")
        .bind(group_id)
        .fetch_optional(&env.pool)
        .await
        .unwrap();
    assert_eq!(still_there, Some(group_id));
    env.cleanup().await;
}

#[tokio::test]
async fn asset_e_06_soft_deleted_asset_hidden_in_picker_and_direct_select_409() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let asset_id = upload_asset_ok(
        &env,
        "deleted-banner.jpg",
        jpeg_image(1024, 1000, 1000),
        "image/jpeg",
        1000,
        1000,
        None,
    )
    .await;
    let (status, _) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/{asset_id}"),
        ASSET_ALL,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, picker) = asset_read(&env, "/admin/assets/picker?keyword=deleted-banner").await;
    assert_eq!(status, StatusCode::OK, "{picker}");
    assert_eq!(picker["total"], 0);
    assert!(picker["items"].as_array().unwrap().is_empty());

    let (status, direct) = asset_read(
        &env,
        &format!("/admin/assets/picker?selected_ids={asset_id}"),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{direct}");
    assert_eq!(direct["code"], "ASSET_DELETED");
    env.cleanup().await;
}

#[tokio::test]
async fn asset_e_07_missing_manage_permission_403_and_failed_log() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let asset_id = upload_asset_ok(
        &env,
        "keep.jpg",
        jpeg_image(1024, 1000, 1000),
        "image/jpeg",
        1000,
        1000,
        None,
    )
    .await;
    let (status, body) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/{asset_id}"),
        "asset:read",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "FORBIDDEN");
    let (_, detail) = asset_read(&env, &format!("/admin/assets/{asset_id}")).await;
    assert_eq!(detail["status"], "active");
    let entries = env.operation_log.entries();
    let denied = entries
        .iter()
        .find(|entry| entry.action == "asset.delete.denied")
        .expect("failed operation log");
    assert_eq!(denied.operator_id, ASSET_OPERATOR);
    assert_eq!(
        denied.after.as_ref().unwrap()["required_permission"],
        "asset:manage"
    );
    env.cleanup().await;
}

#[tokio::test]
async fn asset_e_08_missing_upload_permission_no_credentials() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, body) = asset_request(
        &env,
        Method::POST,
        "/admin/assets/upload-ticket",
        "asset:read",
        Some(json!({
            "filename": "a.jpg",
            "size_bytes": 1024,
            "mime": "image/jpeg"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "FORBIDDEN");
    assert!(body.get("upload_url").is_none());
    assert!(body.get("object_key").is_none());
    assert_eq!(count_rows(&env, "upload_task").await, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn asset_e_10_duplicate_group_name_conflict() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    create_asset_group(&env, "装修").await;
    let (status, body) = asset_request(
        &env,
        Method::POST,
        "/admin/assets/groups",
        ASSET_ALL,
        Some(json!({ "name": "装修" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "GROUP_NAME_DUPLICATE");
    env.cleanup().await;
}

#[tokio::test]
async fn asset_e_11_invalid_group_name_400() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    for name in ["   ", "一二三四五六七八九十一二三四五六七八九十一"] {
        let (status, body) = asset_request(
            &env,
            Method::POST,
            "/admin/assets/groups",
            ASSET_ALL,
            Some(json!({ "name": name })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["code"], "GROUP_NAME_INVALID");
    }
    let group_id = create_asset_group(&env, "正常分组").await;
    let (status, body) = asset_request(
        &env,
        Method::PATCH,
        &format!("/admin/assets/groups/{group_id}"),
        ASSET_ALL,
        Some(json!({ "name": "" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "GROUP_NAME_INVALID");
    env.cleanup().await;
}

#[tokio::test]
async fn asset_e_12_batch_over_20_rejected_whole_batch() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let files: Vec<Value> = (0..21)
        .map(|index| {
            json!({
                "filename": format!("batch-{index}.jpg"),
                "size_bytes": 1024,
                "mime": "image/jpeg"
            })
        })
        .collect();
    let (status, body) = asset_request(
        &env,
        Method::POST,
        "/admin/assets/upload-tickets",
        ASSET_UPLOAD,
        Some(json!({ "files": files })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "BATCH_LIMIT");
    assert_eq!(count_rows(&env, "upload_task").await, 0);

    // 批量同样受单账号 pending 上限 3 约束：一次 20 张按剩余额度拒绝并给出明确错误码。
    let files_20: Vec<Value> = (0..20)
        .map(|index| {
            json!({
                "filename": format!("batch-{index}.png"),
                "size_bytes": 1024,
                "mime": "image/png"
            })
        })
        .collect();
    let (status, limited) = asset_request(
        &env,
        Method::POST,
        "/admin/assets/upload-tickets",
        ASSET_UPLOAD,
        Some(json!({ "files": files_20 })),
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{limited}");
    assert_eq!(limited["code"], "UPLOAD_CONCURRENCY_LIMIT");
    assert_eq!(limited["details"]["limit"], 3);
    assert_eq!(limited["details"]["remaining"], 3);
    assert_eq!(limited["details"]["requested"], 20);
    assert_eq!(count_rows(&env, "upload_task").await, 0);

    // 剩余额度内批量成功；额度用尽后再批量被拒。
    let files_3: Vec<Value> = (0..3)
        .map(|index| {
            json!({
                "filename": format!("batch-ok-{index}.jpg"),
                "size_bytes": 1024,
                "mime": "image/jpeg"
            })
        })
        .collect();
    let (status, ok) = asset_request(
        &env,
        Method::POST,
        "/admin/assets/upload-tickets",
        ASSET_UPLOAD,
        Some(json!({ "files": files_3 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ok}");
    assert_eq!(ok["tickets"].as_array().unwrap().len(), 3);
    let (status, limited) = asset_request(
        &env,
        Method::POST,
        "/admin/assets/upload-tickets",
        ASSET_UPLOAD,
        Some(json!({ "files": [{ "filename": "batch-more.jpg", "size_bytes": 1024, "mime": "image/jpeg" }] })),
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{limited}");
    assert_eq!(limited["code"], "UPLOAD_CONCURRENCY_LIMIT");
    assert_eq!(limited["details"]["remaining"], 0);
    env.cleanup().await;
}

async fn ticket_once(env: &TestEnv, index: usize) -> (StatusCode, Value) {
    asset_request(
        env,
        Method::POST,
        "/admin/assets/upload-ticket",
        ASSET_UPLOAD,
        Some(json!({
            "filename": format!("race-{index}.jpg"),
            "size_bytes": 1024,
            "mime": "image/jpeg"
        })),
    )
    .await
}

#[tokio::test]
async fn asset_d1_ten_concurrent_tickets_allow_at_most_three() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let results = tokio::join!(
        ticket_once(&env, 0),
        ticket_once(&env, 1),
        ticket_once(&env, 2),
        ticket_once(&env, 3),
        ticket_once(&env, 4),
        ticket_once(&env, 5),
        ticket_once(&env, 6),
        ticket_once(&env, 7),
        ticket_once(&env, 8),
        ticket_once(&env, 9),
    );
    let results = vec![
        results.0, results.1, results.2, results.3, results.4, results.5, results.6, results.7,
        results.8, results.9,
    ];
    let success = results
        .iter()
        .filter(|(status, _)| *status == StatusCode::OK)
        .count();
    let limited = results
        .iter()
        .filter(|(status, _)| *status == StatusCode::TOO_MANY_REQUESTS)
        .count();
    assert_eq!(success, 3, "{results:?}");
    assert_eq!(limited, 7, "{results:?}");
    for (status, body) in &results {
        if *status == StatusCode::TOO_MANY_REQUESTS {
            assert_eq!(body["code"], "UPLOAD_CONCURRENCY_LIMIT", "{body}");
        } else {
            assert_eq!(*status, StatusCode::OK, "{body}");
            assert!(body["object_key"].as_str().is_some());
            assert!(body["upload_url"].as_str().is_some());
        }
    }
    let pending: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM upload_task WHERE created_by = $1 AND status = 'pending'",
    )
    .bind(ASSET_OPERATOR)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(pending, 3);
    env.cleanup().await;
}

#[tokio::test]
async fn asset_d2_forged_dimensions_rejected_and_webp_decoded() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();

    // 实际 100×100 的 JPEG 伪报 1200×1200 → 拒绝且不生成素材记录。
    let (status, forged) = upload_asset_with_operator(
        &env,
        ASSET_OPERATOR,
        ASSET_ALL,
        "forged.jpg",
        jpeg_image(2048, 100, 100),
        "image/jpeg",
        1200,
        1200,
        None,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{forged}");
    assert_eq!(forged["code"], "ASSET_DIMENSION_MISMATCH");
    assert_eq!(forged["details"]["reported"]["width"], 1200);
    assert_eq!(forged["details"]["reported"]["height"], 1200);
    assert_eq!(forged["details"]["actual"]["width"], 100);
    assert_eq!(forged["details"]["actual"]["height"], 100);
    assert_eq!(count_rows(&env, "asset").await, 0);
    let failed_code: Option<String> = sqlx::query_scalar(
        "SELECT error_code FROM upload_task WHERE status = 'failed' ORDER BY id DESC LIMIT 1",
    )
    .fetch_optional(&env.pool)
    .await
    .unwrap();
    assert_eq!(failed_code.as_deref(), Some("ASSET_DIMENSION_MISMATCH"));

    // PNG 同样校验真实宽高。
    let (status, forged_png) = upload_asset_with_operator(
        &env,
        ASSET_OPERATOR,
        ASSET_ALL,
        "forged.png",
        png_image(2048, 300, 200),
        "image/png",
        1200,
        800,
        None,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{forged_png}");
    assert_eq!(forged_png["code"], "ASSET_DIMENSION_MISMATCH");
    assert_eq!(forged_png["details"]["actual"]["width"], 300);
    assert_eq!(forged_png["details"]["actual"]["height"], 200);
    assert_eq!(count_rows(&env, "asset").await, 0);

    // WebP 真实宽高一致时通过并可被解码。
    let (status, webp) = upload_asset_with_operator(
        &env,
        ASSET_OPERATOR,
        ASSET_ALL,
        "valid.webp",
        webp_image(2048, 640, 480),
        "image/webp",
        640,
        480,
        None,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{webp}");
    assert_eq!(webp["width"], 640);
    assert_eq!(webp["height"], 480);
    assert_eq!(webp["ext"], "webp");
    assert_eq!(count_rows(&env, "asset").await, 1);

    // 真实 100×100 上传（如实上报）可入库，但 01 商品图规则会因 <800 拒绝。
    let (status, honest) = upload_asset_with_operator(
        &env,
        ASSET_OPERATOR,
        ASSET_ALL,
        "honest-100.jpg",
        jpeg_image(2048, 100, 100),
        "image/jpeg",
        100,
        100,
        None,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{honest}");
    assert_eq!(honest["width"], 100);
    assert_eq!(honest["height"], 100);
    assert_eq!(count_rows(&env, "asset").await, 2);
    env.cleanup().await;
}

#[tokio::test]
async fn asset_d05_exif_orientation_matches_browser_display_dimensions() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();

    // Orientation=6：SOF 原始 1240×800，浏览器显示 800×1240，按显示尺寸上报应通过并入库交换后的宽高。
    let (status, rotated) = upload_asset_with_operator(
        &env,
        ASSET_OPERATOR,
        ASSET_ALL,
        "exif-o6.jpg",
        jpeg_image_with_exif(2048, 1240, 800, 6),
        "image/jpeg",
        800,
        1240,
        None,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rotated}");
    assert_eq!(rotated["width"], 800);
    assert_eq!(rotated["height"], 1240);
    let stored: (i32, i32) = sqlx::query_as("SELECT width, height FROM asset WHERE id = $1")
        .bind(rotated["id"].as_i64().unwrap())
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(stored, (800, 1240));

    // 同一张图仍按 SOF 原始尺寸 1240×800 上报必须拒绝，D2 宽高校验未被削弱。
    let (status, wrong) = upload_asset_with_operator(
        &env,
        ASSET_OPERATOR,
        ASSET_ALL,
        "exif-o6-wrong.jpg",
        jpeg_image_with_exif(2048, 1240, 800, 6),
        "image/jpeg",
        1240,
        800,
        None,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{wrong}");
    assert_eq!(wrong["code"], "ASSET_DIMENSION_MISMATCH");
    assert_eq!(wrong["details"]["actual"]["width"], 800);
    assert_eq!(wrong["details"]["actual"]["height"], 1240);

    // Orientation=1（含无 EXIF 的普通 JPEG）保持原始宽高。
    let (status, normal) = upload_asset_with_operator(
        &env,
        ASSET_OPERATOR,
        ASSET_ALL,
        "exif-o1.jpg",
        jpeg_image_with_exif(2048, 1240, 800, 1),
        "image/jpeg",
        1240,
        800,
        None,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{normal}");
    assert_eq!(normal["width"], 1240);
    assert_eq!(normal["height"], 800);

    let (status, swapped_o1) = upload_asset_with_operator(
        &env,
        ASSET_OPERATOR,
        ASSET_ALL,
        "exif-o1-wrong.jpg",
        jpeg_image_with_exif(2048, 1240, 800, 1),
        "image/jpeg",
        800,
        1240,
        None,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{swapped_o1}");
    assert_eq!(swapped_o1["code"], "ASSET_DIMENSION_MISMATCH");
    assert_eq!(swapped_o1["details"]["actual"]["width"], 1240);
    assert_eq!(swapped_o1["details"]["actual"]["height"], 800);

    // 带 EXIF 的伪造宽高（实际 100×100 伪报 1200×1200）仍拒绝且不落库。
    let (status, forged) = upload_asset_with_operator(
        &env,
        ASSET_OPERATOR,
        ASSET_ALL,
        "exif-forged.jpg",
        jpeg_image_with_exif(2048, 100, 100, 6),
        "image/jpeg",
        1200,
        1200,
        None,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{forged}");
    assert_eq!(forged["code"], "ASSET_DIMENSION_MISMATCH");
    assert_eq!(forged["details"]["actual"]["width"], 100);
    assert_eq!(forged["details"]["actual"]["height"], 100);

    assert_eq!(count_rows(&env, "asset").await, 2);
    env.cleanup().await;
}

#[tokio::test]
async fn asset_e_13_small_image_allowed_with_size_hint() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, body) = upload_asset_with_operator(
        &env,
        ASSET_OPERATOR,
        ASSET_ALL,
        "small.png",
        png_image(1024, 400, 400),
        "image/png",
        400,
        400,
        None,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["width"], 400);
    assert_eq!(body["height"], 400);
    assert!(body["size_warning"].as_str().unwrap().contains("600px"));
    let asset_id = body["id"].as_i64().unwrap();
    let (_, detail) = asset_read(&env, &format!("/admin/assets/{asset_id}")).await;
    assert_eq!(detail["size_warning"], body["size_warning"]);
    env.cleanup().await;
}

#[tokio::test]
async fn asset_e_14_picker_limit_marks_remaining_unselectable() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let first = upload_asset_ok(
        &env,
        "pick-1.jpg",
        jpeg_image(1024, 1000, 1000),
        "image/jpeg",
        1000,
        1000,
        None,
    )
    .await;
    let second = upload_asset_ok(
        &env,
        "pick-2.jpg",
        jpeg_image(1024, 1000, 1000),
        "image/jpeg",
        1000,
        1000,
        None,
    )
    .await;
    let uri = format!("/admin/assets/picker?mode=multiple&limit=1&selected_ids={first}");
    let (status, picker) = asset_read(&env, &uri).await;
    assert_eq!(status, StatusCode::OK, "{picker}");
    assert_eq!(picker["limit"], 1);
    assert_eq!(picker["selected_count"], 1);
    assert_eq!(picker["limit_reached"], true);
    let second_item = picker["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == second)
        .unwrap();
    assert_eq!(second_item["selected"], false);
    assert_eq!(second_item["selectable"], false);
    assert_eq!(second_item["unselectable_reason"], "已达上限");
    let first_item = picker["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == first)
        .unwrap();
    assert_eq!(first_item["selected"], true);
    assert_eq!(first_item["selectable"], true);

    let over = format!("/admin/assets/picker?mode=multiple&limit=1&selected_ids={first},{second}");
    let (status, body) = asset_read(&env, &over).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "SELECTION_LIMIT");
    env.cleanup().await;
}

#[tokio::test]
async fn asset_e_15_unregister_refs_decrement_then_asset_deletable() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let asset_id = upload_asset_ok(
        &env,
        "two-refs.jpg",
        jpeg_image(1024, 1000, 1000),
        "image/jpeg",
        1000,
        1000,
        None,
    )
    .await;
    let (status, _) = register_asset_reference(
        &env,
        asset_id,
        "product",
        "spu",
        10,
        Some("SPU-10"),
        "main_image",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = register_asset_reference(
        &env,
        asset_id,
        "decoration",
        "page",
        20,
        Some("PAGE-20"),
        "banner",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, detail) = asset_read(&env, &format!("/admin/assets/{asset_id}")).await;
    assert_eq!(detail["ref_count"], 2);

    let (status, unregistered) = asset_internal_request(
        &env,
        Method::DELETE,
        "/internal/assets/references",
        Some(json!({
            "asset_id": asset_id,
            "module": "product",
            "target_type": "spu",
            "target_id": 10,
            "field": "main_image"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{unregistered}");
    assert_eq!(unregistered["removed"], true);
    assert_eq!(unregistered["ref_count"], 1);

    let (status, blocked) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/{asset_id}"),
        ASSET_ALL,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{blocked}");
    assert_eq!(blocked["code"], "ASSET_IN_USE");

    let (status, unregistered) = asset_internal_request(
        &env,
        Method::DELETE,
        "/internal/assets/references",
        Some(json!({
            "asset_id": asset_id,
            "module": "decoration",
            "target_type": "page",
            "target_id": 20,
            "field": "banner"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{unregistered}");
    assert_eq!(unregistered["ref_count"], 0);

    let (status, deleted) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/{asset_id}"),
        ASSET_ALL,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    env.cleanup().await;
}

#[tokio::test]
async fn asset_e_16_replace_url_unsupported_and_original_unchanged() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let asset_id = upload_asset_ok(
        &env,
        "origin.jpg",
        jpeg_image(1024, 1000, 1000),
        "image/jpeg",
        1000,
        1000,
        None,
    )
    .await;
    let (_, before) = asset_read(&env, &format!("/admin/assets/{asset_id}")).await;
    let (status, _) = register_asset_reference(
        &env,
        asset_id,
        "product",
        "spu",
        7,
        Some("SPU-7"),
        "main_image",
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = asset_request(
        &env,
        Method::PATCH,
        &format!("/admin/assets/{asset_id}"),
        ASSET_MANAGE,
        Some(json!({ "url": "https://oss.test.example.com/new.jpg" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "ASSET_REPLACE_UNSUPPORTED");

    let (_, after) = asset_read(&env, &format!("/admin/assets/{asset_id}")).await;
    assert_eq!(after["url"], before["url"]);
    assert_eq!(after["object_key"], before["object_key"]);
    assert_eq!(after["ref_count"], 1);
    assert_eq!(after["references"].as_array().unwrap().len(), 1);
    env.cleanup().await;
}

#[tokio::test]
async fn asset_e_17_fourth_concurrent_upload_rejected_429() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let mut tickets = Vec::new();
    for index in 0..3 {
        let (status, ticket) = asset_request(
            &env,
            Method::POST,
            "/admin/assets/upload-ticket",
            ASSET_UPLOAD,
            Some(json!({
                "filename": format!("concurrent-{index}.jpg"),
                "size_bytes": 1024,
                "mime": "image/jpeg"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{ticket}");
        tickets.push(ticket);
    }
    let (status, body) = asset_request(
        &env,
        Method::POST,
        "/admin/assets/upload-ticket",
        ASSET_UPLOAD,
        Some(json!({
            "filename": "concurrent-4.jpg",
            "size_bytes": 1024,
            "mime": "image/jpeg"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert_eq!(body["code"], "UPLOAD_CONCURRENCY_LIMIT");
    assert_eq!(body["details"]["limit"], 3);

    let pending: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM upload_task WHERE created_by = $1 AND status = 'pending'",
    )
    .bind(ASSET_OPERATOR)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(pending, 3);
    let mut keys: Vec<String> = tickets
        .iter()
        .map(|ticket| ticket["object_key"].as_str().unwrap().to_string())
        .collect();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), 3);

    // 其他账号不受影响。
    let (status, other) = asset_request_as(
        &env,
        301,
        ASSET_UPLOAD,
        Method::POST,
        "/admin/assets/upload-ticket",
        Some(json!({
            "filename": "other.jpg",
            "size_bytes": 1024,
            "mime": "image/jpeg"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{other}");
    env.cleanup().await;
}

#[tokio::test]
async fn asset_e_18_restore_endpoint_disabled_404() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let asset_id = upload_asset_ok(
        &env,
        "restore.jpg",
        jpeg_image(1024, 1000, 1000),
        "image/jpeg",
        1000,
        1000,
        None,
    )
    .await;
    let (status, _) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/{asset_id}"),
        ASSET_ALL,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    set_asset_deleted_at(&env, asset_id, 10).await;

    let (status, body) = asset_request(
        &env,
        Method::POST,
        &format!("/admin/assets/{asset_id}/restore"),
        ASSET_ALL,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "ASSET_RESTORE_DISABLED");
    let status_in_db: String = sqlx::query_scalar("SELECT status FROM asset WHERE id = $1")
        .bind(asset_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(status_in_db, "deleted");
    env.cleanup().await;
}

#[tokio::test]
async fn asset_e_19_purge_requires_super_admin_and_retains_record() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let asset_id = upload_asset_ok(
        &env,
        "purge.jpg",
        jpeg_image(1024, 1000, 1000),
        "image/jpeg",
        1000,
        1000,
        None,
    )
    .await;
    let object_key: String = sqlx::query_scalar("SELECT object_key FROM asset WHERE id = $1")
        .bind(asset_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    let (status, deleted) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/{asset_id}"),
        ASSET_ALL,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    set_asset_deleted_at(&env, asset_id, 31).await;

    let (status, body) = asset_request(
        &env,
        Method::POST,
        &format!("/admin/assets/{asset_id}/purge"),
        ASSET_MANAGE,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "SUPER_ADMIN_REQUIRED");
    let still: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM asset WHERE id = $1")
        .bind(asset_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(still, 1);

    let (status, purged) = asset_request(
        &env,
        Method::POST,
        &format!("/admin/assets/{asset_id}/purge"),
        "asset:manage,super_admin",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{purged}");
    assert_eq!(purged["purged"], true);
    let gone: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM asset WHERE id = $1")
        .bind(asset_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(gone, 0);
    assert!(env.oss.deleted_keys().contains(&object_key));
    env.cleanup().await;
}

#[tokio::test]
async fn asset_group_rename_keeps_assets_and_validates_sort() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let group_id = create_asset_group(&env, "旧分组").await;
    let asset_id = upload_asset_ok(
        &env,
        "a.jpg",
        jpeg_image(1024, 1000, 1000),
        "image/jpeg",
        1000,
        1000,
        Some(group_id),
    )
    .await;
    let (status, updated) = asset_request(
        &env,
        Method::PATCH,
        &format!("/admin/assets/groups/{group_id}"),
        ASSET_MANAGE,
        Some(json!({ "name": "新分组", "sort": 20 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["name"], "新分组");
    assert_eq!(updated["asset_count"], 1);
    let (_, detail) = asset_read(&env, &format!("/admin/assets/{asset_id}")).await;
    assert_eq!(detail["group_id"], group_id);
    assert_eq!(detail["group_name"], "新分组");

    let other_group = create_asset_group(&env, "另一个分组").await;
    let (status, dup) = asset_request(
        &env,
        Method::PATCH,
        &format!("/admin/assets/groups/{other_group}"),
        ASSET_MANAGE,
        Some(json!({ "name": "新分组" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{dup}");
    assert_eq!(dup["code"], "GROUP_NAME_DUPLICATE");

    let (status, not_found) = asset_request(
        &env,
        Method::PATCH,
        "/admin/assets/groups/99999",
        ASSET_MANAGE,
        Some(json!({ "name": "不存在" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{not_found}");
    assert_eq!(not_found["code"], "GROUP_NOT_FOUND");
    env.cleanup().await;
}

#[tokio::test]
async fn asset_oss_not_configured_returns_explicit_error() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    env.oss.set_configured(false);
    let (status, body) = asset_request(
        &env,
        Method::POST,
        "/admin/assets/upload-ticket",
        ASSET_UPLOAD,
        Some(json!({
            "filename": "a.jpg",
            "size_bytes": 1024,
            "mime": "image/jpeg"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["code"], "OSS_NOT_CONFIGURED");
    assert_eq!(count_rows(&env, "upload_task").await, 0);
    assert_eq!(count_rows(&env, "asset").await, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn asset_picker_single_mode_and_selection_order() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let group_id = create_asset_group(&env, "选择器分组").await;
    let mut ids = Vec::new();
    let mut urls = Vec::new();
    for index in 0..3 {
        let (status, body) = upload_asset_with_operator(
            &env,
            ASSET_OPERATOR,
            ASSET_ALL,
            &format!("pick-{index}.jpg"),
            jpeg_image(1024, 1000, 1000),
            "image/jpeg",
            1000,
            1000,
            Some(group_id),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        ids.push(body["id"].as_i64().unwrap());
        urls.push(body["url"].as_str().unwrap().to_string());
    }
    // 按选择顺序返回 asset_id 与原图 URL。
    let uri = format!(
        "/admin/assets/picker?mode=multiple&limit=5&selected_ids={},{},{}",
        ids[2], ids[0], ids[1]
    );
    let (status, picker) = asset_read(&env, &uri).await;
    assert_eq!(status, StatusCode::OK, "{picker}");
    let selected = picker["selected"].as_array().unwrap();
    assert_eq!(selected.len(), 3);
    assert_eq!(selected[0]["asset_id"], ids[2]);
    assert_eq!(selected[0]["url"], urls[2]);
    assert_eq!(selected[1]["asset_id"], ids[0]);
    assert_eq!(selected[2]["asset_id"], ids[1]);

    let (status, single) = asset_read(
        &env,
        &format!("/admin/assets/picker?mode=single&limit=5&group_id={group_id}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{single}");
    assert_eq!(single["mode"], "single");
    assert_eq!(single["limit"], 1);
    assert_eq!(single["total"], 3);

    let (status, ungrouped) = asset_read(&env, "/admin/assets/picker?group_id=ungrouped").await;
    assert_eq!(status, StatusCode::OK, "{ungrouped}");
    assert_eq!(ungrouped["total"], 0);
    env.cleanup().await;
}

#[tokio::test]
async fn asset_reference_idempotent_and_validation() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let asset_id = upload_asset_ok(
        &env,
        "ref.jpg",
        jpeg_image(1024, 1000, 1000),
        "image/jpeg",
        1000,
        1000,
        None,
    )
    .await;
    let (status, first) = register_asset_reference(
        &env,
        asset_id,
        "product",
        "spu",
        1,
        Some("SPU-1"),
        "main_image",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["created"], true);
    assert_eq!(first["ref_count"], 1);
    let (status, second) = register_asset_reference(
        &env,
        asset_id,
        "product",
        "spu",
        1,
        Some("SPU-1"),
        "main_image",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(second["created"], false);
    assert_eq!(second["ref_count"], 1);

    let (status, bad) = register_asset_reference(
        &env,
        asset_id,
        "order",
        "spu",
        1,
        Some("SPU-1"),
        "main_image",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    assert_eq!(bad["code"], "VALIDATION_ERROR");

    let (status, forbidden) = asset_request(
        &env,
        Method::POST,
        "/internal/assets/references",
        ASSET_READ,
        Some(json!({
            "asset_id": asset_id,
            "module": "product",
            "target_type": "spu",
            "target_id": 1,
            "field": "main_image"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{forbidden}");
    assert_eq!(forbidden["code"], "UNAUTHORIZED");

    let (status, deleted) = asset_internal_request(
        &env,
        Method::DELETE,
        "/internal/assets/references",
        Some(json!({
            "asset_id": asset_id,
            "module": "product",
            "target_type": "spu",
            "target_id": 1,
            "field": "main_image"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    assert_eq!(deleted["removed"], true);
    assert_eq!(deleted["ref_count"], 0);
    let (status, again) = asset_internal_request(
        &env,
        Method::DELETE,
        "/internal/assets/references",
        Some(json!({
            "asset_id": asset_id,
            "module": "product",
            "target_type": "spu",
            "target_id": 1,
            "field": "main_image"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["removed"], false);
    env.cleanup().await;
}

#[tokio::test]
async fn asset_permissions_read_required_and_soft_delete_group_behavior() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, body) = asset_request(&env, Method::GET, "/admin/assets", "", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = asset_request(&env, Method::GET, "/admin/assets/groups", "", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = asset_read(&env, "/admin/assets").await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let asset_id = upload_asset_ok(
        &env,
        "a.jpg",
        jpeg_image(1024, 1000, 1000),
        "image/jpeg",
        1000,
        1000,
        None,
    )
    .await;
    let (status, bad) = asset_request(
        &env,
        Method::PATCH,
        &format!("/admin/assets/{asset_id}"),
        ASSET_MANAGE,
        Some(json!({ "name": "a".repeat(61) })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    assert_eq!(bad["code"], "VALIDATION_ERROR");

    let (status, bad_move) = asset_request(
        &env,
        Method::POST,
        "/admin/assets/move",
        ASSET_MANAGE,
        Some(json!({ "ids": [asset_id], "group_id": 99999 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{bad_move}");
    assert_eq!(bad_move["code"], "GROUP_NOT_FOUND");
    env.cleanup().await;
}

#[tokio::test]
async fn asset_migration_down_then_up_reversible() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let migrations_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("migrations");
    let down =
        std::fs::read_to_string(migrations_dir.join("20261224150000_create_asset_module.down.sql"))
            .unwrap();
    let up =
        std::fs::read_to_string(migrations_dir.join("20261224150000_create_asset_module.up.sql"))
            .unwrap();
    let mut conn = env.pool.acquire().await.unwrap();
    sqlx::raw_sql(&down).execute(&mut *conn).await.unwrap();
    for table in ["asset", "asset_group", "asset_reference", "upload_task"] {
        let reg: Option<String> =
            sqlx::query_scalar(&format!("SELECT to_regclass('{table}')::text"))
                .fetch_one(&mut *conn)
                .await
                .unwrap();
        assert!(reg.is_none(), "{table} should be dropped");
    }
    sqlx::raw_sql(&up).execute(&mut *conn).await.unwrap();
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT tablename FROM pg_tables WHERE schemaname = current_schema() \
         AND (tablename LIKE 'asset%' OR tablename = 'upload_task') ORDER BY tablename",
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap();
    assert_eq!(
        tables,
        vec![
            "asset".to_string(),
            "asset_group".to_string(),
            "asset_reference".to_string(),
            "upload_task".to_string(),
        ]
    );
    env.cleanup().await;
}
