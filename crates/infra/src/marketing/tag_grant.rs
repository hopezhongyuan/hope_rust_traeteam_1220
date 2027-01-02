//! 10 营销扩展：按标签发券（TECH §42）。
//!
//! - 固定锁顺序：`coupon_template(FOR UPDATE)` → `coupon_tag_grant_batch(FOR UPDATE)` → `coupon_tag_grant_item / coupon_claim_counter`。
//! - 闸门单事务按 `eligible_count` 一次性条件预留预算（`issued_qty + n <= total_qty`），不足整批 `blocked`（不写明细、不动 `issued_qty`）。
//! - 预算预留后逐人发券不再超预算：跳过时同事务释放 1 个预留额度（`issued_qty - 1`、`budget_reserved - 1`）。
//! - 三层防重复：明细 `pending/failed -> 终态` 条件更新、`uk_coupon_tag_item_template_user(template_id, user_id)`、
//!   `coupon_instance` 存在性 + `coupon_claim_counter` 条件递增。
//! - 后台 worker 用会话级 `pg_try_advisory_lock` 互斥，专用连接 `close_on_drop` 兜底并显式 unlock + close；
//!   每块一个短事务并按主键游标（`user_id` 升序）推进，不自动启动补偿（重启不恢复，仅支持超 5 分钟心跳的人工重试回收）。

use std::sync::Arc;
use std::time::{Duration as StdDuration, Instant};

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use sqlx::{Connection, FromRow, PgConnection, PgPool, Postgres, Transaction};

use shop_domain::marketing::*;
use shop_domain::product::{AppError, Clock, OperationLogEntry, OperationLogGateway};
use shop_domain::settings::RequestMeta;
use shop_domain::tag::{CouponTagReferenceGateway, TagCouponReference, TAG_STATUS_ENABLED};
use shop_domain::time::format_beijing_datetime;

use super::coupon::increment_claim_counter;
use super::model::{CouponTemplateRow, TEMPLATE_COLUMNS};
use super::{truncate_chars, MarketingService};

const ITEM_FAILED_MESSAGE: &str = COUPON_TAG_ITEM_FAILED_MESSAGE;
const STALE_RUNNING_MINUTES: i64 = 5;
const WORKER_LOCK_RETRY_TIMEOUT_SECS: u64 = 30;
const WORKER_LOCK_RETRY_SLEEP_MS: u64 = 50;

// ---------------- 标签引用网关（删除 / 合并拦截 TAG_IN_USE） ----------------

pub struct SqlCouponTagReferenceGateway {
    pool: PgPool,
}

