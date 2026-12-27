use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow)]
pub struct CategoryRow {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub level: i16,
    pub name: String,
    pub sort_no: i32,
    pub status: i16,
    pub image_url: Option<String>,
    pub image_asset_id: Option<i64>,
    pub deleted_at: Option<DateTime<Utc>>,
    pub deleted_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub created_by: i64,
    pub updated_at: DateTime<Utc>,
    pub updated_by: i64,
}

#[derive(Debug, Clone, FromRow)]
pub struct ProductRow {
    pub id: i64,
    pub spu_code: Option<String>,
    pub name: String,
    pub category_id: Option<i64>,
    pub main_image_url: Option<String>,
    pub main_image_asset_id: Option<i64>,
    pub image_urls: Value,
    pub image_asset_ids: Value,
    pub detail_html: String,
    pub status: String,
    pub scheduled_action: Option<String>,
    pub scheduled_at: Option<DateTime<Utc>>,
    pub schedule_failed_at: Option<DateTime<Utc>>,
    pub schedule_fail_reason: Option<String>,
    pub price_min_cents: Option<i32>,
    pub price_max_cents: Option<i32>,
    pub sku_count: i32,
    pub published_at: Option<DateTime<Utc>>,
    pub off_shelf_at: Option<DateTime<Utc>>,
    pub exclude_member_discount: bool,
    pub purchase_limit: i32,
    pub version: i32,
    pub deleted_at: Option<DateTime<Utc>>,
    pub deleted_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub created_by: i64,
    pub updated_at: DateTime<Utc>,
    pub updated_by: i64,
}

#[derive(Debug, Clone, FromRow)]
pub struct SpecGroupRow {
    pub id: i64,
    pub product_id: i64,
    pub name: String,
    pub sort_no: i32,
    pub deleted_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, FromRow)]
pub struct SpecValueRow {
    pub id: i64,
    pub group_id: i64,
    pub value: String,
    pub sort_no: i32,
    pub deleted_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, FromRow)]
pub struct SkuRow {
    pub id: i64,
    pub product_id: i64,
    pub code: Option<String>,
    pub price_cents: Option<i32>,
    pub initial_stock: Option<i32>,
    pub spec_text: String,
    pub deleted_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub created_by: i64,
    pub updated_at: DateTime<Utc>,
    pub updated_by: i64,
}

#[derive(Debug, Clone, FromRow)]
pub struct SkuRelationRow {
    pub sku_id: i64,
    pub spec_value_id: i64,
    pub value: String,
    pub group_name: String,
    pub group_sort_no: i32,
    pub value_sort_no: i32,
}

pub const PRODUCT_COLUMNS: &str = "id, spu_code, name, category_id, main_image_url, main_image_asset_id, image_urls, image_asset_ids, detail_html, status, scheduled_action, scheduled_at, schedule_failed_at, schedule_fail_reason, price_min_cents, price_max_cents, sku_count, published_at, off_shelf_at, exclude_member_discount, purchase_limit, version, deleted_at, deleted_by, created_at, created_by, updated_at, updated_by";

pub const CATEGORY_COLUMNS: &str = "id, parent_id, level, name, sort_no, status, image_url, image_asset_id, deleted_at, deleted_by, created_at, created_by, updated_at, updated_by";

pub const SKU_COLUMNS: &str = "id, product_id, code, price_cents, initial_stock, spec_text, deleted_at, created_at, created_by, updated_at, updated_by";
