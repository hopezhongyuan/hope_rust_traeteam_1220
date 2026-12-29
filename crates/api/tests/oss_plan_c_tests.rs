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

    // 按比例灰度：纯策略 2000 个用户主体分桶比例接近 37%；HTTP 端同一真实用户重复请求决策稳定。
    let p37 = policy(true, 37, false, false);
    let mut dist_hits = 0usize;
    for i in 0..2000usize {
        let subject = format!("user:{}", i + 1);
        let mapped = p37.normalize_asset_url(&fixture.proxy_url, Some(&subject));
        if mapped.starts_with(DIRECT) {
            dist_hits += 1;
        }
    }
    let ratio = dist_hits as f64 / 2000.0;
    assert!(
        (0.31..=0.43).contains(&ratio),
        "37% 灰度命中比例异常: {ratio}"
    );

    let gray_router = env.router_with_image_url_policy(policy(true, 37, false, false));
    for (openid, phone) in [("gray-u-1", "13811112221"), ("gray-u-2", "13811112222")] {
        let (token, _) = common::mp_login_user(&env, openid, phone).await;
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
        let (_, repeat) = raw_req(
            &gray_router,
            Method::GET,
            "/mp/products?page=1&page_size=20",
            Some(&token),
            false,
            None,
        )
        .await;
        assert_eq!(bytes, repeat, "同一灰度用户主体决策必须稳定");
    }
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

async fn req_json(
    router: &Router,
    method: Method,
    uri: &str,
    bearer: Option<&str>,
    service_token: bool,
    body: Option<Value>,
) -> (StatusCode, Value, Vec<u8>) {
    let (status, bytes) = raw_req(router, method, uri, bearer, service_token, body).await;
    let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, value, bytes)
}

