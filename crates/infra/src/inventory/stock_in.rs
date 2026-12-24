use std::collections::HashSet;

use chrono::{DateTime, Utc};
use serde_json::json;
use shop_domain::inventory::*;
use shop_domain::product::{AppError, OperationLogEntry};
use sqlx::{PgConnection, Postgres, QueryBuilder};

use super::model::{StockInItemRow, StockInOrderRow};
use super::service::{InventoryService, NewLedger};

#[derive(Debug, Clone)]
pub(crate) struct NormalizedDocItem {
    pub sku_id: i64,
    pub qty: i32,
    pub remark: Option<String>,
}

pub(crate) fn normalize_doc_items(
    items: &[StockDocItemInput],
) -> Result<Vec<NormalizedDocItem>, AppError> {
    if items.is_empty() {
        return Err(AppError::validation("items", "单据明细至少需要 1 行"));
    }
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        validate_doc_item_qty(item.qty)?;
        if !seen.insert(item.sku_id) {
            return Err(AppError::validation(
                "items",
                format!("第 {} 行 SKU {} 重复", index + 1, item.sku_id),
            ));
        }
        let remark = validate_remark(item.remark.as_deref(), "items")?;
        out.push(NormalizedDocItem {
            sku_id: item.sku_id,
            qty: item.qty,
            remark,
        });
    }
    Ok(out)
}

impl InventoryService {
    pub(crate) fn stock_in_dto(row: &StockInOrderRow) -> StockInOrderDto {
        StockInOrderDto {
            id: row.id,
            doc_no: row.doc_no.clone(),
            status: row.status.clone(),
            source_type: row.source_type.clone(),
            source_id: row.source_id,
            remark: row.remark.clone(),
            item_count: row.item_count,
            total_qty: row.total_qty,
            created_by: row.created_by,
            submitted_at: row.submitted_at,
            created_at: row.created_at,
        }
    }

    pub(crate) fn stock_in_detail(
        row: &StockInOrderRow,
        items: &[StockInItemRow],
    ) -> StockInOrderDetail {
        StockInOrderDetail {
            id: row.id,
            doc_no: row.doc_no.clone(),
            status: row.status.clone(),
            source_type: row.source_type.clone(),
            source_id: row.source_id,
            remark: row.remark.clone(),
            item_count: row.item_count,
            total_qty: row.total_qty,
            created_by: row.created_by,
            submitted_at: row.submitted_at,
            created_at: row.created_at,
            items: items
                .iter()
                .map(|item| StockInItemDto {
                    id: item.id,
                    sku_id: item.sku_id,
                    sku_code: item.sku_code.clone(),
                    product_name: item.product_name.clone(),
                    spec_text: item.spec_text.clone(),
                    qty: item.qty,
                    remark: item.remark.clone(),
                })
                .collect(),
        }
    }

