//! 04 分销员外部适配：02 余额同事务网关、微信分享参数适配（real/mock）、
//! 03 佣金内部契约实现与分销员解析实现。

use std::sync::Arc;

use async_trait::async_trait;
use sqlx::{PgConnection, PgPool};

use shop_domain::distribution::*;
use shop_domain::order::{
    CommissionGateway, CommissionReversalRequest, CommissionSnapshot, CommissionSnapshotRequest,
    DistributorResolver,
};
use shop_domain::product::AppError;
use shop_domain::user::{
    InternalBalanceChangeRequest, InternalBalanceCreditOutcome, InternalPartialDebitOutcome,
};

use crate::user::UserService;

/// 02 余额网关：入账与「最多扣减至 0」回冲均在 04 的业务事务连接上执行（同库同事务）。
#[async_trait]
pub trait BalanceGateway: Send + Sync {
    async fn credit_on(
        &self,
        conn: &mut PgConnection,
        user_id: i64,
        amount_cents: i64,
        biz_id: &str,
        idempotency_key: &str,
        remark: Option<&str>,
    ) -> Result<InternalBalanceCreditOutcome, AppError>;

    async fn debit_up_to_on(
        &self,
        conn: &mut PgConnection,
        user_id: i64,
        max_amount_cents: i64,
        biz_id: &str,
        idempotency_key: &str,
        remark: Option<&str>,
    ) -> Result<InternalPartialDebitOutcome, AppError>;
}

pub struct UserBalanceGateway {
    users: Arc<UserService>,
}

impl UserBalanceGateway {
    pub fn new(users: Arc<UserService>) -> Self {
        Self { users }
    }
}

#[async_trait]
impl BalanceGateway for UserBalanceGateway {
    async fn credit_on(
        &self,
        conn: &mut PgConnection,
        user_id: i64,
        amount_cents: i64,
        biz_id: &str,
        idempotency_key: &str,
        remark: Option<&str>,
    ) -> Result<InternalBalanceCreditOutcome, AppError> {
        self.users
            .internal_balance_credit_on(
                conn,
                user_id,
                InternalBalanceChangeRequest {
                    amount_cents,
                    biz_id: biz_id.to_string(),
                    idempotency_key: Some(idempotency_key.to_string()),
                    remark: remark.map(str::to_string),
                },
            )
            .await
    }

    async fn debit_up_to_on(
        &self,
        conn: &mut PgConnection,
        user_id: i64,
        max_amount_cents: i64,
        biz_id: &str,
        idempotency_key: &str,
        remark: Option<&str>,
    ) -> Result<InternalPartialDebitOutcome, AppError> {
        self.users
            .internal_balance_debit_up_to_on(
                conn,
                user_id,
                max_amount_cents,
                biz_id,
                idempotency_key,
                remark,
            )
            .await
    }
}

fn env_non_empty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn env_mock_allowed() -> bool {
    crate::config::mock_allowed_from_env()
}

/// 推广码规范化：去空白、转大写、限制 4–16 位字母数字。
pub fn normalize_dist_code(raw: &str) -> Result<String, AppError> {
    let code = raw.trim().to_ascii_uppercase();
    let valid = (4..=16).contains(&code.len())
        && code
            .chars()
            .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit());
    if !valid {
        return Err(AppError::validation("dist", "推广码格式无效"));
    }
    Ok(code)
}

fn build_share(
    base: &str,
    app_id: Option<String>,
    adapter: &str,
    input: &ShareLinkInput,
) -> ShareLinkOutput {
    let code = normalize_dist_code(&input.dist_code)
        .unwrap_or_else(|_| input.dist_code.to_ascii_uppercase());
    let key = input
        .spu_code
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| input.product_id.to_string());
    let path = format!("/p/{key}");
    let query = format!("dist={code}");
    let link = format!("{}/p/{key}?dist={code}", base.trim_end_matches('/'));
    let title = format!("{} · 好物推荐", input.product_name);
    ShareLinkOutput {
        title,
        path,
        query,
        link,
        app_id,
        adapter: adapter.to_string(),
    }
}

