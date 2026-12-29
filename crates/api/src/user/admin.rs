use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use shop_domain::user::*;

use crate::auth::{request_meta, Principal};
use crate::error::ApiError;
use crate::image_urls::{gray_subject, map_json};
use crate::state::AppState;
use shop_infra::image_url::ImageUrlPolicy;

fn map_disable_user_rejection(rejection: JsonRejection) -> ApiError {
    let text = rejection.body_text();
    match rejection {
        JsonRejection::JsonDataError(_) if text.contains("reason") => ApiError(
            shop_domain::product::AppError::validation("reason", "禁用原因必填且须为字符串"),
        ),
        JsonRejection::JsonDataError(_) if text.contains("note") => ApiError(
            shop_domain::product::AppError::validation("note", "补充说明格式错误，须为字符串"),
        ),
        _ => ApiError(shop_domain::product::AppError::bad_request(
            "VALIDATION_ERROR",
            "请求体需为合法 JSON 对象且包含必填字段 reason",
        )),
    }
}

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

fn parse_tag_ids_param(raw_query: &str) -> Vec<i64> {
    let mut out = Vec::new();
    for pair in raw_query.split('&') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        if key != "tag_ids" && key != "tag_ids[]" {
            continue;
        }
        for part in value.split(',') {
            if let Ok(id) = part.trim().parse::<i64>() {
                if id > 0 && !out.contains(&id) {
                    out.push(id);
                }
            }
        }
    }
    out
}

pub async fn list_users(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    axum::extract::RawQuery(raw_query): axum::extract::RawQuery,
    Query(mut query): Query<AdminUserListQuery>,
) -> Result<Json<AdminUserListResponse>, ApiError> {
    query.tag_ids = raw_query
        .as_deref()
        .map(parse_tag_ids_param)
        .unwrap_or_default();
    let actor = actor_from_principal(&principal);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.users.admin_list_users(&actor, query).await?,
        ImageUrlPolicy::map_admin_user_list,
    ))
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
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .users
            .admin_get_user(&actor, id, query.include_phone, &meta)
            .await?,
        ImageUrlPolicy::map_admin_user_detail,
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
    payload: Result<Json<AdminUserDisableRequest>, JsonRejection>,
) -> Result<Json<AdminUserDetail>, ApiError> {
    let Json(req) = payload.map_err(map_disable_user_rejection)?;
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .users
            .admin_disable_user(&actor, id, req, &meta)
            .await?,
        ImageUrlPolicy::map_admin_user_detail,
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
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.users.admin_enable_user(&actor, id, &meta).await?,
        ImageUrlPolicy::map_admin_user_detail,
    ))
}
