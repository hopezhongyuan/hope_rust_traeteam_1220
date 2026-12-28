//! 12 用户标签基础设施：标签 CRUD、规则重算、手动/批量打标、合并与治理约束。

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use chrono::{DateTime, FixedOffset, Utc};
use serde_json::{json, Value};
use sqlx::postgres::PgQueryResult;
use sqlx::Row;
use sqlx::{PgConnection, PgPool, Postgres, QueryBuilder};

use shop_domain::product::{AppError, Clock, ErrorKind};
use shop_domain::settings::RequestMeta;
use shop_domain::tag::{
    is_auto_layer, normalize_description, normalize_reason, normalize_tag_name, rule_summary,
    validate_layer, validate_rule_for_layer, CouponTagReferenceGateway, DailyTagRunReport,
    RuleCondition, TagActor, TagBatchAssignResponse, TagCouponReference, TagCreateRequest,
    TagDetail, TagListQuery, TagListResponse, TagListStats, TagMemberItem, TagMemberListResponse,
    TagMemberQuery, TagMergeRequest, TagMergeResponse, TagRule, TagRunOutcome, TagUpdateRequest,
    UserTagAssignRequest, UserTagBatchAssignRequest, UserTagBrief, UserTagMutationResponse,
    PERM_TAG_ASSIGN, PERM_TAG_MANAGE, PERM_TAG_READ, TAG_LAYER_MANUAL, TAG_MAX_PER_USER,
    TAG_MAX_TOTAL, TAG_MEMBER_SOURCE_AUTO, TAG_RULE_MAX_ATTEMPTS, TAG_STATUS_DISABLED,
    TAG_STATUS_ENABLED, TAG_STATUS_MERGED,
};

/// 标签元数据全局事务锁：序列化创建/改名/删除/合并，保证 100 上限与全局同名检查可串行化。
const TAG_METADATA_LOCK_KEY: i64 = 9_000_000_000_000;
/// 单标签重算事务锁基址：与元数据锁区间隔离；重算锁只锁单个标签，互不重叠。
const TAG_RECALC_LOCK_BASE: i64 = 9_100_000_000_000;

fn recalc_lock_key(tag_id: i64) -> i64 {
    TAG_RECALC_LOCK_BASE.saturating_add(tag_id)
}

fn now_utc(clock: &Arc<dyn Clock>) -> DateTime<Utc> {
    clock.now()
}

fn db_err(err: sqlx::Error) -> (AppError, String) {
    let detail = match &err {
        sqlx::Error::Database(db) => {
            let code = db.code().unwrap_or_default();
            if code == "23505" && db.constraint() == Some("uk_user_tag_name") {
                return (
                    AppError::conflict(
                        "TAG_NAME_DUPLICATE",
                        "标签名称已存在（未删除标签全局唯一）",
                    )
                    .with_field("name"),
                    "uk_user_tag_name conflict".to_string(),
                );
            }
            db.message().to_string()
        }
        other => other.to_string(),
    };
    tracing::error!(error = %detail, "tag database error");
    (
        AppError::internal("标签存储操作失败，请稍后重试"),
        detail.chars().take(500).collect(),
    )
}

fn db_only(err: sqlx::Error) -> AppError {
    db_err(err).0
}

fn tag_not_found() -> AppError {
    AppError::not_found("TAG_NOT_FOUND", "标签不存在或已删除")
}

fn tag_merged_conflict() -> AppError {
    AppError::conflict("TAG_MERGED", "已合并标签为只读，不可编辑、删除或再次合并")
}

fn tag_disabled_error(message: &str) -> AppError {
    AppError::bad_request("TAG_DISABLED", message)
}

fn tag_auto_readonly() -> AppError {
    AppError::bad_request(
        "TAG_AUTO_READONLY",
        "自动标签由规则决定，不允许人工打标或移除",
    )
    .with_field("tag_ids")
}

fn tag_in_use_error(refs: &[TagCouponReference]) -> AppError {
    let names: Vec<&str> = refs.iter().map(|r| r.template_name.as_str()).collect();
    AppError::conflict(
        "TAG_IN_USE",
        format!("标签被优惠券引用，禁止删除与合并：{}", names.join("、")),
    )
    .with_details(json!({
        "references": refs.iter().map(|r| json!({
            "template_id": r.template_id,
            "template_name": r.template_name,
        })).collect::<Vec<_>>(),
        "reference_count": refs.len(),
    }))
}

fn user_not_found() -> AppError {
    AppError::not_found("USER_NOT_FOUND", "用户不存在")
}

fn is_retryable(kind: ErrorKind) -> bool {
    matches!(kind, ErrorKind::Internal | ErrorKind::ServiceUnavailable)
}

fn validate_page(page: Option<u32>, page_size: Option<u32>) -> (u32, u32, i64) {
    let p = page.unwrap_or(1).max(1);
    let ps = page_size.unwrap_or(20).clamp(1, 100);
    let offset = (p as i64 - 1).saturating_mul(ps as i64);
    (p, ps, offset)
}

fn shanghai_today(now: DateTime<Utc>) -> chrono::NaiveDate {
    let offset = FixedOffset::east_opt(8 * 3600).expect("valid +08:00 offset");
    now.with_timezone(&offset).date_naive()
}

const TAG_SELECT_COLS: &str = "t.id, t.name, t.layer, t.description, t.rule_json, t.rule_version, \
    t.status, t.merged_into, t.member_count, t.last_run_at, t.last_run_status, \
    (SELECT r.error FROM user_tag_rule_run r WHERE r.tag_id = t.id ORDER BY r.id DESC LIMIT 1) AS last_run_error, \
    t.created_by, t.updated_by, t.created_at, t.updated_at, t.deleted_at";

#[derive(Debug, sqlx::FromRow)]
struct TagRow {
    id: i64,
    name: String,
    layer: String,
    description: String,
    rule_json: Option<Value>,
    rule_version: i32,
    status: String,
    merged_into: Option<i64>,
    member_count: i32,
    last_run_at: Option<DateTime<Utc>>,
    last_run_status: Option<String>,
    last_run_error: Option<String>,
    created_by: Option<i64>,
    updated_by: Option<i64>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    deleted_at: Option<DateTime<Utc>>,
}

