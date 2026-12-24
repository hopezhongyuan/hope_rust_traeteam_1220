use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::Json;
use shop_domain::product::{AppError, ErrorKind};
use shop_domain::user::*;

use crate::auth::{bearer_token, request_meta, MpUser};
use crate::error::ApiError;
use crate::state::AppState;

pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<MpLoginRequest>,
) -> Result<Json<MpLoginResponse>, ApiError> {
    let meta = request_meta(&headers);
    Ok(Json(state.users.mp_login(req, &meta).await?))
}

pub async fn refresh(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<MpRefreshResponse>, ApiError> {
    let token = bearer_token(&headers).ok_or_else(|| {
        ApiError(AppError::new(
            ErrorKind::Unauthorized,
            "UNAUTHORIZED",
            "未登录或缺少会话令牌",
        ))
    })?;
    let meta = request_meta(&headers);
    Ok(Json(state.users.mp_refresh(&token, &meta).await?))
}

pub async fn logout(
    State(state): State<AppState>,
    user: MpUser,
) -> Result<Json<LogoutResponse>, ApiError> {
    let _ = user.user_no;
    Ok(Json(state.users.mp_logout(user.session_id).await?))
}

pub async fn me(
    State(state): State<AppState>,
    user: MpUser,
) -> Result<Json<MpUserProfile>, ApiError> {
    Ok(Json(state.users.mp_profile(user.user_id).await?))
}

pub async fn update_profile(
    State(state): State<AppState>,
    user: MpUser,
    Json(req): Json<MpProfileUpdateRequest>,
) -> Result<Json<MpUserProfile>, ApiError> {
    Ok(Json(
        state.users.mp_update_profile(user.user_id, req).await?,
    ))
}

pub async fn avatar_ticket(
    State(state): State<AppState>,
    user: MpUser,
    Json(req): Json<AvatarTicketRequest>,
) -> Result<Json<AvatarTicketResponse>, ApiError> {
    Ok(Json(state.users.mp_avatar_ticket(user.user_id, req).await?))
}

pub async fn point_ledger(
    State(state): State<AppState>,
    user: MpUser,
    Query(query): Query<LedgerQuery>,
) -> Result<Json<PointLedgerListResponse>, ApiError> {
    Ok(Json(
        state.users.mp_point_ledger(user.user_id, query).await?,
    ))
}

pub async fn balance_ledger(
    State(state): State<AppState>,
    user: MpUser,
    Query(query): Query<LedgerQuery>,
) -> Result<Json<BalanceLedgerListResponse>, ApiError> {
    Ok(Json(
        state.users.mp_balance_ledger(user.user_id, query).await?,
    ))
}
