mod common;

use axum::http::{Method, StatusCode};
use chrono::Duration;
use common::*;
use serde_json::json;

async fn insert_published_product(
    env: &TestEnv,
    name: &str,
    category_id: i64,
    price_cents: i32,
    published_at: chrono::DateTime<chrono::Utc>,
) -> i64 {
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO product (spu_code, name, category_id, main_image_url, image_urls, detail_html, \
         status, price_min_cents, price_max_cents, sku_count, published_at, created_by, updated_by) \
         VALUES (NULL, $1, $2, 'https://oss.example.com/main.jpg', '[\"https://oss.example.com/b.jpg\"]'::jsonb, \
         '<p>详情</p>', 'on_sale', $3, $3, 1, $4, 100, 100) RETURNING id",
    )
    .bind(name)
    .bind(category_id)
    .bind(price_cents)
    .bind(published_at)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sku (product_id, code, price_cents, spec_text, created_by, updated_by) \
         VALUES ($1, $2, $3, '默认', 100, 100)",
    )
    .bind(id)
    .bind(format!("SKU-{id}"))
    .bind(price_cents)
    .execute(&env.pool)
    .await
    .unwrap();
    id
}

#[tokio::test]
async fn ac_n_09_detail_sku_stock_and_sold_out_flags() {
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
            "name": "库存展示商品",
            "spu_code": "SPU-20261219-801",
            "category_id": category,
            "main_image": { "url": "https://oss.example.com/main.jpg" },
            "detail_html": "<p>详情</p>",
            "spec_groups": [{ "name": "颜色", "values": ["云白", "松针绿"] }],
            "skus": [
                { "code": "SKU-801", "price_cents": 8900, "spec_values": ["云白"] },
                { "code": "SKU-802", "price_cents": 8900, "spec_values": ["松针绿"] }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let product_id = created["id"].as_i64().unwrap();
    let sku_ids: Vec<i64> = created["skus"]
        .as_array()
        .unwrap()
        .iter()
        .map(|sku| sku["id"].as_i64().unwrap())
        .collect();
    env.inventory.set_stock(sku_ids[0], 12);
    env.inventory.set_stock(sku_ids[1], 0);
    let (status, _) = admin_write(
        &env,
        Method::POST,
        &format!("/admin/products/{product_id}/publish"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, detail) = mp_get(&env, &format!("/mp/products/{product_id}")).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["stock_total"], 12);
    assert_eq!(detail["all_sold_out"], false);
    assert_eq!(detail["purchasable"], true);
    let skus = detail["skus"].as_array().unwrap();
    let a = skus.iter().find(|sku| sku["id"] == sku_ids[0]).unwrap();
    let b = skus.iter().find(|sku| sku["id"] == sku_ids[1]).unwrap();
    assert_eq!(a["available_stock"], 12);
    assert_eq!(a["sellable"], true);
    assert_eq!(a["sold_out"], false);
    assert_eq!(b["available_stock"], 0);
    assert_eq!(b["sellable"], false);
    assert_eq!(b["sold_out"], true);
    let values = detail["spec_groups"][0]["values"].as_array().unwrap();
    assert_eq!(values[0]["value"], "云白");
    assert_eq!(values[0]["sold_out"], false);
    assert_eq!(values[1]["value"], "松针绿");
    assert_eq!(values[1]["sold_out"], true);
    env.cleanup().await;
}

#[tokio::test]
async fn ac_n_12_pagination_20_plus_18_no_duplicates() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "衬衫", "女装").await;
    for index in 0..38 {
        insert_published_product(
            &env,
            &format!("在售商品{index:02}"),
            category,
            1000 + index,
            fixed_now() - Duration::minutes(index as i64),
        )
        .await;
    }
    let (status, page1) = mp_get(&env, &format!("/mp/products?category_id={category}")).await;
    assert_eq!(status, StatusCode::OK, "{page1}");
    assert_eq!(page1["page"], 1);
    assert_eq!(page1["page_size"], 20);
    assert_eq!(page1["total"], 38);
    assert_eq!(page1["has_more"], true);
    let ids1: Vec<i64> = page1["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_i64().unwrap())
        .collect();
    assert_eq!(ids1.len(), 20);

    let (status, page2) =
        mp_get(&env, &format!("/mp/products?category_id={category}&page=2")).await;
    assert_eq!(status, StatusCode::OK, "{page2}");
    assert_eq!(page2["page"], 2);
    assert_eq!(page2["has_more"], false);
    let ids2: Vec<i64> = page2["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_i64().unwrap())
        .collect();
    assert_eq!(ids2.len(), 18);
    let mut all = ids1.clone();
    all.extend(ids2.clone());
    let unique: std::collections::HashSet<i64> = all.iter().copied().collect();
    assert_eq!(unique.len(), 38);
    env.cleanup().await;
}

#[tokio::test]
async fn ac_n_19_n_20_n_21_search_and_sorting() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "针织衫", "女装").await;
    let (product_a, _) = create_publishable_product(
        &env,
        "云感圆领针织衫",
        "SPU-20261219-811",
        category,
        "SKU-811",
        8900,
    )
    .await;
    let (product_b, _) = create_publishable_product(
        &env,
        "云朵针织开衫",
        "SPU-20261219-812",
        category,
        "SKU-812",
        13900,
    )
    .await;
    let (product_c, _) = create_publishable_product(
        &env,
        "针织外套",
        "SPU-20261219-813",
        category,
        "SKU-813",
        16900,
    )
    .await;
    let (status, _) = admin_write(
        &env,
        Method::POST,
        &format!("/admin/products/{product_c}/off-sale"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for (id, minutes) in [(&product_a, 2), (&product_b, 1), (&product_c, 3)] {
        sqlx::query("UPDATE product SET published_at = $2 WHERE id = $1")
            .bind(*id)
            .bind(fixed_now() - Duration::minutes(minutes))
            .execute(&env.pool)
            .await
            .unwrap();
    }

    let (status, result) = mp_get(
        &env,
        &format!("/mp/products?keyword={}", url_encode("针织")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["total"], 2);
    let ids: Vec<i64> = result["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_i64().unwrap())
        .collect();
    assert_eq!(ids, vec![product_b, product_a]);
    assert!(!ids.contains(&product_c));

    // 价格升降序与综合排序。
    let prices = [8900, 13900, 16900, 25900, 39900];
    let mut created_ids = vec![product_a, product_b];
    for (index, price) in prices.iter().enumerate().skip(2) {
        let id = insert_published_product(
            &env,
            &format!("价格商品{index}"),
            category,
            *price,
            fixed_now() - Duration::minutes(10 + index as i64),
        )
        .await;
        created_ids.push(id);
    }
    let (_, asc) = mp_get(
        &env,
        &format!("/mp/products?category_id={category}&sort=price_asc"),
    )
    .await;
    let asc_prices: Vec<i64> = asc["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["price_min_cents"].as_i64().unwrap())
        .collect();
    assert_eq!(asc_prices, vec![8900, 13900, 16900, 25900, 39900]);

    let (_, desc) = mp_get(
        &env,
        &format!("/mp/products?category_id={category}&sort=price_desc"),
    )
    .await;
    let desc_prices: Vec<i64> = desc["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["price_min_cents"].as_i64().unwrap())
        .collect();
    assert_eq!(desc_prices, vec![39900, 25900, 16900, 13900, 8900]);

    let (_, comprehensive) = mp_get(&env, &format!("/mp/products?category_id={category}")).await;
    let (_, sales) = mp_get(
        &env,
        &format!("/mp/products?category_id={category}&sort=sales"),
    )
    .await;
    assert_eq!(sales["sales_pending"], true);
    let comprehensive_ids: Vec<i64> = comprehensive["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_i64().unwrap())
        .collect();
    let sales_ids: Vec<i64> = sales["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_i64().unwrap())
        .collect();
    assert_eq!(comprehensive_ids, sales_ids);
    assert_eq!(comprehensive_ids[0], product_b);
    assert_eq!(comprehensive_ids[1], product_a);
    let _ = created_ids;
    env.cleanup().await;
}

#[tokio::test]
async fn ac_n_08_off_sale_immediately_hidden_from_mp_list_and_detail() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "针织衫", "女装").await;
    let (product_id, _) = create_publishable_product(
        &env,
        "即时下架商品",
        "SPU-20261219-821",
        category,
        "SKU-821",
        8900,
    )
    .await;
    let (_, list) = mp_get(&env, "/mp/products").await;
    assert!(list["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == product_id));

    let (status, _) = admin_write(
        &env,
        Method::POST,
        &format!("/admin/products/{product_id}/off-sale"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, list) = mp_get(&env, "/mp/products").await;
    assert!(!list["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == product_id));
    let (status, body) = mp_get(&env, &format!("/mp/products/{product_id}")).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "PRODUCT_OFF_SALE");
    assert_eq!(body["message"], "商品已下架");
    env.cleanup().await;
}

#[tokio::test]
async fn ac_e_14_all_sku_stock_zero_marks_all_sold_out() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "针织衫", "女装").await;
    let (product_id, _) = create_publishable_product(
        &env,
        "全部售罄商品",
        "SPU-20261219-831",
        category,
        "SKU-831",
        8900,
    )
    .await;
    let (status, detail) = mp_get(&env, &format!("/mp/products/{product_id}")).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["all_sold_out"], true);
    assert_eq!(detail["sold_out"], true);
    assert_eq!(detail["purchasable"], false);
    for sku in detail["skus"].as_array().unwrap() {
        assert_eq!(sku["sold_out"], true);
        assert_eq!(sku["sellable"], false);
    }
    for group in detail["spec_groups"].as_array().unwrap() {
        for value in group["values"].as_array().unwrap() {
            assert_eq!(value["sold_out"], true);
        }
    }
    env.cleanup().await;
}

#[tokio::test]
async fn ac_e_20_e_21_e_22_search_empty_literal_and_off_sale_exclusion() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "衬衫", "女装").await;
    let (literal_percent, _) = create_publishable_product(
        &env,
        "100%纯棉T恤",
        "SPU-20261219-841",
        category,
        "SKU-841",
        8900,
    )
    .await;
    let (_normal, _) = create_publishable_product(
        &env,
        "普通衬衫",
        "SPU-20261219-842",
        category,
        "SKU-842",
        8900,
    )
    .await;
    let (off_sale, _) = create_publishable_product(
        &env,
        "已下架羽绒服",
        "SPU-20261219-843",
        category,
        "SKU-843",
        8900,
    )
    .await;
    let (status, _) = admin_write(
        &env,
        Method::POST,
        &format!("/admin/products/{off_sale}/off-sale"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, empty) = mp_get(
        &env,
        &format!("/mp/products?keyword={}", url_encode("羽绒服")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(empty["total"], 0);
    assert_eq!(empty["items"].as_array().unwrap().len(), 0);
    assert_eq!(empty["has_more"], false);

    let (status, percent) = mp_get(&env, "/mp/products?keyword=%25").await;
    assert_eq!(status, StatusCode::OK, "{percent}");
    assert_eq!(percent["total"], 1);
    assert_eq!(percent["items"][0]["id"], literal_percent);

    let (status, underscore) = mp_get(&env, "/mp/products?keyword=_").await;
    assert_eq!(status, StatusCode::OK, "{underscore}");
    assert_eq!(underscore["total"], 0);
    env.cleanup().await;
}

#[tokio::test]
async fn price_sort_uses_lowest_sellable_sku_price_when_stock_known() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "针织衫", "女装").await;
    let mut product_ids = Vec::new();
    for (name, spu, low, high) in [
        ("商品甲", "SPU-20261219-861", 1000, 5000),
        ("商品乙", "SPU-20261219-862", 2000, 6000),
    ] {
        let (status, created) = admin_write(
            &env,
            Method::POST,
            "/admin/products",
            Some(json!({
                "name": name,
                "spu_code": spu,
                "category_id": category,
                "main_image": { "url": "https://oss.example.com/main.jpg" },
                "detail_html": "<p>详情</p>",
                "spec_groups": [{ "name": "款式", "values": ["基础", "高级"] }],
                "skus": [
                    { "code": format!("{spu}-L"), "price_cents": low, "spec_values": ["基础"] },
                    { "code": format!("{spu}-H"), "price_cents": high, "spec_values": ["高级"] }
                ]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{created}");
        let product_id = created["id"].as_i64().unwrap();
        let skus = created["skus"].as_array().unwrap();
        let low_id = skus.iter().find(|sku| sku["price_cents"] == low).unwrap()["id"]
            .as_i64()
            .unwrap();
        let high_id = skus.iter().find(|sku| sku["price_cents"] == high).unwrap()["id"]
            .as_i64()
            .unwrap();
        if name == "商品甲" {
            env.inventory.set_stock(low_id, 0);
            env.inventory.set_stock(high_id, 5);
        } else {
            env.inventory.set_stock(low_id, 5);
            env.inventory.set_stock(high_id, 5);
        }
        let (status, _) = admin_write(
            &env,
            Method::POST,
            &format!("/admin/products/{product_id}/publish"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        product_ids.push(product_id);
    }
    let (status, asc) = mp_get(
        &env,
        &format!("/mp/products?category_id={category}&sort=price_asc"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{asc}");
    let ids: Vec<i64> = asc["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_i64().unwrap())
        .collect();
    assert_eq!(ids, vec![product_ids[1], product_ids[0]]);
    let (_, desc) = mp_get(
        &env,
        &format!("/mp/products?category_id={category}&sort=price_desc"),
    )
    .await;
    let desc_ids: Vec<i64> = desc["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_i64().unwrap())
        .collect();
    assert_eq!(desc_ids, vec![product_ids[0], product_ids[1]]);
    env.cleanup().await;
}

#[tokio::test]
async fn ac_e_23_sales_sort_pending_does_not_break_pagination() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "衬衫", "女装").await;
    for index in 0..3 {
        insert_published_product(
            &env,
            &format!("销量降级商品{index}"),
            category,
            1000 + index,
            fixed_now() - Duration::minutes(index as i64),
        )
        .await;
    }
    let (status, page1) = mp_get(
        &env,
        &format!("/mp/products?category_id={category}&sort=sales&page_size=2&page=1"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{page1}");
    assert_eq!(page1["sales_pending"], true);
    assert_eq!(page1["items"].as_array().unwrap().len(), 2);
    assert_eq!(page1["has_more"], true);
    let (status, page2) = mp_get(
        &env,
        &format!("/mp/products?category_id={category}&sort=sales&page_size=2&page=2"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{page2}");
    assert_eq!(page2["items"].as_array().unwrap().len(), 1);
    assert_eq!(page2["has_more"], false);
    let mut ids: Vec<i64> = page1["items"]
        .as_array()
        .unwrap()
        .iter()
        .chain(page2["items"].as_array().unwrap().iter())
        .map(|item| item["id"].as_i64().unwrap())
        .collect();
    let len = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), len);
    env.cleanup().await;
}

// ---------- 性能第二批 2-5（D8-A）：price_asc / price_desc 下沉同库 SQL（CTE 分页 + 回表） ----------
// 以下用例使用 new_with_real_inventory()：ProductService 注入 realtime_inventory（realtime_inventory = Some），
// 走单条 SQL 分支，库存唯一源为同库 inventory_balance；上面既有用例走 FakeInventory + Rust 分支，保持不变。

#[allow(clippy::too_many_arguments)]
async fn insert_raw_mp_product(
    env: &TestEnv,
    name: &str,
    category_id: Option<i64>,
    price_min_cents: Option<i32>,
    price_max_cents: Option<i32>,
    published_at: Option<chrono::DateTime<chrono::Utc>>,
    status: &str,
    deleted_at: Option<chrono::DateTime<chrono::Utc>>,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO product (spu_code, name, category_id, main_image_url, image_urls, detail_html, \
         status, price_min_cents, price_max_cents, sku_count, published_at, deleted_at, created_by, updated_by) \
         VALUES (NULL, $1, $2, 'https://oss.example.com/main.jpg', '[]'::jsonb, '<p>详情</p>', \
         $3, $4, $5, 0, $6, $7, 100, 100) RETURNING id",
    )
    .bind(name)
    .bind(category_id)
    .bind(status)
    .bind(price_min_cents)
    .bind(price_max_cents)
    .bind(published_at)
    .bind(deleted_at)
    .fetch_one(&env.pool)
    .await
    .unwrap()
}

async fn insert_raw_mp_sku(
    env: &TestEnv,
    product_id: i64,
    price_cents: Option<i32>,
    sku_deleted_at: Option<chrono::DateTime<chrono::Utc>>,
    balance: Option<(i32, i32)>,
) -> i64 {
    let sku_id: i64 = sqlx::query_scalar(
        "INSERT INTO sku (product_id, code, price_cents, spec_text, deleted_at, created_by, updated_by) \
         VALUES ($1, NULL, $2, '默认', $3, 100, 100) RETURNING id",
    )
    .bind(product_id)
    .bind(price_cents)
    .bind(sku_deleted_at)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    if let Some((on_hand, locked)) = balance {
        sqlx::query("INSERT INTO inventory_balance (sku_id, on_hand, locked) VALUES ($1, $2, $3)")
            .bind(sku_id)
            .bind(on_hand)
            .bind(locked)
            .execute(&env.pool)
            .await
            .unwrap();
    }
    sku_id
}

fn mp_list_ids(body: &serde_json::Value) -> Vec<i64> {
    body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_i64().unwrap())
        .collect()
}

#[tokio::test]
async fn price_sort_sql_sellable_min_nulls_ties_fallback_and_exclusions() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new_with_real_inventory().await.unwrap();
    let category = create_leaf_category(&env, "针织衫", "女装").await;
    let base = fixed_now();
    let t = |minutes: i64| Some(base - Duration::minutes(minutes));

    // A：可售最低价取「有库存 SKU 的最低价」1200（800 无库存、1100 无余额行、700 已软删 SKU 均不算）。
    let product_a = insert_raw_mp_product(
        &env,
        "A-可售最低价",
        Some(category),
        Some(1000),
        Some(5000),
        t(100),
        "on_sale",
        None,
    )
    .await;
    insert_raw_mp_sku(&env, product_a, Some(800), None, Some((0, 0))).await;
    insert_raw_mp_sku(&env, product_a, Some(1200), None, Some((3, 0))).await;
    insert_raw_mp_sku(&env, product_a, Some(1100), None, None).await;
    insert_raw_mp_sku(&env, product_a, Some(700), t(1), Some((9, 0))).await;

    // B：唯一 SKU 被全部锁定（on_hand - locked = 0），无可用库存 → 回退 product.price_min_cents = 1100。
    let product_b = insert_raw_mp_product(
        &env,
        "B-回退最低价",
        Some(category),
        Some(1100),
        Some(1100),
        t(200),
        "on_sale",
        None,
    )
    .await;
    insert_raw_mp_sku(&env, product_b, Some(1100), None, Some((5, 5))).await;

    // C 与 D：同为 1200 且同一发布时间，按 id DESC 排（D 后插入、id 更大，排前）。
    let product_c = insert_raw_mp_product(
        &env,
        "C-同价同时间",
        Some(category),
        Some(1200),
        Some(1200),
        t(50),
        "on_sale",
        None,
    )
    .await;
    insert_raw_mp_sku(&env, product_c, Some(1200), None, Some((2, 0))).await;
    let product_d = insert_raw_mp_product(
        &env,
        "D-同价同时间",
        Some(category),
        Some(1200),
        Some(1200),
        t(50),
        "on_sale",
        None,
    )
    .await;
    insert_raw_mp_sku(&env, product_d, Some(1200), None, Some((1, 0))).await;

    // E：无价 SKU、price_min_cents 为 NULL → 排序键 NULL（NULLS LAST）。
    let product_e = insert_raw_mp_product(
        &env,
        "E-空价",
        Some(category),
        None,
        None,
        t(10),
        "on_sale",
        None,
    )
    .await;
    insert_raw_mp_sku(&env, product_e, None, None, Some((4, 0))).await;

    // F：product.price_min_cents 为 NULL 但存在可售 SKU 999 → COALESCE 取 999。
    let product_f = insert_raw_mp_product(
        &env,
        "F-仅SKU价",
        Some(category),
        None,
        None,
        t(5),
        "on_sale",
        None,
    )
    .await;
    insert_raw_mp_sku(&env, product_f, Some(999), None, Some((2, 0))).await;

    // G / H：已下架、已软删商品不参与排序与计数。
    let product_g = insert_raw_mp_product(
        &env,
        "G-已下架",
        Some(category),
        Some(1),
        Some(1),
        t(1),
        "off_sale",
        None,
    )
    .await;
    insert_raw_mp_sku(&env, product_g, Some(1), None, Some((9, 0))).await;
    let product_h = insert_raw_mp_product(
        &env,
        "H-已删除",
        Some(category),
        Some(1),
        Some(1),
        t(1),
        "on_sale",
        t(1),
    )
    .await;
    insert_raw_mp_sku(&env, product_h, Some(1), None, Some((9, 0))).await;

    // I：可售 500 但 published_at 为 NULL（价格非空，排在价格 NULL 组之前）。
    let product_i = insert_raw_mp_product(
        &env,
        "I-可售无发布时间",
        Some(category),
        Some(500),
        Some(500),
        None,
        "on_sale",
        None,
    )
    .await;
    insert_raw_mp_sku(&env, product_i, Some(500), None, Some((1, 0))).await;

    // J：排序键与 published_at 均为 NULL → 排在 E 之后（published_at DESC NULLS LAST）。
    let product_j = insert_raw_mp_product(
        &env,
        "J-全空",
        Some(category),
        None,
        None,
        None,
        "on_sale",
        None,
    )
    .await;

    let (status, asc) = mp_get(
        &env,
        &format!("/mp/products?category_id={category}&sort=price_asc&page_size=20"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{asc}");
    assert_eq!(asc["total"], 8);
    assert_eq!(asc["has_more"], false);
    assert_eq!(asc["inventory_connected"], true);
    assert_eq!(
        mp_list_ids(&asc),
        vec![product_i, product_f, product_b, product_d, product_c, product_a, product_e, product_j],
        "price_asc 应等价于：COALESCE(可售最低价, price_min) ASC NULLS LAST, published_at DESC NULLS LAST, id DESC"
    );

    let (status, desc) = mp_get(
        &env,
        &format!("/mp/products?category_id={category}&sort=price_desc&page_size=20"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{desc}");
    assert_eq!(desc["total"], 8);
    assert_eq!(desc["inventory_connected"], true);
    assert_eq!(
        mp_list_ids(&desc),
        vec![product_d, product_c, product_a, product_b, product_f, product_i, product_e, product_j],
        "price_desc 应等价于：COALESCE(可售最低价, price_min) DESC NULLS LAST, published_at DESC NULLS LAST, id DESC"
    );

    // 本页回表后库存字段仍按同库实时库存汇总：A 可用 3（仅 1200 SKU）、B 可用 0（全部锁定）、E 可用 4。
    let items = asc["items"].as_array().unwrap();
    let card = |id: i64| items.iter().find(|item| item["id"] == id).unwrap();
    assert_eq!(card(product_a)["stock_total"], 3);
    assert_eq!(card(product_a)["sold_out"], false);
    assert_eq!(card(product_a)["inventory_connected"], true);
    assert_eq!(card(product_b)["stock_total"], 0);
    assert_eq!(card(product_b)["sold_out"], true);
    assert_eq!(card(product_e)["stock_total"], 4);
    env.cleanup().await;
}

#[tokio::test]
async fn price_sort_sql_pagination_has_more_and_offset_beyond() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new_with_real_inventory().await.unwrap();
    let category = create_leaf_category(&env, "衬衫", "女装").await;
    let mut created = Vec::new();
    for (index, price) in [300, 100, 500, 200, 400].into_iter().enumerate() {
        let id = insert_raw_mp_product(
            &env,
            &format!("分页商品{index}"),
            Some(category),
            Some(price),
            Some(price),
            Some(fixed_now() - Duration::minutes(index as i64)),
            "on_sale",
            None,
        )
        .await;
        insert_raw_mp_sku(&env, id, Some(price), None, Some((2, 0))).await;
        created.push(id);
    }
    // 价格升序：100(created[1]) < 200(created[3]) < 300(created[0]) < 400(created[4]) < 500(created[2])
    let asc_expected = vec![created[1], created[3], created[0], created[4], created[2]];

    let mut collected = Vec::new();
    for page in 1..=3 {
        let (status, body) = mp_get(
            &env,
            &format!("/mp/products?category_id={category}&sort=price_asc&page_size=2&page={page}"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["page"], page);
        assert_eq!(body["page_size"], 2);
        assert_eq!(body["total"], 5);
        assert_eq!(body["inventory_connected"], true);
        let ids = mp_list_ids(&body);
        assert_eq!(body["has_more"], page < 3, "page={page} body={body}");
        collected.extend(ids);
    }
    assert_eq!(collected, asc_expected);
    let unique: std::collections::HashSet<i64> = collected.iter().copied().collect();
    assert_eq!(unique.len(), 5);

    // offset 超出（page=4 → offset=6 > total 5）：空页、has_more=false、total 不变、库存仍连通。
    let (status, beyond) = mp_get(
        &env,
        &format!("/mp/products?category_id={category}&sort=price_asc&page_size=2&page=4"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{beyond}");
    assert_eq!(beyond["items"].as_array().unwrap().len(), 0);
    assert_eq!(beyond["total"], 5);
    assert_eq!(beyond["has_more"], false);
    assert_eq!(beyond["page"], 4);
    assert_eq!(beyond["inventory_connected"], true);

    let (status, desc_page1) = mp_get(
        &env,
        &format!("/mp/products?category_id={category}&sort=price_desc&page_size=2&page=1"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{desc_page1}");
    assert_eq!(desc_page1["total"], 5);
    assert_eq!(desc_page1["has_more"], true);
    assert_eq!(mp_list_ids(&desc_page1), vec![created[2], created[4]]);

    // 无匹配：空结果 total=0、has_more=false。
    let (status, empty) = mp_get(
        &env,
        &format!(
            "/mp/products?category_id={category}&keyword={}&sort=price_asc",
            url_encode("不存在")
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{empty}");
    assert_eq!(empty["total"], 0);
    assert_eq!(empty["items"].as_array().unwrap().len(), 0);
    assert_eq!(empty["has_more"], false);
    assert_eq!(empty["inventory_connected"], true);
    env.cleanup().await;
}

async fn seed_raw_sellable_product(
    env: &TestEnv,
    name: &str,
    category_id: i64,
    price_cents: i32,
) -> i64 {
    let id = insert_raw_mp_product(
        env,
        name,
        Some(category_id),
        Some(price_cents),
        Some(price_cents),
        Some(fixed_now()),
        "on_sale",
        None,
    )
    .await;
    insert_raw_mp_sku(env, id, Some(price_cents), None, Some((1, 0))).await;
    id
}

#[tokio::test]
async fn price_sort_sql_applies_category_and_keyword_filters() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new_with_real_inventory().await.unwrap();
    let root = create_category(&env, "女装", None).await;
    let cat_a = create_category(&env, "针织衫", Some(root)).await;
    let cat_b = create_category(&env, "衬衫", Some(root)).await;
    let a1 = seed_raw_sellable_product(&env, "针织甲", cat_a, 3000).await;
    let a2 = seed_raw_sellable_product(&env, "针织乙", cat_a, 1000).await;
    let b1 = seed_raw_sellable_product(&env, "针织丙", cat_b, 2000).await;

    let (status, by_cat) = mp_get(
        &env,
        &format!("/mp/products?category_id={cat_a}&sort=price_asc"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{by_cat}");
    assert_eq!(by_cat["total"], 2);
    assert_eq!(mp_list_ids(&by_cat), vec![a2, a1]);

    let (status, by_kw) = mp_get(
        &env,
        &format!(
            "/mp/products?keyword={}&sort=price_desc",
            url_encode("针织")
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{by_kw}");
    assert_eq!(by_kw["total"], 3);
    assert_eq!(mp_list_ids(&by_kw), vec![a1, b1, a2]);

    let (status, both) = mp_get(
        &env,
        &format!(
            "/mp/products?category_id={cat_b}&keyword={}&sort=price_asc",
            url_encode("针织")
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{both}");
    assert_eq!(both["total"], 1);
    assert_eq!(mp_list_ids(&both), vec![b1]);
    env.cleanup().await;
}

// ---------- UX9：小程序商品列表销量排序（sort=sales_desc / sales_asc，近 30 天支付件数） ----------

static UX9_ORDER_SEQ: std::sync::atomic::AtomicI64 =
    std::sync::atomic::AtomicI64::new(9_000_000_000_000_000);

/// 插入一笔合成订单及明细：`(spu_id, sku_id, qty, refunded_qty)`。
/// 单价固定 1000 分；用于验证 paid_at 窗口、状态无关（仅看 paid_at 非空且在窗口内）、不扣退款。
async fn insert_ux9_sales_order(
    env: &TestEnv,
    status: &str,
    paid_at: Option<chrono::DateTime<chrono::Utc>>,
    created_at: chrono::DateTime<chrono::Utc>,
    lines: &[(i64, i64, i32, i32)],
) -> i64 {
    let seq = UX9_ORDER_SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let order_no = format!("HP{seq:016}");
    let idem_key = format!("ux9-sales-{seq}");
    let item_amount: i32 = lines.iter().map(|(_, _, qty, _)| 1000 * qty).sum();
    let refunded_amount: i32 = lines
        .iter()
        .map(|(_, _, _, refunded_qty)| 1000 * refunded_qty)
        .sum();
    let order_id: i64 = sqlx::query_scalar(
        "INSERT INTO orders (order_no, user_id, status, item_amount, pay_amount, refunded_amount, \
         create_idempotency_key, paid_at, created_at, updated_at) \
         VALUES ($1, 900001, $2, $3, $3, $4, $5, $6, $7, $7) RETURNING id",
    )
    .bind(&order_no)
    .bind(status)
    .bind(item_amount)
    .bind(refunded_amount)
    .bind(&idem_key)
    .bind(paid_at)
    .bind(created_at)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    for (spu_id, sku_id, qty, refunded_qty) in lines {
        let line_amount = 1000 * qty;
        let paid_amount = line_amount;
        let refunded = 1000 * refunded_qty;
        sqlx::query(
            "INSERT INTO order_item (order_id, spu_id, sku_id, product_name, unit_price, qty, \
             item_amount, paid_amount, refunded_qty, refunded_amount, created_at) \
             VALUES ($1, $2, $3, '销量测试商品', 1000, $4, $5, $6, $7, $8, $9)",
        )
        .bind(order_id)
        .bind(spu_id)
        .bind(sku_id)
        .bind(qty)
        .bind(line_amount)
        .bind(paid_amount)
        .bind(refunded_qty)
        .bind(refunded)
        .bind(created_at)
        .execute(&env.pool)
        .await
        .unwrap();
    }
    order_id
}

async fn insert_ux9_product(
    env: &TestEnv,
    name: &str,
    category_id: i64,
    price_cents: i32,
    published_at: Option<chrono::DateTime<chrono::Utc>>,
) -> (i64, i64) {
    let id = insert_raw_mp_product(
        env,
        name,
        Some(category_id),
        Some(price_cents),
        Some(price_cents),
        published_at,
        "on_sale",
        None,
    )
    .await;
    let sku_id = insert_raw_mp_sku(env, id, Some(price_cents), None, Some((10, 0))).await;
    (id, sku_id)
}

fn ux9_sales_map(body: &serde_json::Value) -> std::collections::HashMap<i64, i64> {
    body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["id"].as_i64().unwrap(),
                item["sales_30d"].as_i64().expect("sales_30d 必须为整数"),
            )
        })
        .collect()
}

fn assert_ux9_not_pending(body: &serde_json::Value) {
    assert_eq!(
        body["sales_pending"], false,
        "顶层 sales_pending 应为 false: {body}"
    );
    for item in body["items"].as_array().unwrap() {
        assert_eq!(
            item["sales_pending"], false,
            "商品 {} sales_pending 应为 false: {item}",
            item["id"]
        );
    }
}

#[tokio::test]
async fn ux9_sales_window_qty_aggregation_status_and_refund_rules() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "销量口径", "女装").await;
    let now = fixed_now();
    let t = |secs: i64| now - Duration::seconds(secs);
    let day = 86_400;

    let (p_high, sku_high_1) = insert_ux9_product(
        &env,
        "口径-高销量",
        category,
        1000,
        Some(now - Duration::minutes(30)),
    )
    .await;
    let sku_high_2 = insert_raw_mp_sku(&env, p_high, Some(1000), None, Some((10, 0))).await;
    let (p_mid, sku_mid) = insert_ux9_product(
        &env,
        "口径-中销量",
        category,
        1000,
        Some(now - Duration::minutes(20)),
    )
    .await;
    let (p_zero, sku_zero) = insert_ux9_product(
        &env,
        "口径-零销量",
        category,
        1000,
        Some(now - Duration::minutes(10)),
    )
    .await;

    // 1) 同一订单内同 spu 两个不同 sku 合计 3 + 4 = 7（created_at 在 40 天前，但 paid_at 在 2 天前 → 计入）。
    insert_ux9_sales_order(
        &env,
        "paid",
        Some(t(2 * day)),
        t(40 * day),
        &[(p_high, sku_high_1, 3, 0), (p_high, sku_high_2, 4, 0)],
    )
    .await;
    // 2) 已退款订单 paid_at 在 1 天前：qty=5、refunded_qty=3，暂不扣退款 → 计 5。
    insert_ux9_sales_order(
        &env,
        "refunded",
        Some(t(day)),
        t(day),
        &[(p_high, sku_high_1, 5, 3)],
    )
    .await;
    // 3) 窗口左边界恰好 now - 30d → 闭区间计入 10；status=completed 同样计入。
    insert_ux9_sales_order(
        &env,
        "completed",
        Some(t(30 * day)),
        t(30 * day),
        &[(p_high, sku_high_1, 10, 0)],
    )
    .await;
    // p_high 合计 = 7 + 5 + 10 = 22。

    // 4) 窗口内 status=shipped，paid_at=now-15d → 计 4。
    insert_ux9_sales_order(
        &env,
        "shipped",
        Some(t(15 * day)),
        t(15 * day),
        &[(p_mid, sku_mid, 4, 0)],
    )
    .await;
    // 5) 窗口外左边界前 1 秒（now - 30d - 1s）→ 不计。
    insert_ux9_sales_order(
        &env,
        "paid",
        Some(t(30 * day + 1)),
        t(30 * day + 1),
        &[(p_mid, sku_mid, 50, 0)],
    )
    .await;
    // 6) 未来支付时间 now + 1s → 不计。
    insert_ux9_sales_order(
        &env,
        "paid",
        Some(now + Duration::seconds(1)),
        now,
        &[(p_mid, sku_mid, 50, 0)],
    )
    .await;
    // 7) 未支付（pending_pay，paid_at NULL）与取消（cancelled，paid_at NULL）→ 均不计。
    insert_ux9_sales_order(
        &env,
        "pending_pay",
        None,
        t(3600),
        &[(p_mid, sku_mid, 30, 0)],
    )
    .await;
    insert_ux9_sales_order(
        &env,
        "cancelled",
        None,
        t(3600),
        &[(p_zero, sku_zero, 30, 0)],
    )
    .await;
    // 8) created_at 在近 2 天但 paid_at 在 31 天前 → 按 paid_at 归窗，不计。
    insert_ux9_sales_order(
        &env,
        "paid",
        Some(t(31 * day)),
        t(2 * day),
        &[(p_mid, sku_mid, 20, 0)],
    )
    .await;
    // p_mid 合计 = 4；p_zero 合计 = 0。

    for sort in ["sales_desc", "sales_asc"] {
        let (status, body) = mp_get(
            &env,
            &format!("/mp/products?category_id={category}&sort={sort}&page_size=20"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_ux9_not_pending(&body);
        assert_eq!(body["total"], 3);
        let sales = ux9_sales_map(&body);
        assert_eq!(sales.get(&p_high), Some(&22));
        assert_eq!(sales.get(&p_mid), Some(&4));
        assert_eq!(sales.get(&p_zero), Some(&0));
    }

    let (_, desc) = mp_get(
        &env,
        &format!("/mp/products?category_id={category}&sort=sales_desc"),
    )
    .await;
    assert_eq!(mp_list_ids(&desc), vec![p_high, p_mid, p_zero]);
    let (_, asc) = mp_get(
        &env,
        &format!("/mp/products?category_id={category}&sort=sales_asc"),
    )
    .await;
    assert_eq!(mp_list_ids(&asc), vec![p_mid, p_high, p_zero]);
    env.cleanup().await;
}

#[tokio::test]
async fn ux9_sales_zero_last_both_directions_and_deterministic_tie_breaker() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "并列排序", "女装").await;
    let now = fixed_now();
    let min = |m: i64| Some(now - Duration::minutes(m));

    let (a_old, a_sku) = insert_ux9_product(&env, "A-销量10早发布", category, 1000, min(100)).await;
    let (b_new, b_sku) = insert_ux9_product(&env, "B-销量10晚发布", category, 1000, min(50)).await;
    let (c_null, c_sku) =
        insert_ux9_product(&env, "C-销量10空发布时间", category, 1000, None).await;
    let (d_dup, d_sku) =
        insert_ux9_product(&env, "D-销量10同B发布时间且id更大", category, 1000, min(50)).await;
    let (e_three, e_sku) = insert_ux9_product(&env, "E-销量3", category, 1000, min(10)).await;

    for (sku, pid, qty) in [
        (a_sku, a_old, 10),
        (b_sku, b_new, 10),
        (c_sku, c_null, 10),
        (d_sku, d_dup, 10),
        (e_sku, e_three, 3),
    ] {
        insert_ux9_sales_order(
            &env,
            "paid",
            Some(now - Duration::hours(1)),
            now,
            &[(pid, sku, qty, 0)],
        )
        .await;
    }

    // 0 销量组：无单、仅未支付单、published_at NULL 等组合。
    let (z1, _) = insert_ux9_product(&env, "Z1-无单较早发布", category, 1000, min(200)).await;
    let (z2, z2_sku) =
        insert_ux9_product(&env, "Z2-仅未支付单最新发布", category, 1000, min(5)).await;
    insert_ux9_sales_order(&env, "pending_pay", None, now, &[(z2, z2_sku, 20, 0)]).await;
    let (z3, _) = insert_ux9_product(&env, "Z3-无单空发布时间先插", category, 1000, None).await;
    let (z4, _) = insert_ux9_product(&env, "Z4-无单空发布时间后插id大", category, 1000, None).await;

    let (_, desc) = mp_get(
        &env,
        &format!("/mp/products?category_id={category}&sort=sales_desc&page_size=50"),
    )
    .await;
    assert_eq!(desc["total"], 9);
    assert_ux9_not_pending(&desc);
    assert_eq!(
        mp_list_ids(&desc),
        vec![d_dup, b_new, a_old, c_null, e_three, z2, z1, z4, z3],
        "sales_desc：非0按销量DESC，0排最后；组内 published_at DESC NULLS LAST, id DESC"
    );

    let (_, asc) = mp_get(
        &env,
        &format!("/mp/products?category_id={category}&sort=sales_asc&page_size=50"),
    )
    .await;
    assert_ux9_not_pending(&asc);
    assert_eq!(
        mp_list_ids(&asc),
        vec![e_three, d_dup, b_new, a_old, c_null, z2, z1, z4, z3],
        "sales_asc：0（含无支付记录）也必须排最后；非0按销量ASC，tie-breaker 仍为 published_at DESC, id DESC"
    );

    let sales = ux9_sales_map(&asc);
    assert_eq!(sales.get(&e_three), Some(&3));
    for id in [d_dup, b_new, a_old, c_null] {
        assert_eq!(sales.get(&id), Some(&10));
    }
    for id in [z1, z2, z3, z4] {
        assert_eq!(sales.get(&id), Some(&0));
    }

    // 多次请求顺序完全一致（确定性排序）。
    let (_, asc_again) = mp_get(
        &env,
        &format!("/mp/products?category_id={category}&sort=sales_asc&page_size=50"),
    )
    .await;
    assert_eq!(mp_list_ids(&asc), mp_list_ids(&asc_again));
    env.cleanup().await;
}

#[tokio::test]
async fn ux9_sales_pagination_stable_no_duplicate_or_missing() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "销量分页", "女装").await;
    let now = fixed_now();
    // 13 个商品：销量含并列与 0，发布时间部分相同（部分 NULL）以压测 tie-breaker 跨页稳定。
    let specs: [(i32, i64); 13] = [
        (0, 100),
        (5, 60),
        (0, 60),
        (5, 60),
        (2, 20),
        (5, 60),
        (0, 100),
        (8, 30),
        (2, 20),
        (5, 60),
        (0, -1),
        (8, 30),
        (1, -1),
    ];
    let mut all_ids = Vec::new();
    for (idx, (qty, pub_min_ago)) in specs.into_iter().enumerate() {
        let published_at = if pub_min_ago < 0 {
            None
        } else {
            Some(now - Duration::minutes(pub_min_ago))
        };
        let (id, sku) = insert_ux9_product(
            &env,
            &format!("分页销量商品{idx:02}"),
            category,
            1000 + idx as i32,
            published_at,
        )
        .await;
        if qty > 0 {
            insert_ux9_sales_order(
                &env,
                "paid",
                Some(now - Duration::hours(2)),
                now,
                &[(id, sku, qty, 0)],
            )
            .await;
        }
        all_ids.push(id);
    }

    for sort in ["sales_desc", "sales_asc"] {
        let (status, full) = mp_get(
            &env,
            &format!("/mp/products?category_id={category}&sort={sort}&page_size=50"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{full}");
        assert_eq!(full["total"], 13);
        assert_eq!(full["has_more"], false);
        assert_ux9_not_pending(&full);
        let full_ids = mp_list_ids(&full);
        assert_eq!(full_ids.len(), 13);
        assert_eq!(
            full_ids
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len(),
            13
        );

        // 分页 page_size=3，翻 5 页拼接应与一次性 50 条完全一致。
        let mut paged = Vec::new();
        for page in 1..=5 {
            let (status, body) = mp_get(
                &env,
                &format!("/mp/products?category_id={category}&sort={sort}&page_size=3&page={page}"),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(body["page"], page);
            assert_eq!(body["page_size"], 3);
            assert_eq!(body["total"], 13);
            assert_eq!(body["has_more"], page < 5, "第 {page} 页 has_more 不符");
            assert_ux9_not_pending(&body);
            paged.extend(mp_list_ids(&body));
        }
        assert_eq!(paged, full_ids, "{sort} 分页拼接应与全量一致且不重复不丢项");
        let unique: std::collections::HashSet<i64> = paged.iter().copied().collect();
        assert_eq!(unique.len(), 13);

        // 超尾页：空数组、has_more=false、total 不变。
        let (status, beyond) = mp_get(
            &env,
            &format!("/mp/products?category_id={category}&sort={sort}&page_size=3&page=6"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{beyond}");
        assert_eq!(beyond["page"], 6);
        assert_eq!(beyond["total"], 13);
        assert_eq!(beyond["has_more"], false);
        assert!(mp_list_ids(&beyond).is_empty());
        assert_eq!(beyond["sales_pending"], false);

        // 0 销量尾部在升序与降序中必须完全同序（都放在最后且按同一 tie-breaker）。
        let zero_tail: Vec<i64> = full_ids
            .iter()
            .filter(|id| ux9_sales_map(&full).get(id) == Some(&0))
            .copied()
            .collect();
        assert_eq!(zero_tail.len(), 4);
    }

    let (_, asc_full) = mp_get(
        &env,
        &format!("/mp/products?category_id={category}&sort=sales_asc&page_size=50"),
    )
    .await;
    let (_, desc_full) = mp_get(
        &env,
        &format!("/mp/products?category_id={category}&sort=sales_desc&page_size=50"),
    )
    .await;
    let zero_asc: Vec<i64> = mp_list_ids(&asc_full)
        .into_iter()
        .filter(|id| ux9_sales_map(&asc_full).get(id) == Some(&0))
        .collect();
    let zero_desc: Vec<i64> = mp_list_ids(&desc_full)
        .into_iter()
        .filter(|id| ux9_sales_map(&desc_full).get(id) == Some(&0))
        .collect();
    assert_eq!(zero_asc, zero_desc, "0 销量组在升降序尾部顺序一致");
    assert_eq!(all_ids.len(), 13);
    env.cleanup().await;
}

#[tokio::test]
async fn ux9_sales_coexists_with_price_default_filters_and_legacy_sales() {
    if !require_env() {
        return;
    }
    for real_inventory in [false, true] {
        let env = if real_inventory {
            TestEnv::new_with_real_inventory().await.unwrap()
        } else {
            TestEnv::new().await.unwrap()
        };
        let category = create_leaf_category(&env, "交叉排序", "女装").await;
        let other_category = create_leaf_category(&env, "其他分类", "男装").await;
        let now = fixed_now();
        let t = |m: i64| Some(now - Duration::minutes(m));

        let (p1, s1) = insert_ux9_product(&env, "普通甲", category, 100, t(30)).await;
        let (p2, s2) = insert_ux9_product(&env, "普通乙", category, 200, t(20)).await;
        let (p3, s3) = insert_ux9_product(&env, "普通丙", category, 300, t(10)).await;
        let (p4, _s4) = insert_ux9_product(&env, "销量关键词专用款", category, 400, t(5)).await;
        for (pid, sku, qty) in [(p1, s1, 50), (p2, s2, 10), (p3, s3, 30)] {
            insert_ux9_sales_order(
                &env,
                "paid",
                Some(now - Duration::hours(3)),
                now,
                &[(pid, sku, qty, 0)],
            )
            .await;
        }

        // 其他分类高销量商品、本分类已下架高销量商品、本分类软删高销量商品均不应混入。
        let (p_other, s_other) =
            insert_ux9_product(&env, "普通甲-其他分类", other_category, 100, t(1)).await;
        insert_ux9_sales_order(&env, "paid", Some(now), now, &[(p_other, s_other, 99, 0)]).await;
        let off_sale = insert_raw_mp_product(
            &env,
            "普通甲-已下架",
            Some(category),
            Some(50),
            Some(50),
            t(1),
            "off_sale",
            None,
        )
        .await;
        insert_ux9_sales_order(&env, "paid", Some(now), now, &[(off_sale, 888001, 99, 0)]).await;
        let deleted = insert_raw_mp_product(
            &env,
            "普通甲-已软删",
            Some(category),
            Some(60),
            Some(60),
            t(1),
            "on_sale",
            t(1),
        )
        .await;
        insert_ux9_sales_order(&env, "paid", Some(now), now, &[(deleted, 888002, 99, 0)]).await;

        // 默认（不传 sort）与 comprehensive 顺序不变，但卡片带真实 sales_30d 且 sales_pending=false。
        let (status, default_body) =
            mp_get(&env, &format!("/mp/products?category_id={category}")).await;
        assert_eq!(status, StatusCode::OK, "{default_body}");
        assert_eq!(mp_list_ids(&default_body), vec![p4, p3, p2, p1]);
        assert_ux9_not_pending(&default_body);
        assert_eq!(
            ux9_sales_map(&default_body).get(&p1),
            Some(&50),
            "real_inventory={real_inventory} 综合排序也应返回真实 sales_30d"
        );

        let (_, comprehensive) = mp_get(
            &env,
            &format!("/mp/products?category_id={category}&sort=comprehensive"),
        )
        .await;
        assert_eq!(mp_list_ids(&comprehensive), mp_list_ids(&default_body));
        assert_ux9_not_pending(&comprehensive);

        // 价格排序顺序不受销量影响，同时返回真实销量。
        let (_, price_asc) = mp_get(
            &env,
            &format!("/mp/products?category_id={category}&sort=price_asc"),
        )
        .await;
        assert_eq!(mp_list_ids(&price_asc), vec![p1, p2, p3, p4]);
        assert_ux9_not_pending(&price_asc);
        assert_eq!(ux9_sales_map(&price_asc)[&p1], 50);
        assert_eq!(ux9_sales_map(&price_asc)[&p2], 10);
        assert_eq!(ux9_sales_map(&price_asc)[&p3], 30);
        assert_eq!(ux9_sales_map(&price_asc)[&p4], 0);

        let (_, price_desc) = mp_get(
            &env,
            &format!("/mp/products?category_id={category}&sort=price_desc"),
        )
        .await;
        assert_eq!(mp_list_ids(&price_desc), vec![p4, p3, p2, p1]);
        assert_ux9_not_pending(&price_desc);

        // 分类 + 关键词筛选叠加 sales_desc / sales_asc。
        let (status, kw_desc) = mp_get(
            &env,
            &format!(
                "/mp/products?category_id={category}&keyword={}&sort=sales_desc",
                url_encode("普通甲")
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{kw_desc}");
        assert_eq!(kw_desc["total"], 1);
        assert_eq!(mp_list_ids(&kw_desc), vec![p1]);

        let (_, kw_asc) = mp_get(
            &env,
            &format!(
                "/mp/products?category_id={category}&keyword={}&sort=sales_asc&page_size=50",
                url_encode("普通")
            ),
        )
        .await;
        assert_eq!(kw_asc["total"], 3, "排除已下架/软删与其他分类");
        assert_eq!(mp_list_ids(&kw_asc), vec![p2, p3, p1]);

        // 销量升序本身不受价格影响。
        let (_, sales_asc) = mp_get(
            &env,
            &format!("/mp/products?category_id={category}&sort=sales_asc"),
        )
        .await;
        // 非0销量升序 p2(10) < p3(30) < p1(50)，p4 销量 0 排最后（与价格高低无关）。
        assert_eq!(mp_list_ids(&sales_asc), vec![p2, p3, p1, p4]);

        // 旧参数 sort=sales 保持原占位兼容语义，不 400，供未升级前端继续按 sales_pending 降级。
        let (status, legacy) = mp_get(
            &env,
            &format!("/mp/products?category_id={category}&sort=sales"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{legacy}");
        assert_eq!(legacy["sales_pending"], true);
        assert_eq!(mp_list_ids(&legacy), mp_list_ids(&comprehensive));
        for item in legacy["items"].as_array().unwrap() {
            assert_eq!(item["sales_pending"], true);
            assert_eq!(item["sales_30d"], 0);
        }
        env.cleanup().await;
    }
}

#[tokio::test]
async fn ux9_sales_invalid_sort_returns_400_and_blank_falls_back() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "非法参数", "女装").await;
    let a = insert_published_product(
        &env,
        "非法参数A",
        category,
        1000,
        fixed_now() - Duration::minutes(2),
    )
    .await;
    let b = insert_published_product(
        &env,
        "非法参数B",
        category,
        2000,
        fixed_now() - Duration::minutes(1),
    )
    .await;

    for bad in [
        "invalid",
        "sales_asc_extra",
        "SALES_DESC",
        "SALES_ASC",
        "price",
        "desc",
        "sales-desc",
        "sales_asc%20extra",
    ] {
        let (status, body) = mp_get(&env, &format!("/mp/products?sort={bad}")).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "sort={bad} 应返回 400: {body}"
        );
        assert_eq!(
            body["code"], "VALIDATION_ERROR",
            "sort={bad} 错误码: {body}"
        );
        assert_eq!(body["field"], "sort", "sort={bad} 错误字段: {body}");
    }

    // 空白 sort 与现有风格一致：trim 后为空回退默认综合排序，不报错。
    let (status, blank) = mp_get(&env, "/mp/products?sort=%20%20").await;
    assert_eq!(status, StatusCode::OK, "{blank}");
    assert_eq!(mp_list_ids(&blank), vec![b, a]);
    assert_eq!(blank["sales_pending"], false);
    env.cleanup().await;
}

#[tokio::test]
async fn ux9_sales_sort_works_with_real_inventory_and_zero_stock_items() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new_with_real_inventory().await.unwrap();
    let category = create_leaf_category(&env, "真实库存销量", "女装").await;
    let now = fixed_now();

    // 销量最高但库存为 0（售罄）的商品在销量排序中仍应出现（销量排序不依赖可售库存过滤）。
    let sold_out_high = insert_raw_mp_product(
        &env,
        "高销量但售罄",
        Some(category),
        Some(1000),
        Some(1000),
        Some(now - Duration::minutes(30)),
        "on_sale",
        None,
    )
    .await;
    let sku_high = insert_raw_mp_sku(&env, sold_out_high, Some(1000), None, Some((0, 0))).await;

    let low_stock_low = insert_raw_mp_product(
        &env,
        "低销量有库存",
        Some(category),
        Some(2000),
        Some(2000),
        Some(now - Duration::minutes(10)),
        "on_sale",
        None,
    )
    .await;
    let sku_low = insert_raw_mp_sku(&env, low_stock_low, Some(2000), None, Some((8, 0))).await;

    insert_ux9_sales_order(
        &env,
        "paid",
        Some(now - Duration::hours(1)),
        now,
        &[(sold_out_high, sku_high, 12, 0)],
    )
    .await;
    insert_ux9_sales_order(
        &env,
        "paid",
        Some(now - Duration::hours(2)),
        now,
        &[(low_stock_low, sku_low, 2, 0)],
    )
    .await;

    for (sort, expected) in [
        ("sales_desc", vec![sold_out_high, low_stock_low]),
        ("sales_asc", vec![low_stock_low, sold_out_high]),
    ] {
        let (status, body) = mp_get(
            &env,
            &format!("/mp/products?category_id={category}&sort={sort}"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(mp_list_ids(&body), expected, "real_inventory {sort}");
        assert_eq!(body["inventory_connected"], true);
        assert_ux9_not_pending(&body);
        let items = body["items"].as_array().unwrap();
        let high_card = items.iter().find(|i| i["id"] == sold_out_high).unwrap();
        assert_eq!(high_card["stock_total"], 0);
        assert_eq!(high_card["sold_out"], true);
        assert_eq!(high_card["sales_30d"], 12);
        let low_card = items.iter().find(|i| i["id"] == low_stock_low).unwrap();
        assert_eq!(low_card["stock_total"], 8);
        assert_eq!(low_card["sales_30d"], 2);
    }
    env.cleanup().await;
}
