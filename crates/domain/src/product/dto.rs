use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone)]
pub struct ImageMeta {
    pub width: u32,
    pub height: u32,
    pub size_bytes: u64,
    pub mime: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ImageInput {
    #[serde(default)]
    pub asset_id: Option<i64>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub size_bytes: Option<u64>,
    #[serde(default)]
    pub mime: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoryCreateRequest {
    #[serde(default)]
    pub parent_id: Option<i64>,
    pub name: String,
    #[serde(default)]
    pub sort_no: Option<i32>,
    #[serde(default)]
    pub status: Option<i16>,
    #[serde(default)]
    pub image: Option<ImageInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoryUpdateRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub sort_no: Option<i32>,
    #[serde(default)]
    pub status: Option<i16>,
    #[serde(default)]
    pub image: Option<ImageInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoryMoveRequest {
    /// up / down
    pub direction: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CategoryAdminItem {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub level: i16,
    pub name: String,
    pub sort_no: i32,
    pub status: i16,
    pub image_url: Option<String>,
    pub image_asset_id: Option<i64>,
    pub image_placeholder: bool,
    pub product_count: i64,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    pub created_by: i64,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
    pub updated_by: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CategoryListResponse {
    pub items: Vec<CategoryAdminItem>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MpCategoryChild {
    pub id: i64,
    pub name: String,
    pub image_url: Option<String>,
    pub image_placeholder: bool,
    pub sort_no: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct MpCategoryNode {
    pub id: i64,
    pub name: String,
    pub image_url: Option<String>,
    pub image_placeholder: bool,
    pub sort_no: i32,
    pub children: Vec<MpCategoryChild>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MpCategoryTreeResponse {
    pub items: Vec<MpCategoryNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpecGroupInput {
    pub name: String,
    #[serde(default)]
    pub values: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkuInput {
    #[serde(default)]
    pub id: Option<i64>,
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub price_cents: Option<i32>,
    #[serde(default)]
    pub initial_stock: Option<i32>,
    /// 按规格项顺序填写规格值名称；无规格商品可省略。
    #[serde(default)]
    pub spec_values: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProductCreateRequest {
    pub name: String,
    #[serde(default)]
    pub spu_code: Option<String>,
    #[serde(default)]
    pub category_id: Option<i64>,
    #[serde(default)]
    pub main_image: Option<ImageInput>,
    #[serde(default)]
    pub images: Vec<ImageInput>,
    #[serde(default)]
    pub detail_html: Option<String>,
    #[serde(default)]
    pub exclude_member_discount: Option<bool>,
    /// 商品级每人限购件数，0 表示不限（默认 0）。
    #[serde(default)]
    pub purchase_limit: Option<i32>,
    #[serde(default)]
    pub spec_groups: Vec<SpecGroupInput>,
    #[serde(default)]
    pub skus: Vec<SkuInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProductUpdateRequest {
    #[serde(default)]
    pub version: Option<i32>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub spu_code: Option<String>,
    #[serde(default)]
    pub category_id: Option<i64>,
    #[serde(default)]
    pub main_image: Option<ImageInput>,
    #[serde(default)]
    pub images: Option<Vec<ImageInput>>,
    #[serde(default)]
    pub detail_html: Option<String>,
    #[serde(default)]
    pub exclude_member_discount: Option<bool>,
    /// 商品级每人限购件数，0 表示不限。
    #[serde(default)]
    pub purchase_limit: Option<i32>,
    #[serde(default)]
    pub spec_groups: Option<Vec<SpecGroupInput>>,
    #[serde(default)]
    pub skus: Option<Vec<SkuInput>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PurchaseLimitUpdateRequest {
    pub purchase_limit: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PurchaseLimitView {
    pub product_id: i64,
    pub purchase_limit: i32,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SpecValueDto {
    pub id: i64,
    pub value: String,
    pub sort_no: i32,
    pub sold_out: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SpecGroupDto {
    pub id: i64,
    pub name: String,
    pub sort_no: i32,
    pub values: Vec<SpecValueDto>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SkuAdminDto {
    pub id: i64,
    pub code: Option<String>,
    pub price_cents: Option<i32>,
    pub price_display: Option<String>,
    pub initial_stock: Option<i32>,
    pub spec_text: String,
    pub spec_value_ids: Vec<i64>,
    pub spec_values: Vec<String>,
    pub available_stock: Option<i64>,
    pub sold_out: Option<bool>,
    pub validation_errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProductAdminListItem {
    pub id: i64,
    pub spu_code: Option<String>,
    pub name: String,
    pub category_id: Option<i64>,
    pub category_name: Option<String>,
    pub status: String,
    pub main_image_url: Option<String>,
    pub main_image_asset_id: Option<i64>,
    pub exclude_member_discount: bool,
    pub purchase_limit: i32,
    pub price_min_cents: Option<i32>,
    pub price_max_cents: Option<i32>,
    pub price_display: Option<String>,
    pub sku_count: i32,
    pub spec_summary: String,
    pub stock_total: Option<i64>,
    pub inventory_connected: bool,
    pub sold_out: Option<bool>,
    pub scheduled_action: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub scheduled_at: Option<DateTime<Utc>>,
    pub schedule_failed: bool,
    pub schedule_fail_reason: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub published_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub off_shelf_at: Option<DateTime<Utc>>,
    pub version: i32,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub deleted_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    pub created_by: i64,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
    pub updated_by: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProductAdminDetail {
    pub id: i64,
    pub spu_code: Option<String>,
    pub name: String,
    pub category_id: Option<i64>,
    pub category_name: Option<String>,
    pub status: String,
    pub main_image_url: Option<String>,
    pub main_image_asset_id: Option<i64>,
    pub image_urls: Vec<String>,
    pub image_asset_ids: Vec<i64>,
    pub detail_html: String,
    pub exclude_member_discount: bool,
    pub purchase_limit: i32,
    pub price_min_cents: Option<i32>,
    pub price_max_cents: Option<i32>,
    pub price_display: Option<String>,
    pub sku_count: i32,
    pub spec_summary: String,
    pub stock_total: Option<i64>,
    pub inventory_connected: bool,
    pub sold_out: Option<bool>,
    pub scheduled_action: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub scheduled_at: Option<DateTime<Utc>>,
    pub schedule_failed: bool,
    pub schedule_fail_reason: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub published_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub off_shelf_at: Option<DateTime<Utc>>,
    pub version: i32,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub deleted_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    pub created_by: i64,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
    pub updated_by: i64,
    pub spu_code_readonly: bool,
    pub specs_readonly: bool,
    pub spec_groups: Vec<SpecGroupDto>,
    pub skus: Vec<SkuAdminDto>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AdminProductQuery {
    #[serde(default)]
    pub keyword: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub spu_code: Option<String>,
    #[serde(default)]
    pub category_id: Option<i64>,
    #[serde(default)]
    pub parent_category_id: Option<i64>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub only_sellable: Option<String>,
    #[serde(default)]
    pub ids: Option<String>,
    #[serde(default, serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub updated_from: Option<DateTime<Utc>>,
    #[serde(default, serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub updated_to: Option<DateTime<Utc>>,
    #[serde(default)]
    pub deleted: Option<bool>,
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub page_size: Option<u32>,
}

/// §43.4.2 规格摘要统一纯函数：入参为按 `sku.id ASC` 排好序的未软删 SKU `spec_text`。
pub fn spec_summary_from_texts<'a>(texts: impl IntoIterator<Item = &'a str>) -> String {
    let items: Vec<String> = texts
        .into_iter()
        .map(|raw| {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                "默认".to_string()
            } else {
                trimmed.to_string()
            }
        })
        .collect();
    let n = items.len();
    let summary = match n {
        0 => "未配置规格".to_string(),
        1 if items[0] == "默认" => "默认规格".to_string(),
        1 => format!("1 个规格：{}", items[0]),
        _ => {
            let head = items[..n.min(3)]
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(" / ");
            let tail = if n > 3 { " 等" } else { "" };
            format!("{n} 个规格：{head}{tail}")
        }
    };
    if summary.chars().count() > 60 {
        let mut truncated: String = summary.chars().take(59).collect();
        truncated.push('…');
        truncated
    } else {
        summary
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MpProductQuery {
    #[serde(default)]
    pub category_id: Option<i64>,
    #[serde(default)]
    pub keyword: Option<String>,
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProductAdminListResponse {
    pub items: Vec<ProductAdminListItem>,
    pub page: u32,
    pub page_size: u32,
    pub total: i64,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct GenerateSkuCodesResponse {
    pub items: Vec<SkuAdminDto>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GenerateSpuCodeResponse {
    pub spu_code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduleRequest {
    /// on_sale / off_sale
    pub action: String,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub scheduled_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScheduleState {
    pub product_id: i64,
    pub scheduled_action: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub scheduled_at: Option<DateTime<Utc>>,
    pub schedule_failed: bool,
    pub schedule_fail_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScheduleRunReport {
    pub processed: u32,
    pub succeeded: u32,
    pub failed: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchProductIdsRequest {
    /// 单次最多 100 个商品 ID；`ids` 为兼容别名，重复 ID 按首次出现去重。
    #[serde(alias = "ids")]
    pub product_ids: Vec<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchScheduleRequest {
    /// 单次最多 100 个商品 ID；`ids` 为兼容别名，重复 ID 按首次出现去重。
    #[serde(alias = "ids")]
    pub product_ids: Vec<i64>,
    /// on_sale / off_sale
    pub action: String,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub scheduled_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BatchItemResult {
    pub product_id: i64,
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BatchOperationResponse {
    /// publish / off_sale / on_sale / cancel
    pub action: String,
    pub total: u32,
    pub success_count: u32,
    pub failure_count: u32,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::time::serde_beijing_opt::serialize"
    )]
    pub scheduled_at: Option<DateTime<Utc>>,
    pub items: Vec<BatchItemResult>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MpProductCard {
    pub id: i64,
    pub name: String,
    pub category_id: i64,
    pub main_image_url: Option<String>,
    pub price_min_cents: Option<i32>,
    pub price_max_cents: Option<i32>,
    pub price_display: Option<String>,
    pub sku_count: i32,
    pub stock_total: Option<i64>,
    pub inventory_connected: bool,
    pub sold_out: Option<bool>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub published_at: Option<DateTime<Utc>>,
    pub sales_30d: i64,
    pub sales_pending: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct MpProductListResponse {
    pub items: Vec<MpProductCard>,
    pub page: u32,
    pub page_size: u32,
    pub total: i64,
    pub has_more: bool,
    pub sales_pending: bool,
    pub inventory_connected: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct MpSkuDto {
    pub id: i64,
    pub price_cents: i32,
    pub price_display: String,
    pub spec_text: String,
    pub spec_value_ids: Vec<i64>,
    pub available_stock: Option<i64>,
    pub sellable: Option<bool>,
    pub sold_out: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MpProductDetail {
    pub id: i64,
    pub name: String,
    pub category_id: i64,
    pub status: String,
    pub main_image_url: Option<String>,
    pub image_urls: Vec<String>,
    pub detail_html: String,
    pub price_min_cents: Option<i32>,
    pub price_max_cents: Option<i32>,
    pub price_display: Option<String>,
    pub sku_count: i32,
    pub stock_total: Option<i64>,
    pub inventory_connected: bool,
    pub sold_out: Option<bool>,
    pub all_sold_out: Option<bool>,
    pub purchasable: Option<bool>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub published_at: Option<DateTime<Utc>>,
    pub exclude_member_discount: bool,
    pub purchase_limit: i32,
    pub sales_30d: i64,
    pub sales_pending: bool,
    pub spec_groups: Vec<SpecGroupDto>,
    pub skus: Vec<MpSkuDto>,
}

#[cfg(test)]
mod spec_summary_tests {
    use super::spec_summary_from_texts;

    #[test]
    fn rules_and_unicode_truncation() {
        assert_eq!(spec_summary_from_texts([]), "未配置规格");
        assert_eq!(spec_summary_from_texts([""]), "默认规格");
        assert_eq!(spec_summary_from_texts(["  "]), "默认规格");
        assert_eq!(spec_summary_from_texts(["默认"]), "默认规格");
        assert_eq!(spec_summary_from_texts([" 默认 "]), "默认规格");
        assert_eq!(spec_summary_from_texts([" 红 / M "]), "1 个规格：红 / M");
        assert_eq!(spec_summary_from_texts(["白", "蓝"]), "2 个规格：白 / 蓝");
        assert_eq!(
            spec_summary_from_texts(["S", "M", "L"]),
            "3 个规格：S / M / L"
        );
        assert_eq!(
            spec_summary_from_texts(["S", "M", "L", "XL"]),
            "4 个规格：S / M / L 等"
        );
        assert_eq!(
            spec_summary_from_texts(["", " M ", " ", "XL"]),
            "4 个规格：默认 / M / 默认 等"
        );

        let prefix = "1 个规格：";
        let exact_body = "字".repeat(60 - prefix.chars().count());
        let exact = format!("{prefix}{exact_body}");
        assert_eq!(exact.chars().count(), 60);
        assert_eq!(spec_summary_from_texts([exact_body.as_str()]), exact);

        let over_body = "字".repeat(61 - prefix.chars().count());
        let got = spec_summary_from_texts([over_body.as_str()]);
        assert_eq!(got.chars().count(), 60);
        assert!(got.ends_with('…'));
        let expected: String = format!("{prefix}{over_body}")
            .chars()
            .take(59)
            .collect::<String>()
            + "…";
        assert_eq!(got, expected);
    }
}
