use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use shop_domain::product::AppError;
use shop_domain::settings::*;

use crate::auth::{request_meta, Principal};
use crate::error::ApiError;
use crate::state::AppState;

async fn require_write(
    state: &AppState,
    principal: &Principal,
    headers: &HeaderMap,
    action: &'static str,
    object_type: &'static str,
    object_id: Option<String>,
) -> Result<(), ApiError> {
    if principal.has_permission(ROLE_WRITE_PERMISSION) {
        return Ok(());
    }
    let meta = request_meta(headers);
    state
        .settings
        .record_denied(
            &principal_view(principal),
            action,
            object_type,
            object_id,
            &meta,
        )
        .await;
    Err(ApiError(AppError::forbidden()))
}

pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<LoginRequest>,
) -> Result<Json<LoginResponse>, ApiError> {
    let meta = request_meta(&headers);
    Ok(Json(state.settings.login(req, &meta).await?))
}

pub async fn logout(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
) -> Result<Json<LogoutResponse>, ApiError> {
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .settings
            .logout(&principal_view(&principal), &meta)
            .await?,
    ))
}

pub async fn change_password(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Json(req): Json<ChangePasswordRequest>,
) -> Result<Json<ChangePasswordResponse>, ApiError> {
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .settings
            .change_password(&principal_view(&principal), req, &meta)
            .await?,
    ))
}

pub async fn self_reset(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Json(req): Json<SelfResetRequest>,
) -> Result<Json<SelfResetResponse>, ApiError> {
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .settings
            .self_reset(&principal_view(&principal), req, &meta)
            .await?,
    ))
}

pub async fn me(
    State(state): State<AppState>,
    principal: Principal,
) -> Result<Json<MeResponse>, ApiError> {
    Ok(Json(state.settings.me(&principal_view(&principal)).await?))
}

pub async fn list_accounts(
    State(state): State<AppState>,
    _principal: Principal,
    Query(query): Query<AccountQuery>,
) -> Result<Json<AccountListResponse>, ApiError> {
    Ok(Json(state.settings.list_accounts(query).await?))
}

pub async fn get_account(
    State(state): State<AppState>,
    _principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<AdminAccountItem>, ApiError> {
    Ok(Json(state.settings.get_account(id).await?))
}

pub async fn create_account(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Json(req): Json<AccountCreateRequest>,
) -> Result<Json<AccountCreateResponse>, ApiError> {
    require_write(
        &state,
        &principal,
        &headers,
        "account.create",
        "admin_user",
        None,
    )
    .await?;
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .settings
            .create_account(&principal_view(&principal), req, &meta)
            .await?,
    ))
}

pub async fn update_account(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<AccountUpdateRequest>,
) -> Result<Json<AdminAccountItem>, ApiError> {
    require_write(
        &state,
        &principal,
        &headers,
        "account.update",
        "admin_user",
        Some(id.to_string()),
    )
    .await?;
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .settings
            .update_account(&principal_view(&principal), id, req, &meta)
            .await?,
    ))
}

pub async fn disable_account(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<DisableAccountRequest>,
) -> Result<Json<AdminAccountItem>, ApiError> {
    require_write(
        &state,
        &principal,
        &headers,
        "account.disable",
        "admin_user",
        Some(id.to_string()),
    )
    .await?;
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .settings
            .disable_account(&principal_view(&principal), id, req, &meta)
            .await?,
    ))
}

pub async fn enable_account(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<AdminAccountItem>, ApiError> {
    require_write(
        &state,
        &principal,
        &headers,
        "account.enable",
        "admin_user",
        Some(id.to_string()),
    )
    .await?;
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .settings
            .enable_account(&principal_view(&principal), id, &meta)
            .await?,
    ))
}

pub async fn reset_password(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<ResetPasswordRequest>,
) -> Result<Json<ResetPasswordResponse>, ApiError> {
    require_write(
        &state,
        &principal,
        &headers,
        "account.reset_password",
        "admin_user",
        Some(id.to_string()),
    )
    .await?;
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .settings
            .reset_password(&principal_view(&principal), id, req, &meta)
            .await?,
    ))
}

pub async fn unlock_account(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<UnlockAccountRequest>,
) -> Result<Json<AdminAccountItem>, ApiError> {
    require_write(
        &state,
        &principal,
        &headers,
        "account.unlock",
        "admin_user",
        Some(id.to_string()),
    )
    .await?;
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .settings
            .unlock_account(&principal_view(&principal), id, req, &meta)
            .await?,
    ))
}

pub async fn delete_account(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_write(
        &state,
        &principal,
        &headers,
        "account.delete",
        "admin_user",
        Some(id.to_string()),
    )
    .await?;
    let meta = request_meta(&headers);
    state
        .settings
        .reject_delete_account(&principal_view(&principal), id, &meta)
        .await?;
    Ok(Json(serde_json::json!({ "id": id, "deleted": false })))
}

pub async fn list_roles(
    State(state): State<AppState>,
    _principal: Principal,
) -> Result<Json<RoleListResponse>, ApiError> {
    Ok(Json(state.settings.list_roles().await?))
}

pub async fn get_role(
    State(state): State<AppState>,
    _principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<RoleDetail>, ApiError> {
    Ok(Json(state.settings.get_role(id).await?))
}

pub async fn create_role(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Json(req): Json<RoleCreateRequest>,
) -> Result<Json<RoleDetail>, ApiError> {
    require_write(&state, &principal, &headers, "role.create", "role", None).await?;
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .settings
            .create_role(&principal_view(&principal), req, &meta)
            .await?,
    ))
}

pub async fn update_role(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<RoleUpdateRequest>,
) -> Result<Json<RoleDetail>, ApiError> {
    require_write(
        &state,
        &principal,
        &headers,
        "role.update",
        "role",
        Some(id.to_string()),
    )
    .await?;
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .settings
            .update_role(&principal_view(&principal), id, req, &meta)
            .await?,
    ))
}

pub async fn delete_role(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_write(
        &state,
        &principal,
        &headers,
        "role.delete",
        "role",
        Some(id.to_string()),
    )
    .await?;
    let meta = request_meta(&headers);
    state
        .settings
        .delete_role(&principal_view(&principal), id, &meta)
        .await?;
    Ok(Json(serde_json::json!({ "id": id, "deleted": true })))
}

pub async fn save_role_permissions(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<RolePermissionsRequest>,
) -> Result<Json<RoleDetail>, ApiError> {
    require_write(
        &state,
        &principal,
        &headers,
        "role.permissions_update",
        "role",
        Some(id.to_string()),
    )
    .await?;
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .settings
            .save_role_permissions(&principal_view(&principal), id, req, &meta)
            .await?,
    ))
}

pub async fn permission_tree(
    State(state): State<AppState>,
    _principal: Principal,
) -> Result<Json<PermissionTreeResponse>, ApiError> {
    Ok(Json(state.settings.permission_tree().await?))
}

pub async fn list_logs(
    State(state): State<AppState>,
    _principal: Principal,
    Query(query): Query<OperationLogQuery>,
) -> Result<Json<OperationLogListResponse>, ApiError> {
    Ok(Json(state.settings.list_logs(query).await?))
}

pub async fn get_log(
    State(state): State<AppState>,
    _principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<OperationLogDetail>, ApiError> {
    Ok(Json(state.settings.get_log(id).await?))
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