    pub(crate) async fn load_stock_in_order(
        conn: &mut PgConnection,
        id: i64,
        for_update: bool,
    ) -> Result<Option<StockInOrderRow>, AppError> {
        let sql = if for_update {
            "SELECT id, doc_no, status, source_type, source_id, remark, item_count, total_qty, \
                    created_by, submitted_at, created_at \
             FROM stock_in_order WHERE id = $1 FOR UPDATE"
        } else {
            "SELECT id, doc_no, status, source_type, source_id, remark, item_count, total_qty, \
                    created_by, submitted_at, created_at \
             FROM stock_in_order WHERE id = $1"
        };
        sqlx::query_as::<_, StockInOrderRow>(sql)
            .bind(id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(Self::db_error)
    }

    pub(crate) async fn load_stock_in_items(
        conn: &mut PgConnection,
        order_id: i64,
    ) -> Result<Vec<StockInItemRow>, AppError> {
        sqlx::query_as::<_, StockInItemRow>(
            "SELECT i.id, i.sku_id, s.code AS sku_code, p.name AS product_name, \
                    s.spec_text, i.qty, i.remark \
             FROM stock_in_item i \
             LEFT JOIN sku s ON s.id = i.sku_id \
             LEFT JOIN product p ON p.id = s.product_id \
             WHERE i.order_id = $1 ORDER BY i.id ASC",
        )
        .bind(order_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)
    }

    async fn expire_stock_in<T>(
        mut tx: sqlx::Transaction<'_, Postgres>,
        order_id: i64,
    ) -> Result<T, AppError> {
        sqlx::query("DELETE FROM stock_in_order WHERE id = $1")
            .bind(order_id)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        Err(AppError::not_found(
            "DOC_EXPIRED",
            "草稿已超过 30 天保留期，已被清理",
        ))
    }

    fn stock_in_log_value(detail: &StockInOrderDetail) -> serde_json::Value {
        json!({
            "id": detail.id,
            "doc_no": detail.doc_no,
            "status": detail.status,
            "source_type": detail.source_type,
            "source_id": detail.source_id,
            "remark": detail.remark,
            "item_count": detail.item_count,
            "total_qty": detail.total_qty,
        })
    }

    pub async fn create_stock_in(
        &self,
        operator_id: i64,
        req: StockInCreateRequest,
    ) -> Result<StockInOrderDetail, AppError> {
        let remark = validate_remark(req.remark.as_deref(), "remark")?;
        let items = normalize_doc_items(&req.items)?;
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        for item in &items {
            Self::ensure_active_sku(&mut tx, item.sku_id).await?;
        }
        let doc_no = Self::next_doc_no(&mut tx, "RK", now).await?;
        let item_count = items.len() as i32;
        let total_qty: i32 = items
            .iter()
            .try_fold(0i32, |acc, item| acc.checked_add(item.qty))
            .ok_or_else(|| AppError::validation("items", "合计数量超出范围"))?;
        let order = sqlx::query_as::<_, StockInOrderRow>(
            "INSERT INTO stock_in_order \
             (doc_no, status, source_type, source_id, remark, item_count, total_qty, created_by, created_at) \
             VALUES ($1, 'draft', 'manual', NULL, $2, $3, $4, $5, $6) \
             RETURNING id, doc_no, status, source_type, source_id, remark, item_count, total_qty, \
                       created_by, submitted_at, created_at",
        )
        .bind(&doc_no)
        .bind(&remark)
        .bind(item_count)
        .bind(total_qty)
        .bind(operator_id)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        for item in &items {
            sqlx::query(
                "INSERT INTO stock_in_item (order_id, sku_id, qty, remark) VALUES ($1, $2, $3, $4)",
            )
            .bind(order.id)
            .bind(item.sku_id)
            .bind(item.qty)
            .bind(&item.remark)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        }
        let item_rows = Self::load_stock_in_items(&mut tx, order.id).await?;
        tx.commit().await.map_err(Self::db_error)?;
        let detail = Self::stock_in_detail(&order, &item_rows);
        self.record_operation_log(OperationLogEntry {
            operator_id,
            module: "inventory",
            action: "inventory.in.create".to_string(),
            target_type: "stock_in_order",
            target_id: detail.id,
            target_no: Some(detail.doc_no.clone()),
            before: None,
            after: Some(Self::stock_in_log_value(&detail)),
        })
        .await;
        Ok(detail)
    }

    pub async fn update_stock_in(
        &self,
        operator_id: i64,
        order_id: i64,
        req: StockInUpdateRequest,
    ) -> Result<StockInOrderDetail, AppError> {
        let cutoff = self.draft_cutoff();
        let retention_cutoff = self.retention_cutoff();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let Some(order) = Self::load_stock_in_order(&mut tx, order_id, true).await? else {
            return Err(AppError::not_found("DOC_NOT_FOUND", "入库单不存在"));
        };
        if order.status == "draft" && order.created_at < cutoff {
            return Self::expire_stock_in(tx, order_id).await;
        }
        Self::ensure_within_retention(order.created_at, retention_cutoff)?;
        if order.status != "draft" {
            return Err(AppError::conflict(
                "DOC_NOT_DRAFT",
                "单据已提交，不可编辑或删除",
            ));
        }
        let before_items = Self::load_stock_in_items(&mut tx, order_id).await?;
        let before = Self::stock_in_detail(&order, &before_items);
        let remark = match req.remark {
            Some(value) => validate_remark(Some(&value), "remark")?,
            None => order.remark.clone(),
        };
        let (item_count, total_qty) = match &req.items {
            Some(raw_items) => {
                let items = normalize_doc_items(raw_items)?;
                for item in &items {
                    Self::ensure_active_sku(&mut tx, item.sku_id).await?;
                }
                sqlx::query("DELETE FROM stock_in_item WHERE order_id = $1")
                    .bind(order_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(Self::db_error)?;
                for item in &items {
                    sqlx::query(
                        "INSERT INTO stock_in_item (order_id, sku_id, qty, remark) \
                         VALUES ($1, $2, $3, $4)",
                    )
                    .bind(order_id)
                    .bind(item.sku_id)
                    .bind(item.qty)
                    .bind(&item.remark)
                    .execute(&mut *tx)
                    .await
                    .map_err(Self::db_error)?;
                }
                let total: i32 = items
                    .iter()
                    .try_fold(0i32, |acc, item| acc.checked_add(item.qty))
                    .ok_or_else(|| AppError::validation("items", "合计数量超出范围"))?;
                (items.len() as i32, total)
            }
            None => (order.item_count, order.total_qty),
        };
        let updated = sqlx::query_as::<_, StockInOrderRow>(
            "UPDATE stock_in_order SET remark = $2, item_count = $3, total_qty = $4 \
             WHERE id = $1 \
             RETURNING id, doc_no, status, source_type, source_id, remark, item_count, total_qty, \
                       created_by, submitted_at, created_at",
        )
        .bind(order_id)
        .bind(&remark)
        .bind(item_count)
        .bind(total_qty)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let items = Self::load_stock_in_items(&mut tx, order_id).await?;
        tx.commit().await.map_err(Self::db_error)?;
        let detail = Self::stock_in_detail(&updated, &items);
        self.record_operation_log(OperationLogEntry {
            operator_id,
            module: "inventory",
            action: "inventory.in.update".to_string(),
            target_type: "stock_in_order",
            target_id: detail.id,
            target_no: Some(detail.doc_no.clone()),
            before: Some(Self::stock_in_log_value(&before)),
            after: Some(Self::stock_in_log_value(&detail)),
        })
        .await;
        Ok(detail)
    }

    pub async fn delete_stock_in(&self, operator_id: i64, order_id: i64) -> Result<(), AppError> {
        let cutoff = self.draft_cutoff();
        let retention_cutoff = self.retention_cutoff();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let Some(order) = Self::load_stock_in_order(&mut tx, order_id, true).await? else {
            return Err(AppError::not_found("DOC_NOT_FOUND", "入库单不存在"));
        };
        if order.status == "draft" && order.created_at < cutoff {
            return Self::expire_stock_in(tx, order_id).await;
        }
        Self::ensure_within_retention(order.created_at, retention_cutoff)?;
        if order.status != "draft" {
            return Err(AppError::conflict(
                "DOC_NOT_DRAFT",
                "单据已提交，不可编辑或删除",
            ));
        }
        let items = Self::load_stock_in_items(&mut tx, order_id).await?;
        let before = Self::stock_in_detail(&order, &items);
        sqlx::query("DELETE FROM stock_in_order WHERE id = $1")
            .bind(order_id)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        self.record_operation_log(OperationLogEntry {
            operator_id,
            module: "inventory",
            action: "inventory.in.delete".to_string(),
            target_type: "stock_in_order",
            target_id: order_id,
            target_no: Some(order.doc_no),
            before: Some(Self::stock_in_log_value(&before)),
            after: None,
        })
        .await;
        Ok(())
    }

    pub async fn submit_stock_in(
        &self,
        operator_id: i64,
        order_id: i64,
    ) -> Result<StockInOrderDetail, AppError> {
        let cutoff = self.draft_cutoff();
        let retention_cutoff = self.retention_cutoff();
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let Some(order) = Self::load_stock_in_order(&mut tx, order_id, true).await? else {
            return Err(AppError::not_found("DOC_NOT_FOUND", "入库单不存在"));
        };
        if order.status == "draft" && order.created_at < cutoff {
            return Self::expire_stock_in(tx, order_id).await;
        }
        Self::ensure_within_retention(order.created_at, retention_cutoff)?;
        if order.status == "submitted" {
            let items = Self::load_stock_in_items(&mut tx, order_id).await?;
            tx.commit().await.map_err(Self::db_error)?;
            return Ok(Self::stock_in_detail(&order, &items));
        }
        let items = Self::load_stock_in_items(&mut tx, order_id).await?;
        if items.is_empty() {
            return Err(AppError::validation("items", "单据明细至少需要 1 行"));
        }
        let mut sorted = items.clone();
        sorted.sort_by_key(|item| item.sku_id);
        let (operator_id_db, operator_name) = Self::system_operator(Some(operator_id));
        for item in &sorted {
            Self::ensure_balance_row(&mut tx, item.sku_id, now).await?;
            let balance = Self::load_balance_for_update(&mut tx, item.sku_id)
                .await?
                .ok_or_else(|| AppError::internal("库存余额行创建失败"))?;
            let on_hand_after = balance
                .on_hand
                .checked_add(item.qty)
                .ok_or_else(|| AppError::validation("items", "在库数量超出范围"))?;
            sqlx::query(
                "UPDATE inventory_balance SET on_hand = $2, version = version + 1, updated_at = $3 \
                 WHERE sku_id = $1",
            )
            .bind(item.sku_id)
            .bind(on_hand_after)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            let key = format!("in:{}:{}", order.doc_no, item.sku_id);
            Self::insert_ledger(
                &mut tx,
                NewLedger {
                    sku_id: item.sku_id,
                    biz_type: "in",
                    change_qty: item.qty,
                    on_hand_before: balance.on_hand,
                    on_hand_after,
                    locked_before: balance.locked,
                    locked_after: balance.locked,
                    doc_type: "stock_in",
                    doc_no: &order.doc_no,
                    idempotency_key: &key,
                    operator_id: operator_id_db,
                    operator_name: &operator_name,
                    created_at: now,
                },
            )
            .await
            .map_err(Self::db_error)?;
        }
        let updated = sqlx::query_as::<_, StockInOrderRow>(
            "UPDATE stock_in_order SET status = 'submitted', submitted_at = $2 WHERE id = $1 \
             RETURNING id, doc_no, status, source_type, source_id, remark, item_count, total_qty, \
                       created_by, submitted_at, created_at",
        )
        .bind(order_id)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let items = Self::load_stock_in_items(&mut tx, order_id).await?;
        tx.commit().await.map_err(Self::db_error)?;
        let detail = Self::stock_in_detail(&updated, &items);
        self.record_operation_log(OperationLogEntry {
            operator_id,
            module: "inventory",
            action: "inventory.in.submit".to_string(),
            target_type: "stock_in_order",
            target_id: detail.id,
            target_no: Some(detail.doc_no.clone()),
            before: Some(json!({ "status": "draft" })),
            after: Some(Self::stock_in_log_value(&detail)),
        })
        .await;
        Ok(detail)
    }

    pub async fn get_stock_in(&self, order_id: i64) -> Result<StockInOrderDetail, AppError> {
        let cutoff = self.draft_cutoff();
        let retention_cutoff = self.retention_cutoff();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let Some(order) = Self::load_stock_in_order(&mut tx, order_id, true).await? else {
            return Err(AppError::not_found("DOC_NOT_FOUND", "入库单不存在"));
        };
        if order.status == "draft" && order.created_at < cutoff {
            return Self::expire_stock_in(tx, order_id).await;
        }
        Self::ensure_within_retention(order.created_at, retention_cutoff)?;
        let items = Self::load_stock_in_items(&mut tx, order_id).await?;
        tx.commit().await.map_err(Self::db_error)?;
        Ok(Self::stock_in_detail(&order, &items))
    }

    pub async fn list_stock_in(
        &self,
        query: StockInQuery,
    ) -> Result<StockInOrderListResponse, AppError> {
        let (page, page_size) = Self::normalize_pagination(query.page, query.page_size, 20)?;
        if let Some(status) = query.status.as_deref() {
            if !matches!(status.trim(), "" | "draft" | "submitted") {
                return Err(AppError::validation(
                    "status",
                    "status 只能为 draft / submitted",
                ));
            }
        }
        if let Some(source_type) = query.source_type.as_deref() {
            if !matches!(source_type.trim(), "" | "initial" | "manual") {
                return Err(AppError::validation(
                    "source_type",
                    "source_type 只能为 initial / manual",
                ));
            }
        }
        self.purge_expired_drafts().await?;
        let retention_cutoff = self.retention_cutoff();
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let mut count_qb =
            QueryBuilder::<Postgres>::new("SELECT COUNT(*) FROM stock_in_order o WHERE 1 = 1");
        Self::push_stock_in_filters(&mut count_qb, &query, retention_cutoff);
        let total: i64 = count_qb
            .build_query_scalar()
            .fetch_one(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        let offset = ((page - 1) as i64) * (page_size as i64);
        let mut select_qb = QueryBuilder::<Postgres>::new(
            "SELECT o.id, o.doc_no, o.status, o.source_type, o.source_id, o.remark, \
                    o.item_count, o.total_qty, o.created_by, o.submitted_at, o.created_at \
             FROM stock_in_order o WHERE 1 = 1",
        );
        Self::push_stock_in_filters(&mut select_qb, &query, retention_cutoff);
        select_qb
            .push(" ORDER BY o.id DESC LIMIT ")
            .push_bind(page_size as i64)
            .push(" OFFSET ")
            .push_bind(offset);
        let rows = select_qb
            .build_query_as::<StockInOrderRow>()
            .fetch_all(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        let items = rows.iter().map(Self::stock_in_dto).collect::<Vec<_>>();
        let has_more = offset + (items.len() as i64) < total;
        Ok(StockInOrderListResponse {
            items,
            page,
            page_size,
            total,
            has_more,
        })
    }

    fn push_stock_in_filters(
        qb: &mut QueryBuilder<'_, Postgres>,
        query: &StockInQuery,
        retention_cutoff: DateTime<Utc>,
    ) {
        qb.push(" AND o.created_at >= ").push_bind(retention_cutoff);
        if let Some(doc_no) = query
            .doc_no
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let pattern = format!("%{}%", Self::escape_like(doc_no));
            qb.push(" AND o.doc_no ILIKE ")
                .push_bind(pattern)
                .push(" ESCAPE '!'");
        }
        if let Some(status) = query
            .status
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            qb.push(" AND o.status = ").push_bind(status.to_string());
        }
        if let Some(source_type) = query
            .source_type
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            qb.push(" AND o.source_type = ")
                .push_bind(source_type.to_string());
        }
        if let Some(from) = query.from {
            qb.push(" AND o.created_at >= ").push_bind(from);
        }
        if let Some(to) = query.to {
            qb.push(" AND o.created_at <= ").push_bind(to);
        }
    }
}
