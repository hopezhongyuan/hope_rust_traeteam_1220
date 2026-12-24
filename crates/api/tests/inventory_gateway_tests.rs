mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::json;

#[tokio::test]
async fn ac_n_25_real_inventory_gateway_initial_stock_and_available_read() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new_with_real_inventory().await.unwrap();
    let (status, created) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "联调初始库存商品",
            "spec_groups": [{ "name": "款式", "values": ["A", "B"] }],
            "skus": [
                { "code": "JOINT-001", "price_cents": 1000, "initial_stock": 12, "spec_values": ["A"] },
                { "code": "JOINT-002", "price_cents": 1000, "initial_stock": 8, "spec_values": ["B"] }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let product_id = created["id"].as_i64().unwrap();
    assert_eq!(created["inventory_connected"], true);
    assert_eq!(created["stock_total"], 20);
    let skus = created["skus"].as_array().unwrap();
    assert_eq!(skus.len(), 2);
    let mut availabilities: Vec<i64> = skus
        .iter()
        .map(|sku| sku["available_stock"].as_i64().unwrap())
        .collect();
    availabilities.sort();
    assert_eq!(availabilities, vec![8, 12]);
    let mut sku_ids: Vec<i64> = skus.iter().map(|sku| sku["id"].as_i64().unwrap()).collect();
    sku_ids.sort();

    // 08：1 张 source_type=initial、source_id=product_id 的入库单，明细 2 行。
    let orders: Vec<(i64, String, String, i32, i32)> = sqlx::query_as(
        "SELECT id, doc_no, status, item_count, total_qty FROM stock_in_order \
         WHERE source_type = 'initial' AND source_id = $1",
    )
    .bind(product_id)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(orders.len(), 1);
    let (order_id, doc_no, status, item_count, total_qty) = &orders[0];
    assert_eq!(status, "submitted");
    assert_eq!(*item_count, 2);
    assert_eq!(*total_qty, 20);
    assert!(doc_no.starts_with("RK20261219"));
    let items: Vec<(i64, i32)> =
        sqlx::query_as("SELECT sku_id, qty FROM stock_in_item WHERE order_id = $1 ORDER BY sku_id")
            .bind(order_id)
            .fetch_all(&env.pool)
            .await
            .unwrap();
    assert_eq!(items, vec![(sku_ids[0], 12), (sku_ids[1], 8)]);

    // 08：两条 initial 流水 +12 / +8，且可用库存与 08 余额一致。
    let ledgers: Vec<(i64, String, i32, i32, i32, String)> = sqlx::query_as(
        "SELECT sku_id, biz_type, change_qty, on_hand_before, on_hand_after, doc_no \
         FROM inventory_ledger WHERE doc_type = 'stock_in' AND doc_no = $1 ORDER BY sku_id",
    )
    .bind(doc_no)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        ledgers,
        vec![
            (sku_ids[0], "initial".to_string(), 12, 0, 12, doc_no.clone()),
            (sku_ids[1], "initial".to_string(), 8, 0, 8, doc_no.clone()),
        ]
    );
    let balances: Vec<(i64, i32, i32)> = sqlx::query_as(
        "SELECT sku_id, on_hand, locked FROM inventory_balance WHERE sku_id = ANY($1) ORDER BY sku_id",
    )
    .bind(&sku_ids)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(balances, vec![(sku_ids[0], 12, 0), (sku_ids[1], 8, 0)]);

    // 01 再次读取走真实 08 可用库存。
    let (status, detail) = admin_read(&env, &format!("/admin/products/{product_id}")).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["inventory_connected"], true);
    assert_eq!(detail["stock_total"], 20);
    let mut reread: Vec<i64> = detail["skus"]
        .as_array()
        .unwrap()
        .iter()
        .map(|sku| sku["available_stock"].as_i64().unwrap())
        .collect();
    reread.sort();
    assert_eq!(reread, vec![8, 12]);

    // 重放同 product_id + sku_id 初始入库：幂等返回原流水，库存不重复增加。
    let replay = env
        .inventory_service
        .initial_stock_trusted(product_id, sku_ids[0], 12)
        .await
        .unwrap();
    assert_eq!(replay.on_hand, 12);
    assert_eq!(replay.qty, 12);
    let balances_after: Vec<(i64, i32)> = sqlx::query_as(
        "SELECT sku_id, on_hand FROM inventory_balance WHERE sku_id = ANY($1) ORDER BY sku_id",
    )
    .bind(&sku_ids)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(balances_after, vec![(sku_ids[0], 12), (sku_ids[1], 8)]);

    // 01 表仍无库存字段。
    let columns: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.columns \
         WHERE table_schema = current_schema() AND table_name IN ('product', 'sku') \
           AND column_name IN ('stock', 'stock_total', 'available', 'available_stock')",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(columns, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn ac_e_25_unsaved_initial_stock_does_not_create_inventory_docs() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new_with_real_inventory().await.unwrap();
    async fn count_rows(env: &TestEnv) -> (i64, i64, i64) {
        let orders: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM stock_in_order")
            .fetch_one(&env.pool)
            .await
            .unwrap();
        let ledgers: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM inventory_ledger")
            .fetch_one(&env.pool)
            .await
            .unwrap();
        let balances: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM inventory_balance")
            .fetch_one(&env.pool)
            .await
            .unwrap();
        (orders, ledgers, balances)
    }
    // 填了初始库存但保存失败（价格非法）→ 01 回滚，08 不生成入库单/流水/余额。
    let (status, body) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "取消初始库存商品",
            "skus": [{ "code": "CANCEL-001", "price_cents": 0, "initial_stock": 12 }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(count_rows(&env).await, (0, 0, 0));

    // 未填写初始库存的草稿保存/再次保存（取消填写）→ 08 无任何入库单与流水。
    let (status, created) = admin_write(
        &env,
        Method::POST,
        "/admin/products",
        Some(json!({ "name": "仅名称草稿无初始库存" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let product_id = created["id"].as_i64().unwrap();
    let version = created["version"].as_i64().unwrap();
    let (status, updated) = admin_write(
        &env,
        Method::PATCH,
        &format!("/admin/products/{product_id}"),
        Some(json!({ "version": version, "name": "取消填写后保存" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["inventory_connected"], true);
    assert_eq!(count_rows(&env).await, (0, 0, 0));
    let (status, _) = admin_read(&env, &format!("/admin/products/{product_id}")).await;
    assert_eq!(status, StatusCode::OK);
    env.cleanup().await;
}
