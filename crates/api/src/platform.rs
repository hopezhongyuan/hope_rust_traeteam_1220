//! 09 设置 · 平台参数接口：读取（platform:read）、按组保存/删除（仅超管）、本地自检。

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use serde::Deserialize;
use shop_domain::platform::{
    PlatformDeleteResponse, PlatformSelfCheckReport, PlatformSettingsResponse,
    PlatformUpdateRequest, PlatformUpdateResponse, PLATFORM_READ_PERMISSION,
};
use shop_domain::settings::AuthenticatedAdmin;

use crate::auth::{request_meta, Principal};
use crate::error::ApiError;
use crate::state::AppState;

#[derive(Debug, Default, Deserialize)]
pub struct DeleteQuery {
    pub confirm: Option<bool>,
}

pub async fn get_platform_settings(
    State(state): State<AppState>,
    principal: Principal,
) -> Result<Json<PlatformSettingsResponse>, ApiError> {
    principal.require(PLATFORM_READ_PERMISSION)?;
    Ok(Json(state.platform.get_settings().await?))
}

pub async fn update_platform_settings(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Json(req): Json<PlatformUpdateRequest>,
) -> Result<Json<PlatformUpdateResponse>, ApiError> {
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .platform
            .update_group(&principal_view(&principal), req, &meta)
            .await?,
    ))
}

pub async fn run_platform_self_check(
    State(state): State<AppState>,
    principal: Principal,
) -> Result<Json<PlatformSelfCheckReport>, ApiError> {
    principal.require(PLATFORM_READ_PERMISSION)?;
    Ok(Json(state.platform.run_self_check().await?))
}

pub async fn delete_platform_field(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(field): Path<String>,
    Query(query): Query<DeleteQuery>,
) -> Result<Json<PlatformDeleteResponse>, ApiError> {
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .platform
            .delete_field(
                &principal_view(&principal),
                &field,
                query.confirm.unwrap_or(false),
                &meta,
            )
            .await?,
    ))
}

fn principal_view(principal: &Principal) -> AuthenticatedAdmin {
    AuthenticatedAdmin {
        operator_id: principal.operator_id,
        operator_name: principal.operator_name.clone(),
        role_id: principal.role_id,
        role_name: principal.role_name.clone(),
        role_code: principal.role_code.clone(),
        permissions: principal.permissions.clone(),
        is_super: principal.is_super,
        session_id: principal.session_id,
    }
}
