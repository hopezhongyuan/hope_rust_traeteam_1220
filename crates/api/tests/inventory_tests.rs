mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::{json, Value};

#[derive(sqlx::FromRow)]
struct Ledger {
    biz_type: String,
    change_qty: i32,
    on_hand_before: i32,
    on_hand_after: i32,
    doc_no: String,
}

async fn balance_row(env: &TestEnv, sku_id: i64) -> Option<(i32, i32)> {
    sqlx::query_as("SELECT on_hand, locked FROM inventory_balance WHERE sku_id = $1")
        .bind(sku_id)
        .fetch_optional(&env.pool)
        .await
        .unwrap()
}

async fn ledger_rows(env: &TestEnv, sku_id: i64) -> Vec<Ledger> {
    sqlx::query_as::<_, Ledger>(
        "SELECT biz_type, change_qty, on_hand_before, on_hand_after, doc_no \
         FROM inventory_ledger WHERE sku_id = $1 ORDER BY id ASC",
    )
    .bind(sku_id)
    .fetch_all(&env.pool)
    .await
    .unwrap()
}

async fn ledger_count(env: &TestEnv, sku_id: i64, biz_type: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM inventory_ledger WHERE sku_id = $1 AND biz_type = $2")
        .bind(sku_id)
        .bind(biz_type)
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

async fn get_balance_item(env: &TestEnv, sku_id: i64) -> Value {
    let (status, body) = inv_read(env, "/admin/inventory/balances?page=1&page_size=100").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["sku_id"].as_i64() == Some(sku_id))
        .cloned()
        .unwrap_or_else(|| panic!("sku {sku_id} not in balances: {body}"))
}

