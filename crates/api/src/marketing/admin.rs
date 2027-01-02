//! 10 营销后台接口（09 真实会话 + 权限码 marketing:read / config / coupon / community）。

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use shop_domain::marketing::*;

use crate::auth::{request_meta, Principal};
use crate::error::ApiError;
use crate::image_urls::{gray_subject, map_json};
use crate::state::AppState;
use shop_domain::decoration::PERM_DECORATION_EDIT;
use shop_infra::image_url::ImageUrlPolicy;

fn actor_from_principal(principal: &Principal) -> AdminMarketingActor {
    AdminMarketingActor {
        operator_id: principal.operator_id,
        operator_name: principal.operator_name.clone(),
        role_name: principal.role_name.clone(),
        is_super: principal.is_super_admin(),
        can_read: principal.has_permission(PERM_MARKETING_READ),
        can_config: principal.has_permission(PERM_MARKETING_CONFIG),
        can_coupon: principal.has_permission(PERM_MARKETING_COUPON),
        can_community: principal.has_permission(PERM_MARKETING_COMMUNITY),
        can_decoration_edit: principal.has_permission(PERM_DECORATION_EDIT),
    }
}

// ---------------- 会员等级与积分规则 ----------------

pub async fn list_levels(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
) -> Result<Json<MemberLevelListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state.marketing.admin_list_levels(&actor, &meta).await?,
    ))
}

pub async fn create_level(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Json(req): Json<MemberLevelRequest>,
) -> Result<Json<MemberLevelItem>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .marketing
            .admin_create_level(&actor, &meta, req)
            .await?,
    ))
}

pub async fn update_level(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<MemberLevelRequest>,
) -> Result<Json<MemberLevelItem>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .marketing
            .admin_update_level(&actor, &meta, id, req)
            .await?,
    ))
}

pub async fn get_point_rule(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
) -> Result<Json<PointRuleView>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state.marketing.admin_get_point_rule(&actor, &meta).await?,
    ))
}

pub async fn update_point_rule(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Json(req): Json<UpdatePointRuleRequest>,
) -> Result<Json<PointRuleView>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .marketing
            .admin_update_point_rule(&actor, &meta, req)
            .await?,
    ))
}

// ---------------- 兑换商品与兑换记录 ----------------

pub async fn list_exchange_goods(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Query(query): Query<ExchangeGoodsQuery>,
) -> Result<Json<ExchangeGoodsListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .marketing
            .admin_list_exchange_goods(&actor, &meta, query)
            .await?,
    ))
}

pub async fn create_exchange_goods(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Json(req): Json<CreateExchangeGoodsRequest>,
) -> Result<Json<ExchangeGoodsItem>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .marketing
            .admin_create_exchange_goods(&actor, &meta, req)
            .await?,
    ))
}

pub async fn update_exchange_goods(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<UpdateExchangeGoodsRequest>,
) -> Result<Json<ExchangeGoodsItem>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .marketing
            .admin_update_exchange_goods(&actor, &meta, id, req)
            .await?,
    ))
}

pub async fn list_growth_level_recalc(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Query(query): Query<GrowthLevelRecalcQuery>,
) -> Result<Json<GrowthLevelRecalcListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .marketing
            .admin_list_growth_level_recalc(&actor, &meta, query)
            .await?,
    ))
}

pub async fn get_growth_level_recalc(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(run_id): Path<i64>,
) -> Result<Json<GrowthLevelRecalcRunView>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .marketing
            .admin_get_growth_level_recalc(&actor, &meta, run_id)
            .await?,
    ))
}

pub async fn retry_growth_level_recalc(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(run_id): Path<i64>,
) -> Result<Json<GrowthLevelRecalcRunView>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .marketing
            .admin_retry_growth_level_recalc(&actor, &meta, run_id)
            .await?,
    ))
}

