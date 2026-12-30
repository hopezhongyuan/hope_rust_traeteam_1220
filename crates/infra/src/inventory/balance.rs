use std::sync::Mutex;
use std::time::{Duration as StdDuration, Instant};

use chrono::Duration;
use shop_domain::inventory::*;
use shop_domain::product::AppError;
use sqlx::{Postgres, QueryBuilder};
use tokio::sync::Mutex as TokioMutex;

use super::model::{BalanceListRow, LedgerJoinRow};
use super::service::InventoryService;

pub(crate) const SUMMARY_CACHE_TTL: StdDuration = StdDuration::from_secs(10);

/// 全局 summary 单槽进程内缓存（容量 1，TTL 10 秒）：
/// - `refresh_lock`（tokio Mutex）保证缓存未命中/过期时并发请求单飞回源，拿锁后双重检查；
/// - 缓存槽 `std::sync::Mutex` 中毒时通过 `into_inner` 恢复继续使用（不跨 `.await` 持锁，不会因单次 panic 导致后续请求全部 panic）；
/// - 纯 TTL 到期惰性失效（库存写操作不主动失效、进程重启自然清空），缓存期内 summary 可能滞后，
///   `items`/`total`/分页仍每次实时查询；
/// - 回源失败直接返回错误，不写入缓存、也不返回已过期旧值。
pub(crate) struct SummaryCache {
    slot: Mutex<Option<(Instant, InventorySummary)>>,
    refresh_lock: TokioMutex<()>,
}

impl SummaryCache {
    pub(crate) fn new() -> Self {
        Self {
            slot: Mutex::new(None),
            refresh_lock: TokioMutex::new(()),
        }
    }

    pub(crate) async fn get_or_load<F, Fut>(&self, loader: F) -> Result<InventorySummary, AppError>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<InventorySummary, AppError>>,
    {
        self.get_or_load_at(Instant::now(), loader).await
    }

    async fn get_or_load_at<F, Fut>(
        &self,
        now: Instant,
        loader: F,
    ) -> Result<InventorySummary, AppError>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<InventorySummary, AppError>>,
    {
        if let Some(cached) = self.fresh_at(now) {
            return Ok(cached);
        }
        let _refresh_guard = self.refresh_lock.lock().await;
        // 双重检查：等待单飞锁期间可能已有其它请求写入新鲜值
        if let Some(cached) = self.fresh_at(now) {
            return Ok(cached);
        }
        // 仅回源成功才写入；Err 由 `?` 直接抛出，槽位保持不变（本路径槽位原本无新鲜值）
        let value = loader().await?;
        *self.slot.lock().unwrap_or_else(|e| e.into_inner()) = Some((now, value.clone()));
        Ok(value)
    }

    fn fresh_at(&self, now: Instant) -> Option<InventorySummary> {
        let guard = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        let (stored_at, value) = guard.as_ref()?;
        if now.saturating_duration_since(*stored_at) < SUMMARY_CACHE_TTL {
            Some(value.clone())
        } else {
            None
        }
    }
}

impl InventoryService {
    /// 返回 COUNT 查询所需的 JOIN 开关 `(join_p, join_c, join_b)`。
    /// WHERE 只引用到哪些表才 JOIN 哪些表：p 由 keyword/category_id 决定，c 由 category_id 决定，b 由有效 stock_status 决定。
    fn balance_count_joins(query: &InventoryBalanceQuery) -> (bool, bool, bool) {
        let has_keyword = query
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .is_some();
        let has_category = query.category_id.is_some();
        let has_stock = query
            .stock_status
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .is_some_and(|value| value != "all");
        (has_category || has_keyword, has_category, has_stock)
    }

    fn push_balance_from(
        qb: &mut QueryBuilder<'_, Postgres>,
        join_p: bool,
        join_c: bool,
        join_b: bool,
    ) {
        qb.push(" FROM sku s");
        if join_p {
            qb.push(" JOIN product p ON p.id = s.product_id");
        }
        if join_c {
            qb.push(" LEFT JOIN category c ON c.id = p.category_id");
        }
        if join_b {
            qb.push(" LEFT JOIN inventory_balance b ON b.sku_id = s.id");
        }
    }

