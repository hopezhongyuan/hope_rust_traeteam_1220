use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use serde_json::json;
use shop_domain::inventory::*;
use shop_domain::product::{AppError, OperationLogEntry};
use sqlx::{PgConnection, Postgres, QueryBuilder};

use super::model::{StocktakeItemRawRow, StocktakeItemRow, StocktakeOrderRow};
use super::service::{InventoryService, NewLedger};

impl InventoryService {
    fn stocktake_dto(row: &StocktakeOrderRow, snapshot_stale: bool) -> StocktakeOrderDto {
        StocktakeOrderDto {
            id: row.id,
            doc_no: row.doc_no.clone(),
            scope: row.scope.clone(),
            category_id: row.category_id,
            status: row.status.clone(),
            snapshot_at: row.snapshot_at,
            remark: row.remark.clone(),
            item_count: row.item_count,
            created_by: row.created_by,
            submitted_at: row.submitted_at,
            created_at: row.created_at,
            snapshot_stale,
        }
    }

    fn stocktake_detail(
        row: &StocktakeOrderRow,
        items: &[StocktakeItemRow],
    ) -> StocktakeOrderDetail {
        let is_draft = row.status == "draft";
        let stale_skus = items
            .iter()
            .filter(|item| is_draft && item.current_on_hand != item.snapshot_qty)
            .map(|item| item.sku_id)
            .collect::<Vec<_>>();
        StocktakeOrderDetail {
            id: row.id,
            doc_no: row.doc_no.clone(),
            scope: row.scope.clone(),
            category_id: row.category_id,
            status: row.status.clone(),
            snapshot_at: row.snapshot_at,
            remark: row.remark.clone(),
            item_count: row.item_count,
            created_by: row.created_by,
            submitted_at: row.submitted_at,
            created_at: row.created_at,
            snapshot_stale: !stale_skus.is_empty(),
            stale_skus,
            items: items
                .iter()
                .map(|item| StocktakeItemDto {
                    id: item.id,
                    sku_id: item.sku_id,
                    sku_code: item.sku_code.clone(),
                    product_name: item.product_name.clone(),
                    spec_text: item.spec_text.clone(),
                    snapshot_qty: item.snapshot_qty,
                    actual_qty: item.actual_qty,
                    diff_qty: item.diff_qty,
                    current_on_hand: item.current_on_hand,
                    snapshot_stale: is_draft && item.current_on_hand != item.snapshot_qty,
                    remark: item.remark.clone(),
                })
                .collect(),
        }
    }

