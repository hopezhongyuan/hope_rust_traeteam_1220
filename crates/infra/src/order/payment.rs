//! 03 订单支付链路：JSAPI 预支付、支付回调判定与幂等、支付成功副作用（08 扣减 / 10 paid / 04 快照）、
//! 退款执行与完成后的 10 refund / 04 回冲通知、异常退款记录。

use serde_json::json;
use sqlx::FromRow;

use shop_domain::order::*;
use shop_domain::product::AppError;
use shop_domain::settings::sanitize_log_value;

use super::model::*;
use super::service::OrderService;

#[derive(Debug, Clone, FromRow)]
struct RefundItemRow {
    order_item_id: i64,
    sku_id: i64,
    qty: i32,
    refund_amount: i32,
}

#[derive(Debug, Clone, FromRow)]
struct CancelledPaidAnomalyRow {
    order_no: Option<String>,
    refund_no: Option<String>,
}

fn cancelled_order_paid_response(
    order_no: &str,
    transaction_id: &str,
    order_status: &str,
) -> PaymentNotifyResponse {
    PaymentNotifyResponse {
        result: "anomaly_refund".to_string(),
        order_no: Some(order_no.to_string()),
        transaction_id: Some(transaction_id.to_string()),
        order_status: Some(order_status.to_string()),
        anomaly: Some("cancelled_order_paid".to_string()),
    }
}

pub(crate) struct PaidEffectsOutcome {
    pub anomaly: Option<String>,
}

impl OrderService {
    pub(crate) async fn load_payment_by_txn(
        conn: &mut sqlx::PgConnection,
        transaction_id: &str,
    ) -> Result<Option<PaymentRow>, AppError> {
        sqlx::query_as::<_, PaymentRow>(
            "SELECT id, order_id, transaction_id, pay_amount, status, idempotency_key, paid_at, created_at \
             FROM payment WHERE transaction_id = $1",
        )
        .bind(transaction_id)
        .fetch_optional(conn)
        .await
        .map_err(Self::db_error)
    }

    async fn load_cancelled_paid_anomaly(
        conn: &mut sqlx::PgConnection,
        transaction_id: &str,
    ) -> Result<Option<CancelledPaidAnomalyRow>, AppError> {
        sqlx::query_as::<_, CancelledPaidAnomalyRow>(
            "SELECT order_no, refund_no FROM order_anomaly \
             WHERE type = 'cancelled_order_paid' AND transaction_id = $1",
        )
        .bind(transaction_id)
        .fetch_optional(conn)
        .await
        .map_err(Self::db_error)
    }

