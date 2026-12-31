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
