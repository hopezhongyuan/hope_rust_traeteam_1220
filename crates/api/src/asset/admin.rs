use axum::extract::{Path, Query, State};
use axum::{http::HeaderMap, Json};
use shop_domain::asset::*;
use shop_infra::image_url::ImageUrlPolicy;

use crate::auth::Principal;
use crate::error::ApiError;
use crate::image_urls::{gray_subject, map_json};
use crate::state::AppState;

pub const PERM_ASSET_READ: &str = "asset:read";
pub const PERM_ASSET_UPLOAD: &str = "asset:upload";
pub const PERM_ASSET_MANAGE: &str = "asset:manage";

async fn ensure_permission(
    state: &AppState,
    principal: &Principal,
    permission: &str,
    action: &str,
    target_type: &'static str,
    target_id: i64,
) -> Result<(), ApiError> {
    if let Err(err) = principal.require(permission) {
        state
            .assets
            .record_denied(
                principal.operator_id,
                action,
                target_type,
                target_id,
                permission,
            )
            .await;
        return Err(err);
    }
    Ok(())
}

pub async fn list_groups(
    State(state): State<AppState>,
    principal: Principal,
) -> Result<Json<AssetGroupListResponse>, ApiError> {
    principal.require(PERM_ASSET_READ)?;
    Ok(Json(state.assets.list_groups().await?))
}

pub async fn create_group(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<AssetGroupCreateRequest>,
) -> Result<Json<AssetGroupItem>, ApiError> {
    ensure_permission(
        &state,
        &principal,
        PERM_ASSET_MANAGE,
        "asset_group.create",
        "asset_group",
        0,
    )
    .await?;
    Ok(Json(
        state
            .assets
            .create_group(principal.operator_id, req)
            .await?,
    ))
}

pub async fn update_group(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
    Json(req): Json<AssetGroupUpdateRequest>,
) -> Result<Json<AssetGroupItem>, ApiError> {
    ensure_permission(
        &state,
        &principal,
        PERM_ASSET_MANAGE,
        "asset_group.update",
        "asset_group",
        id,
    )
    .await?;
    Ok(Json(
        state
            .assets
            .update_group(principal.operator_id, id, req)
            .await?,
    ))
}

pub async fn delete_group(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    ensure_permission(
        &state,
        &principal,
        PERM_ASSET_MANAGE,
        "asset_group.delete",
        "asset_group",
        id,
    )
    .await?;
    state.assets.delete_group(principal.operator_id, id).await?;
    Ok(Json(serde_json::json!({
        "id": id,
        "deleted": true,
        "group_deleted": true
    })))
}

pub async fn list_assets(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Query(query): Query<AssetListQuery>,
) -> Result<Json<AssetListResponse>, ApiError> {
    principal.require(PERM_ASSET_READ)?;
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.assets.list_assets(query).await?,
        ImageUrlPolicy::map_asset_list,
    ))
}

pub async fn upload_ticket(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<UploadTicketRequest>,
) -> Result<Json<UploadTicket>, ApiError> {
    ensure_permission(
        &state,
        &principal,
        PERM_ASSET_UPLOAD,
        "asset.upload",
        "asset",
        0,
    )
    .await?;
    Ok(Json(
        state
            .assets
            .upload_ticket(principal.operator_id, req)
            .await?,
    ))
}

pub async fn upload_tickets(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<BatchUploadTicketRequest>,
) -> Result<Json<BatchUploadTicketResponse>, ApiError> {
    ensure_permission(
        &state,
        &principal,
        PERM_ASSET_UPLOAD,
        "asset.upload",
        "asset",
        0,
    )
    .await?;
    Ok(Json(
        state
            .assets
            .upload_tickets(principal.operator_id, req)
            .await?,
    ))
}

pub async fn complete_upload(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Json(req): Json<UploadCompleteRequest>,
) -> Result<Json<AssetDetail>, ApiError> {
    ensure_permission(
        &state,
        &principal,
        PERM_ASSET_UPLOAD,
        "asset.upload",
        "asset",
        0,
    )
    .await?;
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .assets
            .complete_upload(principal.operator_id, req)
            .await?,
        ImageUrlPolicy::map_asset_detail,
    ))
}

pub async fn get_asset(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<AssetDetail>, ApiError> {
    principal.require(PERM_ASSET_READ)?;
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .assets
            .get_asset(id, principal.is_super_admin())
            .await?,
        ImageUrlPolicy::map_asset_detail,
    ))
}

pub async fn update_asset(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<AssetUpdateRequest>,
) -> Result<Json<AssetDetail>, ApiError> {
    ensure_permission(
        &state,
        &principal,
        PERM_ASSET_MANAGE,
        "asset.update",
        "asset",
        id,
    )
    .await?;
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .assets
            .update_asset(principal.operator_id, id, req)
            .await?,
        ImageUrlPolicy::map_asset_detail,
    ))
}

pub async fn move_assets(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<AssetMoveRequest>,
) -> Result<Json<AssetMoveResponse>, ApiError> {
    ensure_permission(
        &state,
        &principal,
        PERM_ASSET_MANAGE,
        "asset.move",
        "asset",
        0,
    )
    .await?;
    Ok(Json(
        state.assets.move_assets(principal.operator_id, req).await?,
    ))
}

pub async fn delete_asset(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<AssetDeleteResponse>, ApiError> {
    ensure_permission(
        &state,
        &principal,
        PERM_ASSET_MANAGE,
        "asset.delete",
        "asset",
        id,
    )
    .await?;
    Ok(Json(
        state.assets.delete_asset(principal.operator_id, id).await?,
    ))
}

pub async fn batch_delete_assets(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<BatchDeleteRequest>,
) -> Result<Json<BatchDeleteResponse>, ApiError> {
    ensure_permission(
        &state,
        &principal,
        PERM_ASSET_MANAGE,
        "asset.delete",
        "asset",
        0,
    )
    .await?;
    Ok(Json(
        state
            .assets
            .batch_delete_assets(principal.operator_id, req)
            .await?,
    ))
}

pub async fn restore_asset(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    ensure_permission(
        &state,
        &principal,
        PERM_ASSET_MANAGE,
        "asset.restore",
        "asset",
        id,
    )
    .await?;
    state.assets.restore_asset(id).await?;
    Ok(Json(serde_json::json!({ "id": id, "restored": true })))
}

pub async fn purge_asset(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if !principal.is_super_admin() {
        state
            .assets
            .record_denied(
                principal.operator_id,
                "asset.purge",
                "asset",
                id,
                SUPER_ADMIN_PERMISSION,
            )
            .await;
        return Err(ApiError(shop_domain::product::AppError::new(
            shop_domain::product::ErrorKind::Forbidden,
            "SUPER_ADMIN_REQUIRED",
            "仅超级管理员可清理软删素材",
        )));
    }
    state.assets.purge_asset(principal.operator_id, id).await?;
    Ok(Json(serde_json::json!({
        "id": id,
        "purged": true
    })))
}

pub async fn picker(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Query(query): Query<PickerQuery>,
) -> Result<Json<PickerResponse>, ApiError> {
    principal.require(PERM_ASSET_READ)?;
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.assets.picker(query).await?,
        ImageUrlPolicy::map_picker,
    ))
}
