//! 06 装修模块内部契约（x-service-token，不接受后台/C 端令牌）。

use axum::extract::{Path, State};
use axum::Json;

use crate::auth::ServiceAuth;
use crate::error::ApiError;
use crate::state::AppState;
use shop_domain::decoration::{InternalPageResponse, InternalTermsStatusResponse};

pub async fn get_published_page(
    State(state): State<AppState>,
    _auth: ServiceAuth,
    Path(id): Path<String>,
) -> Result<Json<InternalPageResponse>, ApiError> {
    Ok(Json(state.decoration.internal_published_page(&id).await?))
}

pub async fn get_terms_status(
    State(state): State<AppState>,
    _auth: ServiceAuth,
    Path(user_id): Path<i64>,
) -> Result<Json<InternalTermsStatusResponse>, ApiError> {
    Ok(Json(state.decoration.internal_terms_status(user_id).await?))
}
