//! 10 积分商城：兑换商品管理、积分兑换（库存条件更新 + 同事务扣积分 + 券即时发放）、
//! 兑换记录与不可撤销口径。

use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::{FromRow, PgConnection};

use shop_domain::marketing::*;
use shop_domain::product::AppError;
use shop_domain::settings::RequestMeta;
use shop_domain::user::InternalPointChangeRequest;

use super::contract::reject_points_insufficient;
use super::model::*;
use super::{json_list, MarketingService};

const EXCHANGE_ORDER_SELECT: &str =
    "SELECT o.id, o.exchange_no, o.user_id, u.user_no, u.nickname, \
    o.goods_id, o.goods_name, o.goods_type, o.product_id, o.sku_id, o.points, o.status, o.idempotency_key, \
    o.coupon_instance_id, \
    ci.template_id AS coupon_template_id, ct.name AS coupon_name, ct.\"type\" AS coupon_kind, \
    ct.amount AS coupon_amount, ct.threshold AS coupon_threshold, ci.status AS coupon_status, \
    ci.valid_from AS coupon_valid_from, ci.valid_to AS coupon_valid_to, o.created_at \
    FROM exchange_order o \
    LEFT JOIN \"user\" u ON u.id = o.user_id \
    LEFT JOIN coupon_instance ci ON ci.id = o.coupon_instance_id \
    LEFT JOIN coupon_template ct ON ct.id = ci.template_id";

fn exchange_goods_audit_json(item: &ExchangeGoodsItem) -> Value {
    json!({
        "name": item.name,
        "type": item.kind,
        "points": item.points,
        "stock": item.stock,
        "coupon_template_id": item.coupon_template_id,
        "status": item.status,
        "product_id": item.product_id,
        "sku_id": item.sku_id,
        "legacy": item.legacy,
    })
}

fn effective_coupon_brief(row: &ExchangeOrderJoinedRow, now: DateTime<Utc>) -> Option<CouponBrief> {
    let status = effective_coupon_status(
        row.coupon_status.as_deref().unwrap_or(COUPON_STATUS_UNUSED),
        row.coupon_valid_to?,
        now,
    );
    Some(CouponBrief {
        instance_id: row.coupon_instance_id?,
        template_id: row.coupon_template_id?,
        name: row.coupon_name.clone()?,
        kind: row.coupon_kind.clone()?,
        amount: row.coupon_amount?,
        threshold: row.coupon_threshold?,
        status,
        valid_from: row.coupon_valid_from?,
        valid_to: row.coupon_valid_to?,
    })
}

impl ExchangeOrderJoinedRow {
    fn into_item_at(self, now: DateTime<Utc>) -> ExchangeOrderItem {
        let coupon = effective_coupon_brief(&self, now);
        let mut item = self.into_item();
        item.coupon = coupon;
        item
    }
}

#[derive(Debug, FromRow)]
struct SkuBindingCandidate {
    sku_id: i64,
    product_id: i64,
    product_name: String,
    spec_text: String,
    product_status: String,
    product_deleted_at: Option<DateTime<Utc>>,
    sku_deleted_at: Option<DateTime<Utc>>,
    available_stock: i32,
}

const SKU_BINDING_SELECT: &str =
    "SELECT s.id AS sku_id, s.product_id, p.name AS product_name, s.spec_text, \
     p.status AS product_status, p.deleted_at AS product_deleted_at, s.deleted_at AS sku_deleted_at, \
     COALESCE(b.on_hand, 0) - COALESCE(b.locked, 0) AS available_stock \
     FROM sku s JOIN product p ON p.id = s.product_id \
     LEFT JOIN inventory_balance b ON b.sku_id = s.id WHERE s.id = $1";

const EXCHANGE_PRODUCT_OPTION_WHERE: &str =
    " FROM product p \
     WHERE p.status = 'on_sale' AND p.deleted_at IS NULL \
       AND ($1::text IS NULL OR p.name ILIKE $1 ESCAPE '\\' OR p.spu_code ILIKE $1 ESCAPE '\\' \
            OR EXISTS (SELECT 1 FROM sku sx WHERE sx.product_id = p.id AND sx.deleted_at IS NULL \
                       AND sx.code ILIKE $1 ESCAPE '\\')) \
       AND EXISTS (SELECT 1 FROM sku s JOIN inventory_balance b ON b.sku_id = s.id \
                   WHERE s.product_id = p.id AND s.deleted_at IS NULL AND b.on_hand - b.locked > 0)";

fn default_exchange_goods_name(product_name: &str, spec_text: &str) -> Result<String, AppError> {
    let product = product_name.trim();
    let spec = spec_text.trim();
    let raw = if spec.is_empty() {
        product.to_string()
    } else {
        format!("{product} {spec}")
    };
    let truncated: String = raw.chars().take(60).collect();
    validate_exchange_goods_name(&truncated)
}

fn duplicate_sku_error() -> AppError {
    AppError::conflict("EXCHANGE_SKU_DUPLICATE", "该 SKU 已存在有效的兑换商品")
}

impl MarketingService {
    // ---------------- 后台：兑换商品 ----------------

