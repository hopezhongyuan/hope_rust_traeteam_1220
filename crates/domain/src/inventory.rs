//! 08 库存模块领域模型、校验规则与 DTO。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::product::AppError;

pub const LOW_STOCK_THRESHOLD: i32 = 10;
pub const MAX_DOC_LINE_QTY: i32 = 99_999;
pub const MAX_INTERNAL_QTY: i32 = 999;
pub const DRAFT_RETENTION_DAYS: i64 = 30;
pub const LEDGER_RETENTION_DAYS: i64 = 730;

pub const PERM_INVENTORY_READ: &str = "inventory:read";
pub const PERM_INVENTORY_IN: &str = "inventory:in";
pub const PERM_INVENTORY_OUT: &str = "inventory:out";
pub const PERM_INVENTORY_STOCKTAKE: &str = "inventory:stocktake";
pub const PERM_INVENTORY_INTERNAL: &str = "inventory:internal";

pub const BIZ_TYPES: [&str; 8] = [
    "in", "out", "gain", "loss", "lock", "unlock", "deduct", "initial",
];

/// 出库原因：存储使用英文枚举码，接口同时兼容中文文案输入。
pub fn normalize_out_reason(raw: &str) -> Option<&'static str> {
    match raw.trim() {
        "other" | "其他出库" => Some("other"),
        "sample" | "样品" => Some("sample"),
        "damage" | "loss" | "报损" => Some("damage"),
        "internal_use" | "internal" | "内部领用" => Some("internal_use"),
        _ => None,
    }
}

pub fn out_reason_label(code: &str) -> &'static str {
    match code {
        "other" => "其他出库",
        "sample" => "样品",
        "damage" => "报损",
        "internal_use" => "内部领用",
        _ => "其他出库",
    }
}

pub fn stock_status_for(available: i32) -> &'static str {
    if available <= 0 {
        "zero_stock"
    } else if available <= LOW_STOCK_THRESHOLD {
        "low_stock"
    } else {
        "in_stock"
    }
}

pub fn validate_internal_qty(qty: i32) -> Result<(), AppError> {
    if !(1..=MAX_INTERNAL_QTY).contains(&qty) {
        return Err(
            AppError::bad_request("INVALID_QTY", "数量需为 1–999 的正整数").with_field("qty"),
        );
    }
    Ok(())
}

pub fn validate_doc_item_qty(qty: i32) -> Result<(), AppError> {
    if !(1..=MAX_DOC_LINE_QTY).contains(&qty) {
        return Err(AppError::validation(
            "qty",
            format!("数量需为 1–{MAX_DOC_LINE_QTY} 的正整数"),
        ));
    }
    Ok(())
}

pub fn validate_actual_qty(qty: i32) -> Result<(), AppError> {
    if qty < 0 {
        return Err(AppError::validation(
            "actual_qty",
            "实盘数需为不小于 0 的整数",
        ));
    }
    Ok(())
}

pub fn validate_biz_no(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 32 {
        return Err(AppError::validation("biz_no", "业务单号需为 1–32 个字符"));
    }
    if trimmed.chars().any(|ch| ch.is_control()) {
        return Err(AppError::validation("biz_no", "业务单号包含非法字符"));
    }
    Ok(trimmed.to_string())
}

pub fn validate_remark(remark: Option<&str>, field: &str) -> Result<Option<String>, AppError> {
    match remark.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) if value.chars().count() > 255 => {
            Err(AppError::validation(field, "备注最多 255 个字符"))
        }
        Some(value) => Ok(Some(value.to_string())),
        None => Ok(None),
    }
}

pub fn validate_idempotency_key(raw: &str, field: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 80 {
        return Err(AppError::validation(field, "幂等键需为 1–80 个字符"));
    }
    Ok(trimmed.to_string())
}

