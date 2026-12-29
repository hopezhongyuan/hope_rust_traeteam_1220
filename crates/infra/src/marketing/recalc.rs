//! G-07 会员等级阈值/启停保存后的存量用户等级重算。
//! 模型：请求短事务内完成 member_level 写入 + 活动运行单合并/入队 + operation_log 触发审计（不阻塞全量扫描）；
//! 提交后异步后台 worker 按 growth_account.user_id 主键游标分批（短事务）推进，运行记录持久化进度与耗时。
//! 并发互斥：
//! - 同一时刻至多一个活动运行：部分唯一索引 uk_growth_level_recalc_active + 入队事务级 advisory 锁（按 schema 隔离）。
//! - 同一时刻至多一个执行 worker：worker 会话级 pg_try_advisory_lock（按 schema 隔离），退出前显式解锁并关闭物理连接。
//! - 与支付入账/退款互斥：批内先按 user_id 升序锁 growth_account 行 FOR UPDATE 再按需改 "user"，锁顺序与 change_growth 一致；
//!   只写 level_id（且仅 level_id 不同才写），绝不改 balance、不写 growth_ledger；每批读取最新已提交 member_level。

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool, Postgres, Transaction};

use shop_domain::marketing::*;
use shop_domain::product::AppError;
use shop_domain::settings::RequestMeta;

use super::contract::{level_rank, pick_level_or_base};
use super::model::{GrowthLevelRecalcRunRow, MemberLevelRow, LEVEL_COLUMNS};
use super::{truncate_chars, MarketingService};

const RECALC_COLUMNS: &str = "id, status, trigger_level_id, trigger_action, changed_fields, \
    requested_by, batch_size, last_user_id, total_count, processed_count, changed_count, \
    unchanged_count, failed_count, batch_count, pass_count, retry_count, rerun_requested, \
    duration_ms, last_error, started_at, finished_at, created_at, updated_at";

const MAX_BATCH_RETRY: u32 = 3;
const INTER_BATCH_SLEEP_MS: u64 = 2;

pub(crate) fn worker_lock_sql_name() -> &'static str {
    "marketing:growth_level_recalc:worker:"
}

async fn acquire_enqueue_lock_on(tx: &mut Transaction<'_, Postgres>) -> Result<(), AppError> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended(\
         'marketing:growth_level_recalc:enqueue:' || current_schema(), 0))",
    )
    .execute(&mut **tx)
    .await
    .map_err(MarketingService::db_error)?;
    Ok(())
}

