//! 10 营销领域：会员等级与成长值、积分规则与兑换、优惠券、弹窗广告、社区审核。
//!
//! 金额一律使用整数分，折扣率使用万分比（10000 = 10 折 / 不打折），积分使用整数；
//! 时间使用带时区的 UTC 存储、接口以 RFC3339 输出；自然日口径按北京时间（UTC+8）切换。

use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::product::AppError;

// ---------------- 权限点（09 §5.4 已预置） ----------------

pub const PERM_MARKETING_READ: &str = "marketing:read";
pub const PERM_MARKETING_CONFIG: &str = "marketing:config";
pub const PERM_MARKETING_COUPON: &str = "marketing:coupon";
pub const PERM_MARKETING_COMMUNITY: &str = "marketing:community";

#[derive(Debug, Clone)]
pub struct AdminMarketingActor {
    pub operator_id: i64,
    pub operator_name: String,
    pub role_name: String,
    pub is_super: bool,
    pub can_read: bool,
    pub can_config: bool,
    pub can_coupon: bool,
    pub can_community: bool,
    /// 装修编辑权限（B-lite：仅用于券模板只读查询的联合判定，不扩写权限）。
    pub can_decoration_edit: bool,
}

impl AdminMarketingActor {
    pub fn has(&self, permission: &str) -> bool {
        if self.is_super {
            return true;
        }
        match permission {
            PERM_MARKETING_READ => self.can_read,
            PERM_MARKETING_CONFIG => self.can_config,
            PERM_MARKETING_COUPON => self.can_coupon,
            PERM_MARKETING_COMMUNITY => self.can_community,
            _ => false,
        }
    }
}

/// B-lite 券模板只读查询统一判定：marketing:read 或 decoration:edit 任一即可（超管旁路）。
/// 仅用于券模板列表与详情；写接口仍只认 marketing:coupon 等原权限。
pub fn can_read_coupon_templates(actor: &AdminMarketingActor) -> bool {
    actor.has(PERM_MARKETING_READ) || actor.can_decoration_edit
}

// ---------------- 状态常量 ----------------

pub const STATUS_ENABLED: &str = "enabled";
pub const STATUS_DISABLED: &str = "disabled";

pub const LEVEL_STATUS_ENABLED: &str = "enabled";
pub const LEVEL_STATUS_DISABLED: &str = "disabled";

pub const GROWTH_SOURCE_ORDER: &str = "order";
pub const GROWTH_SOURCE_REFUND: &str = "refund";

pub const GROWTH_RECALC_PENDING: &str = "pending";
pub const GROWTH_RECALC_RUNNING: &str = "running";
pub const GROWTH_RECALC_SUCCEEDED: &str = "succeeded";
pub const GROWTH_RECALC_FAILED: &str = "failed";
pub const DEFAULT_GROWTH_RECALC_BATCH_SIZE: i32 = 500;

pub const POINT_BIZ_ORDER_AWARD: &str = "order_award";
pub const POINT_BIZ_EXCHANGE: &str = "exchange";
pub const POINT_BIZ_REFUND_REVERSAL: &str = "refund_reversal";

pub const EXCHANGE_TYPE_GOODS: &str = "goods";
pub const EXCHANGE_TYPE_COUPON: &str = "coupon";
pub const EXCHANGE_STATUS_COMPLETED: &str = "completed";
pub const EXCHANGE_STATUS_FAILED: &str = "failed";

pub const COUPON_TYPE_FULL_REDUCTION: &str = "full_reduction";
pub const COUPON_TYPE_NO_THRESHOLD: &str = "no_threshold";
pub const COUPON_VALID_FIXED: &str = "fixed";
pub const COUPON_VALID_RELATIVE: &str = "relative";

pub const COUPON_STATUS_UNUSED: &str = "unused";
pub const COUPON_STATUS_USED: &str = "used";
pub const COUPON_STATUS_EXPIRED: &str = "expired";
pub const COUPON_STATUS_VOIDED: &str = "voided";

pub const COUPON_CHANNEL_CLAIM: &str = "claim";
pub const COUPON_CHANNEL_GRANT: &str = "grant";
pub const COUPON_CHANNEL_EXCHANGE: &str = "exchange";

pub const COUPON_STATE_ACTIVE: &str = "active";
pub const COUPON_STATE_UPCOMING: &str = "upcoming";
pub const COUPON_STATE_ENDED: &str = "ended";
pub const COUPON_STATE_DISABLED: &str = "disabled";

pub const AD_JUMP_PRODUCT: &str = "product";
pub const AD_JUMP_CATEGORY: &str = "category";
pub const AD_JUMP_PAGE: &str = "page";

pub const COMMUNITY_STATUS_PENDING: &str = "pending";
pub const COMMUNITY_STATUS_APPROVED: &str = "approved";
pub const COMMUNITY_STATUS_REJECTED: &str = "rejected";
pub const COMMUNITY_STATUS_HIDDEN: &str = "hidden";

pub const AUDIT_TARGET_TOPIC: &str = "topic";
pub const AUDIT_TARGET_COMMENT: &str = "comment";
pub const AUDIT_ACTION_SUBMIT: &str = "submit";
pub const AUDIT_ACTION_RESUBMIT: &str = "resubmit";
pub const AUDIT_ACTION_APPROVE: &str = "approve";
pub const AUDIT_ACTION_REJECT: &str = "reject";
pub const AUDIT_ACTION_HIDE: &str = "hide";

/// 敏感词清单：文档要求「敏感词过滤、命中转人工复核、不自动拒绝」但未提供词库与后台配置，
/// 本期内置最小词库（不新增后台配置表，记入 TECH §16 取舍）。
pub const SENSITIVE_WORDS: &[&str] = &["违禁词", "最低价", "加微信", "刷单", "假货", "走私"];

/// 扫描文本命中的敏感词（子串匹配，按词库顺序去重）。
pub fn scan_sensitive_words(text: &str) -> Vec<String> {
    let mut hits = Vec::new();
    for word in SENSITIVE_WORDS {
        if text.contains(word) && !hits.iter().any(|item: &String| item == word) {
            hits.push((*word).to_string());
        }
    }
    hits
}

// ---------------- 分页与时间工具 ----------------

pub fn normalize_page(
    page: Option<u32>,
    page_size: Option<u32>,
    default_size: u32,
    max_size: u32,
) -> (u32, u32) {
    let page = page.unwrap_or(1).max(1);
    let size = page_size.unwrap_or(default_size).clamp(1, max_size);
    (page, size)
}

