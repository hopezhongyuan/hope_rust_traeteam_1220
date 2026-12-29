//! 12 用户标签后台 HTTP 接口：CRUD、规则重算、合并、成员、手动/批量打标与移除。

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, Uri};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;

use shop_domain::product::AppError;
use shop_domain::tag::{
    TagActor, TagBatchAssignResponse, TagCreateRequest, TagDetail, TagListQuery, TagListResponse,
    TagMemberListResponse, TagMemberQuery, TagMergeQuery, TagMergeRequest, TagMergeResponse,
    TagUpdateRequest, UserTagAssignRequest, UserTagBatchAssignRequest, UserTagMutationResponse,
    UserTagRevokeRequest,
};

use crate::auth::{request_meta, Principal};
use crate::error::ApiError;
use crate::image_urls::{gray_subject, map_json};
use crate::state::AppState;
use shop_infra::image_url::ImageUrlPolicy;

pub fn admin_router() -> Router<AppState> {
    Router::new()
        .route("/admin/tags", get(list_tags).post(create_tag))
        .route(
            "/admin/tags/{id}",
            get(get_tag).patch(update_tag).delete(delete_tag),
        )
        .route("/admin/tags/{id}/members", get(list_members))
        .route("/admin/tags/{id}/members/{user_id}", delete(remove_member))
        .route("/admin/tags/{id}/merge-preview", get(merge_preview))
        .route("/admin/tags/{id}/merge", post(merge_tags))
        .route("/admin/tags/{id}/recalculate", post(recalculate_tag))
        .route("/admin/users/tags/batch", post(batch_assign_tags))
        .route(
            "/admin/users/{id}/tags",
            post(assign_user_tags).delete(revoke_user_tags),
        )
}

fn actor_of(principal: &Principal) -> TagActor {
    TagActor {
        operator_id: principal.operator_id,
        operator_name: principal.operator_name.clone(),
        role_name: principal.role_name.clone(),
        is_super: principal.is_super_admin(),
        permissions: principal.permissions.clone(),
    }
}

async fn list_tags(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Query(query): Query<TagListQuery>,
) -> Result<Json<TagListResponse>, ApiError> {
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .tags
            .admin_list_tags(&actor_of(&principal), query, &meta)
            .await?,
    ))
}

async fn create_tag(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Json(req): Json<TagCreateRequest>,
) -> Result<Json<TagDetail>, ApiError> {
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .tags
            .admin_create_tag(&actor_of(&principal), req, &meta)
            .await?,
    ))
}

async fn get_tag(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<TagDetail>, ApiError> {
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .tags
            .admin_get_tag(&actor_of(&principal), id, &meta)
            .await?,
    ))
}

async fn update_tag(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<TagUpdateRequest>,
) -> Result<Json<TagDetail>, ApiError> {
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .tags
            .admin_update_tag(&actor_of(&principal), id, req, &meta)
            .await?,
    ))
}

async fn delete_tag(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<TagDetail>, ApiError> {
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .tags
            .admin_delete_tag(&actor_of(&principal), id, &meta)
            .await?,
    ))
}

async fn recalculate_tag(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<TagDetail>, ApiError> {
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .tags
            .admin_recalculate_tag(&actor_of(&principal), id, &meta)
            .await?,
    ))
}

async fn list_members(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(query): Query<TagMemberQuery>,
) -> Result<Json<TagMemberListResponse>, ApiError> {
    let meta = request_meta(&headers);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .tags
            .admin_list_members(&actor_of(&principal), id, query, &meta)
            .await?,
        ImageUrlPolicy::map_tag_member_list,
    ))
}

async fn merge_preview(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(query): Query<TagMergeQuery>,
) -> Result<Json<TagMergeResponse>, ApiError> {
    let meta = request_meta(&headers);
    let target_id = query
        .resolved_target_id()
        .ok_or_else(|| ApiError(AppError::validation("target_tag_id", "合并目标标签必填")))?;
    Ok(Json(
        state
            .tags
            .admin_merge_preview(&actor_of(&principal), id, target_id, &meta)
            .await?,
    ))
}

async fn merge_tags(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<TagMergeRequest>,
) -> Result<Json<TagMergeResponse>, ApiError> {
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .tags
            .admin_merge_tags(&actor_of(&principal), id, req, &meta)
            .await?,
    ))
}

