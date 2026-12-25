//! 07 数据分析后台接口（09 真实会话 + 权限码 analytics:read / analytics:export / role:write）。

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::Value;
use shop_domain::analytics::*;

use crate::auth::{request_meta, Principal};
use crate::error::ApiError;
use crate::state::AppState;

fn actor_from_principal(principal: &Principal) -> AdminAnalyticsActor {
    AdminAnalyticsActor {
        operator_id: principal.operator_id,
        operator_name: principal.operator_name.clone(),
        role_id: principal.role_id,
        role_name: principal.role_name.clone(),
        is_super: principal.is_super_admin(),
        can_read: principal.has_permission(PERM_ANALYTICS_READ),
        can_export: principal.has_permission(PERM_ANALYTICS_EXPORT),
        can_role_write: principal.has_permission(PERM_ROLE_WRITE),
    }
}

pub async fn overview(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Query(query): Query<RangeQuery>,
) -> Result<Json<OverviewResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state.analytics.admin_overview(&actor, &meta, query).await?,
    ))
}

pub async fn goods(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Query(query): Query<GoodsQuery>,
) -> Result<Json<GoodsListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state.analytics.admin_goods(&actor, &meta, query).await?,
    ))
}

pub async fn category(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Query(query): Query<CategoryQuery>,
) -> Result<Json<CategoryListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state.analytics.admin_category(&actor, &meta, query).await?,
    ))
}

pub async fn distributors(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Query(query): Query<DistributorQuery>,
) -> Result<Json<DistributorListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .analytics
            .admin_distributors(&actor, &meta, query)
            .await?,
    ))
}

pub async fn users(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Query(query): Query<RangeQuery>,
) -> Result<Json<UserAnalyticsResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state.analytics.admin_users(&actor, &meta, query).await?,
    ))
}

pub async fn meta(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Query(query): Query<RangeQuery>,
) -> Result<Json<MetaResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state.analytics.admin_meta(&actor, &meta, query).await?,
    ))
}

pub async fn create_export(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Json(req): Json<ExportCreateRequest>,
) -> Result<Json<ExportTaskView>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .analytics
            .admin_create_export(&actor, &meta, req)
            .await?,
    ))
}

pub async fn list_exports(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Query(query): Query<ExportListQuery>,
) -> Result<Json<ExportListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .analytics
            .admin_list_exports(&actor, &meta, query)
            .await?,
    ))
}

pub async fn retry_export(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<ExportTaskView>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .analytics
            .admin_retry_export(&actor, &meta, id)
            .await?,
    ))
}

pub async fn export_url(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<ExportUrlResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state.analytics.admin_export_url(&actor, &meta, id).await?,
    ))
}

pub async fn download_export(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(query): Query<ExportDownloadQuery>,
) -> Result<Response, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let download = state
        .analytics
        .admin_download_export(&actor, &meta, id, query)
        .await?;
    let mut response = download.content.into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/csv; charset=utf-8"),
    );
    if let Ok(value) =
        HeaderValue::from_str(&format!("attachment; filename=\"{}\"", download.filename))
    {
        response
            .headers_mut()
            .insert(header::CONTENT_DISPOSITION, value);
    }
    Ok(response)
}

pub async fn list_scopes(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
) -> Result<Json<RoleScopeListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(state.analytics.list_role_scopes(&actor, &meta).await?))
}

pub async fn update_role_scope(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<RoleScopeUpdateResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .analytics
            .update_role_scope(&actor, &meta, id, &body)
            .await?,
    ))
}
