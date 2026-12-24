use serde_json::json;
use shop_domain::inventory::*;
use shop_domain::product::{AppError, OperationLogEntry};
use sqlx::{PgConnection, Postgres};

use super::model::{LedgerRow, StockInOrderRow};
use super::service::{InventoryService, NewLedger};

impl InventoryService {
    fn ledger_stock_response(ledger: &LedgerRow) -> InternalStockResponse {
        InternalStockResponse {
            sku_id: ledger.sku_id,
            on_hand: ledger.on_hand_after,
            locked: ledger.locked_after,
            available: ledger.on_hand_after - ledger.locked_after,
            ledger_id: ledger.id,
            doc_no: ledger.doc_no.clone(),
        }
    }

    fn internal_insufficient(sku_id: i64, available: i32, requested: i32) -> AppError {
        AppError::conflict(
            "INSUFFICIENT_STOCK",
            format!("可用 {available}，申请 {requested}"),
        )
        .with_details(json!({
            "sku_id": sku_id,
            "available": available,
            "requested": requested,
        }))
    }

    fn resolve_internal_key(
        biz_no: &str,
        sku_id: i64,
        kind: &str,
        provided: Option<&str>,
    ) -> Result<String, AppError> {
        let expected = format!("{kind}:{biz_no}:{sku_id}");
        if let Some(raw) = provided {
            let trimmed = validate_idempotency_key(raw, "idempotency_key")?;
            if trimmed != expected {
                return Err(AppError::conflict(
                    "IDEMPOTENCY_CONFLICT",
                    format!("幂等键需为 {expected}"),
                ));
            }
        }
        Ok(expected)
    }

    async fn replay_internal_ledger(
        tx: &mut sqlx::Transaction<'_, Postgres>,
        key: &str,
    ) -> Result<Option<InternalStockResponse>, AppError> {
        if let Some(existing) = Self::load_ledger_by_key(&mut *tx, key).await? {
            return Ok(Some(Self::ledger_stock_response(&existing)));
        }
        Ok(None)
    }