pub async fn list_exchange_product_options(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Query(query): Query<ExchangeProductOptionQuery>,
) -> Result<Json<ExchangeProductOptionListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .marketing
            .admin_search_exchange_products(&actor, &meta, query)
            .await?,
        ImageUrlPolicy::map_exchange_product_options,
    ))
}

pub async fn list_exchange_sku_options(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(product_id): Path<i64>,
) -> Result<Json<ExchangeSkuOptionListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .marketing
            .admin_list_exchange_sku_options(&actor, &meta, product_id)
            .await?,
    ))
}

pub async fn list_exchanges(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Query(query): Query<AdminExchangeOrderQuery>,
) -> Result<Json<ExchangeOrderListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .marketing
            .admin_list_exchanges(&actor, &meta, query)
            .await?,
    ))
}

// ---------------- 优惠券模板、发放与记录 ----------------

pub async fn list_coupons(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Query(query): Query<CouponTemplateQuery>,
) -> Result<Json<CouponTemplateListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .marketing
            .admin_list_coupons(&actor, &meta, query)
            .await?,
    ))
}

pub async fn get_coupon(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<CouponTemplateItem>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state.marketing.admin_get_coupon(&actor, &meta, id).await?,
    ))
}

pub async fn create_coupon(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Json(req): Json<CreateCouponTemplateRequest>,
) -> Result<Json<CouponTemplateItem>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .marketing
            .admin_create_coupon(&actor, &meta, req)
            .await?,
    ))
}

pub async fn update_coupon(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<UpdateCouponTemplateRequest>,
) -> Result<Json<CouponTemplateItem>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .marketing
            .admin_update_coupon(&actor, &meta, id, req)
            .await?,
    ))
}

pub async fn enable_coupon(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<CouponTemplateItem>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .marketing
            .admin_set_coupon_status(&actor, &meta, id, true)
            .await?,
    ))
}

pub async fn disable_coupon(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<CouponTemplateItem>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .marketing
            .admin_set_coupon_status(&actor, &meta, id, false)
            .await?,
    ))
}

pub async fn grant_coupon(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<GrantCouponRequest>,
) -> Result<Json<GrantCouponResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .marketing
            .admin_grant_coupon(&actor, &meta, id, req)
            .await?,
    ))
}

pub async fn list_coupon_grants(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Query(query): Query<AdminCouponGrantQuery>,
) -> Result<Json<AdminCouponGrantListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .marketing
            .admin_list_coupon_grants(&actor, &meta, query)
            .await?,
    ))
}

// ---------------- 弹窗广告 ----------------

pub async fn list_ads(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Query(query): Query<AdQuery>,
) -> Result<Json<AdListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.marketing.admin_list_ads(&actor, &meta, query).await?,
        ImageUrlPolicy::map_ads,
    ))
}

pub async fn create_ad(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Json(req): Json<CreateAdRequest>,
) -> Result<Json<AdItem>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.marketing.admin_create_ad(&actor, &meta, req).await?,
        ImageUrlPolicy::map_ad_item,
    ))
}

pub async fn update_ad(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<UpdateAdRequest>,
) -> Result<Json<AdItem>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .marketing
            .admin_update_ad(&actor, &meta, id, req)
            .await?,
        ImageUrlPolicy::map_ad_item,
    ))
}

pub async fn enable_ad(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<AdItem>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .marketing
            .admin_set_ad_status(&actor, &meta, id, true)
            .await?,
        ImageUrlPolicy::map_ad_item,
    ))
}

pub async fn disable_ad(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<AdItem>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .marketing
            .admin_set_ad_status(&actor, &meta, id, false)
            .await?,
        ImageUrlPolicy::map_ad_item,
    ))
}

// ---------------- 社区审核 ----------------

pub async fn list_community_items(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Query(query): Query<AdminCommunityQuery>,
) -> Result<Json<AdminCommunityListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .marketing
            .admin_list_community(&actor, &meta, query)
            .await?,
        ImageUrlPolicy::map_admin_community_list,
    ))
}