impl TagRow {
    fn into_detail(self) -> TagDetail {
        let summary = self.rule_json.as_ref().and_then(rule_summary);
        TagDetail {
            id: self.id,
            name: self.name,
            layer: self.layer,
            description: self.description,
            rule: self.rule_json.clone(),
            rule_json: self.rule_json,
            rule_summary: summary,
            rule_version: self.rule_version,
            status: self.status,
            merged_into: self.merged_into,
            member_count: self.member_count as i64,
            last_run_at: self.last_run_at,
            last_run_status: self.last_run_status,
            last_run_error: self.last_run_error,
            created_by: self.created_by,
            updated_by: self.updated_by,
            created_at: self.created_at,
            updated_at: self.updated_at,
            deleted_at: self.deleted_at,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct TagMetaRow {
    id: i64,
    layer: String,
    status: String,
    rule_json: Option<Value>,
    rule_version: i32,
    member_count: i32,
    deleted_at: Option<DateTime<Utc>>,
}

async fn fetch_meta(
    conn: &mut PgConnection,
    tag_id: i64,
    for_update: bool,
) -> Result<Option<TagMetaRow>, sqlx::Error> {
    let sql = if for_update {
        "SELECT id, layer, status, rule_json, rule_version, member_count, deleted_at FROM user_tag WHERE id = $1 FOR UPDATE"
    } else {
        "SELECT id, layer, status, rule_json, rule_version, member_count, deleted_at FROM user_tag WHERE id = $1"
    };
    sqlx::query_as::<_, TagMetaRow>(sql)
        .bind(tag_id)
        .fetch_optional(conn)
        .await
}

async fn fetch_detail_row(
    pool: &PgPool,
    tag_id: i64,
    include_deleted: bool,
) -> Result<Option<TagRow>, sqlx::Error> {
    let sql = format!(
        "SELECT {TAG_SELECT_COLS} FROM user_tag t WHERE t.id = $1 {}",
        if include_deleted {
            ""
        } else {
            "AND t.deleted_at IS NULL"
        }
    );
    sqlx::query_as::<_, TagRow>(&sql)
        .bind(tag_id)
        .fetch_optional(pool)
        .await
}

fn push_sorted_unique(mut ids: Vec<i64>) -> Vec<i64> {
    ids.retain(|id| *id > 0);
    ids.sort_unstable();
    ids.dedup();
    ids
}

fn validate_reason_log_value(value: &Value) -> Value {
    // 防御性保证审计 JSON 不包含手机号、身份证或原因正文等敏感键。
    if let Value::Object(map) = value {
        let allowed = map
            .iter()
            .filter(|(k, _)| {
                matches!(
                    k.as_str(),
                    "fields"
                        | "changed_fields"
                        | "layer"
                        | "status"
                        | "rule_version"
                        | "member_count"
                        | "added_count"
                        | "removed_count"
                        | "tag_count"
                        | "tag_ids"
                        | "merged_into"
                        | "target_member_count"
                        | "overlap_count"
                        | "deleted"
                        | "run_status"
                        | "batch"
                        | "limit"
                        | "current_count"
                        | "reason_recorded"
                )
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        Value::Object(allowed)
    } else {
        Value::Null
    }
}

#[allow(clippy::too_many_arguments)]
async fn insert_op_log(
    conn: &mut PgConnection,
    actor: &TagActor,
    action: &str,
    object_type: &str,
    object_id: Option<i64>,
    before: Option<Value>,
    after: Option<Value>,
    result: i16,
    error_code: Option<&str>,
    meta: &RequestMeta,
) -> Result<PgQueryResult, sqlx::Error> {
    let actor_name: String = actor.operator_name.chars().take(32).collect();
    let actor_role: String = actor.role_name.chars().take(20).collect();
    let request_id: String = meta.request_id.chars().take(64).collect();
    let ip: Option<String> = meta
        .ip
        .as_deref()
        .and_then(|s| s.trim().parse::<std::net::IpAddr>().ok())
        .map(|addr| addr.to_string());
    let user_agent: Option<String> = meta
        .user_agent
        .as_deref()
        .map(|ua| ua.chars().take(255).collect());
    sqlx::query(
        "INSERT INTO operation_log \
         (actor_id, actor_name, actor_role, module, action, object_type, object_id, object_label, \
          before_json, after_json, result, error_code, request_id, ip, user_agent) \
         VALUES ($1, $2, $3, 'tag', $4, $5, $6, NULL, $7, $8, $9, $10, $11, $12::inet, $13)",
    )
    .bind(actor.operator_id)
    .bind(actor_name)
    .bind(actor_role)
    .bind(action)
    .bind(object_type)
    .bind(object_id.map(|id| id.to_string()))
    .bind(before.as_ref().map(validate_reason_log_value))
    .bind(after.as_ref().map(validate_reason_log_value))
    .bind(result)
    .bind(error_code)
    .bind(request_id)
    .bind(&ip)
    .bind(user_agent)
    .execute(conn)
    .await
}

fn push_rule_where(qb: &mut QueryBuilder<Postgres>, rule: &TagRule, now: DateTime<Utc>) {
    qb.push("(");
    for (idx, cond) in rule.conditions.iter().enumerate() {
        if idx > 0 {
            qb.push(" AND ");
        }
        push_condition(qb, cond, now);
    }
    qb.push(")");
}

fn push_condition(qb: &mut QueryBuilder<Postgres>, cond: &RuleCondition, now: DateTime<Utc>) {
    match cond.field.as_str() {
        "total_paid_amount" => {
            let cents = cond.value.as_i64().unwrap_or_default().saturating_mul(100);
            let op = if cond.op == "gte" { " >= " } else { " < " };
            qb.push("COALESCE((SELECT SUM(o.pay_amount - o.shipping_fee - o.refunded_amount)::bigint FROM orders o WHERE o.user_id = u.id AND o.paid_at IS NOT NULL), 0)");
            qb.push(op);
            qb.push_bind(cents);
        }
        "paid_order_count" => {
            let op = match cond.op.as_str() {
                "gte" => " >= ",
                "eq" => " = ",
                _ => " < ",
            };
            qb.push("(SELECT COUNT(*) FROM orders o WHERE o.user_id = u.id AND o.paid_at IS NOT NULL AND o.status NOT IN ('cancelled', 'refunded'))");
            qb.push(op);
            qb.push_bind(cond.value.as_i64().unwrap_or_default());
        }
        "last_paid_at" => {
            const LAST_DATE: &str = "(SELECT (MAX(o.paid_at) AT TIME ZONE 'Asia/Shanghai')::date FROM orders o WHERE o.user_id = u.id AND o.paid_at IS NOT NULL)";
            let today = shanghai_today(now);
            let days = cond.value.as_i64().unwrap_or(1) as i32;
            let cmp = if cond.op == "within_days" {
                " <= "
            } else {
                " > "
            };
            qb.push("(");
            qb.push(LAST_DATE);
            qb.push(" IS NOT NULL AND (");
            qb.push_bind(today);
            qb.push("::date - ");
            qb.push(LAST_DATE);
            qb.push(")");
            qb.push(cmp);
            qb.push_bind(days);
            qb.push(")");
        }
        "member_level_id" => {
            let ids: Vec<i64> = cond
                .value
                .as_array()
                .map(|arr| arr.iter().filter_map(|v| v.as_i64()).collect())
                .unwrap_or_default();
            qb.push("COALESCE((SELECT ga.level_id FROM growth_account ga WHERE ga.user_id = u.id), (SELECT ml.id FROM member_level ml WHERE ml.status = 'enabled' ORDER BY ml.threshold ASC, ml.id ASC LIMIT 1)) = ANY(");
            qb.push_bind(ids);
            qb.push("::bigint[])");
        }
        "cart_item_count" => {
            qb.push("(SELECT COUNT(*) FROM cart_item ci WHERE ci.user_id = u.id) >= ");
            qb.push_bind(cond.value.as_i64().unwrap_or(0));
        }
        "unused_coupon_count" => {
            qb.push("(SELECT COUNT(*) FROM coupon_instance ci WHERE ci.user_id = u.id AND ci.status = 'unused' AND ci.valid_to >= ");
            qb.push_bind(now);
            qb.push(") >= ");
            qb.push_bind(cond.value.as_i64().unwrap_or(0));
        }
        "pending_pay_order_count" => {
            qb.push("(SELECT COUNT(*) FROM orders o WHERE o.user_id = u.id AND o.status = 'pending_pay') >= ");
            qb.push_bind(cond.value.as_i64().unwrap_or(0));
        }
        "approved_topic_count" => {
            qb.push("(SELECT COUNT(*) FROM community_topic ct WHERE ct.user_id = u.id AND ct.status = 'approved') >= ");
            qb.push_bind(cond.value.as_i64().unwrap_or(0));
        }
        "exchange_order_count" => {
            qb.push("(SELECT COUNT(*) FROM exchange_order eo WHERE eo.user_id = u.id AND eo.status = 'completed') >= ");
            qb.push_bind(cond.value.as_i64().unwrap_or(0));
        }
        "has_distributor_relation" => {
            if cond.value.as_bool() == Some(true) {
                qb.push("EXISTS(SELECT 1 FROM distributor_relation dr WHERE dr.user_id = u.id)");
            } else {
                qb.push(
                    "NOT EXISTS(SELECT 1 FROM distributor_relation dr WHERE dr.user_id = u.id)",
                );
            }
        }
        "registered_days" => {
            let days = cond.value.as_i64().unwrap_or(1) as i32;
            let cmp = if cond.op == "gte" { " >= " } else { " < " };
            qb.push("(((");
            qb.push_bind(now);
            qb.push(" AT TIME ZONE 'Asia/Shanghai')::date - (u.registered_at AT TIME ZONE 'Asia/Shanghai')::date) ");
            qb.push(cmp);
            qb.push_bind(days);
            qb.push(")");
        }
        _ => {
            // 规则入库前已由白名单严格校验；此处兜底永假条件，绝不拼接未校验字段名。
            qb.push("FALSE");
        }
    }
}

struct MemberLogBatch<'a> {
    tag_id: i64,
    action: &'a str,
    source: &'a str,
    operator_id: Option<i64>,
    operator_name: &'a str,
    reason: Option<&'a str>,
    at: DateTime<Utc>,
}

async fn write_member_logs_bulk(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    batch: &MemberLogBatch<'_>,
    user_ids: &[i64],
) -> Result<(), sqlx::Error> {
    if user_ids.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO user_tag_member_log \
         (tag_id, user_id, action, source, operator_id, operator_name, reason, created_at) \
         SELECT $1, u, $2, $3, $4, $5, $6, $7 FROM unnest($8::bigint[]) AS u",
    )
    .bind(batch.tag_id)
    .bind(batch.action)
    .bind(batch.source)
    .bind(batch.operator_id)
    .bind(batch.operator_name.chars().take(32).collect::<String>())
    .bind(batch.reason)
    .bind(batch.at)
    .bind(user_ids)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn refresh_tag_member_count(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    tag_id: i64,
    at: DateTime<Utc>,
) -> Result<i64, sqlx::Error> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_tag_member WHERE tag_id = $1")
        .bind(tag_id)
        .fetch_one(&mut **tx)
        .await?;
    sqlx::query("UPDATE user_tag SET member_count = $2, updated_at = $3 WHERE id = $1")
        .bind(tag_id)
        .bind(count as i32)
        .bind(at)
        .execute(&mut **tx)
        .await?;
    Ok(count)
}

pub struct TagService {
    pool: PgPool,
    clock: Arc<dyn Clock>,
    coupon_refs: Arc<dyn CouponTagReferenceGateway>,
}

pub struct TagServiceDeps {
    pub pool: PgPool,
    pub clock: Arc<dyn Clock>,
    pub coupon_refs: Arc<dyn CouponTagReferenceGateway>,
}

impl TagService {
    pub fn new(deps: TagServiceDeps) -> Self {
        Self {
            pool: deps.pool,
            clock: deps.clock,
            coupon_refs: deps.coupon_refs,
        }
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    async fn ensure_perm(
        &self,
        actor: &TagActor,
        perm: &str,
        action: &str,
        object_type: &str,
        object_id: Option<i64>,
        meta: &RequestMeta,
    ) -> Result<(), AppError> {
        if actor.has(perm) {
            return Ok(());
        }
        let audit_res: Result<(), sqlx::Error> = async {
            let mut conn = self.pool.acquire().await?;
            insert_op_log(
                &mut conn,
                actor,
                action,
                object_type,
                object_id,
                None,
                None,
                0,
                Some("FORBIDDEN"),
                meta,
            )
            .await?;
            Ok(())
        }
        .await;
        if let Err(err) = audit_res {
            tracing::error!(error = %err, "failed to persist tag permission denied audit log");
        }
        Err(AppError::forbidden())
    }

    async fn log_failure(
        &self,
        actor: &TagActor,
        action: &str,
        target: (&str, Option<i64>),
        error_code: &str,
        after: Value,
        meta: &RequestMeta,
    ) {
        let (object_type, object_id) = target;
        let res: Result<(), sqlx::Error> = async {
            let mut conn = self.pool.acquire().await?;
            insert_op_log(
                &mut conn,
                actor,
                action,
                object_type,
                object_id,
                None,
                Some(after),
                0,
                Some(error_code),
                meta,
            )
            .await?;
            Ok(())
        }
        .await;
        if let Err(err) = res {
            tracing::error!(error = ?err, "failed to persist tag business failure audit log");
        }
    }

    // 保留内部错误详情 String 供重试失败记录落库与排障（不暴露给客户端 AppError），避免丢失根因信息。
    #[allow(clippy::result_large_err)]
    async fn recalculate_tag_full_once(
        &self,
        tag_id: i64,
        trigger: &str,
    ) -> Result<TagRunOutcome, (AppError, String)> {
        let now = now_utc(&self.clock);
        let mut tx = self.pool.begin().await.map_err(db_err)?;

        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(recalc_lock_key(tag_id))
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;

        let meta = fetch_meta(&mut tx, tag_id, true)
            .await
            .map_err(db_err)?
            .ok_or_else(|| (tag_not_found(), "tag not found".to_string()))?;
        if meta.deleted_at.is_some() {
            return Err((tag_not_found(), "tag deleted".to_string()));
        }
        if meta.layer == TAG_LAYER_MANUAL {
            return Err((
                AppError::bad_request("TAG_AUTO_READONLY", "手工标签不支持自动规则重算"),
                "manual tag recalc".to_string(),
            ));
        }
        if meta.status != TAG_STATUS_ENABLED {
            let mc = meta.member_count as i64;
            tx.rollback().await.map_err(db_err)?;
            return Ok(TagRunOutcome {
                tag_id,
                status: "skipped".to_string(),
                scanned: 0,
                added: 0,
                removed: 0,
                member_count: mc,
            });
        }

        let rule_json = meta.rule_json.clone().ok_or_else(|| {
            (
                AppError::bad_request("TAG_RULE_REQUIRED", "自动规则缺失"),
                "rule missing".to_string(),
            )
        })?;
        let rule: TagRule = serde_json::from_value(rule_json).map_err(|e| {
            (
                AppError::bad_request("TAG_RULE_INVALID", "存储的规则结构非法"),
                e.to_string(),
            )
        })?;
        validate_rule_for_layer(&meta.layer, &rule)
            .map_err(|e| (e, "rule validation failed".to_string()))?;

        let scanned: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM \"user\"")
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;

        // 1) 命中新增：排除任何已存在成员（PK (user_id, tag_id) 冲突跳过 -> 手动/合并来源自然保留）
        let mut add_qb = QueryBuilder::<Postgres>::new(
            "INSERT INTO user_tag_member (user_id, tag_id, source, matched_at, rule_version, created_at, updated_at) SELECT u.id, ",
        );
        add_qb.push_bind(tag_id);
        add_qb.push(", 'auto', ");
        add_qb.push_bind(now);
        add_qb.push(", ");
        add_qb.push_bind(meta.rule_version);
        add_qb.push(", ");
        add_qb.push_bind(now);
        add_qb.push(", ");
        add_qb.push_bind(now);
        add_qb.push(" FROM \"user\" u WHERE ");
        push_rule_where(&mut add_qb, &rule, now);
        add_qb.push(" ON CONFLICT (user_id, tag_id) DO NOTHING RETURNING user_id");
        let added_ids: Vec<i64> = add_qb
            .build_query_scalar::<i64>()
            .fetch_all(&mut *tx)
            .await
            .map_err(db_err)?;

        write_member_logs_bulk(
            &mut tx,
            &MemberLogBatch {
                tag_id,
                action: "add",
                source: TAG_MEMBER_SOURCE_AUTO,
                operator_id: None,
                operator_name: "系统自动",
                reason: None,
                at: now,
            },
            &added_ids,
        )
        .await
        .map_err(db_err)?;

        // 2) 取消不再命中：只删 source='auto'（手动优先 / 合并来源保留）
        let mut del_qb = QueryBuilder::<Postgres>::new(
            "WITH del AS (DELETE FROM user_tag_member m WHERE m.tag_id = ",
        );
        del_qb.push_bind(tag_id);
        del_qb.push(" AND m.source = 'auto' AND NOT EXISTS (SELECT 1 FROM \"user\" u WHERE u.id = m.user_id AND (");
        push_rule_where(&mut del_qb, &rule, now);
        del_qb.push(")) RETURNING m.user_id) SELECT user_id FROM del");
        let removed_ids: Vec<i64> = del_qb
            .build_query_scalar::<i64>()
            .fetch_all(&mut *tx)
            .await
            .map_err(db_err)?;

        write_member_logs_bulk(
            &mut tx,
            &MemberLogBatch {
                tag_id,
                action: "remove",
                source: TAG_MEMBER_SOURCE_AUTO,
                operator_id: None,
                operator_name: "系统自动",
                reason: None,
                at: now,
            },
            &removed_ids,
        )
        .await
        .map_err(db_err)?;

        // 3) 回写精确计数、运行状态与运行记录（与成员变更同一事务提交）
        let mc: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_tag_member WHERE tag_id = $1")
            .bind(tag_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
        sqlx::query(
            "UPDATE user_tag SET member_count = $2, last_run_at = $3, last_run_status = 'success', updated_at = $3 WHERE id = $1",
        )
        .bind(tag_id)
        .bind(mc as i32)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;

        sqlx::query(
            "INSERT INTO user_tag_rule_run (tag_id, \"trigger\", status, scanned, added, removed, error, started_at, finished_at, created_at) \
             VALUES ($1, $2, 'success', $3, $4, $5, NULL, $6, $6, $6)",
        )
        .bind(tag_id)
        .bind(trigger)
        .bind(scanned as i32)
        .bind(added_ids.len() as i32)
        .bind(removed_ids.len() as i32)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;

        tx.commit().await.map_err(db_err)?;
        Ok(TagRunOutcome {
            tag_id,
            status: "success".to_string(),
            scanned,
            added: added_ids.len() as i64,
            removed: removed_ids.len() as i64,
            member_count: mc,
        })
    }

    // 保留内部错误详情 String 供失败重试落库与告警日志定位根因（对外仍只返回 AppError），避免丢失排障信息。
    #[allow(clippy::result_large_err)]
    async fn recalc_for_user_once(
        &self,
        tag_id: i64,
        user_id: i64,
        trigger: &str,
    ) -> Result<(TagRunOutcome, i64), (AppError, String)> {
        let now = now_utc(&self.clock);
        let mut tx = self.pool.begin().await.map_err(db_err)?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(recalc_lock_key(tag_id))
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;

        let meta = fetch_meta(&mut tx, tag_id, true)
            .await
            .map_err(db_err)?
            .ok_or_else(|| (tag_not_found(), "tag not found".to_string()))?;
        if meta.deleted_at.is_some()
            || meta.layer == TAG_LAYER_MANUAL
            || meta.status != TAG_STATUS_ENABLED
        {
            let mc = meta.member_count as i64;
            tx.rollback().await.map_err(db_err)?;
            return Ok((
                TagRunOutcome {
                    tag_id,
                    status: "skipped".to_string(),
                    scanned: 0,
                    added: 0,
                    removed: 0,
                    member_count: mc,
                },
                0,
            ));
        }
        let rule: TagRule = serde_json::from_value(meta.rule_json.clone().unwrap_or(Value::Null))
            .map_err(|e| {
            (
                AppError::bad_request("TAG_RULE_INVALID", "存储的规则结构非法"),
                e.to_string(),
            )
        })?;
        validate_rule_for_layer(&meta.layer, &rule)
            .map_err(|e| (e, "rule validation failed".to_string()))?;

        let mut exists_qb =
            QueryBuilder::<Postgres>::new("SELECT EXISTS(SELECT 1 FROM \"user\" u WHERE u.id = ");
        exists_qb.push_bind(user_id);
        exists_qb.push(" AND (");
        push_rule_where(&mut exists_qb, &rule, now);
        exists_qb.push("))");
        let matched: bool = exists_qb
            .build_query_scalar::<bool>()
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;

        let mut added = 0_i64;
        let mut removed = 0_i64;
        if matched {
            let ins: Option<i64> = sqlx::query_scalar(
                "INSERT INTO user_tag_member (user_id, tag_id, source, matched_at, rule_version, created_at, updated_at) \
                 VALUES ($1, $2, 'auto', $3, $4, $3, $3) ON CONFLICT (user_id, tag_id) DO NOTHING RETURNING user_id",
            )
            .bind(user_id)
            .bind(tag_id)
            .bind(now)
            .bind(meta.rule_version)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
            if ins.is_some() {
                added = 1;
            }
        } else {
            let del: Option<i64> = sqlx::query_scalar(
                "DELETE FROM user_tag_member WHERE tag_id = $1 AND user_id = $2 AND source = 'auto' RETURNING user_id",
            )
            .bind(tag_id)
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
            if del.is_some() {
                removed = 1;
            }
        }

        if added > 0 {
            write_member_logs_bulk(
                &mut tx,
                &MemberLogBatch {
                    tag_id,
                    action: "add",
                    source: TAG_MEMBER_SOURCE_AUTO,
                    operator_id: None,
                    operator_name: "系统自动",
                    reason: None,
                    at: now,
                },
                &[user_id],
            )
            .await
            .map_err(db_err)?;
        }
        if removed > 0 {
            write_member_logs_bulk(
                &mut tx,
                &MemberLogBatch {
                    tag_id,
                    action: "remove",
                    source: TAG_MEMBER_SOURCE_AUTO,
                    operator_id: None,
                    operator_name: "系统自动",
                    reason: None,
                    at: now,
                },
                &[user_id],
            )
            .await
            .map_err(db_err)?;
        }

        let mc: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_tag_member WHERE tag_id = $1")
            .bind(tag_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
        sqlx::query(
            "UPDATE user_tag SET member_count = $2, last_run_at = $3, last_run_status = 'success', updated_at = $3 WHERE id = $1",
        )
        .bind(tag_id)
        .bind(mc as i32)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;

        sqlx::query(
            "INSERT INTO user_tag_rule_run (tag_id, \"trigger\", status, scanned, added, removed, error, started_at, finished_at, created_at) \
             VALUES ($1, $2, 'success', 1, $3, $4, NULL, $5, $5, $5)",
        )
        .bind(tag_id)
        .bind(trigger)
        .bind(added as i32)
        .bind(removed as i32)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;

        tx.commit().await.map_err(db_err)?;
        Ok((
            TagRunOutcome {
                tag_id,
                status: "success".to_string(),
                scanned: 1,
                added,
                removed,
                member_count: mc,
            },
            added + removed,
        ))
    }

    async fn record_failed_run(
        &self,
        tag_id: i64,
        trigger: &str,
        detail: &str,
        mark_last_failed: bool,
        started: DateTime<Utc>,
        finished: DateTime<Utc>,
    ) -> Result<(), sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO user_tag_rule_run (tag_id, \"trigger\", status, scanned, added, removed, error, started_at, finished_at, created_at) \
             VALUES ($1, $2, 'failed', 0, 0, 0, $3, $4, $5, $5)",
        )
        .bind(tag_id)
        .bind(trigger)
        .bind(detail.chars().take(500).collect::<String>())
        .bind(started)
        .bind(finished)
        .execute(&mut *tx)
        .await?;
        if mark_last_failed {
            sqlx::query(
                "UPDATE user_tag SET last_run_status = 'failed', last_run_at = $2, updated_at = $2 WHERE id = $1",
            )
            .bind(tag_id)
            .bind(finished)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await
    }

    pub async fn recalculate_tag(
        &self,
        tag_id: i64,
        trigger: &str,
    ) -> Result<TagRunOutcome, AppError> {
        self.recalculate_tag_inner(tag_id, trigger).await
    }

    async fn recalculate_tag_inner(
        &self,
        tag_id: i64,
        trigger: &str,
    ) -> Result<TagRunOutcome, AppError> {
        if !matches!(trigger, "event" | "schedule" | "manual" | "rule_save") {
            return Err(AppError::validation("trigger", "非法的重算触发类型"));
        }
        let max_attempts = TAG_RULE_MAX_ATTEMPTS.max(1);
        for attempt in 1..=max_attempts {
            let started = now_utc(&self.clock);
            match self.recalculate_tag_full_once(tag_id, trigger).await {
                Ok(outcome) => return Ok(outcome),
                Err((err, detail)) => {
                    if !is_retryable(err.kind) {
                        return Err(err);
                    }
                    let last = attempt == max_attempts;
                    if let Err(db_e) = self
                        .record_failed_run(tag_id, trigger, &detail, last, started, Utc::now())
                        .await
                    {
                        tracing::error!(error = %db_e, tag_id, "failed to persist failed rule run row");
                    }
                    if last {
                        tracing::error!(
                            tag_id,
                            trigger,
                            attempts = max_attempts,
                            error = %detail,
                            "ALERT tag recalculation failed after retries"
                        );
                        let mc: i64 = sqlx::query_scalar(
                            "SELECT COALESCE(member_count, 0)::bigint FROM user_tag WHERE id = $1",
                        )
                        .bind(tag_id)
                        .fetch_optional(&self.pool)
                        .await
                        .ok()
                        .flatten()
                        .unwrap_or(0);
                        return Ok(TagRunOutcome {
                            tag_id,
                            status: "failed".to_string(),
                            scanned: 0,
                            added: 0,
                            removed: 0,
                            member_count: mc,
                        });
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
            }
        }
        unreachable!("max_attempts >= 1 loop always returns")
    }

    pub async fn run_daily_recalc(&self) -> Result<DailyTagRunReport, AppError> {
        let tag_ids: Vec<i64> = sqlx::query_scalar(
            "SELECT id FROM user_tag WHERE deleted_at IS NULL AND status = 'enabled' AND layer <> 'manual' ORDER BY id ASC",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(db_only)?;
        let mut report = DailyTagRunReport {
            tags_total: tag_ids.len(),
            ..Default::default()
        };
        for tag_id in tag_ids {
            match self.recalculate_tag_inner(tag_id, "schedule").await {
                Ok(outcome) if outcome.status == "success" || outcome.status == "skipped" => {
                    report.succeeded += 1;
                }
                Ok(_) => report.failed += 1,
                Err(err) => {
                    report.failed += 1;
                    tracing::error!(tag_id, code = %err.code, "daily tag recalc skipped failed tag");
                }
            }
        }
        Ok(report)
    }

    pub async fn recalculate_user_tags(
        &self,
        user_id: i64,
        trigger: &str,
    ) -> Result<usize, AppError> {
        if !matches!(trigger, "event" | "schedule" | "manual" | "rule_save") {
            return Err(AppError::validation("trigger", "非法的重算触发类型"));
        }
        let user_exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM \"user\" WHERE id = $1)")
                .bind(user_id)
                .fetch_one(&self.pool)
                .await
                .map_err(db_only)?;
        if !user_exists {
            return Err(user_not_found());
        }
        let tag_ids: Vec<i64> = sqlx::query_scalar(
            "SELECT id FROM user_tag WHERE deleted_at IS NULL AND status = 'enabled' AND layer <> 'manual' ORDER BY id ASC",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(db_only)?;

        let mut changed_tags = 0_usize;
        for tag_id in tag_ids {
            let max_attempts = TAG_RULE_MAX_ATTEMPTS.max(1);
            for attempt in 1..=max_attempts {
                match self.recalc_for_user_once(tag_id, user_id, trigger).await {
                    Ok((outcome, changed)) => {
                        if outcome.status == "success" && changed > 0 {
                            changed_tags += 1;
                        }
                        break;
                    }
                    Err((err, detail)) => {
                        if !is_retryable(err.kind) {
                            return Err(err);
                        }
                        if attempt == max_attempts {
                            let _ = self
                                .record_failed_run(
                                    tag_id,
                                    trigger,
                                    &detail,
                                    true,
                                    now_utc(&self.clock),
                                    Utc::now(),
                                )
                                .await;
                            tracing::error!(tag_id, user_id, error = %detail, "ALERT user tag recalculation failed");
                        } else {
                            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                        }
                    }
                }
            }
        }
        Ok(changed_tags)
    }

    pub async fn admin_list_tags(
        &self,
        actor: &TagActor,
        query: TagListQuery,
        meta: &RequestMeta,
    ) -> Result<TagListResponse, AppError> {
        self.ensure_perm(actor, PERM_TAG_READ, "tag.read", "user_tag", None, meta)
            .await?;
        let layer = query
            .layer
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if let Some(l) = &layer {
            validate_layer(l)?;
        }
        let status = query
            .status
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if let Some(s) = &status {
            if !matches!(s.as_str(), "enabled" | "disabled" | "merged") {
                return Err(AppError::validation(
                    "status",
                    "状态须为 enabled/disabled/merged",
                ));
            }
        }
        let keyword = query
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let (page, page_size, offset) = validate_page(query.page, query.page_size);

        let where_sql = " FROM user_tag t WHERE t.deleted_at IS NULL \
             AND ($1::text IS NULL OR t.layer = $1) \
             AND ($2::text IS NULL OR t.status = $2) \
             AND ($3::text IS NULL OR t.name ILIKE '%' || $3 || '%')";
        let total: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*){where_sql}"))
            .bind(&layer)
            .bind(&status)
            .bind(&keyword)
            .fetch_one(&self.pool)
            .await
            .map_err(db_only)?;
        let items_sql =
            format!("SELECT {TAG_SELECT_COLS}{where_sql} ORDER BY t.id DESC LIMIT $4 OFFSET $5");
        let rows: Vec<TagRow> = sqlx::query_as(&items_sql)
            .bind(&layer)
            .bind(&status)
            .bind(&keyword)
            .bind(page_size as i64)
            .bind(offset)
            .fetch_all(&self.pool)
            .await
            .map_err(db_only)?;

        let stats_row = sqlx::query(
            "SELECT COUNT(*)::bigint AS total, \
             COUNT(*) FILTER (WHERE status = 'enabled')::bigint AS enabled, \
             COUNT(*) FILTER (WHERE layer <> 'manual')::bigint AS auto, \
             COUNT(*) FILTER (WHERE layer = 'manual')::bigint AS manual, \
             (SELECT COUNT(DISTINCT m.user_id) FROM user_tag_member m JOIN user_tag t ON t.id = m.tag_id \
              WHERE t.deleted_at IS NULL AND t.status <> 'merged')::bigint AS covered_users \
             FROM user_tag WHERE deleted_at IS NULL",
        )
        .fetch_one(&self.pool)
        .await
        .map_err(db_only)?;

        Ok(TagListResponse {
            items: rows.into_iter().map(TagRow::into_detail).collect(),
            total,
            page,
            page_size,
            stats: TagListStats {
                total: stats_row.get::<i64, _>("total"),
                enabled: stats_row.get::<i64, _>("enabled"),
                auto: stats_row.get::<i64, _>("auto"),
                manual: stats_row.get::<i64, _>("manual"),
                covered_users: stats_row.get::<i64, _>("covered_users"),
            },
        })
    }

    pub async fn admin_create_tag(
        &self,
        actor: &TagActor,
        req: TagCreateRequest,
        meta: &RequestMeta,
    ) -> Result<TagDetail, AppError> {
        self.ensure_perm(actor, PERM_TAG_MANAGE, "tag.create", "user_tag", None, meta)
            .await?;
        let result = self.create_tag_inner(actor, &req, meta).await;
        if let Err(e) = &result {
            if matches!(
                e.kind,
                ErrorKind::BadRequest | ErrorKind::Conflict | ErrorKind::NotFound
            ) {
                self.log_failure(
                    actor,
                    "tag.create",
                    ("user_tag", None),
                    &e.code,
                    json!({"fields": ["name", "layer", "description", "status"]}),
                    meta,
                )
                .await;
            }
        }
        result
    }

    async fn create_tag_inner(
        &self,
        actor: &TagActor,
        req: &TagCreateRequest,
        meta: &RequestMeta,
    ) -> Result<TagDetail, AppError> {
        validate_layer(&req.layer)?;
        let name = normalize_tag_name(&req.name)?;
        let description = normalize_description(req.description.as_deref())?;
        let status = req.status.as_deref().unwrap_or(TAG_STATUS_ENABLED);
        if status != TAG_STATUS_ENABLED && status != TAG_STATUS_DISABLED {
            return Err(AppError::bad_request(
                "TAG_STATUS_INVALID",
                "创建状态仅支持 enabled 或 disabled",
            )
            .with_field("status"));
        }
        let (rule_json, rule_version) = if req.layer == TAG_LAYER_MANUAL {
            if let Some(rule) = &req.rule {
                validate_rule_for_layer(&req.layer, rule)?;
            }
            (None, 1_i32)
        } else {
            let Some(rule) = &req.rule else {
                return Err(AppError::bad_request(
                    "TAG_RULE_REQUIRED",
                    "交易/行为/来源标签必须配置自动规则",
                )
                .with_field("rule"));
            };
            validate_rule_for_layer(&req.layer, rule)?;
            let v = serde_json::to_value(rule).map_err(|_| AppError::internal("规则序列化失败"))?;
            (Some(v), 1_i32)
        };

        let now = now_utc(&self.clock);
        let mut tx = self.pool.begin().await.map_err(db_only)?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(TAG_METADATA_LOCK_KEY)
            .execute(&mut *tx)
            .await
            .map_err(db_only)?;

        let current_total: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM user_tag WHERE deleted_at IS NULL")
                .fetch_one(&mut *tx)
                .await
                .map_err(db_only)?;
        if current_total >= TAG_MAX_TOTAL {
            return Err(AppError::conflict(
                "TAG_LIMIT_EXCEEDED",
                "标签总数已达上限 100（含停用，不含已删除）",
            )
            .with_details(json!({"limit": TAG_MAX_TOTAL, "current_count": current_total})));
        }

        let dup: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM user_tag WHERE lower(name) = lower($1) AND deleted_at IS NULL)",
        )
        .bind(&name)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_only)?;
        if dup {
            return Err(AppError::conflict(
                "TAG_NAME_DUPLICATE",
                "标签名称已存在（未删除标签全局唯一）",
            )
            .with_field("name"));
        }

        let tag_id: i64 = sqlx::query_scalar(
            "INSERT INTO user_tag (name, layer, description, rule_json, rule_version, status, member_count, created_by, updated_by, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6, 0, $7, $7, $8, $8) RETURNING id",
        )
        .bind(&name)
        .bind(&req.layer)
        .bind(&description)
        .bind(&rule_json)
        .bind(rule_version)
        .bind(status)
        .bind(actor.operator_id)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_only)?;

        let mut fields = vec!["name", "layer", "description", "status"];
        if rule_json.is_some() {
            fields.push("rule_json");
        }
        insert_op_log(
            &mut tx,
            actor,
            "tag.create",
            "user_tag",
            Some(tag_id),
            None,
            Some(json!({
                "fields": fields,
                "layer": req.layer,
                "status": status,
                "rule_version": rule_version,
                "member_count": 0,
            })),
            1,
            None,
            meta,
        )
        .await
        .map_err(db_only)?;
        tx.commit().await.map_err(db_only)?;

        if status == TAG_STATUS_ENABLED && is_auto_layer(&req.layer) {
            let _ = self.recalculate_tag_inner(tag_id, "rule_save").await?;
        }

        fetch_detail_row(&self.pool, tag_id, false)
            .await
            .map_err(db_only)?
            .map(TagRow::into_detail)
            .ok_or_else(tag_not_found)
    }

    pub async fn admin_get_tag(
        &self,
        actor: &TagActor,
        tag_id: i64,
        meta: &RequestMeta,
    ) -> Result<TagDetail, AppError> {
        self.ensure_perm(
            actor,
            PERM_TAG_READ,
            "tag.read",
            "user_tag",
            Some(tag_id),
            meta,
        )
        .await?;
        fetch_detail_row(&self.pool, tag_id, false)
            .await
            .map_err(db_only)?
            .map(TagRow::into_detail)
            .ok_or_else(tag_not_found)
    }

    pub async fn admin_update_tag(
        &self,
        actor: &TagActor,
        tag_id: i64,
        req: TagUpdateRequest,
        meta: &RequestMeta,
    ) -> Result<TagDetail, AppError> {
        let deny_action = match req.status.as_deref() {
            Some("disabled") => "tag.disable",
            Some("enabled") => "tag.enable",
            _ => "tag.update",
        };
        self.ensure_perm(
            actor,
            PERM_TAG_MANAGE,
            deny_action,
            "user_tag",
            Some(tag_id),
            meta,
        )
        .await?;
        let result = self.update_tag_inner(actor, tag_id, &req, meta).await;
        if let Err(e) = &result {
            if matches!(
                e.kind,
                ErrorKind::BadRequest | ErrorKind::Conflict | ErrorKind::NotFound
            ) {
                self.log_failure(
                    actor,
                    deny_action,
                    ("user_tag", Some(tag_id)),
                    &e.code,
                    json!({"fields": []}),
                    meta,
                )
                .await;
            }
        }
        result
    }

    async fn update_tag_inner(
        &self,
        actor: &TagActor,
        tag_id: i64,
        req: &TagUpdateRequest,
        meta: &RequestMeta,
    ) -> Result<TagDetail, AppError> {
        let now = now_utc(&self.clock);
        let mut tx = self.pool.begin().await.map_err(db_only)?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(TAG_METADATA_LOCK_KEY)
            .execute(&mut *tx)
            .await
            .map_err(db_only)?;

        let row = fetch_meta(&mut tx, tag_id, true)
            .await
            .map_err(db_only)?
            .filter(|r| r.deleted_at.is_none())
            .ok_or_else(tag_not_found)?;
        if row.status == TAG_STATUS_MERGED {
            return Err(tag_merged_conflict());
        }

        let full: TagRow = sqlx::query_as(&format!(
            "SELECT {TAG_SELECT_COLS} FROM user_tag t WHERE t.id = $1"
        ))
        .bind(tag_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_only)?;

        let new_name = match &req.name {
            Some(n) => normalize_tag_name(n)?,
            None => full.name.clone(),
        };
        if new_name.to_lowercase() != full.name.to_lowercase() {
            let dup: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM user_tag WHERE lower(name) = lower($1) AND deleted_at IS NULL AND id <> $2)",
            )
            .bind(&new_name)
            .bind(tag_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_only)?;
            if dup {
                return Err(AppError::conflict(
                    "TAG_NAME_DUPLICATE",
                    "标签名称已存在（未删除标签全局唯一）",
                )
                .with_field("name"));
            }
        }

        let new_desc = match &req.description {
            Some(d) => normalize_description(Some(d))?,
            None => full.description.clone(),
        };

        let mut new_rule_json = full.rule_json.clone();
        let mut new_rv = row.rule_version;
        let mut rule_changed = false;
        if let Some(rule) = &req.rule {
            if row.layer == TAG_LAYER_MANUAL {
                validate_rule_for_layer(&row.layer, rule)?;
            }
            validate_rule_for_layer(&row.layer, rule)?;
            let v = serde_json::to_value(rule).map_err(|_| AppError::internal("规则序列化失败"))?;
            if Some(&v) != full.rule_json.as_ref() {
                new_rule_json = Some(v);
                new_rv = row.rule_version + 1;
                rule_changed = true;
            }
        }

        let new_status = match &req.status {
            Some(s) => {
                if s != TAG_STATUS_ENABLED && s != TAG_STATUS_DISABLED {
                    return Err(AppError::bad_request(
                        "TAG_STATUS_INVALID",
                        "状态仅支持 enabled 或 disabled（已合并不可恢复）",
                    )
                    .with_field("status"));
                }
                s.clone()
            }
            None => row.status.clone(),
        };

        let mut changed_fields: Vec<&str> = Vec::new();
        if new_name != full.name {
            changed_fields.push("name");
        }
        if new_desc != full.description {
            changed_fields.push("description");
        }
        if rule_changed {
            changed_fields.push("rule_json");
        }
        if new_status != row.status {
            changed_fields.push("status");
        }

        sqlx::query(
            "UPDATE user_tag SET name = $2, description = $3, rule_json = $4, rule_version = $5, status = $6, updated_by = $7, updated_at = $8 WHERE id = $1",
        )
        .bind(tag_id)
        .bind(&new_name)
        .bind(&new_desc)
        .bind(&new_rule_json)
        .bind(new_rv)
        .bind(&new_status)
        .bind(actor.operator_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_only)?;

        let action = if new_status != row.status {
            if new_status == TAG_STATUS_DISABLED {
                "tag.disable"
            } else {
                "tag.enable"
            }
        } else {
            "tag.update"
        };
        let before_audit = json!({
            "changed_fields": &changed_fields,
            "status": row.status,
            "rule_version": row.rule_version,
            "member_count": row.member_count,
        });
        let after_audit = json!({
            "changed_fields": &changed_fields,
            "status": new_status,
            "rule_version": new_rv,
            "member_count": row.member_count,
        });
        insert_op_log(
            &mut tx,
            actor,
            action,
            "user_tag",
            Some(tag_id),
            Some(before_audit),
            Some(after_audit),
            1,
            None,
            meta,
        )
        .await
        .map_err(db_only)?;
        tx.commit().await.map_err(db_only)?;

        let re_enabled = row.status == TAG_STATUS_DISABLED && new_status == TAG_STATUS_ENABLED;
        if new_status == TAG_STATUS_ENABLED
            && is_auto_layer(&row.layer)
            && (rule_changed || re_enabled)
        {
            let _ = self.recalculate_tag_inner(tag_id, "rule_save").await?;
        }

        fetch_detail_row(&self.pool, tag_id, false)
            .await
            .map_err(db_only)?
            .map(TagRow::into_detail)
            .ok_or_else(tag_not_found)
    }

    pub async fn admin_delete_tag(
        &self,
        actor: &TagActor,
        tag_id: i64,
        meta: &RequestMeta,
    ) -> Result<TagDetail, AppError> {
        self.ensure_perm(
            actor,
            PERM_TAG_MANAGE,
            "tag.delete",
            "user_tag",
            Some(tag_id),
            meta,
        )
        .await?;
        let result = self.delete_tag_inner(actor, tag_id, meta).await;
        if let Err(e) = &result {
            if matches!(e.kind, ErrorKind::Conflict | ErrorKind::NotFound) {
                self.log_failure(
                    actor,
                    "tag.delete",
                    ("user_tag", Some(tag_id)),
                    &e.code,
                    json!({"deleted": false}),
                    meta,
                )
                .await;
            }
        }
        result
    }

    async fn delete_tag_inner(
        &self,
        actor: &TagActor,
        tag_id: i64,
        meta: &RequestMeta,
    ) -> Result<TagDetail, AppError> {
        let preview_meta = {
            let mut conn = self.pool.acquire().await.map_err(db_only)?;
            fetch_meta(&mut conn, tag_id, false)
                .await
                .map_err(db_only)?
        };
        let Some(pm) = preview_meta.filter(|r| r.deleted_at.is_none()) else {
            return Err(tag_not_found());
        };
        if pm.status == TAG_STATUS_MERGED {
            return Err(tag_merged_conflict());
        }
        // 外部/券引用检查在进入数据库事务与行锁之前执行（S05：不持锁等待外部调用）
        let refs = self.coupon_refs.referencing_templates(tag_id).await?;
        if !refs.is_empty() {
            return Err(tag_in_use_error(&refs));
        }

        let now = now_utc(&self.clock);
        let mut tx = self.pool.begin().await.map_err(db_only)?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(TAG_METADATA_LOCK_KEY)
            .execute(&mut *tx)
            .await
            .map_err(db_only)?;

        let row = fetch_meta(&mut tx, tag_id, true)
            .await
            .map_err(db_only)?
            .filter(|r| r.deleted_at.is_none())
            .ok_or_else(tag_not_found)?;
        if row.status == TAG_STATUS_MERGED {
            return Err(tag_merged_conflict());
        }

        let new_status = if row.status == TAG_STATUS_ENABLED {
            TAG_STATUS_DISABLED
        } else {
            row.status.as_str()
        };
        // 软删：成员与成员日志保留；自动标签同时停用规则；此后所有筛选/打标/展示均排除软删标签。
        sqlx::query(
            "UPDATE user_tag SET status = $2, deleted_at = $3, updated_by = $4, updated_at = $3 WHERE id = $1",
        )
        .bind(tag_id)
        .bind(new_status)
        .bind(now)
        .bind(actor.operator_id)
        .execute(&mut *tx)
        .await
        .map_err(db_only)?;

        insert_op_log(
            &mut tx,
            actor,
            "tag.delete",
            "user_tag",
            Some(tag_id),
            Some(json!({"status": row.status, "member_count": row.member_count})),
            Some(json!({"status": new_status, "deleted": true, "member_count": row.member_count})),
            1,
            None,
            meta,
        )
        .await
        .map_err(db_only)?;
        tx.commit().await.map_err(db_only)?;

        fetch_detail_row(&self.pool, tag_id, true)
            .await
            .map_err(db_only)?
            .map(TagRow::into_detail)
            .ok_or_else(tag_not_found)
    }

    pub async fn admin_recalculate_tag(
        &self,
        actor: &TagActor,
        tag_id: i64,
        meta: &RequestMeta,
    ) -> Result<TagDetail, AppError> {
        self.ensure_perm(
            actor,
            PERM_TAG_MANAGE,
            "tag.recalculate",
            "user_tag",
            Some(tag_id),
            meta,
        )
        .await?;
        let outcome = self.recalculate_tag_inner(tag_id, "manual").await?;
        let mut conn = self.pool.acquire().await.map_err(db_only)?;
        let ok = outcome.status == "success" || outcome.status == "skipped";
        insert_op_log(
            &mut conn,
            actor,
            "tag.recalculate",
            "user_tag",
            Some(tag_id),
            None,
            Some(json!({
                "run_status": outcome.status,
                "member_count": outcome.member_count,
                "added_count": outcome.added,
                "removed_count": outcome.removed,
            })),
            if ok { 1 } else { 0 },
            if ok { None } else { Some("TAG_RECALC_FAILED") },
            meta,
        )
        .await
        .map_err(db_only)?;
        drop(conn);

        fetch_detail_row(&self.pool, tag_id, false)
            .await
            .map_err(db_only)?
            .map(TagRow::into_detail)
            .ok_or_else(tag_not_found)
    }

    pub async fn admin_list_members(
        &self,
        actor: &TagActor,
        tag_id: i64,
        query: TagMemberQuery,
        meta: &RequestMeta,
    ) -> Result<TagMemberListResponse, AppError> {
        self.ensure_perm(
            actor,
            PERM_TAG_READ,
            "tag.read",
            "user_tag",
            Some(tag_id),
            meta,
        )
        .await?;
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM user_tag WHERE id = $1 AND deleted_at IS NULL)",
        )
        .bind(tag_id)
        .fetch_one(&self.pool)
        .await
        .map_err(db_only)?;
        if !exists {
            return Err(tag_not_found());
        }
        let source = query
            .source
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if let Some(s) = &source {
            if !matches!(s.as_str(), "auto" | "manual" | "merge") {
                return Err(AppError::validation(
                    "source",
                    "成员来源须为 auto/manual/merge",
                ));
            }
        }
        let keyword = query
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let (page, page_size, offset) = validate_page(query.page, query.page_size);