    fn push_balance_where(
        qb: &mut QueryBuilder<'_, Postgres>,
        query: &InventoryBalanceQuery,
    ) -> Result<(), AppError> {
        qb.push(" WHERE s.deleted_at IS NULL");
        if let Some(keyword) = query
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let pattern = format!("%{}%", Self::escape_like(keyword));
            qb.push(" AND (p.name ILIKE ")
                .push_bind(pattern.clone())
                .push(" ESCAPE '!' OR p.spu_code ILIKE ")
                .push_bind(pattern.clone())
                .push(" ESCAPE '!' OR s.code ILIKE ")
                .push_bind(pattern)
                .push(" ESCAPE '!')");
        }
        if let Some(category_id) = query.category_id {
            qb.push(" AND (p.category_id = ")
                .push_bind(category_id)
                .push(" OR c.parent_id = ")
                .push_bind(category_id)
                .push(")");
        }
        if let Some(status) = query
            .stock_status
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            match status {
                "all" => {}
                "in_stock" | "有货" => {
                    qb.push(" AND (COALESCE(b.on_hand, 0) - COALESCE(b.locked, 0)) > 0");
                }
                "zero_stock" | "zero" | "零库存" => {
                    qb.push(" AND (COALESCE(b.on_hand, 0) - COALESCE(b.locked, 0)) <= 0");
                }
                "low_stock" | "low" | "低库存" => {
                    qb.push(" AND (COALESCE(b.on_hand, 0) - COALESCE(b.locked, 0)) > 0")
                        .push(" AND (COALESCE(b.on_hand, 0) - COALESCE(b.locked, 0)) <= ")
                        .push_bind(Self::low_stock_threshold());
                }
                _ => {
                    return Err(AppError::validation(
                        "stock_status",
                        "stock_status 只能为 all / in_stock / zero_stock / low_stock",
                    ));
                }
            }
        }
        Ok(())
    }

    pub async fn list_balances(
        &self,
        query: InventoryBalanceQuery,
    ) -> Result<InventoryBalanceListResponse, AppError> {
        let (page, page_size) = Self::normalize_pagination(query.page, query.page_size, 20)?;
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;

        let (join_p, join_c, join_b) = Self::balance_count_joins(&query);
        let mut count_qb = QueryBuilder::<Postgres>::new("SELECT COUNT(*)");
        Self::push_balance_from(&mut count_qb, join_p, join_c, join_b);
        Self::push_balance_where(&mut count_qb, &query)?;
        let total: i64 = count_qb
            .build_query_scalar()
            .fetch_one(&mut *conn)
            .await
            .map_err(Self::db_error)?;

        let offset = ((page - 1) as i64) * (page_size as i64);
        let mut select_qb = QueryBuilder::<Postgres>::new(
            "SELECT s.id AS sku_id, s.code AS sku_code, s.spec_text, \
                    p.id AS product_id, p.name AS product_name, p.spu_code, \
                    p.category_id, c.name AS category_name, \
                    COALESCE(b.on_hand, 0) AS on_hand, COALESCE(b.locked, 0) AS locked, \
                    COALESCE(b.version, 0) AS version, b.updated_at",
        );
        Self::push_balance_from(&mut select_qb, true, true, true);
        Self::push_balance_where(&mut select_qb, &query)?;
        select_qb
            .push(" ORDER BY s.id ASC LIMIT ")
            .push_bind(page_size as i64)
            .push(" OFFSET ")
            .push_bind(offset);
        let rows = select_qb
            .build_query_as::<BalanceListRow>()
            .fetch_all(&mut *conn)
            .await
            .map_err(Self::db_error)?;

        let items = rows
            .into_iter()
            .map(|row| {
                let available = row.on_hand - row.locked;
                InventoryBalanceItem {
                    sku_id: row.sku_id,
                    sku_code: row.sku_code,
                    spec_text: row.spec_text,
                    product_id: row.product_id,
                    product_name: row.product_name,
                    spu_code: row.spu_code,
                    category_id: row.category_id,
                    category_name: row.category_name,
                    on_hand: row.on_hand,
                    locked: row.locked,
                    available,
                    stock_status: stock_status_for(available).to_string(),
                    low_stock: available > 0 && available <= LOW_STOCK_THRESHOLD,
                    version: row.version,
                    updated_at: row.updated_at,
                }
            })
            .collect::<Vec<_>>();

        // 释放 COUNT/items 连接后再进入 summary 缓存：命中或等待单飞锁期间不占用池连接，
        // 仅未命中且持有单飞锁的回源请求在 loader 内临时 acquire 连接回源并写槽。
        drop(conn);
        let summary = self
            .summary_cache
            .get_or_load(|| async {
                let mut summary_conn = self.pool.acquire().await.map_err(Self::db_error)?;
                Self::load_summary(&mut summary_conn).await
            })
            .await?;
        let has_more = offset + (items.len() as i64) < total;
        Ok(InventoryBalanceListResponse {
            items,
            page,
            page_size,
            total,
            has_more,
            summary,
        })
    }

    async fn load_summary(conn: &mut sqlx::PgConnection) -> Result<InventorySummary, AppError> {
        let threshold = Self::low_stock_threshold();
        let row: (i64, i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT COUNT(*)::bigint, \
                    COALESCE(SUM(COALESCE(b.on_hand, 0)), 0)::bigint, \
                    COALESCE(SUM(COALESCE(b.locked, 0)), 0)::bigint, \
                    COALESCE(SUM(COALESCE(b.on_hand, 0) - COALESCE(b.locked, 0)), 0)::bigint, \
                    COALESCE(SUM(CASE WHEN COALESCE(b.on_hand, 0) - COALESCE(b.locked, 0) > 0 \
                                       AND COALESCE(b.on_hand, 0) - COALESCE(b.locked, 0) <= $1 \
                                      THEN 1 ELSE 0 END), 0)::bigint, \
                    COALESCE(SUM(CASE WHEN COALESCE(b.on_hand, 0) - COALESCE(b.locked, 0) <= 0 \
                                      THEN 1 ELSE 0 END), 0)::bigint \
             FROM sku s LEFT JOIN inventory_balance b ON b.sku_id = s.id \
             WHERE s.deleted_at IS NULL",
        )
        .bind(threshold)
        .fetch_one(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        Ok(InventorySummary {
            sku_count: row.0,
            on_hand_total: row.1,
            locked_total: row.2,
            available_total: row.3,
            low_stock_count: row.4,
            zero_stock_count: row.5,
            low_stock_threshold: threshold,
        })
    }

    pub async fn list_ledger(
        &self,
        query: InventoryLedgerQuery,
    ) -> Result<InventoryLedgerListResponse, AppError> {
        let (page, page_size) = Self::normalize_pagination(query.page, query.page_size, 20)?;
        let cutoff = self.now() - Duration::days(LEDGER_RETENTION_DAYS);
        let mut retention_notice = None;
        if query.from.map(|from| from < cutoff).unwrap_or(false)
            || query.to.map(|to| to < cutoff).unwrap_or(false)
        {
            retention_notice = Some("仅保留近 2 年".to_string());
        }
        if let Some(biz_type) = query
            .biz_type
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            if !BIZ_TYPES.contains(&biz_type) {
                return Err(AppError::validation(
                    "biz_type",
                    "biz_type 不在允许的流水类型内",
                ));
            }
        }
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;

        let mut count_qb = QueryBuilder::<Postgres>::new(
            "SELECT COUNT(*) FROM inventory_ledger l WHERE l.created_at >= ",
        );
        count_qb.push_bind(cutoff);
        Self::push_ledger_filters(&mut count_qb, &query)?;
        let total: i64 = count_qb
            .build_query_scalar()
            .fetch_one(&mut *conn)
            .await
            .map_err(Self::db_error)?;

        let offset = ((page - 1) as i64) * (page_size as i64);
        // 延迟关联：内层仅取 (id, created_at) 完成过滤、排序与分页定位，外层按主键 id 回表并保留原 LEFT JOIN，
        // 避免大 OFFSET 下对前 OFFSET+page_size 行先做 sku/product JOIN 再丢弃及宽行排序外排；输出字段与顺序不变。
        let mut select_qb = QueryBuilder::<Postgres>::new(
            "SELECT l.id, l.sku_id, s.code AS sku_code, p.name AS product_name, s.spec_text, \
                    l.biz_type, l.change_qty, l.on_hand_before, l.on_hand_after, \
                    l.locked_before, l.locked_after, l.doc_type, l.doc_no, \
                    l.idempotency_key, l.operator_id, l.operator_name, l.created_at \
             FROM ( \
                 SELECT l.id, l.created_at FROM inventory_ledger l WHERE l.created_at >= ",
        );
        select_qb.push_bind(cutoff);
        Self::push_ledger_filters(&mut select_qb, &query)?;
        select_qb
            .push(" ORDER BY l.created_at DESC, l.id DESC LIMIT ")
            .push_bind(page_size as i64)
            .push(" OFFSET ")
            .push_bind(offset)
            .push(
                " \
             ) AS page \
             JOIN inventory_ledger l ON l.id = page.id \
             LEFT JOIN sku s ON s.id = l.sku_id \
             LEFT JOIN product p ON p.id = s.product_id \
             ORDER BY l.created_at DESC, l.id DESC",
            );
        // 分页 SELECT 不走 sqlx 预备语句缓存（每次未命名语句执行 custom plan），消除 generic plan
        // 退化导致首页/过滤场景大范围扫描与重排的风险；COUNT 保持默认预备语句缓存不变。
        let rows = select_qb
            .build_query_as::<LedgerJoinRow>()
            .persistent(false)
            .fetch_all(&mut *conn)
            .await
            .map_err(Self::db_error)?;

        let items = rows
            .into_iter()
            .map(|row| InventoryLedgerItem {
                id: row.id,
                sku_id: row.sku_id,
                sku_code: row.sku_code,
                product_name: row.product_name,
                spec_text: row.spec_text,
                biz_type: row.biz_type,
                change_qty: row.change_qty,
                on_hand_before: row.on_hand_before,
                on_hand_after: row.on_hand_after,
                locked_before: row.locked_before,
                locked_after: row.locked_after,
                doc_type: row.doc_type,
                doc_no: row.doc_no,
                idempotency_key: row.idempotency_key,
                operator_id: row.operator_id,
                operator_name: row.operator_name,
                created_at: row.created_at,
            })
            .collect::<Vec<_>>();
        let has_more = offset + (items.len() as i64) < total;
        Ok(InventoryLedgerListResponse {
            items,
            page,
            page_size,
            total,
            has_more,
            retention_notice,
        })
    }

    fn push_ledger_filters(
        qb: &mut QueryBuilder<'_, Postgres>,
        query: &InventoryLedgerQuery,
    ) -> Result<(), AppError> {
        if let Some(sku_id) = query.sku_id {
            qb.push(" AND l.sku_id = ").push_bind(sku_id);
        }
        if let Some(biz_type) = query
            .biz_type
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            qb.push(" AND l.biz_type = ")
                .push_bind(biz_type.to_string());
        }
        if let Some(doc_no) = query
            .doc_no
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let pattern = format!("%{}%", Self::escape_like(doc_no));
            qb.push(" AND l.doc_no ILIKE ")
                .push_bind(pattern)
                .push(" ESCAPE '!'");
        }
        if let Some(from) = query.from {
            qb.push(" AND l.created_at >= ").push_bind(from);
        }
        if let Some(to) = query.to {
            qb.push(" AND l.created_at <= ").push_bind(to);
        }
        Ok(())
    }
}

