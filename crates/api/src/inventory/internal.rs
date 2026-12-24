use axum::extract::State;
use axum::Json;
use shop_domain::inventory::*;

use crate::auth::Principal;
use crate::error::ApiError;
use crate::state::AppState;

pub async fn lock(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<InternalStockRequest>,
) -> Result<Json<InternalStockResponse>, ApiError> {
    principal.require(PERM_INVENTORY_INTERNAL)?;
    Ok(Json(
        state
            .inventory
            .lock_stock(Some(principal.operator_id), req)
            .await?,
    ))
}

pub async fn deduct(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<InternalStockRequest>,
) -> Result<Json<InternalStockResponse>, ApiError> {
    principal.require(PERM_INVENTORY_INTERNAL)?;
    Ok(Json(
        state
            .inventory
            .deduct_stock(Some(principal.operator_id), req)
            .await?,
    ))
}

pub async fn release(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<InternalStockRequest>,
) -> Result<Json<InternalStockResponse>, ApiError> {
    principal.require(PERM_INVENTORY_INTERNAL)?;
    Ok(Json(
        state
            .inventory
            .release_stock(Some(principal.operator_id), req)
            .await?,
    ))
}

pub async fn initial_stock(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<InitialStockRequest>,
) -> Result<Json<InitialStockResponse>, ApiError> {
    principal.require(PERM_INVENTORY_INTERNAL)?;
    Ok(Json(
        state
            .inventory
            .initial_stock(Some(principal.operator_id), req)
            .await?,
    ))
}
