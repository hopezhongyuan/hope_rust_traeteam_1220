//! 03 后台订单：列表、详情、发货、运单更正、备注、取消（待支付释放 / 已支付仅原路退款）。

use serde_json::json;

use shop_domain::order::*;
use shop_domain::product::AppError;
use shop_domain::settings::RequestMeta;

use super::model::*;
use super::service::{normalize_page, OrderService};

fn escape_like(raw: &str) -> String {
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

impl OrderService {
    pub async fn admin_list_orders(
        &self,
        actor: &AdminOrderActor,
        query: AdminOrderQuery,
    ) -> Result<OrderListResponse, AppError> {
        if !actor.has_read() {
            return Err(AppError::forbidden());
        }
        let (page, page_size) = normalize_page(query.page, query.page_size, 20);
        let order_no = query
            .order_no
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let keyword = query
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(escape_like);
        let phone = query
            .phone
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let receiver = query
            .receiver
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(escape_like);
        let status = query
            .status
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("all"))
            .map(str::to_string);
        let from = query
            .from
            .as_deref()
            .and_then(|value| parse_time_bound(value, false));
        let to = query
            .to
            .as_deref()
            .and_then(|value| parse_time_bound(value, true));
        let need_addr = keyword.is_some() || phone.is_some() || receiver.is_some();
        let order_cols =
            "o.id, o.order_no, o.user_id, o.status, o.item_amount, o.member_discount_amount, \
                o.coupon_discount_amount, o.coupon_instance_id, o.discount_amount, o.shipping_fee, \
                o.pay_amount, o.distributor_id, o.l1_bps, o.l1_amount, o.l2_bps, o.l2_amount, \
                o.point_awarded, o.refunded_amount, o.remark, o.buyer_note, \
                o.create_idempotency_key, o.paid_at, o.shipped_at, o.completed_at, \
                o.cancelled_at, o.close_reason, o.created_at, o.updated_at";
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let (total, rows) = if need_addr {
            let condition = "FROM orders o LEFT JOIN order_address addr ON addr.order_id = o.id \
                 WHERE ($1::text IS NULL OR o.order_no = $1) \
                   AND ($2::text IS NULL OR o.order_no ILIKE '%' || $2 || '%' ESCAPE '\\' \
                        OR addr.phone ILIKE '%' || $2 || '%' ESCAPE '\\' \
                        OR addr.receiver ILIKE '%' || $2 || '%' ESCAPE '\\') \
                   AND ($3::text IS NULL OR addr.phone = $3) \
                   AND ($4::text IS NULL OR addr.receiver ILIKE '%' || $4 || '%' ESCAPE '\\') \
                   AND ($5::text IS NULL OR o.status = $5) \
                   AND ($6::timestamptz IS NULL OR o.created_at >= $6) \
                   AND ($7::timestamptz IS NULL OR o.created_at <= $7)";
            let total: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) {condition}"))
                .bind(&order_no)
                .bind(&keyword)
                .bind(&phone)
                .bind(&receiver)
                .bind(&status)
                .bind(from)
                .bind(to)
                .fetch_one(&mut *conn)
                .await
                .map_err(Self::db_error)?;
            let rows = sqlx::query_as::<_, OrderRow>(&format!(
                "SELECT {order_cols} {condition} ORDER BY o.id DESC LIMIT $8 OFFSET $9"
            ))
            .bind(&order_no)
            .bind(&keyword)
            .bind(&phone)
            .bind(&receiver)
            .bind(&status)
            .bind(from)
            .bind(to)
            .bind(page_size as i64)
            .bind(((page - 1) * page_size) as i64)
            .fetch_all(&mut *conn)
            .await
            .map_err(Self::db_error)?;
            (total, rows)
        } else {
            let condition = "FROM orders o \
                 WHERE ($1::text IS NULL OR o.order_no = $1) \
                   AND ($2::text IS NULL OR o.status = $2) \
                   AND ($3::timestamptz IS NULL OR o.created_at >= $3) \
                   AND ($4::timestamptz IS NULL OR o.created_at <= $4)";
            let total: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) {condition}"))
                .bind(&order_no)
                .bind(&status)
                .bind(from)
                .bind(to)
                .fetch_one(&mut *conn)
                .await
                .map_err(Self::db_error)?;
            let rows = sqlx::query_as::<_, OrderRow>(&format!(
                "SELECT {order_cols} {condition} ORDER BY o.id DESC LIMIT $5 OFFSET $6"
            ))
            .bind(&order_no)
            .bind(&status)
            .bind(from)
            .bind(to)
            .bind(page_size as i64)
            .bind(((page - 1) * page_size) as i64)
            .fetch_all(&mut *conn)
            .await
            .map_err(Self::db_error)?;
            (total, rows)
        };
        let has_more = (page as i64 * page_size as i64) < total;
        if rows.is_empty() {
            return Ok(OrderListResponse {
                items: Vec::new(),
                total,
                page,
                page_size,
                has_more,
            });
        }
        let mut children = Self::load_order_list_children(&mut conn, &rows, true).await?;
        let items = Self::assemble_order_list_items(&rows, true, &mut children);
        Ok(OrderListResponse {
            items,
            total,
            page,
            page_size,
            has_more,
        })
    }

    pub async fn admin_get_order(
        &self,
        actor: &AdminOrderActor,
        reference: &str,
    ) -> Result<OrderDetail, AppError> {
        if !actor.has_read() {
            return Err(AppError::forbidden());
        }
        let order = self.resolve_order_ref(reference).await?;
        self.build_order_detail(order.id, true).await
    }

    pub async fn admin_ship_order(
        &self,
        actor: &AdminOrderActor,
        meta: &RequestMeta,
        reference: &str,
        req: ShipRequest,
    ) -> Result<OrderDetail, AppError> {
        if !actor.has_ship() {
            self.write_denied_log(
                actor,
                "order.ship",
                "order",
                Some(reference.to_string()),
                None,
                meta,
            )
            .await;
            return Err(AppError::forbidden());
        }
        let company = validate_company(&req.company)?;
        let tracking_no = validate_tracking_no(&req.tracking_no)?;
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let order = if let Ok(id) = reference.parse::<i64>() {
            Self::fetch_order_by_id_for_update(&mut tx, id).await?
        } else {
            Self::fetch_order_by_no_for_update(&mut tx, reference).await?
        }
        .ok_or_else(|| AppError::not_found("ORDER_NOT_FOUND", "订单不存在"))?;
        if order.status == ORDER_STATUS_SHIPPED {
            return Err(AppError::conflict(
                "ALREADY_SHIPPED",
                "订单已发货，不能重复发货",
            ));
        }
        if order.status != ORDER_STATUS_PAID {
            return Err(AppError::conflict(
                "ORDER_NOT_SHIPPABLE",
                "仅待发货（已支付）订单可发货",
            ));
        }
        let updated: Option<OrderRow> = sqlx::query_as::<_, OrderRow>(&format!(
            "UPDATE orders SET status = 'shipped', shipped_at = $2, updated_at = $2 \
             WHERE id = $1 AND status = 'paid' RETURNING {ORDER_COLUMNS}"
        ))
        .bind(order.id)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some(updated) = updated else {
            return Err(AppError::conflict(
                "ORDER_NOT_SHIPPABLE",
                "订单状态已变化，无法发货",
            ));
        };
        let shipment_insert = sqlx::query(
            "INSERT INTO shipment \
             (order_id, company, tracking_no, tracking_change_count, shipped_by, shipped_at, updated_at) \
             VALUES ($1, $2, $3, 0, $4, $5, $5)",
        )
        .bind(order.id)
        .bind(&company)
        .bind(&tracking_no)
        .bind(actor.operator_id)
        .bind(now)
        .execute(&mut *tx)
        .await;
        if let Err(err) = shipment_insert {
            if Self::is_unique_violation(&err, "uk_shipment_order") {
                return Err(AppError::conflict("ALREADY_SHIPPED", "订单已存在物流记录"));
            }
            return Err(Self::db_error(err));
        }
        Self::insert_order_log(
            &mut tx,
            order.id,
            "ship",
            Some(ORDER_STATUS_PAID),
            Some(ORDER_STATUS_SHIPPED),
            "admin",
            Some(actor.operator_id),
            &actor.operator_name,
            Some(json!({ "company": company, "tracking_no": tracking_no })),
            now,
        )
        .await?;
        tx.commit().await.map_err(Self::db_error)?;
        self.record_admin_action(
            actor,
            "order.ship",
            "order",
            order.id,
            Some(order.order_no.clone()),
            Some(json!({ "status": ORDER_STATUS_PAID })),
            Some(json!({ "status": ORDER_STATUS_SHIPPED, "company": company, "tracking_no": tracking_no })),
        )
        .await;
        self.build_order_detail(updated.id, true).await
    }

    pub async fn admin_update_shipment(
        &self,
        actor: &AdminOrderActor,
        meta: &RequestMeta,
        reference: &str,
        req: UpdateShipmentRequest,
    ) -> Result<OrderDetail, AppError> {
        if !actor.has_ship() {
            self.write_denied_log(
                actor,
                "order.tracking_update",
                "order",
                Some(reference.to_string()),
                None,
                meta,
            )
            .await;
            return Err(AppError::forbidden());
        }
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let order = if let Ok(id) = reference.parse::<i64>() {
            Self::fetch_order_by_id_for_update(&mut tx, id).await?
        } else {
            Self::fetch_order_by_no_for_update(&mut tx, reference).await?
        }
        .ok_or_else(|| AppError::not_found("ORDER_NOT_FOUND", "订单不存在"))?;
        let shipment = sqlx::query_as::<_, ShipmentRow>(
            "SELECT id, order_id, company, tracking_no, original_tracking_no, tracking_change_count, \
                    shipped_by, shipped_at, updated_at \
             FROM shipment WHERE order_id = $1 FOR UPDATE",
        )
        .bind(order.id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?
        .ok_or_else(|| AppError::conflict("ORDER_NOT_SHIPPED", "订单尚未发货，无物流信息"))?;
        if !matches!(
            order.status.as_str(),
            ORDER_STATUS_SHIPPED | ORDER_STATUS_COMPLETED
        ) {
            return Err(AppError::conflict(
                "ORDER_NOT_SHIPPED",
                "订单当前状态不可更正运单号",
            ));
        }
        if req.company.is_none() && req.tracking_no.is_none() {
            return Err(AppError::validation(
                "tracking_no",
                "请提供要修改的快递公司或运单号",
            ));
        }
        let new_company = match req.company.as_deref() {
            Some(value) => validate_company(value)?,
            None => shipment.company.clone(),
        };
        let new_tracking = match req.tracking_no.as_deref() {
            Some(value) => validate_tracking_no(value)?,
            None => shipment.tracking_no.clone(),
        };
        if new_company == shipment.company && new_tracking == shipment.tracking_no {
            tx.commit().await.map_err(Self::db_error)?;
            return self.build_order_detail(order.id, true).await;
        }
        if now > tracking_correction_deadline(order.shipped_at.unwrap_or(shipment.shipped_at)) {
            return Err(AppError::conflict(
                "TRACKING_CHANGE_EXPIRED",
                "已超过发货后 24 小时，运单号不可更正",
            ));
        }
        if shipment.tracking_change_count >= 1 {
            return Err(AppError::conflict(
                "TRACKING_CHANGE_LIMIT",
                "运单号仅可在发货后 24 小时内更正一次",
            ));
        }
        let updated: Option<ShipmentRow> = sqlx::query_as::<_, ShipmentRow>(
            "UPDATE shipment SET company = $2, tracking_no = $3, \
                    original_tracking_no = COALESCE(original_tracking_no, tracking_no), \
                    tracking_change_count = tracking_change_count + 1, updated_at = $4 \
             WHERE id = $1 AND tracking_change_count = 0 \
             RETURNING id, order_id, company, tracking_no, original_tracking_no, tracking_change_count, \
                       shipped_by, shipped_at, updated_at",
        )
        .bind(shipment.id)
        .bind(&new_company)
        .bind(&new_tracking)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some(updated) = updated else {
            return Err(AppError::conflict(
                "TRACKING_CHANGE_LIMIT",
                "运单号仅可在发货后 24 小时内更正一次",
            ));
        };
        Self::insert_order_log(
            &mut tx,
            order.id,
            "tracking_update",
            Some(&order.status),
            Some(&order.status),
            "admin",
            Some(actor.operator_id),
            &actor.operator_name,
            Some(json!({
                "before": { "company": shipment.company, "tracking_no": shipment.tracking_no },
                "after": { "company": updated.company, "tracking_no": updated.tracking_no },
                "reason": req.reason,
            })),
            now,
        )
        .await?;
        tx.commit().await.map_err(Self::db_error)?;
        self.record_admin_action(
            actor,
            "order.tracking_update",
            "order",
            order.id,
            Some(order.order_no.clone()),
            Some(json!({ "company": shipment.company, "tracking_no": shipment.tracking_no })),
            Some(json!({
                "company": updated.company,
                "tracking_no": updated.tracking_no,
                "original_tracking_no": updated.original_tracking_no,
                "tracking_change_count": updated.tracking_change_count,
            })),
        )
        .await;
        self.build_order_detail(order.id, true).await
    }

    pub async fn admin_remark_order(
        &self,
        actor: &AdminOrderActor,
        meta: &RequestMeta,
        reference: &str,
        req: RemarkRequest,
    ) -> Result<OrderDetail, AppError> {
        if !actor.has_ship() {
            self.write_denied_log(
                actor,
                "order.remark",
                "order",
                Some(reference.to_string()),
                None,
                meta,
            )
            .await;
            return Err(AppError::forbidden());
        }
        let remark = validate_remark(&req.remark)?;
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let order = if let Ok(id) = reference.parse::<i64>() {
            Self::fetch_order_by_id_for_update(&mut tx, id).await?
        } else {
            Self::fetch_order_by_no_for_update(&mut tx, reference).await?
        }
        .ok_or_else(|| AppError::not_found("ORDER_NOT_FOUND", "订单不存在"))?;
        let previous = order.remark.clone();
        sqlx::query("UPDATE orders SET remark = $2, updated_at = $3 WHERE id = $1")
            .bind(order.id)
            .bind(&remark)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        Self::insert_order_log(
            &mut tx,
            order.id,
            "remark",
            None,
            None,
            "admin",
            Some(actor.operator_id),
            &actor.operator_name,
            Some(json!({ "before": previous, "after": remark })),
            now,
        )
        .await?;
        tx.commit().await.map_err(Self::db_error)?;
        self.record_admin_action(
            actor,
            "order.remark",
            "order",
            order.id,
            Some(order.order_no.clone()),
            Some(json!({ "remark": previous })),
            Some(json!({ "remark": remark })),
        )
        .await;
        self.build_order_detail(order.id, true).await
    }

    pub async fn admin_cancel_order(
        &self,
        actor: &AdminOrderActor,
        meta: &RequestMeta,
        reference: &str,
        req: AdminCancelRequest,
    ) -> Result<OrderDetail, AppError> {
        if !actor.has_refund() {
            self.write_denied_log(
                actor,
                "order.cancel",
                "order",
                Some(reference.to_string()),
                None,
                meta,
            )
            .await;
            return Err(AppError::forbidden());
        }
        let reason = match req
            .reason
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(value) if value.chars().count() > 200 => {
                return Err(AppError::validation("reason", "取消原因不能超过 200 字"));
            }
            Some(value) => value.to_string(),
            None => "后台取消订单".to_string(),
        };
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let order = if let Ok(id) = reference.parse::<i64>() {
            Self::fetch_order_by_id_for_update(&mut tx, id).await?
        } else {
            Self::fetch_order_by_no_for_update(&mut tx, reference).await?
        }
        .ok_or_else(|| AppError::not_found("ORDER_NOT_FOUND", "订单不存在"))?;
        if !matches!(
            order.status.as_str(),
            ORDER_STATUS_PENDING_PAY | ORDER_STATUS_PAID
        ) {
            return Err(AppError::conflict(
                "ORDER_NOT_CANCELABLE",
                "仅未发货订单可由后台取消",
            ));
        }
        let previous_status = order.status.clone();
        let updated: Option<OrderRow> = sqlx::query_as::<_, OrderRow>(&format!(
            "UPDATE orders SET status = 'cancelled', close_reason = 'admin', cancelled_at = $2, \
                    updated_at = $2 WHERE id = $1 AND status IN ('pending_pay', 'paid') \
             RETURNING {ORDER_COLUMNS}"
        ))
        .bind(order.id)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some(_updated) = updated else {
            return Err(AppError::conflict(
                "ORDER_NOT_CANCELABLE",
                "订单状态已变化，无法取消",
            ));
        };
        if previous_status == ORDER_STATUS_PENDING_PAY {
            let items = Self::load_order_items(&mut tx, order.id).await?;
            Self::insert_order_log(
                &mut tx,
                order.id,
                "cancel",
                Some(ORDER_STATUS_PENDING_PAY),
                Some(ORDER_STATUS_CANCELLED),
                "admin",
                Some(actor.operator_id),
                &actor.operator_name,
                Some(json!({
                    "reason": reason,
                    "release_required": true,
                    "refund_required": false,
                })),
                now,
            )
            .await?;
            let mut inventory_logs = Vec::new();
            for item in &items {
                let outcome = self
                    .inventory_service
                    .release_stock_on(
                        &mut tx,
                        None,
                        Self::inventory_request(&order.order_no, item.sku_id, item.qty),
                    )
                    .await?;
                if let Some(log) = outcome.log {
                    inventory_logs.push(log);
                }
            }
            tx.commit().await.map_err(Self::db_error)?;
            self.record_inventory_logs(inventory_logs).await;
            self.record_admin_action(
                actor,
                "order.cancel",
                "order",
                order.id,
                Some(order.order_no.clone()),
                Some(json!({ "status": ORDER_STATUS_PENDING_PAY })),
                Some(
                    json!({ "status": ORDER_STATUS_CANCELLED, "release": true, "reason": reason }),
                ),
            )
            .await;
            return self.build_order_detail(order.id, true).await;
        }

        // 已支付待发货取消：只原路退款，不调用 08 release，库存不回补。
        let refund_amount = order.pay_amount - order.refunded_amount;
        if refund_amount < 1 {
            return Err(AppError::conflict("REFUND_EXCEEDS_PAID", "订单无可退金额"));
        }
        let refund_no = Self::next_doc_no(&mut tx, "RF", 6, now).await?;
        let idempotency_key = format!("refund:{refund_no}");
        let refund_id: i64 = sqlx::query_scalar(
            "INSERT INTO refund \
             (refund_no, order_id, after_sale_id, amount, status, idempotency_key, created_at) \
             VALUES ($1, $2, NULL, $3, 'pending', $4, $5) RETURNING id",
        )
        .bind(&refund_no)
        .bind(order.id)
        .bind(refund_amount)
        .bind(&idempotency_key)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        Self::insert_order_log(
            &mut tx,
            order.id,
            "cancel",
            Some(ORDER_STATUS_PAID),
            Some(ORDER_STATUS_CANCELLED),
            "admin",
            Some(actor.operator_id),
            &actor.operator_name,
            Some(json!({
                "reason": reason,
                "release_required": false,
                "refund_required": true,
                "refund_no": refund_no,
                "refund_amount": refund_amount,
                "note": "已支付取消只原路退款，不调用 08 release",
            })),
            now,
        )
        .await?;
        tx.commit().await.map_err(Self::db_error)?;
        let refund = self
            .process_refund(
                refund_id,
                &reason,
                "admin",
                Some(actor.operator_id),
                &actor.operator_name,
            )
            .await?;
        self.record_admin_action(
            actor,
            "order.cancel",
            "order",
            order.id,
            Some(order.order_no.clone()),
            Some(json!({ "status": ORDER_STATUS_PAID, "pay_amount": order.pay_amount })),
            Some(json!({
                "status": ORDER_STATUS_CANCELLED,
                "release": false,
                "refund_no": refund.refund_no,
                "refund_status": refund.status,
                "refund_amount": refund.amount,
            })),
        )
        .await;
        self.build_order_detail(order.id, true).await
    }
}
