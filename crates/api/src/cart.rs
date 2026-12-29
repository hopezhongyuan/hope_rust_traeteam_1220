//! 11 购物车 API：`/mp/cart` 系列接口（全部要求小程序登录态，归属登录 user_id）。

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use serde_json::Value;
use shop_domain::cart::*;
use shop_domain::product::AppError;
use shop_infra::image_url::ImageUrlPolicy;

use crate::auth::MpUser;
use crate::error::ApiError;
use crate::image_urls::{map_json, mp_gray_subject};
use crate::state::AppState;

pub async fn get_cart(
    State(state): State<AppState>,
    user: MpUser,
    headers: HeaderMap,
    Query(query): Query<CartListQuery>,
) -> Result<Json<CartResponse>, ApiError> {
    let subject = mp_gray_subject(&state, &headers, Some(user.user_id)).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state.cart.list(user.user_id, query).await?,
        ImageUrlPolicy::map_cart_response,
    ))
}

pub async fn add_item(
    State(state): State<AppState>,
    user: MpUser,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Json<CartItemMutationResponse>, ApiError> {
    let cmd = parse_cart_add(&body)?;
    let subject = mp_gray_subject(&state, &headers, Some(user.user_id)).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state.cart.add_item(user.user_id, cmd).await?,
        ImageUrlPolicy::map_cart_item_mutation,
    ))
}

pub async fn update_item(
    State(state): State<AppState>,
    user: MpUser,
    headers: HeaderMap,
    Path(sku_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<CartItemMutationResponse>, ApiError> {
    if sku_id <= 0 {
        return Err(ApiError(AppError::validation(
            "sku_id",
            "sku_id 需为正整数",
        )));
    }
    let cmd = parse_cart_update(&body)?;
    let subject = mp_gray_subject(&state, &headers, Some(user.user_id)).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state.cart.update_item(user.user_id, sku_id, cmd).await?,
        ImageUrlPolicy::map_cart_item_mutation,
    ))
}

pub async fn set_item_selected(
    State(state): State<AppState>,
    user: MpUser,
    Path(sku_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<CartSelectResponse>, ApiError> {
    if sku_id <= 0 {
        return Err(ApiError(AppError::validation(
            "sku_id",
            "sku_id 需为正整数",
        )));
    }
    let selected = parse_selected_flag(&body)?;
    Ok(Json(
        state
            .cart
            .set_item_selected(user.user_id, sku_id, selected)
            .await?,
    ))
}

pub async fn remove_items(
    State(state): State<AppState>,
    user: MpUser,
    Json(body): Json<Value>,
) -> Result<Json<CartRemoveResponse>, ApiError> {
    let cmd = parse_cart_remove(&body)?;
    Ok(Json(state.cart.remove_items(user.user_id, cmd).await?))
}

pub async fn clear_invalid(
    State(state): State<AppState>,
    user: MpUser,
) -> Result<Json<CartRemoveResponse>, ApiError> {
    Ok(Json(state.cart.clear_invalid(user.user_id).await?))
}

pub async fn select_items(
    State(state): State<AppState>,
    user: MpUser,
    Json(body): Json<Value>,
) -> Result<Json<CartSelectResponse>, ApiError> {
    let cmd = parse_cart_select(&body)?;
    Ok(Json(
        state.cart.select_items(user.user_id, cmd, false).await?,
    ))
}

pub async fn select_all(
    State(state): State<AppState>,
    user: MpUser,
    Json(body): Json<Value>,
) -> Result<Json<CartSelectResponse>, ApiError> {
    let selected = parse_selected_flag(&body)?;
    let cmd = CartSelectCommand {
        selected,
        sku_ids: None,
    };
    Ok(Json(
        state.cart.select_items(user.user_id, cmd, false).await?,
    ))
}

pub async fn merge(
    State(state): State<AppState>,
    user: MpUser,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Json<CartMergeResponse>, ApiError> {
    let cmd = parse_cart_merge(&body)?;
    let subject = mp_gray_subject(&state, &headers, Some(user.user_id)).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state.cart.merge(user.user_id, cmd).await?,
        ImageUrlPolicy::map_cart_merge,
    ))
}
