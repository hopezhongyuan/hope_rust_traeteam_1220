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