impl SqlCouponTagReferenceGateway {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl CouponTagReferenceGateway for SqlCouponTagReferenceGateway {
    async fn referencing_templates(
        &self,
        tag_id: i64,
    ) -> Result<Vec<TagCouponReference>, AppError> {
        // 含 blocked 批次：批次无删除接口且仍可重试，删除/合并标签会破坏其重试快照语义。
        let rows: Vec<(i64, String)> = sqlx::query_as(
            "SELECT DISTINCT b.template_id, t.name AS template_name \
             FROM coupon_tag_grant_batch b \
             JOIN coupon_template t ON t.id = b.template_id \
             WHERE b.tag_id = $1 ORDER BY b.template_id",
        )
        .bind(tag_id)
        .fetch_all(&self.pool)
        .await
        .map_err(MarketingService::db_error)?;
        Ok(rows
            .into_iter()
            .map(|(template_id, template_name)| TagCouponReference {
                template_id,
                template_name,
            })
            .collect())
    }
}

// ---------------- 查询行结构与 SQL 常量 ----------------

const BATCH_SELECT: &str = "SELECT b.id, b.template_id, t.name AS template_name, b.tag_id, b.tag_name, \
    b.status, b.idempotency_key, b.remark, \
    b.preview_member_count, b.preview_disabled_count, b.preview_missing_user_count, \
    b.preview_already_owned_count, b.preview_history_item_count, \
    b.preview_eligible_count, b.preview_remaining_qty, \
    b.snapshot_at, b.snapshot_member_count, b.snapshot_disabled_count, \
    b.snapshot_missing_user_count, b.snapshot_already_owned_count, b.snapshot_history_item_count, \
    b.snapshot_eligible_count, b.snapshot_remaining_qty, \
    b.total_count, b.granted_count, b.failed_count, b.skipped_count, b.budget_reserved, \
    b.block_reason_code, b.block_reason_message, b.last_error_code, b.last_error_message, \
    b.retry_count, b.created_by, b.created_by_name, b.created_at, b.started_at, b.finished_at, b.updated_at \
    FROM coupon_tag_grant_batch b JOIN coupon_template t ON t.id = b.template_id";

#[derive(Debug, Clone, FromRow)]
struct CouponTagBatchRow {
    id: i64,
    template_id: i64,
    template_name: String,
    tag_id: i64,
    tag_name: String,
    status: String,
    idempotency_key: String,
    remark: Option<String>,
    preview_member_count: i32,
    preview_disabled_count: i32,
    preview_missing_user_count: i32,
    preview_already_owned_count: i32,
    preview_history_item_count: i32,
    preview_eligible_count: i32,
    preview_remaining_qty: i32,
    snapshot_at: Option<DateTime<Utc>>,
    snapshot_member_count: i32,
    snapshot_disabled_count: i32,
    snapshot_missing_user_count: i32,
    snapshot_already_owned_count: i32,
    snapshot_history_item_count: i32,
    snapshot_eligible_count: i32,
    snapshot_remaining_qty: i32,
    total_count: i32,
    granted_count: i32,
    failed_count: i32,
    skipped_count: i32,
    budget_reserved: i32,
    block_reason_code: Option<String>,
    block_reason_message: Option<String>,
    last_error_code: Option<String>,
    last_error_message: Option<String>,
    retry_count: i32,
    created_by: i64,
    created_by_name: String,
    created_at: DateTime<Utc>,
    started_at: Option<DateTime<Utc>>,
    finished_at: Option<DateTime<Utc>>,
    updated_at: DateTime<Utc>,
}

impl CouponTagBatchRow {
    fn into_view(self, idempotent: bool) -> CouponTagBatchView {
        let preview = CouponTagBatchPreviewInfo {
            member_count: i64::from(self.preview_member_count),
            disabled_count: i64::from(self.preview_disabled_count),
            missing_user_count: i64::from(self.preview_missing_user_count),
            already_owned_count: i64::from(self.preview_already_owned_count),
            history_item_count: i64::from(self.preview_history_item_count),
            eligible_count: i64::from(self.preview_eligible_count),
            remaining_qty: i64::from(self.preview_remaining_qty),
            captured_at: self.created_at,
        };
        let snapshot = CouponTagBatchSnapshotInfo {
            captured_at: self.snapshot_at,
            member_count: i64::from(self.snapshot_member_count),
            disabled_count: i64::from(self.snapshot_disabled_count),
            missing_user_count: i64::from(self.snapshot_missing_user_count),
            already_owned_count: i64::from(self.snapshot_already_owned_count),
            history_item_count: i64::from(self.snapshot_history_item_count),
            eligible_count: i64::from(self.snapshot_eligible_count),
            remaining_qty: i64::from(self.snapshot_remaining_qty),
            budget_required: i64::from(self.snapshot_eligible_count),
            budget_reserved: i64::from(self.budget_reserved),
        };
        let delta = build_coupon_tag_delta(&preview, &snapshot);
        let total = i64::from(self.total_count);
        let granted = i64::from(self.granted_count);
        let failed = i64::from(self.failed_count);
        let skipped = i64::from(self.skipped_count);
        let processed = granted + failed + skipped;
        CouponTagBatchView {
            id: self.id,
            template_id: self.template_id,
            template_name: self.template_name,
            tag_id: self.tag_id,
            tag_name: self.tag_name,
            status: self.status,
            idempotency_key: self.idempotency_key,
            remark: self.remark,
            preview,
            snapshot,
            delta,
            counters: CouponTagBatchCountersView {
                total,
                processed,
                pending: (total - processed).max(0),
                granted,
                failed,
                skipped,
            },
            block_reason_code: self.block_reason_code,
            block_reason_message: self.block_reason_message,
            last_error_code: self.last_error_code,
            last_error_message: self.last_error_message,
            retry_count: self.retry_count,
            created_by: self.created_by,
            created_by_name: self.created_by_name,
            created_at: self.created_at,
            started_at: self.started_at,
            finished_at: self.finished_at,
            updated_at: self.updated_at,
            idempotent,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
struct TagMetaRow {
    name: String,
    layer: String,
    status: String,
    deleted_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, FromRow)]
struct MemberStatsRow {
    total_member_count: i64,
    disabled_user_count: i64,
    missing_user_count: i64,
    already_owned_count: i64,
    history_item_count: i64,
    eligible_count: i64,
}

#[derive(Debug, FromRow)]
struct SampleUserRow {
    user_id: i64,
    user_no: String,
    nickname: String,
}

#[derive(Debug, FromRow)]
struct ItemJoinedRow {
    id: i64,
    batch_id: i64,
    template_id: i64,
    user_id: i64,
    user_no: String,
    nickname: String,
    status: String,
    skip_reason: Option<String>,
    error_code: Option<String>,
    error_message: Option<String>,
    attempts: i32,
    instance_id: Option<i64>,
    grant_id: Option<i64>,
    created_at: DateTime<Utc>,
    processed_at: Option<DateTime<Utc>>,
    updated_at: DateTime<Utc>,
}

impl ItemJoinedRow {
    fn into_view(self) -> CouponTagItemView {
        CouponTagItemView {
            id: self.id,
            batch_id: self.batch_id,
            user_id: self.user_id,
            user_no: self.user_no,
            nickname: self.nickname,
            status: self.status,
            skip_reason: self.skip_reason,
            error_code: self.error_code,
            error_message: self.error_message,
            attempts: self.attempts,
            instance_id: self.instance_id,
            grant_id: self.grant_id,
            created_at: self.created_at,
            processed_at: self.processed_at,
            updated_at: self.updated_at,
        }
    }
}

const ITEM_SELECT: &str = "SELECT i.id, i.batch_id, i.template_id, i.user_id, \
    COALESCE(u.user_no, '') AS user_no, COALESCE(u.nickname, '') AS nickname, \
    i.status, i.skip_reason, i.error_code, i.error_message, i.attempts, \
    i.instance_id, i.grant_id, i.created_at, i.processed_at, i.updated_at \
    FROM coupon_tag_grant_item i LEFT JOIN \"user\" u ON u.id = i.user_id";

const STATS_SELECT: &str = "SELECT \
    COUNT(*) AS total_member_count, \
    COUNT(*) FILTER (WHERE u.id IS NOT NULL AND u.status <> 1) AS disabled_user_count, \
    COUNT(*) FILTER (WHERE u.id IS NULL) AS missing_user_count, \
    COUNT(*) FILTER ( \
        WHERE u.id IS NOT NULL AND u.status = 1 \
          AND (EXISTS (SELECT 1 FROM coupon_instance i WHERE i.template_id = $1 AND i.user_id = m.user_id) \
            OR EXISTS (SELECT 1 FROM coupon_tag_grant_item it WHERE it.template_id = $1 AND it.user_id = m.user_id AND it.status = 'granted')) \
    ) AS already_owned_count, \
    COUNT(*) FILTER ( \
        WHERE u.id IS NOT NULL AND u.status = 1 \
          AND NOT EXISTS (SELECT 1 FROM coupon_instance i WHERE i.template_id = $1 AND i.user_id = m.user_id) \
          AND NOT EXISTS (SELECT 1 FROM coupon_tag_grant_item it WHERE it.template_id = $1 AND it.user_id = m.user_id AND it.status = 'granted') \
          AND EXISTS (SELECT 1 FROM coupon_tag_grant_item it WHERE it.template_id = $1 AND it.user_id = m.user_id) \
    ) AS history_item_count, \
    COUNT(*) FILTER ( \
        WHERE u.id IS NOT NULL AND u.status = 1 \
          AND NOT EXISTS (SELECT 1 FROM coupon_instance i WHERE i.template_id = $1 AND i.user_id = m.user_id) \
          AND NOT EXISTS (SELECT 1 FROM coupon_tag_grant_item it WHERE it.template_id = $1 AND it.user_id = m.user_id) \
    ) AS eligible_count \
    FROM user_tag_member m LEFT JOIN \"user\" u ON u.id = m.user_id WHERE m.tag_id = $2";

// ---------------- 通用辅助函数 ----------------

async fn load_template_conn(
    conn: &mut PgConnection,
    id: i64,
    for_update: bool,
) -> Result<Option<CouponTemplateRow>, AppError> {
    let suffix = if for_update { " FOR UPDATE" } else { "" };
    sqlx::query_as::<_, CouponTemplateRow>(&format!(
        "SELECT {TEMPLATE_COLUMNS} FROM coupon_template WHERE id = $1{suffix}"
    ))
    .bind(id)
    .fetch_optional(conn)
    .await
    .map_err(MarketingService::db_error)
}

async fn fetch_tag_conn(
    conn: &mut PgConnection,
    tag_id: i64,
) -> Result<Option<TagMetaRow>, AppError> {
    sqlx::query_as::<_, TagMetaRow>(
        "SELECT name, layer, status, deleted_at FROM user_tag WHERE id = $1",
    )
    .bind(tag_id)
    .fetch_optional(conn)
    .await
    .map_err(MarketingService::db_error)
}

/// 标签不可作为发放对象时的 `(code, message)`；软删优先判 `TAG_NOT_FOUND`（软删时标签模块可能同步置 disabled）。
fn tag_block_reason(tag: &Option<TagMetaRow>) -> Option<(&'static str, &'static str)> {
    match tag {
        None => Some(("TAG_NOT_FOUND", "标签不存在或已删除")),
        Some(row) if row.deleted_at.is_some() => Some(("TAG_NOT_FOUND", "标签不存在或已删除")),
        Some(row) if row.status != TAG_STATUS_ENABLED => {
            Some(("TAG_DISABLED", "标签已停用或已合并，不能作为发放对象"))
        }
        Some(_) => None,
    }
}

fn tag_app_error(tag: &Option<TagMetaRow>) -> Option<AppError> {
    let (code, message) = tag_block_reason(tag)?;
    let mut err = if code == "TAG_NOT_FOUND" {
        AppError::not_found(code, message)
    } else {
        AppError::bad_request(code, message)
    };
    if code == "TAG_DISABLED" {
        if let Some(row) = tag {
            err = err.with_details(json!({ "tag_status": row.status }));
        }
    }
    Some(err)
}

fn template_expired(template: &CouponTemplateRow, now: DateTime<Utc>) -> bool {
    template.valid_type == COUPON_VALID_FIXED
        && template.valid_to.map(|to| to < now).unwrap_or(false)
}

async fn compute_member_stats(
    conn: &mut PgConnection,
    template_id: i64,
    tag_id: i64,
) -> Result<MemberStatsRow, AppError> {
    sqlx::query_as::<_, MemberStatsRow>(STATS_SELECT)
        .bind(template_id)
        .bind(tag_id)
        .fetch_one(conn)
        .await
        .map_err(MarketingService::db_error)
}

async fn load_batch_scoped(
    pool: &PgPool,
    template_id: i64,
    batch_id: i64,
) -> Result<CouponTagBatchRow, AppError> {
    sqlx::query_as::<_, CouponTagBatchRow>(&format!(
        "{BATCH_SELECT} WHERE b.id = $1 AND b.template_id = $2"
    ))
    .bind(batch_id)
    .bind(template_id)
    .fetch_optional(pool)
    .await
    .map_err(MarketingService::db_error)?
    .ok_or_else(batch_not_found)
}

async fn load_batch_for_update(
    tx: &mut Transaction<'_, Postgres>,
    template_id: i64,
    batch_id: i64,
) -> Result<CouponTagBatchRow, AppError> {
    sqlx::query_as::<_, CouponTagBatchRow>(&format!(
        "{BATCH_SELECT} WHERE b.id = $1 AND b.template_id = $2 FOR UPDATE OF b"
    ))
    .bind(batch_id)
    .bind(template_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(MarketingService::db_error)?
    .ok_or_else(batch_not_found)
}

fn batch_not_found() -> AppError {
    AppError::not_found("COUPON_TAG_BATCH_NOT_FOUND", "发券批次不存在")
}

fn parse_create_body(body: &Value) -> Result<(i64, String, Option<String>), AppError> {
    if !body.is_object() && !body.is_null() {
        return Err(AppError::validation("body", "请求体应为 JSON 对象"));
    }
    let tag_id = match body.get("tag_id") {
        Some(Value::Number(num)) => num
            .as_i64()
            .filter(|v| *v > 0)
            .ok_or_else(|| AppError::validation("tag_id", "tag_id 必须为正整数"))?,
        _ => return Err(AppError::validation("tag_id", "tag_id 必须为正整数")),
    };
    let key_raw = match body.get("idempotency_key") {
        None | Some(Value::Null) => {
            return Err(AppError::validation(
                "idempotency_key",
                "idempotency_key 必填，长度 1–64 字符",
            ));
        }
        Some(Value::String(s)) => s.trim(),
        Some(_) => {
            return Err(AppError::validation(
                "idempotency_key",
                "idempotency_key 必须为字符串",
            ));
        }
    };
    let key_chars = key_raw.chars().count();
    if key_chars == 0 || key_chars > 64 {
        return Err(AppError::validation(
            "idempotency_key",
            "idempotency_key trim 后长度应为 1–64 字符",
        ));
    }
    let remark = match body.get("remark") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                if trimmed.chars().count() > 200 {
                    return Err(AppError::validation(
                        "remark",
                        "备注 trim 后不能超过 200 字",
                    ));
                }
                Some(trimmed.to_string())
            }
        }
        Some(_) => return Err(AppError::validation("remark", "备注必须为字符串")),
    };
    Ok((tag_id, key_raw.to_string(), remark))
}

#[derive(Debug, Clone)]
struct ItemFilter {
    status: Option<String>,
    skip_reason: Option<String>,
    user_id: Option<i64>,
}

fn parse_item_filter(
    query: &CouponTagItemQuery,
    with_user_id: bool,
) -> Result<ItemFilter, AppError> {
    let status = clean_text(query.status.as_deref());
    if let Some(s) = &status {
        if !is_valid_coupon_tag_item_status(s) {
            return Err(AppError::validation(
                "status",
                "明细状态仅支持 pending / granted / failed / skipped",
            ));
        }
    }
    let skip_reason = clean_text(query.skip_reason.as_deref());
    if let Some(s) = &skip_reason {
        if !is_valid_coupon_tag_skip_reason(s) {
            return Err(AppError::validation(
                "skip_reason",
                "跳过原因仅支持 already_owned / limit_reached / user_missing",
            ));
        }
    }
    let user_id = if with_user_id {
        match query.user_id.as_deref() {
            None => None,
            Some(raw) => Some(coupon_tag_parse_positive_id(Some(raw), "user_id")?),
        }
    } else {
        None
    };
    Ok(ItemFilter {
        status,
        skip_reason,
        user_id,
    })
}

// ---------------- 闸门（调用方须已按 template → batch 顺序加行锁） ----------------

enum GateOutcome {
    Started,
    Blocked { code: String, message: String },
}

async fn run_grant_gate(
    tx: &mut Transaction<'_, Postgres>,
    template: &CouponTemplateRow,
    batch: &CouponTagBatchRow,
    now: DateTime<Utc>,
    increment_retry: bool,
) -> Result<GateOutcome, AppError> {
    let stats = compute_member_stats(tx, template.id, batch.tag_id).await?;
    let eligible = stats.eligible_count;
    let remaining_qty = i64::from(template.total_qty - template.issued_qty);
    let tag = fetch_tag_conn(tx, batch.tag_id).await?;

    // 拦截优先级与 §42.3.4 第 3 步一致。
    let block: Option<(String, String)> = if template.status != STATUS_ENABLED {
        Some((
            "COUPON_OFF_SHELF".to_string(),
            "优惠券模板已停用，不能发放".to_string(),
        ))
    } else if template_expired(template, now) {
        Some((
            "COUPON_EXPIRED".to_string(),
            "优惠券模板已过期，不能发放".to_string(),
        ))
    } else if let Some((code, msg)) = tag_block_reason(&tag) {
        Some((code.to_string(), msg.to_string()))
    } else if eligible > COUPON_TAG_LIMIT {
        Some((
            "COUPON_TAG_BATCH_LIMIT_EXCEEDED".to_string(),
            format!("单批发放人数不能超过 50000 人（当前可发 {eligible} 人）"),
        ))
    } else if eligible == 0 {
        Some((
            "COUPON_TAG_NO_ELIGIBLE_USER".to_string(),
            "标签下没有可发放用户（已排除禁用用户与已持有用户）".to_string(),
        ))
    } else if eligible > remaining_qty {
        Some((
            "COUPON_TAG_BUDGET_INSUFFICIENT".to_string(),
            format!(
                "优惠券模板剩余发放量不足：本批所需 {eligible} 张，剩余可发 {remaining_qty} 张，整批已拦截，未发放任何券"
            ),
        ))
    } else {
        None
    };

    let block = match block {
        Some(b) => Some(b),
        None => {
            // 条件更新一次性预留整批预算；未命中（理论上持模板锁不会发生）同样整批 blocked。
            let reserved: Option<(i32, i32)> = sqlx::query_as(
                "UPDATE coupon_template SET issued_qty = issued_qty + $2, updated_at = $3 \
                 WHERE id = $1 AND status = 'enabled' AND issued_qty + $2 <= total_qty \
                 RETURNING issued_qty, total_qty",
            )
            .bind(template.id)
            .bind(eligible as i32)
            .bind(now)
            .fetch_optional(&mut **tx)
            .await
            .map_err(MarketingService::db_error)?;
            match reserved {
                Some(_) => None,
                None => Some((
                    "COUPON_TAG_BUDGET_INSUFFICIENT".to_string(),
                    format!(
                        "优惠券模板剩余发放量不足：本批所需 {eligible} 张，剩余可发 {remaining_qty} 张，整批已拦截，未发放任何券"
                    ),
                )),
            }
        }
    };

    if let Some((code, message)) = block {
        let message = truncate_chars(&message, 200);
        sqlx::query(
            "UPDATE coupon_tag_grant_batch SET \
             snapshot_at = $2, snapshot_member_count = $3, snapshot_disabled_count = $4, \
             snapshot_missing_user_count = $5, snapshot_already_owned_count = $6, \
             snapshot_history_item_count = $7, snapshot_eligible_count = $8, snapshot_remaining_qty = $9, \
             status = 'blocked', block_reason_code = $10, block_reason_message = $11, \
             total_count = 0, granted_count = 0, failed_count = 0, skipped_count = 0, budget_reserved = 0, \
             finished_at = NULL, retry_count = retry_count + $12, updated_at = $2 \
             WHERE id = $1",
        )
        .bind(batch.id)
        .bind(now)
        .bind(stats.total_member_count as i32)
        .bind(stats.disabled_user_count as i32)
        .bind(stats.missing_user_count as i32)
        .bind(stats.already_owned_count as i32)
        .bind(stats.history_item_count as i32)
        .bind(eligible as i32)
        .bind(remaining_qty as i32)
        .bind(&code)
        .bind(&message)
        .bind(if increment_retry { 1 } else { 0 })
        .execute(&mut **tx)
        .await
        .map_err(MarketingService::db_error)?;
        return Ok(GateOutcome::Blocked { code, message });
    }

    // 闸门通过：写入冻结快照明细（ORDER BY m.user_id；行数必须等于 eligible）。
    // 排除条件与 STATS_SELECT eligible_count 完全一致：无 coupon_instance 且无任何 coupon_tag_grant_item 历史行。
    // 闸门全程持有模板行锁，并发批次闸门按模板串行，正常路径不会触发 uk 23505；uk 与行数校验仅作最后防线。
    let inserted = sqlx::query(
        "INSERT INTO coupon_tag_grant_item (batch_id, template_id, user_id, status, created_at, updated_at) \
         SELECT $1, $2, u.id, 'pending', $4, $4 \
         FROM user_tag_member m \
         JOIN \"user\" u ON u.id = m.user_id \
         WHERE m.tag_id = $3 AND u.status = 1 \
           AND NOT EXISTS (SELECT 1 FROM coupon_instance i WHERE i.template_id = $2 AND i.user_id = u.id) \
           AND NOT EXISTS ( \
               SELECT 1 FROM coupon_tag_grant_item it \
               WHERE it.template_id = $2 AND it.user_id = u.id \
           ) \
         ORDER BY m.user_id",
    )
    .bind(batch.id)
    .bind(template.id)
    .bind(batch.tag_id)
    .bind(now)
    .execute(&mut **tx)
    .await;

    let inserted_rows = match inserted {
        Ok(res) => res.rows_affected() as i64,
        Err(err) => {
            // 最后防线：极端并发直写/外部写入触发 uk 冲突时返回 Err，由调用方丢弃 tx 整体回滚，绝不部分发放。
            tracing::error!(batch_id = batch.id, template_id = template.id, error = %err, "coupon tag snapshot insert failed");
            return Err(AppError::internal("按标签发券快照明细写入失败，本批未发放"));
        }
    };
    if inserted_rows != eligible {
        tracing::error!(
            batch_id = batch.id,
            expected = eligible,
            inserted = inserted_rows,
            "coupon tag snapshot inserted row count mismatch"
        );
        return Err(AppError::internal(
            "按标签发券快照明细行数不一致，本批已回滚",
        ));
    }

    sqlx::query(
        "UPDATE coupon_tag_grant_batch SET \
         snapshot_at = $2, snapshot_member_count = $3, snapshot_disabled_count = $4, \
         snapshot_missing_user_count = $5, snapshot_already_owned_count = $6, \
         snapshot_history_item_count = $7, snapshot_eligible_count = $8, snapshot_remaining_qty = $9, \
         status = 'running', total_count = $8, budget_reserved = $8, \
         granted_count = 0, failed_count = 0, skipped_count = 0, \
         started_at = COALESCE(started_at, $2), finished_at = NULL, \
         block_reason_code = NULL, block_reason_message = NULL, \
         last_error_code = NULL, last_error_message = NULL, \
         retry_count = retry_count + $10, updated_at = $2 \
         WHERE id = $1",
    )
    .bind(batch.id)
    .bind(now)
    .bind(stats.total_member_count as i32)
    .bind(stats.disabled_user_count as i32)
    .bind(stats.missing_user_count as i32)
    .bind(stats.already_owned_count as i32)
    .bind(stats.history_item_count as i32)
    .bind(eligible as i32)
    .bind(remaining_qty as i32)
    .bind(if increment_retry { 1 } else { 0 })
    .execute(&mut **tx)
    .await
    .map_err(MarketingService::db_error)?;

    Ok(GateOutcome::Started)
}

// ---------------- 后台接口服务方法 ----------------

impl MarketingService {
    pub async fn admin_coupon_tag_preview(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        template_id: i64,
        tag_id_raw: Option<String>,
    ) -> Result<CouponTagPreviewResponse, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_READ,
            "coupon.tag_grant_preview",
            COUPON_TAG_TARGET_TYPE,
            meta,
        )
        .await?;
        let tag_id = coupon_tag_parse_positive_id(tag_id_raw.as_deref(), "tag_id")?;
        let now = self.now();
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let template = load_template_conn(&mut conn, template_id, false)
            .await?
            .ok_or_else(|| AppError::not_found("COUPON_TEMPLATE_NOT_FOUND", "优惠券模板不存在"))?;
        let tag = fetch_tag_conn(&mut conn, tag_id).await?;
        if let Some(err) = tag_app_error(&tag) {
            return Err(err);
        }
        let tag = tag.expect("checked above");
        let stats = compute_member_stats(&mut conn, template_id, tag_id).await?;
        let remaining_qty = i64::from(template.total_qty - template.issued_qty);
        let eligible = stats.eligible_count;
        let sample_rows = sqlx::query_as::<_, SampleUserRow>(
            "SELECT u.id AS user_id, u.user_no, u.nickname \
             FROM user_tag_member m JOIN \"user\" u ON u.id = m.user_id \
             WHERE m.tag_id = $2 AND u.status = 1 \
               AND NOT EXISTS (SELECT 1 FROM coupon_instance i WHERE i.template_id = $1 AND i.user_id = u.id) \
               AND NOT EXISTS ( \
                   SELECT 1 FROM coupon_tag_grant_item it \
                   WHERE it.template_id = $1 AND it.user_id = u.id \
               ) \
             ORDER BY u.id ASC LIMIT 20",
        )
        .bind(template_id)
        .bind(tag_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let template_state = coupon_template_state(
            &template.status,
            &template.valid_type,
            template.valid_from,
            template.valid_to,
            now,
        );
        Ok(CouponTagPreviewResponse {
            template_id: template.id,
            template_name: template.name,
            template_status: template.status,
            template_state,
            remaining_qty,
            tag_id,
            tag_name: tag.name,
            tag_layer: tag.layer,
            tag_status: tag.status,
            total_member_count: stats.total_member_count,
            disabled_user_count: stats.disabled_user_count,
            missing_user_count: stats.missing_user_count,
            already_owned_count: stats.already_owned_count,
            history_item_count: stats.history_item_count,
            eligible_count: eligible,
            batch_limit: COUPON_TAG_LIMIT,
            within_batch_limit: eligible <= COUPON_TAG_LIMIT,
            budget_sufficient: eligible <= remaining_qty,
            sample_users: sample_rows
                .into_iter()
                .map(|r| CouponTagSampleUser {
                    user_id: r.user_id,
                    user_no: r.user_no,
                    nickname: r.nickname,
                })
                .collect(),
            generated_at: now,
        })
    }

