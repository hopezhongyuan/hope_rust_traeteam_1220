mod common;

use std::collections::BTreeSet;

use axum::body::to_bytes;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use common::{
    jpeg_image, png_image, require_env, upload_asset_ok, TestEnv, ASSET_READ, ASSET_SUPER_ADMIN,
};
use serde_json::Value;
use shop_infra::image_url::{ImageUrlConfig, ImageUrlPolicy};
use tower::ServiceExt;

const DIRECT: &str = "https://rust-b2c.oss-cn-beijing.aliyuncs.com";
const PROXY: &str = "https://test3.aition.xin/oss-file";

fn policy(h1_on: bool, percent: u8, thumb_on: bool) -> ImageUrlPolicy {
    ImageUrlPolicy::from_config(ImageUrlConfig {
        normalize_enabled: h1_on,
        normalize_percent: percent,
        legacy_proxy_base: PROXY.to_string(),
        direct_base_url: DIRECT.to_string(),
        thumbnail_enabled: thumb_on,
        thumbnail_webp_enabled: true,
    })
}

async fn get_raw(router: &Router, uri: &str, token: &str) -> (StatusCode, Vec<u8>) {
    let req = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(axum::body::Body::empty())
        .unwrap();
    let resp = router.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), 16 * 1024 * 1024)
        .await
        .unwrap()
        .to_vec();
    (status, bytes)
}

fn key_set(obj: &Value) -> BTreeSet<String> {
    obj.as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect::<BTreeSet<String>>()
}

fn str_set(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|s| s.to_string()).collect()
}

const TOP_KEYS: [&str; 10] = [
    "mode",
    "limit",
    "selected_count",
    "limit_reached",
    "items",
    "selected",
    "total",
    "page",
    "size",
    "has_more",
];

const COMPACT_ITEM_KEYS: [&str; 11] = [
    "id",
    "name",
    "url",
    "ext",
    "bytes",
    "width",
    "height",
    "status",
    "selected",
    "selectable",
    "unselectable_reason",
];

const SELECTED_KEYS: [&str; 6] = ["asset_id", "url", "name", "ext", "width", "height"];

async fn seed_assets(env: &TestEnv) -> (Vec<i64>, i64) {
    let mut ids = Vec::new();
    for i in 0..26u32 {
        let name = format!("picker-{i:02}-商品主图素材.jpg");
        let id = if i % 2 == 0 {
            upload_asset_ok(
                env,
                &name,
                jpeg_image(4096, 1200, 1200),
                "image/jpeg",
                1200,
                1200,
                None,
            )
            .await
        } else {
            upload_asset_ok(
                env,
                &format!("picker-{i:02}-透明背景图.png"),
                png_image(4096, 480, 480),
                "image/png",
                480,
                480,
                None,
            )
            .await
        };
        let key = format!(
            "assets/2026/12/compact-test-{i:02}.{}",
            if i % 2 == 0 { "jpg" } else { "png" }
        );
        let url = format!("{PROXY}/{key}");
        sqlx::query("UPDATE asset SET url = $1, object_key = $2 WHERE id = $3")
            .bind(&url)
            .bind(&key)
            .bind(id)
            .execute(&env.pool)
            .await
            .unwrap();
        ids.push(id);
    }
    let deleted_id = upload_asset_ok(
        env,
        "picker-deleted.jpg",
        jpeg_image(4096, 800, 800),
        "image/jpeg",
        800,
        800,
        None,
    )
    .await;
    sqlx::query(
        "UPDATE asset SET status = 'deleted', deleted_at = now(), deleted_by = 1 WHERE id = $1",
    )
    .bind(deleted_id)
    .execute(&env.pool)
    .await
    .unwrap();
    (ids, deleted_id)
}

fn scenario_uris(ids: &[i64]) -> Vec<String> {
    let sel1 = ids[0].to_string();
    let sel5 = ids[..5]
        .iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let sel9 = ids[..9]
        .iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join(",");
    vec![
        "".to_string(),
        "size=10".to_string(),
        format!("size=10&selected_ids={sel5}"),
        format!("size=10&selected_ids={sel9}"),
        "size=24".to_string(),
        format!("size=24&selected_ids={sel5}"),
        format!("size=24&selected_ids={sel9}"),
        format!("size=1&selected_ids={sel1}"),
        format!("size=1&selected_ids={sel5}"),
        format!("size=1&selected_ids={sel9}"),
        "mode=single&size=10".to_string(),
        format!("mode=single&size=1&selected_ids={sel1}"),
        "group_id=ungrouped&size=10".to_string(),
        "page=2&size=10".to_string(),
    ]
}

