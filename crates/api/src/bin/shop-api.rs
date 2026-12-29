use std::sync::Arc;
use std::time::Duration;

use shop_api::{build_router, AppState};
use shop_domain::asset::OssGateway;
use shop_domain::product::{Clock, InventoryGateway, OperationLogGateway};
use shop_infra::asset::{AssetService, SqlAssetGateway};
use shop_infra::db::{create_pool, DbConfig};
use shop_infra::inventory::{InventoryService, SqlInventoryGateway};
use shop_infra::oss::RealOssGateway;
use shop_infra::product::{ProductService, SystemClock, UnconnectedNotificationGateway};
use shop_infra::settings::SqlOperationLogGateway;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    // 启动期配置校验：APP_ENV 白名单 + 生产严格模式（mock 适配器/必需密钥/格式），
    // 失败时一次列全并立即退出，避免拼写错误静默启用 mock 或开发兜底密钥。
    let app_env = match shop_infra::config::validate_startup_from_env() {
        Ok(env) => env,
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(1);
        }
    };
    if !app_env.is_production() {
        shop_infra::config::warn_insecure_dev_defaults_from_env();
    }

    let database_url = std::env::var("DATABASE_URL")
        .map_err(|_| "缺少 DATABASE_URL（应用运行账号，仅 DML 权限）")?;
    let bind_addr = std::env::var("APP_BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:8080".to_string());
    let config = DbConfig::from_env();
    let pool = create_pool(&database_url, &config).await?;

    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let operation_log: Arc<dyn OperationLogGateway> =
        Arc::new(SqlOperationLogGateway::new(pool.clone()));
    let inventory_service = Arc::new(InventoryService::new(
        pool.clone(),
        operation_log.clone(),
        clock.clone(),
    ));
    // 01 的 InventoryGateway 默认走 08 真实实现（同库进程内调用），不再使用未联通桩。
    let inventory_gateway: Arc<dyn InventoryGateway> =
        Arc::new(SqlInventoryGateway::new(inventory_service.clone()));
    // 05 素材：默认注入真实 OSS 适配与 SqlAssetGateway；OSS 未配置时上传接口明确返回 503。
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
            pool,
            inventory_gateway,
            asset_gateway,
            Arc::new(UnconnectedNotificationGateway),
            operation_log.clone(),
            clock.clone(),
        )
        .with_realtime_inventory(inventory_service.clone())
        .with_realtime_assets(asset_service.clone()),
    );
    let state = AppState::new_with_services(
        service.clone(),
        inventory_service.clone(),
        asset_service.clone(),
    );
    // 平台参数：连库后加载并解密校验；生产环境补校验「env 或库内任一存在」，两者都缺则启动失败。
    // 解密失败直接报错退出，绝不回落 env 或返回空串。
    match shop_infra::platform::reload_and_collect_missing(&state.platform.provider()).await {
        Ok(missing) => {
            if let Err(err) =
                shop_infra::config::validate_post_db_production_fields(app_env, &missing)
            {
                eprintln!("{err}");
                std::process::exit(1);
            }
        }
        Err(err) => {
            eprintln!("平台参数加载失败（{}）：{}", err.code, err.message);
            std::process::exit(1);
        }
    }
    let order_service = state.order.clone();
    let distribution_service = state.distribution.clone();

    let scheduler_service = service.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(30));
        loop {
            interval.tick().await;
            if let Err(err) = scheduler_service
                .execute_due_schedules(chrono::Utc::now())
                .await
            {
                tracing::error!(error = %err, "schedule tick failed");
            }
        }
    });

    // 草稿保留 30 天：启动后定期清理超期草稿（访问时也会按单据清理）。
    let cleanup_inventory = inventory_service.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(3600));
        loop {
            interval.tick().await;
            if let Err(err) = cleanup_inventory.purge_expired_drafts().await {
                tracing::error!(error = %err, "inventory draft cleanup failed");
            }
        }
    });

    // 02 用户流水在线保留 2 年：启动后及每 6 小时归档超期积分/余额流水（不改账户余额与累计值）。
    let archive_users = state.users.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(6 * 3600));
        loop {
            interval.tick().await;
            if let Err(err) = archive_users
                .archive_expired_ledgers(chrono::Utc::now())
                .await
            {
                tracing::error!(error = %err, "user ledger archive failed");
            }
        }
    });

    // 03 订单定时任务：每 5 分钟扫描待支付超时取消、发货后 10 天自动确认收货、售后 48 小时提醒。
    let order_scheduler = order_service.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(300));
        loop {
            interval.tick().await;
            if let Err(err) = order_scheduler
                .run_scheduled_tasks(chrono::Utc::now())
                .await
            {
                tracing::error!(error = %err, "order scheduler tick failed");
            }
        }
    });

    // 03 支付成功副作用补偿：每 10 秒重试到期的 10 营销入账 / 04 佣金快照任务。
    let side_effect_worker = order_service.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(10));
        loop {
            interval.tick().await;
            match side_effect_worker
                .process_side_effect_compensations(chrono::Utc::now())
                .await
            {
                Ok(report) if report.failed > 0 => {
                    tracing::error!(
                        processed = report.processed,
                        succeeded = report.succeeded,
                        failed = report.failed,
                        "order side effect compensation tick had failures"
                    );
                }
                Ok(_) => {}
                Err(err) => {
                    tracing::error!(error = %err, "order side effect compensation tick failed");
                }
            }
        }
    });

    // 04 分销佣金 T+7 结算：每日 02:00（Asia/Shanghai）执行一次，重复执行不重复入账。
    tokio::spawn(async move {
        loop {
            let now = chrono::Utc::now();
            let next = shop_domain::distribution::next_shanghai_0200(now);
            let wait = (next - now)
                .to_std()
                .unwrap_or_else(|_| Duration::from_secs(60));
            tokio::time::sleep(wait).await;
            if let Err(err) = distribution_service
                .run_settlement(chrono::Utc::now())
                .await
            {
                tracing::error!(error = %err, "distribution settlement tick failed");
            }
        }
    });

    // 07 数据分析 T+1 跑批：每日 02:30（Asia/Shanghai）汇总前一日；启动时补偿最近应完成日期。
    let analytics_batch = state.analytics.clone();
    tokio::spawn(async move {
        if let Err(err) = analytics_batch.ensure_due_batch(chrono::Utc::now()).await {
            tracing::error!(error = %err, "analytics startup catch-up batch failed");
        }
        loop {
            let now = chrono::Utc::now();
            let next = shop_domain::analytics::next_shanghai_0230(now);
            let wait = (next - now)
                .to_std()
                .unwrap_or_else(|_| Duration::from_secs(60));
            tokio::time::sleep(wait).await;
            if let Err(err) = analytics_batch.ensure_due_batch(chrono::Utc::now()).await {
                tracing::error!(error = %err, "analytics daily batch tick failed");
            }
        }
    });

    // 12 用户标签：每日北京时间 03:00 全量重算所有启用自动标签（进程内调度，单标签事务与锁保证幂等）。
    let tag_schedule = state.tags.clone();
    tokio::spawn(async move {
        loop {
            let now = chrono::Utc::now();
            let next = shop_domain::tag::next_shanghai_0300(now);
            let wait = (next - now)
                .to_std()
                .unwrap_or_else(|_| Duration::from_secs(60));
            tokio::time::sleep(wait).await;
            match tag_schedule.run_daily_recalc().await {
                Ok(report) => {
                    tracing::info!(
                        tags_total = report.tags_total,
                        succeeded = report.succeeded,
                        failed = report.failed,
                        "tag daily full recalculation finished"
                    );
                }
                Err(err) => {
                    tracing::error!(error = %err, "tag daily full recalculation failed");
                }
            }
        }
    });

    // 07 导出任务异步 worker：每 500ms 处理排队任务、清理过期文件；每 6 小时归档 3 年外日汇总。
    let analytics_exports = state.analytics.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(500));
        loop {
            interval.tick().await;
            if let Err(err) = analytics_exports.process_pending_exports(20).await {
                tracing::error!(error = %err, "analytics export worker tick failed");
            }
            if let Err(err) = analytics_exports.expire_exports(chrono::Utc::now()).await {
                tracing::error!(error = %err, "analytics export expire tick failed");
            }
        }
    });
    let analytics_archive = state.analytics.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(6 * 3600));
        loop {
            interval.tick().await;
            if let Err(err) = analytics_archive
                .archive_expired_stats(chrono::Utc::now())
                .await
            {
                tracing::error!(error = %err, "analytics archive tick failed");
            }
        }
    });

    // G-07 等级重算中断恢复：启动即刻 + 每 30 秒非阻塞尝试接管未完成运行（worker advisory 锁保证全局仅一个执行）。
    let marketing_recalc_recovery = state.marketing.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(30));
        loop {
            interval.tick().await;
            if let Err(err) = marketing_recalc_recovery.drive_growth_level_recalc().await {
                tracing::warn!(error = %err, "growth level recalc recovery tick failed");
            }
        }
    });

    let listener = tokio::net::TcpListener::bind(&bind_addr).await?;
    tracing::info!(%bind_addr, "shop-api listening");
    axum::serve(
        listener,
        build_router(state).into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            signal.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}
