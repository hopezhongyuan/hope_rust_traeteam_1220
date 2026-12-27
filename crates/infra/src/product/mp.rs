use std::collections::HashMap;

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
        if !matches!(sort, "comprehensive" | "price_asc" | "price_desc" | "sales") {
            return Err(AppError::validation(
                "sort",
                "sort 只能为 comprehensive / price_asc / price_desc / sales",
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
        let use_sellable_price_sort =
            matches!(sort, "price_asc" | "price_desc") && self.inventory.is_connected();
        let (products, preloaded_stock) = if use_sellable_price_sort {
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
                // sales 本期无数据，按 0 处理，顺序与综合一致。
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
                    sales_30d: 0,
                    sales_pending: true,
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
            sales_pending: true,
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
