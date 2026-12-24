mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::{json, Value};

async fn asset_detail(env: &TestEnv, asset_id: i64) -> Value {
    let (status, detail) = asset_read(env, &format!("/admin/assets/{asset_id}")).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    detail
}

async fn create_product_with_main_image(
    env: &TestEnv,
    name: &str,
    spu_code: &str,
    asset_id: i64,
) -> Value {
    let (status, body) = admin_write(
        env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": name,
            "spu_code": spu_code,
            "main_image": { "asset_id": asset_id },
            "spec_groups": [],
            "skus": [{ "code": format!("SKU-{spu_code}"), "price_cents": 1000 }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

#[tokio::test]
async fn asset_n_02_product_main_image_creates_real_reference() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new_with_real_assets().await.unwrap();
    let asset_id = upload_asset_ok(
        &env,
        "main.jpg",
        jpeg_image(200 * 1024, 1240, 1240),
        "image/jpeg",
        1240,
        1240,
        None,
    )
    .await;
    let asset = asset_detail(&env, asset_id).await;
    assert_eq!(asset["ref_count"], 0);
    let url = asset["url"].as_str().unwrap().to_string();

    let product = create_product_with_main_image(&env, "联调商品", "SPU-1042", asset_id).await;
    let product_id = product["id"].as_i64().unwrap();
    assert_eq!(product["main_image_url"], url);
    assert_eq!(product["main_image_asset_id"], asset_id);

    let detail = asset_detail(&env, asset_id).await;
    assert_eq!(detail["ref_count"], 1);
    let refs = detail["references"].as_array().unwrap();
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0]["module"], "product");
    assert_eq!(refs[0]["target_type"], "spu");
    assert_eq!(refs[0]["target_id"], product_id);
    assert_eq!(refs[0]["target_no"], "SPU-1042");
    assert_eq!(refs[0]["field"], "main_image");
    env.cleanup().await;
}

