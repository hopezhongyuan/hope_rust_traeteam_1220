//! 07 分析核心查询：日粒度实时聚合（与 T+1 跑批共用同一口径）、库存周转、新鲜度/批次状态、总览与元信息。

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde_json::json;

use shop_domain::analytics::*;
use shop_domain::product::AppError;
use shop_domain::settings::RequestMeta;

use super::model::*;
use super::singleflight::coalesce;
use super::{merge_key_for, AnalyticsService};

pub(crate) struct ScopeBinds<'a> {
    pub scope: &'a ScopeFilter,
}

impl<'a> ScopeBinds<'a> {
    pub fn kind(&self) -> i32 {
        match self.scope.kind {
            DataScopeKind::All => 0,
            DataScopeKind::Category => 1,
            DataScopeKind::SelfOnly => 2,
        }
    }

    pub fn cats(&self) -> &Vec<i64> {
        &self.scope.category_ids
    }

    pub fn op(&self) -> i64 {
        self.scope.operator_id.unwrap_or(0)
    }
}

pub(crate) struct PlatformStatus {
    pub last_batch: Option<BatchRow>,
    pub data_updated_to: Option<DateTime<Utc>>,
    pub delayed: bool,
    pub retry_count: i64,
    pub delay_message: Option<String>,
    pub batch_status: String,
    pub batch_error: Option<String>,
}

impl AnalyticsService {
    /// 单日实时聚合：ETL、当日缓存与分类/本人范围共用，保证同一指标同一口径。
    pub(crate) async fn compute_day_live(
        &self,
        stat_date: NaiveDate,
        scope: &ScopeFilter,
    ) -> Result<DayLive, AppError> {
        let (start_ts, end_ts) = day_bounds_utc(stat_date);
        let binds = ScopeBinds { scope };
        let kind = binds.kind();
        let cats = binds.cats().clone();
        let op = binds.op();
        let mut day = DayLive {
            stat_date,
            ..DayLive::default()
        };

        // 1) GMV / 支付订单数（支付成功按支付时间归日）
        let cond = order_scope_cond(3, 4, 5);
        let (paid_orders, gmv): (i64, i64) = sqlx::query_as(&format!(
            "SELECT COUNT(*)::bigint, COALESCE(SUM(o.pay_amount), 0)::bigint \
             FROM orders o \
             WHERE o.paid_at IS NOT NULL AND o.paid_at >= $1 AND o.paid_at < $2 AND {cond}"
        ))
        .bind(start_ts)
        .bind(end_ts)
        .bind(kind)
        .bind(&cats)
        .bind(op)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        day.paid_orders = paid_orders;
        day.gmv = gmv;

        // 2) 下单用户数（按订单创建时间归日，同一用户当日多次下单计 1）
        let order_users: i64 = sqlx::query_scalar(&format!(
            "SELECT COUNT(DISTINCT o.user_id)::bigint FROM orders o \
             WHERE o.created_at >= $1 AND o.created_at < $2 AND {cond}"
        ))
        .bind(start_ts)
        .bind(end_ts)
        .bind(kind)
        .bind(&cats)
        .bind(op)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        day.order_users = order_users;

        // 3) 退款（退款成功时间归日）
        let (refund_orders, refund_amount): (i64, i64) = sqlx::query_as(&format!(
            "SELECT COUNT(*)::bigint, COALESCE(SUM(r.amount), 0)::bigint \
             FROM refund r JOIN orders o ON o.id = r.order_id \
             WHERE r.status = 'success' AND r.refunded_at >= $1 AND r.refunded_at < $2 AND {cond}"
        ))
        .bind(start_ts)
        .bind(end_ts)
        .bind(kind)
        .bind(&cats)
        .bind(op)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        day.refund_orders = refund_orders;
        day.refund_amount = refund_amount;

        // 4) 佣金（与 04 余额口径一致：已入账净额 + 待结算净额，回冲单列，待抵扣不重复计入）
        let (
            commission_l1,
            commission_l2,
            commission_settled,
            commission_pending,
            commission_reversal,
            commission_pending_offset,
        ): (i64, i64, i64, i64, i64, i64) = sqlx::query_as(&format!(
            "SELECT \
               COALESCE(SUM(CASE WHEN l.level = 1 AND l.status = 'settled' THEN l.amount - l.offset_amount \
                                 WHEN l.level = 1 AND l.status = 'pending' THEN l.amount - l.reversed_amount \
                                 ELSE 0 END), 0)::bigint, \
               COALESCE(SUM(CASE WHEN l.level = 2 AND l.status = 'settled' THEN l.amount - l.offset_amount \
                                 WHEN l.level = 2 AND l.status = 'pending' THEN l.amount - l.reversed_amount \
                                 ELSE 0 END), 0)::bigint, \
               COALESCE(SUM(CASE WHEN l.status = 'settled' THEN l.amount - l.offset_amount ELSE 0 END), 0)::bigint, \
               COALESCE(SUM(CASE WHEN l.status = 'pending' THEN l.amount - l.reversed_amount ELSE 0 END), 0)::bigint, \
               COALESCE(SUM(l.reversed_amount + l.pending_offset), 0)::bigint, \
               COALESCE(SUM(CASE WHEN l.status = 'offset' THEN l.pending_offset ELSE 0 END), 0)::bigint \
             FROM commission_ledger l JOIN orders o ON o.order_no = l.order_no \
             WHERE l.created_at >= $1 AND l.created_at < $2 AND {cond}"
        ))
        .bind(start_ts)
        .bind(end_ts)
        .bind(kind)
        .bind(&cats)
        .bind(op)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        day.commission_l1 = commission_l1;
        day.commission_l2 = commission_l2;
        day.commission_settled = commission_settled;
        day.commission_pending = commission_pending;
        day.commission_reversal = commission_reversal;
        day.commission_pending_offset = commission_pending_offset;

        // 5) 新增用户
        day.new_users = if matches!(scope.kind, DataScopeKind::All) {
            sqlx::query_scalar(
                "SELECT COUNT(*)::bigint FROM \"user\" WHERE registered_at >= $1 AND registered_at < $2",
            )
            .bind(start_ts)
            .bind(end_ts)
            .fetch_one(&self.pool)
            .await
            .map_err(Self::db_error)?
        } else {
            sqlx::query_scalar(&format!(
                "SELECT COUNT(DISTINCT u.id)::bigint FROM \"user\" u \
                 WHERE u.registered_at >= $1 AND u.registered_at < $2 \
                   AND EXISTS (SELECT 1 FROM orders o WHERE o.user_id = u.id AND {cond})"
            ))
            .bind(start_ts)
            .bind(end_ts)
            .bind(kind)
            .bind(&cats)
            .bind(op)
            .fetch_one(&self.pool)
            .await
            .map_err(Self::db_error)?
        };

        // 6) 用户日指标（支付用户、当日复购用户、新老客 GMV）
        // 占位符：$1 起始、$2 结束、$3 自然日、$4/$5/$6 范围条件
        let cond = order_scope_cond(4, 5, 6);
        let (user_active, user_repeat, new_gmv, old_gmv): (i64, i64, i64, i64) = sqlx::query_as(&format!(
            "WITH day_users AS ( \
                 SELECT DISTINCT o.user_id FROM orders o \
                 WHERE o.paid_at IS NOT NULL AND o.paid_at >= $1 AND o.paid_at < $2 AND {cond} \
             ), \
             first_paid AS ( \
                 SELECT o.user_id, MIN((o.paid_at AT TIME ZONE 'Asia/Shanghai')::date) AS first_day \
                 FROM orders o \
                 WHERE o.paid_at IS NOT NULL AND o.paid_at < $2 \
                   AND o.user_id IN (SELECT user_id FROM day_users) AND {cond} \
                 GROUP BY o.user_id \
             ), \
             day_orders AS ( \
                 SELECT o.user_id, COUNT(*)::bigint AS orders, SUM(o.pay_amount)::bigint AS gmv \
                 FROM orders o \
                 WHERE o.paid_at IS NOT NULL AND o.paid_at >= $1 AND o.paid_at < $2 AND {cond} \
                 GROUP BY o.user_id \
             ) \
             SELECT COALESCE(COUNT(*), 0)::bigint, \
                    COALESCE(COUNT(*) FILTER (WHERE d.orders >= 2), 0)::bigint, \
                    COALESCE(SUM(CASE WHEN f.first_day = $3::date THEN d.gmv ELSE 0 END), 0)::bigint, \
                    COALESCE(SUM(CASE WHEN f.first_day < $3::date THEN d.gmv ELSE 0 END), 0)::bigint \
             FROM day_orders d JOIN first_paid f ON f.user_id = d.user_id"
        ))
        .bind(start_ts)
        .bind(end_ts)
        .bind(stat_date)
        .bind(kind)
        .bind(&cats)
        .bind(op)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        day.user_active = user_active;
        day.user_repeat = user_repeat;
        day.new_gmv = new_gmv;
        day.old_gmv = old_gmv;

        // 7) 库存出库与期初/期末（08 台账与快照）
        if !matches!(scope.kind, DataScopeKind::SelfOnly) {
            day.stock_out_qty = self.stock_out_between(start_ts, end_ts, scope).await?;
            day.stock_begin = self.stock_total_at(start_ts, scope).await?;
            day.stock_end = self.stock_total_at(end_ts, scope).await?;
            day.stock_avg = round_div(day.stock_begin as i128 + day.stock_end as i128, 2) as i64;
        }

        // 8) 商品 / 分类 / 分销员日明细
        self.fill_day_breakdown(&mut day, start_ts, end_ts, scope)
            .await?;
        Ok(day)
    }

