//! 10 营销模块基础设施：会员等级与成长值、积分规则与兑换、优惠券、弹窗广告、社区审核，
//! 以及 03 订单内部契约（quote / paid / refund）与 06 装修优惠券启用态网关。

pub mod ads;
pub mod community;
pub mod contract;
pub mod coupon;
pub mod exchange;
pub mod gateway;
pub mod levels;
pub mod model;
pub mod recalc;
pub mod tag_grant;

use std::collections::HashMap;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgPool;

use shop_domain::marketing::*;
use shop_domain::product::{
    AppError, AssetGateway, AssetInfo, Clock, GatewayError, OperationLogEntry, OperationLogGateway,
};
use shop_domain::settings::RequestMeta;

use crate::asset::AssetService;
use crate::user::UserService;

pub use gateway::{MarketingContractGateway, MarketingCouponGateway};
pub use tag_grant::SqlCouponTagReferenceGateway;

pub struct MarketingServiceDeps {
    pub pool: PgPool,
    pub assets: Arc<dyn AssetGateway>,
    pub users: Arc<UserService>,
    pub operation_log: Arc<dyn OperationLogGateway>,
    pub clock: Arc<dyn Clock>,
}

pub struct MarketingService {
    pub(crate) pool: PgPool,
    pub(crate) assets: Arc<dyn AssetGateway>,
    pub(crate) realtime_assets: Option<Arc<AssetService>>,
    pub(crate) users: Arc<UserService>,
    pub(crate) operation_log: Arc<dyn OperationLogGateway>,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) recalc_batch_size: i32,
    pub(crate) coupon_tag_batch_size: i32,
}

impl MarketingService {
    pub fn new(deps: MarketingServiceDeps) -> Self {
        Self {
            pool: deps.pool,
            assets: deps.assets,
            realtime_assets: None,
            users: deps.users,
            operation_log: deps.operation_log,
            clock: deps.clock,
            recalc_batch_size: std::env::var("GROWTH_LEVEL_RECALC_BATCH_SIZE")
                .ok()
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(DEFAULT_GROWTH_RECALC_BATCH_SIZE)
                .clamp(1, 10_000),
            coupon_tag_batch_size: std::env::var("COUPON_TAG_GRANT_BATCH_SIZE")
                .ok()
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(DEFAULT_COUPON_TAG_BATCH_SIZE)
                .clamp(1, 5_000),
        }
    }

