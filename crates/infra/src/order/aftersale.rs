//! 03 售后链路：用户申请/进度/撤销、后台列表/详情、同意退款/拒绝/退货确认。

use std::collections::HashSet;

use serde_json::{json, Value};
use sqlx::PgConnection;

use shop_domain::order::*;
use shop_domain::product::AppError;
use shop_domain::settings::RequestMeta;

use super::model::*;
use super::service::OrderService;

impl OrderService {
    async fn fetch_after_sale_by_id(
        conn: &mut PgConnection,
        id: i64,
    ) -> Result<Option<AfterSaleRow>, AppError> {
        let sql = format!("SELECT {AFTER_SALE_COLUMNS} FROM after_sale WHERE id = $1");
        sqlx::query_as::<_, AfterSaleRow>(&sql)
            .bind(id)
            .fetch_optional(conn)
            .await
            .map_err(Self::db_error)
    }

    async fn fetch_after_sale_by_id_for_update(
        conn: &mut PgConnection,
        id: i64,
    ) -> Result<Option<AfterSaleRow>, AppError> {
        let sql = format!("SELECT {AFTER_SALE_COLUMNS} FROM after_sale WHERE id = $1 FOR UPDATE");
        sqlx::query_as::<_, AfterSaleRow>(&sql)
            .bind(id)
            .fetch_optional(conn)
            .await
            .map_err(Self::db_error)
    }

    async fn fetch_after_sale_by_no_for_update(
        conn: &mut PgConnection,
        after_sale_no: &str,
    ) -> Result<Option<AfterSaleRow>, AppError> {
        let sql = format!(
            "SELECT {AFTER_SALE_COLUMNS} FROM after_sale WHERE after_sale_no = $1 FOR UPDATE"
        );
        sqlx::query_as::<_, AfterSaleRow>(&sql)
            .bind(after_sale_no)
            .fetch_optional(conn)
            .await
            .map_err(Self::db_error)
    }

