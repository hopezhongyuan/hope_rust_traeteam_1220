use std::sync::Arc;

use shop_infra::product::ProductService;

#[derive(Clone)]
pub struct AppState {
    pub service: Arc<ProductService>,
}

impl AppState {
    pub fn new(service: Arc<ProductService>) -> Self {
        Self { service }
    }
}
