//! 07 分析模块数据库行与聚合中间结构。
#![allow(dead_code)]

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::Value;
use sqlx::FromRow;

/// 订单归属范围条件（分类范围按订单中是否存在授权分类商品；仅本人按跟进/发货/操作日志归属）。
pub(crate) fn order_scope_cond(k: usize, c: usize, o: usize) -> String {
    format!(
        "(${k} = 0 \
          OR (${k} = 1 AND EXISTS (SELECT 1 FROM order_item _soi JOIN product _sp ON _sp.id = _soi.spu_id \
                                   WHERE _soi.order_id = o.id AND _sp.category_id = ANY(${c}::bigint[]))) \
          OR (${k} = 2 AND (EXISTS (SELECT 1 FROM shipment _ss WHERE _ss.order_id = o.id AND _ss.shipped_by = ${o}) \
                            OR EXISTS (SELECT 1 FROM order_log _sl WHERE _sl.order_id = o.id AND _sl.operator_id = ${o}))))"
    )
}

/// 商品明细范围条件（分类范围按商品所属分类；仅本人按所属订单归属）。
pub(crate) fn item_scope_cond(k: usize, c: usize, o: usize) -> String {
    format!(
        "(${k} = 0 \
          OR (${k} = 1 AND p.category_id = ANY(${c}::bigint[])) \
          OR (${k} = 2 AND (EXISTS (SELECT 1 FROM shipment _ss WHERE _ss.order_id = o.id AND _ss.shipped_by = ${o}) \
                            OR EXISTS (SELECT 1 FROM order_log _sl WHERE _sl.order_id = o.id AND _sl.operator_id = ${o}))))"
    )
}

#[derive(Debug, Clone, Default)]
pub(crate) struct DayGoodsRow {
    pub goods_id: i64,
    pub name: String,
    pub spu_code: Option<String>,
    pub category_id: Option<i64>,
    pub category_name: Option<String>,
    pub sales_qty: i64,
    pub sales_amount: i64,
    pub refund_amount: i64,
    pub refund_qty: i64,
    pub order_users: i64,
    pub paid_orders: i64,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct DayCategoryRow {
    pub category_id: i64,
    pub sales_qty: i64,
    pub sales_amount: i64,
    pub refund_amount: i64,
    pub refund_qty: i64,
    pub order_users: i64,
    pub paid_orders: i64,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct DayDistributorRow {
    pub distributor_id: i64,
    pub level: i32,
    pub commission: i64,
    pub orders: i64,
    pub settled_amount: i64,
    pub pending_offset: i64,
    pub pending_amount: i64,
    pub reversal_amount: i64,
    pub gmv: i64,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct DayLive {
    pub stat_date: NaiveDate,
    pub gmv: i64,
    pub paid_orders: i64,
    pub refund_amount: i64,
    pub refund_orders: i64,
    pub new_users: i64,
    pub order_users: i64,
    pub commission_l1: i64,
    pub commission_l2: i64,
    pub commission_settled: i64,
    pub commission_pending: i64,
    pub commission_reversal: i64,
    pub commission_pending_offset: i64,
    pub stock_out_qty: i64,
    pub stock_begin: i64,
    pub stock_end: i64,
    pub stock_avg: i64,
    pub user_active: i64,
    pub user_repeat: i64,
    pub new_gmv: i64,
    pub old_gmv: i64,
    pub goods: Vec<DayGoodsRow>,
    pub categories: Vec<DayCategoryRow>,
    pub distributors: Vec<DayDistributorRow>,
}

impl DayLive {
    pub fn commission_total(&self) -> i64 {
        self.commission_settled + self.commission_pending
    }

    pub fn has_data(&self) -> bool {
        self.gmv > 0
            || self.paid_orders > 0
            || self.refund_amount > 0
            || self.refund_orders > 0
            || self.new_users > 0
            || self.order_users > 0
            || self.commission_total() > 0
            || self.commission_reversal > 0
    }
}

#[derive(Debug, Clone, FromRow)]
pub(crate) struct StatDailyRow {
    pub stat_date: NaiveDate,
    pub gmv: i64,
    pub paid_orders: i64,
    pub refund_amount: i64,
    pub refund_orders: i64,
    pub new_users: i64,
    pub order_users: i64,
    pub commission_l1: i64,
    pub commission_l2: i64,
    pub commission_settled: i64,
    pub commission_pending: i64,
    pub commission_reversal: i64,
    pub stock_out_qty: i64,
    pub stock_avg: i64,
    pub stock_begin: i64,
    pub stock_end: i64,
    pub batch_no: String,
    pub cal_version: String,
    pub archived_at: Option<DateTime<Utc>>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub(crate) struct StatGoodsRow {
    pub stat_date: NaiveDate,
    pub goods_id: i64,
    pub sales_qty: i64,
    pub sales_amount: i64,
    pub refund_amount: i64,
    pub refund_qty: i64,
    pub order_users: i64,
    pub paid_orders: i64,
    pub cal_version: String,
    pub archived_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, FromRow)]
pub(crate) struct StatCategoryRow {
    pub stat_date: NaiveDate,
    pub category_id: i64,
    pub sales_qty: i64,
    pub sales_amount: i64,
    pub refund_amount: i64,
    pub refund_qty: i64,
    pub order_users: i64,
    pub paid_orders: i64,
    pub cal_version: String,
    pub archived_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, FromRow)]
pub(crate) struct StatDistributorRow {
    pub stat_date: NaiveDate,
    pub distributor_id: i64,
    pub level: i32,
    pub commission: i64,
    pub orders: i64,
    pub settled_amount: i64,
    pub pending_offset: i64,
    pub pending_amount: i64,
    pub reversal_amount: i64,
    pub gmv: i64,
    pub cal_version: String,
    pub archived_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, FromRow)]
pub(crate) struct StatUserRow {
    pub stat_date: NaiveDate,
    pub new_users: i64,
    pub active_users: i64,
    pub repeat_users: i64,
    pub new_gmv: i64,
    pub old_gmv: i64,
    pub cal_version: String,
    pub archived_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, FromRow)]
