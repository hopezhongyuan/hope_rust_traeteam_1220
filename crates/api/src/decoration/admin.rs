//! 06 装修模块后台 HTTP 适配（09 真实会话 + 权限码）。

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use serde_json::Value;
use shop_domain::decoration::*;
use shop_domain::product::AppError;

use crate::auth::{request_meta, Principal};
use crate::error::ApiError;
use crate::image_urls::{
    canonicalize_blocks, canonicalize_nav_items, canonicalize_shop_update, gray_subject, map_json,
};
use crate::state::AppState;
use shop_infra::image_url::ImageUrlPolicy;

fn fill_idempotency_from_headers(headers: &HeaderMap, target: &mut Option<String>) {
    if target
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .is_some()
    {
        return;
    }
    if let Some(value) = headers
        .get("idempotency-key")
        .or_else(|| headers.get("x-idempotency-key"))
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        *target = Some(value.to_string());
    }
}

fn actor_from_principal(principal: &Principal) -> AdminDecorationActor {
    AdminDecorationActor {
        operator_id: principal.operator_id,
        operator_name: principal.operator_name.clone(),
        role_name: principal.role_name.clone(),
        is_super: principal.is_super_admin(),
        can_read: principal.has_permission(PERM_DECORATION_READ),
        can_edit: principal.has_permission(PERM_DECORATION_EDIT),
        can_publish: principal.has_permission(PERM_DECORATION_PUBLISH),
        can_shop_manage: principal.has_permission(PERM_SHOP_MANAGE),
    }
}

// ---------------- 微页面 ----------------

pub async fn list_pages(
    State(state): State<AppState>,
    principal: Principal,
    Query(query): Query<PageListQuery>,
) -> Result<Json<PageListResponse>, ApiError> {
    principal.require(PERM_DECORATION_READ)?;
    Ok(Json(state.decoration.list_pages(query).await?))
}

pub async fn create_page(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Json(req): Json<PageCreateRequest>,
) -> Result<Json<PageDetail>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.decoration.create_page(&actor, &meta, req).await?,
        ImageUrlPolicy::map_page_detail,
    ))
}

pub async fn get_page(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<PageDetail>, ApiError> {
    principal.require(PERM_DECORATION_READ)?;
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.decoration.get_page(id).await?,
        ImageUrlPolicy::map_page_detail,
    ))
}

pub async fn update_page(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(mut req): Json<PageUpdateRequest>,
) -> Result<Json<PageDetail>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    canonicalize_blocks(&state.image_urls, &mut req.blocks);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.decoration.update_page(&actor, &meta, id, req).await?,
        ImageUrlPolicy::map_page_detail,
    ))
}

pub async fn delete_page(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(state.decoration.delete_page(&actor, &meta, id).await?))
}

pub async fn offline_page(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<PageDetail>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.decoration.offline_page(&actor, &meta, id).await?,
        ImageUrlPolicy::map_page_detail,
    ))
}

pub async fn publish_page(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    body: Option<Json<PagePublishRequest>>,
) -> Result<Json<PagePublishResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let mut req = body.map(|Json(v)| v).unwrap_or_default();
    fill_idempotency_from_headers(&headers, &mut req.idempotency_key);
    Ok(Json(
        state
            .decoration
            .publish_page(&actor, &meta, id, req)
            .await?,
    ))
}

pub async fn rollback_page(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(mut req): Json<PageRollbackRequest>,
) -> Result<Json<PagePublishResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    fill_idempotency_from_headers(&headers, &mut req.idempotency_key);
    Ok(Json(
        state
            .decoration
            .rollback_page(&actor, &meta, id, req)
            .await?,
    ))
}

pub async fn list_versions(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<PageVersionListResponse>, ApiError> {
    principal.require(PERM_DECORATION_READ)?;
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.decoration.list_versions(id).await?,
        ImageUrlPolicy::map_version_list,
    ))
}

pub async fn preview_page(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<PagePreviewResponse>, ApiError> {
    principal.require(PERM_DECORATION_READ)?;
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.decoration.preview_page(id).await?,
        ImageUrlPolicy::map_page_preview,
    ))
}