    pub async fn admin_create_coupon_tag_batch(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        template_id: i64,
        body: Value,
    ) -> Result<CouponTagBatchView, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_COUPON,
            COUPON_TAG_ACTION_CREATE,
            COUPON_TAG_TARGET_TYPE,
            meta,
        )
        .await?;
        let (tag_id, idempotency_key, remark) = parse_create_body(&body)?;

        // 幂等优先：同键同负载直接返回原批次（不重复写 create 日志）。
        let existing: Option<CouponTagBatchRow> = sqlx::query_as::<_, CouponTagBatchRow>(&format!(
            "{BATCH_SELECT} WHERE b.idempotency_key = $1"
        ))
        .bind(&idempotency_key)
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)?;
        if let Some(existing) = existing {
            if existing.template_id == template_id
                && existing.tag_id == tag_id
                && existing.remark == remark
            {
                return Ok(existing.into_view(true));
            }
            return Err(AppError::conflict(
                "IDEMPOTENCY_CONFLICT",
                "幂等键已用于不同的发放请求",
            ));
        }

        // 全程单连接短事务：模板/标签/计数校验与批次插入共用同一 tx，避免持连接再取连接放大池占用。
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let template = load_template_conn(&mut tx, template_id, false)
            .await?
            .ok_or_else(|| AppError::not_found("COUPON_TEMPLATE_NOT_FOUND", "优惠券模板不存在"))?;
        if template.status != STATUS_ENABLED {
            return Err(AppError::conflict(
                "COUPON_OFF_SHELF",
                "优惠券模板已停用，不能发放",
            ));
        }
        if template_expired(&template, now) {
            return Err(AppError::conflict(
                "COUPON_EXPIRED",
                "优惠券模板已过期，不能发放",
            ));
        }
        let tag = fetch_tag_conn(&mut tx, tag_id).await?;
        if let Some(err) = tag_app_error(&tag) {
            return Err(err);
        }
        let tag = tag.expect("checked above");
        let stats = compute_member_stats(&mut tx, template_id, tag_id).await?;
        let remaining_qty = i64::from(template.total_qty - template.issued_qty);
        let eligible = stats.eligible_count;
        if eligible == 0 {
            return Err(AppError::conflict(
                "COUPON_TAG_NO_ELIGIBLE_USER",
                "标签下没有可发放用户（已排除禁用用户与已持有用户）",
            ));
        }
        if eligible > COUPON_TAG_LIMIT {
            return Err(AppError::conflict(
                "COUPON_TAG_BATCH_LIMIT_EXCEEDED",
                "单批发放人数不能超过 50000 人",
            )
            .with_details(json!({
                "eligible_count": eligible,
                "limit": COUPON_TAG_LIMIT,
            })));
        }
        let inserted_id: Option<i64> = sqlx::query_scalar(
            "INSERT INTO coupon_tag_grant_batch ( \
                 template_id, tag_id, tag_name, status, idempotency_key, remark, \
                 preview_member_count, preview_disabled_count, preview_missing_user_count, \
                 preview_already_owned_count, preview_history_item_count, \
                 preview_eligible_count, preview_remaining_qty, \
                 created_by, created_by_name, created_at, updated_at \
             ) VALUES ($1, $2, $3, 'pending', $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $15) \
             ON CONFLICT (idempotency_key) DO NOTHING RETURNING id",
        )
        .bind(template_id)
        .bind(tag_id)
        .bind(truncate_chars(&tag.name, 16))
        .bind(&idempotency_key)
        .bind(&remark)
        .bind(stats.total_member_count as i32)
        .bind(stats.disabled_user_count as i32)
        .bind(stats.missing_user_count as i32)
        .bind(stats.already_owned_count as i32)
        .bind(stats.history_item_count as i32)
        .bind(eligible as i32)
        .bind(remaining_qty as i32)
        .bind(actor.operator_id)
        .bind(truncate_chars(&actor.operator_name, 64))
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;

        let Some(batch_id) = inserted_id else {
            tx.rollback().await.ok();
            let raced: Option<CouponTagBatchRow> = sqlx::query_as::<_, CouponTagBatchRow>(
                &format!("{BATCH_SELECT} WHERE b.idempotency_key = $1"),
            )
            .bind(&idempotency_key)
            .fetch_optional(&self.pool)
            .await
            .map_err(Self::db_error)?;
            if let Some(raced) = raced {
                if raced.template_id == template_id
                    && raced.tag_id == tag_id
                    && raced.remark == remark
                {
                    return Ok(raced.into_view(true));
                }
            }
            return Err(AppError::conflict(
                "IDEMPOTENCY_CONFLICT",
                "幂等键已用于不同的发放请求",
            ));
        };
        let view = load_batch_scoped_in_tx(&mut tx, template_id, batch_id)
            .await?
            .into_view(false);
        tx.commit().await.map_err(Self::db_error)?;
        self.record_admin_action(
            actor,
            COUPON_TAG_ACTION_CREATE,
            COUPON_TAG_TARGET_TYPE,
            batch_id,
            Some(template.name.clone()),
            None,
            Some(json!({
                "template_id": template_id,
                "tag_id": tag_id,
                "status": COUPON_TAG_BATCH_PENDING,
                "preview_member_count": stats.total_member_count,
                "preview_disabled_count": stats.disabled_user_count,
                "preview_missing_user_count": stats.missing_user_count,
                "preview_already_owned_count": stats.already_owned_count,
                "preview_history_item_count": stats.history_item_count,
                "preview_eligible_count": eligible,
                "preview_remaining_qty": remaining_qty,
            })),
        )
        .await;
        Ok(view)
    }

    pub async fn admin_execute_coupon_tag_batch(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        template_id: i64,
        batch_id: i64,
    ) -> Result<CouponTagBatchView, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_COUPON,
            COUPON_TAG_ACTION_EXECUTE,
            COUPON_TAG_TARGET_TYPE,
            meta,
        )
        .await?;
        // 快速校验归属（批次不存在或不属于路径模板统一 404）。
        sqlx::query_scalar::<_, i64>(
            "SELECT id FROM coupon_tag_grant_batch WHERE id = $1 AND template_id = $2",
        )
        .bind(batch_id)
        .bind(template_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)?
        .ok_or_else(batch_not_found)?;

        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let template = load_template_conn(&mut tx, template_id, true).await?;
        let Some(template) = template else {
            tx.rollback().await.ok();
            return Err(batch_not_found());
        };
        let batch = load_batch_for_update(&mut tx, template_id, batch_id).await?;
        if batch.status != COUPON_TAG_BATCH_PENDING {
            tx.commit().await.map_err(Self::db_error)?;
            return Ok(batch.into_view(true));
        }

        match run_grant_gate(&mut tx, &template, &batch, now, false).await? {
            GateOutcome::Blocked { code, message } => {
                tx.commit().await.map_err(Self::db_error)?;
                let view = load_batch_scoped(&self.pool, template_id, batch_id)
                    .await?
                    .into_view(false);
                self.record_admin_action(
                    actor,
                    COUPON_TAG_ACTION_EXECUTE,
                    COUPON_TAG_TARGET_TYPE,
                    batch_id,
                    Some(template.name.clone()),
                    Some(json!({"status": "pending"})),
                    Some(json!({
                        "status": "blocked",
                        "block_reason_code": code,
                        "block_reason_message": message,
                        "snapshot_eligible_count": view.snapshot.eligible_count,
                        "total_count": 0,
                    })),
                )
                .await;
                Ok(view)
            }
            GateOutcome::Started => {
                let view = load_batch_scoped_in_tx(&mut tx, template_id, batch_id)
                    .await?
                    .into_view(false);
                tx.commit().await.map_err(Self::db_error)?;
                self.record_admin_action(
                    actor,
                    COUPON_TAG_ACTION_EXECUTE,
                    COUPON_TAG_TARGET_TYPE,
                    batch_id,
                    Some(template.name.clone()),
                    Some(json!({"status": "pending"})),
                    Some(json!({
                        "status": "running",
                        "snapshot_eligible_count": view.snapshot.eligible_count,
                        "total_count": view.counters.total,
                    })),
                )
                .await;
                self.spawn_coupon_tag_worker(batch_id);
                Ok(view)
            }
        }
    }

    pub async fn admin_get_coupon_tag_batch(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        template_id: i64,
        batch_id: i64,
    ) -> Result<CouponTagBatchView, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_READ,
            "coupon.tag_grant_detail",
            COUPON_TAG_TARGET_TYPE,
            meta,
        )
        .await?;
        Ok(load_batch_scoped(&self.pool, template_id, batch_id)
            .await?
            .into_view(false))
    }

    pub async fn admin_list_coupon_tag_batches(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        template_id: i64,
        query: CouponTagBatchListQuery,
    ) -> Result<CouponTagBatchListResponse, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_READ,
            "coupon.tag_grant_list",
            COUPON_TAG_TARGET_TYPE,
            meta,
        )
        .await?;
        let status = clean_text(query.status.as_deref());
        if let Some(s) = &status {
            if !is_valid_coupon_tag_batch_status(s) {
                return Err(AppError::validation(
                    "status",
                    "批次状态仅支持 pending / running / succeeded / partial_failed / blocked",
                ));
            }
        }
        let (page, page_size) =
            coupon_tag_parse_page(query.page.as_deref(), query.page_size.as_deref())?;
        let offset = page_offset(page, page_size);
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM coupon_tag_grant_batch b \
             WHERE b.template_id = $1 AND ($2::text IS NULL OR b.status = $2)",
        )
        .bind(template_id)
        .bind(&status)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let rows = sqlx::query_as::<_, CouponTagBatchRow>(&format!(
            "{BATCH_SELECT} WHERE b.template_id = $1 AND ($2::text IS NULL OR b.status = $2) \
             ORDER BY b.id DESC LIMIT $3 OFFSET $4"
        ))
        .bind(template_id)
        .bind(&status)
        .bind(i64::from(page_size))
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(CouponTagBatchListResponse {
            items: rows.into_iter().map(|row| row.into_view(false)).collect(),
            total,
            page,
            page_size,
            has_more: offset + i64::from(page_size) < total,
        })
    }

    pub async fn admin_retry_coupon_tag_batch(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        template_id: i64,
        batch_id: i64,
    ) -> Result<CouponTagBatchView, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_COUPON,
            COUPON_TAG_ACTION_RETRY,
            COUPON_TAG_TARGET_TYPE,
            meta,
        )
        .await?;
        sqlx::query_scalar::<_, i64>(
            "SELECT id FROM coupon_tag_grant_batch WHERE id = $1 AND template_id = $2",
        )
        .bind(batch_id)
        .bind(template_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)?
        .ok_or_else(batch_not_found)?;

        // 单连接承载状态复核事务与 advisory lock 探测，避免并发重试时在行锁上再抢池连接造成饥饿。
        let now = self.now();
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let mut tx = conn.begin().await.map_err(Self::db_error)?;
        let template = load_template_conn(&mut tx, template_id, true).await?;
        let Some(template) = template else {
            tx.rollback().await.ok();
            return Err(batch_not_found());
        };
        let batch = load_batch_for_update(&mut tx, template_id, batch_id).await?;
        let retry_count_before = batch.retry_count;

        match batch.status.as_str() {
            COUPON_TAG_BATCH_PENDING => {
                tx.rollback().await.ok();
                drop(conn);
                Err(AppError::conflict(
                    "COUPON_TAG_BATCH_NOT_RETRYABLE",
                    "当前批次状态不可重试",
                ))
            }
            COUPON_TAG_BATCH_SUCCEEDED => {
                tx.commit().await.map_err(Self::db_error)?;
                drop(conn);
                Ok(batch.into_view(true))
            }
            COUPON_TAG_BATCH_RUNNING => {
                let cutoff = now - Duration::minutes(STALE_RUNNING_MINUTES);
                if batch.updated_at >= cutoff {
                    tx.commit().await.map_err(Self::db_error)?;
                    drop(conn);
                    return Ok(batch.into_view(true));
                }
                // 超 5 分钟心跳且能非阻塞取得批次 advisory lock 才人工回收续发。
                // 会话级锁绑定底层连接，事务提交后仍保留，统一在释放连接前显式 unlock。
                let acquired: Result<bool, sqlx::Error> = sqlx::query_scalar(
                    "SELECT pg_try_advisory_lock(hashtext('marketing:coupon_tag_grant:' || $1))",
                )
                .bind(batch_id.to_string())
                .fetch_one(&mut *tx)
                .await;
                match acquired {
                    Ok(true) => {
                        let upd = sqlx::query(
                            "UPDATE coupon_tag_grant_batch SET status = 'running', \
                             retry_count = retry_count + 1, last_error_code = NULL, last_error_message = NULL, \
                             finished_at = NULL, updated_at = $2 WHERE id = $1",
                        )
                        .bind(batch_id)
                        .bind(now)
                        .execute(&mut *tx)
                        .await;
                        match upd {
                            Ok(_) => {
                                tx.commit().await.map_err(Self::db_error)?;
                            }
                            Err(err) => {
                                tx.rollback().await.ok();
                                release_advisory_lock(&mut conn, batch_id).await;
                                conn.close().await.ok();
                                return Err(Self::db_error(err));
                            }
                        }
                        let view = {
                            let mut read_tx = conn.begin().await.map_err(Self::db_error)?;
                            let v = load_batch_scoped_in_tx(&mut read_tx, template_id, batch_id)
                                .await?
                                .into_view(false);
                            read_tx.commit().await.map_err(Self::db_error)?;
                            v
                        };
                        release_advisory_lock(&mut conn, batch_id).await;
                        conn.close().await.ok();
                        self.record_admin_action(
                            actor,
                            COUPON_TAG_ACTION_RETRY,
                            COUPON_TAG_TARGET_TYPE,
                            batch_id,
                            Some(template.name.clone()),
                            Some(json!({"status": "running", "retry_count": retry_count_before})),
                            Some(json!({
                                "status": "running",
                                "from_status": "running",
                                "retry_count": retry_count_before + 1,
                                "recovered_stale_running": true,
                            })),
                        )
                        .await;
                        self.spawn_coupon_tag_worker(batch_id);
                        Ok(view)
                    }
                    _ => {
                        tx.commit().await.map_err(Self::db_error)?;
                        drop(conn);
                        Ok(batch.into_view(true))
                    }
                }
            }
            COUPON_TAG_BATCH_PARTIAL_FAILED => {
                sqlx::query(
                    "UPDATE coupon_tag_grant_batch SET status = 'running', \
                     retry_count = retry_count + 1, last_error_code = NULL, last_error_message = NULL, \
                     block_reason_code = NULL, block_reason_message = NULL, \
                     started_at = COALESCE(started_at, $2), finished_at = NULL, updated_at = $2 \
                     WHERE id = $1",
                )
                .bind(batch_id)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(Self::db_error)?;
                let view = load_batch_scoped_in_tx(&mut tx, template_id, batch_id)
                    .await?
                    .into_view(false);
                tx.commit().await.map_err(Self::db_error)?;
                drop(conn);
                self.record_admin_action(
                    actor,
                    COUPON_TAG_ACTION_RETRY,
                    COUPON_TAG_TARGET_TYPE,
                    batch_id,
                    Some(template.name.clone()),
                    Some(json!({"status": "partial_failed", "retry_count": retry_count_before})),
                    Some(json!({
                        "status": "running",
                        "from_status": "partial_failed",
                        "retry_count": retry_count_before + 1,
                    })),
                )
                .await;
                self.spawn_coupon_tag_worker(batch_id);
                Ok(view)
            }
            _ => {
                // blocked：递增 retry_count 并按当前标签与预算重新取快照过闸。
                let outcome = run_grant_gate(&mut tx, &template, &batch, now, true).await?;
                let view = load_batch_scoped_in_tx(&mut tx, template_id, batch_id)
                    .await?
                    .into_view(false);
                tx.commit().await.map_err(Self::db_error)?;
                drop(conn);
                self.record_admin_action(
                    actor,
                    COUPON_TAG_ACTION_RETRY,
                    COUPON_TAG_TARGET_TYPE,
                    batch_id,
                    Some(template.name.clone()),
                    Some(json!({
                        "status": "blocked",
                        "retry_count": retry_count_before,
                        "block_reason_code": batch.block_reason_code,
                    })),
                    Some(json!({
                        "status": view.status,
                        "from_status": "blocked",
                        "retry_count": retry_count_before + 1,
                        "block_reason_code": view.block_reason_code,
                        "snapshot_eligible_count": view.snapshot.eligible_count,
                    })),
                )
                .await;
                if matches!(outcome, GateOutcome::Started) {
                    self.spawn_coupon_tag_worker(batch_id);
                }
                Ok(view)
            }
        }
    }

    pub async fn admin_list_coupon_tag_items(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        template_id: i64,
        batch_id: i64,
        query: CouponTagItemQuery,
    ) -> Result<CouponTagItemListResponse, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_READ,
            "coupon.tag_grant_items",
            COUPON_TAG_TARGET_TYPE,
            meta,
        )
        .await?;
        load_batch_scoped(&self.pool, template_id, batch_id).await?;
        let filter = parse_item_filter(&query, true)?;
        let (page, page_size) =
            coupon_tag_parse_page(query.page.as_deref(), query.page_size.as_deref())?;
        let offset = page_offset(page, page_size);

        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM coupon_tag_grant_item i \
             WHERE i.batch_id = $1 AND ($2::text IS NULL OR i.status = $2) \
               AND ($3::text IS NULL OR i.skip_reason = $3) \
               AND ($4::bigint IS NULL OR i.user_id = $4)",
        )
        .bind(batch_id)
        .bind(&filter.status)
        .bind(&filter.skip_reason)
        .bind(filter.user_id)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;

        let rows = sqlx::query_as::<_, ItemJoinedRow>(&format!(
            "{ITEM_SELECT} WHERE i.batch_id = $1 AND ($2::text IS NULL OR i.status = $2) \
             AND ($3::text IS NULL OR i.skip_reason = $3) AND ($4::bigint IS NULL OR i.user_id = $4) \
             ORDER BY i.user_id ASC LIMIT $5 OFFSET $6"
        ))
        .bind(batch_id)
        .bind(&filter.status)
        .bind(&filter.skip_reason)
        .bind(filter.user_id)
        .bind(i64::from(page_size))
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;

        let (s_total, s_granted, s_failed, s_skipped, s_pending): (i64, i64, i64, i64, i64) =
            sqlx::query_as(
                "SELECT COUNT(*), \
                 COUNT(*) FILTER (WHERE status = 'granted'), \
                 COUNT(*) FILTER (WHERE status = 'failed'), \
                 COUNT(*) FILTER (WHERE status = 'skipped'), \
                 COUNT(*) FILTER (WHERE status = 'pending') \
                 FROM coupon_tag_grant_item WHERE batch_id = $1",
            )
            .bind(batch_id)
            .fetch_one(&self.pool)
            .await
            .map_err(Self::db_error)?;

        Ok(CouponTagItemListResponse {
            items: rows.into_iter().map(ItemJoinedRow::into_view).collect(),
            total,
            page,
            page_size,
            has_more: offset + i64::from(page_size) < total,
            summary: CouponTagItemSummaryView {
                total: s_total,
                pending: s_pending,
                granted: s_granted,
                failed: s_failed,
                skipped: s_skipped,
            },
        })
    }

    pub async fn admin_export_coupon_tag_items(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        template_id: i64,
        batch_id: i64,
        query: CouponTagItemQuery,
    ) -> Result<CouponTagItemsExport, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_READ,
            COUPON_TAG_ACTION_EXPORT,
            COUPON_TAG_TARGET_TYPE,
            meta,
        )
        .await?;
        let batch = load_batch_scoped(&self.pool, template_id, batch_id).await?;
        let filter = parse_item_filter(&query, true)?;
        let rows = sqlx::query_as::<_, ItemJoinedRow>(&format!(
            "{ITEM_SELECT} WHERE i.batch_id = $1 AND ($2::text IS NULL OR i.status = $2) \
             AND ($3::text IS NULL OR i.skip_reason = $3) AND ($4::bigint IS NULL OR i.user_id = $4) \
             ORDER BY i.user_id ASC"
        ))
        .bind(batch_id)
        .bind(&filter.status)
        .bind(&filter.skip_reason)
        .bind(filter.user_id)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let export_count = rows.len() as i64;

        let headers = [
            "batch_id",
            "template_id",
            "user_id",
            "user_no",
            "nickname",
            "status",
            "skip_reason",
            "error_code",
            "error_message",
            "instance_id",
            "grant_id",
            "attempts",
            "processed_at",
        ];
        let mut content = String::new();
        content.push_str(&headers.join(","));
        content.push('\n');
        for row in rows {
            let cells = [
                row.batch_id.to_string(),
                row.template_id.to_string(),
                row.user_id.to_string(),
                row.user_no,
                row.nickname,
                row.status,
                row.skip_reason.unwrap_or_default(),
                row.error_code.unwrap_or_default(),
                row.error_message.unwrap_or_default(),
                row.instance_id.map(|v| v.to_string()).unwrap_or_default(),
                row.grant_id.map(|v| v.to_string()).unwrap_or_default(),
                row.attempts.to_string(),
                row.processed_at
                    .map(format_beijing_datetime)
                    .unwrap_or_default(),
            ];
            content.push_str(
                &cells
                    .iter()
                    .map(|cell| coupon_tag_csv_escape(cell))
                    .collect::<Vec<_>>()
                    .join(","),
            );
            content.push('\n');
        }
        // 读审计日志：仅记录模板、批次、标签、导出条数与筛选条件，绝不记录用户名单明文（user_id/昵称列表）。
        self.record_admin_action(
            actor,
            COUPON_TAG_ACTION_EXPORT,
            COUPON_TAG_TARGET_TYPE,
            batch_id,
            Some(truncate_chars(&batch.template_name, 80)),
            None,
            Some(json!({
                "template_id": batch.template_id,
                "template_name": batch.template_name,
                "batch_id": batch.id,
                "tag_id": batch.tag_id,
                "tag_name": batch.tag_name,
                "export_count": export_count,
                "status": filter.status,
                "skip_reason": filter.skip_reason,
            })),
        )
        .await;
        Ok(CouponTagItemsExport {
            filename: format!("coupon-tag-grant-{batch_id}.csv"),
            content_type: "text/csv; charset=utf-8",
            content,
        })
    }

    // ---------------- 异步 worker 驱动 ----------------

    pub fn spawn_coupon_tag_worker(&self, batch_id: i64) {
        let pool = self.pool.clone();
        let clock = self.clock.clone();
        let operation_log = self.operation_log.clone();
        let chunk_size = self.coupon_tag_batch_size;
        tokio::spawn(async move {
            run_coupon_tag_worker(pool, clock, operation_log, batch_id, chunk_size).await;
        });
    }

    /// 同步驱动指定批次（与后台 spawn 共用同一套 advisory lock 与分块逻辑；便于测试与人工同步触发）。
    pub async fn drive_coupon_tag_batch(&self, batch_id: i64) {
        run_coupon_tag_worker(
            self.pool.clone(),
            self.clock.clone(),
            self.operation_log.clone(),
            batch_id,
            self.coupon_tag_batch_size,
        )
        .await;
    }
}

