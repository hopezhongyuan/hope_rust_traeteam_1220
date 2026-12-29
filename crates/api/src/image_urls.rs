//! 图片 URL 出口策略适配：灰度分桶主体构造与写库前回正（防止映射/缩略图参数随表单回写落库）。

use axum::{http::HeaderMap, Json};
use serde_json::Value;
use shop_domain::decoration::ShopUpdateRequest;
use shop_domain::product::{
    CategoryCreateRequest, CategoryUpdateRequest, ImageInput, ProductCreateRequest,
    ProductUpdateRequest,
};
use shop_infra::image_url::ImageUrlPolicy;
use shop_infra::request_context::current_request_meta;

use crate::auth::bearer_token;
use crate::state::AppState;

/// 同步分桶主体优先级：后台操作员 `operator:{id}` > 已解析小程序用户 `user:{id}` > 客户端 IP `ip:{ip}` > `"anonymous"`。
/// 绝不使用原始 Bearer token 字符串分桶，避免同一用户在不同 token/过期 token 下分裂到不同桶。
pub fn gray_subject(
    _headers: &HeaderMap,
    operator_id: Option<i64>,
    user_id: Option<i64>,
) -> Option<String> {
    if let Some(id) = operator_id {
        return Some(format!("operator:{id}"));
    }
    if let Some(id) = user_id {
        return Some(format!("user:{id}"));
    }
    if let Some(meta) = current_request_meta() {
        if let Some(ip) = meta.ip {
            return Some(format!("ip:{ip}"));
        }
    }
    Some("anonymous".to_string())
}

/// C 端图片 URL 策略灰度主体：
/// 1. 已由提取器/入参解析出登录用户 ID 时一律为 `user:{id}`（零额外查库）。
/// 2. 策略关闭（`is_noop`）时不做额外会话解析与 DB 查询，直接退化 IP/anonymous（出口本身不映射）。
/// 3. 策略开启且请求携带有效 C 端 Bearer 会话时，解析会话为 `user:{id}`，使携带 token 访问公开接口与 `/api/popup-ad` 同桶。
/// 4. 无 Bearer、Bearer 无效/过期/已注销时不报错（保持公开接口原有行为），与未携带 Bearer 一样退化 `ip:{ip}` / `"anonymous"`。
pub async fn mp_gray_subject(
    state: &AppState,
    headers: &HeaderMap,
    resolved_user_id: Option<i64>,
) -> String {
    if let Some(id) = resolved_user_id {
        return format!("user:{id}");
    }
    if !state.image_urls.is_noop() {
        if let Some(token) = bearer_token(headers) {
            if let Ok(session) = state.users.authenticate_session(&token).await {
                return format!("user:{}", session.user_id);
            }
        }
    }
    gray_subject(headers, None, None).unwrap_or_else(|| "anonymous".to_string())
}

pub fn map_json<T, F>(
    policy: &ImageUrlPolicy,
    subject: Option<&str>,
    mut value: T,
    apply: F,
) -> Json<T>
where
    F: FnOnce(&ImageUrlPolicy, &mut T, Option<&str>),
{
    if !policy.is_noop() {
        apply(policy, &mut value, subject);
    }
    Json(value)
}

fn clean_image_input(policy: &ImageUrlPolicy, input: &mut ImageInput) {
    if let Some(url) = &mut input.url {
        *url = policy.canonicalize_storage_url(url);
    }
}

fn clean_detail_html(policy: &ImageUrlPolicy, html: &mut Option<String>) {
    if let Some(value) = html {
        *value = policy.canonicalize_storage_html(value);
    }
}

pub fn canonicalize_product_create(policy: &ImageUrlPolicy, req: &mut ProductCreateRequest) {
    if policy.is_noop() {
        return;
    }
    if let Some(main) = &mut req.main_image {
        clean_image_input(policy, main);
    }
    for img in &mut req.images {
        clean_image_input(policy, img);
    }
    clean_detail_html(policy, &mut req.detail_html);
}

pub fn canonicalize_product_update(policy: &ImageUrlPolicy, req: &mut ProductUpdateRequest) {
    if policy.is_noop() {
        return;
    }
    if let Some(main) = &mut req.main_image {
        clean_image_input(policy, main);
    }
    if let Some(images) = &mut req.images {
        for img in images {
            clean_image_input(policy, img);
        }
    }
    clean_detail_html(policy, &mut req.detail_html);
}

pub fn canonicalize_category_create(policy: &ImageUrlPolicy, req: &mut CategoryCreateRequest) {
    if !policy.is_noop() {
        if let Some(image) = &mut req.image {
            clean_image_input(policy, image);
        }
    }
}

pub fn canonicalize_category_update(policy: &ImageUrlPolicy, req: &mut CategoryUpdateRequest) {
    if !policy.is_noop() {
        if let Some(image) = &mut req.image {
            clean_image_input(policy, image);
        }
    }
}

pub fn canonicalize_shop_update(policy: &ImageUrlPolicy, req: &mut ShopUpdateRequest) {
    if !policy.is_noop() {
        if let Some(logo) = &mut req.logo_url {
            *logo = policy.canonicalize_storage_url(logo);
        }
    }
}

pub fn canonicalize_blocks(policy: &ImageUrlPolicy, blocks: &mut Option<Vec<Value>>) {
    if !policy.is_noop() {
        if let Some(blocks) = blocks {
            policy.canonicalize_storage_blocks(blocks);
        }
    }
}

