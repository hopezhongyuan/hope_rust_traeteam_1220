//! 运维支付补单命令行（只读微信查单 + 幂等改单，绝不手工改金额）。
//!
//! 用法：
//!   reconcile_payment HP202612280000002
//!   reconcile_payment --order-no HP202612280000002
//!
//! 环境依赖：DATABASE_URL（运行 DML 账号，或测试 schema URL）、微信支付库内/env 参数
//! （WECHAT_PAY_* 与平台参数库「库 > env」同源）、CONFIG_ENCRYPTION_KEY（解密库内平台参数）。
//! 退出码：
//!   0 = 已确认支付成功（本次改单成功 result=success，或幂等命中 result=idempotent_success）
//!   2 = 查单完成但微信侧未支付/未成功（result=not_paid / not_success / anomaly_refund 等），本地订单未误改
//!   1 = 执行失败（超时 PAYMENT_QUERY_TIMEOUT、金额不一致 PAYMENT_AMOUNT_MISMATCH、订单不存在、
//!       上游或配置错误等），本地订单状态保持原样
//! stdout 仅输出一行 JSON 结果，日志全部输出到 stderr（不打印密钥、PEM 与完整报文）。

use std::io::Write;

use serde_json::json;
use shop_api::AppState;
use shop_domain::asset::OssGateway;
use shop_domain::product::{Clock, InventoryGateway, OperationLogGateway};
use shop_infra::asset::{AssetService, SqlAssetGateway};
use shop_infra::db::{create_pool, DbConfig};
use shop_infra::inventory::{InventoryService, SqlInventoryGateway};
use shop_infra::oss::RealOssGateway;
use shop_infra::product::{ProductService, SystemClock, UnconnectedNotificationGateway};
use shop_infra::settings::SqlOperationLogGateway;
use std::sync::Arc;
use tracing_subscriber::EnvFilter;

fn print_stdout_json(value: &serde_json::Value) {
    let text = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string());
    println!("{text}");
    let _ = std::io::stdout().flush();
}

