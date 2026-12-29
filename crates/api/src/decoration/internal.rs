//! 06 装修模块内部契约（x-service-token，不接受后台/C 端令牌）。

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::Json;
use shop_infra::image_url::ImageUrlPolicy;

use crate::auth::ServiceAuth;
use crate::error::ApiError;
use crate::image_urls::{gray_subject, map_json};
use crate::state::AppState;
use shop_domain::decoration::{InternalPageResponse, InternalTermsStatusResponse};

pub async fn get_published_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    _auth: ServiceAuth,
    Path(id): Path<String>,
) -> Result<Json<InternalPageResponse>, ApiError> {
    let subject = gray_subject(&headers, None, None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.decoration.internal_published_page(&id).await?,
        ImageUrlPolicy::map_internal_page,
    ))
}

pub async fn get_terms_status(
    State(state): State<AppState>,
    _auth: ServiceAuth,
    Path(user_id): Path<i64>,
) -> Result<Json<InternalTermsStatusResponse>, ApiError> {
    Ok(Json(state.decoration.internal_terms_status(user_id).await?))
}
