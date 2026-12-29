//! 11 购物车与商品级限购领域模型、请求解析与纯函数规则。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::product::AppError;

pub const CART_MAX_QTY: i32 = 99;
pub const CART_MAX_SKUS: i64 = 100;
pub const CART_PAGE_SIZE: u32 = 20;
pub const CART_WRITE_RATE_LIMIT: usize = 30;
pub const CART_WRITE_RATE_WINDOW_SECONDS: u64 = 60;
pub const CART_MAX_MERGE_BATCH_ID_CHARS: usize = 64;
pub const CART_MAX_MERGE_ITEMS: usize = 100;
pub const PURCHASE_LIMIT_MAX: i32 = 9999;

// ---------------- 请求命令 ----------------

#[derive(Debug, Clone)]
pub struct CartAddCommand {
    pub sku_id: i64,
    pub qty: i32,
}

#[derive(Debug, Clone)]
pub struct CartUpdateCommand {
    pub qty: i32,
}

#[derive(Debug, Clone)]
pub struct CartRemoveCommand {
    pub sku_ids: Vec<i64>,
}

#[derive(Debug, Clone)]
pub struct CartSelectCommand {
    pub selected: bool,
    pub sku_ids: Option<Vec<i64>>,
}

#[derive(Debug, Clone)]
pub struct CartMergeItem {
    pub sku_id: i64,
    pub qty: i32,
}