async fn load_batch_scoped_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    template_id: i64,
    batch_id: i64,
) -> Result<CouponTagBatchRow, AppError> {
    sqlx::query_as::<_, CouponTagBatchRow>(&format!(
        "{BATCH_SELECT} WHERE b.id = $1 AND b.template_id = $2"
    ))
    .bind(batch_id)
    .bind(template_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(MarketingService::db_error)?
    .ok_or_else(batch_not_found)
}

async fn release_advisory_lock(conn: &mut sqlx::pool::PoolConnection<Postgres>, batch_id: i64) {
    let _ = sqlx::query("SELECT pg_advisory_unlock(hashtext('marketing:coupon_tag_grant:' || $1))")
        .bind(batch_id.to_string())
        .execute(&mut **conn)
        .await;
}

// ---------------- Worker 实现（分块短事务 + 会话级 advisory lock） ----------------

#[derive(Debug, Clone, Copy)]
struct BatchCounts {
    total: i64,
    granted: i64,
    failed: i64,
    skipped: i64,
}

impl BatchCounts {
    fn pending(self) -> i64 {
        (self.total - self.granted - self.failed - self.skipped).max(0)
    }
}

async fn recount_batch_items(
    conn: &mut PgConnection,
    batch_id: i64,
) -> Result<BatchCounts, AppError> {
    let (total, granted, failed, skipped): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), \
         COUNT(*) FILTER (WHERE status = 'granted'), \
         COUNT(*) FILTER (WHERE status = 'failed'), \
         COUNT(*) FILTER (WHERE status = 'skipped') \
         FROM coupon_tag_grant_item WHERE batch_id = $1",
    )
    .bind(batch_id)
    .fetch_one(conn)
    .await
    .map_err(MarketingService::db_error)?;
    Ok(BatchCounts {
        total,
        granted,
        failed,
        skipped,
    })
}

