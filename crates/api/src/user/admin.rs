use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use shop_domain::user::*;

use crate::auth::{request_meta, Principal};
use crate::error::ApiError;
use crate::state::AppState;

fn actor_from_principal(principal: &Principal) -> AdminActor {
    AdminActor {
        operator_id: principal.operator_id,
        operator_name: principal.operator_name.clone(),
        role_name: principal.role_name.clone(),
        is_super: principal.is_super_admin(),
        can_read: principal.has_permission(USER_READ_PERMISSION),
        can_write: principal.has_permission(USER_WRITE_PERMISSION),
        can_phone_read: principal.has_permission(USER_PHONE_READ_PERMISSION),
    }
}

pub async fn list_users(
    State(state): State<AppState>,
    principal: Principal,
    Query(query): Query<AdminUserListQuery>,
) -> Result<Json<AdminUserListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    Ok(Json(state.users.admin_list_users(&actor, query).await?))
}

pub async fn get_user(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(query): Query<AdminUserDetailQuery>,
) -> Result<Json<AdminUserDetail>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .users
            .admin_get_user(&actor, id, query.include_phone, &meta)
            .await?,
    ))
}

pub async fn list_user_points(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
    Query(query): Query<LedgerQuery>,
) -> Result<Json<PointLedgerListResponse>, ApiError> {
    if !principal.has_permission(USER_READ_PERMISSION) {
        return Err(ApiError(shop_domain::product::AppError::forbidden()));
    }
    Ok(Json(state.users.mp_point_ledger(id, query).await?))
}

pub async fn list_user_balances(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
    Query(query): Query<LedgerQuery>,
) -> Result<Json<BalanceLedgerListResponse>, ApiError> {
    if !principal.has_permission(USER_READ_PERMISSION) {
        return Err(ApiError(shop_domain::product::AppError::forbidden()));
    }
    Ok(Json(state.users.mp_balance_ledger(id, query).await?))
}

pub async fn disable_user(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<AdminUserDisableRequest>,
) -> Result<Json<AdminUserDetail>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .users
            .admin_disable_user(&actor, id, req, &meta)
            .await?,
    ))
}

pub async fn enable_user(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<AdminUserDetail>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state.users.admin_enable_user(&actor, id, &meta).await?,
    ))
}