#[cfg(test)]
mod perf_batch1_balance_tests {
    use super::*;

    #[test]
    fn perf_balance_count_joins_dependency_matrix() {
        type JoinFlags = (bool, bool, bool);
        type JoinCase<'a> = (Option<&'a str>, Option<i64>, Option<&'a str>, JoinFlags);
        let cases: Vec<JoinCase<'_>> = vec![
            (None, None, None, (false, false, false)),
            (Some("   "), None, Some("all"), (false, false, false)),
            (None, None, Some("   "), (false, false, false)),
            (Some("特选"), None, None, (true, false, false)),
            (None, Some(3), None, (true, true, false)),
            (None, None, Some("in_stock"), (false, false, true)),
            (None, None, Some("zero_stock"), (false, false, true)),
            (None, None, Some("low_stock"), (false, false, true)),
            (None, None, Some("all"), (false, false, false)),
            (Some("商品"), Some(3), Some("low_stock"), (true, true, true)),
            (Some("商品"), None, Some("low_stock"), (true, false, true)),
            (None, Some(3), Some("in_stock"), (true, true, true)),
            // 非法 stock_status 虽然 join_b 为 true，但 push_balance_where 会在查询前返回 Err
            (None, None, Some("bogus"), (false, false, true)),
        ];
        for (kw, cat, stock, expected) in cases {
            let q = InventoryBalanceQuery {
                keyword: kw.map(str::to_string),
                category_id: cat,
                stock_status: stock.map(str::to_string),
                ..Default::default()
            };
            assert_eq!(
                InventoryService::balance_count_joins(&q),
                expected,
                "case {kw:?}/{cat:?}/{stock:?}"
            );
        }
    }

    #[test]
    fn perf_balance_count_from_joins_cover_all_where_aliases_and_match_select_where() {
        for kw in [None, Some(""), Some("特选"), Some("100%")] {
            for cat in [None, Some(3)] {
                for stock in [
                    None,
                    Some("all"),
                    Some("in_stock"),
                    Some("zero_stock"),
                    Some("low_stock"),
                    Some("有货"),
                ] {
                    let q = InventoryBalanceQuery {
                        keyword: kw.map(str::to_string),
                        category_id: cat,
                        stock_status: stock.map(str::to_string),
                        page: Some(2),
                        page_size: Some(50),
                    };
                    let (jp, jc, jb) = InventoryService::balance_count_joins(&q);
                    let mut count_qb = QueryBuilder::<Postgres>::new("SELECT COUNT(*)");
                    InventoryService::push_balance_from(&mut count_qb, jp, jc, jb);
                    InventoryService::push_balance_where(&mut count_qb, &q).unwrap();
                    let count_sql = count_qb.sql().to_string();

                    let mut select_qb = QueryBuilder::<Postgres>::new("SELECT s.id");
                    InventoryService::push_balance_from(&mut select_qb, true, true, true);
                    InventoryService::push_balance_where(&mut select_qb, &q).unwrap();
                    let select_sql = select_qb.sql().to_string();

                    let count_where = count_sql.split_once(" WHERE ").unwrap().1;
                    let select_where = select_sql.split_once(" WHERE ").unwrap().1;
                    assert_eq!(
                        count_where, select_where,
                        "WHERE predicates must stay identical"
                    );

                    let (from_part, where_part) = count_sql.split_once(" WHERE ").unwrap();
                    if where_part.contains("p.") {
                        assert!(
                            from_part.contains("JOIN product p "),
                            "WHERE refs p without JOIN: {count_sql}"
                        );
                    }
                    if where_part.contains("c.") {
                        assert!(
                            from_part.contains("LEFT JOIN category c "),
                            "WHERE refs c without JOIN: {count_sql}"
                        );
                    }
                    if where_part.contains("b.") {
                        assert!(
                            from_part.contains("LEFT JOIN inventory_balance b "),
                            "WHERE refs b without JOIN: {count_sql}"
                        );
                    }

                    if stock.is_none() || stock == Some("all") {
                        // stock 为空或 all 不引用 b 列，COUNT 不 JOIN inventory_balance
                        assert!(
                            !where_part.contains("b.") && !from_part.contains("inventory_balance")
                        );
                    }
                    if kw.is_none() && cat.is_none() {
                        assert!(!from_part.contains("product") && !from_part.contains("category"));
                    }
                    if cat.is_some() {
                        assert!(
                            from_part.contains("LEFT JOIN category c")
                                && from_part.contains("JOIN product p")
                        );
                    }
                    assert!(select_sql.contains("FROM sku s JOIN product p ON p.id = s.product_id LEFT JOIN category c ON c.id = p.category_id LEFT JOIN inventory_balance b ON b.sku_id = s.id"));
                }
            }
        }
    }

    #[test]
    fn perf_balance_invalid_stock_status_rejected_before_query_with_same_error() {
        let q = InventoryBalanceQuery {
            stock_status: Some("bogus".to_string()),
            ..Default::default()
        };
        let (jp, jc, jb) = InventoryService::balance_count_joins(&q);
        let mut qb = QueryBuilder::<Postgres>::new("SELECT COUNT(*)");
        InventoryService::push_balance_from(&mut qb, jp, jc, jb);
        let err = InventoryService::push_balance_where(&mut qb, &q).unwrap_err();
        assert_eq!(err.field.as_deref(), Some("stock_status"));
        assert_eq!(
            err.message,
            "stock_status 只能为 all / in_stock / zero_stock / low_stock"
        );
    }
}

