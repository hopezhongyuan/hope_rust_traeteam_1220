//! 10 营销模块数据行与 SQL 列清单。

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::Value;
use sqlx::FromRow;

use shop_domain::marketing::*;

pub const LEVEL_COLUMNS: &str =
    "id, name, threshold, discount_rate, status, created_at, updated_at";

pub const TEMPLATE_COLUMNS: &str = "id, name, \"type\" AS kind, amount, threshold, valid_type, \
    valid_from, valid_to, valid_days, total_qty, issued_qty, per_user_limit, status, \
    created_by, updated_by, created_at, updated_at";

pub const EXCHANGE_GOODS_COLUMNS: &str = "id, name, \"type\" AS kind, points, stock, \
    coupon_template_id, status, product_id, sku_id, created_by, updated_by, created_at, updated_at";

pub const EXCHANGE_GOODS_JOINED_SELECT: &str =
    "SELECT g.id, g.name, g.\"type\" AS kind, g.points, g.stock, g.coupon_template_id, \
     ct.name AS coupon_template_name, ct.total_qty AS coupon_total_qty, ct.issued_qty AS coupon_issued_qty, \
     ct.status AS coupon_status, ct.valid_type AS coupon_valid_type, ct.valid_to AS coupon_valid_to, \
     g.status, g.product_id, g.sku_id, \
     p.name AS product_name, s.spec_text, s.code AS sku_code, \
     CASE WHEN g.sku_id IS NULL THEN NULL \
          ELSE GREATEST(COALESCE(b.on_hand, 0) - COALESCE(b.locked, 0), 0) END AS sku_available_stock, \
     CASE WHEN g.sku_id IS NULL THEN NULL \
          ELSE (p.status = 'on_sale' AND p.deleted_at IS NULL AND s.deleted_at IS NULL) END AS sku_on_sale, \
     g.created_at, g.updated_at \
     FROM exchange_goods g \
     LEFT JOIN coupon_template ct ON ct.id = g.coupon_template_id \
     LEFT JOIN product p ON p.id = g.product_id \
     LEFT JOIN sku s ON s.id = g.sku_id \
     LEFT JOIN inventory_balance b ON b.sku_id = g.sku_id";

pub const AD_COLUMNS: &str = "id, title, image_url, asset_id, jump_type, jump_target, \
    start_at, end_at, priority, status, created_by, updated_by, created_at, updated_at";