fn parse_order_no_args(args: &[String]) -> Result<Option<String>, String> {
    let mut order_no: Option<String> = None;
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        if arg == "-h" || arg == "--help" {
            return Ok(None);
        } else if arg == "--order-no" {
            index += 1;
            let value = args
                .get(index)
                .ok_or_else(|| "--order-no 缺少订单号参数值".to_string())?;
            if order_no.replace(value.trim().to_string()).is_some() {
                return Err("订单号参数重复".to_string());
            }
        } else if let Some(value) = arg.strip_prefix("--order-no=") {
            if order_no.replace(value.trim().to_string()).is_some() {
                return Err("订单号参数重复".to_string());
            }
        } else if arg.starts_with('-') {
            return Err(format!("未知参数：{arg}"));
        } else if order_no.replace(arg.trim().to_string()).is_some() {
            return Err("只能指定一个订单号".to_string());
        }
        index += 1;
    }
    let value = order_no.ok_or_else(|| "必须指定订单号（位置参数或 --order-no）".to_string())?;
    if value.is_empty()
        || value.len() > 64
        || !value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
    {
        return Err("订单号格式非法（仅允许字母、数字、中划线、下划线，长度 1–64）".to_string());
    }
    Ok(Some(value))
}

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();
    // 日志强制走 stderr，保证 stdout 严格只有一行 JSON。
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn")),
        )
        .init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let order_no = match parse_order_no_args(&args) {
        Ok(None) => {
            eprintln!(
                "用法: reconcile_payment <商户订单号>  或  reconcile_payment --order-no <商户订单号>\n\
                 只读调用微信查单接口核对并幂等改单，不手工修改金额。\n\
                 退出码: 0=已确认支付成功, 2=微信侧未支付/未成功, 1=执行异常或金额不一致"
            );
            std::process::exit(0);
        }
        Ok(Some(value)) => value,
        Err(message) => {
            print_stdout_json(&json!({
                "code": "INVALID_ARGUMENT",
                "result": "error",
                "message": message,
            }));
            std::process::exit(1);
        }
    };

    if shop_infra::config::is_production_from_env()
        && !shop_infra::config::mock_allowed_from_env()
        && std::env::var("WECHAT_PAY_ADAPTER")
            .map(|v| v.trim().eq_ignore_ascii_case("mock"))
            .unwrap_or(false)
    {
        print_stdout_json(&json!({
            "code": "MOCK_FORBIDDEN_IN_PRODUCTION",
            "result": "error",
            "order_no": order_no,
            "message": "生产环境禁止使用 mock 支付适配器补单",
        }));
        std::process::exit(1);
    }

    let database_url = match std::env::var("DATABASE_URL") {
        Ok(url) if !url.trim().is_empty() => url,
        _ => {
            print_stdout_json(&json!({
                "code": "MISSING_DATABASE_URL",
                "result": "error",
                "order_no": order_no,
                "message": "缺少 DATABASE_URL",
            }));
            std::process::exit(1);
        }
    };
    let pool = match create_pool(&database_url, &DbConfig::from_env()).await {
        Ok(pool) => pool,
        Err(err) => {
            eprintln!("连接数据库失败：{err}");
            print_stdout_json(&json!({
                "code": "DATABASE_CONNECT_FAILED",
                "result": "error",
                "order_no": order_no,
                "message": "数据库连接失败",
            }));
            std::process::exit(1);
        }
    };

    // 与 shop-api 完全一致的进程内装配，确保支付成功后的库存、营销、分销佣金副作用与线上一致。
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let operation_log: Arc<dyn OperationLogGateway> =
        Arc::new(SqlOperationLogGateway::new(pool.clone()));
    let inventory_service = Arc::new(InventoryService::new(
        pool.clone(),
        operation_log.clone(),
        clock.clone(),
    ));
    let inventory_gateway: Arc<dyn InventoryGateway> =
        Arc::new(SqlInventoryGateway::new(inventory_service.clone()));
    let oss: Arc<dyn OssGateway> = Arc::new(RealOssGateway::from_env());
    let asset_service = Arc::new(AssetService::new(
        pool.clone(),
        oss,
        operation_log.clone(),
        clock.clone(),
    ));
    let asset_gateway = Arc::new(SqlAssetGateway::new(asset_service.clone()));
    let service = Arc::new(
        ProductService::new(
            pool.clone(),
            inventory_gateway,
            asset_gateway,
            Arc::new(UnconnectedNotificationGateway),
            operation_log,
            clock,
        )
        .with_realtime_inventory(inventory_service.clone())
        .with_realtime_assets(asset_service.clone()),
    );
    let state = AppState::new_with_services(service, inventory_service, asset_service);
    if let Err(err) = state.platform.reload().await {
        tracing::error!(code = %err.code, "platform parameters reload failed for reconcile");
        print_stdout_json(&json!({
            "code": err.code,
            "result": "error",
            "order_no": order_no,
            "message": "平台参数加载/解密失败",
        }));
        pool.close().await;
        std::process::exit(1);
    }

    let result = state.order.reconcile_payment_by_order_no(&order_no).await;
    pool.close().await;
    match result {
        Ok(resp) => {
            let exit_code = if resp.paid { 0 } else { 2 };
            if let Ok(value) = serde_json::to_value(&resp) {
                print_stdout_json(&value);
            } else {
                print_stdout_json(&json!({
                    "code": "SERIALIZE_ERROR",
                    "result": "error",
                    "order_no": order_no,
                }));
                std::process::exit(1);
            }
            std::process::exit(exit_code);
        }
        Err(err) => {
            let safe_message: String = err
                .message
                .chars()
                .filter(|c| !c.is_control())
                .take(200)
                .collect();
            print_stdout_json(&json!({
                "code": err.code,
                "result": "error",
                "order_no": order_no,
                "message": safe_message,
            }));
            std::process::exit(1);
        }
    }
}
