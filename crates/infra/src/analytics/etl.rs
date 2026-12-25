//! T+1 跑批、对账、归档与到期调度。

use chrono::{DateTime, Duration, NaiveDate, Utc};

use shop_domain::analytics::*;
use shop_domain::product::AppError;

use super::model::*;
use super::{truncate_chars, AnalyticsService};

impl AnalyticsService {
    /// 按日期幂等重跑 T+1 汇总：失败自动重试 3 次并告警；失败保留上一版汇总数据。
    pub async fn run_daily_batch_for(&self, stat_date: NaiveDate) -> Result<BatchRow, AppError> {
        let batch_no = batch_no_for_date(stat_date);
        let started = self.now();
        self.upsert_batch_running(&batch_no, stat_date, 0, started)
            .await?;
        let mut last_error = String::new();
        for attempt in 1..=ETL_MAX_RETRY_ATTEMPTS {
            sqlx::query(
                "UPDATE stat_etl_batch SET attempts = $1, status = 'running', updated_at = $2 \
                 WHERE stat_date = $3",
            )
            .bind(attempt as i32)
            .bind(self.now())
            .bind(stat_date)
            .execute(&self.pool)
            .await
            .map_err(Self::db_error)?;
            let now = self.now();
            let scope = ScopeFilter::all();
            match self.compute_day_live(stat_date, &scope).await {
                Ok(live) => match self.persist_day(stat_date, &live, &batch_no, now).await {
                    Ok(()) => {
                        // 对账任务：汇总写入后与业务明细核对，差异超阈值告警并记录。
                        let _ = self.run_reconciliation(stat_date).await;
                        let finished = self.now();
                        let row: BatchRow = sqlx::query_as(
                            "UPDATE stat_etl_batch SET status = 'success', attempts = $1, \
                                    error_message = NULL, finished_at = $2, updated_at = $2 \
                             WHERE stat_date = $3 \
                             RETURNING batch_no, stat_date, status, attempts, error_message, \
                                       cal_version, started_at, finished_at, updated_at",
                        )
                        .bind(attempt as i32)
                        .bind(finished)
                        .bind(stat_date)
                        .fetch_one(&self.pool)
                        .await
                        .map_err(Self::db_error)?;
                        return Ok(row);
                    }
                    Err(err) => {
                        last_error = format!("persist failed: {err}");
                    }
                },
                Err(err) => {
                    last_error = err.message;
                }
            }
        }
        let failed_at = self.now();
        let error_message = truncate_chars(&last_error, 500);
        sqlx::query(
            "UPDATE stat_etl_batch SET status = 'failed', attempts = $1, error_message = $2, \
                    finished_at = NULL, updated_at = $3 WHERE stat_date = $4",
        )
        .bind(ETL_MAX_RETRY_ATTEMPTS as i32)
        .bind(&error_message)
        .bind(failed_at)
        .bind(stat_date)
        .execute(&self.pool)
        .await
        .map_err(Self::db_error)?;
        self.alert
            .batch_failed(stat_date, ETL_MAX_RETRY_ATTEMPTS, &error_message);
        let row: BatchRow = sqlx::query_as(
            "SELECT batch_no, stat_date, status, attempts, error_message, cal_version, \
                    started_at, finished_at, updated_at FROM stat_etl_batch WHERE stat_date = $1",
        )
        .bind(stat_date)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(row)
    }

