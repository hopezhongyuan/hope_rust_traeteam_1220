//! 03 订单模块数据库行与映射辅助。

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use shop_domain::order::*;

#[derive(Debug, Clone, FromRow)]
pub struct AddressRow {
    pub id: i64,
    pub user_id: i64,
    pub receiver: String,
    pub phone: String,
    pub province: String,
    pub city: String,
    pub district: String,
    pub detail: String,
    pub is_default: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl AddressRow {
    pub fn into_view(self) -> AddressView {
        let masked = masked_phone(&self.phone);
        AddressView {
            id: self.id,
            receiver: self.receiver,
            phone: self.phone,
            phone_masked: masked,
            province: self.province,
            city: self.city,
            district: self.district,
            detail: self.detail,
            is_default: self.is_default,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct OrderRow {
    pub id: i64,
    pub order_no: String,
    pub user_id: i64,
    pub status: String,
    pub item_amount: i32,
    pub member_discount_amount: i32,
    pub coupon_discount_amount: i32,
    pub coupon_instance_id: Option<i64>,
    pub discount_amount: i32,
    pub shipping_fee: i32,
    pub pay_amount: i32,
    pub distributor_id: Option<i64>,
    pub l1_bps: i32,
    pub l1_amount: i32,
    pub l2_bps: i32,
    pub l2_amount: i32,
    pub point_awarded: i32,
    pub refunded_amount: i32,
    pub remark: Option<String>,
    pub buyer_note: Option<String>,
    pub create_idempotency_key: String,
    pub paid_at: Option<DateTime<Utc>>,
    pub shipped_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub cancelled_at: Option<DateTime<Utc>>,
    pub close_reason: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

pub const ORDER_COLUMNS: &str =
    "id, order_no, user_id, status, item_amount, member_discount_amount, \
    coupon_discount_amount, coupon_instance_id, discount_amount, shipping_fee, pay_amount, \
    distributor_id, l1_bps, l1_amount, l2_bps, l2_amount, point_awarded, refunded_amount, \
    remark, buyer_note, create_idempotency_key, paid_at, shipped_at, completed_at, \
    cancelled_at, close_reason, created_at, updated_at";

#[derive(Debug, Clone, FromRow)]
pub struct OrderItemRow {
    pub id: i64,
    pub order_id: i64,
    pub spu_id: i64,
    pub sku_id: i64,
    pub product_name: String,
    pub sku_code: Option<String>,
    pub sku_spec: String,
    pub image_url: String,
    pub unit_price: i32,
    pub qty: i32,
    pub item_amount: i32,
    pub paid_amount: i32,
    pub refunded_qty: i32,
    pub refunded_amount: i32,
    pub created_at: DateTime<Utc>,
}

impl OrderItemRow {
    pub fn into_view(self) -> OrderItemView {
        let refundable_qty = refundable_qty(self.qty, self.refunded_qty);
        let refundable_amount = refundable_amount(self.paid_amount, self.refunded_amount);
        OrderItemView {
            id: self.id,
            spu_id: self.spu_id,
            sku_id: self.sku_id,
            product_name: self.product_name,
            sku_code: self.sku_code,
            sku_spec: self.sku_spec,
            image_url: self.image_url,
            unit_price: self.unit_price,
            qty: self.qty,
            item_amount: self.item_amount,
            paid_amount: self.paid_amount,
            refunded_qty: self.refunded_qty,
            refunded_amount: self.refunded_amount,
            refundable_qty,
            refundable_amount,
        }
    }

    pub fn into_brief(&self) -> OrderItemBrief {
        OrderItemBrief {
            product_name: self.product_name.clone(),
            sku_spec: self.sku_spec.clone(),
            image_url: self.image_url.clone(),
            qty: self.qty,
            unit_price: self.unit_price,
            item_amount: self.item_amount,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct OrderAddressRow {
    pub order_id: i64,
    pub receiver: String,
    pub phone: String,
    pub province: String,
    pub city: String,
    pub district: String,
    pub detail: String,
    pub created_at: DateTime<Utc>,
}

impl OrderAddressRow {
    pub fn into_view(&self, mask_phone: bool) -> AddressSnapshotView {
        let masked = masked_phone(&self.phone);
        AddressSnapshotView {
            receiver: self.receiver.clone(),
            phone: if mask_phone {
                masked.clone()
            } else {
                self.phone.clone()
            },
            phone_masked: masked,
            province: self.province.clone(),
            city: self.city.clone(),
            district: self.district.clone(),
            detail: self.detail.clone(),
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct PaymentRow {
    pub id: i64,
    pub order_id: i64,
    pub transaction_id: String,
    pub pay_amount: i32,
    pub status: String,
    pub idempotency_key: String,
    pub paid_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
}

impl PaymentRow {
    pub fn into_view(self) -> PaymentView {
        PaymentView {
            id: self.id,
            transaction_id: self.transaction_id,
            pay_amount: self.pay_amount,
            status: self.status,
            idempotency_key: self.idempotency_key,
            paid_at: self.paid_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct RefundRow {
    pub id: i64,
    pub refund_no: String,
    pub order_id: i64,
    pub after_sale_id: Option<i64>,
    pub amount: i32,
    pub status: String,
    pub idempotency_key: String,
    pub refunded_at: Option<DateTime<Utc>>,
    pub fail_reason: Option<String>,
    pub created_at: DateTime<Utc>,
}

impl RefundRow {
    pub fn into_view(self) -> RefundView {
        RefundView {
            id: self.id,
            refund_no: self.refund_no,
            after_sale_id: self.after_sale_id,
            amount: self.amount,
            status: self.status,
            idempotency_key: self.idempotency_key,
            refunded_at: self.refunded_at,
            fail_reason: self.fail_reason,
            created_at: self.created_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct ShipmentRow {
    pub id: i64,
    pub order_id: i64,
    pub company: String,
    pub tracking_no: String,
    pub original_tracking_no: Option<String>,
    pub tracking_change_count: i16,
    pub shipped_by: i64,
    pub shipped_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl ShipmentRow {
    pub fn into_view(self) -> ShipmentView {
        ShipmentView {
            id: self.id,
            company: self.company,
            tracking_no: self.tracking_no,
            original_tracking_no: self.original_tracking_no,
            tracking_change_count: self.tracking_change_count,
            shipped_by: self.shipped_by,
            shipped_at: self.shipped_at,
            updated_at: self.updated_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct OrderLogRow {
    pub id: i64,
    pub order_id: i64,
    pub action: String,
    pub from_status: Option<String>,
    pub to_status: Option<String>,
    pub operator_type: String,
    pub operator_id: Option<i64>,
    pub operator_name: String,
    pub detail: Option<String>,
    pub created_at: DateTime<Utc>,
}

impl OrderLogRow {
    pub fn into_view(self) -> OrderLogView {
        OrderLogView {
            id: self.id,
            action: self.action,
            from_status: self.from_status,
            to_status: self.to_status,
            operator_type: self.operator_type,
            operator_id: self.operator_id,
            operator_name: self.operator_name,
            detail: self.detail,
            created_at: self.created_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct AfterSaleRow {
    pub id: i64,
    pub after_sale_no: String,
    pub order_id: i64,
    pub user_id: i64,
    pub r#type: String,
    pub reason: String,
    pub description: String,
    pub amount: i32,
    pub status: String,
    pub reject_reason: Option<String>,
    pub evidence_urls: serde_json::Value,
    pub item_count: i32,
    pub approved_at: Option<DateTime<Utc>>,
    pub refund_started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub reminded_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

pub const AFTER_SALE_COLUMNS: &str =
    "id, after_sale_no, order_id, user_id, type, reason, description, \
    amount, status, reject_reason, evidence_urls, item_count, approved_at, refund_started_at, \
    completed_at, reminded_at, created_at, updated_at";

impl AfterSaleRow {
    pub fn evidence_list(&self) -> Vec<String> {
        self.evidence_urls
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|value| value.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct AfterSaleSummaryRow {
    pub id: i64,
    pub after_sale_no: String,
    pub r#type: String,
    pub amount: i32,
    pub status: String,
    pub reject_reason: Option<String>,
    pub created_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
}

impl AfterSaleSummaryRow {
    pub fn into_view(self) -> AfterSaleSummaryView {
        AfterSaleSummaryView {
            id: self.id,
            after_sale_no: self.after_sale_no,
            r#type: self.r#type,
            amount: self.amount,
            status: self.status,
            reject_reason: self.reject_reason,
            created_at: self.created_at,
            completed_at: self.completed_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct AfterSaleItemRow {
    pub id: i64,
    pub after_sale_id: i64,
    pub order_item_id: i64,
    pub sku_id: i64,
    pub qty: i32,
    pub refund_amount: i32,
    pub product_name: String,
    pub sku_spec: String,
    pub image_url: String,
    pub unit_price: i32,
    pub item_paid_amount: i32,
}

impl AfterSaleItemRow {
    pub fn into_view(self) -> AfterSaleItemView {
        AfterSaleItemView {
            id: self.id,
            order_item_id: self.order_item_id,
            sku_id: self.sku_id,
            product_name: self.product_name,
            sku_spec: self.sku_spec,
            image_url: self.image_url,
            unit_price: self.unit_price,
            item_paid_amount: self.item_paid_amount,
            qty: self.qty,
            refund_amount: self.refund_amount,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct UserBriefRow {
    pub id: i64,
    pub user_no: String,
    pub nickname: String,
    pub phone_masked: String,
}

impl UserBriefRow {
    pub fn into_view(self) -> OrderUserView {
        OrderUserView {
            id: self.id,
            user_no: self.user_no,
            nickname: self.nickname,
            phone_masked: self.phone_masked,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct AfterSaleListRow {
    pub id: i64,
    pub after_sale_no: String,
    pub order_id: i64,
    pub order_no: String,
    pub user_id: i64,
    pub user_no: String,
    pub user_nickname: String,
    pub user_phone_masked: String,
    pub r#type: String,
    pub amount: i32,
    pub status: String,
    pub reject_reason: Option<String>,
    pub item_count: i32,
    pub created_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, FromRow)]
pub struct SkuSnapshotRow {
    pub sku_id: i64,
    pub product_id: i64,
    pub product_name: String,
    pub sku_code: Option<String>,
    pub sku_spec: String,
    pub image_url: String,
    pub unit_price: i32,
    pub product_status: String,
    pub product_deleted_at: Option<DateTime<Utc>>,
    pub sku_deleted_at: Option<DateTime<Utc>>,
    pub exclude_member_discount: bool,
    pub purchase_limit: i32,
}
