use axum::extract::{Path, Query, State};
use axum::Json;
use shop_domain::product::*;

use crate::auth::Principal;
use crate::error::ApiError;
use crate::state::AppState;

pub const PERM_PRODUCT_WRITE: &str = "product:write";
pub const PERM_PRODUCT_SCHEDULE: &str = "product:schedule";

pub async fn list_categories(
    State(state): State<AppState>,
    _principal: Principal,
) -> Result<Json<CategoryListResponse>, ApiError> {
    Ok(Json(state.service.list_categories_admin().await?))
}

pub async fn create_category(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<CategoryCreateRequest>,
) -> Result<Json<CategoryAdminItem>, ApiError> {
    principal.require(PERM_PRODUCT_WRITE)?;
    Ok(Json(
        state
            .service
            .create_category(principal.operator_id, req)
            .await?,
    ))
}

pub async fn update_category(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
    Json(req): Json<CategoryUpdateRequest>,
) -> Result<Json<CategoryAdminItem>, ApiError> {
    principal.require(PERM_PRODUCT_WRITE)?;
    Ok(Json(
        state
            .service
            .update_category(principal.operator_id, id, req)
            .await?,
    ))
}

pub async fn move_category(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
    Json(req): Json<CategoryMoveRequest>,
) -> Result<Json<CategoryListResponse>, ApiError> {
    principal.require(PERM_PRODUCT_WRITE)?;
    Ok(Json(
        state
            .service
            .move_category(principal.operator_id, id, &req.direction)
            .await?,
    ))
}

pub async fn delete_category(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    principal.require(PERM_PRODUCT_WRITE)?;
    state
        .service
        .delete_category(principal.operator_id, id)
        .await?;
    Ok(Json(serde_json::json!({ "id": id, "deleted": true })))
}

pub async fn generate_spu_code(
    State(state): State<AppState>,
    principal: Principal,
) -> Result<Json<GenerateSpuCodeResponse>, ApiError> {
    principal.require(PERM_PRODUCT_WRITE)?;
    Ok(Json(state.service.generate_spu_code().await?))
}

pub async fn list_products(
    State(state): State<AppState>,
    _principal: Principal,
    Query(query): Query<AdminProductQuery>,
) -> Result<Json<ProductAdminListResponse>, ApiError> {
    Ok(Json(state.service.list_products_admin(query).await?))
}

pub async fn create_product(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<ProductCreateRequest>,
) -> Result<Json<ProductAdminDetail>, ApiError> {
    principal.require(PERM_PRODUCT_WRITE)?;
    Ok(Json(
        state
            .service
            .create_product(principal.operator_id, req)
            .await?,
    ))
}

pub async fn get_product(
    State(state): State<AppState>,
    _principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<ProductAdminDetail>, ApiError> {
    Ok(Json(state.service.get_product_admin_detail(id).await?))
}

pub async fn update_product(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
    Json(req): Json<ProductUpdateRequest>,
) -> Result<Json<ProductAdminDetail>, ApiError> {
    principal.require(PERM_PRODUCT_WRITE)?;
    Ok(Json(
        state
            .service
            .update_product(principal.operator_id, id, req)
            .await?,
    ))
}

pub async fn publish_product(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<ProductAdminDetail>, ApiError> {
    principal.require(PERM_PRODUCT_WRITE)?;
    Ok(Json(
        state
            .service
            .publish_product(principal.operator_id, id)
            .await?,
    ))
}

pub async fn off_sale_product(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<ProductAdminDetail>, ApiError> {
    principal.require(PERM_PRODUCT_WRITE)?;
    Ok(Json(
        state
            .service
            .off_sale_product(principal.operator_id, id)
            .await?,
    ))
}

pub async fn delete_product(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    principal.require(PERM_PRODUCT_WRITE)?;
    state
        .service
        .delete_product(principal.operator_id, id)
        .await?;
    Ok(Json(serde_json::json!({ "id": id, "deleted": true })))
}

pub async fn generate_sku_codes(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<GenerateSkuCodesResponse>, ApiError> {
    principal.require(PERM_PRODUCT_WRITE)?;
    Ok(Json(
        state
            .service
            .generate_sku_codes(principal.operator_id, id)
            .await?,
    ))
}

pub async fn get_purchase_limit(
    State(state): State<AppState>,
    _principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<PurchaseLimitView>, ApiError> {
    Ok(Json(state.service.get_purchase_limit(id).await?))
}

pub async fn update_purchase_limit(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
    Json(req): Json<PurchaseLimitUpdateRequest>,
) -> Result<Json<PurchaseLimitView>, ApiError> {
    principal.require(PERM_PRODUCT_WRITE)?;
    Ok(Json(
        state
            .service
            .update_purchase_limit(principal.operator_id, id, req.purchase_limit)
            .await?,
    ))
}

pub async fn set_schedule(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
    Json(req): Json<ScheduleRequest>,
) -> Result<Json<ScheduleState>, ApiError> {
    principal.require(PERM_PRODUCT_SCHEDULE)?;
    Ok(Json(
        state
            .service
            .set_schedule(principal.operator_id, id, req)
            .await?,
    ))
}

pub async fn cancel_schedule(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<ScheduleState>, ApiError> {
    principal.require(PERM_PRODUCT_SCHEDULE)?;
    Ok(Json(
        state
            .service
            .cancel_schedule(principal.operator_id, id)
            .await?,
    ))
}

pub async fn batch_publish_products(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<BatchProductIdsRequest>,
) -> Result<Json<BatchOperationResponse>, ApiError> {
    principal.require(PERM_PRODUCT_WRITE)?;
    Ok(Json(
        state
            .service
            .batch_publish_products(principal.operator_id, &req.product_ids)
            .await?,
    ))
}

pub async fn batch_off_sale_products(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<BatchProductIdsRequest>,
) -> Result<Json<BatchOperationResponse>, ApiError> {
    principal.require(PERM_PRODUCT_WRITE)?;
    Ok(Json(
        state
            .service
            .batch_off_sale_products(principal.operator_id, &req.product_ids)
            .await?,
    ))
}

pub async fn batch_set_schedule(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<BatchScheduleRequest>,
) -> Result<Json<BatchOperationResponse>, ApiError> {
    principal.require(PERM_PRODUCT_SCHEDULE)?;
    Ok(Json(
        state
            .service
            .batch_set_schedule(principal.operator_id, req)
            .await?,
    ))
}

pub async fn batch_cancel_schedule(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<BatchProductIdsRequest>,
) -> Result<Json<BatchOperationResponse>, ApiError> {
    principal.require(PERM_PRODUCT_SCHEDULE)?;
    Ok(Json(
        state
            .service
            .batch_cancel_schedule(principal.operator_id, &req.product_ids)
            .await?,
    ))
}
