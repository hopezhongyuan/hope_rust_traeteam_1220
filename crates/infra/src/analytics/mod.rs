//! 07 数据分析服务：只读聚合、T+1 跑批、导出任务与数据范围。
//!
//! 模块只写 07 自有表（stat_*/export_task/export_file/analytics_role_scope/stat_reconciliation），
//! 不写任何业务表；业务表只做索引补充与只读聚合。

mod dimensions;
mod etl;
mod export;
mod model;
mod queries;
mod singleflight;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration as StdDuration;

use chrono::{DateTime, Utc};
use sqlx::PgPool;

use shop_domain::analytics::*;
use shop_domain::product::{AppError, Clock, ErrorKind, OperationLogEntry, OperationLogGateway};
use shop_domain::settings::RequestMeta;

use crate::cache::analytics_cache_from_env;

use singleflight::{SingleFlight, WAIT_MARGIN_MS};

pub use model::BatchRow;

#[derive(Debug, Clone, Default)]
pub struct TracingAnalyticsAlert;

impl AnalyticsAlertGateway for TracingAnalyticsAlert {
    fn batch_failed(&self, stat_date: chrono::NaiveDate, attempts: u32, error: &str) {
        tracing::error!(%stat_date, attempts, error, "analytics daily batch failed after retries");
    }

    fn reconciliation_alert(
        &self,
        stat_date: chrono::NaiveDate,
        max_diff_bps: i64,
        detail: &serde_json::Value,
    ) {
        tracing::warn!(%stat_date, max_diff_bps, detail = %detail, "analytics reconciliation diff threshold exceeded");
    }
}

pub struct AnalyticsServiceDeps {
    pub pool: PgPool,
    pub operation_log: Arc<dyn OperationLogGateway>,
    pub clock: Arc<dyn Clock>,
    pub cache: Arc<dyn AnalyticsCache>,
    pub alert: Arc<dyn AnalyticsAlertGateway>,
    pub cal_version: String,
    pub query_timeout_ms: u64,
    pub export_signing_secret: String,
}

impl AnalyticsServiceDeps {
    pub fn from_env(
        pool: PgPool,
        operation_log: Arc<dyn OperationLogGateway>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let cal_version = std::env::var("ANALYTICS_CAL_VERSION")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| CAL_VERSION.to_string());
        let query_timeout_ms = std::env::var("ANALYTICS_QUERY_TIMEOUT_MS")
            .ok()
            .and_then(|value| value.trim().parse::<u64>().ok())
            .filter(|value| *value > 0)
            .unwrap_or(QUERY_TIMEOUT_MS);
        let explicit_signing_secret = std::env::var("ANALYTICS_EXPORT_SIGNING_SECRET")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let export_signing_secret = match explicit_signing_secret {
            Some(value) => value,
            None if crate::config::is_production_from_env() => {
                panic!(
                    "生产环境必须显式配置 ANALYTICS_EXPORT_SIGNING_SECRET，禁止回退 SERVICE_API_TOKEN 或代码内 dev 常量"
                )
            }
            None => std::env::var("SERVICE_API_TOKEN")
                .ok()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "dev-analytics-export-signing-secret".to_string()),
        };
        Self {
            pool,
            operation_log,
            clock,
            cache: analytics_cache_from_env(),
            alert: Arc::new(TracingAnalyticsAlert),
            cal_version,
            query_timeout_ms,
            export_signing_secret,
        }
    }
}

pub struct AnalyticsService {
    pub(crate) pool: PgPool,
    pub(crate) operation_log: Arc<dyn OperationLogGateway>,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) cache: Arc<dyn AnalyticsCache>,
    pub(crate) alert: Arc<dyn AnalyticsAlertGateway>,
    pub(crate) cal_version: String,
    pub(crate) query_timeout_ms: u64,
    pub(crate) export_signing_secret: String,
    /// 2-4：进程内同键在途请求登记（单实例合并，不跨实例、不落缓存）。
    pub(crate) flights: SingleFlight,
    /// 2-4：回源计数钩子（`compute_*_inner` 实际调用次数）。
    pub(crate) compute_probe: Arc<AtomicU64>,
}

