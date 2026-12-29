//! 07 数据分析：口径常量、日期/比率工具、权限与 DTO。
//!
//! 口径要点（详见 TECH.md 17 小节）：
//! - 时区固定 Asia/Shanghai（+08:00，无夏令时）；金额统一整数分，比率统一万分比整数。
//! - GMV 取支付成功订单实付金额（按支付时间归日，含运费）；未支付/未支付取消订单不计。
//! - 退款按退款成功时间归日；GMV 与退款分列，净 GMV = GMV - 退款额。
//! - 佣金支出 = 已入账净额 + 待结算净额；退款回冲单列，待抵扣（pending_offset）不重复计入。
//! - 库存周转 = 周期内出库数量 ÷ 平均库存，平均库存 = (期初 + 期末) ÷ 2。

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::product::AppError;

pub const PERM_ANALYTICS_READ: &str = "analytics:read";
pub const PERM_ANALYTICS_EXPORT: &str = "analytics:export";
pub const PERM_ROLE_WRITE: &str = "role:write";

/// 当前统计数据口径版本。历史汇总行保留各自版本，不因版本升级自动重算。
pub const CAL_VERSION: &str = "v1";
pub const MAX_RANGE_DAYS: i64 = 366;
pub const MAX_EXPORT_ROWS: i64 = 100_000;
pub const MAX_CONCURRENT_EXPORTS: i64 = 3;
pub const EXPORT_TTL_DAYS: i64 = 7;
pub const EXPORT_URL_TTL_SECONDS: i64 = 600;
pub const EXPORT_DEDUP_WINDOW_SECONDS: i64 = 30;
pub const STAT_RETENTION_DAYS: i64 = 3 * 365;
pub const CACHE_TTL_SECONDS: u64 = 300;
pub const QUERY_TIMEOUT_MS: u64 = 8_000;
pub const STOCK_TURNOVER_DAYS: i64 = 14;
pub const RECONCILE_THRESHOLD_BPS: i64 = 50;
pub const DEFAULT_PAGE_SIZE: u32 = 20;
pub const MAX_PAGE_SIZE: u32 = 100;
pub const PAGE_MAX_ROWS: i64 = 100_000;
pub const ETL_MAX_RETRY_ATTEMPTS: u32 = 3;

pub const SCOPE_ALL_LABEL: &str = "全部";
pub const SCOPE_CATEGORY_LABEL: &str = "指定分类";
pub const SCOPE_SELF_LABEL: &str = "仅本人";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataScopeKind {
    All,
    Category,
    #[serde(rename = "self")]
    SelfOnly,
}

impl DataScopeKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Category => "category",
            Self::SelfOnly => "self",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::All => SCOPE_ALL_LABEL,
            Self::Category => SCOPE_CATEGORY_LABEL,
            Self::SelfOnly => SCOPE_SELF_LABEL,
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "all" => Some(Self::All),
            "category" => Some(Self::Category),
            "self" => Some(Self::SelfOnly),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeFilter {
    pub kind: DataScopeKind,
    pub category_ids: Vec<i64>,
    pub operator_id: Option<i64>,
}

impl ScopeFilter {
    pub fn all() -> Self {
        Self {
            kind: DataScopeKind::All,
            category_ids: Vec::new(),
            operator_id: None,
        }
    }

    pub fn categories(mut ids: Vec<i64>) -> Self {
        ids.sort_unstable();
        ids.dedup();
        Self {
            kind: DataScopeKind::Category,
            category_ids: ids,
            operator_id: None,
        }
    }

    pub fn self_only(operator_id: i64) -> Self {
        Self {
            kind: DataScopeKind::SelfOnly,
            category_ids: Vec::new(),
            operator_id: Some(operator_id),
        }
    }

    pub fn label(&self) -> &'static str {
        self.kind.label()
    }

    pub fn is_locked(&self) -> bool {
        self.kind != DataScopeKind::All
    }

    pub fn to_json(&self) -> Value {
        match self.kind {
            DataScopeKind::All => json!({ "kind": "all" }),
            DataScopeKind::Category => {
                json!({ "kind": "category", "category_ids": self.category_ids })
            }
            DataScopeKind::SelfOnly => {
                json!({ "kind": "self", "operator_id": self.operator_id })
            }
        }
    }

    pub fn from_json(value: &Value) -> Result<Self, AppError> {
        let kind_raw = value.get("kind").and_then(Value::as_str).unwrap_or("all");
        match DataScopeKind::parse(kind_raw) {
            Some(DataScopeKind::All) => Ok(Self::all()),
            Some(DataScopeKind::Category) => {
                let ids = value
                    .get("category_ids")
                    .and_then(Value::as_array)
                    .map(|items| items.iter().filter_map(Value::as_i64).collect::<Vec<_>>())
                    .unwrap_or_default();
                if ids.is_empty() {
                    return Err(AppError::bad_request(
                        "SCOPE_CATEGORY_REQUIRED",
                        "指定分类数据范围必须配置分类",
                    ));
                }
                Ok(Self::categories(ids))
            }
            Some(DataScopeKind::SelfOnly) => {
                let operator_id = value
                    .get("operator_id")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| AppError::internal("scope_filter 缺少 operator_id"))?;
                Ok(Self::self_only(operator_id))
            }
            None => Err(AppError::bad_request(
                "SCOPE_INVALID",
                "数据范围取值仅支持 all / category / self",
            )),
        }
    }
}

