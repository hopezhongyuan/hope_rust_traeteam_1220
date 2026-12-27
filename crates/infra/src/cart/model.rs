//! 11 购物车数据库行结构。

use chrono::{DateTime, Utc};
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow)]
pub struct CartItemJoinRow {
    pub id: i64,
    pub user_id: i64,
    pub sku_id: i64,
    pub qty: i32,
    pub selected: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub sku_exists: bool,
    pub product_id: Option<i64>,
    pub product_name: String,
    pub image_url: String,
    pub spec_text: String,
    pub price_cents: Option<i32>,
    pub product_status: Option<String>,
    pub product_deleted_at: Option<DateTime<Utc>>,
    pub sku_deleted_at: Option<DateTime<Utc>>,
    pub purchase_limit: Option<i32>,
}

#[derive(Debug, Clone, FromRow)]
pub struct CartSkuRow {
    pub sku_id: i64,
    pub product_id: i64,
    pub product_name: String,
    pub sku_spec: String,
    pub image_url: String,
    pub unit_price: i32,
    pub product_status: String,
    pub product_deleted_at: Option<DateTime<Utc>>,
    pub sku_deleted_at: Option<DateTime<Utc>>,
    pub purchase_limit: i32,
}

impl CartSkuRow {
    pub fn is_sellable_listing(&self) -> bool {
        self.sku_deleted_at.is_none()
            && self.product_deleted_at.is_none()
            && self.product_status == "on_sale"
            && self.unit_price >= 1
    }
}
