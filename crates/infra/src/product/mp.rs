use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use shop_domain::product::*;
use sqlx::{Postgres, QueryBuilder};

use super::model::*;
use super::service::ProductService;

impl ProductService {
    pub async fn list_categories_mp(&self) -> Result<MpCategoryTreeResponse, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let sql = format!(
            "SELECT {CATEGORY_COLUMNS} FROM category \
             WHERE deleted_at IS NULL AND status = 1 ORDER BY sort_no, id"
        );
        let rows = sqlx::query_as::<_, CategoryRow>(&sql)
            .fetch_all(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        let mut level1: Vec<&CategoryRow> = rows.iter().filter(|c| c.level == 1).collect();
        let level2: Vec<&CategoryRow> = rows.iter().filter(|c| c.level == 2).collect();
        level1.sort_by_key(|c| (c.sort_no, c.id));
        let items = level1
            .into_iter()
            .map(|parent| {
                let mut children: Vec<&CategoryRow> = level2
                    .iter()
                    .copied()
                    .filter(|child| child.parent_id == Some(parent.id))
                    .collect();
                children.sort_by_key(|c| (c.sort_no, c.id));
                MpCategoryNode {
                    id: parent.id,
                    name: parent.name.clone(),
                    image_url: parent.image_url.clone(),
                    image_placeholder: parent.image_url.is_none(),
                    sort_no: parent.sort_no,
                    children: children
                        .into_iter()
                        .map(|child| MpCategoryChild {
                            id: child.id,
                            name: child.name.clone(),
                            image_url: child.image_url.clone(),
                            image_placeholder: child.image_url.is_none(),
                            sort_no: child.sort_no,
                        })
                        .collect(),
                }
            })
            .collect();
        Ok(MpCategoryTreeResponse { items })
    }