/// 真实适配：按 SHARE_LINK_BASE 生成带 dist 的小程序路径与链接（不调用微信服务端接口）。
pub struct RealDistributionShareGateway {
    base: String,
    app_id: Option<String>,
    /// 平台参数运行时提供者（库 > env，热生效）；为空时使用构造期 env 快照。
    provider: Option<crate::platform::PlatformConfigProvider>,
}

impl RealDistributionShareGateway {
    pub fn from_env() -> Self {
        Self {
            base: env_non_empty("SHARE_LINK_BASE")
                .unwrap_or_else(|| "https://hopemall.cn".to_string()),
            app_id: env_non_empty("WECHAT_APP_ID").or_else(|| env_non_empty("MINIPROGRAM_APP_ID")),
            provider: None,
        }
    }

    pub fn with_provider(provider: crate::platform::PlatformConfigProvider) -> Self {
        Self {
            base: String::new(),
            app_id: None,
            provider: Some(provider),
        }
    }

    pub fn with_base(base: impl Into<String>, app_id: Option<String>) -> Self {
        Self {
            base: base.into(),
            app_id,
            provider: None,
        }
    }

    fn resolve_runtime(&self) -> Result<(String, Option<String>), AppError> {
        if let Some(provider) = &self.provider {
            let base = provider
                .resolve_value("share_link_base")?
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| "https://hopemall.cn".to_string());
            let app_id = match provider.resolve_value("wechat_app_id")? {
                Some(value) if !value.trim().is_empty() => Some(value),
                _ => env_non_empty("MINIPROGRAM_APP_ID"),
            };
            return Ok((base, app_id));
        }
        Ok((self.base.clone(), self.app_id.clone()))
    }
}

impl DistributionShareGateway for RealDistributionShareGateway {
    fn adapter_name(&self) -> &'static str {
        "real"
    }

    fn normalize_dist(&self, raw: &str) -> Result<String, AppError> {
        normalize_dist_code(raw)
    }

    fn build_product_share(&self, input: ShareLinkInput) -> Result<ShareLinkOutput, AppError> {
        let (base, app_id) = self.resolve_runtime()?;
        Ok(build_share(&base, app_id, "real", &input))
    }
}

/// 测试替身/本地模拟：返回 mock 域名链接；仅非 production/prod 环境生效。
pub struct MockDistributionShareGateway {
    base: String,
    app_id: Option<String>,
}

impl Default for MockDistributionShareGateway {
    fn default() -> Self {
        Self {
            base: "https://mock.hopemall.local".to_string(),
            app_id: Some("mock-wx-app-id".to_string()),
        }
    }
}

impl MockDistributionShareGateway {
    pub fn new() -> Self {
        Self::default()
    }
}

impl DistributionShareGateway for MockDistributionShareGateway {
    fn adapter_name(&self) -> &'static str {
        "mock"
    }

    fn normalize_dist(&self, raw: &str) -> Result<String, AppError> {
        normalize_dist_code(raw)
    }

    fn build_product_share(&self, input: ShareLinkInput) -> Result<ShareLinkOutput, AppError> {
        Ok(build_share(&self.base, self.app_id.clone(), "mock", &input))
    }
}

pub fn share_gateway_from_env() -> Arc<dyn DistributionShareGateway> {
    let adapter = std::env::var("DISTRIBUTION_WECHAT_ADAPTER")
        .unwrap_or_else(|_| "real".to_string())
        .trim()
        .to_ascii_lowercase();
    if adapter == "mock" && env_mock_allowed() {
        Arc::new(MockDistributionShareGateway::new())
    } else {
        Arc::new(RealDistributionShareGateway::from_env())
    }
}

