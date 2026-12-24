use std::str::FromStr;
use std::time::Duration;

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::PgPool;

#[derive(Debug, Clone)]
pub struct DbConfig {
    pub max_connections: u32,
    pub acquire_timeout: Duration,
    pub connect_timeout: Duration,
}

impl Default for DbConfig {
    fn default() -> Self {
        Self {
            max_connections: 10,
            acquire_timeout: Duration::from_secs(5),
            connect_timeout: Duration::from_secs(5),
        }
    }
}

impl DbConfig {
    pub fn from_env() -> Self {
        let mut config = Self::default();
        if let Ok(value) = std::env::var("DATABASE_MAX_CONNECTIONS") {
            if let Ok(parsed) = value.parse::<u32>() {
                config.max_connections = parsed.max(1);
            }
        }
        if let Ok(value) = std::env::var("DATABASE_ACQUIRE_TIMEOUT_SECS") {
            if let Ok(parsed) = value.parse::<u64>() {
                config.acquire_timeout = Duration::from_secs(parsed.max(1));
            }
        }
        if let Ok(value) = std::env::var("DATABASE_CONNECT_TIMEOUT_SECS") {
            if let Ok(parsed) = value.parse::<u64>() {
                config.connect_timeout = Duration::from_secs(parsed.max(1));
            }
        }
        config
    }
}

pub async fn create_pool(database_url: &str, config: &DbConfig) -> Result<PgPool, sqlx::Error> {
    let options = PgConnectOptions::from_str(database_url)?;
    PgPoolOptions::new()
        .max_connections(config.max_connections)
        .acquire_timeout(config.acquire_timeout)
        .connect_with(options)
        .await
}

pub async fn run_migrations(
    migration_database_url: &str,
) -> Result<(), sqlx::migrate::MigrateError> {
    let options = PgConnectOptions::from_str(migration_database_url)
        .map_err(sqlx::migrate::MigrateError::Execute)?;
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .map_err(sqlx::migrate::MigrateError::Execute)?;
    sqlx::migrate!("../../migrations").run(&pool).await?;
    pool.close().await;
    Ok(())
}
