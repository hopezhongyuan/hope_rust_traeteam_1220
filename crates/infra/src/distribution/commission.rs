//! 04 佣金：支付快照计算、退款回冲（幂等/并发/余额不足转待抵扣）、T+7 结算与后台流水/结算查询。

use chrono::Utc;
use serde_json::json;
use sqlx::{PgConnection, Postgres, Transaction};

use shop_domain::distribution::*;
use shop_domain::order::{
    parse_time_bound, CommissionReversalRequest, CommissionSnapshot, CommissionSnapshotRequest,
};
use shop_domain::product::{shanghai_date, AppError};

use super::model::*;
use super::service::{normalize_filter, DistributionService};

#[derive(Debug, Clone, Default)]
pub struct SettlementRunResult {
    pub scanned: u32,
    pub settled: u32,
    pub failed: u32,
    pub offset_amount: i64,
    pub credited_amount: i64,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct SettleOutcome {
    pub offset_amount: i32,
    pub credited_amount: i32,
}

impl DistributionService {
    // ---------------- 支付成功：计算并回写两级快照 ----------------

    pub async fn snapshot_commission(
        &self,
        req: CommissionSnapshotRequest,
    ) -> Result<CommissionSnapshot, AppError> {
        let order_no = req.order_no.trim().to_string();
        if order_no.is_empty() || order_no.chars().count() > 24 {
            return Err(AppError::validation("order_no", "订单号无效"));
        }
        if req.pay_amount < 1 {
            return Err(AppError::validation("pay_amount", "实付金额必须大于 0"));
        }
        let idem_key = {
            let raw = req.idempotency_key.trim();
            let value = if raw.is_empty() {
                format!("snapshot:{order_no}")
            } else {
                raw.to_string()
            };
            if value.chars().count() > 80 {
                return Err(AppError::validation("idempotency_key", "幂等键过长"));
            }
            value
        };
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        // 订单明细（03 当前单 SKU 下单；多行时取首行商品规则）
        let order_item: Option<(i64, i64)> = sqlx::query_as(
            "SELECT oi.id, oi.spu_id FROM orders o \
             JOIN order_item oi ON oi.order_id = o.id \
             WHERE o.order_no = $1 ORDER BY oi.id ASC LIMIT 1",
        )
        .bind(&order_no)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let order_item_id = order_item.as_ref().map(|(id, _)| *id);
        let product_id = req
            .product_id
            .or_else(|| order_item.as_ref().map(|(_, spu)| *spu));

        let self_purchase: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM distributor WHERE user_id = $1)")
                .bind(req.user_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(Self::db_error)?;

        let l1 = match req.distributor_id {
            Some(id) => Self::load_distributor_by_id(&mut tx, id).await?,
            None => None,
        };
        let l2 = match &l1 {
            Some(parent) => match Self::load_relation(&mut tx, parent.user_id).await? {
                Some(rel) => Self::load_distributor_by_id(&mut tx, rel.parent_id).await?,
                None => None,
            },
            None => None,
        };
        let rule: Option<(i32, i32)> = match product_id {
            Some(pid) => sqlx::query_as(
                "SELECT level1_bps, level2_bps FROM product_commission_rule WHERE product_id = $1",
            )
            .bind(pid)
            .fetch_optional(&mut *tx)
            .await
            .map_err(Self::db_error)?,
            None => None,
        };
        let (rule_l1_bps, rule_l2_bps) = rule.unwrap_or((0, 0));

        let mut l1_bps = 0;
        let mut l1_amount = 0;
        let mut l2_bps = 0;
        let mut l2_amount = 0;
        let mut l1_target: Option<&DistributorRow> = None;
        let mut l2_target: Option<&DistributorRow> = None;
        if !self_purchase {
            if let Some(parent) = l1.as_ref() {
                if parent.status == DISTRIBUTOR_STATUS_ACTIVE && rule_l1_bps > 0 {
                    l1_bps = rule_l1_bps;
                    l1_amount = calc_commission(req.pay_amount, rule_l1_bps);
                    l1_target = Some(parent);
                }
            }
            if let Some(grandparent) = l2.as_ref() {
                if grandparent.status == DISTRIBUTOR_STATUS_ACTIVE && rule_l2_bps > 0 {
                    l2_bps = rule_l2_bps;
                    l2_amount = calc_commission(req.pay_amount, rule_l2_bps);
                    l2_target = Some(grandparent);
                }
            }
        }

        let inserted: Option<SnapshotRow> = sqlx::query_as(&format!(
            "INSERT INTO commission_snapshot \
             (order_no, idempotency_key, user_id, pay_amount, distributor_id, product_id, \
              self_purchase, l1_bps, l1_amount, l2_bps, l2_amount, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) \
             ON CONFLICT DO NOTHING RETURNING {SNAPSHOT_COLUMNS}"
        ))
        .bind(&order_no)
        .bind(&idem_key)
        .bind(req.user_id)
        .bind(req.pay_amount)
        .bind(req.distributor_id)
        .bind(product_id)
        .bind(self_purchase)
        .bind(l1_bps)
        .bind(l1_amount)
        .bind(l2_bps)
        .bind(l2_amount)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;

        let Some(snapshot_row) = inserted else {
            tx.rollback().await.ok();
            let existing: Option<SnapshotRow> = sqlx::query_as(&format!(
                "SELECT {SNAPSHOT_COLUMNS} FROM commission_snapshot \
                 WHERE order_no = $1 OR idempotency_key = $2 ORDER BY id ASC LIMIT 1"
            ))
            .bind(&order_no)
            .bind(&idem_key)
            .fetch_optional(&self.pool)
            .await
            .map_err(Self::db_error)?;
            let Some(existing) = existing else {
                return Err(AppError::internal("佣金快照幂等冲突但未找到原记录"));
            };
            if existing.order_no != order_no
                || existing.user_id != req.user_id
                || existing.pay_amount != req.pay_amount
            {
                return Err(AppError::conflict(
                    "IDEMPOTENCY_CONFLICT",
                    "佣金快照幂等键已被不同订单/金额占用",
                ));
            }
            return Ok(existing.snapshot());
        };

        if let Some(target) = l1_target {
            if l1_amount > 0 {
                Self::insert_pending_ledger(
                    &mut tx,
                    &order_no,
                    order_item_id,
                    target,
                    1,
                    req.pay_amount,
                    l1_bps,
                    l1_amount,
                    now,
                )
                .await?;
            }
        }
        if let Some(target) = l2_target {
            if l2_amount > 0 {
                Self::insert_pending_ledger(
                    &mut tx,
                    &order_no,
                    order_item_id,
                    target,
                    2,
                    req.pay_amount,
                    l2_bps,
                    l2_amount,
                    now,
                )
                .await?;
            }
        }
        tx.commit().await.map_err(Self::db_error)?;
        Ok(snapshot_row.snapshot())
    }

