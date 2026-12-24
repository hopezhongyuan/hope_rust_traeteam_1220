use std::sync::Arc;

use shop_domain::asset::OssGateway;
use shop_infra::asset::AssetService;
use shop_infra::inventory::InventoryService;
use shop_infra::oss::RealOssGateway;
use shop_infra::product::ProductService;
use shop_infra::settings::SettingsService;
use shop_infra::user::{wechat_gateway_from_env, UserService};

#[derive(Clone)]
pub struct AppState {
    pub service: Arc<ProductService>,
    pub inventory: Arc<InventoryService>,
    pub assets: Arc<AssetService>,
    pub settings: Arc<SettingsService>,
    pub users: Arc<UserService>,
    /// 服务间内部接口静态凭证（环境变量 SERVICE_API_TOKEN 注入），不走后台用户会话。
    pub service_token: Option<String>,
}

impl AppState {
    pub fn new(service: Arc<ProductService>) -> Self {
        let inventory = Arc::new(service.inventory_service());
        let oss: Arc<dyn OssGateway> = Arc::new(RealOssGateway::from_env());
        let assets = Arc::new(service.asset_service(oss.clone()));
        let settings = Arc::new(SettingsService::new(service.pool().clone()));
        let users = Arc::new(UserService::new(
            service.pool().clone(),
            oss,
            wechat_gateway_from_env(),
        ));
        Self {
            service,
            inventory,
            assets,
            settings,
            users,
            service_token: service_token_from_env(),
        }
    }

    pub fn new_with_services(
        service: Arc<ProductService>,
        inventory: Arc<InventoryService>,
        assets: Arc<AssetService>,
    ) -> Self {
        let settings = Arc::new(SettingsService::new(service.pool().clone()));
        let oss: Arc<dyn OssGateway> = Arc::new(RealOssGateway::from_env());
        let users = Arc::new(UserService::new(
            service.pool().clone(),
            oss,
            wechat_gateway_from_env(),
        ));
        Self {
            service,
            inventory,
            assets,
            settings,
            users,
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
}

fn service_token_from_env() -> Option<String> {
    std::env::var("SERVICE_API_TOKEN")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}
