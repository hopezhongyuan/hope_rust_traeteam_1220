//! 06 装修模块小程序取数与条款同意接口。

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use shop_domain::decoration::*;

use crate::auth::{bearer_token, request_meta, MpUser};
use crate::error::ApiError;
use crate::image_urls::{map_json, mp_gray_subject};
use crate::state::AppState;
use shop_infra::image_url::ImageUrlPolicy;

pub async fn get_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<MpPageResponse>, ApiError> {
    let subject = mp_gray_subject(&state, &headers, None).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state.decoration.mp_get_page(&id).await?,
        ImageUrlPolicy::map_mp_page,
    ))
}

pub async fn get_nav(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<MpNavResponse>, ApiError> {
    let subject = mp_gray_subject(&state, &headers, None).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state.decoration.mp_get_nav().await?,
        ImageUrlPolicy::map_mp_nav,
    ))
}

pub async fn get_theme(State(state): State<AppState>) -> Result<Json<MpThemeResponse>, ApiError> {
    Ok(Json(state.decoration.mp_get_theme().await?))
}

pub async fn get_shop(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<MpShopResponse>, ApiError> {
    let subject = mp_gray_subject(&state, &headers, None).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state.decoration.mp_get_shop().await?,
        ImageUrlPolicy::map_mp_shop,
    ))
}

pub async fn get_terms_current(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(_query): Query<TermsCurrentQuery>,
) -> Result<Json<TermsCurrentResponse>, ApiError> {
    let user_id = match bearer_token(&headers) {
        Some(token) => Some(state.users.authenticate_session(&token).await?.user_id),
        None => None,
    };
    Ok(Json(state.decoration.mp_get_terms_current(user_id).await?))
}

pub async fn submit_consent(
    State(state): State<AppState>,
    user: MpUser,
    headers: HeaderMap,
    Json(req): Json<ConsentRequest>,
) -> Result<Json<ConsentResponse>, ApiError> {
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .decoration
            .mp_consent(user.user_id, &meta, req)
            .await?,
    ))
}