        #[derive(sqlx::FromRow)]
        struct MemberRow {
            user_id: i64,
            tag_id: i64,
            user_no: String,
            nickname: String,
            avatar_url: String,
            phone_masked: String,
            user_status: i16,
            source: String,
            matched_at: DateTime<Utc>,
            rule_version: Option<i32>,
            operator_id: Option<i64>,
            reason: Option<String>,
            created_at: DateTime<Utc>,
            updated_at: DateTime<Utc>,
        }

        let where_sql = " FROM user_tag_member m JOIN \"user\" u ON u.id = m.user_id \
            WHERE m.tag_id = $1 \
              AND ($2::text IS NULL OR m.source = $2) \
              AND ($3::text IS NULL OR u.user_no ILIKE '%' || $3 || '%' OR u.nickname ILIKE '%' || $3 || '%')";
        let total: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*){where_sql}"))
            .bind(tag_id)
            .bind(&source)
            .bind(&keyword)
            .fetch_one(&self.pool)
            .await
            .map_err(db_only)?;
        let list_sql = format!(
            "SELECT m.user_id, m.tag_id, u.user_no, u.nickname, u.avatar_url, u.phone_masked, u.status AS user_status, \
             m.source, m.matched_at, m.rule_version, m.operator_id, m.reason, m.created_at, m.updated_at{where_sql} \
             ORDER BY m.matched_at DESC, m.user_id DESC LIMIT $4 OFFSET $5"
        );
        let rows: Vec<MemberRow> = sqlx::query_as(&list_sql)
            .bind(tag_id)
            .bind(&source)
            .bind(&keyword)
            .bind(page_size as i64)
            .bind(offset)
            .fetch_all(&self.pool)
            .await
            .map_err(db_only)?;
        let items = rows
            .into_iter()
            .map(|r| TagMemberItem {
                user_id: r.user_id,
                tag_id: r.tag_id,
                user_no: r.user_no,
                nickname: r.nickname,
                avatar_url: shop_domain::user::synced_avatar_url(&r.avatar_url),
                phone_masked: r.phone_masked,
                user_status: r.user_status,
                source: r.source,
                matched_at: r.matched_at,
                rule_version: r.rule_version,
                operator_id: r.operator_id,
                reason: r.reason,
                created_at: r.created_at,
                updated_at: r.updated_at,
            })
            .collect();
        Ok(TagMemberListResponse {
            items,
            total,
            page,
            page_size,
        })
    }

    fn validate_merge_pair_rows(source: &TagMetaRow, target: &TagMetaRow) -> Result<(), AppError> {
        if source.deleted_at.is_some() || target.deleted_at.is_some() {
            return Err(tag_not_found());
        }
        if source.id == target.id {
            return Err(AppError::bad_request("TAG_MERGE_SELF", "不能与自身合并"));
        }
        if source.layer != target.layer {
            return Err(AppError::bad_request(
                "TAG_MERGE_LAYER_MISMATCH",
                "仅同层标签可合并（交易/行为/来源/手工各层内部）",
            )
            .with_details(json!({"source_layer": source.layer, "target_layer": target.layer})));
        }
        if source.status == TAG_STATUS_MERGED {
            return Err(tag_merged_conflict());
        }
        if source.status != TAG_STATUS_ENABLED {
            return Err(tag_disabled_error("源标签已停用，仅启用中的标签可合并"));
        }
        if target.status == TAG_STATUS_MERGED {
            return Err(tag_disabled_error("目标标签已合并，不可作为合并目标"));
        }
        if target.status != TAG_STATUS_ENABLED {
            return Err(tag_disabled_error("目标标签已停用，仅启用中的标签可合并"));
        }
        Ok(())
    }

    async fn merge_counts(
        conn: &mut PgConnection,
        source_id: i64,
        target_id: i64,
    ) -> Result<(i64, i64, i64), sqlx::Error> {
        let row = sqlx::query(
            "SELECT \
             (SELECT COUNT(*) FROM user_tag_member WHERE tag_id = $1)::bigint AS s_cnt, \
             (SELECT COUNT(*) FROM user_tag_member WHERE tag_id = $2)::bigint AS t_cnt, \
             (SELECT COUNT(*) FROM user_tag_member a JOIN user_tag_member b ON a.user_id = b.user_id \
              WHERE a.tag_id = $1 AND b.tag_id = $2)::bigint AS o_cnt",
        )
        .bind(source_id)
        .bind(target_id)
        .fetch_one(conn)
        .await?;
        Ok((
            row.get::<i64, _>("s_cnt"),
            row.get::<i64, _>("t_cnt"),
            row.get::<i64, _>("o_cnt"),
        ))
    }

    pub async fn admin_merge_preview(
        &self,
        actor: &TagActor,
        source_id: i64,
        target_id: i64,
        meta: &RequestMeta,
    ) -> Result<TagMergeResponse, AppError> {
        self.ensure_perm(
            actor,
            PERM_TAG_MANAGE,
            "tag.merge",
            "user_tag",
            Some(source_id),
            meta,
        )
        .await?;
        let mut conn = self.pool.acquire().await.map_err(db_only)?;
        let source = fetch_meta(&mut conn, source_id, false)
            .await
            .map_err(db_only)?
            .ok_or_else(tag_not_found)?;
        let target = fetch_meta(&mut conn, target_id, false)
            .await
            .map_err(db_only)?
            .ok_or_else(tag_not_found)?;
        Self::validate_merge_pair_rows(&source, &target)?;
        let refs = self.coupon_refs.referencing_templates(source_id).await?;
        if !refs.is_empty() {
            return Err(tag_in_use_error(&refs));
        }
        let (s_cnt, t_cnt, o_cnt) = Self::merge_counts(&mut conn, source_id, target_id)
            .await
            .map_err(db_only)?;
        let expected = s_cnt - o_cnt;
        Ok(TagMergeResponse {
            source_tag_id: source_id,
            target_tag_id: target_id,
            source_member_count: s_cnt,
            target_member_count: t_cnt,
            overlap_count: o_cnt,
            expected_new_count: expected,
            added_count: expected,
            target_member_count_after: t_cnt + expected,
            requires_confirmation: true,
            merged: false,
        })
    }

    pub async fn admin_merge_tags(
        &self,
        actor: &TagActor,
        source_id: i64,
        req: TagMergeRequest,
        meta: &RequestMeta,
    ) -> Result<TagMergeResponse, AppError> {
        self.ensure_perm(
            actor,
            PERM_TAG_MANAGE,
            "tag.merge",
            "user_tag",
            Some(source_id),
            meta,
        )
        .await?;
        let target_id = req
            .resolved_target_id()
            .ok_or_else(|| AppError::validation("target_tag_id", "合并目标标签必填"))?;
        if req.confirm != Some(true) {
            return self
                .admin_merge_preview(actor, source_id, target_id, meta)
                .await;
        }

        let result = self.merge_execute(actor, source_id, target_id, meta).await;
        if let Err(e) = &result {
            if matches!(e.kind, ErrorKind::BadRequest | ErrorKind::Conflict) {
                self.log_failure(
                    actor,
                    "tag.merge",
                    ("user_tag", Some(source_id)),
                    &e.code,
                    json!({"merged_into": target_id}),
                    meta,
                )
                .await;
            }
        }
        result
    }

    async fn merge_execute(
        &self,
        actor: &TagActor,
        source_id: i64,
        target_id: i64,
        meta: &RequestMeta,
    ) -> Result<TagMergeResponse, AppError> {
        if source_id == target_id {
            return Err(AppError::bad_request("TAG_MERGE_SELF", "不能与自身合并"));
        }
        // 先读一次做前置状态与引用校验（不持锁调用网关）
        let mut pre_conn = self.pool.acquire().await.map_err(db_only)?;
        let pre_source = fetch_meta(&mut pre_conn, source_id, false)
            .await
            .map_err(db_only)?
            .ok_or_else(tag_not_found)?;
        let pre_target = fetch_meta(&mut pre_conn, target_id, false)
            .await
            .map_err(db_only)?
            .ok_or_else(tag_not_found)?;
        Self::validate_merge_pair_rows(&pre_source, &pre_target)?;
        drop(pre_conn);

        let refs = self.coupon_refs.referencing_templates(source_id).await?;
        if !refs.is_empty() {
            return Err(tag_in_use_error(&refs));
        }

        let now = now_utc(&self.clock);
        let mut tx = self.pool.begin().await.map_err(db_only)?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(TAG_METADATA_LOCK_KEY)
            .execute(&mut *tx)
            .await
            .map_err(db_only)?;

        // 按 id 升序锁定源与目标行，避免双向合并死锁
        let mut sorted_ids = vec![source_id, target_id];
        sorted_ids.sort_unstable();
        let lock_sql = "SELECT id, layer, status, rule_json, rule_version, member_count, deleted_at FROM user_tag WHERE id = ANY($1) ORDER BY id FOR UPDATE";
        let locked: Vec<TagMetaRow> = sqlx::query_as(lock_sql)
            .bind(&sorted_ids)
            .fetch_all(&mut *tx)
            .await
            .map_err(db_only)?;
        let source = locked
            .iter()
            .find(|r| r.id == source_id)
            .ok_or_else(tag_not_found)?;
        let target = locked
            .iter()
            .find(|r| r.id == target_id)
            .ok_or_else(tag_not_found)?;
        Self::validate_merge_pair_rows(source, target)?;

        let (s_cnt, t_cnt, o_cnt) = Self::merge_counts(&mut tx, source_id, target_id)
            .await
            .map_err(db_only)?;

        // 并入目标：已存在不重复，新增成员 source='merge'（受自动重算保护），写 merge_in 日志
        let inserted_user_ids: Vec<i64> = sqlx::query_scalar(
            "INSERT INTO user_tag_member (user_id, tag_id, source, matched_at, rule_version, operator_id, created_at, updated_at) \
             SELECT m.user_id, $2, 'merge', $3, NULL, $4, $3, $3 \
             FROM user_tag_member m WHERE m.tag_id = $1 \
             ON CONFLICT (user_id, tag_id) DO NOTHING RETURNING user_id",
        )
        .bind(source_id)
        .bind(target_id)
        .bind(now)
        .bind(actor.operator_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_only)?;

        write_member_logs_bulk(
            &mut tx,
            &MemberLogBatch {
                tag_id: target_id,
                action: "merge_in",
                source: "merge",
                operator_id: Some(actor.operator_id),
                operator_name: &actor.operator_name,
                reason: Some(&format!("merge_from_tag_id: {source_id}")),
                at: now,
            },
            &inserted_user_ids,
        )
        .await
        .map_err(db_only)?;

        // 源成员行迁出删除，并为源记录 remove 日志（日志表只追加）
        sqlx::query(
            "WITH del AS (DELETE FROM user_tag_member WHERE tag_id = $1 RETURNING user_id, source) \
             INSERT INTO user_tag_member_log (tag_id, user_id, action, source, operator_id, operator_name, reason, created_at) \
             SELECT $1, user_id, 'remove', source, $2, $3, $4, $5 FROM del",
        )
        .bind(source_id)
        .bind(actor.operator_id)
        .bind(actor.operator_name.chars().take(32).collect::<String>())
        .bind(format!("merge_into_tag_id: {target_id}"))
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_only)?;

        let target_after: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM user_tag_member WHERE tag_id = $1")
                .bind(target_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(db_only)?;
        sqlx::query("UPDATE user_tag SET member_count = $2, updated_at = $3 WHERE id = $1")
            .bind(target_id)
            .bind(target_after as i32)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(db_only)?;

        sqlx::query(
            "UPDATE user_tag SET status = 'merged', merged_into = $2, member_count = 0, updated_by = $3, updated_at = $4 WHERE id = $1",
        )
        .bind(source_id)
        .bind(target_id)
        .bind(actor.operator_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_only)?;

        insert_op_log(
            &mut tx,
            actor,
            "tag.merge",
            "user_tag",
            Some(source_id),
            Some(json!({"status": source.status, "member_count": s_cnt})),
            Some(json!({
                "status": "merged",
                "merged_into": target_id,
                "member_count": 0,
                "added_count": inserted_user_ids.len() as i64,
                "target_member_count": target_after,
                "overlap_count": o_cnt,
            })),
            1,
            None,
            meta,
        )
        .await
        .map_err(db_only)?;
        tx.commit().await.map_err(db_only)?;

        Ok(TagMergeResponse {
            source_tag_id: source_id,
            target_tag_id: target_id,
            source_member_count: s_cnt,
            target_member_count: t_cnt,
            overlap_count: o_cnt,
            expected_new_count: s_cnt - o_cnt,
            added_count: inserted_user_ids.len() as i64,
            target_member_count_after: target_after,
            requires_confirmation: false,
            merged: true,
        })
    }

    fn validate_assign_tag_ids(raw: Vec<i64>) -> Result<Vec<i64>, AppError> {
        if raw.is_empty() || raw.iter().any(|id| *id <= 0) {
            return Err(AppError::validation(
                "tag_ids",
                "tag_ids 须为非空正整数数组",
            ));
        }
        let mut ids = raw;
        ids.sort_unstable();
        ids.dedup();
        if ids.len() > TAG_MAX_PER_USER as usize {
            return Err(
                AppError::validation("tag_ids", "单次打标标签数不能超过 20").with_field("tag_ids")
            );
        }
        Ok(ids)
    }

    async fn load_manual_tags_for_update(
        tx: &mut sqlx::Transaction<'_, Postgres>,
        tag_ids: &[i64],
        require_enabled: bool,
    ) -> Result<(), AppError> {
        let rows: Vec<TagMetaRow> = sqlx::query_as(
            "SELECT id, layer, status, rule_json, rule_version, member_count, deleted_at FROM user_tag WHERE id = ANY($1) ORDER BY id FOR UPDATE",
        )
        .bind(tag_ids)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_only)?;
        if rows.len() != tag_ids.len() {
            return Err(tag_not_found());
        }
        for r in &rows {
            if r.deleted_at.is_some() {
                return Err(tag_not_found());
            }
            if r.layer != TAG_LAYER_MANUAL {
                return Err(tag_auto_readonly());
            }
            if require_enabled && r.status != TAG_STATUS_ENABLED {
                return Err(tag_disabled_error("标签已停用或不可用，不能作为打标选择项"));
            }
        }
        Ok(())
    }

    async fn lock_users_for_update(
        tx: &mut sqlx::Transaction<'_, Postgres>,
        user_ids: &[i64],
    ) -> Result<(), AppError> {
        let rows: Vec<i64> =
            sqlx::query_scalar("SELECT id FROM \"user\" WHERE id = ANY($1) ORDER BY id FOR UPDATE")
                .bind(user_ids)
                .fetch_all(&mut **tx)
                .await
                .map_err(db_only)?;
        if rows.len() != user_ids.len() {
            return Err(user_not_found());
        }
        Ok(())
    }

    async fn assign_manual_inner(
        &self,
        actor: &TagActor,
        user_ids: &[i64],
        tag_ids: &[i64],
        reason: Option<&str>,
        is_batch: bool,
        meta: &RequestMeta,
    ) -> Result<(i64, i64, HashMap<i64, Vec<i64>>), AppError> {
        let now = now_utc(&self.clock);
        let mut tx = self.pool.begin().await.map_err(db_only)?;
        // 锁顺序：先 user_tag（按 id 升序），后 "user"（按 id 升序）；自动重算只锁 user_tag、不锁 "user"。
        Self::load_manual_tags_for_update(&mut tx, tag_ids, true).await?;
        Self::lock_users_for_update(&mut tx, user_ids).await?;

        let active_rows: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT m.user_id, m.tag_id FROM user_tag_member m \
             JOIN user_tag t ON t.id = m.tag_id \
             WHERE m.user_id = ANY($1) AND t.deleted_at IS NULL AND t.status <> 'merged'",
        )
        .bind(user_ids)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_only)?;
        let mut current_counts: HashMap<i64, i64> = HashMap::new();
        for (uid, _) in &active_rows {
            *current_counts.entry(*uid).or_insert(0) += 1;
        }

        let owned_requested: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT user_id, tag_id FROM user_tag_member WHERE user_id = ANY($1) AND tag_id = ANY($2)",
        )
        .bind(user_ids)
        .bind(tag_ids)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_only)?;
        let owned_set: HashSet<(i64, i64)> = owned_requested.into_iter().collect();

        let mut plan_u: Vec<i64> = Vec::new();
        let mut plan_t: Vec<i64> = Vec::new();
        for uid in user_ids {
            let mut new_for_user = Vec::new();
            for tid in tag_ids {
                if !owned_set.contains(&(*uid, *tid)) {
                    new_for_user.push(*tid);
                }
            }
            if new_for_user.is_empty() {
                continue;
            }
            let prev = current_counts.get(uid).copied().unwrap_or(0);
            if prev + new_for_user.len() as i64 > TAG_MAX_PER_USER {
                return Err(AppError::conflict(
                    "USER_TAG_LIMIT_EXCEEDED",
                    "单用户标签数量已达上限 20（自动与手工合计）",
                )
                .with_details(json!({
                    "user_id": *uid,
                    "current_count": prev,
                    "limit": TAG_MAX_PER_USER,
                })));
            }
            for tid in new_for_user {
                plan_u.push(*uid);
                plan_t.push(tid);
            }
        }

        let mut inserted_pairs: Vec<(i64, i64)> = Vec::new();
        if !plan_u.is_empty() {
            let inserted: Vec<(i64, i64)> = sqlx::query_as(
                "INSERT INTO user_tag_member (user_id, tag_id, source, matched_at, rule_version, operator_id, reason, created_at, updated_at) \
                 SELECT pairs.u, pairs.t, 'manual', $3, NULL, $4, $5, $3, $3 \
                 FROM unnest($1::bigint[], $2::bigint[]) AS pairs(u, t) \
                 ON CONFLICT (user_id, tag_id) DO NOTHING RETURNING user_id, tag_id",
            )
            .bind(&plan_u)
            .bind(&plan_t)
            .bind(now)
            .bind(actor.operator_id)
            .bind(reason)
            .fetch_all(&mut *tx)
            .await
            .map_err(db_only)?;
            inserted_pairs = inserted;
            inserted_pairs.sort_unstable();
        }

        // 每个受影响用户写成员日志（仅真实新增的成员）与操作日志
        let mut by_user: HashMap<i64, Vec<i64>> = HashMap::new();
        for (u, t) in &inserted_pairs {
            by_user.entry(*u).or_default().push(*t);
        }
        let mut affected_tag_ids: Vec<i64> = inserted_pairs.iter().map(|(_, t)| *t).collect();
        affected_tag_ids.sort_unstable();
        affected_tag_ids.dedup();

        for (uid, added_tids) in &by_user {
            sqlx::query(
                "INSERT INTO user_tag_member_log (tag_id, user_id, action, source, operator_id, operator_name, reason, created_at) \
                 SELECT t, $1, 'add', 'manual', $3, $4, $5, $6 FROM unnest($2::bigint[]) AS t",
            )
            .bind(*uid)
            .bind(added_tids)
            .bind(actor.operator_id)
            .bind(actor.operator_name.chars().take(32).collect::<String>())
            .bind(reason)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(db_only)?;

            let prev_count = current_counts.get(uid).copied().unwrap_or(0);
            insert_op_log(
                &mut tx,
                actor,
                "tag.assign",
                "user",
                Some(*uid),
                Some(json!({"tag_count": prev_count})),
                Some(json!({
                    "tag_ids": added_tids,
                    "added_count": added_tids.len(),
                    "tag_count": prev_count + added_tids.len() as i64,
                    "batch": is_batch,
                    "reason_recorded": reason.is_some(),
                })),
                1,
                None,
                meta,
            )
            .await
            .map_err(db_only)?;
        }

        for tid in &affected_tag_ids {
            refresh_tag_member_count(&mut tx, *tid, now)
                .await
                .map_err(db_only)?;
        }

        tx.commit().await.map_err(db_only)?;
        Ok((inserted_pairs.len() as i64, by_user.len() as i64, by_user))
    }

    pub async fn admin_assign_user_tags(
        &self,
        actor: &TagActor,
        user_id: i64,
        req: UserTagAssignRequest,
        meta: &RequestMeta,
    ) -> Result<UserTagMutationResponse, AppError> {
        self.ensure_perm(
            actor,
            PERM_TAG_ASSIGN,
            "tag.assign",
            "user",
            Some(user_id),
            meta,
        )
        .await?;
        let result = async {
            let tag_ids = Self::validate_assign_tag_ids(req.resolved_tag_ids())?;
            let reason = normalize_reason(req.reason.as_deref(), false)?;
            let (added_count, _, _) = self
                .assign_manual_inner(actor, &[user_id], &tag_ids, reason.as_deref(), false, meta)
                .await?;
            let mut map = load_user_tag_briefs(&self.pool, &[user_id])
                .await
                .map_err(db_only)?;
            let tags = map.remove(&user_id).unwrap_or_default();
            Ok::<UserTagMutationResponse, AppError>(UserTagMutationResponse {
                tag_count: tags.len() as i64,
                tags,
                added_count,
                removed_count: 0,
            })
        }
        .await;
        self.finish_single_mutation(result, actor, "tag.assign", user_id, meta)
            .await
    }

    pub async fn admin_batch_assign_tags(
        &self,
        actor: &TagActor,
        req: UserTagBatchAssignRequest,
        meta: &RequestMeta,
    ) -> Result<TagBatchAssignResponse, AppError> {
        self.ensure_perm(actor, PERM_TAG_ASSIGN, "tag.assign", "user_tag", None, meta)
            .await?;
        let tag_count_for_log = req.tag_ids.len();
        let result = async {
            let user_ids = push_sorted_unique(req.user_ids);
            if user_ids.is_empty() || user_ids.len() > 500 {
                return Err(AppError::validation("user_ids", "user_ids 数量须为 1–500"));
            }
            let tag_ids = Self::validate_assign_tag_ids(req.tag_ids)?;
            let reason = normalize_reason(req.reason.as_deref(), false)?;
            let (added_count, affected_users, _) = self
                .assign_manual_inner(actor, &user_ids, &tag_ids, reason.as_deref(), true, meta)
                .await?;
            let total_pairs = (user_ids.len() * tag_ids.len()) as i64;
            Ok(TagBatchAssignResponse {
                requested_user_count: user_ids.len() as i64,
                requested_tag_count: tag_ids.len() as i64,
                affected_user_count: affected_users,
                added_count,
                skipped_count: total_pairs - added_count,
            })
        }
        .await;
        if let Err(e) = &result {
            if matches!(
                e.kind,
                ErrorKind::BadRequest | ErrorKind::Conflict | ErrorKind::NotFound
            ) {
                self.log_failure(
                    actor,
                    "tag.assign",
                    ("user_tag", None),
                    &e.code,
                    json!({"tag_count": tag_count_for_log, "batch": true}),
                    meta,
                )
                .await;
            }
        }
        result
    }

    async fn finish_single_mutation(
        &self,
        result: Result<UserTagMutationResponse, AppError>,
        actor: &TagActor,
        action: &str,
        user_id: i64,
        meta: &RequestMeta,
    ) -> Result<UserTagMutationResponse, AppError> {
        if let Err(e) = &result {
            if matches!(
                e.kind,
                ErrorKind::BadRequest | ErrorKind::Conflict | ErrorKind::NotFound
            ) {
                self.log_failure(
                    actor,
                    action,
                    ("user", Some(user_id)),
                    &e.code,
                    json!({"tag_count": 0}),
                    meta,
                )
                .await;
            }
        }
        result
    }

    pub async fn admin_revoke_user_tags(
        &self,
        actor: &TagActor,
        user_id: i64,
        tag_ids: Vec<i64>,
        reason: Option<String>,
        meta: &RequestMeta,
    ) -> Result<UserTagMutationResponse, AppError> {
        self.ensure_perm(
            actor,
            PERM_TAG_ASSIGN,
            "tag.revoke",
            "user",
            Some(user_id),
            meta,
        )
        .await?;
        let result = self
            .revoke_inner(actor, user_id, tag_ids, reason, meta)
            .await;
        self.finish_single_mutation(result, actor, "tag.revoke", user_id, meta)
            .await
    }

    async fn revoke_inner(
        &self,
        actor: &TagActor,
        user_id: i64,
        tag_ids: Vec<i64>,
        reason: Option<String>,
        meta: &RequestMeta,
    ) -> Result<UserTagMutationResponse, AppError> {
        let tag_ids = Self::validate_assign_tag_ids(tag_ids)?;
        let reason = normalize_reason(reason.as_deref(), true)?;
        let now = now_utc(&self.clock);
        let mut tx = self.pool.begin().await.map_err(db_only)?;

        Self::load_manual_tags_for_update(&mut tx, &tag_ids, false).await?;
        Self::lock_users_for_update(&mut tx, &[user_id]).await?;

        let prev_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM user_tag_member m JOIN user_tag t ON t.id = m.tag_id \
             WHERE m.user_id = $1 AND t.deleted_at IS NULL AND t.status <> 'merged'",
        )
        .bind(user_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_only)?;

        let removed_tag_ids: Vec<i64> = sqlx::query_scalar(
            "DELETE FROM user_tag_member WHERE user_id = $1 AND tag_id = ANY($2) AND source <> 'auto' RETURNING tag_id",
        )
        .bind(user_id)
        .bind(&tag_ids)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_only)?;

        if !removed_tag_ids.is_empty() {
            let mut uids = vec![user_id; removed_tag_ids.len()];
            uids.sort_unstable();
            let mut tids = removed_tag_ids.clone();
            tids.sort_unstable();
            sqlx::query(
                "INSERT INTO user_tag_member_log (tag_id, user_id, action, source, operator_id, operator_name, reason, created_at) \
                 SELECT pairs.t, pairs.u, 'remove', 'manual', $3, $4, $5, $6 \
                 FROM unnest($1::bigint[], $2::bigint[]) AS pairs(t, u)",
            )
            .bind(&tids)
            .bind(&uids)
            .bind(actor.operator_id)
            .bind(actor.operator_name.chars().take(32).collect::<String>())
            .bind(&reason)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(db_only)?;

            for tid in &tids {
                refresh_tag_member_count(&mut tx, *tid, now)
                    .await
                    .map_err(db_only)?;
            }
        }

        let removed_count = removed_tag_ids.len() as i64;
        insert_op_log(
            &mut tx,
            actor,
            "tag.revoke",
            "user",
            Some(user_id),
            Some(json!({
                "tag_count": prev_count,
                "tag_ids": &removed_tag_ids,
                "reason_recorded": true,
            })),
            Some(json!({
                "removed_count": removed_count,
                "tag_count": prev_count - removed_count,
            })),
            1,
            None,
            meta,
        )
        .await
        .map_err(db_only)?;
        tx.commit().await.map_err(db_only)?;

        let mut map = load_user_tag_briefs(&self.pool, &[user_id])
            .await
            .map_err(db_only)?;
        let tags = map.remove(&user_id).unwrap_or_default();
        Ok(UserTagMutationResponse {
            tag_count: tags.len() as i64,
            tags,
            added_count: 0,
            removed_count,
        })
    }
}

