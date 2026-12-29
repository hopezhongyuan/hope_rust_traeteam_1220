use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use shop_domain::order::*;

use crate::auth::{request_meta, Principal};
use crate::error::ApiError;
use crate::image_urls::{gray_subject, map_json};
use crate::state::AppState;
use shop_infra::image_url::ImageUrlPolicy;

fn actor_from_principal(principal: &Principal) -> AdminOrderActor {
    AdminOrderActor {
        operator_id: principal.operator_id,
        operator_name: principal.operator_name.clone(),
        role_name: principal.role_name.clone(),
        is_super: principal.is_super_admin(),
        can_read: principal.has_permission(PERM_ORDER_READ),
        can_ship: principal.has_permission(PERM_ORDER_SHIP),
        can_refund: principal.has_permission(PERM_ORDER_REFUND),
        can_aftersale: principal.has_permission(PERM_ORDER_AFTERSALE),
    }
}

// ---------------- 订单 ----------------

pub async fn list_orders(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Query(query): Query<AdminOrderQuery>,
) -> Result<Json<OrderListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.order.admin_list_orders(&actor, query).await?,
        ImageUrlPolicy::map_order_list,
    ))
}

pub async fn get_order(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(reference): Path<String>,
) -> Result<Json<OrderDetail>, ApiError> {
    let actor = actor_from_principal(&principal);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.order.admin_get_order(&actor, &reference).await?,
        ImageUrlPolicy::map_order_detail,
    ))
}

pub async fn ship_order(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(reference): Path<String>,
    Json(req): Json<ShipRequest>,
) -> Result<Json<OrderDetail>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .order
            .admin_ship_order(&actor, &meta, &reference, req)
            .await?,
        ImageUrlPolicy::map_order_detail,
    ))
}

pub async fn update_shipment(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(reference): Path<String>,
    Json(req): Json<UpdateShipmentRequest>,
) -> Result<Json<OrderDetail>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .order
            .admin_update_shipment(&actor, &meta, &reference, req)
            .await?,
        ImageUrlPolicy::map_order_detail,
    ))
}

pub async fn remark_order(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(reference): Path<String>,
    Json(req): Json<RemarkRequest>,
) -> Result<Json<OrderDetail>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .order
            .admin_remark_order(&actor, &meta, &reference, req)
            .await?,
        ImageUrlPolicy::map_order_detail,
    ))
}

pub async fn cancel_order(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(reference): Path<String>,
    Json(req): Json<AdminCancelRequest>,
) -> Result<Json<OrderDetail>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .order
            .admin_cancel_order(&actor, &meta, &reference, req)
            .await?,
        ImageUrlPolicy::map_order_detail,
    ))
}

// ---------------- 售后 ----------------

pub async fn list_after_sales(
    State(state): State<AppState>,
    principal: Principal,
    Query(query): Query<AfterSaleQuery>,
) -> Result<Json<AfterSaleListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    Ok(Json(
        state.order.admin_list_after_sales(&actor, query).await?,
    ))
}

pub async fn get_after_sale(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(reference): Path<String>,
) -> Result<Json<AfterSaleDetail>, ApiError> {
    let actor = actor_from_principal(&principal);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.order.admin_get_after_sale(&actor, &reference).await?,
        ImageUrlPolicy::map_after_sale_detail,
    ))
}

pub async fn approve_after_sale(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(reference): Path<String>,
) -> Result<Json<AfterSaleDetail>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .order
            .admin_approve_after_sale(&actor, &meta, &reference)
            .await?,
        ImageUrlPolicy::map_after_sale_detail,
    ))
}

pub async fn reject_after_sale(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(reference): Path<String>,
    Json(req): Json<RejectRequest>,
) -> Result<Json<AfterSaleDetail>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .order
            .admin_reject_after_sale(&actor, &meta, &reference, req)
            .await?,
        ImageUrlPolicy::map_after_sale_detail,
    ))
}

pub async fn confirm_return(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(reference): Path<String>,
) -> Result<Json<AfterSaleDetail>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .order
            .admin_confirm_return(&actor, &meta, &reference)
            .await?,
        ImageUrlPolicy::map_after_sale_detail,
    ))
}
