use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use shop_domain::product::{AssetGateway, AssetInfo, AssetReference, GatewayError};

use super::service::AssetService;

/// 01 商品 / 分类调用 05 素材模块的真实实现（同库进程内调用，取代未联通桩作为默认路径）。
pub struct SqlAssetGateway {
    service: Arc<AssetService>,
}

impl SqlAssetGateway {
    pub fn new(service: Arc<AssetService>) -> Self {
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
impl AssetGateway for SqlAssetGateway {
    fn is_connected(&self) -> bool {
        true
    }

    async fn resolve(&self, asset_ids: &[i64]) -> Result<HashMap<i64, AssetInfo>, GatewayError> {
        self.service
            .resolve_assets(asset_ids)
            .await
            .map_err(to_gateway_error)
    }

    async fn register_reference(&self, reference: AssetReference) -> Result<(), GatewayError> {
        self.service
            .register_reference(shop_domain::asset::ReferenceRegisterRequest {
                asset_id: reference.asset_id,
                module: reference.module.to_string(),
                target_type: reference.target_type.to_string(),
                target_id: reference.target_id,
                target_no: reference.target_no,
                field: reference.field,
            })
            .await
            .map(|_| ())
            .map_err(to_gateway_error)
    }

    async fn unregister_reference(&self, reference: AssetReference) -> Result<(), GatewayError> {
        self.service
            .unregister_reference(shop_domain::asset::ReferenceDeleteRequest {
                asset_id: Some(reference.asset_id),
                module: reference.module.to_string(),
                target_type: reference.target_type.to_string(),
                target_id: reference.target_id,
                field: reference.field,
            })
            .await
            .map(|_| ())
            .map_err(to_gateway_error)
    }

    async fn sync_references(
        &self,
        module: &'static str,
        target_type: &'static str,
        target_id: i64,
        target_no: Option<String>,
        old_refs: &[(i64, String)],
        new_refs: &[(i64, String)],
    ) -> Result<(), GatewayError> {
        self.service
            .sync_references(
                module,
                target_type,
                target_id,
                target_no,
                old_refs,
                new_refs,
            )
            .await
            .map_err(to_gateway_error)
    }
}