#[tokio::test]
async fn asset_n_03_product_carousel_refs_sync_on_update_and_delete() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new_with_real_assets().await.unwrap();
    let mut ids = Vec::new();
    for index in 0..3 {
        ids.push(
            upload_asset_ok(
                &env,
                &format!("carousel-{index}.jpg"),
                jpeg_image(1500 + index, 1200, 1200),
                "image/jpeg",
                1200,
                1200,
                None,
            )
            .await,
        );
    }
    let images: Vec<Value> = ids.iter().map(|id| json!({ "asset_id": id })).collect();
    let (status, created) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "轮播联调商品",
            "spu_code": "SPU-2001",
            "images": images,
            "spec_groups": [],
            "skus": [{ "code": "SKU-2001", "price_cents": 2000 }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let product_id = created["id"].as_i64().unwrap();
    assert_eq!(created["image_asset_ids"], json!(ids));

    for (index, id) in ids.iter().enumerate() {
        let detail = asset_detail(&env, *id).await;
        assert_eq!(detail["ref_count"], 1, "asset {id}");
        let refs = detail["references"].as_array().unwrap();
        assert_eq!(refs[0]["target_id"], product_id);
        assert_eq!(refs[0]["field"], format!("image_{index}"));
    }

    // 更新为仅保留第 1 张：其余 2 条引用解除，引用数归 0。
    let version = created["version"].as_i64().unwrap();
    let (status, updated) = admin_write(
        &env,
        Method::PATCH,
        &format!("/admin/products/{product_id}"),
        Some(json!({
            "version": version,
            "images": [{ "asset_id": ids[0] }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(asset_detail(&env, ids[0]).await["ref_count"], 1);
    assert_eq!(asset_detail(&env, ids[1]).await["ref_count"], 0);
    assert_eq!(asset_detail(&env, ids[2]).await["ref_count"], 0);
    assert!(asset_detail(&env, ids[1]).await["references"]
        .as_array()
        .unwrap()
        .is_empty());

    // 删除商品：最后一条引用解除，素材可删除。
    let (status, deleted) = admin_write(
        &env,
        Method::DELETE,
        &format!("/admin/products/{product_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    assert_eq!(asset_detail(&env, ids[0]).await["ref_count"], 0);
    let (status, _) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/{}", ids[0]),
        ASSET_ALL,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    env.cleanup().await;
}

#[tokio::test]
async fn asset_category_image_uses_real_asset_table_and_refs() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new_with_real_assets().await.unwrap();
    let first = upload_asset_ok(
        &env,
        "cat-1.png",
        png_image(2048, 600, 600),
        "image/png",
        600,
        600,
        None,
    )
    .await;
    let second = upload_asset_ok(
        &env,
        "cat-2.png",
        png_image(2048, 600, 600),
        "image/png",
        600,
        600,
        None,
    )
    .await;
    let first_url = asset_detail(&env, first).await["url"]
        .as_str()
        .unwrap()
        .to_string();

    let (status, created) = admin_write(
        &env,
        Method::POST,
        "/admin/categories",
        Some(json!({
            "name": "分类联调",
            "image": { "asset_id": first }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let category_id = created["id"].as_i64().unwrap();
    assert_eq!(created["image_asset_id"], first);
    assert_eq!(created["image_url"], first_url);

    let detail = asset_detail(&env, first).await;
    assert_eq!(detail["ref_count"], 1);
    let refs = detail["references"].as_array().unwrap();
    assert_eq!(refs[0]["module"], "category");
    assert_eq!(refs[0]["target_type"], "category");
    assert_eq!(refs[0]["target_id"], category_id);
    assert_eq!(refs[0]["field"], "image");

    // 更换分类图：旧引用解除，新引用建立。
    let (status, updated) = admin_write(
        &env,
        Method::PATCH,
        &format!("/admin/categories/{category_id}"),
        Some(json!({ "image": { "asset_id": second } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(asset_detail(&env, first).await["ref_count"], 0);
    assert_eq!(asset_detail(&env, second).await["ref_count"], 1);

    // 删除分类：引用解除，素材可删除。
    let (status, deleted) = admin_write(
        &env,
        Method::DELETE,
        &format!("/admin/categories/{category_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    assert_eq!(asset_detail(&env, second).await["ref_count"], 0);
    let (status, _) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/{second}"),
        ASSET_ALL,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // 已软删素材不能作为分类图保存。
    let deleted_asset = upload_asset_ok(
        &env,
        "cat-deleted.png",
        png_image(2048, 600, 600),
        "image/png",
        600,
        600,
        None,
    )
    .await;
    let (status, _) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/{deleted_asset}"),
        ASSET_ALL,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/categories",
        Some(json!({
            "name": "已删除素材分类",
            "image": { "asset_id": deleted_asset }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "ASSET_DELETED");
    env.cleanup().await;
}

#[tokio::test]
async fn asset_e_04_product_main_image_reference_blocks_delete_and_releases() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new_with_real_assets().await.unwrap();
    let asset_id = upload_asset_ok(
        &env,
        "in-use-main.jpg",
        jpeg_image(2048, 1000, 1000),
        "image/jpeg",
        1000,
        1000,
        None,
    )
    .await;
    let product = create_product_with_main_image(&env, "引用拦截商品", "SPU-3001", asset_id).await;
    let product_id = product["id"].as_i64().unwrap();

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
    let refs = body["details"]["references"].as_array().unwrap();
    assert_eq!(refs[0]["module"], "product");
    assert_eq!(refs[0]["target_id"], product_id);
    assert_eq!(refs[0]["field"], "main_image");
    assert_eq!(asset_detail(&env, asset_id).await["status"], "active");

    let (status, _) = admin_write(
        &env,
        Method::DELETE,
        &format!("/admin/products/{product_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let detail = asset_detail(&env, asset_id).await;
    assert_eq!(detail["ref_count"], 0);
    let (status, deleted) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/{asset_id}"),
        ASSET_ALL,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    let (_, deleted_list) = asset_read(&env, "/admin/assets?status=deleted").await;
    assert_eq!(deleted_list["items"][0]["id"], asset_id);
    env.cleanup().await;
}

#[tokio::test]
async fn asset_e_09_product_save_with_deleted_asset_409_no_dangling_reference() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new_with_real_assets().await.unwrap();
    let deleted_asset = upload_asset_ok(
        &env,
        "deleted-main.jpg",
        jpeg_image(2048, 1000, 1000),
        "image/jpeg",
        1000,
        1000,
        None,
    )
    .await;
    let (status, _) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/{deleted_asset}"),
        ASSET_ALL,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "已删除素材商品",
            "spu_code": "SPU-4001",
            "main_image": { "asset_id": deleted_asset },
            "spec_groups": [],
            "skus": [{ "code": "SKU-4001", "price_cents": 1000 }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "ASSET_DELETED");
    let product_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM product")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(product_count, 0);
    let ref_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM asset_reference")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(ref_count, 0);

    // 内部引用接口对已删除素材同样返回 409 ASSET_DELETED，不写引用。
    let (status, body) = register_asset_reference(
        &env,
        deleted_asset,
        "product",
        "spu",
        1,
        Some("SPU-1"),
        "main_image",
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "ASSET_DELETED");
    let ref_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM asset_reference")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(ref_count, 0);

    // 批量同步引用时任一素材失效则整体失败，已有效引用保持不变。
    let active_asset = upload_asset_ok(
        &env,
        "active-main.jpg",
        jpeg_image(2048, 1000, 1000),
        "image/jpeg",
        1000,
        1000,
        None,
    )
    .await;
    let product =
        create_product_with_main_image(&env, "同步原子性商品", "SPU-4002", active_asset).await;
    let product_id = product["id"].as_i64().unwrap();
    let err = env
        .asset_service
        .sync_references(
            "product",
            "spu",
            product_id,
            Some("SPU-4002".to_string()),
            &[(active_asset, "main_image".to_string())],
            &[(deleted_asset, "main_image".to_string())],
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, "ASSET_DELETED");
    let detail = asset_detail(&env, active_asset).await;
    assert_eq!(detail["ref_count"], 1);
    let refs = detail["references"].as_array().unwrap();
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0]["asset_id"], active_asset);
    let deleted_refs: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM asset_reference WHERE asset_id = $1")
            .bind(deleted_asset)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(deleted_refs, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn asset_d3_category_commit_failure_rolls_back_references() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new_with_real_assets().await.unwrap();
    let first = upload_asset_ok(
        &env,
        "cat-rollback-1.png",
        png_image(2048, 600, 600),
        "image/png",
        600,
        600,
        None,
    )
    .await;
    let second = upload_asset_ok(
        &env,
        "cat-rollback-2.png",
        png_image(2048, 600, 600),
        "image/png",
        600,
        600,
        None,
    )
    .await;
    let (status, created) = admin_write(
        &env,
        Method::POST,
        "/admin/categories",
        Some(json!({
            "name": "补偿测试分类",
            "image": { "asset_id": first }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let category_id = created["id"].as_i64().unwrap();
    assert_eq!(asset_detail(&env, first).await["ref_count"], 1);

    sqlx::query(
        "CREATE OR REPLACE FUNCTION fail_category_commit() RETURNS trigger AS $$ \
         BEGIN RAISE EXCEPTION 'forced category commit failure'; END; $$ LANGUAGE plpgsql",
    )
    .execute(&env.pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE CONSTRAINT TRIGGER trg_fail_category_commit \
         AFTER UPDATE ON category DEFERRABLE INITIALLY DEFERRED \
         FOR EACH ROW EXECUTE FUNCTION fail_category_commit()",
    )
    .execute(&env.pool)
    .await
    .unwrap();

    // 分类图从 first 改为 second：主事务提交失败，补偿应撤销 second 引用并保留 first 引用。
    let (status, body) = admin_write(
        &env,
        Method::PATCH,
        &format!("/admin/categories/{category_id}"),
        Some(json!({ "image": { "asset_id": second } })),
    )
    .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    assert_eq!(asset_detail(&env, first).await["ref_count"], 1);
    assert_eq!(asset_detail(&env, second).await["ref_count"], 0);
    assert!(asset_detail(&env, second).await["references"]
        .as_array()
        .unwrap()
        .is_empty());
    let image_asset_id: Option<i64> =
        sqlx::query_scalar("SELECT image_asset_id FROM category WHERE id = $1")
            .bind(category_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(image_asset_id, Some(first));
    let category_deleted: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT deleted_at FROM category WHERE id = $1")
            .bind(category_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert!(category_deleted.is_none());

    // 分类软删：UPDATE 触发提交失败，补偿应恢复 first 引用（无悬空引用）。
    let (status, body) = admin_write(
        &env,
        Method::DELETE,
        &format!("/admin/categories/{category_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    assert_eq!(asset_detail(&env, first).await["ref_count"], 1);
    let detail = asset_detail(&env, first).await;
    assert_eq!(detail["references"][0]["module"], "category");
    let deleted_at: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT deleted_at FROM category WHERE id = $1")
            .bind(category_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert!(deleted_at.is_none());
    env.cleanup().await;
}

#[tokio::test]
async fn asset_gateway_resolve_uses_real_asset_metadata() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new_with_real_assets().await.unwrap();
    // 100×100 图片伪报 1200×1200：服务端解码真实宽高后拒绝入库，01 无法引用。
    let (status, forged) = upload_asset_with_operator(
        &env,
        ASSET_OPERATOR,
        ASSET_ALL,
        "forged-main.jpg",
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
    let assets: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM asset")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(assets, 0);

    let small = upload_asset_ok(
        &env,
        "small-product.png",
        png_image(2048, 400, 400),
        "image/png",
        400,
        400,
        None,
    )
    .await;
    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "尺寸不合规商品",
            "spu_code": "SPU-5001",
            "main_image": { "asset_id": small },
            "spec_groups": [],
            "skus": [{ "code": "SKU-5001", "price_cents": 1000 }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "VALIDATION_ERROR");
    assert!(body["message"].as_str().unwrap().contains("800"));

    let valid = upload_asset_ok(
        &env,
        "valid-product.png",
        png_image(2048, 800, 800),
        "image/png",
        800,
        800,
        None,
    )
    .await;
    let product = create_product_with_main_image(&env, "尺寸合规商品", "SPU-5002", valid).await;
    assert_eq!(product["main_image_asset_id"], valid);
    env.cleanup().await;
}