    async fn fill_day_breakdown(
        &self,
        day: &mut DayLive,
        start_ts: DateTime<Utc>,
        end_ts: DateTime<Utc>,
        scope: &ScopeFilter,
    ) -> Result<(), AppError> {
        let binds = ScopeBinds { scope };
        let kind = binds.kind();
        let cats = binds.cats().clone();
        let op = binds.op();
        let cond = item_scope_cond(3, 4, 5);
        // 订单级归属（整单退款、佣金）只涉及 orders 别名，不含商品别名 p
        let order_cond = order_scope_cond(3, 4, 5);

        // 商品销量/销售额/支付订单数
        let paid_rows: Vec<(i64, i64, i64, i64)> = sqlx::query_as(&format!(
            "SELECT oi.spu_id, COALESCE(SUM(oi.qty), 0)::bigint, \
                    COALESCE(SUM(oi.paid_amount), 0)::bigint, COUNT(DISTINCT o.id)::bigint \
             FROM orders o JOIN order_item oi ON oi.order_id = o.id JOIN product p ON p.id = oi.spu_id \
             WHERE o.paid_at IS NOT NULL AND o.paid_at >= $1 AND o.paid_at < $2 AND {cond} \
             GROUP BY oi.spu_id"
        ))
        .bind(start_ts)
        .bind(end_ts)
        .bind(kind)
        .bind(&cats)
        .bind(op)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;

        let order_user_rows: Vec<(i64, i64)> = sqlx::query_as(&format!(
            "SELECT oi.spu_id, COUNT(DISTINCT o.user_id)::bigint \
             FROM orders o JOIN order_item oi ON oi.order_id = o.id JOIN product p ON p.id = oi.spu_id \
             WHERE o.created_at >= $1 AND o.created_at < $2 AND {cond} \
             GROUP BY oi.spu_id"
        ))
        .bind(start_ts)
        .bind(end_ts)
        .bind(kind)
        .bind(&cats)
        .bind(op)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;

        // 售后退款按明细归属商品
        let mut refund_map: BTreeMap<i64, (i64, i64)> = BTreeMap::new();
        let after_sale_rows: Vec<(i64, i64, i64)> = sqlx::query_as(&format!(
            "SELECT oi.spu_id, COALESCE(SUM(asi.refund_amount), 0)::bigint, COALESCE(SUM(asi.qty), 0)::bigint \
             FROM refund r \
             JOIN after_sale_item asi ON asi.after_sale_id = r.after_sale_id \
             JOIN order_item oi ON oi.id = asi.order_item_id \
             JOIN orders o ON o.id = r.order_id \
             JOIN product p ON p.id = oi.spu_id \
             WHERE r.status = 'success' AND r.after_sale_id IS NOT NULL \
               AND r.refunded_at >= $1 AND r.refunded_at < $2 AND {cond} \
             GROUP BY oi.spu_id"
        ))
        .bind(start_ts)
        .bind(end_ts)
        .bind(kind)
        .bind(&cats)
        .bind(op)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        for (spu_id, amount, qty) in after_sale_rows {
            refund_map.insert(spu_id, (amount, qty));
        }

        // 整单取消/异常退款（无售后明细）按订单明细实付占比分摊
        let whole_refunds: Vec<(i64, i64, i64)> = sqlx::query_as(&format!(
            "SELECT r.id, r.order_id, r.amount::bigint \
             FROM refund r JOIN orders o ON o.id = r.order_id \
             WHERE r.status = 'success' AND r.after_sale_id IS NULL \
               AND r.refunded_at >= $1 AND r.refunded_at < $2 AND {order_cond}"
        ))
        .bind(start_ts)
        .bind(end_ts)
        .bind(kind)
        .bind(&cats)
        .bind(op)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        if !whole_refunds.is_empty() {
            let order_ids: Vec<i64> = whole_refunds.iter().map(|row| row.1).collect();
            let items: Vec<(i64, i64, i64, i64)> = sqlx::query_as(
                "SELECT order_id, spu_id, paid_amount::bigint, qty::bigint FROM order_item WHERE order_id = ANY($1) ORDER BY id",
            )
            .bind(&order_ids)
            .fetch_all(&self.pool)
            .await
            .map_err(Self::db_error)?;
            let mut by_order: HashMap<i64, Vec<(i64, i64, i64)>> = HashMap::new();
            for (order_id, spu_id, paid_amount, qty) in items {
                by_order
                    .entry(order_id)
                    .or_default()
                    .push((spu_id, paid_amount, qty));
            }
            for (_refund_id, order_id, amount) in whole_refunds {
                let Some(items) = by_order.get(&order_id) else {
                    continue;
                };
                let weights: Vec<i64> = items.iter().map(|item| item.1.max(0)).collect();
                let amount_parts = allocate_proportional(amount, &weights);
                let total_paid: i64 = items.iter().map(|item| item.1.max(0)).sum();
                let total_qty: i64 = items.iter().map(|item| item.2.max(0)).sum();
                let target_qty = if total_paid > 0 && amount >= total_paid {
                    total_qty
                } else if total_paid > 0 {
                    round_div(amount as i128 * total_qty as i128, total_paid as i128) as i64
                } else {
                    0
                };
                let qty_weights: Vec<i64> = items.iter().map(|item| item.2.max(0)).collect();
                let qty_parts = allocate_proportional(target_qty, &qty_weights);
                for (index, (spu_id, _, _)) in items.iter().enumerate() {
                    let entry = refund_map.entry(*spu_id).or_insert((0, 0));
                    entry.0 += amount_parts[index];
                    entry.1 += qty_parts[index];
                }
            }
        }

        let mut goods_map: BTreeMap<i64, DayGoodsRow> = BTreeMap::new();
        let mut goods_ids: HashSet<i64> = HashSet::new();
        for (spu_id, qty, amount, paid_orders) in paid_rows {
            goods_ids.insert(spu_id);
            let entry = goods_map.entry(spu_id).or_default();
            entry.goods_id = spu_id;
            entry.sales_qty = qty;
            entry.sales_amount = amount;
            entry.paid_orders = paid_orders;
        }
        for (spu_id, users) in order_user_rows {
            goods_ids.insert(spu_id);
            let entry = goods_map.entry(spu_id).or_default();
            entry.goods_id = spu_id;
            entry.order_users = users;
        }
        for (spu_id, (amount, qty)) in refund_map {
            goods_ids.insert(spu_id);
            let entry = goods_map.entry(spu_id).or_default();
            entry.goods_id = spu_id;
            entry.refund_amount += amount;
            entry.refund_qty += qty;
        }

        if !goods_ids.is_empty() {
            let ids: Vec<i64> = goods_ids.iter().copied().collect();
            let info_rows: Vec<ProductInfoRow> = sqlx::query_as(
                "SELECT p.id, p.name, p.spu_code, p.category_id, c.name AS category_name \
                 FROM product p LEFT JOIN category c ON c.id = p.category_id \
                 WHERE p.id = ANY($1)",
            )
            .bind(&ids)
            .fetch_all(&self.pool)
            .await
            .map_err(Self::db_error)?;
            let info_map: HashMap<i64, ProductInfoRow> =
                info_rows.into_iter().map(|row| (row.id, row)).collect();
            for (spu_id, entry) in goods_map.iter_mut() {
                if let Some(info) = info_map.get(spu_id) {
                    entry.name = info.name.clone();
                    entry.spu_code = info.spu_code.clone();
                    entry.category_id = info.category_id;
                    entry.category_name = info.category_name.clone();
                } else {
                    entry.name = format!("#{spu_id}");
                }
            }
        }

        // 分类日汇总（按商品所属末级分类聚合，一级分类在查询时汇总子分类，不重复计算）
        let mut category_map: BTreeMap<i64, DayCategoryRow> = BTreeMap::new();
        for goods in goods_map.values() {
            if let Some(category_id) = goods.category_id {
                let entry = category_map
                    .entry(category_id)
                    .or_insert_with(|| DayCategoryRow {
                        category_id,
                        ..DayCategoryRow::default()
                    });
                entry.sales_qty += goods.sales_qty;
                entry.sales_amount += goods.sales_amount;
                entry.refund_amount += goods.refund_amount;
                entry.refund_qty += goods.refund_qty;
                entry.order_users += goods.order_users;
                entry.paid_orders += goods.paid_orders;
            }
        }
        day.goods = goods_map.into_values().collect();
        day.categories = category_map.into_values().collect();

        // 分销员日汇总（与 04 余额口径一致）
        let distributor_rows: Vec<DistributorAggRow> = sqlx::query_as(&format!(
            "WITH led AS ( \
                 SELECT l.distributor_id, l.level, l.order_no, \
                        SUM(CASE WHEN l.status = 'settled' THEN l.amount - l.offset_amount \
                                 WHEN l.status = 'pending' THEN l.amount - l.reversed_amount \
                                 ELSE 0 END)::bigint AS commission, \
                        SUM(CASE WHEN l.status = 'settled' THEN l.amount - l.offset_amount ELSE 0 END)::bigint AS settled_amount, \
                        SUM(CASE WHEN l.status = 'offset' THEN l.pending_offset ELSE 0 END)::bigint AS pending_offset, \
                        SUM(CASE WHEN l.status = 'pending' THEN l.amount - l.reversed_amount ELSE 0 END)::bigint AS pending_amount, \
                        SUM(l.reversed_amount + l.pending_offset)::bigint AS reversal_amount \
                 FROM commission_ledger l JOIN orders o ON o.order_no = l.order_no \
                 WHERE l.created_at >= $1 AND l.created_at < $2 AND {order_cond} \
                 GROUP BY l.distributor_id, l.level, l.order_no \
             ) \
             SELECT led.distributor_id, led.level::int, \
                    COALESCE(SUM(led.commission), 0)::bigint, COUNT(*)::bigint, \
                    COALESCE(SUM(led.settled_amount), 0)::bigint, \
                    COALESCE(SUM(led.pending_offset), 0)::bigint, \
                    COALESCE(SUM(led.pending_amount), 0)::bigint, \
                    COALESCE(SUM(led.reversal_amount), 0)::bigint, \
                    COALESCE(SUM(o2.pay_amount), 0)::bigint \
             FROM led JOIN orders o2 ON o2.order_no = led.order_no \
             GROUP BY led.distributor_id, led.level"
        ))
        .bind(start_ts)
        .bind(end_ts)
        .bind(kind)
        .bind(&cats)
        .bind(op)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        day.distributors = distributor_rows
            .into_iter()
            .map(
                |(
                    distributor_id,
                    level,
                    commission,
                    orders,
                    settled_amount,
                    pending_offset,
                    pending_amount,
                    reversal_amount,
                    gmv,
                )| {
                    DayDistributorRow {
                        distributor_id,
                        level,
                        commission,
                        orders,
                        settled_amount,
                        pending_offset,
                        pending_amount,
                        reversal_amount,
                        gmv,
                    }
                },
            )
            .collect();
        Ok(())
    }

