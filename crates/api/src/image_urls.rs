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

/// 灰度分桶主体优先级：后台操作员 ID > 小程序用户 ID > Bearer 会话 token > 客户端 IP > anonymous。
/// 同一主体在所有覆盖出口共享同一分桶决策，SHA-256 后比较，不记录原始 token。
pub fn gray_subject(
    headers: &HeaderMap,
    operator_id: Option<i64>,
    user_id: Option<i64>,
) -> Option<String> {
    if let Some(id) = operator_id {
        return Some(format!("operator:{id}"));
    }
    if let Some(id) = user_id {
        return Some(format!("user:{id}"));
    }
    if let Some(token) = bearer_token(headers) {
        return Some(format!("token:{token}"));
    }
    if let Some(meta) = current_request_meta() {
        if let Some(ip) = meta.ip {
            return Some(format!("ip:{ip}"));
        }
    }
    Some("anonymous".to_string())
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
        }
    }
}