#[tokio::test]
async fn d_ossc_01_mp_subject_consistency_across_endpoints() {
    if !require_env() {
        return;
    }
    let mut env = TestEnv::new().await.unwrap();
    env.set_memory_decoration_cache();
    let fixture = seed_fixture(&env).await;
    let admin_token = env.auth_token(9511, ASSET_SUPER_ADMIN).await;

    // 发布带代理图标的导航，确保 /api/nav 也有可映射的旧代理链接。
    let nav_body = json!({
        "items": [
            { "text": "首页", "icon_url": fixture.proxy_url, "link": { "type": "mine" } },
            { "text": "社区", "icon_url": fixture.proxy_url, "link": { "type": "community" } }
        ]
    });
    let (status, _, bytes) = req_json(
        &env.router,
        Method::PUT,
        "/admin/nav",
        Some(&admin_token),
        false,
        Some(nav_body),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "save nav failed: {:?}", bytes);
    let (status, _, bytes) = req_json(
        &env.router,
        Method::POST,
        "/admin/nav/publish",
        Some(&admin_token),
        false,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "publish nav failed: {:?}", bytes);

    // 创建启用中的弹窗广告并将 image_url 固定为代理地址。
    env.assets.add_asset(fixture.asset_id, &fixture.proxy_url);
    let (status, ad_body, raw) = req_json(
        &env.router,
        Method::POST,
        "/admin/marketing/ads",
        Some(&admin_token),
        false,
        Some(json!({
            "title": "D-OSSC-01弹窗",
            "asset_id": fixture.asset_id,
            "jump_type": "product",
            "jump_target": fixture.product_id.to_string(),
            "priority": 10
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create ad failed: {ad_body}");
    let ad_id = ad_body["id"].as_i64().unwrap();
    sqlx::query("UPDATE ad_config SET image_url = $1, status = 'enabled' WHERE id = $2")
        .bind(&fixture.proxy_url)
        .bind(ad_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let _ = raw;

    let percent = 43u8;
    let p43 = policy(true, percent, false, false);
    let gray_router = env.router_with_image_url_policy(policy(true, percent, false, false));
    let page_uri = format!("/api/page/{}", fixture.page_id);
    let product_detail_uri = format!("/mp/products/{}", fixture.product_id);
    let internal_uri = format!("/internal/decoration/pages/{}", fixture.page_id);

    let mut user_bucket_hits = 0usize;
    let user_total = 60usize;
    for i in 0..user_total {
        let (token, user_id) = common::mp_login_user(
            &env,
            &format!("ossc01-user-{i}"),
            &format!("1392000{:04}", i),
        )
        .await;
        let bearer = Some(token.as_str());
        let subject = format!("user:{user_id}");
        let expected_main = p43.normalize_asset_url(&fixture.proxy_url, Some(&subject));
        let expected_logo = p43.normalize_asset_url(&fixture.logo_proxy_url, Some(&subject));
        if expected_main.starts_with(DIRECT) {
            user_bucket_hits += 1;
        }

        let (s, v, _) = req_json(
            &gray_router,
            Method::GET,
            "/mp/products?page=1&page_size=50",
            bearer,
            false,
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let item = v["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|it| {
                let u = it["main_image_url"].as_str().unwrap_or("");
                u == expected_main || u == fixture.proxy_url
            })
            .expect("find fixture product in list");
        assert_eq!(
            item["main_image_url"],
            json!(expected_main),
            "/mp/products user={user_id}"
        );

        let (s, v, _) = req_json(
            &gray_router,
            Method::GET,
            &product_detail_uri,
            bearer,
            false,
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(
            v["main_image_url"],
            json!(expected_main),
            "/mp/products/:id user={user_id}"
        );

        let (s, v, _) = req_json(&gray_router, Method::GET, &page_uri, bearer, false, None).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(
            v["blocks"][0]["props"]["images"][0]["url"],
            json!(expected_main),
            "/api/page/:id user={user_id}"
        );

        let (s, v, _) = req_json(&gray_router, Method::GET, "/api/nav", bearer, false, None).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(
            v["items"][0]["icon_url"],
            json!(expected_main),
            "/api/nav user={user_id}"
        );

        let (s, v, _) = req_json(&gray_router, Method::GET, "/api/shop", bearer, false, None).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(
            v["logo_url"],
            json!(expected_logo),
            "/api/shop user={user_id}"
        );

        // 弹窗广告每人每天展示 1 次，逐用户清理展示记录保证每次都返回广告。
        sqlx::query("DELETE FROM ad_display WHERE user_id = $1")
            .bind(user_id)
            .execute(&env.pool)
            .await
            .unwrap();
        let (s, v, _) = req_json(
            &gray_router,
            Method::GET,
            "/api/popup-ad",
            bearer,
            false,
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(
            v["ad"]["image_url"],
            json!(expected_main),
            "/api/popup-ad user={user_id}"
        );
    }
    assert!(
        user_bucket_hits > 0 && user_bucket_hits < user_total,
        "43% 比例下 60 个用户应同时存在命中与未命中主体: hits={user_bucket_hits}"
    );

    // 无 Bearer（小程序公开接口不带 token 的现状）与无效/伪造 Bearer 统一退化同一桶。
    let (s, v_anon_list, _) = req_json(
        &gray_router,
        Method::GET,
        "/mp/products?page=1&page_size=50",
        None,
        false,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let anon_main = v_anon_list["items"][0]["main_image_url"].clone();
    let (_, v_anon_detail, _) = req_json(
        &gray_router,
        Method::GET,
        &product_detail_uri,
        None,
        false,
        None,
    )
    .await;
    let (_, v_anon_page, _) =
        req_json(&gray_router, Method::GET, &page_uri, None, false, None).await;
    let (_, v_anon_shop, _) =
        req_json(&gray_router, Method::GET, "/api/shop", None, false, None).await;
    let anon_banner = v_anon_page["blocks"][0]["props"]["images"][0]["url"].clone();
    let anon_logo = v_anon_shop["logo_url"].clone();
    let anon_nav =
        get_json(&gray_router, "/api/nav", None, false).await["items"][0]["icon_url"].clone();
    let anon_hit = anon_main.as_str().unwrap().starts_with(DIRECT);
    assert_eq!(
        v_anon_detail["main_image_url"], anon_main,
        "无 token 各公开接口同桶"
    );
    assert_eq!(anon_banner, anon_main, "无 token 装修与商品同桶");
    assert_eq!(anon_nav, anon_main, "无 token 导航与商品同桶");
    assert_eq!(
        anon_logo.as_str().unwrap().starts_with(DIRECT),
        anon_hit,
        "无 token Logo 与商品同桶"
    );

    for forged in ["forged-bearer-aaa", "forged-bearer-bbb"] {
        for (uri, label) in [
            ("/mp/products?page=1&page_size=50", "list"),
            (product_detail_uri.as_str(), "detail"),
            (page_uri.as_str(), "page"),
            ("/api/shop", "shop"),
            ("/api/nav", "nav"),
        ] {
            let (s, v, raw_bytes) =
                req_json(&gray_router, Method::GET, uri, Some(forged), false, None).await;
            assert_eq!(
                s,
                StatusCode::OK,
                "公开接口无效 Bearer 不得 401: {}",
                String::from_utf8_lossy(&raw_bytes)
            );
            let got = match label {
                "list" => v["items"][0]["main_image_url"].clone(),
                "detail" => v["main_image_url"].clone(),
                "page" => v["blocks"][0]["props"]["images"][0]["url"].clone(),
                "shop" => v["logo_url"].clone(),
                _ => v["items"][0]["icon_url"].clone(),
            };
            let expected = if label == "shop" {
                &anon_logo
            } else {
                &anon_main
            };
            assert_eq!(
                &got, expected,
                "伪造 token {forged} 在 {label} 不得与无 token 分桶不同"
            );
        }

        let (s, v, _) = req_json(
            &gray_router,
            Method::GET,
            &internal_uri,
            Some(forged),
            true,
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let snap = &v["snapshot"];
        let snap_blocks = if snap.is_array() {
            snap.as_array().unwrap()
        } else {
            snap["blocks"].as_array().unwrap()
        };
        assert_eq!(
            snap_blocks[0]["props"]["images"][0]["url"], anon_banner,
            "内部 x-service-token 出口与无 token 退化桶一致"
        );
    }
}

#[tokio::test]
async fn d_ossc_02_alias_canonicalization_and_case_insensitive_process() {
    if !require_env() {
        return;
    }
    let mut env = TestEnv::new().await.unwrap();
    env.set_memory_decoration_cache();
    let fixture = seed_fixture(&env).await;
    let admin_token = env.auth_token(9512, ASSET_SUPER_ADMIN).await;
    let webp_router = env.router_with_image_url_policy(policy(true, 100, true, true));
    let off_router = env.router_with_image_url_policy(ImageUrlPolicy::default());

    let dirty_img = format!("{DIRECT}/{LEGACY_KEY}?X-OSS-Process={DETAIL_PROCESS_WEBP}");
    let blocks = json!([
        {
            "type": "richtext",
            "props": { "content": format!("<p>正文保留 {}</p><img src=\"{dirty_img}\">", fixture.proxy_url) }
        },
        {
            "type": "richtext",
            "props": { "text": format!("<img src=\"{dirty_img}\">") }
        },
        {
            "type": "richtext",
            "props": {
                "html": format!("<img src=\"{dirty_img}\">"),
                "content": format!("<img src=\"{dirty_img}\">"),
                "text": format!("<img src=\"{dirty_img}\">")
            }
        }
    ]);
    let (s, _, raw) = req_json(
        &webp_router,
        Method::PATCH,
        &format!("/admin/pages/{}", fixture.page_id),
        Some(&admin_token),
        false,
        Some(json!({ "blocks": blocks })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{}", String::from_utf8_lossy(&raw));

    let draft_json: Value = sqlx::query_scalar("SELECT draft_json FROM micro_page WHERE id = $1")
        .bind(fixture.page_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    let draft_blocks = draft_json
        .as_array()
        .or_else(|| draft_json["blocks"].as_array())
        .unwrap();
    for (idx, block) in draft_blocks.iter().enumerate() {
        let props = &block["props"];
        for key in ["html", "content", "text"] {
            if let Some(val) = props.get(key).and_then(Value::as_str) {
                assert!(
                    !val.to_ascii_lowercase().contains("x-oss-process"),
                    "block[{idx}].props.{key} 残留处理参数: {val}"
                );
                assert!(
                    val.contains(&format!("src=\"{PROXY}/{LEGACY_KEY}\"")),
                    "block[{idx}].props.{key} img src 未回正代理: {val}"
                );
            }
        }
    }
    let content0 = draft_blocks[0]["props"]["content"].as_str().unwrap();
    assert!(
        content0.contains(&format!("正文保留 {PROXY}/{LEGACY_KEY}")),
        "正文纯文本不得被改写: {content0}"
    );

    let (s, _, raw) = req_json(
        &webp_router,
        Method::POST,
        &format!("/admin/pages/{}/publish", fixture.page_id),
        Some(&admin_token),
        false,
        Some(json!({})),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::OK,
        "publish page failed: {}",
        String::from_utf8_lossy(&raw)
    );
    let snapshot: Value = sqlx::query_scalar(
        "SELECT snapshot FROM page_version WHERE page_id = $1 ORDER BY version_no DESC LIMIT 1",
    )
    .bind(fixture.page_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let snap_str = serde_json::to_string(&snapshot).unwrap();
    assert!(!snap_str.to_ascii_lowercase().contains("x-oss-process"));
    assert!(!snap_str.contains(&format!("{DIRECT}/{LEGACY_KEY}")));

    let off_page = get_json(
        &off_router,
        &format!("/api/page/{}", fixture.page_id),
        None,
        false,
    )
    .await;
    let off_page_str = serde_json::to_string(&off_page["blocks"]).unwrap();
    assert!(!off_page_str.to_ascii_lowercase().contains("x-oss-process"));
    assert!(
        !off_page_str.contains(&format!("{DIRECT}/{LEGACY_KEY}")),
        "关开关后装修页面不得残留直链导致破图: {off_page_str}"
    );

    let nav_put = json!({
        "items": [
            {
                "text": "社区",
                "icon": format!("{DIRECT}/assets/2026/12/nav-str.png?X-OSS-PROCESS=image/resize,w_10"),
                "link": { "type": "community" }
            },
            {
                "text": "购物车",
                "icon": format!("{DIRECT}/assets/2026/12/nav-obj.png?x-oss-process=image/resize,w_20"),
                "link": { "type": "cart", "target_id": null }
            }
        ]
    });
    let (s, _, raw) = req_json(
        &webp_router,
        Method::PUT,
        "/admin/nav",
        Some(&admin_token),
        false,
        Some(nav_put),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::OK,
        "save nav failed: {}",
        String::from_utf8_lossy(&raw)
    );
    let saved_items: Value = sqlx::query_scalar("SELECT items FROM nav_config ORDER BY id LIMIT 1")
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(
        saved_items[0]["icon_url"],
        json!(format!("{PROXY}/assets/2026/12/nav-str.png"))
    );
    assert_eq!(
        saved_items[1]["icon_url"],
        json!(format!("{PROXY}/assets/2026/12/nav-obj.png"))
    );

    let nav_publish = json!({
        "items": [
            {
                "text": "社区",
                "icon": format!("{DIRECT}/assets/2026/12/nav-pub-str.png?X-OSS-Process=x"),
                "link": { "type": "community" }
            },
            {
                "text": "购物车",
                "icon": format!("{DIRECT}/assets/2026/12/nav-pub-obj.png?X-OSS-PROCESS=y"),
                "link": { "type": "cart", "target_id": null }
            }
        ]
    });
    let (s, _, raw) = req_json(
        &webp_router,
        Method::POST,
        "/admin/nav/publish",
        Some(&admin_token),
        false,
        Some(nav_publish),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::OK,
        "publish nav failed: {}",
        String::from_utf8_lossy(&raw)
    );
    let published_items: Value =
        sqlx::query_scalar("SELECT published_items FROM nav_config ORDER BY id LIMIT 1")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(
        published_items[0]["icon_url"],
        json!(format!("{PROXY}/assets/2026/12/nav-pub-str.png"))
    );
    assert_eq!(
        published_items[1]["icon_url"],
        json!(format!("{PROXY}/assets/2026/12/nav-pub-obj.png"))
    );

    let off_nav = get_json(&off_router, "/api/nav", None, false).await;
    let off_nav_str = serde_json::to_string(&off_nav["items"]).unwrap();
    assert!(!off_nav_str.to_ascii_lowercase().contains("x-oss-process"));
    assert!(
        !off_nav_str.contains(DIRECT),
        "关开关后导航图标不得残留直链或处理参数: {off_nav_str}"
    );
    assert!(off_nav_str.contains(&format!("{PROXY}/assets/2026/12/nav-pub-str.png")));
}

async fn insert_p2_order(
    env: &TestEnv,
    order_no: &str,
    idem: &str,
    user_id: i64,
    product_id: i64,
    sku_id: i64,
    image_url: &str,
) -> (i64, i64) {
    let order_id: i64 = sqlx::query_scalar(
        "INSERT INTO orders (order_no, user_id, status, item_amount, pay_amount, \
         create_idempotency_key, paid_at, completed_at, created_at, updated_at) \
         VALUES ($1, $2, 'completed', 1990, 1990, $3, now(), now(), now(), now()) RETURNING id",
    )
    .bind(order_no)
    .bind(user_id)
    .bind(idem)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    let item_id: i64 = sqlx::query_scalar(
        "INSERT INTO order_item (order_id, spu_id, sku_id, product_name, sku_code, sku_spec, \
         unit_price, qty, item_amount, paid_amount, image_url) \
         VALUES ($1, $2, $3, 'P2商品', 'SKU-P2', '默认', 1990, 1, 1990, 1990, $4) RETURNING id",
    )
    .bind(order_id)
    .bind(product_id)
    .bind(sku_id)
    .bind(image_url)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    (order_id, item_id)
}

async fn assert_gets_byte_identical_and_h1<F>(
    env: &TestEnv,
    h1_router: &Router,
    cases: &[(String, bool, &str)],
    admin_token: &str,
    user_token: &str,
    mut assert_h1: F,
) where
    F: FnMut(&str, &Value),
{
    let off_router = env.router_with_image_url_policy(ImageUrlPolicy::default());
    let mut baselines = Vec::new();
    for (uri, admin, _) in cases {
        let bearer = if *admin {
            Some(admin_token)
        } else {
            Some(user_token)
        };
        let (s, bytes) = raw_req(&off_router, Method::GET, uri, bearer, false, None).await;
        assert_eq!(s, StatusCode::OK, "baseline GET {uri} failed");
        baselines.push(bytes);
    }

    for (uri, admin, label) in cases {
        let bearer = if *admin {
            Some(admin_token)
        } else {
            Some(user_token)
        };
        let (s, v, raw) = req_json(h1_router, Method::GET, uri, bearer, false, None).await;
        assert_eq!(
            s,
            StatusCode::OK,
            "H1 GET {uri} failed: {}",
            String::from_utf8_lossy(&raw)
        );
        assert_h1(label, &v);
    }

    for ((uri, admin, _), expected) in cases.iter().zip(baselines.iter()) {
        let bearer = if *admin {
            Some(admin_token)
        } else {
            Some(user_token)
        };
        let (s, bytes) = raw_req(&off_router, Method::GET, uri, bearer, false, None).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(
            &bytes, expected,
            "开关关闭后 P2 出口必须与基线逐字节一致: {uri}"
        );
    }
}

#[tokio::test]
async fn p2_trade_cart_order_aftersale_h1_and_canonicalization() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = seed_fixture(&env).await;
    let admin_token = env.auth_token(9513, ASSET_SUPER_ADMIN).await;
    let (user_token, user_id) = common::mp_login_user(&env, "p2-trade-u1", "13930000001").await;

    let sku_id: i64 =
        sqlx::query_scalar("SELECT id FROM sku WHERE product_id = $1 ORDER BY id LIMIT 1")
            .bind(fixture.product_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    sqlx::query(
        "INSERT INTO inventory_balance (sku_id, on_hand, locked) VALUES ($1, 100, 0) \
         ON CONFLICT (sku_id) DO UPDATE SET on_hand = 100",
    )
    .bind(sku_id)
    .execute(&env.pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO cart_item (user_id, sku_id, qty) VALUES ($1, $2, 1)")
        .bind(user_id)
        .bind(sku_id)
        .execute(&env.pool)
        .await
        .unwrap();

    let (order1_id, order1_item_id) = insert_p2_order(
        &env,
        &format!("HP{:016}", 991001),
        "p2-idem-1",
        user_id,
        fixture.product_id,
        sku_id,
        &fixture.proxy_url,
    )
    .await;
    let ev_proxy = format!("{PROXY}/assets/2026/12/evidence-p2.png");
    let ev_direct = format!("{DIRECT}/assets/2026/12/evidence-p2.png");
    let evidence_json = json!([ev_proxy, "https://external.example.com/keep-evidence.png"]);
    let as1_id: i64 = sqlx::query_scalar(
        "INSERT INTO after_sale (after_sale_no, order_id, user_id, type, reason, amount, status, \
         evidence_urls, item_count) \
         VALUES ($4, $1, $2, 'refund_only', '商品破损', 1990, 'pending', $3::jsonb, 1) \
         RETURNING id",
    )
    .bind(order1_id)
    .bind(user_id)
    .bind(evidence_json.to_string())
    .bind(format!("AS{:014}", 991001))
    .fetch_one(&env.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO after_sale_item (after_sale_id, order_item_id, sku_id, qty, refund_amount) \
         VALUES ($1, $2, $3, 1, 1990)",
    )
    .bind(as1_id)
    .bind(order1_item_id)
    .bind(sku_id)
    .execute(&env.pool)
    .await
    .unwrap();

    let direct_key = format!("{DIRECT}/{LEGACY_KEY}");
    let h1_router = env.router_with_image_url_policy(policy(true, 100, false, false));

    let cases = vec![
        ("/mp/cart?page=1&page_size=20".to_string(), false, "cart"),
        (
            "/mp/orders?page=1&page_size=20".to_string(),
            false,
            "order_list",
        ),
        (format!("/mp/orders/{order1_id}"), false, "order_detail"),
        (format!("/mp/after-sales/{as1_id}"), false, "as_detail"),
        (
            "/admin/orders?page=1&page_size=50".to_string(),
            true,
            "order_list",
        ),
        (format!("/admin/orders/{order1_id}"), true, "order_detail"),
        (format!("/admin/after-sales/{as1_id}"), true, "as_detail"),
    ];
    let direct_key_c = direct_key.clone();
    let ev_direct_c = ev_direct.clone();
    assert_gets_byte_identical_and_h1(
        &env,
        &h1_router,
        &cases,
        &admin_token,
        &user_token,
        move |label, v| match label {
            "cart" => {
                let found = v["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|it| it["sku_id"].as_i64() == Some(sku_id))
                    .expect("cart item present");
                assert_eq!(
                    found["image_url"],
                    json!(direct_key_c),
                    "cart image_url 未映射"
                );
            }
            "order_list" => {
                let found = v["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|it| it["id"].as_i64() == Some(order1_id))
                    .expect("order in list");
                assert_eq!(found["items"][0]["image_url"], json!(direct_key_c));
            }
            "order_detail" => {
                assert_eq!(v["items"][0]["image_url"], json!(direct_key_c));
            }
            "as_detail" => {
                assert_eq!(v["items"][0]["image_url"], json!(direct_key_c));
                assert_eq!(
                    v["evidence_urls"][0],
                    json!(ev_direct_c),
                    "凭证 URL 应 H1 映射"
                );
                assert_eq!(
                    v["evidence_urls"][1],
                    json!("https://external.example.com/keep-evidence.png"),
                    "外部凭证链接不改"
                );
            }
            other => panic!("unexpected label {other}"),
        },
    )
    .await;

    // 写接口出口在 H1 开启时同样映射，且回写 H1 直链不会落库固化。
    let (s, add_resp, raw) = req_json(
        &h1_router,
        Method::POST,
        "/mp/cart/items",
        Some(&user_token),
        false,
        Some(json!({ "sku_id": sku_id, "qty": 1 })),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::OK,
        "cart add failed: {}",
        String::from_utf8_lossy(&raw)
    );
    assert_eq!(add_resp["item"]["image_url"], json!(direct_key));

    let (s, upd_resp, _) = req_json(
        &h1_router,
        Method::PATCH,
        &format!("/mp/cart/items/{sku_id}"),
        Some(&user_token),
        false,
        Some(json!({ "qty": 2 })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(upd_resp["item"]["image_url"], json!(direct_key));

    let (s, merge_resp, raw) = req_json(
        &h1_router,
        Method::POST,
        "/mp/cart/merge",
        Some(&user_token),
        false,
        Some(json!({
            "batch_id": "p2-h1-merge-batch-01",
            "items": [{ "sku_id": sku_id, "qty": 1 }]
        })),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::OK,
        "cart merge failed: {}",
        String::from_utf8_lossy(&raw)
    );
    let merged_item = ["items", "valid_items", "invalid_cart_items"]
        .iter()
        .filter_map(|k| merge_resp[k].as_array())
        .flatten()
        .find(|it| it["sku_id"].as_i64() == Some(sku_id))
        .expect("merged item present");
    assert_eq!(merged_item["image_url"], json!(direct_key));

    let off_router = env.router_with_image_url_policy(ImageUrlPolicy::default());
    let (s, off_upd, _) = req_json(
        &off_router,
        Method::PATCH,
        &format!("/mp/cart/items/{sku_id}"),
        Some(&user_token),
        false,
        Some(json!({ "qty": 3 })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(off_upd["item"]["image_url"], json!(fixture.proxy_url));

    // 售后申请回传 H1 直链凭证（带大写处理参数）：写库前回正为代理原图，出口映射无处理参数。
    let (order2_id, order2_item_id) = insert_p2_order(
        &env,
        &format!("HP{:016}", 991002),
        "p2-idem-2",
        user_id,
        fixture.product_id,
        sku_id,
        &fixture.proxy_url,
    )
    .await;
    sqlx::query(
        "INSERT INTO payment (order_id, transaction_id, pay_amount, status, idempotency_key, paid_at) \
         VALUES ($1, $2, 1990, 'success', 'pay:p2-2', now())",
    )
    .bind(order2_id)
    .bind(format!("{:028}", 991002))
    .execute(&env.pool)
    .await
    .unwrap();
    let dirty_ev = format!("{DIRECT}/assets/2026/12/ev-apply.png?X-OSS-PROCESS=image/resize,w_100");
    let (s, as_created, raw) = req_json(
        &h1_router,
        Method::POST,
        &format!("/mp/orders/{order2_id}/after-sales"),
        Some(&user_token),
        false,
        Some(json!({
            "type": "refund_only",
            "reason": "商品破损",
            "evidence_urls": [dirty_ev],
            "items": [{ "order_item_id": order2_item_id, "qty": 1, "refund_amount": 1990 }]
        })),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::OK,
        "create after sale failed: {}",
        String::from_utf8_lossy(&raw)
    );
    let as2_id = as_created["id"].as_i64().unwrap();
    assert_eq!(
        as_created["evidence_urls"][0],
        json!(format!("{DIRECT}/assets/2026/12/ev-apply.png"))
    );
    let db_ev2: Value = sqlx::query_scalar("SELECT evidence_urls FROM after_sale WHERE id = $1")
        .bind(as2_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(
        db_ev2,
        json!([format!("{PROXY}/assets/2026/12/ev-apply.png")]),
        "写库凭证必须回正为无参数代理链接"
    );

    let (order3_id, order3_item_id) = insert_p2_order(
        &env,
        &format!("HP{:016}", 991003),
        "p2-idem-3",
        user_id,
        fixture.product_id,
        sku_id,
        &fixture.proxy_url,
    )
    .await;
    sqlx::query(
        "INSERT INTO payment (order_id, transaction_id, pay_amount, status, idempotency_key, paid_at) \
         VALUES ($1, $2, 1990, 'success', 'pay:p2-3', now())",
    )
    .bind(order3_id)
    .bind(format!("{:028}", 991003))
    .execute(&env.pool)
    .await
    .unwrap();
    let off_ev_input = format!("{DIRECT}/assets/2026/12/ev-apply-off.png?x-oss-process=keep");
    let (s, _, raw) = req_json(
        &off_router,
        Method::POST,
        &format!("/mp/orders/{order3_id}/after-sales"),
        Some(&user_token),
        false,
        Some(json!({
            "type": "refund_only",
            "reason": "商品破损",
            "evidence_urls": [off_ev_input],
            "items": [{ "order_item_id": order3_item_id, "qty": 1, "refund_amount": 1990 }]
        })),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::OK,
        "off create after sale failed: {}",
        String::from_utf8_lossy(&raw)
    );
    let off_db_evs: Vec<String> =
        sqlx::query_scalar("SELECT evidence_urls::text FROM after_sale WHERE order_id = $1")
            .bind(order3_id)
            .fetch_all(&env.pool)
            .await
            .unwrap();
    assert!(
        off_db_evs[0].contains(&off_ev_input),
        "开关关闭时凭证写库不做改写: {off_db_evs:?}"
    );
}

#[tokio::test]
async fn p2_community_user_dist_tag_exchange_h1_and_byte_identical() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let fixture = seed_fixture(&env).await;
    let admin_token = env.auth_token(9514, ASSET_SUPER_ADMIN).await;

    let (token_a, uid_a) = common::mp_login_user(&env, "p2-user-a", "13940000001").await;
    let (token_b, uid_b) = common::mp_login_user(&env, "p2-user-b", "13940000002").await;
    let avatar_a_proxy = format!("{PROXY}/assets/2026/12/avatar-a.png");
    let avatar_b_proxy = format!("{PROXY}/assets/2026/12/avatar-b.png");
    let avatar_a_direct = format!("{DIRECT}/assets/2026/12/avatar-a.png");
    let avatar_b_direct = format!("{DIRECT}/assets/2026/12/avatar-b.png");
    for (uid, av) in [(uid_a, &avatar_a_proxy), (uid_b, &avatar_b_proxy)] {
        sqlx::query("UPDATE \"user\" SET avatar_url = $1 WHERE id = $2")
            .bind(av)
            .bind(uid)
            .execute(&env.pool)
            .await
            .unwrap();
    }

    // 分销员 A + 下线 B。
    let dist_code: String =
        sqlx::query_scalar("SELECT 'D' || lpad(nextval('dist_code_seq')::text, 6, '0')")
            .fetch_one(&env.pool)
            .await
            .unwrap();
    let dist_a_id: i64 = sqlx::query_scalar(
        "INSERT INTO distributor (user_id, dist_code, status, bound_at, created_at, updated_at) \
         VALUES ($1, $2, 'active', now(), now(), now()) RETURNING id",
    )
    .bind(uid_a)
    .bind(&dist_code)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO distributor_relation (user_id, parent_id, depth, source) \
         VALUES ($1, $2, 1, 'link')",
    )
    .bind(uid_b)
    .bind(dist_a_id)
    .execute(&env.pool)
    .await
    .unwrap();

    // 给种子商品 SKU 补充可用库存（兑换商品选项要求 on_hand - locked > 0）。
    let sku_id: i64 =
        sqlx::query_scalar("SELECT id FROM sku WHERE product_id = $1 ORDER BY id LIMIT 1")
            .bind(fixture.product_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    sqlx::query(
        "INSERT INTO inventory_balance (sku_id, on_hand, locked) VALUES ($1, 100, 0) \
         ON CONFLICT (sku_id) DO UPDATE SET on_hand = 100",
    )
    .bind(sku_id)
    .execute(&env.pool)
    .await
    .unwrap();

    // 标签与成员。
    let tag_id: i64 = sqlx::query_scalar(
        "INSERT INTO user_tag (name, layer, status, created_at, updated_at) \
         VALUES ('P2头像标签', 'manual', 'enabled', now(), now()) RETURNING id",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO user_tag_member (user_id, tag_id, source, matched_at) \
         VALUES ($1, $2, 'manual', now())",
    )
    .bind(uid_a)
    .bind(tag_id)
    .execute(&env.pool)
    .await
    .unwrap();

    // 社区主题与评论（用默认策略 env.router 种子，保证落库原值）。
    env.assets.add_asset(fixture.asset_id, &fixture.proxy_url);
    let (s, topic_created, raw) = req_json(
        &env.router,
        Method::POST,
        "/api/community/topics",
        Some(&token_a),
        false,
        Some(json!({
            "title": "P2社区主题",
            "content": "社区图片与作者头像出口验证",
            "asset_ids": [fixture.asset_id]
        })),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::OK,
        "create topic failed: {}",
        String::from_utf8_lossy(&raw)
    );
    let topic_id = topic_created["id"].as_i64().unwrap();
    assert_eq!(
        topic_created["images"][0]["url"],
        json!(fixture.proxy_url),
        "种子主题图片落库应为代理原值"
    );

    let (s, _approved_topic, raw) = req_json(
        &env.router,
        Method::POST,
        &format!("/admin/marketing/community/topics/{topic_id}/approve"),
        Some(&admin_token),
        false,
        Some(json!({})),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::OK,
        "approve topic failed: {}",
        String::from_utf8_lossy(&raw)
    );

    let (s, comment_created, raw) = req_json(
        &env.router,
        Method::POST,
        &format!("/api/community/topics/{topic_id}/comments"),
        Some(&token_a),
        false,
        Some(json!({ "content": "主题不错，图片清晰" })),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::OK,
        "create comment failed: {}",
        String::from_utf8_lossy(&raw)
    );
    let comment_id = comment_created["comment"]["id"].as_i64().unwrap();

    let (s, _approved_comment, raw) = req_json(
        &env.router,
        Method::POST,
        &format!("/admin/marketing/community/comments/{comment_id}/approve"),
        Some(&admin_token),
        false,
        Some(json!({})),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::OK,
        "approve comment failed: {}",
        String::from_utf8_lossy(&raw)
    );

    let direct_key = format!("{DIRECT}/{LEGACY_KEY}");
    let h1_router = env.router_with_image_url_policy(policy(true, 100, false, false));

    let cases = vec![
        ("/mp/me".to_string(), false, "mp_me"),
        ("/mp/distribution/team".to_string(), false, "mp_team"),
        (
            "/api/community/topics?page=1&page_size=20".to_string(),
            false,
            "mp_topic_list",
        ),
        (
            format!("/api/community/topics/{topic_id}"),
            false,
            "mp_topic_detail",
        ),
        (
            "/api/community/my/topics?page=1&page_size=20".to_string(),
            false,
            "my_topics",
        ),
        (
            "/admin/users?page=1&page_size=50".to_string(),
            true,
            "admin_users",
        ),
        (format!("/admin/users/{uid_a}"), true, "admin_user_detail"),
        (
            format!("/admin/tags/{tag_id}/members?page=1&page_size=20"),
            true,
            "tag_members",
        ),
        (
            format!("/admin/distribution/distributors/{dist_a_id}"),
            true,
            "admin_dist_detail",
        ),
        (
            "/admin/marketing/exchange-goods/products?page=1&page_size=50".to_string(),
            true,
            "exchange_options",
        ),
        (
            "/admin/marketing/community/items?page=1&page_size=50".to_string(),
            true,
            "admin_comm_list",
        ),
        (
            format!("/admin/marketing/community/topics/{topic_id}"),
            true,
            "admin_topic_detail",
        ),
        (
            format!("/admin/marketing/community/comments/{comment_id}"),
            true,
            "admin_comment_detail",
        ),
    ];

    let avatar_a_d = avatar_a_direct.clone();
    let avatar_b_d = avatar_b_direct.clone();
    let direct_key_c = direct_key.clone();
    assert_gets_byte_identical_and_h1(
        &env,
        &h1_router,
        &cases,
        &admin_token,
        &token_a,
        move |label, v| match label {
            "mp_me" | "admin_user_detail" => {
                assert_eq!(v["avatar_url"], json!(avatar_a_d), "{label} avatar_url");
            }
            "mp_team" => {
                let d = v["direct_downlines"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|it| it["user_id"].as_i64() == Some(uid_b))
                    .expect("downline B");
                assert_eq!(d["avatar_url"], json!(avatar_b_d), "mp team 下线头像");
            }
            "mp_topic_list" | "my_topics" => {
                let t = v["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|it| it["id"].as_i64() == Some(topic_id))
                    .expect("topic in list");
                assert_eq!(t["images"][0]["url"], json!(direct_key_c), "{label} images");
                assert_eq!(
                    t["author"]["avatar_url"],
                    json!(avatar_a_d),
                    "{label} author avatar"
                );
            }
            "mp_topic_detail" => {
                assert_eq!(
                    v["images"][0]["url"],
                    json!(direct_key_c),
                    "topic detail images"
                );
                assert_eq!(v["author"]["avatar_url"], json!(avatar_a_d));
                let c = v["comments"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|it| it["id"].as_i64() == Some(comment_id))
                    .expect("approved comment in detail");
                assert_eq!(
                    c["author"]["avatar_url"],
                    json!(avatar_a_d),
                    "topic detail 评论者头像"
                );
            }
            "admin_users" => {
                let u = v["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|it| it["id"].as_i64() == Some(uid_a))
                    .expect("user A in admin list");
                assert_eq!(u["avatar_url"], json!(avatar_a_d));
            }
            "tag_members" => {
                let m = v["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|it| it["user_id"].as_i64() == Some(uid_a))
                    .expect("tag member A");
                assert_eq!(m["avatar_url"], json!(avatar_a_d));
            }
            "admin_dist_detail" => {
                assert_eq!(v["avatar_url"], json!(avatar_a_d), "分销员本人头像");
                let d = v["direct_downlines"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|it| it["user_id"].as_i64() == Some(uid_b))
                    .expect("dist downline B");
                assert_eq!(d["avatar_url"], json!(avatar_b_d), "分销员下级头像");
            }
            "exchange_options" => {
                let p = v["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|it| it["product_id"].as_i64() == Some(fixture.product_id))
                    .expect("exchange option product");
                assert_eq!(p["main_image_url"], json!(direct_key_c), "兑换商品选项主图");
            }
            "admin_comm_list" => {
                let t = v["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|it| {
                        it["id"].as_i64() == Some(topic_id) && it["target_type"] == json!("topic")
                    })
                    .expect("topic in admin community list");
                assert_eq!(t["images"][0]["url"], json!(direct_key_c));
                assert_eq!(t["author"]["avatar_url"], json!(avatar_a_d));
            }
            "admin_topic_detail" => {
                assert_eq!(v["images"][0]["url"], json!(direct_key_c));
                assert_eq!(v["author"]["avatar_url"], json!(avatar_a_d));
                let c = v["comments"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|it| it["id"].as_i64() == Some(comment_id))
                    .expect("comment in admin topic detail");
                assert_eq!(c["author"]["avatar_url"], json!(avatar_a_d));
            }
            "admin_comment_detail" => {
                assert_eq!(v["author"]["avatar_url"], json!(avatar_a_d));
                assert_eq!(v["topic"]["images"][0]["url"], json!(direct_key_c));
                assert_eq!(v["topic"]["author"]["avatar_url"], json!(avatar_a_d));
            }
            other => panic!("unexpected label {other}"),
        },
    )
    .await;

    // create_comment 写出口映射（开关开启时）。
    let (s, created_c, raw) = req_json(
        &h1_router,
        Method::POST,
        &format!("/api/community/topics/{topic_id}/comments"),
        Some(&token_b),
        false,
        Some(json!({ "content": "B 来评论" })),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::OK,
        "create comment B failed: {}",
        String::from_utf8_lossy(&raw)
    );
    assert_eq!(
        created_c["comment"]["author"]["avatar_url"],
        json!(avatar_b_direct)
    );

    // review 私有函数返回的 AdminCommunityItem（approve/reject/hide 6 个写出口）也需映射。
    let (s, reviewed, raw) = req_json(
        &h1_router,
        Method::POST,
        &format!("/admin/marketing/community/topics/{topic_id}/hide"),
        Some(&admin_token),
        false,
        Some(json!({})),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::OK,
        "hide topic failed: {}",
        String::from_utf8_lossy(&raw)
    );
    assert_eq!(reviewed["images"][0]["url"], json!(direct_key));
    assert_eq!(reviewed["author"]["avatar_url"], json!(avatar_a_direct));

    // login 响应 user.avatar_url（已有头像的用户重复登录同一 openid 仍映射 H1 直链）。
    let login_ts = chrono::Utc::now().timestamp();
    let (s, login_resp, raw) = req_json(
        &h1_router,
        Method::POST,
        "/mp/auth/login",
        None,
        false,
        Some(json!({
            "code": format!("mock-login:{login_ts}:p2-user-a:login-{login_ts}"),
            "phone_code": format!("mock-phone:{login_ts}:13940000001:login-{login_ts}"),
            "agreed_terms": true,
            "agreed_privacy": true,
            "agreement_version": "v1"
        })),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::OK,
        "login failed: {}",
        String::from_utf8_lossy(&raw)
    );
    assert_eq!(login_resp["user"]["avatar_url"], json!(avatar_a_direct));

    // refresh 响应 user.avatar_url 在开启/关闭开关下分别正确（不同用户避免令牌轮换影响）。
    let (s, refreshed, raw) = req_json(
        &h1_router,
        Method::POST,
        "/mp/auth/refresh",
        Some(&token_b),
        false,
        None,
    )
    .await;
    assert_eq!(
        s,
        StatusCode::OK,
        "refresh failed: {}",
        String::from_utf8_lossy(&raw)
    );
    assert_eq!(refreshed["user"]["avatar_url"], json!(avatar_b_direct));

    let (s, refreshed_off, raw) = req_json(
        &env.router_with_image_url_policy(ImageUrlPolicy::default()),
        Method::POST,
        "/mp/auth/refresh",
        Some(&token_a),
        false,
        None,
    )
    .await;
    assert_eq!(
        s,
        StatusCode::OK,
        "off refresh failed: {}",
        String::from_utf8_lossy(&raw)
    );
    assert_eq!(refreshed_off["user"]["avatar_url"], json!(avatar_a_proxy));
}