/// 运行时平台配置装配：真实分享适配每次读取提供者（库 > env），保存后热生效。
pub fn share_gateway_with_provider(
    provider: crate::platform::PlatformConfigProvider,
) -> Arc<dyn DistributionShareGateway> {
    let adapter = std::env::var("DISTRIBUTION_WECHAT_ADAPTER")
        .unwrap_or_else(|_| "real".to_string())
        .trim()
        .to_ascii_lowercase();
    if adapter == "mock" && env_mock_allowed() {
        Arc::new(MockDistributionShareGateway::new())
    } else {
        Arc::new(RealDistributionShareGateway::with_provider(provider))
    }
}

pub struct TracingDistributionAlertGateway;

impl DistributionAlertGateway for TracingDistributionAlertGateway {
    fn settlement_failed(&self, order_no: &str, ledger_id: i64, error: &str) {
        tracing::error!(order_no, ledger_id, error, "分销佣金结算失败，已重试 3 次");
    }
}

/// 03 佣金内部契约（进程内真实实现，调用 04 DistributionService）。
pub struct DistributionCommissionGateway {
    service: Arc<super::DistributionService>,
}

impl DistributionCommissionGateway {
    pub fn new(service: Arc<super::DistributionService>) -> Self {
        Self { service }
    }
}

#[async_trait]
impl CommissionGateway for DistributionCommissionGateway {
    async fn snapshot(
        &self,
        request: CommissionSnapshotRequest,
    ) -> Result<CommissionSnapshot, AppError> {
        self.service.snapshot_commission(request).await
    }

    async fn reversal(&self, request: CommissionReversalRequest) -> Result<(), AppError> {
        self.service.reversal_commission(request).await
    }
}

/// 03 分销员解析：买家直接上级分销员 ID（来自 distributor_relation.parent_id）。
pub struct SqlDistributorResolver {
    pool: PgPool,
}

impl SqlDistributorResolver {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl DistributorResolver for SqlDistributorResolver {
    async fn resolve_distributor(&self, user_id: i64) -> Result<Option<i64>, AppError> {
        sqlx::query_scalar("SELECT parent_id FROM distributor_relation WHERE user_id = $1")
            .bind(user_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|err| {
                tracing::error!(error = %err, "resolve distributor relation failed");
                AppError::internal("数据库操作失败")
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_dist_code_trims_uppercases_and_validates() {
        assert_eq!(normalize_dist_code("  gq5128 ").unwrap(), "GQ5128");
        assert_eq!(normalize_dist_code("D000001").unwrap(), "D000001");
        assert!(normalize_dist_code("ab").is_err());
        assert!(normalize_dist_code("bad-code").is_err());
        assert!(normalize_dist_code("12345678901234567").is_err());
    }

    #[test]
    fn share_gateway_builds_path_and_query_with_dist() {
        let real = RealDistributionShareGateway::with_base(
            "https://hopemall.cn",
            Some("wx123".to_string()),
        );
        let out = real
            .build_product_share(ShareLinkInput {
                dist_code: "gq5128".to_string(),
                product_id: 7,
                spu_code: Some("HP-SN-077".to_string()),
                product_name: "城市轻跑鞋".to_string(),
            })
            .unwrap();
        assert_eq!(out.adapter, "real");
        assert_eq!(out.path, "/p/HP-SN-077");
        assert_eq!(out.query, "dist=GQ5128");
        assert_eq!(out.link, "https://hopemall.cn/p/HP-SN-077?dist=GQ5128");
        assert_eq!(out.app_id.as_deref(), Some("wx123"));
        assert!(out.title.contains("城市轻跑鞋"));

        let mock = MockDistributionShareGateway::new();
        let out = mock
            .build_product_share(ShareLinkInput {
                dist_code: "GQ5128".to_string(),
                product_id: 7,
                spu_code: None,
                product_name: "商品".to_string(),
            })
            .unwrap();
        assert_eq!(out.adapter, "mock");
        assert_eq!(out.path, "/p/7");
        assert_eq!(out.link, "https://mock.hopemall.local/p/7?dist=GQ5128");
    }
}