async fn assign_user_tags(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<UserTagAssignRequest>,
) -> Result<Json<UserTagMutationResponse>, ApiError> {
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .tags
            .admin_assign_user_tags(&actor_of(&principal), id, req, &meta)
            .await?,
    ))
}

async fn batch_assign_tags(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Json(req): Json<UserTagBatchAssignRequest>,
) -> Result<Json<TagBatchAssignResponse>, ApiError> {
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .tags
            .admin_batch_assign_tags(&actor_of(&principal), req, &meta)
            .await?,
    ))
}

#[derive(Default, Deserialize)]
struct ReasonQueryBody {
    #[serde(default)]
    pub reason: Option<String>,
}

fn reason_and_tag_ids_from_uri(uri: &Uri) -> (Vec<i64>, Option<String>) {
    let pairs: Vec<(String, String)> = Query::<Vec<(String, String)>>::try_from_uri(uri)
        .ok()
        .map(|Query(v)| v)
        .unwrap_or_default();
    let mut tag_ids = Vec::new();
    let mut reason = None;
    for (k, v) in pairs {
        match k.as_str() {
            "tag_id" => {
                if let Ok(id) = v.trim().parse::<i64>() {
                    if !tag_ids.contains(&id) {
                        tag_ids.push(id);
                    }
                }
            }
            "tag_ids" | "tag_ids[]" => {
                for part in v.split(',') {
                    if let Ok(id) = part.trim().parse::<i64>() {
                        if !tag_ids.contains(&id) {
                            tag_ids.push(id);
                        }
                    }
                }
            }
            "reason" if reason.is_none() => {
                reason = Some(v);
            }
            _ => {}
        }
    }
    (tag_ids, reason)
}

async fn revoke_user_tags(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    uri: Uri,
    Path(id): Path<i64>,
    payload: Result<Json<UserTagRevokeRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<UserTagMutationResponse>, ApiError> {
    let meta = request_meta(&headers);
    let (q_tag_ids, q_reason) = reason_and_tag_ids_from_uri(&uri);
    let (tag_ids, reason) = match payload {
        Ok(Json(body)) => {
            let mut ids = body.resolved_tag_ids();
            if ids.is_empty() {
                ids = q_tag_ids;
            }
            let reason = body.reason.or(q_reason);
            if ids.is_empty() {
                return Err(ApiError(AppError::validation(
                    "tag_ids",
                    "请指定要移除的标签",
                )));
            }
            (ids, reason)
        }
        Err(rejection) => {
            // 无 Content-Type 或空 body 视为走查询参数；显式非法 JSON 则返回 400。
            if matches!(
                rejection,
                axum::extract::rejection::JsonRejection::JsonSyntaxError(_)
                    | axum::extract::rejection::JsonRejection::JsonDataError(_)
                    | axum::extract::rejection::JsonRejection::BytesRejection(_)
            ) {
                return Err(ApiError(AppError::bad_request(
                    "VALIDATION_ERROR",
                    "请求体需为合法 JSON 对象",
                )));
            }
            if q_tag_ids.is_empty() {
                return Err(ApiError(AppError::validation(
                    "tag_ids",
                    "请指定要移除的标签",
                )));
            }
            (q_tag_ids, q_reason)
        }
    };
    Ok(Json(
        state
            .tags
            .admin_revoke_user_tags(&actor_of(&principal), id, tag_ids, reason, &meta)
            .await?,
    ))
}

async fn remove_member(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    uri: Uri,
    Path((tag_id, user_id)): Path<(i64, i64)>,
    payload: Result<Json<ReasonQueryBody>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<UserTagMutationResponse>, ApiError> {
    let meta = request_meta(&headers);
    let (_, q_reason) = reason_and_tag_ids_from_uri(&uri);
    let reason = match payload {
        Ok(Json(b)) => b.reason.or(q_reason),
        Err(rejection) => {
            if matches!(
                rejection,
                axum::extract::rejection::JsonRejection::JsonSyntaxError(_)
                    | axum::extract::rejection::JsonRejection::JsonDataError(_)
                    | axum::extract::rejection::JsonRejection::BytesRejection(_)
            ) {
                return Err(ApiError(AppError::bad_request(
                    "VALIDATION_ERROR",
                    "请求体需为合法 JSON 对象",
                )));
            }
            q_reason
        }
    };
    Ok(Json(
        state
            .tags
            .admin_revoke_user_tags(&actor_of(&principal), user_id, vec![tag_id], reason, &meta)
            .await?,
    ))
}
