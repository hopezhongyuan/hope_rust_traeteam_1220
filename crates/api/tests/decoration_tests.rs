mod common;

use std::sync::Arc;

use axum::http::{Method, StatusCode};
use chrono::{Duration as ChronoDuration, TimeZone, Utc};
use serde_json::{json, Value};
use shop_domain::decoration::CouponCard;
use shop_infra::cache::{MemoryCache, RedisCache};
use shop_infra::decoration::{ensure_terms_accepted, pending_terms_for_user};
use shop_infra::marketing::MarketingCouponGateway;
use sqlx::Row;

use common::*;

const DECO_ALL: &str = "decoration:read,decoration:edit,decoration:publish,shop:manage";
const DECO_READ: &str = "decoration:read";
const DECO_EDIT: &str = "decoration:edit";
const SHOP_MANAGE: &str = "shop:manage";

fn deco_actor() -> (i64, &'static str) {
    (400, DECO_ALL)
}

async fn admin(
    env: &TestEnv,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    request(env, method, uri, Some(deco_actor()), body).await
}

async fn admin_with(
    env: &TestEnv,
    operator_id: i64,
    permissions: &str,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    request(env, method, uri, Some((operator_id, permissions)), body).await
}

async fn admin_read(env: &TestEnv, uri: &str) -> (StatusCode, Value) {
    request(env, Method::GET, uri, Some((401, DECO_READ)), None).await
}

async fn api(env: &TestEnv, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    request(env, method, uri, None, body).await
}

async fn make_asset(env: &TestEnv, filename: &str) -> i64 {
    upload_asset_ok(
        env,
        filename,
        png_image(1024, 1200, 600),
        "image/png",
        1200,
        600,
        None,
    )
    .await
}

async fn create_page(env: &TestEnv, name: &str) -> i64 {
    let (status, body) = admin(
        env,
        Method::POST,
        "/admin/pages",
        Some(json!({ "name": name })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create page failed: {body}");
    body["id"].as_i64().unwrap()
}

async fn save_blocks(env: &TestEnv, page_id: i64, blocks: Value) -> (StatusCode, Value) {
    admin(
        env,
        Method::PATCH,
        &format!("/admin/pages/{page_id}"),
        Some(json!({ "blocks": blocks })),
    )
    .await
}

async fn save_blocks_autosave(env: &TestEnv, page_id: i64, blocks: Value) -> (StatusCode, Value) {
    admin(
        env,
        Method::PATCH,
        &format!("/admin/pages/{page_id}"),
        Some(json!({ "blocks": blocks, "autosave": true })),
    )
    .await
}

async fn publish_page(env: &TestEnv, page_id: i64) -> (StatusCode, Value) {
    admin(
        env,
        Method::POST,
        &format!("/admin/pages/{page_id}/publish"),
        None,
    )
    .await
}

fn notice_block(text: &str) -> Value {
    json!({ "type": "notice", "props": { "text": text, "mode": "scroll" } })
}

async fn home_page_id(env: &TestEnv) -> i64 {
    sqlx::query_scalar("SELECT id FROM micro_page WHERE is_home = TRUE AND deleted_at IS NULL")
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

async fn publish_home(env: &TestEnv) -> i64 {
    let id = home_page_id(env).await;
    let (status, body) = publish_page(env, id).await;
    assert!(
        status == StatusCode::OK || status == StatusCode::CONFLICT,
        "publish home failed: {body}"
    );
    id
}

async fn publish_terms(env: &TestEnv, doc_type: &str, content: &str) -> (StatusCode, Value) {
    admin_with(
        env,
        402,
        SHOP_MANAGE,
        Method::POST,
        "/admin/terms",
        Some(json!({ "doc_type": doc_type, "content": content })),
    )
    .await
}

async fn login_request(
    env: &TestEnv,
    openid: &str,
    phone: &str,
    agreed_terms: bool,
    agreed_privacy: bool,
) -> (StatusCode, Value) {
    let ts = Utc::now().timestamp();
    let code = format!("mock-login:{ts}:{openid}:{}", unique_nonce());
    let phone_code = format!("mock-phone:{ts}:{phone}:{}", unique_nonce());
    request(
        env,
        Method::POST,
        "/mp/auth/login",
        None,
        Some(json!({
            "code": code,
            "phone_code": phone_code,
            "agreed_terms": agreed_terms,
            "agreed_privacy": agreed_privacy,
            "agreement_version": "v1"
        })),
    )
    .await
}

async fn consent(
    env: &TestEnv,
    token: &str,
    doc_type: &str,
    version_no: Option<&str>,
    source: Option<&str>,
    ip: Option<&str>,
) -> (StatusCode, Value) {
    let mut body = json!({ "doc_type": doc_type });
    if let Some(v) = version_no {
        body["version_no"] = json!(v);
    }
    if let Some(s) = source {
        body["source"] = json!(s);
    }
    let mut headers = vec![("authorization", format!("Bearer {token}"))];
    if let Some(ip) = ip {
        headers.push(("x-forwarded-for", ip.to_string()));
    }
    request_with_headers(
        env,
        Method::POST,
        "/api/terms/consent",
        &headers,
        Some(body),
    )
    .await
}

#[tokio::test]
async fn dec_n_01_create_draft_page_and_mp_not_published() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let page_id = create_page(&env, "双十二活动页").await;
    let (status, list) = admin_read(&env, "/admin/pages").await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let item = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"].as_i64() == Some(page_id))
        .unwrap();
    assert_eq!(item["status"], "draft");
    assert_eq!(item["name"], "双十二活动页");
    let (status, body) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "PAGE_NOT_PUBLISHED");
    env.cleanup().await;
}

#[tokio::test]
async fn dec_n_02_publish_banner_and_goods_renders_in_order() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "连衣裙", "女装").await;
    let mut product_ids = Vec::new();
    for index in 0..6 {
        let (pid, _) = create_publishable_product(
            &env,
            &format!("商品{index}"),
            &format!("SPU-06-{index:03}"),
            category,
            &format!("SKU-06-{index:03}"),
            1000 + index,
        )
        .await;
        product_ids.push(pid);
    }
    let banner_assets = [
        make_asset(&env, "b1.png").await,
        make_asset(&env, "b2.png").await,
        make_asset(&env, "b3.png").await,
    ];
    let page_id = create_page(&env, "活动页N02").await;
    let blocks = json!([
        { "type": "banner", "props": { "images": [
            { "asset_id": banner_assets[0] },
            { "asset_id": banner_assets[1] },
            { "asset_id": banner_assets[2] }
        ], "interval_seconds": 4, "height": 172 } },
        { "type": "goods", "props": { "mode": "manual", "columns": 2, "product_ids": product_ids } }
    ]);
    let (status, saved) = save_blocks(&env, page_id, blocks).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["has_unpublished"], false);
    let (status, published) = publish_page(&env, page_id).await;
    assert_eq!(status, StatusCode::OK, "{published}");
    assert_eq!(published["version_no"], 1);
    assert_eq!(published["block_count"], 2);
    let (status, page) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["version_no"], 1);
    assert_eq!(page["blocks"].as_array().unwrap().len(), 2);
    assert_eq!(page["blocks"][0]["type"], "banner");
    let images = page["blocks"][0]["props"]["images"].as_array().unwrap();
    assert_eq!(images.len(), 3);
    for (image, asset_id) in images.iter().zip(banner_assets.iter()) {
        assert_eq!(image["asset_id"], *asset_id);
        assert!(image["url"].as_str().unwrap().starts_with("https://"));
    }
    assert_eq!(page["blocks"][1]["type"], "goods");
    let items = page["blocks"][1]["props"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 6);
    for (item, expected) in items.iter().zip(product_ids.iter()) {
        assert_eq!(item["id"], *expected);
    }
    env.cleanup().await;
}