async fn write_finish_log(
    operation_log: &Arc<dyn OperationLogGateway>,
    batch_id: i64,
    creator_id: i64,
    counts: &BatchCounts,
    status: &str,
    extra_error: bool,
) {
    let mut after = json!({
        "status": status,
        "total": counts.total,
        "granted": counts.granted,
        "failed": counts.failed,
        "skipped": counts.skipped,
        "pending": counts.pending(),
    });
    if extra_error {
        after["last_error_code"] = json!(COUPON_TAG_ITEM_FAILED_CODE);
    }
    if let Err(err) = operation_log
        .record(OperationLogEntry {
            operator_id: creator_id,
            module: "marketing",
            action: COUPON_TAG_ACTION_FINISH.to_string(),
            target_type: COUPON_TAG_TARGET_TYPE,
            target_id: batch_id,
            target_no: None,
            before: Some(json!({"status": COUPON_TAG_BATCH_RUNNING})),
            after: Some(after),
        })
        .await
    {
        tracing::warn!(batch_id, error = ?err, "write coupon tag grant finish log failed");
    }
}

/// 返回 `Some((next_status, counts, creator_id))` 表示已落库终态，供调用方释放 worker 连接后写日志。
async fn finalize_or_fail_batch(
    conn: &mut PgConnection,
    clock: &Arc<dyn Clock>,
    batch_id: i64,
    force_partial_failed: bool,
) -> Option<(String, BatchCounts, i64)> {
    let now = clock.now();
    let mut tx = match conn.begin().await {
        Ok(tx) => tx,
        Err(err) => {
            tracing::error!(batch_id, error = %err, "finalize coupon tag batch begin tx failed");
            return None;
        }
    };
    let result: Result<Option<(String, BatchCounts, i64)>, AppError> = async {
        let tpl_id: Option<i64> =
            sqlx::query_scalar("SELECT template_id FROM coupon_tag_grant_batch WHERE id = $1")
                .bind(batch_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(MarketingService::db_error)?;
        let Some(tpl_id) = tpl_id else {
            return Ok(None);
        };
        // 固定锁顺序 template → batch
        sqlx::query("SELECT id FROM coupon_template WHERE id = $1 FOR UPDATE")
            .bind(tpl_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(MarketingService::db_error)?;
        let row: Option<(String, i64, i32)> = sqlx::query_as(
            "SELECT status, created_by, budget_reserved FROM coupon_tag_grant_batch WHERE id = $1 FOR UPDATE",
        )
        .bind(batch_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(MarketingService::db_error)?;
        let Some((status, creator_id, _)) = row else {
            return Ok(None);
        };
        if status != COUPON_TAG_BATCH_RUNNING {
            return Ok(None);
        }
        let counts = recount_batch_items(&mut tx, batch_id).await?;
        let next_status = if !force_partial_failed && counts.failed == 0 && counts.pending() == 0 {
            COUPON_TAG_BATCH_SUCCEEDED
        } else {
            COUPON_TAG_BATCH_PARTIAL_FAILED
        };
        sqlx::query(
            "UPDATE coupon_tag_grant_batch SET status = $2, total_count = $3, granted_count = $4, \
             failed_count = $5, skipped_count = $6, last_error_code = $7, last_error_message = $8, \
             finished_at = $9, updated_at = $9 WHERE id = $1",
        )
        .bind(batch_id)
        .bind(next_status)
        .bind(counts.total as i32)
        .bind(counts.granted as i32)
        .bind(counts.failed as i32)
        .bind(counts.skipped as i32)
        .bind(if next_status == COUPON_TAG_BATCH_PARTIAL_FAILED {
            Some(COUPON_TAG_ITEM_FAILED_CODE)
        } else {
            None
        })
        .bind(if next_status == COUPON_TAG_BATCH_PARTIAL_FAILED {
            Some(ITEM_FAILED_MESSAGE)
        } else {
            None
        })
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(MarketingService::db_error)?;
        Ok(Some((next_status.to_string(), counts, creator_id)))
    }
    .await;

    match result {
        Ok(Some((status, counts, creator_id))) => {
            if let Err(err) = tx.commit().await {
                tracing::error!(batch_id, error = %err, "finalize coupon tag batch commit failed");
                return None;
            }
            Some((status, counts, creator_id))
        }
        Ok(None) => {
            tx.rollback().await.ok();
            None
        }
        Err(err) => {
            tracing::error!(batch_id, code = %err.code, "finalize coupon tag batch failed");
            tx.rollback().await.ok();
            None
        }
    }
}

/// 单条明细在项级 SAVEPOINT 内的处理；返回 `true` 表示已发券，`false` 表示跳过。
#[allow(clippy::too_many_arguments)]
async fn process_item_in_savepoint(
    conn: &mut PgConnection,
    template: &CouponTemplateRow,
    batch_id: i64,
    creator_id: i64,
    creator_name: &str,
    item_id: i64,
    user_id: i64,
    now: DateTime<Utc>,
) -> Result<bool, AppError> {
    let (user_exists, already_owned): (bool, bool) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM \"user\" WHERE id = $1), \
         EXISTS(SELECT 1 FROM coupon_instance WHERE template_id = $2 AND user_id = $1)",
    )
    .bind(user_id)
    .bind(template.id)
    .fetch_one(&mut *conn)
    .await
    .map_err(MarketingService::db_error)?;
    if !user_exists {
        mark_item_skipped(conn, item_id, COUPON_TAG_SKIP_USER_MISSING, now).await?;
        return Ok(false);
    }
    if already_owned {
        mark_item_skipped(conn, item_id, COUPON_TAG_SKIP_ALREADY_OWNED, now).await?;
        return Ok(false);
    }

    let claimed = increment_claim_counter(
        &mut *conn,
        template.id,
        user_id,
        template.per_user_limit,
        now,
    )
    .await?;
    if claimed.is_none() {
        mark_item_skipped(conn, item_id, COUPON_TAG_SKIP_LIMIT_REACHED, now).await?;
        return Ok(false);
    }

    let (valid_from, valid_to) = template.to_input().resolve_instance_validity(now);
    let instance_id: i64 = sqlx::query_scalar(
        "INSERT INTO coupon_instance \
         (template_id, user_id, status, valid_from, valid_to, created_at, updated_at) \
         VALUES ($1, $2, 'unused', $3, $4, $5, $5) RETURNING id",
    )
    .bind(template.id)
    .bind(user_id)
    .bind(valid_from)
    .bind(valid_to)
    .bind(now)
    .fetch_one(&mut *conn)
    .await
    .map_err(MarketingService::db_error)?;

    let grant_id: i64 = sqlx::query_scalar(
        "INSERT INTO coupon_grant \
         (template_id, user_id, instance_id, channel, operator, operator_id, created_at) \
         VALUES ($1, $2, $3, 'grant', $4, $5, $6) RETURNING id",
    )
    .bind(template.id)
    .bind(user_id)
    .bind(instance_id)
    .bind(truncate_chars(creator_name, 64))
    .bind(creator_id)
    .bind(now)
    .fetch_one(&mut *conn)
    .await
    .map_err(MarketingService::db_error)?;

    let updated = sqlx::query(
        "UPDATE coupon_tag_grant_item SET status = 'granted', skip_reason = NULL, \
         error_code = NULL, error_message = NULL, instance_id = $2, grant_id = $3, \
         attempts = attempts + 1, processed_at = $4, updated_at = $4 \
         WHERE id = $1 AND status IN ('pending', 'failed')",
    )
    .bind(item_id)
    .bind(instance_id)
    .bind(grant_id)
    .bind(now)
    .execute(&mut *conn)
    .await
    .map_err(MarketingService::db_error)?;
    if updated.rows_affected() != 1 {
        tracing::warn!(
            batch_id,
            item_id,
            "coupon tag item conditional update lost race"
        );
        return Err(AppError::internal("明细状态并发变更"));
    }
    Ok(true)
}

async fn mark_item_skipped(
    conn: &mut PgConnection,
    item_id: i64,
    skip_reason: &str,
    now: DateTime<Utc>,
) -> Result<(), AppError> {
    let updated = sqlx::query(
        "UPDATE coupon_tag_grant_item SET status = 'skipped', skip_reason = $2, \
         error_code = NULL, error_message = NULL, instance_id = NULL, grant_id = NULL, \
         attempts = attempts + 1, processed_at = $3, updated_at = $3 \
         WHERE id = $1 AND status IN ('pending', 'failed')",
    )
    .bind(item_id)
    .bind(skip_reason)
    .bind(now)
    .execute(conn)
    .await
    .map_err(MarketingService::db_error)?;
    if updated.rows_affected() != 1 {
        return Err(AppError::internal("明细跳过条件更新未命中"));
    }
    Ok(())
}

struct ChunkOutcome {
    finished: bool,
    next_last_user_id: i64,
}

async fn process_one_chunk(
    conn: &mut PgConnection,
    clock: &Arc<dyn Clock>,
    batch_id: i64,
    chunk_size: i32,
    last_user_id: i64,
) -> Result<ChunkOutcome, AppError> {
    let now = clock.now();
    let mut tx = conn.begin().await.map_err(MarketingService::db_error)?;
    let tpl_id: i64 =
        match sqlx::query_scalar("SELECT template_id FROM coupon_tag_grant_batch WHERE id = $1")
            .bind(batch_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(MarketingService::db_error)?
        {
            Some(id) => id,
            None => {
                tx.rollback().await.ok();
                return Ok(ChunkOutcome {
                    finished: true,
                    next_last_user_id: last_user_id,
                });
            }
        };

    // 固定锁顺序：coupon_template(FOR UPDATE) → batch(FOR UPDATE) → item/counter
    let template = load_template_conn(&mut tx, tpl_id, true).await?;
    let Some(template) = template else {
        tx.rollback().await.ok();
        return Ok(ChunkOutcome {
            finished: true,
            next_last_user_id: last_user_id,
        });
    };
    let batch_state: Option<(String, i64, String)> = sqlx::query_as(
        "SELECT status, created_by, created_by_name FROM coupon_tag_grant_batch WHERE id = $1 FOR UPDATE",
    )
    .bind(batch_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(MarketingService::db_error)?;
    let Some((batch_status, creator_id, creator_name)) = batch_state else {
        tx.rollback().await.ok();
        return Ok(ChunkOutcome {
            finished: true,
            next_last_user_id: last_user_id,
        });
    };
    if batch_status != COUPON_TAG_BATCH_RUNNING {
        tx.rollback().await.ok();
        return Ok(ChunkOutcome {
            finished: true,
            next_last_user_id: last_user_id,
        });
    }

    let items: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT id, user_id FROM coupon_tag_grant_item \
         WHERE batch_id = $1 AND user_id > $2 AND status IN ('pending', 'failed') \
         ORDER BY user_id ASC LIMIT $3 FOR UPDATE",
    )
    .bind(batch_id)
    .bind(last_user_id)
    .bind(i64::from(chunk_size))
    .fetch_all(&mut *tx)
    .await
    .map_err(MarketingService::db_error)?;

    if items.is_empty() {
        tx.commit().await.map_err(MarketingService::db_error)?;
        return Ok(ChunkOutcome {
            finished: true,
            next_last_user_id: last_user_id,
        });
    }

    let mut next_last_user_id = last_user_id;
    let mut released_budget: i32 = 0;
    for (item_id, user_id) in &items {
        next_last_user_id = next_last_user_id.max(*user_id);
        sqlx::query("SAVEPOINT coupon_tag_item_sp")
            .execute(&mut *tx)
            .await
            .map_err(MarketingService::db_error)?;
        let item_result = process_item_in_savepoint(
            &mut tx,
            &template,
            batch_id,
            creator_id,
            &creator_name,
            *item_id,
            *user_id,
            now,
        )
        .await;
        match item_result {
            Ok(true) => {
                // 下一条 SAVEPOINT 同名自动替换释放前项保存点，省去每次 RELEASE 的网络往返。
            }
            Ok(false) => {
                sqlx::query(
                    "UPDATE coupon_template SET issued_qty = issued_qty - 1, updated_at = $2 \
                     WHERE id = $1 AND issued_qty >= 1",
                )
                .bind(tpl_id)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(MarketingService::db_error)?;
                released_budget += 1;
            }
            Err(err) => {
                // 项级 SAVEPOINT 回滚撤销计数器/实例/发放记录残留，再将明细标记 failed 等待重试。
                tracing::warn!(batch_id, item_id, user_id, code = %err.code, "coupon tag item failed");
                sqlx::query("ROLLBACK TO SAVEPOINT coupon_tag_item_sp")
                    .execute(&mut *tx)
                    .await
                    .map_err(MarketingService::db_error)?;
                sqlx::query("RELEASE SAVEPOINT coupon_tag_item_sp")
                    .execute(&mut *tx)
                    .await
                    .map_err(MarketingService::db_error)?;
                sqlx::query(
                    "UPDATE coupon_tag_grant_item SET status = 'failed', skip_reason = NULL, \
                     error_code = $2, error_message = $3, instance_id = NULL, grant_id = NULL, \
                     attempts = attempts + 1, processed_at = $4, updated_at = $4 \
                     WHERE id = $1 AND status IN ('pending', 'failed')",
                )
                .bind(*item_id)
                .bind(COUPON_TAG_ITEM_FAILED_CODE)
                .bind(ITEM_FAILED_MESSAGE)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(MarketingService::db_error)?;
            }
        }
    }

    let counts = recount_batch_items(&mut tx, batch_id).await?;
    sqlx::query(
        "UPDATE coupon_tag_grant_batch SET total_count = $2, granted_count = $3, \
         failed_count = $4, skipped_count = $5, \
         budget_reserved = GREATEST(budget_reserved - $6, 0), \
         last_error_code = CASE WHEN $4 > 0 THEN $7 ELSE NULL END, \
         last_error_message = CASE WHEN $4 > 0 THEN $8 ELSE NULL END, \
         updated_at = $9 WHERE id = $1",
    )
    .bind(batch_id)
    .bind(counts.total as i32)
    .bind(counts.granted as i32)
    .bind(counts.failed as i32)
    .bind(counts.skipped as i32)
    .bind(released_budget)
    .bind(COUPON_TAG_ITEM_FAILED_CODE)
    .bind(ITEM_FAILED_MESSAGE)
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(MarketingService::db_error)?;

    tx.commit().await.map_err(MarketingService::db_error)?;
    Ok(ChunkOutcome {
        finished: false,
        next_last_user_id,
    })
}

async fn run_coupon_tag_worker(
    pool: PgPool,
    clock: Arc<dyn Clock>,
    operation_log: Arc<dyn OperationLogGateway>,
    batch_id: i64,
    chunk_size: i32,
) {
    let mut lock_conn = match pool.acquire().await {
        Ok(mut c) => {
            // 异常 panic / 取消时 drop 也直接关闭物理连接，绝不把带会话锁的连接还池。
            c.close_on_drop();
            c
        }
        Err(err) => {
            tracing::warn!(batch_id, error = %err, "acquire coupon tag worker lock conn failed");
            return;
        }
    };

    // 非阻塞抢锁；若锁被其他 worker 短暂持有（含跨 schema 相同 batch_id 并行或前序 worker 收尾），
    // 只要批次仍处于 running 就短睡重试至多 30 秒，避免已提交 running 的批次因抢锁失败被搁置。
    let deadline = Instant::now() + StdDuration::from_secs(WORKER_LOCK_RETRY_TIMEOUT_SECS);
    let mut acquired = false;
    loop {
        let try_res: Result<bool, sqlx::Error> = sqlx::query_scalar(
            "SELECT pg_try_advisory_lock(hashtext('marketing:coupon_tag_grant:' || $1))",
        )
        .bind(batch_id.to_string())
        .fetch_one(&mut *lock_conn)
        .await;
        match try_res {
            Ok(true) => {
                acquired = true;
                break;
            }
            Ok(false) => {
                let status: Option<String> =
                    sqlx::query_scalar("SELECT status FROM coupon_tag_grant_batch WHERE id = $1")
                        .bind(batch_id)
                        .fetch_optional(&mut *lock_conn)
                        .await
                        .ok()
                        .flatten();
                if status.as_deref() != Some(COUPON_TAG_BATCH_RUNNING) || Instant::now() >= deadline
                {
                    break;
                }
                tokio::time::sleep(StdDuration::from_millis(WORKER_LOCK_RETRY_SLEEP_MS)).await;
            }
            Err(err) => {
                tracing::warn!(batch_id, error = %err, "try advisory lock failed");
                break;
            }
        }
    }

    let mut finish_log: Option<(String, BatchCounts, i64, bool)> = None;
    if acquired {
        // 取得锁后复核仍是 running 才驱动（不自动恢复重启孤儿批次，仅消费刚触发 running 的批次）。
        // 分块事务与 finalize 全部复用持有会话锁的同一物理连接，worker 全程只占 1 个池连接。
        let status: Option<String> =
            sqlx::query_scalar("SELECT status FROM coupon_tag_grant_batch WHERE id = $1")
                .bind(batch_id)
                .fetch_optional(&mut *lock_conn)
                .await
                .ok()
                .flatten();
        if status.as_deref() == Some(COUPON_TAG_BATCH_RUNNING) {
            let mut last_user_id: i64 = i64::MIN;
            let mut force_partial = false;
            loop {
                match process_one_chunk(&mut lock_conn, &clock, batch_id, chunk_size, last_user_id)
                    .await
                {
                    Ok(outcome) => {
                        if outcome.finished {
                            break;
                        }
                        last_user_id = outcome.next_last_user_id;
                    }
                    Err(err) => {
                        tracing::error!(batch_id, code = %err.code, "coupon tag chunk tx failed; marking partial_failed");
                        force_partial = true;
                        break;
                    }
                }
            }
            if let Some((st, counts, creator_id)) =
                finalize_or_fail_batch(&mut lock_conn, &clock, batch_id, force_partial).await
            {
                finish_log = Some((st, counts, creator_id, force_partial));
            }
        }
        release_advisory_lock(&mut lock_conn, batch_id).await;
    }
    lock_conn.close().await.ok();

    if let Some((status, counts, creator_id, force_partial)) = finish_log {
        write_finish_log(
            &operation_log,
            batch_id,
            creator_id,
            &counts,
            &status,
            force_partial,
        )
        .await;
    }
}
