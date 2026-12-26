use std::str::FromStr;
use std::time::Duration;

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::PgPool;

/// 连接池默认与硬上限：避免通过无限制放大连接池掩盖连接泄漏/重入问题。
pub const DEFAULT_MAX_CONNECTIONS: u32 = 10;
pub const MAX_CONNECTIONS_CAP: u32 = 64;
pub const DEFAULT_ACQUIRE_TIMEOUT_SECS: u64 = 3;
pub const MAX_ACQUIRE_TIMEOUT_SECS: u64 = 30;
pub const DEFAULT_CONNECT_TIMEOUT_SECS: u64 = 5;
pub const MAX_CONNECT_TIMEOUT_SECS: u64 = 30;

#[derive(Debug, Clone)]
pub struct DbConfig {
    pub max_connections: u32,
    pub acquire_timeout: Duration,
    pub connect_timeout: Duration,
}

impl Default for DbConfig {
    fn default() -> Self {
        Self {
            max_connections: DEFAULT_MAX_CONNECTIONS,
            acquire_timeout: Duration::from_secs(DEFAULT_ACQUIRE_TIMEOUT_SECS),
            connect_timeout: Duration::from_secs(DEFAULT_CONNECT_TIMEOUT_SECS),
        }
    }
}

impl DbConfig {
    pub fn from_env() -> Self {
        let mut config = Self::default();
        if let Ok(value) = std::env::var("DATABASE_MAX_CONNECTIONS") {
            if let Ok(parsed) = value.trim().parse::<u32>() {
                let clamped = parsed.clamp(1, MAX_CONNECTIONS_CAP);
                if clamped != parsed {
                    tracing::warn!(
                        requested = parsed,
                        applied = clamped,
                        cap = MAX_CONNECTIONS_CAP,
                        "DATABASE_MAX_CONNECTIONS clamped to configured cap"
                    );
                }
                config.max_connections = clamped;
            }
        }
        if let Ok(value) = std::env::var("DATABASE_ACQUIRE_TIMEOUT_SECS") {
            if let Ok(parsed) = value.trim().parse::<u64>() {
                config.acquire_timeout =
                    Duration::from_secs(parsed.clamp(1, MAX_ACQUIRE_TIMEOUT_SECS));
            }
        }
        if let Ok(value) = std::env::var("DATABASE_CONNECT_TIMEOUT_SECS") {
            if let Ok(parsed) = value.trim().parse::<u64>() {
                config.connect_timeout =
                    Duration::from_secs(parsed.clamp(1, MAX_CONNECT_TIMEOUT_SECS));
            }
        }
        config
    }
}

pub async fn create_pool(database_url: &str, config: &DbConfig) -> Result<PgPool, sqlx::Error> {
    let options = PgConnectOptions::from_str(database_url)?;
    let connecting = PgPoolOptions::new()
        .max_connections(config.max_connections.clamp(1, MAX_CONNECTIONS_CAP))
        .acquire_timeout(config.acquire_timeout)
        .test_before_acquire(true)
        .connect_with(options);
    match tokio::time::timeout(config.connect_timeout, connecting).await {
        Ok(result) => result,
        Err(_) => Err(sqlx::Error::PoolTimedOut),
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_pool_bounds_are_reasonable() {
        let config = DbConfig::default();
        assert_eq!(config.max_connections, DEFAULT_MAX_CONNECTIONS);
        assert_eq!(
            config.acquire_timeout,
            Duration::from_secs(DEFAULT_ACQUIRE_TIMEOUT_SECS)
        );
        assert!(config.max_connections <= MAX_CONNECTIONS_CAP);
        assert!(config.acquire_timeout <= Duration::from_secs(MAX_ACQUIRE_TIMEOUT_SECS));
    }
}
