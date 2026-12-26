//! 03 订单定时任务：待支付 30 分钟超时取消并释放库存、发货后 10 天自动确认收货、
//! 售后待处理超 48 小时提醒负责人（只提醒与记日志，不自动同意/拒绝）。

use chrono::{DateTime, Duration, Utc};
use serde_json::json;

use shop_domain::order::*;
use shop_domain::product::AppError;

use super::model::*;
use super::service::OrderService;

impl OrderService {
    pub async fn run_timeout_cancel(
        &self,
        now: DateTime<Utc>,
    ) -> Result<TimeoutCancelResult, AppError> {
        let cutoff = now - Duration::minutes(PAY_TIMEOUT_MINUTES);
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let rows = sqlx::query_as::<_, OrderRow>(&format!(
            "SELECT {ORDER_COLUMNS} FROM orders \
             WHERE status = 'pending_pay' AND created_at <= $1 ORDER BY id ASC LIMIT 200"
        ))
        .bind(cutoff)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        drop(conn);
        let mut result = TimeoutCancelResult {
            scanned: rows.len(),
            ..Default::default()
        };
        for order in rows {
            let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
            let updated: Option<OrderRow> = sqlx::query_as::<_, OrderRow>(&format!(
                "UPDATE orders SET status = 'cancelled', close_reason = 'timeout', \
                        cancelled_at = $2, updated_at = $2 \
                 WHERE id = $1 AND status = 'pending_pay' RETURNING {ORDER_COLUMNS}"
            ))
            .bind(order.id)
            .bind(now)
            .fetch_optional(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            let Some(updated) = updated else {
                tx.rollback().await.ok();
                continue;
            };
            let items = Self::load_order_items(&mut tx, order.id).await?;
            Self::insert_order_log(
                &mut tx,
                order.id,
                "timeout_cancel",
                Some(ORDER_STATUS_PENDING_PAY),
                Some(ORDER_STATUS_CANCELLED),
                "system",
                None,
                "system",
                Some(json!({
                    "timeout_minutes": PAY_TIMEOUT_MINUTES,
                    "release_required": true,
                    "reason": "待支付超时自动取消",
                })),
                now,
            )
            .await?;
            // 超时取消与释放锁定同事务：释放失败则取消回滚，订单保持待支付等待下次重试。
            let mut inventory_logs = Vec::new();
            let mut release_error: Option<AppError> = None;
            for item in &items {
                match self
                    .inventory_service
                    .release_stock_on(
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
                        release_error = Some(err);
                        break;
                    }
                }
            }
            if let Some(err) = release_error {
                tx.rollback().await.ok();
                result.failed += 1;
                tracing::error!(
                    error = %err,
                    order_no = %order.order_no,
                    "timeout cancel release stock failed, cancellation rolled back"
                );
                self.record_anomaly_on_pool(
                    "inventory_release_failed",
                    Some(&order.order_no),
                    None,
                    None,
                    json!({
                        "order_no": order.order_no,
                        "error": err.message,
                        "note": "timeout cancel rolled back for atomic lock/release retry",
                    }),
                    "open",
                )
                .await;
                continue;
            }
            tx.commit().await.map_err(Self::db_error)?;
            self.record_inventory_logs(inventory_logs).await;
            result.cancelled += 1;
            result.released += 1;
            let _ = updated;
        }
        Ok(result)
    }