pub struct BatchRow {
    pub batch_no: String,
    pub stat_date: NaiveDate,
    pub status: String,
    pub attempts: i32,
    pub error_message: Option<String>,
    pub cal_version: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub(crate) struct ReconciliationRow {
    pub id: i64,
    pub stat_date: NaiveDate,
    pub alerted: bool,
    pub threshold_bps: i32,
    pub max_diff_bps: i32,
    pub detail: Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub(crate) struct ProductInfoRow {
    pub id: i64,
    pub name: String,
    pub spu_code: Option<String>,
    pub category_id: Option<i64>,
    pub category_name: Option<String>,
}

#[derive(Debug, Clone, FromRow)]
pub(crate) struct CategoryNodeRow {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub level: i32,
    pub name: String,
    pub deleted: bool,
}

#[derive(Debug, Clone, FromRow)]
pub(crate) struct DistributorInfoRow {
    pub id: i64,
    pub name: String,
    pub phone_masked: Option<String>,
    pub dist_code: Option<String>,
    pub status: Option<String>,
    pub created_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, FromRow)]
pub(crate) struct ExportTaskRow {
    pub id: i64,
    pub task_no: String,
    pub user_id: i64,
    pub user_name: String,
    pub data_scope: String,
    pub range_start: NaiveDate,
    pub range_end: NaiveDate,
    pub scope_filter: Value,
    pub request_params: Value,
    pub request_hash: String,
    pub idempotency_key: Option<String>,
    pub status: String,
    pub row_count: i64,
    pub file_key: Option<String>,
    pub error_message: Option<String>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub expire_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub(crate) struct RoleScopeRow {
    pub role_id: i64,
    pub role_code: String,
    pub role_name: String,
    pub data_scope: Option<String>,
    pub category_ids: Option<Value>,
    pub updated_by: Option<i64>,
    pub updated_at: Option<DateTime<Utc>>,
}
