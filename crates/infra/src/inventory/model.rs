use chrono::{DateTime, Utc};
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow)]
pub struct BalanceRow {
    pub sku_id: i64,
    pub on_hand: i32,
    pub locked: i32,
    pub version: i32,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct LedgerRow {
    pub id: i64,
    pub sku_id: i64,
    pub biz_type: String,
    pub change_qty: i32,
    pub on_hand_before: i32,
    pub on_hand_after: i32,
    pub locked_before: i32,
    pub locked_after: i32,
    pub doc_type: String,
    pub doc_no: String,
    pub idempotency_key: String,
    pub operator_id: Option<i64>,
    pub operator_name: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct LedgerJoinRow {
    pub id: i64,
    pub sku_id: i64,
    pub sku_code: Option<String>,
    pub product_name: Option<String>,
    pub spec_text: Option<String>,
    pub biz_type: String,
    pub change_qty: i32,
    pub on_hand_before: i32,
    pub on_hand_after: i32,
    pub locked_before: i32,
    pub locked_after: i32,
    pub doc_type: String,
    pub doc_no: String,
    pub idempotency_key: String,
    pub operator_id: Option<i64>,
    pub operator_name: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct BalanceListRow {
    pub sku_id: i64,
    pub sku_code: Option<String>,
    pub spec_text: String,
    pub product_id: i64,
    pub product_name: String,
    pub spu_code: Option<String>,
    pub category_id: Option<i64>,
    pub category_name: Option<String>,
    pub on_hand: i32,
    pub locked: i32,
    pub version: i32,
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, FromRow)]
pub struct StockInOrderRow {
    pub id: i64,
    pub doc_no: String,
    pub status: String,
    pub source_type: String,
    pub source_id: Option<i64>,
    pub remark: Option<String>,
    pub item_count: i32,
    pub total_qty: i32,
    pub created_by: i64,
    pub submitted_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct StockInItemRow {
    pub id: i64,
    pub sku_id: i64,
    pub sku_code: Option<String>,
    pub product_name: Option<String>,
    pub spec_text: Option<String>,
    pub qty: i32,
    pub remark: Option<String>,
}

#[derive(Debug, Clone, FromRow)]
pub struct StockOutOrderRow {
    pub id: i64,
    pub doc_no: String,
    pub status: String,
    pub reason: String,
    pub remark: Option<String>,
    pub item_count: i32,
    pub total_qty: i32,
    pub created_by: i64,
    pub submitted_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct StockOutItemRow {
    pub id: i64,
    pub sku_id: i64,
    pub sku_code: Option<String>,
    pub product_name: Option<String>,
    pub spec_text: Option<String>,
    pub qty: i32,
    pub remark: Option<String>,
}

#[derive(Debug, Clone, FromRow)]
pub struct StocktakeOrderRow {
    pub id: i64,
    pub doc_no: String,
    pub scope: String,
    pub category_id: Option<i64>,
    pub status: String,
    pub snapshot_at: DateTime<Utc>,
    pub remark: Option<String>,
    pub item_count: i32,
    pub created_by: i64,
    pub submitted_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct StocktakeItemRow {
    pub id: i64,
    pub order_id: i64,
    pub sku_id: i64,
    pub sku_code: Option<String>,
    pub product_name: Option<String>,
    pub spec_text: Option<String>,
    pub snapshot_qty: i32,
    pub actual_qty: Option<i32>,
    pub diff_qty: Option<i32>,
    pub current_on_hand: i32,
    pub remark: Option<String>,
}

#[derive(Debug, Clone, FromRow)]
pub struct StocktakeItemRawRow {
    pub id: i64,
    pub order_id: i64,
    pub sku_id: i64,
    pub snapshot_qty: i32,
    pub actual_qty: Option<i32>,
    pub diff_qty: Option<i32>,
    pub remark: Option<String>,
}

#[derive(Debug, Clone, FromRow)]
pub struct SkuLookupRow {
    pub id: i64,
    pub product_id: i64,
}
