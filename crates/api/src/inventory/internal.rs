use axum::extract::rejection::JsonRejection;
use axum::extract::State;
use axum::Json;
use shop_domain::inventory::*;
use shop_domain::product::AppError;

use crate::auth::ServiceAuth;
use crate::error::ApiError;
use crate::state::AppState;

/// 内部库存请求统一校验：缺字段/类型错误返回 400（而非框架默认 422），
/// 例如 release 缺少 sku_id 时明确提示幂等键必须含 sku_id（ORD-E-23）。
fn map_internal_rejection(rejection: JsonRejection) -> ApiError {
    let text = rejection.body_text();
    let field = if text.contains("sku_id") {
        Some("sku_id")
    } else if text.contains("biz_no") {
        Some("biz_no")
    } else if text.contains("qty") {
        Some("qty")
    } else if text.contains("product_id") {
        Some("product_id")
    } else {
        None
    };
    let message = if field == Some("sku_id") {
        "缺少 sku_id；库存内部接口幂等键必须含 sku_id".to_string()
    } else {
        format!("内部库存请求参数缺失或格式错误：{text}")
    };
    ApiError(match field {
        Some(name) => AppError::validation(name, message),
        None => AppError::bad_request("VALIDATION_ERROR", message),
    })
}

pub async fn lock(
    State(state): State<AppState>,
    _auth: ServiceAuth,
    payload: Result<Json<InternalStockRequest>, JsonRejection>,
) -> Result<Json<InternalStockResponse>, ApiError> {
    let Json(req) = payload.map_err(map_internal_rejection)?;
    Ok(Json(state.inventory.lock_stock(None, req).await?))
}

pub async fn deduct(
    State(state): State<AppState>,
    _auth: ServiceAuth,
    payload: Result<Json<InternalStockRequest>, JsonRejection>,
) -> Result<Json<InternalStockResponse>, ApiError> {
    let Json(req) = payload.map_err(map_internal_rejection)?;
    Ok(Json(state.inventory.deduct_stock(None, req).await?))
}

pub async fn release(
    State(state): State<AppState>,
    _auth: ServiceAuth,
    payload: Result<Json<InternalStockRequest>, JsonRejection>,
) -> Result<Json<InternalStockResponse>, ApiError> {
    let Json(req) = payload.map_err(map_internal_rejection)?;
    Ok(Json(state.inventory.release_stock(None, req).await?))
}

pub async fn initial_stock(
    State(state): State<AppState>,
    _auth: ServiceAuth,
    Json(req): Json<InitialStockRequest>,
) -> Result<Json<InitialStockResponse>, ApiError> {
    Ok(Json(state.inventory.initial_stock(None, req).await?))
}
