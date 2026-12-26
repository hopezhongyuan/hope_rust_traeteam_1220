//! 03 订单外部适配：08 库存内部契约（同库进程内调用真实 InventoryService）、
//! 10 营销 HTTP/模拟适配、04 佣金 HTTP/模拟适配、分销员解析占位。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

use shop_domain::inventory::InternalStockRequest;
use shop_domain::order::*;
use shop_domain::product::{AppError, ErrorKind};

use crate::inventory::InventoryService;

/// 08 库存内部契约真实实现：调用 InventoryService 的 lock/deduct/release，
/// 入参 `biz_no=order_no + sku_id + qty`，幂等键由 08 派生 `lock|deduct|release:{biz_no}:{sku_id}`。
pub struct InventoryContractGateway {
    service: Arc<InventoryService>,
}

impl InventoryContractGateway {
    pub fn new(service: Arc<InventoryService>) -> Self {
        Self { service }
    }

    fn request(biz_no: &str, sku_id: i64, qty: i32) -> InternalStockRequest {
        InternalStockRequest {
            biz_no: biz_no.to_string(),
            sku_id,
            qty,
            idempotency_key: None,
        }
    }
}

#[async_trait]
impl OrderInventoryGateway for InventoryContractGateway {
    async fn lock(&self, biz_no: &str, sku_id: i64, qty: i32) -> Result<(), AppError> {
        self.service
            .lock_stock(None, Self::request(biz_no, sku_id, qty))
            .await?;
        Ok(())
    }

    async fn deduct(&self, biz_no: &str, sku_id: i64, qty: i32) -> Result<(), AppError> {
        self.service
            .deduct_stock(None, Self::request(biz_no, sku_id, qty))
            .await?;
        Ok(())
    }

    async fn release(&self, biz_no: &str, sku_id: i64, qty: i32) -> Result<(), AppError> {
        self.service
            .release_stock(None, Self::request(biz_no, sku_id, qty))
            .await?;
        Ok(())
    }
}

// ---------------- 10 营销适配 ----------------

fn env_non_empty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn env_mock_allowed() -> bool {
    let env = std::env::var("APP_ENV").unwrap_or_default();
    !matches!(
        env.trim().to_ascii_lowercase().as_str(),
        "production" | "prod"
    )
}

fn build_http_client(prefix: &str) -> reqwest::Client {
    let timeout_secs = std::env::var(format!("{prefix}_REQUEST_TIMEOUT_SECS"))
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(10);
    reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

async fn post_contract<B: Serialize, R: DeserializeOwned>(
    http: &reqwest::Client,
    base: &str,
    service_token: &str,
    path: &str,
    body: &B,
    not_configured_code: &str,
    upstream_code: &str,
) -> Result<R, AppError> {
    if base.is_empty() || service_token.is_empty() {
        return Err(AppError::service_unavailable(
            not_configured_code,
            "外部契约地址或服务凭证未配置",
        ));
    }
    let url = format!("{}{}", base.trim_end_matches('/'), path);
    let payload = serde_json::to_string(body)
        .map_err(|err| AppError::internal(format!("契约请求序列化失败：{err}")))?;
    let response = http
        .post(&url)
        .header("x-service-token", service_token)
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .body(payload)
        .send()
        .await
        .map_err(|err| {
            AppError::service_unavailable(upstream_code, format!("上游调用失败：{err}"))
        })?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        let parsed: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        let code = parsed["code"].as_str().unwrap_or_default().to_string();
        let message = parsed["message"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| format!("上游返回 {}", status.as_u16()));
        if status.as_u16() == 409 || code == "COUPON_UNAVAILABLE" {
            return Err(AppError::conflict(
                if code.is_empty() {
                    "COUPON_UNAVAILABLE".to_string()
                } else {
                    code
                },
                message,
            ));
        }
        if status.as_u16() == 404 {
            return Err(AppError::not_found(
                if code.is_empty() {
                    "UPSTREAM_NOT_FOUND".to_string()
                } else {
                    code
                },
                message,
            ));
        }
        return Err(AppError::service_unavailable(
            upstream_code,
            format!("上游返回 {}：{}", status.as_u16(), message),
        ));
    }
    if text.trim().is_empty() {
        return serde_json::from_str("{}").map_err(|_| AppError::internal("上游响应解析失败"));
    }
    serde_json::from_str(&text)
        .map_err(|err| AppError::internal(format!("上游响应解析失败：{err}")))
}

pub struct HttpMarketingGateway {
    http: reqwest::Client,
    base: String,
    service_token: String,
}

impl HttpMarketingGateway {
    pub fn from_env() -> Self {
        Self {
            http: build_http_client("MARKETING"),
            base: env_non_empty("MARKETING_API_BASE").unwrap_or_default(),
            service_token: env_non_empty("SERVICE_API_TOKEN").unwrap_or_default(),
        }
    }
}

#[async_trait]
impl MarketingGateway for HttpMarketingGateway {
    async fn quote(
        &self,
        request: MarketingQuoteRequest,
    ) -> Result<MarketingQuoteResult, AppError> {
        post_contract(
            &self.http,
            &self.base,
            &self.service_token,
            "/internal/marketing/quote",
            &request,
            "MARKETING_NOT_CONFIGURED",
            "MARKETING_UPSTREAM_ERROR",
        )
        .await
    }

