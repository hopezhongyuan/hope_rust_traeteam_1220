use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};
use shop_domain::inventory::{DRAFT_RETENTION_DAYS, LEDGER_RETENTION_DAYS, LOW_STOCK_THRESHOLD};
use shop_domain::product::{
    shanghai_date, AppError, Clock, OperationLogEntry, OperationLogGateway,
};
use sqlx::{PgConnection, PgPool};

use super::model::{BalanceRow, LedgerRow};

pub struct InventoryService {
    pub(crate) pool: PgPool,
    pub(crate) operation_log: Arc<dyn OperationLogGateway>,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) summary_cache: super::balance::SummaryCache,
}

pub(crate) struct NewLedger<'a> {
    pub sku_id: i64,
    pub biz_type: &'a str,
    pub change_qty: i32,
    pub on_hand_before: i32,
    pub on_hand_after: i32,
    pub locked_before: i32,
    pub locked_after: i32,
    pub doc_type: &'a str,
    pub doc_no: &'a str,
    pub idempotency_key: &'a str,
    pub operator_id: Option<i64>,
    pub operator_name: &'a str,
    pub created_at: DateTime<Utc>,
}

impl InventoryService {
    pub fn new(
        pool: PgPool,
        operation_log: Arc<dyn OperationLogGateway>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            pool,
            operation_log,
            clock,
            summary_cache: super::balance::SummaryCache::new(),
        }
    }

    pub(crate) fn now(&self) -> DateTime<Utc> {
        self.clock.now()
    }

    pub(crate) fn draft_cutoff(&self) -> DateTime<Utc> {
        self.now() - Duration::days(DRAFT_RETENTION_DAYS)
    }

    pub(crate) fn retention_cutoff(&self) -> DateTime<Utc> {
        self.now() - Duration::days(LEDGER_RETENTION_DAYS)
    }

    pub(crate) fn ensure_within_retention(
        created_at: DateTime<Utc>,
        cutoff: DateTime<Utc>,
    ) -> Result<(), AppError> {
        if created_at < cutoff {
            return Err(AppError::not_found(
                "DOC_ARCHIVED",
                "单据已超过 2 年保留期，不再提供查询",
            ));
        }
        Ok(())
    }

    pub(crate) fn db_error(err: sqlx::Error) -> AppError {
        if let Some(app) = Self::constraint_error(&err) {
            return app;
        }
        tracing::error!(error = %err, "database error");
        AppError::internal("数据库操作失败")
    }

    pub(crate) fn constraint_error(err: &sqlx::Error) -> Option<AppError> {
        let sqlx::Error::Database(db) = err else {
            return None;
        };
        if db.code().as_deref() != Some("23505") {
            return None;
        }
        match db.constraint() {
            Some("uk_inventory_ledger_idem") => Some(AppError::conflict(
                "IDEMPOTENCY_CONFLICT",
                "幂等键冲突，请重试或查询原结果",
            )),
            Some("pk_stocktake_draft_sku") | Some("stocktake_draft_sku_pkey") => Some(
                AppError::conflict("STOCKTAKE_DRAFT_EXISTS", "该 SKU 已存在草稿盘点单"),
            ),
            Some("uk_stock_in_initial_source") => Some(AppError::conflict(
                "INITIAL_ORDER_EXISTS",
                "该商品已存在初始入库单",
            )),
            _ => None,
        }
    }

    pub(crate) fn is_unique_violation(err: &sqlx::Error, constraint: &str) -> bool {
        let sqlx::Error::Database(db) = err else {
            return false;
        };
        db.code().as_deref() == Some("23505") && db.constraint() == Some(constraint)
    }

    pub(crate) async fn next_doc_no(
        conn: &mut PgConnection,
        prefix: &str,
        now: DateTime<Utc>,
    ) -> Result<String, AppError> {
        let date = shanghai_date(now);
        let seq: i32 = sqlx::query_scalar(
            "INSERT INTO inventory_doc_seq (prefix, seq_date, last_seq) VALUES ($1, $2, 1) \
             ON CONFLICT (prefix, seq_date) DO UPDATE \
             SET last_seq = inventory_doc_seq.last_seq + 1 \
             RETURNING last_seq",
        )
        .bind(prefix)
        .bind(date)
        .fetch_one(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        Ok(format!("{prefix}{}{seq:03}", date.format("%Y%m%d")))
    }

    pub(crate) async fn ensure_active_sku(
        conn: &mut PgConnection,
        sku_id: i64,
    ) -> Result<(), AppError> {
        let found: Option<i64> =
            sqlx::query_scalar("SELECT id FROM sku WHERE id = $1 AND deleted_at IS NULL")
                .bind(sku_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(Self::db_error)?;
        if found.is_none() {
            return Err(AppError::not_found(
                "SKU_NOT_FOUND",
                format!("SKU {sku_id} 不存在"),
            ));
        }
        Ok(())
    }

    pub(crate) async fn ensure_balance_row(
        conn: &mut PgConnection,
        sku_id: i64,
        now: DateTime<Utc>,
    ) -> Result<(), AppError> {
        sqlx::query(
            "INSERT INTO inventory_balance (sku_id, on_hand, locked, version, updated_at) \
             VALUES ($1, 0, 0, 0, $2) ON CONFLICT (sku_id) DO NOTHING",
        )
        .bind(sku_id)
        .bind(now)
        .execute(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        Ok(())
    }

    pub(crate) async fn load_balance_for_update(
        conn: &mut PgConnection,
        sku_id: i64,
    ) -> Result<Option<BalanceRow>, AppError> {
        sqlx::query_as::<_, BalanceRow>(
            "SELECT sku_id, on_hand, locked, version, updated_at \
             FROM inventory_balance WHERE sku_id = $1 FOR UPDATE",
        )
        .bind(sku_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)
    }

    pub(crate) async fn load_balance(
        conn: &mut PgConnection,
        sku_id: i64,
    ) -> Result<Option<BalanceRow>, AppError> {
        sqlx::query_as::<_, BalanceRow>(
            "SELECT sku_id, on_hand, locked, version, updated_at \
             FROM inventory_balance WHERE sku_id = $1",
        )
        .bind(sku_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)
    }

    pub(crate) async fn insert_ledger(
        conn: &mut PgConnection,
        ledger: NewLedger<'_>,
    ) -> Result<LedgerRow, sqlx::Error> {
        sqlx::query_as::<_, LedgerRow>(
            "INSERT INTO inventory_ledger \
             (sku_id, biz_type, change_qty, on_hand_before, on_hand_after, locked_before, locked_after, \
              doc_type, doc_no, idempotency_key, operator_id, operator_name, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13) \
             RETURNING id, sku_id, biz_type, change_qty, on_hand_before, on_hand_after, \
                       locked_before, locked_after, doc_type, doc_no, idempotency_key, \
                       operator_id, operator_name, created_at",
        )
        .bind(ledger.sku_id)
        .bind(ledger.biz_type)
        .bind(ledger.change_qty)
        .bind(ledger.on_hand_before)
        .bind(ledger.on_hand_after)
        .bind(ledger.locked_before)
        .bind(ledger.locked_after)
        .bind(ledger.doc_type)
        .bind(ledger.doc_no)
        .bind(ledger.idempotency_key)
        .bind(ledger.operator_id)
        .bind(ledger.operator_name)
        .bind(ledger.created_at)
        .fetch_one(&mut *conn)
        .await
    }

    pub(crate) async fn load_ledger_by_key(
        conn: &mut PgConnection,
        key: &str,
    ) -> Result<Option<LedgerRow>, AppError> {
        sqlx::query_as::<_, LedgerRow>(
            "SELECT id, sku_id, biz_type, change_qty, on_hand_before, on_hand_after, \
                    locked_before, locked_after, doc_type, doc_no, idempotency_key, \
                    operator_id, operator_name, created_at \
             FROM inventory_ledger WHERE idempotency_key = $1",
        )
        .bind(key)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)
    }

    pub(crate) async fn record_operation_log(&self, entry: OperationLogEntry) {
        if let Err(err) = self.operation_log.record(entry).await {
            tracing::warn!(error = %err, "operation log gateway failed");
        }
    }

    pub async fn purge_expired_drafts(&self) -> Result<u64, AppError> {
        let cutoff = self.draft_cutoff();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        sqlx::query(
            "DELETE FROM stocktake_draft_sku WHERE sku_id IN ( \
                SELECT i.sku_id FROM stocktake_item i \
                JOIN stocktake_order o ON o.id = i.order_id \
                WHERE o.status = 'draft' AND o.created_at < $1)",
        )
        .bind(cutoff)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let stocktake =
            sqlx::query("DELETE FROM stocktake_order WHERE status = 'draft' AND created_at < $1")
                .bind(cutoff)
                .execute(&mut *tx)
                .await
                .map_err(Self::db_error)?
                .rows_affected();
        let stock_in =
            sqlx::query("DELETE FROM stock_in_order WHERE status = 'draft' AND created_at < $1")
                .bind(cutoff)
                .execute(&mut *tx)
                .await
                .map_err(Self::db_error)?
                .rows_affected();
        let stock_out =
            sqlx::query("DELETE FROM stock_out_order WHERE status = 'draft' AND created_at < $1")
                .bind(cutoff)
                .execute(&mut *tx)
                .await
                .map_err(Self::db_error)?
                .rows_affected();
        tx.commit().await.map_err(Self::db_error)?;
        Ok(stocktake + stock_in + stock_out)
    }

    pub(crate) fn system_operator(operator_id: Option<i64>) -> (Option<i64>, String) {
        match operator_id {
            Some(id) if id != 0 => (Some(id), format!("admin:{id}")),
            _ => (None, "system".to_string()),
        }
    }

    pub(crate) fn low_stock_threshold() -> i32 {
        LOW_STOCK_THRESHOLD
    }

    pub(crate) fn normalize_pagination(
        page: Option<u32>,
        page_size: Option<u32>,
        default_size: u32,
    ) -> Result<(u32, u32), AppError> {
        let page = page.unwrap_or(1);
        let page_size = page_size.unwrap_or(default_size);
        if page == 0 {
            return Err(AppError::validation("page", "页码需从 1 开始"));
        }
        if !(1..=100).contains(&page_size) {
            return Err(AppError::validation("page_size", "每页条数需为 1–100"));
        }
        Ok((page, page_size))
    }

    pub(crate) fn escape_like(keyword: &str) -> String {
        keyword
            .replace('!', "!!")
            .replace('%', "!%")
            .replace('_', "!_")
    }
}