async fn assert_compact_matches_default(
    router: &Router,
    base_qs: &str,
    token: &str,
    expect_thumb: bool,
) {
    let default_uri = if base_qs.is_empty() {
        "/admin/assets/picker".to_string()
    } else {
        format!("/admin/assets/picker?{base_qs}")
    };
    let false_uri = format!(
        "{default_uri}{}compact=false",
        if base_qs.is_empty() { "?" } else { "&" }
    );
    let true_uri = format!(
        "{default_uri}{}compact=true",
        if base_qs.is_empty() { "?" } else { "&" }
    );

    let (s0, b0) = get_raw(router, &default_uri, token).await;
    let (sf, bf) = get_raw(router, &false_uri, token).await;
    let (st, bt) = get_raw(router, &true_uri, token).await;
    assert_eq!(
        s0,
        StatusCode::OK,
        "default failed for {default_uri}: {}",
        String::from_utf8_lossy(&b0)
    );
    assert_eq!(sf, StatusCode::OK);
    assert_eq!(
        st,
        StatusCode::OK,
        "compact=true failed for {true_uri}: {}",
        String::from_utf8_lossy(&bt)
    );

    // 缺省与显式 compact=false 响应逐字节一致
    assert_eq!(
        b0, bf,
        "compact=false must be byte-identical to omitted: {base_qs}"
    );
    // 同样参数下 compact=true 响应小于默认
    assert!(
        bt.len() < b0.len(),
        "compact=true ({} B) should be smaller than default ({} B) for {base_qs}",
        bt.len(),
        b0.len()
    );

    let d: Value = serde_json::from_slice(&b0).unwrap();
    let c: Value = serde_json::from_slice(&bt).unwrap();

    assert_eq!(
        key_set(&c),
        str_set(&TOP_KEYS),
        "top-level keys mismatch: {base_qs}"
    );
    assert_eq!(
        key_set(&d),
        str_set(&TOP_KEYS),
        "default top-level keys mismatch: {base_qs}"
    );

    let d_items = d["items"].as_array().unwrap();
    let c_items = c["items"].as_array().unwrap();
    assert_eq!(d_items.len(), c_items.len());

    let mut expected_item_keys = str_set(&COMPACT_ITEM_KEYS);
    if expect_thumb {
        expected_item_keys.insert("thumbnail_url".to_string());
    }

    for (ci, di) in c_items.iter().zip(d_items.iter()) {
        assert_eq!(
            key_set(ci),
            expected_item_keys,
            "compact item keys mismatch: {ci}"
        );
        for k in COMPACT_ITEM_KEYS {
            assert_eq!(
                ci[k], di[k],
                "field {k} differs for item {}: compact={ci} default={di}",
                di["id"]
            );
        }
        assert_eq!(
            ci.get("thumbnail_url"),
            di.get("thumbnail_url"),
            "thumbnail_url must match default presence/value"
        );
        if !expect_thumb {
            assert!(
                !ci.as_object().unwrap().contains_key("thumbnail_url"),
                "thumbnail_url must be absent when off"
            );
        }
        // 默认路径未被 compact 改动：仍带完整默认字段（22 或 23 键）
        assert!(d_items[0].as_object().unwrap().len() >= 22);
    }

    let mut expected_sel_keys = str_set(&SELECTED_KEYS);
    if expect_thumb {
        expected_sel_keys.insert("thumbnail_url".to_string());
    }
    let d_sel = d["selected"].as_array().unwrap();
    let c_sel = c["selected"].as_array().unwrap();
    assert_eq!(
        d_sel, c_sel,
        "selected array JSON must be identical to default"
    );
    for s in c_sel {
        assert_eq!(key_set(s), expected_sel_keys, "selected keys mismatch: {s}");
    }

    for k in [
        "mode",
        "limit",
        "selected_count",
        "limit_reached",
        "total",
        "page",
        "size",
        "has_more",
    ] {
        assert_eq!(
            c[k], d[k],
            "top-level field {k} differs: compact={c} default={d}"
        );
    }
}

