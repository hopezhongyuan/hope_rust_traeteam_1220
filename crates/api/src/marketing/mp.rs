//! 10 营销小程序 C 端接口（02 用户会话令牌 MpUser）。

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use shop_domain::marketing::*;
use shop_infra::image_url::ImageUrlPolicy;

use crate::auth::MpUser;
use crate::error::ApiError;
use crate::image_urls::{map_json, mp_gray_subject};
use crate::state::AppState;

// ---------------- 会员中心 ----------------

pub async fn member_center(
    State(state): State<AppState>,
    user: MpUser,
) -> Result<Json<MemberCenterResponse>, ApiError> {
    Ok(Json(state.marketing.mp_member_center(user.user_id).await?))
}

pub async fn growth_ledger(
    State(state): State<AppState>,
    user: MpUser,
    Query(query): Query<GrowthLedgerQuery>,
) -> Result<Json<GrowthLedgerListResponse>, ApiError> {
    Ok(Json(
        state
            .marketing
            .mp_growth_ledger(user.user_id, query)
            .await?,
    ))
}

// ---------------- 积分商城与兑换 ----------------

pub async fn list_exchange_goods(
    State(state): State<AppState>,
    _user: MpUser,
    Query(query): Query<ExchangeGoodsQuery>,
) -> Result<Json<ExchangeGoodsListResponse>, ApiError> {
    Ok(Json(state.marketing.mp_list_exchange_goods(query).await?))
}

pub async fn exchange(
    State(state): State<AppState>,
    user: MpUser,
    Json(req): Json<ExchangeRequest>,
) -> Result<Json<ExchangeResultResponse>, ApiError> {
    Ok(Json(state.marketing.mp_exchange(user.user_id, req).await?))
}

pub async fn list_exchanges(
    State(state): State<AppState>,
    user: MpUser,
    Query(query): Query<ExchangeOrderQuery>,
) -> Result<Json<ExchangeOrderListResponse>, ApiError> {
    Ok(Json(
        state
            .marketing
            .mp_list_exchanges(user.user_id, query)
            .await?,
    ))
}

pub async fn get_exchange(
    State(state): State<AppState>,
    user: MpUser,
    Path(exchange_no): Path<String>,
) -> Result<Json<ExchangeOrderItem>, ApiError> {
    Ok(Json(
        state
            .marketing
            .mp_get_exchange(user.user_id, &exchange_no)
            .await?,
    ))
}

pub async fn cancel_exchange(
    State(state): State<AppState>,
    user: MpUser,
    Path(exchange_no): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    state
        .marketing
        .mp_cancel_exchange(user.user_id, &exchange_no)
        .await?;
    Ok(Json(serde_json::json!({ "cancelled": true })))
}

// ---------------- 优惠券 ----------------

pub async fn coupon_center(
    State(state): State<AppState>,
    user: MpUser,
) -> Result<Json<CouponCenterResponse>, ApiError> {
    Ok(Json(state.marketing.mp_coupon_center(user.user_id).await?))
}

pub async fn claim_coupon(
    State(state): State<AppState>,
    user: MpUser,
    Path(template_id): Path<i64>,
) -> Result<Json<CouponClaimResponse>, ApiError> {
    Ok(Json(
        state
            .marketing
            .mp_claim_coupon(user.user_id, template_id)
            .await?,
    ))
}

pub async fn my_coupons(
    State(state): State<AppState>,
    user: MpUser,
    Query(query): Query<MyCouponQuery>,
) -> Result<Json<MyCouponListResponse>, ApiError> {
    Ok(Json(
        state.marketing.mp_my_coupons(user.user_id, query).await?,
    ))
}

// ---------------- 弹窗广告 ----------------

pub async fn get_popup_ad(
    State(state): State<AppState>,
    user: MpUser,
    headers: HeaderMap,
) -> Result<Json<PopupAdResponse>, ApiError> {
    let subject = mp_gray_subject(&state, &headers, Some(user.user_id)).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state.marketing.mp_get_popup_ad(user.user_id).await?,
        ImageUrlPolicy::map_popup_ad,
    ))
}

pub async fn close_popup_ad(
    State(state): State<AppState>,
    user: MpUser,
    Path(id): Path<i64>,
) -> Result<Json<ClosePopupAdResponse>, ApiError> {
    Ok(Json(
        state.marketing.mp_close_popup_ad(user.user_id, id).await?,
    ))
}

// ---------------- 社区 ----------------

pub async fn list_topics(
    State(state): State<AppState>,
    user: MpUser,
    headers: HeaderMap,
    Query(query): Query<CommunityTopicQuery>,
) -> Result<Json<CommunityTopicListResponse>, ApiError> {
    let subject = mp_gray_subject(&state, &headers, Some(user.user_id)).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state.marketing.mp_list_topics(user.user_id, query).await?,
        ImageUrlPolicy::map_community_topic_list,
    ))
}

pub async fn my_topics(
    State(state): State<AppState>,
    user: MpUser,
    headers: HeaderMap,
    Query(query): Query<CommunityTopicQuery>,
) -> Result<Json<CommunityTopicListResponse>, ApiError> {
    let subject = mp_gray_subject(&state, &headers, Some(user.user_id)).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state
            .marketing
            .mp_list_my_topics(user.user_id, query)
            .await?,
        ImageUrlPolicy::map_community_topic_list,
    ))
}

pub async fn get_topic(
    State(state): State<AppState>,
    user: MpUser,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<CommunityTopicDetail>, ApiError> {
    let subject = mp_gray_subject(&state, &headers, Some(user.user_id)).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state.marketing.mp_get_topic(user.user_id, id).await?,
        ImageUrlPolicy::map_community_topic_detail,
    ))
}

pub async fn create_topic(
    State(state): State<AppState>,
    user: MpUser,
    headers: HeaderMap,
    Json(req): Json<CreateTopicRequest>,
) -> Result<Json<CommunityTopicItem>, ApiError> {
    let subject = mp_gray_subject(&state, &headers, Some(user.user_id)).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state.marketing.mp_create_topic(user.user_id, req).await?,
        ImageUrlPolicy::map_community_topic_item,
    ))
}

pub async fn resubmit_topic(
    State(state): State<AppState>,
    user: MpUser,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<ResubmitTopicRequest>,
) -> Result<Json<CommunityTopicItem>, ApiError> {
    let subject = mp_gray_subject(&state, &headers, Some(user.user_id)).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state
            .marketing
            .mp_resubmit_topic(user.user_id, id, req)
            .await?,
        ImageUrlPolicy::map_community_topic_item,
    ))
}

pub async fn create_comment(
    State(state): State<AppState>,
    user: MpUser,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<CreateCommentRequest>,
) -> Result<Json<CommunityCommentResponse>, ApiError> {
    let comment = state
        .marketing
        .mp_create_comment(user.user_id, id, req)
        .await?;
    let subject = mp_gray_subject(&state, &headers, Some(user.user_id)).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        CommunityCommentResponse { comment },
        ImageUrlPolicy::map_community_comment_response,
    ))
}