pub fn page_offset(page: u32, page_size: u32) -> i64 {
    (page.saturating_sub(1) as i64) * (page_size as i64)
}

pub fn clean_text(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

pub fn escape_like(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '%' | '_' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

/// 北京时间（UTC+8，无夏令时）自然日。
pub fn shanghai_date(now: DateTime<Utc>) -> NaiveDate {
    let offset = chrono::FixedOffset::east_opt(8 * 3600).expect("valid offset");
    now.with_timezone(&offset).date_naive()
}

/// 北京时间某自然日的 00:00 对应的 UTC 时间。
pub fn shanghai_day_start(date: NaiveDate) -> DateTime<Utc> {
    let offset = chrono::FixedOffset::east_opt(8 * 3600).expect("valid offset");
    let local = date
        .and_hms_opt(0, 0, 0)
        .expect("valid midnight")
        .and_local_timezone(offset)
        .single()
        .expect("valid shanghai local time");
    local.with_timezone(&Utc)
}

/// 解析后台日期范围筛选：支持 `YYYY-MM-DD`（按北京时间自然日，闭区间）或 RFC3339 时间。
pub fn parse_time_bound(raw: Option<&str>, upper: bool) -> Result<Option<DateTime<Utc>>, AppError> {
    let Some(value) = clean_text(raw) else {
        return Ok(None);
    };
    if value.len() == 10 {
        let date = NaiveDate::parse_from_str(&value, "%Y-%m-%d")
            .map_err(|_| AppError::validation("date", "日期格式应为 YYYY-MM-DD"))?;
        let start = shanghai_day_start(date);
        return Ok(Some(if upper {
            start + Duration::days(1)
        } else {
            start
        }));
    }
    DateTime::parse_from_rfc3339(&value)
        .map(|value| Some(value.with_timezone(&Utc)))
        .map_err(|_| AppError::validation("date", "时间格式应为 YYYY-MM-DD 或 RFC3339"))
}

// ---------------- 计算规则（整数分 / 万分比 / 整数积分） ----------------

/// 会员折扣金额（分）：参与商品金额 × (10000 − 折扣率) / 10000，向下取整到分；封顶保证实付不低于 1 分。
pub fn compute_member_discount(
    participating_amount: i64,
    item_amount: i64,
    discount_rate: i32,
) -> i32 {
    let rate = discount_rate.clamp(0, 10_000) as i64;
    let raw = participating_amount.max(0) * (10_000 - rate) / 10_000;
    let cap = (item_amount - 1).max(0);
    raw.min(cap) as i32
}

/// 券后实付与券实际抵扣：券面额在会员折扣后金额上扣减，实付最低 1 分，超出部分不找零。
pub fn compute_coupon_settlement(discounted: i64, coupon_amount: i32) -> (i32, i32) {
    let discounted = discounted.max(0);
    let amount = (coupon_amount.max(0) as i64).min(discounted.max(0));
    let pay = (discounted - amount).max(1);
    let actual_discount = discounted - pay;
    (pay as i32, actual_discount as i32)
}

/// 成长值：累计实付（元，向下取整）1 元 = 1 点。
pub fn growth_for_pay_amount(pay_amount: i32) -> i32 {
    (pay_amount.max(0) as i64 / 100) as i32
}

/// 返还积分：实付（分）× 比例（十分位）/ 1000，向下取整。
/// 例：实付 8000 分、比例 1.0（ratio_tenths=10）→ 8000 × 10 / 1000 = 80 分。
pub fn points_for_pay_amount(pay_amount: i32, ratio_tenths: i32) -> i32 {
    let cents = pay_amount.max(0) as i64;
    let tenths = ratio_tenths.clamp(0, 100) as i64;
    (cents * tenths / 1000) as i32
}

/// 退款累计应扣回积分：按退款占实付比例向下取整，全额退款时差额补足到原返还积分。
pub fn refund_points_target(new_refunded: i64, pay_amount: i32, points_awarded: i32) -> i32 {
    if pay_amount <= 0 || points_awarded <= 0 {
        return 0;
    }
    if new_refunded >= pay_amount as i64 {
        return points_awarded;
    }
    (points_awarded as i64 * new_refunded / pay_amount as i64) as i32
}

/// 退款累计应扣回成长值：累计退款元（向下取整）且不超过原奖励成长值。
pub fn refund_growth_target(new_refunded: i64, growth_awarded: i32) -> i32 {
    let target = (new_refunded.max(0) / 100).min(growth_awarded.max(0) as i64);
    target as i32
}

/// 折扣率文案：10000 → 无折扣，9000 → 9 折，9500 → 9.5 折。
pub fn discount_label(rate_bps: i32) -> String {
    if rate_bps >= 10_000 {
        return "无折扣".to_string();
    }
    if rate_bps <= 0 {
        return "0 折".to_string();
    }
    // 折扣率（万分比）换算为「折」：9000 → 9 折，9500 → 9.5 折。
    let zhe = rate_bps as f64 / 1000.0;
    let text = format!("{:.2}", zhe);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text} 折")
}

/// 比例（如 1.0、0.5）转十分位整数（10、5），要求 0–10 且最多 1 位小数。
pub fn ratio_to_tenths(ratio: f64) -> Result<i32, AppError> {
    if !ratio.is_finite() || !(0.0..=10.0).contains(&ratio) {
        return Err(AppError::validation("ratio", "返还比例必须在 0–10 之间"));
    }
    let scaled = ratio * 10.0;
    let rounded = scaled.round();
    if (scaled - rounded).abs() > 1e-6 {
        return Err(AppError::validation("ratio", "返还比例最多保留 1 位小数"));
    }
    Ok(rounded as i32)
}

pub fn ratio_from_tenths(tenths: i32) -> f64 {
    (tenths as f64) / 10.0
}

// ---------------- 会员等级 ----------------

#[derive(Debug, Clone, Serialize)]
pub struct MemberLevelItem {
    pub id: i64,
    pub name: String,
    pub threshold: i32,
    pub discount_rate: i32,
    pub discount_label: String,
    pub status: String,
    pub member_count: i64,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MemberLevelListResponse {
    pub items: Vec<MemberLevelItem>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct MemberLevelRequest {
    pub name: Option<String>,
    pub threshold: Option<i32>,
    pub discount_rate: Option<i32>,
    pub status: Option<String>,
}

#[derive(Debug, Clone)]
pub struct MemberLevelInput {
    pub name: String,
    pub threshold: i32,
    pub discount_rate: i32,
    pub status: String,
}

pub fn validate_member_level_name(raw: &str) -> Result<String, AppError> {
    let name = raw.trim();
    let len = name.chars().count();
    if len == 0 {
        return Err(AppError::validation("name", "等级名称必填"));
    }
    // 02 user.level_name 为 VARCHAR(20) 快照，等级名需可写入快照。
    if len > 20 {
        return Err(AppError::validation("name", "等级名称不能超过 20 个字符"));
    }
    Ok(name.to_string())
}

pub fn validate_member_level_threshold(value: i32) -> Result<i32, AppError> {
    if !(0..=2_000_000_000).contains(&value) {
        return Err(AppError::validation(
            "threshold",
            "成长值阈值必须在 0–2000000000 之间",
        ));
    }
    Ok(value)
}

pub fn validate_discount_rate(value: i32) -> Result<i32, AppError> {
    if !(0..=10_000).contains(&value) {
        return Err(AppError::validation(
            "discount_rate",
            "折扣率必须在 0–100% 之间（万分比 0–10000）",
        ));
    }
    Ok(value)
}

pub fn validate_level_status(raw: &str) -> Result<String, AppError> {
    match raw.trim() {
        LEVEL_STATUS_ENABLED => Ok(LEVEL_STATUS_ENABLED.to_string()),
        LEVEL_STATUS_DISABLED => Ok(LEVEL_STATUS_DISABLED.to_string()),
        _ => Err(AppError::validation(
            "status",
            "状态仅支持 enabled / disabled",
        )),
    }
}

// ---------------- 积分规则 ----------------

#[derive(Debug, Clone, Serialize)]
pub struct PointRuleView {
    pub id: i64,
    pub ratio: f64,
    pub ratio_tenths: i32,
    pub status: String,
    pub updated_by: Option<i64>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdatePointRuleRequest {
    pub ratio: f64,
}

// ---------------- 兑换商品与兑换单 ----------------

#[derive(Debug, Clone, Serialize)]
pub struct ExchangeGoodsItem {
    pub id: i64,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub points: i32,
    pub stock: i32,
    pub coupon_template_id: Option<i64>,
    pub coupon_template_name: Option<String>,
    pub product_id: Option<i64>,
    pub sku_id: Option<i64>,
    pub product_name: Option<String>,
    pub spec_text: Option<String>,
    pub sku_code: Option<String>,
    pub sku_available_stock: Option<i32>,
    pub legacy: bool,
    pub status: String,
    pub exchangeable: bool,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExchangeGoodsListResponse {
    pub items: Vec<ExchangeGoodsItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct ExchangeGoodsQuery {
    pub keyword: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub status: Option<String>,
    pub page: Option<u32>,
    pub page_size: Option<u32>,
}

fn default_exchange_kind() -> String {
    EXCHANGE_TYPE_GOODS.to_string()
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateExchangeGoodsRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default = "default_exchange_kind", rename = "type")]
    pub kind: String,
    pub points: i32,
    #[serde(default)]
    pub stock: Option<i32>,
    #[serde(default)]
    pub product_id: Option<i64>,
    #[serde(default)]
    pub sku_id: Option<i64>,
    #[serde(default)]
    pub coupon_template_id: Option<i64>,
    #[serde(default)]
    pub status: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateExchangeGoodsRequest {
    pub name: Option<String>,
    pub points: Option<i32>,
    pub stock: Option<i32>,
    pub status: Option<String>,
    #[serde(default)]
    pub product_id: Option<i64>,
    #[serde(default)]
    pub sku_id: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct ExchangeProductOptionQuery {
    pub keyword: Option<String>,
    pub page: Option<u32>,
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExchangeProductOption {
    pub product_id: i64,
    pub name: String,
    pub spu_code: Option<String>,
    pub main_image_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExchangeProductOptionListResponse {
    pub items: Vec<ExchangeProductOption>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExchangeSkuOption {
    pub sku_id: i64,
    pub product_id: i64,
    pub spec_text: String,
    pub sku_code: Option<String>,
    pub available_stock: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExchangeSkuOptionListResponse {
    pub items: Vec<ExchangeSkuOption>,
    pub total: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExchangeRequest {
    pub goods_id: i64,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CouponBrief {
    pub instance_id: i64,
    pub template_id: i64,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub amount: i32,
    pub threshold: i32,
    pub status: String,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub valid_from: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub valid_to: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExchangeOrderItem {
    pub id: i64,
    pub exchange_no: String,
    pub user_id: i64,
    pub user_no: Option<String>,
    pub nickname: Option<String>,
    pub goods_id: i64,
    pub goods_name: String,
    pub goods_type: String,
    pub product_id: Option<i64>,
    pub sku_id: Option<i64>,
    pub legacy: bool,
    pub points: i32,
    pub status: String,
    pub idempotency_key: String,
    pub coupon_instance_id: Option<i64>,
    pub coupon: Option<CouponBrief>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExchangeOrderListResponse {
    pub items: Vec<ExchangeOrderItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExchangeResultResponse {
    pub order: ExchangeOrderItem,
    pub points_spent: i32,
    pub points_balance: i64,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct ExchangeOrderQuery {
    pub status: Option<String>,
    pub page: Option<u32>,
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct AdminExchangeOrderQuery {
    pub user_id: Option<i64>,
    pub goods_id: Option<i64>,
    pub status: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub page: Option<u32>,
    pub page_size: Option<u32>,
}

pub fn validate_exchange_goods_name(raw: &str) -> Result<String, AppError> {
    let name = raw.trim();
    let len = name.chars().count();
    if len == 0 || len > 60 {
        return Err(AppError::validation(
            "name",
            "商品名称必填且不超过 60 个字符",
        ));
    }
    Ok(name.to_string())
}

pub fn validate_exchange_points(value: i32) -> Result<i32, AppError> {
    if !(1..=1_000_000_000).contains(&value) {
        return Err(AppError::validation("points", "兑换所需积分必须大于 0"));
    }
    Ok(value)
}

pub fn validate_exchange_stock(value: i32) -> Result<i32, AppError> {
    if !(0..=1_000_000_000).contains(&value) {
        return Err(AppError::validation("stock", "库存不能为负"));
    }
    Ok(value)
}

pub fn validate_exchange_kind(raw: &str) -> Result<String, AppError> {
    match raw.trim() {
        EXCHANGE_TYPE_GOODS => Ok(EXCHANGE_TYPE_GOODS.to_string()),
        EXCHANGE_TYPE_COUPON => Ok(EXCHANGE_TYPE_COUPON.to_string()),
        _ => Err(AppError::validation(
            "type",
            "兑换类型仅支持 goods / coupon",
        )),
    }
}

pub fn validate_idempotency_key(field: &str, raw: &str) -> Result<String, AppError> {
    let key = raw.trim();
    if key.is_empty() {
        return Err(AppError::validation(field, "幂等键必填"));
    }
    if key.chars().count() > 64 {
        return Err(AppError::validation(field, "幂等键不能超过 64 个字符"));
    }
    Ok(key.to_string())
}

// ---------------- 优惠券 ----------------

#[derive(Debug, Clone, Serialize)]
pub struct CouponTemplateItem {
    pub id: i64,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub amount: i32,
    pub threshold: i32,
    pub valid_type: String,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub valid_from: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub valid_to: Option<DateTime<Utc>>,
    pub valid_days: Option<i32>,
    pub total_qty: i32,
    pub issued_qty: i32,
    pub remaining_qty: i32,
    pub per_user_limit: i32,
    pub status: String,
    pub state: String,
    pub used_count: i64,
    pub unused_count: i64,
    pub expired_count: i64,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CouponTemplateListResponse {
    pub items: Vec<CouponTemplateItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct CouponTemplateQuery {
    pub keyword: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub status: Option<String>,
    pub state: Option<String>,
    pub page: Option<u32>,
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateCouponTemplateRequest {
    pub name: String,
    #[serde(rename = "type", default)]
    pub kind: Option<String>,
    pub amount: i32,
    #[serde(default)]
    pub threshold: Option<i32>,
    #[serde(default)]
    pub valid_type: Option<String>,
    #[serde(default)]
    pub valid_from: Option<DateTime<Utc>>,
    #[serde(default)]
    pub valid_to: Option<DateTime<Utc>>,
    #[serde(default)]
    pub valid_days: Option<i32>,
    pub total_qty: i32,
    #[serde(default)]
    pub per_user_limit: Option<i32>,
    #[serde(default)]
    pub status: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdateCouponTemplateRequest {
    pub name: Option<String>,
    #[serde(rename = "type", default)]
    pub kind: Option<String>,
    pub amount: Option<i32>,
    pub threshold: Option<i32>,
    pub valid_type: Option<String>,
    #[serde(default)]
    pub valid_from: Option<DateTime<Utc>>,
    #[serde(default)]
    pub valid_to: Option<DateTime<Utc>>,
    pub valid_days: Option<i32>,
    pub total_qty: Option<i32>,
    pub per_user_limit: Option<i32>,
    pub status: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CouponTemplateInput {
    pub name: String,
    pub kind: String,
    pub amount: i32,
    pub threshold: i32,
    pub valid_type: String,
    pub valid_from: Option<DateTime<Utc>>,
    pub valid_to: Option<DateTime<Utc>>,
    pub valid_days: Option<i32>,
    pub total_qty: i32,
    pub per_user_limit: i32,
    pub status: String,
}

impl CouponTemplateInput {
    pub fn validate(&self) -> Result<(), AppError> {
        let name_len = self.name.chars().count();
        if name_len == 0 || name_len > 60 {
            return Err(AppError::validation("name", "券名称必填且不超过 60 个字符"));
        }
        if !(1..=1_000_000_000).contains(&self.amount) {
            return Err(AppError::validation("amount", "券面额必须大于 0"));
        }
        if self.threshold < 0 {
            return Err(AppError::validation("threshold", "使用门槛不能为负"));
        }
        if self.kind == COUPON_TYPE_FULL_REDUCTION && self.threshold == 0 {
            return Err(AppError::validation(
                "threshold",
                "满减券门槛必须大于 0（门槛为 0 即无门槛券）",
            ));
        }
        if self.kind == COUPON_TYPE_NO_THRESHOLD && self.threshold != 0 {
            return Err(AppError::validation("threshold", "无门槛券门槛必须为 0"));
        }
        if !(1..=100_000_000).contains(&self.total_qty) {
            return Err(AppError::validation("total_qty", "发放总量必须大于 0"));
        }
        if !(1..=100).contains(&self.per_user_limit) {
            return Err(AppError::validation(
                "per_user_limit",
                "每人限领必须在 1–100 之间",
            ));
        }
        match self.valid_type.as_str() {
            COUPON_VALID_FIXED => {
                let (Some(from), Some(to)) = (self.valid_from, self.valid_to) else {
                    return Err(AppError::validation(
                        "valid_from",
                        "固定日期券必须填写生效与失效时间",
                    ));
                };
                if to <= from {
                    return Err(AppError::validation("valid_to", "失效时间必须晚于生效时间"));
                }
                if self.valid_days.is_some() {
                    return Err(AppError::validation(
                        "valid_days",
                        "固定日期券不能填写有效天数",
                    ));
                }
            }
            COUPON_VALID_RELATIVE => {
                let Some(days) = self.valid_days else {
                    return Err(AppError::validation(
                        "valid_days",
                        "领取后有效券必须填写有效天数",
                    ));
                };
                if !(1..=365).contains(&days) {
                    return Err(AppError::validation(
                        "valid_days",
                        "有效天数必须在 1–365 之间",
                    ));
                }
                if self.valid_from.is_some() || self.valid_to.is_some() {
                    return Err(AppError::validation(
                        "valid_days",
                        "领取后有效券不能填写固定起止时间",
                    ));
                }
            }
            _ => {
                return Err(AppError::validation(
                    "valid_type",
                    "有效期类型仅支持 fixed / relative",
                ))
            }
        }
        if self.status != STATUS_ENABLED && self.status != STATUS_DISABLED {
            return Err(AppError::validation(
                "status",
                "状态仅支持 enabled / disabled",
            ));
        }
        Ok(())
    }

    /// 由门槛派生券类型：门槛为 0 即无门槛券。
    pub fn normalize(&mut self) {
        self.name = self.name.trim().to_string();
        if self.threshold == 0 {
            self.kind = COUPON_TYPE_NO_THRESHOLD.to_string();
        } else {
            self.kind = COUPON_TYPE_FULL_REDUCTION.to_string();
        }
    }

    /// 实例有效期：固定日期取模板起止；领取后 N 天从发放时刻起算。
    pub fn resolve_instance_validity(&self, now: DateTime<Utc>) -> (DateTime<Utc>, DateTime<Utc>) {
        if self.valid_type == COUPON_VALID_FIXED {
            (self.valid_from.unwrap_or(now), self.valid_to.unwrap_or(now))
        } else {
            let days = self.valid_days.unwrap_or(1).max(1) as i64;
            (now, now + Duration::days(days))
        }
    }
}

/// 券模板展示状态：停用 > 已结束（固定日期过期）> 未开始 > 进行中。
pub fn coupon_template_state(
    status: &str,
    valid_type: &str,
    valid_from: Option<DateTime<Utc>>,
    valid_to: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> String {
    if status != STATUS_ENABLED {
        return COUPON_STATE_DISABLED.to_string();
    }
    if valid_type == COUPON_VALID_FIXED {
        if valid_to.map(|to| to < now).unwrap_or(false) {
            return COUPON_STATE_ENDED.to_string();
        }
        if valid_from.map(|from| from > now).unwrap_or(false) {
            return COUPON_STATE_UPCOMING.to_string();
        }
    }
    COUPON_STATE_ACTIVE.to_string()
}

/// 券实例有效状态：未使用且已过有效期视为已过期（展示与筛选口径一致）。
pub fn effective_coupon_status(
    status: &str,
    valid_to: DateTime<Utc>,
    now: DateTime<Utc>,
) -> String {
    if status == COUPON_STATUS_UNUSED && valid_to < now {
        COUPON_STATUS_EXPIRED.to_string()
    } else {
        status.to_string()
    }
}

pub fn validate_coupon_grant_target(raw: &str) -> Result<String, AppError> {
    match raw.trim() {
        "users" => Ok("users".to_string()),
        "all" => Ok("all".to_string()),
        _ => Err(AppError::validation("target", "发放对象仅支持 users / all")),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct CouponInstanceItem {
    pub id: i64,
    pub template_id: i64,
    pub template_name: String,
    pub user_id: i64,
    pub user_no: Option<String>,
    pub nickname: Option<String>,
    #[serde(rename = "type")]
    pub kind: String,
    pub amount: i32,
    pub threshold: i32,
    pub status: String,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub valid_from: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub valid_to: DateTime<Utc>,
    pub used_order_no: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub used_at: Option<DateTime<Utc>>,
    pub channel: Option<String>,
    pub operator: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct CouponCounts {
    pub unused: i64,
    pub used: i64,
    pub expired: i64,
    pub voided: i64,
    pub total: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct MyCouponListResponse {
    pub items: Vec<CouponInstanceItem>,
    pub counts: CouponCounts,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct MyCouponQuery {
    pub status: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CouponCenterItem {
    pub template_id: i64,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub amount: i32,
    pub threshold: i32,
    pub valid_type: String,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub valid_from: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub valid_to: Option<DateTime<Utc>>,
    pub valid_days: Option<i32>,
    pub total_qty: i32,
    pub issued_qty: i32,
    pub remaining_qty: i32,
    pub sold_out: bool,
    pub claimed_count: i32,
    pub per_user_limit: i32,
    pub limit_reached: bool,
    pub claimable: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CouponCenterResponse {
    pub items: Vec<CouponCenterItem>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CouponClaimResponse {
    pub instance: CouponInstanceItem,
    pub remaining_qty: i32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GrantCouponRequest {
    pub target: String,
    #[serde(default)]
    pub user_ids: Option<Vec<i64>>,
    #[serde(default)]
    pub remark: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GrantCouponResponse {
    pub template_id: i64,
    pub granted: usize,
    pub skipped: usize,
    pub instance_ids: Vec<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdminCouponGrantItem {
    pub id: i64,
    pub template_id: i64,
    pub template_name: String,
    pub user_id: i64,
    pub user_no: String,
    pub nickname: String,
    pub instance_id: i64,
    pub channel: String,
    pub operator: String,
    pub status: String,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub valid_from: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub valid_to: DateTime<Utc>,
    pub used_order_no: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub used_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdminCouponGrantListResponse {
    pub items: Vec<AdminCouponGrantItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct AdminCouponGrantQuery {
    pub template_id: Option<i64>,
    pub user_id: Option<i64>,
    pub channel: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub page: Option<u32>,
    pub page_size: Option<u32>,
}

// ---------------- 弹窗广告 ----------------

#[derive(Debug, Clone, Serialize)]
pub struct AdItem {
    pub id: i64,
    pub title: String,
    pub image_url: String,
    pub asset_id: i64,
    pub jump_type: String,
    pub jump_target: String,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub start_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub end_at: Option<DateTime<Utc>>,
    pub priority: i32,
    pub status: String,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdListResponse {
    pub items: Vec<AdItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct AdQuery {
    pub keyword: Option<String>,
    pub status: Option<String>,
    pub page: Option<u32>,
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateAdRequest {
    pub title: String,
    pub asset_id: i64,
    pub jump_type: String,
    pub jump_target: String,
    #[serde(default)]
    pub start_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub end_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub priority: Option<i32>,
    #[serde(default)]
    pub status: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdateAdRequest {
    pub title: Option<String>,
    pub asset_id: Option<i64>,
    pub jump_type: Option<String>,
    pub jump_target: Option<String>,
    #[serde(default)]
    pub start_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub end_at: Option<DateTime<Utc>>,
    pub priority: Option<i32>,
    pub status: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AdInput {
    pub title: String,
    pub asset_id: i64,
    pub jump_type: String,
    pub jump_target: String,
    pub start_at: Option<DateTime<Utc>>,
    pub end_at: Option<DateTime<Utc>>,
    pub priority: i32,
    pub status: String,
}

impl AdInput {
    pub fn validate(&self) -> Result<(), AppError> {
        let title_len = self.title.trim().chars().count();
        if title_len == 0 || title_len > 60 {
            return Err(AppError::validation(
                "title",
                "广告标题必填且不超过 60 个字符",
            ));
        }
        if self.asset_id <= 0 {
            return Err(AppError::validation("asset_id", "请选择 05 素材图片"));
        }
        validate_jump(self.jump_type.as_str(), self.jump_target.as_str())?;
        if let (Some(start), Some(end)) = (self.start_at, self.end_at) {
            if end <= start {
                return Err(AppError::validation("end_at", "结束时间必须晚于开始时间"));
            }
        }
        if !(-1_000_000..=1_000_000).contains(&self.priority) {
            return Err(AppError::validation("priority", "优先级超出范围"));
        }
        if self.status != STATUS_ENABLED && self.status != STATUS_DISABLED {
            return Err(AppError::validation(
                "status",
                "状态仅支持 enabled / disabled",
            ));
        }
        Ok(())
    }
}

/// 跳转目标格式校验：product / category 为正整数 ID，page 为 `home` 或正整数微页面 ID。
pub fn validate_jump(jump_type: &str, jump_target: &str) -> Result<(), AppError> {
    let target = jump_target.trim();
    if target.is_empty() || target.chars().count() > 64 {
        return Err(AppError::validation(
            "jump_target",
            "跳转目标必填且不超过 64 个字符",
        ));
    }
    match jump_type {
        AD_JUMP_PRODUCT | AD_JUMP_CATEGORY => {
            if !is_positive_id(target) {
                return Err(AppError::validation(
                    "jump_target",
                    "商品/分类跳转目标必须为正整数 ID",
                ));
            }
        }
        AD_JUMP_PAGE => {
            if target != "home" && !is_positive_id(target) {
                return Err(AppError::validation(
                    "jump_target",
                    "微页面跳转目标必须为 home 或正整数 ID",
                ));
            }
        }
        _ => {
            return Err(AppError::validation(
                "jump_type",
                "跳转类型仅支持 product / category / page",
            ))
        }
    }
    Ok(())
}

fn is_positive_id(raw: &str) -> bool {
    raw.parse::<i64>().map(|value| value > 0).unwrap_or(false)
}

#[derive(Debug, Clone, Serialize)]
pub struct PopupAdResponse {
    pub ad: Option<AdItem>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ClosePopupAdResponse {
    pub closed: bool,
    pub ad_id: i64,
}

// ---------------- 社区 ----------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommunityImage {
    pub asset_id: i64,
    pub url: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuthorBrief {
    pub user_id: i64,
    pub user_no: String,
    pub nickname: String,
    pub avatar_url: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CommunityTopicItem {
    pub id: i64,
    pub user_id: i64,
    pub author: AuthorBrief,
    pub title: String,
    pub content: String,
    pub images: Vec<CommunityImage>,
    pub asset_ids: Vec<i64>,
    pub status: String,
    pub reject_reason: Option<String>,
    pub hit_words: Vec<String>,
    pub resubmit_of: Option<i64>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub reviewed_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
    pub comment_count: i64,
    pub is_own: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CommunityCommentItem {
    pub id: i64,
    pub topic_id: i64,
    pub user_id: i64,
    pub author: AuthorBrief,
    pub content: String,
    pub status: String,
    pub reject_reason: Option<String>,
    pub hit_words: Vec<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
    pub is_own: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CommunityTopicDetail {
    #[serde(flatten)]
    pub topic: CommunityTopicItem,
    pub comments: Vec<CommunityCommentItem>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CommunityTopicListResponse {
    pub items: Vec<CommunityTopicItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CommunityCommentResponse {
    pub comment: CommunityCommentItem,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateTopicRequest {
    pub title: String,
    pub content: String,
    #[serde(default)]
    pub asset_ids: Vec<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ResubmitTopicRequest {
    pub title: String,
    pub content: String,
    #[serde(default)]
    pub asset_ids: Vec<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateCommentRequest {
    pub content: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct CommunityTopicQuery {
    pub keyword: Option<String>,
    pub page: Option<u32>,
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct RejectCommunityRequest {
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TopicInput {
    pub title: String,
    pub content: String,
    pub asset_ids: Vec<i64>,
}

impl TopicInput {
    pub fn validate(&self) -> Result<(), AppError> {
        let title_len = self.title.chars().count();
        if title_len == 0 || title_len > 60 {
            return Err(AppError::validation("title", "标题必填且不超过 60 个字符"));
        }
        let content_len = self.content.chars().count();
        if content_len == 0 || content_len > 5000 {
            return Err(AppError::validation(
                "content",
                "正文必填且不超过 5000 个字符",
            ));
        }
        if self.asset_ids.len() > 9 {
            return Err(AppError::validation("asset_ids", "图片最多 9 张"));
        }
        let mut seen = std::collections::HashSet::new();
        for id in &self.asset_ids {
            if *id <= 0 {
                return Err(AppError::validation("asset_ids", "素材 ID 无效"));
            }
            if !seen.insert(*id) {
                return Err(AppError::validation("asset_ids", "图片不能重复"));
            }
        }
        Ok(())
    }
}

pub fn validate_comment_content(raw: &str) -> Result<String, AppError> {
    let content = raw.trim();
    let len = content.chars().count();
    if len == 0 || len > 200 {
        return Err(AppError::validation(
            "content",
            "评论内容必填且不超过 200 个字符",
        ));
    }
    Ok(content.to_string())
}

pub fn validate_reject_reason(raw: Option<&str>) -> Result<String, AppError> {
    let reason = raw.map(str::trim).unwrap_or_default();
    if reason.is_empty() {
        return Err(AppError::validation("reason", "拒绝必须填写理由"));
    }
    if reason.chars().count() > 200 {
        return Err(AppError::validation(
            "reason",
            "拒绝理由不能超过 200 个字符",
        ));
    }
    Ok(reason.to_string())
}

#[derive(Debug, Clone, Serialize)]
pub struct AdminCommunityItem {
    pub target_type: String,
    pub id: i64,
    pub topic_id: Option<i64>,
    pub title: String,
    pub content: String,
    pub images: Vec<CommunityImage>,
    pub asset_ids: Vec<i64>,
    pub author: AuthorBrief,
    pub status: String,
    pub hit_words: Vec<String>,
    pub reject_reason: Option<String>,
    pub resubmit_of: Option<i64>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub reviewed_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct CommunitySummary {
    pub pending_count: i64,
    pub today_approved: i64,
    pub today_rejected: i64,
    pub hit_pending_count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdminCommunityListResponse {
    pub items: Vec<AdminCommunityItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
    pub summary: CommunitySummary,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct AdminCommunityQuery {
    pub status: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub keyword: Option<String>,
    pub page: Option<u32>,
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuditLogItem {
    pub id: i64,
    pub target_type: String,
    pub target_id: i64,
    pub action: String,
    pub from_status: Option<String>,
    pub to_status: String,
    pub operator: String,
    pub operator_id: Option<i64>,
    pub reason: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdminTopicDetail {
    #[serde(flatten)]
    pub topic: AdminCommunityItem,
    pub comments: Vec<AdminCommunityItem>,
    pub audit_logs: Vec<AuditLogItem>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdminCommentDetail {
    #[serde(flatten)]
    pub comment: AdminCommunityItem,
    pub topic: AdminCommunityItem,
    pub audit_logs: Vec<AuditLogItem>,
}

// ---------------- 会员中心与成长值流水 ----------------

#[derive(Debug, Clone, Serialize)]
pub struct MemberLevelBrief {
    pub id: i64,
    pub name: String,
    pub threshold: i32,
    pub discount_rate: i32,
    pub discount_label: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct NextLevelBrief {
    pub id: i64,
    pub name: String,
    pub threshold: i32,
    pub discount_rate: i32,
    pub discount_label: String,
    pub points_needed: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct MemberCenterResponse {
    pub user_id: i64,
    pub level: MemberLevelBrief,
    pub growth_value: i32,
    pub next_level: Option<NextLevelBrief>,
    pub points_balance: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct GrowthLedgerItem {
    pub id: i64,
    pub user_id: i64,
    pub change_value: i32,
    pub balance_after: i32,
    pub source: String,
    pub order_no: Option<String>,
    pub idempotency_key: String,
    pub level_before: Option<String>,
    pub level_after: Option<String>,
    pub remark: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GrowthLedgerListResponse {
    pub items: Vec<GrowthLedgerItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
    pub growth_value: i32,
    pub level_name: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct GrowthLedgerQuery {
    pub page: Option<u32>,
    pub page_size: Option<u32>,
}

// ---------------- 03 内部契约（quote / paid / refund） ----------------

#[derive(Debug, Clone, Deserialize)]
pub struct InternalQuoteItem {
    pub sku_id: i64,
    pub product_id: i64,
    #[serde(default)]
    pub product_name: Option<String>,
    pub qty: i32,
    pub unit_price_cents: i32,
    pub item_amount_cents: i32,
    #[serde(default)]
    pub exclude_member_discount: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct InternalQuoteRequest {
    pub idempotency_key: String,
    pub order_no: String,
    pub user_id: i64,
    pub items: Vec<InternalQuoteItem>,
    #[serde(default)]
    pub coupon_instance_id: Option<i64>,
    /// 扩展字段：支持一次提交多张券以按 MKT-E-01 返回 `COUPON_STACK_FORBIDDEN`。
    #[serde(default)]
    pub coupon_instance_ids: Option<Vec<i64>>,
    #[serde(default)]
    pub address: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InternalQuoteResponse {
    pub item_amount: i32,
    pub member_discount_amount: i32,
    pub coupon_discount_amount: i32,
    pub pay_amount: i32,
    pub coupon_instance_id: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct InternalPaidRequest {
    pub idempotency_key: String,
    pub order_no: String,
    pub user_id: i64,
    pub pay_amount: i32,
    #[serde(default)]
    pub distributor_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InternalPaidResponse {
    pub points_awarded: i32,
    pub idempotent: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct InternalRefundRequest {
    pub idempotency_key: String,
    pub order_no: String,
    pub refund_no: String,
    #[serde(default)]
    pub after_sale_no: Option<String>,
    pub user_id: i64,
    pub amount: i32,
    pub pay_amount: i32,
    #[serde(default)]
    pub coupon_instance_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InternalRefundResponse {
    pub refund_no: String,
    pub idempotent: bool,
    pub growth_reversed: i32,
    pub points_reversed: i32,
    pub coupon_returned: bool,
}

// ---------------- G-07 等级重算 ----------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrowthLevelRecalcRunView {
    pub id: i64,
    pub status: String,
    pub trigger_level_id: i64,
    pub trigger_action: String,
    pub changed_fields: Vec<String>,
    pub requested_by: Option<i64>,
    pub batch_size: i32,
    pub last_user_id: i64,
    pub total_count: i64,
    pub processed_count: i64,
    pub changed_count: i64,
    pub unchanged_count: i64,
    pub failed_count: i64,
    pub batch_count: i32,
    pub pass_count: i32,
    pub retry_count: i32,
    pub duration_ms: i64,
    pub last_error: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub started_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub finished_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GrowthLevelRecalcListResponse {
    pub items: Vec<GrowthLevelRecalcRunView>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct GrowthLevelRecalcQuery {
    pub limit: Option<u32>,
}

/// G-07 触发条件：仅阈值或启停状态发生变化时触发存量重算（纯名称/折扣率变化不触发）。
pub fn growth_level_recalc_changed_fields(
    before_threshold: i32,
    after_threshold: i32,
    before_status: &str,
    after_status: &str,
) -> Vec<&'static str> {
    let mut fields = Vec::new();
    if before_threshold != after_threshold {
        fields.push("threshold");
    }
    if before_status != after_status {
        fields.push("status");
    }
    fields
}

/// 合并多次触发声明的字段名：固定 threshold、status 优先，其余已有字段去重追加。
pub fn merge_growth_recalc_fields(existing: &[String], incoming: &[&str]) -> Vec<String> {
    let mut merged = Vec::new();
    for key in ["threshold", "status"] {
        if existing.iter().any(|item| item == key) || incoming.contains(&key) {
            merged.push(key.to_string());
        }
    }
    for item in existing {
        if !merged.contains(item) {
            merged.push(item.clone());
        }
    }
    merged
}

// ---------------- 领域单元测试 ----------------

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn growth_recalc_trigger_and_merge_fields() {
        assert!(growth_level_recalc_changed_fields(500, 500, "enabled", "enabled").is_empty());
        assert_eq!(
            growth_level_recalc_changed_fields(500, 800, "enabled", "enabled"),
            vec!["threshold"]
        );
        assert_eq!(
            growth_level_recalc_changed_fields(500, 500, "enabled", "disabled"),
            vec!["status"]
        );
        assert_eq!(
            growth_level_recalc_changed_fields(500, 800, "enabled", "disabled"),
            vec!["threshold", "status"]
        );

        let merged = merge_growth_recalc_fields(&["status".to_string()], &["threshold"]);
        assert_eq!(merged, vec!["threshold".to_string(), "status".to_string()]);
        let merged2 = merge_growth_recalc_fields(&merged, &["threshold"]);
        assert_eq!(merged2, merged);
    }

    #[test]
    fn member_and_coupon_math() {
        // N-01: 100 元、金卡 9 折、满 100 减 10 → 实付 80.00
        let member = compute_member_discount(10_000, 10_000, 9_000);
        assert_eq!(member, 1_000);
        let discounted = 10_000i64 - member as i64;
        let (pay, coupon_discount) = compute_coupon_settlement(discounted, 1_000);
        assert_eq!((pay, coupon_discount), (8_000, 1_000));

        // N-13: 券后 5 元、10 元券 → 实付 1 分
        let (pay, coupon_discount) = compute_coupon_settlement(500, 1_000);
        assert_eq!((pay, coupon_discount), (1, 499));

        // E-22: 折后 1 分、10 元券 → 实付 1 分、券抵扣 0
        let (pay, coupon_discount) = compute_coupon_settlement(1, 1_000);
        assert_eq!((pay, coupon_discount), (1, 0));

        // 0 折扣率（100% 减免）封顶保证实付最低 1 分
        let member = compute_member_discount(10_000, 10_000, 0);
        assert_eq!(member, 9_999);
        let cap_discounted = 10_000i64 - member as i64;
        let (pay, coupon_discount) = compute_coupon_settlement(cap_discounted, 0);
        assert_eq!((pay, coupon_discount), (1, 0));
        assert_eq!(cap_discounted, 1);
    }

    #[test]
    fn points_growth_and_refund_math() {
        // N-02: 实付 80 元、比例 1 → 80 积分、成长值 +80
        assert_eq!(points_for_pay_amount(8_000, 10), 80);
        assert_eq!(growth_for_pay_amount(8_000), 80);
        assert_eq!(growth_for_pay_amount(19_860), 198);
        assert_eq!(points_for_pay_amount(8_000, 5), 40);
        assert_eq!(points_for_pay_amount(9_999, 15), 149);

        // E-08: 退款分两次，累计不超过原返还、全额时补足
        assert_eq!(refund_points_target(4_000, 8_000, 80), 40);
        assert_eq!(refund_points_target(8_000, 8_000, 80), 80);
        // N-15: 退款 200 元，成长值扣回 200
        assert_eq!(refund_growth_target(20_000, 200), 200);
        assert_eq!(refund_growth_target(20_000, 150), 150);
    }

    #[test]
    fn ratio_and_discount_label() {
        assert_eq!(ratio_to_tenths(1.0).unwrap(), 10);
        assert_eq!(ratio_to_tenths(0.5).unwrap(), 5);
        assert_eq!(ratio_to_tenths(0.0).unwrap(), 0);
        assert!(ratio_to_tenths(10.5).is_err());
        assert!(ratio_to_tenths(1.25).is_err());
        assert!(ratio_to_tenths(-0.1).is_err());
        assert_eq!(ratio_from_tenths(15), 1.5);

        assert_eq!(discount_label(10_000), "无折扣");
        assert_eq!(discount_label(9_000), "9 折");
        assert_eq!(discount_label(9_500), "9.5 折");
        assert_eq!(discount_label(8_500), "8.5 折");
    }

    #[test]
    fn sensitive_words_and_jump_validation() {
        assert_eq!(
            scan_sensitive_words("这是违禁词和加微信，违禁词"),
            vec!["违禁词".to_string(), "加微信".to_string()]
        );
        assert!(scan_sensitive_words("正常内容").is_empty());
        assert!(validate_jump("product", "12").is_ok());
        assert!(validate_jump("product", "abc").is_err());
        assert!(validate_jump("category", "0").is_err());
        assert!(validate_jump("page", "home").is_ok());
        assert!(validate_jump("page", "3").is_ok());
        assert!(validate_jump("page", "other").is_err());
        assert!(validate_jump("unknown", "1").is_err());
    }

    #[test]
    fn coupon_state_and_validation() {
        let now = Utc.with_ymd_and_hms(2026, 12, 19, 2, 0, 0).unwrap();
        let from = Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap();
        let to = Utc.with_ymd_and_hms(2026, 12, 31, 15, 59, 59).unwrap();
        assert_eq!(
            coupon_template_state("enabled", "fixed", Some(from), Some(to), now),
            "active"
        );
        assert_eq!(
            coupon_template_state(
                "enabled",
                "fixed",
                Some(to),
                Some(to + Duration::days(1)),
                now
            ),
            "upcoming"
        );
        assert_eq!(
            coupon_template_state("enabled", "fixed", Some(from), Some(from), now),
            "ended"
        );
        assert_eq!(
            coupon_template_state("disabled", "fixed", Some(from), Some(to), now),
            "disabled"
        );
        assert_eq!(effective_coupon_status("unused", from, now), "expired");
        assert_eq!(effective_coupon_status("used", from, now), "used");

        let mut input = CouponTemplateInput {
            name: "满 100 减 10".into(),
            kind: COUPON_TYPE_FULL_REDUCTION.into(),
            amount: 1_000,
            threshold: 10_000,
            valid_type: COUPON_VALID_FIXED.into(),
            valid_from: Some(from),
            valid_to: Some(to),
            valid_days: None,
            total_qty: 1_000,
            per_user_limit: 1,
            status: "enabled".into(),
        };
        assert!(input.validate().is_ok());
        let (from_at, to_at) = input.resolve_instance_validity(now);
        assert_eq!((from_at, to_at), (from, to));
        input.valid_type = COUPON_VALID_RELATIVE.into();
        input.valid_from = None;
        input.valid_to = None;
        input.valid_days = Some(7);
        assert!(input.validate().is_ok());
        let (from_at, to_at) = input.resolve_instance_validity(now);
        assert_eq!((from_at, to_at), (now, now + Duration::days(7)));
    }

    #[test]
    fn shanghai_day_boundaries() {
        let now = Utc.with_ymd_and_hms(2026, 12, 19, 16, 30, 0).unwrap();
        assert_eq!(
            shanghai_date(now),
            NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()
        );
        let start = shanghai_day_start(NaiveDate::from_ymd_opt(2026, 12, 20).unwrap());
        assert_eq!(start, Utc.with_ymd_and_hms(2026, 12, 19, 16, 0, 0).unwrap());
        assert_eq!(
            parse_time_bound(Some("2026-12-20"), false).unwrap(),
            Some(start)
        );
        assert_eq!(
            parse_time_bound(Some("2026-12-20"), true).unwrap(),
            Some(start + Duration::days(1))
        );
    }
}