/// 供 02 用户列表/详情批量读取标签摘要：排除软删与已合并源标签，按用户分组返回。
pub async fn load_user_tag_briefs(
    pool: &PgPool,
    user_ids: &[i64],
) -> Result<HashMap<i64, Vec<UserTagBrief>>, sqlx::Error> {
    let mut out: HashMap<i64, Vec<UserTagBrief>> = HashMap::new();
    if user_ids.is_empty() {
        return Ok(out);
    }
    #[derive(sqlx::FromRow)]
    struct BriefRow {
        user_id: i64,
        id: i64,
        name: String,
        layer: String,
        source: String,
        tag_status: String,
        matched_at: DateTime<Utc>,
    }
    let rows: Vec<BriefRow> = sqlx::query_as(
        "SELECT m.user_id, t.id, t.name, t.layer, m.source, t.status AS tag_status, m.matched_at \
         FROM user_tag_member m JOIN user_tag t ON t.id = m.tag_id \
         WHERE m.user_id = ANY($1) AND t.deleted_at IS NULL AND t.status <> 'merged' \
         ORDER BY t.id ASC",
    )
    .bind(user_ids)
    .fetch_all(pool)
    .await?;
    for r in rows {
        out.entry(r.user_id).or_default().push(UserTagBrief {
            id: r.id,
            name: r.name,
            layer: r.layer,
            source: r.source,
            status: r.tag_status,
            matched_at: r.matched_at,
        });
    }
    Ok(out)
}