    async fn upsert_batch_running(
        &self,
        batch_no: &str,
        stat_date: NaiveDate,
        attempts: i32,
        started_at: DateTime<Utc>,
    ) -> Result<(), AppError> {
        sqlx::query(
            "INSERT INTO stat_etl_batch \
             (batch_no, stat_date, status, attempts, error_message, cal_version, started_at, finished_at, updated_at) \
             VALUES ($1, $2, 'running', $3, NULL, $4, $5, NULL, $5) \
             ON CONFLICT (stat_date) DO UPDATE SET status = 'running', attempts = EXCLUDED.attempts, \
               error_message = NULL, cal_version = EXCLUDED.cal_version, \
               started_at = EXCLUDED.started_at, finished_at = NULL, updated_at = EXCLUDED.updated_at",
        )
        .bind(batch_no)
        .bind(stat_date)
        .bind(attempts)
        .bind(&self.cal_version)
        .bind(started_at)
        .execute(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(())
    }

    async fn persist_day(
        &self,
        stat_date: NaiveDate,
        live: &DayLive,
        batch_no: &str,
        now: DateTime<Utc>,
    ) -> Result<(), String> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|err| Self::db_error_with(err, "begin analytics batch tx"))?;
        for statement in [
            "DELETE FROM stat_daily WHERE stat_date = $1",
            "DELETE FROM stat_goods_daily WHERE stat_date = $1",
            "DELETE FROM stat_category_daily WHERE stat_date = $1",
            "DELETE FROM stat_distributor_daily WHERE stat_date = $1",
            "DELETE FROM stat_user_daily WHERE stat_date = $1",
        ] {
            sqlx::query(statement)
                .bind(stat_date)
                .execute(&mut *tx)
                .await
                .map_err(|err| Self::db_error_with(err, "clear analytics day rows"))?;
        }
        sqlx::query(
            "INSERT INTO stat_daily \
             (stat_date, gmv, paid_orders, refund_amount, refund_orders, new_users, order_users, \
              commission_l1, commission_l2, commission_settled, commission_pending, commission_reversal, \
              stock_out_qty, stock_avg, stock_begin, stock_end, batch_no, cal_version, archived_at, \
              created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, NULL, $19, $19)",
        )
        .bind(stat_date)
        .bind(live.gmv)
        .bind(live.paid_orders)
        .bind(live.refund_amount)
        .bind(live.refund_orders)
        .bind(live.new_users)
        .bind(live.order_users)
        .bind(live.commission_l1)
        .bind(live.commission_l2)
        .bind(live.commission_settled)
        .bind(live.commission_pending)
        .bind(live.commission_reversal)
        .bind(live.stock_out_qty)
        .bind(live.stock_avg)
        .bind(live.stock_begin)
        .bind(live.stock_end)
        .bind(batch_no)
        .bind(&self.cal_version)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|err| Self::db_error_with(err, "insert stat_daily"))?;

        for row in &live.goods {
            sqlx::query(
                "INSERT INTO stat_goods_daily \
                 (stat_date, goods_id, sales_qty, sales_amount, refund_amount, refund_qty, \
                  order_users, paid_orders, cal_version, archived_at, updated_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, NULL, $10)",
            )
            .bind(stat_date)
            .bind(row.goods_id)
            .bind(row.sales_qty)
            .bind(row.sales_amount)
            .bind(row.refund_amount)
            .bind(row.refund_qty)
            .bind(row.order_users)
            .bind(row.paid_orders)
            .bind(&self.cal_version)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(|err| Self::db_error_with(err, "insert stat_goods_daily"))?;
        }
        for row in &live.categories {
            sqlx::query(
                "INSERT INTO stat_category_daily \
                 (stat_date, category_id, sales_qty, sales_amount, refund_amount, refund_qty, \
                  order_users, paid_orders, cal_version, archived_at, updated_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, NULL, $10)",
            )
            .bind(stat_date)
            .bind(row.category_id)
            .bind(row.sales_qty)
            .bind(row.sales_amount)
            .bind(row.refund_amount)
            .bind(row.refund_qty)
            .bind(row.order_users)
            .bind(row.paid_orders)
            .bind(&self.cal_version)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(|err| Self::db_error_with(err, "insert stat_category_daily"))?;
        }
        for row in &live.distributors {
            sqlx::query(
                "INSERT INTO stat_distributor_daily \
                 (stat_date, distributor_id, level, commission, orders, settled_amount, \
                  pending_offset, pending_amount, reversal_amount, gmv, cal_version, archived_at, updated_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, NULL, $12)",
            )
            .bind(stat_date)
            .bind(row.distributor_id)
            .bind(row.level)
            .bind(row.commission)
            .bind(row.orders)
            .bind(row.settled_amount)
            .bind(row.pending_offset)
            .bind(row.pending_amount)
            .bind(row.reversal_amount)
            .bind(row.gmv)
            .bind(&self.cal_version)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(|err| Self::db_error_with(err, "insert stat_distributor_daily"))?;
        }
        sqlx::query(
            "INSERT INTO stat_user_daily \
             (stat_date, new_users, active_users, repeat_users, new_gmv, old_gmv, cal_version, archived_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, NULL, $8)",
        )
        .bind(stat_date)
        .bind(live.new_users)
        .bind(live.user_active)
        .bind(live.user_repeat)
        .bind(live.new_gmv)
        .bind(live.old_gmv)
        .bind(&self.cal_version)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|err| Self::db_error_with(err, "insert stat_user_daily"))?;
        tx.commit()
            .await
            .map_err(|err| Self::db_error_with(err, "commit analytics batch"))?;
        Ok(())
    }

    /// 汇总 vs 业务明细对账：任一指标差异 > 0.5% 告警并落库，页面标注口径差异提示。
    pub async fn run_reconciliation(
        &self,
        stat_date: NaiveDate,
    ) -> Result<ReconciliationView, AppError> {
        let stat: Option<StatDailyRow> = sqlx::query_as(
            "SELECT stat_date, gmv, paid_orders, refund_amount, refund_orders, new_users, \
                    order_users, commission_l1, commission_l2, commission_settled, \
                    commission_pending, commission_reversal, stock_out_qty, stock_avg, \
                    stock_begin, stock_end, batch_no, cal_version, archived_at, updated_at \
             FROM stat_daily WHERE stat_date = $1",
        )
        .bind(stat_date)
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let Some(stat) = stat else {
            return Ok(ReconciliationView {
                alerted: false,
                threshold_bps: RECONCILE_THRESHOLD_BPS,
                max_diff_bps: 0,
                stat_date: Some(stat_date),
                items: Vec::new(),
                message: None,
            });
        };
        let live = self
            .compute_day_live(stat_date, &ScopeFilter::all())
            .await?;
        let metrics: Vec<(&str, i64, i64)> = vec![
            ("gmv", stat.gmv, live.gmv),
            ("paid_orders", stat.paid_orders, live.paid_orders),
            ("refund_amount", stat.refund_amount, live.refund_amount),
            ("new_users", stat.new_users, live.new_users),
            (
                "commission_total",
                stat.commission_settled + stat.commission_pending,
                live.commission_total(),
            ),
            ("commission_l1", stat.commission_l1, live.commission_l1),
            ("commission_l2", stat.commission_l2, live.commission_l2),
        ];
        let mut items = Vec::new();
        let mut max_diff_bps = 0i64;
        let mut alerted = false;
        for (metric, stat_value, live_value) in metrics {
            let denominator = live_value.abs().max(1);
            let diff_bps = round_div(
                (stat_value - live_value).abs() as i128 * 10_000,
                denominator as i128,
            ) as i64;
            let exceeded = diff_bps > RECONCILE_THRESHOLD_BPS;
            if exceeded {
                alerted = true;
            }
            max_diff_bps = max_diff_bps.max(diff_bps);
            items.push(ReconciliationItem {
                metric: metric.to_string(),
                stat_value,
                live_value,
                diff_bps,
                exceeded,
            });
        }
        let detail = serde_json::to_value(&items).unwrap_or_else(|_| serde_json::json!([]));
        let now = self.now();
        sqlx::query(
            "INSERT INTO stat_reconciliation \
             (stat_date, alerted, threshold_bps, max_diff_bps, detail, created_at) \
             VALUES ($1, $2, $3, $4, $5::jsonb, $6)",
        )
        .bind(stat_date)
        .bind(alerted)
        .bind(RECONCILE_THRESHOLD_BPS as i32)
        .bind(max_diff_bps as i32)
        .bind(&detail)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(Self::db_error)?;
        if alerted {
            self.alert
                .reconciliation_alert(stat_date, max_diff_bps, &detail);
        }
        let message = if alerted {
            Some(format!(
                "口径差异告警：{} 汇总与业务明细最大差异 {:.2}% 超过阈值 {:.2}%，请核对数据源",
                stat_date,
                max_diff_bps as f64 / 100.0,
                RECONCILE_THRESHOLD_BPS as f64 / 100.0
            ))
        } else {
            None
        };
        Ok(ReconciliationView {
            alerted,
            threshold_bps: RECONCILE_THRESHOLD_BPS,
            max_diff_bps,
            stat_date: Some(stat_date),
            items,
            message,
        })
    }

    /// 日粒度汇总保留 3 年，到期标记归档（数据仍可查并标注归档）。
    pub async fn archive_expired_stats(&self, now: DateTime<Utc>) -> Result<u64, AppError> {
        let cutoff = shanghai_today(now) - Duration::days(STAT_RETENTION_DAYS);
        let mut total = 0u64;
        for table in [
            "stat_daily",
            "stat_goods_daily",
            "stat_category_daily",
            "stat_distributor_daily",
            "stat_user_daily",
        ] {
            let result = sqlx::query(&format!(
                "UPDATE {table} SET archived_at = $1 WHERE stat_date < $2 AND archived_at IS NULL"
            ))
            .bind(now)
            .bind(cutoff)
            .execute(&self.pool)
            .await
            .map_err(Self::db_error)?;
            total += result.rows_affected();
        }
        Ok(total)
    }

    /// 启动/定时补偿：确保最近应完成汇总的自然日已有成功批次。
    pub async fn ensure_due_batch(&self, now: DateTime<Utc>) -> Result<Option<BatchRow>, AppError> {
        let target = expected_latest_stat_date(now);
        let existing: Option<String> =
            sqlx::query_scalar("SELECT status FROM stat_etl_batch WHERE stat_date = $1 LIMIT 1")
                .bind(target)
                .fetch_optional(&self.pool)
                .await
                .map_err(Self::db_error)?;
        if existing.as_deref() == Some("success") {
            return Ok(None);
        }
        let row = self.run_daily_batch_for(target).await?;
        Ok(Some(row))
    }
}
