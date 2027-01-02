use std::sync::Arc;

use shop_domain::asset::OssGateway;
use shop_domain::product::{Clock, OperationLogGateway};
use shop_infra::analytics::{AnalyticsService, AnalyticsServiceDeps};
use shop_infra::asset::{AssetService, SqlAssetGateway};
use shop_infra::cart::CartService;
use shop_infra::decoration::DecorationService;
use shop_infra::distribution::{
    distribution_service_with_provider, DistributionCommissionGateway, DistributionService,
    SqlDistributorResolver,
};
use shop_infra::inventory::InventoryService;
use shop_infra::marketing::{MarketingCouponGateway, MarketingService, MarketingServiceDeps};
use shop_infra::order::{
    marketing_adapter_is_internal, marketing_gateway_with_service, order_service_with_platform,
    OrderService,
};
use shop_infra::oss::RealOssGateway;
use shop_infra::platform::PlatformSettingsService;
use shop_infra::product::{ProductService, SystemClock};
use shop_infra::settings::SqlOperationLogGateway;
use shop_infra::tag::{TagService, TagServiceDeps};
use shop_infra::user::{wechat_gateway_with_provider, UserService};

pub const BRAND_RATE_LIMIT: usize = 120;
pub const BRAND_RATE_WINDOW_SECS: u64 = 60;

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// §43.3.6 公开品牌进程内按 IP 滑动窗口限流器：默认每 IP 120 次/60 秒。
/// 互斥锁仅在同步内存操作内持有，不跨 `.await`。
pub struct BrandRateLimiter {
    limit: usize,
    window: Duration,
    buckets: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl BrandRateLimiter {
    pub fn new(limit: usize, window: Duration) -> Self {
        Self {
            limit,
            window,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    pub fn check(&self, ip: &str, now: Instant) -> bool {
        let cutoff = now.checked_sub(self.window).unwrap_or(now);
        let mut buckets = self.buckets.lock().unwrap_or_else(|err| err.into_inner());
        if buckets.len() > 4096 {
            buckets.retain(|_, hits| hits.back().is_some_and(|last| *last > cutoff));
        }
        let hits = buckets.entry(ip.to_string()).or_default();
        while hits.front().is_some_and(|front| *front <= cutoff) {
            hits.pop_front();
        }
        if hits.len() >= self.limit {
            return false;
        }
        hits.push_back(now);
        true
    }
}

#[derive(Clone)]
pub struct AppState {
    pub service: Arc<ProductService>,
    pub inventory: Arc<InventoryService>,
    pub assets: Arc<AssetService>,
    pub settings: Arc<shop_infra::settings::SettingsService>,
    pub users: Arc<UserService>,
    pub order: Arc<OrderService>,
    pub cart: Arc<CartService>,
    pub distribution: Arc<DistributionService>,
    pub decoration: Arc<DecorationService>,
    pub marketing: Arc<MarketingService>,
    pub analytics: Arc<AnalyticsService>,
    pub tags: Arc<TagService>,
    /// 09 平台参数：密文配置、运行时提供者（库 > env）与本地自检。
    pub platform: Arc<PlatformSettingsService>,
    /// 服务间内部接口静态凭证（环境变量 SERVICE_API_TOKEN 注入），不走后台用户会话。
    pub service_token: Option<String>,
    pub image_urls: shop_infra::image_url::ImageUrlPolicy,
    pub brand_rate_limiter: Arc<BrandRateLimiter>,
}

impl AppState {
    pub fn new(service: Arc<ProductService>) -> Self {
        let pool = service.pool().clone();
        let inventory = Arc::new(service.inventory_service());
        let oss: Arc<dyn OssGateway> = Arc::new(RealOssGateway::from_env());
        let assets = Arc::new(service.asset_service(oss.clone()));
        Self::assemble(service, inventory, assets, pool, oss, None)
    }

    pub fn new_with_services(
        service: Arc<ProductService>,
        inventory: Arc<InventoryService>,
        assets: Arc<AssetService>,
    ) -> Self {
        let pool = service.pool().clone();
        let oss: Arc<dyn OssGateway> = Arc::new(RealOssGateway::from_env());
        Self::assemble(service, inventory, assets, pool, oss, None)
    }

    /// 显式注入平台参数服务（测试用于注入自定义 env 快照与共享提供者）。
    pub fn new_with_services_and_platform(
        service: Arc<ProductService>,
        inventory: Arc<InventoryService>,
        assets: Arc<AssetService>,
        platform: Arc<PlatformSettingsService>,
    ) -> Self {
        let pool = service.pool().clone();
        let oss: Arc<dyn OssGateway> = Arc::new(RealOssGateway::from_env());
        Self::assemble(service, inventory, assets, pool, oss, Some(platform))
    }

    fn assemble(
        service: Arc<ProductService>,
        inventory: Arc<InventoryService>,
        assets: Arc<AssetService>,
        pool: sqlx::PgPool,
        oss: Arc<dyn OssGateway>,
        platform: Option<Arc<PlatformSettingsService>>,
    ) -> Self {
        let settings = Arc::new(shop_infra::settings::SettingsService::new(pool.clone()));
        let platform =
            platform.unwrap_or_else(|| Arc::new(PlatformSettingsService::new(pool.clone())));
        let platform_provider = (*platform.provider()).clone();
        let users = Arc::new(UserService::new(
            pool.clone(),
            oss,
            wechat_gateway_with_provider(platform_provider.clone()),
        ));
        let operation_log: Arc<dyn OperationLogGateway> =
            Arc::new(SqlOperationLogGateway::new(pool.clone()));
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let cart = Arc::new(CartService::new(
            pool.clone(),
            inventory.clone(),
            clock.clone(),
        ));
        let sql_assets = Arc::new(SqlAssetGateway::new(assets.clone()));
        let distribution = Arc::new(distribution_service_with_provider(
            pool.clone(),
            operation_log.clone(),
            clock.clone(),
            users.clone(),
            platform_provider.clone(),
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
            order_service_with_platform(
                pool.clone(),
                operation_log,
                clock,
                inventory.clone(),
                Arc::new(DistributionCommissionGateway::new(distribution.clone())),
                Arc::new(SqlDistributorResolver::new(pool)),
                marketing_gateway_with_service(marketing.clone()),
                platform_provider,
            )
            .with_marketing_internal(marketing_internal),
        );
        let tags = Arc::new(TagService::new(TagServiceDeps {
            pool: settings.pool().clone(),
            clock: Arc::new(SystemClock),
            coupon_refs: Arc::new(shop_infra::marketing::SqlCouponTagReferenceGateway::new(
                settings.pool().clone(),
            )),
        }));
        Self {
            service,
            inventory,
            assets,
            settings,
            users,
            order,
            cart,
            distribution,
            decoration,
            marketing,
            analytics,
            tags,
            platform,
            service_token: service_token_from_env(),
            image_urls: shop_infra::image_url::ImageUrlPolicy::from_env(),
            brand_rate_limiter: Arc::new(BrandRateLimiter::new(
                BRAND_RATE_LIMIT,
                Duration::from_secs(BRAND_RATE_WINDOW_SECS),
            )),
        }
    }

    pub fn with_image_url_policy(mut self, policy: shop_infra::image_url::ImageUrlPolicy) -> Self {
        self.image_urls = policy;
        self
    }

    pub fn with_service_token(mut self, token: Option<String>) -> Self {
        self.service_token = token;
        self
    }

    /// 测试或显式装配时替换平台参数服务（路由读取与写入使用同一实例）。
    pub fn with_platform_service(mut self, platform: Arc<PlatformSettingsService>) -> Self {
        self.platform = platform;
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

    /// 测试或显式装配时替换标签服务（注入可控时钟与券引用网关替身）。
    pub fn with_tag_service(mut self, tags: Arc<TagService>) -> Self {
        self.tags = tags;
        self
    }
}

fn service_token_from_env() -> Option<String> {
    std::env::var("SERVICE_API_TOKEN")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

#[cfg(test)]
mod brand_rate_limit_tests {
    use super::*;

    #[test]
    fn per_ip_limit_and_sliding_window_recovery() {
        let limiter = BrandRateLimiter::new(120, Duration::from_secs(60));
        let t0 = Instant::now();
        for _ in 0..120 {
            assert!(limiter.check("1.1.1.1", t0));
        }
        assert!(!limiter.check("1.1.1.1", t0 + Duration::from_millis(1)));
        assert!(!limiter.check(
            "1.1.1.1",
            t0 + Duration::from_secs(59) + Duration::from_millis(999)
        ));
        assert!(limiter.check("1.1.1.1", t0 + Duration::from_secs(60)));
        // 另一 IP 独立桶不受影响
        for _ in 0..120 {
            assert!(limiter.check("2.2.2.2", t0));
        }

        // 滑动窗口（非固定整点重置）：120 次均匀分布在 [t1, t1+59.5s]，窗口起点后逐个释放
        let sliding = BrandRateLimiter::new(120, Duration::from_secs(60));
        let t1 = Instant::now() + Duration::from_secs(1000);
        for k in 0..120u64 {
            assert!(sliding.check("3.3.3.3", t1 + Duration::from_millis(500 * k)));
        }
        assert!(!sliding.check(
            "3.3.3.3",
            t1 + Duration::from_secs(59) + Duration::from_millis(900)
        ));
        assert!(sliding.check("3.3.3.3", t1 + Duration::from_secs(60)));
        assert!(!sliding.check("3.3.3.3", t1 + Duration::from_secs(60)));
        assert!(sliding.check(
            "3.3.3.3",
            t1 + Duration::from_secs(60) + Duration::from_millis(500)
        ));
    }
}
