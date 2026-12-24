use axum::extract::State;
use axum::Json;
use shop_domain::asset::{
    DeleteReferenceResponse, ReferenceDeleteRequest, ReferenceRegisterRequest,
    RegisterReferenceResponse,
};

use crate::auth::ServiceAuth;
use crate::error::ApiError;
use crate::state::AppState;

pub async fn register_reference(
    State(state): State<AppState>,
    _auth: ServiceAuth,
    Json(req): Json<ReferenceRegisterRequest>,
) -> Result<Json<RegisterReferenceResponse>, ApiError> {
    Ok(Json(state.assets.register_reference(req).await?))
}

pub async fn unregister_reference(
    State(state): State<AppState>,
    _auth: ServiceAuth,
    Json(req): Json<ReferenceDeleteRequest>,
) -> Result<Json<DeleteReferenceResponse>, ApiError> {
    Ok(Json(state.assets.unregister_reference(req).await?))
}