    #[allow(clippy::too_many_arguments)]
    async fn insert_pending_ledger(
        tx: &mut Transaction<'_, Postgres>,
        order_no: &str,
        order_item_id: Option<i64>,
        beneficiary: &DistributorRow,
        level: i16,
        base_amount: i32,
        rate_bps: i32,
        amount: i32,
        now: chrono::DateTime<Utc>,
    ) -> Result<(), AppError> {
        let key = format!("commission:{order_no}:{level}");
        sqlx::query(
            "INSERT INTO commission_ledger \
             (order_no, order_item_id, distributor_id, user_id, level, base_amount, rate_bps, \
              amount, status, reversed_amount, pending_offset, offset_amount, idempotency_key, \
              created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'pending', 0, 0, 0, $9, $10, $10)",
        )
        .bind(order_no)
        .bind(order_item_id)
        .bind(beneficiary.id)
        .bind(beneficiary.user_id)
        .bind(level)
        .bind(base_amount)
        .bind(rate_bps)
        .bind(amount)
        .bind(&key)
        .bind(now)
        .execute(&mut **tx)
        .await
        .map_err(DistributionService::db_error)?;
        sqlx::query(
            "UPDATE distributor SET total_commission = total_commission + $2, updated_at = $3 \
             WHERE id = $1",
        )
        .bind(beneficiary.id)
        .bind(amount)
        .bind(now)
        .execute(&mut **tx)
        .await
        .map_err(DistributionService::db_error)?;
        Ok(())
    }

    // ---------------- 退款完成：按比例回冲（幂等） ----------------