pub async fn get_community_topic(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<AdminTopicDetail>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.marketing.admin_get_topic(&actor, &meta, id).await?,
        ImageUrlPolicy::map_admin_topic_detail,
    ))
}

pub async fn get_community_comment(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<AdminCommentDetail>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state.marketing.admin_get_comment(&actor, &meta, id).await?,
        ImageUrlPolicy::map_admin_comment_detail,
    ))
}

pub async fn approve_topic(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<AdminCommunityItem>, ApiError> {
    review(
        &state,
        &principal,
        &headers,
        AUDIT_TARGET_TOPIC,
        id,
        "approve",
        None,
    )
    .await
}

pub async fn reject_topic(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<RejectCommunityRequest>,
) -> Result<Json<AdminCommunityItem>, ApiError> {
    review(
        &state,
        &principal,
        &headers,
        AUDIT_TARGET_TOPIC,
        id,
        "reject",
        req.reason.as_deref(),
    )
    .await
}

pub async fn hide_topic(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<AdminCommunityItem>, ApiError> {
    review(
        &state,
        &principal,
        &headers,
        AUDIT_TARGET_TOPIC,
        id,
        "hide",
        None,
    )
    .await
}

pub async fn approve_comment(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<AdminCommunityItem>, ApiError> {
    review(
        &state,
        &principal,
        &headers,
        AUDIT_TARGET_COMMENT,
        id,
        "approve",
        None,
    )
    .await
}

pub async fn reject_comment(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<RejectCommunityRequest>,
) -> Result<Json<AdminCommunityItem>, ApiError> {
    review(
        &state,
        &principal,
        &headers,
        AUDIT_TARGET_COMMENT,
        id,
        "reject",
        req.reason.as_deref(),
    )
    .await
}

pub async fn hide_comment(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<AdminCommunityItem>, ApiError> {
    review(
        &state,
        &principal,
        &headers,
        AUDIT_TARGET_COMMENT,
        id,
        "hide",
        None,
    )
    .await
}

async fn review(
    state: &AppState,
    principal: &Principal,
    headers: &HeaderMap,
    target_type: &str,
    id: i64,
    action: &str,
    reason: Option<&str>,
) -> Result<Json<AdminCommunityItem>, ApiError> {
    let actor = actor_from_principal(principal);
    let meta = request_meta(headers);
    let subject = gray_subject(headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .marketing
            .admin_review_community(&actor, &meta, target_type, id, action, reason)
            .await?,
        ImageUrlPolicy::map_admin_community_item,
    ))
}

// ---------------- 按标签发券（TECH §42） ----------------

use axum::body::Bytes;
use axum::http::{header, HeaderValue, Uri};
use axum::response::{IntoResponse, Response};
use serde_json::Value;
use shop_domain::product::AppError;
use std::collections::HashMap;

fn tag_grant_query_map(uri: &Uri) -> HashMap<String, String> {
    Query::<HashMap<String, String>>::try_from_uri(uri)
        .map(|Query(map)| map)
        .unwrap_or_default()
}

fn tag_grant_optional_param(map: &HashMap<String, String>, key: &str) -> Option<String> {
    map.get(key).cloned()
}

fn tag_grant_batch_list_query(map: &HashMap<String, String>) -> CouponTagBatchListQuery {
    CouponTagBatchListQuery {
        status: tag_grant_optional_param(map, "status"),
        page: tag_grant_optional_param(map, "page"),
        page_size: tag_grant_optional_param(map, "page_size"),
    }
}

fn tag_grant_item_query(map: &HashMap<String, String>) -> CouponTagItemQuery {
    CouponTagItemQuery {
        status: tag_grant_optional_param(map, "status"),
        skip_reason: tag_grant_optional_param(map, "skip_reason"),
        user_id: tag_grant_optional_param(map, "user_id"),
        page: tag_grant_optional_param(map, "page"),
        page_size: tag_grant_optional_param(map, "page_size"),
    }
}

fn parse_optional_action_body(bytes: &Bytes) -> Result<(), AppError> {
    if bytes.iter().all(|b| b.is_ascii_whitespace()) {
        return Ok(());
    }
    match serde_json::from_slice::<Value>(bytes) {
        Ok(Value::Object(_) | Value::Null) => Ok(()),
        _ => Err(AppError::validation("body", "请求体应为空或 JSON 对象")),
    }
}

pub async fn coupon_tag_preview(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(template_id): Path<i64>,
    uri: Uri,
) -> Result<Json<CouponTagPreviewResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let map = tag_grant_query_map(&uri);
    let tag_id = tag_grant_optional_param(&map, "tag_id");
    Ok(Json(
        state
            .marketing
            .admin_coupon_tag_preview(&actor, &meta, template_id, tag_id)
            .await?,
    ))
}

pub async fn create_coupon_tag_batch(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(template_id): Path<i64>,
    body: Bytes,
) -> Result<Json<CouponTagBatchView>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let payload: Value = if body.iter().all(|b| b.is_ascii_whitespace()) {
        Value::Object(serde_json::Map::new())
    } else {
        serde_json::from_slice::<Value>(&body)
            .unwrap_or_else(|_| Value::String("__invalid_json_body__".to_string()))
    };
    Ok(Json(
        state
            .marketing
            .admin_create_coupon_tag_batch(&actor, &meta, template_id, payload)
            .await?,
    ))
}

pub async fn execute_coupon_tag_batch(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path((template_id, batch_id)): Path<(i64, i64)>,
    body: Bytes,
) -> Result<Json<CouponTagBatchView>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    parse_optional_action_body(&body)?;
    Ok(Json(
        state
            .marketing
            .admin_execute_coupon_tag_batch(&actor, &meta, template_id, batch_id)
            .await?,
    ))
}

