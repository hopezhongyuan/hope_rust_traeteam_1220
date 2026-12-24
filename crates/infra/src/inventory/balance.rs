use chrono::Duration;
use shop_domain::inventory::*;
use shop_domain::product::AppError;
use sqlx::{Postgres, QueryBuilder};

use super::model::{BalanceListRow, LedgerJoinRow};
use super::service::InventoryService;

impl InventoryService {
    fn push_balance_filters(
        qb: &mut QueryBuilder<'_, Postgres>,
        query: &InventoryBalanceQuery,
    ) -> Result<(), AppError> {
        qb.push(
            " FROM sku s JOIN product p ON p.id = s.product_id \
              LEFT JOIN category c ON c.id = p.category_id \
              LEFT JOIN inventory_balance b ON b.sku_id = s.id \
              WHERE s.deleted_at IS NULL",
        );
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

        let mut count_qb = QueryBuilder::<Postgres>::new("SELECT COUNT(*)");
        Self::push_balance_filters(&mut count_qb, &query)?;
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
        Self::push_balance_filters(&mut select_qb, &query)?;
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
