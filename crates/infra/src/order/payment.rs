//! 03 订单支付链路：JSAPI 预支付、支付回调判定与幂等、支付成功副作用（08 扣减 / 10 paid / 04 快照）、
//! 退款执行与完成后的 10 refund / 04 回冲通知、异常退款记录。

use std::collections::HashMap;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::{Connection, FromRow, PgConnection};

use shop_domain::order::*;
use shop_domain::product::AppError;
use shop_domain::settings::sanitize_log_value;

use super::model::*;
use super::service::OrderService;

pub(crate) fn default_payment_query_timeout() -> Duration {
    let ms = std::env::var("WECHAT_PAY_QUERY_TIMEOUT_MS")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(10_000);
    Duration::from_millis(ms)
}

/// 进程内滑动窗口限流器（按用户与按订单双维度；基于单调时钟 Instant）。
/// 数据库事务锁与金额核对仍在 PostgreSQL 内完成，限流仅用于保护微信查单通道不被刷。
pub(crate) struct PaymentQueryRateLimiter {
    max_per_user: usize,
    max_per_order: usize,
    window: Duration,
    user_hits: HashMap<i64, Vec<Instant>>,
    order_hits: HashMap<i64, Vec<Instant>>,
}

impl PaymentQueryRateLimiter {
    fn env_usize(name: &str, default: usize) -> usize {
        std::env::var(name)
            .ok()
            .and_then(|value| value.trim().parse::<usize>().ok())
            .filter(|value| *value > 0)
            .unwrap_or(default)
    }

    pub(crate) fn from_env() -> Self {
        Self::new(
            Self::env_usize("PAYMENT_QUERY_RATE_LIMIT_MAX_PER_USER", 20),
            Self::env_usize("PAYMENT_QUERY_RATE_LIMIT_MAX_PER_ORDER", 10),
            Duration::from_secs(Self::env_usize("PAYMENT_QUERY_RATE_LIMIT_WINDOW_SECS", 60) as u64),
        )
    }

    pub(crate) fn new(max_per_user: usize, max_per_order: usize, window: Duration) -> Self {
        Self {
            max_per_user: max_per_user.max(1),
            max_per_order: max_per_order.max(1),
            window: if window.is_zero() {
                Duration::from_secs(60)
            } else {
                window
            },
            user_hits: HashMap::new(),
            order_hits: HashMap::new(),
        }
    }

    pub(crate) fn check(&mut self, user_id: i64, order_id: i64) -> bool {
        let now = Instant::now();
        if let Some(hits) = self.user_hits.get_mut(&user_id) {
            hits.retain(|at| now.duration_since(*at) < self.window);
        }
        if let Some(hits) = self.order_hits.get_mut(&order_id) {
            hits.retain(|at| now.duration_since(*at) < self.window);
        }
        if self.user_hits.len() > 4096 {
            self.user_hits.retain(|_, hits| !hits.is_empty());
        }
        if self.order_hits.len() > 4096 {
            self.order_hits.retain(|_, hits| !hits.is_empty());
        }

        let user_count = self.user_hits.get(&user_id).map(|h| h.len()).unwrap_or(0);
        let order_count = self.order_hits.get(&order_id).map(|h| h.len()).unwrap_or(0);
        if user_count >= self.max_per_user || order_count >= self.max_per_order {
            return false;
        }
        self.user_hits.entry(user_id).or_default().push(now);
        self.order_hits.entry(order_id).or_default().push(now);
        true
    }
}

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

#[derive(Debug, Clone, FromRow)]
struct SideEffectTaskRow {
    id: i64,
    order_id: i64,
    order_no: String,
    task_type: String,
    attempts: i32,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct SideEffectCompensationResult {
    pub processed: usize,
    pub succeeded: usize,
    pub failed: usize,
}

enum SideEffectOrderUpdate {
    MarketingPaid {
        points: i32,
    },
    CommissionSnapshot {
        l1_bps: i32,
        l1_amount: i32,
        l2_bps: i32,
        l2_amount: i32,
    },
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
        // 不在预检吞掉支付网关错误：由 prepay_jsapi 内部解析运行时配置并传播
        // PLATFORM_SECRET_DECRYPT_FAILED / WECHAT_PAY_NOT_CONFIGURED（解密失败不回落 env、不外发）。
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
        self.apply_payment_event(event).await
    }

