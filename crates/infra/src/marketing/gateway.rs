//! 10 营销对外契约适配：03 订单内部契约（进程内真实实现，等价 HTTP /internal/marketing/*）
//! 与 06 装修优惠券启用态网关。

use std::collections::HashSet;
use std::sync::Arc;

use async_trait::async_trait;

use shop_domain::decoration::{CouponCard, CouponGateway};
use shop_domain::marketing::*;
use shop_domain::order::{
    MarketingGateway, MarketingPaidRequest, MarketingPaidResult, MarketingQuoteRequest,
    MarketingQuoteResult, MarketingRefundRequest,
};
use shop_domain::product::AppError;

use super::MarketingService;

/// 03 → 10 内部契约真实实现：直接调用 `MarketingService` 的 quote / paid / refund，
/// 幂等键与订单号口径与 HTTP 契约一致（`quote:{order_no}`、`paid:{order_no}`、`refund:{refund_no}`）。
pub struct MarketingContractGateway {
    service: Arc<MarketingService>,
}

impl MarketingContractGateway {
    pub fn new(service: Arc<MarketingService>) -> Self {
        Self { service }
    }
}

#[async_trait]
impl MarketingGateway for MarketingContractGateway {
    async fn quote(
        &self,
        request: MarketingQuoteRequest,
    ) -> Result<MarketingQuoteResult, AppError> {
        let internal = InternalQuoteRequest {
            idempotency_key: request.idempotency_key,
            order_no: request.order_no,
            user_id: request.user_id,
            items: request
                .items
                .into_iter()
                .map(|item| InternalQuoteItem {
                    sku_id: item.sku_id,
                    product_id: item.product_id,
                    product_name: Some(item.product_name),
                    qty: item.qty,
                    unit_price_cents: item.unit_price_cents,
                    item_amount_cents: item.item_amount_cents,
                    exclude_member_discount: item.exclude_member_discount,
                })
                .collect(),
            coupon_instance_id: request.coupon_instance_id,
            coupon_instance_ids: None,
            address: None,
        };
        let response = self.service.internal_quote(internal).await?;
        Ok(MarketingQuoteResult {
            item_amount: response.item_amount,
            member_discount_amount: response.member_discount_amount,
            coupon_discount_amount: response.coupon_discount_amount,
            pay_amount: response.pay_amount,
            coupon_instance_id: response.coupon_instance_id,
        })
    }

    async fn paid(&self, request: MarketingPaidRequest) -> Result<MarketingPaidResult, AppError> {
        let response = self
            .service
            .internal_paid(InternalPaidRequest {
                idempotency_key: request.idempotency_key,
                order_no: request.order_no,
                user_id: request.user_id,
                pay_amount: request.pay_amount,
                distributor_id: request.distributor_id,
            })
            .await?;
        Ok(MarketingPaidResult {
            points_awarded: response.points_awarded,
            idempotent: Some(response.idempotent),
        })
    }

    async fn refund(&self, request: MarketingRefundRequest) -> Result<(), AppError> {
        self.service
            .internal_refund(InternalRefundRequest {
                idempotency_key: request.idempotency_key,
                order_no: request.order_no,
                refund_no: request.refund_no,
                after_sale_no: request.after_sale_no,
                user_id: request.user_id,
                amount: request.amount,
                pay_amount: request.pay_amount,
                coupon_instance_id: request.coupon_instance_id,
            })
            .await?;
        Ok(())
    }
}

/// 06 装修优惠券区块：启用态以真实 10 券模板 status = 'enabled' 为准。
pub struct MarketingCouponGateway {
    service: Arc<MarketingService>,
}

impl MarketingCouponGateway {
    pub fn new(service: Arc<MarketingService>) -> Self {
        Self { service }
    }
}

#[async_trait]
impl CouponGateway for MarketingCouponGateway {
    fn is_connected(&self) -> bool {
        true
    }

    async fn active_coupon_ids(
        &self,
        coupon_template_ids: &[i64],
    ) -> Result<HashSet<i64>, AppError> {
        self.service
            .active_coupon_template_ids(coupon_template_ids)
            .await
    }

    async fn coupon_cards(&self, coupon_template_ids: &[i64]) -> Result<Vec<CouponCard>, AppError> {
        self.service
            .coupon_template_cards(coupon_template_ids)
            .await
    }
}
