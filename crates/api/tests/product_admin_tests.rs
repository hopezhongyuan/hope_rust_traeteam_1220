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
