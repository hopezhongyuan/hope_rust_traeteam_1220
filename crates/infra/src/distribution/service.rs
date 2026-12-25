//! 04 分销员核心服务：佣金规则、分销员与关系（后台）、小程序绑定/中心/团队/明细/分享。

use std::collections::HashSet;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool};

use shop_domain::distribution::*;
use shop_domain::order::full_date_in_shanghai;
use shop_domain::product::{AppError, Clock, OperationLogEntry, OperationLogGateway};
use shop_domain::settings::{is_valid_phone, RequestMeta};

use super::gateway::BalanceGateway;
use super::model::*;

pub struct DistributionService {
    pub(crate) pool: PgPool,
    pub(crate) operation_log: Arc<dyn OperationLogGateway>,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) balance: Arc<dyn BalanceGateway>,
    pub(crate) share: Arc<dyn DistributionShareGateway>,
    pub(crate) alert: Arc<dyn DistributionAlertGateway>,
}

pub(crate) fn escape_like(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '%' | '_' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

pub(crate) fn clean_text(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

pub(crate) fn normalize_filter(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("all"))
        .map(|value| value.to_ascii_lowercase())
}

pub(crate) fn truncate_chars(value: &str, max: usize) -> String {
    value.chars().take(max).collect()
}

/// 后台关键词按输入形态分流：完整 11 位手机号按 phone_hash 精确匹配，其余走模糊匹配。
pub(crate) fn search_keyword_filters(
    raw: Option<&str>,
) -> (Option<String>, Option<String>, Option<String>) {
    match clean_text(raw) {
        Some(value) if is_valid_phone(&value) => (
            None,
            Some(value.clone()),
            Some(crate::settings::hash_phone(&value)),
        ),
        Some(value) => (Some(escape_like(&value)), Some(value), None),
        None => (None, None, None),
    }
}

impl DistributionService {
    pub(crate) fn now(&self) -> DateTime<Utc> {
        self.clock.now()
    }

    pub(crate) fn db_error(err: sqlx::Error) -> AppError {
        tracing::error!(error = %err, "distribution database error");
        AppError::internal("数据库操作失败")
    }

    pub(crate) fn is_unique_violation(err: &sqlx::Error, constraint: &str) -> bool {
        let sqlx::Error::Database(db) = err else {
            return false;
        };
        db.code().as_deref() == Some("23505") && db.constraint() == Some(constraint)
    }

    pub(crate) async fn record_operation_log(&self, entry: OperationLogEntry) {
        if let Err(err) = self.operation_log.record(entry).await {
            tracing::warn!(error = %err, "distribution operation log gateway failed");
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn record_admin_action(
        &self,
        actor: &AdminDistributionActor,
        action: &'static str,
        object_type: &'static str,
        target_id: i64,
        target_no: Option<String>,
        before: Option<Value>,
        after: Option<Value>,
    ) {
        self.record_operation_log(OperationLogEntry {
            operator_id: actor.operator_id,
            module: "distribution",
            action: action.to_string(),
            target_type: object_type,
            target_id,
            target_no,
            before,
            after,
        })
        .await;
    }

    pub(crate) async fn write_denied_log(
        &self,
        actor: &AdminDistributionActor,
        action: &str,
        object_type: &str,
        object_id: Option<String>,
        object_label: Option<String>,
        meta: &RequestMeta,
    ) {
        let ip = meta
            .ip
            .clone()
            .filter(|value| value.parse::<std::net::IpAddr>().is_ok());
        let result = sqlx::query(
            "INSERT INTO operation_log \
             (actor_id, actor_name, actor_role, module, action, object_type, object_id, object_label, \
              before_json, after_json, result, error_code, request_id, ip, user_agent, created_at) \
             VALUES ($1, $2, $3, 'distribution', $4, $5, $6, $7, NULL, NULL, 0, 'FORBIDDEN', $8, $9::inet, $10, $11)",
        )
        .bind(actor.operator_id)
        .bind(truncate_chars(&actor.operator_name, 32))
        .bind(truncate_chars(&actor.role_name, 20))
        .bind(truncate_chars(action, 40))
        .bind(object_type)
        .bind(object_id.map(|value| truncate_chars(&value, 64)))
        .bind(object_label.map(|value| truncate_chars(&value, 80)))
        .bind(truncate_chars(&meta.request_id, 40))
        .bind(ip)
        .bind(meta.user_agent.as_ref().map(|value| truncate_chars(value, 255)))
        .bind(self.now())
        .execute(&self.pool)
        .await;
        if let Err(err) = result {
            tracing::error!(error = %err, "write distribution denied operation log failed");
        }
    }

    // ---------------- 行读取辅助 ----------------

    pub(crate) async fn load_distributor_by_id(
        conn: &mut PgConnection,
        id: i64,
    ) -> Result<Option<DistributorRow>, AppError> {
        sqlx::query_as::<_, DistributorRow>(&format!(
            "SELECT {DISTRIBUTOR_COLUMNS} FROM distributor WHERE id = $1"
        ))
        .bind(id)
        .fetch_optional(conn)
        .await
        .map_err(Self::db_error)
    }

    pub(crate) async fn lock_distributor_by_id(
        conn: &mut PgConnection,
        id: i64,
    ) -> Result<Option<DistributorRow>, AppError> {
        sqlx::query_as::<_, DistributorRow>(&format!(
            "SELECT {DISTRIBUTOR_COLUMNS} FROM distributor WHERE id = $1 FOR UPDATE"
        ))
        .bind(id)
        .fetch_optional(conn)
        .await
        .map_err(Self::db_error)
    }

    pub(crate) async fn load_distributor_by_user(
        conn: &mut PgConnection,
        user_id: i64,
    ) -> Result<Option<DistributorRow>, AppError> {
        sqlx::query_as::<_, DistributorRow>(&format!(
            "SELECT {DISTRIBUTOR_COLUMNS} FROM distributor WHERE user_id = $1"
        ))
        .bind(user_id)
        .fetch_optional(conn)
        .await
        .map_err(Self::db_error)
    }

    pub(crate) async fn lock_distributor_by_user(
        conn: &mut PgConnection,
        user_id: i64,
    ) -> Result<Option<DistributorRow>, AppError> {
        sqlx::query_as::<_, DistributorRow>(&format!(
            "SELECT {DISTRIBUTOR_COLUMNS} FROM distributor WHERE user_id = $1 FOR UPDATE"
        ))
        .bind(user_id)
        .fetch_optional(conn)
        .await
        .map_err(Self::db_error)
    }

    pub(crate) async fn load_relation(
        conn: &mut PgConnection,
        user_id: i64,
    ) -> Result<Option<RelationRow>, AppError> {
        sqlx::query_as::<_, RelationRow>(&format!(
            "SELECT {RELATION_COLUMNS} FROM distributor_relation WHERE user_id = $1"
        ))
        .bind(user_id)
        .fetch_optional(conn)
        .await
        .map_err(Self::db_error)
    }

    pub(crate) async fn load_parent_row(
        conn: &mut PgConnection,
        user_id: i64,
    ) -> Result<Option<ParentRow>, AppError> {
        sqlx::query_as::<_, ParentRow>(
            "SELECT d.id, d.user_id, u.user_no, u.nickname, d.dist_code, d.status, \
                    r.bound_at, r.depth \
             FROM distributor_relation r \
             JOIN distributor d ON d.id = r.parent_id \
             LEFT JOIN \"user\" u ON u.id = d.user_id \
             WHERE r.user_id = $1",
        )
        .bind(user_id)
        .fetch_optional(conn)
        .await
        .map_err(Self::db_error)
    }

    pub(crate) async fn team_counts(
        conn: &mut PgConnection,
        distributor_id: i64,
    ) -> Result<(i64, i64), AppError> {
        let direct: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM distributor_relation WHERE parent_id = $1")
                .bind(distributor_id)
                .fetch_one(&mut *conn)
                .await
                .map_err(Self::db_error)?;
        let second: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM distributor_relation r2 WHERE r2.parent_id IN ( \
                SELECT d2.id FROM distributor d2 WHERE d2.user_id IN ( \
                    SELECT r.user_id FROM distributor_relation r WHERE r.parent_id = $1))",
        )
        .bind(distributor_id)
        .fetch_one(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        Ok((direct, second))
    }

    pub(crate) async fn commission_summary(
        conn: &mut PgConnection,
        distributor: &DistributorRow,
    ) -> Result<CommissionSummary, AppError> {
        let (pending_commission, reversed_commission, offset_amount): (i64, i64, i64) =
            sqlx::query_as(
                "SELECT \
                    COALESCE(SUM(CASE WHEN status = 'pending' THEN amount - reversed_amount ELSE 0 END), 0)::bigint, \
                    COALESCE(SUM(reversed_amount + pending_offset), 0)::bigint, \
                    COALESCE(SUM(CASE WHEN status = 'offset' THEN pending_offset ELSE 0 END), 0)::bigint \
                 FROM commission_ledger WHERE distributor_id = $1",
            )
            .bind(distributor.id)
            .fetch_one(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        Ok(CommissionSummary {
            total_commission: distributor.total_commission,
            settled_commission: distributor.settled_commission,
            pending_commission: pending_commission as i32,
            reversed_commission: reversed_commission as i32,
            offset_amount: offset_amount as i32,
            withdrawn_amount: distributor.withdrawn_amount,
            frozen_amount: distributor.frozen_amount,
            withdrawable_amount: distributor.withdrawable(),
        })
    }

    pub(crate) async fn resolve_distributor_ref(
        conn: &mut PgConnection,
        reference: &str,
    ) -> Result<DistributorRow, AppError> {
        let trimmed = reference.trim();
        let row = if let Ok(id) = trimmed.parse::<i64>() {
            Self::load_distributor_by_id(&mut *conn, id).await?
        } else {
            sqlx::query_as::<_, DistributorRow>(&format!(
                "SELECT {DISTRIBUTOR_COLUMNS} FROM distributor WHERE dist_code = $1"
            ))
            .bind(trimmed.to_ascii_uppercase())
            .fetch_optional(&mut *conn)
            .await
            .map_err(Self::db_error)?
        };
        row.ok_or_else(|| AppError::not_found("DISTRIBUTOR_NOT_FOUND", "分销员不存在"))
    }

    pub(crate) async fn ensure_distributor_row(
        conn: &mut PgConnection,
        user_id: i64,
        now: DateTime<Utc>,
    ) -> Result<DistributorRow, AppError> {
        if let Some(existing) = Self::load_distributor_by_user(&mut *conn, user_id).await? {
            return Ok(existing);
        }
        let dist_code: String =
            sqlx::query_scalar("SELECT 'D' || lpad(nextval('dist_code_seq')::text, 6, '0')")
                .fetch_one(&mut *conn)
                .await
                .map_err(Self::db_error)?;
        let inserted = sqlx::query_as::<_, DistributorRow>(&format!(
            "INSERT INTO distributor (user_id, dist_code, status, bound_at, created_at, updated_at) \
             VALUES ($1, $2, 'active', $3, $3, $3) RETURNING {DISTRIBUTOR_COLUMNS}"
        ))
        .bind(user_id)
        .bind(&dist_code)
        .bind(now)
        .fetch_one(&mut *conn)
        .await;
        match inserted {
            Ok(row) => Ok(row),
            Err(err) if Self::is_unique_violation(&err, "uk_distributor_user") => {
                Self::load_distributor_by_user(&mut *conn, user_id)
                    .await?
                    .ok_or_else(|| AppError::internal("分销员创建冲突"))
            }
            Err(err) => Err(Self::db_error(err)),
        }
    }

    // ---------------- 佣金配置（后台） ----------------

    pub async fn admin_list_rules(
        &self,
        actor: &AdminDistributionActor,
        query: AdminRuleQuery,
    ) -> Result<RuleListResponse, AppError> {
        if !actor.has_read() {
            return Err(AppError::forbidden());
        }
        let (page, page_size) = normalize_page(
            query.page,
            query.page_size,
            DEFAULT_PAGE_SIZE,
            MAX_PAGE_SIZE,
        );
        let keyword = clean_text(query.keyword.as_deref()).map(|value| escape_like(&value));
        let configured = match normalize_filter(query.configured.as_deref()).as_deref() {
            Some("true") | Some("1") | Some("yes") | Some("configured") => Some(true),
            Some("false") | Some("0") | Some("no") | Some("unconfigured") => Some(false),
            _ => None,
        };
        let condition = "FROM product p \
            LEFT JOIN category c ON c.id = p.category_id \
            LEFT JOIN product_commission_rule r ON r.product_id = p.id \
            LEFT JOIN admin_user au ON au.id = r.updated_by \
            WHERE p.deleted_at IS NULL \
              AND ($1::text IS NULL OR p.name ILIKE '%' || $1 || '%' ESCAPE '\\' \
                   OR p.spu_code ILIKE '%' || $1 || '%' ESCAPE '\\' \
                   OR EXISTS (SELECT 1 FROM sku s WHERE s.product_id = p.id AND s.deleted_at IS NULL \
                              AND s.code ILIKE '%' || $1 || '%' ESCAPE '\\')) \
              AND ($2::bigint IS NULL OR p.category_id = $2) \
              AND ($3::bool IS NULL OR (r.product_id IS NOT NULL) = $3)";
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let total: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) {condition}"))
            .bind(&keyword)
            .bind(query.category_id)
            .bind(configured)
            .fetch_one(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        let rows = sqlx::query_as::<_, RuleListRow>(&format!(
            "SELECT p.id AS product_id, p.name, p.spu_code, p.category_id, c.name AS category_name, \
                    COALESCE(r.level1_bps, 0) AS level1_bps, COALESCE(r.level2_bps, 0) AS level2_bps, \
                    (r.product_id IS NOT NULL) AS configured, r.updated_by, \
                    au.name AS updated_by_name, r.updated_at \
             {condition} ORDER BY p.id DESC LIMIT $4 OFFSET $5"
        ))
        .bind(&keyword)
        .bind(query.category_id)
        .bind(configured)
        .bind(page_size as i64)
        .bind(((page - 1) * page_size) as i64)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let has_more = (page as i64 * page_size as i64) < total;
        Ok(RuleListResponse {
            items: rows.iter().map(RuleListRow::to_item).collect(),
            total,
            page,
            page_size,
            has_more,
        })
    }

    async fn fetch_rule_item(&self, product_id: i64) -> Result<RuleItem, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let row = sqlx::query_as::<_, RuleListRow>(
            "SELECT p.id AS product_id, p.name, p.spu_code, p.category_id, c.name AS category_name, \
                    COALESCE(r.level1_bps, 0) AS level1_bps, COALESCE(r.level2_bps, 0) AS level2_bps, \
                    (r.product_id IS NOT NULL) AS configured, r.updated_by, \
                    au.name AS updated_by_name, r.updated_at \
             FROM product p \
             LEFT JOIN category c ON c.id = p.category_id \
             LEFT JOIN product_commission_rule r ON r.product_id = p.id \
             LEFT JOIN admin_user au ON au.id = r.updated_by \
             WHERE p.id = $1 AND p.deleted_at IS NULL",
        )
        .bind(product_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?
        .ok_or_else(|| AppError::not_found("PRODUCT_NOT_FOUND", "商品不存在"))?;
        Ok(row.to_item())
    }

    pub async fn admin_save_rule(
        &self,
        actor: &AdminDistributionActor,
        meta: &RequestMeta,
        product_id: i64,
        req: SaveRuleRequest,
    ) -> Result<RuleItem, AppError> {
        if !actor.has_config() {
            self.write_denied_log(
                actor,
                "distribution.rule_update",
                "product_commission_rule",
                Some(product_id.to_string()),
                None,
                meta,
            )
            .await;
            return Err(AppError::forbidden());
        }
        validate_commission_rates(req.level1_bps, req.level2_bps)?;
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let product: Option<(String, Option<String>)> = sqlx::query_as(
            "SELECT name, spu_code FROM product WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(product_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some((product_name, spu_code)) = product else {
            return Err(AppError::not_found("PRODUCT_NOT_FOUND", "商品不存在"));
        };
        let before = sqlx::query_as::<_, RuleRow>(
            "SELECT product_id, level1_bps, level2_bps, updated_by, updated_at \
             FROM product_commission_rule WHERE product_id = $1 FOR UPDATE",
        )
        .bind(product_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        sqlx::query(
            "INSERT INTO product_commission_rule (product_id, level1_bps, level2_bps, updated_by, updated_at) \
             VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (product_id) DO UPDATE SET level1_bps = EXCLUDED.level1_bps, \
              level2_bps = EXCLUDED.level2_bps, updated_by = EXCLUDED.updated_by, updated_at = EXCLUDED.updated_at",
        )
        .bind(product_id)
        .bind(req.level1_bps)
        .bind(req.level2_bps)
        .bind(actor.operator_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        let before_json = before.as_ref().map(|row| {
            json!({
                "level1_bps": row.level1_bps,
                "level2_bps": row.level2_bps,
                "updated_by": row.updated_by,
                "updated_at": row.updated_at,
            })
        });
        self.record_admin_action(
            actor,
            "distribution.rule_update",
            "product_commission_rule",
            product_id,
            Some(format!(
                "{product_name}{}",
                spu_code
                    .as_deref()
                    .map(|v| format!(" / {v}"))
                    .unwrap_or_default()
            )),
            before_json,
            Some(json!({
                "level1_bps": req.level1_bps,
                "level2_bps": req.level2_bps,
                "product_id": product_id,
            })),
        )
        .await;
        self.fetch_rule_item(product_id).await
    }

    pub async fn admin_batch_rules(
        &self,
        actor: &AdminDistributionActor,
        meta: &RequestMeta,
        req: BatchRuleRequest,
    ) -> Result<BatchRuleResponse, AppError> {
        if !actor.has_config() {
            self.write_denied_log(
                actor,
                "distribution.rule_batch_update",
                "category",
                Some(req.category_id.to_string()),
                None,
                meta,
            )
            .await;
            return Err(AppError::forbidden());
        }
        let confirmed = req.confirm == Some(true) || req.confirmed == Some(true);
        if !confirmed {
            return Err(AppError::new(
                shop_domain::product::ErrorKind::BadRequest,
                "CONFIRM_REQUIRED",
                "按分类批量设置需二次确认（confirm=true）",
            )
            .with_field("confirm"));
        }
        validate_commission_rates(req.level1_bps, req.level2_bps)?;
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let category: Option<(i64, String, i16)> = sqlx::query_as(
            "SELECT id, name, level FROM category WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(req.category_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some((category_id, category_name, level)) = category else {
            return Err(AppError::not_found("CATEGORY_NOT_FOUND", "分类不存在"));
        };
        let mut category_ids = vec![category_id];
        if level == 1 {
            let children: Vec<i64> = sqlx::query_scalar(
                "SELECT id FROM category WHERE parent_id = $1 AND deleted_at IS NULL",
            )
            .bind(category_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            category_ids.extend(children);
        }
        let product_ids: Vec<i64> = sqlx::query_scalar(
            "SELECT id FROM product WHERE category_id = ANY($1) AND deleted_at IS NULL ORDER BY id",
        )
        .bind(&category_ids)
        .fetch_all(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let before_rows = sqlx::query_as::<_, RuleRow>(
            "SELECT product_id, level1_bps, level2_bps, updated_by, updated_at \
             FROM product_commission_rule WHERE product_id = ANY($1) ORDER BY product_id",
        )
        .bind(&product_ids)
        .fetch_all(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        for product_id in &product_ids {
            sqlx::query(
                "INSERT INTO product_commission_rule (product_id, level1_bps, level2_bps, updated_by, updated_at) \
                 VALUES ($1, $2, $3, $4, $5) \
                 ON CONFLICT (product_id) DO UPDATE SET level1_bps = EXCLUDED.level1_bps, \
                  level2_bps = EXCLUDED.level2_bps, updated_by = EXCLUDED.updated_by, updated_at = EXCLUDED.updated_at",
            )
            .bind(product_id)
            .bind(req.level1_bps)
            .bind(req.level2_bps)
            .bind(actor.operator_id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        }
        tx.commit().await.map_err(Self::db_error)?;
        let updated_count = product_ids.len() as i64;
        let before_json: Vec<Value> = before_rows
            .iter()
            .map(|row| {
                json!({
                    "product_id": row.product_id,
                    "level1_bps": row.level1_bps,
                    "level2_bps": row.level2_bps,
                })
            })
            .collect();
        self.record_admin_action(
            actor,
            "distribution.rule_batch_update",
            "category",
            category_id,
            Some(category_name.clone()),
            Some(Value::Array(before_json)),
            Some(json!({
                "category_id": category_id,
                "level1_bps": req.level1_bps,
                "level2_bps": req.level2_bps,
                "updated_count": updated_count,
                "product_ids": product_ids,
            })),
        )
        .await;
        Ok(BatchRuleResponse {
            category_id,
            category_name,
            level1_bps: req.level1_bps,
            level2_bps: req.level2_bps,
            updated_count,
        })
    }

    // ---------------- 分销员与关系（后台） ----------------

    pub async fn admin_list_distributors(
        &self,
        actor: &AdminDistributionActor,
        query: AdminDistributorQuery,
    ) -> Result<DistributorListResponse, AppError> {
        if !actor.has_read() {
            return Err(AppError::forbidden());
        }
        let (page, page_size) = normalize_page(
            query.page,
            query.page_size,
            DEFAULT_PAGE_SIZE,
            MAX_PAGE_SIZE,
        );
        let (keyword_like, keyword_raw, phone_hash) =
            search_keyword_filters(query.keyword.as_deref());
        let status = normalize_filter(query.status.as_deref());
        let team_size =
            normalize_filter(query.team_size.as_deref()).and_then(|value| match value.as_str() {
                "none" | "0" | "no_downline" => Some("none".to_string()),
                "1-10" | "1_10" => Some("1-10".to_string()),
                "11+" | "11" | "11_plus" | "11plus" => Some("11+".to_string()),
                _ => None,
            });
        let base = "SELECT d.id, d.user_id, u.user_no, u.nickname, u.phone_masked, d.dist_code, \
                d.status, pr.parent_id, pu.nickname AS parent_nickname, \
                d.total_commission, d.settled_commission, d.withdrawn_amount, d.frozen_amount, \
                d.bound_at, d.created_at, d.updated_at, \
                (SELECT COUNT(*) FROM distributor_relation r WHERE r.parent_id = d.id)::bigint AS direct_count, \
                (SELECT COUNT(*) FROM distributor_relation r2 WHERE r2.parent_id IN ( \
                    SELECT d2.id FROM distributor d2 WHERE d2.user_id IN ( \
                        SELECT r.user_id FROM distributor_relation r WHERE r.parent_id = d.id)))::bigint AS second_level_count \
             FROM distributor d \
             LEFT JOIN \"user\" u ON u.id = d.user_id \
             LEFT JOIN distributor_relation pr ON pr.user_id = d.user_id \
             LEFT JOIN distributor pd ON pd.id = pr.parent_id \
             LEFT JOIN \"user\" pu ON pu.id = pd.user_id \
             WHERE ($1::text IS NULL OR d.dist_code ILIKE '%' || $1 || '%' ESCAPE '\\' \
                    OR u.nickname ILIKE '%' || $1 || '%' ESCAPE '\\' \
                    OR u.user_no ILIKE '%' || $1 || '%' ESCAPE '\\' \
                    OR u.phone_masked ILIKE '%' || $1 || '%' ESCAPE '\\' \
                    OR CAST(d.id AS text) = $2 OR CAST(d.user_id AS text) = $2) \
               AND ($3::text IS NULL OR u.phone_hash = $3) \
               AND ($4::text IS NULL OR d.status = $4)";
        let team_condition = "WHERE ($5::text IS NULL \
                OR ($5 = 'none' AND t.direct_count + t.second_level_count = 0) \
                OR ($5 = '1-10' AND t.direct_count + t.second_level_count BETWEEN 1 AND 10) \
                OR ($5 = '11+' AND t.direct_count + t.second_level_count >= 11))";
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let total: i64 =
            sqlx::query_scalar(&format!("SELECT COUNT(*) FROM ({base}) t {team_condition}"))
                .bind(&keyword_like)
                .bind(&keyword_raw)
                .bind(&phone_hash)
                .bind(&status)
                .bind(&team_size)
                .fetch_one(&mut *conn)
                .await
                .map_err(Self::db_error)?;
        let rows = sqlx::query_as::<_, DistributorListRow>(&format!(
            "SELECT * FROM ({base}) t {team_condition} ORDER BY t.id DESC LIMIT $6 OFFSET $7"
        ))
        .bind(&keyword_like)
        .bind(&keyword_raw)
        .bind(&phone_hash)
        .bind(&status)
        .bind(&team_size)
        .bind(page_size as i64)
        .bind(((page - 1) * page_size) as i64)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let has_more = (page as i64 * page_size as i64) < total;
        Ok(DistributorListResponse {
            items: rows.iter().map(DistributorListRow::to_item).collect(),
            total,
            page,
            page_size,
            has_more,
        })
    }

    async fn fetch_distributor_list_row(
        &self,
        conn: &mut PgConnection,
        distributor_id: i64,
    ) -> Result<DistributorListRow, AppError> {
        let base = "SELECT d.id, d.user_id, u.user_no, u.nickname, u.phone_masked, d.dist_code, \
                d.status, pr.parent_id, pu.nickname AS parent_nickname, \
                d.total_commission, d.settled_commission, d.withdrawn_amount, d.frozen_amount, \
                d.bound_at, d.created_at, d.updated_at, \
                (SELECT COUNT(*) FROM distributor_relation r WHERE r.parent_id = d.id)::bigint AS direct_count, \
                (SELECT COUNT(*) FROM distributor_relation r2 WHERE r2.parent_id IN ( \
                    SELECT d2.id FROM distributor d2 WHERE d2.user_id IN ( \
                        SELECT r.user_id FROM distributor_relation r WHERE r.parent_id = d.id)))::bigint AS second_level_count \
             FROM distributor d \
             LEFT JOIN \"user\" u ON u.id = d.user_id \
             LEFT JOIN distributor_relation pr ON pr.user_id = d.user_id \
             LEFT JOIN distributor pd ON pd.id = pr.parent_id \
             LEFT JOIN \"user\" pu ON pu.id = pd.user_id \
             WHERE d.id = $1";
        sqlx::query_as::<_, DistributorListRow>(base)
            .bind(distributor_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(Self::db_error)?
            .ok_or_else(|| AppError::not_found("DISTRIBUTOR_NOT_FOUND", "分销员不存在"))
    }

    async fn build_distributor_detail(
        &self,
        distributor: &DistributorRow,
    ) -> Result<DistributorDetail, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let list_row = self
            .fetch_distributor_list_row(&mut conn, distributor.id)
            .await?;
        let avatar_url: Option<String> = sqlx::query_scalar::<_, Option<String>>(
            "SELECT avatar_url FROM \"user\" WHERE id = $1",
        )
        .bind(distributor.user_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?
        .flatten();
        let parent = Self::load_parent_row(&mut conn, distributor.user_id)
            .await?
            .map(|row| row.to_view());
        let direct_rows = sqlx::query_as::<_, DownlineRow>(
            "SELECT r.user_id, d.id AS distributor_id, u.nickname, u.avatar_url, r.bound_at, \
                    r.depth, d.total_commission \
             FROM distributor_relation r \
             LEFT JOIN \"user\" u ON u.id = r.user_id \
             LEFT JOIN distributor d ON d.user_id = r.user_id \
             WHERE r.parent_id = $1 ORDER BY r.bound_at DESC, r.user_id LIMIT 100",
        )
        .bind(distributor.id)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let (direct_count, second_level_count) =
            Self::team_counts(&mut conn, distributor.id).await?;
        let summary = Self::commission_summary(&mut conn, distributor).await?;
        let ledger_rows = sqlx::query_as::<_, CommissionListRow>(
            "SELECT l.id, l.order_no, l.distributor_id, u.nickname AS distributor_name, l.user_id, \
                    l.level, l.base_amount, l.rate_bps, l.amount, l.status, l.reversed_amount, \
                    l.pending_offset, l.offset_amount, l.idempotency_key, l.settled_at, \
                    l.created_at, l.updated_at \
             FROM commission_ledger l \
             LEFT JOIN distributor d ON d.id = l.distributor_id \
             LEFT JOIN \"user\" u ON u.id = d.user_id \
             WHERE l.distributor_id = $1 ORDER BY l.id DESC LIMIT 20",
        )
        .bind(distributor.id)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let withdrawal_rows = sqlx::query_as::<_, WithdrawListRow>(
            "SELECT w.id, w.withdraw_no, w.distributor_id, w.user_id, u.nickname AS distributor_name, \
                    u.phone_masked, w.amount, w.status, w.reject_reason, w.fail_reason, w.reviewed_by, \
                    au.name AS reviewer_name, w.reviewed_at, w.paid_at, w.payout_ref, w.payout_note, \
                    w.created_at, w.updated_at \
             FROM withdraw_order w \
             LEFT JOIN distributor d ON d.id = w.distributor_id \
             LEFT JOIN \"user\" u ON u.id = d.user_id \
             LEFT JOIN admin_user au ON au.id = w.reviewed_by \
             WHERE w.distributor_id = $1 ORDER BY w.id DESC LIMIT 20",
        )
        .bind(distributor.id)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let bind_log_rows = sqlx::query_as::<_, BindLogRow>(
            "SELECT id, user_id, parent_id, action, source, operator, operator_id, detail, created_at \
             FROM bind_log WHERE user_id = $1 ORDER BY id DESC LIMIT 50",
        )
        .bind(distributor.user_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let settlement_rows = sqlx::query_as::<_, SettlementListRow>(
            "SELECT s.id, s.distributor_id, u.nickname AS distributor_name, s.period, s.amount, \
                    s.status, s.settled_at \
             FROM settlement s \
             LEFT JOIN distributor d ON d.id = s.distributor_id \
             LEFT JOIN \"user\" u ON u.id = d.user_id \
             WHERE s.distributor_id = $1 ORDER BY s.id DESC LIMIT 20",
        )
        .bind(distributor.id)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        Ok(DistributorDetail {
            id: list_row.id,
            user_id: list_row.user_id,
            user_no: list_row.user_no,
            nickname: list_row.nickname,
            avatar_url,
            phone_masked: list_row.phone_masked,
            dist_code: list_row.dist_code,
            status: list_row.status,
            bound_at: list_row.bound_at,
            created_at: list_row.created_at,
            updated_at: list_row.updated_at,
            parent,
            direct_downlines: direct_rows.iter().map(DownlineRow::to_item).collect(),
            direct_count,
            second_level_count,
            team_count: direct_count + second_level_count,
            summary,
            ledger_items: ledger_rows.iter().map(CommissionListRow::to_item).collect(),
            withdrawals: withdrawal_rows
                .iter()
                .map(WithdrawListRow::to_item)
                .collect(),
            bind_logs: bind_log_rows.iter().map(BindLogRow::to_item).collect(),
            settlements: settlement_rows
                .iter()
                .map(SettlementListRow::to_item)
                .collect(),
        })
    }

    pub async fn admin_get_distributor(
        &self,
        actor: &AdminDistributionActor,
        reference: &str,
    ) -> Result<DistributorDetail, AppError> {
        if !actor.has_read() {
            return Err(AppError::forbidden());
        }
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let distributor = Self::resolve_distributor_ref(&mut conn, reference).await?;
        drop(conn);
        self.build_distributor_detail(&distributor).await
    }

    pub async fn admin_set_distributor_status(
        &self,
        actor: &AdminDistributionActor,
        meta: &RequestMeta,
        reference: &str,
        enable: bool,
        req: DistributorActionRequest,
    ) -> Result<DistributorDetail, AppError> {
        let action = if enable {
            "distribution.distributor_enable"
        } else {
            "distribution.distributor_disable"
        };
        if !actor.has_manage() {
            self.write_denied_log(
                actor,
                action,
                "distributor",
                Some(reference.to_string()),
                None,
                meta,
            )
            .await;
            return Err(AppError::forbidden());
        }
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let distributor = Self::resolve_distributor_ref(&mut tx, reference).await?;
        let locked = Self::lock_distributor_by_id(&mut tx, distributor.id)
            .await?
            .ok_or_else(|| AppError::not_found("DISTRIBUTOR_NOT_FOUND", "分销员不存在"))?;
        let target_status = if enable {
            DISTRIBUTOR_STATUS_ACTIVE
        } else {
            DISTRIBUTOR_STATUS_DISABLED
        };
        if locked.status == target_status {
            tx.rollback().await.ok();
            return self.build_distributor_detail(&locked).await;
        }
        sqlx::query("UPDATE distributor SET status = $2, updated_at = $3 WHERE id = $1")
            .bind(locked.id)
            .bind(target_status)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        let reason =
            clean_text(req.reason.as_deref()).map(|value| truncate_chars(&value, MAX_REASON_CHARS));
        let note =
            clean_text(req.note.as_deref()).map(|value| truncate_chars(&value, MAX_NOTE_CHARS));
        self.record_admin_action(
            actor,
            action,
            "distributor",
            locked.id,
            Some(locked.dist_code.clone()),
            Some(json!({ "status": locked.status })),
            Some(json!({
                "status": target_status,
                "reason": reason,
                "note": note,
            })),
        )
        .await;
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let updated = Self::load_distributor_by_id(&mut conn, locked.id)
            .await?
            .ok_or_else(|| AppError::not_found("DISTRIBUTOR_NOT_FOUND", "分销员不存在"))?;
        drop(conn);
        self.build_distributor_detail(&updated).await
    }

    pub async fn admin_unbind_distributor(
        &self,
        actor: &AdminDistributionActor,
        meta: &RequestMeta,
        reference: &str,
        req: DistributorActionRequest,
    ) -> Result<DistributorDetail, AppError> {
        if !actor.has_manage() {
            self.write_denied_log(
                actor,
                "distribution.distributor_unbind",
                "distributor",
                Some(reference.to_string()),
                None,
                meta,
            )
            .await;
            return Err(AppError::forbidden());
        }
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let distributor = Self::resolve_distributor_ref(&mut tx, reference).await?;
        let relation = sqlx::query_as::<_, RelationRow>(&format!(
            "SELECT {RELATION_COLUMNS} FROM distributor_relation WHERE user_id = $1 FOR UPDATE"
        ))
        .bind(distributor.user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some(relation) = relation else {
            return Err(AppError::not_found(
                "RELATION_NOT_FOUND",
                "该分销员没有上级关系",
            ));
        };
        sqlx::query("DELETE FROM distributor_relation WHERE user_id = $1")
            .bind(distributor.user_id)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        let reason =
            clean_text(req.reason.as_deref()).map(|value| truncate_chars(&value, MAX_REASON_CHARS));
        let note =
            clean_text(req.note.as_deref()).map(|value| truncate_chars(&value, MAX_NOTE_CHARS));
        sqlx::query(
            "INSERT INTO bind_log (user_id, parent_id, action, source, operator, operator_id, detail, created_at) \
             VALUES ($1, $2, 'unbind', 'admin', $3, $4, $5, $6)",
        )
        .bind(distributor.user_id)
        .bind(relation.parent_id)
        .bind(truncate_chars(&actor.operator_name, 32))
        .bind(actor.operator_id)
        .bind(json!({ "reason": reason, "note": note, "previous_depth": relation.depth }))
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        self.record_admin_action(
            actor,
            "distribution.distributor_unbind",
            "distributor",
            distributor.id,
            Some(distributor.dist_code.clone()),
            Some(json!({
                "parent_id": relation.parent_id,
                "depth": relation.depth,
                "source": relation.source,
            })),
            Some(json!({ "unbound": true, "reason": reason, "note": note })),
        )
        .await;
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let updated = Self::load_distributor_by_id(&mut conn, distributor.id)
            .await?
            .ok_or_else(|| AppError::not_found("DISTRIBUTOR_NOT_FOUND", "分销员不存在"))?;
        drop(conn);
        self.build_distributor_detail(&updated).await
    }

    // ---------------- 小程序：绑定、分销中心、团队、明细、分享 ----------------

    pub async fn mp_bind(&self, user_id: i64, req: BindRequest) -> Result<BindResponse, AppError> {
        let dist_code = self.share.normalize_dist(&req.dist)?;
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
            .bind(format!("dist_bind:{user_id}"))
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        let target: Option<DistributorRow> = sqlx::query_as::<_, DistributorRow>(&format!(
            "SELECT {DISTRIBUTOR_COLUMNS} FROM distributor WHERE dist_code = $1"
        ))
        .bind(&dist_code)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some(target) = target else {
            return Err(AppError::not_found(
                "DISTRIBUTOR_NOT_FOUND",
                "推广码对应分销员不存在",
            ));
        };
        if target.user_id == user_id {
            return Err(AppError::bad_request("SELF_BIND", "不能绑定自己的推广链接"));
        }
        // 循环检测一：沿当前用户上级链向上追溯，若出现目标分销员则拒绝（目标为当前用户祖先，关系不变）。
        let mut cursor = Some(user_id);
        let mut visited = HashSet::new();
        while let Some(uid) = cursor {
            if !visited.insert(uid) {
                break;
            }
            let Some(rel) = Self::load_relation(&mut tx, uid).await? else {
                break;
            };
            if rel.parent_id == target.id {
                if uid != user_id {
                    return Err(AppError::bad_request(
                        "CYCLE_BINDING",
                        "不能绑定自己的下级或祖先，关系不变",
                    ));
                }
                break;
            }
            let parent_user: Option<i64> =
                sqlx::query_scalar("SELECT user_id FROM distributor WHERE id = $1")
                    .bind(rel.parent_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(Self::db_error)?;
            cursor = parent_user;
        }
        // 循环检测二：沿目标分销员上级链向上追溯，若出现当前用户则目标为当前用户的直接/间接下级，
        // 拒绝写入反向边（否则会形成环并污染两级佣金）。
        if let Some(self_dist) = Self::load_distributor_by_user(&mut tx, user_id).await? {
            let mut cursor = Some(target.user_id);
            let mut visited = HashSet::new();
            while let Some(uid) = cursor {
                if !visited.insert(uid) {
                    break;
                }
                let Some(rel) = Self::load_relation(&mut tx, uid).await? else {
                    break;
                };
                if rel.parent_id == self_dist.id {
                    return Err(AppError::bad_request(
                        "CYCLE_BINDING",
                        "不能绑定自己的下级或祖先，关系不变",
                    ));
                }
                let parent_user: Option<i64> =
                    sqlx::query_scalar("SELECT user_id FROM distributor WHERE id = $1")
                        .bind(rel.parent_id)
                        .fetch_optional(&mut *tx)
                        .await
                        .map_err(Self::db_error)?;
                cursor = parent_user;
            }
        }
        let existing_relation = sqlx::query_as::<_, RelationRow>(&format!(
            "SELECT {RELATION_COLUMNS} FROM distributor_relation WHERE user_id = $1 FOR UPDATE"
        ))
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        if let Some(relation) = existing_relation {
            let distributor = Self::load_distributor_by_user(&mut tx, user_id).await?;
            let parent = Self::load_parent_row(&mut tx, user_id).await?;
            tx.commit().await.map_err(Self::db_error)?;
            let same_parent = relation.parent_id == target.id;
            return Ok(BindResponse {
                bound: false,
                already_bound: true,
                reason: Some(if same_parent {
                    "already_bound".to_string()
                } else {
                    "already_bound_to_other".to_string()
                }),
                parent: parent.map(|row| row.to_brief()),
                distributor: distributor.map(|row| row.brief()),
                depth: Some(relation.depth),
            });
        }
        if target.status != DISTRIBUTOR_STATUS_ACTIVE {
            return Err(AppError::conflict(
                "DISTRIBUTOR_DISABLED",
                "该分销员已停用，推广链接不再建立新绑定",
            ));
        }
        let parent_depth: i16 =
            sqlx::query_scalar("SELECT depth FROM distributor_relation WHERE user_id = $1")
                .bind(target.user_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(Self::db_error)?
                .unwrap_or(0);
        let new_depth = parent_depth + 1;
        if new_depth > 2 {
            return Err(AppError::conflict(
                "DEPTH_EXCEEDED",
                "分销层级最多两级，不能继续向下绑定",
            ));
        }
        let child = Self::load_distributor_by_user(&mut tx, user_id).await?;
        sqlx::query(
            "INSERT INTO distributor_relation (user_id, parent_id, depth, source, bound_at) \
             VALUES ($1, $2, $3, 'link', $4)",
        )
        .bind(user_id)
        .bind(target.id)
        .bind(new_depth)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        sqlx::query(
            "INSERT INTO bind_log (user_id, parent_id, action, source, operator, detail, created_at) \
             VALUES ($1, $2, 'bind', 'link', 'system', $3, $4)",
        )
        .bind(user_id)
        .bind(target.id)
        .bind(json!({ "dist_code": target.dist_code, "depth": new_depth }))
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let parent = Self::load_parent_row(&mut tx, user_id).await?;
        tx.commit().await.map_err(Self::db_error)?;
        Ok(BindResponse {
            bound: true,
            already_bound: false,
            reason: None,
            parent: parent.map(|row| row.to_brief()),
            distributor: child.map(|row| row.brief()),
            depth: Some(new_depth),
        })
    }

    pub async fn mp_center(&self, user_id: i64) -> Result<MpCenterResponse, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let Some(distributor) = Self::load_distributor_by_user(&mut conn, user_id).await? else {
            // 保留「绑定≠开通」口径，但已绑定用户仍返回上级信息（昵称/ID），便于小程序展示归属。
            let parent = Self::load_parent_row(&mut conn, user_id)
                .await?
                .map(|row| row.to_brief());
            return Ok(MpCenterResponse {
                is_distributor: false,
                distributor_id: None,
                dist_code: None,
                status: None,
                bound_at: None,
                total_commission: 0,
                settled_commission: 0,
                pending_commission: 0,
                reversed_amount: 0,
                withdrawn_amount: 0,
                frozen_amount: 0,
                withdrawable_amount: 0,
                direct_count: 0,
                second_level_count: 0,
                team_count: 0,
                parent,
                recent_commissions: Vec::new(),
            });
        };
        let summary = Self::commission_summary(&mut conn, &distributor).await?;
        let (direct_count, second_level_count) =
            Self::team_counts(&mut conn, distributor.id).await?;
        let parent = Self::load_parent_row(&mut conn, user_id)
            .await?
            .map(|row| row.to_brief());
        let recent = sqlx::query_as::<_, LedgerRow>(&format!(
            "SELECT {LEDGER_COLUMNS} FROM commission_ledger WHERE user_id = $1 \
             ORDER BY id DESC LIMIT 5"
        ))
        .bind(user_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        Ok(MpCenterResponse {
            is_distributor: true,
            distributor_id: Some(distributor.id),
            dist_code: Some(distributor.dist_code),
            status: Some(distributor.status),
            bound_at: Some(distributor.bound_at),
            total_commission: summary.total_commission,
            settled_commission: summary.settled_commission,
            pending_commission: summary.pending_commission,
            reversed_amount: summary.reversed_commission,
            withdrawn_amount: summary.withdrawn_amount,
            frozen_amount: summary.frozen_amount,
            withdrawable_amount: summary.withdrawable_amount,
            direct_count,
            second_level_count,
            team_count: direct_count + second_level_count,
            parent,
            recent_commissions: recent.iter().map(LedgerRow::to_mp_item).collect(),
        })
    }

    pub async fn mp_team(&self, user_id: i64) -> Result<MpTeamResponse, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let distributor = Self::load_distributor_by_user(&mut conn, user_id)
            .await?
            .ok_or_else(|| AppError::not_found("NOT_A_DISTRIBUTOR", "当前用户不是分销员"))?;
        let parent = Self::load_parent_row(&mut conn, user_id)
            .await?
            .map(|row| row.to_brief());
        let direct_rows = sqlx::query_as::<_, DownlineRow>(
            "SELECT r.user_id, d.id AS distributor_id, u.nickname, u.avatar_url, r.bound_at, \
                    r.depth, d.total_commission \
             FROM distributor_relation r \
             LEFT JOIN \"user\" u ON u.id = r.user_id \
             LEFT JOIN distributor d ON d.user_id = r.user_id \
             WHERE r.parent_id = $1 ORDER BY r.bound_at DESC, r.user_id LIMIT 200",
        )
        .bind(distributor.id)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let second_rows = sqlx::query_as::<_, DownlineRow>(
            "SELECT r2.user_id, d2.id AS distributor_id, u.nickname, u.avatar_url, r2.bound_at, \
                    r2.depth, d2.total_commission \
             FROM distributor_relation r2 \
             LEFT JOIN \"user\" u ON u.id = r2.user_id \
             LEFT JOIN distributor d2 ON d2.user_id = r2.user_id \
             WHERE r2.parent_id IN ( \
                 SELECT d.id FROM distributor d WHERE d.user_id IN ( \
                     SELECT r.user_id FROM distributor_relation r WHERE r.parent_id = $1)) \
             ORDER BY r2.bound_at DESC, r2.user_id LIMIT 500",
        )
        .bind(distributor.id)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let (direct_count, second_level_count) =
            Self::team_counts(&mut conn, distributor.id).await?;
        Ok(MpTeamResponse {
            parent,
            direct_downlines: direct_rows.iter().map(DownlineRow::to_mp_item).collect(),
            second_level_downlines: second_rows.iter().map(DownlineRow::to_mp_item).collect(),
            direct_count,
            second_level_count,
            team_count: direct_count + second_level_count,
        })
    }

    pub async fn mp_commissions(
        &self,
        user_id: i64,
        query: MpCommissionQuery,
    ) -> Result<MpCommissionListResponse, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let _distributor = Self::load_distributor_by_user(&mut conn, user_id)
            .await?
            .ok_or_else(|| AppError::not_found("NOT_A_DISTRIBUTOR", "当前用户不是分销员"))?;
        let (page, page_size) = normalize_page(
            query.page,
            query.page_size,
            DEFAULT_PAGE_SIZE,
            MP_MAX_PAGE_SIZE,
        );
        let status = normalize_filter(query.status.as_deref());
        let level = query.level.filter(|value| *value == 1 || *value == 2);
        let condition = "FROM commission_ledger l \
             WHERE l.user_id = $1 \
               AND ($2::text IS NULL OR l.status = $2 OR ($2 = 'reversed' AND l.status = 'offset')) \
               AND ($3::int IS NULL OR l.level = $3)";
        let total: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) {condition}"))
            .bind(user_id)
            .bind(&status)
            .bind(level)
            .fetch_one(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        let rows = sqlx::query_as::<_, LedgerRow>(&format!(
            "SELECT {} {condition} ORDER BY l.id DESC LIMIT $4 OFFSET $5",
            LEDGER_COLUMNS
                .split(", ")
                .map(|col| format!("l.{col}"))
                .collect::<Vec<_>>()
                .join(", ")
        ))
        .bind(user_id)
        .bind(&status)
        .bind(level)
        .bind(page_size as i64)
        .bind(((page - 1) * page_size) as i64)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let has_more = (page as i64 * page_size as i64) < total;
        Ok(MpCommissionListResponse {
            items: rows.iter().map(LedgerRow::to_mp_item).collect(),
            total,
            page,
            page_size,
            has_more,
        })
    }

    pub async fn mp_share(
        &self,
        user_id: i64,
        product_id: i64,
    ) -> Result<MpShareResponse, AppError> {
        let now = self.now();
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let distributor = match Self::load_distributor_by_user(&mut conn, user_id).await? {
            Some(row) => row,
            None => {
                // 用户首次生成推广链接即成为分销员（启用、生成推广码）；仅绑定关系不自动成为分销员，
                // 以免普通购买者被误判为自购而使其上级无法获得佣金。
                Self::ensure_distributor_row(&mut conn, user_id, now).await?
            }
        };
        if distributor.status != DISTRIBUTOR_STATUS_ACTIVE {
            return Err(AppError::conflict(
                "DISTRIBUTOR_DISABLED",
                "分销员已停用，不能生成推广链接",
            ));
        }
        let product = sqlx::query_as::<_, ProductShareRow>(
            "SELECT id, name, spu_code FROM product WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(product_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?
        .ok_or_else(|| AppError::not_found("PRODUCT_NOT_FOUND", "商品不存在"))?;
        let rule: Option<(i32, i32)> = sqlx::query_as(
            "SELECT level1_bps, level2_bps FROM product_commission_rule WHERE product_id = $1",
        )
        .bind(product_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let (l1_bps, l2_bps) = rule.unwrap_or((0, 0));
        let share = self.share.build_product_share(ShareLinkInput {
            dist_code: distributor.dist_code.clone(),
            product_id: product.id,
            spu_code: product.spu_code.clone(),
            product_name: product.name.clone(),
        })?;
        Ok(MpShareResponse {
            dist_code: distributor.dist_code,
            product_id: product.id,
            spu_code: product.spu_code,
            product_name: product.name,
            title: share.title,
            path: share.path,
            query: share.query,
            link: share.link,
            app_id: share.app_id,
            adapter: share.adapter,
            l1_bps,
            l2_bps,
        })
    }

    // ---------------- 小程序日志辅助 ----------------

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn write_c_end_operation_log(
        &self,
        conn: &mut PgConnection,
        user_id: i64,
        action: &str,
        object_type: &str,
        object_id: &str,
        object_label: &str,
        after: Value,
        meta: &RequestMeta,
        now: DateTime<Utc>,
    ) {
        let nickname: String = sqlx::query_scalar("SELECT nickname FROM \"user\" WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&mut *conn)
            .await
            .ok()
            .flatten()
            .unwrap_or_else(|| "小程序用户".to_string());
        let ip = meta
            .ip
            .clone()
            .filter(|value| value.parse::<std::net::IpAddr>().is_ok());
        let result = sqlx::query(
            "INSERT INTO operation_log \
             (actor_id, actor_name, actor_role, module, action, object_type, object_id, object_label, \
              before_json, after_json, result, request_id, ip, user_agent, created_at) \
             VALUES (NULL, $1, 'C端用户', 'distribution', $2, $3, $4, $5, NULL, $6, 1, $7, $8::inet, $9, $10)",
        )
        .bind(truncate_chars(&nickname, 32))
        .bind(truncate_chars(action, 40))
        .bind(object_type)
        .bind(truncate_chars(object_id, 64))
        .bind(truncate_chars(object_label, 80))
        .bind(after)
        .bind(truncate_chars(&meta.request_id, 40))
        .bind(ip)
        .bind(meta.user_agent.as_ref().map(|value| truncate_chars(value, 255)))
        .bind(now)
        .execute(&mut *conn)
        .await;
        if let Err(err) = result {
            tracing::error!(error = %err, "write distribution c-end operation log failed");
        }
    }
}

pub(crate) fn next_withdraw_no(now: DateTime<Utc>, seq: i64) -> String {
    format!(
        "WD{}{:04}",
        full_date_in_shanghai(now),
        seq.rem_euclid(10_000)
    )
}
