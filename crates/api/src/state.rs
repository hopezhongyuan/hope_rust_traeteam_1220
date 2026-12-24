use std::sync::Arc;

use shop_domain::asset::OssGateway;
use shop_infra::asset::AssetService;
use shop_infra::inventory::InventoryService;
use shop_infra::oss::RealOssGateway;
use shop_infra::product::ProductService;

#[derive(Clone)]
pub struct AppState {
    pub service: Arc<ProductService>,
    pub inventory: Arc<InventoryService>,
    pub assets: Arc<AssetService>,
}

impl AppState {
    pub fn new(service: Arc<ProductService>) -> Self {
        let inventory = Arc::new(service.inventory_service());
        let oss: Arc<dyn OssGateway> = Arc::new(RealOssGateway::from_env());
        let assets = Arc::new(service.asset_service(oss));
        Self {
            service,
            inventory,
            assets,
        }
    }

    pub fn new_with_services(
        service: Arc<ProductService>,
        inventory: Arc<InventoryService>,
        assets: Arc<AssetService>,
    ) -> Self {
        Self {
            service,
            inventory,
            assets,
        }
    }
}
