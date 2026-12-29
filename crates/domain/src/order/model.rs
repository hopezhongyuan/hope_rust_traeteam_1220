//! 03 订单模块常量、请求/响应 DTO。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub const PERM_ORDER_READ: &str = "order:read";
pub const PERM_ORDER_SHIP: &str = "order:ship";
pub const PERM_ORDER_REFUND: &str = "order:refund";
pub const PERM_ORDER_AFTERSALE: &str = "order:aftersale";

pub const ORDER_STATUS_PENDING_PAY: &str = "pending_pay";
pub const ORDER_STATUS_PAID: &str = "paid";
pub const ORDER_STATUS_SHIPPED: &str = "shipped";
pub const ORDER_STATUS_COMPLETED: &str = "completed";
pub const ORDER_STATUS_CANCELLED: &str = "cancelled";
pub const ORDER_STATUS_REFUNDED: &str = "refunded";

pub const CLOSE_REASON_TIMEOUT: &str = "timeout";
pub const CLOSE_REASON_USER: &str = "user";
pub const CLOSE_REASON_ADMIN: &str = "admin";
pub const CLOSE_REASON_REFUND: &str = "refund";

pub const AFTER_SALE_STATUS_PENDING: &str = "pending";
pub const AFTER_SALE_STATUS_APPROVED: &str = "approved";
pub const AFTER_SALE_STATUS_RETURNING: &str = "returning";
pub const AFTER_SALE_STATUS_COMPLETED: &str = "completed";
pub const AFTER_SALE_STATUS_REJECTED: &str = "rejected";
pub const AFTER_SALE_STATUS_CLOSED: &str = "closed";

pub const AFTER_SALE_TYPE_REFUND_ONLY: &str = "refund_only";
pub const AFTER_SALE_TYPE_RETURN_REFUND: &str = "return_refund";

pub const REFUND_STATUS_PENDING: &str = "pending";
pub const REFUND_STATUS_SUCCESS: &str = "success";
pub const REFUND_STATUS_FAILED: &str = "failed";

pub const PAY_TIMEOUT_MINUTES: i64 = 30;
pub const PREPAY_TTL_SECONDS: i64 = 2 * 3600;
pub const AUTO_RECEIPT_DAYS: i64 = 10;
pub const AFTER_SALE_WINDOW_DAYS: i64 = 7;
pub const AFTER_SALE_REMIND_HOURS: i64 = 48;
pub const TRACKING_CHANGE_HOURS: i64 = 24;
pub const MAX_ADDRESS_COUNT: i64 = 20;
pub const MAX_ORDER_QTY: i32 = 99;
pub const MAX_EVIDENCE_URLS: usize = 3;
pub const MAX_REMARK_CHARS: usize = 200;
pub const MAX_BUYER_NOTE_CHARS: usize = 200;
pub const MAX_REASON_CHARS: usize = 100;
pub const MAX_DESCRIPTION_CHARS: usize = 500;
pub const MAX_REJECT_REASON_CHARS: usize = 200;
pub const MAX_TRACKING_NO_CHARS: usize = 32;
pub const MIN_TRACKING_NO_CHARS: usize = 6;
pub const MAX_NONCE_CHARS: usize = 64;

pub const SCHEDULER_INTERVAL_SECONDS: u64 = 300;
pub const RETRY_ATTEMPTS: usize = 3;

// ---------------- 地址簿 ----------------

