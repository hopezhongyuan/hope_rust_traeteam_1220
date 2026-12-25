//! 04 分销员模块基础设施：佣金规则、分销员与关系、佣金快照/流水/回冲/结算、提现与小程序接口。

pub mod commission;
pub mod gateway;
pub mod model;
#[allow(clippy::module_inception)]
pub mod service;
pub mod withdraw;

use std::sync::Arc;

use sqlx::PgPool;

use shop_domain::distribution::{DistributionAlertGateway, DistributionShareGateway};
use shop_domain::product::{Clock, OperationLogGateway};

use crate::user::UserService;

pub use gateway::{
    share_gateway_from_env, BalanceGateway, DistributionCommissionGateway,
    MockDistributionShareGateway, RealDistributionShareGateway, SqlDistributorResolver,
    TracingDistributionAlertGateway, UserBalanceGateway,
};
pub use service::DistributionService;

pub struct DistributionServiceDeps {
    pub pool: PgPool,
    pub operation_log: Arc<dyn OperationLogGateway>,
    pub clock: Arc<dyn Clock>,
    pub balance: Arc<dyn BalanceGateway>,
    pub share: Arc<dyn DistributionShareGateway>,
    pub alert: Arc<dyn DistributionAlertGateway>,
}

impl DistributionService {
    pub fn new(deps: DistributionServiceDeps) -> Self {
        Self {
            pool: deps.pool,
            operation_log: deps.operation_log,
            clock: deps.clock,
            balance: deps.balance,
            share: deps.share,
            alert: deps.alert,
        }
    }
}

/// 生产/默认装配：02 余额走同库同事务真实实现，微信分享参数走可配置适配层。
pub fn distribution_service_from_env(
    pool: PgPool,
    operation_log: Arc<dyn OperationLogGateway>,
    clock: Arc<dyn Clock>,
    users: Arc<UserService>,
) -> DistributionService {
    DistributionService::new(DistributionServiceDeps {
        pool,
        operation_log,
        clock,
        balance: Arc::new(UserBalanceGateway::new(users)),
        share: share_gateway_from_env(),
        alert: Arc::new(TracingDistributionAlertGateway),
    })
}
