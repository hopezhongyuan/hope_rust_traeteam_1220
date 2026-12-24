use axum::extract::{Path, State};
use axum::Json;
use shop_domain::user::*;

use crate::auth::ServiceAuth;
use crate::error::ApiError;
use crate::state::AppState;

pub async fn point_change(
    State(state): State<AppState>,
    _auth: ServiceAuth,
    Path(user_id): Path<i64>,
    Json(req): Json<InternalPointChangeRequest>,
) -> Result<Json<InternalPointChangeResponse>, ApiError> {
    Ok(Json(state.users.internal_point_change(user_id, req).await?))
}

pub async fn balance_credit(
    State(state): State<AppState>,
    _auth: ServiceAuth,
    Path(user_id): Path<i64>,
    Json(req): Json<InternalBalanceChangeRequest>,
) -> Result<Json<InternalBalanceChangeResponse>, ApiError> {
    Ok(Json(
        state.users.internal_balance_credit(user_id, req).await?,
    ))
}

pub async fn balance_reversal(
    State(state): State<AppState>,
    _auth: ServiceAuth,
    Path(user_id): Path<i64>,
    Json(req): Json<InternalBalanceChangeRequest>,
) -> Result<Json<InternalBalanceChangeResponse>, ApiError> {
    Ok(Json(
        state.users.internal_balance_reversal(user_id, req).await?,
    ))
}
