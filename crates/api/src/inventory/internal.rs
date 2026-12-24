use axum::extract::State;
use axum::Json;
use shop_domain::inventory::*;

use crate::auth::ServiceAuth;
use crate::error::ApiError;
use crate::state::AppState;

pub async fn lock(
    State(state): State<AppState>,
    _auth: ServiceAuth,
    Json(req): Json<InternalStockRequest>,
) -> Result<Json<InternalStockResponse>, ApiError> {
    Ok(Json(state.inventory.lock_stock(None, req).await?))
}

pub async fn deduct(
    State(state): State<AppState>,
    _auth: ServiceAuth,
    Json(req): Json<InternalStockRequest>,
) -> Result<Json<InternalStockResponse>, ApiError> {
    Ok(Json(state.inventory.deduct_stock(None, req).await?))
}

pub async fn release(
    State(state): State<AppState>,
    _auth: ServiceAuth,
    Json(req): Json<InternalStockRequest>,
) -> Result<Json<InternalStockResponse>, ApiError> {
    Ok(Json(state.inventory.release_stock(None, req).await?))
}

pub async fn initial_stock(
    State(state): State<AppState>,
    _auth: ServiceAuth,
    Json(req): Json<InitialStockRequest>,
) -> Result<Json<InitialStockResponse>, ApiError> {
    Ok(Json(state.inventory.initial_stock(None, req).await?))
}