    fn push_mp_filters(
        qb: &mut QueryBuilder<'_, Postgres>,
        query: &MpProductQuery,
    ) -> Result<(), AppError> {
        qb.push(" WHERE p.deleted_at IS NULL AND p.status = 'on_sale'");
        if let Some(category_id) = query.category_id {
            qb.push(" AND p.category_id = ").push_bind(category_id);
        }
        if let Some(keyword) = query
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let pattern = format!("%{}%", Self::escape_like(keyword));
            qb.push(" AND p.name ILIKE ")
                .push_bind(pattern)
                .push(" ESCAPE '!'");
        }
        Ok(())
    }

    /// 构造 price_asc / price_desc 的「窄 CTE 分页取 id + 本页回表」单条 SQL。
    ///
    /// 三段 CTE：
    /// - `candidates`（MATERIALIZED，仅窄列 id/price_min_cents/published_at）：候选商品，
    ///   `push_mp_filters` 在其 `FROM product p` 之后、闭合括号之前调用；
    /// - `sellable`：只在候选商品范围内求可售最低价——`sku.deleted_at IS NULL AND
    ///   sku.price_cents IS NOT NULL`、JOIN `inventory_balance` 且 `(on_hand - locked) > 0`、
    ///   `GROUP BY product_id` 取 `MIN(price_cents)`（本批不新增索引，sku 侧走既有
    ///   `idx_sku_product` 或顺序扫描，具体计划以实测 EXPLAIN 为准）；
    /// - `page_ids`：`COALESCE(sellable_min, price_min_cents)` 三级排序 + LIMIT/OFFSET 取本页 id。
    ///
    /// 排序键与 Rust 分支严格等价：`COALESCE(可售最低价, price_min_cents)` ASC/DESC NULLS LAST、
    /// `published_at DESC NULLS LAST`、`id DESC`。外层按 `page_ids` 排序键回表取完整商品列，
    /// 保证顺序与第 1 步一致；占位符连续编号（过滤参数在前，LIMIT / OFFSET 在后）。
    fn mp_price_sort_builder(
        query: &MpProductQuery,
        ascending: bool,
        page_size: u32,
        offset: i64,
    ) -> Result<QueryBuilder<'static, Postgres>, AppError> {
        let direction = if ascending { "ASC" } else { "DESC" };
        let mut qb = QueryBuilder::<Postgres>::new(
            "WITH candidates AS MATERIALIZED ( \
               SELECT p.id AS product_id, p.price_min_cents, p.published_at \
               FROM product p",
        );
        Self::push_mp_filters(&mut qb, query)?;
        qb.push(format!(
            "), sellable AS ( \
               SELECT s.product_id AS product_id, MIN(s.price_cents) AS sellable_min \
               FROM sku s \
               JOIN inventory_balance ib ON ib.sku_id = s.id \
               JOIN candidates c ON c.product_id = s.product_id \
               WHERE s.deleted_at IS NULL AND s.price_cents IS NOT NULL AND (ib.on_hand - ib.locked) > 0 \
               GROUP BY s.product_id \
             ), page_ids AS ( \
               SELECT c.product_id AS page_id, \
                      COALESCE(sellable.sellable_min, c.price_min_cents) AS sort_price, \
                      c.published_at AS sort_published_at \
               FROM candidates c \
               LEFT JOIN sellable ON sellable.product_id = c.product_id \
               ORDER BY COALESCE(sellable.sellable_min, c.price_min_cents) {direction} NULLS LAST, \
               c.published_at DESC NULLS LAST, c.product_id DESC \
               LIMIT "
        ))
        .push_bind(page_size as i64)
        .push(" OFFSET ")
        .push_bind(offset)
        .push(format!(
            ") SELECT {PRODUCT_COLUMNS} FROM page_ids JOIN product p ON p.id = page_ids.page_id \
             ORDER BY page_ids.sort_price {direction} NULLS LAST, \
             page_ids.sort_published_at DESC NULLS LAST, page_ids.page_id DESC"
        ));
        Ok(qb)
    }

    /// 构造 sales_desc / sales_asc 的「近 30 天支付件数 CTE 窄列分页 + 本页回表」单条 SQL。
    ///
    /// 口径与 analytics paid_qty 对齐：orders.paid_at 非空且落在闭区间
    /// [window_start, window_end]（由调用方用 Clock 计算后绑定，不用数据库 now()），
    /// 按 oi.spu_id 聚合 SUM(oi.qty)，不扣售后退款。
    ///
    /// 排序规则（0 销量在升序与降序均置后）：
    /// `(sort_sales = 0) ASC, sort_sales ASC|DESC, sort_published_at DESC NULLS LAST, id DESC`
    /// —— PostgreSQL 中 false < true，因此非 0 销量排前，0 销量（含无支付记录 COALESCE 为 0）
    /// 在两个方向都排最后；tie-breaker 与价格排序完全一致。所有值参数化绑定，direction 仅内部常量。
    ///
    /// `candidates` 用 NOT MATERIALIZED：消除多引用 CTE 的物化/并行屏障，使优化器可按筛选基数
    /// 自适应选择「候选商品 → idx_order_item_spu 索引 Nested Loop」（小分类/关键词）或
    /// 「近 30 天订单窗口并行 Hash 聚合 + LEFT JOIN 候选」（全量目录），两种形态均复用既有索引，
    /// 由 PostgreSQL top-N heapsort 在 SQL 内完成排序分页（25 字节窄行，几十 KB ~ 1MB 内存）。
    fn mp_sales_sort_builder(
        query: &MpProductQuery,
        ascending: bool,
        page_size: u32,
        offset: i64,
        window_start: DateTime<Utc>,
        window_end: DateTime<Utc>,
    ) -> Result<QueryBuilder<'static, Postgres>, AppError> {
        let direction = if ascending { "ASC" } else { "DESC" };
        let mut qb = QueryBuilder::<Postgres>::new(
            "WITH candidates AS NOT MATERIALIZED ( \
               SELECT p.id AS product_id, p.published_at \
               FROM product p",
        );
        Self::push_mp_filters(&mut qb, query)?;
        qb.push(
            "), sales AS ( \
               SELECT oi.spu_id AS product_id, SUM(oi.qty)::bigint AS sales_30d \
               FROM candidates c \
               JOIN order_item oi ON oi.spu_id = c.product_id \
               JOIN orders o ON o.id = oi.order_id \
               WHERE o.paid_at IS NOT NULL AND o.paid_at >= ",
        )
        .push_bind(window_start)
        .push(" AND o.paid_at <= ")
        .push_bind(window_end)
        .push(
            " GROUP BY oi.spu_id \
             ), page_ids AS ( \
               SELECT c.product_id AS page_id, COALESCE(sales.sales_30d, 0) AS sort_sales, \
               c.published_at AS sort_published_at \
               FROM candidates c \
               LEFT JOIN sales ON sales.product_id = c.product_id \
               ORDER BY (COALESCE(sales.sales_30d, 0) = 0) ASC, \
               COALESCE(sales.sales_30d, 0) ",
        )
        .push(direction)
        .push(" NULLS LAST, c.published_at DESC NULLS LAST, c.product_id DESC LIMIT ")
        .push_bind(page_size as i64)
        .push(" OFFSET ")
        .push_bind(offset)
        .push(format!(
            ") SELECT {PRODUCT_COLUMNS} FROM page_ids JOIN product p ON p.id = page_ids.page_id \
             ORDER BY (page_ids.sort_sales = 0) ASC, page_ids.sort_sales {direction}, \
             page_ids.sort_published_at DESC NULLS LAST, page_ids.page_id DESC"
        ));
        Ok(qb)
    }

    pub async fn list_products_mp(
        &self,
        query: MpProductQuery,
    ) -> Result<MpProductListResponse, AppError> {
        let sort = query
            .sort
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("comprehensive");
        if !matches!(
            sort,
            "comprehensive" | "price_asc" | "price_desc" | "sales_desc" | "sales_asc" | "sales"
        ) {
            return Err(AppError::validation(
                "sort",
                "sort 只能为 comprehensive / price_asc / price_desc / sales_desc / sales_asc / sales",
            ));
        }
        let (page, page_size) = Self::normalize_pagination(query.page, query.page_size, 20)?;
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;

        let mut count_qb = QueryBuilder::<Postgres>::new("SELECT COUNT(*) FROM product p");
        Self::push_mp_filters(&mut count_qb, &query)?;
        let total: i64 = count_qb
            .build_query_scalar()
            .fetch_one(&mut *conn)
            .await
            .map_err(Self::db_error)?;

        let offset = ((page - 1) as i64) * (page_size as i64);
        let window_end = self.now();
        let window_start = window_end - Duration::days(30);
        let is_sales_sort = matches!(sort, "sales_desc" | "sales_asc");
        let is_price_sort = matches!(sort, "price_asc" | "price_desc");
        let inventory_connected = self.inventory.is_connected();
        // 同库注入实时库存时，价格排序下沉为单条 SQL（CTE 分页 + 回表）；
        // 未注入 realtime_inventory 时保留原 Rust 全量排序分支（含其 mock/桩语义）。
        let use_sql_price_sort =
            is_price_sort && inventory_connected && self.realtime_inventory.is_some();
        let use_sellable_price_sort = is_price_sort && inventory_connected && !use_sql_price_sort;
        let (products, preloaded_stock) = if is_sales_sort {
            // 销量排序始终下推 SQL 分页，不依赖库存网关是否注入实时库存。
            let ascending = sort == "sales_asc";
            let mut qb = Self::mp_sales_sort_builder(
                &query,
                ascending,
                page_size,
                offset,
                window_start,
                window_end,
            )?;
            let products = qb
                .build_query_as::<ProductRow>()
                .fetch_all(&mut *conn)
                .await
                .map_err(Self::db_error)?;
            (products, None)
        } else if use_sql_price_sort {
            let ascending = sort == "price_asc";
            let mut qb = Self::mp_price_sort_builder(&query, ascending, page_size, offset)?;
            let products = qb
                .build_query_as::<ProductRow>()
                .fetch_all(&mut *conn)
                .await
                .map_err(Self::db_error)?;
            (products, None)
        } else if use_sellable_price_sort {
            let mut all_qb =
                QueryBuilder::<Postgres>::new(format!("SELECT {PRODUCT_COLUMNS} FROM product p"));
            Self::push_mp_filters(&mut all_qb, &query)?;
            let mut all_products = all_qb
                .build_query_as::<ProductRow>()
                .fetch_all(&mut *conn)
                .await
                .map_err(Self::db_error)?;
            let all_ids: Vec<i64> = all_products.iter().map(|product| product.id).collect();
            let price_rows: Vec<(i64, i64, Option<i32>)> = if all_ids.is_empty() {
                Vec::new()
            } else {
                sqlx::query_as(
                    "SELECT id, product_id, price_cents FROM sku \
                     WHERE product_id = ANY($1) AND deleted_at IS NULL",
                )
                .bind(&all_ids)
                .fetch_all(&mut *conn)
                .await
                .map_err(Self::db_error)?
            };
            let all_sku_ids: Vec<i64> = price_rows.iter().map(|(id, _, _)| *id).collect();
            let all_stock = self.fetch_stock_on(&mut conn, &all_sku_ids).await;
            let mut sellable_min: HashMap<i64, i32> = HashMap::new();
            if all_stock.connected {
                for (sku_id, product_id, price) in &price_rows {
                    let Some(price) = price else { continue };
                    if all_stock.map.get(sku_id).copied().unwrap_or(0) > 0 {
                        sellable_min
                            .entry(*product_id)
                            .and_modify(|current| {
                                if *price < *current {
                                    *current = *price;
                                }
                            })
                            .or_insert(*price);
                    }
                }
            }
            let ascending = sort == "price_asc";
            all_products.sort_by(|left, right| {
                let left_price = sellable_min.get(&left.id).copied().or(left.price_min_cents);
                let right_price = sellable_min
                    .get(&right.id)
                    .copied()
                    .or(right.price_min_cents);
                let price_order = match (left_price, right_price) {
                    (Some(a), Some(b)) => {
                        if ascending {
                            a.cmp(&b)
                        } else {
                            b.cmp(&a)
                        }
                    }
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                };
                price_order
                    .then_with(|| right.published_at.cmp(&left.published_at))
                    .then_with(|| right.id.cmp(&left.id))
            });
            let start = offset as usize;
            let end = ((offset + page_size as i64) as usize).min(all_products.len());
            let page_products = if start >= all_products.len() {
                Vec::new()
            } else {
                all_products[start..end].to_vec()
            };
            (page_products, Some(all_stock))
        } else {
            let mut select_qb =
                QueryBuilder::<Postgres>::new(format!("SELECT {PRODUCT_COLUMNS} FROM product p"));
            Self::push_mp_filters(&mut select_qb, &query)?;
            match sort {
                "price_asc" => {
                    select_qb.push(
                        " ORDER BY p.price_min_cents ASC NULLS LAST, p.published_at DESC NULLS LAST, p.id DESC",
                    );
                }
                "price_desc" => {
                    select_qb.push(
                        " ORDER BY p.price_min_cents DESC NULLS LAST, p.published_at DESC NULLS LAST, p.id DESC",
                    );
                }
                // 旧参数 sales 兼容占位：顺序与综合一致并返回 sales_pending=true；新前端请用 sales_desc/sales_asc。
                _ => {
                    select_qb.push(" ORDER BY p.published_at DESC NULLS LAST, p.id DESC");
                }
            }
            select_qb
                .push(" LIMIT ")
                .push_bind(page_size as i64)
                .push(" OFFSET ")
                .push_bind(offset);
            let products = select_qb
                .build_query_as::<ProductRow>()
                .fetch_all(&mut *conn)
                .await
                .map_err(Self::db_error)?;
            (products, None)
        };

        let product_ids: Vec<i64> = products.iter().map(|p| p.id).collect();
        let mut skus_by_product: HashMap<i64, Vec<i64>> = HashMap::new();
        let mut all_sku_ids: Vec<i64> = Vec::new();
        if !product_ids.is_empty() {
            let rows: Vec<(i64, i64)> = sqlx::query_as(
                "SELECT id, product_id FROM sku WHERE product_id = ANY($1) AND deleted_at IS NULL",
            )
            .bind(&product_ids)
            .fetch_all(&mut *conn)
            .await
            .map_err(Self::db_error)?;
            for (sku_id, product_id) in rows {
                skus_by_product.entry(product_id).or_default().push(sku_id);
                all_sku_ids.push(sku_id);
            }
        }
        let stock = match preloaded_stock {
            Some(stock) => stock,
            None => self.fetch_stock_on(&mut conn, &all_sku_ids).await,
        };

        // 本页商品近 30 天支付件数一次性批量聚合回填（无 N+1）；仅旧参数 sales 保留占位 0 + pending。
        let legacy_sales_pending = sort == "sales";
        let sales_by_product: HashMap<i64, i64> = if legacy_sales_pending || product_ids.is_empty()
        {
            HashMap::new()
        } else {
            let rows: Vec<(i64, i64)> = sqlx::query_as(
                "SELECT u.spu_id, COALESCE(SUM(oi.qty), 0)::bigint \
                     FROM unnest($1::bigint[]) AS u(spu_id) \
                     CROSS JOIN LATERAL ( \
                         SELECT oi.qty FROM order_item oi \
                         JOIN orders o ON o.id = oi.order_id \
                         WHERE oi.spu_id = u.spu_id AND o.paid_at IS NOT NULL \
                         AND o.paid_at >= $2 AND o.paid_at <= $3 \
                     ) oi \
                     GROUP BY u.spu_id",
            )
            .bind(&product_ids)
            .bind(window_start)
            .bind(window_end)
            .fetch_all(&mut *conn)
            .await
            .map_err(Self::db_error)?;
            rows.into_iter().collect()
        };

        let items = products
            .into_iter()
            .map(|product| {
                let sku_ids = skus_by_product
                    .get(&product.id)
                    .cloned()
                    .unwrap_or_default();
                let (stock_total, sold_out) = Self::sku_stock_summary(&sku_ids, &stock);
                MpProductCard {
                    id: product.id,
                    name: product.name,
                    category_id: product.category_id.unwrap_or(0),
                    main_image_url: product.main_image_url,
                    price_min_cents: product.price_min_cents,
                    price_max_cents: product.price_max_cents,
                    price_display: Self::price_display(
                        product.price_min_cents,
                        product.price_max_cents,
                    ),
                    sku_count: product.sku_count,
                    stock_total,
                    inventory_connected: stock.connected,
                    sold_out,
                    published_at: product.published_at,
                    sales_30d: if legacy_sales_pending {
                        0
                    } else {
                        sales_by_product.get(&product.id).copied().unwrap_or(0)
                    },
                    sales_pending: legacy_sales_pending,
                }
            })
            .collect::<Vec<_>>();
        let has_more = offset + (items.len() as i64) < total;
        Ok(MpProductListResponse {
            items,
            page,
            page_size,
            total,
            has_more,
            sales_pending: legacy_sales_pending,
            inventory_connected: stock.connected,
        })
    }

    pub async fn get_product_mp_detail(
        &self,
        product_id: i64,
    ) -> Result<MpProductDetail, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let product = sqlx::query_as::<_, ProductRow>(&format!(
            "SELECT {PRODUCT_COLUMNS} FROM product WHERE id = $1"
        ))
        .bind(product_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let Some(product) = product else {
            return Err(AppError::not_found("PRODUCT_NOT_FOUND", "商品不存在"));
        };
        if product.deleted_at.is_some() || product.status == "draft" {
            return Err(AppError::not_found("PRODUCT_NOT_FOUND", "商品不存在"));
        }
        if product.status == "off_sale" {
            return Err(AppError::new(
                ErrorKind::Conflict,
                "PRODUCT_OFF_SALE",
                "商品已下架",
            ));
        }

        let groups = Self::load_active_groups(&mut conn, product_id).await?;
        let skus = Self::load_active_skus(&mut conn, product_id).await?;
        let relations = Self::load_sku_relations(&mut conn, product_id).await?;
        let sku_ids: Vec<i64> = skus.iter().map(|sku| sku.id).collect();
        let stock = self.fetch_stock_on(&mut conn, &sku_ids).await;
        let (stock_total, _) = Self::sku_stock_summary(&sku_ids, &stock);
        let spec_groups = Self::build_spec_groups(&groups, &relations, &stock);

        let mut relation_map: HashMap<i64, Vec<&SkuRelationRow>> = HashMap::new();
        for rel in &relations {
            relation_map.entry(rel.sku_id).or_default().push(rel);
        }
        let mp_skus: Vec<MpSkuDto> = skus
            .iter()
            .filter_map(|sku| {
                let price_cents = sku.price_cents?;
                let rels = relation_map
                    .get(&sku.id)
                    .map(|v| v.as_slice())
                    .unwrap_or(&[]);
                let available_stock = stock.available(sku.id);
                Some(MpSkuDto {
                    id: sku.id,
                    price_cents,
                    price_display: format_cents(price_cents),
                    spec_text: sku.spec_text.clone(),
                    spec_value_ids: rels.iter().map(|r| r.spec_value_id).collect(),
                    available_stock,
                    sellable: available_stock.map(|available| available > 0),
                    sold_out: available_stock.map(|available| available == 0),
                })
            })
            .collect();
        let all_sold_out = stock.connected.then(|| {
            !mp_skus.is_empty()
                && mp_skus
                    .iter()
                    .all(|sku| sku.available_stock.unwrap_or(0) == 0)
        });
        let purchasable = stock
            .connected
            .then(|| mp_skus.iter().any(|sku| sku.sellable == Some(true)));

        Ok(MpProductDetail {
            id: product.id,
            name: product.name,
            category_id: product.category_id.unwrap_or(0),
            status: product.status,
            main_image_url: product.main_image_url,
            image_urls: Self::parse_string_vec(&product.image_urls),
            detail_html: product.detail_html,
            price_min_cents: product.price_min_cents,
            price_max_cents: product.price_max_cents,
            price_display: Self::price_display(product.price_min_cents, product.price_max_cents),
            sku_count: product.sku_count,
            stock_total,
            inventory_connected: stock.connected,
            sold_out: all_sold_out,
            all_sold_out,
            purchasable,
            published_at: product.published_at,
            exclude_member_discount: product.exclude_member_discount,
            purchase_limit: product.purchase_limit,
            sales_30d: 0,
            sales_pending: true,
            spec_groups,
            skus: mp_skus,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn mp_query(category_id: Option<i64>, keyword: Option<&str>, sort: &str) -> MpProductQuery {
        MpProductQuery {
            category_id,
            keyword: keyword.map(str::to_string),
            sort: Some(sort.to_string()),
            page: Some(2),
            page_size: Some(20),
        }
    }

    fn assert_placeholders_continuous(sql: &str, expected: usize) {
        for index in 1..=expected {
            let marker = format!("${index}");
            assert_eq!(
                sql.matches(&marker).count(),
                1,
                "占位符 {marker} 应恰好出现一次: {sql}"
            );
        }
        let extra = format!("${}", expected + 1);
        assert!(!sql.contains(&extra), "不应出现多余占位符 {extra}: {sql}");
    }

    #[test]
    fn mp_price_sort_builder_asc_with_filters_keeps_structure_and_placeholder_order() {
        let query = mp_query(Some(7), Some("针!%_织"), "price_asc");
        let qb = ProductService::mp_price_sort_builder(&query, true, 20, 40).unwrap();
        let sql = qb.sql().to_string();

        // 1) 三段 CTE 结构：candidates → sellable → page_ids，外层回表。
        assert!(
            sql.starts_with("WITH candidates AS MATERIALIZED ("),
            "{sql}"
        );
        assert!(
            sql.contains(
                "SELECT p.id AS product_id, p.price_min_cents, p.published_at FROM product p"
            ),
            "{sql}"
        );

        // 2) push_mp_filters 必须在 candidate 的 FROM product p 之后、闭合括号之前。
        let from_product = sql
            .find("FROM product p")
            .expect("candidate FROM product p");
        let filter_where = sql
            .find("WHERE p.deleted_at IS NULL AND p.status = 'on_sale'")
            .expect("push_mp_filters WHERE");
        let candidate_close = sql.find("), sellable AS (").expect("candidate close");
        let sellable_close = sql.find("), page_ids AS (").expect("sellable close");
        let page_ids_close = sql.find(") SELECT ").expect("page_ids close");
        let outer_from = sql
            .find("FROM page_ids JOIN product p")
            .expect("outer join");
        assert!(from_product < filter_where, "{sql}");
        assert!(filter_where < candidate_close, "{sql}");
        assert!(candidate_close < sellable_close, "{sql}");
        assert!(sellable_close < page_ids_close, "{sql}");
        assert!(page_ids_close < outer_from, "{sql}");
        assert!(sql.contains("AND p.category_id = $1"), "{sql}");
        assert!(sql.contains("AND p.name ILIKE $2 ESCAPE '!'"), "{sql}");

        // 3) 可售最低价口径：仅候选商品、未删除且有价 SKU、可用库存 > 0，按 product_id 取 MIN。
        let sellable_sql = &sql[candidate_close..sellable_close];
        assert!(
            sellable_sql
                .contains("SELECT s.product_id AS product_id, MIN(s.price_cents) AS sellable_min"),
            "{sellable_sql}"
        );
        assert!(
            sellable_sql.contains(
                "FROM sku s JOIN inventory_balance ib ON ib.sku_id = s.id JOIN candidates c ON c.product_id = s.product_id"
            ),
            "{sellable_sql}"
        );
        assert!(
            sellable_sql.contains(
                "WHERE s.deleted_at IS NULL AND s.price_cents IS NOT NULL AND (ib.on_hand - ib.locked) > 0"
            ),
            "{sellable_sql}"
        );
        assert!(
            sellable_sql.contains("GROUP BY s.product_id"),
            "{sellable_sql}"
        );

        // 4) 排序键三级语义与分页参数在 page_ids 内，占位符连续：$1 分类、$2 关键词、$3 LIMIT、$4 OFFSET。
        let page_ids_sql = &sql[sellable_close..page_ids_close];
        assert!(
            page_ids_sql.contains(
                "SELECT c.product_id AS page_id, COALESCE(sellable.sellable_min, c.price_min_cents) AS sort_price, c.published_at AS sort_published_at FROM candidates c LEFT JOIN sellable ON sellable.product_id = c.product_id"
            ),
            "{page_ids_sql}"
        );
        assert!(
            page_ids_sql.contains(
                "ORDER BY COALESCE(sellable.sellable_min, c.price_min_cents) ASC NULLS LAST, c.published_at DESC NULLS LAST, c.product_id DESC LIMIT $3 OFFSET $4"
            ),
            "{page_ids_sql}"
        );
        assert_placeholders_continuous(&sql, 4);

        // 5) 回表按 page_ids 的排序键还原第 1 步顺序，字段仍取完整商品列，且不再追加绑定参数。
        let outer_sql = &sql[page_ids_close..];
        let outer_select = format!(
            ") SELECT {PRODUCT_COLUMNS} FROM page_ids JOIN product p ON p.id = page_ids.page_id"
        );
        assert!(outer_sql.contains(&outer_select), "{outer_sql}");
        assert!(
            outer_sql.contains(
                "ORDER BY page_ids.sort_price ASC NULLS LAST, page_ids.sort_published_at DESC NULLS LAST, page_ids.page_id DESC"
            ),
            "{outer_sql}"
        );
        assert!(
            outer_sql
                .ends_with("page_ids.sort_published_at DESC NULLS LAST, page_ids.page_id DESC"),
            "{outer_sql}"
        );
        assert!(!outer_sql.contains('$'), "{outer_sql}");
    }

    #[test]
    fn mp_price_sort_builder_desc_without_filters_uses_desc_and_two_binds() {
        let query = mp_query(None, None, "price_desc");
        let qb = ProductService::mp_price_sort_builder(&query, false, 10, 0).unwrap();
        let sql = qb.sql().to_string();
        assert!(
            sql.contains("WHERE p.deleted_at IS NULL AND p.status = 'on_sale'), sellable AS ("),
            "{sql}"
        );
        assert!(
            sql.contains(
                "ORDER BY COALESCE(sellable.sellable_min, c.price_min_cents) DESC NULLS LAST, c.published_at DESC NULLS LAST, c.product_id DESC LIMIT $1 OFFSET $2)"
            ),
            "{sql}"
        );
        assert!(
            sql.contains(
                "ORDER BY page_ids.sort_price DESC NULLS LAST, page_ids.sort_published_at DESC NULLS LAST, page_ids.page_id DESC"
            ),
            "{sql}"
        );
        assert!(!sql.contains("p.category_id"), "{sql}");
        assert!(!sql.contains("ILIKE"), "{sql}");
        assert_placeholders_continuous(&sql, 2);
    }

    #[test]
    fn mp_price_sort_builder_keyword_only_uses_single_filter_bind() {
        let query = mp_query(None, Some("衬衫"), "price_asc");
        let qb = ProductService::mp_price_sort_builder(&query, true, 100, 0).unwrap();
        let sql = qb.sql().to_string();
        assert!(sql.contains("AND p.name ILIKE $1 ESCAPE '!'"), "{sql}");
        assert!(
            sql.contains("c.published_at DESC NULLS LAST, c.product_id DESC LIMIT $2 OFFSET $3)"),
            "{sql}"
        );
        assert_placeholders_continuous(&sql, 3);
    }

    #[test]
    fn mp_sales_sort_builder_desc_with_filters_structure_and_placeholders() {
        let query = mp_query(Some(7), Some("针!%_织"), "sales_desc");
        let start = Utc.with_ymd_and_hms(2026, 11, 19, 2, 0, 0).unwrap();
        let end = Utc.with_ymd_and_hms(2026, 12, 19, 2, 0, 0).unwrap();
        let qb = ProductService::mp_sales_sort_builder(&query, false, 20, 40, start, end).unwrap();
        let sql = qb.sql().to_string();

        // 1) 三段 CTE：candidates → sales → page_ids → 外层按 page_ids 排序键回表。
        assert!(
            sql.starts_with("WITH candidates AS NOT MATERIALIZED ("),
            "{sql}"
        );
        assert!(
            sql.contains("SELECT p.id AS product_id, p.published_at FROM product p"),
            "{sql}"
        );
        let filter_where = sql
            .find("WHERE p.deleted_at IS NULL AND p.status = 'on_sale'")
            .expect("push_mp_filters WHERE");
        let candidate_close = sql.find("), sales AS (").expect("candidate close");
        let sales_close = sql.find("), page_ids AS (").expect("sales close");
        let page_ids_close = sql.find(") SELECT ").expect("page_ids close");
        assert!(filter_where < candidate_close, "{sql}");
        assert!(candidate_close < sales_close, "{sql}");
        assert!(sales_close < page_ids_close, "{sql}");
        assert!(sql.contains("AND p.category_id = $1"), "{sql}");
        assert!(sql.contains("AND p.name ILIKE $2 ESCAPE '!'"), "{sql}");

        // 2) 窗口绑定与 paid_at 口径：不用 SQL now()，按 spu_id 求 SUM(qty)。
        let sales_sql = &sql[candidate_close..sales_close];
        assert!(
            sales_sql.contains(
                "WHERE o.paid_at IS NOT NULL AND o.paid_at >= $3 AND o.paid_at <= $4 GROUP BY oi.spu_id"
            ),
            "{sales_sql}"
        );
        assert!(
            sales_sql.contains("SUM(oi.qty)::bigint AS sales_30d"),
            "{sales_sql}"
        );
        assert!(
            !sql.contains("now()"),
            "窗口必须参数绑定而非 SQL now(): {sql}"
        );

        // 3) 排序与分页全部下推 SQL：0 销量置后 ASC，非 0 按方向 DESC，tie-breaker 固定，LIMIT/OFFSET 绑定。
        let page_ids_sql = &sql[sales_close..page_ids_close];
        assert!(
            page_ids_sql.contains(
                "ORDER BY (COALESCE(sales.sales_30d, 0) = 0) ASC, COALESCE(sales.sales_30d, 0) DESC NULLS LAST, c.published_at DESC NULLS LAST, c.product_id DESC LIMIT $5 OFFSET $6"
            ),
            "{page_ids_sql}"
        );
        assert_placeholders_continuous(&sql, 6);

        let outer_sql = &sql[page_ids_close..];
        assert!(
            outer_sql.contains(
                "ORDER BY (page_ids.sort_sales = 0) ASC, page_ids.sort_sales DESC, page_ids.sort_published_at DESC NULLS LAST, page_ids.page_id DESC"
            ),
            "{outer_sql}"
        );
        assert!(!outer_sql.contains('$'), "{outer_sql}");
    }

    #[test]
    fn mp_sales_sort_builder_asc_without_filters_uses_asc_and_four_binds() {
        let query = mp_query(None, None, "sales_asc");
        let start = Utc.with_ymd_and_hms(2026, 11, 19, 2, 0, 0).unwrap();
        let end = Utc.with_ymd_and_hms(2026, 12, 19, 2, 0, 0).unwrap();
        let qb = ProductService::mp_sales_sort_builder(&query, true, 10, 0, start, end).unwrap();
        let sql = qb.sql().to_string();
        assert!(
            sql.contains("WHERE p.deleted_at IS NULL AND p.status = 'on_sale'), sales AS ("),
            "{sql}"
        );
        assert!(
            sql.contains("WHERE o.paid_at IS NOT NULL AND o.paid_at >= $1 AND o.paid_at <= $2"),
            "{sql}"
        );
        assert!(
            sql.contains(
                "ORDER BY (COALESCE(sales.sales_30d, 0) = 0) ASC, COALESCE(sales.sales_30d, 0) ASC NULLS LAST, c.published_at DESC NULLS LAST, c.product_id DESC LIMIT $3 OFFSET $4)"
            ),
            "{sql}"
        );
        assert!(
            sql.contains(
                "ORDER BY (page_ids.sort_sales = 0) ASC, page_ids.sort_sales ASC, page_ids.sort_published_at DESC NULLS LAST, page_ids.page_id DESC"
            ),
            "{sql}"
        );
        assert!(!sql.contains("p.category_id"), "{sql}");
        assert!(!sql.contains("ILIKE"), "{sql}");
        assert_placeholders_continuous(&sql, 4);
    }
}
