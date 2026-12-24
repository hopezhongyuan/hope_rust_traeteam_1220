mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::json;

#[tokio::test]
async fn ac_n_01_category_sort_changes_mp_order() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let root = create_category(&env, "女装", None).await;
    let (status, dress) = admin_write(
        &env,
        Method::POST,
        "/admin/categories",
        Some(json!({
            "parent_id": root,
            "name": "连衣裙",
            "sort_no": 10,
            "image": { "url": "https://oss.example.com/a.jpg" }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, knit) = admin_write(
        &env,
        Method::POST,
        "/admin/categories",
        Some(json!({
            "parent_id": root,
            "name": "针织衫",
            "sort_no": 20,
            "image": { "url": "https://oss.example.com/b.jpg" }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let knit_id = knit["id"].as_i64().unwrap();
    assert_eq!(dress["level"], 2);

    let (status, tree) = mp_get(&env, "/mp/categories").await;
    assert_eq!(status, StatusCode::OK);
    let children = tree["items"][0]["children"].as_array().unwrap();
    assert_eq!(children[0]["name"], "连衣裙");
    assert_eq!(children[1]["name"], "针织衫");

    let (status, _) = admin_write(
        &env,
        Method::PATCH,
        &format!("/admin/categories/{knit_id}"),
        Some(json!({ "sort_no": 5 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for _ in 0..2 {
        let (_, tree) = mp_get(&env, "/mp/categories").await;
        let children = tree["items"][0]["children"].as_array().unwrap();
        assert_eq!(children[0]["name"], "针织衫");
        assert_eq!(children[1]["name"], "连衣裙");
    }
    env.cleanup().await;
}

#[tokio::test]
async fn ac_n_02_create_second_level_default_enabled_zero_products() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let root = create_category(&env, "女装", None).await;
    for index in 0..6 {
        create_category(&env, &format!("二级{index}"), Some(root)).await;
    }
    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/categories",
        Some(json!({
            "parent_id": root,
            "name": "外套",
            "image": { "url": "https://oss.example.com/c.jpg" }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], 1);
    assert_eq!(body["product_count"], 0);
    assert_eq!(body["level"], 2);

    let (_, list) = admin_read(&env, "/admin/categories").await;
    let found = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["name"] == "外套")
        .unwrap();
    assert_eq!(found["product_count"], 0);
    assert_eq!(found["status"], 1);

    let (_, tree) = mp_get(&env, "/mp/categories").await;
    let children = tree["items"][0]["children"].as_array().unwrap();
    assert!(children.iter().any(|child| child["name"] == "外套"));
    env.cleanup().await;
}

#[tokio::test]
async fn ac_n_15_move_level1_moves_group_and_keeps_indent_order() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, women) = admin_write(
        &env,
        Method::POST,
        "/admin/categories",
        Some(json!({
            "name": "女装",
            "sort_no": 10,
            "image": { "url": "https://oss.example.com/w.jpg" }
        })),
    )
    .await;
    let women_id = women["id"].as_i64().unwrap();
    let (_, men) = admin_write(
        &env,
        Method::POST,
        "/admin/categories",
        Some(json!({
            "name": "男装",
            "sort_no": 20,
            "image": { "url": "https://oss.example.com/m.jpg" }
        })),
    )
    .await;
    let men_id = men["id"].as_i64().unwrap();
    let mut child_ids = Vec::new();
    for index in 0..6 {
        let (_, child) = admin_write(
            &env,
            Method::POST,
            "/admin/categories",
            Some(json!({
                "parent_id": women_id,
                "name": format!("子类{index}"),
                "sort_no": (index + 1) * 10,
                "image": { "url": "https://oss.example.com/c.jpg" }
            })),
        )
        .await;
        child_ids.push(child["id"].as_i64().unwrap());
    }

    let (status, list) = admin_write(
        &env,
        Method::POST,
        &format!("/admin/categories/{women_id}/move"),
        Some(json!({ "direction": "down" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let items = list["items"].as_array().unwrap();
    let men_pos = items.iter().position(|item| item["id"] == men_id).unwrap();
    let women_pos = items
        .iter()
        .position(|item| item["id"] == women_id)
        .unwrap();
    assert!(men_pos < women_pos);
    let after_children: Vec<i64> = items[women_pos + 1..]
        .iter()
        .take(6)
        .map(|item| item["id"].as_i64().unwrap())
        .collect();
    assert_eq!(after_children, child_ids);
    for child in &items[women_pos + 1..women_pos + 7] {
        assert_eq!(child["parent_id"], women_id);
        assert_eq!(child["level"], 2);
    }
    env.cleanup().await;
}

#[tokio::test]
async fn ac_n_13_delete_empty_category_soft_delete_and_hidden_from_selectors() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let root = create_category(&env, "女装", None).await;
    let shirt = create_category(&env, "衬衫", Some(root)).await;
    let (status, _) = admin_write(
        &env,
        Method::DELETE,
        &format!("/admin/categories/{shirt}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, list) = admin_read(&env, "/admin/categories").await;
    assert!(!list["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == shirt));

    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "测试商品",
            "category_id": shirt
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["field"], "category_id");
    env.cleanup().await;
}

#[tokio::test]
async fn ac_e_04_delete_category_with_18_products_blocked() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let root = create_category(&env, "女装", None).await;
    let dress = create_category(&env, "连衣裙", Some(root)).await;
    for index in 0..18 {
        sqlx::query(
            "INSERT INTO product (name, category_id, created_by, updated_by) VALUES ($1, $2, 100, 100)",
        )
        .bind(format!("连衣裙商品{index}"))
        .bind(dress)
        .execute(&env.pool)
        .await
        .unwrap();
    }
    let (status, body) = admin_write(
        &env,
        Method::DELETE,
        &format!("/admin/categories/{dress}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "CATEGORY_HAS_PRODUCTS");
    assert!(body["message"].as_str().unwrap().contains("18"));
    assert!(body["message"].as_str().unwrap().contains("商品"));
    env.cleanup().await;
}

#[tokio::test]
async fn ac_e_05_delete_level1_with_children_blocked() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let root = create_category(&env, "女装", None).await;
    for index in 0..6 {
        create_category(&env, &format!("子类{index}"), Some(root)).await;
    }
    let (status, body) = admin_write(
        &env,
        Method::DELETE,
        &format!("/admin/categories/{root}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "CATEGORY_HAS_CHILDREN");
    assert!(body["message"].as_str().unwrap().contains("6"));
    assert!(body["message"].as_str().unwrap().contains("二级分类"));
    env.cleanup().await;
}

#[tokio::test]
async fn category_level_and_name_rules() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let root = create_category(&env, "女装", None).await;
    let leaf = create_category(&env, "连衣裙", Some(root)).await;

    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/categories",
        Some(json!({
            "parent_id": leaf,
            "name": "三级",
            "image": { "url": "https://oss.example.com/x.jpg" }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "CATEGORY_LEVEL_LIMIT");

    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/categories",
        Some(json!({
            "parent_id": root,
            "name": "连衣裙",
            "image": { "url": "https://oss.example.com/x.jpg" }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "CATEGORY_NAME_TAKEN");

    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/categories",
        Some(json!({
            "name": "女装",
            "image": { "url": "https://oss.example.com/x.jpg" }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "CATEGORY_NAME_TAKEN");

    let men = create_category(&env, "男装", None).await;
    let (status, _) = admin_write(
        &env,
        Method::POST,
        "/admin/categories",
        Some(json!({
            "parent_id": men,
            "name": "连衣裙",
            "image": { "url": "https://oss.example.com/x.jpg" }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    env.cleanup().await;
}

#[tokio::test]
async fn category_disable_hides_mp_entry_but_keeps_on_sale_product_visible() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let root = create_category(&env, "女装", None).await;
    let leaf = create_category(&env, "针织衫", Some(root)).await;
    let (product_id, _) = create_publishable_product(
        &env,
        "云感圆领针织衫",
        "SPU-20261219-001",
        leaf,
        "SKU-001",
        8900,
    )
    .await;

    let (status, _) = admin_write(
        &env,
        Method::PATCH,
        &format!("/admin/categories/{leaf}"),
        Some(json!({ "status": 0 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, tree) = mp_get(&env, "/mp/categories").await;
    assert_eq!(tree["items"][0]["children"].as_array().unwrap().len(), 0);

    let (status, list) = mp_get(&env, &format!("/mp/products?category_id={leaf}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    let (status, detail) = mp_get(&env, &format!("/mp/products/{product_id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["id"], product_id);
    env.cleanup().await;
}

#[tokio::test]
async fn category_local_image_600_jpg_updates_mp_tree_and_empty_category() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, created) = admin_write(
        &env,
        Method::POST,
        "/admin/categories",
        Some(json!({
            "name": "女装",
            "image": {
                "url": "https://oss.example.com/cat-600.jpg",
                "width": 600,
                "height": 600,
                "size_bytes": 200 * 1024,
                "mime": "image/jpeg"
            }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let root_id = created["id"].as_i64().unwrap();
    let leaf = create_category(&env, "空分类", Some(root_id)).await;

    let (_, tree) = mp_get(&env, "/mp/categories").await;
    assert_eq!(
        tree["items"][0]["image_url"],
        "https://oss.example.com/cat-600.jpg"
    );
    assert_eq!(tree["items"][0]["image_placeholder"], false);

    let (status, updated) = admin_write(
        &env,
        Method::PATCH,
        &format!("/admin/categories/{root_id}"),
        Some(json!({
            "image": {
                "url": "https://oss.example.com/cat-new-600.jpg",
                "width": 600,
                "height": 600,
                "size_bytes": 200 * 1024,
                "mime": "image/jpeg"
            }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    let (_, tree) = mp_get(&env, "/mp/categories").await;
    assert_eq!(
        tree["items"][0]["image_url"],
        "https://oss.example.com/cat-new-600.jpg"
    );

    let (status, empty) = mp_get(&env, &format!("/mp/products?category_id={leaf}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(empty["total"], 0);
    assert_eq!(empty["items"].as_array().unwrap().len(), 0);
    assert_eq!(empty["has_more"], false);
    env.cleanup().await;
}

#[tokio::test]
async fn migration_down_then_up_reversible() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let migrations_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("migrations");
    let down = std::fs::read_to_string(
        migrations_dir.join("20261224093000_create_product_module.down.sql"),
    )
    .unwrap();
    let up =
        std::fs::read_to_string(migrations_dir.join("20261224093000_create_product_module.up.sql"))
            .unwrap();
    let mut conn = env.pool.acquire().await.unwrap();
    sqlx::raw_sql(&down).execute(&mut *conn).await.unwrap();
    let category_reg: Option<String> = sqlx::query_scalar("SELECT to_regclass('category')::text")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert!(category_reg.is_none());
    sqlx::raw_sql(&up).execute(&mut *conn).await.unwrap();
    let category_reg: Option<String> = sqlx::query_scalar("SELECT to_regclass('category')::text")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert!(category_reg.is_some());
    env.cleanup().await;
}

#[tokio::test]
async fn category_image_asset_reference_and_validation() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    env.assets.add_asset(501, "https://cdn.example.com/501.jpg");
    env.assets.add_asset(502, "https://cdn.example.com/502.jpg");

    let (status, created) = admin_write(
        &env,
        Method::POST,
        "/admin/categories",
        Some(json!({
            "name": "女装",
            "image": { "asset_id": 501 }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let category_id = created["id"].as_i64().unwrap();
    assert_eq!(created["image_asset_id"], 501);
    assert_eq!(created["image_url"], "https://cdn.example.com/501.jpg");
    assert_eq!(env.assets.reference_count(501), 1);

    let (status, updated) = admin_write(
        &env,
        Method::PATCH,
        &format!("/admin/categories/{category_id}"),
        Some(json!({ "image": { "asset_id": 502 } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["image_asset_id"], 502);
    assert_eq!(env.assets.reference_count(501), 0);
    assert_eq!(env.assets.reference_count(502), 1);

    // AC-E-17：500×500 与 3MB 分类图被拒绝，且不发起入库。
    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/categories",
        Some(json!({
            "name": "家居",
            "image": {
                "url": "https://cdn.example.com/small.jpg",
                "width": 500,
                "height": 500,
                "size_bytes": 1000,
                "mime": "image/jpeg"
            }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["message"]
        .as_str()
        .unwrap()
        .contains("需 1:1、≥600×600、≤2MB"));

    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/categories",
        Some(json!({
            "name": "数码",
            "image": {
                "url": "https://cdn.example.com/big.jpg",
                "width": 600,
                "height": 600,
                "size_bytes": 3 * 1024 * 1024,
                "mime": "image/jpeg"
            }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["message"]
        .as_str()
        .unwrap()
        .contains("需 1:1、≥600×600、≤2MB"));

    let (_, list) = admin_read(&env, "/admin/categories").await;
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    env.cleanup().await;
}