    async fn paid(&self, request: MarketingPaidRequest) -> Result<MarketingPaidResult, AppError> {
        post_contract(
            &self.http,
            &self.base,
            &self.service_token,
            "/internal/marketing/paid",
            &request,
            "MARKETING_NOT_CONFIGURED",
            "MARKETING_UPSTREAM_ERROR",
        )
        .await
    }

    async fn refund(&self, request: MarketingRefundRequest) -> Result<(), AppError> {
        let _: Value = post_contract(
            &self.http,
            &self.base,
            &self.service_token,
            "/internal/marketing/refund",
            &request,
            "MARKETING_NOT_CONFIGURED",
            "MARKETING_UPSTREAM_ERROR",
        )
        .await?;
        Ok(())
    }
}

/// 本地模拟 10 营销适配：仅非生产/测试可用。quote 不做优惠（实付=商品金额），
/// paid 按实付每 1 元返 1 积分，refund 幂等记录；不实现真实优惠与退券规则。
#[derive(Default)]
pub struct MockMarketingGateway {
    state: Mutex<MockMarketingState>,
}

#[derive(Default)]
struct MockMarketingState {
    quotes: HashMap<String, MarketingQuoteResult>,
    paid: HashMap<String, MarketingPaidResult>,
    refunds: HashMap<String, MarketingRefundRequest>,
}

#[async_trait]
impl MarketingGateway for MockMarketingGateway {
    async fn quote(
        &self,
        request: MarketingQuoteRequest,
    ) -> Result<MarketingQuoteResult, AppError> {
        let mut state = self.state.lock().unwrap();
        if let Some(existing) = state.quotes.get(&request.idempotency_key) {
            return Ok(existing.clone());
        }
        let item_amount: i32 = request
            .items
            .iter()
            .map(|item| item.item_amount_cents)
            .sum();
        if item_amount < 1 {
            return Err(AppError::validation("items", "商品金额无效"));
        }
        let result = MarketingQuoteResult {
            item_amount,
            member_discount_amount: 0,
            coupon_discount_amount: 0,
            pay_amount: item_amount,
            coupon_instance_id: request.coupon_instance_id,
        };
        state.quotes.insert(request.idempotency_key, result.clone());
        Ok(result)
    }

    async fn paid(&self, request: MarketingPaidRequest) -> Result<MarketingPaidResult, AppError> {
        let mut state = self.state.lock().unwrap();
        if let Some(existing) = state.paid.get(&request.idempotency_key) {
            let mut cloned = existing.clone();
            cloned.idempotent = Some(true);
            return Ok(cloned);
        }
        let result = MarketingPaidResult {
            points_awarded: (request.pay_amount / 100).max(0),
            idempotent: Some(false),
        };
        state.paid.insert(request.idempotency_key, result.clone());
        Ok(result)
    }

    async fn refund(&self, request: MarketingRefundRequest) -> Result<(), AppError> {
        let mut state = self.state.lock().unwrap();
        state
            .refunds
            .entry(request.idempotency_key.clone())
            .or_insert(request);
        Ok(())
    }
}

// ---------------- 04 佣金适配 ----------------

pub struct HttpCommissionGateway {
    http: reqwest::Client,
    base: String,
    service_token: String,
}

impl HttpCommissionGateway {
    pub fn from_env() -> Self {
        Self {
            http: build_http_client("COMMISSION"),
            base: env_non_empty("COMMISSION_API_BASE").unwrap_or_default(),
            service_token: env_non_empty("SERVICE_API_TOKEN").unwrap_or_default(),
        }
    }
}

#[async_trait]
impl CommissionGateway for HttpCommissionGateway {
    async fn snapshot(
        &self,
        request: CommissionSnapshotRequest,
    ) -> Result<CommissionSnapshot, AppError> {
        post_contract(
            &self.http,
            &self.base,
            &self.service_token,
            "/internal/commission/snapshot",
            &request,
            "COMMISSION_NOT_CONFIGURED",
            "COMMISSION_UPSTREAM_ERROR",
        )
        .await
    }

    async fn reversal(&self, request: CommissionReversalRequest) -> Result<(), AppError> {
        let _: Value = post_contract(
            &self.http,
            &self.base,
            &self.service_token,
            "/internal/commission/reversal",
            &request,
            "COMMISSION_NOT_CONFIGURED",
            "COMMISSION_UPSTREAM_ERROR",
        )
        .await?;
        Ok(())
    }
}

/// 本地模拟 04 佣金适配：仅非生产/测试可用。有分销员时按一级 10%、二级 5% 计算并幂等缓存；
/// 这是模拟 04 行为，03 自身不计算佣金。
#[derive(Default)]
pub struct MockCommissionGateway {
    state: Mutex<MockCommissionState>,
}

#[derive(Default)]
struct MockCommissionState {
    snapshots: HashMap<String, CommissionSnapshot>,
    reversals: HashMap<String, CommissionReversalRequest>,
}