/// 当日指标 5 分钟缓存契约：只做读加速，不参与口径计算，故障时调用方降级直读。
#[async_trait::async_trait]
pub trait AnalyticsCache: Send + Sync {
    async fn get(&self, key: &str) -> Result<Option<String>, String>;
    async fn set(&self, key: &str, value: &str, ttl_seconds: u64) -> Result<(), String>;
    async fn del(&self, keys: &[String]) -> Result<(), String>;
}

/// 跑批失败与对账差异告警契约（生产写 tracing 告警，测试注入替身断言）。
pub trait AnalyticsAlertGateway: Send + Sync {
    fn batch_failed(&self, stat_date: NaiveDate, attempts: u32, error: &str);
    fn reconciliation_alert(&self, stat_date: NaiveDate, max_diff_bps: i64, detail: &Value);
}

#[derive(Debug, Clone)]
pub struct AdminAnalyticsActor {
    pub operator_id: i64,
    pub operator_name: String,
    pub role_id: i64,
    pub role_name: String,
    pub is_super: bool,
    pub can_read: bool,
    pub can_export: bool,
    pub can_role_write: bool,
}

impl AdminAnalyticsActor {
    pub fn has_read(&self) -> bool {
        self.is_super || self.can_read
    }

    pub fn has_export(&self) -> bool {
        self.is_super || self.can_export
    }

    pub fn has_role_write(&self) -> bool {
        self.is_super || self.can_role_write
    }
}

// ---------------- 日期 / 比率 ----------------

pub fn shanghai_offset() -> FixedOffset {
    FixedOffset::east_opt(8 * 3600).expect("valid +08:00 offset")
}

pub fn shanghai_today(now: DateTime<Utc>) -> NaiveDate {
    now.with_timezone(&shanghai_offset()).date_naive()
}

pub fn shanghai_date(ts: DateTime<Utc>) -> NaiveDate {
    shanghai_today(ts)
}

pub fn shanghai_local(ts: DateTime<Utc>) -> DateTime<FixedOffset> {
    ts.with_timezone(&shanghai_offset())
}

pub fn shanghai_time_label(ts: DateTime<Utc>) -> String {
    crate::time::format_beijing_datetime(ts)
}

/// 自然日边界：Asia/Shanghai 00:00 至次日 00:00（左闭右开，UTC）。
pub fn day_bounds_utc(date: NaiveDate) -> (DateTime<Utc>, DateTime<Utc>) {
    let offset = shanghai_offset();
    let start = offset
        .from_local_datetime(&date.and_hms_opt(0, 0, 0).expect("midnight"))
        .single()
        .expect("unambiguous shanghai midnight")
        .with_timezone(&Utc);
    let next = date + Duration::days(1);
    let end = offset
        .from_local_datetime(&next.and_hms_opt(0, 0, 0).expect("midnight"))
        .single()
        .expect("unambiguous shanghai midnight")
        .with_timezone(&Utc);
    (start, end)
}

/// 自然日所属自然月的起止边界（Asia/Shanghai，左闭右开）。
pub fn month_bounds_dates(date: NaiveDate) -> (NaiveDate, NaiveDate) {
    let first = NaiveDate::from_ymd_opt(date.year(), date.month(), 1).expect("month first day");
    let (next_year, next_month) = if date.month() == 12 {
        (date.year() + 1, 1)
    } else {
        (date.year(), date.month() + 1)
    };
    let next_first =
        NaiveDate::from_ymd_opt(next_year, next_month, 1).expect("next month first day");
    (first, next_first - Duration::days(1))
}

/// 下次北京时间 02:30（若当前已过则顺延到次日）。
pub fn next_shanghai_0230(now: DateTime<Utc>) -> DateTime<Utc> {
    let local = shanghai_local(now);
    let today = local.date_naive();
    let candidate = shanghai_offset()
        .from_local_datetime(&today.and_hms_opt(2, 30, 0).expect("02:30"))
        .single()
        .expect("unambiguous")
        .with_timezone(&Utc);
    if candidate > now {
        candidate
    } else {
        candidate + Duration::days(1)
    }
}