pub(crate) async fn lock_growth_level_recalc_enqueue_on(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<(), AppError> {
    acquire_enqueue_lock_on(tx).await
}

#[allow(clippy::too_many_arguments)]
async fn insert_recalc_op_log(
    conn: &mut PgConnection,
    actor_id: Option<i64>,
    actor_name: &str,
    actor_role: &str,
    action: &str,
    object_id: i64,
    object_label: Option<String>,
    before_json: Option<Value>,
    after_json: Value,
    result: i16,
    error_code: Option<&str>,
    meta: Option<&RequestMeta>,
) -> Result<(), sqlx::Error> {
    let request_id = meta.map(|m| truncate_chars(&m.request_id, 40));
    let ip = meta
        .and_then(|m| m.ip.clone())
        .filter(|value| value.parse::<std::net::IpAddr>().is_ok());
    let user_agent = meta
        .and_then(|m| m.user_agent.as_ref())
        .map(|value| truncate_chars(value, 255));

    sqlx::query(
        "INSERT INTO operation_log \
         (actor_id, actor_name, actor_role, module, action, object_type, object_id, object_label, \
          before_json, after_json, result, error_code, request_id, ip, user_agent) \
         VALUES ($1, $2, $3, 'marketing', $4, 'growth_level_recalc_run', $5, $6, \
                 $7, $8, $9, $10, $11, $12::inet, $13)",
    )
    .bind(actor_id)
    .bind(truncate_chars(actor_name, 32))
    .bind(truncate_chars(actor_role, 20))
    .bind(truncate_chars(action, 40))
    .bind(object_id.to_string())
    .bind(object_label.map(|value| truncate_chars(&value, 80)))
    .bind(before_json)
    .bind(after_json)
    .bind(result)
    .bind(error_code)
    .bind(request_id)
    .bind(ip)
    .bind(user_agent)
    .execute(conn)
    .await?;
    Ok(())
}

/// 保存等级短事务内调用（调用方已持入队 advisory xact 锁）：合并入队活动运行单 + 写触发审计。
#[allow(clippy::too_many_arguments)]
pub(crate) async fn enqueue_growth_level_recalc_on(
    tx: &mut Transaction<'_, Postgres>,
    level_id: i64,
    action: &str,
    fields: &[&str],
    before_changed: Option<Value>,
    after_changed: Value,
    actor: &AdminMarketingActor,
    meta: &RequestMeta,
    default_batch_size: i32,
) -> Result<GrowthLevelRecalcRunRow, AppError> {
    acquire_enqueue_lock_on(tx).await?;

    let active: Option<GrowthLevelRecalcRunRow> = sqlx::query_as(&format!(
        "SELECT {RECALC_COLUMNS} FROM growth_level_recalc_run \
         WHERE status IN ('pending', 'running') ORDER BY id ASC LIMIT 1 FOR UPDATE"
    ))
    .fetch_optional(&mut **tx)
    .await
    .map_err(MarketingService::db_error)?;

    let (run, coalesced) = if let Some(existing) = active {
        let existing_fields: Vec<String> =
            serde_json::from_value(existing.changed_fields.clone()).unwrap_or_default();
        let merged = merge_growth_recalc_fields(&existing_fields, fields);
        // pending 尚未开跑（批次读最新配置即覆盖本次变更）；running 需标记补跑一趟确保不遗漏
        let rerun = existing.rerun_requested || existing.status == GROWTH_RECALC_RUNNING;
        let row: GrowthLevelRecalcRunRow = sqlx::query_as(&format!(
            "UPDATE growth_level_recalc_run SET changed_fields = $2, rerun_requested = $3, \
             updated_at = now() WHERE id = $1 RETURNING {RECALC_COLUMNS}"
        ))
        .bind(existing.id)
        .bind(json!(merged))
        .bind(rerun)
        .fetch_one(&mut **tx)
        .await
        .map_err(MarketingService::db_error)?;
        (row, true)
    } else {
        let row: GrowthLevelRecalcRunRow = sqlx::query_as(&format!(
            "INSERT INTO growth_level_recalc_run \
             (status, trigger_level_id, trigger_action, changed_fields, requested_by, batch_size) \
             VALUES ('pending', $1, $2, $3, $4, $5) RETURNING {RECALC_COLUMNS}"
        ))
        .bind(level_id)
        .bind(truncate_chars(action, 40))
        .bind(json!(fields))
        .bind(actor.operator_id)
        .bind(default_batch_size.clamp(1, 10_000))
        .fetch_one(&mut **tx)
        .await
        .map_err(MarketingService::db_error)?;
        (row, false)
    };

    let fields_vec: Vec<String> =
        serde_json::from_value(run.changed_fields.clone()).unwrap_or_default();
    let mut after_map = match after_changed {
        Value::Object(map) => map,
        _ => serde_json::Map::new(),
    };
    let field_count = fields_vec.len();
    after_map.insert("changed_fields".to_string(), json!(fields_vec));
    after_map.insert("changed_field_count".to_string(), json!(field_count));
    after_map.insert("run_id".to_string(), json!(run.id));
    after_map.insert("run_status".to_string(), json!(run.status));
    after_map.insert("coalesced".to_string(), json!(coalesced));

    insert_recalc_op_log(
        tx,
        Some(actor.operator_id),
        &actor.operator_name,
        &actor.role_name,
        "level.recalc_trigger",
        run.id,
        Some(format!("level:{level_id}")),
        before_changed,
        Value::Object(after_map),
        1,
        None,
        Some(meta),
    )
    .await
    .map_err(MarketingService::db_error)?;

    Ok(run)
}

fn is_transient_recalc_error(err: &sqlx::Error) -> bool {
    if matches!(err, sqlx::Error::PoolTimedOut) {
        return true;
    }
    err.as_database_error()
        .and_then(|d| d.code())
        .map(|code| matches!(code.as_ref(), "40001" | "40P01" | "53300"))
        .unwrap_or(false)
}

fn summarize_sqlx_error(err: &sqlx::Error) -> String {
    match err {
        sqlx::Error::Database(db) => {
            let code = db.code().map(|c| c.to_string()).unwrap_or_default();
            truncate_chars(&format!("sqlstate={code} {}", db.message()), 200)
        }
        sqlx::Error::PoolTimedOut => "pool acquire timeout".to_string(),
        other => truncate_chars(&other.to_string(), 200),
    }
}

struct BatchOutcome {
    next_cursor: i64,
    has_more: bool,
}

/// 单批短事务：结果账户行 FOR UPDATE → 按需改 level_id / 02 快照 → 同事务提交游标与计数。
async fn process_one_batch(
    pool: &PgPool,
    run_id: i64,
    cursor: i64,
    batch_size: i32,
    elapsed_ms: i64,
) -> Result<Option<BatchOutcome>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let levels: Vec<MemberLevelRow> = sqlx::query_as(&format!(
        "SELECT {LEVEL_COLUMNS} FROM member_level ORDER BY threshold ASC, id ASC"
    ))
    .fetch_all(&mut *tx)
    .await?;

    let rows: Vec<(i64, i64, i32)> = sqlx::query_as(
        "SELECT user_id, level_id, balance FROM growth_account \
         WHERE user_id > $1 ORDER BY user_id ASC LIMIT $2 FOR UPDATE",
    )
    .bind(cursor)
    .bind(i64::from(batch_size))
    .fetch_all(&mut *tx)
    .await?;

    if rows.is_empty() {
        tx.commit().await?;
        return Ok(None);
    }

    let fetched = rows.len();
    let next_cursor = rows.last().map(|r| r.0).unwrap_or(cursor);
    let mut changed: i64 = 0;
    for (user_id, current_level_id, balance) in &rows {
        let target = pick_level_or_base(&levels, *balance)
            .map_err(|_| sqlx::Error::Protocol("member_level not initialized".to_string()))?;
        if target.id == *current_level_id {
            continue;
        }
        let updated = sqlx::query(
            "UPDATE growth_account SET level_id = $2, version = version + 1, updated_at = now() \
             WHERE user_id = $1 AND level_id <> $2",
        )
        .bind(user_id)
        .bind(target.id)
        .execute(&mut *tx)
        .await?;
        if updated.rows_affected() == 1 {
            let rank = level_rank(&levels, target.id);
            sqlx::query(
                "UPDATE \"user\" SET level_value = $2, level_name = $3, updated_at = now() \
                 WHERE id = $1 AND (level_value <> $2 OR level_name <> $3)",
            )
            .bind(user_id)
            .bind(rank)
            .bind(&target.name)
            .execute(&mut *tx)
            .await?;
            changed += 1;
        }
    }
    let processed = fetched as i64;
    sqlx::query(
        "UPDATE growth_level_recalc_run SET last_user_id = $2, \
         processed_count = processed_count + $3, changed_count = changed_count + $4, \
         unchanged_count = unchanged_count + ($3 - $4), batch_count = batch_count + 1, \
         duration_ms = $5, updated_at = now() WHERE id = $1",
    )
    .bind(run_id)
    .bind(next_cursor)
    .bind(processed)
    .bind(changed)
    .bind(elapsed_ms)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(Some(BatchOutcome {
        next_cursor,
        has_more: fetched as i32 >= batch_size,
    }))
}

