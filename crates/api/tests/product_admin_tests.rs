mod common;

use std::sync::Arc;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::json;
use shop_api::{build_router, AppState};
use shop_domain::product::*;
use shop_infra::product::{
    ProductService, SystemClock, TracingOperationLogGateway, UnconnectedAssetGateway,
    UnconnectedInventoryGateway, UnconnectedNotificationGateway,
};

#[tokio::test]
async fn ac_n_03_draft_only_name_saved_admin_visible_mp_hidden() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({ "name": "仅名称草稿" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "draft");
    let id = body["id"].as_i64().unwrap();

    let (_, list) = admin_read(&env, "/admin/products").await;
    assert!(list["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == id));

    let (_, mp_list) = mp_get(&env, "/mp/products").await;
    assert_eq!(mp_list["total"], 0);
    let (status, _) = mp_get(&env, &format!("/mp/products/{id}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    env.cleanup().await;
}

#[tokio::test]
async fn ac_n_17_generate_spu_code_sequence() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, first) = admin_write(
        &env,
        Method::POST,
        "/admin/products/spu-code/generate",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["spu_code"], "SPU-20261219-001");

    let (status, _) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "第一件商品",
            "spu_code": "SPU-20261219-001"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, second) = admin_write(
        &env,
        Method::POST,
        "/admin/products/spu-code/generate",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(second["spu_code"], "SPU-20261219-002");
    env.cleanup().await;
}

#[tokio::test]
async fn ac_n_04_generate_12_sku_codes_and_price_prompts() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, created) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "针织衫",
            "spec_groups": spec_groups_12()
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let product_id = created["id"].as_i64().unwrap();
    assert_eq!(created["sku_count"], 12);
    let skus = created["skus"].as_array().unwrap();
    assert_eq!(skus.len(), 12);
    for sku in skus {
        assert!(sku["code"].is_null());
        assert!(sku["price_cents"].is_null());
        assert!(sku["validation_errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|err| err.as_str().unwrap().contains("价格未填写")));
    }

    let (status, generated) = admin_write(
        &env,
        Method::POST,
        &format!("/admin/products/{product_id}/skus/generate-codes"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{generated}");
    let items = generated["items"].as_array().unwrap();
    assert_eq!(items.len(), 12);
    let mut codes: Vec<String> = items
        .iter()
        .map(|sku| sku["code"].as_str().unwrap().to_string())
        .collect();
    codes.sort();
    let expected: Vec<String> = (1..=12)
        .map(|seq| format!("SKU-20261219-{seq:03}"))
        .collect();
    assert_eq!(codes, expected);
    for sku in items {
        assert!(sku["price_cents"].is_null());
        assert!(sku["validation_errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|err| err.as_str().unwrap().contains("价格未填写")));
    }
    env.cleanup().await;
}

#[tokio::test]
async fn ac_n_05_n_10_price_range_sku_count_and_total_stock() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "针织衫", "女装").await;
    let prices = [8900, 9900, 12900, 8900, 9900, 12900];
    let combos = [
        ["云白", "S"],
        ["云白", "M"],
        ["松针绿", "S"],
        ["松针绿", "M"],
        ["雾灰", "S"],
        ["雾灰", "M"],
    ];
    let skus: Vec<_> = combos
        .iter()
        .enumerate()
        .map(|(index, combo)| {
            json!({
                "code": format!("SKU-{:03}", index + 1),
                "price_cents": prices[index],
                "spec_values": [combo[0], combo[1]]
            })
        })
        .collect();
    let (status, created) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "云感圆领针织衫",
            "spu_code": "SPU-20261219-101",
            "category_id": category,
            "main_image": { "url": "https://oss.example.com/main.jpg" },
            "detail_html": "<p>详情</p>",
            "spec_groups": [
                { "name": "颜色", "values": ["云白", "松针绿", "雾灰"] },
                { "name": "尺码", "values": ["S", "M"] }
            ],
            "skus": skus
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let product_id = created["id"].as_i64().unwrap();
    let stock_values = [12, 8, 0, 21, 2, 0];
    for (index, sku) in created["skus"].as_array().unwrap().iter().enumerate() {
        env.inventory
            .set_stock(sku["id"].as_i64().unwrap(), stock_values[index]);
    }
    let (status, _) = admin_write(
        &env,
        Method::POST,
        &format!("/admin/products/{product_id}/publish"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, detail) = admin_read(&env, &format!("/admin/products/{product_id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["price_min_cents"], 8900);
    assert_eq!(detail["price_max_cents"], 12900);
    assert_eq!(detail["price_display"], "¥89.00–¥129.00");
    assert_eq!(detail["sku_count"], 6);
    assert_eq!(detail["stock_total"], 43);
    assert_eq!(detail["inventory_connected"], true);
    assert_eq!(detail["sold_out"], false);

    let (status, mp_detail) = mp_get(&env, &format!("/mp/products/{product_id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(mp_detail["price_display"], "¥89.00–¥129.00");
    assert_eq!(mp_detail["sku_count"], 6);
    assert_eq!(mp_detail["stock_total"], 43);
    assert_eq!(mp_detail["all_sold_out"], false);
    assert_eq!(mp_detail["purchasable"], true);
    env.cleanup().await;
}

#[tokio::test]
async fn ac_n_06_publish_sets_status_and_published_at() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "针织衫", "女装").await;
    let (product_id, _) = create_publishable_product(
        &env,
        "云感圆领针织衫",
        "SPU-20261219-201",
        category,
        "SKU-201",
        8900,
    )
    .await;
    let (_, detail) = admin_read(&env, &format!("/admin/products/{product_id}")).await;
    assert_eq!(detail["status"], "on_sale");
    assert!(!detail["published_at"].is_null());
    let (status, mp_detail) = mp_get(&env, &format!("/mp/products/{product_id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(mp_detail["id"], product_id);
    env.cleanup().await;
}

#[tokio::test]
async fn ac_n_11_soft_delete_off_sale_product_and_code_occupied() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "针织衫", "女装").await;
    let (product_id, _) = create_publishable_product(
        &env,
        "云感圆领针织衫",
        "SPU-20261219-301",
        category,
        "SKU-301",
        8900,
    )
    .await;
    let (status, _) = admin_write(
        &env,
        Method::POST,
        &format!("/admin/products/{product_id}/off-sale"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = admin_write(
        &env,
        Method::DELETE,
        &format!("/admin/products/{product_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, list) = admin_read(&env, "/admin/products").await;
    assert!(!list["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == product_id));
    let (_, deleted_list) = admin_read(&env, "/admin/products?deleted=true").await;
    let found = deleted_list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == product_id)
        .unwrap();
    assert!(!found["deleted_at"].is_null());

    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "复用编码商品",
            "spu_code": "SPU-20261219-301"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "SPU_CODE_TAKEN");
    assert_eq!(body["field"], "spu_code");
    assert!(body["message"].as_str().unwrap().contains("含已删除商品"));
    env.cleanup().await;
}

#[tokio::test]
async fn ac_n_18_spu_code_readonly_after_publish() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "针织衫", "女装").await;
    let (product_id, _) = create_publishable_product(
        &env,
        "云感圆领针织衫",
        "SPU-20261219-401",
        category,
        "SKU-401",
        8900,
    )
    .await;
    let (_, detail) = admin_read(&env, &format!("/admin/products/{product_id}")).await;
    assert_eq!(detail["spu_code_readonly"], true);
    let version = detail["version"].as_i64().unwrap();

    let (status, body) = admin_write(
        &env,
        Method::PATCH,
        &format!("/admin/products/{product_id}"),
        Some(json!({ "version": version, "spu_code": "SPU-20261219-402" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "SPU_CODE_READONLY");

    let (status, updated) = admin_write(
        &env,
        Method::PATCH,
        &format!("/admin/products/{product_id}"),
        Some(json!({ "version": version, "spu_code": "SPU-20261219-401", "name": "改名针织衫" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["spu_code"], "SPU-20261219-401");
    env.cleanup().await;
}

#[tokio::test]
async fn ac_n_22_other_operator_with_write_permission_updates_and_logs() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, created) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({ "name": "初始商品名" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let product_id = created["id"].as_i64().unwrap();
    let version = created["version"].as_i64().unwrap();

    let (status, updated) = request(
        &env,
        Method::PATCH,
        &format!("/admin/products/{product_id}"),
        Some((200, WRITE)),
        Some(json!({ "version": version, "name": "运营修改后的名称" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["updated_by"], 200);
    assert_eq!(updated["created_by"], OPERATOR);

    let entries = env.operation_log.entries();
    let entry = entries
        .iter()
        .rev()
        .find(|entry| entry.action == "product.update")
        .unwrap();
    assert_eq!(entry.operator_id, 200);
    assert_eq!(entry.before.as_ref().unwrap()["name"], "初始商品名");
    assert_eq!(entry.after.as_ref().unwrap()["name"], "运营修改后的名称");
    env.cleanup().await;
}

#[tokio::test]
async fn ac_n_24_price_upper_bound_and_range_validation() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, created) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "上限价格商品",
            "skus": [{ "code": "SKU-901", "price_cents": 999_999_999 }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    assert_eq!(created["price_display"], "¥9,999,999.99");

    for invalid in [0, -1, 1_000_000_000] {
        let (status, body) = admin_write(
            &env,
            Method::POST,
            "/admin/products",
            Some(json!({
                "name": "非法价格商品",
                "skus": [{ "code": "SKU-902", "price_cents": invalid }]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{invalid}: {body}");
        assert_eq!(body["field"], "price_cents");
    }
    env.cleanup().await;
}

#[tokio::test]
async fn ac_n_25_initial_stock_calls_inventory_and_no_stock_columns() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, created) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "初始库存商品",
            "spec_groups": [{ "name": "款式", "values": ["A", "B"] }],
            "skus": [
                { "code": "SKU-951", "price_cents": 1000, "initial_stock": 12, "spec_values": ["A"] },
                { "code": "SKU-952", "price_cents": 1000, "initial_stock": 8, "spec_values": ["B"] }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let product_id = created["id"].as_i64().unwrap();
    let skus = created["skus"].as_array().unwrap();
    assert_eq!(skus.len(), 2);
    let calls = env.inventory.initial_calls();
    assert_eq!(calls.len(), 2);
    let expected_key = format!("initial:{product_id}");
    let mut qty_by_sku = std::collections::HashMap::new();
    for call in &calls {
        assert_eq!(call.product_id, product_id);
        assert_eq!(call.idempotency_key, expected_key);
        qty_by_sku.insert(call.sku_id, call.qty);
    }
    for sku in skus {
        let sku_id = sku["id"].as_i64().unwrap();
        env.inventory.set_stock(sku_id, qty_by_sku[&sku_id] as i64);
    }
    let (_, detail) = admin_read(&env, &format!("/admin/products/{product_id}")).await;
    let mut available: Vec<i64> = detail["skus"]
        .as_array()
        .unwrap()
        .iter()
        .map(|sku| sku["available_stock"].as_i64().unwrap())
        .collect();
    available.sort();
    assert_eq!(available, vec![8, 12]);

    let columns: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.columns \
         WHERE table_schema = current_schema() AND table_name IN ('product', 'sku') \
           AND column_name IN ('stock', 'stock_total', 'available', 'available_stock')",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(columns, 0);

    // 初始库存仅可填写一次。
    let version = detail["version"].as_i64().unwrap();
    let first_sku_id = skus[0]["id"].as_i64().unwrap();
    let (status, body) = admin_write(
        &env,
        Method::PATCH,
        &format!("/admin/products/{product_id}"),
        Some(json!({
            "version": version,
            "skus": [{ "id": first_sku_id, "initial_stock": 20 }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "INITIAL_STOCK_LOCKED");
    env.cleanup().await;
}

#[tokio::test]
async fn ac_n_26_exclude_member_discount_saved() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, created) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "不参与会员折扣商品",
            "exclude_member_discount": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    assert_eq!(created["exclude_member_discount"], true);
    let product_id = created["id"].as_i64().unwrap();
    let value: bool =
        sqlx::query_scalar("SELECT exclude_member_discount FROM product WHERE id = $1")
            .bind(product_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert!(value);
    env.cleanup().await;
}

#[tokio::test]
async fn ac_n_27_main_image_asset_id_and_reference() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    env.assets.add_asset(701, "https://cdn.example.com/701.jpg");
    env.assets.add_asset(702, "https://cdn.example.com/702.jpg");
    let (status, created) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "素材主图商品",
            "main_image": { "asset_id": 701, "url": "https://evil.example.com/fake.jpg" },
            "images": [{ "asset_id": 702 }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let product_id = created["id"].as_i64().unwrap();
    assert_eq!(created["main_image_asset_id"], 701);
    assert_eq!(created["main_image_url"], "https://cdn.example.com/701.jpg");
    assert_eq!(created["image_asset_ids"], json!([702]));
    assert_eq!(env.assets.reference_count(701), 1);
    assert_eq!(env.assets.reference_count(702), 1);
    let refs = env.assets.references();
    assert!(refs.iter().any(|reference| {
        reference.asset_id == 701
            && reference.module == "product"
            && reference.target_type == "spu"
            && reference.target_id == product_id
            && reference.field == "main_image"
    }));
    env.cleanup().await;
}

#[tokio::test]
async fn ac_e_01_cartesian_over_200_blocked() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let values = ["1", "2", "3", "4", "5", "6"];
    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "超限规格商品",
            "spec_groups": [
                { "name": "颜色", "values": values },
                { "name": "尺码", "values": values },
                { "name": "版型", "values": values }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "SKU_COMBINATION_LIMIT");
    assert_eq!(body["message"], "当前组合 216 个，超过上限 200");
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM product")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn ac_e_02_double_publish_only_one_state_change() {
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
            "name": "可上架商品",
            "spu_code": "SPU-20261219-501",
            "category_id": category,
            "main_image": { "url": "https://oss.example.com/main.jpg" },
            "detail_html": "<p>详情</p>",
            "skus": [{ "code": "SKU-501", "price_cents": 8900 }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let product_id = created["id"].as_i64().unwrap();
    let (status, first) = admin_write(
        &env,
        Method::POST,
        &format!("/admin/products/{product_id}/publish"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let published_at = first["published_at"].clone();
    let version = first["version"].clone();
    let (status, second) = admin_write(
        &env,
        Method::POST,
        &format!("/admin/products/{product_id}/publish"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(second["message"], "商品已上架");
    let (_, detail) = admin_read(&env, &format!("/admin/products/{product_id}")).await;
    assert_eq!(detail["published_at"], published_at);
    assert_eq!(detail["version"], version);
    env.cleanup().await;
}

#[tokio::test]
async fn ac_e_03_version_conflict_does_not_overwrite() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, created) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({ "name": "并发编辑商品" })),
    )
    .await;
    let product_id = created["id"].as_i64().unwrap();
    let version = created["version"].as_i64().unwrap();
    let (status, _) = admin_write(
        &env,
        Method::PATCH,
        &format!("/admin/products/{product_id}"),
        Some(json!({ "version": version, "name": "A 的修改" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = admin_write(
        &env,
        Method::PATCH,
        &format!("/admin/products/{product_id}"),
        Some(json!({ "version": version, "name": "B 的修改" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "VERSION_CONFLICT");
    assert_eq!(body["message"], "内容已被他人更新，请刷新后重试");
    let (_, detail) = admin_read(&env, &format!("/admin/products/{product_id}")).await;
    assert_eq!(detail["name"], "A 的修改");
    env.cleanup().await;
}

#[tokio::test]
async fn ac_e_10_e_19_code_format_validation() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let invalid_spus = vec![
        "中文编码".to_string(),
        "SPU 001".to_string(),
        "A".repeat(33),
    ];
    for invalid_spu in invalid_spus {
        let (status, body) = admin_write(
            &env,
            Method::POST,
            "/admin/products",
            Some(json!({ "name": "编码校验商品", "spu_code": invalid_spu })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{invalid_spu}: {body}");
        assert_eq!(body["field"], "spu_code");
    }
    let invalid_skus = vec![
        "中文编码".to_string(),
        "含 空格".to_string(),
        "1".repeat(33),
    ];
    for invalid_sku in invalid_skus {
        let (status, body) = admin_write(
            &env,
            Method::POST,
            "/admin/products",
            Some(json!({
                "name": "SKU 编码校验商品",
                "skus": [{ "code": invalid_sku, "price_cents": 100 }]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{invalid_sku}: {body}");
        assert_eq!(body["field"], "code");
    }
    env.cleanup().await;
}

#[tokio::test]
async fn ac_e_11_sku_code_occupied_by_soft_deleted_sku() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, first) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "旧商品",
            "skus": [{ "code": "P1001-01", "price_cents": 100 }]
        })),
    )
    .await;
    let first_id = first["id"].as_i64().unwrap();
    let (status, _) = admin_write(
        &env,
        Method::DELETE,
        &format!("/admin/products/{first_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "新商品",
            "skus": [{ "code": "P1001-01", "price_cents": 100 }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "SKU_CODE_TAKEN");
    assert_eq!(body["message"], "编码已被占用（含已删除 SKU）");
    env.cleanup().await;
}

#[tokio::test]
async fn ac_e_16_specs_and_sku_code_readonly_when_on_sale() {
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
            "name": "上架规格只读商品",
            "spu_code": "SPU-20261219-601",
            "category_id": category,
            "main_image": { "url": "https://oss.example.com/main.jpg" },
            "detail_html": "<p>详情</p>",
            "spec_groups": [{ "name": "颜色", "values": ["云白", "黑"] }],
            "skus": [
                { "code": "SKU-601", "price_cents": 1000, "spec_values": ["云白"] },
                { "code": "SKU-602", "price_cents": 2000, "spec_values": ["黑"] }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let product_id = created["id"].as_i64().unwrap();
    let (status, _) = admin_write(
        &env,
        Method::POST,
        &format!("/admin/products/{product_id}/publish"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, detail) = admin_read(&env, &format!("/admin/products/{product_id}")).await;
    assert_eq!(detail["specs_readonly"], true);
    let version = detail["version"].as_i64().unwrap();

    let (status, body) = admin_write(
        &env,
        Method::PATCH,
        &format!("/admin/products/{product_id}"),
        Some(json!({
            "version": version,
            "spec_groups": [{ "name": "颜色", "values": ["云白", "黑", "灰"] }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "SPEC_READONLY");
    assert!(body["message"].as_str().unwrap().contains("下架后可编辑"));

    let sku_id = detail["skus"][0]["id"].as_i64().unwrap();
    let (status, body) = admin_write(
        &env,
        Method::PATCH,
        &format!("/admin/products/{product_id}"),
        Some(json!({
            "version": version,
            "skus": [{ "id": sku_id, "code": "SKU-NEW-1", "price_cents": 1000 }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "SKU_CODE_READONLY");
    env.cleanup().await;
}

#[tokio::test]
async fn ac_e_18_duplicate_spu_code_including_deleted() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, first) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "旧 SPU 商品",
            "spu_code": "SPU-20261219-701"
        })),
    )
    .await;
    let first_id = first["id"].as_i64().unwrap();
    let (status, _) = admin_write(
        &env,
        Method::DELETE,
        &format!("/admin/products/{first_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "新 SPU 商品",
            "spu_code": "SPU-20261219-701"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "SPU_CODE_TAKEN");
    assert_eq!(body["field"], "spu_code");
    assert_eq!(body["message"], "SPU 编码已被占用（含已删除商品）");
    env.cleanup().await;
}

#[tokio::test]
async fn ac_e_08_remove_spec_value_with_stock_blocked_and_soft_deleted_code_occupied() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, created) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "规格移除商品",
            "spec_groups": [
                { "name": "颜色", "values": ["松针绿"] },
                { "name": "尺码", "values": ["S", "XXL"] }
            ],
            "skus": [
                { "code": "SKU-S-01", "price_cents": 1000, "spec_values": ["松针绿", "S"] },
                { "code": "SKU-XXL-01", "price_cents": 2000, "initial_stock": 8, "spec_values": ["松针绿", "XXL"] }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let product_id = created["id"].as_i64().unwrap();
    let skus = created["skus"].as_array().unwrap();
    let xxl = skus
        .iter()
        .find(|sku| {
            sku["spec_values"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == "XXL")
        })
        .unwrap();
    let xxl_id = xxl["id"].as_i64().unwrap();
    let s_id = skus
        .iter()
        .find(|sku| sku["id"].as_i64().unwrap() != xxl_id)
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    env.inventory.set_stock(xxl_id, 8);
    env.inventory.set_stock(s_id, 0);

    let version = created["version"].as_i64().unwrap();
    let new_specs = json!([
        { "name": "颜色", "values": ["松针绿"] },
        { "name": "尺码", "values": ["S"] }
    ]);
    let (status, body) = admin_write(
        &env,
        Method::PATCH,
        &format!("/admin/products/{product_id}"),
        Some(json!({ "version": version, "spec_groups": new_specs })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "SKU_HAS_STOCK");
    assert!(body["message"].as_str().unwrap().contains("8"));
    assert!(body["message"].as_str().unwrap().contains("库存"));
    // 已提交过初始库存的草稿 SKU 移除时仍查询 08。
    assert_eq!(
        env.inventory.available_calls().last().unwrap(),
        &vec![xxl_id]
    );

    env.inventory.set_stock(xxl_id, 0);
    let (status, updated) = admin_write(
        &env,
        Method::PATCH,
        &format!("/admin/products/{product_id}"),
        Some(json!({ "version": version, "spec_groups": new_specs })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["sku_count"], 1);
    assert_eq!(updated["skus"].as_array().unwrap().len(), 1);
    assert_eq!(updated["skus"][0]["code"], "SKU-S-01");
    assert_eq!(updated["price_min_cents"], 1000);

    // 被移除 SKU 软删后编码仍不可复用。
    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "复用已移除 SKU 编码",
            "skus": [{ "code": "SKU-XXL-01", "price_cents": 1000 }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "SKU_CODE_TAKEN");
    env.cleanup().await;
}

#[tokio::test]
async fn product_image_meta_and_carousel_limits() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "小主图商品",
            "main_image": {
                "url": "https://oss.example.com/small.jpg",
                "width": 600,
                "height": 600,
                "size_bytes": 1024,
                "mime": "image/jpeg"
            }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["message"]
        .as_str()
        .unwrap()
        .contains("需 1:1、≥800×800、≤5MB"));

    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "非方形主图商品",
            "main_image": {
                "url": "https://oss.example.com/rect.jpg",
                "width": 1200,
                "height": 800,
                "size_bytes": 1024,
                "mime": "image/jpeg"
            }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["message"]
        .as_str()
        .unwrap()
        .contains("需 1:1、≥800×800、≤5MB"));

    let images: Vec<_> = (0..10)
        .map(|index| json!({ "url": format!("https://oss.example.com/{index}.jpg") }))
        .collect();
    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({ "name": "轮播超限商品", "images": images })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["message"]
        .as_str()
        .unwrap()
        .contains("轮播图最多 9 张"));

    let (status, created) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "合规主图商品",
            "main_image": {
                "url": "https://oss.example.com/main-1200.jpg",
                "width": 1200,
                "height": 1200,
                "size_bytes": 1024 * 1024,
                "mime": "image/jpeg"
            },
            "images": [{ "url": "https://oss.example.com/banner.jpg" }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    assert_eq!(
        created["main_image_url"],
        "https://oss.example.com/main-1200.jpg"
    );
    env.cleanup().await;
}

#[tokio::test]
async fn f01_draft_only_name_then_add_specs_skips_inventory_for_unsubmitted_draft_sku() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, created) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({ "name": "仅名称草稿" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let product_id = created["id"].as_i64().unwrap();
    let version = created["version"].as_i64().unwrap();
    let default_sku_id = created["skus"][0]["id"].as_i64().unwrap();
    assert!(created["skus"][0]["initial_stock"].is_null());
    let calls_before = env.inventory.available_calls().len();

    let (status, updated) = admin_write(
        &env,
        Method::PATCH,
        &format!("/admin/products/{product_id}"),
        Some(json!({
            "version": version,
            "spec_groups": spec_groups_12()
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["sku_count"], 12);
    let active_ids: Vec<i64> = updated["skus"]
        .as_array()
        .unwrap()
        .iter()
        .map(|sku| sku["id"].as_i64().unwrap())
        .collect();
    assert_eq!(active_ids.len(), 12);
    assert!(!active_ids.contains(&default_sku_id));
    let new_calls_all = env.inventory.available_calls();
    let new_calls = &new_calls_all[calls_before..];
    assert!(
        new_calls.iter().all(|ids| !ids.contains(&default_sku_id)),
        "removed unsubmitted draft sku must not query 08: {new_calls:?}"
    );
    let default_sku_deleted: bool =
        sqlx::query_scalar("SELECT deleted_at IS NOT NULL FROM sku WHERE id = $1")
            .bind(default_sku_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert!(default_sku_deleted);

    let (status, generated) = admin_write(
        &env,
        Method::POST,
        &format!("/admin/products/{product_id}/skus/generate-codes"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{generated}");
    let mut codes: Vec<String> = generated["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|sku| sku["code"].as_str().unwrap().to_string())
        .collect();
    codes.sort();
    let expected: Vec<String> = (1..=12)
        .map(|seq| format!("SKU-20261219-{seq:03}"))
        .collect();
    assert_eq!(codes, expected);

    // initial_stock = 0 也未提交过初始库存，移除时同样不查询 08。
    let (status, zero_draft) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "零初始库存草稿",
            "skus": [{ "code": "SKU-ZERO", "price_cents": 100, "initial_stock": 0 }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{zero_draft}");
    let zero_id = zero_draft["id"].as_i64().unwrap();
    let zero_sku_id = zero_draft["skus"][0]["id"].as_i64().unwrap();
    let zero_calls_before = env.inventory.available_calls().len();
    let (status, zero_updated) = admin_write(
        &env,
        Method::PATCH,
        &format!("/admin/products/{zero_id}"),
        Some(json!({
            "version": zero_draft["version"],
            "spec_groups": spec_groups_12()
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{zero_updated}");
    let zero_calls_all = env.inventory.available_calls();
    let zero_new_calls = &zero_calls_all[zero_calls_before..];
    assert!(
        zero_new_calls.iter().all(|ids| !ids.contains(&zero_sku_id)),
        "zero initial_stock draft sku must not query 08: {zero_new_calls:?}"
    );
    env.cleanup().await;
}

#[tokio::test]
async fn f01_unconnected_inventory_allows_unsubmitted_draft_specs_but_checks_initialized_sku() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let service = Arc::new(ProductService::new(
        env.pool.clone(),
        Arc::new(UnconnectedInventoryGateway),
        Arc::new(UnconnectedAssetGateway),
        Arc::new(UnconnectedNotificationGateway),
        Arc::new(TracingOperationLogGateway),
        Arc::new(SystemClock),
    ));
    let router = build_router(AppState::new(service));

    let (status, created) = request_on(
        &env,
        &router,
        Method::POST,
        "/admin/products",
        Some((OPERATOR, WRITE)),
        Some(json!({ "name": "仅名称草稿" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let product_id = created["id"].as_i64().unwrap();
    let version = created["version"].as_i64().unwrap();

    // 08 未联通时，未提交过初始库存的默认草稿 SKU 移除不调用 08，流程可继续（F-01）。
    let (status, updated) = request_on(
        &env,
        &router,
        Method::PATCH,
        &format!("/admin/products/{product_id}"),
        Some((OPERATOR, WRITE)),
        Some(json!({ "version": version, "spec_groups": spec_groups_12() })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["sku_count"], 12);
    let (status, generated) = request_on(
        &env,
        &router,
        Method::POST,
        &format!("/admin/products/{product_id}/skus/generate-codes"),
        Some((OPERATOR, WRITE)),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{generated}");
    assert_eq!(generated["items"].as_array().unwrap().len(), 12);

    // 已有初始入库（initial_stock > 0）的草稿 SKU 移除仍按现规则查询 08，未联通返回 503。
    let legacy_id: i64 = sqlx::query_scalar(
        "INSERT INTO product (name, created_by, updated_by) VALUES ('已有初始入库草稿', 100, 100) RETURNING id",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sku (product_id, initial_stock, spec_text, created_by, updated_by) \
         VALUES ($1, 8, '默认', 100, 100)",
    )
    .bind(legacy_id)
    .execute(&env.pool)
    .await
    .unwrap();
    let (status, body) = request_on(
        &env,
        &router,
        Method::PATCH,
        &format!("/admin/products/{legacy_id}"),
        Some((OPERATOR, WRITE)),
        Some(json!({ "version": 0, "spec_groups": spec_groups_12() })),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["code"], "INVENTORY_NOT_CONNECTED");

    // 非草稿 SKU 可能已有 08 流水，移除仍按现规则查询 08，未联通返回 503。
    let off_sale_id: i64 = sqlx::query_scalar(
        "INSERT INTO product (name, status, created_by, updated_by) \
         VALUES ('已下架商品', 'off_sale', 100, 100) RETURNING id",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sku (product_id, spec_text, created_by, updated_by) \
         VALUES ($1, '默认', 100, 100)",
    )
    .bind(off_sale_id)
    .execute(&env.pool)
    .await
    .unwrap();
    let (status, body) = request_on(
        &env,
        &router,
        Method::PATCH,
        &format!("/admin/products/{off_sale_id}"),
        Some((OPERATOR, WRITE)),
        Some(json!({ "version": 0, "spec_groups": spec_groups_12() })),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["code"], "INVENTORY_NOT_CONNECTED");
    env.cleanup().await;
}

#[tokio::test]
async fn ac_e_24_readonly_operator_gets_403_and_no_data_change() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, created) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({ "name": "只读权限测试商品" })),
    )
    .await;
    let product_id = created["id"].as_i64().unwrap();
    let version = created["version"].as_i64().unwrap();

    let (status, body) = request(
        &env,
        Method::PATCH,
        &format!("/admin/products/{product_id}"),
        Some((300, "")),
        Some(json!({ "version": version, "name": "不应生效" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "FORBIDDEN");

    let (status, body) = request(
        &env,
        Method::POST,
        &format!("/admin/products/{product_id}/schedule"),
        Some((300, "")),
        Some(json!({
            "action": "on_sale",
            "scheduled_at": "2026-12-20T00:00:00Z"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "FORBIDDEN");

    let (_, detail) = admin_read(&env, &format!("/admin/products/{product_id}")).await;
    assert_eq!(detail["name"], "只读权限测试商品");
    assert!(detail["scheduled_action"].is_null());
    env.cleanup().await;
}

#[tokio::test]
async fn ac_e_25_unsaved_initial_stock_does_not_call_inventory() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, created) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({ "name": "未填初始库存草稿" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let product_id = created["id"].as_i64().unwrap();
    let version = created["version"].as_i64().unwrap();
    let (status, _) = admin_write(
        &env,
        Method::PATCH,
        &format!("/admin/products/{product_id}"),
        Some(json!({ "version": version, "name": "取消初始库存" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(env.inventory.initial_calls().is_empty());
    env.cleanup().await;
}

#[tokio::test]
async fn external_stubs_are_explicitly_unconnected_and_do_not_fake_success() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let service = ProductService::new(
        env.pool.clone(),
        Arc::new(UnconnectedInventoryGateway),
        Arc::new(UnconnectedAssetGateway),
        Arc::new(UnconnectedNotificationGateway),
        Arc::new(TracingOperationLogGateway),
        Arc::new(SystemClock),
    );
    let err = service
        .create_product(
            OPERATOR,
            ProductCreateRequest {
                name: "桩测试商品".to_string(),
                spu_code: None,
                category_id: None,
                main_image: None,
                images: vec![],
                detail_html: None,
                exclude_member_discount: None,
                purchase_limit: None,
                spec_groups: vec![],
                skus: vec![SkuInput {
                    id: None,
                    code: Some("SKU-STUB".to_string()),
                    price_cents: Some(100),
                    initial_stock: Some(12),
                    spec_values: None,
                }],
            },
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, "INVENTORY_NOT_CONNECTED");
    assert_eq!(err.kind, ErrorKind::ServiceUnavailable);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM product")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);

    let err = service
        .create_product(
            OPERATOR,
            ProductCreateRequest {
                name: "素材桩测试".to_string(),
                spu_code: None,
                category_id: None,
                main_image: Some(ImageInput {
                    asset_id: Some(123),
                    url: None,
                    width: None,
                    height: None,
                    size_bytes: None,
                    mime: None,
                }),
                images: vec![],
                detail_html: None,
                exclude_member_discount: None,
                purchase_limit: None,
                spec_groups: vec![],
                skus: vec![],
            },
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, "ASSET_SERVICE_NOT_CONNECTED");
    assert_eq!(err.kind, ErrorKind::ServiceUnavailable);
    env.cleanup().await;
}

// ---------------- UX8 契约三：商品查询扩展 ----------------

static UX8_PRODUCT_SEQ: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(1);

type Ux8SkuSpec<'a> = (&'a str, bool, Option<(i32, i32)>);

/// (spec_text, sku_deleted, Option<(on_hand, locked)>)
#[allow(clippy::too_many_arguments)]
async fn ux8_seed_product(
    env: &TestEnv,
    name: &str,
    category_id: Option<i64>,
    status: &str,
    sku_specs: &[Ux8SkuSpec<'_>],
    sku_count_col: i32,
    deleted: bool,
    updated_at: chrono::DateTime<chrono::Utc>,
) -> (i64, Vec<i64>) {
    let seq = UX8_PRODUCT_SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let spu = format!("SPU-UX8-{}-{seq}", std::process::id());
    let deleted_at = if deleted {
        Some(chrono::Utc::now())
    } else {
        None
    };
    let pid: i64 = sqlx::query_scalar(
        "INSERT INTO product (spu_code, name, category_id, status, price_min_cents, price_max_cents, \
         sku_count, created_by, updated_by, created_at, updated_at, deleted_at) \
         VALUES ($1, $2, $3, $4, 1000, 1000, $5, 1, 1, $6, $6, $7) RETURNING id",
    )
    .bind(&spu)
    .bind(name)
    .bind(category_id)
    .bind(status)
    .bind(sku_count_col)
    .bind(updated_at)
    .bind(deleted_at)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let mut sku_ids = Vec::new();
    for (idx, (spec_text, sku_deleted, balance)) in sku_specs.iter().enumerate() {
        let code = format!("UX8-SKU-{pid}-{idx}");
        let sku_deleted_at = if *sku_deleted {
            Some(chrono::Utc::now())
        } else {
            None
        };
        let sku_id: i64 = sqlx::query_scalar(
            "INSERT INTO sku (product_id, code, price_cents, spec_text, created_by, updated_by, \
             deleted_at) VALUES ($1, $2, 1000, $3, 1, 1, $4) RETURNING id",
        )
        .bind(pid)
        .bind(&code)
        .bind(spec_text)
        .bind(sku_deleted_at)
        .fetch_one(&env.pool)
        .await
        .unwrap();
        if let Some((on_hand, locked)) = balance {
            sqlx::query(
                "INSERT INTO inventory_balance (sku_id, on_hand, locked, version) \
                 VALUES ($1, $2, $3, 0)",
            )
            .bind(sku_id)
            .bind(on_hand)
            .bind(locked)
            .execute(&env.pool)
            .await
            .unwrap();
        }
        sku_ids.push(sku_id);
    }
    (pid, sku_ids)
}

fn ux8_item_ids(body: &serde_json::Value) -> Vec<i64> {
    body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_i64().unwrap())
        .collect()
}

#[tokio::test]
async fn ux8_admin_products_parent_category_and_spec_summary() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let root_a = create_category(&env, "UX8一级A", None).await;
    let leaf_a1 = create_category(&env, "UX8二级A1", Some(root_a)).await;
    let leaf_a2 = create_category(&env, "UX8二级A2", Some(root_a)).await;
    let root_b = create_category(&env, "UX8一级B", None).await;
    let leaf_b1 = create_category(&env, "UX8二级B1", Some(root_b)).await;
    let now = chrono::Utc::now();

    let (p_a1, _) = ux8_seed_product(
        &env,
        "UX8父类-A1",
        Some(leaf_a1),
        "on_sale",
        &[("S", false, None), ("M", false, None), ("L", false, None)],
        3,
        false,
        now - chrono::Duration::seconds(10),
    )
    .await;
    let (p_a2, _) = ux8_seed_product(
        &env,
        "UX8父类-A2",
        Some(leaf_a2),
        "draft",
        &[("默认", false, None)],
        1,
        false,
        now - chrono::Duration::seconds(20),
    )
    .await;
    let (p_b1, _) = ux8_seed_product(
        &env,
        "UX8父类-B1",
        Some(leaf_b1),
        "on_sale",
        &[("蓝", false, None)],
        1,
        false,
        now - chrono::Duration::seconds(30),
    )
    .await;

    // parent_category_id 命中一级下全部二级（含 draft），不命中其他一级
    let (status, body) = admin_read(
        &env,
        &format!("/admin/products?parent_category_id={root_a}&page_size=50"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ux8_item_ids(&body), vec![p_a1, p_a2], "{body}");
    assert_eq!(body["total"], 2);
    assert_eq!(body["has_more"], false);

    // 分页与排序回归（排序 updated_at DESC, id DESC）
    let (status, page1) = admin_read(
        &env,
        &format!("/admin/products?parent_category_id={root_a}&page=1&page_size=1"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ux8_item_ids(&page1), vec![p_a1]);
    assert_eq!(page1["total"], 2);
    assert_eq!(page1["has_more"], true);
    let (_, page2) = admin_read(
        &env,
        &format!("/admin/products?parent_category_id={root_a}&page=2&page_size=1"),
    )
    .await;
    assert_eq!(ux8_item_ids(&page2), vec![p_a2]);

    // 与 category_id AND：父子匹配命中，非父子组合空集
    let (_, both_hit) = admin_read(
        &env,
        &format!("/admin/products?parent_category_id={root_a}&category_id={leaf_a2}"),
    )
    .await;
    assert_eq!(ux8_item_ids(&both_hit), vec![p_a2]);
    let (_, both_miss) = admin_read(
        &env,
        &format!("/admin/products?parent_category_id={root_a}&category_id={leaf_b1}"),
    )
    .await;
    assert_eq!(both_miss["total"], 0, "{both_miss}");
    assert!(both_miss["items"].as_array().unwrap().is_empty());

    // 非法 parent_category_id：二级、0/负数、不存在、已软删
    for bad in ["0".to_string(), "-5".to_string(), leaf_a1.to_string()] {
        let (status, err) =
            admin_read(&env, &format!("/admin/products?parent_category_id={bad}")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
        assert_eq!(err["code"], "VALIDATION_ERROR");
        assert_eq!(err["field"], "parent_category_id");
        assert_eq!(err["message"], "parent_category_id 需为一级分类");
    }
    for missing in ["99999999".to_string()] {
        let (status, err) = admin_read(
            &env,
            &format!("/admin/products?parent_category_id={missing}"),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
        assert_eq!(err["code"], "VALIDATION_ERROR");
        assert_eq!(err["field"], "parent_category_id");
        assert_eq!(err["message"], "一级分类不存在或已删除");
    }
    let root_deleted = create_category(&env, "UX8待删一级", None).await;
    sqlx::query("UPDATE category SET deleted_at = now() WHERE id = $1")
        .bind(root_deleted)
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, err) = admin_read(
        &env,
        &format!("/admin/products?parent_category_id={root_deleted}"),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert_eq!(err["message"], "一级分类不存在或已删除");
    assert_eq!(err["field"], "parent_category_id");

    // 未登录仍 401
    let (status, unauth) = request(
        &env,
        Method::GET,
        &format!("/admin/products?parent_category_id={root_a}"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{unauth}");

    // spec_summary 5 类规则 + 以实际未删 SKU 为准（忽略 sku_count 冗余与已软删 SKU）+ id ASC 顺序
    let (p_zero, _) = ux8_seed_product(
        &env,
        "UX8无有效SKU",
        Some(leaf_a1),
        "draft",
        &[("已删规格", true, None)],
        99,
        false,
        now - chrono::Duration::seconds(40),
    )
    .await;
    let (p_default_empty, _) = ux8_seed_product(
        &env,
        "UX8空spec",
        Some(leaf_a1),
        "draft",
        &[("  ", false, None)],
        1,
        false,
        now - chrono::Duration::seconds(41),
    )
    .await;
    let (p_one_text, _) = ux8_seed_product(
        &env,
        "UX8单规格文案",
        Some(leaf_a1),
        "draft",
        &[("红 / M", false, None)],
        1,
        false,
        now - chrono::Duration::seconds(42),
    )
    .await;
    // 插入顺序 L, S, M：sku.id ASC 顺序为 L, S, M（含 1 个空 spec 以默认参与且第 4 个被前 3 截断）
    let (p_four, _) = ux8_seed_product(
        &env,
        "UX8四规格",
        Some(leaf_a1),
        "draft",
        &[
            ("L", false, None),
            ("S", false, None),
            ("M", false, None),
            ("XL", false, None),
        ],
        4,
        false,
        now - chrono::Duration::seconds(43),
    )
    .await;
    let long_spec = "超".repeat(80);
    let (p_long, _) = ux8_seed_product(
        &env,
        "UX8截断",
        Some(leaf_a1),
        "draft",
        &[(long_spec.as_str(), false, None)],
        1,
        false,
        now - chrono::Duration::seconds(44),
    )
    .await;

    let (_, list) = admin_read(&env, "/admin/products?page=1&page_size=100").await;
    let summaries: std::collections::HashMap<i64, String> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|it| {
            (
                it["id"].as_i64().unwrap(),
                it["spec_summary"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(summaries[&p_a1], "3 个规格：S / M / L");
    assert_eq!(summaries[&p_a2], "默认规格");
    assert_eq!(summaries[&p_b1], "1 个规格：蓝");
    assert_eq!(summaries[&p_zero], "未配置规格");
    assert_eq!(summaries[&p_default_empty], "默认规格");
    assert_eq!(summaries[&p_one_text], "1 个规格：红 / M");
    // 规则 4 公式：前 3 个以 " / " 连接，n>3 追加 " 等"
    assert_eq!(summaries[&p_four], "4 个规格：L / S / M 等");
    let expected_long: String = format!("1 个规格：{long_spec}")
        .chars()
        .take(59)
        .collect::<String>()
        + "…";
    assert_eq!(summaries[&p_long], expected_long);
    assert_eq!(summaries[&p_long].chars().count(), 60);

    for (pid, expected) in [
        (p_zero, "未配置规格"),
        (p_default_empty, "默认规格"),
        (p_one_text, "1 个规格：红 / M"),
        (p_four, "4 个规格：L / S / M 等"),
        (p_a2, "默认规格"),
    ] {
        let (status, detail) = admin_read(&env, &format!("/admin/products/{pid}")).await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        assert_eq!(detail["spec_summary"], expected, "{detail}");
    }

    // 普通模式排序与 SQL 口径一致：updated_at DESC, id DESC
    let (_, list100) = admin_read(&env, "/admin/products?page=1&page_size=100").await;
    let sql_order: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM product WHERE deleted_at IS NULL ORDER BY updated_at DESC, id DESC",
    )
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(ux8_item_ids(&list100), sql_order);
    env.cleanup().await;
}

#[tokio::test]
async fn ux8_admin_products_only_sellable_matches_exchange_and_validation() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let now = chrono::Utc::now();
    let common_spec: &[Ux8SkuSpec<'_>] = &[("默认", false, Some((5, 2)))];

    // A：on_sale + 可售 3（price_cents 未定价场景单独建）→ 可售
    let (p_a, _) = ux8_seed_product(
        &env,
        "UX8可售A",
        None,
        "on_sale",
        common_spec,
        1,
        false,
        now,
    )
    .await;
    // A0：on_sale + 可售但 SKU price_cents=NULL（未定价也纳入，与兑换口径一致）
    let (p_a0, _) = ux8_seed_product(
        &env,
        "UX8可售未定价",
        None,
        "on_sale",
        common_spec,
        1,
        false,
        now,
    )
    .await;
    sqlx::query("UPDATE sku SET price_cents = NULL WHERE product_id = $1")
        .bind(p_a0)
        .execute(&env.pool)
        .await
        .unwrap();
    // B：on_hand=locked 可售为 0 → 排除
    let (_p_b, _) = ux8_seed_product(
        &env,
        "UX8零可售B",
        None,
        "on_sale",
        &[("默认", false, Some((5, 5)))],
        1,
        false,
        now,
    )
    .await;
    // C：仅有可售库存的 SKU 已软删 → 排除
    let (_p_c, _) = ux8_seed_product(
        &env,
        "UX8软删SKU",
        None,
        "on_sale",
        &[("默认", true, Some((9, 0)))],
        1,
        false,
        now,
    )
    .await;
    // D：无 inventory_balance 行 → 排除
    let (_p_d, _) = ux8_seed_product(
        &env,
        "UX8无余额行",
        None,
        "on_sale",
        &[("默认", false, None)],
        1,
        false,
        now,
    )
    .await;
    // E/F/G：off_sale / draft / 软删商品 → 排除
    let (_p_e, _) = ux8_seed_product(
        &env,
        "UX8下架E",
        None,
        "off_sale",
        common_spec,
        1,
        false,
        now,
    )
    .await;
    let (_p_f, _) =
        ux8_seed_product(&env, "UX8草稿F", None, "draft", common_spec, 1, false, now).await;
    let (_p_g, _) =
        ux8_seed_product(&env, "UX8软删G", None, "on_sale", common_spec, 1, true, now).await;
    // H：两个 SKU，一个无货一个有货 → EXISTS 命中可售
    let (p_h, _) = ux8_seed_product(
        &env,
        "UX8部分可售H",
        None,
        "on_sale",
        &[("S", false, Some((0, 0))), ("M", false, Some((4, 1)))],
        2,
        false,
        now,
    )
    .await;

    let (status, sellable) = admin_read(
        &env,
        "/admin/products?only_sellable=true&page=1&page_size=100",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sellable}");
    let mut got = ux8_item_ids(&sellable);
    got.sort_unstable();
    let mut expected = vec![p_a, p_a0, p_h];
    expected.sort_unstable();
    assert_eq!(got, expected, "{sellable}");

    // 与兑换接口 exchange-goods/products 同口径结果集一致
    let (status, exchange) = request(
        &env,
        Method::GET,
        "/admin/marketing/exchange-goods/products?page=1&page_size=100",
        Some((971, "marketing:read")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{exchange}");
    let mut exchange_ids: Vec<i64> = exchange["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|it| it["product_id"].as_i64().unwrap())
        .collect();
    exchange_ids.sort_unstable();
    assert_eq!(exchange_ids, expected, "exchange={exchange}");

    // only_sellable=false / 省略 等价普通列表（含 off_sale/draft 未删商品）
    let (_, explicit_false) =
        admin_read(&env, "/admin/products?only_sellable=false&page_size=100").await;
    let (_, default_list) = admin_read(&env, "/admin/products?page_size=100").await;
    assert_eq!(ux8_item_ids(&explicit_false), ux8_item_ids(&default_list));

    // status=on_sale 允许组合；off_sale/draft 冲突 400
    let (status, combo_ok) =
        admin_read(&env, "/admin/products?only_sellable=true&status=on_sale").await;
    assert_eq!(status, StatusCode::OK, "{combo_ok}");
    assert_eq!(combo_ok["total"], 3);
    for st in ["off_sale", "draft"] {
        let (status, err) = admin_read(
            &env,
            &format!("/admin/products?only_sellable=true&status={st}"),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
        assert_eq!(err["code"], "VALIDATION_ERROR");
        assert_eq!(err["field"], "status");
        assert_eq!(
            err["message"],
            "only_sellable=true 时 status 只能为 on_sale 或省略"
        );
    }
    for bad_bool in ["yes", "1", "TRUE", ""] {
        let (status, err) =
            admin_read(&env, &format!("/admin/products?only_sellable={bad_bool}")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "bad={bad_bool}: {err}");
        assert_eq!(err["code"], "VALIDATION_ERROR");
        assert_eq!(err["field"], "only_sellable");
        assert_eq!(err["message"], "only_sellable 只能为 true 或 false");
    }
    env.cleanup().await;
}

#[tokio::test]
async fn ux8_admin_products_ids_batch_mode_order_dedup_and_limit() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let cat = create_leaf_category(&env, "UX8批量二级", "UX8批量一级").await;
    let now = chrono::Utc::now();
    let (p1, _) = ux8_seed_product(
        &env,
        "UX8批量1-在售",
        Some(cat),
        "on_sale",
        &[("S", false, None)],
        1,
        false,
        now - chrono::Duration::seconds(1),
    )
    .await;
    let (p2, _) = ux8_seed_product(
        &env,
        "UX8批量2-下架",
        Some(cat),
        "off_sale",
        &[("默认", false, None)],
        1,
        false,
        now - chrono::Duration::seconds(100),
    )
    .await;
    let (p3, _) = ux8_seed_product(
        &env,
        "UX8批量3-草稿",
        Some(cat),
        "draft",
        &[],
        0,
        false,
        now - chrono::Duration::seconds(50),
    )
    .await;
    let (p4_deleted, _) = ux8_seed_product(
        &env,
        "UX8批量4-已软删",
        Some(cat),
        "on_sale",
        &[("S", false, None)],
        1,
        true,
        now,
    )
    .await;
    let missing_id = 99_999_999i64;

    // 请求 [p3, missing, p1, p2, p4(软删), p3(重复)]，附带全部冲突/非法其他筛选与分页参数 → 全部忽略
    let raw_ids = format!("{p3},{missing_id},%20{p1}%20,{p2},{p4_deleted},{p3},%20,");
    let uri = format!(
        "/admin/products?ids={raw_ids}&keyword=zzz_no_match_xyz&name=abc&spu_code=NOPE\
         &category_id=99999998&parent_category_id=99999999&status=invalid_status&only_sellable=not_bool\
         &deleted=true&page=0&page_size=999"
    );
    let (status, body) = admin_read(&env, &uri).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ux8_item_ids(&body), vec![p3, p1, p2], "{body}");
    assert_eq!(body["total"], 3);
    assert_eq!(body["page"], 1);
    assert_eq!(body["page_size"], 3);
    assert_eq!(body["has_more"], false);
    let specs: Vec<&str> = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|it| it["spec_summary"].as_str().unwrap())
        .collect();
    assert_eq!(specs, vec!["未配置规格", "1 个规格：S", "默认规格"]);

    // ids 模式 updated_from/updated_to 未来过滤也被忽略
    let (_, future_ignored) = admin_read(
        &env,
        &format!("/admin/products?ids={p1}&updated_from=2999-01-01T00:00:00%2B08:00"),
    )
    .await;
    assert_eq!(ux8_item_ids(&future_ignored), vec![p1]);

    // 全部缺失或软删 → 200 空 items，分页字段按 items.length
    let (status, all_missing) = admin_read(
        &env,
        &format!("/admin/products?ids={p4_deleted},{missing_id}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{all_missing}");
    assert_eq!(all_missing["items"].as_array().unwrap().len(), 0);
    assert_eq!(all_missing["total"], 0);
    assert_eq!(all_missing["page"], 1);
    assert_eq!(all_missing["page_size"], 0);
    assert_eq!(all_missing["has_more"], false);

    // 上限按去重后 50 计算：重复 1 共 80 次仍 200；50 个不同 ID（含缺失）200；51 个不同 ID 400
    let dup_many = std::iter::repeat_n(p1.to_string(), 80)
        .collect::<Vec<_>>()
        .join(",");
    let (status, dup_body) = admin_read(&env, &format!("/admin/products?ids={dup_many}")).await;
    assert_eq!(status, StatusCode::OK, "{dup_body}");
    assert_eq!(ux8_item_ids(&dup_body), vec![p1]);

    let fifty: Vec<String> = (1..=50).map(|n| n.to_string()).collect();
    let (status, fifty_body) =
        admin_read(&env, &format!("/admin/products?ids={}", fifty.join(","))).await;
    assert_eq!(status, StatusCode::OK, "{fifty_body}");

    let fifty_one: Vec<String> = (1..=51).map(|n| n.to_string()).collect();
    let (status, err) = admin_read(
        &env,
        &format!("/admin/products?ids={}", fifty_one.join(",")),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert_eq!(err["code"], "VALIDATION_ERROR");
    assert_eq!(err["field"], "ids");
    assert_eq!(err["message"], "ids 需为逗号分隔的正整数，最多 50 个");

    for bad_ids in [
        "0",
        "-1",
        "abc",
        "1.5",
        "1,abc",
        "1,-2",
        "99999999999999999999999999",
    ] {
        let (status, err) = admin_read(&env, &format!("/admin/products?ids={bad_ids}")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "ids={bad_ids}: {err}");
        assert_eq!(err["code"], "VALIDATION_ERROR");
        assert_eq!(err["field"], "ids");
        assert_eq!(err["message"], "ids 需为逗号分隔的正整数，最多 50 个");
    }
    env.cleanup().await;
}