impl AnalyticsService {
    pub fn new(deps: AnalyticsServiceDeps) -> Self {
        Self {
            pool: deps.pool,
            operation_log: deps.operation_log,
            clock: deps.clock,
            cache: deps.cache,
            alert: deps.alert,
            cal_version: deps.cal_version,
            query_timeout_ms: deps.query_timeout_ms,
            export_signing_secret: deps.export_signing_secret,
            flights: SingleFlight::default(),
            compute_probe: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn now(&self) -> DateTime<Utc> {
        self.clock.now()
    }

    /// 2-4：注入回源计数钩子（测试用）；生产默认使用实例内计数器。
    pub fn with_compute_probe(mut self, probe: Arc<AtomicU64>) -> Self {
        self.compute_probe = probe;
        self
    }

    /// 2-4：回源计数口径 = `compute_*_inner` 实际调用次数（不含授权 / scope / freshness 等每请求既有查询）。
    pub fn compute_calls(&self) -> u64 {
        self.compute_probe.load(Ordering::SeqCst)
    }

    /// 2-4：当前在途登记条数（测试断言无泄漏用）。
    pub fn in_flight_len(&self) -> usize {
        self.flights.len()
    }

    pub(crate) fn probe_compute(&self) {
        self.compute_probe.fetch_add(1, Ordering::SeqCst);
    }

    /// 2-4：等待方在途等待上限 = 查询超时 + 200ms；超时后等待方自行回源，不返回空数据或旧值。
    pub(crate) fn wait_timeout(&self) -> StdDuration {
        StdDuration::from_millis(self.query_timeout_ms.saturating_add(WAIT_MARGIN_MS))
    }

    pub(crate) fn db_error(err: sqlx::Error) -> AppError {
        tracing::error!(error = %err, "analytics database error");
        AppError::internal("数据分析查询失败")
    }

    pub(crate) fn db_error_with(err: sqlx::Error, context: &str) -> String {
        tracing::error!(error = %err, context, "analytics database error");
        format!("{context}: {err}")
    }

    // ---------------- 缓存（只做读加速，不改口径） ----------------

    pub(crate) async fn cache_get<T: serde::de::DeserializeOwned>(&self, key: &str) -> Option<T> {
        match self.cache.get(key).await {
            Ok(Some(raw)) => serde_json::from_str::<T>(&raw).ok(),
            Ok(None) => None,
            Err(err) => {
                tracing::warn!(error = %err, "analytics cache get degraded to db");
                None
            }
        }
    }

    pub(crate) async fn cache_set<T: serde::Serialize>(&self, key: &str, value: &T) {
        if let Ok(raw) = serde_json::to_string(value) {
            if let Err(err) = self.cache.set(key, &raw, CACHE_TTL_SECONDS).await {
                tracing::warn!(error = %err, "analytics cache set failed");
            }
        }
    }

    // ---------------- 权限与数据范围 ----------------

    pub(crate) async fn write_denied_log(
        &self,
        actor: &AdminAnalyticsActor,
        action: &str,
        error_code: &str,
        meta: &RequestMeta,
        detail: Option<serde_json::Value>,
    ) {
        let ip = meta
            .ip
            .clone()
            .filter(|value| value.parse::<std::net::IpAddr>().is_ok());
        let result = sqlx::query(
            "INSERT INTO operation_log \
             (actor_id, actor_name, actor_role, module, action, object_type, object_id, object_label, \
              before_json, after_json, result, error_code, request_id, ip, user_agent, created_at) \
             VALUES ($1, $2, $3, 'analytics', $4, 'analytics', NULL, NULL, NULL, $5, 0, $6, $7, $8::inet, $9, $10)",
        )
        .bind(actor.operator_id)
        .bind(truncate_chars(&actor.operator_name, 32))
        .bind(truncate_chars(&actor.role_name, 20))
        .bind(truncate_chars(action, 40))
        .bind(detail)
        .bind(truncate_chars(error_code, 40))
        .bind(truncate_chars(&meta.request_id, 40))
        .bind(ip)
        .bind(meta.user_agent.as_ref().map(|value| truncate_chars(value, 255)))
        .bind(self.now())
        .execute(&self.pool)
        .await;
        if let Err(err) = result {
            tracing::error!(error = %err, "write analytics denied operation log failed");
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn write_success_log(
        &self,
        actor: &AdminAnalyticsActor,
        action: &str,
        target_type: &'static str,
        target_id: i64,
        target_no: Option<String>,
        before: Option<serde_json::Value>,
        after: Option<serde_json::Value>,
    ) {
        let entry = OperationLogEntry {
            operator_id: actor.operator_id,
            module: "analytics",
            action: action.to_string(),
            target_type,
            target_id,
            target_no,
            before,
            after,
        };
        if let Err(err) = self.operation_log.record(entry).await {
            tracing::error!(error = %err, "write analytics operation log failed");
        }
    }

    pub(crate) async fn require_read(
        &self,
        actor: &AdminAnalyticsActor,
        meta: &RequestMeta,
        action: &str,
    ) -> Result<(), AppError> {
        if actor.has_read() {
            Ok(())
        } else {
            self.write_denied_log(actor, action, "FORBIDDEN", meta, None)
                .await;
            Err(AppError::forbidden())
        }
    }

    pub(crate) async fn require_export(
        &self,
        actor: &AdminAnalyticsActor,
        meta: &RequestMeta,
        action: &str,
    ) -> Result<(), AppError> {
        if actor.has_export() {
            Ok(())
        } else {
            self.write_denied_log(actor, action, "FORBIDDEN", meta, None)
                .await;
            Err(AppError::forbidden())
        }
    }

    /// 读取角色固定数据范围；未配置时默认全部。超管始终为全部。
    pub(crate) async fn effective_scope(
        &self,
        actor: &AdminAnalyticsActor,
    ) -> Result<ScopeFilter, AppError> {
        if actor.is_super {
            return Ok(ScopeFilter::all());
        }
        let row: Option<(String, serde_json::Value)> = sqlx::query_as(
            "SELECT data_scope, category_ids FROM analytics_role_scope WHERE role_id = $1",
        )
        .bind(actor.role_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let Some((data_scope, category_ids)) = row else {
            return Ok(ScopeFilter::all());
        };
        match DataScopeKind::parse(&data_scope) {
            Some(DataScopeKind::All) | None => Ok(ScopeFilter::all()),
            Some(DataScopeKind::Category) => {
                let ids = serde_json::from_value::<Vec<i64>>(category_ids).unwrap_or_default();
                Ok(ScopeFilter::categories(ids))
            }
            Some(DataScopeKind::SelfOnly) => Ok(ScopeFilter::self_only(actor.operator_id)),
        }
    }

    /// 校验请求携带的 scope 是否等于角色固定范围；越权返回 403 且写失败日志。
    pub(crate) async fn authorize_scope(
        &self,
        actor: &AdminAnalyticsActor,
        requested: Option<&str>,
        meta: &RequestMeta,
        action: &str,
    ) -> Result<ScopeFilter, AppError> {
        let effective = self.effective_scope(actor).await?;
        let Some(raw) = requested.map(str::trim).filter(|value| !value.is_empty()) else {
            return Ok(effective);
        };
        let Some(kind) = DataScopeKind::parse(raw) else {
            return Err(AppError::bad_request(
                "SCOPE_INVALID",
                "数据范围取值仅支持 all / category / self",
            )
            .with_field("scope"));
        };
        if kind != effective.kind {
            self.write_denied_log(
                actor,
                action,
                "FORBIDDEN",
                meta,
                Some(serde_json::json!({
                    "reason": "scope_denied",
                    "requested_scope": kind.as_str(),
                    "allowed_scope": effective.kind.as_str(),
                })),
            )
            .await;
            return Err(AppError::new(
                ErrorKind::Forbidden,
                "FORBIDDEN",
                "数据范围越权：当前角色仅允许查看授权范围",
            )
            .with_details(serde_json::json!({
                "requested_scope": kind.as_str(),
                "allowed_scope": effective.kind.as_str(),
            })));
        }
        Ok(effective)
    }

    pub(crate) fn scope_response_fields(scope: &ScopeFilter) -> (String, String, bool, Vec<i64>) {
        (
            scope.kind.as_str().to_string(),
            scope.label().to_string(),
            scope.is_locked(),
            scope.category_ids.clone(),
        )
    }
}

pub(crate) fn truncate_chars(value: &str, max: usize) -> String {
    value.chars().take(max).collect()
}

pub(crate) fn parse_page(page: Option<u32>, page_size: Option<u32>) -> (u32, u32) {
    let page = page.unwrap_or(1).max(1);
    let page_size = page_size
        .unwrap_or(DEFAULT_PAGE_SIZE)
        .clamp(1, MAX_PAGE_SIZE);
    (page, page_size)
}

/// 2-4：合并键 = 现有 cache key 原文 + actor 维度（`role_id` / `operator_id` / `is_super`）。
///
/// - 复用现有 cache key 可保证接口 + 全部归一化参数 + effective scope 一个不漏；
/// - 追加 actor 后比 cache key 更严格：不同角色即使 effective scope 相同也不共享在途结果；
/// - cache key 与 TTL 保持现状；纯历史区间（无 cache key）返回 `None`，不合并。
pub(crate) fn merge_key_for(
    cache_key: Option<&str>,
    actor: &AdminAnalyticsActor,
) -> Option<String> {
    cache_key.map(|key| {
        format!(
            "{key}|actor:{}:{}:{}",
            actor.role_id, actor.operator_id, actor.is_super
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(role_id: i64, operator_id: i64, is_super: bool) -> AdminAnalyticsActor {
        AdminAnalyticsActor {
            operator_id,
            operator_name: "op".to_string(),
            role_id,
            role_name: "role".to_string(),
            is_super,
            can_read: true,
            can_export: false,
            can_role_write: false,
        }
    }

    #[test]
    fn merge_key_keeps_cache_key_prefix_and_isolates_actor() {
        let cache_key = "anl:overview:v1:2026-12-19:2026-12-19:all::0:true";
        let base = merge_key_for(Some(cache_key), &actor(1, 700, false)).unwrap();
        assert!(
            base.starts_with(cache_key),
            "合并键必须以现有 cache key 为前缀"
        );
        assert_ne!(
            base,
            merge_key_for(Some(cache_key), &actor(2, 700, false)).unwrap(),
            "不同 role_id 不得共享"
        );
        assert_ne!(
            base,
            merge_key_for(Some(cache_key), &actor(1, 701, false)).unwrap(),
            "不同 operator_id 不得共享"
        );
        assert_ne!(
            base,
            merge_key_for(Some(cache_key), &actor(1, 700, true)).unwrap(),
            "超管与普通角色不得共享"
        );
        assert!(
            merge_key_for(None, &actor(1, 700, false)).is_none(),
            "纯历史区间不合并"
        );
    }
}
