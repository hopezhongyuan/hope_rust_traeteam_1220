use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use serde_json::{json, Value};
use shop_domain::order::*;
use shop_infra::image_url::ImageUrlPolicy;

use crate::auth::MpUser;
use crate::error::ApiError;
use crate::image_urls::{canonicalize_url_list, map_json, mp_gray_subject};
use crate::state::AppState;

// ---------------- 地址簿 ----------------

pub async fn list_addresses(
    State(state): State<AppState>,
    user: MpUser,
) -> Result<Json<AddressListResponse>, ApiError> {
    Ok(Json(state.order.mp_list_addresses(user.user_id).await?))
}

pub async fn create_address(
    State(state): State<AppState>,
    user: MpUser,
    Json(req): Json<AddressCreateRequest>,
) -> Result<Json<AddressView>, ApiError> {
    Ok(Json(
        state.order.mp_create_address(user.user_id, req).await?,
    ))
}

pub async fn update_address(
    State(state): State<AppState>,
    user: MpUser,
    Path(id): Path<i64>,
    Json(req): Json<AddressUpdateRequest>,
) -> Result<Json<AddressView>, ApiError> {
    Ok(Json(
        state.order.mp_update_address(user.user_id, id, req).await?,
    ))
}

pub async fn delete_address(
    State(state): State<AppState>,
    user: MpUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    state.order.mp_delete_address(user.user_id, id).await?;
    Ok(Json(json!({ "deleted": true, "id": id })))
}

pub async fn set_default_address(
    State(state): State<AppState>,
    user: MpUser,
    Path(id): Path<i64>,
) -> Result<Json<AddressView>, ApiError> {
    Ok(Json(
        state.order.mp_set_default_address(user.user_id, id).await?,
    ))
}

// ---------------- 下单与订单 ----------------

pub async fn create_order(
    State(state): State<AppState>,
    user: MpUser,
    headers: HeaderMap,
    Json(req): Json<OrderCreateRequest>,
) -> Result<Json<OrderDetail>, ApiError> {
    let subject = mp_gray_subject(&state, &headers, Some(user.user_id)).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state.order.mp_create_order(user.user_id, req).await?,
        ImageUrlPolicy::map_order_detail,
    ))
}

pub async fn list_orders(
    State(state): State<AppState>,
    user: MpUser,
    headers: HeaderMap,
    Query(query): Query<OrderQuery>,
) -> Result<Json<OrderListResponse>, ApiError> {
    let subject = mp_gray_subject(&state, &headers, Some(user.user_id)).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state.order.mp_list_orders(user.user_id, query).await?,
        ImageUrlPolicy::map_order_list,
    ))
}

pub async fn get_order(
    State(state): State<AppState>,
    user: MpUser,
    headers: HeaderMap,
    Path(reference): Path<String>,
) -> Result<Json<OrderDetail>, ApiError> {
    let subject = mp_gray_subject(&state, &headers, Some(user.user_id)).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state.order.mp_get_order(user.user_id, &reference).await?,
        ImageUrlPolicy::map_order_detail,
    ))
}

pub async fn cancel_order(
    State(state): State<AppState>,
    user: MpUser,
    headers: HeaderMap,
    Path(reference): Path<String>,
) -> Result<Json<OrderDetail>, ApiError> {
    let subject = mp_gray_subject(&state, &headers, Some(user.user_id)).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state
            .order
            .mp_cancel_order(user.user_id, &reference)
            .await?,
        ImageUrlPolicy::map_order_detail,
    ))
}

pub async fn confirm_receipt(
    State(state): State<AppState>,
    user: MpUser,
    headers: HeaderMap,
    Path(reference): Path<String>,
) -> Result<Json<OrderDetail>, ApiError> {
    let subject = mp_gray_subject(&state, &headers, Some(user.user_id)).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state
            .order
            .mp_confirm_receipt(user.user_id, &reference)
            .await?,
        ImageUrlPolicy::map_order_detail,
    ))
}

pub async fn pay_order(
    State(state): State<AppState>,
    user: MpUser,
    Path(reference): Path<String>,
) -> Result<Json<PrepayResponse>, ApiError> {
    Ok(Json(state.order.mp_prepay(user.user_id, &reference).await?))
}

/// 主动查询微信支付状态并幂等改单：POST /mp/orders/{order_id}/query-payment（登录用户，仅本人订单）。
pub async fn query_payment(
    State(state): State<AppState>,
    user: MpUser,
    Path(order_id): Path<String>,
) -> axum::response::Response {
    use axum::http::{header, HeaderValue, StatusCode};
    use axum::response::IntoResponse;

    match state.order.mp_query_payment(user.user_id, &order_id).await {
        Ok(resp) => Json(resp).into_response(),
        Err(err) if err.code == "PAYMENT_QUERY_TIMEOUT" => (
            StatusCode::GATEWAY_TIMEOUT,
            Json(json!({
                "code": err.code,
                "result": "timeout",
                "message": err.message,
                "paid": false,
            })),
        )
            .into_response(),
        Err(err) if err.code == "PAYMENT_AMOUNT_MISMATCH" => (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "code": err.code,
                "result": "amount_mismatch",
                "message": err.message,
                "paid": false,
            })),
        )
            .into_response(),
        Err(err) if err.code == "PAYMENT_QUERY_RATE_LIMITED" => {
            let mut response = ApiError(err).into_response();
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
            response
        }
        Err(err) if err.kind == shop_domain::product::ErrorKind::Internal => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({
                "code": err.code,
                "message": "支付状态查询暂时不可用，请稍后重试",
                "paid": false,
            })),
        )
            .into_response(),
        Err(err) => ApiError(err).into_response(),
    }
}

// ---------------- 售后 ----------------

pub async fn create_after_sale(
    State(state): State<AppState>,
    user: MpUser,
    headers: HeaderMap,
    Path(reference): Path<String>,
    Json(mut req): Json<AfterSaleCreateRequest>,
) -> Result<Json<AfterSaleDetail>, ApiError> {
    canonicalize_url_list(&state.image_urls, &mut req.evidence_urls);
    let subject = mp_gray_subject(&state, &headers, Some(user.user_id)).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state
            .order
            .mp_apply_after_sale(user.user_id, &reference, req)
            .await?,
        ImageUrlPolicy::map_after_sale_detail,
    ))
}

pub async fn list_after_sales(
    State(state): State<AppState>,
    user: MpUser,
    Query(query): Query<AfterSaleQuery>,
) -> Result<Json<AfterSaleListResponse>, ApiError> {
    Ok(Json(
        state.order.mp_list_after_sales(user.user_id, query).await?,
    ))
}

pub async fn get_after_sale(
    State(state): State<AppState>,
    user: MpUser,
    headers: HeaderMap,
    Path(reference): Path<String>,
) -> Result<Json<AfterSaleDetail>, ApiError> {
    let subject = mp_gray_subject(&state, &headers, Some(user.user_id)).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state
            .order
            .mp_get_after_sale(user.user_id, &reference)
            .await?,
        ImageUrlPolicy::map_after_sale_detail,
    ))
}

pub async fn cancel_after_sale(
    State(state): State<AppState>,
    user: MpUser,
    headers: HeaderMap,
    Path(reference): Path<String>,
) -> Result<Json<AfterSaleDetail>, ApiError> {
    let subject = mp_gray_subject(&state, &headers, Some(user.user_id)).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state
            .order
            .mp_cancel_after_sale(user.user_id, &reference)
            .await?,
        ImageUrlPolicy::map_after_sale_detail,
    ))
}