    pub(crate) async fn stock_out_between(
        &self,
        start_ts: DateTime<Utc>,
        end_ts: DateTime<Utc>,
        scope: &ScopeFilter,
    ) -> Result<i64, AppError> {
        let binds = ScopeBinds { scope };
        let value: i64 = match scope.kind {
            DataScopeKind::All => sqlx::query_scalar(
                "SELECT COALESCE(SUM(-change_qty), 0)::bigint FROM inventory_ledger \
                     WHERE biz_type IN ('out', 'deduct') AND change_qty < 0 \
                       AND created_at >= $1 AND created_at < $2",
            )
            .bind(start_ts)
            .bind(end_ts)
            .fetch_one(&self.pool)
            .await
            .map_err(Self::db_error)?,
            DataScopeKind::Category => {
                if binds.cats().is_empty() {
                    0
                } else {
                    sqlx::query_scalar(
                        "SELECT COALESCE(SUM(-l.change_qty), 0)::bigint \
                         FROM inventory_ledger l JOIN sku s ON s.id = l.sku_id JOIN product p ON p.id = s.product_id \
                         WHERE l.biz_type IN ('out', 'deduct') AND l.change_qty < 0 \
                           AND l.created_at >= $1 AND l.created_at < $2 AND p.category_id = ANY($3::bigint[])",
                    )
                    .bind(start_ts)
                    .bind(end_ts)
                    .bind(binds.cats())
                    .fetch_one(&self.pool)
                    .await
                    .map_err(Self::db_error)?
                }
            }
            DataScopeKind::SelfOnly => 0,
        };
        Ok(value)
    }