#[tokio::test]
async fn dec_n_03_republish_creates_v2_and_keeps_v1() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let page_id = create_page(&env, "续版页").await;
    save_blocks(&env, page_id, json!([notice_block("第一版")])).await;
    let (status, v1) = publish_page(&env, page_id).await;
    assert_eq!(status, StatusCode::OK, "{v1}");
    assert_eq!(v1["version_no"], 1);
    save_blocks(&env, page_id, json!([notice_block("第二版")])).await;
    let (status, v2) = publish_page(&env, page_id).await;
    assert_eq!(status, StatusCode::OK, "{v2}");
    assert_eq!(v2["version_no"], 2);
    let (_, page) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    assert_eq!(page["version_no"], 2);
    assert_eq!(page["blocks"][0]["props"]["text"], "第二版");
    let (_, versions) = admin_read(&env, &format!("/admin/pages/{page_id}/versions")).await;
    let list = versions["versions"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["version_no"], 2);
    assert_eq!(list[1]["version_no"], 1);
    assert_eq!(list[0]["is_current"], true);
    assert_eq!(list[1]["is_current"], false);
    // 无新草稿时重复发布幂等：不生成新版本
    let (status, repeat) = publish_page(&env, page_id).await;
    assert_eq!(status, StatusCode::OK, "{repeat}");
    assert_eq!(repeat["version_no"], 2);
    assert_eq!(repeat["idempotent"], true);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_n_04_rollback_restores_snapshot_and_creates_new_version() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let page_id = create_page(&env, "回滚页").await;
    for text in ["v1文案", "v2文案", "v3文案"] {
        save_blocks(&env, page_id, json!([notice_block(text)])).await;
        let (status, body) = publish_page(&env, page_id).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let (status, rollback) = admin(
        &env,
        Method::POST,
        &format!("/admin/pages/{page_id}/rollback"),
        Some(json!({ "version_no": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rollback}");
    assert_eq!(rollback["version_no"], 4);
    let (_, page) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    assert_eq!(page["version_no"], 4);
    assert_eq!(page["blocks"][0]["props"]["text"], "v2文案");
    let (_, versions) = admin_read(&env, &format!("/admin/pages/{page_id}/versions")).await;
    let nos: Vec<i64> = versions["versions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["version_no"].as_i64().unwrap())
        .collect();
    assert_eq!(nos, vec![4, 3, 2, 1]);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_n_05_keep_latest_five_versions() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let page_id = create_page(&env, "版本保留页").await;
    for index in 1..=6 {
        save_blocks(
            &env,
            page_id,
            json!([notice_block(&format!("版本{index}"))]),
        )
        .await;
        let (status, body) = publish_page(&env, page_id).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["version_no"], index);
    }
    let (_, history) = admin_read(&env, &format!("/admin/pages/{page_id}/versions")).await;
    let nos: Vec<i64> = history["versions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["version_no"].as_i64().unwrap())
        .collect();
    assert_eq!(nos, vec![6, 5, 4, 3, 2]);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM page_version WHERE page_id = $1")
        .bind(page_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(count, 5);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_n_06_publish_nav_four_tabs() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let home_id = publish_home(&env).await;
    let category_id = create_leaf_category(&env, "鞋靴", "女装").await;
    let icon_a = make_asset(&env, "tab-a.png").await;
    let icon_b = make_asset(&env, "tab-b.png").await;
    let items = json!([
        { "text": "首页", "icon_asset_id": icon_a, "link": { "type": "page", "target_id": home_id } },
        { "text": "分类", "icon_asset_id": icon_b, "link": { "type": "category", "target_id": category_id } },
        { "text": "社区", "icon_asset_id": icon_a, "link": { "type": "community" } },
        { "text": "我的", "icon_asset_id": icon_b, "link": { "type": "mine" } }
    ]);
    let (status, saved) = admin(
        &env,
        Method::PUT,
        "/admin/nav",
        Some(json!({ "items": items })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    // 保存后未发布：小程序仍是默认回退导航
    let (_, before) = api(&env, Method::GET, "/api/nav", None).await;
    assert_eq!(before["fallback"], true);
    let (status, published) = admin(&env, Method::POST, "/admin/nav/publish", None).await;
    assert_eq!(status, StatusCode::OK, "{published}");
    assert_eq!(published["status"], "published");
    assert_eq!(published["items"].as_array().unwrap().len(), 4);
    let (status, nav) = api(&env, Method::GET, "/api/nav", None).await;
    assert_eq!(status, StatusCode::OK, "{nav}");
    assert_eq!(nav["fallback"], false);
    let got = nav["items"].as_array().unwrap();
    assert_eq!(got.len(), 4);
    let texts: Vec<&str> = got.iter().map(|i| i["text"].as_str().unwrap()).collect();
    assert_eq!(texts, vec!["首页", "分类", "社区", "我的"]);
    assert_eq!(got[0]["icon_asset_id"], icon_a);
    assert_eq!(got[1]["icon_asset_id"], icon_b);
    assert!(got[0]["icon_url"].as_str().unwrap().starts_with("https://"));
    env.cleanup().await;
}

#[tokio::test]
async fn dec_nav_cart_fixed_tab_legacy_types_and_coupon_unchanged() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let home_id = publish_home(&env).await;
    let category_id = create_leaf_category(&env, "购物车分类", "女装").await;
    let (product_id, _) = create_publishable_product(
        &env,
        "导航商品",
        "SPU-NAV-CART",
        category_id,
        "SKU-NAV-CART",
        19900,
    )
    .await;
    let icon = make_asset(&env, "nav-cart.png").await;

    // 含 {type:"cart",target_id:null} 的草稿保存成功并归一化
    let with_cart = json!([
        { "text": "首页", "icon_asset_id": icon, "link": { "type": "page", "target_id": home_id } },
        { "text": "商品", "icon_asset_id": icon, "link": { "type": "product", "target_id": product_id } },
        { "text": "分类", "icon_asset_id": icon, "link": { "type": "category", "target_id": category_id } },
        { "text": "社区", "icon_asset_id": icon, "link": { "type": "community" } },
        { "text": "购物车", "icon_asset_id": icon, "link": { "type": "cart", "target_id": null } }
    ]);
    let (status, saved) = admin(
        &env,
        Method::PUT,
        "/admin/nav",
        Some(json!({ "items": with_cart })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        saved["items"][4]["link"],
        json!({ "type": "cart", "target_id": null })
    );
    // 发布成功
    let (status, published) = admin(&env, Method::POST, "/admin/nav/publish", None).await;
    assert_eq!(status, StatusCode::OK, "{published}");
    assert_eq!(published["status"], "published");
    // /api/nav 返回含购物车项且 hidden_count=0
    let (status, nav) = api(&env, Method::GET, "/api/nav", None).await;
    assert_eq!(status, StatusCode::OK, "{nav}");
    assert_eq!(nav["fallback"], false);
    assert_eq!(nav["hidden_count"], 0);
    let got = nav["items"].as_array().unwrap();
    assert_eq!(got.len(), 5);
    let cart = got.iter().find(|i| i["text"] == "购物车").unwrap();
    assert_eq!(cart["link"], json!({ "type": "cart", "target_id": null }));

    // 传入非空 target_id 按现有规则保留
    let cart_with_id = json!([
        { "text": "社区", "icon_asset_id": icon, "link": { "type": "community" } },
        { "text": "我的", "icon_asset_id": icon, "link": { "type": "mine" } },
        { "text": "购物车", "icon_asset_id": icon, "link": { "type": "cart", "target_id": 123 } }
    ]);
    let (status, saved) = admin(
        &env,
        Method::PUT,
        "/admin/nav",
        Some(json!({ "items": cart_with_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        saved["items"][2]["link"],
        json!({ "type": "cart", "target_id": 123 })
    );
    let (status, published) = admin(&env, Method::POST, "/admin/nav/publish", None).await;
    assert_eq!(status, StatusCode::OK, "{published}");
    let (_, nav) = api(&env, Method::GET, "/api/nav", None).await;
    assert_eq!(nav["fallback"], false);
    assert_eq!(nav["hidden_count"], 0);
    assert_eq!(nav["items"][2]["link"]["target_id"], 123);

    // 原有 5 种类型（page/product/category/community/mine）保存发布与展示不变
    let legacy = json!([
        { "text": "首页", "icon_asset_id": icon, "link": { "type": "page", "target_id": home_id } },
        { "text": "商品", "icon_asset_id": icon, "link": { "type": "product", "target_id": product_id } },
        { "text": "分类", "icon_asset_id": icon, "link": { "type": "category", "target_id": category_id } },
        { "text": "社区", "icon_asset_id": icon, "link": { "type": "community" } },
        { "text": "我的", "icon_asset_id": icon, "link": { "type": "mine" } }
    ]);
    let (status, saved) = admin(
        &env,
        Method::PUT,
        "/admin/nav",
        Some(json!({ "items": legacy })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, published) = admin(&env, Method::POST, "/admin/nav/publish", None).await;
    assert_eq!(status, StatusCode::OK, "{published}");
    let (_, nav) = api(&env, Method::GET, "/api/nav", None).await;
    assert_eq!(nav["fallback"], false);
    assert_eq!(nav["hidden_count"], 0);
    let texts: Vec<&str> = nav["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["text"].as_str().unwrap())
        .collect();
    assert_eq!(texts, vec!["首页", "商品", "分类", "社区", "我的"]);

    // coupon 行为不变：导航仍不接受 coupon；公告区块 coupon 仍允许，且未加入 cart
    let (status, body) = admin(
        &env,
        Method::PUT,
        "/admin/nav",
        Some(json!({ "items": [
            { "text": "社区", "link": { "type": "community" } },
            { "text": "领券", "link": { "type": "coupon", "target_id": 1 } }
        ] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "LINK_INVALID");
    let page_id = create_page(&env, "公告链接页").await;
    let (status, saved) = save_blocks(
        &env,
        page_id,
        json!([{ "type": "notice", "props": { "text": "领券", "link": { "type": "coupon", "target_id": 1 } } }]),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, body) = save_blocks(
        &env,
        page_id,
        json!([{ "type": "notice", "props": { "text": "购物车", "link": { "type": "cart" } } }]),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "LINK_INVALID");
    env.cleanup().await;
}

#[tokio::test]
async fn dec_product_list_block_links_save_and_publish() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let banner_asset = make_asset(&env, "pl-banner.png").await;
    let image_asset = make_asset(&env, "pl-image.png").await;
    let page_id = create_page(&env, "商品列表链接页").await;
    let blocks = json!([
        { "type": "banner", "props": { "images": [{ "asset_id": banner_asset }], "link": { "type": "product_list" } } },
        { "type": "image", "props": { "images": [{ "asset_id": image_asset }], "link": { "type": "product_list" } } },
        { "type": "notice", "props": { "text": "查看全部商品", "link": { "type": "product_list" } } }
    ]);
    let expected_link = json!({ "type": "product_list", "target_id": null });

    let (status, saved) = save_blocks(&env, page_id, blocks).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    for block in saved["blocks"].as_array().unwrap() {
        assert_eq!(block["props"]["link"], expected_link);
    }

    let (status, published) = publish_page(&env, page_id).await;
    assert_eq!(status, StatusCode::OK, "{published}");
    let (status, page) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["blocks"].as_array().unwrap().len(), 3);
    for block in page["blocks"].as_array().unwrap() {
        assert_eq!(block["props"]["link"], expected_link);
    }
    env.cleanup().await;
}

#[tokio::test]
async fn dec_product_list_nav_item_saves_publishes_and_renders() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let icon = make_asset(&env, "nav-product-list.png").await;
    let items = json!([
        { "text": "社区", "icon_asset_id": icon, "link": { "type": "community" } },
        { "text": "商品列表", "icon_asset_id": icon, "link": { "type": "product_list" } },
        { "text": "我的", "icon_asset_id": icon, "link": { "type": "mine" } }
    ]);
    let expected_link = json!({ "type": "product_list", "target_id": null });

    let (status, saved) = admin(
        &env,
        Method::PUT,
        "/admin/nav",
        Some(json!({ "items": items })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["items"][1]["link"], expected_link);

    let (status, published) = admin(&env, Method::POST, "/admin/nav/publish", None).await;
    assert_eq!(status, StatusCode::OK, "{published}");
    assert_eq!(published["status"], "published");

    let (status, nav) = api(&env, Method::GET, "/api/nav", None).await;
    assert_eq!(status, StatusCode::OK, "{nav}");
    assert_eq!(nav["fallback"], false);
    assert_eq!(nav["hidden_count"], 0);
    let got = nav["items"].as_array().unwrap();
    assert_eq!(got.len(), 3);
    assert_eq!(got[1]["text"], "商品列表");
    assert_eq!(got[1]["link"], expected_link);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_product_list_change_keeps_invalid_link_types_rejected() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let page_id = create_page(&env, "非法链接校验页").await;
    for block_type in ["banner", "image", "notice"] {
        for link in [
            json!({ "type": "product_lists" }),
            json!({ "type": "cart" }),
        ] {
            let (status, body) = save_blocks(
                &env,
                page_id,
                json!([{
                    "type": block_type,
                    "props": {
                        "text": "公告",
                        "images": [{ "url": "https://example.com/image.png" }],
                        "link": link,
                    }
                }]),
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
            assert_eq!(body["code"], "LINK_INVALID");
        }
    }

    for link in [
        json!({ "type": "product_lists" }),
        json!({ "type": "coupon", "target_id": 1 }),
    ] {
        let (status, body) = admin(
            &env,
            Method::PUT,
            "/admin/nav",
            Some(json!({ "items": [
                { "text": "社区", "link": { "type": "community" } },
                { "text": "测试", "link": link }
            ] })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["code"], "LINK_INVALID");
    }
    env.cleanup().await;
}

#[tokio::test]
async fn dec_n_07_theme_save_derives_light_dark_and_mp_theme() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, saved) = admin(
        &env,
        Method::POST,
        "/admin/theme",
        Some(json!({ "primary_color": "#C8102E" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["primary_color"], "#C8102E");
    assert_ne!(saved["light_color"], saved["primary_color"]);
    assert_ne!(saved["dark_color"], saved["primary_color"]);
    assert!(saved["light_color"].as_str().unwrap().starts_with('#'));
    assert!(saved["dark_color"].as_str().unwrap().starts_with('#'));
    let (status, mp) = api(&env, Method::GET, "/api/theme", None).await;
    assert_eq!(status, StatusCode::OK, "{mp}");
    assert_eq!(mp["primary_color"], "#C8102E");
    assert_eq!(mp["light_color"], saved["light_color"]);
    assert_eq!(mp["dark_color"], saved["dark_color"]);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_n_08_shop_update_reflects_in_mp_immediately() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, updated) = admin_with(
        &env,
        402,
        SHOP_MANAGE,
        Method::PATCH,
        "/admin/shop",
        Some(json!({
            "intro": "新的店铺简介，满 199 包邮。",
            "service_phone": "400-820-1188"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["intro"], "新的店铺简介，满 199 包邮。");
    let (status, mp) = api(&env, Method::GET, "/api/shop", None).await;
    assert_eq!(status, StatusCode::OK, "{mp}");
    assert_eq!(mp["intro"], "新的店铺简介，满 199 包邮。");
    assert_eq!(mp["service_phone"], "400-820-1188");
    assert_eq!(mp["name"], "HOPE 严选");
    env.cleanup().await;
}

#[tokio::test]
async fn dec_n_09_terms_new_version_login_requires_reconsent_and_consent_records_ip() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    // 用户先同意 v1
    let (status, _) = publish_terms(&env, "agreement", "<p>协议 v1</p>").await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = publish_terms(&env, "privacy", "<p>隐私 v1</p>").await;
    assert_eq!(status, StatusCode::OK);
    let (status, login1) = login_request(&env, "wx_terms_n09", "13800006111", true, true).await;
    assert_eq!(status, StatusCode::OK, "{login1}");
    let token = login1["token"].as_str().unwrap().to_string();

    // 发布 v2 / v3（协议最新 v3）
    let (status, _) = publish_terms(&env, "agreement", "<p>协议 v2</p>").await;
    assert_eq!(status, StatusCode::OK);
    let (status, published_v3) = publish_terms(&env, "agreement", "<p>协议 v3</p>").await;
    assert_eq!(status, StatusCode::OK, "{published_v3}");
    assert_eq!(published_v3["version"]["version_no"], "v3");

    // 已登录用户再次登录：登录成功但返回需重新同意，不自动写同意记录
    let (status, login2) = login_request(&env, "wx_terms_n09", "13800006111", true, true).await;
    assert_eq!(status, StatusCode::OK, "{login2}");
    assert_eq!(login2["terms_required"], true);
    let pending = login2["pending_terms"].as_array().unwrap();
    assert!(pending.iter().any(|v| v == "agreement"));

    // 显式同意后记录用户、v3、时间与 IP
    let (status, consented) = consent(
        &env,
        &token,
        "agreement",
        Some("v3"),
        Some("version_update"),
        Some("10.0.0.8"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{consented}");
    assert_eq!(consented["version_no"], "v3");
    assert_eq!(consented["ip"], "10.0.0.8");
    let row = sqlx::query(
        "SELECT c.user_id, c.version_no, c.ip, c.source, c.agreed_at FROM terms_consent c \
         JOIN terms_version v ON v.id = c.version_id \
         WHERE v.doc_type = 'agreement' AND v.version_no = 'v3' ORDER BY c.id DESC LIMIT 1",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(row.get::<i64, _>("user_id") > 0);
    assert_eq!(row.get::<String, _>("version_no"), "v3");
    assert_eq!(row.get::<String, _>("ip"), "10.0.0.8");
    assert_eq!(row.get::<String, _>("source"), "version_update");
    env.cleanup().await;
}

#[tokio::test]
async fn dec_n_10_block_order_persists_preview_and_mp() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let asset_id = make_asset(&env, "order.png").await;
    let page_id = create_page(&env, "顺序页").await;
    let ordered = json!([
        { "type": "banner", "props": { "images": [{ "asset_id": asset_id }] } },
        { "type": "image", "props": { "layout": "single", "images": [{ "asset_id": asset_id }] } },
        notice_block("公告")
    ]);
    let (status, saved) = save_blocks(&env, page_id, ordered).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let reordered = json!([
        notice_block("公告"),
        { "type": "image", "props": { "layout": "single", "images": [{ "asset_id": asset_id }] } },
        { "type": "banner", "props": { "images": [{ "asset_id": asset_id }] } }
    ]);
    let (status, saved) = save_blocks(&env, page_id, reordered).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let types: Vec<&str> = saved["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["type"].as_str().unwrap())
        .collect();
    assert_eq!(types, vec!["notice", "image", "banner"]);
    // page_block 排序连续
    let sort_types: Vec<(i32, String)> =
        sqlx::query_as("SELECT sort, type FROM page_block WHERE page_id = $1 ORDER BY sort")
            .bind(page_id)
            .fetch_all(&env.pool)
            .await
            .unwrap();
    assert_eq!(
        sort_types,
        vec![
            (0, "notice".to_string()),
            (1, "image".to_string()),
            (2, "banner".to_string())
        ]
    );
    let (_, preview) = admin_read(&env, &format!("/admin/pages/{page_id}/preview")).await;
    let preview_types: Vec<&str> = preview["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["type"].as_str().unwrap())
        .collect();
    assert_eq!(preview_types, vec!["notice", "image", "banner"]);
    let (status, _) = publish_page(&env, page_id).await;
    assert_eq!(status, StatusCode::OK);
    let (_, page) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    let mp_types: Vec<&str> = page["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["type"].as_str().unwrap())
        .collect();
    assert_eq!(mp_types, vec!["notice", "image", "banner"]);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_n_11_delete_block_compacts_sort() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let page_id = create_page(&env, "删块页").await;
    let blocks = json!([
        notice_block("b0"),
        notice_block("b1"),
        notice_block("b2"),
        notice_block("b3"),
        notice_block("b4")
    ]);
    let (_, saved) = save_blocks(&env, page_id, blocks).await;
    assert_eq!(saved["blocks"].as_array().unwrap().len(), 5);
    let remaining = json!([
        notice_block("b0"),
        notice_block("b1"),
        notice_block("b3"),
        notice_block("b4")
    ]);
    let (status, saved) = save_blocks(&env, page_id, remaining).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["blocks"].as_array().unwrap().len(), 4);
    let texts: Vec<&str> = saved["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["props"]["text"].as_str().unwrap())
        .collect();
    assert_eq!(texts, vec!["b0", "b1", "b3", "b4"]);
    let sorts: Vec<i32> =
        sqlx::query_scalar("SELECT sort FROM page_block WHERE page_id = $1 ORDER BY sort")
            .bind(page_id)
            .fetch_all(&env.pool)
            .await
            .unwrap();
    assert_eq!(sorts, vec![0, 1, 2, 3]);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_n_12_asset_reference_count_and_blocked_delete_then_release() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let asset_id = make_asset(&env, "ref.png").await;
    let page_id = create_page(&env, "引用页").await;
    let (status, saved) = save_blocks(
        &env,
        page_id,
        json!([{ "type": "banner", "props": { "images": [{ "asset_id": asset_id }] } }]),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let ref_count: i32 = sqlx::query_scalar("SELECT ref_count FROM asset WHERE id = $1")
        .bind(asset_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(ref_count, 1);
    let refs: Vec<(String, String, i64, String)> = sqlx::query_as(
        "SELECT module, target_type, target_id, field FROM asset_reference WHERE asset_id = $1",
    )
    .bind(asset_id)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        refs,
        vec![(
            "decoration".to_string(),
            "page".to_string(),
            page_id,
            "b0.img0".to_string()
        )]
    );
    // 被引用禁删 409 传递到素材删除路径
    let (status, blocked) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/{asset_id}"),
        ASSET_MANAGE,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{blocked}");
    assert_eq!(blocked["code"], "ASSET_IN_USE");
    // 移除区块后解除引用，素材可删
    let (status, _) = save_blocks(&env, page_id, json!([])).await;
    assert_eq!(status, StatusCode::OK);
    let ref_count: i32 = sqlx::query_scalar("SELECT ref_count FROM asset WHERE id = $1")
        .bind(asset_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(ref_count, 0);
    let (status, deleted) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/{asset_id}"),
        ASSET_MANAGE,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    env.cleanup().await;
}

#[tokio::test]
async fn dec_n_13_first_login_with_checked_terms_records_login_consent() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    publish_terms(&env, "agreement", "<p>用户协议 v1</p>").await;
    publish_terms(&env, "privacy", "<p>隐私政策 v1</p>").await;
    let (status, login) = login_request(&env, "wx_first_n13", "13800006113", true, true).await;
    assert_eq!(status, StatusCode::OK, "{login}");
    assert_eq!(login["status"], "authenticated");
    assert!(login["terms_required"].is_null() || login["terms_required"] == false);
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT doc_type, version_no, source FROM terms_consent WHERE user_id = \
         (SELECT id FROM \"user\" WHERE phone_masked = '138****6113') ORDER BY doc_type",
    )
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        (
            "agreement".to_string(),
            "v1".to_string(),
            "login".to_string()
        )
    );
    assert_eq!(
        rows[1],
        ("privacy".to_string(), "v1".to_string(), "login".to_string())
    );
    env.cleanup().await;
}

#[tokio::test]
async fn dec_n_14_direct_publish_uses_latest_draft_v7_and_clears_unpublished() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let page_id = create_page(&env, "直发页").await;
    for index in 1..=6 {
        save_blocks(
            &env,
            page_id,
            json!([notice_block(&format!("发布{index}"))]),
        )
        .await;
        let (status, body) = publish_page(&env, page_id).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["version_no"], index);
    }
    // 仅保存草稿（未发布）为 v7 内容，不手动发布
    let (status, draft) = save_blocks(&env, page_id, json!([notice_block("发布7")])).await;
    assert_eq!(status, StatusCode::OK, "{draft}");
    assert_eq!(draft["has_unpublished"], true);
    let (_, before) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    assert_eq!(before["blocks"][0]["props"]["text"], "发布6");
    // 直接发布以最新草稿为准，生成 v7，未发布修改清零
    let (status, published) = publish_page(&env, page_id).await;
    assert_eq!(status, StatusCode::OK, "{published}");
    assert_eq!(published["version_no"], 7);
    assert_eq!(published["has_unpublished"], false);
    let (_, page) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    assert_eq!(page["version_no"], 7);
    assert_eq!(page["blocks"][0]["props"]["text"], "发布7");
    env.cleanup().await;
}

#[tokio::test]
async fn dec_n_15_autosave_draft_not_online() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let page_id = create_page(&env, "自动保存页").await;
    save_blocks(&env, page_id, json!([notice_block("线上版本")])).await;
    publish_page(&env, page_id).await;
    let (status, saved) = save_blocks_autosave(
        &env,
        page_id,
        json!([{ "type": "banner", "props": { "images": [], "interval_seconds": 6 } }]),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["has_unpublished"], true);
    assert_eq!(saved["blocks"][0]["props"]["interval_seconds"], 6);
    let (_, page) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    assert_eq!(page["version_no"], 1);
    assert_eq!(page["blocks"][0]["props"]["text"], "线上版本");
    env.cleanup().await;
}

#[tokio::test]
async fn dec_n_16_home_page_builtin_protected() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let home_id = home_page_id(&env).await;
    let (_, list) = admin_read(&env, "/admin/pages").await;
    let home = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"].as_i64() == Some(home_id))
        .unwrap();
    assert_eq!(home["is_home"], true);
    assert_eq!(home["builtin"], true);
    publish_page(&env, home_id).await;
    let (status, body) = admin(
        &env,
        Method::DELETE,
        &format!("/admin/pages/{home_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "HOME_PAGE_PROTECTED");
    let (status, body) = admin(
        &env,
        Method::POST,
        &format!("/admin/pages/{home_id}/offline"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "HOME_PAGE_PROTECTED");
    let (status, page) = api(&env, Method::GET, "/api/page/home", None).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["is_home"], true);
    assert_eq!(page["empty"], true);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_nav_target_invalid_hides_tab_or_falls_back() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let icon = make_asset(&env, "nav-icon.png").await;
    let target_page = create_page(&env, "导航目标页").await;
    save_blocks(&env, target_page, json!([notice_block("目标")])).await;
    publish_page(&env, target_page).await;
    let three = json!([
        { "text": "活动", "icon_asset_id": icon, "link": { "type": "page", "target_id": target_page } },
        { "text": "社区", "icon_asset_id": icon, "link": { "type": "community" } },
        { "text": "我的", "icon_asset_id": icon, "link": { "type": "mine" } }
    ]);
    let (status, _) = admin(
        &env,
        Method::PUT,
        "/admin/nav",
        Some(json!({ "items": three })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, published) = admin(&env, Method::POST, "/admin/nav/publish", None).await;
    assert_eq!(status, StatusCode::OK, "{published}");
    let (_, nav) = api(&env, Method::GET, "/api/nav", None).await;
    assert_eq!(nav["items"].as_array().unwrap().len(), 3);
    // 目标微页面下线后：该 tab 隐藏，剩余 2 个仍展示
    let (status, _) = admin(
        &env,
        Method::POST,
        &format!("/admin/pages/{target_page}/offline"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, nav) = api(&env, Method::GET, "/api/nav", None).await;
    assert_eq!(nav["fallback"], false);
    assert_eq!(nav["hidden_count"], 1);
    assert_eq!(nav["items"].as_array().unwrap().len(), 2);
    // 仅 2 个 tab 时失效一个 -> 剩余不足 2 个，回退默认导航
    let two = json!([
        { "text": "活动", "icon_asset_id": icon, "link": { "type": "page", "target_id": target_page } },
        { "text": "我的", "icon_asset_id": icon, "link": { "type": "mine" } }
    ]);
    // 目标页已下线，保存草稿应拒绝引用未发布页面
    let (status, body) = admin(
        &env,
        Method::PUT,
        "/admin/nav",
        Some(json!({ "items": two })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "LINK_INVALID");
    env.cleanup().await;
}

#[tokio::test]
async fn dec_n_17_partial_consent_by_doc_privacy_still_pending() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    publish_terms(&env, "agreement", "<p>协议 v1</p>").await;
    publish_terms(&env, "privacy", "<p>隐私 v1</p>").await;
    let (status, login) = login_request(&env, "wx_n17", "13800006117", true, true).await;
    assert_eq!(status, StatusCode::OK, "{login}");
    let token = login["token"].as_str().unwrap().to_string();
    for _ in 0..3 {
        let (status, _) = publish_terms(&env, "agreement", "<p>协议更新</p>").await;
        assert_eq!(status, StatusCode::OK);
    }
    publish_terms(&env, "privacy", "<p>隐私 v2</p>").await;
    // 只同意协议 v4
    let (status, consented) = consent(&env, &token, "agreement", Some("v4"), None, None).await;
    assert_eq!(status, StatusCode::OK, "{consented}");
    assert_eq!(consented["version_no"], "v4");
    let (status, current) = request_with_headers(
        &env,
        Method::GET,
        "/api/terms/current",
        &[("authorization", format!("Bearer {token}"))],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{current}");
    assert_eq!(current["agreement"]["version_no"], "v4");
    assert_eq!(current["agreement"]["accepted"], true);
    assert_eq!(current["privacy"]["version_no"], "v2");
    assert_eq!(current["privacy"]["accepted"], false);
    let pending: Vec<&str> = current["pending"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(pending, vec!["privacy"]);
    assert_eq!(current["terms_required"], true);
    // 返回登录仍提示隐私未同意
    let (_, login2) = login_request(&env, "wx_n17", "13800006117", true, true).await;
    let pending2: Vec<&str> = login2["pending_terms"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(pending2, vec!["privacy"]);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_n_18_consent_record_older_than_12_months_queryable() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, user_id) = mp_login_user(&env, "wx_n18", "13800006118").await;
    publish_terms(&env, "privacy", "<p>隐私 v1</p>").await;
    let version_id: i64 = sqlx::query_scalar(
        "SELECT id FROM terms_version WHERE doc_type = 'privacy' AND status = 'current'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let old_time = fixed_now() - ChronoDuration::days(365);
    sqlx::query(
        "INSERT INTO terms_consent (user_id, doc_type, version_id, version_no, agreed_at, ip, source) \
         VALUES ($1, 'privacy', $2, 'v1', $3, '10.0.0.9', 'version_update')",
    )
    .bind(user_id)
    .bind(version_id)
    .bind(old_time)
    .execute(&env.pool)
    .await
    .unwrap();
    let (status, body) = admin_read(
        &env,
        &format!("/admin/terms/consents?doc_type=privacy&user={user_id}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["version_no"], "v1");
    assert_eq!(items[0]["ip"], "10.0.0.9");
    assert_eq!(items[0]["source"], "version_update");
    assert_eq!(items[0]["user_id"], user_id);
    assert!(items[0]["agreed_at"].as_str().is_some());
    env.cleanup().await;
}

#[tokio::test]
async fn dec_e_01_e_02_draft_and_offline_mp_404() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let page_id = create_page(&env, "异常页").await;
    let (status, body) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "PAGE_NOT_PUBLISHED");
    save_blocks(&env, page_id, json!([notice_block("在线")])).await;
    publish_page(&env, page_id).await;
    let (status, body) = admin(
        &env,
        Method::POST,
        &format!("/admin/pages/{page_id}/offline"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "offline");
    let (status, body) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "PAGE_NOT_PUBLISHED");
    let (_, versions) = admin_read(&env, &format!("/admin/pages/{page_id}/versions")).await;
    assert_eq!(versions["versions"].as_array().unwrap().len(), 1);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_e_03_e_04_rollback_missing_and_current() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let page_id = create_page(&env, "回滚异常页").await;
    for text in ["v1", "v2", "v3"] {
        save_blocks(&env, page_id, json!([notice_block(text)])).await;
        publish_page(&env, page_id).await;
    }
    let (status, body) = admin(
        &env,
        Method::POST,
        &format!("/admin/pages/{page_id}/rollback"),
        Some(json!({ "version_no": 9 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "VERSION_NOT_FOUND");
    let (_, page) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    assert_eq!(page["version_no"], 3);
    let (status, body) = admin(
        &env,
        Method::POST,
        &format!("/admin/pages/{page_id}/rollback"),
        Some(json!({ "version_no": 3 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "VERSION_IS_CURRENT");
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM page_version WHERE page_id = $1")
        .bind(page_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(count, 3);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_e_05_e_06_nav_count_invalid() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, body) = admin(
        &env,
        Method::PUT,
        "/admin/nav",
        Some(json!({ "items": [{ "text": "首页", "link": { "type": "community" } }] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "NAV_COUNT_INVALID");
    let five: Vec<Value> = (0..5)
        .map(|i| json!({ "text": format!("t{i}"), "link": { "type": "community" } }))
        .collect();
    let (status, saved) = admin(
        &env,
        Method::PUT,
        "/admin/nav",
        Some(json!({ "items": five })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let mut six = five.clone();
    six.push(json!({ "text": "t5", "link": { "type": "community" } }));
    let (status, body) = admin(
        &env,
        Method::PUT,
        "/admin/nav",
        Some(json!({ "items": six })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "NAV_COUNT_INVALID");
    env.cleanup().await;
}

#[tokio::test]
async fn dec_e_07_nav_icon_required_on_publish() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let items = json!([
        { "text": "社区", "link": { "type": "community" } },
        { "text": "我的", "link": { "type": "mine" } }
    ]);
    let (status, saved) = admin(
        &env,
        Method::PUT,
        "/admin/nav",
        Some(json!({ "items": items })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, body) = admin(&env, Method::POST, "/admin/nav/publish", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "ICON_REQUIRED");
    let (_, nav) = api(&env, Method::GET, "/api/nav", None).await;
    assert_eq!(nav["fallback"], true);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_e_08_theme_invalid_color_keeps_original() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, before) = admin_read(&env, "/admin/theme").await;
    let original = before["primary_color"].as_str().unwrap().to_string();
    let (status, body) = admin(
        &env,
        Method::POST,
        "/admin/theme",
        Some(json!({ "primary_color": "#GGGGGG" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "COLOR_INVALID");
    let (_, after) = admin_read(&env, "/admin/theme").await;
    assert_eq!(after["primary_color"], original);
    let (_, mp) = api(&env, Method::GET, "/api/theme", None).await;
    assert_eq!(mp["primary_color"], original);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_e_09_login_without_checked_terms_403() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    publish_terms(&env, "agreement", "<p>协议 v1</p>").await;
    publish_terms(&env, "privacy", "<p>隐私 v1</p>").await;
    let (status, body) = login_request(&env, "wx_e09", "13800006209", false, true).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "TERMS_NOT_ACCEPTED");
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM \"user\"")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_e_10_terms_empty_400() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    publish_terms(&env, "agreement", "<p>协议 v1</p>").await;
    let (status, body) = publish_terms(&env, "agreement", "   ").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "TERMS_EMPTY");
    let (_, list) = admin_read(&env, "/admin/terms?doc_type=agreement").await;
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_e_11_publish_permission_denied_and_failure_log() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let page_id = create_page(&env, "权限页").await;
    let (status, body) = admin_with(
        &env,
        410,
        DECO_EDIT,
        Method::POST,
        &format!("/admin/pages/{page_id}/publish"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "FORBIDDEN");
    let (_, page) = admin_read(&env, &format!("/admin/pages/{page_id}")).await;
    assert_eq!(page["status"], "draft");
    let logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE module = 'decoration' \
         AND action = 'page.publish' AND result = 0 AND error_code = 'FORBIDDEN'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(logs, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_brand_read_any_logged_in_role_and_unconfigured_marker() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();

    // 无任何权限的已登录后台账号也可读品牌；未配置 Logo 时 logo_url 为 null。
    let (status, brand) = admin_with(&env, 413, "", Method::GET, "/admin/brand", None).await;
    assert_eq!(status, StatusCode::OK, "{brand}");
    assert_eq!(brand["configured"], true);
    assert_eq!(brand["name"], "HOPE 严选");
    assert!(brand["logo_url"].is_null());

    // 未登录仍为 401。
    let (status, unauth) = api(&env, Method::GET, "/admin/brand", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{unauth}");

    // 店铺信息保存后，品牌接口读取同一份已保存的 name / logo_url。
    let (status, updated) = admin_with(
        &env,
        402,
        SHOP_MANAGE,
        Method::PATCH,
        "/admin/shop",
        Some(json!({
            "name": "新品牌",
            "logo_url": "https://oss.test.example.com/logo.png"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    let (status, brand) = admin_with(&env, 413, "", Method::GET, "/admin/brand", None).await;
    assert_eq!(status, StatusCode::OK, "{brand}");
    assert_eq!(brand["configured"], true);
    assert_eq!(brand["name"], "新品牌");
    assert_eq!(brand["logo_url"], "https://oss.test.example.com/logo.png");

    // 写权限未放宽：无 shop:manage 仍 403 且店铺信息不变。
    let (status, denied) = admin_with(
        &env,
        411,
        DECO_EDIT,
        Method::PATCH,
        "/admin/shop",
        Some(json!({ "name": "越权品牌" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");

    // 店铺信息未配置（无已保存记录）时返回明确缺省标记而不是报错。
    sqlx::query("DELETE FROM shop_profile")
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, brand) = admin_with(&env, 413, "", Method::GET, "/admin/brand", None).await;
    assert_eq!(status, StatusCode::OK, "{brand}");
    assert_eq!(brand["configured"], false);
    assert!(brand["name"].is_null());
    assert!(brand["logo_url"].is_null());
    env.cleanup().await;
}

#[tokio::test]
async fn dec_e_12_shop_permission_denied_and_unchanged() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (status, body) = admin_with(
        &env,
        411,
        DECO_EDIT,
        Method::PATCH,
        "/admin/shop",
        Some(json!({ "intro": "越权修改" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (_, shop) = admin_read(&env, "/admin/shop").await;
    assert_ne!(shop["intro"], "越权修改");
    let logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operation_log WHERE module = 'decoration' \
         AND action = 'shop.update' AND result = 0 AND error_code = 'FORBIDDEN'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(logs, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_e_13_block_limit_20() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let page_id = create_page(&env, "区块上限").await;
    let twenty: Vec<Value> = (0..20).map(|i| notice_block(&format!("n{i}"))).collect();
    let (status, saved) = save_blocks(&env, page_id, json!(twenty)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["blocks"].as_array().unwrap().len(), 20);
    let mut twenty_one = twenty.clone();
    twenty_one.push(notice_block("n20"));
    let (status, body) = save_blocks(&env, page_id, json!(twenty_one)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "BLOCK_LIMIT");
    let (_, page) = admin_read(&env, &format!("/admin/pages/{page_id}")).await;
    assert_eq!(page["blocks"].as_array().unwrap().len(), 20);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_e_14_goods_skips_off_sale() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let category = create_leaf_category(&env, "外套", "女装").await;
    let (p1, _) =
        create_publishable_product(&env, "在售1", "SPU-E14-1", category, "SKU-E14-1", 1000).await;
    let (p2, _) =
        create_publishable_product(&env, "下架", "SPU-E14-2", category, "SKU-E14-2", 2000).await;
    let (p3, _) =
        create_publishable_product(&env, "在售2", "SPU-E14-3", category, "SKU-E14-3", 3000).await;
    let (status, off) = admin_write(
        &env,
        Method::POST,
        &format!("/admin/products/{p2}/off-sale"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{off}");
    let page_id = create_page(&env, "商品降级页").await;
    save_blocks(
        &env,
        page_id,
        json!([{ "type": "goods", "props": { "mode": "manual", "columns": 2, "product_ids": [p1, p2, p3] } }]),
    )
    .await;
    let (status, published) = publish_page(&env, page_id).await;
    assert_eq!(status, StatusCode::OK, "{published}");
    let (_, page) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    let items = page["blocks"][0]["props"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["id"], p1);
    assert_eq!(items[1]["id"], p3);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_e_15_coupon_disabled_hides_block() {
    if !require_env() {
        return;
    }
    let mut env = TestEnv::new().await.unwrap();
    let cache = Arc::new(MemoryCache::new());
    let coupons = Arc::new(FakeCoupon::new(&[11, 12]));
    env.set_decoration_deps(cache.clone(), coupons.clone());
    let page_id = create_page(&env, "券降级页").await;
    save_blocks(
        &env,
        page_id,
        json!([
            { "type": "coupon", "props": { "coupon_template_ids": [11, 12] } },
            notice_block("仍展示")
        ]),
    )
    .await;
    let (status, published) = publish_page(&env, page_id).await;
    assert_eq!(status, StatusCode::OK, "{published}");
    let (_, page) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    let blocks = page["blocks"].as_array().unwrap();
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0]["props"]["coupon_template_ids"], json!([11, 12]));
    coupons.set_active(&[11]);
    cache.clear();
    let (_, page) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    assert_eq!(
        page["blocks"][0]["props"]["coupon_template_ids"],
        json!([11])
    );
    // 全部停用 -> 整块隐藏，其余区块正常
    coupons.set_active(&[]);
    cache.clear();
    let (_, page) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    let blocks = page["blocks"].as_array().unwrap();
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0]["type"], "notice");
    assert_eq!(blocks[0]["props"]["text"], "仍展示");
    assert_eq!(page["degraded"], true);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_e_16_concurrent_publish_conflict() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let page_id = create_page(&env, "并发发布页").await;
    save_blocks(&env, page_id, json!([notice_block("并发内容")])).await;
    let token_a = env.auth_token(420, DECO_ALL).await;
    let token_b = env.auth_token(421, DECO_ALL).await;
    let uri = format!("/admin/pages/{page_id}/publish");
    let headers_a = [("authorization", format!("Bearer {token_a}"))];
    let headers_b = [("authorization", format!("Bearer {token_b}"))];
    let body_a = Some(json!({ "base_version": 0, "idempotency_key": "concurrency-a" }));
    let body_b = Some(json!({ "base_version": 0, "idempotency_key": "concurrency-b" }));
    let (res_a, res_b) = tokio::join!(
        request_with_headers(&env, Method::POST, &uri, &headers_a, body_a),
        request_with_headers(&env, Method::POST, &uri, &headers_b, body_b),
    );
    let statuses = [res_a.0, res_b.0];
    let ok = statuses.iter().filter(|s| **s == StatusCode::OK).count();
    let conflict = statuses
        .iter()
        .filter(|s| **s == StatusCode::CONFLICT)
        .count();
    assert_eq!(ok, 1, "expected one success: {res_a:?} {res_b:?}");
    assert_eq!(conflict, 1, "expected one conflict: {res_a:?} {res_b:?}");
    let conflict_body = if res_a.0 == StatusCode::CONFLICT {
        &res_a.1
    } else {
        &res_b.1
    };
    assert_eq!(conflict_body["code"], "PUBLISH_CONFLICT");
    let versions: Vec<i32> =
        sqlx::query_scalar("SELECT version_no FROM page_version WHERE page_id = $1 ORDER BY id")
            .bind(page_id)
            .fetch_all(&env.pool)
            .await
            .unwrap();
    assert_eq!(versions, vec![1]);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_e_17_richtext_sanitized() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let page_id = create_page(&env, "富文本页").await;
    let html = r#"<p>安全内容</p><script>alert(1)</script><img src="https://ok.example.com/a.png" onerror="alert(2)"><a href="javascript:alert(3)">链接</a>"#;
    let (status, saved) = save_blocks(
        &env,
        page_id,
        json!([{ "type": "richtext", "props": { "html": html } }]),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let stored = saved["blocks"][0]["props"]["html"].as_str().unwrap();
    assert!(stored.contains("<p>安全内容</p>"), "{stored}");
    assert!(!stored.contains("<script"), "{stored}");
    assert!(!stored.to_ascii_lowercase().contains("onerror"), "{stored}");
    assert!(
        !stored.to_ascii_lowercase().contains("javascript:"),
        "{stored}"
    );
    let (status, _) = publish_page(&env, page_id).await;
    assert_eq!(status, StatusCode::OK);
    let (_, page) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    let rendered = page["blocks"][0]["props"]["html"].as_str().unwrap();
    assert!(rendered.contains("<p>安全内容</p>"), "{rendered}");
    assert!(!rendered.contains("<script"), "{rendered}");
    assert!(
        !rendered.to_ascii_lowercase().contains("onerror"),
        "{rendered}"
    );
    env.cleanup().await;
}

#[tokio::test]
async fn dec_e_18_consent_idempotent() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    // 先登录（尚无条款版本，不产生同意记录），再发布条款并重复上报
    let (status, login) = login_request(&env, "wx_e18", "13800006218", true, true).await;
    assert_eq!(status, StatusCode::OK, "{login}");
    let mp_token = login["token"].as_str().unwrap().to_string();
    publish_terms(&env, "agreement", "<p>协议 v1</p>").await;
    let mut idempotent_flags = Vec::new();
    let mut ids = Vec::new();
    for _ in 0..3 {
        let (status, body) = consent(
            &env,
            &mp_token,
            "agreement",
            Some("v1"),
            Some("login"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        idempotent_flags.push(body["idempotent"].as_bool().unwrap());
        ids.push(body["id"].as_i64().unwrap());
    }
    assert_eq!(idempotent_flags.iter().filter(|v| **v).count(), 2);
    assert_eq!(
        ids.iter().collect::<std::collections::HashSet<_>>().len(),
        1
    );
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM terms_consent WHERE doc_type = 'agreement' AND version_no = 'v1'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(count, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_e_19_page_limit_20() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    sqlx::query(
        "INSERT INTO micro_page (name, status, is_home, draft_json, has_unpublished, created_by, updated_by) \
         SELECT '批量页' || g, 'draft', FALSE, '[]'::jsonb, FALSE, 400, 400 FROM generate_series(1, 19) g",
    )
    .execute(&env.pool)
    .await
    .unwrap();
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM micro_page WHERE deleted_at IS NULL")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(count, 20);
    let (status, body) = admin(
        &env,
        Method::POST,
        "/admin/pages",
        Some(json!({ "name": "第21页" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "PAGE_LIMIT");
    let count_after: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM micro_page WHERE deleted_at IS NULL")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(count_after, 20);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_e_21_autosave_idempotent_and_online_unchanged() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let page_id = create_page(&env, "自动保存重试页").await;
    save_blocks(&env, page_id, json!([notice_block("线上")])).await;
    publish_page(&env, page_id).await;
    let draft = json!([notice_block("草稿修改")]);
    let (status, first) = save_blocks_autosave(&env, page_id, draft.clone()).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let (status, second) = save_blocks_autosave(&env, page_id, draft).await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(second["blocks"][0]["props"]["text"], "草稿修改");
    // 失败的自动保存（越界）不改草稿也不改线上
    let bad: Vec<Value> = (0..21).map(|i| notice_block(&format!("bad{i}"))).collect();
    let (status, body) = save_blocks_autosave(&env, page_id, json!(bad)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "BLOCK_LIMIT");
    let (_, page) = admin_read(&env, &format!("/admin/pages/{page_id}")).await;
    assert_eq!(page["blocks"][0]["props"]["text"], "草稿修改");
    let (_, mp) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    assert_eq!(mp["blocks"][0]["props"]["text"], "线上");
    env.cleanup().await;
}

#[tokio::test]
async fn dec_permissions_and_token_isolation_and_internal_service_token() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let page_id = create_page(&env, "鉴权页").await;
    save_blocks(&env, page_id, json!([notice_block("鉴权内容")])).await;
    publish_page(&env, page_id).await;

    // 无令牌 401；只有 read 权限不可写
    let (status, _) = request(&env, Method::GET, "/admin/pages", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = admin_with(
        &env,
        430,
        DECO_READ,
        Method::POST,
        "/admin/pages",
        Some(json!({ "name": "越权新建" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // C 端令牌不可访问后台
    let (mp_token, _) = mp_login_user(&env, "wx_iso", "13800006301").await;
    let headers = [("authorization", format!("Bearer {mp_token}"))];
    let (status, _) = request_with_headers(&env, Method::GET, "/admin/pages", &headers, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // 内部契约：无凭证 / 错误凭证 / 后台令牌 401；x-service-token 200
    let internal_uri = format!("/internal/decoration/pages/{page_id}");
    let (status, _) = request(&env, Method::GET, &internal_uri, None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = request_with_headers(&env, Method::GET, &internal_uri, &headers, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = internal_request(&env, Method::GET, &internal_uri, Some("wrong"), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, body) =
        internal_request(&env, Method::GET, &internal_uri, Some(SERVICE_TOKEN), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["page_id"], page_id);
    assert_eq!(body["version_no"], 1);
    let (status, body) = internal_request(
        &env,
        Method::GET,
        "/internal/decoration/terms/status/1",
        Some(SERVICE_TOKEN),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["terms_required"], false);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_cache_and_redis_fallback_not_source_of_truth() {
    if !require_env() {
        return;
    }
    let mut env = TestEnv::new().await.unwrap();
    let cache = Arc::new(MemoryCache::new());
    env.set_decoration_deps(cache.clone(), Arc::new(FakeCoupon::new(&[])));
    let page_id = create_page(&env, "缓存页").await;
    save_blocks(&env, page_id, json!([notice_block("缓存内容")])).await;
    publish_page(&env, page_id).await;

    // 首次读取写入缓存，二次命中缓存
    let (status, first) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["blocks"][0]["props"]["text"], "缓存内容");
    let _ = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    assert!(cache.hits() >= 1, "expected cache hit");

    // 缓存脏数据不能成为唯一数据源：读失败/非法 JSON 回退数据库并覆盖
    cache.insert_raw(&format!("deco:page:{page_id}"), "{not-json");
    let (status, fallback) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    assert_eq!(status, StatusCode::OK, "{fallback}");
    assert_eq!(fallback["blocks"][0]["props"]["text"], "缓存内容");
    let healed = cache.get_raw(&format!("deco:page:{page_id}")).unwrap();
    assert!(healed.starts_with('{') && healed.contains("缓存内容"));

    // 发布/下线/主题/导航/店铺变更触发缓存失效
    save_blocks(&env, page_id, json!([notice_block("缓存内容2")])).await;
    publish_page(&env, page_id).await;
    assert_eq!(cache.get_raw(&format!("deco:page:{page_id}")), None);
    let (status, mp) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    assert_eq!(status, StatusCode::OK, "{mp}");
    assert_eq!(mp["blocks"][0]["props"]["text"], "缓存内容2");

    let _ = api(&env, Method::GET, "/api/theme", None).await;
    assert!(cache.get_raw("deco:theme").is_some());
    let (status, _) = admin(
        &env,
        Method::POST,
        "/admin/theme",
        Some(json!({ "primary_color": "#1A7F45" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(cache.get_raw("deco:theme"), None);
    let (_, theme) = api(&env, Method::GET, "/api/theme", None).await;
    assert_eq!(theme["primary_color"], "#1A7F45");

    // Redis 未配置/不可达时不是唯一数据源：降级直读数据库仍返回
    let mut env2 = TestEnv::new().await.unwrap();
    let dead_redis: Arc<dyn shop_domain::decoration::DecorationCache> =
        Arc::new(RedisCache::from_url("redis://127.0.0.1:1/0"));
    env2.set_decoration_deps(dead_redis, Arc::new(FakeCoupon::new(&[1])));
    let (status, shop) = api(&env2, Method::GET, "/api/shop", None).await;
    assert_eq!(status, StatusCode::OK, "{shop}");
    assert_eq!(shop["name"], "HOPE 严选");
    env.cleanup().await;
    env2.cleanup().await;
}

#[tokio::test]
async fn dec_validation_limits_links_and_publish_rules() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    // 页面名称校验
    let (status, body) = admin(
        &env,
        Method::POST,
        "/admin/pages",
        Some(json!({ "name": "   " })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (status, body) = admin(
        &env,
        Method::POST,
        "/admin/pages",
        Some(json!({ "name": "一".repeat(31) })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    let page_id = create_page(&env, "校验页").await;
    // 轮播 >10 张
    let eleven: Vec<Value> = (0..11)
        .map(|i| json!({ "url": format!("https://example.com/{i}.png") }))
        .collect();
    let (status, body) = save_blocks(
        &env,
        page_id,
        json!([{ "type": "banner", "props": { "images": eleven } }]),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "BANNER_LIMIT");
    // 轮播 0 张可存草稿但发布失败
    let (status, _) = save_blocks(
        &env,
        page_id,
        json!([{ "type": "banner", "props": { "images": [] } }]),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = publish_page(&env, page_id).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "BANNER_IMAGES_REQUIRED");
    // 间隔越界
    let (status, body) = save_blocks(
        &env,
        page_id,
        json!([{ "type": "banner", "props": { "images": [{ "url": "https://example.com/a.png" }], "interval_seconds": 9 } }]),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    // 商品 >30
    let ids: Vec<i64> = (1..=31).collect();
    let (status, body) = save_blocks(
        &env,
        page_id,
        json!([{ "type": "goods", "props": { "mode": "manual", "columns": 2, "product_ids": ids } }]),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "GOODS_LIMIT");
    // 优惠券 >6
    let (status, body) = save_blocks(
        &env,
        page_id,
        json!([{ "type": "coupon", "props": { "coupon_template_ids": [1,2,3,4,5,6,7] } }]),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "COUPON_LIMIT");
    // 分类导航发布需 2-10 且每项有图标
    let category = create_leaf_category(&env, "配饰", "女装").await;
    let (status, _) = save_blocks(
        &env,
        page_id,
        json!([{ "type": "category", "props": { "items": [{ "category_id": category, "name": "配饰" }] } }]),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = publish_page(&env, page_id).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "CATEGORY_LIMIT");
    // 非法外链与 javascript 链接
    let (status, body) = save_blocks(
        &env,
        page_id,
        json!([{ "type": "notice", "props": { "text": "链接", "link": "https://evil.example.com/x" } }]),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "LINK_INVALID");
    let (status, body) = save_blocks(
        &env,
        page_id,
        json!([{ "type": "notice", "props": { "text": "链接", "link": "javascript:alert(1)" } }]),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "LINK_INVALID");
    let (status, body) = save_blocks(
        &env,
        page_id,
        json!([{ "type": "notice", "props": { "text": "x", "link": { "type": "page", "target_id": 999999 } } }]),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "LINK_INVALID");
    // 主题对比度 <3:1 仅警告不阻断
    let (status, ok) = admin(
        &env,
        Method::POST,
        "/admin/theme",
        Some(json!({ "primary_color": "#FFFF00" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ok}");
    assert_eq!(ok["contrast_warning"], true);
    // 店铺校验
    let (status, body) = admin_with(
        &env,
        402,
        SHOP_MANAGE,
        Method::PATCH,
        "/admin/shop",
        Some(json!({ "name": "" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (status, body) = admin_with(
        &env,
        402,
        SHOP_MANAGE,
        Method::PATCH,
        "/admin/shop",
        Some(json!({ "business_hours": "22:00-09:00" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (status, body) = admin_with(
        &env,
        402,
        SHOP_MANAGE,
        Method::PATCH,
        "/admin/shop",
        Some(json!({ "business_hours": "09:00–22:00" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["business_hours"], "09:00-22:00");
    env.cleanup().await;
}

#[tokio::test]
async fn dec_shop_logo_reference_and_asset_delete_path() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let logo_a = make_asset(&env, "logo-a.png").await;
    let logo_b = make_asset(&env, "logo-b.png").await;
    let (status, updated) = admin_with(
        &env,
        402,
        SHOP_MANAGE,
        Method::PATCH,
        "/admin/shop",
        Some(json!({ "logo_asset_id": logo_a })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["logo_asset_id"], logo_a);
    assert!(updated["logo_url"]
        .as_str()
        .unwrap()
        .starts_with("https://"));
    let ref_a: i32 = sqlx::query_scalar("SELECT ref_count FROM asset WHERE id = $1")
        .bind(logo_a)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(ref_a, 1);
    let (status, blocked) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/{logo_a}"),
        ASSET_MANAGE,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{blocked}");
    assert_eq!(blocked["code"], "ASSET_IN_USE");
    // 更换 Logo：旧引用解除，新引用 +1
    let (status, updated) = admin_with(
        &env,
        402,
        SHOP_MANAGE,
        Method::PATCH,
        "/admin/shop",
        Some(json!({ "logo_asset_id": logo_b })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    let ref_a: i32 = sqlx::query_scalar("SELECT ref_count FROM asset WHERE id = $1")
        .bind(logo_a)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    let ref_b: i32 = sqlx::query_scalar("SELECT ref_count FROM asset WHERE id = $1")
        .bind(logo_b)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(ref_a, 0);
    assert_eq!(ref_b, 1);
    let (status, deleted) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/{logo_a}"),
        ASSET_MANAGE,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    let (status, body) = admin_with(
        &env,
        402,
        SHOP_MANAGE,
        Method::PATCH,
        "/admin/shop",
        Some(json!({ "logo_asset_id": 999999 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "ASSET_NOT_FOUND");
    env.cleanup().await;
}

#[tokio::test]
async fn dec_terms_order_gate_and_internal_status() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (_, user_id) = mp_login_user(&env, "wx_gate", "13800006401").await;
    // 无当前条款时不受限制
    ensure_terms_accepted(&env.pool, user_id).await.unwrap();
    publish_terms(&env, "agreement", "<p>协议 v1</p>").await;
    publish_terms(&env, "privacy", "<p>隐私 v1</p>").await;
    let pending = pending_terms_for_user(&env.pool, user_id).await.unwrap();
    assert_eq!(
        pending,
        vec!["agreement".to_string(), "privacy".to_string()]
    );
    let err = ensure_terms_accepted(&env.pool, user_id).await.unwrap_err();
    assert_eq!(err.code, "TERMS_NOT_ACCEPTED");
    let (status, body) = internal_request(
        &env,
        Method::GET,
        &format!("/internal/decoration/terms/status/{user_id}"),
        Some(SERVICE_TOKEN),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["terms_required"], true);
    assert_eq!(body["agreement_version_no"], "v1");
    // 同意两份当前文档后放行
    let (status, login) = login_request(&env, "wx_gate", "13800006401", true, true).await;
    assert_eq!(status, StatusCode::OK, "{login}");
    // 已有登录会话且历史同意不存在时，显式同意
    let token = login["token"].as_str().unwrap().to_string();
    // 该用户首次带条款登录已自动写入两份同意（来源 login），门禁放行
    let pending = pending_terms_for_user(&env.pool, user_id).await.unwrap();
    assert!(pending.is_empty(), "{pending:?}");
    ensure_terms_accepted(&env.pool, user_id).await.unwrap();
    let _ = token;
    env.cleanup().await;
}

#[tokio::test]
async fn dec_migration_down_then_up_reversible() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let mut conn = env.pool.acquire().await.unwrap();
    let down = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../migrations/20261225190000_create_decoration_module.down.sql"),
    )
    .unwrap();
    sqlx::raw_sql(&down).execute(&mut *conn).await.unwrap();
    let tables: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = current_schema() \
         AND table_name IN ('micro_page','page_block','page_version','nav_config','theme_config', \
                            'shop_profile','terms_version','terms_consent')",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(tables, 0);
    let triggers: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pg_trigger t JOIN pg_class c ON c.oid = t.tgrelid \
         JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = current_schema() AND NOT t.tgisinternal AND t.tgname IN \
         ('trg_terms_version_immutable', 'trg_terms_consent_append_only', 'trg_terms_consent_no_truncate')",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(triggers, 0);
    let up = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../migrations/20261225190000_create_decoration_module.up.sql"),
    )
    .unwrap();
    sqlx::raw_sql(&up).execute(&mut *conn).await.unwrap();
    let tables: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = current_schema() \
         AND table_name IN ('micro_page','page_block','page_version','nav_config','theme_config', \
                            'shop_profile','terms_version','terms_consent')",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(tables, 8);
    let home_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM micro_page WHERE is_home = TRUE")
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    assert_eq!(home_count, 1);
    let nav_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM nav_config")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert_eq!(nav_count, 1);
    drop(conn);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_db_constraints_append_only_and_immutable_terms() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    // 用户先于条款创建，避免登录自动写入同意记录
    let (_, user_id) = mp_login_user(&env, "wx_db", "13800006501").await;
    publish_terms(&env, "agreement", "<p>协议 v1</p>").await;
    let version_id: i64 = sqlx::query_scalar(
        "SELECT id FROM terms_version WHERE doc_type = 'agreement' AND status = 'current'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    // 条款内容发布后不可修改
    let update_content =
        sqlx::query("UPDATE terms_version SET content = '<p>篡改</p>' WHERE id = $1")
            .bind(version_id)
            .execute(&env.pool)
            .await;
    assert!(update_content.is_err());
    // 后台令牌不可调用 C 端同意接口
    let (status, _) = consent(
        &env,
        &env.auth_token(440, DECO_ALL).await,
        "agreement",
        Some("v1"),
        Some("login"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // 直接写入同意记录，再验证只追加触发器
    sqlx::query(
        "INSERT INTO terms_consent (user_id, doc_type, version_id, version_no, agreed_at, ip, source) \
         VALUES ($1, 'agreement', $2, 'v1', now(), '127.0.0.1', 'login')",
    )
    .bind(user_id)
    .bind(version_id)
    .execute(&env.pool)
    .await
    .unwrap();
    let del = sqlx::query("DELETE FROM terms_consent WHERE user_id = $1")
        .bind(user_id)
        .execute(&env.pool)
        .await;
    assert!(del.is_err());
    let upd = sqlx::query("UPDATE terms_consent SET ip = '1.2.3.4' WHERE user_id = $1")
        .bind(user_id)
        .execute(&env.pool)
        .await;
    assert!(upd.is_err());
    // 每份文档当前版本唯一
    publish_terms(&env, "agreement", "<p>协议 v2</p>").await;
    let current_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM terms_version WHERE doc_type = 'agreement' AND status = 'current'",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(current_count, 1);
    env.cleanup().await;
}

#[tokio::test]
async fn dec_d_06_01_rollback_reregisters_asset_ref_and_blocks_delete() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let asset_id = make_asset(&env, "rollback-ref.png").await;
    let page_id = create_page(&env, "回滚素材重登").await;
    save_blocks(
        &env,
        page_id,
        json!([{ "type": "banner", "props": { "images": [{ "asset_id": asset_id }] } }]),
    )
    .await;
    let (status, v1) = publish_page(&env, page_id).await;
    assert_eq!(status, StatusCode::OK, "{v1}");
    assert_eq!(v1["version_no"], 1);
    let (status, _) = save_blocks(&env, page_id, json!([])).await;
    assert_eq!(status, StatusCode::OK);
    let (status, v2) = publish_page(&env, page_id).await;
    assert_eq!(status, StatusCode::OK, "{v2}");
    assert_eq!(v2["version_no"], 2);
    let ref_count: i32 = sqlx::query_scalar("SELECT ref_count FROM asset WHERE id = $1")
        .bind(asset_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(ref_count, 0);

    // 回滚到仅目标版本引用的旧素材版本：必须重新登记 05 引用且 05 删除被 409 拦截
    let (status, rollback) = admin(
        &env,
        Method::POST,
        &format!("/admin/pages/{page_id}/rollback"),
        Some(json!({ "version_no": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rollback}");
    assert_eq!(rollback["version_no"], 3);
    let (_, mp) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    assert_eq!(mp["version_no"], 3);
    assert_eq!(mp["blocks"][0]["props"]["images"][0]["asset_id"], asset_id);
    let ref_count: i32 = sqlx::query_scalar("SELECT ref_count FROM asset WHERE id = $1")
        .bind(asset_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(ref_count, 1);
    let refs: Vec<(String, String, i64, String)> = sqlx::query_as(
        "SELECT module, target_type, target_id, field FROM asset_reference WHERE asset_id = $1",
    )
    .bind(asset_id)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        refs,
        vec![(
            "decoration".to_string(),
            "page".to_string(),
            page_id,
            "b0.img0".to_string()
        )]
    );
    let (status, blocked) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/{asset_id}"),
        ASSET_MANAGE,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{blocked}");
    assert_eq!(blocked["code"], "ASSET_IN_USE");

    // 再回滚到不含该素材的版本：引用应释放，05 可删除
    let (status, rollback_v2) = admin(
        &env,
        Method::POST,
        &format!("/admin/pages/{page_id}/rollback"),
        Some(json!({ "version_no": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rollback_v2}");
    assert_eq!(rollback_v2["version_no"], 4);
    let ref_count: i32 = sqlx::query_scalar("SELECT ref_count FROM asset WHERE id = $1")
        .bind(asset_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(ref_count, 0);
    let (status, deleted) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/{asset_id}"),
        ASSET_MANAGE,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    env.cleanup().await;
}

#[tokio::test]
async fn dec_d_06_01_rollback_to_version_with_deleted_asset_conflict() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let asset_id = make_asset(&env, "rollback-deleted.png").await;
    let page_id = create_page(&env, "回滚已删素材").await;
    save_blocks(
        &env,
        page_id,
        json!([{ "type": "banner", "props": { "images": [{ "asset_id": asset_id }] } }]),
    )
    .await;
    let (status, v1) = publish_page(&env, page_id).await;
    assert_eq!(status, StatusCode::OK, "{v1}");
    let (status, _) = save_blocks(&env, page_id, json!([notice_block("回滚前线上")])).await;
    assert_eq!(status, StatusCode::OK);
    let (status, v2) = publish_page(&env, page_id).await;
    assert_eq!(status, StatusCode::OK, "{v2}");
    assert_eq!(v2["version_no"], 2);
    // 素材不再被引用，05 软删成功
    let (status, deleted) = asset_request(
        &env,
        Method::DELETE,
        &format!("/admin/assets/{asset_id}"),
        ASSET_MANAGE,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");

    // 回滚到引用已软删素材的版本：409 ASSET_DELETED，事务回滚，线上与版本不变
    let (status, body) = admin(
        &env,
        Method::POST,
        &format!("/admin/pages/{page_id}/rollback"),
        Some(json!({ "version_no": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "ASSET_DELETED");
    let (_, detail) = admin_read(&env, &format!("/admin/pages/{page_id}")).await;
    assert_eq!(detail["status"], "published");
    assert_eq!(detail["published_version_no"], 2);
    assert_eq!(detail["blocks"][0]["type"], "notice");
    assert_eq!(detail["blocks"][0]["props"]["text"], "回滚前线上");
    let (_, versions) = admin_read(&env, &format!("/admin/pages/{page_id}/versions")).await;
    let nos: Vec<i64> = versions["versions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["version_no"].as_i64().unwrap())
        .collect();
    assert_eq!(nos, vec![2, 1]);
    let (_, mp) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    assert_eq!(mp["version_no"], 2);
    assert_eq!(mp["blocks"][0]["props"]["text"], "回滚前线上");
    let ref_count: i32 = sqlx::query_scalar("SELECT ref_count FROM asset WHERE id = $1")
        .bind(asset_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(ref_count, 0);
    let refs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM asset_reference WHERE asset_id = $1")
        .bind(asset_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(refs, 0);
    env.cleanup().await;
}

// ---------------- 券链路整改（第 1 批，后端侧） ----------------

fn utc_ts(year: i32, month: u32, day: u32, hour: u32, min: u32, sec: u32) -> chrono::DateTime<Utc> {
    Utc.with_ymd_and_hms(year, month, day, hour, min, sec)
        .unwrap()
}

#[allow(clippy::too_many_arguments)]
fn make_coupon_card(
    id: i64,
    name: &str,
    amount: i32,
    threshold: i32,
    valid_type: &str,
    valid_from: Option<chrono::DateTime<Utc>>,
    valid_to: Option<chrono::DateTime<Utc>>,
    valid_days: Option<i32>,
    status: &str,
    state: &str,
) -> CouponCard {
    CouponCard {
        template_id: id,
        name: name.to_string(),
        kind: if threshold == 0 {
            "no_threshold".to_string()
        } else {
            "full_reduction".to_string()
        },
        amount,
        threshold,
        valid_type: valid_type.to_string(),
        valid_from,
        valid_to,
        valid_days,
        status: status.to_string(),
        state: state.to_string(),
    }
}

#[tokio::test]
async fn dec_coupon_save_and_publish_block_missing_or_disabled_with_location() {
    if !require_env() {
        return;
    }
    let mut env = TestEnv::new().await.unwrap();
    let active = make_coupon_card(
        101,
        "可用券",
        500,
        1000,
        "fixed",
        Some(utc_ts(2026, 1, 1, 0, 0, 0)),
        Some(utc_ts(2027, 1, 1, 0, 0, 0)),
        None,
        "enabled",
        "active",
    );
    let disabled = make_coupon_card(
        104,
        "停用券",
        500,
        1000,
        "fixed",
        Some(utc_ts(2026, 1, 1, 0, 0, 0)),
        Some(utc_ts(2027, 1, 1, 0, 0, 0)),
        None,
        "disabled",
        "disabled",
    );
    let coupons = Arc::new(FakeCoupon::with_cards(vec![active.clone(), disabled]));
    env.set_decoration_deps(Arc::new(MemoryCache::new()), coupons.clone());
    let page_id = create_page(&env, "券校验页").await;

    // 保存草稿：不存在券 -> 404 + 定位「第 2 个区块 · 优惠券 → #999」
    let (status, body) = save_blocks(
        &env,
        page_id,
        json!([
            notice_block("前"),
            { "key": "blk_coupon_missing", "type": "coupon", "props": { "coupon_template_ids": [999] } }
        ]),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "COUPON_TEMPLATE_NOT_FOUND");
    assert_eq!(
        body["message"],
        "第 2 个区块 · 优惠券 → #999 不存在或已删除"
    );
    assert_eq!(body["field"], "blocks[1].props.coupon_template_ids");
    assert_eq!(body["details"]["block_index"], 1);
    assert_eq!(body["details"]["block_no"], 2);
    assert_eq!(body["details"]["block_type"], "coupon");
    assert_eq!(body["details"]["block_key"], "blk_coupon_missing");
    assert_eq!(body["details"]["coupon_template_id"], 999);
    assert_eq!(body["details"]["location"], "第 2 个区块 · 优惠券 → #999");
    assert_eq!(body["details"]["stage"], "save");

    // 自动保存同规则：已停用 -> 400 + 定位「第 1 个区块 · 优惠券 → #104」
    let (status, body) = save_blocks_autosave(
        &env,
        page_id,
        json!([{ "type": "coupon", "props": { "coupon_template_ids": [104] } }]),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "COUPON_DISABLED");
    assert_eq!(body["message"], "第 1 个区块 · 优惠券 → #104 已停用");
    assert_eq!(body["field"], "blocks[0].props.coupon_template_ids");
    assert_eq!(body["details"]["block_index"], 0);
    assert_eq!(body["details"]["block_no"], 1);
    assert_eq!(body["details"]["location"], "第 1 个区块 · 优惠券 → #104");
    assert_eq!(body["details"]["stage"], "save");
    // 失败不落库
    let (_, detail) = admin(&env, Method::GET, &format!("/admin/pages/{page_id}"), None).await;
    assert_eq!(detail["blocks"], json!([]));

    // 保存引用可用券的草稿成功且无 warning
    let (status, saved) = save_blocks(
        &env,
        page_id,
        json!([{ "key": "blk_coupon_pub", "type": "coupon", "props": { "coupon_template_ids": [101] } }]),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["warnings"], json!([]));

    // 发布时券已停用 -> 400 阻断且不生成版本
    let mut disabled_after = active.clone();
    disabled_after.status = "disabled".to_string();
    disabled_after.state = "disabled".to_string();
    coupons.set_cards(vec![disabled_after]);
    let (status, body) = publish_page(&env, page_id).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "COUPON_DISABLED");
    assert_eq!(body["message"], "第 1 个区块 · 优惠券 → #101 已停用");
    assert_eq!(body["field"], "blocks[0].props.coupon_template_ids");
    assert_eq!(body["details"]["block_key"], "blk_coupon_pub");
    assert_eq!(body["details"]["coupon_template_id"], 101);
    assert_eq!(body["details"]["location"], "第 1 个区块 · 优惠券 → #101");
    assert_eq!(body["details"]["stage"], "publish");
    let versions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM page_version WHERE page_id = $1")
        .bind(page_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(versions, 0);
    let status_row: String = sqlx::query_scalar("SELECT status FROM micro_page WHERE id = $1")
        .bind(page_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(status_row, "draft");

    // 发布时券模板已不存在 -> 404 阻断
    coupons.set_cards(vec![]);
    let (status, body) = publish_page(&env, page_id).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "COUPON_TEMPLATE_NOT_FOUND");
    assert_eq!(
        body["message"],
        "第 1 个区块 · 优惠券 → #101 不存在或已删除"
    );
    assert_eq!(body["details"]["stage"], "publish");
    env.cleanup().await;
}

#[tokio::test]
async fn dec_coupon_upcoming_and_ended_only_warn_and_preview_and_mp_share_cards() {
    if !require_env() {
        return;
    }
    let mut env = TestEnv::new().await.unwrap();
    let cards = vec![
        make_coupon_card(
            101,
            "满100减10",
            1000,
            10000,
            "fixed",
            Some(utc_ts(2025, 12, 31, 16, 0, 0)),
            Some(utc_ts(2027, 1, 31, 15, 59, 59)),
            None,
            "enabled",
            "active",
        ),
        make_coupon_card(
            102,
            "未开始券",
            600,
            3000,
            "fixed",
            Some(utc_ts(2027, 6, 1, 0, 0, 0)),
            Some(utc_ts(2027, 12, 31, 0, 0, 0)),
            None,
            "enabled",
            "upcoming",
        ),
        make_coupon_card(
            103,
            "已结束券",
            700,
            4000,
            "fixed",
            Some(utc_ts(2025, 1, 1, 0, 0, 0)),
            Some(utc_ts(2025, 12, 31, 0, 0, 0)),
            None,
            "enabled",
            "ended",
        ),
        make_coupon_card(
            104,
            "无门槛5元",
            500,
            0,
            "relative",
            None,
            None,
            Some(7),
            "enabled",
            "active",
        ),
    ];
    let coupons = Arc::new(FakeCoupon::with_cards(cards));
    env.set_decoration_deps(Arc::new(MemoryCache::new()), coupons.clone());
    let page_id = create_page(&env, "券警告与预览页").await;
    let blocks = json!([
        { "key": "blk_c1", "type": "coupon", "props": { "coupon_template_ids": [101, 102, 103, 104] } },
        notice_block("仍展示")
    ]);

    // 保存：未开始/已结束不阻断，返回 warnings 定位
    let (status, saved) = save_blocks(&env, page_id, blocks).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        saved["blocks"][0]["props"]["coupon_template_ids"],
        json!([101, 102, 103, 104])
    );
    let warnings = saved["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 2);
    assert_eq!(warnings[0]["code"], "COUPON_NOT_STARTED");
    assert_eq!(
        warnings[0]["message"],
        "第 1 个区块 · 优惠券 → #102 尚未开始（未到生效时间）"
    );
    assert_eq!(warnings[0]["block_index"], 0);
    assert_eq!(warnings[0]["block_no"], 1);
    assert_eq!(warnings[0]["block_type"], "coupon");
    assert_eq!(warnings[0]["block_key"], "blk_c1");
    assert_eq!(warnings[0]["coupon_template_id"], 102);
    assert_eq!(warnings[0]["location"], "第 1 个区块 · 优惠券 → #102");
    assert_eq!(warnings[1]["code"], "COUPON_ENDED");
    assert_eq!(
        warnings[1]["message"],
        "第 1 个区块 · 优惠券 → #103 已结束（已过失效时间）"
    );
    assert_eq!(warnings[1]["coupon_template_id"], 103);
    assert_eq!(warnings[1]["location"], "第 1 个区块 · 优惠券 → #103");

    // GET 详情同样返回 warnings
    let (status, detail) = admin(&env, Method::GET, &format!("/admin/pages/{page_id}"), None).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["warnings"].as_array().unwrap().len(), 2);

    // 预览：真实券卡字段 + warnings（不阻断）
    let (status, preview) = admin(
        &env,
        Method::GET,
        &format!("/admin/pages/{page_id}/preview"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(preview["warnings"].as_array().unwrap().len(), 2);
    assert_eq!(
        preview["blocks"][0]["props"]["coupon_template_ids"],
        json!([101, 102, 103, 104])
    );
    let preview_cards = preview["blocks"][0]["props"]["coupons"].as_array().unwrap();
    assert_eq!(preview_cards.len(), 4);
    assert_eq!(preview_cards[0]["template_id"], 101);
    assert_eq!(preview_cards[0]["name"], "满100减10");
    assert_eq!(preview_cards[0]["type"], "full_reduction");
    assert_eq!(preview_cards[0]["amount"], 1000);
    assert_eq!(preview_cards[0]["threshold"], 10000);
    assert_eq!(preview_cards[0]["valid_type"], "fixed");
    assert_eq!(preview_cards[0]["valid_from"], "2026-01-01T00:00:00+08:00");
    assert_eq!(preview_cards[0]["valid_to"], "2027-01-31T23:59:59+08:00");
    assert_eq!(preview_cards[0]["valid_days"], Value::Null);
    assert_eq!(preview_cards[0]["status"], "enabled");
    assert_eq!(preview_cards[0]["state"], "active");
    assert_eq!(preview_cards[1]["state"], "upcoming");
    assert_eq!(preview_cards[2]["state"], "ended");
    assert_eq!(preview_cards[3]["template_id"], 104);
    assert_eq!(preview_cards[3]["type"], "no_threshold");
    assert_eq!(preview_cards[3]["amount"], 500);
    assert_eq!(preview_cards[3]["threshold"], 0);
    assert_eq!(preview_cards[3]["valid_type"], "relative");
    assert_eq!(preview_cards[3]["valid_from"], Value::Null);
    assert_eq!(preview_cards[3]["valid_to"], Value::Null);
    assert_eq!(preview_cards[3]["valid_days"], 7);

    // 发布：不阻断；响应带 warnings；小程序已发布快照与预览同源同字段
    let (status, published) = publish_page(&env, page_id).await;
    assert_eq!(status, StatusCode::OK, "{published}");
    assert_eq!(published["version_no"], 1);
    assert_eq!(published["warnings"].as_array().unwrap().len(), 2);
    let (status, mp) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    assert_eq!(status, StatusCode::OK, "{mp}");
    assert_eq!(
        mp["blocks"][0]["props"]["coupons"],
        preview["blocks"][0]["props"]["coupons"]
    );
    env.cleanup().await;
}

#[tokio::test]
async fn dec_coupon_selector_api_and_real_marketing_gateway_roundtrip() {
    if !require_env() {
        return;
    }
    let mut env = TestEnv::new().await.unwrap();
    env.set_decoration_deps(
        Arc::new(MemoryCache::new()),
        Arc::new(MarketingCouponGateway::new(env.marketing_service.clone())),
    );

    async fn create_coupon(env: &TestEnv, body: Value) -> i64 {
        let (status, res) = request(
            env,
            Method::POST,
            "/admin/marketing/coupons",
            Some((710, "marketing:coupon")),
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "create coupon failed: {res}");
        res["id"].as_i64().unwrap()
    }

    let active_id = create_coupon(
        &env,
        json!({
            "name": "满100减10", "type": "full_reduction", "amount": 1000, "threshold": 10000,
            "valid_type": "fixed", "valid_from": "2026-12-01T00:00:00Z", "valid_to": "2026-12-31T15:59:59Z",
            "total_qty": 100, "per_user_limit": 1
        }),
    )
    .await;
    let disabled_id = create_coupon(
        &env,
        json!({
            "name": "停用券", "type": "full_reduction", "amount": 800, "threshold": 5000,
            "valid_type": "fixed", "valid_from": "2026-12-01T00:00:00Z", "valid_to": "2026-12-31T15:59:59Z",
            "total_qty": 100, "per_user_limit": 1
        }),
    )
    .await;
    let (status, res) = request(
        &env,
        Method::POST,
        &format!("/admin/marketing/coupons/{disabled_id}/disable"),
        Some((710, "marketing:coupon")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{res}");
    let upcoming_id = create_coupon(
        &env,
        json!({
            "name": "未开始券", "type": "full_reduction", "amount": 600, "threshold": 3000,
            "valid_type": "fixed", "valid_from": "2027-01-01T00:00:00Z", "valid_to": "2027-02-01T00:00:00Z",
            "total_qty": 100, "per_user_limit": 1
        }),
    )
    .await;
    let ended_id = create_coupon(
        &env,
        json!({
            "name": "已结束券", "type": "full_reduction", "amount": 700, "threshold": 4000,
            "valid_type": "fixed", "valid_from": "2026-01-01T00:00:00Z", "valid_to": "2026-02-01T00:00:00Z",
            "total_qty": 100, "per_user_limit": 1
        }),
    )
    .await;

    // 选择器复用既有营销券列表接口：按名称搜索，返回选择器所需字段
    let (status, list) = request(
        &env,
        Method::GET,
        "/admin/marketing/coupons?keyword=满100&page_size=50",
        Some((711, "marketing:read")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let items = list["items"].as_array().unwrap();
    assert!(
        items.iter().any(|it| {
            it["id"] == active_id
                && it["name"] == "满100减10"
                && it["amount"] == 1000
                && it["threshold"] == 10000
                && it["valid_type"] == "fixed"
                && it["valid_from"] == "2026-12-01T08:00:00+08:00"
                && it["valid_to"] == "2026-12-31T23:59:59+08:00"
                && it["status"] == "enabled"
                && it["state"] == "active"
        }),
        "{list}"
    );

    // 保存：停用/不存在阻断（真实 10 网关）
    let page_block = create_page(&env, "真实券发布阻断页").await;
    let (status, saved) = save_blocks(
        &env,
        page_block,
        json!([{ "type": "coupon", "props": { "coupon_template_ids": [active_id] } }]),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, body) = save_blocks(
        &env,
        page_block,
        json!([{ "type": "coupon", "props": { "coupon_template_ids": [disabled_id] } }]),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "COUPON_DISABLED");
    let (status, body) = save_blocks(
        &env,
        page_block,
        json!([{ "type": "coupon", "props": { "coupon_template_ids": [999999] } }]),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "COUPON_TEMPLATE_NOT_FOUND");

    // 发布阶段：草稿存有可用券，随后券被停用 -> 发布阻断且不生成版本
    let (status, res) = request(
        &env,
        Method::POST,
        &format!("/admin/marketing/coupons/{active_id}/disable"),
        Some((710, "marketing:coupon")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{res}");
    let (status, body) = publish_page(&env, page_block).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "COUPON_DISABLED");
    assert_eq!(
        body["message"],
        format!("第 1 个区块 · 优惠券 → #{active_id} 已停用")
    );
    assert_eq!(body["details"]["stage"], "publish");
    let versions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM page_version WHERE page_id = $1")
        .bind(page_block)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(versions, 0);

    // 重新启用后：未开始/已结束只警告；预览/发布/小程序真实卡字段一致
    let (status, res) = request(
        &env,
        Method::POST,
        &format!("/admin/marketing/coupons/{active_id}/enable"),
        Some((710, "marketing:coupon")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{res}");
    let page_id = create_page(&env, "真实券预览页").await;
    let (status, saved) = save_blocks(
        &env,
        page_id,
        json!([{ "key": "blk_real", "type": "coupon", "props": { "coupon_template_ids": [active_id, upcoming_id, ended_id] } }]),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let warns = saved["warnings"].as_array().unwrap();
    assert_eq!(warns.len(), 2);
    assert_eq!(warns[0]["code"], "COUPON_NOT_STARTED");
    assert_eq!(warns[0]["coupon_template_id"], upcoming_id);
    assert_eq!(warns[1]["code"], "COUPON_ENDED");
    assert_eq!(warns[1]["coupon_template_id"], ended_id);

    let (status, preview) = admin(
        &env,
        Method::GET,
        &format!("/admin/pages/{page_id}/preview"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let cards = preview["blocks"][0]["props"]["coupons"].as_array().unwrap();
    assert_eq!(cards.len(), 3);
    assert_eq!(cards[0]["template_id"], active_id);
    assert_eq!(cards[0]["name"], "满100减10");
    assert_eq!(cards[0]["amount"], 1000);
    assert_eq!(cards[0]["threshold"], 10000);
    assert_eq!(cards[0]["valid_type"], "fixed");
    assert_eq!(cards[0]["valid_from"], "2026-12-01T08:00:00+08:00");
    assert_eq!(cards[0]["valid_to"], "2026-12-31T23:59:59+08:00");
    assert_eq!(cards[0]["state"], "active");
    assert_eq!(cards[1]["state"], "upcoming");
    assert_eq!(cards[2]["state"], "ended");

    let (status, published) = publish_page(&env, page_id).await;
    assert_eq!(status, StatusCode::OK, "{published}");
    assert_eq!(published["warnings"].as_array().unwrap().len(), 2);
    let (status, mp) = api(&env, Method::GET, &format!("/api/page/{page_id}"), None).await;
    assert_eq!(status, StatusCode::OK, "{mp}");
    assert_eq!(
        mp["blocks"][0]["props"]["coupons"],
        preview["blocks"][0]["props"]["coupons"]
    );
    env.cleanup().await;
}

// ---------------- UX8 契约二：公开 GET /api/brand ----------------

async fn ux8_brand_get(
    router: &axum::Router,
    xff: Option<&str>,
    bearer: Option<&str>,
) -> (StatusCode, axum::http::HeaderMap, String) {
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    let mut builder = axum::http::Request::builder()
        .method(Method::GET)
        .uri("/api/brand");
    if let Some(ip) = xff {
        builder = builder.header("x-forwarded-for", ip);
    }
    if let Some(token) = bearer {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    let res = router
        .clone()
        .oneshot(builder.body(axum::body::Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
}

#[derive(Default)]
struct Ux8RecordingCache {
    inner: MemoryCache,
    sets: std::sync::Mutex<Vec<(String, String, u64)>>,
}

#[async_trait::async_trait]
impl shop_domain::decoration::DecorationCache for Ux8RecordingCache {
    async fn get(&self, key: &str) -> Result<Option<String>, String> {
        shop_domain::decoration::DecorationCache::get(&self.inner, key).await
    }

    async fn set(&self, key: &str, value: &str, ttl_seconds: u64) -> Result<(), String> {
        self.sets
            .lock()
            .unwrap()
            .push((key.to_string(), value.to_string(), ttl_seconds));
        shop_domain::decoration::DecorationCache::set(&self.inner, key, value, ttl_seconds).await
    }

    async fn del(&self, keys: &[String]) -> Result<(), String> {
        shop_domain::decoration::DecorationCache::del(&self.inner, keys).await
    }
}

struct Ux8FailingCache;

#[async_trait::async_trait]
impl shop_domain::decoration::DecorationCache for Ux8FailingCache {
    async fn get(&self, _key: &str) -> Result<Option<String>, String> {
        Err("simulated cache get outage".to_string())
    }

    async fn set(&self, _key: &str, _value: &str, _ttl_seconds: u64) -> Result<(), String> {
        Err("simulated cache set outage".to_string())
    }

    async fn del(&self, _keys: &[String]) -> Result<(), String> {
        Err("simulated cache del outage".to_string())
    }
}

#[tokio::test]
async fn ux8_public_brand_anonymous_shape_and_bearer_ignored() {
    if !require_env() {
        return;
    }
    let mut env = TestEnv::new().await.unwrap();
    env.set_memory_decoration_cache();

    sqlx::query("DELETE FROM shop_profile")
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, headers, raw) = ux8_brand_get(&env.router, None, None).await;
    assert_eq!(status, StatusCode::OK, "{raw}");
    assert_eq!(
        raw,
        "{\"configured\":false,\"name\":null,\"logo_url\":null}"
    );
    assert_eq!(headers.get("cache-control").unwrap(), "public, max-age=60");
    assert!(headers.get("retry-after").is_none());
    assert!(headers.get("set-cookie").is_none());

    let (status, saved) = admin_with(
        &env,
        402,
        SHOP_MANAGE,
        Method::PATCH,
        "/admin/shop",
        Some(json!({
            "name": "HOPE严选旗舰店",
            "logo_url": "https://oss.test.example.com/logo.png"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");

    let (status, _, anon_raw) = ux8_brand_get(&env.router, None, None).await;
    assert_eq!(status, StatusCode::OK, "{anon_raw}");
    let anon: Value = serde_json::from_str(&anon_raw).unwrap();
    assert_eq!(anon["configured"], true);
    assert_eq!(anon["name"], "HOPE严选旗舰店");
    assert_eq!(anon["logo_url"], "https://oss.test.example.com/logo.png");
    assert_eq!(anon.as_object().unwrap().len(), 3, "只返回 3 个键: {anon}");

    let (status, admin_brand) =
        admin_with(&env, 403, DECO_READ, Method::GET, "/admin/brand", None).await;
    assert_eq!(status, StatusCode::OK, "{admin_brand}");
    assert_eq!(&anon, &admin_brand, "公开与后台品牌字段值一致");

    let (status, _, invalid_bearer_raw) =
        ux8_brand_get(&env.router, None, Some("invalid.expired.token")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        invalid_bearer_raw, anon_raw,
        "无效 Bearer 不影响公开品牌响应"
    );
    let (mp_token, _) = mp_login_user(&env, "ux8-brand-mp", "13900005551").await;
    let (status, _, mp_bearer_raw) = ux8_brand_get(&env.router, None, Some(&mp_token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        mp_bearer_raw, anon_raw,
        "真实 MP Bearer 也不改变公开品牌响应"
    );

    let (status, unauth_admin) = api(&env, Method::GET, "/admin/brand", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{unauth_admin}");
    let (status, denied) = admin_with(
        &env,
        404,
        DECO_EDIT,
        Method::PATCH,
        "/admin/shop",
        Some(json!({ "name": "越权改名" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
    env.cleanup().await;
}

#[tokio::test]
async fn ux8_public_brand_cache_invalidation_h1_and_fallbacks() {
    if !require_env() {
        return;
    }
    let mut env = TestEnv::new().await.unwrap();
    let recording = Arc::new(Ux8RecordingCache::default());
    env.set_decoration_deps(
        recording.clone(),
        Arc::new(shop_domain::decoration::UnconnectedCouponGateway),
    );
    let (status, b1) = admin_with(
        &env,
        402,
        SHOP_MANAGE,
        Method::PATCH,
        "/admin/shop",
        Some(json!({
            "name": "首次品牌名",
            "logo_url": "https://oss.test.example.com/logo-v1.png"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{b1}");

    let (status, _, raw1) = ux8_brand_get(&env.router, None, None).await;
    assert_eq!(status, StatusCode::OK, "{raw1}");
    {
        let sets = recording.sets.lock().unwrap();
        let brand_sets: Vec<_> = sets
            .iter()
            .filter(|(key, _, _)| key == "brand:public")
            .collect();
        assert_eq!(brand_sets.len(), 1, "首次回源写入一次缓存: {sets:?}");
        assert_eq!(brand_sets[0].2, 60, "缓存 TTL 必须为 60 秒");
    }

    sqlx::query("UPDATE shop_profile SET name = 'DB直改不应立即生效'")
        .execute(&env.pool)
        .await
        .unwrap();
    let (status, _, raw2) = ux8_brand_get(&env.router, None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(raw1, raw2, "第二次请求必须命中 brand:public 缓存");

    let (status, saved2) = admin_with(
        &env,
        402,
        SHOP_MANAGE,
        Method::PATCH,
        "/admin/shop",
        Some(json!({ "name": "保存后的新品牌名" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved2}");
    let (status, _, raw3) = ux8_brand_get(&env.router, None, None).await;
    assert_eq!(status, StatusCode::OK);
    let v3: Value = serde_json::from_str(&raw3).unwrap();
    assert_eq!(v3["name"], "保存后的新品牌名");
    {
        let sets = recording.sets.lock().unwrap();
        assert_eq!(
            sets.iter().filter(|(k, _, _)| k == "brand:public").count(),
            2,
            "保存失效后重新回源写缓存"
        );
    }

    const PROXY: &str = "https://test3.aition.xin/oss-file";
    const DIRECT: &str = "https://rust-b2c.oss-cn-beijing.aliyuncs.com";
    const LOGO_KEY: &str = "assets/2026/12/1798376921684-h1test.png";
    let proxy_logo = format!("{PROXY}/{LOGO_KEY}");
    let (status, b_h1) = admin_with(
        &env,
        402,
        SHOP_MANAGE,
        Method::PATCH,
        "/admin/shop",
        Some(json!({ "logo_url": proxy_logo })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{b_h1}");

    let policy =
        shop_infra::image_url::ImageUrlPolicy::from_config(shop_infra::image_url::ImageUrlConfig {
            normalize_enabled: true,
            normalize_percent: 100,
            legacy_proxy_base: PROXY.to_string(),
            direct_base_url: DIRECT.to_string(),
            thumbnail_enabled: false,
            thumbnail_webp_enabled: false,
        });
    let h1_router = env.router_with_image_url_policy(policy);
    let (status, _, h1_raw) = ux8_brand_get(&h1_router, None, None).await;
    assert_eq!(status, StatusCode::OK, "{h1_raw}");
    let h1_val: Value = serde_json::from_str(&h1_raw).unwrap();
    assert!(
        h1_val["logo_url"].as_str().unwrap().starts_with(DIRECT),
        "H1 开启后响应 logo_url 映射为直连域名: {h1_val}"
    );
    let cached_raw = recording
        .inner
        .get_raw("brand:public")
        .expect("brand:public 已写缓存");
    let cached_val: Value = serde_json::from_str(&cached_raw).unwrap();
    assert_eq!(
        cached_val["logo_url"], proxy_logo,
        "缓存存原始未映射视图，不得被 H1 出口映射污染"
    );
    assert_eq!(cached_val.as_object().unwrap().len(), 3);

    env.set_decoration_deps(
        Arc::new(Ux8FailingCache),
        Arc::new(shop_domain::decoration::UnconnectedCouponGateway),
    );
    let (status, _, fail_raw1) = ux8_brand_get(&env.router, Some("198.51.100.201"), None).await;
    assert_eq!(status, StatusCode::OK, "{fail_raw1}");
    let (status, saved3) = admin_with(
        &env,
        402,
        SHOP_MANAGE,
        Method::PATCH,
        "/admin/shop",
        Some(json!({ "name": "缓存故障期品牌" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved3}");
    let (status, _, fail_raw2) = ux8_brand_get(&env.router, Some("198.51.100.202"), None).await;
    assert_eq!(status, StatusCode::OK, "{fail_raw2}");
    let fv: Value = serde_json::from_str(&fail_raw2).unwrap();
    assert_eq!(fv["name"], "缓存故障期品牌");

    let bad_pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(std::time::Duration::from_millis(800))
        .connect_lazy("postgres://ux8_nobody:ux8_pw@127.0.0.1:1/ux8_missing")
        .unwrap();
    let bad_decoration = Arc::new(shop_infra::decoration::DecorationService::new(
        shop_infra::decoration::DecorationServiceDeps {
            pool: bad_pool,
            assets: Arc::new(shop_infra::asset::SqlAssetGateway::new(
                env.asset_service.clone(),
            )),
            coupons: Arc::new(shop_domain::decoration::UnconnectedCouponGateway),
            operation_log: Arc::new(shop_infra::settings::SqlOperationLogGateway::new(
                env.pool.clone(),
            )),
            clock: env.clock.clone(),
            cache: Arc::new(MemoryCache::new()),
        },
    ));
    let bad_state = shop_api::AppState::new_with_services(
        env.service.clone(),
        env.inventory_service.clone(),
        env.asset_service.clone(),
    )
    .with_decoration_service(bad_decoration);
    let bad_router = shop_api::build_router(bad_state);
    let (status, headers, err_raw) = ux8_brand_get(&bad_router, Some("198.51.100.203"), None).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{err_raw}");
    let err_json: Value = serde_json::from_str(&err_raw).unwrap();
    assert_eq!(err_json["code"], "INTERNAL_ERROR");
    assert_eq!(err_json["message"], "数据库操作失败");
    assert_eq!(headers.get("cache-control").unwrap(), "no-store");
    assert!(headers.get("retry-after").is_none());

    env.cleanup().await;
}

#[tokio::test]
async fn ux8_public_brand_rate_limit_per_ip_and_headers() {
    if !require_env() {
        return;
    }
    let mut env = TestEnv::new().await.unwrap();
    env.set_memory_decoration_cache();

    let ip1 = "198.51.100.10";
    for i in 1..=120 {
        let (status, headers, raw) = ux8_brand_get(&env.router, Some(ip1), None).await;
        assert_eq!(status, StatusCode::OK, "第 {i} 次应 200: {raw}");
        assert_eq!(headers.get("cache-control").unwrap(), "public, max-age=60");
        assert!(headers.get("set-cookie").is_none());
    }
    let (status, headers, limited_raw) = ux8_brand_get(&env.router, Some(ip1), None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{limited_raw}");
    let limited: Value = serde_json::from_str(&limited_raw).unwrap();
    assert_eq!(limited["code"], "BRAND_RATE_LIMITED");
    assert_eq!(limited["message"], "请求过于频繁，请稍后重试");
    assert_eq!(limited["details"]["limit"], 120);
    assert_eq!(limited["details"]["window_secs"], 60);
    assert_eq!(headers.get("retry-after").unwrap(), "60");
    assert_eq!(headers.get("cache-control").unwrap(), "no-store");
    assert!(headers.get("set-cookie").is_none());

    let (status, _, other_ip_raw) = ux8_brand_get(&env.router, Some("198.51.100.11"), None).await;
    assert_eq!(status, StatusCode::OK, "{other_ip_raw}");

    let chain = "198.51.100.12, 10.0.0.1";
    for _ in 0..120 {
        let (status, _, _) = ux8_brand_get(&env.router, Some(chain), None).await;
        assert_eq!(status, StatusCode::OK);
    }
    let (status, _, _) = ux8_brand_get(&env.router, Some(chain), None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    let (status, _, _) = ux8_brand_get(&env.router, Some("198.51.100.12, 172.16.0.1"), None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    let (status, _, _) = ux8_brand_get(&env.router, Some("198.51.100.13, 10.0.0.1"), None).await;
    assert_eq!(status, StatusCode::OK);
    env.cleanup().await;
}
