use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::Json;
use serde::Deserialize;
use shop_domain::distribution::*;

use crate::auth::{request_meta, MpUser};
use crate::error::ApiError;
use crate::image_urls::{map_json, mp_gray_subject};
use crate::state::AppState;
use shop_infra::image_url::ImageUrlPolicy;

#[derive(Debug, Default, Deserialize)]
pub struct ShareQuery {
    #[serde(default)]
    pub product_id: Option<i64>,
}

pub async fn bind(
    State(state): State<AppState>,
    user: MpUser,
    Json(req): Json<BindRequest>,
) -> Result<Json<BindResponse>, ApiError> {
    Ok(Json(state.distribution.mp_bind(user.user_id, req).await?))
}

pub async fn center(
    State(state): State<AppState>,
    user: MpUser,
) -> Result<Json<MpCenterResponse>, ApiError> {
    Ok(Json(state.distribution.mp_center(user.user_id).await?))
}

pub async fn team(
    State(state): State<AppState>,
    user: MpUser,
    headers: HeaderMap,
) -> Result<Json<MpTeamResponse>, ApiError> {
    let subject = mp_gray_subject(&state, &headers, Some(user.user_id)).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state.distribution.mp_team(user.user_id).await?,
        ImageUrlPolicy::map_mp_team,
    ))
}

pub async fn commissions(
    State(state): State<AppState>,
    user: MpUser,
    Query(query): Query<MpCommissionQuery>,
) -> Result<Json<MpCommissionListResponse>, ApiError> {
    Ok(Json(
        state
            .distribution
            .mp_commissions(user.user_id, query)
            .await?,
    ))
}

pub async fn list_withdrawals(
    State(state): State<AppState>,
    user: MpUser,
    Query(query): Query<MpWithdrawQuery>,
) -> Result<Json<MpWithdrawListResponse>, ApiError> {
    Ok(Json(
        state
            .distribution
            .mp_list_withdrawals(user.user_id, query)
            .await?,
    ))
}

pub async fn apply_withdraw(
    State(state): State<AppState>,
    user: MpUser,
    headers: HeaderMap,
    Json(req): Json<MpWithdrawRequest>,
) -> Result<Json<MpWithdrawItem>, ApiError> {
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .distribution
            .mp_apply_withdraw(user.user_id, &meta, req)
            .await?,
    ))
}

pub async fn share(
    State(state): State<AppState>,
    user: MpUser,
    Query(query): Query<ShareQuery>,
) -> Result<Json<MpShareResponse>, ApiError> {
    let product_id = query.product_id.ok_or_else(|| {
        ApiError(shop_domain::product::AppError::validation(
            "product_id",
            "缺少商品 ID",
        ))
    })?;
    Ok(Json(
        state
            .distribution
            .mp_share(user.user_id, product_id)
            .await?,
    ))
}