    async fn load_refund_by_id(
        conn: &mut sqlx::PgConnection,
        id: i64,
    ) -> Result<Option<RefundRow>, AppError> {
        sqlx::query_as::<_, RefundRow>(
            "SELECT id, refund_no, order_id, after_sale_id, amount, status, idempotency_key, \
                    refunded_at, fail_reason, created_at \
             FROM refund WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(conn)
        .await
        .map_err(Self::db_error)
    }

    pub(crate) async fn load_after_sale_row(
        conn: &mut sqlx::PgConnection,
        id: i64,
    ) -> Result<Option<AfterSaleRow>, AppError> {
        let sql = format!("SELECT {AFTER_SALE_COLUMNS} FROM after_sale WHERE id = $1");
        sqlx::query_as::<_, AfterSaleRow>(&sql)
            .bind(id)
            .fetch_optional(conn)
            .await
            .map_err(Self::db_error)
    }

    // ---------------- JSAPI 预支付 ----------------

    pub async fn mp_prepay(
        &self,
        user_id: i64,
        reference: &str,
    ) -> Result<PrepayResponse, AppError> {
        let order = self.resolve_order_ref(reference).await?;
        if order.user_id != user_id {
            return Err(AppError::forbidden());
        }
        if order.status != ORDER_STATUS_PENDING_PAY {
            return Err(AppError::conflict(
                "ORDER_NOT_PAYABLE",
                "仅待支付订单可发起支付",
            ));
        }
        let now = self.now();
        if now > pay_expires_at(order.created_at) {
            return Err(AppError::conflict(
                "ORDER_EXPIRED",
                "订单已超过 30 分钟未支付，请重新下单",
            ));
        }
        let openid: Option<String> = sqlx::query_scalar(
            "SELECT openid FROM user_identity \
             WHERE user_id = $1 AND provider = 'wechat' AND unbound_at IS NULL \
             ORDER BY bound_at DESC LIMIT 1",
        )
        .bind(order.user_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let Some(openid) = openid else {
            return Err(AppError::bad_request(
                "OPENID_NOT_FOUND",
                "用户未绑定微信 openid，无法发起支付",
            ));
        };
        let description: String = sqlx::query_scalar(
            "SELECT product_name FROM order_item WHERE order_id = $1 ORDER BY id ASC LIMIT 1",
        )
        .bind(order.id)
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)?
        .unwrap_or_else(|| "HOPE 商城订单".to_string());
        if !self.payment.is_configured() {
            return Err(AppError::service_unavailable(
                "WECHAT_PAY_NOT_CONFIGURED",
                "微信支付适配未配置",
            ));
        }
        let params = self
            .payment
            .prepay_jsapi(PrepayCommand {
                order_no: order.order_no.clone(),
                amount_cents: order.pay_amount,
                description,
                openid,
                now,
            })
            .await?;
        Ok(PrepayResponse {
            order_no: order.order_no,
            pay_amount: order.pay_amount,
            app_id: params.app_id,
            time_stamp: params.time_stamp,
            nonce_str: params.nonce_str,
            package: params.package,
            sign_type: params.sign_type,
            pay_sign: params.pay_sign,
            prepay_id: params.prepay_id,
            expires_at: params.expires_at,
            adapter: self.payment.adapter_name().to_string(),
        })
    }

    // ---------------- 支付回调 ----------------

    pub async fn handle_payment_notify(
        &self,
        headers: PaymentNotifyHeaders,
        raw_body: &str,
    ) -> Result<PaymentNotifyResponse, AppError> {
        let event = self.payment.verify_notify(&headers, raw_body).await?;
        if event.trade_state != "SUCCESS" {
            let detail = json!({
                "trade_state": event.trade_state,
                "transaction_id": event.transaction_id,
                "order_no": event.out_trade_no,
            });
            self.record_anomaly_on_pool(
                "non_success_trade_state",
                Some(&event.out_trade_no),
                Some(&event.transaction_id),
                None,
                detail,
                "open",
            )
            .await;
            return Ok(PaymentNotifyResponse {
                result: "ignored".to_string(),
                order_no: Some(event.out_trade_no),
                transaction_id: Some(event.transaction_id),
                order_status: None,
                anomaly: Some("non_success_trade_state".to_string()),
            });
        }
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let order_opt = Self::fetch_order_by_no_for_update(&mut tx, &event.out_trade_no).await?;
        let Some(order) = order_opt else {
            Self::insert_anomaly(
                &mut tx,
                "order_not_found",
                Some(&event.out_trade_no),
                Some(&event.transaction_id),
                None,
                json!({
                    "out_trade_no": event.out_trade_no,
                    "transaction_id": event.transaction_id,
                    "amount_cents": event.amount_cents,
                }),
                "open",
            )
            .await?;
            tx.commit().await.map_err(Self::db_error)?;
            let detail = json!({
                "out_trade_no": event.out_trade_no,
                "transaction_id": event.transaction_id,
                "amount_cents": event.amount_cents,
            });
            let _ = self
                .alert
                .operation_anomaly("order_not_found", Some(&event.out_trade_no), &detail)
                .await;
            return Err(AppError::not_found(
                "ORDER_NOT_FOUND",
                "支付回调对应订单不存在",
            ));
        };

        // 回调幂等：同一微信交易号只记一次；重复推送按原幂等键重放副作用，不产生二次记账。
        if let Some(existing) = Self::load_payment_by_txn(&mut tx, &event.transaction_id).await? {
            if existing.order_id != order.id || existing.pay_amount != event.amount_cents {
                Self::insert_anomaly(
                    &mut tx,
                    "duplicate_txn_conflict",
                    Some(&order.order_no),
                    Some(&event.transaction_id),
                    None,
                    json!({
                        "existing_order_id": existing.order_id,
                        "order_id": order.id,
                        "existing_amount": existing.pay_amount,
                        "callback_amount": event.amount_cents,
                    }),
                    "open",
                )
                .await?;
                tx.commit().await.map_err(Self::db_error)?;
                return Err(AppError::conflict(
                    "PAYMENT_TRANSACTION_CONFLICT",
                    "支付交易号已用于其他订单或金额不一致",
                ));
            }
            tx.commit().await.map_err(Self::db_error)?;
            // 已支付后又取消的订单：重复回调仅幂等返回，不再驱动 08 扣减 / 10 paid / 04 快照副作用。
            if order.status != ORDER_STATUS_CANCELLED {
                self.drive_paid_side_effects(&order).await;
            }
            return Ok(PaymentNotifyResponse {
                result: "idempotent_success".to_string(),
                order_no: Some(order.order_no),
                transaction_id: Some(event.transaction_id),
                order_status: Some(order.status),
                anomaly: None,
            });
        }

        // 已取消订单异常退款的幂等记录：同一 transaction_id 只落一条 cancelled_order_paid 异常并只生成一笔退款。
        // 重放（含并发）直接返回首次异常退款结果，不再新建退款/异常记录。
        if let Some(existing) =
            Self::load_cancelled_paid_anomaly(&mut tx, &event.transaction_id).await?
        {
            if existing.order_no.as_deref() == Some(order.order_no.as_str())
                && event.amount_cents == order.pay_amount
            {
                tx.commit().await.map_err(Self::db_error)?;
                return Ok(cancelled_order_paid_response(
                    &order.order_no,
                    &event.transaction_id,
                    &order.status,
                ));
            }
            Self::insert_anomaly(
                &mut tx,
                "duplicate_txn_conflict",
                Some(&order.order_no),
                Some(&event.transaction_id),
                existing.refund_no.as_deref(),
                json!({
                    "existing_order_no": existing.order_no,
                    "order_no": order.order_no,
                    "existing_anomaly": "cancelled_order_paid",
                    "callback_amount": event.amount_cents,
                }),
                "open",
            )
            .await?;
            tx.commit().await.map_err(Self::db_error)?;
            return Err(AppError::conflict(
                "PAYMENT_TRANSACTION_CONFLICT",
                "支付交易号已用于其他订单或金额不一致",
            ));
        }

        if event.amount_cents != order.pay_amount {
            Self::insert_anomaly(
                &mut tx,
                "amount_mismatch",
                Some(&order.order_no),
                Some(&event.transaction_id),
                None,
                json!({
                    "expected": order.pay_amount,
                    "actual": event.amount_cents,
                    "transaction_id": event.transaction_id,
                }),
                "open",
            )
            .await?;
            tx.commit().await.map_err(Self::db_error)?;
            let detail = json!({
                "expected": order.pay_amount,
                "actual": event.amount_cents,
                "transaction_id": event.transaction_id,
            });
            let _ = self
                .alert
                .operation_anomaly("amount_mismatch", Some(&order.order_no), &detail)
                .await;
            return Err(AppError::bad_request(
                "PAYMENT_AMOUNT_MISMATCH",
                "支付回调金额与订单实付不一致",
            ));
        }

        match order.status.as_str() {
            ORDER_STATUS_PENDING_PAY => {
                let updated: Option<OrderRow> = sqlx::query_as::<_, OrderRow>(&format!(
                    "UPDATE orders SET status = 'paid', paid_at = $2, updated_at = $2 \
                     WHERE id = $1 AND status = 'pending_pay' RETURNING {ORDER_COLUMNS}"
                ))
                .bind(order.id)
                .bind(now)
                .fetch_optional(&mut *tx)
                .await
                .map_err(Self::db_error)?;
                let Some(updated) = updated else {
                    tx.rollback().await.map_err(Self::db_error)?;
                    return Err(AppError::conflict(
                        "ORDER_STATUS_CHANGED",
                        "订单状态已变化，请重试",
                    ));
                };
                let idempotency_key = format!("pay:{}", event.transaction_id);
                let payment_insert = sqlx::query_as::<_, PaymentRow>(
                    "INSERT INTO payment \
                     (order_id, transaction_id, pay_amount, status, idempotency_key, paid_at, created_at) \
                     VALUES ($1, $2, $3, 'success', $4, $5, $5) \
                     RETURNING id, order_id, transaction_id, pay_amount, status, idempotency_key, paid_at, created_at",
                )
                .bind(order.id)
                .bind(&event.transaction_id)
                .bind(event.amount_cents)
                .bind(&idempotency_key)
                .bind(now)
                .fetch_one(&mut *tx)
                .await;
                match payment_insert {
                    Ok(_) => {}
                    Err(err)
                        if Self::is_unique_violation(&err, "uk_payment_txn")
                            || Self::is_unique_violation(&err, "uk_payment_idem")
                            || Self::is_unique_violation(&err, "uk_payment_order_success") =>
                    {
                        tx.rollback().await.map_err(Self::db_error)?;
                        if let Some(existing) = {
                            let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
                            Self::load_payment_by_txn(&mut conn, &event.transaction_id).await?
                        } {
                            if existing.order_id == order.id
                                && existing.pay_amount == event.amount_cents
                            {
                                self.drive_paid_side_effects(&order).await;
                                return Ok(PaymentNotifyResponse {
                                    result: "idempotent_success".to_string(),
                                    order_no: Some(order.order_no),
                                    transaction_id: Some(event.transaction_id),
                                    order_status: Some(ORDER_STATUS_PAID.to_string()),
                                    anomaly: None,
                                });
                            }
                        }
                        return Err(AppError::conflict(
                            "PAYMENT_TRANSACTION_CONFLICT",
                            "支付交易号或订单支付记录冲突",
                        ));
                    }
                    Err(err) => return Err(Self::db_error(err)),
                }
                Self::insert_order_log(
                    &mut tx,
                    order.id,
                    "payment_success",
                    Some(ORDER_STATUS_PENDING_PAY),
                    Some(ORDER_STATUS_PAID),
                    "system",
                    None,
                    "system",
                    Some(json!({
                        "transaction_id": event.transaction_id,
                        "pay_amount": event.amount_cents,
                        "idempotency_key": idempotency_key,
                    })),
                    now,
                )
                .await?;
                tx.commit().await.map_err(Self::db_error)?;
                let effects = self.drive_paid_side_effects(&updated).await;
                Ok(PaymentNotifyResponse {
                    result: "success".to_string(),
                    order_no: Some(updated.order_no),
                    transaction_id: Some(event.transaction_id),
                    order_status: Some(updated.status),
                    anomaly: effects.anomaly,
                })
            }
            ORDER_STATUS_CANCELLED => {
                let refund_no = Self::next_doc_no(&mut tx, "RF", 6, now).await?;
                let idempotency_key = format!("refund:{refund_no}");
                let anomaly_insert = sqlx::query_scalar::<_, i64>(
                    "INSERT INTO order_anomaly \
                     (type, order_no, transaction_id, refund_no, detail, status, created_at) \
                     VALUES ('cancelled_order_paid', $1, $2, $3, $4, 'manual_refund', now()) \
                     RETURNING id",
                )
                .bind(&order.order_no)
                .bind(&event.transaction_id)
                .bind(&refund_no)
                .bind(sanitize_log_value(&json!({
                    "transaction_id": event.transaction_id,
                    "amount": order.pay_amount,
                    "action": "auto_refund",
                })))
                .fetch_one(&mut *tx)
                .await;
                match anomaly_insert {
                    Ok(_) => {}
                    Err(err)
                        if Self::is_unique_violation(
                            &err,
                            "uk_order_anomaly_cancelled_paid_txn",
                        ) =>
                    {
                        tx.rollback().await.map_err(Self::db_error)?;
                        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
                        if let Some(existing) =
                            Self::load_cancelled_paid_anomaly(&mut conn, &event.transaction_id)
                                .await?
                        {
                            if existing.order_no.as_deref() == Some(order.order_no.as_str())
                                && event.amount_cents == order.pay_amount
                            {
                                return Ok(cancelled_order_paid_response(
                                    &order.order_no,
                                    &event.transaction_id,
                                    &order.status,
                                ));
                            }
                        }
                        drop(conn);
                        self.record_anomaly_on_pool(
                            "duplicate_txn_conflict",
                            Some(&order.order_no),
                            Some(&event.transaction_id),
                            None,
                            json!({
                                "order_no": order.order_no,
                                "existing_anomaly": "cancelled_order_paid",
                                "callback_amount": event.amount_cents,
                            }),
                            "open",
                        )
                        .await;
                        return Err(AppError::conflict(
                            "PAYMENT_TRANSACTION_CONFLICT",
                            "支付交易号已用于其他订单或金额不一致",
                        ));
                    }
                    Err(err) => return Err(Self::db_error(err)),
                }
                let refund: RefundRow = sqlx::query_as::<_, RefundRow>(
                    "INSERT INTO refund \
                     (refund_no, order_id, after_sale_id, amount, status, idempotency_key, created_at) \
                     VALUES ($1, $2, NULL, $3, 'pending', $4, $5) \
                     RETURNING id, refund_no, order_id, after_sale_id, amount, status, idempotency_key, \
                               refunded_at, fail_reason, created_at",
                )
                .bind(&refund_no)
                .bind(order.id)
                .bind(order.pay_amount)
                .bind(&idempotency_key)
                .bind(now)
                .fetch_one(&mut *tx)
                .await
                .map_err(Self::db_error)?;
                Self::insert_order_log(
                    &mut tx,
                    order.id,
                    "payment_anomaly_refund",
                    Some(ORDER_STATUS_CANCELLED),
                    Some(ORDER_STATUS_CANCELLED),
                    "system",
                    None,
                    "system",
                    Some(json!({
                        "transaction_id": event.transaction_id,
                        "refund_no": refund_no,
                        "amount": order.pay_amount,
                        "reason": "订单已取消后收到支付成功回调",
                    })),
                    now,
                )
                .await?;
                tx.commit().await.map_err(Self::db_error)?;
                let detail = json!({
                    "transaction_id": event.transaction_id,
                    "refund_no": refund_no,
                    "amount": order.pay_amount,
                });
                let _ = self
                    .alert
                    .operation_anomaly("cancelled_order_paid", Some(&order.order_no), &detail)
                    .await;
                let _ = self
                    .process_refund(
                        refund.id,
                        "订单已取消，支付回调异常退款",
                        "system",
                        None,
                        "system",
                    )
                    .await;
                Ok(cancelled_order_paid_response(
                    &order.order_no,
                    &event.transaction_id,
                    &order.status,
                ))
            }
            other => {
                Self::insert_anomaly(
                    &mut tx,
                    "non_pending_order_paid",
                    Some(&order.order_no),
                    Some(&event.transaction_id),
                    None,
                    json!({
                        "order_status": other,
                        "transaction_id": event.transaction_id,
                        "amount": event.amount_cents,
                    }),
                    "open",
                )
                .await?;
                tx.commit().await.map_err(Self::db_error)?;
                Ok(PaymentNotifyResponse {
                    result: "ignored".to_string(),
                    order_no: Some(order.order_no),
                    transaction_id: Some(event.transaction_id),
                    order_status: Some(order.status),
                    anomaly: Some("non_pending_order_paid".to_string()),
                })
            }
        }
    }

    // ---------------- 支付成功副作用 ----------------

    pub(crate) async fn drive_paid_side_effects(&self, order: &OrderRow) -> PaidEffectsOutcome {
        let mut all_ok = true;
        let now = self.now();
        let items = {
            let mut conn = match self.pool.acquire().await {
                Ok(conn) => conn,
                Err(err) => {
                    tracing::error!(error = %err, "acquire conn for side effects failed");
                    return PaidEffectsOutcome {
                        anomaly: Some("side_effect_failed".to_string()),
                    };
                }
            };
            Self::load_order_items(&mut conn, order.id)
                .await
                .unwrap_or_default()
        };

        // 1) 08 扣减（幂等键 deduct:{order_no}:{sku_id}）
        for item in &items {
            let mut ok = false;
            let mut last_err: Option<AppError> = None;
            for _ in 0..RETRY_ATTEMPTS {
                match self
                    .inventory
                    .deduct(&order.order_no, item.sku_id, item.qty)
                    .await
                {
                    Ok(()) => {
                        ok = true;
                        break;
                    }
                    Err(err) => last_err = Some(err),
                }
            }
            if !ok {
                all_ok = false;
                let detail = json!({
                    "order_no": order.order_no,
                    "sku_id": item.sku_id,
                    "qty": item.qty,
                    "error": last_err.as_ref().map(|err| err.message.clone()),
                });
                self.record_anomaly_on_pool(
                    "inventory_deduct_failed",
                    Some(&order.order_no),
                    None,
                    None,
                    detail,
                    "open",
                )
                .await;
            }
        }

        // 2) 10 paid（幂等键 paid:{order_no}），返回 points_awarded 写入 orders.point_awarded
        let paid_req = MarketingPaidRequest {
            idempotency_key: format!("paid:{}", order.order_no),
            order_no: order.order_no.clone(),
            user_id: order.user_id,
            pay_amount: order.pay_amount,
            distributor_id: order.distributor_id,
        };
        let mut paid_result: Option<MarketingPaidResult> = None;
        let mut last_paid_err: Option<AppError> = None;
        for _ in 0..RETRY_ATTEMPTS {
            match self.marketing.paid(paid_req.clone()).await {
                Ok(result) => {
                    paid_result = Some(result);
                    break;
                }
                Err(err) => last_paid_err = Some(err),
            }
        }
        match paid_result {
            Some(result) => {
                let points = result.points_awarded.max(0);
                if let Err(err) = sqlx::query(
                    "UPDATE orders SET point_awarded = $2, updated_at = $3 WHERE id = $1",
                )
                .bind(order.id)
                .bind(points)
                .bind(now)
                .execute(&self.pool)
                .await
                {
                    return PaidEffectsOutcome {
                        anomaly: Some(Self::db_error(err).code),
                    };
                }
            }
            None => {
                all_ok = false;
                let detail = json!({
                    "order_no": order.order_no,
                    "pay_amount": order.pay_amount,
                    "error": last_paid_err.as_ref().map(|err| err.message.clone()),
                });
                self.record_anomaly_on_pool(
                    "marketing_paid_failed",
                    Some(&order.order_no),
                    None,
                    None,
                    detail,
                    "open",
                )
                .await;
            }
        }

        // 3) 04 佣金快照（03 不自行计算，只保存 04 回写的两级快照）
        let snapshot_req = CommissionSnapshotRequest {
            idempotency_key: format!("snapshot:{}", order.order_no),
            order_no: order.order_no.clone(),
            user_id: order.user_id,
            pay_amount: order.pay_amount,
            distributor_id: order.distributor_id,
            product_id: None,
        };
        let mut snapshot: Option<CommissionSnapshot> = None;
        let mut last_snapshot_err: Option<AppError> = None;
        for _ in 0..RETRY_ATTEMPTS {
            match self.commission.snapshot(snapshot_req.clone()).await {
                Ok(result) => {
                    snapshot = Some(result);
                    break;
                }
                Err(err) => last_snapshot_err = Some(err),
            }
        }
        match snapshot {
            Some(snapshot) => {
                if let Err(err) = sqlx::query(
                    "UPDATE orders SET l1_bps = $2, l1_amount = $3, l2_bps = $4, l2_amount = $5, \
                            updated_at = $6 WHERE id = $1",
                )
                .bind(order.id)
                .bind(snapshot.l1_bps.clamp(0, 10_000))
                .bind(snapshot.l1_amount.max(0))
                .bind(snapshot.l2_bps.clamp(0, 10_000))
                .bind(snapshot.l2_amount.max(0))
                .bind(now)
                .execute(&self.pool)
                .await
                {
                    return PaidEffectsOutcome {
                        anomaly: Some(Self::db_error(err).code),
                    };
                }
            }
            None => {
                all_ok = false;
                let detail = json!({
                    "order_no": order.order_no,
                    "pay_amount": order.pay_amount,
                    "error": last_snapshot_err.as_ref().map(|err| err.message.clone()),
                });
                self.record_anomaly_on_pool(
                    "commission_snapshot_failed",
                    Some(&order.order_no),
                    None,
                    None,
                    detail,
                    "open",
                )
                .await;
            }
        }

        if !all_ok {
            if let Ok(mut conn) = self.pool.acquire().await {
                let _ = Self::insert_order_log(
                    &mut conn,
                    order.id,
                    "side_effect_failed",
                    Some(ORDER_STATUS_PAID),
                    Some(ORDER_STATUS_PAID),
                    "system",
                    None,
                    "system",
                    Some(json!({"order_no": order.order_no})),
                    now,
                )
                .await;
            }
        }
        PaidEffectsOutcome {
            anomaly: (!all_ok).then(|| "side_effect_failed".to_string()),
        }
    }

    // ---------------- 退款执行（原路退款 + 完成落库 + 10 refund + 04 回冲） ----------------

    pub(crate) async fn process_refund(
        &self,
        refund_id: i64,
        reason: &str,
        operator_type: &str,
        operator_id: Option<i64>,
        operator_name: &str,
    ) -> Result<RefundRow, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let refund = Self::load_refund_by_id(&mut conn, refund_id)
            .await?
            .ok_or_else(|| AppError::not_found("REFUND_NOT_FOUND", "退款记录不存在"))?;
        if refund.status == REFUND_STATUS_SUCCESS {
            return Ok(refund);
        }
        let order = Self::fetch_order_by_id(&mut conn, refund.order_id)
            .await?
            .ok_or_else(|| AppError::not_found("ORDER_NOT_FOUND", "订单不存在"))?;
        let after_sale = match refund.after_sale_id {
            Some(id) => Self::load_after_sale_row(&mut conn, id).await?,
            None => None,
        };
        drop(conn);

        let now = self.now();
        let gateway_result = self
            .payment
            .refund(RefundCommand {
                order_no: order.order_no.clone(),
                refund_no: refund.refund_no.clone(),
                amount_cents: refund.amount,
                total_cents: order.pay_amount,
                reason: reason.to_string(),
                now,
            })
            .await;

        let gateway_result = match gateway_result {
            Ok(result) => result,
            Err(err) => {
                let fail_reason: String = err.message.chars().take(200).collect();
                sqlx::query(
                    "UPDATE refund SET status = 'failed', fail_reason = $2 \
                     WHERE id = $1 AND status <> 'success'",
                )
                .bind(refund.id)
                .bind(&fail_reason)
                .execute(&self.pool)
                .await
                .map_err(Self::db_error)?;
                let detail = json!({
                    "order_no": order.order_no,
                    "refund_no": refund.refund_no,
                    "after_sale_id": refund.after_sale_id,
                    "amount": refund.amount,
                    "error": err.message,
                    "manual": true,
                });
                self.record_anomaly_on_pool(
                    "refund_failed",
                    Some(&order.order_no),
                    None,
                    Some(&refund.refund_no),
                    detail.clone(),
                    "open",
                )
                .await;
                if let Ok(mut log_conn) = self.pool.acquire().await {
                    let _ = Self::insert_order_log(
                        &mut log_conn,
                        order.id,
                        "refund_failed",
                        Some(&order.status),
                        Some(&order.status),
                        operator_type,
                        operator_id,
                        operator_name,
                        Some(json!({
                            "refund_no": refund.refund_no,
                            "amount": refund.amount,
                            "error": err.message,
                        })),
                        now,
                    )
                    .await;
                }
                let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
                return Self::load_refund_by_id(&mut conn, refund.id)
                    .await?
                    .ok_or_else(|| AppError::not_found("REFUND_NOT_FOUND", "退款记录不存在"));
            }
        };
        let _ = gateway_result;

        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let current = sqlx::query_as::<_, RefundRow>(
            "SELECT id, refund_no, order_id, after_sale_id, amount, status, idempotency_key, \
                    refunded_at, fail_reason, created_at \
             FROM refund WHERE id = $1 FOR UPDATE",
        )
        .bind(refund.id)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        if current.status == REFUND_STATUS_SUCCESS {
            tx.commit().await.map_err(Self::db_error)?;
            return Ok(current);
        }
        sqlx::query(
            "UPDATE refund SET status = 'success', refunded_at = $2, fail_reason = NULL WHERE id = $1",
        )
        .bind(refund.id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;

        let locked_order = Self::fetch_order_by_id_for_update(&mut tx, order.id)
            .await?
            .ok_or_else(|| AppError::not_found("ORDER_NOT_FOUND", "订单不存在"))?;

        let mut refunded_items: Vec<RefundItemRow> = Vec::new();
        if let Some(after_sale_id) = refund.after_sale_id {
            refunded_items = sqlx::query_as::<_, RefundItemRow>(
                "SELECT order_item_id, sku_id, qty, refund_amount \
                 FROM after_sale_item WHERE after_sale_id = $1 ORDER BY id ASC",
            )
            .bind(after_sale_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            for item in &refunded_items {
                let affected = sqlx::query(
                    "UPDATE order_item \
                     SET refunded_qty = refunded_qty + $2, refunded_amount = refunded_amount + $3 \
                     WHERE id = $1 AND refunded_qty + $2 <= qty AND refunded_amount + $3 <= paid_amount",
                )
                .bind(item.order_item_id)
                .bind(item.qty)
                .bind(item.refund_amount)
                .execute(&mut *tx)
                .await
                .map_err(Self::db_error)?
                .rows_affected();
                if affected == 0 {
                    tx.rollback().await.map_err(Self::db_error)?;
                    return Err(AppError::internal("售后退款累计超过明细行可退上限"));
                }
            }
            sqlx::query(
                "UPDATE after_sale SET status = 'completed', completed_at = $2, updated_at = $2 WHERE id = $1",
            )
            .bind(after_sale_id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        }

        let all_lines_refunded: bool = sqlx::query_scalar(
            "SELECT COALESCE(bool_and(refunded_qty = qty), true) FROM order_item WHERE order_id = $1",
        )
        .bind(locked_order.id)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let new_refunded_amount = locked_order.refunded_amount + refund.amount;
        let full_refund = new_refunded_amount >= locked_order.pay_amount && all_lines_refunded;
        let updated_order: OrderRow = sqlx::query_as::<_, OrderRow>(&format!(
            "UPDATE orders SET refunded_amount = refunded_amount + $2, updated_at = $3, \
                    status = CASE WHEN status = 'completed' AND $4 THEN 'refunded' ELSE status END, \
                    close_reason = CASE WHEN status = 'completed' AND $4 THEN 'refund' ELSE close_reason END \
             WHERE id = $1 RETURNING {ORDER_COLUMNS}"
        ))
        .bind(locked_order.id)
        .bind(refund.amount)
        .bind(now)
        .bind(full_refund)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;

        let item_details: Vec<serde_json::Value> = refunded_items
            .iter()
            .map(|item| {
                json!({
                    "order_item_id": item.order_item_id,
                    "sku_id": item.sku_id,
                    "qty": item.qty,
                    "refund_amount": item.refund_amount,
                })
            })
            .collect();
        let log_detail = json!({
            "refund_no": refund.refund_no,
            "after_sale_no": after_sale.as_ref().map(|row| row.after_sale_no.clone()),
            "after_sale_id": refund.after_sale_id,
            "amount": refund.amount,
            "order_refunded_amount": updated_order.refunded_amount,
            "full_refund": full_refund,
            "items": item_details,
        });
        Self::insert_order_log(
            &mut tx,
            locked_order.id,
            "refund_success",
            Some(&locked_order.status),
            Some(&updated_order.status),
            operator_type,
            operator_id,
            operator_name,
            Some(log_detail),
            now,
        )
        .await?;
        sqlx::query(
            "UPDATE order_anomaly SET status = 'resolved' \
             WHERE refund_no = $1 AND status = 'manual_refund'",
        )
        .bind(&refund.refund_no)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;

        // 支付成功过（有 paid_at）的订单退款完成后通知 10 refund 与 04 回冲；均按 refund:{refund_no} 幂等。
        if locked_order.paid_at.is_some() {
            let after_sale_no = after_sale.as_ref().map(|row| row.after_sale_no.clone());
            let marketing_req = MarketingRefundRequest {
                idempotency_key: format!("refund:{}", refund.refund_no),
                order_no: locked_order.order_no.clone(),
                refund_no: refund.refund_no.clone(),
                after_sale_no: after_sale_no.clone(),
                user_id: locked_order.user_id,
                amount: refund.amount,
                pay_amount: locked_order.pay_amount,
                coupon_instance_id: locked_order.coupon_instance_id,
            };
            let mut marketing_ok = false;
            let mut marketing_err: Option<AppError> = None;
            for _ in 0..RETRY_ATTEMPTS {
                match self.marketing.refund(marketing_req.clone()).await {
                    Ok(()) => {
                        marketing_ok = true;
                        break;
                    }
                    Err(err) => marketing_err = Some(err),
                }
            }
            if !marketing_ok {
                let detail = json!({
                    "order_no": locked_order.order_no,
                    "refund_no": refund.refund_no,
                    "amount": refund.amount,
                    "error": marketing_err.as_ref().map(|err| err.message.clone()),
                });
                self.record_anomaly_on_pool(
                    "marketing_refund_failed",
                    Some(&locked_order.order_no),
                    None,
                    Some(&refund.refund_no),
                    detail,
                    "open",
                )
                .await;
            }
            let commission_req = CommissionReversalRequest {
                idempotency_key: format!("refund:{}", refund.refund_no),
                order_no: locked_order.order_no.clone(),
                after_sale_no,
                refund_no: refund.refund_no.clone(),
                refund_amount: refund.amount,
                pay_amount: locked_order.pay_amount,
                refunded_at: now,
            };
            let mut commission_ok = false;
            let mut commission_err: Option<AppError> = None;
            for _ in 0..RETRY_ATTEMPTS {
                match self.commission.reversal(commission_req.clone()).await {
                    Ok(()) => {
                        commission_ok = true;
                        break;
                    }
                    Err(err) => commission_err = Some(err),
                }
            }
            if !commission_ok {
                let detail = json!({
                    "order_no": locked_order.order_no,
                    "refund_no": refund.refund_no,
                    "refund_amount": refund.amount,
                    "error": commission_err.as_ref().map(|err| err.message.clone()),
                });
                self.record_anomaly_on_pool(
                    "commission_reversal_failed",
                    Some(&locked_order.order_no),
                    None,
                    Some(&refund.refund_no),
                    detail,
                    "open",
                )
                .await;
            }
        }

        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        Self::load_refund_by_id(&mut conn, refund.id)
            .await?
            .ok_or_else(|| AppError::not_found("REFUND_NOT_FOUND", "退款记录不存在"))
    }
}
