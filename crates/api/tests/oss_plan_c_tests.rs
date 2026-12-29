#![allow(dead_code)]

mod common;

use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use common::{admin_write, png_image, require_env, upload_asset_ok, TestEnv, ASSET_SUPER_ADMIN};
use serde_json::{json, Value};
use shop_infra::image_url::{ImageUrlConfig, ImageUrlPolicy};
use tower::ServiceExt;

const DIRECT: &str = "https://rust-b2c.oss-cn-beijing.aliyuncs.com";
const PROXY: &str = "https://test3.aition.xin/oss-file";
const LEGACY_KEY: &str = "assets/2026/12/1798376921684-h1test.png";
const LIST_PROCESS_WEBP: &str =
    "image/auto-orient,1/resize,m_lfit,w_480,h_480,limit_1/format,webp/quality,Q_80";
const LIST_PROCESS_FB: &str = "image/auto-orient,1/resize,m_lfit,w_480,h_480,limit_1";
const DETAIL_PROCESS_WEBP: &str =
    "image/auto-orient,1/resize,m_lfit,w_1080,h_4800,limit_1/format,webp/quality,Q_82";
const DETAIL_PROCESS_FB: &str = "image/auto-orient,1/resize,m_lfit,w_1080,h_4800,limit_1";

struct Fixture {
    asset_id: i64,
    logo_asset_id: i64,
    product_id: i64,
    page_id: i64,
    proxy_url: String,
    logo_proxy_url: String,
    legacy_asset_urls_before: Vec<String>,
    product_main_before: String,
    page_snapshot_before: Value,
}

fn policy(h1_on: bool, percent: u8, thumb_on: bool, webp_on: bool) -> ImageUrlPolicy {
    ImageUrlPolicy::from_config(ImageUrlConfig {
        normalize_enabled: h1_on,
        normalize_percent: percent,
        legacy_proxy_base: PROXY.to_string(),
        direct_base_url: DIRECT.to_string(),
        thumbnail_enabled: thumb_on,
        thumbnail_webp_enabled: webp_on,
    })
}

async fn raw_req(
    router: &Router,
    method: Method,
    uri: &str,
    bearer: Option<&str>,
    service_token: bool,
    body: Option<Value>,
) -> (StatusCode, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = bearer {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    if service_token {
        builder = builder.header("x-service-token", common::SERVICE_TOKEN);
    }
    let payload = match body {
        Some(v) => {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            serde_json::to_vec(&v).unwrap()
        }
        None => Vec::new(),
    };
    let req = builder.body(Body::from(payload)).unwrap();
    let resp = router.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), 8 * 1024 * 1024)
        .await
        .unwrap()
        .to_vec();
    (status, bytes)
}

async fn get_json(router: &Router, uri: &str, bearer: Option<&str>, service_token: bool) -> Value {
    let (status, bytes) = raw_req(router, Method::GET, uri, bearer, service_token, None).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "GET {uri} failed: {}",
        String::from_utf8_lossy(&bytes)
    );
    serde_json::from_slice(&bytes).unwrap()
}

