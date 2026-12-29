use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use shop_domain::distribution::*;

use crate::auth::{request_meta, Principal};
use crate::error::ApiError;
use crate::image_urls::{gray_subject, map_json};
use crate::state::AppState;
use shop_infra::image_url::ImageUrlPolicy;

fn actor_from_principal(principal: &Principal) -> AdminDistributionActor {
    AdminDistributionActor {
        operator_id: principal.operator_id,
        operator_name: principal.operator_name.clone(),
        role_name: principal.role_name.clone(),
        is_super: principal.is_super_admin(),
        can_read: principal.has_permission(PERM_DISTRIBUTION_READ),
        can_config: principal.has_permission(PERM_DISTRIBUTION_CONFIG),
        can_manage: principal.has_permission(PERM_DISTRIBUTION_MANAGE),
        can_withdraw: principal.has_permission(PERM_DISTRIBUTION_WITHDRAW),
    }
}

// ---------------- 佣金配置 ----------------

pub async fn list_rules(
    State(state): State<AppState>,
    principal: Principal,
    Query(query): Query<AdminRuleQuery>,
) -> Result<Json<RuleListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    Ok(Json(
        state.distribution.admin_list_rules(&actor, query).await?,
    ))
}

pub async fn save_rule(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(product_id): Path<i64>,
    Json(req): Json<SaveRuleRequest>,
) -> Result<Json<RuleItem>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .distribution
            .admin_save_rule(&actor, &meta, product_id, req)
            .await?,
    ))
}

pub async fn batch_rules(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Json(req): Json<BatchRuleRequest>,
) -> Result<Json<BatchRuleResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .distribution
            .admin_batch_rules(&actor, &meta, req)
            .await?,
    ))
}

// ---------------- 分销员与关系 ----------------

pub async fn list_distributors(
    State(state): State<AppState>,
    principal: Principal,
    Query(query): Query<AdminDistributorQuery>,
) -> Result<Json<DistributorListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    Ok(Json(
        state
            .distribution
            .admin_list_distributors(&actor, query)
            .await?,
    ))
}

pub async fn get_distributor(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(reference): Path<String>,
) -> Result<Json<DistributorDetail>, ApiError> {
    let actor = actor_from_principal(&principal);
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .distribution
            .admin_get_distributor(&actor, &reference)
            .await?,
        ImageUrlPolicy::map_distributor_detail,
    ))
}

pub async fn enable_distributor(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(reference): Path<String>,
    body: Option<Json<DistributorActionRequest>>,
) -> Result<Json<DistributorDetail>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let req = body
        .map(|Json(value)| value)
        .unwrap_or(DistributorActionRequest {
            reason: None,
            note: None,
        });
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .distribution
            .admin_set_distributor_status(&actor, &meta, &reference, true, req)
            .await?,
        ImageUrlPolicy::map_distributor_detail,
    ))
}

pub async fn disable_distributor(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(reference): Path<String>,
    body: Option<Json<DistributorActionRequest>>,
) -> Result<Json<DistributorDetail>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let req = body
        .map(|Json(value)| value)
        .unwrap_or(DistributorActionRequest {
            reason: None,
            note: None,
        });
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .distribution
            .admin_set_distributor_status(&actor, &meta, &reference, false, req)
            .await?,
        ImageUrlPolicy::map_distributor_detail,
    ))
}

pub async fn unbind_distributor(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(reference): Path<String>,
    body: Option<Json<DistributorActionRequest>>,
) -> Result<Json<DistributorDetail>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    let req = body
        .map(|Json(value)| value)
        .unwrap_or(DistributorActionRequest {
            reason: None,
            note: None,
        });
    let subject = gray_subject(&headers, Some(principal.operator_id), None);
    Ok(map_json(
        &state.image_urls,
        subject.as_deref(),
        state
            .distribution
            .admin_unbind_distributor(&actor, &meta, &reference, req)
            .await?,
        ImageUrlPolicy::map_distributor_detail,
    ))
}

// ---------------- 佣金流水与结算 ----------------

pub async fn list_commissions(
    State(state): State<AppState>,
    principal: Principal,
    Query(query): Query<AdminCommissionQuery>,
) -> Result<Json<CommissionListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    Ok(Json(
        state
            .distribution
            .admin_list_commissions(&actor, query)
            .await?,
    ))
}

pub async fn list_settlements(
    State(state): State<AppState>,
    principal: Principal,
    Query(query): Query<SettlementQuery>,
) -> Result<Json<SettlementListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    Ok(Json(
        state
            .distribution
            .admin_list_settlements(&actor, query)
            .await?,
    ))
}

// ---------------- 提现审核 ----------------

pub async fn list_withdrawals(
    State(state): State<AppState>,
    principal: Principal,
    Query(query): Query<AdminWithdrawQuery>,
) -> Result<Json<WithdrawListResponse>, ApiError> {
    let actor = actor_from_principal(&principal);
    Ok(Json(
        state
            .distribution
            .admin_list_withdrawals(&actor, query)
            .await?,
    ))
}

pub async fn approve_withdraw(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(reference): Path<String>,
) -> Result<Json<WithdrawItem>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .distribution
            .admin_approve_withdraw(&actor, &meta, &reference)
            .await?,
    ))
}

pub async fn reject_withdraw(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(reference): Path<String>,
    Json(req): Json<RejectWithdrawRequest>,
) -> Result<Json<WithdrawItem>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .distribution
            .admin_reject_withdraw(&actor, &meta, &reference, req)
            .await?,
    ))
}

pub async fn payout_withdraw(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(reference): Path<String>,
    Json(req): Json<PayoutRequest>,
) -> Result<Json<WithdrawItem>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .distribution
            .admin_payout_withdraw(&actor, &meta, &reference, req)
            .await?,
    ))
}

pub async fn payout_fail_withdraw(
    State(state): State<AppState>,
    principal: Principal,
    headers: HeaderMap,
    Path(reference): Path<String>,
    Json(req): Json<PayoutFailRequest>,
) -> Result<Json<WithdrawItem>, ApiError> {
    let actor = actor_from_principal(&principal);
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .distribution
            .admin_payout_fail_withdraw(&actor, &meta, &reference, req)
            .await?,
    ))
}
