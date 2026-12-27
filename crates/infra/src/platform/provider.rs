//! 运行时平台配置提供者：内存快照 + 库优先、env 兜底。
//!
//! - 库内存在该字段时只解密库内密文，解密失败直接返回 `PLATFORM_SECRET_DECRYPT_FAILED`，绝不回落 env；
//! - 库内不存在时读取启动时捕获的 env 快照，返回来源 `env`；两者都无返回 `missing`；
//! - 保存/删除成功后由服务层原子替换 `rows` 快照，实现无需重启的热生效。

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, RwLock};

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{FromRow, PgExecutor, PgPool};

use shop_domain::platform::{
    field_spec, ConfigSource, PlatformFieldSpec, PlatformSelfCheckReport, PLATFORM_FIELDS,
};
use shop_domain::product::AppError;

use super::crypto::decrypt_config_value;

#[derive(Debug, Clone, FromRow)]
pub struct PlatformConfigRow {
    pub field: String,
    pub group_code: String,
    pub cipher_text: String,
    pub metadata: Value,
    pub version: i32,
    pub updated_by: Option<i64>,
    pub updated_by_name: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

const ROW_SELECT: &str = "SELECT field, group_code, cipher_text, metadata, version, \
    updated_by, updated_by_name, created_at, updated_at FROM platform_config";

pub async fn fetch_all_rows(
    pool: &PgPool,
) -> Result<HashMap<String, PlatformConfigRow>, sqlx::Error> {
    let rows: Vec<PlatformConfigRow> = sqlx::query_as(&format!("{ROW_SELECT} ORDER BY field"))
        .fetch_all(pool)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| (row.field.clone(), row))
        .collect())
}

pub async fn fetch_all_rows_with<'e, E: PgExecutor<'e>>(
    executor: E,
) -> Result<HashMap<String, PlatformConfigRow>, sqlx::Error> {
    let rows: Vec<PlatformConfigRow> = sqlx::query_as(&format!("{ROW_SELECT} ORDER BY field"))
        .fetch_all(executor)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| (row.field.clone(), row))
        .collect())
}

#[derive(Clone)]
pub struct PlatformConfigProvider {
    inner: Arc<ProviderInner>,
}

struct ProviderInner {
    pool: PgPool,
    key: [u8; 32],
    /// 以字段 key 索引的启动期 env 快照（仅非空值）。
    env_values: BTreeMap<&'static str, String>,
    rows: RwLock<HashMap<String, PlatformConfigRow>>,
    last_self_check: RwLock<Option<PlatformSelfCheckReport>>,
}

impl PlatformConfigProvider {
    pub fn new(pool: PgPool, key: [u8; 32]) -> Self {
        let mut env_values = BTreeMap::new();
        for spec in PLATFORM_FIELDS {
            if let Some(value) = std::env::var(spec.env_name)
                .ok()
                .map(|raw| raw.trim().to_string())
                .filter(|raw| !raw.is_empty())
            {
                env_values.insert(spec.key, value);
            }
        }
        Self::build(pool, key, env_values)
    }

    /// 测试/显式装配：env 快照以「环境变量名 -> 值」传入（如 WECHAT_APP_ID）。
    pub fn new_with_env(pool: PgPool, key: [u8; 32], env_vars: HashMap<String, String>) -> Self {
        let mut env_values = BTreeMap::new();
        for spec in PLATFORM_FIELDS {
            if let Some(value) = env_vars
                .get(spec.env_name)
                .map(|raw| raw.trim().to_string())
                .filter(|raw| !raw.is_empty())
            {
                env_values.insert(spec.key, value);
            }
        }
        Self::build(pool, key, env_values)
    }

    fn build(pool: PgPool, key: [u8; 32], env_values: BTreeMap<&'static str, String>) -> Self {
        Self {
            inner: Arc::new(ProviderInner {
                pool,
                key,
                env_values,
                rows: RwLock::new(HashMap::new()),
                last_self_check: RwLock::new(None),
            }),
        }
    }