pub async fn retry_coupon_tag_batch(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path((template_id, batch_id)): Path<(i64, i64)>,
    body: Bytes,
) -> Result<Json<CouponTagBatchView>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    parse_optional_action_body(&body)?;
    Ok(Json(
        state
            .marketing
            .admin_retry_coupon_tag_batch(&actor, &meta, template_id, batch_id)
            .await?,
    ))
}

pub async fn get_coupon_tag_batch(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path((template_id, batch_id)): Path<(i64, i64)>,
) -> Result<Json<CouponTagBatchView>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .marketing
            .admin_get_coupon_tag_batch(&actor, &meta, template_id, batch_id)
            .await?,
    ))
}

pub async fn list_coupon_tag_batches(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(template_id): Path<i64>,
    uri: Uri,
) -> Result<Json<CouponTagBatchListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let query = tag_grant_batch_list_query(&tag_grant_query_map(&uri));
    Ok(Json(
        state
            .marketing
            .admin_list_coupon_tag_batches(&actor, &meta, template_id, query)
            .await?,
    ))
}

pub async fn list_coupon_tag_items(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path((template_id, batch_id)): Path<(i64, i64)>,
    uri: Uri,
) -> Result<Json<CouponTagItemListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let query = tag_grant_item_query(&tag_grant_query_map(&uri));
    Ok(Json(
        state
            .marketing
            .admin_list_coupon_tag_items(&actor, &meta, template_id, batch_id, query)
            .await?,
    ))
}

pub async fn export_coupon_tag_items(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path((template_id, batch_id)): Path<(i64, i64)>,
    uri: Uri,
) -> Result<Response, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let query = tag_grant_item_query(&tag_grant_query_map(&uri));
    let download = state
        .marketing
        .admin_export_coupon_tag_items(&actor, &meta, template_id, batch_id, query)
        .await?;
    let mut response = download.content.into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/csv; charset=utf-8"),
    );
    if let Ok(value) =
        HeaderValue::from_str(&format!("attachment; filename=\"{}\"", download.filename))
    {
        response
            .headers_mut()
            .insert(header::CONTENT_DISPOSITION, value);
    }
    Ok(response)
}