async fn load_run_view(
    pool: &PgPool,
    run_id: i64,
) -> Result<Option<GrowthLevelRecalcRunRow>, AppError> {
    sqlx::query_as(&format!(
        "SELECT {RECALC_COLUMNS} FROM growth_level_recalc_run WHERE id = $1"
    ))
    .bind(run_id)
    .fetch_optional(pool)
    .await
    .map_err(MarketingService::db_error)
}

struct PassStart {
    cursor: i64,
    batch_size: i32,
}

async fn start_pass(pool: &PgPool, run_id: i64) -> Result<Option<PassStart>, AppError> {
    let total_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM growth_account")
        .fetch_one(pool)
        .await
        .map_err(MarketingService::db_error)?;

    let mut tx = pool.begin().await.map_err(MarketingService::db_error)?;
    let row: Option<GrowthLevelRecalcRunRow> = sqlx::query_as(&format!(
        "SELECT {RECALC_COLUMNS} FROM growth_level_recalc_run WHERE id = $1 FOR UPDATE"
    ))
    .bind(run_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(MarketingService::db_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    if row.status != GROWTH_RECALC_PENDING && row.status != GROWTH_RECALC_RUNNING {
        tx.commit().await.map_err(MarketingService::db_error)?;
        return Ok(None);
    }

    // running 且已有批次游标：进程重启/中断接管，从已提交游标继续；其余情况从 0 全量跑当前趟
    let resume_mid_pass = row.status == GROWTH_RECALC_RUNNING
        && row.last_user_id > 0
        && row.batch_count > 0
        && !row.rerun_requested;
    let cursor = if resume_mid_pass { row.last_user_id } else { 0 };
    let processed = if resume_mid_pass {
        row.processed_count
    } else {
        0
    };
    let changed = if resume_mid_pass {
        row.changed_count
    } else {
        0
    };
    let unchanged = if resume_mid_pass {
        row.unchanged_count
    } else {
        0
    };
    let batch_count = if resume_mid_pass { row.batch_count } else { 0 };
    let pass_count = if resume_mid_pass {
        row.pass_count
    } else {
        row.pass_count + 1
    };

    sqlx::query(
        "UPDATE growth_level_recalc_run SET status = 'running', \
         started_at = COALESCE(started_at, now()), finished_at = NULL, total_count = $2, \
         last_user_id = $3, processed_count = $4, changed_count = $5, unchanged_count = $6, \
         batch_count = $7, pass_count = $8, failed_count = 0, last_error = NULL, duration_ms = 0, \
         updated_at = now() WHERE id = $1",
    )
    .bind(run_id)
    .bind(total_count)
    .bind(cursor)
    .bind(processed)
    .bind(changed)
    .bind(unchanged)
    .bind(batch_count)
    .bind(pass_count)
    .execute(&mut *tx)
    .await
    .map_err(MarketingService::db_error)?;

    tx.commit().await.map_err(MarketingService::db_error)?;
    Ok(Some(PassStart {
        cursor,
        batch_size: row.batch_size.clamp(1, 10_000),
    }))
}

async fn write_finish_audit_on(
    tx: &mut Transaction<'_, Postgres>,
    row: &GrowthLevelRecalcRunRow,
    succeeded: bool,
) -> Result<(), AppError> {
    let actor: Option<(Option<i64>, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT u.id, u.name, r.name FROM admin_user u JOIN role r ON r.id = u.role_id WHERE u.id = $1",
    )
    .bind(row.requested_by)
    .fetch_optional(&mut **tx)
    .await
    .map_err(MarketingService::db_error)?;
    let (actor_id, actor_name, actor_role) = match actor {
        Some((id, name, role)) => (id, name.unwrap_or_default(), role.unwrap_or_default()),
        None => (row.requested_by, String::new(), String::new()),
    };
    let fields: Vec<String> =
        serde_json::from_value(row.changed_fields.clone()).unwrap_or_default();
    let field_count = fields.len();
    let after = json!({
        "run_id": row.id,
        "trigger_level_id": row.trigger_level_id,
        "trigger_action": row.trigger_action,
        "status": row.status,
        "changed_fields": fields,
        "changed_field_count": field_count,
        "total_count": row.total_count,
        "processed_count": row.processed_count,
        "changed_count": row.changed_count,
        "unchanged_count": row.unchanged_count,
        "failed_count": row.failed_count,
        "batch_count": row.batch_count,
        "pass_count": row.pass_count,
        "retry_count": row.retry_count,
        "duration_ms": row.duration_ms,
    });
    let result: i16 = if succeeded { 1 } else { 0 };
    let error_code = if succeeded {
        None
    } else {
        Some("GROWTH_RECALC_FAILED")
    };
    insert_recalc_op_log(
        tx,
        actor_id,
        &actor_name,
        &actor_role,
        "level.recalc_finish",
        row.id,
        Some(format!("level:{}", row.trigger_level_id)),
        None,
        after,
        result,
        error_code,
        None,
    )
    .await
    .map_err(MarketingService::db_error)
}

async fn mark_run_failed(
    pool: &PgPool,
    run_id: i64,
    err: &sqlx::Error,
    elapsed_ms: i64,
) -> Result<GrowthLevelRecalcRunRow, AppError> {
    let summary = summarize_sqlx_error(err);
    let mut tx = pool.begin().await.map_err(MarketingService::db_error)?;
    let row: Option<GrowthLevelRecalcRunRow> = sqlx::query_as(&format!(
        "SELECT {RECALC_COLUMNS} FROM growth_level_recalc_run WHERE id = $1 FOR UPDATE"
    ))
    .bind(run_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(MarketingService::db_error)?;
    let Some(row) = row else {
        tx.rollback().await.map_err(MarketingService::db_error)?;
        return Err(AppError::not_found(
            "GROWTH_RECALC_NOT_FOUND",
            "重算运行记录不存在",
        ));
    };
    let failed_count = (row.total_count - row.processed_count).max(0);
    let updated: GrowthLevelRecalcRunRow = sqlx::query_as(&format!(
        "UPDATE growth_level_recalc_run SET status = 'failed', failed_count = $2, \
         last_error = $3, finished_at = now(), duration_ms = $4, updated_at = now() \
         WHERE id = $1 RETURNING {RECALC_COLUMNS}"
    ))
    .bind(run_id)
    .bind(failed_count)
    .bind(&summary)
    .bind(elapsed_ms)
    .fetch_one(&mut *tx)
    .await
    .map_err(MarketingService::db_error)?;
    write_finish_audit_on(&mut tx, &updated, false).await?;
    tx.commit().await.map_err(MarketingService::db_error)?;
    tracing::error!(
        run_id = updated.id,
        failed_count = updated.failed_count,
        duration_ms = elapsed_ms,
        error = %summary,
        "growth level recalc run failed"
    );
    Ok(updated)
}

async fn execute_run(pool: &PgPool, run_id: i64) -> Result<GrowthLevelRecalcRunView, AppError> {
    loop {
        let Some(start) = start_pass(pool, run_id).await? else {
            let row = load_run_view(pool, run_id).await?.ok_or_else(|| {
                AppError::not_found("GROWTH_RECALC_NOT_FOUND", "重算运行记录不存在")
            })?;
            return Ok(row.into_view());
        };
        let pass_instant = Instant::now();
        let mut cursor = start.cursor;

        loop {
            let elapsed_ms = pass_instant.elapsed().as_millis() as i64;
            let mut attempt: u32 = 0;
            let outcome = loop {
                attempt += 1;
                match process_one_batch(pool, run_id, cursor, start.batch_size, elapsed_ms).await {
                    Ok(outcome) => break Ok(outcome),
                    Err(err) if attempt < MAX_BATCH_RETRY && is_transient_recalc_error(&err) => {
                        tokio::time::sleep(Duration::from_millis(40 * u64::from(attempt))).await;
                    }
                    Err(err) => break Err(err),
                }
            };

            match outcome {
                Ok(Some(batch)) => {
                    cursor = batch.next_cursor;
                    if !batch.has_more {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(INTER_BATCH_SLEEP_MS)).await;
                }
                Ok(None) => break,
                Err(err) => {
                    let failed = mark_run_failed(
                        pool,
                        run_id,
                        &err,
                        pass_instant.elapsed().as_millis() as i64,
                    )
                    .await?;
                    return Ok(failed.into_view());
                }
            }
        }

        let elapsed_ms = pass_instant.elapsed().as_millis() as i64;
        let mut tx = pool.begin().await.map_err(MarketingService::db_error)?;
        let row: GrowthLevelRecalcRunRow = sqlx::query_as(&format!(
            "SELECT {RECALC_COLUMNS} FROM growth_level_recalc_run WHERE id = $1 FOR UPDATE"
        ))
        .bind(run_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(MarketingService::db_error)?;

        if row.rerun_requested {
            let total_next: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM growth_account")
                .fetch_one(&mut *tx)
                .await
                .map_err(MarketingService::db_error)?;
            sqlx::query(
                "UPDATE growth_level_recalc_run SET rerun_requested = FALSE, last_user_id = 0, \
                 total_count = $2, processed_count = 0, changed_count = 0, unchanged_count = 0, \
                 failed_count = 0, batch_count = 0, pass_count = pass_count + 1, \
                 duration_ms = $3, updated_at = now() WHERE id = $1",
            )
            .bind(run_id)
            .bind(total_next)
            .bind(elapsed_ms)
            .execute(&mut *tx)
            .await
            .map_err(MarketingService::db_error)?;
            tx.commit().await.map_err(MarketingService::db_error)?;
            continue;
        }

        let done: GrowthLevelRecalcRunRow = sqlx::query_as(&format!(
            "UPDATE growth_level_recalc_run SET status = 'succeeded', finished_at = now(), \
             duration_ms = $2, last_error = NULL, updated_at = now() \
             WHERE id = $1 RETURNING {RECALC_COLUMNS}"
        ))
        .bind(run_id)
        .bind(elapsed_ms)
        .fetch_one(&mut *tx)
        .await
        .map_err(MarketingService::db_error)?;
        write_finish_audit_on(&mut tx, &done, true).await?;
        tx.commit().await.map_err(MarketingService::db_error)?;
        tracing::info!(
            run_id = done.id,
            processed_count = done.processed_count,
            changed_count = done.changed_count,
            batch_count = done.batch_count,
            pass_count = done.pass_count,
            duration_ms = done.duration_ms,
            "growth level recalc run succeeded"
        );
        return Ok(done.into_view());
    }
}

/// 非阻塞尝试接管 worker 执行锁并驱动当前活动运行至完成（或本轮无可执行活动运行）。
pub(crate) async fn drive_recalc_worker(
    pool: &PgPool,
) -> Result<Option<GrowthLevelRecalcRunView>, AppError> {
    let mut lock_conn = pool.acquire().await.map_err(MarketingService::db_error)?;
    let locked: bool = sqlx::query_scalar(
        "SELECT pg_try_advisory_lock(hashtextextended($1 || current_schema(), 0))",
    )
    .bind(worker_lock_sql_name())
    .fetch_one(&mut *lock_conn)
    .await
    .map_err(MarketingService::db_error)?;

    if !locked {
        lock_conn.close().await.ok();
        return Ok(None);
    }

    let mut last: Option<GrowthLevelRecalcRunView> = None;
    let mut result: Result<(), AppError> = Ok(());
    loop {
        let active: Option<i64> = match sqlx::query_scalar(
            "SELECT id FROM growth_level_recalc_run WHERE status IN ('pending', 'running') \
             ORDER BY id ASC LIMIT 1",
        )
        .fetch_optional(&mut *lock_conn)
        .await
        {
            Ok(v) => v,
            Err(err) => {
                result = Err(MarketingService::db_error(err));
                break;
            }
        };
        let Some(run_id) = active else {
            break;
        };
        match execute_run(pool, run_id).await {
            Ok(view) => {
                // 若运行失败也已落 failed 终态，不把它当成活跃任务重跑
                if view.status == GROWTH_RECALC_FAILED {
                    last = Some(view);
                    break;
                }
                last = Some(view);
            }
            Err(err) => {
                result = Err(err);
                break;
            }
        }
    }

    let _ = sqlx::query("SELECT pg_advisory_unlock(hashtextextended($1 || current_schema(), 0))")
        .bind(worker_lock_sql_name())
        .execute(&mut *lock_conn)
        .await;
    // 关闭物理连接，确保会话级 advisory lock 由 PG 会话结束时必然释放，不污染连接池
    lock_conn.close().await.ok();

    result.map(|()| last)
}

impl MarketingService {
    pub fn spawn_growth_level_recalc_worker(&self) {
        let pool = self.pool.clone();
        tokio::spawn(async move {
            if let Err(err) = drive_recalc_worker(&pool).await {
                tracing::warn!(error = %err, "growth level recalc background worker exited with error");
            }
        });
    }

    /// 供服务启动/周期恢复任务调用：非阻塞接管未完成重算，已由其他 worker 执行时立即返回 None。
    pub async fn drive_growth_level_recalc(
        &self,
    ) -> Result<Option<GrowthLevelRecalcRunView>, AppError> {
        drive_recalc_worker(&self.pool).await
    }

    pub async fn admin_list_growth_level_recalc(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        query: GrowthLevelRecalcQuery,
    ) -> Result<GrowthLevelRecalcListResponse, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_READ,
            "level.recalc_read",
            "growth_level_recalc_run",
            meta,
        )
        .await?;
        let limit = query.limit.unwrap_or(20).clamp(1, 100) as i64;
        let rows: Vec<GrowthLevelRecalcRunRow> = sqlx::query_as(&format!(
            "SELECT {RECALC_COLUMNS} FROM growth_level_recalc_run ORDER BY id DESC LIMIT $1"
        ))
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(GrowthLevelRecalcListResponse {
            items: rows
                .into_iter()
                .map(GrowthLevelRecalcRunRow::into_view)
                .collect(),
        })
    }

    pub async fn admin_get_growth_level_recalc(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        run_id: i64,
    ) -> Result<GrowthLevelRecalcRunView, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_READ,
            "level.recalc_read",
            "growth_level_recalc_run",
            meta,
        )
        .await?;
        let row = load_run_view(&self.pool, run_id)
            .await?
            .ok_or_else(|| AppError::not_found("GROWTH_RECALC_NOT_FOUND", "重算运行记录不存在"))?;
        Ok(row.into_view())
    }

    /// 失败/中断运行可重入：重置游标与计数后异步重跑（已成功运行幂等返回，不重复执行）。
    pub async fn admin_retry_growth_level_recalc(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        run_id: i64,
    ) -> Result<GrowthLevelRecalcRunView, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_CONFIG,
            "level.recalc_retry",
            "growth_level_recalc_run",
            meta,
        )
        .await?;

        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        acquire_enqueue_lock_on(&mut tx).await?;
        let target: Option<GrowthLevelRecalcRunRow> = sqlx::query_as(&format!(
            "SELECT {RECALC_COLUMNS} FROM growth_level_recalc_run WHERE id = $1 FOR UPDATE"
        ))
        .bind(run_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some(target) = target else {
            tx.rollback().await.map_err(Self::db_error)?;
            return Err(AppError::not_found(
                "GROWTH_RECALC_NOT_FOUND",
                "重算运行记录不存在",
            ));
        };
        if target.status == GROWTH_RECALC_SUCCEEDED {
            tx.commit().await.map_err(Self::db_error)?;
            return Ok(target.into_view());
        }

        // 若已有其他活动运行，合并进该活动运行并标记补跑，仍保持“同一时刻仅一个活动任务”
        let other_active: Option<GrowthLevelRecalcRunRow> = sqlx::query_as(&format!(
            "SELECT {RECALC_COLUMNS} FROM growth_level_recalc_run \
             WHERE status IN ('pending', 'running') AND id <> $1 ORDER BY id ASC LIMIT 1 FOR UPDATE"
        ))
        .bind(run_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;

        let (updated, return_id) = if let Some(other) = other_active {
            let row: GrowthLevelRecalcRunRow = sqlx::query_as(&format!(
                "UPDATE growth_level_recalc_run SET rerun_requested = TRUE, updated_at = now() \
                 WHERE id = $1 RETURNING {RECALC_COLUMNS}"
            ))
            .bind(other.id)
            .fetch_one(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            (row, other.id)
        } else {
            let row: GrowthLevelRecalcRunRow = sqlx::query_as(&format!(
                "UPDATE growth_level_recalc_run SET status = 'pending', last_user_id = 0, \
                 total_count = 0, processed_count = 0, changed_count = 0, unchanged_count = 0, \
                 failed_count = 0, batch_count = 0, pass_count = 0, rerun_requested = FALSE, \
                 duration_ms = 0, last_error = NULL, started_at = NULL, finished_at = NULL, \
                 retry_count = retry_count + 1, updated_at = now() WHERE id = $1 \
                 RETURNING {RECALC_COLUMNS}"
            ))
            .bind(run_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            (row, run_id)
        };

        let fields: Vec<String> =
            serde_json::from_value(updated.changed_fields.clone()).unwrap_or_default();
        let field_count = fields.len();
        insert_recalc_op_log(
            &mut tx,
            Some(actor.operator_id),
            &actor.operator_name,
            &actor.role_name,
            "level.recalc_retry",
            return_id,
            Some(format!("level:{}", target.trigger_level_id)),
            Some(json!({ "status": target.status })),
            json!({
                "changed_fields": fields,
                "changed_field_count": field_count,
                "status": updated.status,
                "retry_count": updated.retry_count,
            }),
            1,
            None,
            Some(meta),
        )
        .await
        .map_err(Self::db_error)?;

        tx.commit().await.map_err(Self::db_error)?;
        self.spawn_growth_level_recalc_worker();
        Ok(updated.into_view())
    }
}