    /// 支付成功事件的统一幂等改单入口：微信回调验签后、主动查单验签后、运维补单均走同一事务逻辑。
    pub(crate) async fn apply_payment_event(
        &self,
        event: PaymentNotifyEvent,
    ) -> Result<PaymentNotifyResponse, AppError> {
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
                // 08 扣减与「订单置已支付 + 支付流水」同一事务：扣减失败整体回滚，订单保持待支付，
                // 微信重复回调按幂等重试，彻底消除已支付未扣减的长期分裂。
                let items = Self::load_order_items(&mut tx, order.id).await?;
                let mut inventory_logs = Vec::new();
                for item in &items {
                    match self
                        .inventory_service
                        .deduct_stock_on(
                            &mut tx,
                            None,
                            Self::inventory_request(&order.order_no, item.sku_id, item.qty),
                        )
                        .await
                    {
                        Ok(outcome) => {
                            if let Some(log) = outcome.log {
                                inventory_logs.push(log);
                            }
                        }
                        Err(err) => {
                            tx.rollback().await.ok();
                            tracing::error!(
                                error = %err,
                                order_no = %order.order_no,
                                sku_id = item.sku_id,
                                "payment deduct stock failed, payment rolled back for idempotent retry"
                            );
                            self.record_anomaly_on_pool(
                                "inventory_deduct_failed",
                                Some(&order.order_no),
                                Some(&event.transaction_id),
                                None,
                                json!({
                                    "order_no": order.order_no,
                                    "sku_id": item.sku_id,
                                    "qty": item.qty,
                                    "error": err.message,
                                    "note": "payment callback rolled back; await idempotent retry",
                                }),
                                "open",
                            )
                            .await;
                            return Err(err);
                        }
                    }
                }
                // 10 营销入账 / 04 佣金快照的可重试补偿任务与支付事务一同落库，提交后立即尝试；
                // 进程崩溃或下游失败时由定时任务按退避重试，保证最终一致且可观测。
                Self::ensure_side_effect_tasks_on(&mut tx, order.id, &order.order_no, now).await?;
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
                self.record_inventory_logs(inventory_logs).await;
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

    // ---------------- 主动查单与运维补单 ----------------

    pub(crate) fn check_payment_query_rate_limit(
        &self,
        user_id: i64,
        order_id: i64,
    ) -> Result<(), AppError> {
        let allowed = self
            .payment_query_limiter
            .lock()
            .unwrap()
            .check(user_id, order_id);
        if allowed {
            Ok(())
        } else {
            tracing::warn!(user_id, order_id, "active payment query rate limited");
            Err(AppError::too_many_requests(
                "PAYMENT_QUERY_RATE_LIMITED",
                "查询支付状态过于频繁，请稍后重试",
            ))
        }
    }

    /// 小程序用户主动查单：仅本人订单（非本人 403），先限流再请求微信查单。
    pub async fn mp_query_payment(
        &self,
        user_id: i64,
        reference: &str,
    ) -> Result<PaymentQueryResponse, AppError> {
        let order = self.resolve_order_ref(reference).await?;
        if order.user_id != user_id {
            return Err(AppError::forbidden());
        }
        self.check_payment_query_rate_limit(user_id, order.id)?;
        self.reconcile_order_payment(&order).await
    }

    /// 运维补单：按商户订单号精确定位订单并做只读查单 + 幂等改单（不手工改金额，不受用户级限流阻断）。
    pub async fn reconcile_payment_by_order_no(
        &self,
        order_no: &str,
    ) -> Result<PaymentQueryResponse, AppError> {
        let order = {
            let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
            Self::fetch_order_by_no(&mut conn, order_no)
                .await?
                .ok_or_else(|| AppError::not_found("ORDER_NOT_FOUND", "订单不存在"))?
        };
        self.reconcile_order_payment(&order).await
    }

    async fn reconcile_order_payment(
        &self,
        order: &OrderRow,
    ) -> Result<PaymentQueryResponse, AppError> {
        let queried = tokio::time::timeout(
            self.payment_query_timeout,
            self.payment.query_transaction(&order.order_no),
        )
        .await;
        let outcome = match queried {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(err)) => {
                if err.code != "PAYMENT_QUERY_TIMEOUT" {
                    tracing::warn!(
                        order_no = %order.order_no,
                        code = %err.code,
                        "active payment query returned error without state change"
                    );
                }
                return Err(err);
            }
            Err(_elapsed) => {
                tracing::warn!(
                    order_no = %order.order_no,
                    timeout_ms = self.payment_query_timeout.as_millis() as u64,
                    "active payment query timed out without state change"
                );
                return Err(AppError::service_unavailable(
                    "PAYMENT_QUERY_TIMEOUT",
                    "查询微信支付结果超时，请稍后重试",
                ));
            }
        };

        match outcome {
            PaymentQueryOutcome::OrderNotFound => Ok(Self::query_response(
                order,
                "WECHAT_PAY_NOT_PAID",
                "not_paid",
                "微信侧不存在该支付订单（尚未支付），未改单",
                false,
                None,
                Some("ORDERNOTEXIST".to_string()),
            )),
            PaymentQueryOutcome::Transaction(event) => {
                if event.out_trade_no != order.order_no {
                    return Err(AppError::bad_request(
                        "PAYMENT_QUERY_MISMATCH",
                        "查单结果商户订单号与订单不一致",
                    ));
                }
                if event.trade_state != "SUCCESS" {
                    let (code, result, message) = match event.trade_state.as_str() {
                        "NOTPAY" | "USERPAYING" => (
                            "WECHAT_PAY_NOT_PAID",
                            "not_paid",
                            "微信支付侧尚未支付成功，未改单",
                        ),
                        _ => (
                            "WECHAT_TRADE_NOT_SUCCESS",
                            "not_success",
                            "微信侧交易状态非成功（如已关闭），未改单",
                        ),
                    };
                    return Ok(Self::query_response(
                        order,
                        code,
                        result,
                        message,
                        false,
                        None,
                        Some(event.trade_state),
                    ));
                }

                // 验签通过且状态 SUCCESS：与回调完全相同的幂等改单逻辑（内部核对金额与订单号）。
                let notify = self.apply_payment_event(event).await?;
                let fresh_status = {
                    let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
                    Self::fetch_order_by_id(&mut conn, order.id)
                        .await?
                        .map(|row| row.status)
                        .unwrap_or_else(|| order.status.clone())
                };
                let paid = matches!(notify.result.as_str(), "success" | "idempotent_success");
                let message = match notify.result.as_str() {
                    "success" => "查单确认支付成功，已按幂等逻辑完成改单",
                    "idempotent_success" => "订单已完成支付记账（幂等命中，未重复改单）",
                    "anomaly_refund" => "订单已取消后收到成功款，已进入异常退款流程",
                    _ => "查单结果已按业务规则处理，未误改状态",
                };
                Ok(PaymentQueryResponse {
                    code: "PAYMENT_QUERY_SUCCESS".to_string(),
                    result: notify.result,
                    message: message.to_string(),
                    paid,
                    order_id: order.id,
                    order_no: order.order_no.clone(),
                    order_status: fresh_status,
                    pay_amount: order.pay_amount,
                    transaction_id: notify.transaction_id,
                    trade_state: Some("SUCCESS".to_string()),
                })
            }
        }
    }