    pub(crate) async fn stock_total_at(
        &self,
        ts: DateTime<Utc>,
        scope: &ScopeFilter,
    ) -> Result<i64, AppError> {
        let binds = ScopeBinds { scope };
        let value: i64 = match scope.kind {
            DataScopeKind::All => sqlx::query_scalar(
                "SELECT COALESCE(SUM(on_hand_after), 0)::bigint FROM ( \
                        SELECT DISTINCT ON (sku_id) on_hand_after FROM inventory_ledger \
                        WHERE created_at < $1 ORDER BY sku_id, id DESC \
                     ) t",
            )
            .bind(ts)
            .fetch_one(&self.pool)
            .await
            .map_err(Self::db_error)?,
            DataScopeKind::Category => {
                if binds.cats().is_empty() {
                    0
                } else {
                    sqlx::query_scalar(
                        "SELECT COALESCE(SUM(on_hand_after), 0)::bigint FROM ( \
                            SELECT DISTINCT ON (l.sku_id) l.on_hand_after \
                            FROM inventory_ledger l JOIN sku s ON s.id = l.sku_id JOIN product p ON p.id = s.product_id \
                            WHERE l.created_at < $1 AND p.category_id = ANY($2::bigint[]) \
                            ORDER BY l.sku_id, l.id DESC \
                         ) t",
                    )
                    .bind(ts)
                    .bind(binds.cats())
                    .fetch_one(&self.pool)
                    .await
                    .map_err(Self::db_error)?
                }
            }
            DataScopeKind::SelfOnly => 0,
        };
        Ok(value)
    }

