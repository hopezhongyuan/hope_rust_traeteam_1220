//! 04 分销员领域：常量、请求/响应 DTO、校验规则、状态口径与微信分享参数适配 trait。
//!
//! 仅两级分销、单上级、关系永久；金额统一整数分，比例统一万分比整数。

use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use serde::{Deserialize, Serialize};

use crate::order::shanghai_offset;
use crate::product::{shanghai_date, AppError};

pub const PERM_DISTRIBUTION_READ: &str = "distribution:read";
pub const PERM_DISTRIBUTION_CONFIG: &str = "distribution:config";
pub const PERM_DISTRIBUTION_MANAGE: &str = "distribution:manage";
pub const PERM_DISTRIBUTION_WITHDRAW: &str = "distribution:withdraw";

pub const DISTRIBUTOR_STATUS_ACTIVE: &str = "active";
pub const DISTRIBUTOR_STATUS_DISABLED: &str = "disabled";

pub const RELATION_SOURCE_LINK: &str = "link";
pub const RELATION_SOURCE_ADMIN: &str = "admin";

pub const LEDGER_STATUS_PENDING: &str = "pending";
pub const LEDGER_STATUS_SETTLED: &str = "settled";
pub const LEDGER_STATUS_REVERSED: &str = "reversed";
pub const LEDGER_STATUS_OFFSET: &str = "offset";

pub const WITHDRAW_STATUS_PENDING: &str = "pending";
pub const WITHDRAW_STATUS_APPROVED: &str = "approved";
pub const WITHDRAW_STATUS_COMPLETED: &str = "completed";
pub const WITHDRAW_STATUS_REJECTED: &str = "rejected";

pub const MAX_BPS: i32 = 10_000;
pub const MIN_WITHDRAW_CENTS: i64 = 100;
pub const SETTLE_DAYS: i64 = 7;
pub const MAX_PAGE_SIZE: u32 = 100;
pub const DEFAULT_PAGE_SIZE: u32 = 20;
pub const MP_MAX_PAGE_SIZE: u32 = 50;
pub const SETTLEMENT_RETRY_ATTEMPTS: usize = 3;
pub const MAX_REASON_CHARS: usize = 200;
pub const MAX_PAYOUT_REF_CHARS: usize = 64;
pub const MAX_NOTE_CHARS: usize = 200;

// ---------------- 管理员身份（由 09 真实会话映射） ----------------

#[derive(Debug, Clone)]
pub struct AdminDistributionActor {
    pub operator_id: i64,
    pub operator_name: String,
    pub role_name: String,
    pub is_super: bool,
    pub can_read: bool,
    pub can_config: bool,
    pub can_manage: bool,
    pub can_withdraw: bool,
}

impl AdminDistributionActor {
    pub fn has_read(&self) -> bool {
        self.is_super || self.can_read
    }

    pub fn has_config(&self) -> bool {
        self.is_super || self.can_config
    }

    pub fn has_manage(&self) -> bool {
        self.is_super || self.can_manage
    }

    pub fn has_withdraw(&self) -> bool {
        self.is_super || self.can_withdraw
    }
}

// ---------------- 校验与计算规则 ----------------

/// 商品级两级比例校验：0–10000 且同一商品两级合计 ≤ 10000。
pub fn validate_commission_rates(level1_bps: i32, level2_bps: i32) -> Result<(), AppError> {
    if !(0..=MAX_BPS).contains(&level1_bps) {
        return Err(AppError::validation(
            "level1_bps",
            "一级比例必须在 0–10000 万分比之间",
        ));
    }
    if !(0..=MAX_BPS).contains(&level2_bps) {
        return Err(AppError::validation(
            "level2_bps",
            "二级比例必须在 0–10000 万分比之间",
        ));
    }
    let total = level1_bps + level2_bps;
    if total > MAX_BPS {
        return Err(AppError::conflict(
            "RATE_SUM_EXCEEDS",
            format!("两级比例合计 {total} 超过上限 10000（100%）"),
        )
        .with_details(serde_json::json!({
            "level1_bps": level1_bps,
            "level2_bps": level2_bps,
            "total_bps": total,
            "max_bps": MAX_BPS,
        })));
    }
    Ok(())
}