/// 当前时点应已完成汇总的最新自然日：02:30 前为前日，之后为昨日。
pub fn expected_latest_stat_date(now: DateTime<Utc>) -> NaiveDate {
    let local = shanghai_local(now);
    let today = local.date_naive();
    let minutes = local
        .time()
        .format("%H%M")
        .to_string()
        .parse::<u32>()
        .unwrap_or(0);
    if minutes >= 230 {
        today - Duration::days(1)
    } else {
        today - Duration::days(2)
    }
}

pub fn batch_no_for_date(date: NaiveDate) -> String {
    date.format("%Y%m%d").to_string()
}

pub fn parse_date_param(
    raw: Option<&str>,
    field: &str,
    default: NaiveDate,
) -> Result<NaiveDate, AppError> {
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(default),
        Some(text) => NaiveDate::parse_from_str(text, "%Y-%m-%d")
            .map_err(|_| AppError::validation(field, format!("{field} 需为 YYYY-MM-DD 日期"))),
    }
}

pub fn validate_range(start: NaiveDate, end: NaiveDate) -> Result<i64, AppError> {
    if end < start {
        return Err(AppError::new(
            crate::product::ErrorKind::BadRequest,
            "RANGE_INVALID",
            "开始日期不能晚于结束日期",
        )
        .with_field("start"));
    }
    let days = (end - start).num_days() + 1;
    if days > MAX_RANGE_DAYS {
        return Err(AppError::new(
            crate::product::ErrorKind::BadRequest,
            "RANGE_TOO_LONG",
            format!("查询时间跨度最大 {MAX_RANGE_DAYS} 天，请缩小时间范围"),
        )
        .with_field("end")
        .with_details(json!({ "max_days": MAX_RANGE_DAYS, "days": days })));
    }
    Ok(days)
}

pub fn enumerate_dates(start: NaiveDate, end: NaiveDate) -> Vec<NaiveDate> {
    let mut dates = Vec::new();
    let mut cursor = start;
    while cursor <= end {
        dates.push(cursor);
        cursor += Duration::days(1);
    }
    dates
}

/// 四舍五入（远离零）整数除法；分母必须为正。
pub fn round_div(numerator: i128, denominator: i128) -> i128 {
    if denominator == 0 {
        return 0;
    }
    let negative = (numerator < 0) ^ (denominator < 0);
    let n = numerator.abs();
    let d = denominator.abs();
    let quotient = (n + d / 2) / d;
    if negative {
        -quotient
    } else {
        quotient
    }
}

pub fn ratio_bps(numerator: i64, denominator: i64) -> Option<i64> {
    if denominator == 0 {
        None
    } else {
        Some(round_div(numerator as i128 * 10_000, denominator as i128) as i64)
    }
}

pub fn avg_cents(amount: i64, count: i64) -> Option<i64> {
    if count <= 0 {
        None
    } else {
        Some(round_div(amount as i128, count as i128) as i64)
    }
}

pub fn change_rate_bps(current: Option<i64>, previous: Option<i64>) -> Option<i64> {
    let (c, p) = (current?, previous?);
    if p == 0 {
        None
    } else {
        Some(round_div((c - p) as i128 * 10_000, p as i128) as i64)
    }
}

pub fn direction_of(current: Option<i64>, previous: Option<i64>) -> Option<String> {
    let (c, p) = (current?, previous?);
    if c > p {
        Some("up".to_string())
    } else if c < p {
        Some("down".to_string())
    } else {
        Some("flat".to_string())
    }
}

/// 按权重比例分配整数总额，使用最大余数法确保分配之和严格等于总额。
pub fn allocate_proportional(total: i64, weights: &[i64]) -> Vec<i64> {
    if weights.is_empty() {
        return Vec::new();
    }
    let weight_sum: i64 = weights.iter().map(|w| (*w).max(0)).sum();
    if weight_sum <= 0 {
        let base = total / weights.len() as i64;
        let remainder = total - base * weights.len() as i64;
        return weights
            .iter()
            .enumerate()
            .map(|(index, _)| base + if (index as i64) < remainder { 1 } else { 0 })
            .collect();
    }
    let mut allocated: Vec<i64> = Vec::with_capacity(weights.len());
    let mut remainders: Vec<(usize, i64)> = Vec::with_capacity(weights.len());
    let mut assigned = 0i64;
    for (index, weight) in weights.iter().enumerate() {
        let weight = (*weight).max(0) as i128;
        let exact = total as i128 * weight;
        let floor = (exact / weight_sum as i128) as i64;
        let remainder = (exact % weight_sum as i128) as i64;
        allocated.push(floor);
        assigned += floor;
        remainders.push((index, remainder));
    }
    let mut left = total - assigned;
    remainders.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    for (index, _) in remainders {
        if left <= 0 {
            break;
        }
        allocated[index] += 1;
        left -= 1;
    }
    allocated
}

