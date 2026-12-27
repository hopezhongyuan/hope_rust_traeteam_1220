//! 11 购物车核心服务：列表、加购、改量、删除、勾选/全选、失效清理与登录合并。

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use sqlx::{PgConnection, PgPool};

use shop_domain::cart::*;
use shop_domain::product::{AppError, Clock};

use crate::inventory::InventoryService;

use super::limit::{
    lock_purchase_limit_product, lock_purchase_limit_products, occupied_purchase_qty,
    occupied_purchase_qty_map,
};
use super::model::{CartItemJoinRow, CartSkuRow};

const CART_USER_LOCK_PREFIX: &str = "cart:user";

pub struct CartService {
    pool: PgPool,
    inventory_service: Arc<InventoryService>,
    clock: Arc<dyn Clock>,
    write_rate: Mutex<HashMap<i64, VecDeque<Instant>>>,
}

struct ResolvedCart {
    all: Vec<CartItemView>,
    valid: Vec<CartItemView>,
    invalid: Vec<CartItemView>,
    summary: CartSummaryView,
    adjustments: Vec<CartAdjustmentView>,
}

struct ResolvedTemp {
    row: CartItemJoinRow,
    product_id: i64,
    product_name: String,
    spec_text: String,
    image_url: String,
    price_cents: i32,
    available_stock: i64,
    purchase_limit: i32,
    valid: bool,
    invalid_reason: Option<String>,
    invalid_label: Option<String>,
    qty: i32,
}

struct QtyClampOutcome {
    qty: i32,
    adjusted: bool,
    reason: Option<String>,
}

struct CartMutationContext {
    product_id: i64,
    sku_id: i64,
    available_stock: i64,
    purchase_limit: i32,
    purchased_qty: i32,
    other_cart_qty: i64,
    qty: i32,
    created: bool,
}

fn db_error(err: sqlx::Error) -> AppError {
    tracing::error!(error = %err, "cart database error");
    AppError::internal("数据库操作失败")
}

fn truncate_i64_to_i32(value: i64) -> i32 {
    value.clamp(0, i32::MAX as i64) as i32
}