#[cfg(test)]
mod perf_batch2_summary_cache_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tokio::sync::Barrier;

    fn summary_tuple(s: &InventorySummary) -> (i64, i64, i64, i64, i64, i64, i32) {
        (
            s.sku_count,
            s.on_hand_total,
            s.locked_total,
            s.available_total,
            s.low_stock_count,
            s.zero_stock_count,
            s.low_stock_threshold,
        )
    }
    fn summary_with_tag(tag: i64) -> InventorySummary {
        InventorySummary {
            sku_count: tag,
            on_hand_total: tag * 100,
            locked_total: tag * 10,
            available_total: tag * 90,
            low_stock_count: tag % 5,
            zero_stock_count: tag % 3,
            low_stock_threshold: LOW_STOCK_THRESHOLD,
        }
    }

    #[tokio::test]
    async fn perf21_summary_cache_ttl_exact_10s_boundary() {
        let cache = SummaryCache::new();
        let t0 = Instant::now();
        let calls = AtomicUsize::new(0);

        let v = cache
            .get_or_load_at(t0, || {
                calls.fetch_add(1, Ordering::SeqCst);
                async { Ok(summary_with_tag(1)) }
            })
            .await
            .unwrap();
        assert_eq!(summary_tuple(&v), summary_tuple(&summary_with_tag(1)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        for offset in [
            StdDuration::from_secs(0),
            StdDuration::from_secs(5),
            SUMMARY_CACHE_TTL - StdDuration::from_nanos(1),
        ] {
            let v = cache
                .get_or_load_at(t0 + offset, || {
                    calls.fetch_add(1, Ordering::SeqCst);
                    async { Ok(summary_with_tag(99)) }
                })
                .await
                .unwrap();
            assert_eq!(
                summary_tuple(&v),
                summary_tuple(&summary_with_tag(1)),
                "must hit cache before 10s"
            );
            assert_eq!(calls.load(Ordering::SeqCst), 1);
        }

        // Exactly at t0 + 10s the entry expires and reloads
        let v = cache
            .get_or_load_at(t0 + SUMMARY_CACHE_TTL, || {
                calls.fetch_add(1, Ordering::SeqCst);
                async { Ok(summary_with_tag(2)) }
            })
            .await
            .unwrap();
        assert_eq!(summary_tuple(&v), summary_tuple(&summary_with_tag(2)));
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        // Fresh 10s window is anchored at second store
        let v = cache
            .get_or_load_at(
                t0 + StdDuration::from_secs(20) - StdDuration::from_nanos(1),
                || {
                    calls.fetch_add(1, Ordering::SeqCst);
                    async { Ok(summary_with_tag(99)) }
                },
            )
            .await
            .unwrap();
        assert_eq!(summary_tuple(&v), summary_tuple(&summary_with_tag(2)));
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        let v = cache
            .get_or_load_at(t0 + StdDuration::from_secs(20), || {
                calls.fetch_add(1, Ordering::SeqCst);
                async { Ok(summary_with_tag(3)) }
            })
            .await
            .unwrap();
        assert_eq!(summary_tuple(&v), summary_tuple(&summary_with_tag(3)));
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    async fn perf21_summary_cache_32_concurrent_cold_start_calls_loader_once() {
        let cache = Arc::new(SummaryCache::new());
        let calls = Arc::new(AtomicUsize::new(0));
        let barrier = Arc::new(Barrier::new(33));
        let mut handles = Vec::new();
        for _ in 0..32 {
            let cache = cache.clone();
            let calls = calls.clone();
            let barrier = barrier.clone();
            handles.push(tokio::spawn(async move {
                barrier.wait().await;
                cache
                    .get_or_load(|| async {
                        calls.fetch_add(1, Ordering::SeqCst);
                        tokio::time::sleep(StdDuration::from_millis(80)).await;
                        Ok(summary_with_tag(7))
                    })
                    .await
                    .unwrap()
            }));
        }
        barrier.wait().await;
        let mut results = Vec::new();
        for h in handles {
            results.push(h.await.unwrap());
        }
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "cold start must single-flight"
        );
        assert!(results
            .iter()
            .all(|s| summary_tuple(s) == summary_tuple(&summary_with_tag(7))));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    async fn perf21_summary_cache_double_checked_locking_staggered_arrivals_during_refresh() {
        let cache = Arc::new(SummaryCache::new());
        let calls = Arc::new(AtomicUsize::new(0));

        let c1 = cache.clone();
        let k1 = calls.clone();
        let first = tokio::spawn(async move {
            c1.get_or_load(|| async move {
                k1.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(StdDuration::from_millis(120)).await;
                Ok(summary_with_tag(11))
            })
            .await
            .unwrap()
        });

        tokio::time::sleep(StdDuration::from_millis(20)).await;
        let mut handles = vec![first];
        for _ in 0..31 {
            let c = cache.clone();
            let k = calls.clone();
            handles.push(tokio::spawn(async move {
                c.get_or_load(|| async move {
                    k.fetch_add(1, Ordering::SeqCst);
                    Ok(summary_with_tag(99))
                })
                .await
                .unwrap()
            }));
        }
        for h in handles {
            assert_eq!(
                summary_tuple(&h.await.unwrap()),
                summary_tuple(&summary_with_tag(11))
            );
        }
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "double-check must prevent queued callers from reloading"
        );
    }

    #[tokio::test]
    async fn perf21_summary_cache_loader_error_not_cached_and_not_stale_fallback() {
        let cache = SummaryCache::new();
        let t0 = Instant::now();
        let calls = AtomicUsize::new(0);

        // Cold failure: Err returned, nothing stored
        let r1 = cache
            .get_or_load_at(t0, || {
                calls.fetch_add(1, Ordering::SeqCst);
                async { Err(AppError::internal("injected summary db error")) }
            })
            .await;
        assert!(r1.is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        // Immediately retried: loader runs again (failure was not cached); stored at t_ok1
        let t_ok1 = t0 + StdDuration::from_millis(10);
        let v = cache
            .get_or_load_at(t_ok1, || {
                calls.fetch_add(1, Ordering::SeqCst);
                async { Ok(summary_with_tag(5)) }
            })
            .await
            .unwrap();
        assert_eq!(summary_tuple(&v), summary_tuple(&summary_with_tag(5)));
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        // Expiry failure at t_ok1 + 10s: Err returned (does not serve stale summary)
        let t_expired = t_ok1 + SUMMARY_CACHE_TTL;
        let r_expired = cache
            .get_or_load_at(t_expired, || {
                calls.fetch_add(1, Ordering::SeqCst);
                async { Err(AppError::internal("injected summary db error on refresh")) }
            })
            .await;
        assert!(
            r_expired.is_err(),
            "expired entry must not be served as fresh"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 3);

        // Next call after failure reloads again and caches the success
        let t_ok2 = t_expired + StdDuration::from_millis(50);
        let v2 = cache
            .get_or_load_at(t_ok2, || {
                calls.fetch_add(1, Ordering::SeqCst);
                async { Ok(summary_with_tag(6)) }
            })
            .await
            .unwrap();
        assert_eq!(summary_tuple(&v2), summary_tuple(&summary_with_tag(6)));
        assert_eq!(calls.load(Ordering::SeqCst), 4);

        // Cached success now serves hits
        let v3 = cache
            .get_or_load_at(t_ok2 + StdDuration::from_secs(1), || {
                calls.fetch_add(1, Ordering::SeqCst);
                async { Err(AppError::internal("should not be called")) }
            })
            .await
            .unwrap();
        assert_eq!(summary_tuple(&v3), summary_tuple(&summary_with_tag(6)));
        assert_eq!(calls.load(Ordering::SeqCst), 4);
    }

    #[tokio::test]
    async fn perf21_summary_cache_single_slot_replaces_global_summary_regardless_of_query_context()
    {
        // Single slot: two different "query contexts" share one slot; only one entry retained.
        let cache = SummaryCache::new();
        let t0 = Instant::now();
        let calls_a = AtomicUsize::new(0);
        let calls_b = AtomicUsize::new(0);

        let a = cache
            .get_or_load_at(t0, || {
                calls_a.fetch_add(1, Ordering::SeqCst);
                async { Ok(summary_with_tag(1)) }
            })
            .await
            .unwrap();
        assert_eq!(a.sku_count, 1);

        // Different filter context (simulated by loader_b) still hits the same single slot
        let b_within_ttl = cache
            .get_or_load_at(t0 + StdDuration::from_secs(3), || {
                calls_b.fetch_add(1, Ordering::SeqCst);
                async { Ok(summary_with_tag(2)) }
            })
            .await
            .unwrap();
        assert_eq!(b_within_ttl.sku_count, 1);
        assert_eq!(calls_b.load(Ordering::SeqCst), 0);

        // After expiry slot is replaced (capacity 1) by loader_b's value
        let b_after_expiry = cache
            .get_or_load_at(t0 + SUMMARY_CACHE_TTL, || {
                calls_b.fetch_add(1, Ordering::SeqCst);
                async { Ok(summary_with_tag(2)) }
            })
            .await
            .unwrap();
        assert_eq!(b_after_expiry.sku_count, 2);
        assert_eq!(calls_b.load(Ordering::SeqCst), 1);
        assert_eq!(calls_a.load(Ordering::SeqCst), 1);
    }

    fn poison_slot(cache: &Arc<SummaryCache>) {
        let cache_inner = cache.clone();
        let h = std::thread::spawn(move || {
            let _guard = cache_inner.slot.lock().unwrap_or_else(|e| e.into_inner());
            panic!("inject panic while holding summary slot mutex");
        });
        assert!(h.join().is_err(), "poison thread must panic and be joined");
        assert!(cache.slot.is_poisoned(), "slot mutex must be poisoned");
    }

    #[tokio::test]
    async fn perf21_summary_cache_poisoned_slot_loads_hits_errors_and_recovers() {
        let cache = Arc::new(SummaryCache::new());
        let t0 = Instant::now();
        poison_slot(&cache);

        // 冷启动 loader 在毒锁槽位上正常回源并写槽
        let calls = AtomicUsize::new(0);
        let v1 = cache
            .get_or_load_at(t0, || {
                calls.fetch_add(1, Ordering::SeqCst);
                async { Ok(summary_with_tag(42)) }
            })
            .await
            .unwrap();
        assert_eq!(summary_tuple(&v1), summary_tuple(&summary_with_tag(42)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        // 仍在毒锁状态下的 TTL 内命中直接返回，不调用 loader、不 panic
        let v2 = cache
            .get_or_load_at(t0 + StdDuration::from_secs(1), || async {
                panic!("loader must not run on fresh cache hit")
            })
            .await
            .unwrap();
        assert_eq!(summary_tuple(&v2), summary_tuple(&summary_with_tag(42)));

        // 过期后 loader 失败仍返回 Err、不供旧值；下一次成功回源恢复
        let r_err = cache
            .get_or_load_at(t0 + SUMMARY_CACHE_TTL, || async {
                Err(AppError::internal("injected summary error after poison"))
            })
            .await;
        assert!(r_err.is_err());
        let v3 = cache
            .get_or_load_at(
                t0 + SUMMARY_CACHE_TTL + StdDuration::from_millis(1),
                || async { Ok(summary_with_tag(43)) },
            )
            .await
            .unwrap();
        assert_eq!(summary_tuple(&v3), summary_tuple(&summary_with_tag(43)));
    }

    #[tokio::test]
    async fn perf21_summary_cache_poisoned_slot_recovers_preexisting_cached_value() {
        let cache = Arc::new(SummaryCache::new());
        let t0 = Instant::now();
        let v0 = cache
            .get_or_load_at(t0, || async { Ok(summary_with_tag(99)) })
            .await
            .unwrap();
        assert_eq!(v0.sku_count, 99);

        poison_slot(&cache);

        // 毒锁保护槽内原有数据经 into_inner 恢复，TTL 内可直接读出
        let v1 = cache
            .get_or_load_at(t0 + StdDuration::from_secs(2), || async {
                panic!("loader must not run when preexisting cached value is fresh")
            })
            .await
            .unwrap();
        assert_eq!(summary_tuple(&v1), summary_tuple(&summary_with_tag(99)));
    }

    #[tokio::test]
    async fn perf21_summary_cache_loader_pool_acquire_error_not_cached_and_recovers() {
        let cache = SummaryCache::new();
        let closed_pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .connect_lazy("postgres://postgres:postgres@127.0.0.1:1/unused")
            .unwrap();
        closed_pool.close().await;

        let r = cache
            .get_or_load(|| async {
                let mut c = closed_pool
                    .acquire()
                    .await
                    .map_err(InventoryService::db_error)?;
                InventoryService::load_summary(&mut c).await
            })
            .await;
        assert!(
            r.is_err(),
            "pool acquire failure inside loader must propagate Err"
        );
        assert!(
            cache.fresh_at(Instant::now()).is_none(),
            "failed loader must not write cache slot"
        );

        // 下次请求再次回源成功后可正常写入并命中（模拟连接恢复）
        let v = cache
            .get_or_load(|| async { Ok(summary_with_tag(77)) })
            .await
            .unwrap();
        assert_eq!(v.sku_count, 77);
    }
}
