//! 10 营销内部契约接口（x-service-token，03 订单调用）：quote / paid / refund。

use axum::extract::State;
use axum::Json;
use shop_domain::marketing::*;

use crate::auth::ServiceAuth;
use crate::error::ApiError;
use crate::state::AppState;

pub async fn quote(
    State(state): State<AppState>,
    _auth: ServiceAuth,
    Json(req): Json<InternalQuoteRequest>,
) -> Result<Json<InternalQuoteResponse>, ApiError> {
    Ok(Json(state.marketing.internal_quote(req).await?))
}

pub async fn paid(
    State(state): State<AppState>,
    _auth: ServiceAuth,
    Json(req): Json<InternalPaidRequest>,
) -> Result<Json<InternalPaidResponse>, ApiError> {
    Ok(Json(state.marketing.internal_paid(req).await?))
}

pub async fn refund(
    State(state): State<AppState>,
    _auth: ServiceAuth,
    Json(req): Json<InternalRefundRequest>,
) -> Result<Json<InternalRefundResponse>, ApiError> {
    Ok(Json(state.marketing.internal_refund(req).await?))
}