    pub(crate) async fn load_platform_status(
        &self,
        now: DateTime<Utc>,
    ) -> Result<PlatformStatus, AppError> {
        let expected_date = expected_latest_stat_date(now);
        let last_batch: Option<BatchRow> = sqlx::query_as(
            "SELECT batch_no, stat_date, status, attempts, error_message, cal_version, \
                    started_at, finished_at, updated_at \
             FROM stat_etl_batch WHERE status = 'success' ORDER BY stat_date DESC LIMIT 1",
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let expected_batch: Option<BatchRow> = sqlx::query_as(
            "SELECT batch_no, stat_date, status, attempts, error_message, cal_version, \
                    started_at, finished_at, updated_at \
             FROM stat_etl_batch WHERE stat_date = $1 LIMIT 1",
        )
        .bind(expected_date)
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let data_updated_to = last_batch
            .as_ref()
            .and_then(|row| row.finished_at.or(Some(row.updated_at)));
        let last_stat_date_label = last_batch
            .as_ref()
            .map(|row| row.stat_date.to_string())
            .unwrap_or_else(|| "无".to_string());
        let (delayed, retry_count, batch_status, batch_error, delay_message) =
            match expected_batch.as_ref() {
                Some(row) if row.status == "failed" => (
                    true,
                    row.attempts as i64,
                    "failed".to_string(),
                    row.error_message.clone(),
                    Some(format!(
                        "跑批延迟：{} 数据尚未完成汇总（已重试 {} 次），保留上一版汇总值，数据更新至 {}（批次时间 {}）",
                        expected_date,
                        row.attempts,
                        last_stat_date_label,
                        data_updated_to
                            .map(shanghai_time_label)
                            .unwrap_or_else(|| "无".to_string())
                    )),
                ),
                Some(row) if row.status == "running" => (
                    false,
                    row.attempts as i64,
                    "running".to_string(),
                    None,
                    None,
                ),
                Some(row) if row.status == "success" => {
                    (false, row.attempts as i64, "success".to_string(), None, None)
                }
                Some(_) => (false, 0, "missing".to_string(), None, None),
                None => {
                    let has_earlier = last_batch
                        .as_ref()
                        .map(|row| row.stat_date < expected_date)
                        .unwrap_or(false);
                    if has_earlier {
                        (
                            true,
                            0,
                            "missing".to_string(),
                            None,
                            Some(format!(
                                "跑批延迟：{} 数据尚未汇总，保留上一版汇总值，数据更新至 {}（批次时间 {}）",
                                expected_date,
                                last_stat_date_label,
                                data_updated_to
                                    .map(shanghai_time_label)
                                    .unwrap_or_else(|| "无".to_string())
                            )),
                        )
                    } else {
                        (false, 0, "none".to_string(), None, None)
                    }
                }
            };
        Ok(PlatformStatus {
            last_batch,
            data_updated_to,
            delayed,
            retry_count,
            delay_message,
            batch_status,
            batch_error,
        })
    }

    pub(crate) async fn build_freshness(
        &self,
        start: NaiveDate,
        end: NaiveDate,
        scope: &ScopeFilter,
        now: DateTime<Utc>,
        cache_hit: bool,
        cache_refreshed_at: Option<DateTime<Utc>>,
    ) -> Result<FreshnessView, AppError> {
        let today = shanghai_today(now);
        let platform = self.load_platform_status(now).await?;
        let (missing_dates, archived_dates, mut cal_versions) =
            self.range_meta_dates(start, end, today, scope).await?;
        let includes_today = start <= today && end >= today;
        let live_or_scoped = !matches!(scope.kind, DataScopeKind::All) || includes_today;
        if live_or_scoped {
            cal_versions.insert(self.cal_version.clone());
        }
        if cal_versions.is_empty() {
            cal_versions.insert(self.cal_version.clone());
        }
        let cal_versions: Vec<String> = cal_versions.into_iter().collect();
        let legacy_cal_version = cal_versions.iter().any(|value| value != &self.cal_version);
        let partial_missing = !missing_dates.is_empty();
        let reconciliation = self.load_reconciliation(Some(start), Some(end)).await?;
        let (status, status_label, cache_mode) = if platform.delayed {
            (
                "delayed".to_string(),
                "数据延迟".to_string(),
                if includes_today {
                    "live_cache"
                } else {
                    "summary"
                }
                .to_string(),
            )
        } else if matches!(scope.kind, DataScopeKind::All) {
            if includes_today && start == today && end == today {
                (
                    "today_cache".to_string(),
                    "实时缓存".to_string(),
                    "live_cache".to_string(),
                )
            } else if includes_today {
                (
                    "mixed".to_string(),
                    "实时缓存".to_string(),
                    "mixed".to_string(),
                )
            } else if start > today {
                (
                    "summary".to_string(),
                    "暂无数据".to_string(),
                    "summary".to_string(),
                )
            } else {
                let label = match platform
                    .last_batch
                    .as_ref()
                    .map(|row| row.batch_no.as_str())
                {
                    Some(batch_no) => format!("已汇总 · 批次 {batch_no}"),
                    None => "已汇总".to_string(),
                };
                ("summary".to_string(), label, "summary".to_string())
            }
        } else {
            (
                "summary".to_string(),
                if includes_today {
                    "实时缓存".to_string()
                } else {
                    "授权范围实时汇总".to_string()
                },
                "scoped_live".to_string(),
            )
        };
        let missing_notice = if partial_missing {
            Some(format!(
                "部分数据缺失：区间内 {} 天未完成 T+1 汇总（{}）",
                missing_dates.len(),
                missing_dates
                    .iter()
                    .take(5)
                    .map(|date| date.to_string())
                    .collect::<Vec<_>>()
                    .join("、")
            ))
        } else {
            None
        };
        let message = platform
            .delay_message
            .clone()
            .or_else(|| missing_notice.clone());
        Ok(FreshnessView {
            status,
            status_label,
            cache_mode,
            data_updated_to: platform.data_updated_to,
            data_updated_to_label: platform.data_updated_to.map(shanghai_time_label),
            batch_no: platform.last_batch.as_ref().map(|row| row.batch_no.clone()),
            batch_date: platform.last_batch.as_ref().map(|row| row.stat_date),
            delayed: platform.delayed,
            retry_count: platform.retry_count,
            delay_message: platform.delay_message.clone(),
            partial_missing,
            missing_dates,
            missing_notice,
            archived: !archived_dates.is_empty(),
            archived_dates,
            cal_version: self.cal_version.clone(),
            cal_versions,
            legacy_cal_version,
            cache: CacheView {
                hit: cache_hit,
                ttl_seconds: CACHE_TTL_SECONDS,
                refreshed_at: cache_refreshed_at,
            },
            reconciliation_alerted: reconciliation.alerted,
            reconciliation_message: reconciliation.message.clone(),
            message,
        })
    }

    pub(crate) async fn range_meta_dates(
        &self,
        start: NaiveDate,
        end: NaiveDate,
        today: NaiveDate,
        scope: &ScopeFilter,
    ) -> Result<(Vec<NaiveDate>, Vec<NaiveDate>, BTreeSet<String>), AppError> {
        let mut cal_versions = BTreeSet::new();
        if !matches!(scope.kind, DataScopeKind::All) {
            return Ok((Vec::new(), Vec::new(), cal_versions));
        }
        let rows: Vec<(NaiveDate, Option<DateTime<Utc>>, String)> = sqlx::query_as(
            "SELECT stat_date, archived_at, cal_version FROM stat_daily \
             WHERE stat_date >= $1 AND stat_date <= $2 ORDER BY stat_date",
        )
        .bind(start)
        .bind(end)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let present: HashSet<NaiveDate> = rows.iter().map(|row| row.0).collect();
        for row in &rows {
            cal_versions.insert(row.2.clone());
        }
        let mut archived_dates = Vec::new();
        for row in &rows {
            if row.1.is_some() {
                archived_dates.push(row.0);
            }
        }
        let mut missing_dates = Vec::new();
        let cutoff = if end < today {
            end
        } else {
            today - Duration::days(1)
        };
        let mut cursor = start;
        while cursor <= cutoff {
            if !present.contains(&cursor) {
                missing_dates.push(cursor);
            }
            cursor += Duration::days(1);
        }
        Ok((missing_dates, archived_dates, cal_versions))
    }

    pub(crate) async fn load_reconciliation(
        &self,
        start: Option<NaiveDate>,
        end: Option<NaiveDate>,
    ) -> Result<ReconciliationView, AppError> {
        let row: Option<ReconciliationRow> = match (start, end) {
            (Some(start), Some(end)) => sqlx::query_as(
                "SELECT id, stat_date, alerted, threshold_bps, max_diff_bps, detail, created_at \
                     FROM stat_reconciliation WHERE stat_date >= $1 AND stat_date <= $2 \
                     ORDER BY stat_date DESC, id DESC LIMIT 1",
            )
            .bind(start)
            .bind(end)
            .fetch_optional(&self.pool)
            .await
            .map_err(Self::db_error)?,
            _ => sqlx::query_as(
                "SELECT id, stat_date, alerted, threshold_bps, max_diff_bps, detail, created_at \
                     FROM stat_reconciliation ORDER BY stat_date DESC, id DESC LIMIT 1",
            )
            .fetch_optional(&self.pool)
            .await
            .map_err(Self::db_error)?,
        };
        let Some(row) = row else {
            return Ok(ReconciliationView {
                alerted: false,
                threshold_bps: RECONCILE_THRESHOLD_BPS,
                max_diff_bps: 0,
                stat_date: None,
                items: Vec::new(),
                message: None,
            });
        };
        let items: Vec<ReconciliationItem> =
            serde_json::from_value(row.detail.clone()).unwrap_or_default();
        let message = if row.alerted {
            Some(format!(
                "口径差异告警：{} 汇总与业务明细最大差异 {:.2}% 超过阈值 {:.2}%，请核对数据源",
                row.stat_date,
                row.max_diff_bps as f64 / 100.0,
                row.threshold_bps as f64 / 100.0
            ))
        } else {
            None
        };
        Ok(ReconciliationView {
            alerted: row.alerted,
            threshold_bps: row.threshold_bps as i64,
            max_diff_bps: row.max_diff_bps as i64,
            stat_date: Some(row.stat_date),
            items,
            message,
        })
    }

    /// 汇总区间（可含今日）的日指标；过去日期读 stat_daily，今日实时，非全部范围逐日实时聚合。
    pub(crate) async fn collect_range_days(
        &self,
        start: NaiveDate,
        end: NaiveDate,
        scope: &ScopeFilter,
        today: NaiveDate,
    ) -> Result<BTreeMap<NaiveDate, DayCollect>, AppError> {
        let mut days: BTreeMap<NaiveDate, DayCollect> = BTreeMap::new();
        let mut cursor = start;
        while cursor <= end {
            days.insert(cursor, DayCollect::default());
            cursor += Duration::days(1);
        }
        if matches!(scope.kind, DataScopeKind::All) {
            let past_end = if end < today {
                end
            } else {
                today - Duration::days(1)
            };
            if start <= past_end {
                let rows: Vec<StatDailyRow> = sqlx::query_as(
                    "SELECT stat_date, gmv, paid_orders, refund_amount, refund_orders, new_users, \
                            order_users, commission_l1, commission_l2, commission_settled, \
                            commission_pending, commission_reversal, stock_out_qty, stock_avg, \
                            stock_begin, stock_end, batch_no, cal_version, archived_at, updated_at \
                     FROM stat_daily WHERE stat_date >= $1 AND stat_date <= $2 ORDER BY stat_date",
                )
                .bind(start)
                .bind(past_end)
                .fetch_all(&self.pool)
                .await
                .map_err(Self::db_error)?;
                for row in rows {
                    if let Some(day) = days.get_mut(&row.stat_date) {
                        day.apply_stat(&row);
                    }
                }
                let mut cursor = start;
                while cursor <= past_end {
                    if let Some(day) = days.get_mut(&cursor) {
                        if !day.has_stat {
                            day.missing = true;
                        }
                    }
                    cursor += Duration::days(1);
                }
            }
            if end >= today && start <= today {
                let live = self.compute_day_live(today, scope).await?;
                if let Some(day) = days.get_mut(&today) {
                    day.apply_live(&live, &self.cal_version);
                }
            }
        } else {
            let live_end = if end < today { end } else { today };
            let mut cursor = start;
            while cursor <= live_end {
                let live = self.compute_day_live(cursor, scope).await?;
                if let Some(day) = days.get_mut(&cursor) {
                    day.apply_live(&live, &self.cal_version);
                }
                cursor += Duration::days(1);
            }
        }
        Ok(days)
    }

    // ---------------- 总览 ----------------

    pub async fn admin_overview(
        &self,
        actor: &AdminAnalyticsActor,
        meta: &RequestMeta,
        query: RangeQuery,
    ) -> Result<OverviewResponse, AppError> {
        self.require_read(actor, meta, "analytics.overview").await?;
        let scope = self
            .authorize_scope(actor, query.scope.as_deref(), meta, "analytics.overview")
            .await?;
        let now = self.now();
        let today = shanghai_today(now);
        let start = parse_date_param(query.start.as_deref(), "start", today)?;
        let end = parse_date_param(query.end.as_deref(), "end", today)?;
        validate_range(start, end)?;
        let compare_enabled = query
            .compare
            .as_deref()
            .map(|value| !matches!(value.trim(), "none" | "false" | "0"))
            .unwrap_or(true);
        let includes_today = start <= today && end >= today;
        let cache_key = if includes_today {
            Some(format!(
                "anl:overview:{}:{}:{}:{}:{}:{}:{}",
                self.cal_version,
                start,
                end,
                scope.kind.as_str(),
                scope
                    .category_ids
                    .iter()
                    .map(i64::to_string)
                    .collect::<Vec<_>>()
                    .join(","),
                scope.operator_id.unwrap_or(0),
                compare_enabled
            ))
        } else {
            None
        };
        if let Some(key) = cache_key.as_ref() {
            if let Some(mut cached) = self.cache_get::<OverviewResponse>(key).await {
                cached.freshness.cache.hit = true;
                return Ok(cached);
            }
        }
        // 2-4：同键在途请求合并。合并键含 actor；cache key / TTL / 降级口径保持不变。
        let origin = || async {
            let result = if self.query_timeout_ms == 0 {
                Err(())
            } else {
                tokio::time::timeout(
                    std::time::Duration::from_millis(self.query_timeout_ms),
                    self.compute_overview_inner(
                        start,
                        end,
                        &scope,
                        compare_enabled,
                        now,
                        today,
                        false,
                        None,
                    ),
                )
                .await
                .map_err(|_| ())
                .and_then(|res| {
                    res.map_err(|err| {
                        tracing::error!(error = %err, "analytics overview failed");
                    })
                })
            };
            match result {
                Ok(response) => {
                    if let Some(key) = cache_key.as_ref() {
                        self.cache_set(key, &response).await;
                    }
                    Ok(response)
                }
                Err(()) => self.degraded_overview(start, end, &scope, now, today).await,
            }
        };
        let outcome: Result<OverviewResponse, AppError> =
            match merge_key_for(cache_key.as_deref(), actor) {
                Some(merge_key) => {
                    coalesce(&self.flights, &merge_key, self.wait_timeout(), origin).await
                }
                None => origin().await,
            };
        outcome
    }

    async fn degraded_overview(
        &self,
        start: NaiveDate,
        end: NaiveDate,
        scope: &ScopeFilter,
        now: DateTime<Utc>,
        today: NaiveDate,
    ) -> Result<OverviewResponse, AppError> {
        let freshness = self
            .build_freshness(start, end, scope, now, false, None)
            .await?;
        let (scope_kind, scope_label, scope_locked, scope_categories) =
            Self::scope_response_fields(scope);
        let days = (end - start).num_days() + 1;
        let empty_metrics = OverviewMetrics {
            gmv: None,
            paid_orders: None,
            avg_order_amount: None,
            refund_amount: None,
            refund_rate_bps: None,
            refund_orders: None,
            net_gmv: None,
            new_users: None,
            order_users: None,
            conversion_rate_bps: None,
            commission_l1: None,
            commission_l2: None,
            commission_total: None,
            commission_settled: None,
            commission_pending: None,
            commission_reversal: None,
        };
        let period_end = if end < today { end } else { today };
        let period_start = if period_end - Duration::days(STOCK_TURNOVER_DAYS - 1)
            < NaiveDate::from_ymd_opt(1970, 1, 1).unwrap()
        {
            NaiveDate::from_ymd_opt(1970, 1, 1).unwrap()
        } else {
            period_end - Duration::days(STOCK_TURNOVER_DAYS - 1)
        };
        Ok(OverviewResponse {
            scope: scope_kind,
            scope_label,
            scope_locked,
            scope_category_ids: scope_categories,
            range: RangeView { start, end, days },
            compare_range: None,
            metrics: empty_metrics,
            comparison: None,
            trend: Vec::new(),
            stock_turnover: StockTurnoverView {
                available: false,
                period_days: STOCK_TURNOVER_DAYS,
                start: period_start,
                end: period_end,
                out_qty: 0,
                begin_stock: 0,
                end_stock: 0,
                avg_stock: 0,
                turnover_ratio_bps: None,
                turnover_days_bps: None,
                label: format!("近 {STOCK_TURNOVER_DAYS} 天"),
                source: "degraded".to_string(),
            },
            freshness,
            reconciliation: self.load_reconciliation(Some(start), Some(end)).await?,
            empty: true,
            degraded: true,
            degradation_tip: Some(format!(
                "查询耗时超过 {} 秒，已降级为简化结果，请收窄时间范围后重试",
                self.query_timeout_ms as f64 / 1000.0
            )),
            cal_version: self.cal_version.clone(),
            cal_versions: vec![self.cal_version.clone()],
            legacy_cal_version: false,
            definitions: metric_definitions(),
            generated_at: now,
        })
    }

    #[allow(clippy::too_many_arguments)]
    async fn compute_overview_inner(
        &self,
        start: NaiveDate,
        end: NaiveDate,
        scope: &ScopeFilter,
        compare_enabled: bool,
        now: DateTime<Utc>,
        today: NaiveDate,
        cache_hit: bool,
        cache_refreshed_at: Option<DateTime<Utc>>,
    ) -> Result<OverviewResponse, AppError> {
        self.probe_compute();
        let freshness = self
            .build_freshness(
                start,
                end,
                scope,
                now,
                cache_hit,
                cache_refreshed_at.or(Some(now)),
            )
            .await?;
        let days = self.collect_range_days(start, end, scope, today).await?;
        let (scope_kind, scope_label, scope_locked, scope_categories) =
            Self::scope_response_fields(scope);
        let missing_set: HashSet<NaiveDate> = freshness.missing_dates.iter().copied().collect();
        let archived_set: HashSet<NaiveDate> = freshness.archived_dates.iter().copied().collect();

        let mut totals = Totals::default();
        let mut trend = Vec::with_capacity(days.len());
        for (date, day) in &days {
            if day.has_data() {
                totals.add(day);
            }
            let archived = day.archived || archived_set.contains(date);
            let has_data = day.has_data();
            trend.push(TrendPoint {
                date: *date,
                gmv: if has_data { Some(day.gmv) } else { None },
                refund_amount: if has_data {
                    Some(day.refund_amount)
                } else {
                    None
                },
                net_gmv: if has_data {
                    Some(day.gmv - day.refund_amount)
                } else {
                    None
                },
                paid_orders: if has_data {
                    Some(day.paid_orders)
                } else {
                    None
                },
                refund_orders: if has_data {
                    Some(day.refund_orders)
                } else {
                    None
                },
                new_users: if has_data { Some(day.new_users) } else { None },
                has_data,
                missing: missing_set.contains(date) || day.missing,
                archived,
                cal_version: day.cal_version.clone(),
                batch_no: day.batch_no.clone(),
            });
        }
        let empty = !totals.has_data();
        let metrics = totals.to_metrics(empty);

        let (compare_range, comparison) = if compare_enabled {
            let length = (end - start).num_days() + 1;
            let prev_end = start - Duration::days(1);
            let prev_start = prev_end - Duration::days(length - 1);
            let prev_days = self
                .collect_range_days(prev_start, prev_end, scope, today)
                .await?;
            let mut prev_totals = Totals::default();
            for day in prev_days.values() {
                if day.has_data() {
                    prev_totals.add(day);
                }
            }
            let prev_empty = !prev_totals.has_data();
            let prev_metrics = prev_totals.to_metrics(prev_empty);
            let comparison = OverviewComparison {
                gmv: MetricCompare::amount(metrics.gmv, prev_metrics.gmv),
                paid_orders: MetricCompare::amount(metrics.paid_orders, prev_metrics.paid_orders),
                avg_order_amount: MetricCompare::amount(
                    metrics.avg_order_amount,
                    prev_metrics.avg_order_amount,
                ),
                net_gmv: MetricCompare::amount(metrics.net_gmv, prev_metrics.net_gmv),
                refund_amount: MetricCompare::amount(
                    metrics.refund_amount,
                    prev_metrics.refund_amount,
                ),
                refund_rate: MetricCompare::rate(
                    metrics.refund_rate_bps,
                    prev_metrics.refund_rate_bps,
                ),
                new_users: MetricCompare::amount(metrics.new_users, prev_metrics.new_users),
                conversion_rate: MetricCompare::rate(
                    metrics.conversion_rate_bps,
                    prev_metrics.conversion_rate_bps,
                ),
                commission_total: MetricCompare::amount(
                    metrics.commission_total,
                    prev_metrics.commission_total,
                ),
            };
            (
                Some(RangeView {
                    start: prev_start,
                    end: prev_end,
                    days: length,
                }),
                Some(comparison),
            )
        } else {
            (None, None)
        };

        let stock_turnover = self.compute_stock_turnover(end, today, scope).await?;
        let reconciliation = self.load_reconciliation(Some(start), Some(end)).await?;
        let cal_versions = freshness.cal_versions.clone();
        let legacy_cal_version = freshness.legacy_cal_version;
        Ok(OverviewResponse {
            scope: scope_kind,
            scope_label,
            scope_locked,
            scope_category_ids: scope_categories,
            range: RangeView {
                start,
                end,
                days: (end - start).num_days() + 1,
            },
            compare_range,
            metrics,
            comparison,
            trend,
            stock_turnover,
            freshness,
            reconciliation,
            empty,
            degraded: false,
            degradation_tip: None,
            cal_version: self.cal_version.clone(),
            cal_versions,
            legacy_cal_version,
            definitions: metric_definitions(),
            generated_at: now,
        })
    }

    pub(crate) async fn compute_stock_turnover(
        &self,
        end: NaiveDate,
        today: NaiveDate,
        scope: &ScopeFilter,
    ) -> Result<StockTurnoverView, AppError> {
        let period_end = if end < today { end } else { today };
        let earliest = NaiveDate::from_ymd_opt(1970, 1, 1).unwrap();
        let raw_start = period_end - Duration::days(STOCK_TURNOVER_DAYS - 1);
        let period_start = if raw_start < earliest {
            earliest
        } else {
            raw_start
        };
        let period_days = (period_end - period_start).num_days() + 1;
        let label = format!("近 {period_days} 天");
        if matches!(scope.kind, DataScopeKind::SelfOnly) {
            return Ok(StockTurnoverView {
                available: false,
                period_days,
                start: period_start,
                end: period_end,
                out_qty: 0,
                begin_stock: 0,
                end_stock: 0,
                avg_stock: 0,
                turnover_ratio_bps: None,
                turnover_days_bps: None,
                label,
                source: "unavailable_for_self_scope".to_string(),
            });
        }
        let mut out_qty = 0i64;
        let mut begin_stock = 0i64;
        let mut end_stock = 0i64;
        let mut source = "inventory_ledger".to_string();
        let (start_ts, _) = day_bounds_utc(period_start);
        let (_, end_ts) = day_bounds_utc(period_end);
        if matches!(scope.kind, DataScopeKind::All) && period_end < today {
            let rows: Vec<StatDailyRow> = sqlx::query_as(
                "SELECT stat_date, gmv, paid_orders, refund_amount, refund_orders, new_users, \
                        order_users, commission_l1, commission_l2, commission_settled, \
                        commission_pending, commission_reversal, stock_out_qty, stock_avg, \
                        stock_begin, stock_end, batch_no, cal_version, archived_at, updated_at \
                 FROM stat_daily WHERE stat_date >= $1 AND stat_date <= $2 ORDER BY stat_date",
            )
            .bind(period_start)
            .bind(period_end)
            .fetch_all(&self.pool)
            .await
            .map_err(Self::db_error)?;
            if !rows.is_empty() {
                source = "stat_daily".to_string();
                out_qty = rows.iter().map(|row| row.stock_out_qty).sum();
                let first = rows.first().expect("rows non-empty");
                let last = rows.last().expect("rows non-empty");
                begin_stock = if first.stock_begin > 0 {
                    first.stock_begin
                } else {
                    first.stock_avg
                };
                end_stock = if last.stock_end > 0 {
                    last.stock_end
                } else {
                    last.stock_avg
                };
            }
        }
        if source == "inventory_ledger" {
            out_qty = self.stock_out_between(start_ts, end_ts, scope).await?;
            begin_stock = self.stock_total_at(start_ts, scope).await?;
            end_stock = self.stock_total_at(end_ts, scope).await?;
        }
        let avg_stock = round_div(begin_stock as i128 + end_stock as i128, 2) as i64;
        let ratio = if avg_stock > 0 {
            ratio_bps(out_qty, avg_stock)
        } else {
            None
        };
        let days_bps = if out_qty > 0 && avg_stock > 0 {
            Some(round_div(
                period_days as i128 * avg_stock as i128 * 10_000,
                out_qty as i128,
            ) as i64)
        } else {
            None
        };
        Ok(StockTurnoverView {
            available: true,
            period_days,
            start: period_start,
            end: period_end,
            out_qty,
            begin_stock,
            end_stock,
            avg_stock,
            turnover_ratio_bps: ratio,
            turnover_days_bps: days_bps,
            label,
            source,
        })
    }

    // ---------------- 元信息 ----------------

    pub async fn admin_meta(
        &self,
        actor: &AdminAnalyticsActor,
        meta: &RequestMeta,
        query: RangeQuery,
    ) -> Result<MetaResponse, AppError> {
        self.require_read(actor, meta, "analytics.meta").await?;
        let scope = self
            .authorize_scope(actor, query.scope.as_deref(), meta, "analytics.meta")
            .await?;
        let now = self.now();
        let today = shanghai_today(now);
        let start = parse_date_param(query.start.as_deref(), "start", today)?;
        let end = parse_date_param(query.end.as_deref(), "end", today)?;
        validate_range(start, end)?;
        let (scope_kind, scope_label, scope_locked, scope_categories) =
            Self::scope_response_fields(&scope);
        let platform = self.load_platform_status(now).await?;
        let freshness = self
            .build_freshness(start, end, &scope, now, false, None)
            .await?;
        let reconciliation = self.load_reconciliation(Some(start), Some(end)).await?;
        let cutoff = today - Duration::days(STAT_RETENTION_DAYS);
        Ok(MetaResponse {
            scope: scope_kind,
            scope_label,
            scope_locked,
            scope_category_ids: scope_categories,
            range: RangeView {
                start,
                end,
                days: (end - start).num_days() + 1,
            },
            data_updated_to: platform.data_updated_to,
            data_updated_to_label: platform.data_updated_to.map(shanghai_time_label),
            last_batch_no: platform.last_batch.as_ref().map(|row| row.batch_no.clone()),
            last_batch_date: platform.last_batch.as_ref().map(|row| row.stat_date),
            batch_status: platform.batch_status,
            batch_error: platform.batch_error,
            delayed: platform.delayed,
            retry_count: platform.retry_count,
            status_label: freshness.status_label.clone(),
            delay_message: platform.delay_message,
            missing_dates: freshness.missing_dates.clone(),
            partial_missing: freshness.partial_missing,
            archived_dates: freshness.archived_dates.clone(),
            archive_cutoff_date: cutoff,
            cal_version: self.cal_version.clone(),
            cal_versions: freshness.cal_versions.clone(),
            legacy_cal_version: freshness.legacy_cal_version,
            cache: freshness.cache.clone(),
            reconciliation,
            retention: json!({
                "stat_days": STAT_RETENTION_DAYS,
                "export_days": EXPORT_TTL_DAYS,
                "download_url_seconds": EXPORT_URL_TTL_SECONDS,
                "max_range_days": MAX_RANGE_DAYS,
                "max_export_rows": MAX_EXPORT_ROWS,
                "max_concurrent_exports": MAX_CONCURRENT_EXPORTS,
                "today_cache_seconds": CACHE_TTL_SECONDS,
                "reconcile_threshold_bps": RECONCILE_THRESHOLD_BPS,
                "archive_cutoff_date": cutoff,
            }),
            server_time: now,
            notes: vec![
                "所有金额单位为分，比率为万分比整数（10000 = 100%）；前端按两位小数展示".to_string(),
                "自然日/自然月边界固定为 Asia/Shanghai（UTC+08:00），订单按支付时间、退款按退款成功时间归日".to_string(),
                "昨日及更早读 T+1 汇总表；当日指标实时聚合且 5 分钟缓存，缓存不改变口径".to_string(),
                "库存周转默认近 14 天，取 08 出库台账与库存快照，页面标注统计周期".to_string(),
                "日粒度汇总保留 3 年，到期标记归档仍可查并标注归档；导出文件保留 7 天".to_string(),
                "数据范围按角色固定（全部/指定分类/仅本人），服务端强制过滤，不支持行级自定义".to_string(),
            ],
            definitions: metric_definitions(),
        })
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct DayCollect {
    pub has_stat: bool,
    pub stat_date: Option<NaiveDate>,
    pub gmv: i64,
    pub paid_orders: i64,
    pub refund_amount: i64,
    pub refund_orders: i64,
    pub new_users: i64,
    pub order_users: i64,
    pub commission_l1: i64,
    pub commission_l2: i64,
    pub commission_settled: i64,
    pub commission_pending: i64,
    pub commission_reversal: i64,
    pub stock_out_qty: i64,
    pub stock_avg: i64,
    pub stock_begin: i64,
    pub stock_end: i64,
    pub archived: bool,
    pub missing: bool,
    pub cal_version: Option<String>,
    pub batch_no: Option<String>,
    pub live: Option<DayLive>,
}

/// (distributor_id, level, commission, orders, settled_amount, pending_offset, pending_amount, reversal_amount, gmv)
type DistributorAggRow = (i64, i32, i64, i64, i64, i64, i64, i64, i64);

impl DayCollect {
    pub fn apply_stat(&mut self, row: &StatDailyRow) {
        self.has_stat = true;
        self.stat_date = Some(row.stat_date);
        self.gmv = row.gmv;
        self.paid_orders = row.paid_orders;
        self.refund_amount = row.refund_amount;
        self.refund_orders = row.refund_orders;
        self.new_users = row.new_users;
        self.order_users = row.order_users;
        self.commission_l1 = row.commission_l1;
        self.commission_l2 = row.commission_l2;
        self.commission_settled = row.commission_settled;
        self.commission_pending = row.commission_pending;
        self.commission_reversal = row.commission_reversal;
        self.stock_out_qty = row.stock_out_qty;
        self.stock_avg = row.stock_avg;
        self.stock_begin = row.stock_begin;
        self.stock_end = row.stock_end;
        self.archived = row.archived_at.is_some();
        self.cal_version = Some(row.cal_version.clone());
        self.batch_no = Some(row.batch_no.clone());
    }

    pub fn apply_live(&mut self, live: &DayLive, cal_version: &str) {
        self.stat_date = Some(live.stat_date);
        self.gmv = live.gmv;
        self.paid_orders = live.paid_orders;
        self.refund_amount = live.refund_amount;
        self.refund_orders = live.refund_orders;
        self.new_users = live.new_users;
        self.order_users = live.order_users;
        self.commission_l1 = live.commission_l1;
        self.commission_l2 = live.commission_l2;
        self.commission_settled = live.commission_settled;
        self.commission_pending = live.commission_pending;
        self.commission_reversal = live.commission_reversal;
        self.stock_out_qty = live.stock_out_qty;
        self.stock_avg = live.stock_avg;
        self.stock_begin = live.stock_begin;
        self.stock_end = live.stock_end;
        self.archived = false;
        self.cal_version = Some(cal_version.to_string());
        self.live = Some(live.clone());
    }

    pub fn has_data(&self) -> bool {
        if self.has_stat || self.live.is_some() {
            if let Some(live) = &self.live {
                return live.has_data();
            }
            return self.gmv > 0
                || self.paid_orders > 0
                || self.refund_amount > 0
                || self.refund_orders > 0
                || self.new_users > 0
                || self.order_users > 0
                || self.commission_settled + self.commission_pending > 0
                || self.commission_reversal > 0;
        }
        false
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Totals {
    pub gmv: i64,
    pub paid_orders: i64,
    pub refund_amount: i64,
    pub refund_orders: i64,
    pub new_users: i64,
    pub order_users: i64,
    pub commission_l1: i64,
    pub commission_l2: i64,
    pub commission_settled: i64,
    pub commission_pending: i64,
    pub commission_reversal: i64,
}

impl Totals {
    pub fn add(&mut self, day: &DayCollect) {
        self.gmv += day.gmv;
        self.paid_orders += day.paid_orders;
        self.refund_amount += day.refund_amount;
        self.refund_orders += day.refund_orders;
        self.new_users += day.new_users;
        self.order_users += day.order_users;
        self.commission_l1 += day.commission_l1;
        self.commission_l2 += day.commission_l2;
        self.commission_settled += day.commission_settled;
        self.commission_pending += day.commission_pending;
        self.commission_reversal += day.commission_reversal;
    }

    pub fn has_data(&self) -> bool {
        self.gmv > 0
            || self.paid_orders > 0
            || self.refund_amount > 0
            || self.refund_orders > 0
            || self.new_users > 0
            || self.order_users > 0
            || self.commission_settled + self.commission_pending > 0
            || self.commission_reversal > 0
    }

    pub fn to_metrics(&self, empty: bool) -> OverviewMetrics {
        if empty {
            return OverviewMetrics {
                gmv: None,
                paid_orders: None,
                avg_order_amount: None,
                refund_amount: None,
                refund_rate_bps: None,
                refund_orders: None,
                net_gmv: None,
                new_users: None,
                order_users: None,
                conversion_rate_bps: None,
                commission_l1: None,
                commission_l2: None,
                commission_total: None,
                commission_settled: None,
                commission_pending: None,
                commission_reversal: None,
            };
        }
        OverviewMetrics {
            gmv: Some(self.gmv),
            paid_orders: Some(self.paid_orders),
            avg_order_amount: avg_cents(self.gmv, self.paid_orders),
            refund_amount: Some(self.refund_amount),
            refund_rate_bps: ratio_bps(self.refund_amount, self.gmv),
            refund_orders: Some(self.refund_orders),
            net_gmv: Some(self.gmv - self.refund_amount),
            new_users: Some(self.new_users),
            order_users: Some(self.order_users),
            conversion_rate_bps: ratio_bps(self.paid_orders, self.order_users),
            commission_l1: Some(self.commission_l1),
            commission_l2: Some(self.commission_l2),
            commission_total: Some(self.commission_settled + self.commission_pending),
            commission_settled: Some(self.commission_settled),
            commission_pending: Some(self.commission_pending),
            commission_reversal: Some(self.commission_reversal),
        }
    }
}