    pub async fn admin_list_exchange_goods(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        query: ExchangeGoodsQuery,
    ) -> Result<ExchangeGoodsListResponse, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_READ,
            "exchange_goods.list",
            "exchange_goods",
            meta,
        )
        .await?;
        let (page, page_size) = normalize_page(query.page, query.page_size, 20, 100);
        let offset = page_offset(page, page_size);
        let keyword =
            clean_text(query.keyword.as_deref()).map(|value| format!("%{}%", escape_like(&value)));
        let kind = clean_text(query.kind.as_deref());
        let status = clean_text(query.status.as_deref());
        if let Some(kind) = &kind {
            validate_exchange_kind(kind)?;
        }
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM exchange_goods g \
             LEFT JOIN product p ON p.id = g.product_id \
             LEFT JOIN sku s ON s.id = g.sku_id \
             WHERE ($1::text IS NULL OR g.name ILIKE $1 ESCAPE '\\' \
                    OR p.name ILIKE $1 ESCAPE '\\' OR s.code ILIKE $1 ESCAPE '\\') \
               AND ($2::text IS NULL OR g.\"type\" = $2) \
               AND ($3::text IS NULL OR g.status = $3)",
        )
        .bind(&keyword)
        .bind(&kind)
        .bind(&status)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let rows: Vec<ExchangeGoodsJoinedRow> = sqlx::query_as(&format!(
            "{EXCHANGE_GOODS_JOINED_SELECT} \
             WHERE ($1::text IS NULL OR g.name ILIKE $1 ESCAPE '\\' \
                    OR p.name ILIKE $1 ESCAPE '\\' OR s.code ILIKE $1 ESCAPE '\\') \
               AND ($2::text IS NULL OR g.\"type\" = $2) \
               AND ($3::text IS NULL OR g.status = $3) \
             ORDER BY g.id DESC LIMIT $4 OFFSET $5"
        ))
        .bind(&keyword)
        .bind(&kind)
        .bind(&status)
        .bind(page_size as i64)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let now = self.now();
        Ok(ExchangeGoodsListResponse {
            items: rows.into_iter().map(|row| row.into_item(now)).collect(),
            total,
            page,
            page_size,
            has_more: offset + (page_size as i64) < total,
        })
    }

    async fn load_exchange_goods_joined(
        &self,
        id: i64,
    ) -> Result<Option<ExchangeGoodsItem>, AppError> {
        let row: Option<ExchangeGoodsJoinedRow> =
            sqlx::query_as(&format!("{EXCHANGE_GOODS_JOINED_SELECT} WHERE g.id = $1"))
                .bind(id)
                .fetch_optional(&self.pool)
                .await
                .map_err(Self::db_error)?;
        Ok(row.map(|row| row.into_item(self.now())))
    }

    pub async fn admin_create_exchange_goods(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        req: CreateExchangeGoodsRequest,
    ) -> Result<ExchangeGoodsItem, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_CONFIG,
            "exchange_goods.create",
            "exchange_goods",
            meta,
        )
        .await?;
        let kind = validate_exchange_kind(&req.kind)?;
        let points = validate_exchange_points(req.points)?;
        let status = match req.status.as_deref() {
            Some(raw) => validate_config_status(raw)?,
            None => STATUS_ENABLED.to_string(),
        };
        // 商品类（实物）新建仍要求具体 SKU；券类允许不绑 SKU（库存由券模板承载），
        // 券类显式传 sku_id 时仍校验真实 SKU 并保持原有绑定扣减语义。
        let requested_sku_id = match req.sku_id {
            Some(value) if value > 0 => Some(value),
            Some(_) => return Err(AppError::validation("sku_id", "sku_id 必须为正整数")),
            None => {
                if kind == EXCHANGE_TYPE_GOODS {
                    return Err(AppError::validation(
                        "sku_id",
                        "新建兑换商品必须选择具体 SKU",
                    ));
                }
                None
            }
        };
        if requested_sku_id.is_none() && req.product_id.is_some() {
            return Err(AppError::validation(
                "sku_id",
                "绑定商品规格时必须指定 sku_id",
            ));
        }
        let candidate = match requested_sku_id {
            Some(sku_id) => Some(
                self.validate_sku_for_binding(sku_id, req.product_id)
                    .await?,
            ),
            None => None,
        };
        let coupon_template = match kind.as_str() {
            EXCHANGE_TYPE_COUPON => {
                let template_id = req.coupon_template_id.ok_or_else(|| {
                    AppError::validation("coupon_template_id", "券类兑换商品必须关联券模板")
                })?;
                Some(self.load_exchange_coupon_template(template_id).await?)
            }
            _ => {
                if req.coupon_template_id.is_some() {
                    return Err(AppError::validation(
                        "coupon_template_id",
                        "实物/商品类兑换不能关联券模板",
                    ));
                }
                None
            }
        };
        let coupon_template_id = coupon_template.as_ref().map(|t| t.id);
        let name = match req.name.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            Some(raw) => validate_exchange_goods_name(raw)?,
            None => match (&candidate, &coupon_template) {
                (_, Some(template)) => validate_exchange_goods_name(template.name.trim())?,
                (Some(c), None) => default_exchange_goods_name(&c.product_name, &c.spec_text)?,
                (None, None) => {
                    return Err(AppError::validation("name", "兑换商品名称不能为空"));
                }
            },
        };
        let template_remaining = coupon_template
            .as_ref()
            .map(|t| (t.total_qty - t.issued_qty).max(0))
            .unwrap_or(0);
        // stock 列对非自管库存项仅作兼容存储（下单与展示均不读它）：SKU 绑定项默认记 SKU 可售库存，
        // 未绑 SKU 券类默认记券模板剩余可发量，便于代码回退后仍可按存量自管列兑换。
        let input_stock = match req.stock {
            Some(value) => validate_exchange_stock(value)?,
            None => candidate
                .as_ref()
                .map(|c| c.available_stock)
                .unwrap_or(template_remaining),
        };
        if status == STATUS_ENABLED {
            if let Some(c) = &candidate {
                self.ensure_unique_active_sku(c.sku_id, None).await?;
            }
        }
        let product_id = candidate.as_ref().map(|c| c.product_id);
        let sku_id = candidate.as_ref().map(|c| c.sku_id);
        let now = self.now();
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO exchange_goods \
             (name, \"type\", points, stock, coupon_template_id, status, product_id, sku_id, \
              created_by, updated_by, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9, $10, $10) RETURNING id",
        )
        .bind(&name)
        .bind(&kind)
        .bind(points)
        .bind(input_stock)
        .bind(coupon_template_id)
        .bind(&status)
        .bind(product_id)
        .bind(sku_id)
        .bind(actor.operator_id)
        .bind(now)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::exchange_goods_write_error)?;
        let item = self
            .load_exchange_goods_joined(id)
            .await?
            .ok_or_else(|| AppError::internal("兑换商品创建后读取失败"))?;
        self.record_admin_action(
            actor,
            "exchange_goods.create",
            "exchange_goods",
            id,
            Some(item.name.clone()),
            None,
            Some(exchange_goods_audit_json(&item)),
        )
        .await;
        Ok(item)
    }

    pub async fn admin_update_exchange_goods(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        id: i64,
        req: UpdateExchangeGoodsRequest,
    ) -> Result<ExchangeGoodsItem, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_CONFIG,
            "exchange_goods.update",
            "exchange_goods",
            meta,
        )
        .await?;
        let existing: ExchangeGoodsRow = sqlx::query_as(&format!(
            "SELECT {EXCHANGE_GOODS_COLUMNS} FROM exchange_goods WHERE id = $1"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)?
        .ok_or_else(|| AppError::not_found("EXCHANGE_GOODS_NOT_FOUND", "兑换商品不存在"))?;
        let name = match req.name.as_deref() {
            Some(raw) => validate_exchange_goods_name(raw)?,
            None => existing.name.clone(),
        };
        let points = match req.points {
            Some(value) => validate_exchange_points(value)?,
            None => existing.points,
        };
        let stock = match req.stock {
            Some(value) => validate_exchange_stock(value)?,
            None => existing.stock,
        };
        let status = match req.status.as_deref() {
            Some(raw) => validate_config_status(raw)?,
            None => existing.status.clone(),
        };

        let is_new_binding = matches!(req.sku_id, Some(sku_id) if Some(sku_id) != existing.sku_id);
        let (product_id, sku_id) = if let Some(sku_id) = req.sku_id.filter(|_| is_new_binding) {
            let candidate = self
                .validate_sku_for_binding(sku_id, req.product_id)
                .await?;
            (Some(candidate.product_id), Some(candidate.sku_id))
        } else {
            // 未换绑时（含停用与保持启用的非绑定字段编辑）允许带完整表单保存，
            // 避免商品下架或库存归零后后台无法改名/停用；下单端始终按实时状态拒绝。
            if let Some(product_id) = req.product_id {
                if existing.sku_id.is_none() {
                    return Err(AppError::validation(
                        "sku_id",
                        "绑定商品规格时必须指定 sku_id",
                    ));
                }
                if existing.product_id != Some(product_id) {
                    return Err(AppError::conflict(
                        "SKU_PRODUCT_MISMATCH",
                        "SKU 不属于该商品",
                    ));
                }
            }
            (existing.product_id, existing.sku_id)
        };

        if let Some(sku_id) = sku_id.filter(|_| {
            status == STATUS_ENABLED && !is_new_binding && existing.status != STATUS_ENABLED
        }) {
            self.validate_sku_for_binding(sku_id, product_id).await?;
        }
        if let Some(sku_id) = sku_id.filter(|_| status == STATUS_ENABLED) {
            self.ensure_unique_active_sku(sku_id, Some(id)).await?;
        }

        let now = self.now();
        sqlx::query(
            "UPDATE exchange_goods SET name = $2, points = $3, stock = $4, status = $5, \
             updated_by = $6, updated_at = $7, product_id = $8, sku_id = $9 WHERE id = $1",
        )
        .bind(id)
        .bind(&name)
        .bind(points)
        .bind(stock)
        .bind(&status)
        .bind(actor.operator_id)
        .bind(now)
        .bind(product_id)
        .bind(sku_id)
        .execute(&self.pool)
        .await
        .map_err(Self::exchange_goods_write_error)?;
        let item = self
            .load_exchange_goods_joined(id)
            .await?
            .ok_or_else(|| AppError::not_found("EXCHANGE_GOODS_NOT_FOUND", "兑换商品不存在"))?;
        self.record_admin_action(
            actor,
            "exchange_goods.update",
            "exchange_goods",
            id,
            Some(item.name.clone()),
            Some(json!({
                "name": existing.name,
                "points": existing.points,
                "stock": existing.stock,
                "status": existing.status,
                "product_id": existing.product_id,
                "sku_id": existing.sku_id,
            })),
            Some(exchange_goods_audit_json(&item)),
        )
        .await;
        Ok(item)
    }

    /// 后台按关键词检索可绑定商品（已上架、未删除且至少有一个可售 SKU）。
    pub async fn admin_search_exchange_products(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        query: ExchangeProductOptionQuery,
    ) -> Result<ExchangeProductOptionListResponse, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_READ,
            "exchange_goods.products",
            "exchange_goods",
            meta,
        )
        .await?;
        let (page, page_size) = normalize_page(query.page, query.page_size, 20, 100);
        let offset = page_offset(page, page_size);
        let keyword =
            clean_text(query.keyword.as_deref()).map(|value| format!("%{}%", escape_like(&value)));
        let total: i64 =
            sqlx::query_scalar(&format!("SELECT COUNT(*) {EXCHANGE_PRODUCT_OPTION_WHERE}"))
                .bind(&keyword)
                .fetch_one(&self.pool)
                .await
                .map_err(Self::db_error)?;
        #[derive(FromRow)]
        struct ProductOptionRow {
            product_id: i64,
            name: String,
            spu_code: Option<String>,
            main_image_url: Option<String>,
        }
        let rows: Vec<ProductOptionRow> = sqlx::query_as(&format!(
            "SELECT p.id AS product_id, p.name, p.spu_code, p.main_image_url \
             {EXCHANGE_PRODUCT_OPTION_WHERE} ORDER BY p.id DESC LIMIT $2 OFFSET $3"
        ))
        .bind(&keyword)
        .bind(page_size as i64)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(ExchangeProductOptionListResponse {
            items: rows
                .into_iter()
                .map(|row| ExchangeProductOption {
                    product_id: row.product_id,
                    name: row.name,
                    spu_code: row.spu_code,
                    main_image_url: row.main_image_url,
                })
                .collect(),
            total,
            page,
            page_size,
            has_more: offset + (page_size as i64) < total,
        })
    }

    /// 后台列出指定已上架商品的未删且可售库存 > 0 的 SKU。
    pub async fn admin_list_exchange_sku_options(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        product_id: i64,
    ) -> Result<ExchangeSkuOptionListResponse, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_READ,
            "exchange_goods.skus",
            "exchange_goods",
            meta,
        )
        .await?;
        if product_id <= 0 {
            return Err(AppError::validation("product_id", "商品 ID 无效"));
        }
        #[derive(FromRow)]
        struct SkuOptionRow {
            sku_id: i64,
            product_id: i64,
            spec_text: String,
            sku_code: Option<String>,
            available_stock: i32,
        }
        let rows: Vec<SkuOptionRow> = sqlx::query_as(
            "SELECT s.id AS sku_id, s.product_id, s.spec_text, s.code AS sku_code, \
                    (b.on_hand - b.locked) AS available_stock \
             FROM sku s JOIN product p ON p.id = s.product_id \
             JOIN inventory_balance b ON b.sku_id = s.id \
             WHERE s.product_id = $1 AND p.status = 'on_sale' AND p.deleted_at IS NULL \
               AND s.deleted_at IS NULL AND b.on_hand - b.locked > 0 \
             ORDER BY s.id ASC LIMIT 500",
        )
        .bind(product_id)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let items: Vec<ExchangeSkuOption> = rows
            .into_iter()
            .map(|row| ExchangeSkuOption {
                sku_id: row.sku_id,
                product_id: row.product_id,
                spec_text: row.spec_text,
                sku_code: row.sku_code,
                available_stock: row.available_stock,
            })
            .collect();
        let total = items.len() as i64;
        Ok(ExchangeSkuOptionListResponse { items, total })
    }

    async fn validate_sku_for_binding(
        &self,
        sku_id: i64,
        expected_product_id: Option<i64>,
    ) -> Result<SkuBindingCandidate, AppError> {
        let candidate: SkuBindingCandidate = sqlx::query_as(SKU_BINDING_SELECT)
            .bind(sku_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(Self::db_error)?
            .ok_or_else(|| AppError::not_found("SKU_NOT_FOUND", "SKU 不存在或已删除"))?;
        if candidate.sku_deleted_at.is_some() || candidate.product_deleted_at.is_some() {
            return Err(AppError::not_found("SKU_NOT_FOUND", "SKU 不存在或已删除"));
        }
        if let Some(product_id) = expected_product_id {
            if product_id != candidate.product_id {
                return Err(AppError::conflict(
                    "SKU_PRODUCT_MISMATCH",
                    "SKU 不属于该商品",
                ));
            }
        }
        if candidate.product_status != "on_sale" {
            return Err(AppError::conflict("PRODUCT_NOT_ON_SALE", "商品未上架"));
        }
        if candidate.available_stock <= 0 {
            return Err(
                AppError::conflict("EXCHANGE_STOCK_INSUFFICIENT", "SKU 可售库存不足").with_details(
                    json!({
                        "sku_id": candidate.sku_id,
                        "available_stock": candidate.available_stock,
                    }),
                ),
            );
        }
        Ok(candidate)
    }

    async fn ensure_unique_active_sku(
        &self,
        sku_id: i64,
        exclude_id: Option<i64>,
    ) -> Result<(), AppError> {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM exchange_goods \
             WHERE sku_id = $1 AND status = 'enabled' AND ($2::bigint IS NULL OR id <> $2))",
        )
        .bind(sku_id)
        .bind(exclude_id)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        if exists {
            return Err(duplicate_sku_error());
        }
        Ok(())
    }

    fn exchange_goods_write_error(err: sqlx::Error) -> AppError {
        if Self::is_unique_violation(&err, "uk_exchange_goods_active_sku") {
            duplicate_sku_error()
        } else {
            Self::db_error(err)
        }
    }

    // ---------------- 小程序：积分商城与兑换 ----------------

    pub async fn mp_list_exchange_goods(
        &self,
        query: ExchangeGoodsQuery,
    ) -> Result<ExchangeGoodsListResponse, AppError> {
        let (page, page_size) = normalize_page(query.page, query.page_size, 20, 50);
        let offset = page_offset(page, page_size);
        let keyword =
            clean_text(query.keyword.as_deref()).map(|value| format!("%{}%", escape_like(&value)));
        let kind = clean_text(query.kind.as_deref());
        if let Some(kind) = &kind {
            validate_exchange_kind(kind)?;
        }
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM exchange_goods g \
             LEFT JOIN product p ON p.id = g.product_id \
             LEFT JOIN sku s ON s.id = g.sku_id \
             WHERE g.status = 'enabled' \
             AND ($1::text IS NULL OR g.name ILIKE $1 ESCAPE '\\' \
                  OR p.name ILIKE $1 ESCAPE '\\' OR s.code ILIKE $1 ESCAPE '\\') \
             AND ($2::text IS NULL OR g.\"type\" = $2)",
        )
        .bind(&keyword)
        .bind(&kind)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let rows: Vec<ExchangeGoodsJoinedRow> = sqlx::query_as(&format!(
            "{EXCHANGE_GOODS_JOINED_SELECT} \
             WHERE g.status = 'enabled' \
               AND ($1::text IS NULL OR g.name ILIKE $1 ESCAPE '\\' \
                    OR p.name ILIKE $1 ESCAPE '\\' OR s.code ILIKE $1 ESCAPE '\\') \
               AND ($2::text IS NULL OR g.\"type\" = $2) \
             ORDER BY g.id ASC LIMIT $3 OFFSET $4"
        ))
        .bind(&keyword)
        .bind(&kind)
        .bind(page_size as i64)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let now = self.now();
        Ok(ExchangeGoodsListResponse {
            items: rows.into_iter().map(|row| row.into_item(now)).collect(),
            total,
            page,
            page_size,
            has_more: offset + (page_size as i64) < total,
        })
    }

    /// 提交兑换：绑定 SKU 项在同一事务扣 SKU 可售库存（写库存台账）、扣积分并落兑换单；
    /// 未绑 SKU 券类按券模板发放量占用库存；未绑 SKU 存量实物沿用 exchange_goods.stock 自管库存。
    /// 任一步失败整体回滚（MKT-BR-PTS-05）。
    pub async fn mp_exchange(
        &self,
        user_id: i64,
        req: ExchangeRequest,
    ) -> Result<ExchangeResultResponse, AppError> {
        if req.goods_id <= 0 {
            return Err(AppError::validation("goods_id", "兑换商品无效"));
        }
        let idempotency_key = validate_idempotency_key("idempotency_key", &req.idempotency_key)?;
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let outcome = self
            .execute_exchange(&mut tx, user_id, &req, &idempotency_key, now)
            .await;
        match outcome {
            Ok(response) => {
                tx.commit().await.map_err(Self::db_error)?;
                Ok(response)
            }
            Err(err) => {
                tx.rollback().await.ok();
                Err(err)
            }
        }
    }

    async fn execute_exchange(
        &self,
        conn: &mut PgConnection,
        user_id: i64,
        req: &ExchangeRequest,
        idempotency_key: &str,
        now: DateTime<Utc>,
    ) -> Result<ExchangeResultResponse, AppError> {
        // 同一幂等键串行化；先命中重放直接返回原单，不再受后续下架/缺货影响。
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
            .bind(format!("marketing:exchange:{idempotency_key}"))
            .execute(&mut *conn)
            .await
            .map_err(Self::db_error)?;

        let existing: Option<ExchangeOrderRow> = sqlx::query_as(
            "SELECT id, exchange_no, user_id, goods_id, goods_name, goods_type, product_id, sku_id, \
             points, status, idempotency_key, coupon_instance_id, created_at \
             FROM exchange_order WHERE idempotency_key = $1",
        )
        .bind(idempotency_key)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        if let Some(existing) = existing {
            if existing.user_id != user_id || existing.goods_id != req.goods_id {
                return Err(AppError::conflict(
                    "IDEMPOTENCY_CONFLICT",
                    "幂等键已被占用且与原请求不一致",
                ));
            }
            let item = self
                .load_exchange_by_id(&mut *conn, existing.id, now)
                .await?
                .ok_or_else(|| AppError::internal("兑换单读取失败"))?;
            let balance: i64 = sqlx::query_scalar(
                "SELECT COALESCE((SELECT balance FROM point_account WHERE user_id = $1), 0)::bigint",
            )
            .bind(user_id)
            .fetch_one(&mut *conn)
            .await
            .map_err(Self::db_error)?;
            return Ok(ExchangeResultResponse {
                points_spent: item.points,
                points_balance: balance,
                order: item,
            });
        }

        // 先锁兑换商品行固定锁顺序（exchange_goods → inventory_balance → point_account），
        // 与后台停用操作线性化；商品绑定列不可由兑换端并发改写。
        let goods: ExchangeGoodsRow = sqlx::query_as(&format!(
            "SELECT {EXCHANGE_GOODS_COLUMNS} FROM exchange_goods WHERE id = $1 FOR UPDATE"
        ))
        .bind(req.goods_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?
        .ok_or_else(|| AppError::not_found("EXCHANGE_GOODS_NOT_FOUND", "兑换商品不存在"))?;
        if goods.status != STATUS_ENABLED {
            return Err(AppError::conflict(
                "EXCHANGE_GOODS_UNAVAILABLE",
                "兑换商品已下架",
            ));
        }

        // 兑换单号：EX + 北京时间日期 + 6 位序号；序列间隙可接受，失败不留下单据。
        let seq: i64 = sqlx::query_scalar("SELECT nextval('exchange_no_seq')")
            .fetch_one(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        let date_part = shanghai_date(now).format("%Y%m%d").to_string();
        let exchange_no = format!("EX{}{:06}", date_part, seq % 1_000_000);

        if let Some(sku_id) = goods.sku_id {
            self.deduct_exchange_sku(&mut *conn, sku_id, goods.product_id, &exchange_no, now)
                .await?;
        } else if goods.kind != EXCHANGE_TYPE_COUPON {
            // 存量未绑 SKU 实物保持原自管 stock 条件扣减；未绑 SKU 券类不扣自管 stock，由下方券模板发放占用承载。
            let updated: Option<i32> = sqlx::query_scalar(
                "UPDATE exchange_goods SET stock = stock - 1, updated_at = $2 \
                 WHERE id = $1 AND status = 'enabled' AND stock >= 1 RETURNING stock",
            )
            .bind(goods.id)
            .bind(now)
            .fetch_optional(&mut *conn)
            .await
            .map_err(Self::db_error)?;
            if updated.is_none() {
                return Err(AppError::conflict(
                    "EXCHANGE_STOCK_INSUFFICIENT",
                    "兑换商品库存不足",
                ));
            }
        }

        let coupon_instance_id = if goods.kind == EXCHANGE_TYPE_COUPON {
            Some(
                self.grant_exchange_coupon(&mut *conn, &goods, user_id, now)
                    .await?,
            )
        } else {
            None
        };

        // 积分同事务扣减；POINTS_INSUFFICIENT 由外层显式 rollback，连带还原已扣 SKU 库存。
        let point_req = InternalPointChangeRequest {
            change_amount: -(goods.points as i64),
            biz_type: POINT_BIZ_EXCHANGE.to_string(),
            biz_id: exchange_no.clone(),
            idempotency_key: Some(format!("exchange:{exchange_no}")),
            remark: Some("积分兑换".to_string()),
        };
        let point_resp = self
            .users
            .internal_point_change_on(&mut *conn, user_id, point_req)
            .await
            .map_err(reject_points_insufficient)?;

        let order_id: i64 = sqlx::query_scalar(
            "INSERT INTO exchange_order \
             (exchange_no, user_id, goods_id, goods_name, goods_type, product_id, sku_id, \
              points, status, idempotency_key, coupon_instance_id, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'completed', $9, $10, $11) RETURNING id",
        )
        .bind(&exchange_no)
        .bind(user_id)
        .bind(goods.id)
        .bind(&goods.name)
        .bind(&goods.kind)
        .bind(goods.product_id)
        .bind(goods.sku_id)
        .bind(goods.points)
        .bind(idempotency_key)
        .bind(coupon_instance_id)
        .bind(now)
        .fetch_one(&mut *conn)
        .await
        .map_err(Self::db_error)?;

        let item = self
            .load_exchange_by_id(&mut *conn, order_id, now)
            .await?
            .ok_or_else(|| AppError::internal("兑换单读取失败"))?;
        Ok(ExchangeResultResponse {
            order: item,
            points_spent: goods.points,
            points_balance: point_resp.account.balance,
        })
    }

    async fn deduct_exchange_sku(
        &self,
        conn: &mut PgConnection,
        sku_id: i64,
        expected_product_id: Option<i64>,
        exchange_no: &str,
        now: DateTime<Utc>,
    ) -> Result<(), AppError> {
        #[derive(FromRow)]
        struct BoundSkuRow {
            product_id: i64,
            product_status: String,
            product_deleted_at: Option<DateTime<Utc>>,
            sku_deleted_at: Option<DateTime<Utc>>,
            available_stock: i32,
        }
        let state: BoundSkuRow = sqlx::query_as(
            "SELECT s.product_id, p.status AS product_status, \
                    p.deleted_at AS product_deleted_at, s.deleted_at AS sku_deleted_at, \
                    COALESCE(b.on_hand, 0) - COALESCE(b.locked, 0) AS available_stock \
             FROM sku s JOIN product p ON p.id = s.product_id \
             LEFT JOIN inventory_balance b ON b.sku_id = s.id \
             WHERE s.id = $1 FOR SHARE OF s, p",
        )
        .bind(sku_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?
        .ok_or_else(|| {
            AppError::conflict("EXCHANGE_GOODS_UNAVAILABLE", "绑定商品已下架或不可兑换")
        })?;
        if expected_product_id != Some(state.product_id) {
            return Err(AppError::conflict(
                "SKU_PRODUCT_MISMATCH",
                "兑换商品绑定关系不一致",
            ));
        }
        if state.product_deleted_at.is_some()
            || state.sku_deleted_at.is_some()
            || state.product_status != "on_sale"
        {
            return Err(AppError::conflict(
                "EXCHANGE_GOODS_UNAVAILABLE",
                "绑定商品已下架或不可兑换",
            ));
        }

        // 条件更新 on_hand - locked >= 1：与普通下单锁库存共享同一 inventory_balance 行锁，
        // 不把其他订单已锁定量当作可售库存。
        let updated: Option<(i32, i32)> = sqlx::query_as(
            "UPDATE inventory_balance SET on_hand = on_hand - 1, \
             version = version + 1, updated_at = $2 \
             WHERE sku_id = $1 AND on_hand - locked >= 1 \
             RETURNING on_hand, locked",
        )
        .bind(sku_id)
        .bind(now)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let Some((on_hand_after, locked)) = updated else {
            return Err(
                AppError::conflict("EXCHANGE_STOCK_INSUFFICIENT", "SKU 可售库存不足").with_details(
                    json!({
                        "sku_id": sku_id,
                        "available_stock": state.available_stock.max(0),
                    }),
                ),
            );
        };
        let idempotency_key = format!("exchange:{exchange_no}:{sku_id}");
        sqlx::query(
            "INSERT INTO inventory_ledger \
             (sku_id, biz_type, change_qty, on_hand_before, on_hand_after, locked_before, locked_after, \
              doc_type, doc_no, idempotency_key, operator_id, operator_name, created_at) \
             VALUES ($1, 'out', -1, $2, $3, $4, $4, 'exchange', $5, $6, NULL, \
                     'points_exchange', $7)",
        )
        .bind(sku_id)
        .bind(on_hand_after + 1)
        .bind(on_hand_after)
        .bind(locked)
        .bind(exchange_no)
        .bind(&idempotency_key)
        .bind(now)
        .execute(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        Ok(())
    }

    async fn grant_exchange_coupon(
        &self,
        conn: &mut PgConnection,
        goods: &ExchangeGoodsRow,
        user_id: i64,
        now: DateTime<Utc>,
    ) -> Result<i64, AppError> {
        let template_id = goods
            .coupon_template_id
            .ok_or_else(|| AppError::conflict("COUPON_TEMPLATE_UNAVAILABLE", "券模板未配置"))?;
        let template: CouponTemplateRow = sqlx::query_as(&format!(
            "SELECT {} FROM coupon_template WHERE id = $1 FOR UPDATE",
            TEMPLATE_COLUMNS
        ))
        .bind(template_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?
        .ok_or_else(|| {
            AppError::conflict("COUPON_TEMPLATE_UNAVAILABLE", "关联券模板不存在或不可用")
        })?;
        if template.status != STATUS_ENABLED {
            return Err(AppError::conflict(
                "COUPON_TEMPLATE_UNAVAILABLE",
                "关联券模板已停用",
            ));
        }
        if template.valid_type == COUPON_VALID_FIXED
            && template.valid_to.map(|to| to < now).unwrap_or(false)
        {
            return Err(AppError::conflict("COUPON_EXPIRED", "关联券模板已过期"));
        }
        let issued: Option<i32> = sqlx::query_scalar(
            "UPDATE coupon_template SET issued_qty = issued_qty + 1, updated_at = $2 \
             WHERE id = $1 AND status = 'enabled' AND issued_qty < total_qty \
             RETURNING issued_qty",
        )
        .bind(template_id)
        .bind(now)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        if issued.is_none() {
            return Err(AppError::conflict(
                "COUPON_SOLD_OUT",
                "优惠券发放量已达上限",
            ));
        }
        let claimed: Option<i32> = sqlx::query_scalar(
            "INSERT INTO coupon_claim_counter (template_id, user_id, claimed_qty, updated_at) \
             VALUES ($1, $2, 1, $3) \
             ON CONFLICT (template_id, user_id) DO UPDATE SET \
             claimed_qty = coupon_claim_counter.claimed_qty + 1, updated_at = EXCLUDED.updated_at \
             WHERE coupon_claim_counter.claimed_qty < $4 \
             RETURNING claimed_qty",
        )
        .bind(template_id)
        .bind(user_id)
        .bind(now)
        .bind(template.per_user_limit)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        if claimed.is_none() {
            return Err(AppError::conflict(
                "COUPON_LIMIT_EXCEEDED",
                "已达到该券每人限领数量",
            ));
        }
        let input = template.to_input();
        let (valid_from, valid_to) = input.resolve_instance_validity(now);
        let instance_id: i64 = sqlx::query_scalar(
            "INSERT INTO coupon_instance \
             (template_id, user_id, status, valid_from, valid_to, created_at, updated_at) \
             VALUES ($1, $2, 'unused', $3, $4, $5, $5) RETURNING id",
        )
        .bind(template_id)
        .bind(user_id)
        .bind(valid_from)
        .bind(valid_to)
        .bind(now)
        .fetch_one(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        sqlx::query(
            "INSERT INTO coupon_grant \
             (template_id, user_id, instance_id, channel, operator, operator_id, created_at) \
             VALUES ($1, $2, $3, 'exchange', 'system', NULL, $4)",
        )
        .bind(template_id)
        .bind(user_id)
        .bind(instance_id)
        .bind(now)
        .execute(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        Ok(instance_id)
    }

    pub async fn mp_list_exchanges(
        &self,
        user_id: i64,
        query: ExchangeOrderQuery,
    ) -> Result<ExchangeOrderListResponse, AppError> {
        let (page, page_size) = normalize_page(query.page, query.page_size, 20, 50);
        let offset = page_offset(page, page_size);
        let status = clean_filter(query.status.as_deref());
        if let Some(status) = &status {
            validate_exchange_order_status(status)?;
        }
        let now = self.now();
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM exchange_order o WHERE o.user_id = $1 \
             AND ($2::text IS NULL OR o.status = $2)",
        )
        .bind(user_id)
        .bind(&status)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let rows: Vec<ExchangeOrderJoinedRow> = sqlx::query_as(&format!(
            "{EXCHANGE_ORDER_SELECT} WHERE o.user_id = $1 \
             AND ($2::text IS NULL OR o.status = $2) \
             ORDER BY o.created_at DESC, o.id DESC LIMIT $3 OFFSET $4"
        ))
        .bind(user_id)
        .bind(&status)
        .bind(page_size as i64)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(ExchangeOrderListResponse {
            items: rows.into_iter().map(|row| row.into_item_at(now)).collect(),
            total,
            page,
            page_size,
            has_more: offset + (page_size as i64) < total,
        })
    }

    pub async fn mp_get_exchange(
        &self,
        user_id: i64,
        exchange_no: &str,
    ) -> Result<ExchangeOrderItem, AppError> {
        let now = self.now();
        let row: Option<ExchangeOrderJoinedRow> = sqlx::query_as(&format!(
            "{EXCHANGE_ORDER_SELECT} WHERE o.exchange_no = $1 AND o.user_id = $2"
        ))
        .bind(exchange_no.trim())
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)?;
        row.map(|row| row.into_item_at(now))
            .ok_or_else(|| AppError::not_found("EXCHANGE_NOT_FOUND", "兑换单不存在"))
    }

    /// 兑换提交后不可撤销：统一返回 409 `EXCHANGE_FINAL`，积分、库存与兑换单均不变（MKT-E-23）。
    pub async fn mp_cancel_exchange(
        &self,
        user_id: i64,
        exchange_no: &str,
    ) -> Result<(), AppError> {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM exchange_order WHERE exchange_no = $1 AND user_id = $2)",
        )
        .bind(exchange_no.trim())
        .bind(user_id)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        if !exists {
            return Err(AppError::not_found("EXCHANGE_NOT_FOUND", "兑换单不存在"));
        }
        Err(AppError::conflict(
            "EXCHANGE_FINAL",
            "积分兑换提交后不可撤销，积分与库存均不变化",
        ))
    }

    pub async fn admin_list_exchanges(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        query: AdminExchangeOrderQuery,
    ) -> Result<ExchangeOrderListResponse, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_READ,
            "exchange_order.list",
            "exchange_order",
            meta,
        )
        .await?;
        let (page, page_size) = normalize_page(query.page, query.page_size, 20, 100);
        let offset = page_offset(page, page_size);
        let status = clean_filter(query.status.as_deref());
        if let Some(status) = &status {
            validate_exchange_order_status(status)?;
        }
        let from = parse_time_bound(query.from.as_deref(), false)?;
        let to = parse_time_bound(query.to.as_deref(), true)?;
        let now = self.now();
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM exchange_order o \
             WHERE ($1::bigint IS NULL OR o.user_id = $1) \
               AND ($2::bigint IS NULL OR o.goods_id = $2) \
               AND ($3::text IS NULL OR o.status = $3) \
               AND ($4::timestamptz IS NULL OR o.created_at >= $4) \
               AND ($5::timestamptz IS NULL OR o.created_at < $5)",
        )
        .bind(query.user_id)
        .bind(query.goods_id)
        .bind(&status)
        .bind(from)
        .bind(to)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let rows: Vec<ExchangeOrderJoinedRow> = sqlx::query_as(&format!(
            "{EXCHANGE_ORDER_SELECT} \
             WHERE ($1::bigint IS NULL OR o.user_id = $1) \
               AND ($2::bigint IS NULL OR o.goods_id = $2) \
               AND ($3::text IS NULL OR o.status = $3) \
               AND ($4::timestamptz IS NULL OR o.created_at >= $4) \
               AND ($5::timestamptz IS NULL OR o.created_at < $5) \
             ORDER BY o.created_at DESC, o.id DESC LIMIT $6 OFFSET $7"
        ))
        .bind(query.user_id)
        .bind(query.goods_id)
        .bind(&status)
        .bind(from)
        .bind(to)
        .bind(page_size as i64)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(ExchangeOrderListResponse {
            items: rows.into_iter().map(|row| row.into_item_at(now)).collect(),
            total,
            page,
            page_size,
            has_more: offset + (page_size as i64) < total,
        })
    }

    async fn load_exchange_by_id(
        &self,
        conn: &mut PgConnection,
        id: i64,
        now: DateTime<Utc>,
    ) -> Result<Option<ExchangeOrderItem>, AppError> {
        let row: Option<ExchangeOrderJoinedRow> =
            sqlx::query_as(&format!("{EXCHANGE_ORDER_SELECT} WHERE o.id = $1"))
                .bind(id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(Self::db_error)?;
        Ok(row.map(|row| row.into_item_at(now)))
    }

    async fn load_exchange_coupon_template(
        &self,
        template_id: i64,
    ) -> Result<CouponTemplateRow, AppError> {
        sqlx::query_as(&format!(
            "SELECT {} FROM coupon_template WHERE id = $1",
            TEMPLATE_COLUMNS
        ))
        .bind(template_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)?
        .ok_or_else(|| AppError::not_found("COUPON_TEMPLATE_NOT_FOUND", "优惠券模板不存在"))
    }
}

pub(crate) fn validate_config_status(raw: &str) -> Result<String, AppError> {
    match raw.trim() {
        STATUS_ENABLED => Ok(STATUS_ENABLED.to_string()),
        STATUS_DISABLED => Ok(STATUS_DISABLED.to_string()),
        _ => Err(AppError::validation(
            "status",
            "状态仅支持 enabled / disabled",
        )),
    }
}

fn clean_filter(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("all"))
        .map(str::to_string)
}

fn validate_exchange_order_status(raw: &str) -> Result<(), AppError> {
    match raw {
        EXCHANGE_STATUS_COMPLETED | EXCHANGE_STATUS_FAILED => Ok(()),
        _ => Err(AppError::validation(
            "status",
            "兑换单状态仅支持 completed / failed",
        )),
    }
}

#[allow(dead_code)]
pub(crate) fn exchange_log_json<T: serde::Serialize>(items: &[T]) -> serde_json::Value {
    json_list(items)
}