    async fn load_stocktake_order(
        conn: &mut PgConnection,
        id: i64,
        for_update: bool,
    ) -> Result<Option<StocktakeOrderRow>, AppError> {
        let sql = if for_update {
            "SELECT id, doc_no, scope, category_id, status, snapshot_at, remark, item_count, \
                    created_by, submitted_at, created_at \
             FROM stocktake_order WHERE id = $1 FOR UPDATE"
        } else {
            "SELECT id, doc_no, scope, category_id, status, snapshot_at, remark, item_count, \
                    created_by, submitted_at, created_at \
             FROM stocktake_order WHERE id = $1"
        };
        sqlx::query_as::<_, StocktakeOrderRow>(sql)
            .bind(id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(Self::db_error)
    }

    async fn load_stocktake_items(
        conn: &mut PgConnection,
        order_id: i64,
    ) -> Result<Vec<StocktakeItemRow>, AppError> {
        sqlx::query_as::<_, StocktakeItemRow>(
            "SELECT i.id, i.order_id, i.sku_id, s.code AS sku_code, p.name AS product_name, \
                    s.spec_text, i.snapshot_qty, i.actual_qty, i.diff_qty, \
                    COALESCE(b.on_hand, 0) AS current_on_hand, i.remark \
             FROM stocktake_item i \
             LEFT JOIN sku s ON s.id = i.sku_id \
             LEFT JOIN product p ON p.id = s.product_id \
             LEFT JOIN inventory_balance b ON b.sku_id = i.sku_id \
             WHERE i.order_id = $1 ORDER BY i.sku_id ASC",
        )
        .bind(order_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)
    }

    async fn load_stocktake_items_for_update(
        conn: &mut PgConnection,
        order_id: i64,
    ) -> Result<Vec<StocktakeItemRawRow>, AppError> {
        sqlx::query_as::<_, StocktakeItemRawRow>(
            "SELECT id, order_id, sku_id, snapshot_qty, actual_qty, diff_qty, remark \
             FROM stocktake_item WHERE order_id = $1 ORDER BY sku_id ASC FOR UPDATE",
        )
        .bind(order_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)
    }

    async fn stocktake_item_skus(
        conn: &mut PgConnection,
        order_id: i64,
    ) -> Result<Vec<i64>, AppError> {
        sqlx::query_scalar("SELECT sku_id FROM stocktake_item WHERE order_id = $1 ORDER BY sku_id")
            .bind(order_id)
            .fetch_all(&mut *conn)
            .await
            .map_err(Self::db_error)
    }

    async fn expire_stocktake<T>(
        mut tx: sqlx::Transaction<'_, Postgres>,
        order_id: i64,
    ) -> Result<T, AppError> {
        let skus = Self::stocktake_item_skus(&mut tx, order_id).await?;
        if !skus.is_empty() {
            sqlx::query("DELETE FROM stocktake_draft_sku WHERE sku_id = ANY($1)")
                .bind(&skus)
                .execute(&mut *tx)
                .await
                .map_err(Self::db_error)?;
        }
        sqlx::query("DELETE FROM stocktake_order WHERE id = $1")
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

    fn stocktake_log_value(detail: &StocktakeOrderDetail) -> serde_json::Value {
        json!({
            "id": detail.id,
            "doc_no": detail.doc_no,
            "scope": detail.scope,
            "category_id": detail.category_id,
            "status": detail.status,
            "item_count": detail.item_count,
            "diff_item_count": detail.items.iter().filter(|item| item.diff_qty.unwrap_or(0) != 0).count(),
        })
    }

    async fn resolve_stocktake_targets(
        conn: &mut PgConnection,
        req: &StocktakeCreateRequest,
    ) -> Result<(String, Vec<i64>), AppError> {
        let scope = req.scope.trim().to_string();
        match scope.as_str() {
            "all" => {
                let skus: Vec<i64> =
                    sqlx::query_scalar("SELECT id FROM sku WHERE deleted_at IS NULL ORDER BY id")
                        .fetch_all(&mut *conn)
                        .await
                        .map_err(Self::db_error)?;
                if skus.is_empty() {
                    return Err(AppError::validation("scope", "没有可盘点的 SKU"));
                }
                Ok((scope, skus))
            }
            "category" => {
                let Some(category_id) = req.category_id else {
                    return Err(AppError::validation(
                        "category_id",
                        "按分类盘点必须选择分类",
                    ));
                };
                let exists: Option<i64> = sqlx::query_scalar(
                    "SELECT id FROM category WHERE id = $1 AND deleted_at IS NULL",
                )
                .bind(category_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(Self::db_error)?;
                if exists.is_none() {
                    return Err(AppError::not_found("CATEGORY_NOT_FOUND", "分类不存在"));
                }
                let skus: Vec<i64> = sqlx::query_scalar(
                    "SELECT s.id FROM sku s \
                     JOIN product p ON p.id = s.product_id \
                     LEFT JOIN category c ON c.id = p.category_id \
                     WHERE s.deleted_at IS NULL AND (p.category_id = $1 OR c.parent_id = $1) \
                     ORDER BY s.id",
                )
                .bind(category_id)
                .fetch_all(&mut *conn)
                .await
                .map_err(Self::db_error)?;
                if skus.is_empty() {
                    return Err(AppError::validation(
                        "category_id",
                        "所选分类下没有可盘点的 SKU",
                    ));
                }
                Ok((scope, skus))
            }
            "sku" => {
                let mut selected = Vec::new();
                let mut seen = HashSet::new();
                if let Some(sku_id) = req.sku_id {
                    if seen.insert(sku_id) {
                        selected.push(sku_id);
                    }
                }
                for sku_id in &req.sku_ids {
                    if seen.insert(*sku_id) {
                        selected.push(*sku_id);
                    }
                }
                if selected.is_empty() {
                    return Err(AppError::validation(
                        "sku_id",
                        "按 SKU 盘点必须至少选择 1 个 SKU",
                    ));
                }
                selected.sort_unstable();
                let existing: Vec<i64> = sqlx::query_scalar(
                    "SELECT id FROM sku WHERE id = ANY($1) AND deleted_at IS NULL ORDER BY id",
                )
                .bind(&selected)
                .fetch_all(&mut *conn)
                .await
                .map_err(Self::db_error)?;
                if existing.len() != selected.len() {
                    let missing: Vec<i64> = selected
                        .iter()
                        .copied()
                        .filter(|id| !existing.contains(id))
                        .collect();
                    return Err(AppError::not_found(
                        "SKU_NOT_FOUND",
                        format!("SKU 不存在或已删除: {missing:?}"),
                    ));
                }
                Ok((scope, selected))
            }
            _ => Err(AppError::validation(
                "scope",
                "scope 只能为 all / category / sku",
            )),
        }
    }

    pub async fn create_stocktake(
        &self,
        operator_id: i64,
        req: StocktakeCreateRequest,
    ) -> Result<StocktakeOrderDetail, AppError> {
        let remark = validate_remark(req.remark.as_deref(), "remark")?;
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let (scope, sku_ids) = Self::resolve_stocktake_targets(&mut tx, &req).await?;
        let doc_no = Self::next_doc_no(&mut tx, "PD", now).await?;

        let balance_rows: Vec<(i64, i32)> = sqlx::query_as(
            "SELECT s.id, COALESCE(b.on_hand, 0) \
             FROM sku s LEFT JOIN inventory_balance b ON b.sku_id = s.id \
             WHERE s.id = ANY($1)",
        )
        .bind(&sku_ids)
        .fetch_all(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let snapshot_map: HashMap<i64, i32> = balance_rows.into_iter().collect();

        let order = sqlx::query_as::<_, StocktakeOrderRow>(
            "INSERT INTO stocktake_order \
             (doc_no, scope, category_id, status, snapshot_at, remark, item_count, created_by, created_at) \
             VALUES ($1, $2, $3, 'draft', $4, $5, $6, $7, $4) \
             RETURNING id, doc_no, scope, category_id, status, snapshot_at, remark, item_count, \
                       created_by, submitted_at, created_at",
        )
        .bind(&doc_no)
        .bind(&scope)
        .bind(req.category_id.filter(|_| scope == "category"))
        .bind(now)
        .bind(&remark)
        .bind(sku_ids.len() as i32)
        .bind(operator_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;

        // 先写草稿锁表：同一 SKU 已存在草稿时主键冲突，整单回滚（409 STOCKTAKE_DRAFT_EXISTS）。
        for sku_id in &sku_ids {
            let result = sqlx::query("INSERT INTO stocktake_draft_sku (sku_id) VALUES ($1)")
                .bind(sku_id)
                .execute(&mut *tx)
                .await;
            if let Err(err) = result {
                if Self::is_unique_violation(&err, "pk_stocktake_draft_sku")
                    || Self::is_unique_violation(&err, "stocktake_draft_sku_pkey")
                {
                    return Err(AppError::conflict(
                        "STOCKTAKE_DRAFT_EXISTS",
                        "该 SKU 已存在草稿盘点单",
                    ));
                }
                return Err(Self::db_error(err));
            }
        }
        for sku_id in &sku_ids {
            let snapshot = snapshot_map.get(sku_id).copied().unwrap_or(0);
            sqlx::query(
                "INSERT INTO stocktake_item (order_id, sku_id, snapshot_qty) VALUES ($1, $2, $3)",
            )
            .bind(order.id)
            .bind(sku_id)
            .bind(snapshot)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        }
        let items = Self::load_stocktake_items(&mut tx, order.id).await?;
        tx.commit().await.map_err(Self::db_error)?;
        let detail = Self::stocktake_detail(&order, &items);
        self.record_operation_log(OperationLogEntry {
            operator_id,
            module: "inventory",
            action: "inventory.stocktake.create".to_string(),
            target_type: "stocktake_order",
            target_id: detail.id,
            target_no: Some(detail.doc_no.clone()),
            before: None,
            after: Some(Self::stocktake_log_value(&detail)),
        })
        .await;
        Ok(detail)
    }

    pub async fn update_stocktake(
        &self,
        operator_id: i64,
        order_id: i64,
        req: StocktakeUpdateRequest,
    ) -> Result<StocktakeOrderDetail, AppError> {
        let cutoff = self.draft_cutoff();
        let retention_cutoff = self.retention_cutoff();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let Some(order) = Self::load_stocktake_order(&mut tx, order_id, true).await? else {
            return Err(AppError::not_found("DOC_NOT_FOUND", "盘点单不存在"));
        };
        if order.status == "draft" && order.created_at < cutoff {
            return Self::expire_stocktake(tx, order_id).await;
        }
        Self::ensure_within_retention(order.created_at, retention_cutoff)?;
        if order.status != "draft" {
            return Err(AppError::conflict(
                "DOC_NOT_DRAFT",
                "单据已提交，不可编辑或删除",
            ));
        }
        let before_items = Self::load_stocktake_items(&mut tx, order_id).await?;
        let before = Self::stocktake_detail(&order, &before_items);
        let remark = match req.remark {
            Some(value) => validate_remark(Some(&value), "remark")?,
            None => order.remark.clone(),
        };
        if let Some(inputs) = &req.items {
            let raw_items = Self::load_stocktake_items_for_update(&mut tx, order_id).await?;
            let existing: HashMap<i64, StocktakeItemRawRow> = raw_items
                .into_iter()
                .map(|item| (item.sku_id, item))
                .collect();
            for input in inputs {
                validate_actual_qty(input.actual_qty)?;
                let Some(item) = existing.get(&input.sku_id) else {
                    return Err(AppError::validation(
                        "items",
                        format!("SKU {} 不在本盘点单内", input.sku_id),
                    ));
                };
                let item_remark = match &input.remark {
                    Some(value) => validate_remark(Some(value), "items")?,
                    None => item.remark.clone(),
                };
                let diff = input.actual_qty - item.snapshot_qty;
                sqlx::query(
                    "UPDATE stocktake_item SET actual_qty = $2, diff_qty = $3, remark = $4 \
                     WHERE id = $1",
                )
                .bind(item.id)
                .bind(input.actual_qty)
                .bind(diff)
                .bind(&item_remark)
                .execute(&mut *tx)
                .await
                .map_err(Self::db_error)?;
            }
        }
        let updated = sqlx::query_as::<_, StocktakeOrderRow>(
            "UPDATE stocktake_order SET remark = $2 WHERE id = $1 \
             RETURNING id, doc_no, scope, category_id, status, snapshot_at, remark, item_count, \
                       created_by, submitted_at, created_at",
        )
        .bind(order_id)
        .bind(&remark)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let items = Self::load_stocktake_items(&mut tx, order_id).await?;
        tx.commit().await.map_err(Self::db_error)?;
        let detail = Self::stocktake_detail(&updated, &items);
        self.record_operation_log(OperationLogEntry {
            operator_id,
            module: "inventory",
            action: "inventory.stocktake.update".to_string(),
            target_type: "stocktake_order",
            target_id: detail.id,
            target_no: Some(detail.doc_no.clone()),
            before: Some(Self::stocktake_log_value(&before)),
            after: Some(Self::stocktake_log_value(&detail)),
        })
        .await;
        Ok(detail)
    }

    pub async fn recalculate_stocktake(
        &self,
        operator_id: i64,
        order_id: i64,
    ) -> Result<StocktakeOrderDetail, AppError> {
        let cutoff = self.draft_cutoff();
        let retention_cutoff = self.retention_cutoff();
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let Some(order) = Self::load_stocktake_order(&mut tx, order_id, true).await? else {
            return Err(AppError::not_found("DOC_NOT_FOUND", "盘点单不存在"));
        };
        if order.status == "draft" && order.created_at < cutoff {
            return Self::expire_stocktake(tx, order_id).await;
        }
        Self::ensure_within_retention(order.created_at, retention_cutoff)?;
        if order.status != "draft" {
            return Err(AppError::conflict(
                "DOC_NOT_DRAFT",
                "单据已提交，不可编辑或删除",
            ));
        }
        let before_items = Self::load_stocktake_items(&mut tx, order_id).await?;
        let before = Self::stocktake_detail(&order, &before_items);
        let raw_items = Self::load_stocktake_items_for_update(&mut tx, order_id).await?;
        for item in &raw_items {
            let balance = Self::load_balance(&mut tx, item.sku_id).await?;
            let current = balance.map(|row| row.on_hand).unwrap_or(0);
            let diff = item.actual_qty.map(|actual| actual - current);
            sqlx::query("UPDATE stocktake_item SET snapshot_qty = $2, diff_qty = $3 WHERE id = $1")
                .bind(item.id)
                .bind(current)
                .bind(diff)
                .execute(&mut *tx)
                .await
                .map_err(Self::db_error)?;
        }
        let updated = sqlx::query_as::<_, StocktakeOrderRow>(
            "UPDATE stocktake_order SET snapshot_at = $2 WHERE id = $1 \
             RETURNING id, doc_no, scope, category_id, status, snapshot_at, remark, item_count, \
                       created_by, submitted_at, created_at",
        )
        .bind(order_id)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let items = Self::load_stocktake_items(&mut tx, order_id).await?;
        tx.commit().await.map_err(Self::db_error)?;
        let detail = Self::stocktake_detail(&updated, &items);
        self.record_operation_log(OperationLogEntry {
            operator_id,
            module: "inventory",
            action: "inventory.stocktake.recalculate".to_string(),
            target_type: "stocktake_order",
            target_id: detail.id,
            target_no: Some(detail.doc_no.clone()),
            before: Some(Self::stocktake_log_value(&before)),
            after: Some(Self::stocktake_log_value(&detail)),
        })
        .await;
        Ok(detail)
    }

    pub async fn submit_stocktake(
        &self,
        operator_id: i64,
        order_id: i64,
        req: StocktakeSubmitRequest,
    ) -> Result<StocktakeOrderDetail, AppError> {
        let cutoff = self.draft_cutoff();
        let retention_cutoff = self.retention_cutoff();
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let Some(order) = Self::load_stocktake_order(&mut tx, order_id, true).await? else {
            return Err(AppError::not_found("DOC_NOT_FOUND", "盘点单不存在"));
        };
        if order.status == "draft" && order.created_at < cutoff {
            return Self::expire_stocktake(tx, order_id).await;
        }
        Self::ensure_within_retention(order.created_at, retention_cutoff)?;
        if order.status == "submitted" {
            let items = Self::load_stocktake_items(&mut tx, order_id).await?;
            tx.commit().await.map_err(Self::db_error)?;
            return Ok(Self::stocktake_detail(&order, &items));
        }
        let before_items = Self::load_stocktake_items(&mut tx, order_id).await?;
        let before = Self::stocktake_detail(&order, &before_items);
        let remark = match req.remark {
            Some(value) => validate_remark(Some(&value), "remark")?,
            None => order.remark.clone(),
        };
        let raw_items = Self::load_stocktake_items_for_update(&mut tx, order_id).await?;
        if raw_items.is_empty() {
            return Err(AppError::validation("items", "盘点单没有明细"));
        }
        for item in &raw_items {
            if item.actual_qty.is_none() {
                return Err(AppError::validation(
                    "actual_qty",
                    format!("请先录入 SKU {} 的实盘数", item.sku_id),
                ));
            }
        }

        // 按 sku_id 升序加锁，避免与并发出入库/其他盘点交叉锁顺序。
        let mut locked: Vec<(StocktakeItemRawRow, i32, i32)> = Vec::with_capacity(raw_items.len());
        for item in raw_items {
            Self::ensure_balance_row(&mut tx, item.sku_id, now).await?;
            let balance = Self::load_balance_for_update(&mut tx, item.sku_id)
                .await?
                .ok_or_else(|| AppError::internal("库存余额行创建失败"))?;
            locked.push((item, balance.on_hand, balance.locked));
        }
        let stale: Vec<serde_json::Value> = locked
            .iter()
            .filter(|(item, on_hand, _)| *on_hand != item.snapshot_qty)
            .map(|(item, on_hand, _)| {
                json!({
                    "sku_id": item.sku_id,
                    "snapshot_qty": item.snapshot_qty,
                    "current_on_hand": on_hand,
                    "actual_qty": item.actual_qty,
                })
            })
            .collect();
        if !(stale.is_empty() || (req.recalculate && req.confirm)) {
            return Err(AppError::conflict(
                "SNAPSHOT_STALE",
                "快照与当前库存不一致，请按当前库存重算并二次确认后再提交",
            )
            .with_details(json!({ "items": stale })));
        }
        let has_non_zero_diff = locked
            .iter()
            .any(|(item, on_hand, _)| item.actual_qty.unwrap_or(0) != *on_hand);
        if has_non_zero_diff {
            if !req.confirm {
                return Err(AppError::bad_request(
                    "STOCKTAKE_CONFIRM_REQUIRED",
                    "盘点存在非 0 差异，提交必须二次确认（confirm=true）",
                )
                .with_field("confirm"));
            }
            let remark_empty = remark
                .as_deref()
                .map(str::trim)
                .map(str::is_empty)
                .unwrap_or(true);
            if remark_empty {
                return Err(AppError::bad_request(
                    "STOCKTAKE_REMARK_REQUIRED",
                    "盘点存在非 0 差异，提交必须填写备注说明",
                )
                .with_field("remark"));
            }
        }

        let (operator_id_db, operator_name) = Self::system_operator(Some(operator_id));
        for (item, on_hand_before, locked_qty) in &locked {
            let actual = item.actual_qty.expect("actual_qty validated");
            let snapshot_now = *on_hand_before;
            let diff = actual - snapshot_now;
            if diff != 0 {
                if actual < *locked_qty {
                    return Err(AppError::conflict(
                        "STOCKTAKE_BELOW_LOCKED",
                        format!(
                            "SKU {} 实盘数 {actual} 低于已锁定数量 {locked_qty}，无法盘亏",
                            item.sku_id
                        ),
                    )
                    .with_details(json!({
                        "sku_id": item.sku_id,
                        "actual_qty": actual,
                        "locked": locked_qty,
                    })));
                }
                sqlx::query(
                    "UPDATE inventory_balance SET on_hand = $2, version = version + 1, updated_at = $3 \
                     WHERE sku_id = $1",
                )
                .bind(item.sku_id)
                .bind(actual)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(Self::db_error)?;
                let biz_type = if diff > 0 { "gain" } else { "loss" };
                let key = format!("stocktake:{}:{}", order.doc_no, item.sku_id);
                Self::insert_ledger(
                    &mut tx,
                    NewLedger {
                        sku_id: item.sku_id,
                        biz_type,
                        change_qty: diff,
                        on_hand_before: snapshot_now,
                        on_hand_after: actual,
                        locked_before: *locked_qty,
                        locked_after: *locked_qty,
                        doc_type: "stocktake",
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
            // 差异为 0 只更新快照/差异记录，不写流水；快照差异重算后同步快照值。
            sqlx::query(
                "UPDATE stocktake_item SET snapshot_qty = $2, diff_qty = $3, actual_qty = $4 \
                 WHERE id = $1",
            )
            .bind(item.id)
            .bind(snapshot_now)
            .bind(diff)
            .bind(actual)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        }
        let sku_ids: Vec<i64> = locked.iter().map(|(item, _, _)| item.sku_id).collect();
        sqlx::query("DELETE FROM stocktake_draft_sku WHERE sku_id = ANY($1)")
            .bind(&sku_ids)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        let updated = sqlx::query_as::<_, StocktakeOrderRow>(
            "UPDATE stocktake_order \
             SET status = 'submitted', submitted_at = $2, remark = $3, \
                 snapshot_at = CASE WHEN $4 THEN $2 ELSE snapshot_at END \
             WHERE id = $1 \
             RETURNING id, doc_no, scope, category_id, status, snapshot_at, remark, item_count, \
                       created_by, submitted_at, created_at",
        )
        .bind(order_id)
        .bind(now)
        .bind(&remark)
        .bind(req.recalculate && !stale.is_empty())
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let items = Self::load_stocktake_items(&mut tx, order_id).await?;
        tx.commit().await.map_err(Self::db_error)?;
        let detail = Self::stocktake_detail(&updated, &items);
        self.record_operation_log(OperationLogEntry {
            operator_id,
            module: "inventory",
            action: "inventory.stocktake.submit".to_string(),
            target_type: "stocktake_order",
            target_id: detail.id,
            target_no: Some(detail.doc_no.clone()),
            before: Some(Self::stocktake_log_value(&before)),
            after: Some(Self::stocktake_log_value(&detail)),
        })
        .await;
        Ok(detail)
    }

    pub async fn delete_stocktake(&self, operator_id: i64, order_id: i64) -> Result<(), AppError> {
        let cutoff = self.draft_cutoff();
        let retention_cutoff = self.retention_cutoff();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let Some(order) = Self::load_stocktake_order(&mut tx, order_id, true).await? else {
            return Err(AppError::not_found("DOC_NOT_FOUND", "盘点单不存在"));
        };
        if order.status == "draft" && order.created_at < cutoff {
            return Self::expire_stocktake(tx, order_id).await;
        }
        Self::ensure_within_retention(order.created_at, retention_cutoff)?;
        if order.status != "draft" {
            return Err(AppError::conflict(
                "DOC_NOT_DRAFT",
                "单据已提交，不可编辑或删除",
            ));
        }
        let items = Self::load_stocktake_items(&mut tx, order_id).await?;
        let before = Self::stocktake_detail(&order, &items);
        let skus: Vec<i64> = items.iter().map(|item| item.sku_id).collect();
        if !skus.is_empty() {
            sqlx::query("DELETE FROM stocktake_draft_sku WHERE sku_id = ANY($1)")
                .bind(&skus)
                .execute(&mut *tx)
                .await
                .map_err(Self::db_error)?;
        }
        sqlx::query("DELETE FROM stocktake_order WHERE id = $1")
            .bind(order_id)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        self.record_operation_log(OperationLogEntry {
            operator_id,
            module: "inventory",
            action: "inventory.stocktake.delete".to_string(),
            target_type: "stocktake_order",
            target_id: order_id,
            target_no: Some(order.doc_no),
            before: Some(Self::stocktake_log_value(&before)),
            after: None,
        })
        .await;
        Ok(())
    }

    pub async fn get_stocktake(&self, order_id: i64) -> Result<StocktakeOrderDetail, AppError> {
        let cutoff = self.draft_cutoff();
        let retention_cutoff = self.retention_cutoff();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let Some(order) = Self::load_stocktake_order(&mut tx, order_id, true).await? else {
            return Err(AppError::not_found("DOC_NOT_FOUND", "盘点单不存在"));
        };
        if order.status == "draft" && order.created_at < cutoff {
            return Self::expire_stocktake(tx, order_id).await;
        }
        Self::ensure_within_retention(order.created_at, retention_cutoff)?;
        let items = Self::load_stocktake_items(&mut tx, order_id).await?;
        tx.commit().await.map_err(Self::db_error)?;
        Ok(Self::stocktake_detail(&order, &items))
    }

    pub async fn list_stocktake(
        &self,
        query: StocktakeQuery,
    ) -> Result<StocktakeOrderListResponse, AppError> {
        let (page, page_size) = Self::normalize_pagination(query.page, query.page_size, 20)?;
        if let Some(status) = query.status.as_deref() {
            if !matches!(status.trim(), "" | "draft" | "submitted") {
                return Err(AppError::validation(
                    "status",
                    "status 只能为 draft / submitted",
                ));
            }
        }
        if let Some(scope) = query.scope.as_deref() {
            if !matches!(scope.trim(), "" | "all" | "category" | "sku") {
                return Err(AppError::validation(
                    "scope",
                    "scope 只能为 all / category / sku",
                ));
            }
        }
        self.purge_expired_drafts().await?;
        let retention_cutoff = self.retention_cutoff();
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let mut count_qb =
            QueryBuilder::<Postgres>::new("SELECT COUNT(*) FROM stocktake_order o WHERE 1 = 1");
        Self::push_stocktake_filters(&mut count_qb, &query, retention_cutoff);
        let total: i64 = count_qb
            .build_query_scalar()
            .fetch_one(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        let offset = ((page - 1) as i64) * (page_size as i64);
        let mut select_qb = QueryBuilder::<Postgres>::new(
            "SELECT o.id, o.doc_no, o.scope, o.category_id, o.status, o.snapshot_at, o.remark, \
                    o.item_count, o.created_by, o.submitted_at, o.created_at \
             FROM stocktake_order o WHERE 1 = 1",
        );
        Self::push_stocktake_filters(&mut select_qb, &query, retention_cutoff);
        select_qb
            .push(" ORDER BY o.id DESC LIMIT ")
            .push_bind(page_size as i64)
            .push(" OFFSET ")
            .push_bind(offset);
        let rows = select_qb
            .build_query_as::<StocktakeOrderRow>()
            .fetch_all(&mut *conn)
            .await
            .map_err(Self::db_error)?;

        let draft_ids: Vec<i64> = rows
            .iter()
            .filter(|row| row.status == "draft")
            .map(|row| row.id)
            .collect();
        let mut stale_ids: HashSet<i64> = HashSet::new();
        if !draft_ids.is_empty() {
            let stale: Vec<i64> = sqlx::query_scalar(
                "SELECT DISTINCT i.order_id FROM stocktake_item i \
                 LEFT JOIN inventory_balance b ON b.sku_id = i.sku_id \
                 WHERE i.order_id = ANY($1) AND COALESCE(b.on_hand, 0) <> i.snapshot_qty",
            )
            .bind(&draft_ids)
            .fetch_all(&mut *conn)
            .await
            .map_err(Self::db_error)?;
            stale_ids = stale.into_iter().collect();
        }
        let items = rows
            .iter()
            .map(|row| Self::stocktake_dto(row, stale_ids.contains(&row.id)))
            .collect::<Vec<_>>();
        let has_more = offset + (items.len() as i64) < total;
        Ok(StocktakeOrderListResponse {
            items,
            page,
            page_size,
            total,
            has_more,
        })
    }

    fn push_stocktake_filters(
        qb: &mut QueryBuilder<'_, Postgres>,
        query: &StocktakeQuery,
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
        if let Some(scope) = query
            .scope
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            qb.push(" AND o.scope = ").push_bind(scope.to_string());
        }
        if let Some(from) = query.from {
            qb.push(" AND o.created_at >= ").push_bind(from);
        }
        if let Some(to) = query.to {
            qb.push(" AND o.created_at <= ").push_bind(to);
        }
    }
}
