//! 06 装修模块小程序取数与条款同意接口。

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use shop_domain::decoration::*;

use crate::auth::{bearer_token, request_meta, MpUser};
use crate::error::ApiError;
use crate::state::AppState;

pub async fn get_page(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<MpPageResponse>, ApiError> {
    Ok(Json(state.decoration.mp_get_page(&id).await?))
}

pub async fn get_nav(State(state): State<AppState>) -> Result<Json<MpNavResponse>, ApiError> {
    Ok(Json(state.decoration.mp_get_nav().await?))
}

pub async fn get_theme(State(state): State<AppState>) -> Result<Json<MpThemeResponse>, ApiError> {
    Ok(Json(state.decoration.mp_get_theme().await?))
}

pub async fn get_shop(State(state): State<AppState>) -> Result<Json<MpShopResponse>, ApiError> {
    Ok(Json(state.decoration.mp_get_shop().await?))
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