// ---------------- 定义说明 ----------------

pub fn metric_definitions() -> Vec<MetricDefinition> {
    vec![
        def("gmv", "GMV", "支付成功订单实付金额合计（分），按支付时间归日；未支付与未支付取消订单不计"),
        def("paid_orders", "支付订单数", "支付成功订单数，按支付时间归日；同一订单只计 1 次"),
        def("avg_order_amount", "客单价", "GMV ÷ 支付订单数，四舍五入到分"),
        def("net_gmv", "净 GMV", "GMV - 退款金额，GMV 与退款分列不混计"),
        def("refund_amount", "退款金额", "退款成功记录金额合计（分），按退款成功时间归日"),
        def("refund_rate", "退款率", "退款金额 ÷ GMV；商品/分类维度为维度退款额 ÷ 维度销售额"),
        def("new_users", "新增用户", "自然日内注册用户数，与 02 用户表注册时间一致"),
        def("order_users", "下单用户数", "自然日内下单的去重用户数，同一用户当日多次下单计 1；仅注册未下单不计入"),
        def("conversion_rate", "下单转化率", "支付订单数 ÷ 下单用户数"),
        def("commission", "佣金支出", "已入账净额 + 待结算净额；退款回冲单列；待抵扣不重复计入，与 04 余额口径一致"),
        def("stock_turnover", "库存周转", "统计周期内出库数量 ÷ 平均库存；平均库存 =（期初库存 + 期末库存）÷ 2，折算周转天数 = 周期天数 ÷ 周转率"),
        def("new_customer", "新客", "本期首次支付成功的用户；注册未支付不算新客"),
        def("old_customer", "老客", "本期之前已有支付成功订单、且本期有支付的用户"),
        def("repeat_rate", "复购率", "期内支付满 2 次的用户 ÷ 期内支付用户数"),
        def("dedup_rules", "去重规则", "订单按订单号、用户按 user_id、商品按 goods_id、分类按 category_id、分销员按 distributor_id + level 去重；退款按退款单统计单数"),
    ]
}

