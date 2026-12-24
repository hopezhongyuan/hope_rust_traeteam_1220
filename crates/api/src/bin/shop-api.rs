use std::sync::Arc;
use std::time::Duration;

use shop_api::{build_router, AppState};
use shop_infra::db::{create_pool, DbConfig};
use shop_infra::product::{
    ProductService, SystemClock, TracingOperationLogGateway, UnconnectedAssetGateway,
    UnconnectedInventoryGateway, UnconnectedNotificationGateway,
};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let database_url = std::env::var("DATABASE_URL")
        .map_err(|_| "缺少 DATABASE_URL（应用运行账号，仅 DML 权限）")?;
    let bind_addr = std::env::var("APP_BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:8080".to_string());
    let config = DbConfig::from_env();
    let pool = create_pool(&database_url, &config).await?;

    let service = Arc::new(ProductService::new(
        pool,
        Arc::new(UnconnectedInventoryGateway),
        Arc::new(UnconnectedAssetGateway),
        Arc::new(UnconnectedNotificationGateway),
        Arc::new(TracingOperationLogGateway),
        Arc::new(SystemClock),
    ));
    let state = AppState::new(service.clone());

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

    let listener = tokio::net::TcpListener::bind(&bind_addr).await?;
    tracing::info!(%bind_addr, "shop-api listening");
    axum::serve(listener, build_router(state))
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
