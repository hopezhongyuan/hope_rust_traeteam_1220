use axum::extract::State;
use axum::Json;
use shop_domain::asset::{
    DeleteReferenceResponse, ReferenceDeleteRequest, ReferenceRegisterRequest,
    RegisterReferenceResponse,
};

use crate::auth::Principal;
use crate::error::ApiError;
use crate::state::AppState;

pub const PERM_ASSET_INTERNAL: &str = "asset:internal";

pub async fn register_reference(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<ReferenceRegisterRequest>,
) -> Result<Json<RegisterReferenceResponse>, ApiError> {
    principal.require(PERM_ASSET_INTERNAL)?;
    Ok(Json(state.assets.register_reference(req).await?))
}

pub async fn unregister_reference(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<ReferenceDeleteRequest>,
) -> Result<Json<DeleteReferenceResponse>, ApiError> {
    principal.require(PERM_ASSET_INTERNAL)?;
    Ok(Json(state.assets.unregister_reference(req).await?))
}
