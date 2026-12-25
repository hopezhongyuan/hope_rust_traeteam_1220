//! 10 积分商城：兑换商品管理、积分兑换（库存条件更新 + 同事务扣积分 + 券即时发放）、
//! 兑换记录与不可撤销口径。

use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::PgConnection;

use shop_domain::marketing::*;
use shop_domain::product::AppError;
use shop_domain::settings::RequestMeta;
use shop_domain::user::InternalPointChangeRequest;

use super::contract::reject_points_insufficient;
use super::model::*;
use super::{json_list, MarketingService};

const EXCHANGE_ORDER_SELECT: &str =
    "SELECT o.id, o.exchange_no, o.user_id, u.user_no, u.nickname, \
    o.goods_id, o.goods_name, o.goods_type, o.points, o.status, o.idempotency_key, \
    o.coupon_instance_id, \
    ci.template_id AS coupon_template_id, ct.name AS coupon_name, ct.\"type\" AS coupon_kind, \
    ct.amount AS coupon_amount, ct.threshold AS coupon_threshold, ci.status AS coupon_status, \
    ci.valid_from AS coupon_valid_from, ci.valid_to AS coupon_valid_to, o.created_at \
    FROM exchange_order o \
    LEFT JOIN \"user\" u ON u.id = o.user_id \
    LEFT JOIN coupon_instance ci ON ci.id = o.coupon_instance_id \
    LEFT JOIN coupon_template ct ON ct.id = ci.template_id";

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
             WHERE ($1::text IS NULL OR g.name ILIKE $1 ESCAPE '\\') \
               AND ($2::text IS NULL OR g.\"type\" = $2) \
               AND ($3::text IS NULL OR g.status = $3)",
        )
        .bind(&keyword)
        .bind(&kind)
        .bind(&status)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let rows: Vec<ExchangeGoodsJoinedRow> = sqlx::query_as(
            "SELECT g.id, g.name, g.\"type\" AS kind, g.points, g.stock, g.coupon_template_id, \
             ct.name AS coupon_template_name, g.status, g.created_at, g.updated_at \
             FROM exchange_goods g \
             LEFT JOIN coupon_template ct ON ct.id = g.coupon_template_id \
             WHERE ($1::text IS NULL OR g.name ILIKE $1 ESCAPE '\\') \
               AND ($2::text IS NULL OR g.\"type\" = $2) \
               AND ($3::text IS NULL OR g.status = $3) \
             ORDER BY g.id DESC LIMIT $4 OFFSET $5",
        )
        .bind(&keyword)
        .bind(&kind)
        .bind(&status)
        .bind(page_size as i64)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(ExchangeGoodsListResponse {
            items: rows
                .into_iter()
                .map(ExchangeGoodsJoinedRow::into_item)
                .collect(),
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
        let row: Option<ExchangeGoodsJoinedRow> = sqlx::query_as(
            "SELECT g.id, g.name, g.\"type\" AS kind, g.points, g.stock, g.coupon_template_id, \
             ct.name AS coupon_template_name, g.status, g.created_at, g.updated_at \
             FROM exchange_goods g \
             LEFT JOIN coupon_template ct ON ct.id = g.coupon_template_id \
             WHERE g.id = $1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(row.map(ExchangeGoodsJoinedRow::into_item))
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
        let name = validate_exchange_goods_name(&req.name)?;
        let kind = validate_exchange_kind(&req.kind)?;
        let points = validate_exchange_points(req.points)?;
        let stock = validate_exchange_stock(req.stock)?;
        let status = match req.status.as_deref() {
            Some(raw) => validate_config_status(raw)?,
            None => STATUS_ENABLED.to_string(),
        };
        let coupon_template_id = match kind.as_str() {
            EXCHANGE_TYPE_COUPON => {
                let template_id = req.coupon_template_id.ok_or_else(|| {
                    AppError::validation("coupon_template_id", "券类兑换商品必须关联券模板")
                })?;
                self.ensure_coupon_template_exists(template_id).await?;
                Some(template_id)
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
        let now = self.now();
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO exchange_goods \
             (name, \"type\", points, stock, coupon_template_id, status, created_by, updated_by, \
              created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $7, $8, $8) RETURNING id",
        )
        .bind(&name)
        .bind(&kind)
        .bind(points)
        .bind(stock)
        .bind(coupon_template_id)
        .bind(&status)
        .bind(actor.operator_id)
        .bind(now)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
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
            Some(json!({
                "name": item.name,
                "type": item.kind,
                "points": item.points,
                "stock": item.stock,
                "coupon_template_id": item.coupon_template_id,
                "status": item.status,
            })),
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
        let existing = self
            .load_exchange_goods_joined(id)
            .await?
            .ok_or_else(|| AppError::not_found("EXCHANGE_GOODS_NOT_FOUND", "兑换商品不存在"))?;
        let name = match req.name {
            Some(raw) => validate_exchange_goods_name(&raw)?,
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
        let status = match req.status {
            Some(raw) => validate_config_status(&raw)?,
            None => existing.status.clone(),
        };
        let now = self.now();
        sqlx::query(
            "UPDATE exchange_goods SET name = $2, points = $3, stock = $4, status = $5, \
             updated_by = $6, updated_at = $7 WHERE id = $1",
        )
        .bind(id)
        .bind(&name)
        .bind(points)
        .bind(stock)
        .bind(&status)
        .bind(actor.operator_id)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(Self::db_error)?;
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
            })),
            Some(json!({
                "name": item.name,
                "points": item.points,
                "stock": item.stock,
                "status": item.status,
            })),
        )
        .await;
        Ok(item)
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
            "SELECT COUNT(*) FROM exchange_goods g WHERE g.status = 'enabled' \
             AND ($1::text IS NULL OR g.name ILIKE $1 ESCAPE '\\') \
             AND ($2::text IS NULL OR g.\"type\" = $2)",
        )
        .bind(&keyword)
        .bind(&kind)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let rows: Vec<ExchangeGoodsJoinedRow> = sqlx::query_as(
            "SELECT g.id, g.name, g.\"type\" AS kind, g.points, g.stock, g.coupon_template_id, \
             ct.name AS coupon_template_name, g.status, g.created_at, g.updated_at \
             FROM exchange_goods g \
             LEFT JOIN coupon_template ct ON ct.id = g.coupon_template_id \
             WHERE g.status = 'enabled' \
               AND ($1::text IS NULL OR g.name ILIKE $1 ESCAPE '\\') \
               AND ($2::text IS NULL OR g.\"type\" = $2) \
             ORDER BY g.id ASC LIMIT $3 OFFSET $4",
        )
        .bind(&keyword)
        .bind(&kind)
        .bind(page_size as i64)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(ExchangeGoodsListResponse {
            items: rows
                .into_iter()
                .map(ExchangeGoodsJoinedRow::into_item)
                .collect(),
            total,
            page,
            page_size,
            has_more: offset + (page_size as i64) < total,
        })
    }

    /// 提交兑换：库存条件更新 + 券模板发放量条件更新 + 每人限领条件更新 + 02 积分同事务扣减；
    /// 任一步失败整单回滚，不产生半成品（MKT-BR-PTS-05）。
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

        // 同一幂等键串行化，避免并发重复提交产生两张兑换单。
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
            .bind(format!("marketing:exchange:{idempotency_key}"))
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;

        let existing: Option<ExchangeOrderRow> = sqlx::query_as(
            "SELECT id, exchange_no, user_id, goods_id, goods_name, goods_type, points, status, \
             idempotency_key, coupon_instance_id, created_at \
             FROM exchange_order WHERE idempotency_key = $1",
        )
        .bind(&idempotency_key)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        if let Some(existing) = existing {
            if existing.user_id != user_id {
                tx.rollback().await.ok();
                return Err(AppError::conflict(
                    "IDEMPOTENCY_CONFLICT",
                    "幂等键已被其他用户占用",
                ));
            }
            let item = self
                .load_exchange_by_id(&mut tx, existing.id, now)
                .await?
                .ok_or_else(|| AppError::internal("兑换单读取失败"))?;
            let balance: i64 = sqlx::query_scalar(
                "SELECT COALESCE((SELECT balance FROM point_account WHERE user_id = $1), 0)::bigint",
            )
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            tx.rollback().await.ok();
            return Ok(ExchangeResultResponse {
                points_spent: item.points,
                points_balance: balance,
                order: item,
            });
        }

        // 1) 库存条件更新：stock >= 1 才扣减，保证并发不超兑。
        let goods: Option<ExchangeGoodsRow> = sqlx::query_as(
            "UPDATE exchange_goods SET stock = stock - 1, updated_at = $2 \
             WHERE id = $1 AND status = 'enabled' AND stock >= 1 \
             RETURNING id, name, \"type\" AS kind, points, stock, coupon_template_id, status, \
             created_by, updated_by, created_at, updated_at",
        )
        .bind(req.goods_id)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some(goods) = goods else {
            let current: Option<(String, i32)> =
                sqlx::query_as("SELECT status, stock FROM exchange_goods WHERE id = $1")
                    .bind(req.goods_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(Self::db_error)?;
            tx.rollback().await.ok();
            return match current {
                None => Err(AppError::not_found(
                    "EXCHANGE_GOODS_NOT_FOUND",
                    "兑换商品不存在",
                )),
                Some((status, _)) if status != STATUS_ENABLED => Err(AppError::conflict(
                    "EXCHANGE_GOODS_UNAVAILABLE",
                    "兑换商品已下架",
                )),
                Some(_) => Err(AppError::conflict(
                    "EXCHANGE_STOCK_INSUFFICIENT",
                    "兑换商品库存不足",
                )),
            };
        };

        // 2) 兑换单号：EX + 北京时间日期 + 6 位序号（独立序列，不随业务回滚复用）。
        let seq: i64 = sqlx::query_scalar("SELECT nextval('exchange_no_seq')")
            .fetch_one(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        let date_part = shanghai_date(now).format("%Y%m%d").to_string();
        let exchange_no = format!("EX{}{:06}", date_part, seq % 1_000_000);

        // 3) 券类兑换：条件更新券模板发放量 + 每人限领 + 生成券实例与发放记录。
        let mut coupon_instance_id: Option<i64> = None;
        if goods.kind == EXCHANGE_TYPE_COUPON {
            let template_id = goods
                .coupon_template_id
                .ok_or_else(|| AppError::conflict("COUPON_TEMPLATE_UNAVAILABLE", "券模板未配置"))?;
            let template: Option<CouponTemplateRow> = sqlx::query_as(&format!(
                "SELECT {} FROM coupon_template WHERE id = $1 FOR UPDATE",
                TEMPLATE_COLUMNS
            ))
            .bind(template_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            let Some(template) = template else {
                tx.rollback().await.ok();
                return Err(AppError::conflict(
                    "COUPON_TEMPLATE_UNAVAILABLE",
                    "关联券模板不存在或不可用",
                ));
            };
            if template.status != STATUS_ENABLED {
                tx.rollback().await.ok();
                return Err(AppError::conflict(
                    "COUPON_TEMPLATE_UNAVAILABLE",
                    "关联券模板已停用",
                ));
            }
            if template.valid_type == COUPON_VALID_FIXED
                && template.valid_to.map(|to| to < now).unwrap_or(false)
            {
                tx.rollback().await.ok();
                return Err(AppError::conflict("COUPON_EXPIRED", "关联券模板已过期"));
            }
            let issued: Option<i32> = sqlx::query_scalar(
                "UPDATE coupon_template SET issued_qty = issued_qty + 1, updated_at = $2 \
                 WHERE id = $1 AND status = 'enabled' AND issued_qty < total_qty \
                 RETURNING issued_qty",
            )
            .bind(template_id)
            .bind(now)
            .fetch_optional(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            if issued.is_none() {
                tx.rollback().await.ok();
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
            .fetch_optional(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            if claimed.is_none() {
                tx.rollback().await.ok();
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
            .fetch_one(&mut *tx)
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
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            coupon_instance_id = Some(instance_id);
        }

        // 4) 扣积分：调用 02 同事务扣减，条件更新不得为负；不足返回 409 POINTS_INSUFFICIENT。
        let point_req = InternalPointChangeRequest {
            change_amount: -(goods.points as i64),
            biz_type: POINT_BIZ_EXCHANGE.to_string(),
            biz_id: exchange_no.clone(),
            idempotency_key: Some(format!("exchange:{exchange_no}")),
            remark: Some("积分兑换".to_string()),
        };
        let point_resp = match self
            .users
            .internal_point_change_on(&mut tx, user_id, point_req)
            .await
        {
            Ok(resp) => resp,
            Err(err) => {
                tx.rollback().await.ok();
                return Err(reject_points_insufficient(err));
            }
        };

        // 5) 生成兑换单（已完成）
        let order_id: i64 = sqlx::query_scalar(
            "INSERT INTO exchange_order \
             (exchange_no, user_id, goods_id, goods_name, goods_type, points, status, \
              idempotency_key, coupon_instance_id, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, 'completed', $7, $8, $9) RETURNING id",
        )
        .bind(&exchange_no)
        .bind(user_id)
        .bind(goods.id)
        .bind(&goods.name)
        .bind(&goods.kind)
        .bind(goods.points)
        .bind(&idempotency_key)
        .bind(coupon_instance_id)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;

        let item = self
            .load_exchange_by_id(&mut tx, order_id, now)
            .await?
            .ok_or_else(|| AppError::internal("兑换单读取失败"))?;
        tx.commit().await.map_err(Self::db_error)?;
        Ok(ExchangeResultResponse {
            order: item,
            points_spent: goods.points,
            points_balance: point_resp.account.balance,
        })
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

    async fn ensure_coupon_template_exists(&self, template_id: i64) -> Result<(), AppError> {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM coupon_template WHERE id = $1)")
                .bind(template_id)
                .fetch_one(&self.pool)
                .await
                .map_err(Self::db_error)?;
        if !exists {
            return Err(AppError::not_found(
                "COUPON_TEMPLATE_NOT_FOUND",
                "优惠券模板不存在",
            ));
        }
        Ok(())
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