#[derive(Debug, Clone, FromRow)]
pub struct MemberLevelRow {
    pub id: i64,
    pub name: String,
    pub threshold: i32,
    pub discount_rate: i32,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct PointRuleRow {
    pub id: i64,
    pub ratio_tenths: i32,
    pub status: String,
    pub updated_by: Option<i64>,
    pub updated_at: DateTime<Utc>,
}

impl PointRuleRow {
    pub fn into_view(self) -> PointRuleView {
        PointRuleView {
            id: self.id,
            ratio: ratio_from_tenths(self.ratio_tenths),
            ratio_tenths: self.ratio_tenths,
            status: self.status,
            updated_by: self.updated_by,
            updated_at: self.updated_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct GrowthAccountRow {
    pub user_id: i64,
    pub level_id: i64,
    pub balance: i32,
    pub version: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct GrowthLedgerRow {
    pub id: i64,
    pub user_id: i64,
    pub change_value: i32,
    pub balance_after: i32,
    pub source: String,
    pub order_no: Option<String>,
    pub idempotency_key: String,
    pub level_before: Option<String>,
    pub level_after: Option<String>,
    pub remark: Option<String>,
    pub created_at: DateTime<Utc>,
}

impl GrowthLedgerRow {
    pub fn into_item(self) -> GrowthLedgerItem {
        GrowthLedgerItem {
            id: self.id,
            user_id: self.user_id,
            change_value: self.change_value,
            balance_after: self.balance_after,
            source: self.source,
            order_no: self.order_no,
            idempotency_key: self.idempotency_key,
            level_before: self.level_before,
            level_after: self.level_after,
            remark: self.remark,
            created_at: self.created_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct ExchangeGoodsRow {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub points: i32,
    pub stock: i32,
    pub coupon_template_id: Option<i64>,
    pub status: String,
    pub product_id: Option<i64>,
    pub sku_id: Option<i64>,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct ExchangeGoodsJoinedRow {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub points: i32,
    pub stock: i32,
    pub coupon_template_id: Option<i64>,
    pub coupon_template_name: Option<String>,
    pub coupon_total_qty: Option<i32>,
    pub coupon_issued_qty: Option<i32>,
    pub coupon_status: Option<String>,
    pub coupon_valid_type: Option<String>,
    pub coupon_valid_to: Option<DateTime<Utc>>,
    pub product_id: Option<i64>,
    pub sku_id: Option<i64>,
    pub product_name: Option<String>,
    pub spec_text: Option<String>,
    pub sku_code: Option<String>,
    pub sku_available_stock: Option<i32>,
    pub sku_on_sale: Option<bool>,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl ExchangeGoodsJoinedRow {
    pub fn into_item(self, now: DateTime<Utc>) -> ExchangeGoodsItem {
        // legacy 标记保持 sku_id IS NULL 语义不变；库存口径按三类库存源划分：
        // 1) 绑定 SKU：SKU 可售库存；2) 未绑 SKU 的券类：券模板剩余可发量；3) 未绑 SKU 的存量实物：自管 stock。
        let legacy = self.sku_id.is_none();
        let sku_available_stock = self.sku_available_stock;
        let (stock, exchangeable) = if let Some(available) = sku_available_stock {
            let sku_sellable = self.sku_on_sale.unwrap_or(false) && available > 0;
            (available, self.status == STATUS_ENABLED && sku_sellable)
        } else if self.kind == EXCHANGE_TYPE_COUPON {
            let remaining = match (self.coupon_total_qty, self.coupon_issued_qty) {
                (Some(total), Some(issued)) => (total - issued).max(0),
                _ => 0,
            };
            let template_usable = self.coupon_status.as_deref() == Some(STATUS_ENABLED)
                && !(self.coupon_valid_type.as_deref() == Some(COUPON_VALID_FIXED)
                    && self.coupon_valid_to.map(|to| to < now).unwrap_or(false));
            (
                remaining,
                self.status == STATUS_ENABLED && template_usable && remaining > 0,
            )
        } else {
            (self.stock, self.status == STATUS_ENABLED && self.stock > 0)
        };
        ExchangeGoodsItem {
            id: self.id,
            name: self.name,
            kind: self.kind,
            points: self.points,
            stock,
            coupon_template_id: self.coupon_template_id,
            coupon_template_name: self.coupon_template_name,
            product_id: self.product_id,
            sku_id: self.sku_id,
            product_name: self.product_name,
            spec_text: self.spec_text,
            sku_code: self.sku_code,
            sku_available_stock,
            legacy,
            status: self.status,
            exchangeable,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct ExchangeOrderRow {
    pub id: i64,
    pub exchange_no: String,
    pub user_id: i64,
    pub goods_id: i64,
    pub goods_name: String,
    pub goods_type: String,
    pub product_id: Option<i64>,
    pub sku_id: Option<i64>,
    pub points: i32,
    pub status: String,
    pub idempotency_key: String,
    pub coupon_instance_id: Option<i64>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct ExchangeOrderJoinedRow {
    pub id: i64,
    pub exchange_no: String,
    pub user_id: i64,
    pub user_no: Option<String>,
    pub nickname: Option<String>,
    pub goods_id: i64,
    pub goods_name: String,
    pub goods_type: String,
    pub product_id: Option<i64>,
    pub sku_id: Option<i64>,
    pub points: i32,
    pub status: String,
    pub idempotency_key: String,
    pub coupon_instance_id: Option<i64>,
    pub coupon_template_id: Option<i64>,
    pub coupon_name: Option<String>,
    pub coupon_kind: Option<String>,
    pub coupon_amount: Option<i32>,
    pub coupon_threshold: Option<i32>,
    pub coupon_status: Option<String>,
    pub coupon_valid_from: Option<DateTime<Utc>>,
    pub coupon_valid_to: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl ExchangeOrderJoinedRow {
    pub fn into_item(self) -> ExchangeOrderItem {
        let coupon = match (
            self.coupon_instance_id,
            self.coupon_template_id,
            self.coupon_name,
            self.coupon_kind,
            self.coupon_amount,
            self.coupon_threshold,
            self.coupon_status,
            self.coupon_valid_from,
            self.coupon_valid_to,
        ) {
            (
                Some(instance_id),
                Some(template_id),
                Some(name),
                Some(kind),
                Some(amount),
                Some(threshold),
                Some(status),
                Some(valid_from),
                Some(valid_to),
            ) => Some(CouponBrief {
                instance_id,
                template_id,
                name,
                kind,
                amount,
                threshold,
                status,
                valid_from,
                valid_to,
            }),
            _ => None,
        };
        ExchangeOrderItem {
            id: self.id,
            exchange_no: self.exchange_no,
            user_id: self.user_id,
            user_no: self.user_no,
            nickname: self.nickname,
            goods_id: self.goods_id,
            goods_name: self.goods_name,
            goods_type: self.goods_type,
            product_id: self.product_id,
            sku_id: self.sku_id,
            legacy: self.sku_id.is_none(),
            points: self.points,
            status: self.status,
            idempotency_key: self.idempotency_key,
            coupon_instance_id: self.coupon_instance_id,
            coupon,
            created_at: self.created_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct CouponTemplateRow {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub amount: i32,
    pub threshold: i32,
    pub valid_type: String,
    pub valid_from: Option<DateTime<Utc>>,
    pub valid_to: Option<DateTime<Utc>>,
    pub valid_days: Option<i32>,
    pub total_qty: i32,
    pub issued_qty: i32,
    pub per_user_limit: i32,
    pub status: String,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl CouponTemplateRow {
    pub fn to_input(&self) -> CouponTemplateInput {
        CouponTemplateInput {
            name: self.name.clone(),
            kind: self.kind.clone(),
            amount: self.amount,
            threshold: self.threshold,
            valid_type: self.valid_type.clone(),
            valid_from: self.valid_from,
            valid_to: self.valid_to,
            valid_days: self.valid_days,
            total_qty: self.total_qty,
            per_user_limit: self.per_user_limit,
            status: self.status.clone(),
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct CouponTemplateStatsRow {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub amount: i32,
    pub threshold: i32,
    pub valid_type: String,
    pub valid_from: Option<DateTime<Utc>>,
    pub valid_to: Option<DateTime<Utc>>,
    pub valid_days: Option<i32>,
    pub total_qty: i32,
    pub issued_qty: i32,
    pub per_user_limit: i32,
    pub status: String,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub used_count: i64,
    pub unused_count: i64,
    pub expired_count: i64,
}

impl CouponTemplateStatsRow {
    pub fn into_item(self, now: DateTime<Utc>) -> CouponTemplateItem {
        let state = coupon_template_state(
            &self.status,
            &self.valid_type,
            self.valid_from,
            self.valid_to,
            now,
        );
        CouponTemplateItem {
            id: self.id,
            name: self.name,
            kind: self.kind,
            amount: self.amount,
            threshold: self.threshold,
            valid_type: self.valid_type,
            valid_from: self.valid_from,
            valid_to: self.valid_to,
            valid_days: self.valid_days,
            total_qty: self.total_qty,
            issued_qty: self.issued_qty,
            remaining_qty: (self.total_qty - self.issued_qty).max(0),
            per_user_limit: self.per_user_limit,
            status: self.status,
            state,
            used_count: self.used_count,
            unused_count: self.unused_count,
            expired_count: self.expired_count,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct CouponInstanceRow {
    pub id: i64,
    pub template_id: i64,
    pub user_id: i64,
    pub status: String,
    pub valid_from: DateTime<Utc>,
    pub valid_to: DateTime<Utc>,
    pub used_order_no: Option<String>,
    pub used_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct CouponInstanceJoinedRow {
    pub id: i64,
    pub template_id: i64,
    pub template_name: String,
    pub user_id: i64,
    pub user_no: Option<String>,
    pub nickname: Option<String>,
    pub kind: String,
    pub amount: i32,
    pub threshold: i32,
    pub status: String,
    pub valid_from: DateTime<Utc>,
    pub valid_to: DateTime<Utc>,
    pub used_order_no: Option<String>,
    pub used_at: Option<DateTime<Utc>>,
    pub channel: Option<String>,
    pub operator: Option<String>,
    pub created_at: DateTime<Utc>,
}

impl CouponInstanceJoinedRow {
    pub fn into_item(self, now: DateTime<Utc>) -> CouponInstanceItem {
        let status = effective_coupon_status(&self.status, self.valid_to, now);
        CouponInstanceItem {
            id: self.id,
            template_id: self.template_id,
            template_name: self.template_name,
            user_id: self.user_id,
            user_no: self.user_no,
            nickname: self.nickname,
            kind: self.kind,
            amount: self.amount,
            threshold: self.threshold,
            status,
            valid_from: self.valid_from,
            valid_to: self.valid_to,
            used_order_no: self.used_order_no,
            used_at: self.used_at,
            channel: self.channel,
            operator: self.operator,
            created_at: self.created_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct CouponGrantJoinedRow {
    pub id: i64,
    pub template_id: i64,
    pub template_name: String,
    pub user_id: i64,
    pub user_no: String,
    pub nickname: String,
    pub instance_id: i64,
    pub channel: String,
    pub operator: String,
    pub status: String,
    pub valid_from: DateTime<Utc>,
    pub valid_to: DateTime<Utc>,
    pub used_order_no: Option<String>,
    pub used_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl CouponGrantJoinedRow {
    pub fn into_item(self, now: DateTime<Utc>) -> AdminCouponGrantItem {
        let status = effective_coupon_status(&self.status, self.valid_to, now);
        AdminCouponGrantItem {
            id: self.id,
            template_id: self.template_id,
            template_name: self.template_name,
            user_id: self.user_id,
            user_no: self.user_no,
            nickname: self.nickname,
            instance_id: self.instance_id,
            channel: self.channel,
            operator: self.operator,
            status,
            valid_from: self.valid_from,
            valid_to: self.valid_to,
            used_order_no: self.used_order_no,
            used_at: self.used_at,
            created_at: self.created_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct AdConfigRow {
    pub id: i64,
    pub title: String,
    pub image_url: String,
    pub asset_id: i64,
    pub jump_type: String,
    pub jump_target: String,
    pub start_at: Option<DateTime<Utc>>,
    pub end_at: Option<DateTime<Utc>>,
    pub priority: i32,
    pub status: String,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl AdConfigRow {
    pub fn into_item(self) -> AdItem {
        AdItem {
            id: self.id,
            title: self.title,
            image_url: self.image_url,
            asset_id: self.asset_id,
            jump_type: self.jump_type,
            jump_target: self.jump_target,
            start_at: self.start_at,
            end_at: self.end_at,
            priority: self.priority,
            status: self.status,
            created_at: self.created_at,
            updated_at: self.updated_at,
            jump_target_product: None,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct CommunityTopicRow {
    pub id: i64,
    pub user_id: i64,
    pub title: String,
    pub content: String,
    pub images: Value,
    pub asset_ids: Value,
    pub status: String,
    pub reject_reason: Option<String>,
    pub hit_words: Value,
    pub resubmit_of: Option<i64>,
    pub reviewed_by: Option<i64>,
    pub reviewed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct CommunityCommentRow {
    pub id: i64,
    pub topic_id: i64,
    pub user_id: i64,
    pub content: String,
    pub status: String,
    pub reject_reason: Option<String>,
    pub hit_words: Value,
    pub reviewed_by: Option<i64>,
    pub reviewed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct AuditLogRow {
    pub id: i64,
    pub target_type: String,
    pub target_id: i64,
    pub action: String,
    pub from_status: Option<String>,
    pub to_status: String,
    pub operator: String,
    pub operator_id: Option<i64>,
    pub reason: Option<String>,
    pub created_at: DateTime<Utc>,
}

impl AuditLogRow {
    pub fn into_item(self) -> AuditLogItem {
        AuditLogItem {
            id: self.id,
            target_type: self.target_type,
            target_id: self.target_id,
            action: self.action,
            from_status: self.from_status,
            to_status: self.to_status,
            operator: self.operator,
            operator_id: self.operator_id,
            reason: self.reason,
            created_at: self.created_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct UserBriefRow {
    pub id: i64,
    pub user_no: String,
    pub nickname: String,
    pub avatar_url: String,
    pub status: i16,
}

impl UserBriefRow {
    pub fn into_author(self) -> AuthorBrief {
        AuthorBrief {
            user_id: self.id,
            user_no: self.user_no,
            nickname: self.nickname,
            avatar_url: self.avatar_url,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct MarketingQuoteRow {
    pub id: i64,
    pub idempotency_key: String,
    pub order_no: String,
    pub user_id: i64,
    pub coupon_instance_id: Option<i64>,
    pub item_amount: i32,
    pub member_discount_amount: i32,
    pub coupon_discount_amount: i32,
    pub pay_amount: i32,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct MarketingOrderRow {
    pub id: i64,
    pub order_no: String,
    pub idempotency_key: String,
    pub user_id: i64,
    pub pay_amount: i32,
    pub points_awarded: i32,
    pub growth_awarded: i32,
    pub points_reversed: i32,
    pub growth_reversed: i32,
    pub refunded_amount: i32,
    pub coupon_instance_id: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct MarketingRefundRow {
    pub id: i64,
    pub refund_no: String,
    pub idempotency_key: String,
    pub order_no: String,
    pub user_id: i64,
    pub amount: i32,
    pub growth_reversed: i32,
    pub points_reversed: i32,
    pub coupon_returned: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct AdDisplayRow {
    pub user_id: i64,
    pub display_date: NaiveDate,
    pub ad_id: i64,
    pub closed_at: Option<DateTime<Utc>>,
}

pub fn parse_json_list<T: serde::de::DeserializeOwned>(value: &Value) -> Vec<T> {
    serde_json::from_value(value.clone()).unwrap_or_default()
}

#[derive(Debug, Clone, FromRow)]
pub struct GrowthLevelRecalcRunRow {
    pub id: i64,
    pub status: String,
    pub trigger_level_id: i64,
    pub trigger_action: String,
    pub changed_fields: Value,
    pub requested_by: Option<i64>,
    pub batch_size: i32,
    pub last_user_id: i64,
    pub total_count: i64,
    pub processed_count: i64,
    pub changed_count: i64,
    pub unchanged_count: i64,
    pub failed_count: i64,
    pub batch_count: i32,
    pub pass_count: i32,
    pub retry_count: i32,
    pub rerun_requested: bool,
    pub duration_ms: i64,
    pub last_error: Option<String>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl GrowthLevelRecalcRunRow {
    pub fn into_view(self) -> GrowthLevelRecalcRunView {
        let changed_fields: Vec<String> = parse_json_list(&self.changed_fields);
        GrowthLevelRecalcRunView {
            id: self.id,
            status: self.status,
            trigger_level_id: self.trigger_level_id,
            trigger_action: self.trigger_action,
            changed_fields,
            requested_by: self.requested_by,
            batch_size: self.batch_size,
            last_user_id: self.last_user_id,
            total_count: self.total_count,
            processed_count: self.processed_count,
            changed_count: self.changed_count,
            unchanged_count: self.unchanged_count,
            failed_count: self.failed_count,
            batch_count: self.batch_count,
            pass_count: self.pass_count,
            retry_count: self.retry_count,
            duration_ms: self.duration_ms,
            last_error: self.last_error,
            started_at: self.started_at,
            finished_at: self.finished_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}
