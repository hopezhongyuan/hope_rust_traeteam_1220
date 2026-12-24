use axum::extract::{Path, Query, State};
use axum::Json;
use shop_domain::product::*;

use crate::error::ApiError;
use crate::state::AppState;

pub async fn list_categories(
    State(state): State<AppState>,
) -> Result<Json<MpCategoryTreeResponse>, ApiError> {
    Ok(Json(state.service.list_categories_mp().await?))
}

pub async fn list_products(
    State(state): State<AppState>,
    Query(query): Query<MpProductQuery>,
) -> Result<Json<MpProductListResponse>, ApiError> {
    Ok(Json(state.service.list_products_mp(query).await?))
}

pub async fn get_product(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<MpProductDetail>, ApiError> {
    Ok(Json(state.service.get_product_mp_detail(id).await?))
}
