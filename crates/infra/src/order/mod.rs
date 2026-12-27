//! 03 订单模块基础设施：服务、08 库存契约适配、微信支付/10 营销/04 佣金适配与定时任务。

pub mod admin;
pub mod aftersale;
pub mod gateways;
pub mod model;
pub mod payment;
pub mod scheduler;
pub mod service;
pub mod wechat_pay;

use std::sync::Arc;

use shop_domain::product::{Clock, OperationLogGateway};
use sqlx::PgPool;

use crate::inventory::InventoryService;

pub use gateways::{
    commission_gateway_from_env, inventory_contract_gateway, marketing_adapter_is_internal,
    marketing_gateway_from_env, marketing_gateway_with_service, InventoryContractGateway,
    MockCommissionGateway, MockMarketingGateway, NoDistributorResolver, TracingOrderAlertGateway,
};
pub use payment::SideEffectCompensationResult;
pub use service::{OrderService, OrderServiceDeps};
pub use wechat_pay::{
    payment_gateway_from_env, payment_gateway_with_provider, MockWechatPayGateway,
    RealWechatPayGateway,
};

/// 显式装配：03 内部佣金、10 营销与分销员解析使用注入的真实实现（04/10 已实现后默认走进程内契约）。
pub fn order_service_with(
    pool: PgPool,
    operation_log: Arc<dyn OperationLogGateway>,
    clock: Arc<dyn Clock>,
    inventory_service: Arc<InventoryService>,
    commission: Arc<dyn shop_domain::order::CommissionGateway>,
    distributor: Arc<dyn shop_domain::order::DistributorResolver>,
    marketing: Arc<dyn shop_domain::order::MarketingGateway>,
) -> OrderService {
    OrderService::new(OrderServiceDeps {
        pool,
        operation_log,
        clock,
        inventory_service,
        marketing_internal: None,
        payment: payment_gateway_from_env(),
        marketing,
        commission,
        distributor,
        alert: Arc::new(TracingOrderAlertGateway),
    })
}

/// 运行时平台配置装配：支付适配走提供者（库 > env，热生效）。
#[allow(clippy::too_many_arguments)]
pub fn order_service_with_platform(
    pool: PgPool,
    operation_log: Arc<dyn OperationLogGateway>,
    clock: Arc<dyn Clock>,
    inventory_service: Arc<InventoryService>,
    commission: Arc<dyn shop_domain::order::CommissionGateway>,
    distributor: Arc<dyn shop_domain::order::DistributorResolver>,
    marketing: Arc<dyn shop_domain::order::MarketingGateway>,
    platform: crate::platform::PlatformConfigProvider,
) -> OrderService {
    OrderService::new(OrderServiceDeps {
        pool,
        operation_log,
        clock,
        inventory_service,
        marketing_internal: None,
        payment: payment_gateway_with_provider(platform),
        marketing,
        commission,
        distributor,
        alert: Arc::new(TracingOrderAlertGateway),
    })
}

/// 环境变量装配：08 走同库进程内真实 InventoryService；支付/10/04 走环境变量可配置适配层。
pub fn order_service_from_env(
    pool: PgPool,
    operation_log: Arc<dyn OperationLogGateway>,
    clock: Arc<dyn Clock>,
    inventory_service: Arc<InventoryService>,
) -> OrderService {
    let payment = payment_gateway_from_env();
    let marketing = marketing_gateway_from_env();
    let commission = commission_gateway_from_env();
    let distributor: Arc<dyn shop_domain::order::DistributorResolver> =
        Arc::new(NoDistributorResolver);
    let alert: Arc<dyn shop_domain::order::OrderAlertGateway> = Arc::new(TracingOrderAlertGateway);
    OrderService::new(OrderServiceDeps {
        pool,
        operation_log,
        clock,
        inventory_service,
        marketing_internal: None,
        payment,
        marketing,
        commission,
        distributor,
        alert,
    })
}
