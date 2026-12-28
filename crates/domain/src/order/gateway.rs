//! 03 订单模块外部契约：08 库存（lock/deduct/release）、微信支付适配层、
//! 10 营销（quote/paid/refund）、04 佣金（snapshot/reversal）与分销员解析。

use async_trait::async_trait;
use chrono::{DateTime, Utc};

use crate::product::AppError;

use super::model::*;

/// 08 库存内部契约适配层：入参 biz_no（= order_no）+ sku_id + qty，
/// 幂等键由 08 按 `lock|deduct|release:{biz_no}:{sku_id}` 派生。
#[async_trait]
pub trait OrderInventoryGateway: Send + Sync {
    async fn lock(&self, biz_no: &str, sku_id: i64, qty: i32) -> Result<(), AppError>;

    async fn deduct(&self, biz_no: &str, sku_id: i64, qty: i32) -> Result<(), AppError>;

    async fn release(&self, biz_no: &str, sku_id: i64, qty: i32) -> Result<(), AppError>;
}

/// 微信支付适配层（JSAPI 预支付、回调验签解密、原路退款）。
#[async_trait]
pub trait PaymentGateway: Send + Sync {
    fn adapter_name(&self) -> &'static str;

    fn is_configured(&self) -> bool {
        true
    }

    async fn prepay_jsapi(&self, command: PrepayCommand) -> Result<PrepayParams, AppError>;

    async fn verify_notify(
        &self,
        headers: &PaymentNotifyHeaders,
        raw_body: &str,
    ) -> Result<PaymentNotifyEvent, AppError>;

    async fn refund(&self, command: RefundCommand) -> Result<RefundResult, AppError>;

    /// 按商户订单号主动查单（GET /v3/pay/transactions/out-trade-no/{out_trade_no}?mchid=...）。
    /// 实现方必须完成平台公钥响应验签并核对商户号与商户订单号；验签失败或超时返回 Err，绝不伪造成功。
    async fn query_transaction(&self, _order_no: &str) -> Result<PaymentQueryOutcome, AppError> {
        Err(AppError::service_unavailable(
            "WECHAT_PAY_NOT_CONFIGURED",
            "微信支付适配未配置主动查单",
        ))
    }
}

/// 10 营销内部契约（quote / paid / refund），均按幂等键只生效一次。
#[async_trait]
pub trait MarketingGateway: Send + Sync {
    async fn quote(&self, request: MarketingQuoteRequest)
        -> Result<MarketingQuoteResult, AppError>;

    async fn paid(&self, request: MarketingPaidRequest) -> Result<MarketingPaidResult, AppError>;

    async fn refund(&self, request: MarketingRefundRequest) -> Result<(), AppError>;
}

/// 04 佣金内部契约（支付成功计算并回写两级快照 / 退款完成回冲事件）。
#[async_trait]
pub trait CommissionGateway: Send + Sync {
    async fn snapshot(
        &self,
        request: CommissionSnapshotRequest,
    ) -> Result<CommissionSnapshot, AppError>;

    async fn reversal(&self, request: CommissionReversalRequest) -> Result<(), AppError>;
}

/// 04 分销关系查询（买家归属的分销员）。04 未实现时默认返回 None，
/// 03 不信任客户端传入的分销员，只在支付成功时把该 ID 交给 04 计算。
#[async_trait]
pub trait DistributorResolver: Send + Sync {
    async fn resolve_distributor(&self, _user_id: i64) -> Result<Option<i64>, AppError> {
        Ok(None)
    }
}

/// 售后超时提醒与异常告警适配层（站内消息 / 通知归 09、02 后续接入）。
#[async_trait]
pub trait OrderAlertGateway: Send + Sync {
    async fn after_sale_timeout(
        &self,
        after_sale_no: &str,
        order_no: &str,
        created_at: DateTime<Utc>,
    ) -> Result<(), AppError>;

    async fn operation_anomaly(
        &self,
        kind: &str,
        order_no: Option<&str>,
        detail: &serde_json::Value,
    ) -> Result<(), AppError>;
}

// 默认告警实现（仅落 tracing 日志）位于 `shop-infra`（domain 不依赖 tracing）。
