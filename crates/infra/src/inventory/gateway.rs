use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use shop_domain::product::{GatewayError, InitialStockItem, InventoryGateway};

use super::service::InventoryService;

/// 01 商品模块的 08 库存真实实现（同库进程内调用，取代未联通桩作为默认路径）。
pub struct SqlInventoryGateway {
    service: Arc<InventoryService>,
}

impl SqlInventoryGateway {
    pub fn new(service: Arc<InventoryService>) -> Self {
        Self { service }
    }
}

fn to_gateway_error(err: shop_domain::product::AppError) -> GatewayError {
    GatewayError::Remote {
        code: err.code,
        message: err.message,
    }
}

#[async_trait]
impl InventoryGateway for SqlInventoryGateway {
    fn is_connected(&self) -> bool {
        true
    }

    async fn initial_stock(&self, item: InitialStockItem) -> Result<(), GatewayError> {
        let expected = format!("initial:{}", item.product_id);
        if !item.idempotency_key.is_empty() && item.idempotency_key != expected {
            return Err(GatewayError::Remote {
                code: "IDEMPOTENCY_CONFLICT".to_string(),
                message: format!("幂等键需为 {expected}"),
            });
        }
        self.service
            .initial_stock_trusted(item.product_id, item.sku_id, item.qty)
            .await
            .map(|_| ())
            .map_err(to_gateway_error)
    }

    async fn available_stock(&self, sku_ids: &[i64]) -> Result<HashMap<i64, i64>, GatewayError> {
        if sku_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<(i64, i32, i32)> = sqlx::query_as(
            "SELECT sku_id, on_hand, locked FROM inventory_balance WHERE sku_id = ANY($1)",
        )
        .bind(sku_ids)
        .fetch_all(&self.service.pool)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "inventory available_stock query failed");
            GatewayError::Remote {
                code: "DB_ERROR".to_string(),
                message: "查询库存失败".to_string(),
            }
        })?;
        let mut map: HashMap<i64, i64> = sku_ids.iter().map(|id| (*id, 0)).collect();
        for (sku_id, on_hand, locked) in rows {
            map.insert(sku_id, i64::from((on_hand - locked).max(0)));
        }
        Ok(map)
    }
}