/// 佣金 = 实付基数 × 比例（万分比），向下取整。
pub fn calc_commission(base_amount: i32, rate_bps: i32) -> i32 {
    if base_amount <= 0 || rate_bps <= 0 {
        return 0;
    }
    let base = base_amount as i64;
    let rate = rate_bps.min(MAX_BPS) as i64;
    ((base * rate) / MAX_BPS as i64) as i32
}

/// 多次部分退款累计回冲目标：floor(原佣金 × 累计退款 / 实付)，不超过原佣金。
/// 用累计口径计算目标，再以「目标 − 已确认回冲」得到本次增量，保证多次退款最后差额补足且累计不超原佣金。
pub fn calc_cumulative_reversal_target(
    commission_amount: i32,
    cumulative_refunded: i32,
    base_amount: i32,
) -> i32 {
    if commission_amount <= 0 || cumulative_refunded <= 0 || base_amount <= 0 {
        return 0;
    }
    let refunded = cumulative_refunded.min(base_amount) as i64;
    let target = (commission_amount as i64 * refunded) / base_amount as i64;
    target.min(commission_amount as i64) as i32
}

/// 提现金额校验：最低 100 分（1 元），不得超过可提现。
pub fn validate_withdraw_amount(amount: i64, withdrawable: i32) -> Result<i32, AppError> {
    if amount < MIN_WITHDRAW_CENTS {
        return Err(AppError::new(
            crate::product::ErrorKind::BadRequest,
            "WITHDRAW_BELOW_MIN",
            "提现金额不得低于 1 元（100 分）",
        )
        .with_field("amount"));
    }
    if amount > i32::MAX as i64 || amount > withdrawable.max(0) as i64 {
        return Err(AppError::conflict(
            "WITHDRAW_EXCEEDS",
            format!("提现金额超过可提现余额 {withdrawable} 分"),
        )
        .with_details(serde_json::json!({
            "requested_amount": amount,
            "withdrawable_amount": withdrawable.max(0),
        })));
    }
    Ok(amount as i32)
}

/// 可提现 = 已入账 − 提现冻结 − 已提现（不小于 0）。
pub fn withdrawable_amount(
    settled_commission: i32,
    frozen_amount: i32,
    withdrawn_amount: i32,
) -> i32 {
    settled_commission
        .saturating_sub(frozen_amount)
        .saturating_sub(withdrawn_amount)
        .max(0)
}

/// T+7 结算：订单完成日（Asia/Shanghai）满 7 天后，在每日 02:00 任务入账。
/// 返回截止日期：完成日期 ≤ cutoff 的订单可入账（例：12-01 完成，12-08 02:00 入账）。
pub fn settlement_cutoff_date(now: DateTime<Utc>) -> NaiveDate {
    shanghai_date(now) - Duration::days(SETTLE_DAYS)
}

pub fn is_settlement_eligible(completed_at: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    let completed_date = completed_at.with_timezone(&shanghai_offset()).date_naive();
    completed_date <= settlement_cutoff_date(now)
}

/// 下一次 Asia/Shanghai 02:00 对应的 UTC 时间。
pub fn next_shanghai_0200(now: DateTime<Utc>) -> DateTime<Utc> {
    let offset = shanghai_offset();
    let local = now.with_timezone(&offset);
    let mut date = local.date_naive();
    let mut candidate = offset
        .from_local_datetime(&date.and_hms_opt(2, 0, 0).expect("02:00 is always valid"))
        .single()
        .map(|value| value.with_timezone(&Utc))
        .unwrap_or(now);
    if candidate <= now {
        date += Duration::days(1);
        candidate = offset
            .from_local_datetime(&date.and_hms_opt(2, 0, 0).expect("02:00 is always valid"))
            .single()
            .map(|value| value.with_timezone(&Utc))
            .unwrap_or(now);
    }
    candidate
}