    pub fn pool(&self) -> &PgPool {
        &self.inner.pool
    }

    pub fn key(&self) -> &[u8; 32] {
        &self.inner.key
    }

    pub fn field_spec(&self, field: &str) -> Option<&'static PlatformFieldSpec> {
        field_spec(field)
    }

    /// 解析字段当前生效值与来源：库 > env > missing。
    /// 库内密文解密失败直接返回 `PLATFORM_SECRET_DECRYPT_FAILED`，绝不回落 env。
    pub fn resolve(&self, field: &str) -> Result<(Option<String>, ConfigSource), AppError> {
        let cached = {
            let rows = self
                .inner
                .rows
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            rows.get(field).cloned()
        };
        if let Some(row) = cached {
            let plain = decrypt_config_value(&row.cipher_text, &self.inner.key)?;
            return Ok((Some(plain), ConfigSource::Db));
        }
        if let Some(value) = self.inner.env_values.get(field) {
            return Ok((Some(value.clone()), ConfigSource::Env));
        }
        Ok((None, ConfigSource::Missing))
    }

    pub fn resolve_value(&self, field: &str) -> Result<Option<String>, AppError> {
        Ok(self.resolve(field)?.0)
    }

    /// 仅按来源判定（不解密），用于审计记录来源变化；真正的值读取仍走 `resolve`。
    pub fn source(&self, field: &str) -> ConfigSource {
        let has_row = self
            .inner
            .rows
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .contains_key(field);
        if has_row {
            ConfigSource::Db
        } else if self.inner.env_values.contains_key(field) {
            ConfigSource::Env
        } else {
            ConfigSource::Missing
        }
    }

    /// 删除库内值后的预期来源：仅看 env 快照。
    pub fn env_source(&self, field: &str) -> ConfigSource {
        if self.inner.env_values.contains_key(field) {
            ConfigSource::Env
        } else {
            ConfigSource::Missing
        }
    }

    pub fn rows_snapshot(&self) -> HashMap<String, PlatformConfigRow> {
        self.inner
            .rows
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn row_snapshot(&self, field: &str) -> Option<PlatformConfigRow> {
        self.inner
            .rows
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(field)
            .cloned()
    }

    /// 从数据库重新加载全部行并解密校验。
    /// - 数据库访问失败：保留旧快照并返回错误；
    /// - 存在解密失败行：仍安装行快照，但返回 `PLATFORM_SECRET_DECRYPT_FAILED`，使后续读取直接报错而不回落 env。
    pub async fn reload(&self) -> Result<(), AppError> {
        let rows = fetch_all_rows(&self.inner.pool).await.map_err(db_error)?;
        let verify_result = verify_rows_decryptable(&rows, &self.inner.key);
        self.install_rows(rows);
        verify_result
    }

    /// 原子替换快照（写锁一次完成）；调用前应确保所有行已通过解密校验。
    pub fn install_rows(&self, rows: HashMap<String, PlatformConfigRow>) {
        let mut guard = self
            .inner
            .rows
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = rows;
    }

    pub fn last_self_check(&self) -> Option<PlatformSelfCheckReport> {
        self.inner
            .last_self_check
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn set_last_self_check(&self, report: PlatformSelfCheckReport) {
        let mut guard = self
            .inner
            .last_self_check
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = Some(report);
    }
}

pub fn verify_rows_decryptable(
    rows: &HashMap<String, PlatformConfigRow>,
    key: &[u8; 32],
) -> Result<(), AppError> {
    for row in rows.values() {
        decrypt_config_value(&row.cipher_text, key)?;
    }
    Ok(())
}

pub fn db_error(err: sqlx::Error) -> AppError {
    tracing::error!(error = %err, "platform config database error");
    AppError::internal("平台参数数据库操作失败")
}
