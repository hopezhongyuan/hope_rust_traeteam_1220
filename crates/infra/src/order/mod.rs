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
    commission_gateway_from_env, inventory_contract_gateway, marketing_gateway_from_env,
    InventoryContractGateway, MockCommissionGateway, MockMarketingGateway, NoDistributorResolver,
    TracingOrderAlertGateway,
};
pub use service::{OrderService, OrderServiceDeps};
pub use wechat_pay::{payment_gateway_from_env, MockWechatPayGateway, RealWechatPayGateway};

/// 生产/默认装配：08 走同库进程内真实 InventoryService；支付/10/04 走环境变量可配置适配层。
pub fn order_service_from_env(
    pool: PgPool,
    operation_log: Arc<dyn OperationLogGateway>,
    clock: Arc<dyn Clock>,
    inventory_service: Arc<InventoryService>,
) -> OrderService {
    let inventory = inventory_contract_gateway(inventory_service);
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
        inventory,
        payment,
        marketing,
        commission,
        distributor,
        alert,
    })
}
