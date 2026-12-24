use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::Value;

#[derive(Debug, Clone, thiserror::Error)]
pub enum GatewayError {
    /// 外部服务尚未联通。本地桩只能返回该错误，不能伪造成功结果。
    #[error("外部服务未联通: {service}")]
    NotConnected { service: &'static str },
    #[error("外部服务调用失败({code}): {message}")]
    Remote { code: String, message: String },
}

#[derive(Debug, Clone)]
pub struct InitialStockItem {
    pub product_id: i64,
    pub sku_id: i64,
    pub qty: i32,
    pub idempotency_key: String,
}

/// 08 库存服务契约适配层。01 只读可用库存，并通过 initial-stock 提交初始入库。
#[async_trait]
pub trait InventoryGateway: Send + Sync {
    fn is_connected(&self) -> bool {
        false
    }

    async fn initial_stock(&self, item: InitialStockItem) -> Result<(), GatewayError>;

    /// 返回 sku_id -> 08 可用库存（on_hand - locked）。
    async fn available_stock(&self, sku_ids: &[i64]) -> Result<HashMap<i64, i64>, GatewayError>;
}

#[derive(Debug, Clone)]
pub struct AssetInfo {
    pub asset_id: i64,
    pub url: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub size_bytes: Option<u64>,
    pub mime: Option<String>,
    pub deleted: bool,
}

#[derive(Debug, Clone)]
pub struct AssetReference {
    pub asset_id: i64,
    pub module: &'static str,
    pub target_type: &'static str,
    pub target_id: i64,
    pub target_no: Option<String>,
    pub field: String,
}

/// 05 素材服务契约适配层。01 只保存 asset_id 与素材服务返回的 URL。
#[async_trait]
pub trait AssetGateway: Send + Sync {
    fn is_connected(&self) -> bool {
        false
    }

    async fn resolve(&self, asset_ids: &[i64]) -> Result<HashMap<i64, AssetInfo>, GatewayError>;

    async fn register_reference(&self, reference: AssetReference) -> Result<(), GatewayError>;

    async fn unregister_reference(&self, reference: AssetReference) -> Result<(), GatewayError>;

    /// 原子同步某业务对象的引用集合；默认实现逐条回退以兼容测试替身。
    async fn sync_references(
        &self,
        module: &'static str,
        target_type: &'static str,
        target_id: i64,
        target_no: Option<String>,
        old_refs: &[(i64, String)],
        new_refs: &[(i64, String)],
    ) -> Result<(), GatewayError> {
        let old_set: HashSet<(i64, String)> = old_refs.iter().cloned().collect();
        let new_set: HashSet<(i64, String)> = new_refs.iter().cloned().collect();
        for (asset_id, field) in old_set.difference(&new_set) {
            self.unregister_reference(AssetReference {
                asset_id: *asset_id,
                module,
                target_type,
                target_id,
                target_no: target_no.clone(),
                field: field.clone(),
            })
            .await?;
        }
        for (asset_id, field) in new_set.difference(&old_set) {
            self.register_reference(AssetReference {
                asset_id: *asset_id,
                module,
                target_type,
                target_id,
                target_no: target_no.clone(),
                field: field.clone(),
            })
            .await?;
        }
        Ok(())
    }
}

#[async_trait]
pub trait NotificationGateway: Send + Sync {
    async fn product_admin_ids(&self) -> Result<Vec<i64>, GatewayError>;

    async fn send_in_app(
        &self,
        user_id: i64,
        title: &str,
        content: &str,
    ) -> Result<(), GatewayError>;
}

#[derive(Debug, Clone)]
pub struct OperationLogEntry {
    pub operator_id: i64,
    pub module: &'static str,
    pub action: String,
    pub target_type: &'static str,
    pub target_id: i64,
    pub target_no: Option<String>,
    pub before: Option<Value>,
    pub after: Option<Value>,
}

#[async_trait]
pub trait OperationLogGateway: Send + Sync {
    async fn record(&self, entry: OperationLogEntry) -> Result<(), GatewayError>;
}

pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}