// ---------- 台账与流水 ----------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct InventoryBalanceQuery {
    #[serde(default)]
    pub keyword: Option<String>,
    #[serde(default)]
    pub category_id: Option<i64>,
    #[serde(default)]
    pub stock_status: Option<String>,
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InventoryBalanceItem {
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
    pub available: i32,
    pub stock_status: String,
    pub low_stock: bool,
    pub version: i32,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InventorySummary {
    pub sku_count: i64,
    pub on_hand_total: i64,
    pub locked_total: i64,
    pub available_total: i64,
    pub low_stock_count: i64,
    pub zero_stock_count: i64,
    pub low_stock_threshold: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct InventoryBalanceListResponse {
    pub items: Vec<InventoryBalanceItem>,
    pub page: u32,
    pub page_size: u32,
    pub total: i64,
    pub has_more: bool,
    pub summary: InventorySummary,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct InventoryLedgerQuery {
    #[serde(default)]
    pub sku_id: Option<i64>,
    #[serde(default)]
    pub biz_type: Option<String>,
    #[serde(default)]
    pub doc_no: Option<String>,
    #[serde(default, serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub from: Option<DateTime<Utc>>,
    #[serde(default, serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub to: Option<DateTime<Utc>>,
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InventoryLedgerItem {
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
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InventoryLedgerListResponse {
    pub items: Vec<InventoryLedgerItem>,
    pub page: u32,
    pub page_size: u32,
    pub total: i64,
    pub has_more: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retention_notice: Option<String>,
}

// ---------- 入库 / 出库 ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockDocItemInput {
    pub sku_id: i64,
    pub qty: i32,
    #[serde(default)]
    pub remark: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockInCreateRequest {
    #[serde(default)]
    pub remark: Option<String>,
    #[serde(default)]
    pub items: Vec<StockDocItemInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockInUpdateRequest {
    #[serde(default)]
    pub remark: Option<String>,
    #[serde(default)]
    pub items: Option<Vec<StockDocItemInput>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StockInQuery {
    #[serde(default)]
    pub doc_no: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub source_type: Option<String>,
    #[serde(default, serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub from: Option<DateTime<Utc>>,
    #[serde(default, serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub to: Option<DateTime<Utc>>,
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StockInItemDto {
    pub id: i64,
    pub sku_id: i64,
    pub sku_code: Option<String>,
    pub product_name: Option<String>,
    pub spec_text: Option<String>,
    pub qty: i32,
    pub remark: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StockInOrderDto {
    pub id: i64,
    pub doc_no: String,
    pub status: String,
    pub source_type: String,
    pub source_id: Option<i64>,
    pub remark: Option<String>,
    pub item_count: i32,
    pub total_qty: i32,
    pub created_by: i64,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub submitted_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StockInOrderDetail {
    pub id: i64,
    pub doc_no: String,
    pub status: String,
    pub source_type: String,
    pub source_id: Option<i64>,
    pub remark: Option<String>,
    pub item_count: i32,
    pub total_qty: i32,
    pub created_by: i64,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub submitted_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    pub items: Vec<StockInItemDto>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StockInOrderListResponse {
    pub items: Vec<StockInOrderDto>,
    pub page: u32,
    pub page_size: u32,
    pub total: i64,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockOutCreateRequest {
    pub reason: String,
    #[serde(default)]
    pub remark: Option<String>,
    #[serde(default)]
    pub items: Vec<StockDocItemInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockOutUpdateRequest {
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub remark: Option<String>,
    #[serde(default)]
    pub items: Option<Vec<StockDocItemInput>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StockOutQuery {
    #[serde(default)]
    pub doc_no: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default, serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub from: Option<DateTime<Utc>>,
    #[serde(default, serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub to: Option<DateTime<Utc>>,
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StockOutItemDto {
    pub id: i64,
    pub sku_id: i64,
    pub sku_code: Option<String>,
    pub product_name: Option<String>,
    pub spec_text: Option<String>,
    pub qty: i32,
    pub remark: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StockOutOrderDto {
    pub id: i64,
    pub doc_no: String,
    pub status: String,
    pub reason: String,
    pub reason_label: String,
    pub remark: Option<String>,
    pub item_count: i32,
    pub total_qty: i32,
    pub created_by: i64,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub submitted_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StockOutOrderDetail {
    pub id: i64,
    pub doc_no: String,
    pub status: String,
    pub reason: String,
    pub reason_label: String,
    pub remark: Option<String>,
    pub item_count: i32,
    pub total_qty: i32,
    pub created_by: i64,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub submitted_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    pub items: Vec<StockOutItemDto>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StockOutOrderListResponse {
    pub items: Vec<StockOutOrderDto>,
    pub page: u32,
    pub page_size: u32,
    pub total: i64,
    pub has_more: bool,
}

// ---------- 盘点 ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StocktakeCreateRequest {
    pub scope: String,
    #[serde(default)]
    pub category_id: Option<i64>,
    #[serde(default)]
    pub sku_id: Option<i64>,
    #[serde(default)]
    pub sku_ids: Vec<i64>,
    #[serde(default)]
    pub remark: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StocktakeItemInput {
    pub sku_id: i64,
    pub actual_qty: i32,
    #[serde(default)]
    pub remark: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StocktakeUpdateRequest {
    #[serde(default)]
    pub remark: Option<String>,
    #[serde(default)]
    pub items: Option<Vec<StocktakeItemInput>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StocktakeSubmitRequest {
    #[serde(default)]
    pub recalculate: bool,
    #[serde(default)]
    pub confirm: bool,
    #[serde(default)]
    pub remark: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StocktakeQuery {
    #[serde(default)]
    pub doc_no: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default, serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub from: Option<DateTime<Utc>>,
    #[serde(default, serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub to: Option<DateTime<Utc>>,
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StocktakeItemDto {
    pub id: i64,
    pub sku_id: i64,
    pub sku_code: Option<String>,
    pub product_name: Option<String>,
    pub spec_text: Option<String>,
    pub snapshot_qty: i32,
    pub actual_qty: Option<i32>,
    pub diff_qty: Option<i32>,
    pub current_on_hand: i32,
    pub snapshot_stale: bool,
    pub remark: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StocktakeOrderDto {
    pub id: i64,
    pub doc_no: String,
    pub scope: String,
    pub category_id: Option<i64>,
    pub status: String,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub snapshot_at: DateTime<Utc>,
    pub remark: Option<String>,
    pub item_count: i32,
    pub created_by: i64,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub submitted_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    pub snapshot_stale: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct StocktakeOrderDetail {
    pub id: i64,
    pub doc_no: String,
    pub scope: String,
    pub category_id: Option<i64>,
    pub status: String,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub snapshot_at: DateTime<Utc>,
    pub remark: Option<String>,
    pub item_count: i32,
    pub created_by: i64,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub submitted_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    pub snapshot_stale: bool,
    pub stale_skus: Vec<i64>,
    pub items: Vec<StocktakeItemDto>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StocktakeOrderListResponse {
    pub items: Vec<StocktakeOrderDto>,
    pub page: u32,
    pub page_size: u32,
    pub total: i64,
    pub has_more: bool,
}

// ---------- 内部接口 ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InternalStockRequest {
    pub biz_no: String,
    pub sku_id: i64,
    pub qty: i32,
    #[serde(default)]
    pub idempotency_key: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InternalStockResponse {
    pub sku_id: i64,
    pub on_hand: i32,
    pub locked: i32,
    pub available: i32,
    pub ledger_id: i64,
    pub doc_no: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InitialStockRequest {
    pub product_id: i64,
    pub sku_id: i64,
    pub qty: i32,
    #[serde(default)]
    pub idempotency_key: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InitialStockResponse {
    pub product_id: i64,
    pub sku_id: i64,
    pub qty: i32,
    pub on_hand: i32,
    pub locked: i32,
    pub available: i32,
    pub ledger_id: i64,
    pub doc_no: String,
    pub order_id: i64,
}