    fn query_response(
        order: &OrderRow,
        code: &str,
        result: &str,
        message: &str,
        paid: bool,
        transaction_id: Option<String>,
        trade_state: Option<String>,
    ) -> PaymentQueryResponse {
        PaymentQueryResponse {
            code: code.to_string(),
            result: result.to_string(),
            message: message.to_string(),
            paid,
            order_id: order.id,
            order_no: order.order_no.clone(),
            order_status: order.status.clone(),
            pay_amount: order.pay_amount,
            transaction_id,
            trade_state,
        }
    }

    // ---------------- 支付成功副作用 ----------------

    async fn ensure_side_effect_tasks_on(
        conn: &mut PgConnection,
        order_id: i64,
        order_no: &str,
        now: DateTime<Utc>,
    ) -> Result<(), AppError> {
        for task_type in ["marketing_paid", "commission_snapshot"] {
            sqlx::query(
                "INSERT INTO order_side_effect_task \
                 (order_id, order_no, task_type, created_at, updated_at) \
                 VALUES ($1, $2, $3, $4, $4) \
                 ON CONFLICT (order_no, task_type) DO NOTHING",
            )
            .bind(order_id)
            .bind(order_no)
            .bind(task_type)
            .bind(now)
            .execute(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        }
        Ok(())
    }

    async fn load_side_effect_tasks_on(
        conn: &mut PgConnection,
        order_id: i64,
    ) -> Result<HashMap<String, SideEffectTaskRow>, AppError> {
        let rows: Vec<SideEffectTaskRow> = sqlx::query_as(
            "SELECT id, order_id, order_no, task_type, attempts \
             FROM order_side_effect_task WHERE order_id = $1 ORDER BY id ASC",
        )
        .bind(order_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        Ok(rows
            .into_iter()
            .map(|row| (row.task_type.clone(), row))
            .collect())
    }

    async fn complete_side_effect_task_on(
        &self,
        order_id: i64,
        task_id: i64,
        now: DateTime<Utc>,
        order_update: SideEffectOrderUpdate,
    ) -> Result<(), AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let mut tx = conn.begin().await.map_err(Self::db_error)?;
        match order_update {
            SideEffectOrderUpdate::MarketingPaid { points } => {
                sqlx::query("UPDATE orders SET point_awarded = $2, updated_at = $3 WHERE id = $1")
                    .bind(order_id)
                    .bind(points)
                    .bind(now)
                    .execute(&mut *tx)
                    .await
                    .map_err(Self::db_error)?;
            }
            SideEffectOrderUpdate::CommissionSnapshot {
                l1_bps,
                l1_amount,
                l2_bps,
                l2_amount,
            } => {
                sqlx::query(
                    "UPDATE orders SET l1_bps = $2, l1_amount = $3, l2_bps = $4, l2_amount = $5, \
                            updated_at = $6 WHERE id = $1",
                )
                .bind(order_id)
                .bind(l1_bps)
                .bind(l1_amount)
                .bind(l2_bps)
                .bind(l2_amount)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(Self::db_error)?;
            }
        }
        sqlx::query(
            "UPDATE order_side_effect_task \
             SET status = 'completed', attempts = attempts + 1, last_error = NULL, \
                 next_retry_at = $2, updated_at = $2, completed_at = $2 \
             WHERE id = $1",
        )
        .bind(task_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        Ok(())
    }

    async fn record_side_effect_task_failure(
        &self,
        task: &SideEffectTaskRow,
        anomaly_kind: &str,
        detail: serde_json::Value,
        now: DateTime<Utc>,
    ) {
        let attempts = task.attempts.saturating_add(1);
        let shift = (attempts.clamp(1, 6) as u32) - 1;
        let backoff_secs = 30i64.saturating_mul(1i64 << shift).min(1800);
        let next_retry_at = now + chrono::Duration::seconds(backoff_secs);
        let err_text: Option<String> = detail
            .get("error")
            .and_then(|value| value.as_str())
            .map(|value| value.chars().take(500).collect());
        if let Ok(mut conn) = self.pool.acquire().await {
            if let Err(err) = sqlx::query(
                "UPDATE order_side_effect_task \
                 SET status = 'pending', attempts = $2, last_error = $3, next_retry_at = $4, updated_at = $5 \
                 WHERE id = $1",
            )
            .bind(task.id)
            .bind(attempts)
            .bind(&err_text)
            .bind(next_retry_at)
            .bind(now)
            .execute(&mut *conn)
            .await
            {
                tracing::error!(error = %err, task_id = task.id, "update side effect task failure failed");
            }
        }
        tracing::error!(
            order_no = %task.order_no,
            task_type = %task.task_type,
            attempts,
            next_retry_at = %next_retry_at,
            "side effect task failed, scheduled for retry"
        );
        self.record_anomaly_on_pool(
            anomaly_kind,
            Some(&task.order_no),
            None,
            None,
            detail,
            "open",
        )
        .await;
    }

    /// 执行单个支付成功副作用任务；成功返回 true，失败写回待重试并告警返回 false。
    async fn execute_side_effect_task(
        &self,
        task: &SideEffectTaskRow,
        order: &OrderRow,
        now: DateTime<Utc>,
    ) -> bool {
        match task.task_type.as_str() {
            "marketing_paid" => {
                let paid_req = MarketingPaidRequest {
                    idempotency_key: format!("paid:{}", order.order_no),
                    order_no: order.order_no.clone(),
                    user_id: order.user_id,
                    pay_amount: order.pay_amount,
                    distributor_id: order.distributor_id,
                };
                let mut paid_result: Option<MarketingPaidResult> = None;
                let mut last_err: Option<AppError> = None;
                for _ in 0..RETRY_ATTEMPTS {
                    match self.marketing.paid(paid_req.clone()).await {
                        Ok(result) => {
                            paid_result = Some(result);
                            break;
                        }
                        Err(err) => last_err = Some(err),
                    }
                }
                match paid_result {
                    Some(result) => {
                        let points = result.points_awarded.max(0);
                        match self
                            .complete_side_effect_task_on(
                                order.id,
                                task.id,
                                now,
                                SideEffectOrderUpdate::MarketingPaid { points },
                            )
                            .await
                        {
                            Ok(()) => true,
                            Err(err) => {
                                tracing::error!(error = %err, order_no = %task.order_no, "complete marketing paid task failed");
                                false
                            }
                        }
                    }
                    None => {
                        let detail = json!({
                            "order_no": order.order_no,
                            "pay_amount": order.pay_amount,
                            "error": last_err.as_ref().map(|err| err.message.clone()),
                            "attempts": task.attempts + 1,
                        });
                        self.record_side_effect_task_failure(
                            task,
                            "marketing_paid_failed",
                            detail,
                            now,
                        )
                        .await;
                        false
                    }
                }
            }
            "commission_snapshot" => {
                let snapshot_req = CommissionSnapshotRequest {
                    idempotency_key: format!("snapshot:{}", order.order_no),
                    order_no: order.order_no.clone(),
                    user_id: order.user_id,
                    pay_amount: order.pay_amount,
                    distributor_id: order.distributor_id,
                    product_id: None,
                };
                let mut snapshot: Option<CommissionSnapshot> = None;
                let mut last_err: Option<AppError> = None;
                for _ in 0..RETRY_ATTEMPTS {
                    match self.commission.snapshot(snapshot_req.clone()).await {
                        Ok(result) => {
                            snapshot = Some(result);
                            break;
                        }
                        Err(err) => last_err = Some(err),
                    }
                }
                match snapshot {
                    Some(snapshot) => match self
                        .complete_side_effect_task_on(
                            order.id,
                            task.id,
                            now,
                            SideEffectOrderUpdate::CommissionSnapshot {
                                l1_bps: snapshot.l1_bps.clamp(0, 10_000),
                                l1_amount: snapshot.l1_amount.max(0),
                                l2_bps: snapshot.l2_bps.clamp(0, 10_000),
                                l2_amount: snapshot.l2_amount.max(0),
                            },
                        )
                        .await
                    {
                        Ok(()) => true,
                        Err(err) => {
                            tracing::error!(error = %err, order_no = %task.order_no, "complete commission snapshot task failed");
                            false
                        }
                    },
                    None => {
                        let detail = json!({
                            "order_no": order.order_no,
                            "pay_amount": order.pay_amount,
                            "error": last_err.as_ref().map(|err| err.message.clone()),
                            "attempts": task.attempts + 1,
                        });
                        self.record_side_effect_task_failure(
                            task,
                            "commission_snapshot_failed",
                            detail,
                            now,
                        )
                        .await;
                        false
                    }
                }
            }
            other => {
                tracing::error!(order_no = %task.order_no, task_type = other, "unknown side effect task type");
                false
            }
        }
    }

    pub(crate) async fn drive_paid_side_effects(&self, order: &OrderRow) -> PaidEffectsOutcome {
        let now = self.now();
        let tasks = {
            let mut conn = match self.pool.acquire().await {
                Ok(conn) => conn,
                Err(err) => {
                    tracing::error!(error = %err, "acquire conn for side effects failed");
                    return PaidEffectsOutcome {
                        anomaly: Some("side_effect_failed".to_string()),
                    };
                }
            };
            if let Err(err) =
                Self::ensure_side_effect_tasks_on(&mut conn, order.id, &order.order_no, now).await
            {
                tracing::error!(error = %err, order_no = %order.order_no, "ensure side effect tasks failed");
                return PaidEffectsOutcome {
                    anomaly: Some("side_effect_failed".to_string()),
                };
            }
            match Self::load_side_effect_tasks_on(&mut conn, order.id).await {
                Ok(tasks) => tasks,
                Err(err) => {
                    tracing::error!(error = %err, order_no = %order.order_no, "load side effect tasks failed");
                    return PaidEffectsOutcome {
                        anomaly: Some("side_effect_failed".to_string()),
                    };
                }
            }
        };

        let mut all_ok = true;
        for task_type in ["marketing_paid", "commission_snapshot"] {
            let Some(task) = tasks.get(task_type) else {
                all_ok = false;
                continue;
            };
            if !self.execute_side_effect_task(task, order, now).await {
                all_ok = false;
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

    /// 定时补偿：扫描到期的支付成功副作用任务并重试（10 营销入账 / 04 佣金快照）。
    pub async fn process_side_effect_compensations(
        &self,
        now: DateTime<Utc>,
    ) -> Result<SideEffectCompensationResult, AppError> {
        let tasks: Vec<SideEffectTaskRow> = {
            let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
            sqlx::query_as(
                "SELECT id, order_id, order_no, task_type, attempts \
                 FROM order_side_effect_task \
                 WHERE status = 'pending' AND next_retry_at <= $1 \
                 ORDER BY id ASC LIMIT 50",
            )
            .bind(now)
            .fetch_all(&mut *conn)
            .await
            .map_err(Self::db_error)?
        };
        let mut result = SideEffectCompensationResult::default();
        for task in tasks {
            let order = {
                let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
                Self::fetch_order_by_id(&mut conn, task.order_id).await?
            };
            result.processed += 1;
            match order {
                Some(order)
                    if order.paid_at.is_some() && order.status != ORDER_STATUS_PENDING_PAY =>
                {
                    if self.execute_side_effect_task(&task, &order, now).await {
                        result.succeeded += 1;
                    } else {
                        result.failed += 1;
                    }
                }
                _ => {
                    if let Ok(mut conn) = self.pool.acquire().await {
                        let _ = sqlx::query(
                            "UPDATE order_side_effect_task \
                             SET status = 'completed', last_error = 'order_not_paid', \
                                 updated_at = $2, completed_at = $2 \
                             WHERE id = $1 AND status = 'pending'",
                        )
                        .bind(task.id)
                        .bind(now)
                        .execute(&mut *conn)
                        .await;
                    }
                    result.failed += 1;
                }
            }
        }
        Ok(result)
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