    pub async fn reversal_commission(
        &self,
        req: CommissionReversalRequest,
    ) -> Result<(), AppError> {
        let order_no = req.order_no.trim().to_string();
        if order_no.is_empty() || order_no.chars().count() > 24 {
            return Err(AppError::validation("order_no", "订单号无效"));
        }
        if req.refund_amount <= 0 {
            return Err(AppError::validation("refund_amount", "退款金额必须大于 0"));
        }
        if req.pay_amount <= 0 {
            return Err(AppError::validation("pay_amount", "实付金额必须大于 0"));
        }
        let refund_no = req.refund_no.trim().to_string();
        if refund_no.is_empty() || refund_no.chars().count() > 32 {
            return Err(AppError::validation("refund_no", "退款单号无效"));
        }
        let event_key = {
            let raw = req.idempotency_key.trim();
            let value = if raw.is_empty() {
                format!("refund:{refund_no}")
            } else {
                raw.to_string()
            };
            if value.chars().count() > 80 {
                return Err(AppError::validation("idempotency_key", "幂等键过长"));
            }
            value
        };
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let inserted: Option<i64> = sqlx::query_scalar(
            "INSERT INTO commission_reversal \
             (idempotency_key, order_no, refund_no, after_sale_no, refund_amount, pay_amount, refunded_at, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
             ON CONFLICT (idempotency_key) DO NOTHING RETURNING id",
        )
        .bind(&event_key)
        .bind(&order_no)
        .bind(&refund_no)
        .bind(&req.after_sale_no)
        .bind(req.refund_amount)
        .bind(req.pay_amount)
        .bind(req.refunded_at)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some(event_id) = inserted else {
            let existing = sqlx::query_as::<_, ReversalRow>(&format!(
                "SELECT {REVERSAL_COLUMNS} FROM commission_reversal WHERE idempotency_key = $1"
            ))
            .bind(&event_key)
            .fetch_optional(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            let Some(existing) = existing else {
                return Err(AppError::internal("退款回冲幂等冲突但未找到原记录"));
            };
            if existing.order_no != order_no
                || existing.refund_no != refund_no
                || existing.refund_amount != req.refund_amount
                || existing.pay_amount != req.pay_amount
            {
                return Err(AppError::conflict(
                    "IDEMPOTENCY_CONFLICT",
                    "退款回冲幂等键已被不同退款事件占用",
                ));
            }
            tx.rollback().await.ok();
            return Ok(());
        };

        let ledgers = sqlx::query_as::<_, LedgerRow>(&format!(
            "SELECT {LEDGER_COLUMNS} FROM commission_ledger WHERE order_no = $1 ORDER BY level FOR UPDATE"
        ))
        .bind(&order_no)
        .fetch_all(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        if ledgers.is_empty() {
            tx.commit().await.map_err(Self::db_error)?;
            return Ok(());
        }
        let base_amount = ledgers[0].base_amount.max(1);
        let prior_refunded: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(refund_amount), 0)::bigint FROM commission_reversal \
             WHERE order_no = $1 AND id <> $2",
        )
        .bind(&order_no)
        .bind(event_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let cumulative_refunded =
            (prior_refunded + req.refund_amount as i64).min(base_amount as i64) as i32;
        let prior_refunded_capped = prior_refunded.min(base_amount as i64) as i32;
        let mut l1_reversed = 0i32;
        let mut l2_reversed = 0i32;
        let mut l1_debited = 0i32;
        let mut l2_debited = 0i32;

        for ledger in &ledgers {
            let target =
                calc_cumulative_reversal_target(ledger.amount, cumulative_refunded, base_amount);
            let prior_target =
                calc_cumulative_reversal_target(ledger.amount, prior_refunded_capped, base_amount);
            let gross_already = ledger.reversed_amount + ledger.pending_offset;
            let gross_incremental = (target - gross_already).max(0);
            if gross_incremental <= 0 {
                continue;
            }
            // total_commission 按退款目标进度扣减（不受 offset_amount 影响，且多次退款不重复扣减）。
            let total_decrement = (target - prior_target).max(0);
            if ledger.status == LEDGER_STATUS_PENDING {
                let new_reversed = ledger.reversed_amount + gross_incremental;
                let new_status = if new_reversed >= ledger.amount {
                    LEDGER_STATUS_REVERSED
                } else {
                    LEDGER_STATUS_PENDING
                };
                sqlx::query(
                    "UPDATE commission_ledger SET reversed_amount = $2, status = $3, updated_at = $4 \
                     WHERE id = $1",
                )
                .bind(ledger.id)
                .bind(new_reversed)
                .bind(new_status)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(Self::db_error)?;
                sqlx::query(
                    "UPDATE distributor SET total_commission = total_commission - $2, updated_at = $3 \
                     WHERE id = $1",
                )
                .bind(ledger.distributor_id)
                .bind(total_decrement)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(Self::db_error)?;
                if ledger.level == 1 {
                    l1_reversed += gross_incremental;
                } else {
                    l2_reversed += gross_incremental;
                }
            } else {
                // 已入账流水若曾以 offset_amount 抵扣历史欠款，该部分从未实际入账，
                // 计算本次仍需扣减的差额时应计入“已确认回冲”。
                let already = gross_already + ledger.offset_amount;
                let incremental = (target - already).max(0);
                if incremental > 0 {
                    let debit_key = format!(
                        "commission_reversal:{}:{}:{}",
                        order_no, ledger.level, refund_no
                    );
                    let biz_id = format!("{}:{}", order_no, ledger.level);
                    let outcome = self
                        .balance
                        .debit_up_to_on(
                            &mut tx,
                            ledger.user_id,
                            incremental as i64,
                            &biz_id,
                            &debit_key,
                            Some("退款回冲"),
                        )
                        .await?;
                    let debited = outcome.debited_cents as i32;
                    let new_reversed = ledger.reversed_amount + debited;
                    let new_pending = ledger.pending_offset + (incremental - debited);
                    let new_status = if new_pending > 0 {
                        LEDGER_STATUS_OFFSET
                    } else {
                        LEDGER_STATUS_REVERSED
                    };
                    sqlx::query(
                        "UPDATE commission_ledger SET reversed_amount = $2, pending_offset = $3, \
                                status = $4, updated_at = $5 WHERE id = $1",
                    )
                    .bind(ledger.id)
                    .bind(new_reversed)
                    .bind(new_pending)
                    .bind(new_status)
                    .bind(now)
                    .execute(&mut *tx)
                    .await
                    .map_err(Self::db_error)?;
                    if ledger.level == 1 {
                        l1_debited += debited;
                    } else {
                        l2_debited += debited;
                    }
                }
                // total_commission 反映流水层面的累计净佣金：按退款目标进度扣减（不受 offset_amount 影响）；
                // settled_commission 反映已入账净额：仅按本次实际需要回冲的增量扣减。
                sqlx::query(
                    "UPDATE distributor SET total_commission = total_commission - $2, \
                            settled_commission = settled_commission - $3, updated_at = $4 WHERE id = $1",
                )
                .bind(ledger.distributor_id)
                .bind(total_decrement)
                .bind(incremental)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(Self::db_error)?;
                if ledger.level == 1 {
                    l1_reversed += incremental;
                } else {
                    l2_reversed += incremental;
                }
            }
        }
        sqlx::query(
            "UPDATE commission_reversal SET l1_reversed = $2, l2_reversed = $3, \
                    l1_debited = $4, l2_debited = $5 WHERE id = $1",
        )
        .bind(event_id)
        .bind(l1_reversed)
        .bind(l2_reversed)
        .bind(l1_debited)
        .bind(l2_debited)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        Ok(())
    }

    // ---------------- T+7 结算任务 ----------------

    pub async fn run_settlement(
        &self,
        now: chrono::DateTime<Utc>,
    ) -> Result<SettlementRunResult, AppError> {
        let cutoff = settlement_cutoff_date(now);
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let rows = sqlx::query_as::<_, PendingSettlementRow>(
            "SELECT l.id, l.order_no FROM commission_ledger l \
             JOIN orders o ON o.order_no = l.order_no \
             WHERE l.status = 'pending' AND o.completed_at IS NOT NULL \
               AND (o.completed_at AT TIME ZONE 'Asia/Shanghai')::date <= $1 \
             ORDER BY l.id ASC LIMIT 500",
        )
        .bind(cutoff)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        drop(conn);
        let mut result = SettlementRunResult {
            scanned: rows.len() as u32,
            ..Default::default()
        };
        for row in rows {
            let mut last_error: Option<AppError> = None;
            let mut succeeded = false;
            for _ in 0..SETTLEMENT_RETRY_ATTEMPTS {
                match self.settle_one_ledger(row.id, now).await {
                    Ok(outcome) => {
                        result.settled += 1;
                        result.offset_amount += outcome.offset_amount as i64;
                        result.credited_amount += outcome.credited_amount as i64;
                        succeeded = true;
                        break;
                    }
                    Err(err) => last_error = Some(err),
                }
            }
            if !succeeded {
                result.failed += 1;
                let message = last_error
                    .map(|err| format!("{}: {}", err.code, err.message))
                    .unwrap_or_else(|| "未知错误".to_string());
                self.alert
                    .settlement_failed(&row.order_no, row.id, &message);
            }
        }
        Ok(result)
    }

    async fn settle_one_ledger(
        &self,
        ledger_id: i64,
        now: chrono::DateTime<Utc>,
    ) -> Result<SettleOutcome, AppError> {
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let ledger: Option<LedgerRow> = sqlx::query_as(&format!(
            "SELECT {LEDGER_COLUMNS} FROM commission_ledger WHERE id = $1 FOR UPDATE"
        ))
        .bind(ledger_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some(ledger) = ledger else {
            tx.rollback().await.ok();
            return Ok(SettleOutcome::default());
        };
        if ledger.status != LEDGER_STATUS_PENDING {
            tx.rollback().await.ok();
            return Ok(SettleOutcome::default());
        }
        let net_before_offset = ledger.amount - ledger.reversed_amount;
        if net_before_offset <= 0 {
            sqlx::query(
                "UPDATE commission_ledger SET status = 'reversed', updated_at = $2 WHERE id = $1",
            )
            .bind(ledger.id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            tx.commit().await.map_err(Self::db_error)?;
            return Ok(SettleOutcome::default());
        }
        let offset_ledgers = sqlx::query_as::<_, LedgerRow>(&format!(
            "SELECT {LEDGER_COLUMNS} FROM commission_ledger \
             WHERE distributor_id = $1 AND status = 'offset' AND pending_offset > 0 AND id <> $2 \
             ORDER BY id ASC FOR UPDATE"
        ))
        .bind(ledger.distributor_id)
        .bind(ledger.id)
        .fetch_all(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let mut remaining = net_before_offset;
        let mut offset_applied = 0i32;
        for old in &offset_ledgers {
            if remaining <= 0 {
                break;
            }
            let take = old.pending_offset.min(remaining);
            if take <= 0 {
                continue;
            }
            let new_pending = old.pending_offset - take;
            let new_reversed = old.reversed_amount + take;
            let new_status = if new_pending > 0 {
                LEDGER_STATUS_OFFSET
            } else {
                LEDGER_STATUS_REVERSED
            };
            sqlx::query(
                "UPDATE commission_ledger SET pending_offset = $2, reversed_amount = $3, \
                        status = $4, updated_at = $5 WHERE id = $1",
            )
            .bind(old.id)
            .bind(new_pending)
            .bind(new_reversed)
            .bind(new_status)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            sqlx::query(
                "INSERT INTO commission_offset (from_ledger_id, to_ledger_id, amount, created_at) \
                 VALUES ($1, $2, $3, $4)",
            )
            .bind(old.id)
            .bind(ledger.id)
            .bind(take)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            offset_applied += take;
            remaining -= take;
        }
        let credited = remaining.max(0);
        let mut settlement_id: Option<i64> = None;
        if credited > 0 {
            let credit_key = format!("commission:{}:{}", ledger.order_no, ledger.level);
            self.balance
                .credit_on(
                    &mut tx,
                    ledger.user_id,
                    credited as i64,
                    &ledger.order_no,
                    &credit_key,
                    Some("佣金入账"),
                )
                .await?;
            let period = shanghai_date(now).format("%Y-%m-%d").to_string();
            settlement_id = Some(
                sqlx::query_scalar(
                    "INSERT INTO settlement (distributor_id, period, amount, status, settled_at, created_at) \
                     VALUES ($1, $2, $3, 'settled', $4, $4) \
                     ON CONFLICT (distributor_id, period) DO UPDATE \
                     SET amount = settlement.amount + EXCLUDED.amount, settled_at = EXCLUDED.settled_at \
                     RETURNING id",
                )
                .bind(ledger.distributor_id)
                .bind(&period)
                .bind(credited)
                .bind(now)
                .fetch_one(&mut *tx)
                .await
                .map_err(Self::db_error)?,
            );
        }
        sqlx::query(
            "UPDATE commission_ledger SET status = 'settled', settled_at = $2, \
                    offset_amount = $3, settlement_id = $4, updated_at = $2 WHERE id = $1",
        )
        .bind(ledger.id)
        .bind(now)
        .bind(offset_applied)
        .bind(settlement_id)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        sqlx::query(
            "UPDATE distributor SET settled_commission = settled_commission + $2, updated_at = $3 \
             WHERE id = $1",
        )
        .bind(ledger.distributor_id)
        .bind(credited)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        Ok(SettleOutcome {
            offset_amount: offset_applied,
            credited_amount: credited,
        })
    }

    // ---------------- 后台佣金流水与结算记录 ----------------

    pub async fn admin_list_commissions(
        &self,
        actor: &AdminDistributionActor,
        query: AdminCommissionQuery,
    ) -> Result<CommissionListResponse, AppError> {
        if !actor.has_read() {
            return Err(AppError::forbidden());
        }
        let (page, page_size) = normalize_page(
            query.page,
            query.page_size,
            DEFAULT_PAGE_SIZE,
            MAX_PAGE_SIZE,
        );
        let status = normalize_filter(query.status.as_deref());
        let level = query.level.filter(|value| *value == 1 || *value == 2);
        let (keyword_like, keyword_raw, phone_hash) =
            super::service::search_keyword_filters(query.keyword.as_deref());
        let order_no = super::service::clean_text(query.order_no.as_deref());
        let from = query
            .from
            .as_deref()
            .and_then(|value| parse_time_bound(value, false));
        let to = query
            .to
            .as_deref()
            .and_then(|value| parse_time_bound(value, true));
        let condition = "FROM commission_ledger l \
             LEFT JOIN distributor d ON d.id = l.distributor_id \
             LEFT JOIN \"user\" u ON u.id = d.user_id \
             WHERE ($1::text IS NULL OR l.status = $1) \
               AND ($2::int IS NULL OR l.level = $2) \
               AND ($3::text IS NULL OR l.order_no = $3) \
               AND ($4::bigint IS NULL OR l.distributor_id = $4) \
               AND ($5::text IS NULL OR l.order_no ILIKE '%' || $5 || '%' ESCAPE '\\' \
                    OR u.nickname ILIKE '%' || $5 || '%' ESCAPE '\\' \
                    OR u.phone_masked ILIKE '%' || $5 || '%' ESCAPE '\\' \
                    OR d.dist_code ILIKE '%' || $5 || '%' ESCAPE '\\' \
                    OR CAST(l.distributor_id AS text) = $6) \
               AND ($7::timestamptz IS NULL OR l.created_at >= $7) \
               AND ($8::timestamptz IS NULL OR l.created_at <= $8) \
               AND ($9::text IS NULL OR u.phone_hash = $9)";
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let total: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) {condition}"))
            .bind(&status)
            .bind(level)
            .bind(&order_no)
            .bind(query.distributor_id)
            .bind(&keyword_like)
            .bind(&keyword_raw)
            .bind(from)
            .bind(to)
            .bind(&phone_hash)
            .fetch_one(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        let summary_row = sqlx::query_as::<_, CommissionSummaryRow>(&format!(
            "SELECT \
                COUNT(*) FILTER (WHERE l.status = 'pending')::bigint AS pending_count, \
                COALESCE(SUM(CASE WHEN l.status = 'pending' THEN l.amount - l.reversed_amount ELSE 0 END), 0)::bigint AS pending_amount, \
                COUNT(*) FILTER (WHERE l.status = 'settled')::bigint AS settled_count, \
                COALESCE(SUM(CASE WHEN l.status = 'settled' THEN l.amount - l.offset_amount ELSE 0 END), 0)::bigint AS settled_amount, \
                COALESCE(SUM(l.reversed_amount + l.pending_offset), 0)::bigint AS reversed_amount, \
                COUNT(*) FILTER (WHERE l.status = 'offset')::bigint AS offset_count, \
                COALESCE(SUM(CASE WHEN l.status = 'offset' THEN l.pending_offset ELSE 0 END), 0)::bigint AS offset_amount \
             {condition}"
        ))
        .bind(&status)
        .bind(level)
        .bind(&order_no)
        .bind(query.distributor_id)
        .bind(&keyword_like)
        .bind(&keyword_raw)
        .bind(from)
        .bind(to)
        .bind(&phone_hash)
        .fetch_one(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let rows = sqlx::query_as::<_, CommissionListRow>(&format!(
            "SELECT l.id, l.order_no, l.distributor_id, u.nickname AS distributor_name, l.user_id, \
                    l.level, l.base_amount, l.rate_bps, l.amount, l.status, l.reversed_amount, \
                    l.pending_offset, l.offset_amount, l.idempotency_key, l.settled_at, \
                    l.created_at, l.updated_at \
             {condition} ORDER BY l.id DESC LIMIT $10 OFFSET $11"
        ))
        .bind(&status)
        .bind(level)
        .bind(&order_no)
        .bind(query.distributor_id)
        .bind(&keyword_like)
        .bind(&keyword_raw)
        .bind(from)
        .bind(to)
        .bind(&phone_hash)
        .bind(page_size as i64)
        .bind(((page - 1) * page_size) as i64)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let has_more = (page as i64 * page_size as i64) < total;
        Ok(CommissionListResponse {
            items: rows.iter().map(CommissionListRow::to_item).collect(),
            total,
            page,
            page_size,
            has_more,
            summary: summary_row.to_summary(),
        })
    }

    pub async fn admin_list_settlements(
        &self,
        actor: &AdminDistributionActor,
        query: SettlementQuery,
    ) -> Result<SettlementListResponse, AppError> {
        if !actor.has_read() {
            return Err(AppError::forbidden());
        }
        let (page, page_size) = normalize_page(
            query.page,
            query.page_size,
            DEFAULT_PAGE_SIZE,
            MAX_PAGE_SIZE,
        );
        let period = super::service::clean_text(query.period.as_deref());
        let from = query
            .from
            .as_deref()
            .and_then(|value| parse_time_bound(value, false));
        let to = query
            .to
            .as_deref()
            .and_then(|value| parse_time_bound(value, true));
        let condition = "FROM settlement s \
             LEFT JOIN distributor d ON d.id = s.distributor_id \
             LEFT JOIN \"user\" u ON u.id = d.user_id \
             WHERE ($1::bigint IS NULL OR s.distributor_id = $1) \
               AND ($2::text IS NULL OR s.period = $2) \
               AND ($3::timestamptz IS NULL OR s.settled_at >= $3) \
               AND ($4::timestamptz IS NULL OR s.settled_at <= $4)";
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let total: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) {condition}"))
            .bind(query.distributor_id)
            .bind(&period)
            .bind(from)
            .bind(to)
            .fetch_one(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        let rows = sqlx::query_as::<_, SettlementListRow>(&format!(
            "SELECT s.id, s.distributor_id, u.nickname AS distributor_name, s.period, s.amount, \
                    s.status, s.settled_at \
             {condition} ORDER BY s.id DESC LIMIT $5 OFFSET $6"
        ))
        .bind(query.distributor_id)
        .bind(&period)
        .bind(from)
        .bind(to)
        .bind(page_size as i64)
        .bind(((page - 1) * page_size) as i64)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let has_more = (page as i64 * page_size as i64) < total;
        Ok(SettlementListResponse {
            items: rows.iter().map(SettlementListRow::to_item).collect(),
            total,
            page,
            page_size,
            has_more,
        })
    }
}

#[allow(dead_code)]
pub(crate) async fn lock_ledgers_by_order(
    conn: &mut PgConnection,
    order_no: &str,
) -> Result<Vec<LedgerRow>, AppError> {
    sqlx::query_as::<_, LedgerRow>(&format!(
        "SELECT {LEDGER_COLUMNS} FROM commission_ledger WHERE order_no = $1 ORDER BY level FOR UPDATE"
    ))
    .bind(order_no)
    .fetch_all(conn)
    .await
    .map_err(DistributionService::db_error)
}

#[allow(dead_code)]
pub(crate) fn json_snapshot(snapshot: &CommissionSnapshot) -> serde_json::Value {
    json!({
        "l1_bps": snapshot.l1_bps,
        "l1_amount": snapshot.l1_amount,
        "l2_bps": snapshot.l2_bps,
        "l2_amount": snapshot.l2_amount,
    })
}

#[allow(dead_code)]
pub(crate) fn utc_now() -> chrono::DateTime<Utc> {
    Utc::now()
}
