use std::sync::Arc;

use shop_domain::asset::OssGateway;
use shop_domain::product::{Clock, OperationLogGateway};
use shop_infra::analytics::{AnalyticsService, AnalyticsServiceDeps};
use shop_infra::asset::{AssetService, SqlAssetGateway};
use shop_infra::decoration::DecorationService;
use shop_infra::distribution::{
    distribution_service_from_env, DistributionCommissionGateway, DistributionService,
    SqlDistributorResolver,
};
use shop_infra::inventory::InventoryService;
use shop_infra::marketing::{MarketingCouponGateway, MarketingService, MarketingServiceDeps};
use shop_infra::order::{
    marketing_adapter_is_internal, marketing_gateway_with_service, order_service_with, OrderService,
};
use shop_infra::oss::RealOssGateway;
use shop_infra::product::{ProductService, SystemClock};
use shop_infra::settings::SqlOperationLogGateway;
use shop_infra::user::{wechat_gateway_from_env, UserService};

#[derive(Clone)]
pub struct AppState {
    pub service: Arc<ProductService>,
    pub inventory: Arc<InventoryService>,
    pub assets: Arc<AssetService>,
    pub settings: Arc<shop_infra::settings::SettingsService>,
    pub users: Arc<UserService>,
    pub order: Arc<OrderService>,
    pub distribution: Arc<DistributionService>,
    pub decoration: Arc<DecorationService>,
    pub marketing: Arc<MarketingService>,
    pub analytics: Arc<AnalyticsService>,
    /// 服务间内部接口静态凭证（环境变量 SERVICE_API_TOKEN 注入），不走后台用户会话。
    pub service_token: Option<String>,
}

impl AppState {
    pub fn new(service: Arc<ProductService>) -> Self {
        let pool = service.pool().clone();
        let inventory = Arc::new(service.inventory_service());
        let oss: Arc<dyn OssGateway> = Arc::new(RealOssGateway::from_env());
        let assets = Arc::new(service.asset_service(oss.clone()));
        Self::assemble(service, inventory, assets, pool, oss)
    }

    pub fn new_with_services(
        service: Arc<ProductService>,
        inventory: Arc<InventoryService>,
        assets: Arc<AssetService>,
    ) -> Self {
        let pool = service.pool().clone();
        let oss: Arc<dyn OssGateway> = Arc::new(RealOssGateway::from_env());
        Self::assemble(service, inventory, assets, pool, oss)
    }

    fn assemble(
        service: Arc<ProductService>,
        inventory: Arc<InventoryService>,
        assets: Arc<AssetService>,
        pool: sqlx::PgPool,
        oss: Arc<dyn OssGateway>,
    ) -> Self {
        let settings = Arc::new(shop_infra::settings::SettingsService::new(pool.clone()));
        let users = Arc::new(UserService::new(
            pool.clone(),
            oss,
            wechat_gateway_from_env(),
        ));
        let operation_log: Arc<dyn OperationLogGateway> =
            Arc::new(SqlOperationLogGateway::new(pool.clone()));
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let sql_assets = Arc::new(SqlAssetGateway::new(assets.clone()));
        let distribution = Arc::new(distribution_service_from_env(
            pool.clone(),
            operation_log.clone(),
            clock.clone(),
            users.clone(),
        ));
        let marketing = Arc::new(
            MarketingService::new(MarketingServiceDeps {
                pool: pool.clone(),
                assets: sql_assets.clone(),
                users: users.clone(),
                operation_log: operation_log.clone(),
                clock: clock.clone(),
            })
            .with_realtime_assets(assets.clone()),
        );
        let decoration = Arc::new(
            DecorationService::from_parts_with_coupons(
                pool.clone(),
                sql_assets,
                Arc::new(MarketingCouponGateway::new(marketing.clone())),
                operation_log.clone(),
                clock.clone(),
            )
            .with_asset_service(assets.clone()),
        );
        let analytics = Arc::new(AnalyticsService::new(AnalyticsServiceDeps::from_env(
            pool.clone(),
            operation_log.clone(),
            clock.clone(),
        )));
        let marketing_internal = if marketing_adapter_is_internal() {
            Some(marketing.clone())
        } else {
            None
        };
        let order = Arc::new(
            order_service_with(
                pool.clone(),
                operation_log,
                clock,
                inventory.clone(),
                Arc::new(DistributionCommissionGateway::new(distribution.clone())),
                Arc::new(SqlDistributorResolver::new(pool)),
                marketing_gateway_with_service(marketing.clone()),
            )
            .with_marketing_internal(marketing_internal),
        );
        Self {
            service,
            inventory,
            assets,
            settings,
            users,
            order,
            distribution,
            decoration,
            marketing,
            analytics,
            service_token: service_token_from_env(),
        }
    }

    pub fn with_service_token(mut self, token: Option<String>) -> Self {
        self.service_token = token;
        self
    }

    /// 测试或显式装配时替换用户服务（例如注入 FakeOss / 微信测试替身）。
    pub fn with_user_service(mut self, users: Arc<UserService>) -> Self {
        self.users = users;
        self
    }

    /// 测试或显式装配时替换订单服务（注入支付/营销/佣金测试替身与固定时钟）。
    pub fn with_order_service(mut self, order: Arc<OrderService>) -> Self {
        self.order = order;
        self
    }

    /// 测试或显式装配时替换分销服务（注入固定时钟、测试替身与告警替身）。
    pub fn with_distribution_service(mut self, distribution: Arc<DistributionService>) -> Self {
        self.distribution = distribution;
        self
    }

    /// 测试或显式装配时替换装修服务（注入缓存与优惠券网关替身）。
    pub fn with_decoration_service(mut self, decoration: Arc<DecorationService>) -> Self {
        self.decoration = decoration;
        self
    }

    /// 测试或显式装配时替换营销服务（注入可控时钟与素材测试替身）。
    pub fn with_marketing_service(mut self, marketing: Arc<MarketingService>) -> Self {
        self.marketing = marketing;
        self
    }

    /// 测试或显式装配时替换分析服务（注入可控时钟、缓存与告警替身）。
    pub fn with_analytics_service(mut self, analytics: Arc<AnalyticsService>) -> Self {
        self.analytics = analytics;
        self
    }
}

fn service_token_from_env() -> Option<String> {
    std::env::var("SERVICE_API_TOKEN")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}