impl CartService {
    pub fn new(
        pool: PgPool,
        inventory_service: Arc<InventoryService>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            pool,
            inventory_service,
            clock,
            write_rate: Mutex::new(HashMap::new()),
        }
    }

    fn now(&self) -> DateTime<Utc> {
        self.clock.now()
    }

    fn check_write_rate(&self, user_id: i64) -> Result<(), AppError> {
        let mut guard = self
            .write_rate
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let now = Instant::now();
        let window = Duration::from_secs(CART_WRITE_RATE_WINDOW_SECONDS);
        let entries = guard.entry(user_id).or_default();
        while let Some(front) = entries.front() {
            if now.duration_since(*front) >= window {
                entries.pop_front();
            } else {
                break;
            }
        }
        if entries.len() >= CART_WRITE_RATE_LIMIT {
            return Err(AppError::too_many_requests(
                "CART_RATE_LIMITED",
                format!(
                    "操作过于频繁，每分钟最多 {} 次写操作，请稍后重试",
                    CART_WRITE_RATE_LIMIT
                ),
            ));
        }
        entries.push_back(now);
        Ok(())
    }

    async fn lock_cart_user(conn: &mut PgConnection, user_id: i64) -> Result<(), AppError> {
        let key = format!("{CART_USER_LOCK_PREFIX}:{user_id}");
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1)::bigint)")
            .bind(key)
            .execute(&mut *conn)
            .await
            .map_err(db_error)?;
        Ok(())
    }

    async fn load_cart_rows(
        conn: &mut PgConnection,
        user_id: i64,
    ) -> Result<Vec<CartItemJoinRow>, AppError> {
        sqlx::query_as::<_, CartItemJoinRow>(
            "SELECT c.id, c.user_id, c.sku_id, c.qty, c.selected, c.created_at, c.updated_at, \
                    (s.id IS NOT NULL) AS sku_exists, s.product_id, \
                    COALESCE(p.name, '') AS product_name, \
                    COALESCE(p.main_image_url, '') AS image_url, \
                    COALESCE(s.spec_text, '') AS spec_text, \
                    s.price_cents, p.status AS product_status, \
                    p.deleted_at AS product_deleted_at, s.deleted_at AS sku_deleted_at, \
                    p.purchase_limit \
             FROM cart_item c \
             LEFT JOIN sku s ON s.id = c.sku_id \
             LEFT JOIN product p ON p.id = s.product_id \
             WHERE c.user_id = $1 \
             ORDER BY c.updated_at DESC, c.id DESC",
        )
        .bind(user_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(db_error)
    }

    async fn load_sku_detail(
        conn: &mut PgConnection,
        sku_id: i64,
    ) -> Result<Option<CartSkuRow>, AppError> {
        sqlx::query_as::<_, CartSkuRow>(
            "SELECT s.id AS sku_id, p.id AS product_id, p.name AS product_name, \
                    s.spec_text AS sku_spec, COALESCE(p.main_image_url, '') AS image_url, \
                    COALESCE(s.price_cents, 0) AS unit_price, p.status AS product_status, \
                    p.deleted_at AS product_deleted_at, s.deleted_at AS sku_deleted_at, \
                    p.purchase_limit \
             FROM sku s JOIN product p ON p.id = s.product_id \
             WHERE s.id = $1",
        )
        .bind(sku_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(db_error)
    }

    async fn other_cart_product_qty(
        conn: &mut PgConnection,
        user_id: i64,
        product_id: i64,
        exclude_sku_id: i64,
    ) -> Result<i64, AppError> {
        let qty: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(c.qty), 0)::bigint \
             FROM cart_item c JOIN sku s ON s.id = c.sku_id \
             WHERE c.user_id = $1 AND s.product_id = $2 AND c.sku_id <> $3",
        )
        .bind(user_id)
        .bind(product_id)
        .bind(exclude_sku_id)
        .fetch_one(&mut *conn)
        .await
        .map_err(db_error)?;
        Ok(qty.max(0))
    }

    fn clamp_with_message(requested: i32, available: i64) -> QtyClampOutcome {
        let (qty, reason) = clamp_qty_to_sellable(requested, available);
        if qty == requested && reason.is_none() {
            return QtyClampOutcome {
                qty,
                adjusted: false,
                reason: None,
            };
        }
        QtyClampOutcome {
            qty,
            adjusted: true,
            reason: Some(reason.unwrap_or("stock").to_string()),
        }
    }

    async fn resolve_cart_on(
        &self,
        conn: &mut PgConnection,
        user_id: i64,
        apply_truncation: bool,
    ) -> Result<ResolvedCart, AppError> {
        let rows = Self::load_cart_rows(conn, user_id).await?;
        let sku_ids: Vec<i64> = rows.iter().map(|row| row.sku_id).collect();
        let stock_map = self
            .inventory_service
            .available_stock_on(&mut *conn, &sku_ids)
            .await?;
        let occupied_map = occupied_purchase_qty_map(&mut *conn, user_id).await?;

        let mut temps: Vec<ResolvedTemp> = Vec::with_capacity(rows.len());
        let mut adjustments: Vec<CartAdjustmentView> = Vec::new();
        for row in rows {
            let available_stock = stock_map.get(&row.sku_id).copied().unwrap_or(0).max(0);
            let product_id = row.product_id.unwrap_or(0);
            let purchase_limit = row.purchase_limit.unwrap_or(0).max(0);
            let price_cents = row.price_cents.unwrap_or(0);
            let listing_ok = row.sku_exists
                && row.product_id.is_some()
                && row.sku_deleted_at.is_none()
                && row.product_deleted_at.is_none()
                && row.product_status.as_deref() == Some("on_sale")
                && price_cents >= 1;
            let (valid, invalid_reason, invalid_label) = if !listing_ok {
                (
                    false,
                    Some("off_shelf".to_string()),
                    Some("已下架".to_string()),
                )
            } else if available_stock <= 0 {
                (
                    false,
                    Some("sold_out".to_string()),
                    Some("已售罄".to_string()),
                )
            } else {
                (true, None, None)
            };
            let mut qty = row.qty;
            if valid && apply_truncation {
                let cap = available_stock.min(i64::from(CART_MAX_QTY)) as i32;
                if qty > cap {
                    let previous = qty;
                    qty = cap.max(1);
                    sqlx::query("UPDATE cart_item SET qty = $3 WHERE id = $1 AND user_id = $2")
                        .bind(row.id)
                        .bind(user_id)
                        .bind(qty)
                        .execute(&mut *conn)
                        .await
                        .map_err(db_error)?;
                    let reason = if available_stock < i64::from(CART_MAX_QTY) {
                        "stock"
                    } else {
                        "qty_limit"
                    };
                    let message = if reason == "stock" {
                        format!("库存仅剩 {qty} 件，数量已调整")
                    } else {
                        format!("单件商品最多购买 {CART_MAX_QTY} 件，数量已调整")
                    };
                    adjustments.push(CartAdjustmentView {
                        sku_id: row.sku_id,
                        previous_qty: previous,
                        qty,
                        reason: reason.to_string(),
                        message,
                    });
                }
            }
            temps.push(ResolvedTemp {
                product_id,
                product_name: row.product_name.clone(),
                spec_text: row.spec_text.clone(),
                image_url: row.image_url.clone(),
                price_cents,
                available_stock,
                purchase_limit,
                valid,
                invalid_reason,
                invalid_label,
                qty,
                row,
            });
        }

        let mut product_valid_qty: HashMap<i64, i64> = HashMap::new();
        for temp in &temps {
            if temp.valid && temp.product_id > 0 {
                *product_valid_qty.entry(temp.product_id).or_insert(0) += i64::from(temp.qty);
            }
        }

        let mut valid_views = Vec::new();
        let mut invalid_views = Vec::new();
        for temp in temps {
            let purchased_qty = occupied_map
                .get(&temp.product_id)
                .copied()
                .unwrap_or(0)
                .max(0);
            let remaining_purchasable = if temp.purchase_limit > 0 {
                let other = product_valid_qty
                    .get(&temp.product_id)
                    .copied()
                    .unwrap_or(0)
                    - if temp.valid { i64::from(temp.qty) } else { 0 };
                truncate_i64_to_i32(
                    i64::from(temp.purchase_limit) - i64::from(purchased_qty) - other.max(0),
                )
            } else {
                temp.available_stock.min(i64::from(CART_MAX_QTY)).max(0) as i32
            };
            let selected = temp.valid && temp.row.selected;
            let status = if temp.valid {
                "valid".to_string()
            } else {
                temp.invalid_reason
                    .clone()
                    .unwrap_or_else(|| "off_shelf".to_string())
            };
            let line_amount_cents = if temp.valid {
                i64::from(temp.price_cents) * i64::from(temp.qty)
            } else {
                0
            };
            let view = CartItemView {
                id: temp.row.id,
                sku_id: temp.row.sku_id,
                product_id: temp.product_id,
                product_name: temp.product_name,
                spec_text: temp.spec_text,
                image_url: temp.image_url,
                price_cents: temp.price_cents,
                qty: temp.qty,
                available_stock: temp.available_stock,
                purchase_limit: temp.purchase_limit,
                purchased_qty,
                remaining_purchasable,
                selected,
                valid: temp.valid,
                status,
                invalid_reason: temp.invalid_reason,
                invalid_label: temp.invalid_label,
                line_amount_cents,
                created_at: temp.row.created_at,
                updated_at: temp.row.updated_at,
            };
            if temp.valid {
                valid_views.push(view);
            } else {
                invalid_views.push(view);
            }
        }

        let summary = Self::build_summary(&valid_views, &invalid_views);
        let mut all = Vec::with_capacity(valid_views.len() + invalid_views.len());
        all.extend(valid_views.iter().cloned());
        all.extend(invalid_views.iter().cloned());
        Ok(ResolvedCart {
            all,
            valid: valid_views,
            invalid: invalid_views,
            summary,
            adjustments,
        })
    }

    fn build_summary(valid: &[CartItemView], invalid: &[CartItemView]) -> CartSummaryView {
        let mut selected_qty: i32 = 0;
        let mut selected_amount_cents: i64 = 0;
        let mut valid_qty: i32 = 0;
        for item in valid {
            valid_qty = valid_qty.saturating_add(item.qty);
            if item.selected {
                selected_qty = selected_qty.saturating_add(item.qty);
                selected_amount_cents = selected_amount_cents
                    .saturating_add(i64::from(item.price_cents) * i64::from(item.qty));
            }
        }
        let invalid_qty: i32 = invalid.iter().map(|item| item.qty).sum();
        let all_selected = !valid.is_empty() && valid.iter().all(|item| item.selected);
        CartSummaryView {
            selected_qty,
            selected_amount_cents,
            selected_amount: format_cents(selected_amount_cents),
            valid_count: valid.len() as i32,
            invalid_count: invalid.len() as i32,
            valid_qty,
            total_qty: valid_qty.saturating_add(invalid_qty),
            all_selected,
        }
    }

    fn paginate(items: Vec<CartItemView>, page: u32, page_size: u32) -> (Vec<CartItemView>, bool) {
        let total = items.len();
        let offset = ((page.saturating_sub(1)) as usize).saturating_mul(page_size as usize);
        if offset >= total {
            return (Vec::new(), false);
        }
        let end = (offset + page_size as usize).min(total);
        let page_items = items[offset..end].to_vec();
        let has_more = end < total;
        (page_items, has_more)
    }

    pub async fn list(&self, user_id: i64, query: CartListQuery) -> Result<CartResponse, AppError> {
        let page = query.page.unwrap_or(1).max(1);
        let page_size = query.page_size.unwrap_or(CART_PAGE_SIZE).clamp(1, 100);
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        // 列表自动截断写回与读取同事务，避免并发读到截断前数量。
        let resolved = self.resolve_cart_on(&mut tx, user_id, true).await?;
        tx.commit().await.map_err(db_error)?;
        let total = resolved.all.len() as i64;
        let (items, has_more) = Self::paginate(resolved.all, page, page_size);
        Ok(CartResponse {
            items,
            valid_items: resolved.valid,
            invalid_items: resolved.invalid,
            summary: resolved.summary,
            adjustments: resolved.adjustments,
            page,
            page_size,
            total,
            has_more,
        })
    }

    pub async fn add_item(
        &self,
        user_id: i64,
        cmd: CartAddCommand,
    ) -> Result<CartItemMutationResponse, AppError> {
        self.check_write_rate(user_id)?;
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        Self::lock_cart_user(&mut tx, user_id).await?;

        let Some(sku) = Self::load_sku_detail(&mut tx, cmd.sku_id).await? else {
            return Err(AppError::not_found(
                "SKU_NOT_FOUND",
                format!("SKU {} 不存在", cmd.sku_id),
            ));
        };
        if !sku.is_sellable_listing() {
            return Err(cart_sku_off_shelf(cmd.sku_id));
        }
        lock_purchase_limit_product(&mut tx, user_id, sku.product_id).await?;
        let available_stock = self
            .inventory_service
            .available_stock_on(&mut tx, &[cmd.sku_id])
            .await?
            .get(&cmd.sku_id)
            .copied()
            .unwrap_or(0)
            .max(0);
        if available_stock <= 0 {
            return Err(cart_sku_sold_out(cmd.sku_id));
        }

        let existing: Option<(i64, i32)> = sqlx::query_as(
            "SELECT id, qty FROM cart_item WHERE user_id = $1 AND sku_id = $2 FOR UPDATE",
        )
        .bind(user_id)
        .bind(cmd.sku_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;

        if existing.is_none() {
            let count: i64 =
                sqlx::query_scalar("SELECT COUNT(*) FROM cart_item WHERE user_id = $1")
                    .bind(user_id)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(db_error)?;
            if count >= CART_MAX_SKUS {
                return Err(AppError::conflict(
                    "CART_LIMIT_EXCEEDED",
                    format!("购物车最多保存 {CART_MAX_SKUS} 件商品，请先删除部分商品"),
                )
                .with_details(serde_json::json!({ "limit": CART_MAX_SKUS })));
            }
        }

        let existing_qty = existing.as_ref().map(|(_, qty)| *qty).unwrap_or(0);
        let requested_total = existing_qty.saturating_add(cmd.qty);
        let purchase_limit = sku.purchase_limit;
        let purchased_qty = occupied_purchase_qty(&mut tx, user_id, sku.product_id).await?;
        let other_cart_qty =
            Self::other_cart_product_qty(&mut tx, user_id, sku.product_id, cmd.sku_id).await?;
        if purchase_limit > 0
            && i64::from(purchased_qty) + other_cart_qty + i64::from(requested_total)
                > i64::from(purchase_limit)
        {
            return Err(purchase_limit_exceeded(
                sku.product_id,
                cmd.sku_id,
                purchase_limit,
                purchased_qty,
                truncate_i64_to_i32(other_cart_qty.saturating_add(i64::from(existing_qty))),
                cmd.qty,
            ));
        }

        let clamp = Self::clamp_with_message(requested_total, available_stock);
        let created = existing.is_none();
        if let Some((id, _)) = existing {
            sqlx::query(
                "UPDATE cart_item SET qty = $3, updated_at = $4 WHERE id = $1 AND user_id = $2",
            )
            .bind(id)
            .bind(user_id)
            .bind(clamp.qty)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        } else {
            sqlx::query(
                "INSERT INTO cart_item (user_id, sku_id, qty, selected, created_at, updated_at) \
                 VALUES ($1, $2, $3, true, $4, $4)",
            )
            .bind(user_id)
            .bind(cmd.sku_id)
            .bind(clamp.qty)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        }

        let resolved = self.resolve_cart_on(&mut tx, user_id, false).await?;
        let item = resolved
            .all
            .into_iter()
            .find(|view| view.sku_id == cmd.sku_id);
        tx.commit().await.map_err(db_error)?;
        let ctx = CartMutationContext {
            product_id: sku.product_id,
            sku_id: cmd.sku_id,
            available_stock,
            purchase_limit,
            purchased_qty,
            other_cart_qty,
            qty: clamp.qty,
            created,
        };
        Ok(Self::mutation_response(
            &ctx,
            requested_total,
            clamp.adjusted,
            clamp.reason,
            item,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn mutation_response(
        ctx: &CartMutationContext,
        requested_qty: i32,
        adjusted: bool,
        adjusted_reason: Option<String>,
        item: Option<CartItemView>,
    ) -> CartItemMutationResponse {
        let remaining_purchasable = if ctx.purchase_limit > 0 {
            truncate_i64_to_i32(
                i64::from(ctx.purchase_limit) - i64::from(ctx.purchased_qty) - ctx.other_cart_qty,
            )
        } else {
            ctx.available_stock.min(i64::from(CART_MAX_QTY)).max(0) as i32
        };
        CartItemMutationResponse {
            sku_id: ctx.sku_id,
            product_id: ctx.product_id,
            requested_qty,
            qty: ctx.qty,
            adjusted,
            adjusted_reason,
            available_stock: ctx.available_stock,
            purchase_limit: ctx.purchase_limit,
            purchased_qty: ctx.purchased_qty,
            remaining_purchasable,
            created: ctx.created,
            item,
        }
    }

    pub async fn update_item(
        &self,
        user_id: i64,
        sku_id: i64,
        cmd: CartUpdateCommand,
    ) -> Result<CartItemMutationResponse, AppError> {
        self.check_write_rate(user_id)?;
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        Self::lock_cart_user(&mut tx, user_id).await?;
        let existing: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM cart_item WHERE user_id = $1 AND sku_id = $2 FOR UPDATE",
        )
        .bind(user_id)
        .bind(sku_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        let Some(item_id) = existing else {
            return Err(AppError::not_found(
                "CART_ITEM_NOT_FOUND",
                "购物车中不存在该商品",
            ));
        };

        let Some(sku) = Self::load_sku_detail(&mut tx, sku_id).await? else {
            return Err(cart_sku_off_shelf(sku_id));
        };
        if !sku.is_sellable_listing() {
            return Err(cart_sku_off_shelf(sku_id));
        }
        lock_purchase_limit_product(&mut tx, user_id, sku.product_id).await?;
        let available_stock = self
            .inventory_service
            .available_stock_on(&mut tx, &[sku_id])
            .await?
            .get(&sku_id)
            .copied()
            .unwrap_or(0)
            .max(0);
        if available_stock <= 0 {
            return Err(cart_sku_sold_out(sku_id));
        }

        let purchase_limit = sku.purchase_limit;
        let purchased_qty = occupied_purchase_qty(&mut tx, user_id, sku.product_id).await?;
        let other_cart_qty =
            Self::other_cart_product_qty(&mut tx, user_id, sku.product_id, sku_id).await?;
        if purchase_limit > 0
            && i64::from(purchased_qty) + other_cart_qty + i64::from(cmd.qty)
                > i64::from(purchase_limit)
        {
            return Err(purchase_limit_exceeded(
                sku.product_id,
                sku_id,
                purchase_limit,
                purchased_qty,
                truncate_i64_to_i32(other_cart_qty),
                cmd.qty,
            ));
        }

        let clamp = Self::clamp_with_message(cmd.qty, available_stock);
        sqlx::query(
            "UPDATE cart_item SET qty = $3, updated_at = $4 WHERE id = $1 AND user_id = $2",
        )
        .bind(item_id)
        .bind(user_id)
        .bind(clamp.qty)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        let resolved = self.resolve_cart_on(&mut tx, user_id, false).await?;
        let item = resolved.all.into_iter().find(|view| view.sku_id == sku_id);
        tx.commit().await.map_err(db_error)?;
        let ctx = CartMutationContext {
            product_id: sku.product_id,
            sku_id,
            available_stock,
            purchase_limit,
            purchased_qty,
            other_cart_qty,
            qty: clamp.qty,
            created: false,
        };
        Ok(Self::mutation_response(
            &ctx,
            cmd.qty,
            clamp.adjusted,
            clamp.reason,
            item,
        ))
    }

    pub async fn remove_items(
        &self,
        user_id: i64,
        cmd: CartRemoveCommand,
    ) -> Result<CartRemoveResponse, AppError> {
        self.check_write_rate(user_id)?;
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        Self::lock_cart_user(&mut tx, user_id).await?;
        let removed = if cmd.sku_ids.is_empty() {
            0
        } else {
            sqlx::query("DELETE FROM cart_item WHERE user_id = $1 AND sku_id = ANY($2)")
                .bind(user_id)
                .bind(&cmd.sku_ids)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?
                .rows_affected()
        };
        tx.commit().await.map_err(db_error)?;
        Ok(CartRemoveResponse {
            removed: removed as i64,
            removed_count: removed as i64,
            sku_ids: cmd.sku_ids,
        })
    }

    pub async fn clear_invalid(&self, user_id: i64) -> Result<CartRemoveResponse, AppError> {
        self.check_write_rate(user_id)?;
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        Self::lock_cart_user(&mut tx, user_id).await?;
        let resolved = self.resolve_cart_on(&mut tx, user_id, false).await?;
        let invalid_ids: Vec<i64> = resolved
            .invalid
            .iter()
            .map(|item| item.sku_id)
            .collect::<Vec<_>>();
        let removed = if invalid_ids.is_empty() {
            0
        } else {
            sqlx::query("DELETE FROM cart_item WHERE user_id = $1 AND sku_id = ANY($2)")
                .bind(user_id)
                .bind(&invalid_ids)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?
                .rows_affected()
        };
        tx.commit().await.map_err(db_error)?;
        Ok(CartRemoveResponse {
            removed: removed as i64,
            removed_count: removed as i64,
            sku_ids: invalid_ids,
        })
    }

    async fn valid_sku_ids_on(
        &self,
        conn: &mut PgConnection,
        user_id: i64,
    ) -> Result<HashSet<i64>, AppError> {
        let rows = Self::load_cart_rows(conn, user_id).await?;
        let sku_ids: Vec<i64> = rows.iter().map(|row| row.sku_id).collect();
        let stock_map = self
            .inventory_service
            .available_stock_on(&mut *conn, &sku_ids)
            .await?;
        let mut valid = HashSet::new();
        for row in rows {
            let available = stock_map.get(&row.sku_id).copied().unwrap_or(0);
            let listing_ok = row.sku_exists
                && row.product_id.is_some()
                && row.sku_deleted_at.is_none()
                && row.product_deleted_at.is_none()
                && row.product_status.as_deref() == Some("on_sale")
                && row.price_cents.unwrap_or(0) >= 1;
            if listing_ok && available > 0 {
                valid.insert(row.sku_id);
            }
        }
        Ok(valid)
    }

    pub async fn set_item_selected(
        &self,
        user_id: i64,
        sku_id: i64,
        selected: bool,
    ) -> Result<CartSelectResponse, AppError> {
        let cmd = CartSelectCommand {
            selected,
            sku_ids: Some(vec![sku_id]),
        };
        self.select_items(user_id, cmd, true).await
    }

    pub async fn select_items(
        &self,
        user_id: i64,
        cmd: CartSelectCommand,
        strict: bool,
    ) -> Result<CartSelectResponse, AppError> {
        self.check_write_rate(user_id)?;
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        Self::lock_cart_user(&mut tx, user_id).await?;
        let valid_ids = self.valid_sku_ids_on(&mut tx, user_id).await?;
        if strict {
            if let Some(ids) = &cmd.sku_ids {
                let Some(sku_id) = ids.first() else {
                    return Err(AppError::validation("sku_ids", "sku_ids 不能为空"));
                };
                if !valid_ids.contains(sku_id) {
                    let exists: Option<i64> = sqlx::query_scalar(
                        "SELECT id FROM cart_item WHERE user_id = $1 AND sku_id = $2",
                    )
                    .bind(user_id)
                    .bind(sku_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(db_error)?;
                    if exists.is_none() {
                        return Err(AppError::not_found(
                            "CART_ITEM_NOT_FOUND",
                            "购物车中不存在该商品",
                        ));
                    }
                    return Err(AppError::conflict("CART_ITEM_INVALID", "失效商品不可勾选")
                        .with_details(serde_json::json!({ "sku_id": sku_id })));
                }
            }
        }
        let target_ids: Vec<i64> = match &cmd.sku_ids {
            Some(ids) => ids
                .iter()
                .copied()
                .filter(|id| !cmd.selected || valid_ids.contains(id))
                .collect(),
            None => {
                if cmd.selected {
                    valid_ids.iter().copied().collect()
                } else {
                    let mut all_ids: Vec<i64> =
                        sqlx::query_scalar("SELECT sku_id FROM cart_item WHERE user_id = $1")
                            .bind(user_id)
                            .fetch_all(&mut *tx)
                            .await
                            .map_err(db_error)?;
                    all_ids.sort_unstable();
                    all_ids
                }
            }
        };
        let updated = if target_ids.is_empty() {
            0
        } else {
            sqlx::query(
                "UPDATE cart_item SET selected = $3, updated_at = $4 \
                 WHERE user_id = $1 AND sku_id = ANY($2)",
            )
            .bind(user_id)
            .bind(&target_ids)
            .bind(cmd.selected)
            .bind(self.now())
            .execute(&mut *tx)
            .await
            .map_err(db_error)?
            .rows_affected()
        };
        let resolved = self.resolve_cart_on(&mut tx, user_id, false).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(CartSelectResponse {
            selected: cmd.selected,
            updated_count: updated as i64,
            summary: resolved.summary,
        })
    }

    pub async fn merge(
        &self,
        user_id: i64,
        cmd: CartMergeCommand,
    ) -> Result<CartMergeResponse, AppError> {
        self.check_write_rate(user_id)?;
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        Self::lock_cart_user(&mut tx, user_id).await?;
        if let Some(stored) = sqlx::query_scalar::<_, serde_json::Value>(
            "SELECT result FROM cart_merge_batch WHERE user_id = $1 AND batch_id = $2",
        )
        .bind(user_id)
        .bind(&cmd.batch_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        {
            let response: CartMergeResponse = serde_json::from_value(stored)
                .map_err(|err| AppError::internal(format!("合并结果快照解析失败：{err}")))?;
            tx.commit().await.map_err(db_error)?;
            return Ok(response);
        }

        // 预加载本地项对应 SKU 并按其商品升序获取限购锁，与 03 下单锁顺序一致避免死锁。
        let mut sku_details: Vec<(CartMergeItem, Option<CartSkuRow>)> =
            Vec::with_capacity(cmd.items.len());
        let mut product_ids: Vec<i64> = Vec::new();
        for item in &cmd.items {
            let detail = Self::load_sku_detail(&mut tx, item.sku_id).await?;
            if let Some(sku) = &detail {
                if sku.is_sellable_listing() {
                    product_ids.push(sku.product_id);
                }
            }
            sku_details.push((item.clone(), detail));
        }
        lock_purchase_limit_products(&mut tx, user_id, &product_ids).await?;
        let all_sku_ids: Vec<i64> = cmd.items.iter().map(|item| item.sku_id).collect();
        let stock_map = self
            .inventory_service
            .available_stock_on(&mut tx, &all_sku_ids)
            .await?;

        let mut merged_qty: i32 = 0;
        let mut clamped_qty: i32 = 0;
        let mut limit_clamped_qty: i32 = 0;
        let mut invalid_items: i32 = 0;
        let mut invalid_sku_ids: Vec<i64> = Vec::new();
        let mut limit_rejected_sku_ids: Vec<i64> = Vec::new();
        let mut added_new_rows: i64 = 0;
        let initial_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM cart_item WHERE user_id = $1")
                .bind(user_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;

        for (local, detail) in sku_details {
            let Some(sku) = detail else {
                invalid_items += 1;
                invalid_sku_ids.push(local.sku_id);
                continue;
            };
            if !sku.is_sellable_listing() {
                invalid_items += 1;
                invalid_sku_ids.push(local.sku_id);
                continue;
            }
            let available = stock_map.get(&local.sku_id).copied().unwrap_or(0).max(0);
            if available <= 0 {
                invalid_items += 1;
                invalid_sku_ids.push(local.sku_id);
                continue;
            }
            let existing_qty: Option<i32> = sqlx::query_scalar(
                "SELECT qty FROM cart_item WHERE user_id = $1 AND sku_id = $2 FOR UPDATE",
            )
            .bind(user_id)
            .bind(local.sku_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?;
            let existing_qty = existing_qty.unwrap_or(0);
            if existing_qty == 0 && initial_count + added_new_rows >= CART_MAX_SKUS {
                return Err(AppError::conflict(
                    "CART_LIMIT_EXCEEDED",
                    format!("购物车最多保存 {CART_MAX_SKUS} 件商品"),
                )
                .with_details(serde_json::json!({ "limit": CART_MAX_SKUS })));
            }
            let purchase_limit = sku.purchase_limit;
            let occupied = occupied_purchase_qty(&mut tx, user_id, sku.product_id).await?;
            let other_cart_qty =
                Self::other_cart_product_qty(&mut tx, user_id, sku.product_id, local.sku_id)
                    .await?;
            let limit_remaining = if purchase_limit > 0 {
                Some(
                    (i64::from(purchase_limit) - i64::from(occupied) - other_cart_qty)
                        .clamp(0, i64::from(CART_MAX_QTY)) as i32,
                )
            } else {
                None
            };
            let outcome = resolve_merge_qty(existing_qty, local.qty, available, limit_remaining);
            if outcome.final_qty <= 0 {
                if existing_qty == 0 {
                    invalid_items += 1;
                    invalid_sku_ids.push(local.sku_id);
                    if limit_remaining == Some(0) {
                        limit_rejected_sku_ids.push(local.sku_id);
                    }
                } else {
                    clamped_qty = clamped_qty.saturating_add(outcome.clamped_qty);
                    limit_clamped_qty = limit_clamped_qty.saturating_add(outcome.limit_clamped_qty);
                    limit_rejected_sku_ids.push(local.sku_id);
                }
                continue;
            }
            if existing_qty == 0 {
                sqlx::query(
                    "INSERT INTO cart_item (user_id, sku_id, qty, selected, created_at, updated_at) \
                     VALUES ($1, $2, $3, true, $4, $4)",
                )
                .bind(user_id)
                .bind(local.sku_id)
                .bind(outcome.final_qty)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
                added_new_rows += 1;
            } else {
                sqlx::query(
                    "UPDATE cart_item SET qty = $3, updated_at = $4 WHERE user_id = $1 AND sku_id = $2",
                )
                .bind(user_id)
                .bind(local.sku_id)
                .bind(outcome.final_qty)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
            }
            merged_qty = merged_qty.saturating_add(outcome.added_qty);
            clamped_qty = clamped_qty.saturating_add(outcome.clamped_qty);
            limit_clamped_qty = limit_clamped_qty.saturating_add(outcome.limit_clamped_qty);
            if outcome.limit_clamped_qty > 0 {
                limit_rejected_sku_ids.push(local.sku_id);
            }
        }

        let resolved = self.resolve_cart_on(&mut tx, user_id, true).await?;
        let total = resolved.all.len() as i64;
        let (items, has_more) = Self::paginate(resolved.all, 1, CART_PAGE_SIZE);
        let merge_summary = CartMergeSummary {
            merged_qty,
            clamped_qty,
            invalid_items,
            limit_clamped_qty,
            invalid_sku_ids: invalid_sku_ids.clone(),
            limit_rejected_sku_ids: limit_rejected_sku_ids.clone(),
        };
        let response = CartMergeResponse {
            items,
            valid_items: resolved.valid,
            invalid_cart_items: resolved.invalid,
            summary: resolved.summary,
            adjustments: resolved.adjustments,
            page: 1,
            page_size: CART_PAGE_SIZE,
            total,
            has_more,
            merged_qty,
            clamped_qty,
            invalid_items,
            limit_clamped_qty,
            invalid_sku_ids,
            limit_rejected_sku_ids,
            merge_summary,
        };
        let result_json = serde_json::to_value(&response)
            .map_err(|err| AppError::internal(format!("合并结果序列化失败：{err}")))?;
        let inserted = sqlx::query(
            "INSERT INTO cart_merge_batch (user_id, batch_id, result, created_at) \
             VALUES ($1, $2, $3, $4) ON CONFLICT (user_id, batch_id) DO NOTHING",
        )
        .bind(user_id)
        .bind(&cmd.batch_id)
        .bind(&result_json)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?
        .rows_affected();
        if inserted == 0 {
            let stored: serde_json::Value = sqlx::query_scalar(
                "SELECT result FROM cart_merge_batch WHERE user_id = $1 AND batch_id = $2",
            )
            .bind(user_id)
            .bind(&cmd.batch_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_error)?;
            let replay: CartMergeResponse = serde_json::from_value(stored)
                .map_err(|err| AppError::internal(format!("合并结果快照解析失败：{err}")))?;
            tx.commit().await.map_err(db_error)?;
            return Ok(replay);
        }
        tx.commit().await.map_err(db_error)?;
        Ok(response)
    }

    /// 下单成功后按 order_no 幂等清理已结算 sku_id；须在订单事务内调用。
    pub(crate) async fn clear_ordered_items_on(
        conn: &mut PgConnection,
        user_id: i64,
        order_no: &str,
        sku_ids: &[i64],
        now: DateTime<Utc>,
    ) -> Result<i64, AppError> {
        if sku_ids.is_empty() {
            return Ok(0);
        }
        let claimed = sqlx::query(
            "INSERT INTO cart_clear_log (order_no, user_id, removed_count, created_at) \
             VALUES ($1, $2, 0, $3) ON CONFLICT (order_no) DO NOTHING",
        )
        .bind(order_no)
        .bind(user_id)
        .bind(now)
        .execute(&mut *conn)
        .await
        .map_err(db_error)?
        .rows_affected();
        if claimed == 0 {
            return Ok(0);
        }
        let removed = sqlx::query("DELETE FROM cart_item WHERE user_id = $1 AND sku_id = ANY($2)")
            .bind(user_id)
            .bind(sku_ids)
            .execute(&mut *conn)
            .await
            .map_err(db_error)?
            .rows_affected() as i64;
        sqlx::query("UPDATE cart_clear_log SET removed_count = $2 WHERE order_no = $1")
            .bind(order_no)
            .bind(removed as i32)
            .execute(&mut *conn)
            .await
            .map_err(db_error)?;
        Ok(removed)
    }
}
