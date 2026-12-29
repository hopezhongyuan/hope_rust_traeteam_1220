use chrono::Duration;
use shop_domain::inventory::*;
use shop_domain::product::AppError;
use sqlx::{Postgres, QueryBuilder};

use super::model::{BalanceListRow, LedgerJoinRow};
use super::service::InventoryService;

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

        let summary = Self::load_summary(&mut conn).await?;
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
        let mut select_qb = QueryBuilder::<Postgres>::new(
            "SELECT l.id, l.sku_id, s.code AS sku_code, p.name AS product_name, s.spec_text, \
                    l.biz_type, l.change_qty, l.on_hand_before, l.on_hand_after, \
                    l.locked_before, l.locked_after, l.doc_type, l.doc_no, \
                    l.idempotency_key, l.operator_id, l.operator_name, l.created_at \
             FROM inventory_ledger l \
             LEFT JOIN sku s ON s.id = l.sku_id \
             LEFT JOIN product p ON p.id = s.product_id \
             WHERE l.created_at >= ",
        );
        select_qb.push_bind(cutoff);
        Self::push_ledger_filters(&mut select_qb, &query)?;
        select_qb
            .push(" ORDER BY l.id DESC LIMIT ")
            .push_bind(page_size as i64)
            .push(" OFFSET ")
            .push_bind(offset);
        let rows = select_qb
            .build_query_as::<LedgerJoinRow>()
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