// ---------------- 底部导航 ----------------

fn parse_nav_items(body: &Value) -> Result<Vec<Value>, ApiError> {
    match body {
        Value::Array(items) => Ok(items.clone()),
        Value::Object(map) => map
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .ok_or_else(|| ApiError(AppError::validation("items", "请求体需包含 items 数组"))),
        _ => Err(ApiError(AppError::validation(
            "items",
            "请求体需为数组或包含 items 数组",
        ))),
    }
}

pub async fn get_nav(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
) -> Result<Json<NavAdminResponse>, ApiError> {
    principal.require(PERM_DECORATION_READ)?;
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.decoration.get_nav_admin().await?,
        ImageUrlPolicy::map_nav_admin,
    ))
}

pub async fn save_nav(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Json<NavAdminResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let mut items = parse_nav_items(&body)?;
    canonicalize_nav_items(&state.image_urls, &mut items);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.decoration.save_nav(&actor, &meta, &items).await?,
        ImageUrlPolicy::map_nav_admin,
    ))
}

pub async fn publish_nav(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    body: Option<Json<Value>>,
) -> Result<Json<NavAdminResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let mut items = match body.map(|Json(v)| v) {
        None | Some(Value::Null) => None,
        Some(Value::Object(ref map)) if map.get("items").is_none() && map.is_empty() => None,
        Some(value) => Some(parse_nav_items(&value)?),
    };
    if let Some(items) = items.as_mut() {
        canonicalize_nav_items(&state.image_urls, items);
    }
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .decoration
            .publish_nav(&actor, &meta, items.as_deref())
            .await?,
        ImageUrlPolicy::map_nav_admin,
    ))
}

// ---------------- 主题 ----------------

pub async fn get_theme(
    State(state): State<AppState>,
    principal: Principal,
) -> Result<Json<ThemeView>, ApiError> {
    principal.require(PERM_DECORATION_READ)?;
    Ok(Json(state.decoration.get_theme_admin().await?))
}

pub async fn save_theme(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Json(req): Json<ThemeSaveRequest>,
) -> Result<Json<ThemeView>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(state.decoration.save_theme(&actor, &meta, req).await?))
}

// ---------------- 店铺信息 ----------------

/// 任意已登录后台账号可读；不校验 decoration:read，也不放宽店铺信息写权限。
pub async fn get_brand(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
) -> Result<Json<BrandView>, ApiError> {
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.decoration.get_brand().await?,
        ImageUrlPolicy::map_brand,
    ))
}

pub async fn get_shop(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
) -> Result<Json<ShopView>, ApiError> {
    principal.require(PERM_DECORATION_READ)?;
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.decoration.get_shop_admin().await?,
        ImageUrlPolicy::map_shop,
    ))
}

pub async fn update_shop(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Json(mut req): Json<ShopUpdateRequest>,
) -> Result<Json<ShopView>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    canonicalize_shop_update(&state.image_urls, &mut req);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.decoration.update_shop(&actor, &meta, req).await?,
        ImageUrlPolicy::map_shop,
    ))
}

// ---------------- 条款与同意记录 ----------------

pub async fn list_terms(
    State(state): State<AppState>,
    principal: Principal,
    Query(query): Query<TermsListQuery>,
) -> Result<Json<TermsAdminResponse>, ApiError> {
    principal.require(PERM_DECORATION_READ)?;
    Ok(Json(state.decoration.list_terms_admin(query).await?))
}

pub async fn publish_terms(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Json(req): Json<TermsPublishRequest>,
) -> Result<Json<TermsPublishResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state.decoration.publish_terms(&actor, &meta, req).await?,
    ))
}

pub async fn list_consents(
    State(state): State<AppState>,
    principal: Principal,
    Query(query): Query<ConsentListQuery>,
) -> Result<Json<ConsentListResponse>, ApiError> {
    principal.require(PERM_DECORATION_READ)?;
    Ok(Json(state.decoration.list_consents(query).await?))
}
