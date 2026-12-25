//! 07 导出任务：异步生成 CSV、幂等、并发限制、10 分钟签名下载、7 天过期。

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Duration, NaiveDate, Utc};
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::Sha256;

use shop_domain::analytics::*;
use shop_domain::product::{AppError, ErrorKind};
use shop_domain::settings::RequestMeta;

use super::model::*;
use super::{parse_page, truncate_chars, AnalyticsService};

type HmacSha256 = Hmac<Sha256>;

const EXPORT_DEDUP_INTERVAL_SECONDS: i64 = EXPORT_DEDUP_WINDOW_SECONDS;

fn csv_escape(value: &str) -> String {
    if value.contains(',') || value.contains('"') || value.contains('\n') || value.contains('\r') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn build_csv(headers: &[&str], rows: Vec<Vec<String>>) -> String {
    let mut out = String::new();
    out.push_str(
        &headers
            .iter()
            .map(|value| csv_escape(value))
            .collect::<Vec<_>>()
            .join(","),
    );
    out.push('\n');
    for row in rows {
        out.push_str(
            &row.iter()
                .map(|value| csv_escape(value))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push('\n');
    }
    out
}

fn opt_i64(value: Option<i64>) -> String {
    value.map(|v| v.to_string()).unwrap_or_default()
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

impl AnalyticsService {
    fn sign_export_token(&self, task_id: i64, user_id: i64, expires: i64) -> String {
        let mut mac = HmacSha256::new_from_slice(self.export_signing_secret.as_bytes())
            .expect("hmac key accepts any length");
        mac.update(format!("analytics-export:{task_id}:{user_id}:{expires}").as_bytes());
        hex::encode(mac.finalize().into_bytes())
    }

    fn task_view(
        &self,
        row: &ExportTaskRow,
        now: DateTime<Utc>,
        idempotent: bool,
    ) -> ExportTaskView {
        let expired = row.status == "expired"
            || (row.status == "success"
                && row.expire_at.map(|expire| expire <= now).unwrap_or(false));
        let downloadable = row.status == "success" && !expired;
        ExportTaskView {
            id: row.id,
            task_no: row.task_no.clone(),
            user_id: row.user_id,
            user_name: row.user_name.clone(),
            data_scope: row.data_scope.clone(),
            data_scope_label: data_scope_label(&row.data_scope).to_string(),
            scope_filter: row.scope_filter.clone(),
            range_start: row.range_start,
            range_end: row.range_end,
            status: if row.status == "success" && expired {
                "expired".to_string()
            } else {
                row.status.clone()
            },
            status_label: export_status_label(if row.status == "success" && expired {
                "expired"
            } else {
                &row.status
            })
            .to_string(),
            row_count: row.row_count,
            file_key: row.file_key.clone(),
            error_message: row.error_message.clone(),
            request_params: row.request_params.clone(),
            created_at: row.created_at,
            started_at: row.started_at,
            finished_at: row.finished_at,
            expire_at: row.expire_at,
            downloadable,
            expired,
            retryable: row.status == "failed",
            idempotent,
        }
    }

    async fn expire_user_tasks(&self, user_id: i64, now: DateTime<Utc>) -> Result<u64, AppError> {
        let expired_ids: Vec<i64> = sqlx::query_scalar(
            "UPDATE export_task SET status = 'expired', updated_at = $1 \
             WHERE user_id = $2 AND status = 'success' AND expire_at IS NOT NULL AND expire_at <= $1 \
             RETURNING id",
        )
        .bind(now)
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        if !expired_ids.is_empty() {
            sqlx::query("DELETE FROM export_file WHERE export_id = ANY($1)")
                .bind(&expired_ids)
                .execute(&self.pool)
                .await
                .map_err(Self::db_error)?;
        }
        Ok(expired_ids.len() as u64)
    }

    pub async fn expire_exports(&self, now: DateTime<Utc>) -> Result<u64, AppError> {
        let expired_ids: Vec<i64> = sqlx::query_scalar(
            "UPDATE export_task SET status = 'expired', updated_at = $1 \
             WHERE status = 'success' AND expire_at IS NOT NULL AND expire_at <= $1 \
             RETURNING id",
        )
        .bind(now)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        sqlx::query(
            "DELETE FROM export_file WHERE export_id IN \
             (SELECT id FROM export_task WHERE status = 'expired') OR export_id = ANY($1::bigint[])",
        )
        .bind(&expired_ids)
        .execute(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(expired_ids.len() as u64)
    }

    async fn count_export_rows(
        &self,
        data_scope: &str,
        start: NaiveDate,
        end: NaiveDate,
        scope: &ScopeFilter,
        today: NaiveDate,
    ) -> Result<i64, AppError> {
        let days = (end - start).num_days() + 1;
        if data_scope == "overview" || data_scope == "user" {
            return Ok(days);
        }
        if matches!(scope.kind, DataScopeKind::All) {
            let past_end = if end < today {
                end
            } else {
                today - Duration::days(1)
            };
            let table = match data_scope {
                "goods" => "stat_goods_daily",
                "category" => "stat_category_daily",
                "distributor" => "stat_distributor_daily",
                _ => return Ok(0),
            };
            let mut total: i64 = 0;
            if start <= past_end {
                total = sqlx::query_scalar(&format!(
                    "SELECT COUNT(*)::bigint FROM {table} WHERE stat_date >= $1 AND stat_date <= $2"
                ))
                .bind(start)
                .bind(past_end)
                .fetch_one(&self.pool)
                .await
                .map_err(Self::db_error)?;
            }
            if start <= today && end >= today && total <= MAX_EXPORT_ROWS {
                let live = self.compute_day_live(today, scope).await?;
                total += match data_scope {
                    "goods" => live.goods.len() as i64,
                    "category" => live.categories.len() as i64,
                    "distributor" => live.distributors.len() as i64,
                    _ => 0,
                };
            }
            return Ok(total);
        }
        let live_end = if end < today { end } else { today };
        let mut total = 0i64;
        let mut cursor = start;
        while cursor <= live_end {
            let live = self.compute_day_live(cursor, scope).await?;
            total += match data_scope {
                "goods" => live.goods.len() as i64,
                "category" => live.categories.len() as i64,
                "distributor" => live.distributors.len() as i64,
                _ => 0,
            };
            if total > MAX_EXPORT_ROWS {
                return Ok(total);
            }
            cursor += Duration::days(1);
        }
        Ok(total)
    }

    fn normalize_params(data_scope: &str, query: &ExportCreateRequest) -> Result<Value, AppError> {
        let mut params = serde_json::Map::new();
        let filters = query.filters.as_ref().and_then(Value::as_object);
        let category_id = query.category_id.or_else(|| {
            filters
                .and_then(|map| map.get("category_id"))
                .and_then(Value::as_i64)
        });
        if let Some(category_id) = category_id {
            if category_id <= 0 {
                return Err(AppError::validation(
                    "category_id",
                    "category_id 需为正整数",
                ));
            }
            params.insert("category_id".to_string(), json!(category_id));
        }
        let keyword = query
            .keyword
            .clone()
            .or_else(|| {
                filters
                    .and_then(|map| map.get("keyword"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .map(|value| truncate_chars(value.trim(), 40))
            .filter(|value| !value.is_empty());
        if let Some(keyword) = keyword {
            params.insert("keyword".to_string(), json!(keyword));
        }
        let sort = query.sort.clone().or_else(|| {
            filters
                .and_then(|map| map.get("sort"))
                .and_then(Value::as_str)
                .map(str::to_string)
        });
        if let Some(sort) = sort {
            let sort = sort.trim().to_string();
            if matches!(data_scope, "goods" | "category")
                && !matches!(sort.as_str(), "sales_amount" | "sales_qty" | "refund_rate")
            {
                return Err(AppError::validation(
                    "sort",
                    "排序字段仅支持 sales_amount / sales_qty / refund_rate",
                ));
            }
            params.insert("sort".to_string(), json!(sort));
        }
        let order = query.order.clone().or_else(|| {
            filters
                .and_then(|map| map.get("order"))
                .and_then(Value::as_str)
                .map(str::to_string)
        });
        if let Some(order) = order {
            let order = order.trim().to_ascii_lowercase();
            if order != "asc" && order != "desc" {
                return Err(AppError::validation("order", "排序方向仅支持 asc / desc"));
            }
            params.insert("order".to_string(), json!(order));
        }
        Ok(Value::Object(params))
    }

    async fn allowed_expanded_for_scope(
        &self,
        scope: &ScopeFilter,
    ) -> Result<Option<HashSet<i64>>, AppError> {
        if !matches!(scope.kind, DataScopeKind::Category) {
            return Ok(None);
        }
        let nodes = self.load_category_nodes().await?;
        let children = super::dimensions::build_children(&nodes);
        Ok(Some(super::dimensions::expand_categories(
            &scope.category_ids,
            &children,
        )))
    }

    pub async fn admin_create_export(
        &self,
        actor: &AdminAnalyticsActor,
        meta: &RequestMeta,
        req: ExportCreateRequest,
    ) -> Result<ExportTaskView, AppError> {
        self.require_export(actor, meta, "analytics.export.create")
            .await?;
        let scope = self
            .authorize_scope(actor, req.scope.as_deref(), meta, "analytics.export.create")
            .await?;
        let data_scope = req
            .data_scope
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| AppError::validation("data_scope", "缺少 data_scope"))?
            .to_string();
        if !valid_export_scope(&data_scope) {
            return Err(AppError::validation(
                "data_scope",
                "数据范围仅支持 overview / goods / category / distributor / user",
            ));
        }
        let now = self.now();
        let today = shanghai_today(now);
        let start_raw = req.start.as_deref().or(req.range_start.as_deref());
        let end_raw = req.end.as_deref().or(req.range_end.as_deref());
        let start = parse_date_param(start_raw, "start", today)?;
        let end = parse_date_param(end_raw, "end", today)?;
        validate_range(start, end)?;
        let params = Self::normalize_params(&data_scope, &req)?;
        if let Some(category_id) = params.get("category_id").and_then(Value::as_i64) {
            if let Some(allowed) = self.allowed_expanded_for_scope(&scope).await? {
                if !allowed.contains(&category_id) {
                    self.write_denied_log(
                        actor,
                        "analytics.export.create",
                        "FORBIDDEN",
                        meta,
                        Some(json!({ "reason": "category_scope_denied", "category_id": category_id })),
                    )
                    .await;
                    return Err(AppError::new(
                        ErrorKind::Forbidden,
                        "FORBIDDEN",
                        "分类筛选超出当前角色授权数据范围",
                    ));
                }
            }
        }
        let idempotency_key = req
            .idempotency_key
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| {
                if value.chars().count() > 128 {
                    return Err(AppError::validation(
                        "idempotency_key",
                        "idempotency_key 最长 128 字符",
                    ));
                }
                Ok(value.to_string())
            })
            .transpose()?;
        self.create_export_task(
            actor,
            meta,
            &data_scope,
            start,
            end,
            &scope,
            &params,
            idempotency_key,
            "export.create",
            None,
            true,
            now,
            today,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn create_export_task(
        &self,
        actor: &AdminAnalyticsActor,
        _meta: &RequestMeta,
        data_scope: &str,
        start: NaiveDate,
        end: NaiveDate,
        scope: &ScopeFilter,
        params: &Value,
        idempotency_key: Option<String>,
        log_action: &str,
        retry_of: Option<&ExportTaskRow>,
        dedup_enabled: bool,
        now: DateTime<Utc>,
        today: NaiveDate,
    ) -> Result<ExportTaskView, AppError> {
        let scope_filter_json = scope.to_json();
        let request_hash = crate::settings::sha256_hex(&format!(
            "{data_scope}|{start}|{end}|{scope_filter_json}|{params}"
        ));
        let row_count = self
            .count_export_rows(data_scope, start, end, scope, today)
            .await?;
        if row_count > MAX_EXPORT_ROWS {
            return Err(AppError::bad_request(
                "EXPORT_ROW_LIMIT",
                format!(
                    "导出结果超过 {} 行上限，请收窄时间范围或数据范围",
                    MAX_EXPORT_ROWS
                ),
            )
            .with_field("range_end")
            .with_details(json!({ "row_count": row_count, "limit": MAX_EXPORT_ROWS })));
        }
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1)::bigint)")
            .bind(format!("analytics-export-user:{}", actor.operator_id))
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        // 惰性清理当前用户过期任务后统计并发。
        let expired_ids: Vec<i64> = sqlx::query_scalar(
            "UPDATE export_task SET status = 'expired', updated_at = $1 \
             WHERE user_id = $2 AND status = 'success' AND expire_at IS NOT NULL AND expire_at <= $1 \
             RETURNING id",
        )
        .bind(now)
        .bind(actor.operator_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        if !expired_ids.is_empty() {
            sqlx::query("DELETE FROM export_file WHERE export_id = ANY($1)")
                .bind(&expired_ids)
                .execute(&mut *tx)
                .await
                .map_err(Self::db_error)?;
        }
        if dedup_enabled {
            if let Some(key) = idempotency_key.as_deref() {
                let existing: Option<ExportTaskRow> = sqlx::query_as(
                    "SELECT id, task_no, user_id, user_name, data_scope, range_start, range_end, \
                            scope_filter, request_params, request_hash, idempotency_key, status, \
                            row_count, file_key, error_message, started_at, finished_at, expire_at, \
                            created_at, updated_at FROM export_task \
                     WHERE user_id = $1 AND idempotency_key = $2 LIMIT 1",
                )
                .bind(actor.operator_id)
                .bind(key)
                .fetch_optional(&mut *tx)
                .await
                .map_err(Self::db_error)?;
                if let Some(existing) = existing {
                    if existing.request_hash != request_hash {
                        return Err(AppError::conflict(
                            "IDEMPOTENCY_CONFLICT",
                            "相同 idempotency_key 的导出请求参数不一致",
                        ));
                    }
                    tx.commit().await.map_err(Self::db_error)?;
                    return Ok(self.task_view(&existing, now, true));
                }
            } else {
                let cutoff = now - Duration::seconds(EXPORT_DEDUP_INTERVAL_SECONDS);
                let existing: Option<ExportTaskRow> = sqlx::query_as(
                    "SELECT id, task_no, user_id, user_name, data_scope, range_start, range_end, \
                            scope_filter, request_params, request_hash, idempotency_key, status, \
                            row_count, file_key, error_message, started_at, finished_at, expire_at, \
                            created_at, updated_at FROM export_task \
                     WHERE user_id = $1 AND request_hash = $2 AND created_at >= $3 \
                       AND idempotency_key IS NULL \
                     ORDER BY created_at DESC LIMIT 1",
                )
                .bind(actor.operator_id)
                .bind(&request_hash)
                .bind(cutoff)
                .fetch_optional(&mut *tx)
                .await
                .map_err(Self::db_error)?;
                if let Some(existing) = existing {
                    tx.commit().await.map_err(Self::db_error)?;
                    return Ok(self.task_view(&existing, now, true));
                }
            }
        }
        let active: i64 = sqlx::query_scalar(
            "SELECT COUNT(*)::bigint FROM export_task \
             WHERE user_id = $1 AND status IN ('queued', 'running')",
        )
        .bind(actor.operator_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        if active >= MAX_CONCURRENT_EXPORTS {
            return Err(AppError::too_many_requests(
                "EXPORT_CONCURRENCY_LIMIT",
                format!("同一账号最多同时进行 {MAX_CONCURRENT_EXPORTS} 个导出任务"),
            )
            .with_details(json!({ "limit": MAX_CONCURRENT_EXPORTS, "active_count": active })));
        }
        let seq: i64 = sqlx::query_scalar("SELECT nextval('export_task_no_seq')")
            .fetch_one(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        let task_no = format!("EXP-{}-{:04}", shanghai_local(now).format("%Y%m%d"), seq);
        let row: ExportTaskRow = sqlx::query_as(
            "INSERT INTO export_task \
             (task_no, user_id, user_name, data_scope, range_start, range_end, scope_filter, \
              request_params, request_hash, idempotency_key, status, row_count, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7::jsonb, $8::jsonb, $9, $10, 'queued', 0, $11, $11) \
             RETURNING id, task_no, user_id, user_name, data_scope, range_start, range_end, \
                       scope_filter, request_params, request_hash, idempotency_key, status, \
                       row_count, file_key, error_message, started_at, finished_at, expire_at, \
                       created_at, updated_at",
        )
        .bind(&task_no)
        .bind(actor.operator_id)
        .bind(truncate_chars(&actor.operator_name, 32))
        .bind(data_scope)
        .bind(start)
        .bind(end)
        .bind(&scope_filter_json)
        .bind(params)
        .bind(&request_hash)
        .bind(idempotency_key.as_deref())
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        let mut after = json!({
            "data_scope": data_scope,
            "range_start": start.to_string(),
            "range_end": end.to_string(),
            "scope_filter": scope_filter_json,
            "request_params": params,
            "row_limit": MAX_EXPORT_ROWS,
            "estimated_rows": row_count,
        });
        if let Some(original) = retry_of {
            after["retry_of"] = json!(original.task_no);
            after["retry_of_id"] = json!(original.id);
        }
        self.write_success_log(
            actor,
            log_action,
            "export_task",
            row.id,
            Some(row.task_no.clone()),
            None,
            Some(after),
        )
        .await;
        Ok(self.task_view(&row, now, false))
    }

    pub async fn admin_list_exports(
        &self,
        actor: &AdminAnalyticsActor,
        meta: &RequestMeta,
        query: ExportListQuery,
    ) -> Result<ExportListResponse, AppError> {
        self.require_export(actor, meta, "analytics.exports")
            .await?;
        let now = self.now();
        self.expire_user_tasks(actor.operator_id, now).await?;
        let (page, page_size) = parse_page(query.page, query.page_size);
        let status_filter = query
            .status
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        if let Some(status) = status_filter.as_deref() {
            if !matches!(
                status,
                "queued" | "running" | "success" | "failed" | "expired"
            ) {
                return Err(AppError::validation(
                    "status",
                    "状态仅支持 queued / running / success / failed / expired",
                ));
            }
        }
        let scope_filter = query
            .data_scope
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let keyword = query
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| format!("%{}%", value.replace('%', "\\%").replace('_', "\\_")));
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*)::bigint FROM export_task WHERE user_id = $1 \
               AND ($2::text IS NULL OR status = $2) \
               AND ($3::text IS NULL OR data_scope = $3) \
               AND ($4::text IS NULL OR task_no ILIKE $4)",
        )
        .bind(actor.operator_id)
        .bind(status_filter.as_deref())
        .bind(scope_filter.as_deref())
        .bind(keyword.as_deref())
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let rows: Vec<ExportTaskRow> = sqlx::query_as(
            "SELECT id, task_no, user_id, user_name, data_scope, range_start, range_end, \
                    scope_filter, request_params, request_hash, idempotency_key, status, \
                    row_count, file_key, error_message, started_at, finished_at, expire_at, \
                    created_at, updated_at FROM export_task \
             WHERE user_id = $1 \
               AND ($2::text IS NULL OR status = $2) \
               AND ($3::text IS NULL OR data_scope = $3) \
               AND ($4::text IS NULL OR task_no ILIKE $4) \
             ORDER BY created_at DESC, id DESC LIMIT $5 OFFSET $6",
        )
        .bind(actor.operator_id)
        .bind(status_filter.as_deref())
        .bind(scope_filter.as_deref())
        .bind(keyword.as_deref())
        .bind(page_size as i64)
        .bind(((page - 1) as i64) * page_size as i64)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let items: Vec<ExportTaskView> = rows
            .iter()
            .map(|row| self.task_view(row, now, false))
            .collect();
        let count_rows: Vec<(String, i64)> = sqlx::query_as(
            "SELECT status, COUNT(*)::bigint FROM export_task WHERE user_id = $1 GROUP BY status",
        )
        .bind(actor.operator_id)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let mut counts: BTreeMap<String, i64> = BTreeMap::new();
        for status in ["queued", "running", "success", "failed", "expired"] {
            counts.insert(status.to_string(), 0);
        }
        for (status, count) in &count_rows {
            counts.insert(status.clone(), *count);
        }
        let active_count = counts.get("queued").copied().unwrap_or(0)
            + counts.get("running").copied().unwrap_or(0);
        let has_more = ((page - 1) as i64 * page_size as i64 + items.len() as i64) < total;
        Ok(ExportListResponse {
            items,
            total,
            page,
            page_size,
            has_more,
            active_count,
            concurrency_limit: MAX_CONCURRENT_EXPORTS,
            row_limit: MAX_EXPORT_ROWS,
            file_ttl_days: EXPORT_TTL_DAYS,
            download_url_ttl_seconds: EXPORT_URL_TTL_SECONDS,
            counts,
        })
    }

    async fn load_export_task(&self, id: i64) -> Result<Option<ExportTaskRow>, AppError> {
        sqlx::query_as(
            "SELECT id, task_no, user_id, user_name, data_scope, range_start, range_end, \
                    scope_filter, request_params, request_hash, idempotency_key, status, \
                    row_count, file_key, error_message, started_at, finished_at, expire_at, \
                    created_at, updated_at FROM export_task WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)
    }

    async fn load_owned_export(
        &self,
        actor: &AdminAnalyticsActor,
        meta: &RequestMeta,
        id: i64,
        action: &str,
    ) -> Result<ExportTaskRow, AppError> {
        let Some(task) = self.load_export_task(id).await? else {
            return Err(AppError::not_found("EXPORT_NOT_FOUND", "导出任务不存在"));
        };
        if task.user_id != actor.operator_id {
            self.write_denied_log(
                actor,
                action,
                "FORBIDDEN",
                meta,
                Some(json!({ "reason": "export_owner_only", "export_id": id })),
            )
            .await;
            return Err(AppError::new(
                ErrorKind::Forbidden,
                "FORBIDDEN",
                "仅任务创建人可访问该导出任务",
            ));
        }
        Ok(task)
    }

    pub async fn admin_retry_export(
        &self,
        actor: &AdminAnalyticsActor,
        meta: &RequestMeta,
        id: i64,
    ) -> Result<ExportTaskView, AppError> {
        self.require_export(actor, meta, "analytics.export.retry")
            .await?;
        let task = self
            .load_owned_export(actor, meta, id, "analytics.export.retry")
            .await?;
        if task.status != "failed" {
            return Err(AppError::conflict(
                "EXPORT_NOT_RETRYABLE",
                "仅失败任务支持重试",
            ));
        }
        let scope = ScopeFilter::from_json(&task.scope_filter)?;
        let now = self.now();
        let today = shanghai_today(now);
        self.create_export_task(
            actor,
            meta,
            &task.data_scope,
            task.range_start,
            task.range_end,
            &scope,
            &task.request_params,
            None,
            "export.retry",
            Some(&task),
            false,
            now,
            today,
        )
        .await
    }

    pub async fn admin_export_url(
        &self,
        actor: &AdminAnalyticsActor,
        meta: &RequestMeta,
        id: i64,
    ) -> Result<ExportUrlResponse, AppError> {
        self.require_export(actor, meta, "analytics.export.download")
            .await?;
        let mut task = self
            .load_owned_export(actor, meta, id, "analytics.export.download")
            .await?;
        let now = self.now();
        if task.status == "success" && task.expire_at.map(|expire| expire <= now).unwrap_or(false) {
            self.expire_user_tasks(actor.operator_id, now).await?;
            if let Some(updated) = self.load_export_task(id).await? {
                task = updated;
            }
        }
        if task.status == "expired" {
            return Err(AppError::new(
                ErrorKind::Gone,
                "EXPORT_EXPIRED",
                "导出文件已过期（保留 7 天），请重新创建导出任务",
            )
            .with_details(json!({ "export_id": id, "expire_at": task.expire_at })));
        }
        if task.status != "success" {
            return Err(
                AppError::conflict("EXPORT_NOT_READY", "导出任务尚未完成，请稍后重试")
                    .with_details(json!({ "status": task.status })),
            );
        }
        let expires = (now + Duration::seconds(EXPORT_URL_TTL_SECONDS)).timestamp();
        let token = self.sign_export_token(task.id, task.user_id, expires);
        let url = format!(
            "/admin/analytics/exports/{}/download?token={token}&expires={expires}",
            task.id
        );
        let expires_at = DateTime::<Utc>::from_timestamp(expires, 0).unwrap_or(now);
        self.write_success_log(
            actor,
            "export.download_url",
            "export_task",
            task.id,
            Some(task.task_no.clone()),
            None,
            Some(json!({
                "task_no": task.task_no,
                "data_scope": task.data_scope,
                "range_start": task.range_start.to_string(),
                "range_end": task.range_end.to_string(),
                "expires_at": expires_at,
                "expires_in_seconds": EXPORT_URL_TTL_SECONDS,
                "requested_at": now,
                "ip": meta.ip,
            })),
        )
        .await;
        Ok(ExportUrlResponse {
            export_id: task.id,
            task_no: task.task_no.clone(),
            url,
            expires_at,
            expires_in_seconds: EXPORT_URL_TTL_SECONDS,
            filename: format!("{}.csv", task.task_no),
        })
    }

    pub async fn admin_download_export(
        &self,
        actor: &AdminAnalyticsActor,
        meta: &RequestMeta,
        id: i64,
        query: ExportDownloadQuery,
    ) -> Result<ExportDownload, AppError> {
        self.require_export(actor, meta, "analytics.export.download")
            .await?;
        let task = self
            .load_owned_export(actor, meta, id, "analytics.export.download")
            .await?;
        let now = self.now();
        // 文件 7 天到期优先返回 410（含旧签名链接点击场景），再校验 10 分钟签名有效期。
        if task.status == "expired" {
            return Err(AppError::new(
                ErrorKind::Gone,
                "EXPORT_EXPIRED",
                "导出文件已过期（保留 7 天），请重新创建导出任务",
            ));
        }
        if task.status == "success" && task.expire_at.map(|expire| expire <= now).unwrap_or(false) {
            self.expire_user_tasks(actor.operator_id, now).await?;
            return Err(AppError::new(
                ErrorKind::Gone,
                "EXPORT_EXPIRED",
                "导出文件已过期（保留 7 天），请重新创建导出任务",
            ));
        }
        let expires = query.expires.ok_or_else(|| {
            AppError::new(ErrorKind::Forbidden, "EXPORT_URL_INVALID", "下载签名无效")
        })?;
        if expires < now.timestamp() {
            return Err(AppError::new(
                ErrorKind::Forbidden,
                "EXPORT_URL_EXPIRED",
                "下载链接已过期，请重新获取（有效期 10 分钟）",
            ));
        }
        let provided = query.token.as_deref().ok_or_else(|| {
            AppError::new(ErrorKind::Forbidden, "EXPORT_URL_INVALID", "下载签名无效")
        })?;
        let expected = self.sign_export_token(task.id, task.user_id, expires);
        if !constant_time_eq(provided.as_bytes(), expected.as_bytes()) {
            return Err(AppError::new(
                ErrorKind::Forbidden,
                "EXPORT_URL_INVALID",
                "下载签名无效",
            ));
        }
        if task.status != "success" {
            return Err(
                AppError::conflict("EXPORT_NOT_READY", "导出任务尚未完成，请稍后重试")
                    .with_details(json!({ "status": task.status })),
            );
        }
        let content: Option<String> =
            sqlx::query_scalar("SELECT content FROM export_file WHERE export_id = $1")
                .bind(task.id)
                .fetch_optional(&self.pool)
                .await
                .map_err(Self::db_error)?;
        let Some(content) = content else {
            return Err(AppError::not_found(
                "EXPORT_FILE_NOT_FOUND",
                "导出文件不存在或已清理",
            ));
        };
        let filename = format!("{}.csv", task.task_no);
        self.write_success_log(
            actor,
            "export.download",
            "export_task",
            task.id,
            Some(task.task_no.clone()),
            None,
            Some(json!({
                "task_no": task.task_no,
                "data_scope": task.data_scope,
                "range_start": task.range_start.to_string(),
                "range_end": task.range_end.to_string(),
                "filename": filename,
                "bytes": content.len(),
                "downloaded_at": now,
                "ip": meta.ip,
            })),
        )
        .await;
        Ok(ExportDownload {
            filename,
            content_type: "text/csv; charset=utf-8".to_string(),
            content,
            task_no: task.task_no,
        })
    }

    /// 异步生成排队中的导出任务（后台 worker 周期调用；测试可显式调用）。
    pub async fn process_pending_exports(&self, limit: usize) -> Result<usize, AppError> {
        let now = self.now();
        self.expire_exports(now).await?;
        let mut processed = 0usize;
        for _ in 0..limit.max(1) {
            let claimed: Option<ExportTaskRow> = sqlx::query_as(
                "UPDATE export_task SET status = 'running', started_at = $1, updated_at = $1 \
                 WHERE id = (\
                     SELECT id FROM export_task WHERE status = 'queued' \
                     ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED\
                 ) \
                 RETURNING id, task_no, user_id, user_name, data_scope, range_start, range_end, \
                           scope_filter, request_params, request_hash, idempotency_key, status, \
                           row_count, file_key, error_message, started_at, finished_at, expire_at, \
                           created_at, updated_at",
            )
            .bind(now)
            .fetch_optional(&self.pool)
            .await
            .map_err(Self::db_error)?;
            let Some(task) = claimed else {
                break;
            };
            processed += 1;
            let outcome = self.generate_export(&task).await;
            let finished = self.now();
            match outcome {
                Ok((row_count, csv)) => {
                    let file_key = format!("analytics/exports/{}.csv", task.task_no);
                    let expire_at = finished + Duration::days(EXPORT_TTL_DAYS);
                    let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
                    sqlx::query(
                        "INSERT INTO export_file (export_id, content, size_bytes, created_at) \
                         VALUES ($1, $2, $3, $4) \
                         ON CONFLICT (export_id) DO UPDATE SET content = EXCLUDED.content, \
                           size_bytes = EXCLUDED.size_bytes, created_at = EXCLUDED.created_at",
                    )
                    .bind(task.id)
                    .bind(&csv)
                    .bind(csv.len() as i64)
                    .bind(finished)
                    .execute(&mut *tx)
                    .await
                    .map_err(Self::db_error)?;
                    sqlx::query(
                        "UPDATE export_task SET status = 'success', row_count = $1, file_key = $2, \
                                error_message = NULL, finished_at = $3, expire_at = $4, updated_at = $3 \
                         WHERE id = $5",
                    )
                    .bind(row_count)
                    .bind(&file_key)
                    .bind(finished)
                    .bind(expire_at)
                    .bind(task.id)
                    .execute(&mut *tx)
                    .await
                    .map_err(Self::db_error)?;
                    tx.commit().await.map_err(Self::db_error)?;
                }
                Err(error) => {
                    let message =
                        truncate_chars(&format!("{}: {}", error.code, error.message), 500);
                    sqlx::query(
                        "UPDATE export_task SET status = 'failed', error_message = $1, \
                                finished_at = $2, updated_at = $2 WHERE id = $3",
                    )
                    .bind(&message)
                    .bind(finished)
                    .bind(task.id)
                    .execute(&self.pool)
                    .await
                    .map_err(Self::db_error)?;
                }
            }
        }
        Ok(processed)
    }

    async fn generate_export(&self, task: &ExportTaskRow) -> Result<(i64, String), AppError> {
        let scope = ScopeFilter::from_json(&task.scope_filter)?;
        let params = &task.request_params;
        let now = self.now();
        let today = shanghai_today(now);
        let rows: Vec<Vec<String>> = match task.data_scope.as_str() {
            "overview" => self.export_overview_rows(task, &scope, today).await?,
            "goods" => self.export_goods_rows(task, &scope, params, today).await?,
            "category" => {
                self.export_category_rows(task, &scope, params, today)
                    .await?
            }
            "distributor" => self.export_distributor_rows(task, &scope, today).await?,
            "user" => self.export_user_rows(task, &scope, today).await?,
            other => {
                return Err(AppError::validation(
                    "data_scope",
                    format!("未知数据范围 {other}"),
                ));
            }
        };
        if rows.len() as i64 > MAX_EXPORT_ROWS {
            return Err(AppError::bad_request(
                "EXPORT_ROW_LIMIT",
                format!(
                    "导出结果超过 {} 行上限，请收窄时间范围或数据范围",
                    MAX_EXPORT_ROWS
                ),
            ));
        }
        let headers: Vec<&str> = match task.data_scope.as_str() {
            "overview" => vec![
                "stat_date",
                "gmv",
                "paid_orders",
                "refund_amount",
                "refund_orders",
                "net_gmv",
                "avg_order_amount",
                "refund_rate_bps",
                "new_users",
                "order_users",
                "conversion_rate_bps",
                "commission_l1",
                "commission_l2",
                "commission_settled",
                "commission_pending",
                "commission_reversal",
                "commission_total",
                "stock_out_qty",
                "stock_avg",
                "batch_no",
                "cal_version",
                "archived",
            ],
            "goods" => vec![
                "stat_date",
                "goods_id",
                "name",
                "spu_code",
                "category_id",
                "category_name",
                "sales_qty",
                "sales_amount",
                "refund_amount",
                "refund_qty",
                "refund_rate_bps",
                "order_users",
                "paid_orders",
                "conversion_rate_bps",
                "cal_version",
            ],
            "category" => vec![
                "stat_date",
                "category_id",
                "name",
                "level",
                "sales_qty",
                "sales_amount",
                "refund_amount",
                "refund_qty",
                "refund_rate_bps",
                "order_users",
                "paid_orders",
                "conversion_rate_bps",
                "cal_version",
            ],
            "distributor" => vec![
                "stat_date",
                "distributor_id",
                "name",
                "dist_code",
                "level",
                "orders",
                "commission",
                "settled_amount",
                "pending_amount",
                "pending_offset",
                "reversal_amount",
                "gmv",
                "cal_version",
            ],
            _ => vec![
                "stat_date",
                "new_users",
                "active_users",
                "repeat_users",
                "repeat_rate_bps",
                "new_gmv",
                "old_gmv",
                "cal_version",
            ],
        };
        let row_count = rows.len() as i64;
        Ok((row_count, build_csv(&headers, rows)))
    }

    async fn export_overview_rows(
        &self,
        task: &ExportTaskRow,
        scope: &ScopeFilter,
        today: NaiveDate,
    ) -> Result<Vec<Vec<String>>, AppError> {
        let mut rows = Vec::new();
        let mut cursor = task.range_start;
        while cursor <= task.range_end {
            let row = if matches!(scope.kind, DataScopeKind::All) && cursor < today {
                let stat: Option<StatDailyRow> = sqlx::query_as(
                    "SELECT stat_date, gmv, paid_orders, refund_amount, refund_orders, new_users, \
                            order_users, commission_l1, commission_l2, commission_settled, \
                            commission_pending, commission_reversal, stock_out_qty, stock_avg, \
                            stock_begin, stock_end, batch_no, cal_version, archived_at, updated_at \
                     FROM stat_daily WHERE stat_date = $1",
                )
                .bind(cursor)
                .fetch_optional(&self.pool)
                .await
                .map_err(Self::db_error)?;
                match stat {
                    Some(stat) => {
                        let archived = stat.archived_at.is_some();
                        vec![
                            cursor.to_string(),
                            stat.gmv.to_string(),
                            stat.paid_orders.to_string(),
                            stat.refund_amount.to_string(),
                            stat.refund_orders.to_string(),
                            (stat.gmv - stat.refund_amount).to_string(),
                            opt_i64(avg_cents(stat.gmv, stat.paid_orders)),
                            opt_i64(ratio_bps(stat.refund_amount, stat.gmv)),
                            stat.new_users.to_string(),
                            stat.order_users.to_string(),
                            opt_i64(ratio_bps(stat.paid_orders, stat.order_users)),
                            stat.commission_l1.to_string(),
                            stat.commission_l2.to_string(),
                            stat.commission_settled.to_string(),
                            stat.commission_pending.to_string(),
                            stat.commission_reversal.to_string(),
                            (stat.commission_settled + stat.commission_pending).to_string(),
                            stat.stock_out_qty.to_string(),
                            stat.stock_avg.to_string(),
                            stat.batch_no,
                            stat.cal_version,
                            archived.to_string(),
                        ]
                    }
                    None => empty_overview_row(cursor),
                }
            } else if cursor <= today {
                let live = self.compute_day_live(cursor, scope).await?;
                vec![
                    cursor.to_string(),
                    live.gmv.to_string(),
                    live.paid_orders.to_string(),
                    live.refund_amount.to_string(),
                    live.refund_orders.to_string(),
                    (live.gmv - live.refund_amount).to_string(),
                    opt_i64(avg_cents(live.gmv, live.paid_orders)),
                    opt_i64(ratio_bps(live.refund_amount, live.gmv)),
                    live.new_users.to_string(),
                    live.order_users.to_string(),
                    opt_i64(ratio_bps(live.paid_orders, live.order_users)),
                    live.commission_l1.to_string(),
                    live.commission_l2.to_string(),
                    live.commission_settled.to_string(),
                    live.commission_pending.to_string(),
                    live.commission_reversal.to_string(),
                    live.commission_total().to_string(),
                    live.stock_out_qty.to_string(),
                    live.stock_avg.to_string(),
                    String::new(),
                    self.cal_version.clone(),
                    "false".to_string(),
                ]
            } else {
                empty_overview_row(cursor)
            };
            rows.push(row);
            cursor += Duration::days(1);
        }
        Ok(rows)
    }

    async fn export_user_rows(
        &self,
        task: &ExportTaskRow,
        scope: &ScopeFilter,
        today: NaiveDate,
    ) -> Result<Vec<Vec<String>>, AppError> {
        let mut rows = Vec::new();
        let mut cursor = task.range_start;
        while cursor <= task.range_end {
            let row = if matches!(scope.kind, DataScopeKind::All) && cursor < today {
                let stat: Option<StatUserRow> = sqlx::query_as(
                    "SELECT stat_date, new_users, active_users, repeat_users, new_gmv, old_gmv, \
                            cal_version, archived_at FROM stat_user_daily WHERE stat_date = $1",
                )
                .bind(cursor)
                .fetch_optional(&self.pool)
                .await
                .map_err(Self::db_error)?;
                match stat {
                    Some(stat) => vec![
                        cursor.to_string(),
                        stat.new_users.to_string(),
                        stat.active_users.to_string(),
                        stat.repeat_users.to_string(),
                        opt_i64(ratio_bps(stat.repeat_users, stat.active_users)),
                        stat.new_gmv.to_string(),
                        stat.old_gmv.to_string(),
                        stat.cal_version,
                    ],
                    None => vec![
                        cursor.to_string(),
                        "0".to_string(),
                        "0".to_string(),
                        "0".to_string(),
                        String::new(),
                        "0".to_string(),
                        "0".to_string(),
                        String::new(),
                    ],
                }
            } else if cursor <= today {
                let live = self.compute_day_live(cursor, scope).await?;
                vec![
                    cursor.to_string(),
                    live.new_users.to_string(),
                    live.user_active.to_string(),
                    live.user_repeat.to_string(),
                    opt_i64(ratio_bps(live.user_repeat, live.user_active)),
                    live.new_gmv.to_string(),
                    live.old_gmv.to_string(),
                    self.cal_version.clone(),
                ]
            } else {
                vec![
                    cursor.to_string(),
                    "0".to_string(),
                    "0".to_string(),
                    "0".to_string(),
                    String::new(),
                    "0".to_string(),
                    "0".to_string(),
                    String::new(),
                ]
            };
            rows.push(row);
            cursor += Duration::days(1);
        }
        Ok(rows)
    }

    fn parse_export_filters(
        params: &Value,
        scope: &ScopeFilter,
        allowed_expanded: &Option<HashSet<i64>>,
        children: &HashMap<i64, Vec<i64>>,
    ) -> Option<ExportFilter> {
        let category_id = params.get("category_id").and_then(Value::as_i64);
        let keyword = params
            .get("keyword")
            .and_then(Value::as_str)
            .map(|value| value.to_lowercase());
        let mut category_set: Option<HashSet<i64>> = allowed_expanded.clone();
        if let Some(category_id) = category_id {
            let subtree = super::dimensions::subtree_ids(category_id, children);
            category_set = Some(match category_set {
                Some(allowed) => subtree.intersection(&allowed).copied().collect(),
                None => subtree,
            });
        }
        if matches!(scope.kind, DataScopeKind::All) && category_id.is_none() {
            category_set = None;
        }
        Some(ExportFilter {
            category_ids: category_set,
            keyword,
        })
    }

    async fn export_goods_rows(
        &self,
        task: &ExportTaskRow,
        scope: &ScopeFilter,
        params: &Value,
        today: NaiveDate,
    ) -> Result<Vec<Vec<String>>, AppError> {
        let (nodes, children, _) = self.stock_children_map().await?;
        let allowed = self.allowed_expanded_for_scope(scope).await?;
        let filter = Self::parse_export_filters(params, scope, &allowed, &children);
        let _ = nodes;
        let mut rows = Vec::new();
        let filter_match = |name: &str,
                            spu_code: Option<&str>,
                            category_name: Option<&str>,
                            category_id: Option<i64>|
         -> bool {
            let Some(filter) = &filter else {
                return true;
            };
            if let Some(set) = &filter.category_ids {
                match category_id {
                    Some(id) if set.contains(&id) => {}
                    _ => return false,
                }
            }
            if let Some(keyword) = &filter.keyword {
                return name.to_lowercase().contains(keyword)
                    || spu_code
                        .map(|code| code.to_lowercase().contains(keyword))
                        .unwrap_or(false)
                    || category_name
                        .map(|name| name.to_lowercase().contains(keyword))
                        .unwrap_or(false);
            }
            true
        };
        if matches!(scope.kind, DataScopeKind::All) {
            let past_end = if task.range_end < today {
                task.range_end
            } else {
                today - Duration::days(1)
            };
            if task.range_start <= past_end {
                let stat_rows: Vec<StatGoodsRow> = sqlx::query_as(
                    "SELECT stat_date, goods_id, sales_qty, sales_amount, refund_amount, refund_qty, \
                            order_users, paid_orders, cal_version, archived_at \
                     FROM stat_goods_daily WHERE stat_date >= $1 AND stat_date <= $2 \
                     ORDER BY stat_date, goods_id",
                )
                .bind(task.range_start)
                .bind(past_end)
                .fetch_all(&self.pool)
                .await
                .map_err(Self::db_error)?;
                let ids: Vec<i64> = stat_rows
                    .iter()
                    .map(|row| row.goods_id)
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                let infos = self.product_infos(&ids).await?;
                for row in stat_rows {
                    let info = infos.get(&row.goods_id);
                    let name = info
                        .map(|value| value.name.clone())
                        .unwrap_or_else(|| format!("#{}", row.goods_id));
                    let spu_code = info.and_then(|value| value.spu_code.clone());
                    let category_id = info.and_then(|value| value.category_id);
                    let category_name = info.and_then(|value| value.category_name.clone());
                    if !filter_match(
                        &name,
                        spu_code.as_deref(),
                        category_name.as_deref(),
                        category_id,
                    ) {
                        continue;
                    }
                    rows.push(vec![
                        row.stat_date.to_string(),
                        row.goods_id.to_string(),
                        name,
                        spu_code.unwrap_or_default(),
                        opt_i64(category_id),
                        category_name.unwrap_or_default(),
                        row.sales_qty.to_string(),
                        row.sales_amount.to_string(),
                        row.refund_amount.to_string(),
                        row.refund_qty.to_string(),
                        opt_i64(ratio_bps(row.refund_amount, row.sales_amount)),
                        row.order_users.to_string(),
                        row.paid_orders.to_string(),
                        opt_i64(ratio_bps(row.paid_orders, row.order_users)),
                        row.cal_version,
                    ]);
                }
            }
            if task.range_start <= today && task.range_end >= today {
                let live = self.compute_day_live(today, scope).await?;
                for row in &live.goods {
                    if !filter_match(
                        &row.name,
                        row.spu_code.as_deref(),
                        row.category_name.as_deref(),
                        row.category_id,
                    ) {
                        continue;
                    }
                    rows.push(vec![
                        today.to_string(),
                        row.goods_id.to_string(),
                        row.name.clone(),
                        row.spu_code.clone().unwrap_or_default(),
                        opt_i64(row.category_id),
                        row.category_name.clone().unwrap_or_default(),
                        row.sales_qty.to_string(),
                        row.sales_amount.to_string(),
                        row.refund_amount.to_string(),
                        row.refund_qty.to_string(),
                        opt_i64(ratio_bps(row.refund_amount, row.sales_amount)),
                        row.order_users.to_string(),
                        row.paid_orders.to_string(),
                        opt_i64(ratio_bps(row.paid_orders, row.order_users)),
                        self.cal_version.clone(),
                    ]);
                }
            }
        } else {
            let live_end = if task.range_end < today {
                task.range_end
            } else {
                today
            };
            let mut cursor = task.range_start;
            while cursor <= live_end {
                let live = self.compute_day_live(cursor, scope).await?;
                for row in &live.goods {
                    if !filter_match(
                        &row.name,
                        row.spu_code.as_deref(),
                        row.category_name.as_deref(),
                        row.category_id,
                    ) {
                        continue;
                    }
                    rows.push(vec![
                        cursor.to_string(),
                        row.goods_id.to_string(),
                        row.name.clone(),
                        row.spu_code.clone().unwrap_or_default(),
                        opt_i64(row.category_id),
                        row.category_name.clone().unwrap_or_default(),
                        row.sales_qty.to_string(),
                        row.sales_amount.to_string(),
                        row.refund_amount.to_string(),
                        row.refund_qty.to_string(),
                        opt_i64(ratio_bps(row.refund_amount, row.sales_amount)),
                        row.order_users.to_string(),
                        row.paid_orders.to_string(),
                        opt_i64(ratio_bps(row.paid_orders, row.order_users)),
                        self.cal_version.clone(),
                    ]);
                }
                cursor += Duration::days(1);
            }
        }
        Ok(rows)
    }

    async fn export_category_rows(
        &self,
        task: &ExportTaskRow,
        scope: &ScopeFilter,
        params: &Value,
        today: NaiveDate,
    ) -> Result<Vec<Vec<String>>, AppError> {
        let (nodes, children, _) = self.stock_children_map().await?;
        let allowed = self.allowed_expanded_for_scope(scope).await?;
        let filter = Self::parse_export_filters(params, scope, &allowed, &children);
        let node_map: HashMap<i64, CategoryNodeRow> =
            nodes.into_iter().map(|node| (node.id, node)).collect();
        let match_row = |category_id: i64, keyword: Option<&str>| -> Option<(String, i32)> {
            let node = node_map.get(&category_id)?;
            if let Some(filter) = &filter {
                if let Some(set) = &filter.category_ids {
                    if !set.contains(&category_id) {
                        return None;
                    }
                }
                if let Some(keyword) = &filter.keyword {
                    if !node.name.to_lowercase().contains(keyword) {
                        return None;
                    }
                }
            }
            let _ = keyword;
            Some((node.name.clone(), node.level))
        };
        let mut rows = Vec::new();
        if matches!(scope.kind, DataScopeKind::All) {
            let past_end = if task.range_end < today {
                task.range_end
            } else {
                today - Duration::days(1)
            };
            if task.range_start <= past_end {
                let stat_rows: Vec<StatCategoryRow> = sqlx::query_as(
                    "SELECT stat_date, category_id, sales_qty, sales_amount, refund_amount, refund_qty, \
                            order_users, paid_orders, cal_version, archived_at \
                     FROM stat_category_daily WHERE stat_date >= $1 AND stat_date <= $2 \
                     ORDER BY stat_date, category_id",
                )
                .bind(task.range_start)
                .bind(past_end)
                .fetch_all(&self.pool)
                .await
                .map_err(Self::db_error)?;
                for row in stat_rows {
                    let Some((name, level)) = match_row(row.category_id, None) else {
                        continue;
                    };
                    rows.push(category_export_row(
                        row.stat_date,
                        row.category_id,
                        &name,
                        level,
                        row.sales_qty,
                        row.sales_amount,
                        row.refund_amount,
                        row.refund_qty,
                        row.order_users,
                        row.paid_orders,
                        &row.cal_version,
                    ));
                }
            }
            if task.range_start <= today && task.range_end >= today {
                let live = self.compute_day_live(today, scope).await?;
                for row in &live.categories {
                    let Some((name, level)) = match_row(row.category_id, None) else {
                        continue;
                    };
                    rows.push(category_export_row(
                        today,
                        row.category_id,
                        &name,
                        level,
                        row.sales_qty,
                        row.sales_amount,
                        row.refund_amount,
                        row.refund_qty,
                        row.order_users,
                        row.paid_orders,
                        &self.cal_version,
                    ));
                }
            }
        } else {
            let live_end = if task.range_end < today {
                task.range_end
            } else {
                today
            };
            let mut cursor = task.range_start;
            while cursor <= live_end {
                let live = self.compute_day_live(cursor, scope).await?;
                for row in &live.categories {
                    let Some((name, level)) = match_row(row.category_id, None) else {
                        continue;
                    };
                    rows.push(category_export_row(
                        cursor,
                        row.category_id,
                        &name,
                        level,
                        row.sales_qty,
                        row.sales_amount,
                        row.refund_amount,
                        row.refund_qty,
                        row.order_users,
                        row.paid_orders,
                        &self.cal_version,
                    ));
                }
                cursor += Duration::days(1);
            }
        }
        Ok(rows)
    }

    async fn export_distributor_rows(
        &self,
        task: &ExportTaskRow,
        scope: &ScopeFilter,
        today: NaiveDate,
    ) -> Result<Vec<Vec<String>>, AppError> {
        let mut raw: Vec<(NaiveDate, DayDistributorRow, String)> = Vec::new();
        if matches!(scope.kind, DataScopeKind::All) {
            let past_end = if task.range_end < today {
                task.range_end
            } else {
                today - Duration::days(1)
            };
            if task.range_start <= past_end {
                let stat_rows: Vec<StatDistributorRow> = sqlx::query_as(
                    "SELECT stat_date, distributor_id, level::int, commission, orders, settled_amount, \
                            pending_offset, pending_amount, reversal_amount, gmv, cal_version, archived_at \
                     FROM stat_distributor_daily WHERE stat_date >= $1 AND stat_date <= $2 \
                     ORDER BY stat_date, distributor_id, level",
                )
                .bind(task.range_start)
                .bind(past_end)
                .fetch_all(&self.pool)
                .await
                .map_err(Self::db_error)?;
                for row in stat_rows {
                    raw.push((
                        row.stat_date,
                        DayDistributorRow {
                            distributor_id: row.distributor_id,
                            level: row.level,
                            commission: row.commission,
                            orders: row.orders,
                            settled_amount: row.settled_amount,
                            pending_offset: row.pending_offset,
                            pending_amount: row.pending_amount,
                            reversal_amount: row.reversal_amount,
                            gmv: row.gmv,
                        },
                        row.cal_version,
                    ));
                }
            }
            if task.range_start <= today && task.range_end >= today {
                let live = self.compute_day_live(today, scope).await?;
                for row in &live.distributors {
                    raw.push((today, row.clone(), self.cal_version.clone()));
                }
            }
        } else {
            let live_end = if task.range_end < today {
                task.range_end
            } else {
                today
            };
            let mut cursor = task.range_start;
            while cursor <= live_end {
                let live = self.compute_day_live(cursor, scope).await?;
                for row in &live.distributors {
                    raw.push((cursor, row.clone(), self.cal_version.clone()));
                }
                cursor += Duration::days(1);
            }
        }
        let ids: Vec<i64> = raw
            .iter()
            .map(|(_, row, _)| row.distributor_id)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let infos = self.distributor_infos(&ids).await?;
        let rows = raw
            .into_iter()
            .map(|(date, row, cal_version)| {
                let info = infos.get(&row.distributor_id);
                vec![
                    date.to_string(),
                    row.distributor_id.to_string(),
                    info.map(|value| value.name.clone())
                        .unwrap_or_else(|| format!("分销员#{}", row.distributor_id)),
                    info.and_then(|value| value.dist_code.clone())
                        .unwrap_or_default(),
                    row.level.to_string(),
                    row.orders.to_string(),
                    row.commission.to_string(),
                    row.settled_amount.to_string(),
                    row.pending_amount.to_string(),
                    row.pending_offset.to_string(),
                    row.reversal_amount.to_string(),
                    row.gmv.to_string(),
                    cal_version,
                ]
            })
            .collect();
        Ok(rows)
    }
}

fn empty_overview_row(date: NaiveDate) -> Vec<String> {
    let mut row = vec![date.to_string()];
    for _ in 0..20 {
        row.push(String::new());
    }
    row
}

#[allow(clippy::too_many_arguments)]
fn category_export_row(
    date: NaiveDate,
    category_id: i64,
    name: &str,
    level: i32,
    sales_qty: i64,
    sales_amount: i64,
    refund_amount: i64,
    refund_qty: i64,
    order_users: i64,
    paid_orders: i64,
    cal_version: &str,
) -> Vec<String> {
    vec![
        date.to_string(),
        category_id.to_string(),
        name.to_string(),
        level.to_string(),
        sales_qty.to_string(),
        sales_amount.to_string(),
        refund_amount.to_string(),
        refund_qty.to_string(),
        opt_i64(ratio_bps(refund_amount, sales_amount)),
        order_users.to_string(),
        paid_orders.to_string(),
        opt_i64(ratio_bps(paid_orders, order_users)),
        cal_version.to_string(),
    ]
}

struct ExportFilter {
    category_ids: Option<HashSet<i64>>,
    keyword: Option<String>,
}