fn def(code: &str, name: &str, definition: &str) -> MetricDefinition {
    MetricDefinition {
        code: code.to_string(),
        name: name.to_string(),
        definition: definition.to_string(),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricDefinition {
    pub code: String,
    pub name: String,
    pub definition: String,
}

// ---------------- 通用查询参数 ----------------

#[derive(Debug, Clone, Deserialize, Default)]
pub struct RangeQuery {
    pub start: Option<String>,
    pub end: Option<String>,
    pub scope: Option<String>,
    pub compare: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PagedQuery {
    pub start: Option<String>,
    pub end: Option<String>,
    pub scope: Option<String>,
    pub page: Option<u32>,
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct GoodsQuery {
    pub start: Option<String>,
    pub end: Option<String>,
    pub scope: Option<String>,
    pub category_id: Option<i64>,
    pub keyword: Option<String>,
    pub sort: Option<String>,
    pub order: Option<String>,
    pub page: Option<u32>,
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct CategoryQuery {
    pub start: Option<String>,
    pub end: Option<String>,
    pub scope: Option<String>,
    pub level: Option<i32>,
    pub parent_id: Option<i64>,
    pub keyword: Option<String>,
    pub sort: Option<String>,
    pub order: Option<String>,
    pub page: Option<u32>,
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct DistributorQuery {
    pub start: Option<String>,
    pub end: Option<String>,
    pub scope: Option<String>,
    pub keyword: Option<String>,
    pub top_limit: Option<u32>,
    pub page: Option<u32>,
    pub page_size: Option<u32>,
}

// ---------------- 通用视图 ----------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RangeView {
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub days: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheView {
    pub hit: bool,
    pub ttl_seconds: u64,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub refreshed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MissingDayView {
    pub date: NaiveDate,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FreshnessView {
    /// today_cache / summary / mixed / delayed
    pub status: String,
    pub status_label: String,
    pub cache_mode: String,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub data_updated_to: Option<DateTime<Utc>>,
    pub data_updated_to_label: Option<String>,
    pub batch_no: Option<String>,
    pub batch_date: Option<NaiveDate>,
    pub delayed: bool,
    pub retry_count: i64,
    pub delay_message: Option<String>,
    pub partial_missing: bool,
    pub missing_dates: Vec<NaiveDate>,
    pub missing_notice: Option<String>,
    pub archived: bool,
    pub archived_dates: Vec<NaiveDate>,
    pub cal_version: String,
    pub cal_versions: Vec<String>,
    pub legacy_cal_version: bool,
    pub cache: CacheView,
    pub reconciliation_alerted: bool,
    pub reconciliation_message: Option<String>,
    pub message: Option<String>,
}

impl FreshnessView {
    pub fn cal_version_list(&self) -> Vec<String> {
        self.cal_versions.clone()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReconciliationItem {
    pub metric: String,
    pub stat_value: i64,
    pub live_value: i64,
    pub diff_bps: i64,
    pub exceeded: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReconciliationView {
    pub alerted: bool,
    pub threshold_bps: i64,
    pub max_diff_bps: i64,
    pub stat_date: Option<NaiveDate>,
    pub items: Vec<ReconciliationItem>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricCompare {
    pub current: Option<i64>,
    pub previous: Option<i64>,
    pub delta: Option<i64>,
    pub change_rate_bps: Option<i64>,
    /// 比率型指标（万分比）的百分点差，等于当前 bps - 上期 bps。
    pub change_pp_bps: Option<i64>,
    pub direction: Option<String>,
}

impl MetricCompare {
    pub fn amount(current: Option<i64>, previous: Option<i64>) -> Self {
        let delta = match (current, previous) {
            (Some(c), Some(p)) => Some(c - p),
            _ => None,
        };
        Self {
            current,
            previous,
            delta,
            change_rate_bps: change_rate_bps(current, previous),
            change_pp_bps: None,
            direction: direction_of(current, previous),
        }
    }

    pub fn rate(current: Option<i64>, previous: Option<i64>) -> Self {
        let delta = match (current, previous) {
            (Some(c), Some(p)) => Some(c - p),
            _ => None,
        };
        Self {
            current,
            previous,
            delta,
            change_rate_bps: change_rate_bps(current, previous),
            change_pp_bps: delta,
            direction: direction_of(current, previous),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverviewMetrics {
    pub gmv: Option<i64>,
    pub paid_orders: Option<i64>,
    pub avg_order_amount: Option<i64>,
    pub refund_amount: Option<i64>,
    pub refund_rate_bps: Option<i64>,
    pub refund_orders: Option<i64>,
    pub net_gmv: Option<i64>,
    pub new_users: Option<i64>,
    pub order_users: Option<i64>,
    pub conversion_rate_bps: Option<i64>,
    pub commission_l1: Option<i64>,
    pub commission_l2: Option<i64>,
    pub commission_total: Option<i64>,
    pub commission_settled: Option<i64>,
    pub commission_pending: Option<i64>,
    pub commission_reversal: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverviewComparison {
    pub gmv: MetricCompare,
    pub paid_orders: MetricCompare,
    pub avg_order_amount: MetricCompare,
    pub net_gmv: MetricCompare,
    pub refund_amount: MetricCompare,
    pub refund_rate: MetricCompare,
    pub new_users: MetricCompare,
    pub conversion_rate: MetricCompare,
    pub commission_total: MetricCompare,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrendPoint {
    pub date: NaiveDate,
    pub gmv: Option<i64>,
    pub refund_amount: Option<i64>,
    pub net_gmv: Option<i64>,
    pub paid_orders: Option<i64>,
    pub refund_orders: Option<i64>,
    pub new_users: Option<i64>,
    pub has_data: bool,
    pub missing: bool,
    pub archived: bool,
    pub cal_version: Option<String>,
    pub batch_no: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockTurnoverView {
    pub available: bool,
    pub period_days: i64,
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub out_qty: i64,
    pub begin_stock: i64,
    pub end_stock: i64,
    pub avg_stock: i64,
    /// 周转率 = 出库数量 ÷ 平均库存，万分比。
    pub turnover_ratio_bps: Option<i64>,
    /// 周转天数 = 周期天数 ÷ 周转率，万分比（184000 = 18.40 天）。
    pub turnover_days_bps: Option<i64>,
    pub label: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverviewResponse {
    pub scope: String,
    pub scope_label: String,
    pub scope_locked: bool,
    pub scope_category_ids: Vec<i64>,
    pub range: RangeView,
    pub compare_range: Option<RangeView>,
    pub metrics: OverviewMetrics,
    pub comparison: Option<OverviewComparison>,
    pub trend: Vec<TrendPoint>,
    pub stock_turnover: StockTurnoverView,
    pub freshness: FreshnessView,
    pub reconciliation: ReconciliationView,
    pub empty: bool,
    pub degraded: bool,
    pub degradation_tip: Option<String>,
    pub cal_version: String,
    pub cal_versions: Vec<String>,
    pub legacy_cal_version: bool,
    pub definitions: Vec<MetricDefinition>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub generated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoodsItem {
    pub goods_id: i64,
    pub name: String,
    pub spu_code: Option<String>,
    pub category_id: Option<i64>,
    pub category_name: Option<String>,
    pub sales_qty: i64,
    pub sales_amount: i64,
    pub refund_amount: i64,
    pub refund_qty: i64,
    pub refund_rate_bps: Option<i64>,
    pub order_users: i64,
    pub paid_orders: i64,
    pub conversion_rate_bps: Option<i64>,
    pub has_data: bool,
    pub archived: bool,
    pub cal_versions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoodsListResponse {
    pub scope: String,
    pub scope_label: String,
    pub scope_locked: bool,
    pub scope_category_ids: Vec<i64>,
    pub range: RangeView,
    pub items: Vec<GoodsItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
    pub sort: String,
    pub order: String,
    pub empty: bool,
    pub freshness: FreshnessView,
    pub degraded: bool,
    pub degradation_tip: Option<String>,
    pub definitions: Vec<MetricDefinition>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoryItem {
    pub category_id: i64,
    pub name: String,
    pub level: i32,
    pub parent_id: Option<i64>,
    pub sub_category_count: i64,
    pub goods_count: i64,
    pub sales_qty: i64,
    pub sales_amount: i64,
    pub refund_amount: i64,
    pub refund_qty: i64,
    pub refund_rate_bps: Option<i64>,
    pub order_users: i64,
    pub paid_orders: i64,
    pub conversion_rate_bps: Option<i64>,
    pub has_data: bool,
    pub archived: bool,
    pub cal_versions: Vec<String>,
    pub scope_limited: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoryListResponse {
    pub scope: String,
    pub scope_label: String,
    pub scope_locked: bool,
    pub scope_category_ids: Vec<i64>,
    pub range: RangeView,
    pub level: i32,
    pub parent_id: Option<i64>,
    pub items: Vec<CategoryItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
    pub sort: String,
    pub order: String,
    pub empty: bool,
    pub freshness: FreshnessView,
    pub degraded: bool,
    pub degradation_tip: Option<String>,
    pub definitions: Vec<MetricDefinition>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistributorSummary {
    pub distributor_total: i64,
    pub distributor_new: i64,
    pub commission_l1: i64,
    pub commission_l2: i64,
    pub commission_total: i64,
    pub settled_amount: i64,
    pub pending_amount: i64,
    pub pending_offset: i64,
    pub reversal_amount: i64,
    pub orders: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistributorTopItem {
    pub rank: usize,
    pub distributor_id: i64,
    pub name: String,
    pub phone_masked: Option<String>,
    pub dist_code: Option<String>,
    pub commission: i64,
    pub orders: i64,
    pub avg_order_amount: Option<i64>,
    pub settled_amount: i64,
    pub pending_amount: i64,
    pub reversal_amount: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistributorItem {
    pub distributor_id: i64,
    pub name: String,
    pub phone_masked: Option<String>,
    pub dist_code: Option<String>,
    pub levels: Vec<i32>,
    pub commission: i64,
    pub settled_amount: i64,
    pub pending_amount: i64,
    pub pending_offset: i64,
    pub reversal_amount: i64,
    pub orders: i64,
    pub gmv: i64,
    pub avg_order_amount: Option<i64>,
    pub has_data: bool,
    pub archived: bool,
    pub cal_versions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistributorTrendPoint {
    pub date: NaiveDate,
    pub commission_l1: i64,
    pub commission_l2: i64,
    pub commission_total: i64,
    pub settled_amount: i64,
    pub pending_amount: i64,
    pub reversal_amount: i64,
    pub has_data: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistributorListResponse {
    pub scope: String,
    pub scope_label: String,
    pub scope_locked: bool,
    pub scope_category_ids: Vec<i64>,
    pub range: RangeView,
    pub summary: DistributorSummary,
    pub top: Vec<DistributorTopItem>,
    pub items: Vec<DistributorItem>,
    pub trend: Vec<DistributorTrendPoint>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
    pub empty: bool,
    pub freshness: FreshnessView,
    pub degraded: bool,
    pub degradation_tip: Option<String>,
    pub definitions: Vec<MetricDefinition>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserSegment {
    pub segment: String,
    pub label: String,
    pub definition: String,
    pub paying_users: i64,
    pub paid_orders: i64,
    pub repeat_users: i64,
    pub repeat_rate_bps: Option<i64>,
    pub gmv: i64,
    pub avg_order_amount: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserNewTrendPoint {
    pub date: NaiveDate,
    pub new_users: i64,
    pub has_data: bool,
    pub archived: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserSummary {
    pub new_users: i64,
    pub paying_users: i64,
    pub new_customers: i64,
    pub old_customers: i64,
    pub repeat_users: i64,
    pub repeat_rate_bps: Option<i64>,
    pub paid_orders: i64,
    pub gmv: i64,
    pub avg_order_amount: Option<i64>,
    pub new_orders: i64,
    pub old_orders: i64,
    pub new_gmv: i64,
    pub old_gmv: i64,
    pub new_avg_order_amount: Option<i64>,
    pub old_avg_order_amount: Option<i64>,
    pub new_gmv_ratio_bps: Option<i64>,
    pub old_gmv_ratio_bps: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserComposition {
    pub by: String,
    pub new_gmv: i64,
    pub old_gmv: i64,
    pub new_ratio_bps: Option<i64>,
    pub old_ratio_bps: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserAnalyticsResponse {
    pub scope: String,
    pub scope_label: String,
    pub scope_locked: bool,
    pub scope_category_ids: Vec<i64>,
    pub range: RangeView,
    pub summary: UserSummary,
    pub composition: UserComposition,
    pub segments: Vec<UserSegment>,
    pub new_users_trend: Vec<UserNewTrendPoint>,
    pub freshness: FreshnessView,
    pub reconciliation_with_user_table: bool,
    pub degraded: bool,
    pub degradation_tip: Option<String>,
    pub definitions: Vec<MetricDefinition>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaResponse {
    pub scope: String,
    pub scope_label: String,
    pub scope_locked: bool,
    pub scope_category_ids: Vec<i64>,
    pub range: RangeView,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub data_updated_to: Option<DateTime<Utc>>,
    pub data_updated_to_label: Option<String>,
    pub last_batch_no: Option<String>,
    pub last_batch_date: Option<NaiveDate>,
    pub batch_status: String,
    pub batch_error: Option<String>,
    pub delayed: bool,
    pub retry_count: i64,
    pub status_label: String,
    pub delay_message: Option<String>,
    pub missing_dates: Vec<NaiveDate>,
    pub partial_missing: bool,
    pub archived_dates: Vec<NaiveDate>,
    pub archive_cutoff_date: NaiveDate,
    pub cal_version: String,
    pub cal_versions: Vec<String>,
    pub legacy_cal_version: bool,
    pub cache: CacheView,
    pub reconciliation: ReconciliationView,
    pub retention: Value,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub server_time: DateTime<Utc>,
    pub notes: Vec<String>,
    pub definitions: Vec<MetricDefinition>,
}

// ---------------- 导出 ----------------

#[derive(Debug, Clone, Deserialize, Default)]
pub struct ExportCreateRequest {
    pub data_scope: Option<String>,
    pub start: Option<String>,
    pub end: Option<String>,
    #[serde(alias = "range_start")]
    pub range_start: Option<String>,
    #[serde(alias = "range_end")]
    pub range_end: Option<String>,
    pub scope: Option<String>,
    pub category_id: Option<i64>,
    pub keyword: Option<String>,
    pub sort: Option<String>,
    pub order: Option<String>,
    pub idempotency_key: Option<String>,
    #[serde(default)]
    pub filters: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportTaskView {
    pub id: i64,
    pub task_no: String,
    pub user_id: i64,
    pub user_name: String,
    pub data_scope: String,
    pub data_scope_label: String,
    pub scope_filter: Value,
    pub range_start: NaiveDate,
    pub range_end: NaiveDate,
    pub status: String,
    pub status_label: String,
    pub row_count: i64,
    pub file_key: Option<String>,
    pub error_message: Option<String>,
    pub request_params: Value,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub started_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub finished_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub expire_at: Option<DateTime<Utc>>,
    pub downloadable: bool,
    pub expired: bool,
    pub retryable: bool,
    pub idempotent: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportListResponse {
    pub items: Vec<ExportTaskView>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
    pub active_count: i64,
    pub concurrency_limit: i64,
    pub row_limit: i64,
    pub file_ttl_days: i64,
    pub download_url_ttl_seconds: i64,
    pub counts: BTreeMap<String, i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportUrlResponse {
    pub export_id: i64,
    pub task_no: String,
    pub url: String,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub expires_at: DateTime<Utc>,
    pub expires_in_seconds: i64,
    pub filename: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportDownload {
    pub filename: String,
    pub content_type: String,
    pub content: String,
    pub task_no: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportListQuery {
    pub status: Option<String>,
    pub data_scope: Option<String>,
    pub keyword: Option<String>,
    pub page: Option<u32>,
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportDownloadQuery {
    pub token: Option<String>,
    pub expires: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoleScopeView {
    pub role_id: i64,
    pub role_code: String,
    pub role_name: String,
    pub data_scope: String,
    pub data_scope_label: String,
    pub category_ids: Vec<i64>,
    pub locked: bool,
    pub configured: bool,
    pub updated_by: Option<i64>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoleScopeListResponse {
    pub items: Vec<RoleScopeView>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoleScopeUpdateResponse {
    pub role: RoleScopeView,
    pub changed: bool,
    pub before_scope: String,
    pub before_category_ids: Vec<i64>,
}

pub fn data_scope_label(scope: &str) -> &'static str {
    match scope {
        "overview" => "经营总览",
        "goods" => "商品分析",
        "category" => "分类分析",
        "distributor" => "分销分析",
        "user" => "用户分析",
        _ => "未知",
    }
}

pub fn export_status_label(status: &str) -> &'static str {
    match status {
        "queued" => "排队中",
        "running" => "生成中",
        "success" => "已完成",
        "failed" => "失败",
        "expired" => "已过期",
        _ => "未知",
    }
}

pub fn valid_export_scope(raw: &str) -> bool {
    matches!(
        raw,
        "overview" | "goods" | "category" | "distributor" | "user"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shanghai_day_bounds_are_fixed_utc_plus_eight() {
        let date = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
        let (start, end) = day_bounds_utc(date);
        assert_eq!(start.to_rfc3339(), "2026-12-18T16:00:00+00:00");
        assert_eq!(end.to_rfc3339(), "2026-12-19T16:00:00+00:00");
        assert_eq!(
            shanghai_date(start - Duration::seconds(1)),
            NaiveDate::from_ymd_opt(2026, 12, 18).unwrap()
        );
        assert_eq!(shanghai_date(start), date);
        assert_eq!(shanghai_date(end - Duration::seconds(1)), date);
        assert_eq!(
            shanghai_date(end),
            NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()
        );
    }

    #[test]
    fn natural_month_boundaries_work_across_year() {
        let date = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
        let (start, end) = month_bounds_dates(date);
        assert_eq!(start, NaiveDate::from_ymd_opt(2026, 12, 1).unwrap());
        assert_eq!(end, NaiveDate::from_ymd_opt(2026, 12, 31).unwrap());
    }

    #[test]
    fn range_validation_rejects_reversed_and_overlong() {
        let start = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        let err = validate_range(start, end).unwrap_err();
        assert_eq!(err.code, "RANGE_TOO_LONG");
        assert_eq!(
            validate_range(end, start).unwrap_err().code,
            "RANGE_INVALID"
        );
        let same = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
        assert_eq!(validate_range(same, same).unwrap(), 1);
        let y2026_start = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let y2026_end = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        assert_eq!(validate_range(y2026_start, y2026_end).unwrap(), 365);
    }

    #[test]
    fn rate_and_average_rounding_is_half_up() {
        assert_eq!(ratio_bps(800, 1000), Some(8000));
        assert_eq!(ratio_bps(12345, 100000), Some(1235));
        assert_eq!(ratio_bps(1, 0), None);
        assert_eq!(avg_cents(100_000_000, 800), Some(125_000));
        assert_eq!(avg_cents(100, 3), Some(33));
        assert_eq!(avg_cents(101, 2), Some(51));
        assert_eq!(change_rate_bps(Some(216), Some(200)), Some(800));
        assert_eq!(change_rate_bps(Some(100), Some(0)), None);
    }

    #[test]
    fn proportional_allocation_preserves_total() {
        let allocated = allocate_proportional(100, &[1, 1, 1]);
        assert_eq!(allocated.iter().sum::<i64>(), 100);
        assert_eq!(allocated, vec![34, 33, 33]);
        let allocated = allocate_proportional(50, &[300, 700]);
        assert_eq!(allocated, vec![15, 35]);
        let allocated = allocate_proportional(7, &[0, 0]);
        assert_eq!(allocated.iter().sum::<i64>(), 7);
    }

    #[test]
    fn expected_latest_stat_date_respects_0230_boundary() {
        let before = Utc.with_ymd_and_hms(2026, 12, 18, 18, 29, 0).unwrap(); // 02:29 Shanghai 12-19
        let after = Utc.with_ymd_and_hms(2026, 12, 18, 18, 30, 0).unwrap(); // 02:30 Shanghai 12-19
        assert_eq!(
            expected_latest_stat_date(before),
            NaiveDate::from_ymd_opt(2026, 12, 17).unwrap()
        );
        assert_eq!(
            expected_latest_stat_date(after),
            NaiveDate::from_ymd_opt(2026, 12, 18).unwrap()
        );
    }

    #[test]
    fn scope_filter_json_roundtrip() {
        let all = ScopeFilter::all();
        assert_eq!(ScopeFilter::from_json(&all.to_json()).unwrap(), all);
        let category = ScopeFilter::categories(vec![3, 1, 3]);
        assert_eq!(category.category_ids, vec![1, 3]);
        assert_eq!(
            ScopeFilter::from_json(&category.to_json()).unwrap(),
            category
        );
        let own = ScopeFilter::self_only(9);
        assert_eq!(ScopeFilter::from_json(&own.to_json()).unwrap(), own);
    }
}