    async fn resolve_after_sale_ref(&self, reference: &str) -> Result<AfterSaleRow, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let sql = if reference.parse::<i64>().is_ok() {
            format!("SELECT {AFTER_SALE_COLUMNS} FROM after_sale WHERE id = $1")
        } else {
            format!("SELECT {AFTER_SALE_COLUMNS} FROM after_sale WHERE after_sale_no = $1")
        };
        let row = if let Ok(id) = reference.parse::<i64>() {
            sqlx::query_as::<_, AfterSaleRow>(&sql)
                .bind(id)
                .fetch_optional(&mut *conn)
                .await
        } else {
            sqlx::query_as::<_, AfterSaleRow>(&sql)
                .bind(reference)
                .fetch_optional(&mut *conn)
                .await
        }
        .map_err(Self::db_error)?;
        row.ok_or_else(|| AppError::not_found("AFTER_SALE_NOT_FOUND", "售后单不存在"))
    }

    async fn lock_after_sale_ref(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        reference: &str,
    ) -> Result<Option<AfterSaleRow>, AppError> {
        if let Ok(id) = reference.parse::<i64>() {
            Self::fetch_after_sale_by_id_for_update(tx, id).await
        } else {
            Self::fetch_after_sale_by_no_for_update(tx, reference).await
        }
    }

    async fn load_after_sale_items(
        conn: &mut PgConnection,
        after_sale_id: i64,
    ) -> Result<Vec<AfterSaleItemRow>, AppError> {
        sqlx::query_as::<_, AfterSaleItemRow>(
            "SELECT asi.id, asi.after_sale_id, asi.order_item_id, asi.sku_id, asi.qty, \
                    asi.refund_amount, oi.product_name, oi.sku_spec, oi.image_url, \
                    oi.unit_price, oi.paid_amount AS item_paid_amount \
             FROM after_sale_item asi JOIN order_item oi ON oi.id = asi.order_item_id \
             WHERE asi.after_sale_id = $1 ORDER BY asi.id ASC",
        )
        .bind(after_sale_id)
        .fetch_all(conn)
        .await
        .map_err(Self::db_error)
    }

    pub(crate) async fn build_after_sale_detail(
        &self,
        after_sale_id: i64,
        admin: bool,
    ) -> Result<AfterSaleDetail, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let row = Self::fetch_after_sale_by_id(&mut conn, after_sale_id)
            .await?
            .ok_or_else(|| AppError::not_found("AFTER_SALE_NOT_FOUND", "售后单不存在"))?;
        let order = Self::fetch_order_by_id(&mut conn, row.order_id)
            .await?
            .ok_or_else(|| AppError::not_found("ORDER_NOT_FOUND", "订单不存在"))?;
        let items = Self::load_after_sale_items(&mut conn, row.id)
            .await?
            .into_iter()
            .map(AfterSaleItemRow::into_view)
            .collect();
        let refund = sqlx::query_as::<_, RefundRow>(
            "SELECT id, refund_no, order_id, after_sale_id, amount, status, idempotency_key, \
                    refunded_at, fail_reason, created_at \
             FROM refund WHERE after_sale_id = $1 ORDER BY id DESC LIMIT 1",
        )
        .bind(row.id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?
        .map(RefundRow::into_view);
        let user = if admin {
            Self::load_user_brief(&mut conn, row.user_id)
                .await?
                .map(UserBriefRow::into_view)
        } else {
            None
        };
        let evidence_urls = row.evidence_list();
        Ok(AfterSaleDetail {
            id: row.id,
            after_sale_no: row.after_sale_no,
            order_id: row.order_id,
            order_no: order.order_no,
            user_id: row.user_id,
            user,
            r#type: row.r#type,
            reason: row.reason,
            description: row.description,
            amount: row.amount,
            status: row.status,
            reject_reason: row.reject_reason,
            evidence_urls,
            item_count: row.item_count,
            items,
            refund,
            order_status: order.status,
            order_pay_amount: order.pay_amount,
            order_refunded_amount: order.refunded_amount,
            after_sale_deadline: order.completed_at.map(after_sale_deadline),
            approved_at: row.approved_at,
            completed_at: row.completed_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }

    // ---------------- 用户申请 / 列表 / 详情 / 撤销 ----------------

    pub async fn mp_apply_after_sale(
        &self,
        user_id: i64,
        order_reference: &str,
        req: AfterSaleCreateRequest,
    ) -> Result<AfterSaleDetail, AppError> {
        let kind = normalize_after_sale_type(req.kind.as_deref())?;
        let reason = validate_reason(&req.reason)?;
        let description = validate_description(req.description.as_deref())?;
        let evidence_urls = validate_evidence_urls(&req.evidence_urls)?;
        if req.items.is_empty() {
            return Err(AppError::validation("items", "请选择售后商品明细"));
        }
        let mut seen_items = HashSet::new();
        for item in &req.items {
            if !seen_items.insert(item.order_item_id) {
                return Err(AppError::validation("items", "同一订单明细行不能重复选择"));
            }
        }
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let order = if let Ok(id) = order_reference.parse::<i64>() {
            Self::fetch_order_by_id_for_update(&mut tx, id).await?
        } else {
            Self::fetch_order_by_no_for_update(&mut tx, order_reference).await?
        }
        .ok_or_else(|| AppError::not_found("ORDER_NOT_FOUND", "订单不存在"))?;
        if order.user_id != user_id {
            return Err(AppError::forbidden());
        }
        if order.status != ORDER_STATUS_COMPLETED {
            return Err(AppError::conflict(
                "ORDER_NOT_AFTER_SALEABLE",
                "仅已完成订单可申请售后",
            ));
        }
        let completed_at = order.completed_at.ok_or_else(|| {
            AppError::conflict("ORDER_NOT_AFTER_SALEABLE", "订单完成时间缺失，无法申请售后")
        })?;
        if !is_within_after_sale_window(completed_at, now) {
            return Err(AppError::conflict(
                "AFTER_SALE_EXPIRED",
                "已超过订单完成后的 7 天售后申请期限",
            ));
        }
        let active_exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM after_sale WHERE order_id = $1 \
             AND status IN ('pending', 'approved', 'returning'))",
        )
        .bind(order.id)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        if active_exists {
            return Err(AppError::conflict(
                "AFTER_SALE_EXISTS",
                "该订单已有进行中的售后单，请等待处理完成或撤销后再申请",
            ));
        }

        let order_items = Self::load_order_items(&mut tx, order.id).await?;
        let item_map: std::collections::HashMap<i64, &OrderItemRow> =
            order_items.iter().map(|item| (item.id, item)).collect();
        let mut line_requests: Vec<(i64, i64, i32, i32)> = Vec::new();
        let mut total_amount = 0i32;
        for input in &req.items {
            let item = item_map
                .get(&input.order_item_id)
                .ok_or_else(|| AppError::validation("items", "所选订单明细不存在或不属于该订单"))?;
            let refund_amount = resolve_line_refund_amount(
                item.paid_amount,
                item.qty,
                item.refunded_qty,
                item.refunded_amount,
                input.qty,
                input.refund_amount,
            )?;
            total_amount = total_amount
                .checked_add(refund_amount)
                .ok_or_else(|| AppError::validation("amount", "退款金额超出范围"))?;
            line_requests.push((item.id, item.sku_id, input.qty, refund_amount));
        }
        let remaining_order_amount = refundable_amount(order.pay_amount, order.refunded_amount);
        if total_amount < 1 || total_amount > remaining_order_amount {
            return Err(AppError::conflict(
                "REFUND_EXCEEDS_PAID",
                "退款金额超过订单可退金额",
            ));
        }
        if let Some(amount) = req.amount {
            if amount < 1 {
                return Err(AppError::validation(
                    "amount",
                    "退款金额需为不小于 1 分的整数",
                ));
            }
            if amount != total_amount {
                return Err(AppError::validation(
                    "amount",
                    "退款金额与所选明细行分摊金额合计不一致",
                ));
            }
        }

        let after_sale_no = Self::next_doc_no(&mut tx, "AS", 6, now).await?;
        let evidence_json =
            Value::Array(evidence_urls.iter().cloned().map(Value::String).collect());
        let inserted = sqlx::query_as::<_, AfterSaleRow>(&format!(
            "INSERT INTO after_sale \
             (after_sale_no, order_id, user_id, type, reason, description, amount, status, \
              evidence_urls, item_count, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, 'pending', $8, $9, $10, $10) \
             RETURNING {AFTER_SALE_COLUMNS}"
        ))
        .bind(&after_sale_no)
        .bind(order.id)
        .bind(user_id)
        .bind(&kind)
        .bind(&reason)
        .bind(&description)
        .bind(total_amount)
        .bind(&evidence_json)
        .bind(line_requests.len() as i32)
        .bind(now)
        .fetch_one(&mut *tx)
        .await;
        let after_sale = match inserted {
            Ok(row) => row,
            Err(err) if Self::is_unique_violation(&err, "uk_after_sale_active") => {
                return Err(AppError::conflict(
                    "AFTER_SALE_EXISTS",
                    "该订单已有进行中的售后单",
                ));
            }
            Err(err) => return Err(Self::db_error(err)),
        };
        for (order_item_id, sku_id, qty, refund_amount) in &line_requests {
            sqlx::query(
                "INSERT INTO after_sale_item (after_sale_id, order_item_id, sku_id, qty, refund_amount) \
                 VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(after_sale.id)
            .bind(order_item_id)
            .bind(sku_id)
            .bind(qty)
            .bind(refund_amount)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        }
        let nickname: String = sqlx::query_scalar("SELECT nickname FROM \"user\" WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(Self::db_error)?
            .unwrap_or_else(|| "用户".to_string());
        Self::insert_order_log(
            &mut tx,
            order.id,
            "after_sale_apply",
            Some(ORDER_STATUS_COMPLETED),
            Some(ORDER_STATUS_COMPLETED),
            "user",
            Some(user_id),
            &nickname,
            Some(json!({
                "after_sale_no": after_sale.after_sale_no,
                "type": kind,
                "amount": total_amount,
                "items": line_requests.iter().map(|(order_item_id, sku_id, qty, refund_amount)| json!({
                    "order_item_id": order_item_id,
                    "sku_id": sku_id,
                    "qty": qty,
                    "refund_amount": refund_amount,
                })).collect::<Vec<_>>(),
            })),
            now,
        )
        .await?;
        tx.commit().await.map_err(Self::db_error)?;
        self.build_after_sale_detail(after_sale.id, false).await
    }

    async fn list_after_sales_internal(
        &self,
        user_id: Option<i64>,
        query: AfterSaleQuery,
        admin: bool,
    ) -> Result<AfterSaleListResponse, AppError> {
        let (page, page_size) = super::service::normalize_page(query.page, query.page_size, 20);
        let status = query
            .status
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("all"))
            .map(str::to_string);
        let kind = query
            .kind
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("all"))
            .map(str::to_string);
        let order_no = query
            .order_no
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let from = query
            .from
            .as_deref()
            .and_then(|value| parse_time_bound(value, false));
        let to = query
            .to
            .as_deref()
            .and_then(|value| parse_time_bound(value, true));
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM after_sale a JOIN orders o ON o.id = a.order_id \
             WHERE ($1::bigint IS NULL OR a.user_id = $1) \
               AND ($2::text IS NULL OR a.status = $2) \
               AND ($3::text IS NULL OR a.type = $3) \
               AND ($4::text IS NULL OR o.order_no = $4) \
               AND ($5::timestamptz IS NULL OR a.created_at >= $5) \
               AND ($6::timestamptz IS NULL OR a.created_at <= $6)",
        )
        .bind(user_id)
        .bind(&status)
        .bind(&kind)
        .bind(&order_no)
        .bind(from)
        .bind(to)
        .fetch_one(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let rows = sqlx::query_as::<_, AfterSaleListRow>(
            "SELECT a.id, a.after_sale_no, a.order_id, o.order_no, a.user_id, u.user_no, \
                    u.nickname AS user_nickname, u.phone_masked AS user_phone_masked, a.type, \
                    a.amount, a.status, a.reject_reason, a.item_count, a.created_at, a.completed_at \
             FROM after_sale a \
             JOIN orders o ON o.id = a.order_id \
             JOIN \"user\" u ON u.id = a.user_id \
             WHERE ($1::bigint IS NULL OR a.user_id = $1) \
               AND ($2::text IS NULL OR a.status = $2) \
               AND ($3::text IS NULL OR a.type = $3) \
               AND ($4::text IS NULL OR o.order_no = $4) \
               AND ($5::timestamptz IS NULL OR a.created_at >= $5) \
               AND ($6::timestamptz IS NULL OR a.created_at <= $6) \
             ORDER BY a.id DESC LIMIT $7 OFFSET $8",
        )
        .bind(user_id)
        .bind(&status)
        .bind(&kind)
        .bind(&order_no)
        .bind(from)
        .bind(to)
        .bind(page_size as i64)
        .bind(((page - 1) * page_size) as i64)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let items = rows
            .into_iter()
            .map(|row| AfterSaleListItem {
                id: row.id,
                after_sale_no: row.after_sale_no,
                order_id: row.order_id,
                order_no: row.order_no,
                user_id: row.user_id,
                user: admin.then_some(OrderUserView {
                    id: row.user_id,
                    user_no: row.user_no,
                    nickname: row.user_nickname,
                    phone_masked: row.user_phone_masked,
                }),
                r#type: row.r#type,
                amount: row.amount,
                status: row.status,
                reject_reason: row.reject_reason,
                item_count: row.item_count,
                created_at: row.created_at,
                completed_at: row.completed_at,
            })
            .collect();
        let has_more = (page as i64 * page_size as i64) < total;
        Ok(AfterSaleListResponse {
            items,
            total,
            page,
            page_size,
            has_more,
        })
    }

    pub async fn mp_list_after_sales(
        &self,
        user_id: i64,
        query: AfterSaleQuery,
    ) -> Result<AfterSaleListResponse, AppError> {
        self.list_after_sales_internal(Some(user_id), query, false)
            .await
    }

    pub async fn mp_get_after_sale(
        &self,
        user_id: i64,
        reference: &str,
    ) -> Result<AfterSaleDetail, AppError> {
        let row = self.resolve_after_sale_ref(reference).await?;
        if row.user_id != user_id {
            return Err(AppError::forbidden());
        }
        self.build_after_sale_detail(row.id, false).await
    }

    pub async fn mp_cancel_after_sale(
        &self,
        user_id: i64,
        reference: &str,
    ) -> Result<AfterSaleDetail, AppError> {
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let row = Self::lock_after_sale_ref(&mut tx, reference)
            .await?
            .ok_or_else(|| AppError::not_found("AFTER_SALE_NOT_FOUND", "售后单不存在"))?;
        if row.user_id != user_id {
            return Err(AppError::forbidden());
        }
        if row.status == AFTER_SALE_STATUS_CLOSED {
            tx.commit().await.map_err(Self::db_error)?;
            return self.build_after_sale_detail(row.id, false).await;
        }
        if row.status != AFTER_SALE_STATUS_PENDING || row.refund_started_at.is_some() {
            return Err(AppError::conflict(
                "AFTER_SALE_NOT_CANCELABLE",
                "仅待处理售后单可撤销",
            ));
        }
        let affected = sqlx::query(
            "UPDATE after_sale SET status = 'closed', updated_at = $2 \
             WHERE id = $1 AND status = 'pending' AND refund_started_at IS NULL",
        )
        .bind(row.id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?
        .rows_affected();
        if affected == 0 {
            return Err(AppError::conflict(
                "AFTER_SALE_NOT_CANCELABLE",
                "售后单状态已变化，无法撤销",
            ));
        }
        let nickname: String = sqlx::query_scalar("SELECT nickname FROM \"user\" WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(Self::db_error)?
            .unwrap_or_else(|| "用户".to_string());
        Self::insert_order_log(
            &mut tx,
            row.order_id,
            "after_sale_closed",
            None,
            None,
            "user",
            Some(user_id),
            &nickname,
            Some(json!({
                "after_sale_no": row.after_sale_no,
                "amount": row.amount,
                "reason": "用户撤销售后申请",
            })),
            now,
        )
        .await?;
        tx.commit().await.map_err(Self::db_error)?;
        self.build_after_sale_detail(row.id, false).await
    }

    // ---------------- 后台列表 / 详情 / 审核 ----------------

    pub async fn admin_list_after_sales(
        &self,
        actor: &AdminOrderActor,
        query: AfterSaleQuery,
    ) -> Result<AfterSaleListResponse, AppError> {
        if !actor.has_read() {
            return Err(AppError::forbidden());
        }
        self.list_after_sales_internal(None, query, true).await
    }

    pub async fn admin_get_after_sale(
        &self,
        actor: &AdminOrderActor,
        reference: &str,
    ) -> Result<AfterSaleDetail, AppError> {
        if !actor.has_read() {
            return Err(AppError::forbidden());
        }
        let row = self.resolve_after_sale_ref(reference).await?;
        self.build_after_sale_detail(row.id, true).await
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn record_admin_action(
        &self,
        actor: &AdminOrderActor,
        action: &'static str,
        object_type: &'static str,
        target_id: i64,
        target_no: Option<String>,
        before: Option<Value>,
        after: Option<Value>,
    ) {
        self.record_operation_log(shop_domain::product::OperationLogEntry {
            operator_id: actor.operator_id,
            module: "order",
            action: action.to_string(),
            target_type: object_type,
            target_id,
            target_no,
            before,
            after,
        })
        .await;
    }

    pub async fn admin_approve_after_sale(
        &self,
        actor: &AdminOrderActor,
        meta: &RequestMeta,
        reference: &str,
    ) -> Result<AfterSaleDetail, AppError> {
        if !actor.has_refund() {
            self.write_denied_log(
                actor,
                "order.aftersale_approve",
                "after_sale",
                Some(reference.to_string()),
                None,
                meta,
            )
            .await;
            return Err(AppError::forbidden());
        }
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let row = Self::lock_after_sale_ref(&mut tx, reference)
            .await?
            .ok_or_else(|| AppError::not_found("AFTER_SALE_NOT_FOUND", "售后单不存在"))?;
        if row.status != AFTER_SALE_STATUS_PENDING || row.refund_started_at.is_some() {
            return Err(AppError::conflict(
                "AFTER_SALE_ALREADY_PROCESSED",
                "售后单已处理或状态不可审核",
            ));
        }
        let order = Self::fetch_order_by_id(&mut tx, row.order_id)
            .await?
            .ok_or_else(|| AppError::not_found("ORDER_NOT_FOUND", "订单不存在"))?;
        if row.r#type == AFTER_SALE_TYPE_RETURN_REFUND {
            let updated: Option<AfterSaleRow> = sqlx::query_as::<_, AfterSaleRow>(&format!(
                "UPDATE after_sale SET status = 'returning', approved_at = $2, updated_at = $2 \
                 WHERE id = $1 AND status = 'pending' AND refund_started_at IS NULL \
                 RETURNING {AFTER_SALE_COLUMNS}"
            ))
            .bind(row.id)
            .bind(now)
            .fetch_optional(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            let Some(updated) = updated else {
                return Err(AppError::conflict(
                    "AFTER_SALE_ALREADY_PROCESSED",
                    "售后单已处理或状态不可审核",
                ));
            };
            Self::insert_order_log(
                &mut tx,
                order.id,
                "after_sale_approved",
                Some(&order.status),
                Some(&order.status),
                "admin",
                Some(actor.operator_id),
                &actor.operator_name,
                Some(json!({
                    "after_sale_no": updated.after_sale_no,
                    "type": AFTER_SALE_TYPE_RETURN_REFUND,
                    "amount": updated.amount,
                    "next_status": "returning",
                    "message": "已同意退货退款，等待退货确认",
                })),
                now,
            )
            .await?;
            tx.commit().await.map_err(Self::db_error)?;
            self.record_admin_action(
                actor,
                "order.aftersale_approve",
                "after_sale",
                row.id,
                Some(row.after_sale_no.clone()),
                Some(json!({ "status": "pending" })),
                Some(json!({ "status": "returning", "amount": row.amount })),
            )
            .await;
            return self.build_after_sale_detail(row.id, true).await;
        }

        let updated: Option<AfterSaleRow> = sqlx::query_as::<_, AfterSaleRow>(&format!(
            "UPDATE after_sale SET status = 'approved', approved_at = $2, refund_started_at = $2, \
                    updated_at = $2 \
             WHERE id = $1 AND status = 'pending' AND refund_started_at IS NULL \
             RETURNING {AFTER_SALE_COLUMNS}"
        ))
        .bind(row.id)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some(updated) = updated else {
            return Err(AppError::conflict(
                "AFTER_SALE_ALREADY_PROCESSED",
                "售后单已处理或状态不可审核",
            ));
        };
        let refund_no = updated.after_sale_no.clone();
        let idempotency_key = format!("refund:{refund_no}");
        let refund_insert = sqlx::query_scalar::<_, i64>(
            "INSERT INTO refund \
             (refund_no, order_id, after_sale_id, amount, status, idempotency_key, created_at) \
             VALUES ($1, $2, $3, $4, 'pending', $5, $6) RETURNING id",
        )
        .bind(&refund_no)
        .bind(order.id)
        .bind(row.id)
        .bind(updated.amount)
        .bind(&idempotency_key)
        .bind(now)
        .fetch_one(&mut *tx)
        .await;
        let refund_id = match refund_insert {
            Ok(id) => id,
            Err(err)
                if Self::is_unique_violation(&err, "uk_refund_after_sale")
                    || Self::is_unique_violation(&err, "uk_refund_idem")
                    || Self::is_unique_violation(&err, "uk_refund_no") =>
            {
                return Err(AppError::conflict(
                    "AFTER_SALE_ALREADY_PROCESSED",
                    "售后单已发起退款",
                ));
            }
            Err(err) => return Err(Self::db_error(err)),
        };
        Self::insert_order_log(
            &mut tx,
            order.id,
            "after_sale_approved",
            Some(&order.status),
            Some(&order.status),
            "admin",
            Some(actor.operator_id),
            &actor.operator_name,
            Some(json!({
                "after_sale_no": updated.after_sale_no,
                "type": AFTER_SALE_TYPE_REFUND_ONLY,
                "amount": updated.amount,
                "refund_no": refund_no,
                "message": "同意售后并原路退款",
            })),
            now,
        )
        .await?;
        tx.commit().await.map_err(Self::db_error)?;

        let refund = self
            .process_refund(
                refund_id,
                "售后退款",
                "admin",
                Some(actor.operator_id),
                &actor.operator_name,
            )
            .await?;
        let detail = self.build_after_sale_detail(row.id, true).await?;
        self.record_admin_action(
            actor,
            "order.aftersale_approve",
            "after_sale",
            row.id,
            Some(row.after_sale_no.clone()),
            Some(json!({ "status": "pending", "amount": row.amount })),
            Some(json!({
                "status": detail.status,
                "amount": detail.amount,
                "refund_no": refund.refund_no,
                "refund_status": refund.status,
            })),
        )
        .await;
        Ok(detail)
    }

    pub async fn admin_confirm_return(
        &self,
        actor: &AdminOrderActor,
        meta: &RequestMeta,
        reference: &str,
    ) -> Result<AfterSaleDetail, AppError> {
        if !actor.has_refund() {
            self.write_denied_log(
                actor,
                "order.aftersale_return_confirm",
                "after_sale",
                Some(reference.to_string()),
                None,
                meta,
            )
            .await;
            return Err(AppError::forbidden());
        }
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let row = Self::lock_after_sale_ref(&mut tx, reference)
            .await?
            .ok_or_else(|| AppError::not_found("AFTER_SALE_NOT_FOUND", "售后单不存在"))?;
        if row.r#type != AFTER_SALE_TYPE_RETURN_REFUND
            || !matches!(
                row.status.as_str(),
                AFTER_SALE_STATUS_APPROVED | AFTER_SALE_STATUS_RETURNING
            )
            || row.refund_started_at.is_some()
        {
            return Err(AppError::conflict(
                "AFTER_SALE_NOT_RETURNABLE",
                "仅已同意退货退款且等待退货的售后单可确认退货",
            ));
        }
        let order = Self::fetch_order_by_id(&mut tx, row.order_id)
            .await?
            .ok_or_else(|| AppError::not_found("ORDER_NOT_FOUND", "订单不存在"))?;
        let updated: Option<AfterSaleRow> = sqlx::query_as::<_, AfterSaleRow>(&format!(
            "UPDATE after_sale SET status = 'returning', refund_started_at = $2, updated_at = $2 \
             WHERE id = $1 AND status IN ('approved', 'returning') AND refund_started_at IS NULL \
             RETURNING {AFTER_SALE_COLUMNS}"
        ))
        .bind(row.id)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some(updated) = updated else {
            return Err(AppError::conflict(
                "AFTER_SALE_NOT_RETURNABLE",
                "售后单状态已变化，无法确认退货",
            ));
        };
        let refund_no = updated.after_sale_no.clone();
        let idempotency_key = format!("refund:{refund_no}");
        let refund_id = match sqlx::query_scalar::<_, i64>(
            "INSERT INTO refund \
             (refund_no, order_id, after_sale_id, amount, status, idempotency_key, created_at) \
             VALUES ($1, $2, $3, $4, 'pending', $5, $6) RETURNING id",
        )
        .bind(&refund_no)
        .bind(order.id)
        .bind(row.id)
        .bind(updated.amount)
        .bind(&idempotency_key)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(id) => id,
            Err(err)
                if Self::is_unique_violation(&err, "uk_refund_after_sale")
                    || Self::is_unique_violation(&err, "uk_refund_idem")
                    || Self::is_unique_violation(&err, "uk_refund_no") =>
            {
                return Err(AppError::conflict(
                    "AFTER_SALE_ALREADY_PROCESSED",
                    "售后单已发起退款",
                ));
            }
            Err(err) => return Err(Self::db_error(err)),
        };
        Self::insert_order_log(
            &mut tx,
            order.id,
            "after_sale_return_confirmed",
            Some(&order.status),
            Some(&order.status),
            "admin",
            Some(actor.operator_id),
            &actor.operator_name,
            Some(json!({
                "after_sale_no": updated.after_sale_no,
                "amount": updated.amount,
                "refund_no": refund_no,
                "message": "已确认收到退货并发起原路退款",
            })),
            now,
        )
        .await?;
        tx.commit().await.map_err(Self::db_error)?;
        let refund = self
            .process_refund(
                refund_id,
                "售后退款",
                "admin",
                Some(actor.operator_id),
                &actor.operator_name,
            )
            .await?;
        let detail = self.build_after_sale_detail(row.id, true).await?;
        self.record_admin_action(
            actor,
            "order.aftersale_return_confirm",
            "after_sale",
            row.id,
            Some(row.after_sale_no.clone()),
            Some(json!({ "status": row.status, "amount": row.amount })),
            Some(json!({
                "status": detail.status,
                "amount": detail.amount,
                "refund_no": refund.refund_no,
                "refund_status": refund.status,
            })),
        )
        .await;
        Ok(detail)
    }

    pub async fn admin_reject_after_sale(
        &self,
        actor: &AdminOrderActor,
        meta: &RequestMeta,
        reference: &str,
        req: RejectRequest,
    ) -> Result<AfterSaleDetail, AppError> {
        if !actor.has_aftersale() {
            self.write_denied_log(
                actor,
                "order.aftersale_reject",
                "after_sale",
                Some(reference.to_string()),
                None,
                meta,
            )
            .await;
            return Err(AppError::forbidden());
        }
        let reason = validate_reject_reason(&req.reason)?;
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let row = Self::lock_after_sale_ref(&mut tx, reference)
            .await?
            .ok_or_else(|| AppError::not_found("AFTER_SALE_NOT_FOUND", "售后单不存在"))?;
        let rejectable = matches!(
            row.status.as_str(),
            AFTER_SALE_STATUS_PENDING | AFTER_SALE_STATUS_APPROVED | AFTER_SALE_STATUS_RETURNING
        ) && row.refund_started_at.is_none();
        if !rejectable {
            return Err(AppError::conflict(
                "AFTER_SALE_NOT_REJECTABLE",
                "售后单当前状态不可拒绝",
            ));
        }
        let updated: Option<AfterSaleRow> = sqlx::query_as::<_, AfterSaleRow>(&format!(
            "UPDATE after_sale SET status = 'rejected', reject_reason = $2, updated_at = $3 \
             WHERE id = $1 AND status IN ('pending', 'approved', 'returning') \
               AND refund_started_at IS NULL \
             RETURNING {AFTER_SALE_COLUMNS}"
        ))
        .bind(row.id)
        .bind(&reason)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some(updated) = updated else {
            return Err(AppError::conflict(
                "AFTER_SALE_NOT_REJECTABLE",
                "售后单状态已变化，无法拒绝",
            ));
        };
        Self::insert_order_log(
            &mut tx,
            row.order_id,
            "after_sale_rejected",
            None,
            None,
            "admin",
            Some(actor.operator_id),
            &actor.operator_name,
            Some(json!({
                "after_sale_no": updated.after_sale_no,
                "reason": reason,
                "amount": updated.amount,
            })),
            now,
        )
        .await?;
        tx.commit().await.map_err(Self::db_error)?;
        self.record_admin_action(
            actor,
            "order.aftersale_reject",
            "after_sale",
            row.id,
            Some(row.after_sale_no.clone()),
            Some(json!({ "status": row.status })),
            Some(json!({ "status": "rejected", "reject_reason": reason })),
        )
        .await;
        self.build_after_sale_detail(row.id, true).await
    }
}
