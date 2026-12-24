use std::collections::HashMap;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use shop_domain::product::{
    AssetGateway, AssetInfo, AssetReference, Clock, GatewayError, InitialStockItem,
    InventoryGateway, NotificationGateway, OperationLogEntry, OperationLogGateway,
};

/// 08 库存服务本地桩：显式标记未联通，不写任何库存数据、不返回伪造成功。
#[derive(Debug, Default)]
pub struct UnconnectedInventoryGateway;

#[async_trait]
impl InventoryGateway for UnconnectedInventoryGateway {
    fn is_connected(&self) -> bool {
        false
    }

    async fn initial_stock(&self, _item: InitialStockItem) -> Result<(), GatewayError> {
        Err(GatewayError::NotConnected {
            service: "08 库存服务",
        })
    }

    async fn available_stock(&self, _sku_ids: &[i64]) -> Result<HashMap<i64, i64>, GatewayError> {
        Err(GatewayError::NotConnected {
            service: "08 库存服务",
        })
    }
}

/// 05 素材服务本地桩：显式标记未联通，不写任何素材/引用数据。
#[derive(Debug, Default)]
pub struct UnconnectedAssetGateway;

#[async_trait]
impl AssetGateway for UnconnectedAssetGateway {
    fn is_connected(&self) -> bool {
        false
    }

    async fn resolve(&self, _asset_ids: &[i64]) -> Result<HashMap<i64, AssetInfo>, GatewayError> {
        Err(GatewayError::NotConnected {
            service: "05 素材服务",
        })
    }

    async fn register_reference(&self, _reference: AssetReference) -> Result<(), GatewayError> {
        Err(GatewayError::NotConnected {
            service: "05 素材服务",
        })
    }

    async fn unregister_reference(&self, _reference: AssetReference) -> Result<(), GatewayError> {
        Err(GatewayError::NotConnected {
            service: "05 素材服务",
        })
    }
}

/// 站内消息本地桩：未联通 02/09 消息能力，不伪造送达。
#[derive(Debug, Default)]
pub struct UnconnectedNotificationGateway;

#[async_trait]
impl NotificationGateway for UnconnectedNotificationGateway {
    async fn product_admin_ids(&self) -> Result<Vec<i64>, GatewayError> {
        Err(GatewayError::NotConnected {
            service: "站内消息服务",
        })
    }

    async fn send_in_app(
        &self,
        _user_id: i64,
        _title: &str,
        _content: &str,
    ) -> Result<(), GatewayError> {
        Err(GatewayError::NotConnected {
            service: "站内消息服务",
        })
    }
}

/// 09 操作日志本地实现：仅写应用日志；持久化操作日志归 09 设置模块。
#[derive(Debug, Default)]
pub struct TracingOperationLogGateway;

#[async_trait]
impl OperationLogGateway for TracingOperationLogGateway {
    async fn record(&self, entry: OperationLogEntry) -> Result<(), GatewayError> {
        tracing::info!(
            operator_id = entry.operator_id,
            module = entry.module,
            action = %entry.action,
            target_type = entry.target_type,
            target_id = entry.target_id,
            target_no = ?entry.target_no,
            before = ?entry.before,
            after = ?entry.after,
            "operation_log"
        );
        Ok(())
    }
}

#[derive(Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}