#[derive(Debug, Clone)]
pub struct CartMergeCommand {
    pub batch_id: String,
    pub items: Vec<CartMergeItem>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct CartListQuery {
    pub page: Option<u32>,
    pub page_size: Option<u32>,
}

// ---------------- 返回 DTO ----------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CartItemView {
    pub id: i64,
    pub sku_id: i64,
    pub product_id: i64,
    pub product_name: String,
    pub spec_text: String,
    pub image_url: String,
    pub price_cents: i32,
    pub qty: i32,
    pub available_stock: i64,
    pub purchase_limit: i32,
    pub purchased_qty: i32,
    pub remaining_purchasable: i32,
    pub selected: bool,
    pub valid: bool,
    pub status: String,
    pub invalid_reason: Option<String>,
    pub invalid_label: Option<String>,
    pub line_amount_cents: i64,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CartSummaryView {
    pub selected_qty: i32,
    pub selected_amount_cents: i64,
    pub selected_amount: String,
    pub valid_count: i32,
    pub invalid_count: i32,
    pub valid_qty: i32,
    pub total_qty: i32,
    pub all_selected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CartAdjustmentView {
    pub sku_id: i64,
    pub previous_qty: i32,
    pub qty: i32,
    pub reason: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CartResponse {
    /// 当前页明细（有效项在前、失效项置底）。
    pub items: Vec<CartItemView>,
    /// 全部有效项（未分页）。
    pub valid_items: Vec<CartItemView>,
    /// 全部失效项（未分页）。
    pub invalid_items: Vec<CartItemView>,
    pub summary: CartSummaryView,
    pub adjustments: Vec<CartAdjustmentView>,
    pub page: u32,
    pub page_size: u32,
    pub total: i64,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CartItemMutationResponse {
    pub sku_id: i64,
    pub product_id: i64,
    pub requested_qty: i32,
    pub qty: i32,
    pub adjusted: bool,
    pub adjusted_reason: Option<String>,
    pub available_stock: i64,
    pub purchase_limit: i32,
    pub purchased_qty: i32,
    pub remaining_purchasable: i32,
    pub created: bool,
    pub item: Option<CartItemView>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CartRemoveResponse {
    pub removed: i64,
    pub removed_count: i64,
    pub sku_ids: Vec<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CartSelectResponse {
    pub selected: bool,
    pub updated_count: i64,
    pub summary: CartSummaryView,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CartMergeSummary {
    pub merged_qty: i32,
    pub clamped_qty: i32,
    pub invalid_items: i32,
    pub limit_clamped_qty: i32,
    pub invalid_sku_ids: Vec<i64>,
    pub limit_rejected_sku_ids: Vec<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CartMergeResponse {
    pub items: Vec<CartItemView>,
    pub valid_items: Vec<CartItemView>,
    pub invalid_cart_items: Vec<CartItemView>,
    pub summary: CartSummaryView,
    pub adjustments: Vec<CartAdjustmentView>,
    pub page: u32,
    pub page_size: u32,
    pub total: i64,
    pub has_more: bool,
    pub merged_qty: i32,
    pub clamped_qty: i32,
    pub invalid_items: i32,
    pub limit_clamped_qty: i32,
    pub invalid_sku_ids: Vec<i64>,
    pub limit_rejected_sku_ids: Vec<i64>,
    pub merge_summary: CartMergeSummary,
}

// ---------------- 请求解析（严格 400 VALIDATION_ERROR） ----------------

fn parse_object<'a>(
    body: &'a Value,
    field: &str,
) -> Result<&'a serde_json::Map<String, Value>, AppError> {
    body.as_object()
        .ok_or_else(|| AppError::validation(field, "请求体需为 JSON 对象"))
}

fn parse_i64_field(map: &serde_json::Map<String, Value>, field: &str) -> Result<i64, AppError> {
    let value = map
        .get(field)
        .ok_or_else(|| AppError::validation(field, format!("缺少字段 {field}")))?;
    match value.as_i64() {
        Some(number) => Ok(number),
        None => Err(AppError::validation(field, format!("{field} 需为整数"))),
    }
}

fn parse_sku_ids(value: &Value, field: &str) -> Result<Vec<i64>, AppError> {
    let Some(array) = value.as_array() else {
        return Err(AppError::validation(field, format!("{field} 需为整数数组")));
    };
    let mut out = Vec::with_capacity(array.len());
    for entry in array {
        let Some(id) = entry.as_i64() else {
            return Err(AppError::validation(field, format!("{field} 需为整数数组")));
        };
        if id <= 0 {
            return Err(AppError::validation(field, "sku_id 需为正整数"));
        }
        if !out.contains(&id) {
            out.push(id);
        }
    }
    Ok(out)
}

pub fn parse_cart_add(body: &Value) -> Result<CartAddCommand, AppError> {
    let map = parse_object(body, "body")?;
    let sku_id = parse_i64_field(map, "sku_id")?;
    if sku_id <= 0 {
        return Err(AppError::validation("sku_id", "sku_id 需为正整数"));
    }
    let qty_raw = parse_i64_field(map, "qty")?;
    let qty = validate_cart_input_qty(qty_raw)?;
    Ok(CartAddCommand { sku_id, qty })
}

pub fn parse_cart_update(body: &Value) -> Result<CartUpdateCommand, AppError> {
    let map = parse_object(body, "body")?;
    let qty_raw = parse_i64_field(map, "qty")?;
    let qty = validate_cart_input_qty(qty_raw)?;
    Ok(CartUpdateCommand { qty })
}

pub fn parse_cart_remove(body: &Value) -> Result<CartRemoveCommand, AppError> {
    let map = parse_object(body, "body")?;
    let value = map
        .get("sku_ids")
        .ok_or_else(|| AppError::validation("sku_ids", "缺少字段 sku_ids"))?;
    let sku_ids = parse_sku_ids(value, "sku_ids")?;
    if sku_ids.len() > 200 {
        return Err(AppError::validation("sku_ids", "单次最多删除 200 项"));
    }
    Ok(CartRemoveCommand { sku_ids })
}

pub fn parse_cart_select(body: &Value) -> Result<CartSelectCommand, AppError> {
    let map = parse_object(body, "body")?;
    let selected = map
        .get("selected")
        .and_then(Value::as_bool)
        .ok_or_else(|| AppError::validation("selected", "selected 需为布尔值"))?;
    let sku_ids = match map.get("sku_ids") {
        None | Some(Value::Null) => None,
        Some(value) => Some(parse_sku_ids(value, "sku_ids")?),
    };
    Ok(CartSelectCommand { selected, sku_ids })
}

pub fn parse_selected_flag(body: &Value) -> Result<bool, AppError> {
    let map = parse_object(body, "body")?;
    map.get("selected")
        .and_then(Value::as_bool)
        .ok_or_else(|| AppError::validation("selected", "selected 需为布尔值"))
}

pub fn parse_cart_merge(body: &Value) -> Result<CartMergeCommand, AppError> {
    let map = parse_object(body, "body")?;
    let batch_id_raw = map
        .get("batch_id")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::validation("batch_id", "batch_id 需为字符串"))?;
    let batch_id = validate_batch_id(batch_id_raw)?;
    let Some(items_value) = map.get("items") else {
        return Err(AppError::validation("items", "缺少字段 items"));
    };
    let Some(array) = items_value.as_array() else {
        return Err(AppError::validation("items", "items 需为数组"));
    };
    if array.len() > CART_MAX_MERGE_ITEMS {
        return Err(AppError::validation(
            "items",
            format!("items 最多 {CART_MAX_MERGE_ITEMS} 条"),
        ));
    }
    let mut items: Vec<CartMergeItem> = Vec::with_capacity(array.len());
    for entry in array {
        let entry_map = entry
            .as_object()
            .ok_or_else(|| AppError::validation("items", "items 项需为对象"))?;
        let sku_id = parse_i64_field(entry_map, "sku_id")?;
        if sku_id <= 0 {
            return Err(AppError::validation("items", "sku_id 需为正整数"));
        }
        let qty_raw = parse_i64_field(entry_map, "qty")?;
        if qty_raw <= 0 || qty_raw > 1_000_000 {
            return Err(AppError::validation("qty", "数量需为正整数"));
        }
        let qty = qty_raw as i32;
        if let Some(existing) = items.iter_mut().find(|item| item.sku_id == sku_id) {
            existing.qty = existing.qty.saturating_add(qty);
        } else {
            items.push(CartMergeItem { sku_id, qty });
        }
    }
    Ok(CartMergeCommand { batch_id, items })
}

pub fn validate_cart_input_qty(raw: i64) -> Result<i32, AppError> {
    if raw <= 0 || raw > i32::MAX as i64 {
        return Err(AppError::validation("qty", "数量需为正整数"));
    }
    if raw > CART_MAX_QTY as i64 {
        return Err(AppError::bad_request(
            "CART_QTY_LIMIT_EXCEEDED",
            format!("单件商品最多购买 {CART_MAX_QTY} 件"),
        )
        .with_field("qty"));
    }
    Ok(raw as i32)
}

pub fn validate_batch_id(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > CART_MAX_MERGE_BATCH_ID_CHARS {
        return Err(AppError::validation(
            "batch_id",
            format!("batch_id 需为 1–{CART_MAX_MERGE_BATCH_ID_CHARS} 个字符"),
        ));
    }
    if trimmed
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(AppError::validation(
            "batch_id",
            "batch_id 不能包含空白或控制字符",
        ));
    }
    Ok(trimmed.to_string())
}

// ---------------- 纯函数规则 ----------------

/// 合并数量决策：`final = min(existing + local, available, 99, limit_remaining)`。
/// 返回最终数量、本次由本机并入的件数、因库存 / 99 / 限购截断减少的件数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MergeQtyOutcome {
    pub final_qty: i32,
    pub added_qty: i32,
    pub clamped_qty: i32,
    pub limit_clamped_qty: i32,
}

pub fn resolve_merge_qty(
    existing_qty: i32,
    local_qty: i32,
    available: i64,
    limit_remaining: Option<i32>,
) -> MergeQtyOutcome {
    let existing = existing_qty.max(0);
    let local = local_qty.max(0);
    let combined = existing.saturating_add(local);
    let mut cap = available.max(0).min(CART_MAX_QTY as i64) as i32;
    if let Some(remaining) = limit_remaining {
        cap = cap.min(remaining.max(0));
    }
    let final_qty = combined.min(cap).max(0);
    let added_qty = (final_qty - existing).max(0);
    let clamped_qty = (combined - final_qty).max(0);
    let stock_cap = available.max(0).min(CART_MAX_QTY as i64) as i32;
    let limit_clamped_qty = (combined.min(stock_cap) - final_qty).max(0);
    MergeQtyOutcome {
        final_qty,
        added_qty,
        clamped_qty,
        limit_clamped_qty,
    }
}

/// 数量截断：按可售库存与 99 上限取较小值。
pub fn clamp_qty_to_sellable(requested: i32, available: i64) -> (i32, Option<&'static str>) {
    let requested = requested.max(1);
    if available <= 0 {
        return (requested, Some("stock"));
    }
    let stock_cap = available.min(CART_MAX_QTY as i64) as i32;
    if requested > stock_cap {
        let reason = if available < CART_MAX_QTY as i64 {
            "stock"
        } else {
            "qty_limit"
        };
        return (stock_cap.max(1), Some(reason));
    }
    if requested > CART_MAX_QTY {
        return (CART_MAX_QTY, Some("qty_limit"));
    }
    (requested, None)
}

pub fn format_cents(cents: i64) -> String {
    if cents < 0 {
        let abs = cents.unsigned_abs();
        format!("-{}.{:02}", abs / 100, abs % 100)
    } else {
        format!("{}.{:02}", cents / 100, cents % 100)
    }
}

// ---------------- 错误构造 ----------------

pub fn purchase_limit_exceeded(
    product_id: i64,
    sku_id: i64,
    purchase_limit: i32,
    purchased_qty: i32,
    other_qty: i32,
    requested_qty: i32,
) -> AppError {
    let remaining = (purchase_limit - purchased_qty - other_qty).max(0);
    AppError::conflict(
        "PURCHASE_LIMIT_EXCEEDED",
        format!(
            "该商品每人限购 {purchase_limit} 件，已占用 {purchased_qty} 件，剩余可购 {remaining} 件"
        ),
    )
    .with_details(serde_json::json!({
        "product_id": product_id,
        "sku_id": sku_id,
        "purchase_limit": purchase_limit,
        "purchased_qty": purchased_qty,
        "occupied_qty": purchased_qty,
        "cart_other_qty": other_qty,
        "requested_qty": requested_qty,
        "remaining_qty": remaining,
        "remaining_purchasable": remaining,
    }))
}

pub fn cart_sku_sold_out(sku_id: i64) -> AppError {
    AppError::conflict("CART_SKU_SOLD_OUT", "商品已售罄")
        .with_details(serde_json::json!({ "sku_id": sku_id, "available_stock": 0 }))
}

pub fn cart_sku_off_shelf(sku_id: i64) -> AppError {
    AppError::conflict("CART_SKU_OFF_SHELF", "商品已下架或已删除")
        .with_details(serde_json::json!({ "sku_id": sku_id }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_add_and_update_reject_non_integer_and_over_99() {
        let err = parse_cart_add(&json!({ "sku_id": 1, "qty": 1.5 })).unwrap_err();
        assert_eq!(err.code, "VALIDATION_ERROR");
        let err = parse_cart_add(&json!({ "sku_id": 1, "qty": 0 })).unwrap_err();
        assert_eq!(err.code, "VALIDATION_ERROR");
        let err = parse_cart_add(&json!({ "sku_id": 1, "qty": 100 })).unwrap_err();
        assert_eq!(err.code, "CART_QTY_LIMIT_EXCEEDED");
        let cmd = parse_cart_add(&json!({ "sku_id": 9, "qty": 3 })).unwrap();
        assert_eq!((cmd.sku_id, cmd.qty), (9, 3));
        let err = parse_cart_update(&json!({ "qty": -1 })).unwrap_err();
        assert_eq!(err.code, "VALIDATION_ERROR");
        let cmd = parse_cart_update(&json!({ "qty": 99 })).unwrap();
        assert_eq!(cmd.qty, 99);
    }

    #[test]
    fn parse_merge_validates_batch_and_aggregates_duplicate_skus() {
        let err = parse_cart_merge(&json!({ "batch_id": " ", "items": [] })).unwrap_err();
        assert_eq!(err.code, "VALIDATION_ERROR");
        let cmd = parse_cart_merge(&json!({
            "batch_id": "b1",
            "items": [{ "sku_id": 1, "qty": 2 }, { "sku_id": 1, "qty": 3 }, { "sku_id": 2, "qty": 1 }]
        }))
        .unwrap();
        assert_eq!(cmd.items.len(), 2);
        assert_eq!(cmd.items[0].qty, 5);
        let err = parse_cart_merge(&json!({
            "batch_id": "b1",
            "items": [{ "sku_id": 1, "qty": 1.5 }]
        }))
        .unwrap_err();
        assert_eq!(err.code, "VALIDATION_ERROR");
    }

    #[test]
    fn resolve_merge_qty_matches_acceptance_examples() {
        // 服务端 A×3 + 本地 A×2，可售 10 → 5，merged=2，clamped=0
        let outcome = resolve_merge_qty(3, 2, 10, None);
        assert_eq!(outcome.final_qty, 5);
        assert_eq!(outcome.added_qty, 2);
        assert_eq!(outcome.clamped_qty, 0);
        // 服务端 B×3 + 本地 B×4，可售 5 → 5，merged=2，clamped=2
        let outcome = resolve_merge_qty(3, 4, 5, None);
        assert_eq!(outcome.final_qty, 5);
        assert_eq!(outcome.added_qty, 2);
        assert_eq!(outcome.clamped_qty, 2);
        // 98 + 3，可售 200 → 99
        let outcome = resolve_merge_qty(98, 3, 200, None);
        assert_eq!(outcome.final_qty, 99);
        assert_eq!(outcome.added_qty, 1);
        assert_eq!(outcome.clamped_qty, 2);
        // 服务端无 D，本地 D×2 → 新增 2，merged=2
        let outcome = resolve_merge_qty(0, 2, 8, None);
        assert_eq!(outcome.final_qty, 2);
        assert_eq!(outcome.added_qty, 2);
        // 商品限购剩余 4：3 + 4 → 4，limit_clamped=3
        let outcome = resolve_merge_qty(3, 4, 10, Some(4));
        assert_eq!(outcome.final_qty, 4);
        assert_eq!(outcome.added_qty, 1);
        assert_eq!(outcome.clamped_qty, 3);
        assert_eq!(outcome.limit_clamped_qty, 3);
    }

    #[test]
    fn clamp_qty_to_sellable_reports_reason() {
        assert_eq!(clamp_qty_to_sellable(3, 8), (3, None));
        assert_eq!(clamp_qty_to_sellable(10, 8), (8, Some("stock")));
        assert_eq!(clamp_qty_to_sellable(100, 200), (99, Some("qty_limit")));
    }

    #[test]
    fn purchase_limit_error_exposes_remaining_qty() {
        let err = purchase_limit_exceeded(7, 9, 5, 3, 1, 2);
        assert_eq!(err.code, "PURCHASE_LIMIT_EXCEEDED");
        let details = err.details.unwrap();
        assert_eq!(details["remaining_qty"], 1);
        assert_eq!(details["remaining_purchasable"], 1);
        assert_eq!(details["purchase_limit"], 5);
    }

    #[test]
    fn format_cents_never_uses_floats() {
        assert_eq!(format_cents(34700), "347.00");
        assert_eq!(format_cents(8905), "89.05");
    }
}
