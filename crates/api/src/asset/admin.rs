use axum::extract::{Path, Query, State};
use axum::{
    http::HeaderMap,
    response::{IntoResponse, Response},
    Json,
};
use serde::Serialize;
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

#[derive(Debug, Serialize)]
struct CompactPickerItem<'a> {
    id: i64,
    name: &'a str,
    url: &'a str,
    ext: &'a str,
    bytes: i64,
    width: i32,
    height: i32,
    status: &'a str,
    selected: bool,
    selectable: bool,
    unselectable_reason: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    thumbnail_url: Option<&'a str>,
}

impl<'a> CompactPickerItem<'a> {
    fn from_item(item: &'a PickerItem) -> Self {
        Self {
            id: item.asset.id,
            name: &item.asset.name,
            url: &item.asset.url,
            ext: &item.asset.ext,
            bytes: item.asset.bytes,
            width: item.asset.width,
            height: item.asset.height,
            status: &item.asset.status,
            selected: item.selected,
            selectable: item.selectable,
            unselectable_reason: item.unselectable_reason.as_deref(),
            thumbnail_url: item.asset.thumbnail_url.as_deref(),
        }
    }
}

#[derive(Debug, Serialize)]
struct CompactPickerResponse<'a> {
    mode: &'a str,
    limit: u32,
    selected_count: u32,
    limit_reached: bool,
    items: Vec<CompactPickerItem<'a>>,
    selected: &'a [PickerSelected],
    total: i64,
    page: u32,
    size: u32,
    has_more: bool,
}

impl<'a> CompactPickerResponse<'a> {
    fn from_response(resp: &'a PickerResponse) -> Self {
        Self {
            mode: &resp.mode,
            limit: resp.limit,
            selected_count: resp.selected_count,
            limit_reached: resp.limit_reached,
            items: resp
                .items
                .iter()
                .map(CompactPickerItem::from_item)
                .collect(),
            selected: &resp.selected,
            total: resp.total,
            page: resp.page,
            size: resp.size,
            has_more: resp.has_more,
        }
    }
}