pub fn canonicalize_nav_items(policy: &ImageUrlPolicy, items: &mut [Value]) {
    if policy.is_noop() {
        return;
    }
    for item in items {
        if let Some(obj) = item.as_object_mut() {
            for key in ["icon_url", "iconUrl"] {
                if let Some(Value::String(url)) = obj.get(key) {
                    let cleaned = policy.canonicalize_storage_url(url);
                    if cleaned != *url {
                        obj.insert(key.to_string(), Value::String(cleaned));
                    }
                }
            }
            match obj.get_mut("icon") {
                Some(Value::String(url)) => {
                    let cleaned = policy.canonicalize_storage_url(url);
                    if cleaned != *url {
                        *url = cleaned;
                    }
                }
                Some(Value::Object(icon)) => {
                    if let Some(Value::String(url)) = icon.get("url") {
                        let cleaned = policy.canonicalize_storage_url(url);
                        if cleaned != *url {
                            icon.insert("url".to_string(), Value::String(cleaned));
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

/// 字符串 URL 列表（如售后凭证 `evidence_urls`）写库前回正。
pub fn canonicalize_url_list(policy: &ImageUrlPolicy, urls: &mut [String]) {
    if policy.is_noop() {
        return;
    }
    for url in urls {
        *url = policy.canonicalize_storage_url(url);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use shop_infra::image_url::ImageUrlConfig;

    const DIRECT: &str = "https://rust-b2c.oss-cn-beijing.aliyuncs.com";
    const PROXY: &str = "https://test3.aition.xin/oss-file";

    fn test_policy(h1: bool, thumb: bool) -> ImageUrlPolicy {
        ImageUrlPolicy::from_config(ImageUrlConfig {
            normalize_enabled: h1,
            normalize_percent: 100,
            legacy_proxy_base: PROXY.to_string(),
            direct_base_url: DIRECT.to_string(),
            thumbnail_enabled: thumb,
            thumbnail_webp_enabled: true,
        })
    }

    #[test]
    fn gray_subject_never_buckets_by_raw_bearer_token() {
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::AUTHORIZATION,
            "Bearer raw-session-token-abc".parse().unwrap(),
        );
        let subject = gray_subject(&headers, None, None).unwrap();
        assert!(
            !subject.starts_with("token:"),
            "不得按原始 token 字符串分桶: {subject}"
        );
        assert_eq!(
            gray_subject(&headers, None, Some(42)).as_deref(),
            Some("user:42")
        );
        assert_eq!(
            gray_subject(&headers, Some(7), Some(42)).as_deref(),
            Some("operator:7")
        );
    }

    #[test]
    fn canonicalize_nav_items_covers_icon_aliases_and_off_is_unchanged() {
        let raw = vec![
            json!({ "text": "a", "icon_url": format!("{DIRECT}/assets/n1.png?X-OSS-PROCESS=image/resize,w_100") }),
            json!({ "text": "b", "iconUrl": format!("{DIRECT}/assets/n2.png?x-oss-process=image/resize,w_100") }),
            json!({ "text": "c", "icon": format!("{DIRECT}/assets/n3.png?X-Oss-Process=image/resize,w_100&v=1") }),
            json!({ "text": "d", "icon": { "url": format!("{DIRECT}/assets/n4.png?x-oss-process=foo") } }),
            json!({ "text": "e", "icon": "https://external.example.com/e.png?x-oss-process=keep" }),
        ];
        let mut off_items = raw.clone();
        canonicalize_nav_items(&ImageUrlPolicy::default(), &mut off_items);
        assert_eq!(
            serde_json::to_string(&off_items).unwrap(),
            serde_json::to_string(&raw).unwrap(),
            "开关关闭时导航入参逐字节不变"
        );

        let mut items = raw.clone();
        canonicalize_nav_items(&test_policy(true, true), &mut items);
        assert_eq!(
            items[0]["icon_url"],
            json!(format!("{PROXY}/assets/n1.png"))
        );
        assert_eq!(items[1]["iconUrl"], json!(format!("{PROXY}/assets/n2.png")));
        assert_eq!(
            items[2]["icon"],
            json!(format!("{PROXY}/assets/n3.png?v=1"))
        );
        assert_eq!(
            items[3]["icon"]["url"],
            json!(format!("{PROXY}/assets/n4.png"))
        );
        assert_eq!(
            items[4]["icon"],
            json!("https://external.example.com/e.png?x-oss-process=keep")
        );

        let mut thumb_only = raw.clone();
        canonicalize_nav_items(&test_policy(false, true), &mut thumb_only);
        assert_eq!(
            thumb_only[2]["icon"],
            json!(format!("{DIRECT}/assets/n3.png?v=1"))
        );
    }

    #[test]
    fn canonicalize_url_list_strips_case_insensitive_process_and_off_keeps_bytes() {
        let raw = vec![
            format!("{DIRECT}/assets/ev.png?X-OSS-PROCESS=a&v=2"),
            "https://external.example.com/x.png?X-OSS-PROCESS=keep".to_string(),
        ];
        let mut off_urls = raw.clone();
        canonicalize_url_list(&ImageUrlPolicy::default(), &mut off_urls);
        assert_eq!(off_urls, raw);

        let mut urls = raw.clone();
        canonicalize_url_list(&test_policy(true, true), &mut urls);
        assert_eq!(urls[0], format!("{PROXY}/assets/ev.png?v=2"));
        assert_eq!(urls[1], raw[1]);
    }
}