#[derive(Debug, Clone, Deserialize)]
pub struct AddressCreateRequest {
    pub receiver: String,
    pub phone: String,
    pub province: String,
    pub city: String,
    pub district: String,
    pub detail: String,
    #[serde(default)]
    pub is_default: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AddressUpdateRequest {
    #[serde(default)]
    pub receiver: Option<String>,
    #[serde(default)]
    pub phone: Option<String>,
    #[serde(default)]
    pub province: Option<String>,
    #[serde(default)]
    pub city: Option<String>,
    #[serde(default)]
    pub district: Option<String>,
    #[serde(default)]
    pub detail: Option<String>,
    #[serde(default)]
    pub is_default: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AddressView {
    pub id: i64,
    pub receiver: String,
    pub phone: String,
    pub phone_masked: String,
    pub province: String,
    pub city: String,
    pub district: String,
    pub detail: String,
    pub is_default: bool,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AddressListResponse {
    pub items: Vec<AddressView>,
    pub total: i64,
    pub limit: i64,
}

// ---------------- 下单与订单 ----------------

#[derive(Debug, Clone, Deserialize)]
pub struct OrderItemInput {
    pub sku_id: i64,
    pub qty: i32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OrderCreateRequest {
    /// 旧版单 SKU 入参（保留兼容）；与 `items[]` 二选一，`items[]` 非空时优先。
    #[serde(default)]
    pub sku_id: i64,
    #[serde(default)]
    pub qty: i32,
    pub address_id: i64,
    /// 多明细入参（购物车结算）：一笔订单多明细行。
    #[serde(default)]
    pub items: Vec<OrderItemInput>,
    #[serde(default)]
    pub coupon_instance_id: Option<i64>,
    #[serde(default)]
    pub nonce: Option<String>,
    #[serde(default)]
    pub buyer_note: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct OrderQuery {
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OrderItemView {
    pub id: i64,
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
    pub refundable_qty: i32,
    pub refundable_amount: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct OrderItemBrief {
    pub product_name: String,
    pub sku_spec: String,
    pub image_url: String,
    pub qty: i32,
    pub unit_price: i32,
    pub item_amount: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct AddressSnapshotView {
    pub receiver: String,
    pub phone: String,
    pub phone_masked: String,
    pub province: String,
    pub city: String,
    pub district: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PaymentView {
    pub id: i64,
    pub transaction_id: String,
    pub pay_amount: i32,
    pub status: String,
    pub idempotency_key: String,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub paid_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RefundView {
    pub id: i64,
    pub refund_no: String,
    pub after_sale_id: Option<i64>,
    pub amount: i32,
    pub status: String,
    pub idempotency_key: String,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub refunded_at: Option<DateTime<Utc>>,
    pub fail_reason: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ShipmentView {
    pub id: i64,
    pub company: String,
    pub tracking_no: String,
    pub original_tracking_no: Option<String>,
    pub tracking_change_count: i16,
    pub shipped_by: i64,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub shipped_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OrderLogView {
    pub id: i64,
    pub action: String,
    pub from_status: Option<String>,
    pub to_status: Option<String>,
    pub operator_type: String,
    pub operator_id: Option<i64>,
    pub operator_name: String,
    pub detail: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OrderUserView {
    pub id: i64,
    pub user_no: String,
    pub nickname: String,
    pub phone_masked: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AfterSaleSummaryView {
    pub id: i64,
    pub after_sale_no: String,
    pub r#type: String,
    pub amount: i32,
    pub status: String,
    pub reject_reason: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub completed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OrderListItem {
    pub id: i64,
    pub order_no: String,
    pub user_id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<OrderUserView>,
    pub status: String,
    pub item_amount: i32,
    pub member_discount_amount: i32,
    pub coupon_discount_amount: i32,
    pub discount_amount: i32,
    pub shipping_fee: i32,
    pub pay_amount: i32,
    pub refunded_amount: i32,
    pub item_count: i32,
    pub total_qty: i32,
    pub items: Vec<OrderItemBrief>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<AddressSnapshotView>,
    pub has_after_sale: bool,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub paid_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub shipped_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub completed_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub cancelled_at: Option<DateTime<Utc>>,
    pub close_reason: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::time::serde_beijing_opt::serialize"
    )]
    pub expires_at: Option<DateTime<Utc>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::time::serde_beijing_opt::serialize"
    )]
    pub after_sale_deadline: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shipment: Option<ShipmentView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OrderListResponse {
    pub items: Vec<OrderListItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct OrderDetail {
    pub id: i64,
    pub order_no: String,
    pub user_id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<OrderUserView>,
    pub status: String,
    pub item_amount: i32,
    pub member_discount_amount: i32,
    pub coupon_discount_amount: i32,
    pub coupon_instance_id: Option<i64>,
    pub discount_amount: i32,
    pub shipping_fee: i32,
    pub pay_amount: i32,
    pub refunded_amount: i32,
    pub distributor_id: Option<i64>,
    pub l1_bps: i32,
    pub l1_amount: i32,
    pub l2_bps: i32,
    pub l2_amount: i32,
    pub point_awarded: i32,
    pub remark: Option<String>,
    pub buyer_note: Option<String>,
    pub items: Vec<OrderItemView>,
    pub address: Option<AddressSnapshotView>,
    pub payment: Option<PaymentView>,
    pub refunds: Vec<RefundView>,
    pub shipment: Option<ShipmentView>,
    pub logs: Vec<OrderLogView>,
    pub after_sales: Vec<AfterSaleSummaryView>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub paid_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub shipped_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub completed_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub cancelled_at: Option<DateTime<Utc>>,
    pub close_reason: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub expires_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub after_sale_deadline: Option<DateTime<Utc>>,
    pub after_sale_eligible: bool,
}

// ---------------- 支付 ----------------

#[derive(Debug, Clone, Serialize)]
pub struct PrepayResponse {
    pub order_no: String,
    pub pay_amount: i32,
    pub app_id: String,
    pub time_stamp: String,
    pub nonce_str: String,
    pub package: String,
    pub sign_type: String,
    pub pay_sign: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prepay_id: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub expires_at: DateTime<Utc>,
    pub adapter: String,
}

#[derive(Debug, Clone, Default)]
pub struct PaymentNotifyHeaders {
    pub timestamp: Option<String>,
    pub nonce: Option<String>,
    pub signature: Option<String>,
    pub serial: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaymentNotifyEvent {
    pub transaction_id: String,
    pub out_trade_no: String,
    pub amount_cents: i32,
    #[serde(default)]
    pub trade_state: String,
    #[serde(default)]
    pub success_time: Option<String>,
    #[serde(default)]
    pub app_id: Option<String>,
    #[serde(default)]
    pub mch_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PaymentNotifyResponse {
    pub result: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order_no: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transaction_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anomaly: Option<String>,
}

/// 微信主动查单结果（经支付网关验签后）：交易对象或微信侧订单不存在。
#[derive(Debug, Clone)]
pub enum PaymentQueryOutcome {
    Transaction(PaymentNotifyEvent),
    OrderNotFound,
}

/// 小程序主动查单 / 运维补单统一结果视图。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaymentQueryResponse {
    pub code: String,
    pub result: String,
    pub message: String,
    pub paid: bool,
    pub order_id: i64,
    pub order_no: String,
    pub order_status: String,
    pub pay_amount: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transaction_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trade_state: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PrepayCommand {
    pub order_no: String,
    pub amount_cents: i32,
    pub description: String,
    pub openid: String,
    pub now: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct PrepayParams {
    pub app_id: String,
    pub time_stamp: String,
    pub nonce_str: String,
    pub package: String,
    pub sign_type: String,
    pub pay_sign: String,
    pub prepay_id: Option<String>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct RefundCommand {
    pub order_no: String,
    pub refund_no: String,
    pub amount_cents: i32,
    pub total_cents: i32,
    pub reason: String,
    pub now: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct RefundResult {
    pub refund_id: Option<String>,
    pub status: String,
}

// ---------------- 营销 / 佣金 / 分销契约 ----------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuoteItemInput {
    pub sku_id: i64,
    pub product_id: i64,
    pub product_name: String,
    pub qty: i32,
    pub unit_price_cents: i32,
    pub item_amount_cents: i32,
    #[serde(default)]
    pub exclude_member_discount: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuoteAddressInput {
    pub receiver: String,
    pub phone: String,
    pub province: String,
    pub city: String,
    pub district: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketingQuoteRequest {
    pub idempotency_key: String,
    pub order_no: String,
    pub user_id: i64,
    pub items: Vec<QuoteItemInput>,
    pub coupon_instance_id: Option<i64>,
    pub address: QuoteAddressInput,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketingQuoteResult {
    pub item_amount: i32,
    pub member_discount_amount: i32,
    pub coupon_discount_amount: i32,
    pub pay_amount: i32,
    #[serde(default)]
    pub coupon_instance_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketingPaidRequest {
    pub idempotency_key: String,
    pub order_no: String,
    pub user_id: i64,
    pub pay_amount: i32,
    pub distributor_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketingPaidResult {
    pub points_awarded: i32,
    #[serde(default)]
    pub idempotent: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketingRefundRequest {
    pub idempotency_key: String,
    pub order_no: String,
    pub refund_no: String,
    pub after_sale_no: Option<String>,
    pub user_id: i64,
    pub amount: i32,
    pub pay_amount: i32,
    pub coupon_instance_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommissionSnapshotRequest {
    pub idempotency_key: String,
    pub order_no: String,
    pub user_id: i64,
    pub pay_amount: i32,
    pub distributor_id: Option<i64>,
    /// 可选：商品 ID；缺省时 04 按订单明细查询（03 当前单 SKU 下单）。
    #[serde(default)]
    pub product_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CommissionSnapshot {
    pub l1_bps: i32,
    pub l1_amount: i32,
    pub l2_bps: i32,
    pub l2_amount: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommissionReversalRequest {
    pub idempotency_key: String,
    pub order_no: String,
    pub after_sale_no: Option<String>,
    pub refund_no: String,
    pub refund_amount: i32,
    pub pay_amount: i32,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub refunded_at: DateTime<Utc>,
}

// ---------------- 后台订单与售后 ----------------

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AdminOrderQuery {
    #[serde(default)]
    pub order_no: Option<String>,
    #[serde(default)]
    pub phone: Option<String>,
    #[serde(default)]
    pub receiver: Option<String>,
    #[serde(default)]
    pub keyword: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ShipRequest {
    pub company: String,
    pub tracking_no: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct UpdateShipmentRequest {
    #[serde(default)]
    pub company: Option<String>,
    #[serde(default)]
    pub tracking_no: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RemarkRequest {
    pub remark: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AdminCancelRequest {
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AfterSaleQuery {
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    #[serde(default)]
    pub order_no: Option<String>,
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RejectRequest {
    pub reason: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AfterSaleCreateRequest {
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    pub reason: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub evidence_urls: Vec<String>,
    #[serde(default)]
    pub amount: Option<i32>,
    #[serde(default)]
    pub items: Vec<AfterSaleItemInput>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AfterSaleItemInput {
    pub order_item_id: i64,
    pub qty: i32,
    #[serde(default)]
    pub refund_amount: Option<i32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AfterSaleItemView {
    pub id: i64,
    pub order_item_id: i64,
    pub sku_id: i64,
    pub product_name: String,
    pub sku_spec: String,
    pub image_url: String,
    pub unit_price: i32,
    pub item_paid_amount: i32,
    pub qty: i32,
    pub refund_amount: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct AfterSaleDetail {
    pub id: i64,
    pub after_sale_no: String,
    pub order_id: i64,
    pub order_no: String,
    pub user_id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<OrderUserView>,
    pub r#type: String,
    pub reason: String,
    pub description: String,
    pub amount: i32,
    pub status: String,
    pub reject_reason: Option<String>,
    pub evidence_urls: Vec<String>,
    pub item_count: i32,
    pub items: Vec<AfterSaleItemView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refund: Option<RefundView>,
    pub order_status: String,
    pub order_pay_amount: i32,
    pub order_refunded_amount: i32,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub after_sale_deadline: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub approved_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub completed_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AfterSaleListItem {
    pub id: i64,
    pub after_sale_no: String,
    pub order_id: i64,
    pub order_no: String,
    pub user_id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<OrderUserView>,
    pub r#type: String,
    pub amount: i32,
    pub status: String,
    pub reject_reason: Option<String>,
    pub item_count: i32,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub completed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AfterSaleListResponse {
    pub items: Vec<AfterSaleListItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
}

#[derive(Debug, Clone)]
pub struct AdminOrderActor {
    pub operator_id: i64,
    pub operator_name: String,
    pub role_name: String,
    pub is_super: bool,
    pub can_read: bool,
    pub can_ship: bool,
    pub can_refund: bool,
    pub can_aftersale: bool,
}

impl AdminOrderActor {
    pub fn has_read(&self) -> bool {
        self.is_super || self.can_read
    }

    pub fn has_ship(&self) -> bool {
        self.is_super || self.can_ship
    }

    pub fn has_refund(&self) -> bool {
        self.is_super || self.can_refund
    }

    pub fn has_aftersale(&self) -> bool {
        self.is_super || self.can_aftersale
    }
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct TimeoutCancelResult {
    pub scanned: usize,
    pub cancelled: usize,
    pub released: usize,
    pub failed: usize,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct AutoConfirmResult {
    pub scanned: usize,
    pub confirmed: usize,
    pub failed: usize,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct AfterSaleReminderResult {
    pub scanned: usize,
    pub reminded: usize,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct ScheduledTaskResult {
    pub timeout_cancel: TimeoutCancelResult,
    pub auto_confirm: AutoConfirmResult,
    pub after_sale_reminder: AfterSaleReminderResult,
}