async fn seed_fixture(env: &TestEnv) -> Fixture {
    let asset_id = upload_asset_ok(
        env,
        "fixture-main.png",
        png_image(4096, 1200, 900),
        "image/png",
        1200,
        900,
        None,
    )
    .await;
    let logo_asset_id = upload_asset_ok(
        env,
        "fixture-logo.png",
        png_image(4096, 400, 400),
        "image/png",
        400,
        400,
        None,
    )
    .await;

    let proxy_url = format!("{PROXY}/{LEGACY_KEY}");
    let logo_proxy_url = format!("{PROXY}/assets/2026/12/h1-logo.png");
    sqlx::query("UPDATE asset SET url = $1, object_key = $2 WHERE id = $3")
        .bind(&proxy_url)
        .bind(LEGACY_KEY)
        .bind(asset_id)
        .execute(&env.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE asset SET url = $1, object_key = $2 WHERE id = $3")
        .bind(&logo_proxy_url)
        .bind("assets/2026/12/h1-logo.png")
        .bind(logo_asset_id)
        .execute(&env.pool)
        .await
        .unwrap();

    let admin_token = env.auth_token(9501, ASSET_SUPER_ADMIN).await;
    let (status, bytes) = raw_req(
        &env.router,
        Method::PUT,
        "/admin/shop",
        Some(&admin_token),
        false,
        Some(json!({ "logo_asset_id": logo_asset_id })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "set shop logo failed: {}",
        String::from_utf8_lossy(&bytes)
    );

    let (status, cat_body) = admin_write(
        env,
        Method::POST,
        "/admin/categories",
        Some(json!({
            "name": "方案C测试分类",
            "sort_no": 1,
            "image": { "url": format!("{PROXY}/assets/2026/12/cat-cover.png") }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create category failed: {cat_body}");
    let root_id = cat_body["id"].as_i64().unwrap();
    let (status, child_body) = admin_write(
        env,
        Method::POST,
        "/admin/categories",
        Some(json!({
            "name": "方案C二级分类",
            "parent_id": root_id,
            "sort_no": 1,
            "image": { "url": format!("{PROXY}/assets/2026/12/cat-child-cover.png") }
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "create child category failed: {child_body}"
    );
    let category_id = child_body["id"].as_i64().unwrap();

    let detail_html =
        format!("<p>纯文本 {proxy_url} 不改</p><img src=\"{proxy_url}\" alt=\"主图\">");
    let (status, body) = admin_write(
        env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": "方案C集成测试商品",
            "spu_code": "SPU-H1-C-001",
            "category_id": category_id,
            "main_image": { "url": proxy_url },
            "images": [
                { "url": proxy_url },
                { "url": "https://external.example.com/keep.png" }
            ],
            "detail_html": detail_html,
            "spec_groups": [],
            "skus": [{ "code": "H1-C-SKU-1", "price_cents": 1990 }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create product failed: {body}");
    let product_id = body["id"].as_i64().unwrap();
    let (status, published) = admin_write(
        env,
        Method::POST,
        &format!("/admin/products/{product_id}/publish"),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "publish product failed: {published}"
    );

    let (status, bytes) = raw_req(
        &env.router,
        Method::POST,
        "/admin/pages",
        Some(&admin_token),
        false,
        Some(json!({ "name": "方案C集成测试页" })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "create page failed: {}",
        String::from_utf8_lossy(&bytes)
    );
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    let page_id = body["id"].as_i64().unwrap();
    let blocks = json!([
        {
            "type": "banner",
            "props": {
                "images": [{ "asset_id": asset_id }],
                "interval_seconds": 4,
                "height": 172
            }
        },
        {
            "type": "richtext",
            "props": {
                "html": format!("<p>富文本正文 {proxy_url}</p><img src=\"{proxy_url}\">")
            }
        }
    ]);
    let (status, bytes) = raw_req(
        &env.router,
        Method::PATCH,
        &format!("/admin/pages/{page_id}"),
        Some(&admin_token),
        false,
        Some(json!({ "blocks": blocks })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "save page failed: {}",
        String::from_utf8_lossy(&bytes)
    );
    let (status, bytes) = raw_req(
        &env.router,
        Method::POST,
        &format!("/admin/pages/{page_id}/publish"),
        Some(&admin_token),
        false,
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "publish page failed: {}",
        String::from_utf8_lossy(&bytes)
    );

    let product_main_before: String =
        sqlx::query_scalar("SELECT main_image_url FROM product WHERE id = $1")
            .bind(product_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(product_main_before, proxy_url);
    let legacy_asset_urls_before: Vec<String> =
        sqlx::query_scalar("SELECT url FROM asset WHERE id IN ($1, $2) ORDER BY id")
            .bind(asset_id)
            .bind(logo_asset_id)
            .fetch_all(&env.pool)
            .await
            .unwrap();
    let page_snapshot_before: Value = sqlx::query_scalar(
        "SELECT snapshot FROM page_version WHERE page_id = $1 ORDER BY version_no DESC LIMIT 1",
    )
    .bind(page_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();

    Fixture {
        asset_id,
        logo_asset_id,
        product_id,
        page_id,
        proxy_url,
        logo_proxy_url,
        legacy_asset_urls_before,
        product_main_before,
        page_snapshot_before,
    }
}

async fn assert_db_unchanged(env: &TestEnv, fixture: &Fixture) {
    let asset_urls: Vec<String> =
        sqlx::query_scalar("SELECT url FROM asset WHERE id IN ($1, $2) ORDER BY id")
            .bind(fixture.asset_id)
            .bind(fixture.logo_asset_id)
            .fetch_all(&env.pool)
            .await
            .unwrap();
    assert_eq!(
        asset_urls, fixture.legacy_asset_urls_before,
        "asset.url 落库值不得被出口映射改动"
    );
    let product_main: String =
        sqlx::query_scalar("SELECT main_image_url FROM product WHERE id = $1")
            .bind(fixture.product_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(
        product_main, fixture.product_main_before,
        "product.main_image_url 落库值不得被改动"
    );
    let snapshot: Value = sqlx::query_scalar(
        "SELECT snapshot FROM page_version WHERE page_id = $1 ORDER BY version_no DESC LIMIT 1",
    )
    .bind(fixture.page_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        snapshot, fixture.page_snapshot_before,
        "装修发布快照落库值不得被改动"
    );
}

fn endpoint_uris(fixture: &Fixture) -> Vec<(String, bool, bool)> {
    // (uri, use_admin_bearer, use_service_token)
    vec![
        ("/admin/assets?page=1&size=50".to_string(), true, false),
        (format!("/admin/assets/{}", fixture.asset_id), true, false),
        ("/admin/assets/picker".to_string(), true, false),
        (
            "/admin/products?page=1&page_size=20".to_string(),
            true,
            false,
        ),
        (
            format!("/admin/products/{}", fixture.product_id),
            true,
            false,
        ),
        ("/mp/products?page=1&page_size=20".to_string(), false, false),
        (format!("/mp/products/{}", fixture.product_id), false, false),
        ("/api/shop".to_string(), false, false),
        ("/admin/shop".to_string(), true, false),
        ("/admin/brand".to_string(), true, false),
        ("/api/nav".to_string(), false, false),
        (format!("/api/page/{}", fixture.page_id), false, false),
        (
            format!("/internal/decoration/pages/{}", fixture.page_id),
            false,
            true,
        ),
        (
            format!("/admin/pages/{}/preview", fixture.page_id),
            true,
            false,
        ),
        (
            format!("/admin/pages/{}/versions", fixture.page_id),
            true,
            false,
        ),
    ]
}

#[tokio::test]
async fn default_and_off_switches_are_byte_identical_and_c1_keys_are_v2() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();

    let mut alpha_key = None;
    for (idem, filename) in [
        ("c1-ticket-alpha-0001", "原始私密文件名-请勿入key.png"),
        ("c1-ticket-alpha-0001", "重名不同文件.png"),
        ("c1-ticket-beta-0002", "third.png"),
    ] {
        let (status, body) = common::asset_request_as(
            &env,
            300,
            common::ASSET_ALL,
            Method::POST,
            "/admin/assets/upload-ticket",
            Some(json!({
                "filename": filename,
                "size_bytes": 4096,
                "mime": "image/png",
                "idempotency_key": idem
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let key = body["object_key"].as_str().unwrap();
        let hex_part = key
            .strip_prefix("assets/v2/")
            .and_then(|s| s.strip_suffix(".png"))
            .unwrap_or_else(|| panic!("bad v2 key: {key}"));
        assert_eq!(hex_part.len(), 32);
        assert!(hex_part
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        assert!(!key.contains("原始") && !key.contains("私密"));
        match (idem, &alpha_key) {
            ("c1-ticket-alpha-0001", None) => alpha_key = Some(key.to_string()),
            ("c1-ticket-alpha-0001", Some(first)) => {
                assert_eq!(key, first, "同一幂等键重放返回同一 v2 随机 key")
            }
            (_, Some(first)) => assert_ne!(key, first, "不同幂等键生成不同 v2 随机 key"),
            _ => unreachable!(),
        }
    }

    let mut env = env;
    env.set_memory_decoration_cache();
    let fixture = seed_fixture(&env).await;
    let admin_token = env.auth_token(9502, ASSET_SUPER_ADMIN).await;

    let default_router = env.router_with_image_url_policy(ImageUrlPolicy::from_env());
    let off_100_router = env.router_with_image_url_policy(policy(false, 100, false, true));
    let thumb_only_off_h1 = env.router_with_image_url_policy(policy(false, 0, true, true));

    for (uri, admin, service) in endpoint_uris(&fixture) {
        let bearer = if admin {
            Some(admin_token.as_str())
        } else {
            None
        };
        let (s1, default_bytes) =
            raw_req(&env.router, Method::GET, &uri, bearer, service, None).await;
        let (s2, explicit_off_bytes) =
            raw_req(&default_router, Method::GET, &uri, bearer, service, None).await;
        let (s3, off_100_bytes) =
            raw_req(&off_100_router, Method::GET, &uri, bearer, service, None).await;
        assert!(
            s1 == StatusCode::OK && s2 == s1 && s3 == s1,
            "{uri}: {s1}/{s2}/{s3}"
        );
        assert_eq!(
            default_bytes, explicit_off_bytes,
            "默认策略须逐字节一致: {uri}"
        );
        assert_eq!(
            default_bytes, off_100_bytes,
            "H1 关（percent=100/webp=true 仍关）须逐字节一致: {uri}"
        );
        let text = String::from_utf8(default_bytes).unwrap();
        assert!(
            !text.contains("x-oss-process"),
            "{uri} 默认不得含缩略图参数"
        );
        assert!(
            !text.contains("thumbnail_url"),
            "{uri} 默认不得下发 thumbnail_url 字段"
        );
        if uri == "/api/shop" {
            assert!(
                text.contains(&fixture.logo_proxy_url),
                "{uri} 默认应返回原 Logo 代理链接: {text}"
            );
        } else if uri.starts_with("/mp/products/") || uri == "/admin/products/{}" {
            assert!(
                text.contains(&fixture.proxy_url),
                "{uri} 默认应返回原商品代理链接: {text}"
            );
        }
    }

    // 仅开缩略图但 H1 关闭时，代理链接不强加缩略图参数，也验证开关互不影响关闭路径。
    for (uri, admin, service) in endpoint_uris(&fixture) {
        if uri == "/api/nav" || uri == "/admin/brand" {
            continue;
        }
        let bearer = if admin {
            Some(admin_token.as_str())
        } else {
            None
        };
        let (status, bytes) =
            raw_req(&thumb_only_off_h1, Method::GET, &uri, bearer, service, None).await;
        assert_eq!(status, StatusCode::OK);
        let text = String::from_utf8(bytes).unwrap();
        assert!(
            text.contains(&fixture.proxy_url) || !uri.contains("products"),
            "{uri} 代理链接不被缩略图改写: {text}"
        );
    }

    assert_db_unchanged(&env, &fixture).await;
}

#[tokio::test]
async fn h1_gray_switch_cache_safety_and_db_immutability() {
    if !require_env() {
        return;
    }
    let mut env = TestEnv::new().await.unwrap();
    env.set_memory_decoration_cache();
    let fixture = seed_fixture(&env).await;
    let admin_token = env.auth_token(9503, ASSET_SUPER_ADMIN).await;

    let off_router = env.router_with_image_url_policy(ImageUrlPolicy::default());
    let mut baseline = Vec::new();
    for (uri, admin, service) in endpoint_uris(&fixture) {
        let bearer = if admin {
            Some(admin_token.as_str())
        } else {
            None
        };
        let (s0, b0) = raw_req(&off_router, Method::GET, &uri, bearer, service, None).await;
        assert_eq!(s0, StatusCode::OK, "{uri}");
        let (s1, b1) = raw_req(&off_router, Method::GET, &uri, bearer, service, None).await;
        assert_eq!(s1, s0);
        assert_eq!(b0, b1);
        baseline.push((uri, admin, service, b0));
    }

    // 开关打开但比例为 0：与基线逐字节一致。
    let zero_router = env.router_with_image_url_policy(policy(true, 0, false, false));
    for (uri, admin, service, expected) in &baseline {
        let bearer = if *admin {
            Some(admin_token.as_str())
        } else {
            None
        };
        let (status, bytes) = raw_req(&zero_router, Method::GET, uri, bearer, *service, None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            &bytes, expected,
            "开关 true + percent=0 必须与基线逐字节一致: {uri}"
        );
    }

    // H1 100%：覆盖商品 main_image_url / image_urls / detail_html img、asset.url、Logo、装修 snapshot。
    let h1_router = env.router_with_image_url_policy(policy(true, 100, false, false));
    for (uri, admin, service, _) in &baseline {
        let bearer = if *admin {
            Some(admin_token.as_str())
        } else {
            None
        };
        let (status, bytes) = raw_req(&h1_router, Method::GET, uri, bearer, *service, None).await;
        assert_eq!(status, StatusCode::OK, "{uri}");
        assert!(!String::from_utf8_lossy(&bytes).contains("thumbnail_url"));
        assert!(!String::from_utf8_lossy(&bytes).contains("x-oss-process"));
    }

    let assets = get_json(
        &h1_router,
        "/admin/assets?page=1&size=50",
        Some(&admin_token),
        false,
    )
    .await;
    let target_asset = assets["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"].as_i64() == Some(fixture.asset_id))
        .unwrap();
    assert_eq!(
        target_asset["url"],
        json!(format!("{DIRECT}/{LEGACY_KEY}")),
        "历史 key 直接映射同一 key 直链"
    );
    assert_eq!(
        target_asset["object_key"],
        json!("assets/2026/12/1798376921684-h1test.png")
    );

    let detail = get_json(
        &h1_router,
        &format!("/mp/products/{}", fixture.product_id),
        None,
        false,
    )
    .await;
    assert_eq!(
        detail["main_image_url"],
        json!(format!("{DIRECT}/assets/2026/12/1798376921684-h1test.png"))
    );
    assert_eq!(
        detail["image_urls"][1],
        json!("https://external.example.com/keep.png")
    );
    let html = detail["detail_html"].as_str().unwrap();
    assert!(
        html.contains(&format!("<img src=\"{DIRECT}/{LEGACY_KEY}\"")),
        "{html}"
    );
    assert!(
        html.contains(&fixture.proxy_url),
        "非 img 属性/正文文本中的 URL 不改: {html}"
    );

    let shop = get_json(&h1_router, "/api/shop", None, false).await;
    assert_eq!(
        shop["logo_url"],
        json!(fixture.logo_proxy_url.replacen(PROXY, DIRECT, 1))
    );
    let brand = get_json(&h1_router, "/admin/brand", Some(&admin_token), false).await;
    if brand.get("logo_url").and_then(Value::as_str).is_some() {
        assert!(brand["logo_url"].as_str().unwrap().starts_with("https://"));
    }

    let mp_page = get_json(
        &h1_router,
        &format!("/api/page/{}", fixture.page_id),
        None,
        false,
    )
    .await;
    let banner_url = mp_page["blocks"][0]["props"]["images"][0]["url"]
        .as_str()
        .unwrap();
    assert!(
        banner_url.starts_with(&format!("{DIRECT}/{LEGACY_KEY}")),
        "banner url={banner_url}"
    );
    let rich_html = mp_page["blocks"][1]["props"]["html"].as_str().unwrap();
    assert!(
        rich_html.contains(&format!("<img src=\"{DIRECT}/{LEGACY_KEY}\">")),
        "{rich_html}"
    );
    assert!(
        rich_html.contains(&format!("正文 {PROXY}/{LEGACY_KEY}")),
        "富文本正文纯文本不改: {rich_html}"
    );

    let internal = get_json(
        &h1_router,
        &format!("/internal/decoration/pages/{}", fixture.page_id),
        None,
        true,
    )
    .await;
    let snap = &internal["snapshot"];
    let snap_blocks = if snap.is_array() {
        snap.as_array().unwrap().clone()
    } else {
        snap["blocks"].as_array().unwrap().clone()
    };
    assert!(
        serde_json::to_string(&snap_blocks)
            .unwrap()
            .contains(&format!("{DIRECT}/{LEGACY_KEY}")),
        "snapshot 内图片已映射直链"
    );

    assert_db_unchanged(&env, &fixture).await;

    // 关开关后立即恢复代理链接；共享缓存（含 H1 开启期间写入/命中）不残留直链，逐字节还原基线。
    let off_again = env.router_with_image_url_policy(ImageUrlPolicy::default());
    for (uri, admin, service, expected) in &baseline {
        let bearer = if *admin {
            Some(admin_token.as_str())
        } else {
            None
        };
        let (status, bytes) = raw_req(&off_again, Method::GET, uri, bearer, *service, None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            &bytes, expected,
            "关开关后输出必须与初始基线逐字节一致（缓存无污染）: {uri}"
        );
    }
    assert_db_unchanged(&env, &fixture).await;

    // 按比例灰度：不同会话分桶比例接近 37%，同一会话重复请求决策稳定。
    let gray_router = env.router_with_image_url_policy(policy(true, 37, false, false));
    let mut direct_hits = 0usize;
    let total = 600usize;
    for i in 0..total {
        let token = format!("gray-session-{i}");
        let (status, bytes) = raw_req(
            &gray_router,
            Method::GET,
            "/mp/products?page=1&page_size=20",
            Some(&token),
            false,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        let main = body["items"][0]["main_image_url"].as_str().unwrap();
        if main.starts_with(DIRECT) {
            direct_hits += 1;
        }
        let (_, repeat) = raw_req(
            &gray_router,
            Method::GET,
            "/mp/products?page=1&page_size=20",
            Some(&token),
            false,
            None,
        )
        .await;
        assert_eq!(bytes, repeat, "同一灰度主体决策必须稳定");
    }
    let ratio = direct_hits as f64 / total as f64;
    assert!(
        (0.28..=0.46).contains(&ratio),
        "37% 灰度命中比例异常: {ratio}"
    );
}

#[tokio::test]
async fn thumbnails_webp_fallback_off_and_write_canonicalization() {
    if !require_env() {
        return;
    }
    let mut env = TestEnv::new().await.unwrap();
    env.set_memory_decoration_cache();
    let fixture = seed_fixture(&env).await;
    let admin_token = env.auth_token(9504, ASSET_SUPER_ADMIN).await;

    let h1_only_router = env.router_with_image_url_policy(policy(true, 100, false, true));
    let list_expected_webp = format!("{DIRECT}/{LEGACY_KEY}?x-oss-process={LIST_PROCESS_WEBP}");
    let list_expected_fb = format!("{DIRECT}/{LEGACY_KEY}?x-oss-process={LIST_PROCESS_FB}");
    let detail_expected_webp = format!("{DIRECT}/{LEGACY_KEY}?x-oss-process={DETAIL_PROCESS_WEBP}");
    let detail_expected_fb = format!("{DIRECT}/{LEGACY_KEY}?x-oss-process={DETAIL_PROCESS_FB}");

    let webp_router = env.router_with_image_url_policy(policy(true, 100, true, true));
    let mp_list = get_json(
        &webp_router,
        "/mp/products?page=1&page_size=20",
        None,
        false,
    )
    .await;
    assert_eq!(
        mp_list["items"][0]["main_image_url"],
        json!(list_expected_webp)
    );
    let mp_detail = get_json(
        &webp_router,
        &format!("/mp/products/{}", fixture.product_id),
        None,
        false,
    )
    .await;
    assert_eq!(mp_detail["main_image_url"], json!(detail_expected_webp));
    assert_eq!(mp_detail["image_urls"][0], json!(detail_expected_webp));
    assert_eq!(
        mp_detail["image_urls"][1],
        json!("https://external.example.com/keep.png")
    );
    let webp_html = mp_detail["detail_html"].as_str().unwrap();
    assert!(
        webp_html.contains(&format!("<img src=\"{detail_expected_webp}\"")),
        "{webp_html}"
    );
    assert!(webp_html.contains("quality,Q_82") && !webp_html.contains("quality,Q_80"));

    let admin_assets = get_json(
        &webp_router,
        "/admin/assets?page=1&size=50",
        Some(&admin_token),
        false,
    )
    .await;
    let item = admin_assets["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"].as_i64() == Some(fixture.asset_id))
        .unwrap();
    assert_eq!(
        item["url"],
        json!(format!("{DIRECT}/{LEGACY_KEY}")),
        "asset.url 原图不含 x-oss-process"
    );
    assert_eq!(
        item["thumbnail_url"],
        json!(list_expected_webp),
        "asset 列表缩略图字段使用列表档"
    );

    let admin_prod_list = get_json(
        &webp_router,
        "/admin/products?page=1&page_size=20",
        Some(&admin_token),
        false,
    )
    .await;
    assert_eq!(
        admin_prod_list["items"][0]["main_image_url"],
        json!(list_expected_webp)
    );
    let admin_prod_detail = get_json(
        &webp_router,
        &format!("/admin/products/{}", fixture.product_id),
        Some(&admin_token),
        false,
    )
    .await;
    assert_eq!(
        admin_prod_detail["main_image_url"],
        json!(format!("{DIRECT}/{LEGACY_KEY}"))
    );
    assert!(!admin_prod_detail["detail_html"]
        .as_str()
        .unwrap()
        .contains("x-oss-process"));

    // 回退档（去掉 format/quality 段）：只保留 auto-orient + resize。
    let fb_router = env.router_with_image_url_policy(policy(true, 100, true, false));
    let fb_list = get_json(&fb_router, "/mp/products?page=1&page_size=20", None, false).await;
    assert_eq!(
        fb_list["items"][0]["main_image_url"],
        json!(list_expected_fb)
    );
    let fb_detail = get_json(
        &fb_router,
        &format!("/mp/products/{}", fixture.product_id),
        None,
        false,
    )
    .await;
    assert_eq!(fb_detail["main_image_url"], json!(detail_expected_fb));
    let fb_html = fb_detail["detail_html"].as_str().unwrap();
    assert!(
        fb_html.contains(&format!("<img src=\"{detail_expected_fb}\"")),
        "{fb_html}"
    );

    // 关闭缩略图总开关（即使 WebP 子开关仍为 true）：输出与仅 H1 策略逐字节一致。
    let thumb_closed_router = env.router_with_image_url_policy(policy(true, 100, false, true));
    for (uri, admin, service) in endpoint_uris(&fixture) {
        let bearer = if admin {
            Some(admin_token.as_str())
        } else {
            None
        };
        let (s0, expected) =
            raw_req(&h1_only_router, Method::GET, &uri, bearer, service, None).await;
        let (s1, actual) = raw_req(
            &thumb_closed_router,
            Method::GET,
            &uri,
            bearer,
            service,
            None,
        )
        .await;
        assert_eq!(s0, s1);
        assert_eq!(
            actual, expected,
            "缩略图关闭后必须与 H1-only 输出逐字节一致: {uri}"
        );
    }

    // 管理端表单带着 H1/缩略图映射值回写保存：写库前回正为旧代理地址且剥离 x-oss-process。
    let dirty_html = format!(
        "<p>正文 {DIRECT}/{LEGACY_KEY}</p><img src=\"{DIRECT}/{LEGACY_KEY}?x-oss-process={DETAIL_PROCESS_WEBP}\">"
    );
    let (status, bytes) = raw_req(
        &webp_router,
        Method::PATCH,
        &format!("/admin/products/{}", fixture.product_id),
        Some(&admin_token),
        false,
        Some(json!({ "detail_html": dirty_html })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let saved_detail_html: String =
        sqlx::query_scalar("SELECT detail_html FROM product WHERE id = $1")
            .bind(fixture.product_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert!(
        saved_detail_html.contains(&format!("<img src=\"{PROXY}/{LEGACY_KEY}\"/>"))
            || saved_detail_html.contains(&format!("<img src=\"{PROXY}/{LEGACY_KEY}\">")),
        "{saved_detail_html}"
    );
    assert!(
        !saved_detail_html.contains("x-oss-process"),
        "x-oss-process 不得随表单落库: {saved_detail_html}"
    );

    // 装修 blocks 携带直链与缩略图参数回写草稿：同样回正代理并去除处理参数。
    let mut dirty_blocks = vec![json!({
        "type": "richtext",
        "props": { "html": dirty_html }
    })];
    dirty_blocks[0]["props"]["images"] =
        json!([{ "url": format!("{DIRECT}/{LEGACY_KEY}?x-oss-process={LIST_PROCESS_WEBP}") }]);
    let (status, bytes) = raw_req(
        &webp_router,
        Method::PATCH,
        &format!("/admin/pages/{}", fixture.page_id),
        Some(&admin_token),
        false,
        Some(json!({ "blocks": dirty_blocks })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let draft_json: Value = sqlx::query_scalar("SELECT draft_json FROM micro_page WHERE id = $1")
        .bind(fixture.page_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    let draft_text = serde_json::to_string(&draft_json).unwrap();
    assert!(
        !draft_text.contains("x-oss-process"),
        "装修草稿不得保存 x-oss-process: {draft_text}"
    );
    assert!(
        draft_text.contains(&format!("{PROXY}/{LEGACY_KEY}")),
        "装修草稿图片应回正旧代理前缀: {draft_text}"
    );

    assert_db_unchanged(&env, &fixture).await;
}
