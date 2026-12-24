use axum::extract::{Path, Query, State};
use axum::Json;
use shop_domain::inventory::*;

use crate::auth::Principal;
use crate::error::ApiError;
use crate::state::AppState;

pub async fn list_balances(
    State(state): State<AppState>,
    principal: Principal,
    Query(query): Query<InventoryBalanceQuery>,
) -> Result<Json<InventoryBalanceListResponse>, ApiError> {
    principal.require(PERM_INVENTORY_READ)?;
    Ok(Json(state.inventory.list_balances(query).await?))
}

pub async fn list_ledger(
    State(state): State<AppState>,
    principal: Principal,
    Query(query): Query<InventoryLedgerQuery>,
) -> Result<Json<InventoryLedgerListResponse>, ApiError> {
    principal.require(PERM_INVENTORY_READ)?;
    Ok(Json(state.inventory.list_ledger(query).await?))
}

pub async fn list_stock_in(
    State(state): State<AppState>,
    principal: Principal,
    Query(query): Query<StockInQuery>,
) -> Result<Json<StockInOrderListResponse>, ApiError> {
    principal.require(PERM_INVENTORY_READ)?;
    Ok(Json(state.inventory.list_stock_in(query).await?))
}

pub async fn create_stock_in(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<StockInCreateRequest>,
) -> Result<Json<StockInOrderDetail>, ApiError> {
    principal.require(PERM_INVENTORY_IN)?;
    Ok(Json(
        state
            .inventory
            .create_stock_in(principal.operator_id, req)
            .await?,
    ))
}

pub async fn get_stock_in(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<StockInOrderDetail>, ApiError> {
    principal.require(PERM_INVENTORY_READ)?;
    Ok(Json(state.inventory.get_stock_in(id).await?))
}

pub async fn update_stock_in(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
    Json(req): Json<StockInUpdateRequest>,
) -> Result<Json<StockInOrderDetail>, ApiError> {
    principal.require(PERM_INVENTORY_IN)?;
    Ok(Json(
        state
            .inventory
            .update_stock_in(principal.operator_id, id, req)
            .await?,
    ))
}

pub async fn delete_stock_in(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    principal.require(PERM_INVENTORY_IN)?;
    state
        .inventory
        .delete_stock_in(principal.operator_id, id)
        .await?;
    Ok(Json(serde_json::json!({ "id": id, "deleted": true })))
}

pub async fn submit_stock_in(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<StockInOrderDetail>, ApiError> {
    principal.require(PERM_INVENTORY_IN)?;
    Ok(Json(
        state
            .inventory
            .submit_stock_in(principal.operator_id, id)
            .await?,
    ))
}

pub async fn list_stock_out(
    State(state): State<AppState>,
    principal: Principal,
    Query(query): Query<StockOutQuery>,
) -> Result<Json<StockOutOrderListResponse>, ApiError> {
    principal.require(PERM_INVENTORY_READ)?;
    Ok(Json(state.inventory.list_stock_out(query).await?))
}

pub async fn create_stock_out(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<StockOutCreateRequest>,
) -> Result<Json<StockOutOrderDetail>, ApiError> {
    principal.require(PERM_INVENTORY_OUT)?;
    Ok(Json(
        state
            .inventory
            .create_stock_out(principal.operator_id, req)
            .await?,
    ))
}

pub async fn get_stock_out(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<StockOutOrderDetail>, ApiError> {
    principal.require(PERM_INVENTORY_READ)?;
    Ok(Json(state.inventory.get_stock_out(id).await?))
}

pub async fn update_stock_out(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
    Json(req): Json<StockOutUpdateRequest>,
) -> Result<Json<StockOutOrderDetail>, ApiError> {
    principal.require(PERM_INVENTORY_OUT)?;
    Ok(Json(
        state
            .inventory
            .update_stock_out(principal.operator_id, id, req)
            .await?,
    ))
}

pub async fn delete_stock_out(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    principal.require(PERM_INVENTORY_OUT)?;
    state
        .inventory
        .delete_stock_out(principal.operator_id, id)
        .await?;
    Ok(Json(serde_json::json!({ "id": id, "deleted": true })))
}

pub async fn submit_stock_out(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<StockOutOrderDetail>, ApiError> {
    principal.require(PERM_INVENTORY_OUT)?;
    Ok(Json(
        state
            .inventory
            .submit_stock_out(principal.operator_id, id)
            .await?,
    ))
}

pub async fn list_stocktake(
    State(state): State<AppState>,
    principal: Principal,
    Query(query): Query<StocktakeQuery>,
) -> Result<Json<StocktakeOrderListResponse>, ApiError> {
    principal.require(PERM_INVENTORY_READ)?;
    Ok(Json(state.inventory.list_stocktake(query).await?))
}

pub async fn create_stocktake(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<StocktakeCreateRequest>,
) -> Result<Json<StocktakeOrderDetail>, ApiError> {
    principal.require(PERM_INVENTORY_STOCKTAKE)?;
    Ok(Json(
        state
            .inventory
            .create_stocktake(principal.operator_id, req)
            .await?,
    ))
}

pub async fn get_stocktake(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<StocktakeOrderDetail>, ApiError> {
    principal.require(PERM_INVENTORY_READ)?;
    Ok(Json(state.inventory.get_stocktake(id).await?))
}

pub async fn update_stocktake(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
    Json(req): Json<StocktakeUpdateRequest>,
) -> Result<Json<StocktakeOrderDetail>, ApiError> {
    principal.require(PERM_INVENTORY_STOCKTAKE)?;
    Ok(Json(
        state
            .inventory
            .update_stocktake(principal.operator_id, id, req)
            .await?,
    ))
}

pub async fn recalculate_stocktake(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<StocktakeOrderDetail>, ApiError> {
    principal.require(PERM_INVENTORY_STOCKTAKE)?;
    Ok(Json(
        state
            .inventory
            .recalculate_stocktake(principal.operator_id, id)
            .await?,
    ))
}

pub async fn submit_stocktake(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
    body: Option<Json<StocktakeSubmitRequest>>,
) -> Result<Json<StocktakeOrderDetail>, ApiError> {
    principal.require(PERM_INVENTORY_STOCKTAKE)?;
    let req = body.map(|Json(value)| value).unwrap_or_default();
    Ok(Json(
        state
            .inventory
            .submit_stocktake(principal.operator_id, id, req)
            .await?,
    ))
}

pub async fn delete_stocktake(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    principal.require(PERM_INVENTORY_STOCKTAKE)?;
    state
        .inventory
        .delete_stocktake(principal.operator_id, id)
        .await?;
    Ok(Json(serde_json::json!({ "id": id, "deleted": true })))
}