    pub async fn run_auto_confirm(
        &self,
        now: DateTime<Utc>,
    ) -> Result<AutoConfirmResult, AppError> {
        let cutoff = now - Duration::days(AUTO_RECEIPT_DAYS);
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let rows = sqlx::query_as::<_, OrderRow>(&format!(
            "SELECT {ORDER_COLUMNS} FROM orders \
             WHERE status = 'shipped' AND shipped_at IS NOT NULL AND shipped_at <= $1 \
             ORDER BY id ASC LIMIT 200"
        ))
        .bind(cutoff)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        drop(conn);
        let mut result = AutoConfirmResult {
            scanned: rows.len(),
            ..Default::default()
        };
        for order in rows {
            let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
            let updated: Option<OrderRow> = sqlx::query_as::<_, OrderRow>(&format!(
                "UPDATE orders SET status = 'completed', completed_at = $2, updated_at = $2 \
                 WHERE id = $1 AND status = 'shipped' RETURNING {ORDER_COLUMNS}"
            ))
            .bind(order.id)
            .bind(now)
            .fetch_optional(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            let Some(updated) = updated else {
                tx.rollback().await.ok();
                continue;
            };
            Self::insert_order_log(
                &mut tx,
                order.id,
                "auto_confirm_receipt",
                Some(ORDER_STATUS_SHIPPED),
                Some(ORDER_STATUS_COMPLETED),
                "system",
                None,
                "system",
                Some(json!({
                    "auto_days": AUTO_RECEIPT_DAYS,
                    "reason": "发货后 10 天自动确认收货",
                })),
                now,
            )
            .await?;
            tx.commit().await.map_err(Self::db_error)?;
            result.confirmed += 1;
            let _ = updated;
        }
        Ok(result)
    }

    pub async fn run_after_sale_reminders(
        &self,
        now: DateTime<Utc>,
    ) -> Result<AfterSaleReminderResult, AppError> {
        let cutoff = now - Duration::hours(AFTER_SALE_REMIND_HOURS);
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let rows = sqlx::query_as::<_, AfterSaleRow>(&format!(
            "SELECT {AFTER_SALE_COLUMNS} FROM after_sale \
             WHERE status = 'pending' AND reminded_at IS NULL AND created_at <= $1 \
             ORDER BY id ASC LIMIT 200"
        ))
        .bind(cutoff)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        drop(conn);
        let mut result = AfterSaleReminderResult {
            scanned: rows.len(),
            ..Default::default()
        };
        for row in rows {
            let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
            let updated: Option<AfterSaleRow> = sqlx::query_as::<_, AfterSaleRow>(&format!(
                "UPDATE after_sale SET reminded_at = $2 \
                 WHERE id = $1 AND status = 'pending' AND reminded_at IS NULL \
                 RETURNING {AFTER_SALE_COLUMNS}"
            ))
            .bind(row.id)
            .bind(now)
            .fetch_optional(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            let Some(updated) = updated else {
                tx.rollback().await.ok();
                continue;
            };
            let order_no: String = sqlx::query_scalar("SELECT order_no FROM orders WHERE id = $1")
                .bind(updated.order_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(Self::db_error)?;
            Self::insert_order_log(
                &mut tx,
                updated.order_id,
                "after_sale_reminder",
                None,
                None,
                "system",
                None,
                "system",
                Some(json!({
                    "after_sale_no": updated.after_sale_no,
                    "amount": updated.amount,
                    "overdue_hours": AFTER_SALE_REMIND_HOURS,
                    "message": "售后单超过 48 小时未处理，已提醒负责人",
                })),
                now,
            )
            .await?;
            tx.commit().await.map_err(Self::db_error)?;
            if let Err(err) = self
                .alert
                .after_sale_timeout(&updated.after_sale_no, &order_no, updated.created_at)
                .await
            {
                tracing::warn!(error = %err, after_sale_no = %updated.after_sale_no, "after sale reminder alert failed");
            }
            result.reminded += 1;
        }
        Ok(result)
    }

    pub async fn run_scheduled_tasks(
        &self,
        now: DateTime<Utc>,
    ) -> Result<ScheduledTaskResult, AppError> {
        let timeout_cancel = self.run_timeout_cancel(now).await?;
        let auto_confirm = self.run_auto_confirm(now).await?;
        let after_sale_reminder = self.run_after_sale_reminders(now).await?;
        Ok(ScheduledTaskResult {
            timeout_cancel,
            auto_confirm,
            after_sale_reminder,
        })
    }
}