pub fn normalize_page(
    page: Option<u32>,
    page_size: Option<u32>,
    default_size: u32,
    max_size: u32,
) -> (u32, u32) {
    let page = page.unwrap_or(1).max(1);
    let page_size = page_size.unwrap_or(default_size).clamp(1, max_size);
    (page, page_size)
}

// ---------------- 后台：佣金配置 ----------------

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AdminRuleQuery {
    #[serde(default)]
    pub keyword: Option<String>,
    #[serde(default)]
    pub category_id: Option<i64>,
    #[serde(default)]
    pub configured: Option<String>,
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuleItem {
    pub product_id: i64,
    pub name: String,
    pub spu_code: Option<String>,
    pub category_id: Option<i64>,
    pub category_name: Option<String>,
    pub level1_bps: i32,
    pub level2_bps: i32,
    pub configured: bool,
    pub updated_by: Option<i64>,
    pub updated_by_name: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuleListResponse {
    pub items: Vec<RuleItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SaveRuleRequest {
    pub level1_bps: i32,
    pub level2_bps: i32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BatchRuleRequest {
    pub category_id: i64,
    pub level1_bps: i32,
    pub level2_bps: i32,
    #[serde(default)]
    pub confirm: Option<bool>,
    #[serde(default)]
    pub confirmed: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BatchRuleResponse {
    pub category_id: i64,
    pub category_name: String,
    pub level1_bps: i32,
    pub level2_bps: i32,
    pub updated_count: i64,
}

// ---------------- 后台：分销员与关系 ----------------

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AdminDistributorQuery {
    #[serde(default)]
    pub keyword: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub team_size: Option<String>,
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DistributorListItem {
    pub id: i64,
    pub user_id: i64,
    pub user_no: Option<String>,
    pub nickname: Option<String>,
    pub phone_masked: Option<String>,
    pub dist_code: String,
    pub status: String,
    pub parent_id: Option<i64>,
    pub parent_nickname: Option<String>,
    pub direct_count: i64,
    pub second_level_count: i64,
    pub team_count: i64,
    pub total_commission: i32,
    pub settled_commission: i32,
    pub withdrawn_amount: i32,
    pub frozen_amount: i32,
    pub withdrawable_amount: i32,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub bound_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DistributorListResponse {
    pub items: Vec<DistributorListItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CommissionSummary {
    pub total_commission: i32,
    pub settled_commission: i32,
    pub pending_commission: i32,
    pub reversed_commission: i32,
    pub offset_amount: i32,
    pub withdrawn_amount: i32,
    pub frozen_amount: i32,
    pub withdrawable_amount: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct ParentView {
    pub id: i64,
    pub user_id: i64,
    pub user_no: Option<String>,
    pub nickname: Option<String>,
    pub dist_code: String,
    pub status: String,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub bound_at: DateTime<Utc>,
    pub depth: i16,
}

#[derive(Debug, Clone, Serialize)]
pub struct DownlineItem {
    pub user_id: i64,
    pub distributor_id: Option<i64>,
    pub nickname: Option<String>,
    pub avatar_url: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub bound_at: DateTime<Utc>,
    pub depth: i16,
}

#[derive(Debug, Clone, Serialize)]
pub struct BindLogItem {
    pub id: i64,
    pub user_id: i64,
    pub parent_id: Option<i64>,
    pub action: String,
    pub source: String,
    pub operator: String,
    pub detail: serde_json::Value,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DistributorDetail {
    pub id: i64,
    pub user_id: i64,
    pub user_no: Option<String>,
    pub nickname: Option<String>,
    pub avatar_url: Option<String>,
    pub phone_masked: Option<String>,
    pub dist_code: String,
    pub status: String,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub bound_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
    pub parent: Option<ParentView>,
    pub direct_downlines: Vec<DownlineItem>,
    pub direct_count: i64,
    pub second_level_count: i64,
    pub team_count: i64,
    pub summary: CommissionSummary,
    pub ledger_items: Vec<AdminCommissionItem>,
    pub withdrawals: Vec<WithdrawItem>,
    pub bind_logs: Vec<BindLogItem>,
    pub settlements: Vec<SettlementItem>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct DistributorActionRequest {
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
}

// ---------------- 后台：佣金流水与结算 ----------------

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AdminCommissionQuery {
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub level: Option<i32>,
    #[serde(default)]
    pub keyword: Option<String>,
    #[serde(default)]
    pub order_no: Option<String>,
    #[serde(default)]
    pub distributor_id: Option<i64>,
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdminCommissionItem {
    pub id: i64,
    pub order_no: String,
    pub distributor_id: i64,
    pub distributor_name: Option<String>,
    pub user_id: i64,
    pub level: i16,
    pub base_amount: i32,
    pub rate_bps: i32,
    pub amount: i32,
    pub status: String,
    pub reversed_amount: i32,
    pub pending_offset: i32,
    pub offset_amount: i32,
    pub credited_amount: i32,
    pub idempotency_key: String,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub settled_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct CommissionListSummary {
    pub pending_count: i64,
    pub pending_amount: i64,
    pub settled_count: i64,
    pub settled_amount: i64,
    pub reversed_amount: i64,
    pub offset_count: i64,
    pub offset_amount: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CommissionListResponse {
    pub items: Vec<AdminCommissionItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
    pub summary: CommissionListSummary,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SettlementQuery {
    #[serde(default)]
    pub distributor_id: Option<i64>,
    #[serde(default)]
    pub period: Option<String>,
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SettlementItem {
    pub id: i64,
    pub distributor_id: i64,
    pub distributor_name: Option<String>,
    pub period: String,
    pub amount: i32,
    pub status: String,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub settled_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SettlementListResponse {
    pub items: Vec<SettlementItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
}

// ---------------- 后台：提现 ----------------

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AdminWithdrawQuery {
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub keyword: Option<String>,
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WithdrawItem {
    pub id: i64,
    pub withdraw_no: String,
    pub distributor_id: i64,
    pub user_id: i64,
    pub distributor_name: Option<String>,
    pub phone_masked: Option<String>,
    pub amount: i32,
    pub status: String,
    pub reject_reason: Option<String>,
    pub fail_reason: Option<String>,
    pub reviewed_by: Option<i64>,
    pub reviewer_name: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub reviewed_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub paid_at: Option<DateTime<Utc>>,
    pub payout_ref: Option<String>,
    pub payout_note: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WithdrawListResponse {
    pub items: Vec<WithdrawItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RejectWithdrawRequest {
    pub reason: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PayoutRequest {
    pub payout_ref: String,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PayoutFailRequest {
    pub reason: String,
}

// ---------------- 小程序：绑定、分销中心、团队、明细、提现、分享 ----------------

#[derive(Debug, Clone, Deserialize)]
pub struct BindRequest {
    pub dist: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ParentBrief {
    pub id: i64,
    pub user_id: i64,
    pub nickname: Option<String>,
    pub dist_code: String,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub bound_at: DateTime<Utc>,
    pub depth: i16,
}

#[derive(Debug, Clone, Serialize)]
pub struct DistributorBrief {
    pub id: i64,
    pub user_id: i64,
    pub dist_code: String,
    pub status: String,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub bound_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BindResponse {
    pub bound: bool,
    pub already_bound: bool,
    pub reason: Option<String>,
    pub parent: Option<ParentBrief>,
    pub distributor: Option<DistributorBrief>,
    pub depth: Option<i16>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MpCommissionItem {
    pub id: i64,
    pub order_no: String,
    pub level: i16,
    pub base_amount: i32,
    pub rate_bps: i32,
    pub amount: i32,
    pub status: String,
    pub reversed_amount: i32,
    pub pending_offset: i32,
    pub offset_amount: i32,
    pub credited_amount: i32,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub settled_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MpCenterResponse {
    pub is_distributor: bool,
    pub distributor_id: Option<i64>,
    pub dist_code: Option<String>,
    pub status: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub bound_at: Option<DateTime<Utc>>,
    pub total_commission: i32,
    pub settled_commission: i32,
    pub pending_commission: i32,
    pub reversed_amount: i32,
    pub withdrawn_amount: i32,
    pub frozen_amount: i32,
    pub withdrawable_amount: i32,
    pub direct_count: i64,
    pub second_level_count: i64,
    pub team_count: i64,
    pub parent: Option<ParentBrief>,
    pub recent_commissions: Vec<MpCommissionItem>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MpDownlineItem {
    pub user_id: i64,
    pub distributor_id: Option<i64>,
    pub nickname: Option<String>,
    pub avatar_url: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub bound_at: DateTime<Utc>,
    pub depth: i16,
    pub total_commission: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct MpTeamResponse {
    pub parent: Option<ParentBrief>,
    pub direct_downlines: Vec<MpDownlineItem>,
    pub second_level_downlines: Vec<MpDownlineItem>,
    pub direct_count: i64,
    pub second_level_count: i64,
    pub team_count: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct MpCommissionQuery {
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub level: Option<i32>,
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MpCommissionListResponse {
    pub items: Vec<MpCommissionItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MpWithdrawRequest {
    pub amount: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct MpWithdrawQuery {
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MpWithdrawItem {
    pub id: i64,
    pub withdraw_no: String,
    pub amount: i32,
    pub status: String,
    pub reject_reason: Option<String>,
    pub fail_reason: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub reviewed_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub paid_at: Option<DateTime<Utc>>,
    pub payout_ref: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MpWithdrawListResponse {
    pub items: Vec<MpWithdrawItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
    pub withdrawable_amount: i32,
    pub frozen_amount: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct MpShareResponse {
    pub dist_code: String,
    pub product_id: i64,
    pub spu_code: Option<String>,
    pub product_name: String,
    pub title: String,
    pub path: String,
    pub query: String,
    pub link: String,
    pub app_id: Option<String>,
    pub adapter: String,
    pub l1_bps: i32,
    pub l2_bps: i32,
}

// ---------------- 微信侧分享参数适配层（未真实联调） ----------------

#[derive(Debug, Clone)]
pub struct ShareLinkInput {
    pub dist_code: String,
    pub product_id: i64,
    pub spu_code: Option<String>,
    pub product_name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ShareLinkOutput {
    pub title: String,
    pub path: String,
    pub query: String,
    pub link: String,
    pub app_id: Option<String>,
    pub adapter: String,
}

/// 微信分享参数适配层：当前只生成小程序分享路径/查询串/链接（带 `dist` 参数），
/// 不调用微信服务端接口；真实微信运行时（onShareAppMessage/真机）未联调。
pub trait DistributionShareGateway: Send + Sync {
    fn adapter_name(&self) -> &'static str;

    fn normalize_dist(&self, raw: &str) -> Result<String, AppError>;

    fn build_product_share(&self, input: ShareLinkInput) -> Result<ShareLinkOutput, AppError>;
}

/// 绑定与结算告警适配层（默认仅落 tracing 日志）。
pub trait DistributionAlertGateway: Send + Sync {
    fn settlement_failed(&self, order_no: &str, ledger_id: i64, error: &str);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_validation_enforces_range_and_sum() {
        assert!(validate_commission_rates(1000, 500).is_ok());
        assert!(validate_commission_rates(0, 0).is_ok());
        assert!(validate_commission_rates(10000, 0).is_ok());
        let err = validate_commission_rates(6000, 5000).unwrap_err();
        assert_eq!(err.code, "RATE_SUM_EXCEEDS");
        assert_eq!(err.kind, crate::product::ErrorKind::Conflict);
        let err = validate_commission_rates(9000, 2000).unwrap_err();
        assert_eq!(err.code, "RATE_SUM_EXCEEDS");
        let err = validate_commission_rates(-1, 0).unwrap_err();
        assert_eq!(err.code, "VALIDATION_ERROR");
        assert_eq!(err.field.as_deref(), Some("level1_bps"));
        let err = validate_commission_rates(0, 10001).unwrap_err();
        assert_eq!(err.code, "VALIDATION_ERROR");
        assert_eq!(err.field.as_deref(), Some("level2_bps"));
    }

    #[test]
    fn commission_amount_floors_to_cents() {
        assert_eq!(calc_commission(19800, 1000), 1980);
        assert_eq!(calc_commission(19800, 500), 990);
        assert_eq!(calc_commission(19999, 1000), 1999);
        assert_eq!(calc_commission(1, 9999), 0);
        assert_eq!(calc_commission(0, 1000), 0);
        assert_eq!(calc_commission(100, 0), 0);
    }

    #[test]
    fn cumulative_reversal_target_tops_up_final_difference() {
        // 实付 19800，佣金 1980，两次 5000 退款累计 10000 → floor(1980*10000/19800)=1000
        assert_eq!(calc_cumulative_reversal_target(1980, 5000, 19800), 500);
        assert_eq!(calc_cumulative_reversal_target(1980, 10000, 19800), 1000);
        // 最后退完 19800 → 全额 1980（差额补足）
        assert_eq!(calc_cumulative_reversal_target(1980, 19800, 19800), 1980);
        assert_eq!(calc_cumulative_reversal_target(1980, 30000, 19800), 1980);
        assert_eq!(calc_cumulative_reversal_target(990, 9900, 19800), 495);
        assert_eq!(calc_cumulative_reversal_target(1980, 0, 19800), 0);
    }

    #[test]
    fn withdraw_amount_rules() {
        assert_eq!(validate_withdraw_amount(5000, 5000).unwrap(), 5000);
        assert_eq!(validate_withdraw_amount(100, 100).unwrap(), 100);
        let err = validate_withdraw_amount(50, 50).unwrap_err();
        assert_eq!(err.kind, crate::product::ErrorKind::BadRequest);
        assert_eq!(err.code, "WITHDRAW_BELOW_MIN");
        let err = validate_withdraw_amount(6000, 5000).unwrap_err();
        assert_eq!(err.kind, crate::product::ErrorKind::Conflict);
        assert_eq!(err.code, "WITHDRAW_EXCEEDS");
        assert_eq!(withdrawable_amount(5000, 2000, 1000), 2000);
        assert_eq!(withdrawable_amount(100, 500, 100), 0);
    }

    #[test]
    fn t_plus_seven_uses_shanghai_calendar_day_and_0200_run() {
        let completed = Utc.with_ymd_and_hms(2026, 12, 1, 2, 0, 0).unwrap(); // 12-01 10:00 上海
        let day7_0200 = Utc.with_ymd_and_hms(2026, 12, 7, 18, 0, 0).unwrap(); // 12-08 02:00 上海
        let day6_2359 = Utc.with_ymd_and_hms(2026, 12, 7, 15, 59, 0).unwrap(); // 12-07 23:59 上海
        assert!(!is_settlement_eligible(completed, day6_2359));
        assert!(is_settlement_eligible(completed, day7_0200));
        // 12-01 23:30 上海完成，12-08 02:00 仍可入账（按完成日 +7）
        let late = Utc.with_ymd_and_hms(2026, 12, 1, 15, 30, 0).unwrap();
        assert!(is_settlement_eligible(late, day7_0200));
        let next = next_shanghai_0200(day6_2359);
        assert_eq!(next, day7_0200);
        let next_after = next_shanghai_0200(day7_0200);
        assert_eq!(
            next_after,
            Utc.with_ymd_and_hms(2026, 12, 8, 18, 0, 0).unwrap()
        );
    }
}