async fn create_out_order(env: &TestEnv, sku_id: i64, qty: i32) -> Value {
    let (status, body) = inv_request(
        env,
        Method::POST,
        "/admin/inventory/out",
        INV_OUT,
        Some(json!({
            "reason": "other",
            "items": [{ "sku_id": sku_id, "qty": qty }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create out failed: {body}");
    body
}

async fn submit_out(env: &TestEnv, order_id: i64) -> (StatusCode, Value) {
    inv_request(
        env,
        Method::POST,
        &format!("/admin/inventory/out/{order_id}/submit"),
        INV_OUT,
        None,
    )
    .await
}

async fn create_stocktake(env: &TestEnv, body: Value) -> (StatusCode, Value) {
    inv_request(
        env,
        Method::POST,
        "/admin/inventory/stocktake",
        INV_STOCKTAKE,
        Some(body),
    )
    .await
}

async fn update_stocktake(
    env: &TestEnv,
    order_id: i64,
    sku_id: i64,
    actual_qty: i32,
) -> (StatusCode, Value) {
    inv_request(
        env,
        Method::PATCH,
        &format!("/admin/inventory/stocktake/{order_id}"),
        INV_STOCKTAKE,
        Some(json!({ "items": [{ "sku_id": sku_id, "actual_qty": actual_qty }] })),
    )
    .await
}

async fn submit_stocktake(env: &TestEnv, order_id: i64, body: Value) -> (StatusCode, Value) {
    inv_request(
        env,
        Method::POST,
        &format!("/admin/inventory/stocktake/{order_id}/submit"),
        INV_STOCKTAKE,
        Some(body),
    )
    .await
}

async fn internal_lock(env: &TestEnv, biz_no: &str, sku_id: i64, qty: i32) -> (StatusCode, Value) {
    inv_internal(
        env,
        "/internal/inventory/lock",
        json!({ "biz_no": biz_no, "sku_id": sku_id, "qty": qty }),
    )
    .await
}

// ---------------- 正常路径 INV-N ----------------

#[tokio::test]
async fn inv_n_01_stock_in_increases_on_hand_and_writes_ledger() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "N01 商品", None, &["INV-N01"]).await;
    let sku_id = skus[0];
    let order = seed_inventory(&env, sku_id, 100).await;
    assert_eq!(order["status"], "submitted");
    assert_eq!(order["doc_no"], "RK20261219001");
    assert_eq!(balance_row(&env, sku_id).await, Some((100, 0)));
    let item = get_balance_item(&env, sku_id).await;
    assert_eq!(item["on_hand"], 100);
    assert_eq!(item["locked"], 0);
    assert_eq!(item["available"], 100);
    let ledgers = ledger_rows(&env, sku_id).await;
    assert_eq!(ledgers.len(), 1);
    assert_eq!(ledgers[0].biz_type, "in");
    assert_eq!(ledgers[0].change_qty, 100);
    assert_eq!(ledgers[0].on_hand_before, 0);
    assert_eq!(ledgers[0].on_hand_after, 100);
    env.cleanup().await;
}

#[tokio::test]
async fn inv_n_02_stock_out_decreases_on_hand_and_writes_negative_ledger() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "N02 商品", None, &["INV-N02"]).await;
    let sku_id = skus[0];
    seed_inventory(&env, sku_id, 100).await;
    let out = create_out_order(&env, sku_id, 30).await;
    assert_eq!(out["reason"], "other");
    assert_eq!(out["reason_label"], "其他出库");
    let (status, submitted) = submit_out(&env, out["id"].as_i64().unwrap()).await;
    assert_eq!(status, StatusCode::OK, "{submitted}");
    assert_eq!(submitted["status"], "submitted");
    assert_eq!(balance_row(&env, sku_id).await, Some((70, 0)));
    let out_ledgers: Vec<Ledger> = ledger_rows(&env, sku_id)
        .await
        .into_iter()
        .filter(|row| row.biz_type == "out")
        .collect();
    assert_eq!(out_ledgers.len(), 1);
    assert_eq!(out_ledgers[0].change_qty, -30);
    assert_eq!(out_ledgers[0].on_hand_before, 100);
    assert_eq!(out_ledgers[0].on_hand_after, 70);
    env.cleanup().await;
}

#[tokio::test]
async fn inv_n_03_stocktake_loss_updates_balance_and_submitted_doc_is_readonly() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "N03 商品", None, &["INV-N03"]).await;
    let sku_id = skus[0];
    seed_inventory(&env, sku_id, 70).await;
    let (status, draft) = create_stocktake(
        &env,
        json!({ "scope": "sku", "sku_id": sku_id, "remark": "月末盘点" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{draft}");
    assert_eq!(draft["items"][0]["snapshot_qty"], 70);
    let order_id = draft["id"].as_i64().unwrap();
    let (status, updated) = update_stocktake(&env, order_id, sku_id, 65).await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["items"][0]["diff_qty"], -5);
    let (status, submitted) = submit_stocktake(&env, order_id, json!({ "confirm": true })).await;
    assert_eq!(status, StatusCode::OK, "{submitted}");
    assert_eq!(submitted["status"], "submitted");
    assert_eq!(balance_row(&env, sku_id).await, Some((65, 0)));
    assert_eq!(ledger_count(&env, sku_id, "loss").await, 1);
    let loss: Vec<Ledger> = ledger_rows(&env, sku_id)
        .await
        .into_iter()
        .filter(|row| row.biz_type == "loss")
        .collect();
    assert_eq!(loss[0].change_qty, -5);

    let (status, patch_body) = inv_request(
        &env,
        Method::PATCH,
        &format!("/admin/inventory/stocktake/{order_id}"),
        INV_STOCKTAKE,
        Some(json!({ "items": [{ "sku_id": sku_id, "actual_qty": 70 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(patch_body["code"], "DOC_NOT_DRAFT");
    let (status, delete_body) = inv_request(
        &env,
        Method::DELETE,
        &format!("/admin/inventory/stocktake/{order_id}"),
        INV_STOCKTAKE,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(delete_body["code"], "DOC_NOT_DRAFT");
    assert_eq!(balance_row(&env, sku_id).await, Some((65, 0)));
    env.cleanup().await;
}

#[tokio::test]
async fn inv_n_04_locked_stock_is_not_available_for_stock_out() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "N04 商品", None, &["INV-N04"]).await;
    let sku_id = skus[0];
    seed_inventory(&env, sku_id, 70).await;
    let (status, locked) = internal_lock(&env, "ORDER-N04", sku_id, 20).await;
    assert_eq!(status, StatusCode::OK, "{locked}");
    let item = get_balance_item(&env, sku_id).await;
    assert_eq!(item["on_hand"], 70);
    assert_eq!(item["locked"], 20);
    assert_eq!(item["available"], 50);

    let out51 = create_out_order(&env, sku_id, 51).await;
    let (status, body) = submit_out(&env, out51["id"].as_i64().unwrap()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "INSUFFICIENT_STOCK");
    assert_eq!(body["details"]["available"], 50);
    assert_eq!(balance_row(&env, sku_id).await, Some((70, 20)));

    let out50 = create_out_order(&env, sku_id, 50).await;
    let (status, body) = submit_out(&env, out50["id"].as_i64().unwrap()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(balance_row(&env, sku_id).await, Some((20, 20)));
    env.cleanup().await;
}

#[tokio::test]
async fn inv_n_05_n_06_low_and_zero_stock_filters_and_summary() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) =
        create_inventory_product(&env, "N05 商品", None, &["INV-N05A", "INV-N05B"]).await;
    let low_sku = skus[0];
    let zero_sku = skus[1];
    seed_inventory(&env, low_sku, 8).await;

    let (status, low) = inv_read(&env, "/admin/inventory/balances?stock_status=low_stock").await;
    assert_eq!(status, StatusCode::OK, "{low}");
    let low_items = low["items"].as_array().unwrap();
    assert_eq!(low_items.len(), 1);
    assert_eq!(low_items[0]["sku_id"], low_sku);
    assert_eq!(low_items[0]["stock_status"], "low_stock");
    assert_eq!(low_items[0]["low_stock"], true);
    assert_eq!(low["summary"]["low_stock_threshold"], 10);
    assert_eq!(low["summary"]["low_stock_count"], 1);
    assert_eq!(low["summary"]["zero_stock_count"], 1);
    let low_sku_item = get_balance_item(&env, low_sku).await;
    assert_eq!(low_sku_item["available"], 8);

    let (status, zero) = inv_read(&env, "/admin/inventory/balances?stock_status=zero_stock").await;
    assert_eq!(status, StatusCode::OK, "{zero}");
    let zero_items = zero["items"].as_array().unwrap();
    assert_eq!(zero_items.len(), 1);
    assert_eq!(zero_items[0]["sku_id"], zero_sku);
    assert_eq!(zero_items[0]["stock_status"], "zero_stock");
    assert_eq!(zero_items[0]["on_hand"], 0);
    assert_eq!(zero_items[0]["locked"], 0);
    assert_eq!(zero_items[0]["available"], 0);
    let _ = skus;
    env.cleanup().await;
}

#[tokio::test]
async fn inv_n_07_search_spu_sku_category_and_pagination_total() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "库存女装", "库存服饰").await;
    let (product_id, skus) =
        create_inventory_product(&env, "库存搜索针织衫", Some(category), &["INV-N07-0001"]).await;
    let spu_code = "SPU-INV-N07";
    sqlx::query("UPDATE product SET spu_code = $2 WHERE id = $1")
        .bind(product_id)
        .bind(spu_code)
        .execute(&env.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO sku (product_id, code, price_cents, spec_text, created_by, updated_by) \
         SELECT $1, 'INV-N07-' || LPAD(g::text, 4, '0'), 1000, '默认', 100, 100 \
         FROM generate_series(2, 1284) g",
    )
    .bind(product_id)
    .execute(&env.pool)
    .await
    .unwrap();
    let _ = skus;

    let (status, page1) = inv_read(
        &env,
        "/admin/inventory/balances?keyword=%E9%92%88%E7%BB%87&page=1&page_size=20",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{page1}");
    assert_eq!(page1["total"], 1284);
    assert_eq!(page1["items"].as_array().unwrap().len(), 20);
    assert_eq!(page1["has_more"], true);

    let (_, last_page) = inv_read(
        &env,
        "/admin/inventory/balances?keyword=%E9%92%88%E7%BB%87&page=65&page_size=20",
    )
    .await;
    assert_eq!(last_page["total"], 1284);
    assert_eq!(last_page["items"].as_array().unwrap().len(), 4);
    assert_eq!(last_page["has_more"], false);

    let (status, by_spu) = inv_read(&env, "/admin/inventory/balances?keyword=SPU-INV-N07").await;
    assert_eq!(status, StatusCode::OK, "{by_spu}");
    assert_eq!(by_spu["total"], 1284);

    let (status, by_sku) = inv_read(&env, "/admin/inventory/balances?keyword=INV-N07-0001").await;
    assert_eq!(status, StatusCode::OK, "{by_sku}");
    assert_eq!(by_sku["total"], 1);
    assert_eq!(by_sku["items"][0]["sku_code"], "INV-N07-0001");

    let (status, by_category) = inv_read(
        &env,
        &format!("/admin/inventory/balances?category_id={category}&keyword=INV-N07"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{by_category}");
    assert_eq!(by_category["total"], 1284);

    let (_, empty) = inv_read(&env, "/admin/inventory/balances?keyword=不存在的商品词").await;
    assert_eq!(empty["total"], 0);
    assert_eq!(empty["items"].as_array().unwrap().len(), 0);
    env.cleanup().await;
}

#[tokio::test]
async fn inv_n_08_ledger_fields_and_continuity() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "N08 商品", None, &["INV-N08"]).await;
    let sku_id = skus[0];
    seed_inventory(&env, sku_id, 100).await;
    let (status, body) = inv_read(
        &env,
        &format!("/admin/inventory/ledger?sku_id={sku_id}&biz_type=in"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    let item = &items[0];
    assert_eq!(item["biz_type"], "in");
    assert_eq!(item["change_qty"], 100);
    assert_eq!(item["on_hand_before"], 0);
    assert_eq!(item["on_hand_after"], 100);
    assert_eq!(item["locked_before"], 0);
    assert_eq!(item["locked_after"], 0);
    assert_eq!(item["doc_type"], "stock_in");
    assert_eq!(item["doc_no"], "RK20261219001");
    assert_eq!(item["operator_id"], INV_OPERATOR);
    assert!(item["created_at"]
        .as_str()
        .unwrap()
        .starts_with("2026-12-19"));
    assert_eq!(item["sku_code"], "INV-N08");
    assert!(!item["idempotency_key"].as_str().unwrap().is_empty());
    env.cleanup().await;
}

#[tokio::test]
async fn inv_n_09_n_10_n_11_lock_deduct_and_release_contract() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "N09 商品", None, &["INV-N09"]).await;
    let sku_id = skus[0];
    seed_inventory(&env, sku_id, 100).await;

    let (status, locked) = inv_internal(
        &env,
        "/internal/inventory/lock",
        json!({
            "biz_no": "BIZ-N09",
            "sku_id": sku_id,
            "qty": 20,
            "idempotency_key": format!("lock:BIZ-N09:{sku_id}")
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{locked}");
    assert_eq!(locked["on_hand"], 100);
    assert_eq!(locked["locked"], 20);
    assert_eq!(locked["available"], 80);
    assert_eq!(locked["doc_no"], "BIZ-N09");

    let (status, deducted) = inv_internal(
        &env,
        "/internal/inventory/deduct",
        json!({
            "biz_no": "BIZ-N09",
            "sku_id": sku_id,
            "qty": 20,
            "idempotency_key": format!("deduct:BIZ-N09:{sku_id}")
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deducted}");
    assert_eq!(deducted["on_hand"], 80);
    assert_eq!(deducted["locked"], 0);
    assert_eq!(deducted["available"], 80);
    assert_eq!(balance_row(&env, sku_id).await, Some((80, 0)));
    assert_eq!(ledger_count(&env, sku_id, "lock").await, 1);
    assert_eq!(ledger_count(&env, sku_id, "deduct").await, 1);

    // 另一业务单：锁库后释放，写 unlock 流水。
    let (_, skus2) = create_inventory_product(&env, "N11 商品", None, &["INV-N11"]).await;
    let sku2 = skus2[0];
    seed_inventory(&env, sku2, 100).await;
    let (status, _) = internal_lock(&env, "BIZ-N11", sku2, 20).await;
    assert_eq!(status, StatusCode::OK);
    let (status, released) = inv_internal(
        &env,
        "/internal/inventory/release",
        json!({
            "biz_no": "BIZ-N11",
            "sku_id": sku2,
            "qty": 20,
            "idempotency_key": format!("release:BIZ-N11:{sku2}")
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{released}");
    assert_eq!(released["on_hand"], 100);
    assert_eq!(released["locked"], 0);
    assert_eq!(released["available"], 100);
    assert_eq!(ledger_count(&env, sku2, "unlock").await, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn inv_n_12_zero_diff_stocktake_submits_without_ledger() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "N12 商品", None, &["INV-N12"]).await;
    let sku_id = skus[0];
    seed_inventory(&env, sku_id, 50).await;
    let before_ledgers = ledger_rows(&env, sku_id).await.len();
    let (status, draft) = create_stocktake(&env, json!({ "scope": "sku", "sku_id": sku_id })).await;
    assert_eq!(status, StatusCode::OK, "{draft}");
    let order_id = draft["id"].as_i64().unwrap();
    let (status, updated) = update_stocktake(&env, order_id, sku_id, 50).await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["items"][0]["diff_qty"], 0);
    let (status, submitted) = submit_stocktake(&env, order_id, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{submitted}");
    assert_eq!(submitted["status"], "submitted");
    assert_eq!(balance_row(&env, sku_id).await, Some((50, 0)));
    assert_eq!(ledger_rows(&env, sku_id).await.len(), before_ledgers);
    assert_eq!(ledger_count(&env, sku_id, "gain").await, 0);
    assert_eq!(ledger_count(&env, sku_id, "loss").await, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn inv_n_13_doc_numbers_sequential_and_unique_per_day() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) =
        create_inventory_product(&env, "N13 商品", None, &["INV-N13A", "INV-N13B"]).await;
    let sku_a = skus[0];
    let sku_b = skus[1];
    let first_in = seed_inventory(&env, sku_a, 100).await;
    assert_eq!(first_in["doc_no"], "RK20261219001");
    let (_, second_in) = inv_request(
        &env,
        Method::POST,
        "/admin/inventory/in",
        INV_IN,
        Some(json!({ "items": [{ "sku_id": sku_a, "qty": 1 }] })),
    )
    .await;
    assert_eq!(second_in["doc_no"], "RK20261219002");

    let out1 = create_out_order(&env, sku_a, 1).await;
    let out2 = create_out_order(&env, sku_a, 1).await;
    assert_eq!(out1["doc_no"], "CK20261219001");
    assert_eq!(out2["doc_no"], "CK20261219002");

    let (status, pd1) = create_stocktake(&env, json!({ "scope": "sku", "sku_id": sku_a })).await;
    assert_eq!(status, StatusCode::OK, "{pd1}");
    let (status, pd2) = create_stocktake(&env, json!({ "scope": "sku", "sku_id": sku_b })).await;
    assert_eq!(status, StatusCode::OK, "{pd2}");
    assert_eq!(pd1["doc_no"], "PD20261219001");
    assert_eq!(pd2["doc_no"], "PD20261219002");

    // 草稿删除后单号不复用：RK003 删除后新单为 RK004。
    let (_, draft3) = inv_request(
        &env,
        Method::POST,
        "/admin/inventory/in",
        INV_IN,
        Some(json!({ "items": [{ "sku_id": sku_a, "qty": 1 }] })),
    )
    .await;
    assert_eq!(draft3["doc_no"], "RK20261219003");
    let (status, _) = inv_request(
        &env,
        Method::DELETE,
        &format!("/admin/inventory/in/{}", draft3["id"].as_i64().unwrap()),
        INV_IN,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, draft4) = inv_request(
        &env,
        Method::POST,
        "/admin/inventory/in",
        INV_IN,
        Some(json!({ "items": [{ "sku_id": sku_a, "qty": 1 }] })),
    )
    .await;
    assert_eq!(draft4["doc_no"], "RK20261219004");
    env.cleanup().await;
}

#[tokio::test]
async fn inventory_draft_edit_delete_and_category_scope_stocktake() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "盘点叶类", "盘点根类").await;
    let (_, in_category) =
        create_inventory_product(&env, "盘点分类商品", Some(category), &["INV-SCOPE-A"]).await;
    let (_, no_category) =
        create_inventory_product(&env, "盘点无分类商品", None, &["INV-SCOPE-B"]).await;
    let sku_a = in_category[0];
    let sku_b = no_category[0];
    seed_inventory(&env, sku_a, 10).await;
    seed_inventory(&env, sku_b, 20).await;

    // 入库草稿编辑与删除。
    let (status, in_draft) = inv_request(
        &env,
        Method::POST,
        "/admin/inventory/in",
        INV_IN,
        Some(json!({ "remark": "初始备注", "items": [{ "sku_id": sku_a, "qty": 5 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{in_draft}");
    let in_id = in_draft["id"].as_i64().unwrap();
    let (status, edited) = inv_request(
        &env,
        Method::PATCH,
        &format!("/admin/inventory/in/{in_id}"),
        INV_IN,
        Some(json!({
            "remark": "修改备注",
            "items": [{ "sku_id": sku_a, "qty": 6 }, { "sku_id": sku_b, "qty": 4 }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    assert_eq!(edited["item_count"], 2);
    assert_eq!(edited["total_qty"], 10);
    assert_eq!(edited["remark"], "修改备注");
    let (status, _) = inv_request(
        &env,
        Method::DELETE,
        &format!("/admin/inventory/in/{in_id}"),
        INV_IN,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = inv_read(&env, &format!("/admin/inventory/in/{in_id}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 出库草稿编辑原因与明细。
    let out = create_out_order(&env, sku_a, 1).await;
    let out_id = out["id"].as_i64().unwrap();
    let (status, edited_out) = inv_request(
        &env,
        Method::PATCH,
        &format!("/admin/inventory/out/{out_id}"),
        INV_OUT,
        Some(json!({ "reason": "样品", "items": [{ "sku_id": sku_a, "qty": 2 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{edited_out}");
    assert_eq!(edited_out["reason"], "sample");
    assert_eq!(edited_out["reason_label"], "样品");
    assert_eq!(edited_out["total_qty"], 2);

    // 按分类盘点只圈定该分类下 SKU；删除草稿释放锁。
    let (status, draft) = create_stocktake(
        &env,
        json!({ "scope": "category", "category_id": category }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{draft}");
    let items = draft["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["sku_id"], sku_a);
    assert_eq!(items[0]["snapshot_qty"], 10);
    let draft_id = draft["id"].as_i64().unwrap();
    let (status, _) = inv_request(
        &env,
        Method::DELETE,
        &format!("/admin/inventory/stocktake/{draft_id}"),
        INV_STOCKTAKE,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let locks: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM stocktake_draft_sku")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(locks, 0);
    // 锁释放后可再次新建。
    let (status, _) = create_stocktake(&env, json!({ "scope": "sku", "sku_id": sku_a })).await;
    assert_eq!(status, StatusCode::OK);
    env.cleanup().await;
}

#[tokio::test]
async fn inv_n_14_timeout_release_is_called_by_03_and_idempotent() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "N14 商品", None, &["INV-N14"]).await;
    let sku_id = skus[0];
    seed_inventory(&env, sku_id, 100).await;
    let (status, _) = internal_lock(&env, "BIZ-TIMEOUT", sku_id, 20).await;
    assert_eq!(status, StatusCode::OK);
    // 08 不主动扫描或自动释放：等待一小段时间后锁定仍保持。
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    assert_eq!(balance_row(&env, sku_id).await, Some((100, 20)));

    let (status, first) = inv_internal(
        &env,
        "/internal/inventory/release",
        json!({
            "biz_no": "BIZ-TIMEOUT",
            "sku_id": sku_id,
            "qty": 20,
            "idempotency_key": format!("release:BIZ-TIMEOUT:{sku_id}")
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["locked"], 0);
    assert_eq!(first["available"], 100);
    let (status, second) = inv_internal(
        &env,
        "/internal/inventory/release",
        json!({
            "biz_no": "BIZ-TIMEOUT",
            "sku_id": sku_id,
            "qty": 20,
            "idempotency_key": format!("release:BIZ-TIMEOUT:{sku_id}")
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(first, second);
    assert_eq!(balance_row(&env, sku_id).await, Some((100, 0)));
    assert_eq!(ledger_count(&env, sku_id, "unlock").await, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn inv_n_15_initial_stock_creates_one_order_and_two_initial_ledgers() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (product_id, skus) =
        create_inventory_product(&env, "N15 商品", None, &["INV-N15A", "INV-N15B"]).await;
    let sku_a = skus[0];
    let sku_b = skus[1];
    for (sku_id, qty) in [(sku_a, 12), (sku_b, 8)] {
        let (status, body) = inv_internal(
            &env,
            "/internal/inventory/initial-stock",
            json!({
                "product_id": product_id,
                "sku_id": sku_id,
                "qty": qty,
                "idempotency_key": format!("initial:{product_id}")
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["on_hand"], qty);
        assert_eq!(body["available"], qty);
    }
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
    assert_eq!(items, vec![(sku_a, 12), (sku_b, 8)]);
    assert_eq!(balance_row(&env, sku_a).await, Some((12, 0)));
    assert_eq!(balance_row(&env, sku_b).await, Some((8, 0)));
    let ledgers_a = ledger_rows(&env, sku_a).await;
    assert_eq!(ledgers_a.len(), 1);
    assert_eq!(ledgers_a[0].biz_type, "initial");
    assert_eq!(ledgers_a[0].change_qty, 12);
    assert_eq!(ledgers_a[0].doc_no, *doc_no);
    let ledgers_b = ledger_rows(&env, sku_b).await;
    assert_eq!(ledgers_b[0].change_qty, 8);
    assert_eq!(ledgers_b[0].biz_type, "initial");

    let (status, list) = inv_read(&env, "/admin/inventory/in?source_type=initial").await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], 1);
    env.cleanup().await;
}

// ---------------- 异常与边界 INV-E ----------------

#[tokio::test]
async fn inv_e_01_insufficient_stock_rejects_whole_out_order() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "E01 商品", None, &["INV-E01"]).await;
    let sku_id = skus[0];
    seed_inventory(&env, sku_id, 70).await;
    let out = create_out_order(&env, sku_id, 80).await;
    let order_id = out["id"].as_i64().unwrap();
    let (status, body) = submit_out(&env, order_id).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "INSUFFICIENT_STOCK");
    assert_eq!(body["details"]["available"], 70);
    assert_eq!(body["details"]["requested"], 80);
    assert!(body["message"]
        .as_str()
        .unwrap()
        .contains("可用 70，申请 80"));
    assert_eq!(balance_row(&env, sku_id).await, Some((70, 0)));
    assert_eq!(ledger_count(&env, sku_id, "out").await, 0);
    let (_, detail) = inv_read(&env, &format!("/admin/inventory/out/{order_id}")).await;
    assert_eq!(detail["status"], "draft");
    env.cleanup().await;
}

#[tokio::test]
async fn inv_e_02_concurrent_stock_out_only_one_succeeds() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "E02 商品", None, &["INV-E02"]).await;
    let sku_id = skus[0];
    seed_inventory(&env, sku_id, 70).await;
    let out1 = create_out_order(&env, sku_id, 50).await;
    let out2 = create_out_order(&env, sku_id, 50).await;
    let id1 = out1["id"].as_i64().unwrap();
    let id2 = out2["id"].as_i64().unwrap();
    let (r1, r2) = tokio::join!(submit_out(&env, id1), submit_out(&env, id2));
    let results = [r1, r2];
    let ok_count = results.iter().filter(|(s, _)| *s == StatusCode::OK).count();
    let conflict_count = results
        .iter()
        .filter(|(s, body)| {
            *s == StatusCode::CONFLICT
                && matches!(
                    body["code"].as_str(),
                    Some("INSUFFICIENT_STOCK") | Some("CONCURRENT_STOCK_CHANGED")
                )
        })
        .count();
    assert_eq!(ok_count, 1, "{results:?}");
    assert_eq!(conflict_count, 1, "{results:?}");
    assert_eq!(balance_row(&env, sku_id).await, Some((20, 0)));
    assert_eq!(ledger_count(&env, sku_id, "out").await, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn inv_e_03_db_check_constraints_reject_negative_and_invalid_balance() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "E03 商品", None, &["INV-E03"]).await;
    let sku_id = skus[0];
    seed_inventory(&env, sku_id, 10).await;

    let mut tx = env.pool.begin().await.unwrap();
    let err = sqlx::query("UPDATE inventory_balance SET on_hand = -1 WHERE sku_id = $1")
        .bind(sku_id)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    let err_text = err.to_string();
    assert!(
        err_text.contains("ck_inventory_on_hand") || err_text.contains("ck_inventory_locked"),
        "expected negative stock check, got {err}"
    );
    tx.rollback().await.unwrap();
    assert_eq!(balance_row(&env, sku_id).await, Some((10, 0)));

    let err = sqlx::query("UPDATE inventory_balance SET locked = on_hand + 1 WHERE sku_id = $1")
        .bind(sku_id)
        .execute(&env.pool)
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("ck_inventory_locked"),
        "expected locked check, got {err}"
    );
    assert_eq!(balance_row(&env, sku_id).await, Some((10, 0)));

    // 陈旧的解码：ledger 幂等键唯一、单据号唯一。
    let first_ledger: (String,) =
        sqlx::query_as("SELECT idempotency_key FROM inventory_ledger LIMIT 1")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    let err = sqlx::query(
        "INSERT INTO inventory_ledger (sku_id, biz_type, change_qty, on_hand_before, on_hand_after, \
         locked_before, locked_after, doc_type, doc_no, idempotency_key, operator_name) \
         VALUES ($1, 'in', 1, 0, 1, 0, 0, 'stock_in', 'RK-DUP', $2, 'system')",
    )
    .bind(sku_id)
    .bind(&first_ledger.0)
    .execute(&env.pool)
    .await
    .unwrap_err();
    assert!(
        err.to_string().contains("uk_inventory_ledger_idem"),
        "expected idempotency unique, got {err}"
    );

    let doc_no: (String,) = sqlx::query_as("SELECT doc_no FROM stock_in_order LIMIT 1")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    let err = sqlx::query("INSERT INTO stock_in_order (doc_no, created_by) VALUES ($1, 100)")
        .bind(&doc_no.0)
        .execute(&env.pool)
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("uk_in_doc_no"),
        "expected doc_no unique, got {err}"
    );
    env.cleanup().await;
}

#[tokio::test]
async fn inv_e_04_stale_snapshot_blocks_submit_until_recalculate() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "E04 商品", None, &["INV-E04"]).await;
    let sku_id = skus[0];
    seed_inventory(&env, sku_id, 70).await;
    let (status, draft) = create_stocktake(&env, json!({ "scope": "sku", "sku_id": sku_id })).await;
    assert_eq!(status, StatusCode::OK, "{draft}");
    let order_id = draft["id"].as_i64().unwrap();
    let out = create_out_order(&env, sku_id, 5).await;
    let (status, body) = submit_out(&env, out["id"].as_i64().unwrap()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, updated) = update_stocktake(&env, order_id, sku_id, 65).await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["snapshot_stale"], true);
    assert_eq!(updated["items"][0]["diff_qty"], -5);

    let (status, body) = submit_stocktake(&env, order_id, json!({})).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "SNAPSHOT_STALE");
    assert_eq!(balance_row(&env, sku_id).await, Some((65, 0)));
    assert_eq!(ledger_count(&env, sku_id, "loss").await, 0);
    assert_eq!(ledger_count(&env, sku_id, "gain").await, 0);
    let (_, still_draft) = inv_read(&env, &format!("/admin/inventory/stocktake/{order_id}")).await;
    assert_eq!(still_draft["status"], "draft");

    let (status, recalculated) = inv_request(
        &env,
        Method::POST,
        &format!("/admin/inventory/stocktake/{order_id}/recalculate"),
        INV_STOCKTAKE,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{recalculated}");
    assert_eq!(recalculated["items"][0]["snapshot_qty"], 65);
    assert_eq!(recalculated["items"][0]["diff_qty"], 0);
    assert_eq!(recalculated["snapshot_stale"], false);
    let (status, submitted) = submit_stocktake(&env, order_id, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{submitted}");
    assert_eq!(submitted["status"], "submitted");
    assert_eq!(balance_row(&env, sku_id).await, Some((65, 0)));
    assert_eq!(ledger_count(&env, sku_id, "loss").await, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn inv_e_05_e_06_repeated_submit_is_idempotent() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "E05 商品", None, &["INV-E05"]).await;
    let sku_id = skus[0];
    let (status, created) = inv_request(
        &env,
        Method::POST,
        "/admin/inventory/in",
        INV_IN,
        Some(json!({ "items": [{ "sku_id": sku_id, "qty": 100 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let in_id = created["id"].as_i64().unwrap();
    let mut results = Vec::new();
    for _ in 0..3 {
        let (status, body) = inv_request(
            &env,
            Method::POST,
            &format!("/admin/inventory/in/{in_id}/submit"),
            INV_IN,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        results.push(body);
    }
    assert_eq!(results[0], results[1]);
    assert_eq!(results[1], results[2]);
    assert_eq!(balance_row(&env, sku_id).await, Some((100, 0)));
    assert_eq!(ledger_count(&env, sku_id, "in").await, 1);

    let out = create_out_order(&env, sku_id, 30).await;
    let out_id = out["id"].as_i64().unwrap();
    let (status, first) = submit_out(&env, out_id).await;
    assert_eq!(status, StatusCode::OK);
    for _ in 0..2 {
        let (status, body) = submit_out(&env, out_id).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["status"], "submitted");
    }
    assert_eq!(balance_row(&env, sku_id).await, Some((70, 0)));
    assert_eq!(ledger_count(&env, sku_id, "out").await, 1);
    assert_eq!(first["doc_no"], out["doc_no"]);
    env.cleanup().await;
}

#[tokio::test]
async fn inv_e_07_e_16_permissions_enforced_server_side() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "E07 商品", None, &["INV-E07"]).await;
    let sku_id = skus[0];
    seed_inventory(&env, sku_id, 50).await;
    let (_, created) = inv_request(
        &env,
        Method::POST,
        "/admin/inventory/in",
        INV_IN,
        Some(json!({ "items": [{ "sku_id": sku_id, "qty": 10 }] })),
    )
    .await;
    let in_id = created["id"].as_i64().unwrap();
    // 只读账号调用入库提交：403，不落库。
    let (status, body) = inv_request(
        &env,
        Method::POST,
        &format!("/admin/inventory/in/{in_id}/submit"),
        INV_READ,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "FORBIDDEN");
    assert_eq!(balance_row(&env, sku_id).await, Some((50, 0)));
    let (_, detail) = inv_read(&env, &format!("/admin/inventory/in/{in_id}")).await;
    assert_eq!(detail["status"], "draft");

    // 无 inventory:read 打开台账：403，不返回任何库存数据。
    let (status, body) =
        inv_request(&env, Method::GET, "/admin/inventory/balances", INV_IN, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "FORBIDDEN");
    assert!(body.get("items").is_none());

    // 出库与盘点写权限同样服务端校验。
    let (status, body) = inv_request(
        &env,
        Method::POST,
        "/admin/inventory/out",
        INV_READ,
        Some(json!({ "reason": "other", "items": [{ "sku_id": sku_id, "qty": 1 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = inv_request(
        &env,
        Method::POST,
        "/admin/inventory/stocktake",
        INV_READ,
        Some(json!({ "scope": "sku", "sku_id": sku_id })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    // 内部接口改用服务凭证，不再接受后台用户会话或 inventory:internal 权限头。
    let (status, body) = inv_request(
        &env,
        Method::POST,
        "/internal/inventory/lock",
        INV_READ,
        Some(json!({ "biz_no": "BIZ-E07", "sku_id": sku_id, "qty": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["code"], "UNAUTHORIZED");
    // 错误或缺失服务凭证同样拒绝。
    let (status, body) = internal_request(
        &env,
        Method::POST,
        "/internal/inventory/lock",
        Some("wrong-service-token"),
        Some(json!({ "biz_no": "BIZ-E07", "sku_id": sku_id, "qty": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    let (status, body) = internal_request(
        &env,
        Method::POST,
        "/internal/inventory/lock",
        None,
        Some(json!({ "biz_no": "BIZ-E07", "sku_id": sku_id, "qty": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(balance_row(&env, sku_id).await, Some((50, 0)));
    env.cleanup().await;
}

#[tokio::test]
async fn inv_e_08_e_09_invalid_qty_returns_field_errors() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "E08 商品", None, &["INV-E08"]).await;
    let sku_id = skus[0];
    for qty in [0, -5] {
        let (status, body) = inv_request(
            &env,
            Method::POST,
            "/admin/inventory/out",
            INV_OUT,
            Some(json!({ "reason": "other", "items": [{ "sku_id": sku_id, "qty": qty }] })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{qty}: {body}");
        assert_eq!(body["field"], "qty");
    }
    let (_, orders) = inv_read(&env, "/admin/inventory/out").await;
    assert_eq!(orders["total"], 0);
    // 出库原因必填。
    let (status, body) = inv_request(
        &env,
        Method::POST,
        "/admin/inventory/out",
        INV_OUT,
        Some(json!({ "reason": "未知原因", "items": [{ "sku_id": sku_id, "qty": 1 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["field"], "reason");

    seed_inventory(&env, sku_id, 10).await;
    let (status, draft) = create_stocktake(&env, json!({ "scope": "sku", "sku_id": sku_id })).await;
    assert_eq!(status, StatusCode::OK, "{draft}");
    let order_id = draft["id"].as_i64().unwrap();
    let (status, body) = update_stocktake(&env, order_id, sku_id, -1).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["field"], "actual_qty");
    let (_, detail) = inv_read(&env, &format!("/admin/inventory/stocktake/{order_id}")).await;
    assert!(detail["items"][0]["actual_qty"].is_null());
    env.cleanup().await;
}

#[tokio::test]
async fn inv_e_10_stocktake_gain_updates_balance_and_ledger() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "E10 商品", None, &["INV-E10"]).await;
    let sku_id = skus[0];
    seed_inventory(&env, sku_id, 10).await;
    let (_, draft) = create_stocktake(&env, json!({ "scope": "sku", "sku_id": sku_id })).await;
    let order_id = draft["id"].as_i64().unwrap();
    let (status, updated) = update_stocktake(&env, order_id, sku_id, 20).await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["items"][0]["diff_qty"], 10);
    let (status, submitted) = submit_stocktake(
        &env,
        order_id,
        json!({ "confirm": true, "remark": "盘盈说明" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{submitted}");
    assert_eq!(submitted["remark"], "盘盈说明");
    assert_eq!(balance_row(&env, sku_id).await, Some((20, 0)));
    let gain: Vec<Ledger> = ledger_rows(&env, sku_id)
        .await
        .into_iter()
        .filter(|row| row.biz_type == "gain")
        .collect();
    assert_eq!(gain.len(), 1);
    assert_eq!(gain[0].change_qty, 10);
    assert_eq!(gain[0].on_hand_before, 10);
    assert_eq!(gain[0].on_hand_after, 20);
    env.cleanup().await;
}

#[tokio::test]
async fn inv_d4_stocktake_non_zero_diff_requires_confirm_and_remark() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "D4 商品", None, &["INV-D4"]).await;
    let sku_id = skus[0];
    seed_inventory(&env, sku_id, 10).await;
    let (status, draft) = create_stocktake(&env, json!({ "scope": "sku", "sku_id": sku_id })).await;
    assert_eq!(status, StatusCode::OK, "{draft}");
    let order_id = draft["id"].as_i64().unwrap();
    let (status, updated) = update_stocktake(&env, order_id, sku_id, 5).await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["items"][0]["diff_qty"], -5);

    // 空对象提交：缺少 confirm → 400，不落库存/流水，单据保持草稿。
    let (status, body) = submit_stocktake(&env, order_id, json!({})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "STOCKTAKE_CONFIRM_REQUIRED");
    assert_eq!(body["field"], "confirm");
    assert_eq!(balance_row(&env, sku_id).await, Some((10, 0)));
    assert_eq!(ledger_count(&env, sku_id, "loss").await, 0);
    let (_, still_draft) = inv_read(&env, &format!("/admin/inventory/stocktake/{order_id}")).await;
    assert_eq!(still_draft["status"], "draft");

    // 仅 confirm 无备注 → 400。
    let (status, body) = submit_stocktake(&env, order_id, json!({ "confirm": true })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "STOCKTAKE_REMARK_REQUIRED");
    assert_eq!(body["field"], "remark");
    assert_eq!(balance_row(&env, sku_id).await, Some((10, 0)));

    // 空白备注同样拒绝。
    let (status, body) =
        submit_stocktake(&env, order_id, json!({ "confirm": true, "remark": "   " })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "STOCKTAKE_REMARK_REQUIRED");

    // confirm + 备注齐全后提交成功。
    let (status, submitted) = submit_stocktake(
        &env,
        order_id,
        json!({ "confirm": true, "remark": "盘亏确认" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{submitted}");
    assert_eq!(submitted["status"], "submitted");
    assert_eq!(submitted["remark"], "盘亏确认");
    assert_eq!(balance_row(&env, sku_id).await, Some((5, 0)));
    assert_eq!(ledger_count(&env, sku_id, "loss").await, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn inv_e_11_locked_stock_cannot_be_used_by_stock_out() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "E11 商品", None, &["INV-E11"]).await;
    let sku_id = skus[0];
    seed_inventory(&env, sku_id, 100).await;
    let (status, locked) = internal_lock(&env, "BIZ-E11", sku_id, 100).await;
    assert_eq!(status, StatusCode::OK, "{locked}");
    assert_eq!(locked["available"], 0);
    let out = create_out_order(&env, sku_id, 1).await;
    let (status, body) = submit_out(&env, out["id"].as_i64().unwrap()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "INSUFFICIENT_STOCK");
    assert_eq!(body["details"]["available"], 0);
    assert_eq!(balance_row(&env, sku_id).await, Some((100, 100)));
    env.cleanup().await;
}

#[tokio::test]
async fn inv_e_12_e_19_stocktake_draft_lock_blocks_second_draft() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "E12 商品", None, &["INV-E12A"]).await;
    let sku_id = skus[0];
    let (status, first) = create_stocktake(&env, json!({ "scope": "sku", "sku_id": sku_id })).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let (status, second) =
        create_stocktake(&env, json!({ "scope": "sku", "sku_id": sku_id })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{second}");
    assert_eq!(second["code"], "STOCKTAKE_DRAFT_EXISTS");
    let orders: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM stocktake_order")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(orders, 1);
    let locks: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM stocktake_draft_sku")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(locks, 1);

    // INV-E-19：全盘草稿已含 SKU-A，再新建按该 SKU 圈选的草稿 → 409，锁表仍仅 1 条。
    env.cleanup().await;

    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "E19 商品", None, &["INV-E19"]).await;
    let sku_id = skus[0];
    let (status, all_draft) = create_stocktake(&env, json!({ "scope": "all" })).await;
    assert_eq!(status, StatusCode::OK, "{all_draft}");
    assert_eq!(all_draft["scope"], "all");
    let (status, conflict) =
        create_stocktake(&env, json!({ "scope": "sku", "sku_ids": [sku_id] })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{conflict}");
    assert_eq!(conflict["code"], "STOCKTAKE_DRAFT_EXISTS");
    let orders: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM stocktake_order")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(orders, 1);
    let locks: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM stocktake_draft_sku")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(locks, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn inv_e_13_submitted_stock_in_cannot_be_edited_or_deleted() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "E13 商品", None, &["INV-E13"]).await;
    let sku_id = skus[0];
    let order = seed_inventory(&env, sku_id, 100).await;
    let order_id = order["id"].as_i64().unwrap();
    let (status, body) = inv_request(
        &env,
        Method::PATCH,
        &format!("/admin/inventory/in/{order_id}"),
        INV_IN,
        Some(json!({ "remark": "篡改" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "DOC_NOT_DRAFT");
    let (status, body) = inv_request(
        &env,
        Method::DELETE,
        &format!("/admin/inventory/in/{order_id}"),
        INV_IN,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "DOC_NOT_DRAFT");
    let (_, detail) = inv_read(&env, &format!("/admin/inventory/in/{order_id}")).await;
    assert_eq!(detail["status"], "submitted");
    assert!(detail["remark"].is_null());
    assert_eq!(balance_row(&env, sku_id).await, Some((100, 0)));
    assert_eq!(ledger_count(&env, sku_id, "in").await, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn inv_e_14_concurrent_submit_same_order_only_applies_once() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "E14 商品", None, &["INV-E14"]).await;
    let sku_id = skus[0];
    let (_, created) = inv_request(
        &env,
        Method::POST,
        "/admin/inventory/in",
        INV_IN,
        Some(json!({ "items": [{ "sku_id": sku_id, "qty": 100 }] })),
    )
    .await;
    let order_id = created["id"].as_i64().unwrap();
    let uri = format!("/admin/inventory/in/{order_id}/submit");
    let (r1, r2) = tokio::join!(
        inv_request(&env, Method::POST, &uri, INV_IN, None),
        inv_request(&env, Method::POST, &uri, INV_IN, None)
    );
    assert_eq!(r1.0, StatusCode::OK, "{:?}", r1.1);
    assert_eq!(r2.0, StatusCode::OK, "{:?}", r2.1);
    assert_eq!(r1.1["doc_no"], r2.1["doc_no"]);
    assert_eq!(balance_row(&env, sku_id).await, Some((100, 0)));
    assert_eq!(ledger_count(&env, sku_id, "in").await, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn inv_e_15_repeated_release_returns_original_result() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "E15 商品", None, &["INV-E15"]).await;
    let sku_id = skus[0];
    seed_inventory(&env, sku_id, 50).await;
    let (status, _) = internal_lock(&env, "BIZ-E15", sku_id, 20).await;
    assert_eq!(status, StatusCode::OK);
    let payload = json!({
        "biz_no": "BIZ-E15",
        "sku_id": sku_id,
        "qty": 20,
        "idempotency_key": format!("release:BIZ-E15:{sku_id}")
    });
    let (status, first) = inv_internal(&env, "/internal/inventory/release", payload.clone()).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let (status, second) = inv_internal(&env, "/internal/inventory/release", payload).await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(first, second);
    assert_eq!(balance_row(&env, sku_id).await, Some((50, 0)));
    assert_eq!(ledger_count(&env, sku_id, "unlock").await, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn inv_e_17_expired_drafts_cleaned_and_return_doc_expired() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "E17 商品", None, &["INV-E17"]).await;
    let sku_id = skus[0];
    let submitted = seed_inventory(&env, sku_id, 100).await;
    let submitted_id = submitted["id"].as_i64().unwrap();

    let (status, draft) = inv_request(
        &env,
        Method::POST,
        "/admin/inventory/in",
        INV_IN,
        Some(json!({ "items": [{ "sku_id": sku_id, "qty": 5 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{draft}");
    let draft_id = draft["id"].as_i64().unwrap();
    sqlx::query("UPDATE stock_in_order SET created_at = '2026-11-01T00:00:00Z' WHERE id = $1")
        .bind(draft_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, body) = inv_read(&env, &format!("/admin/inventory/in/{draft_id}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "DOC_EXPIRED");
    let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM stock_in_order WHERE id = $1")
        .bind(draft_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(remaining, 0);

    // 超期草稿提交同样返回 DOC_EXPIRED 并清理。
    let (_, draft2) = inv_request(
        &env,
        Method::POST,
        "/admin/inventory/in",
        INV_IN,
        Some(json!({ "items": [{ "sku_id": sku_id, "qty": 5 }] })),
    )
    .await;
    let draft2_id = draft2["id"].as_i64().unwrap();
    sqlx::query("UPDATE stock_in_order SET created_at = '2026-11-01T00:00:00Z' WHERE id = $1")
        .bind(draft2_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, body) = inv_request(
        &env,
        Method::POST,
        &format!("/admin/inventory/in/{draft2_id}/submit"),
        INV_IN,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "DOC_EXPIRED");

    // 超期盘点草稿清理时释放 sku 锁。
    let (_, pd) = create_stocktake(&env, json!({ "scope": "sku", "sku_id": sku_id })).await;
    let pd_id = pd["id"].as_i64().unwrap();
    sqlx::query("UPDATE stocktake_order SET created_at = '2026-11-01T00:00:00Z' WHERE id = $1")
        .bind(pd_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, body) = inv_read(&env, &format!("/admin/inventory/stocktake/{pd_id}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "DOC_EXPIRED");
    let locks: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM stocktake_draft_sku")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(locks, 0);

    // 已提交单据不受清理影响。
    let (status, detail) = inv_read(&env, &format!("/admin/inventory/in/{submitted_id}")).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["status"], "submitted");
    assert_eq!(balance_row(&env, sku_id).await, Some((100, 0)));
    env.cleanup().await;
}

#[tokio::test]
async fn inv_e_18_ledger_older_than_two_years_not_returned() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "E18 商品", None, &["INV-E18"]).await;
    let sku_id = skus[0];
    seed_inventory(&env, sku_id, 10).await;
    sqlx::query(
        "UPDATE inventory_ledger SET created_at = '2023-12-01T00:00:00Z' WHERE sku_id = $1",
    )
    .bind(sku_id)
    .execute(&env.pool)
    .await
    .unwrap();
    let (status, body) = inv_read(
        &env,
        "/admin/inventory/ledger?from=2023-11-01T00:00:00Z&to=2023-12-31T00:00:00Z",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total"], 0);
    assert_eq!(body["items"].as_array().unwrap().len(), 0);
    assert_eq!(body["retention_notice"], "仅保留近 2 年");

    let (status, recent) = inv_read(&env, "/admin/inventory/ledger").await;
    assert_eq!(status, StatusCode::OK, "{recent}");
    assert_eq!(recent["total"], 0);

    // 超过 2 年的单据同样不可查询。
    sqlx::query("UPDATE stock_in_order SET created_at = '2023-12-01T00:00:00Z'")
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, list) = inv_read(&env, "/admin/inventory/in").await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], 0);
    let (status, body) = inv_read(&env, "/admin/inventory/in/1").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "DOC_ARCHIVED");
    env.cleanup().await;
}

#[tokio::test]
async fn inv_e_20_e_21_initial_stock_concurrency_and_validation() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (product_id, skus) =
        create_inventory_product(&env, "E20 商品", None, &["INV-E20A", "INV-E20B"]).await;
    let sku_id = skus[0];
    let payload = json!({
        "product_id": product_id,
        "sku_id": sku_id,
        "qty": 12,
        "idempotency_key": format!("initial:{product_id}")
    });
    let (r1, r2) = tokio::join!(
        inv_internal(&env, "/internal/inventory/initial-stock", payload.clone()),
        inv_internal(&env, "/internal/inventory/initial-stock", payload.clone())
    );
    assert_eq!(r1.0, StatusCode::OK, "{:?}", r1.1);
    assert_eq!(r2.0, StatusCode::OK, "{:?}", r2.1);
    assert_eq!(r1.1["ledger_id"], r2.1["ledger_id"]);
    let (status, third) = inv_internal(&env, "/internal/inventory/initial-stock", payload).await;
    assert_eq!(status, StatusCode::OK, "{third}");
    assert_eq!(third["ledger_id"], r1.1["ledger_id"]);
    assert_eq!(balance_row(&env, sku_id).await, Some((12, 0)));
    let orders: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM stock_in_order WHERE source_type = 'initial' AND source_id = $1",
    )
    .bind(product_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let ledger_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_ledger WHERE sku_id = $1 AND biz_type = 'initial'",
    )
    .bind(sku_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(orders, 1);
    assert_eq!(ledger_count, 1);

    // qty 0 / 1000 → 400 INVALID_QTY。
    for qty in [0, 1000] {
        let (status, body) = inv_internal(
            &env,
            "/internal/inventory/initial-stock",
            json!({
                "product_id": product_id,
                "sku_id": sku_id,
                "qty": qty,
                "idempotency_key": format!("initial:{product_id}")
            }),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{qty}: {body}");
        assert_eq!(body["code"], "INVALID_QTY");
    }
    // SKU 不属于该商品 → 409 SKU_PRODUCT_MISMATCH。
    let other_sku = skus[1];
    let (other_product, _) =
        create_inventory_product(&env, "E21 他商品", None, &["INV-E21X"]).await;
    let (status, body) = inv_internal(
        &env,
        "/internal/inventory/initial-stock",
        json!({
            "product_id": other_product,
            "sku_id": other_sku,
            "qty": 2,
            "idempotency_key": format!("initial:{other_product}")
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "SKU_PRODUCT_MISMATCH");
    let (status, body) = inv_internal(
        &env,
        "/internal/inventory/initial-stock",
        json!({
            "product_id": product_id,
            "sku_id": 999999,
            "qty": 2,
            "idempotency_key": format!("initial:{product_id}")
        }),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "SKU_NOT_FOUND");
    let orders_other: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM stock_in_order WHERE source_type = 'initial' AND source_id = $1",
    )
    .bind(other_product)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(orders_other, 0);
    assert_eq!(balance_row(&env, sku_id).await, Some((12, 0)));
    env.cleanup().await;
}

#[tokio::test]
async fn inv_internal_idempotency_conflict_and_insufficient_details() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, skus) = create_inventory_product(&env, "内部契约商品", None, &["INV-INT"]).await;
    let sku_id = skus[0];
    seed_inventory(&env, sku_id, 30).await;

    let (status, body) = inv_internal(
        &env,
        "/internal/inventory/lock",
        json!({
            "biz_no": "BIZ-KEY",
            "sku_id": sku_id,
            "qty": 10,
            "idempotency_key": "lock:OTHER:1"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "IDEMPOTENCY_CONFLICT");

    let (status, body) = internal_lock(&env, "BIZ-OVER", sku_id, 31).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "INSUFFICIENT_STOCK");
    assert_eq!(body["details"]["available"], 30);

    // 扣减不得超过该业务单已锁数量。
    let (status, _) = internal_lock(&env, "BIZ-LOCK10", sku_id, 10).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = inv_internal(
        &env,
        "/internal/inventory/deduct",
        json!({ "biz_no": "BIZ-LOCK10", "sku_id": sku_id, "qty": 11 }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "INSUFFICIENT_STOCK");
    assert_eq!(balance_row(&env, sku_id).await, Some((30, 10)));
    env.cleanup().await;
}

#[tokio::test]
async fn inventory_migration_down_then_up_reversible() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let migrations_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("migrations");
    let down = std::fs::read_to_string(
        migrations_dir.join("20261224120000_create_inventory_module.down.sql"),
    )
    .unwrap();
    let up = std::fs::read_to_string(
        migrations_dir.join("20261224120000_create_inventory_module.up.sql"),
    )
    .unwrap();
    let mut conn = env.pool.acquire().await.unwrap();
    sqlx::raw_sql(&down).execute(&mut *conn).await.unwrap();
    let balance_reg: Option<String> =
        sqlx::query_scalar("SELECT to_regclass('inventory_balance')::text")
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    assert!(balance_reg.is_none());
    let ledger_reg: Option<String> =
        sqlx::query_scalar("SELECT to_regclass('inventory_ledger')::text")
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    assert!(ledger_reg.is_none());
    sqlx::raw_sql(&up).execute(&mut *conn).await.unwrap();
    let balance_reg: Option<String> =
        sqlx::query_scalar("SELECT to_regclass('inventory_balance')::text")
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    assert!(balance_reg.is_some());
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT tablename FROM pg_tables WHERE schemaname = current_schema() \
         AND (tablename LIKE 'inventory_%' OR tablename LIKE 'stock_in_%' \
              OR tablename LIKE 'stock_out_%' OR tablename LIKE 'stocktake_%') \
         ORDER BY tablename",
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap();
    assert_eq!(tables.len(), 10);
    env.cleanup().await;
}

mod perf_batch2_tests {
    use super::*;
    use chrono::{DateTime, Duration as ChronoDuration, SecondsFormat, Utc};
    use shop_domain::inventory::{
        InventoryBalanceQuery, InventoryLedgerItem, InventoryLedgerListResponse,
        InventoryLedgerQuery, LEDGER_RETENTION_DAYS,
    };
    use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
    use sqlx::{Postgres, QueryBuilder};
    use std::str::FromStr;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// 查询 pg_stat_statements 扩展实际所在 schema 并返回带双引号限定的视图名。
    /// 不能用 to_regclass('pg_stat_statements')：TestEnv 连接的 search_path 被设为独立测试 schema，
    /// 未把 public 放入 search_path 时会把已安装的扩展误判为不存在。
    async fn pg_stat_statements_qualified_view(pool: &sqlx::PgPool) -> Option<String> {
        let schema: Option<String> = sqlx::query_scalar(
            "SELECT n.nspname FROM pg_catalog.pg_extension e \
             JOIN pg_catalog.pg_namespace n ON n.oid = e.extnamespace \
             WHERE e.extname = 'pg_stat_statements'",
        )
        .fetch_optional(pool)
        .await
        .expect("query pg_catalog.pg_extension for pg_stat_statements");
        schema.map(|s| format!("\"{}\".pg_stat_statements", s.replace('"', "\"\"")))
    }

    struct P22FixedClock;

    impl shop_domain::product::Clock for P22FixedClock {
        fn now(&self) -> DateTime<Utc> {
            fixed_now()
        }
    }

    async fn wait_pool_idle(pool: &sqlx::PgPool, expected: usize, ctx: &str) {
        for _ in 0..100 {
            if pool.num_idle() == expected {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert_eq!(
            pool.num_idle(),
            expected,
            "pool num_idle did not reach expected value for {ctx}"
        );
    }

    fn summary_key(
        s: &shop_domain::inventory::InventorySummary,
    ) -> (i64, i64, i64, i64, i64, i64, i32) {
        (
            s.sku_count,
            s.on_hand_total,
            s.locked_total,
            s.available_total,
            s.low_stock_count,
            s.zero_stock_count,
            s.low_stock_threshold,
        )
    }
    #[derive(Debug, sqlx::FromRow)]
    struct GtLedger {
        id: i64,
        sku_id: i64,
        sku_code: Option<String>,
        product_name: Option<String>,
        spec_text: Option<String>,
        biz_type: String,
        change_qty: i32,
        on_hand_before: i32,
        on_hand_after: i32,
        locked_before: i32,
        locked_after: i32,
        doc_type: String,
        doc_no: String,
        idempotency_key: String,
        operator_id: Option<i64>,
        operator_name: String,
        created_at: DateTime<Utc>,
    }

    fn assert_gt_eq(item: &InventoryLedgerItem, g: &GtLedger) {
        assert_eq!(item.id, g.id);
        assert_eq!(item.sku_id, g.sku_id);
        assert_eq!(item.sku_code, g.sku_code);
        assert_eq!(item.product_name, g.product_name);
        assert_eq!(item.spec_text, g.spec_text);
        assert_eq!(item.biz_type, g.biz_type);
        assert_eq!(item.change_qty, g.change_qty);
        assert_eq!(item.on_hand_before, g.on_hand_before);
        assert_eq!(item.on_hand_after, g.on_hand_after);
        assert_eq!(item.locked_before, g.locked_before);
        assert_eq!(item.locked_after, g.locked_after);
        assert_eq!(item.doc_type, g.doc_type);
        assert_eq!(item.doc_no, g.doc_no);
        assert_eq!(item.idempotency_key, g.idempotency_key);
        assert_eq!(item.operator_id, g.operator_id);
        assert_eq!(item.operator_name, g.operator_name);
        assert_eq!(item.created_at, g.created_at);
    }

    fn push_gt_filters(qb: &mut QueryBuilder<'_, Postgres>, q: &InventoryLedgerQuery) {
        if let Some(sku_id) = q.sku_id {
            qb.push(" AND l.sku_id = ").push_bind(sku_id);
        }
        if let Some(bt) = q
            .biz_type
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            qb.push(" AND l.biz_type = ").push_bind(bt.to_string());
        }
        if let Some(from) = q.from {
            qb.push(" AND l.created_at >= ").push_bind(from);
        }
        if let Some(to) = q.to {
            qb.push(" AND l.created_at <= ").push_bind(to);
        }
    }

    async fn gt_count(pool: &sqlx::PgPool, cutoff: DateTime<Utc>, q: &InventoryLedgerQuery) -> i64 {
        let mut qb = QueryBuilder::<Postgres>::new(
            "SELECT COUNT(*) FROM inventory_ledger l WHERE l.created_at >= ",
        );
        qb.push_bind(cutoff);
        push_gt_filters(&mut qb, q);
        qb.build_query_scalar::<i64>()
            .fetch_one(pool)
            .await
            .unwrap()
    }

    async fn gt_select(
        pool: &sqlx::PgPool,
        cutoff: DateTime<Utc>,
        q: &InventoryLedgerQuery,
        order_by: &str,
    ) -> Vec<GtLedger> {
        let mut qb = QueryBuilder::<Postgres>::new(
            "SELECT l.id, l.sku_id, s.code AS sku_code, p.name AS product_name, s.spec_text, \
                    l.biz_type, l.change_qty, l.on_hand_before, l.on_hand_after, \
                    l.locked_before, l.locked_after, l.doc_type, l.doc_no, \
                    l.idempotency_key, l.operator_id, l.operator_name, l.created_at \
             FROM inventory_ledger l \
             LEFT JOIN sku s ON s.id = l.sku_id \
             LEFT JOIN product p ON p.id = s.product_id \
             WHERE l.created_at >= ",
        );
        qb.push_bind(cutoff);
        push_gt_filters(&mut qb, q);
        let page = q.page.unwrap_or(1) as i64;
        let ps = q.page_size.unwrap_or(20) as i64;
        qb.push(format!(" ORDER BY {order_by} LIMIT "))
            .push_bind(ps)
            .push(" OFFSET ")
            .push_bind((page - 1) * ps);
        qb.build_query_as::<GtLedger>()
            .fetch_all(pool)
            .await
            .unwrap()
    }

    #[allow(clippy::too_many_arguments)]
    async fn insert_raw_ledger(
        pool: &sqlx::PgPool,
        explicit_id: Option<i64>,
        sku_id: i64,
        biz_type: &str,
        created_at: DateTime<Utc>,
        tag: &str,
    ) {
        if let Some(id) = explicit_id {
            sqlx::query(
                "INSERT INTO inventory_ledger \
                 (id, sku_id, biz_type, change_qty, on_hand_before, on_hand_after, locked_before, locked_after, \
                  doc_type, doc_no, idempotency_key, operator_id, operator_name, created_at) \
                 VALUES ($1, $2, $3, 1, 100, 101, 0, 0, 'manual', $4, $5, 1, 'tester', $6)",
            )
            .bind(id)
            .bind(sku_id)
            .bind(biz_type)
            .bind(format!("DOC-{tag}"))
            .bind(format!("idem-{tag}"))
            .bind(created_at)
            .execute(pool)
            .await
            .unwrap();
        } else {
            sqlx::query(
                "INSERT INTO inventory_ledger \
                 (sku_id, biz_type, change_qty, on_hand_before, on_hand_after, locked_before, locked_after, \
                  doc_type, doc_no, idempotency_key, operator_id, operator_name, created_at) \
                 VALUES ($1, $2, 1, 100, 101, 0, 0, 'manual', $3, $4, 1, 'tester', $5)",
            )
            .bind(sku_id)
            .bind(biz_type)
            .bind(format!("DOC-{tag}"))
            .bind(format!("idem-{tag}"))
            .bind(created_at)
            .execute(pool)
            .await
            .unwrap();
        }
    }

    fn ledger_uri(q: &InventoryLedgerQuery) -> String {
        let mut parts = vec![
            format!("page={}", q.page.unwrap_or(1)),
            format!("page_size={}", q.page_size.unwrap_or(20)),
        ];
        if let Some(sku) = q.sku_id {
            parts.push(format!("sku_id={sku}"));
        }
        if let Some(bt) = &q.biz_type {
            parts.push(format!("biz_type={bt}"));
        }
        if let Some(from) = q.from {
            parts.push(format!(
                "from={}",
                from.to_rfc3339_opts(SecondsFormat::Micros, true)
            ));
        }
        if let Some(to) = q.to {
            parts.push(format!(
                "to={}",
                to.to_rfc3339_opts(SecondsFormat::Micros, true)
            ));
        }
        format!("/admin/inventory/ledger?{}", parts.join("&"))
    }

    #[tokio::test]
    async fn perf21_ledger_same_microsecond_order_and_ground_truth_across_pages() {
        if !require_env() {
            return;
        }
        let env = TestEnv::new().await.unwrap();
        let (_pid, skus) =
            create_inventory_product(&env, "P21 排序商品", None, &["P21-A", "P21-B"]).await;
        seed_inventory(&env, skus[0], 50).await;
        let base_ts = fixed_now() - ChronoDuration::hours(1);
        let biz_cycle = ["in", "out", "lock", "gain", "loss"];

        // Group A: 23 rows sharing exact microsecond timestamp `base_ts`, explicit non-monotonic ids
        // so insertion order != id DESC within tie group.
        let tie_ts = [base_ts, base_ts + ChronoDuration::microseconds(1)];
        let mut seq_id: i64 = 700_000_000;
        for (gi, ts) in tie_ts.iter().enumerate() {
            let count = if gi == 0 { 23 } else { 19 };
            for k in 0..count {
                seq_id += 37; // step by non-1 id to make id order differ from insertion order
                let sku = skus[k % skus.len()];
                let bt = biz_cycle[(k + gi) % biz_cycle.len()];
                insert_raw_ledger(
                    &env.pool,
                    Some(seq_id),
                    sku,
                    bt,
                    *ts,
                    &format!("tie-{gi}-{k}"),
                )
                .await;
            }
        }
        // Plus rows with sequence-generated ids at base_ts - 1us and base_ts + 2us
        for k in 0..5 {
            insert_raw_ledger(
                &env.pool,
                None,
                skus[0],
                "in",
                base_ts - ChronoDuration::microseconds(1),
                &format!("pre-{k}"),
            )
            .await;
            insert_raw_ledger(
                &env.pool,
                None,
                skus[1],
                "out",
                base_ts + ChronoDuration::microseconds(2),
                &format!("post-{k}"),
            )
            .await;
        }

        let cutoff = fixed_now() - ChronoDuration::days(LEDGER_RETENTION_DAYS);
        let ps = 7u32; // small page size cutting straight through 23-row and 19-row tie groups
        let total_pages = 9; // covers beyond-last page too

        let mut all_items: Vec<InventoryLedgerItem> = Vec::new();
        let mut old_order_all_ids: Vec<i64> = Vec::new();
        let mut filtered_items: Vec<InventoryLedgerItem> = Vec::new();

        for page in 1..=total_pages {
            let q = InventoryLedgerQuery {
                page: Some(page),
                page_size: Some(ps),
                ..Default::default()
            };
            let resp: InventoryLedgerListResponse =
                env.inventory_service.list_ledger(q.clone()).await.unwrap();
            let (status, http_body) = inv_read(&env, &ledger_uri(&q)).await;
            assert_eq!(status, StatusCode::OK, "{http_body}");
            assert_eq!(http_body, serde_json::to_value(&resp).unwrap());
            assert!(http_body.get("retention_notice").is_none());

            let gt_total = gt_count(&env.pool, cutoff, &q).await;
            assert_eq!(resp.total, gt_total);
            assert_eq!(resp.page, page);
            assert_eq!(resp.page_size, ps);
            let offset = (page as i64 - 1) * ps as i64;
            assert_eq!(
                resp.has_more,
                (offset + resp.items.len() as i64) < resp.total
            );

            let gt_rows = gt_select(&env.pool, cutoff, &q, "l.created_at DESC, l.id DESC").await;
            assert_eq!(resp.items.len(), gt_rows.len());
            for (item, g) in resp.items.iter().zip(gt_rows.iter()) {
                assert_gt_eq(item, g);
            }

            let old_gt = gt_select(&env.pool, cutoff, &q, "l.id DESC").await;
            for r in &old_gt {
                old_order_all_ids.push(r.id);
            }
            all_items.extend(resp.items.clone());
        }

        // Unique, complete across pages (1 seed + 23 + 19 tie rows + 5 + 5 adjacent timestamp rows)
        assert_eq!(all_items.len() as i64, 53);
        let unique: std::collections::HashSet<i64> = all_items.iter().map(|i| i.id).collect();
        assert_eq!(unique.len(), all_items.len());

        // Overall order matches (created_at DESC, id DESC), and test data genuinely distinguishes it from old id DESC
        for w in all_items.windows(2) {
            assert!(w[0].created_at >= w[1].created_at);
            if w[0].created_at == w[1].created_at {
                assert!(w[0].id > w[1].id);
            }
        }
        let new_ids: Vec<i64> = all_items.iter().map(|i| i.id).collect();
        assert_ne!(
            new_ids, old_order_all_ids,
            "test fixture must include id/timestamp discordance to distinguish orderings"
        );

        // Key requirement: within each exact-microsecond group, relative order is IDENTICAL to old ORDER BY id DESC
        let mut idx = 0;
        while idx < all_items.len() {
            let ts = all_items[idx].created_at;
            let start = idx;
            while idx < all_items.len() && all_items[idx].created_at == ts {
                idx += 1;
            }
            let group_ids: Vec<i64> = all_items[start..idx].iter().map(|i| i.id).collect();
            let old_group_ids: Vec<i64> = sqlx::query_scalar(
                "SELECT id FROM inventory_ledger l WHERE created_at = $1 ORDER BY l.id DESC",
            )
            .bind(ts)
            .fetch_all(&env.pool)
            .await
            .unwrap();
            assert_eq!(
                group_ids, old_group_ids,
                "same-microsecond order must equal pre-change ORDER BY id DESC"
            );
        }

        // Filtered ground truth: sku + biz_type + from/to
        for filter in [
            InventoryLedgerQuery {
                sku_id: Some(skus[0]),
                page: Some(2),
                page_size: Some(4),
                ..Default::default()
            },
            InventoryLedgerQuery {
                biz_type: Some("lock".into()),
                page: Some(1),
                page_size: Some(6),
                ..Default::default()
            },
            InventoryLedgerQuery {
                from: Some(base_ts),
                to: Some(base_ts + ChronoDuration::microseconds(1)),
                page: Some(1),
                page_size: Some(5),
                ..Default::default()
            },
        ] {
            let resp = env
                .inventory_service
                .list_ledger(filter.clone())
                .await
                .unwrap();
            let gt_total = gt_count(&env.pool, cutoff, &filter).await;
            let gt_rows =
                gt_select(&env.pool, cutoff, &filter, "l.created_at DESC, l.id DESC").await;
            assert_eq!(resp.total, gt_total);
            let offset =
                (filter.page.unwrap_or(1) as i64 - 1) * filter.page_size.unwrap_or(20) as i64;
            assert_eq!(
                resp.has_more,
                (offset + resp.items.len() as i64) < resp.total
            );
            assert_eq!(resp.items.len(), gt_rows.len());
            for (i, g) in resp.items.iter().zip(gt_rows.iter()) {
                assert_gt_eq(i, g);
            }
            filtered_items.extend(resp.items);
        }
        assert!(!filtered_items.is_empty());

        // Confirm actual emitted SQL in pg_stat_statements uses deferred join inner narrow ORDER BY + LIMIT and outer sort.
        // pg_stat_statements 未安装（如未预加载/未 CREATE EXTENSION 的 CI 环境）时跳过该断言并输出说明，不报 42P01。
        if let Some(pss_view) = pg_stat_statements_qualified_view(&env.pool).await {
            let sql_matches: i64 = sqlx::query_scalar(&format!(
                "SELECT COUNT(*)::bigint FROM {pss_view} \
                 WHERE dbid = (SELECT oid FROM pg_database WHERE datname = current_database()) \
                   AND query LIKE '%SELECT l.id, l.created_at%FROM inventory_ledger l%ORDER BY l.created_at DESC, l.id DESC LIMIT%' \
                   AND query LIKE '%AS page JOIN inventory_ledger l ON l.id = page.id%LEFT JOIN sku s ON s.id = l.sku_id%ORDER BY l.created_at DESC, l.id DESC%'"
            ))
            .fetch_one(&env.pool)
            .await
            .unwrap();
            assert!(
                sql_matches >= 1,
                "expected deferred join ORDER BY SQL observed in pg_stat_statements"
            );
        } else {
            eprintln!(
                "SKIP pg_stat_statements SQL assertion in perf21_ledger_same_microsecond_order_and_ground_truth_across_pages: pg_stat_statements extension is not installed"
            );
        }

        // Also assert index exists on this test schema after TestEnv migrations and old indexes retained
        let index_names: Vec<String> = sqlx::query_scalar(
            "SELECT indexname FROM pg_indexes WHERE schemaname = current_schema() AND tablename = 'inventory_ledger'",
        )
        .fetch_all(&env.pool)
        .await
        .unwrap();
        for expected in [
            "idx_inventory_ledger_created_id",
            "idx_inventory_ledger_sku_created_id",
            "idx_ledger_created",
            "idx_ledger_sku_created",
            "idx_inventory_ledger_biz_time",
            "idx_ledger_doc",
        ] {
            assert!(
                index_names.iter().any(|n| n == expected),
                "missing index {expected} in {index_names:?}"
            );
        }

        env.cleanup().await;
    }

    #[tokio::test]
    async fn perf21_retention_notice_trigger_and_text_unchanged() {
        if !require_env() {
            return;
        }
        let env = TestEnv::new().await.unwrap();
        let (_pid, skus) =
            create_inventory_product(&env, "P21 保留期商品", None, &["P21-R1"]).await;
        seed_inventory(&env, skus[0], 10).await;
        let cutoff = fixed_now() - ChronoDuration::days(LEDGER_RETENTION_DAYS);
        insert_raw_ledger(
            &env.pool,
            None,
            skus[0],
            "in",
            cutoff + ChronoDuration::seconds(5),
            "inside",
        )
        .await;
        insert_raw_ledger(
            &env.pool,
            None,
            skus[0],
            "in",
            cutoff - ChronoDuration::days(1),
            "outside",
        )
        .await;

        let cases = [
            // (from, to, expected_notice)
            (None, None, false),
            (Some(cutoff), None, false),
            (Some(cutoff - ChronoDuration::microseconds(1)), None, true),
            (None, Some(cutoff), false),
            (None, Some(cutoff - ChronoDuration::seconds(1)), true),
            (
                Some(cutoff - ChronoDuration::days(5)),
                Some(fixed_now()),
                true,
            ),
        ];
        for (from, to, expected) in cases {
            let q = InventoryLedgerQuery {
                from,
                to,
                page: Some(1),
                page_size: Some(20),
                ..Default::default()
            };
            let (status, body) = inv_read(&env, &ledger_uri(&q)).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            if expected {
                assert_eq!(
                    body["retention_notice"], "仅保留近 2 年",
                    "case from={from:?} to={to:?}"
                );
            } else {
                assert!(
                    body.get("retention_notice").is_none(),
                    "no notice expected for {from:?}/{to:?}, got {body}"
                );
            }
            // 保留期外数据永不返回
            let gt = gt_count(&env.pool, cutoff, &q).await;
            assert_eq!(body["total"], gt);
            for it in body["items"].as_array().unwrap() {
                assert!(it["doc_no"].as_str().unwrap() != "DOC-outside");
            }
        }
        let (status, empty_body) = inv_read(
            &env,
            &format!(
                "/admin/inventory/ledger?to={}",
                (cutoff - ChronoDuration::seconds(1)).to_rfc3339_opts(SecondsFormat::Micros, true)
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(empty_body["total"], 0);
        assert_eq!(empty_body["items"].as_array().unwrap().len(), 0);
        assert!(!empty_body["has_more"].as_bool().unwrap());

        env.cleanup().await;
    }

    #[tokio::test]
    async fn perf21_summary_cache_lags_items_total_live_and_expires_after_10s() {
        if !require_env() {
            return;
        }
        let env = TestEnv::new().await.unwrap();
        let (_pid, skus) =
            create_inventory_product(&env, "P21 汇总商品", None, &["P21-SA", "P21-SB"]).await;
        seed_inventory(&env, skus[0], 100).await;
        seed_inventory(&env, skus[1], 100).await;

        let ground_truth_summary = |pool: sqlx::PgPool| async move {
            sqlx::query_as::<_, (i64, i64, i64)>(
                "SELECT COUNT(*)::bigint, \
                        COALESCE(SUM(COALESCE(b.on_hand, 0)), 0)::bigint, \
                        COALESCE(SUM(COALESCE(b.on_hand, 0) - COALESCE(b.locked, 0)), 0)::bigint \
                 FROM sku s LEFT JOIN inventory_balance b ON b.sku_id = s.id \
                 WHERE s.deleted_at IS NULL",
            )
            .fetch_one(&pool)
            .await
            .unwrap()
        };

        let default_q = InventoryBalanceQuery {
            page: Some(1),
            page_size: Some(20),
            ..Default::default()
        };
        let r1 = env
            .inventory_service
            .list_balances(default_q.clone())
            .await
            .unwrap();
        let gt0 = ground_truth_summary(env.pool.clone()).await;
        assert_eq!(
            (
                r1.summary.sku_count,
                r1.summary.on_hand_total,
                r1.summary.available_total
            ),
            gt0
        );
        assert_eq!(r1.total, 2);

        // 直接改库（绕过服务）：on_hand + 500，缓存期内 summary 不变但 items 实时
        sqlx::query("UPDATE inventory_balance SET on_hand = on_hand + 500 WHERE sku_id = $1")
            .bind(skus[0])
            .execute(&env.pool)
            .await
            .unwrap();

        let r2 = env
            .inventory_service
            .list_balances(default_q.clone())
            .await
            .unwrap();
        assert_eq!(
            summary_key(&r2.summary),
            summary_key(&r1.summary),
            "summary must be cached within TTL"
        );
        let item_a = r2.items.iter().find(|i| i.sku_id == skus[0]).unwrap();
        assert_eq!(item_a.on_hand, 600);
        assert_eq!(item_a.available, 600);

        // 新增 SKU 入库 -> total 实时 +1，summary.sku_count 仍旧值
        let (_pid2, skus2) =
            create_inventory_product(&env, "P21 汇总新增商品", None, &["P21-SC"]).await;
        seed_inventory(&env, skus2[0], 10).await;
        let r3 = env
            .inventory_service
            .list_balances(default_q.clone())
            .await
            .unwrap();
        assert_eq!(r3.total, 3, "total must be live while summary cached");
        assert_eq!(
            r3.summary.sku_count, r1.summary.sku_count,
            "summary sku_count still cached"
        );

        // 不同过滤参数共享同一个全局 summary 单槽缓存
        let filter_q = InventoryBalanceQuery {
            stock_status: Some("in_stock".into()),
            keyword: Some("P21-SA".into()),
            page: Some(1),
            page_size: Some(1),
            ..Default::default()
        };
        let r4 = env
            .inventory_service
            .list_balances(filter_q.clone())
            .await
            .unwrap();
        assert_eq!(r4.items.len(), 1);
        assert_eq!(r4.items[0].sku_id, skus[0]);
        assert_eq!(r4.items[0].on_hand, 600);
        assert_eq!(r4.total, 1);
        assert_eq!(summary_key(&r4.summary), summary_key(&r1.summary));

        // 真实墙钟跨越 10 秒 TTL 后 summary 回源刷新为最新真值
        tokio::time::sleep(std::time::Duration::from_millis(10150)).await;
        let r5 = env
            .inventory_service
            .list_balances(filter_q.clone())
            .await
            .unwrap();
        let gt_after = ground_truth_summary(env.pool.clone()).await;
        assert_eq!(
            (
                r5.summary.sku_count,
                r5.summary.on_hand_total,
                r5.summary.available_total
            ),
            gt_after,
            "summary must refresh from DB after 10s TTL"
        );
        assert!(r5.summary.on_hand_total > r1.summary.on_hand_total);

        env.cleanup().await;
    }

    #[tokio::test]
    async fn perf21_summary_cache_concurrent_requests_consistent_and_single_flight_helper() {
        if !require_env() {
            return;
        }
        let env = TestEnv::new().await.unwrap();
        let (_pid, skus) = create_inventory_product(&env, "P21 并发汇总", None, &["P21-C1"]).await;
        seed_inventory(&env, skus[0], 77).await;

        let svc: Arc<_> = env.inventory_service.clone();
        let barrier = Arc::new(tokio::sync::Barrier::new(33));
        let mut handles = Vec::new();
        for _ in 0..32 {
            let s = svc.clone();
            let b = barrier.clone();
            handles.push(tokio::spawn(async move {
                b.wait().await;
                s.list_balances(InventoryBalanceQuery {
                    page: Some(1),
                    page_size: Some(20),
                    ..Default::default()
                })
                .await
                .unwrap()
            }));
        }
        barrier.wait().await;
        let mut summaries = Vec::new();
        for h in handles {
            let r = h.await.unwrap();
            assert_eq!(r.total, 1);
            assert_eq!(r.items.len(), 1);
            assert_eq!(r.items[0].on_hand, 77);
            summaries.push(r.summary);
        }
        assert!(summaries
            .windows(2)
            .all(|w| summary_key(&w[0]) == summary_key(&w[1])));
        let first = &summaries[0];
        assert_eq!(first.on_hand_total, 77);
        assert_eq!(first.sku_count, 1);

        env.cleanup().await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    async fn perf21_summary_cache_releases_page_conn_and_never_holds_conn_on_hit() {
        if !require_env() {
            return;
        }
        let env = TestEnv::new().await.unwrap();
        let (_pid, skus) =
            create_inventory_product(&env, "P21 池连接汇总", None, &["P21-P1", "P21-P2"]).await;
        seed_inventory(&env, skus[0], 40).await;
        seed_inventory(&env, skus[1], 60).await;

        let schema: String = sqlx::query_scalar("SELECT current_schema()")
            .fetch_one(&env.pool)
            .await
            .unwrap();
        let url = std::env::var("TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .unwrap();
        let acq_counter = Arc::new(AtomicUsize::new(0));

        let schema_for_connect = schema.clone();
        let counter_for_hook = acq_counter.clone();
        let small_pool = PgPoolOptions::new()
            .max_connections(4)
            .min_connections(4)
            .test_before_acquire(false)
            .acquire_timeout(std::time::Duration::from_secs(3))
            .after_connect(move |conn, _meta| {
                let sql = format!("SET search_path TO \"{schema_for_connect}\"");
                Box::pin(async move {
                    sqlx::query(&sql).execute(&mut *conn).await?;
                    Ok(())
                })
            })
            .before_acquire(move |_conn, _meta| {
                let c = counter_for_hook.clone();
                Box::pin(async move {
                    c.fetch_add(1, Ordering::SeqCst);
                    Ok(true)
                })
            })
            .connect_with(PgConnectOptions::from_str(&url).unwrap())
            .await
            .unwrap();

        // 预热池到 4 条已建立的空闲连接，确保后续每次 acquire 均命中空闲连接并经 before_acquire 计数。
        let mut prewarmed = Vec::new();
        for _ in 0..4 {
            prewarmed.push(small_pool.acquire().await.unwrap());
        }
        assert_eq!(small_pool.num_idle(), 0);
        assert_eq!(small_pool.size(), 4);
        drop(prewarmed);
        wait_pool_idle(&small_pool, 4, "after prewarm release").await;

        let op_log: Arc<dyn shop_domain::product::OperationLogGateway> = env.operation_log.clone();
        let svc = Arc::new(shop_infra::inventory::InventoryService::new(
            small_pool.clone(),
            op_log.clone(),
            Arc::new(P22FixedClock),
        ));
        let default_q = InventoryBalanceQuery {
            page: Some(1),
            page_size: Some(20),
            ..Default::default()
        };

        // 1) 冷缓存 32 并发：summary 单飞只回源 1 次（loader 内 acquire 1 次连接），加 32 次 COUNT/items acquire = 33 次；
        //    若未在 get_or_load 前释放分页连接，冷回源计数与连接占用模式将不同（旧实现为 32 次 acquire 且等待者持有连接）。
        acq_counter.store(0, Ordering::SeqCst);
        let barrier = Arc::new(tokio::sync::Barrier::new(33));
        let mut cold_handles = Vec::new();
        for _ in 0..32 {
            let s = svc.clone();
            let b = barrier.clone();
            let q = default_q.clone();
            cold_handles.push(tokio::spawn(async move {
                b.wait().await;
                s.list_balances(q).await.unwrap()
            }));
        }
        barrier.wait().await;
        let mut cold_summaries = Vec::new();
        for h in cold_handles {
            let r = tokio::time::timeout(std::time::Duration::from_secs(10), h)
                .await
                .expect("cold list_balances task timed out")
                .unwrap();
            assert_eq!(r.total, 2);
            assert_eq!(r.items.len(), 2);
            assert_eq!(r.summary.sku_count, 2);
            assert_eq!(r.summary.on_hand_total, 100);
            cold_summaries.push(r.summary);
        }
        assert!(cold_summaries
            .windows(2)
            .all(|w| summary_key(&w[0]) == summary_key(&w[1])));
        assert_eq!(
            acq_counter.load(Ordering::SeqCst),
            33,
            "cold burst must acquire pool connections 32 times for live COUNT/items plus exactly 1 single-flight summary loader"
        );
        assert_eq!(small_pool.size(), 4);
        wait_pool_idle(&small_pool, 4, "after cold burst release").await;

        // 2) 热缓存命中 32 并发（不同筛选参数共享全局 summary）：仅 32 次 COUNT/items acquire，summary loader 0 次 acquire，
        //    且各请求 items/total 仍按自身过滤条件实时返回。
        acq_counter.store(0, Ordering::SeqCst);
        let warm_barrier = Arc::new(tokio::sync::Barrier::new(33));
        let mut warm_handles = Vec::new();
        for i in 0..32 {
            let s = svc.clone();
            let b = warm_barrier.clone();
            warm_handles.push(tokio::spawn(async move {
                b.wait().await;
                let q = if i % 2 == 0 {
                    InventoryBalanceQuery {
                        page: Some(1),
                        page_size: Some(20),
                        ..Default::default()
                    }
                } else {
                    InventoryBalanceQuery {
                        keyword: Some("P21-P1".into()),
                        page: Some(1),
                        page_size: Some(20),
                        ..Default::default()
                    }
                };
                let expect_filtered = i % 2 != 0;
                let r = s.list_balances(q).await.unwrap();
                (r, expect_filtered)
            }));
        }
        warm_barrier.wait().await;
        for h in warm_handles {
            let (r, expect_filtered) = tokio::time::timeout(std::time::Duration::from_secs(10), h)
                .await
                .expect("warm list_balances task timed out")
                .unwrap();
            assert_eq!(r.summary.on_hand_total, 100);
            assert_eq!(r.summary.sku_count, 2);
            if expect_filtered {
                assert_eq!(r.total, 1);
                assert_eq!(r.items.len(), 1);
                assert_eq!(r.items[0].sku_id, skus[0]);
            } else {
                assert_eq!(r.total, 2);
                assert_eq!(r.items.len(), 2);
            }
        }
        assert_eq!(
            acq_counter.load(Ordering::SeqCst),
            32,
            "warm cache hits must not acquire a summary loader connection"
        );

        // 3) 缓存期内直改库：items 实时变化、summary 仍为缓存值，且本次命中仅 acquire 1 次连接。
        sqlx::query("UPDATE inventory_balance SET on_hand = on_hand + 11 WHERE sku_id = $1")
            .bind(skus[0])
            .execute(&env.pool)
            .await
            .unwrap();
        acq_counter.store(0, Ordering::SeqCst);
        let live_r = svc.list_balances(default_q.clone()).await.unwrap();
        assert_eq!(acq_counter.load(Ordering::SeqCst), 1);
        let item0 = live_r.items.iter().find(|i| i.sku_id == skus[0]).unwrap();
        assert_eq!(item0.on_hand, 51);
        assert_eq!(live_r.summary.on_hand_total, 100);

        // 4) max_connections=1 极窄池冷启动并发不死锁：分页连接先释放，loader 再 acquire 同一条连接。
        let schema_for_single = schema.clone();
        let single_pool = PgPoolOptions::new()
            .max_connections(1)
            .min_connections(1)
            .acquire_timeout(std::time::Duration::from_secs(5))
            .after_connect(move |conn, _meta| {
                let sql = format!("SET search_path TO \"{schema_for_single}\"");
                Box::pin(async move {
                    sqlx::query(&sql).execute(&mut *conn).await?;
                    Ok(())
                })
            })
            .connect_with(PgConnectOptions::from_str(&url).unwrap())
            .await
            .unwrap();
        let svc_single = Arc::new(shop_infra::inventory::InventoryService::new(
            single_pool.clone(),
            op_log,
            Arc::new(P22FixedClock),
        ));
        let single_barrier = Arc::new(tokio::sync::Barrier::new(17));
        let mut single_handles = Vec::new();
        for _ in 0..16 {
            let s = svc_single.clone();
            let b = single_barrier.clone();
            let q = default_q.clone();
            single_handles.push(tokio::spawn(async move {
                b.wait().await;
                s.list_balances(q).await.unwrap()
            }));
        }
        single_barrier.wait().await;
        let mut single_totals = Vec::new();
        for h in single_handles {
            let r = tokio::time::timeout(std::time::Duration::from_secs(10), h)
                .await
                .expect("single-connection pool cold task timed out (possible deadlock)")
                .unwrap();
            assert_eq!(r.total, 2);
            single_totals.push(r.summary.on_hand_total);
        }
        assert!(single_totals.iter().all(|v| *v == single_totals[0]));
        assert_eq!(
            single_totals[0], 111,
            "fresh summary reflects current DB truth"
        );
        wait_pool_idle(&single_pool, 1, "after single-pool burst release").await;

        single_pool.close().await;
        small_pool.close().await;
        env.cleanup().await;
    }
}
