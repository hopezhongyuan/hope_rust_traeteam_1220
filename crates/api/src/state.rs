use std::sync::Arc;

use shop_infra::inventory::InventoryService;
use shop_infra::product::ProductService;

#[derive(Clone)]
pub struct AppState {
    pub service: Arc<ProductService>,
    pub inventory: Arc<InventoryService>,
}

impl AppState {
    pub fn new(service: Arc<ProductService>) -> Self {
        let inventory = Arc::new(service.inventory_service());
        Self { service, inventory }
    }

    pub fn with_inventory(service: Arc<ProductService>, inventory: Arc<InventoryService>) -> Self {
        Self { service, inventory }
    }
}