pub async fn picker(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Query(query): Query<PickerQuery>,
) -> Result<Response, ApiError> {
    principal.require(PERM_ASSET_READ)?;
    let compact = query.compact.unwrap_or(false);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    let Json(resp) = map_json(
        &state.image_urls,
        subject.as_deref(),
        state.assets.picker(query).await?,
        ImageUrlPolicy::map_picker,
    );
    if !compact {
        return Ok(Json(resp).into_response());
    }
    Ok(Json(CompactPickerResponse::from_response(&resp)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};
    use serde_json::Value;

    fn sample_response(thumb: bool) -> PickerResponse {
        let ts = Utc.with_ymd_and_hms(2026, 12, 30, 2, 0, 0).unwrap();
        let thumb_url = thumb
            .then(|| "https://cdn.example.com/a.jpg?x-oss-process=image/resize,w_480".to_string());
        PickerResponse {
            mode: "multiple".to_string(),
            limit: 9,
            selected_count: 1,
            limit_reached: true,
            items: vec![
                PickerItem {
                    asset: AssetItem {
                        id: 11,
                        name: "主图.jpg".to_string(),
                        group_id: Some(3),
                        group_name: Some("分组".to_string()),
                        object_key: "assets/2026/12/a.jpg".to_string(),
                        url: "https://cdn.example.com/a.jpg".to_string(),
                        thumbnail_url: thumb_url.clone(),
                        mime: "image/jpeg".to_string(),
                        ext: "jpg".to_string(),
                        bytes: 123_456,
                        width: 1200,
                        height: 800,
                        ref_count: 2,
                        uploaded_by: 7,
                        status: "active".to_string(),
                        size_warning: None,
                        created_at: ts,
                        updated_at: ts,
                        deleted_at: None,
                        deleted_by: None,
                    },
                    selected: true,
                    selectable: true,
                    unselectable_reason: None,
                },
                PickerItem {
                    asset: AssetItem {
                        id: 12,
                        name: "副图.png".to_string(),
                        group_id: None,
                        group_name: None,
                        object_key: "assets/2026/12/b.png".to_string(),
                        url: "https://cdn.example.com/b.png".to_string(),
                        thumbnail_url: None,
                        mime: "image/png".to_string(),
                        ext: "png".to_string(),
                        bytes: 88_888,
                        width: 500,
                        height: 500,
                        ref_count: 0,
                        uploaded_by: 7,
                        status: "active".to_string(),
                        size_warning: Some("最短边建议 ≥600px".to_string()),
                        created_at: ts,
                        updated_at: ts,
                        deleted_at: None,
                        deleted_by: None,
                    },
                    selected: false,
                    selectable: false,
                    unselectable_reason: Some("已达上限".to_string()),
                },
            ],
            selected: vec![PickerSelected {
                asset_id: 11,
                url: "https://cdn.example.com/a.jpg".to_string(),
                thumbnail_url: thumb_url,
                name: "主图.jpg".to_string(),
                ext: "jpg".to_string(),
                width: 1200,
                height: 800,
            }],
            total: 20,
            page: 1,
            size: 2,
            has_more: true,
        }
    }

    fn key_names(v: &Value) -> Vec<String> {
        let mut keys: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        keys
    }

    #[test]
    fn compact_off_keys_are_11_6_10_and_selected_unchanged() {
        let resp = sample_response(false);
        let default_bytes = serde_json::to_vec(&resp).unwrap();
        let compact_bytes =
            serde_json::to_vec(&CompactPickerResponse::from_response(&resp)).unwrap();
        let d: Value = serde_json::from_slice(&default_bytes).unwrap();
        let c: Value = serde_json::from_slice(&compact_bytes).unwrap();

        let top_expected: std::collections::BTreeSet<String> = [
            "mode",
            "limit",
            "selected_count",
            "limit_reached",
            "items",
            "selected",
            "total",
            "page",
            "size",
            "has_more",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        let keys_c: std::collections::BTreeSet<String> =
            c.as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys_c, top_expected);

        let item_keys_expected: std::collections::BTreeSet<String> = [
            "id",
            "name",
            "url",
            "ext",
            "bytes",
            "width",
            "height",
            "status",
            "selected",
            "selectable",
            "unselectable_reason",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        for item in c["items"].as_array().unwrap() {
            assert_eq!(key_names(item).len(), 11);
            let got: std::collections::BTreeSet<String> =
                item.as_object().unwrap().keys().cloned().collect();
            assert_eq!(got, item_keys_expected);
            assert!(item.get("thumbnail_url").is_none());
        }
        assert_eq!(c["items"][0]["unselectable_reason"], Value::Null);
        assert_eq!(c["items"][1]["unselectable_reason"], "已达上限");

        // 与默认逐项字段值一致（url 原样、id 顺序一致），selected 与默认完全一致（6 键）
        for (ci, di) in c["items"]
            .as_array()
            .unwrap()
            .iter()
            .zip(d["items"].as_array().unwrap())
        {
            for k in &item_keys_expected {
                assert_eq!(&ci[k.as_str()], &di[k.as_str()]);
            }
        }
        assert_eq!(c["selected"], d["selected"]);
        assert_eq!(c["selected"][0].as_object().unwrap().len(), 6);
        assert!(compact_bytes.len() < default_bytes.len());

        // 默认序列化键集合保持 22 / 6（无 thumbnail_url）不变
        assert_eq!(d["items"][0].as_object().unwrap().len(), 22);
        assert_eq!(d["selected"][0].as_object().unwrap().len(), 6);
    }

    #[test]
    fn compact_thumb_on_item_12_selected_7() {
        let mut resp = sample_response(true);
        resp.items[1].asset.thumbnail_url =
            Some("https://cdn.example.com/b.png?x-oss-process=image/resize,w_480".to_string());
        let compact_bytes =
            serde_json::to_vec(&CompactPickerResponse::from_response(&resp)).unwrap();
        let c: Value = serde_json::from_slice(&compact_bytes).unwrap();
        for item in c["items"].as_array().unwrap() {
            assert_eq!(item.as_object().unwrap().len(), 12);
            assert!(item["thumbnail_url"]
                .as_str()
                .unwrap()
                .contains("x-oss-process="));
        }
        assert_eq!(c["selected"][0].as_object().unwrap().len(), 7);
        assert!(c["selected"][0].get("thumbnail_url").is_some());
    }

    #[test]
    fn default_picker_response_serialization_matches_golden_bytes() {
        let resp = sample_response(false);
        let bytes = String::from_utf8(serde_json::to_vec(&resp).unwrap()).unwrap();
        let expected = concat!(
            "{\"mode\":\"multiple\",\"limit\":9,\"selected_count\":1,\"limit_reached\":true,",
            "\"items\":[{\"id\":11,\"name\":\"主图.jpg\",\"group_id\":3,\"group_name\":\"分组\",",
            "\"object_key\":\"assets/2026/12/a.jpg\",\"url\":\"https://cdn.example.com/a.jpg\",",
            "\"mime\":\"image/jpeg\",\"ext\":\"jpg\",\"bytes\":123456,\"width\":1200,\"height\":800,",
            "\"ref_count\":2,\"uploaded_by\":7,\"status\":\"active\",\"size_warning\":null,",
            "\"created_at\":\"2026-12-30T10:00:00+08:00\",\"updated_at\":\"2026-12-30T10:00:00+08:00\",",
            "\"deleted_at\":null,\"deleted_by\":null,\"selected\":true,\"selectable\":true,",
            "\"unselectable_reason\":null},{\"id\":12,\"name\":\"副图.png\",\"group_id\":null,",
            "\"group_name\":null,\"object_key\":\"assets/2026/12/b.png\",\"url\":\"https://cdn.example.com/b.png\",",
            "\"mime\":\"image/png\",\"ext\":\"png\",\"bytes\":88888,\"width\":500,\"height\":500,",
            "\"ref_count\":0,\"uploaded_by\":7,\"status\":\"active\",\"size_warning\":\"最短边建议 ≥600px\",",
            "\"created_at\":\"2026-12-30T10:00:00+08:00\",\"updated_at\":\"2026-12-30T10:00:00+08:00\",",
            "\"deleted_at\":null,\"deleted_by\":null,\"selected\":false,\"selectable\":false,",
            "\"unselectable_reason\":\"已达上限\"}],",
            "\"selected\":[{\"asset_id\":11,\"url\":\"https://cdn.example.com/a.jpg\",\"name\":\"主图.jpg\",",
            "\"ext\":\"jpg\",\"width\":1200,\"height\":800}],\"total\":20,\"page\":1,\"size\":2,\"has_more\":true}"
        );
        assert_eq!(bytes, expected);
    }
}