#[async_trait]
impl CommissionGateway for MockCommissionGateway {
    async fn snapshot(
        &self,
        request: CommissionSnapshotRequest,
    ) -> Result<CommissionSnapshot, AppError> {
        let mut state = self.state.lock().unwrap();
        if let Some(existing) = state.snapshots.get(&request.idempotency_key) {
            return Ok(existing.clone());
        }
        let snapshot = if request.distributor_id.is_some() {
            let l1_bps = 1000;
            let l2_bps = 500;
            CommissionSnapshot {
                l1_bps,
                l1_amount: ((request.pay_amount as i64 * l1_bps as i64) / 10_000) as i32,
                l2_bps,
                l2_amount: ((request.pay_amount as i64 * l2_bps as i64) / 10_000) as i32,
            }
        } else {
            CommissionSnapshot::default()
        };
        state
            .snapshots
            .insert(request.idempotency_key, snapshot.clone());
        Ok(snapshot)
    }

    async fn reversal(&self, request: CommissionReversalRequest) -> Result<(), AppError> {
        let mut state = self.state.lock().unwrap();
        state
            .reversals
            .entry(request.idempotency_key.clone())
            .or_insert(request);
        Ok(())
    }
}

/// 04 未实现时的分销员解析占位：返回 None（订单 distributor_id 为空，不信任客户端输入）。
pub struct NoDistributorResolver;

#[async_trait]
impl DistributorResolver for NoDistributorResolver {
    async fn resolve_distributor(&self, _user_id: i64) -> Result<Option<i64>, AppError> {
        Ok(None)
    }
}

/// 默认告警实现：仅落 tracing 日志，不伪造通知成功。
pub struct TracingOrderAlertGateway;

#[async_trait]
impl OrderAlertGateway for TracingOrderAlertGateway {
    async fn after_sale_timeout(
        &self,
        after_sale_no: &str,
        order_no: &str,
        created_at: chrono::DateTime<chrono::Utc>,
    ) -> Result<(), AppError> {
        tracing::warn!(
            after_sale_no,
            order_no,
            created_at = %created_at,
            "售后单超过 48 小时未处理，提醒负责人"
        );
        Ok(())
    }

    async fn operation_anomaly(
        &self,
        kind: &str,
        order_no: Option<&str>,
        detail: &serde_json::Value,
    ) -> Result<(), AppError> {
        tracing::error!(kind, order_no, detail = %detail, "订单模块异常告警");
        Ok(())
    }
}

pub fn inventory_contract_gateway(
    service: Arc<InventoryService>,
) -> Arc<dyn OrderInventoryGateway> {
    Arc::new(InventoryContractGateway::new(service))
}

pub fn marketing_gateway_from_env() -> Arc<dyn MarketingGateway> {
    let adapter = std::env::var("MARKETING_ADAPTER")
        .unwrap_or_else(|_| "http".to_string())
        .trim()
        .to_ascii_lowercase();
    if adapter == "mock" && env_mock_allowed() {
        Arc::new(MockMarketingGateway::default())
    } else {
        Arc::new(HttpMarketingGateway::from_env())
    }
}

/// 03 → 10 适配选择：`MARKETING_ADAPTER` 为 `http` 时走 HTTP 契约（保留外部 10 桩/独立部署兼容）；
/// 为 `mock` 且非生产时走内存模拟；其余（缺省 `internal`）走进程内真实 10 营销服务。
pub fn marketing_gateway_with_service(
    service: Arc<crate::marketing::MarketingService>,
) -> Arc<dyn MarketingGateway> {
    let adapter = std::env::var("MARKETING_ADAPTER")
        .unwrap_or_else(|_| "internal".to_string())
        .trim()
        .to_ascii_lowercase();
    match adapter.as_str() {
        "http" => Arc::new(HttpMarketingGateway::from_env()),
        "mock" if env_mock_allowed() => Arc::new(MockMarketingGateway::default()),
        _ => Arc::new(crate::marketing::MarketingContractGateway::new(service)),
    }
}

/// 当前 MARKETING_ADAPTER 是否走进程内真实 10 营销服务（下单报价可复用订单事务连接）。
pub fn marketing_adapter_is_internal() -> bool {
    let adapter = std::env::var("MARKETING_ADAPTER")
        .unwrap_or_else(|_| "internal".to_string())
        .trim()
        .to_ascii_lowercase();
    match adapter.as_str() {
        "http" => false,
        "mock" if env_mock_allowed() => false,
        _ => true,
    }
}

pub fn commission_gateway_from_env() -> Arc<dyn CommissionGateway> {
    let adapter = std::env::var("COMMISSION_ADAPTER")
        .unwrap_or_else(|_| "http".to_string())
        .trim()
        .to_ascii_lowercase();
    if adapter == "mock" && env_mock_allowed() {
        Arc::new(MockCommissionGateway::default())
    } else {
        Arc::new(HttpCommissionGateway::from_env())
    }
}

pub fn order_error_message(err: &AppError) -> &str {
    &err.message
}

pub fn is_not_configured(err: &AppError) -> bool {
    err.kind == ErrorKind::ServiceUnavailable
}