#[tokio::test]
async fn picker_compact_thumb_off_key_sets_and_default_byte_identical() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (ids, _) = seed_assets(&env).await;
    let token = env.auth_token(9501, ASSET_READ).await;
    let router = env.router_with_image_url_policy(ImageUrlPolicy::default());

    for uri in scenario_uris(&ids) {
        let qs = uri.strip_prefix('/').unwrap_or(&uri);
        let base_qs = qs.strip_prefix("admin/assets/picker?").unwrap_or("");
        assert_compact_matches_default(&router, base_qs, &token, false).await;
    }

    // 缩略图关闭时默认 items 恰为 22 键、selected 恰为 6 键（含非 null 与 null 的 unselectable_reason）
    // 选最新 9 个素材（按 created_at DESC, id DESC 排在第 1 页前 9 条），第 10 条未选中且因 limit=9 不可选
    let newest9 = ids[ids.len() - 9..]
        .iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let (_, b0) = get_raw(
        &router,
        &format!("/admin/assets/picker?size=10&selected_ids={newest9}"),
        &token,
    )
    .await;
    let d: Value = serde_json::from_slice(&b0).unwrap();
    for item in d["items"].as_array().unwrap() {
        assert_eq!(
            item.as_object().unwrap().len(),
            22,
            "default item should stay 22 keys: {item}"
        );
    }
    assert_eq!(d["selected"][0].as_object().unwrap().len(), 6);
    assert!(d["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|it| it["unselectable_reason"] == "已达上限"));
    assert!(d["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|it| it["unselectable_reason"].is_null()));

    env.cleanup().await;
}

#[tokio::test]
async fn picker_compact_thumb_and_h1_key_sets_11_12_6_7() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (ids, _) = seed_assets(&env).await;
    let token = env.auth_token(9502, ASSET_READ).await;

    // H1 100% + 缩略图开：url 映射直链且 thumbnail_url 命中 -> items 12 键、selected 7 键
    let router_both_on = env.router_with_image_url_policy(policy(true, 100, true));
    for uri in scenario_uris(&ids) {
        let qs = uri.strip_prefix('/').unwrap_or(&uri);
        let base_qs = qs.strip_prefix("admin/assets/picker?").unwrap_or("");
        assert_compact_matches_default(&router_both_on, base_qs, &token, true).await;
    }

    // 仅开缩略图但不开 H1：代理 URL 未命中直链缩略图 -> thumbnail_url 不下发 -> items 11 键、selected 6 键
    let router_thumb_no_direct = env.router_with_image_url_policy(policy(false, 0, true));
    assert_compact_matches_default(&router_thumb_no_direct, "size=10", &token, false).await;

    // H1 100% 但缩略图关：url 直链但无 thumbnail_url -> items 11 键、selected 6 键
    let router_h1_only = env.router_with_image_url_policy(policy(true, 100, false));
    assert_compact_matches_default(&router_h1_only, "size=10", &token, false).await;

    // 与 05 已有机能一致性：compact=true 的 url 已应用 H1 映射且带 x-oss-process 的 thumbnail_url 正确拼接
    let (_, bt) = get_raw(
        &router_both_on,
        "/admin/assets/picker?size=10&compact=true",
        &token,
    )
    .await;
    let c: Value = serde_json::from_slice(&bt).unwrap();
    let first = &c["items"][0];
    assert!(first["url"]
        .as_str()
        .unwrap()
        .starts_with(&format!("{DIRECT}/")));
    assert!(first["thumbnail_url"]
        .as_str()
        .unwrap()
        .contains("x-oss-process="));
    assert_eq!(c["selected"].as_array().unwrap().len(), 0);

    env.cleanup().await;
}

#[tokio::test]
async fn picker_compact_error_and_validation_semantics_byte_identical() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let (ids, deleted_id) = seed_assets(&env).await;
    let token = env.auth_token(9503, ASSET_SUPER_ADMIN).await;
    let router = env.router_with_image_url_policy(ImageUrlPolicy::default());

    let cases = [
        (
            "selected_ids=999999999".to_string(),
            StatusCode::NOT_FOUND,
            "ASSET_NOT_FOUND",
        ),
        (
            format!("selected_ids={deleted_id}"),
            StatusCode::CONFLICT,
            "ASSET_DELETED",
        ),
        (
            "limit=0".to_string(),
            StatusCode::BAD_REQUEST,
            "VALIDATION_ERROR",
        ),
        (
            "limit=51".to_string(),
            StatusCode::BAD_REQUEST,
            "VALIDATION_ERROR",
        ),
        (
            "size=0".to_string(),
            StatusCode::BAD_REQUEST,
            "VALIDATION_ERROR",
        ),
        (
            "size=101".to_string(),
            StatusCode::BAD_REQUEST,
            "VALIDATION_ERROR",
        ),
        (
            "page=0".to_string(),
            StatusCode::BAD_REQUEST,
            "VALIDATION_ERROR",
        ),
        (
            "mode=bad".to_string(),
            StatusCode::BAD_REQUEST,
            "VALIDATION_ERROR",
        ),
        (
            format!("limit=2&selected_ids={},{},{}", ids[0], ids[1], ids[2]),
            StatusCode::BAD_REQUEST,
            "SELECTION_LIMIT",
        ),
    ];

    for (qs, expected_status, expected_code) in cases {
        let mut bodies = Vec::new();
        for extra in ["", "&compact=false", "&compact=true"] {
            let uri = format!("/admin/assets/picker?{qs}{extra}");
            let (status, bytes) = get_raw(&router, &uri, &token).await;
            assert_eq!(status, expected_status, "unexpected status for {uri}");
            let v: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(v["code"], expected_code, "unexpected code for {uri}: {v}");
            bodies.push(bytes);
        }
        assert_eq!(
            bodies[0], bodies[1],
            "compact=false error bytes differ for {qs}"
        );
        assert_eq!(
            bodies[0], bodies[2],
            "compact=true error bytes must equal default error bytes for {qs}"
        );
    }

    env.cleanup().await;
}

#[tokio::test]
async fn picker_compact_rejects_unauthenticated_without_permission() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let router = env.router_with_image_url_policy(ImageUrlPolicy::default());
    for qs in ["", "compact=true", "compact=false"] {
        let uri = format!("/admin/assets/picker?{qs}");
        let req = Request::builder()
            .method(Method::GET)
            .uri(&uri)
            .body(axum::body::Body::empty())
            .unwrap();
        let resp = router.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }
    env.cleanup().await;
}