    /// 注入同库 05 素材服务：社区话题与弹窗广告的引用同步复用调用方事务连接，避免持连接再取连接。
    pub fn with_realtime_assets(mut self, service: Arc<AssetService>) -> Self {
        self.realtime_assets = Some(service);
        self
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    pub(crate) fn now(&self) -> DateTime<Utc> {
        self.clock.now()
    }

    pub(crate) fn db_error(err: sqlx::Error) -> AppError {
        tracing::error!(error = %err, "marketing database error");
        AppError::internal("数据库操作失败")
    }

    pub(crate) fn is_unique_violation(err: &sqlx::Error, constraint: &str) -> bool {
        let sqlx::Error::Database(db) = err else {
            return false;
        };
        db.code().as_deref() == Some("23505") && db.constraint() == Some(constraint)
    }

    pub(crate) fn map_asset_error(err: GatewayError) -> AppError {
        match err {
            GatewayError::NotConnected { .. } => AppError::service_unavailable(
                "ASSET_SERVICE_NOT_CONNECTED",
                "05 素材服务未联通，无法完成操作",
            ),
            GatewayError::Remote { code, message } => match code.as_str() {
                "ASSET_DELETED" => AppError::conflict("ASSET_DELETED", "素材已删除"),
                "ASSET_NOT_FOUND" => AppError::not_found("ASSET_NOT_FOUND", "素材不存在"),
                _ => {
                    tracing::warn!(code, message, "asset gateway error");
                    AppError::service_unavailable("ASSET_SERVICE_ERROR", "05 素材服务调用失败")
                }
            },
        }
    }

    /// 通过 05 素材网关解析并校验素材：不存在 404 `ASSET_NOT_FOUND`，已删除 409 `ASSET_DELETED`。
    pub(crate) async fn resolve_assets_required(
        &self,
        asset_ids: &[i64],
    ) -> Result<HashMap<i64, AssetInfo>, AppError> {
        if asset_ids.is_empty() {
            return Ok(HashMap::new());
        }
        if !self.assets.is_connected() {
            return Err(Self::map_asset_error(GatewayError::NotConnected {
                service: "05 素材服务",
            }));
        }
        let resolved = self
            .assets
            .resolve(asset_ids)
            .await
            .map_err(Self::map_asset_error)?;
        for asset_id in asset_ids {
            match resolved.get(asset_id) {
                None => {
                    return Err(AppError::not_found("ASSET_NOT_FOUND", "素材不存在"));
                }
                Some(info) if info.deleted => {
                    return Err(AppError::conflict("ASSET_DELETED", "素材已删除"));
                }
                Some(_) => {}
            }
        }
        Ok(resolved)
    }

    pub(crate) async fn record_operation_log(&self, entry: OperationLogEntry) {
        if let Err(err) = self.operation_log.record(entry).await {
            tracing::warn!(error = %err, "marketing operation log gateway failed");
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn record_admin_action(
        &self,
        actor: &AdminMarketingActor,
        action: &'static str,
        target_type: &'static str,
        target_id: i64,
        target_no: Option<String>,
        before: Option<Value>,
        after: Option<Value>,
    ) {
        self.record_operation_log(OperationLogEntry {
            operator_id: actor.operator_id,
            module: "marketing",
            action: action.to_string(),
            target_type,
            target_id,
            target_no,
            before,
            after,
        })
        .await;
    }

    pub(crate) async fn write_denied_log(
        &self,
        actor: &AdminMarketingActor,
        action: &str,
        target_type: &str,
        object_id: Option<String>,
        object_label: Option<String>,
        meta: &RequestMeta,
    ) {
        let ip = meta
            .ip
            .clone()
            .filter(|value| value.parse::<std::net::IpAddr>().is_ok());
        let result = sqlx::query(
            "INSERT INTO operation_log \
             (actor_id, actor_name, actor_role, module, action, object_type, object_id, object_label, \
              before_json, after_json, result, error_code, request_id, ip, user_agent, created_at) \
             VALUES ($1, $2, $3, 'marketing', $4, $5, $6, $7, NULL, NULL, 0, 'FORBIDDEN', $8, $9::inet, $10, $11)",
        )
        .bind(actor.operator_id)
        .bind(truncate_chars(&actor.operator_name, 32))
        .bind(truncate_chars(&actor.role_name, 20))
        .bind(truncate_chars(action, 40))
        .bind(target_type)
        .bind(object_id.map(|value| truncate_chars(&value, 64)))
        .bind(object_label.map(|value| truncate_chars(&value, 80)))
        .bind(truncate_chars(&meta.request_id, 40))
        .bind(ip)
        .bind(meta.user_agent.as_ref().map(|value| truncate_chars(value, 255)))
        .bind(self.now())
        .execute(&self.pool)
        .await;
        if let Err(err) = result {
            tracing::error!(error = %err, "write marketing denied operation log failed");
        }
    }

    /// 服务端逐接口鉴权：缺少权限码时写失败操作日志（result=0 / FORBIDDEN）并返回 403。
    pub(crate) async fn require_permission(
        &self,
        actor: &AdminMarketingActor,
        permission: &str,
        action: &'static str,
        target_type: &'static str,
        meta: &RequestMeta,
    ) -> Result<(), AppError> {
        if actor.has(permission) {
            return Ok(());
        }
        self.write_denied_log(actor, action, target_type, None, None, meta)
            .await;
        Err(AppError::forbidden())
    }

    /// 券模板只读鉴权（B-lite）：marketing:read 或 decoration:edit 任一即可；拒绝写失败日志并返回 403。
    pub(crate) async fn require_coupon_read(
        &self,
        actor: &AdminMarketingActor,
        action: &'static str,
        meta: &RequestMeta,
    ) -> Result<(), AppError> {
        if can_read_coupon_templates(actor) {
            return Ok(());
        }
        self.write_denied_log(actor, action, "coupon_template", None, None, meta)
            .await;
        Err(AppError::forbidden())
    }
}

pub(crate) fn truncate_chars(value: &str, max: usize) -> String {
    value.chars().take(max).collect()
}

pub(crate) fn json_list<T: serde::Serialize>(items: &[T]) -> Value {
    serde_json::to_value(items).unwrap_or_else(|_| Value::Array(Vec::new()))
}