    async fn replay_after_unique_conflict(
        &self,
        key: &str,
    ) -> Result<InternalStockResponse, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        if let Some(existing) = Self::load_ledger_by_key(&mut conn, key).await? {
            return Ok(Self::ledger_stock_response(&existing));
        }
        Err(AppError::conflict(
            "IDEMPOTENCY_CONFLICT",
            "幂等键冲突，请重试或查询原结果",
        ))
    }

    pub async fn lock_stock(
        &self,
        operator_id: Option<i64>,
        req: InternalStockRequest,
    ) -> Result<InternalStockResponse, AppError> {
        let biz_no = validate_biz_no(&req.biz_no)?;
        validate_internal_qty(req.qty)?;
        let key = Self::resolve_internal_key(
            &biz_no,
            req.sku_id,
            "lock",
            req.idempotency_key.as_deref(),
        )?;
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        if let Some(replayed) = Self::replay_internal_ledger(&mut tx, &key).await? {
            return Ok(replayed);
        }
        Self::ensure_active_sku(&mut tx, req.sku_id).await?;
        let updated: Option<(i32, i32)> = sqlx::query_as(
            "UPDATE inventory_balance \
             SET locked = locked + $2, version = version + 1, updated_at = $3 \
             WHERE sku_id = $1 AND on_hand - locked >= $2 \
             RETURNING on_hand, locked",
        )
        .bind(req.sku_id)
        .bind(req.qty)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some((on_hand, locked_after)) = updated else {
            if let Some(replayed) = Self::replay_internal_ledger(&mut tx, &key).await? {
                return Ok(replayed);
            }
            let balance = Self::load_balance(&mut tx, req.sku_id).await?;
            let available = balance
                .map(|row| (row.on_hand - row.locked).max(0))
                .unwrap_or(0);
            return Err(Self::internal_insufficient(req.sku_id, available, req.qty));
        };
        let locked_before = locked_after - req.qty;
        let (operator_id_db, operator_name) = Self::system_operator(operator_id);
        let ledger = match Self::insert_ledger(
            &mut tx,
            NewLedger {
                sku_id: req.sku_id,
                biz_type: "lock",
                change_qty: req.qty,
                on_hand_before: on_hand,
                on_hand_after: on_hand,
                locked_before,
                locked_after,
                doc_type: "order",
                doc_no: &biz_no,
                idempotency_key: &key,
                operator_id: operator_id_db,
                operator_name: &operator_name,
                created_at: now,
            },
        )
        .await
        {
            Ok(ledger) => ledger,
            Err(err) if Self::is_unique_violation(&err, "uk_inventory_ledger_idem") => {
                tx.rollback().await.map_err(Self::db_error)?;
                return self.replay_after_unique_conflict(&key).await;
            }
            Err(err) => return Err(Self::db_error(err)),
        };
        tx.commit().await.map_err(Self::db_error)?;
        let response = Self::ledger_stock_response(&ledger);
        self.record_operation_log(OperationLogEntry {
            operator_id: operator_id.unwrap_or(0),
            module: "inventory",
            action: "inventory.lock".to_string(),
            target_type: "inventory_ledger",
            target_id: ledger.id,
            target_no: Some(biz_no),
            before: Some(json!({
                "on_hand": ledger.on_hand_before,
                "locked": ledger.locked_before,
            })),
            after: Some(json!({
                "on_hand": ledger.on_hand_after,
                "locked": ledger.locked_after,
            })),
        })
        .await;
        Ok(response)
    }

    pub async fn deduct_stock(
        &self,
        operator_id: Option<i64>,
        req: InternalStockRequest,
    ) -> Result<InternalStockResponse, AppError> {
        let biz_no = validate_biz_no(&req.biz_no)?;
        validate_internal_qty(req.qty)?;
        let key = Self::resolve_internal_key(
            &biz_no,
            req.sku_id,
            "deduct",
            req.idempotency_key.as_deref(),
        )?;
        let lock_key = format!("lock:{biz_no}:{}", req.sku_id);
        let release_key = format!("release:{biz_no}:{}", req.sku_id);
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        if let Some(replayed) = Self::replay_internal_ledger(&mut tx, &key).await? {
            return Ok(replayed);
        }
        Self::ensure_active_sku(&mut tx, req.sku_id).await?;
        let lock_ledger = Self::load_ledger_by_key(&mut tx, &lock_key).await?;
        let released = Self::load_ledger_by_key(&mut tx, &release_key)
            .await?
            .is_some();
        let locked_for_biz = lock_ledger
            .as_ref()
            .filter(|_| !released)
            .map(|ledger| ledger.change_qty)
            .unwrap_or(0);
        if locked_for_biz < req.qty {
            return Err(Self::internal_insufficient(
                req.sku_id,
                locked_for_biz.max(0),
                req.qty,
            ));
        }
        let updated: Option<(i32, i32)> = sqlx::query_as(
            "UPDATE inventory_balance \
             SET on_hand = on_hand - $2, locked = locked - $2, \
                 version = version + 1, updated_at = $3 \
             WHERE sku_id = $1 AND locked >= $2 AND on_hand >= $2 \
             RETURNING on_hand, locked",
        )
        .bind(req.sku_id)
        .bind(req.qty)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some((on_hand_after, locked_after)) = updated else {
            if let Some(replayed) = Self::replay_internal_ledger(&mut tx, &key).await? {
                return Ok(replayed);
            }
            let balance = Self::load_balance(&mut tx, req.sku_id).await?;
            let available = balance
                .map(|row| (row.on_hand - row.locked).max(0))
                .unwrap_or(0);
            return Err(Self::internal_insufficient(req.sku_id, available, req.qty));
        };
        let on_hand_before = on_hand_after + req.qty;
        let locked_before = locked_after + req.qty;
        let (operator_id_db, operator_name) = Self::system_operator(operator_id);
        let ledger = match Self::insert_ledger(
            &mut tx,
            NewLedger {
                sku_id: req.sku_id,
                biz_type: "deduct",
                change_qty: -req.qty,
                on_hand_before,
                on_hand_after,
                locked_before,
                locked_after,
                doc_type: "order",
                doc_no: &biz_no,
                idempotency_key: &key,
                operator_id: operator_id_db,
                operator_name: &operator_name,
                created_at: now,
            },
        )
        .await
        {
            Ok(ledger) => ledger,
            Err(err) if Self::is_unique_violation(&err, "uk_inventory_ledger_idem") => {
                tx.rollback().await.map_err(Self::db_error)?;
                return self.replay_after_unique_conflict(&key).await;
            }
            Err(err) => return Err(Self::db_error(err)),
        };
        tx.commit().await.map_err(Self::db_error)?;
        let response = Self::ledger_stock_response(&ledger);
        self.record_operation_log(OperationLogEntry {
            operator_id: operator_id.unwrap_or(0),
            module: "inventory",
            action: "inventory.deduct".to_string(),
            target_type: "inventory_ledger",
            target_id: ledger.id,
            target_no: Some(biz_no),
            before: Some(json!({
                "on_hand": ledger.on_hand_before,
                "locked": ledger.locked_before,
            })),
            after: Some(json!({
                "on_hand": ledger.on_hand_after,
                "locked": ledger.locked_after,
            })),
        })
        .await;
        Ok(response)
    }

    pub async fn release_stock(
        &self,
        operator_id: Option<i64>,
        req: InternalStockRequest,
    ) -> Result<InternalStockResponse, AppError> {
        let biz_no = validate_biz_no(&req.biz_no)?;
        validate_internal_qty(req.qty)?;
        let key = Self::resolve_internal_key(
            &biz_no,
            req.sku_id,
            "release",
            req.idempotency_key.as_deref(),
        )?;
        let lock_key = format!("lock:{biz_no}:{}", req.sku_id);
        let deduct_key = format!("deduct:{biz_no}:{}", req.sku_id);
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        if let Some(replayed) = Self::replay_internal_ledger(&mut tx, &key).await? {
            return Ok(replayed);
        }
        Self::ensure_active_sku(&mut tx, req.sku_id).await?;
        let lock_ledger = Self::load_ledger_by_key(&mut tx, &lock_key).await?;
        let deducted = Self::load_ledger_by_key(&mut tx, &deduct_key)
            .await?
            .is_some();
        let locked_for_biz = lock_ledger
            .as_ref()
            .filter(|_| !deducted)
            .map(|ledger| ledger.change_qty)
            .unwrap_or(0);
        if locked_for_biz < req.qty {
            return Err(Self::internal_insufficient(
                req.sku_id,
                locked_for_biz.max(0),
                req.qty,
            ));
        }
        let updated: Option<(i32, i32)> = sqlx::query_as(
            "UPDATE inventory_balance \
             SET locked = locked - $2, version = version + 1, updated_at = $3 \
             WHERE sku_id = $1 AND locked >= $2 \
             RETURNING on_hand, locked",
        )
        .bind(req.sku_id)
        .bind(req.qty)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some((on_hand, locked_after)) = updated else {
            if let Some(replayed) = Self::replay_internal_ledger(&mut tx, &key).await? {
                return Ok(replayed);
            }
            let balance = Self::load_balance(&mut tx, req.sku_id).await?;
            let available = balance
                .map(|row| (row.on_hand - row.locked).max(0))
                .unwrap_or(0);
            return Err(Self::internal_insufficient(req.sku_id, available, req.qty));
        };
        let locked_before = locked_after + req.qty;
        let (operator_id_db, operator_name) = Self::system_operator(operator_id);
        let ledger = match Self::insert_ledger(
            &mut tx,
            NewLedger {
                sku_id: req.sku_id,
                biz_type: "unlock",
                change_qty: -req.qty,
                on_hand_before: on_hand,
                on_hand_after: on_hand,
                locked_before,
                locked_after,
                doc_type: "order",
                doc_no: &biz_no,
                idempotency_key: &key,
                operator_id: operator_id_db,
                operator_name: &operator_name,
                created_at: now,
            },
        )
        .await
        {
            Ok(ledger) => ledger,
            Err(err) if Self::is_unique_violation(&err, "uk_inventory_ledger_idem") => {
                tx.rollback().await.map_err(Self::db_error)?;
                return self.replay_after_unique_conflict(&key).await;
            }
            Err(err) => return Err(Self::db_error(err)),
        };
        tx.commit().await.map_err(Self::db_error)?;
        let response = Self::ledger_stock_response(&ledger);
        self.record_operation_log(OperationLogEntry {
            operator_id: operator_id.unwrap_or(0),
            module: "inventory",
            action: "inventory.release".to_string(),
            target_type: "inventory_ledger",
            target_id: ledger.id,
            target_no: Some(biz_no),
            before: Some(json!({
                "on_hand": ledger.on_hand_before,
                "locked": ledger.locked_before,
            })),
            after: Some(json!({
                "on_hand": ledger.on_hand_after,
                "locked": ledger.locked_after,
            })),
        })
        .await;
        Ok(response)
    }

    /// 初始入库（带 SKU 校验，供内部 HTTP 接口使用）。
    pub async fn initial_stock(
        &self,
        operator_id: Option<i64>,
        req: InitialStockRequest,
    ) -> Result<InitialStockResponse, AppError> {
        validate_internal_qty(req.qty)?;
        let expected_key = format!("initial:{}", req.product_id);
        if let Some(raw) = req.idempotency_key.as_deref() {
            let trimmed = validate_idempotency_key(raw, "idempotency_key")?;
            if trimmed != expected_key {
                return Err(AppError::conflict(
                    "IDEMPOTENCY_CONFLICT",
                    format!("幂等键需为 {expected_key}"),
                ));
            }
        }
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        Self::acquire_initial_lock(&mut tx, req.product_id).await?;
        let sku: Option<(i64, i64)> =
            sqlx::query_as("SELECT id, product_id FROM sku WHERE id = $1 AND deleted_at IS NULL")
                .bind(req.sku_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(Self::db_error)?;
        let Some((_sku_id, sku_product_id)) = sku else {
            return Err(AppError::not_found(
                "SKU_NOT_FOUND",
                format!("SKU {} 不存在", req.sku_id),
            ));
        };
        if sku_product_id != req.product_id {
            return Err(AppError::conflict(
                "SKU_PRODUCT_MISMATCH",
                "SKU 不属于该商品",
            ));
        }
        self.apply_initial_stock_tx(tx, req.product_id, req.sku_id, req.qty, operator_id, now)
            .await
    }

    /// 初始入库（供 01 进程内 InventoryGateway 调用）：SKU 归属由 01 在进入前校验。
    pub async fn initial_stock_trusted(
        &self,
        product_id: i64,
        sku_id: i64,
        qty: i32,
    ) -> Result<InitialStockResponse, AppError> {
        validate_internal_qty(qty)?;
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        Self::acquire_initial_lock(&mut tx, product_id).await?;
        self.apply_initial_stock_tx(tx, product_id, sku_id, qty, None, now)
            .await
    }

    async fn acquire_initial_lock(
        conn: &mut PgConnection,
        product_id: i64,
    ) -> Result<(), AppError> {
        let key = format!("inventory:initial:{product_id}");
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1)::bigint)")
            .bind(key)
            .execute(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        Ok(())
    }

    async fn apply_initial_stock_tx(
        &self,
        mut tx: sqlx::Transaction<'_, Postgres>,
        product_id: i64,
        sku_id: i64,
        qty: i32,
        operator_id: Option<i64>,
        now: chrono::DateTime<chrono::Utc>,
    ) -> Result<InitialStockResponse, AppError> {
        let existing_order = sqlx::query_as::<_, StockInOrderRow>(
            "SELECT id, doc_no, status, source_type, source_id, remark, item_count, total_qty, \
                    created_by, submitted_at, created_at \
             FROM stock_in_order WHERE source_type = 'initial' AND source_id = $1 FOR UPDATE",
        )
        .bind(product_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let order = match existing_order {
            Some(order) => order,
            None => {
                let doc_no = Self::next_doc_no(&mut tx, "RK", now).await?;
                let created_by = operator_id.unwrap_or(0);
                sqlx::query_as::<_, StockInOrderRow>(
                    "INSERT INTO stock_in_order \
                     (doc_no, status, source_type, source_id, remark, item_count, total_qty, \
                      created_by, submitted_at, created_at) \
                     VALUES ($1, 'submitted', 'initial', $2, '初始库存', 0, 0, $3, $4, $4) \
                     RETURNING id, doc_no, status, source_type, source_id, remark, item_count, \
                               total_qty, created_by, submitted_at, created_at",
                )
                .bind(&doc_no)
                .bind(product_id)
                .bind(created_by)
                .bind(now)
                .fetch_one(&mut *tx)
                .await
                .map_err(Self::db_error)?
            }
        };
        let ledger_key = format!("initial:{product_id}:{sku_id}");
        if let Some(existing_qty) = sqlx::query_scalar::<_, i32>(
            "SELECT qty FROM stock_in_item WHERE order_id = $1 AND sku_id = $2",
        )
        .bind(order.id)
        .bind(sku_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?
        {
            let ledger = Self::load_ledger_by_key(&mut tx, &ledger_key)
                .await?
                .ok_or_else(|| AppError::internal("初始入库流水缺失"))?;
            tx.commit().await.map_err(Self::db_error)?;
            return Ok(InitialStockResponse {
                product_id,
                sku_id,
                qty: existing_qty,
                on_hand: ledger.on_hand_after,
                locked: ledger.locked_after,
                available: ledger.on_hand_after - ledger.locked_after,
                ledger_id: ledger.id,
                doc_no: ledger.doc_no,
                order_id: order.id,
            });
        }

        sqlx::query("INSERT INTO stock_in_item (order_id, sku_id, qty, remark) VALUES ($1, $2, $3, '初始库存')")
            .bind(order.id)
            .bind(sku_id)
            .bind(qty)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        let updated_order = sqlx::query_as::<_, StockInOrderRow>(
            "UPDATE stock_in_order \
             SET item_count = item_count + 1, total_qty = total_qty + $2 \
             WHERE id = $1 \
             RETURNING id, doc_no, status, source_type, source_id, remark, item_count, total_qty, \
                       created_by, submitted_at, created_at",
        )
        .bind(order.id)
        .bind(qty)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;

        Self::ensure_balance_row(&mut tx, sku_id, now).await?;
        let balance = Self::load_balance_for_update(&mut tx, sku_id)
            .await?
            .ok_or_else(|| AppError::internal("库存余额行创建失败"))?;
        let on_hand_after = balance
            .on_hand
            .checked_add(qty)
            .ok_or_else(|| AppError::internal("在库数量超出范围"))?;
        sqlx::query(
            "UPDATE inventory_balance SET on_hand = $2, version = version + 1, updated_at = $3 \
             WHERE sku_id = $1",
        )
        .bind(sku_id)
        .bind(on_hand_after)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let (operator_id_db, operator_name) = Self::system_operator(operator_id);
        let ledger = Self::insert_ledger(
            &mut tx,
            NewLedger {
                sku_id,
                biz_type: "initial",
                change_qty: qty,
                on_hand_before: balance.on_hand,
                on_hand_after,
                locked_before: balance.locked,
                locked_after: balance.locked,
                doc_type: "stock_in",
                doc_no: &order.doc_no,
                idempotency_key: &ledger_key,
                operator_id: operator_id_db,
                operator_name: &operator_name,
                created_at: now,
            },
        )
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        self.record_operation_log(OperationLogEntry {
            operator_id: operator_id.unwrap_or(0),
            module: "inventory",
            action: "inventory.initial_stock".to_string(),
            target_type: "stock_in_order",
            target_id: updated_order.id,
            target_no: Some(updated_order.doc_no.clone()),
            before: None,
            after: Some(json!({
                "product_id": product_id,
                "sku_id": sku_id,
                "qty": qty,
                "on_hand": on_hand_after,
                "ledger_id": ledger.id,
            })),
        })
        .await;
        Ok(InitialStockResponse {
            product_id,
            sku_id,
            qty,
            on_hand: on_hand_after,
            locked: ledger.locked_after,
            available: on_hand_after - ledger.locked_after,
            ledger_id: ledger.id,
            doc_no: updated_order.doc_no,
            order_id: updated_order.id,
        })
    }
}
