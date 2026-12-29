use axum::extract::{Path, Query, State};
use axum::{http::HeaderMap, Json};
use shop_domain::product::*;
use shop_infra::image_url::ImageUrlPolicy;

use crate::error::ApiError;
use crate::image_urls::{gray_subject, map_json};
use crate::state::AppState;

pub async fn list_categories(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<MpCategoryTreeResponse>, ApiError> {
    let subject = gray_subject(&headers, None, None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.service.list_categories_mp().await?,
        ImageUrlPolicy::map_categories_mp,
    ))
}

pub async fn list_products(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<MpProductQuery>,
) -> Result<Json<MpProductListResponse>, ApiError> {
    let subject = gray_subject(&headers, None, None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.service.list_products_mp(query).await?,
        ImageUrlPolicy::map_mp_product_list,
    ))
}

pub async fn get_product(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<MpProductDetail>, ApiError> {
    let subject = gray_subject(&headers, None, None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.service.get_product_mp_detail(id).await?,
        ImageUrlPolicy::map_mp_product_detail,
    ))
}
