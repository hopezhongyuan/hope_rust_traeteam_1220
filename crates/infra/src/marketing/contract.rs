//! 03 订单内部契约：quote（会员折扣 + 券校验与分摊）、paid（核销券 + 成长值 + 返积分）、
//! refund（扣回成长值 + 扣回积分 + 退券），全部以订单号 / 退款单号幂等。

use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::{PgConnection, Postgres, Transaction};

use shop_domain::marketing::*;
use shop_domain::product::{AppError, ErrorKind};
use shop_domain::user::InternalPointChangeRequest;

use super::model::*;
use super::{truncate_chars, MarketingService};

const ORDER_USER_MISSING: &str = "USER_NOT_FOUND";

pub(crate) struct GrowthChangeOutcome {
    pub actual_delta: i32,
}

pub(crate) async fn load_all_levels(
    conn: &mut PgConnection,
) -> Result<Vec<MemberLevelRow>, AppError> {
    sqlx::query_as::<_, MemberLevelRow>(&format!(
        "SELECT {} FROM member_level ORDER BY threshold ASC, id ASC",
        LEVEL_COLUMNS
    ))
    .fetch_all(conn)
    .await
    .map_err(MarketingService::db_error)
}

/// 按成长值选取等级：启用等级中阈值不超过成长值的最高等级；无匹配时回退到最低启用等级。
pub(crate) fn pick_level(levels: &[MemberLevelRow], balance: i32) -> Option<&MemberLevelRow> {
    let matched = levels
        .iter()
        .filter(|level| level.status == LEVEL_STATUS_ENABLED && level.threshold <= balance)
        .max_by_key(|level| (level.threshold, level.id));
    matched.or_else(|| {
        levels
            .iter()
            .filter(|level| level.status == LEVEL_STATUS_ENABLED)
            .min_by_key(|level| (level.threshold, level.id))
    })
}

fn base_level(levels: &[MemberLevelRow]) -> Result<&MemberLevelRow, AppError> {
    levels
        .iter()
        .filter(|level| level.status == LEVEL_STATUS_ENABLED)
        .min_by_key(|level| (level.threshold, level.id))
        .or_else(|| {
            levels
                .iter()
                .min_by_key(|level| (level.threshold, level.id))
        })
        .ok_or_else(|| AppError::internal("会员等级未初始化"))
}

/// 与 `change_growth` 完全一致的等级判定：启用阈值匹配最高级，否则最低启用级，全停用时兜底最低级。
pub(crate) fn pick_level_or_base(
    levels: &[MemberLevelRow],
    balance: i32,
) -> Result<&MemberLevelRow, AppError> {
    match pick_level(levels, balance) {
        Some(level) => Ok(level),
        None => base_level(levels),
    }
}

fn level_name_of(levels: &[MemberLevelRow], level_id: i64) -> String {
    levels
        .iter()
        .find(|level| level.id == level_id)
        .map(|level| level.name.clone())
        .unwrap_or_default()
}

/// 将 member_level 同步到 02 `"user".level_value / level_name` 快照：
/// level_value 为按阈值升序的等级序号（02 user_level 仅 1–4，超出部分夹取到 4，名称以 level_name 为准）。
pub(crate) fn level_rank(levels: &[MemberLevelRow], level_id: i64) -> i16 {
    let rank = levels
        .iter()
        .position(|level| level.id == level_id)
        .map(|index| index as i16 + 1)
        .unwrap_or(1);
    rank.clamp(1, 4)
}

impl MarketingService {
    /// 同事务变更成长值并重算等级（升级 / 降级均写流水），同步 02 用户等级快照。
    /// `requested_delta > 0` 增加；`< 0` 扣减且余额不低于 0（实际扣减以返回 `actual_delta` 为准）。
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn change_growth(
        &self,
        conn: &mut PgConnection,
        user_id: i64,
        requested_delta: i32,
        source: &str,
        order_no: Option<&str>,
        idempotency_key: &str,
        remark: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<GrowthChangeOutcome, AppError> {
        let levels = load_all_levels(conn).await?;
        let base = base_level(&levels)?;
        sqlx::query(
            "INSERT INTO growth_account (user_id, level_id, balance, version, created_at, updated_at) \
             VALUES ($1, $2, 0, 0, $3, $3) ON CONFLICT (user_id) DO NOTHING",
        )
        .bind(user_id)
        .bind(base.id)
        .bind(now)
        .execute(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let account: GrowthAccountRow = sqlx::query_as(
            "SELECT user_id, level_id, balance, version, created_at, updated_at \
             FROM growth_account WHERE user_id = $1 FOR UPDATE",
        )
        .bind(user_id)
        .fetch_one(&mut *conn)
        .await
        .map_err(Self::db_error)?;

        let level_before = level_name_of(&levels, account.level_id);
        let new_balance = (account.balance as i64 + requested_delta as i64).max(0);
        let new_balance_i32 =
            i32::try_from(new_balance).map_err(|_| AppError::internal("成长值超出范围"))?;
        let actual_delta = new_balance_i32 - account.balance;
        let new_level = pick_level_or_base(&levels, new_balance_i32)?;
        let level_after = new_level.name.clone();

        sqlx::query(
            "UPDATE growth_account SET balance = $2, level_id = $3, version = version + 1, \
             updated_at = $4 WHERE user_id = $1",
        )
        .bind(user_id)
        .bind(new_balance_i32)
        .bind(new_level.id)
        .bind(now)
        .execute(&mut *conn)
        .await
        .map_err(Self::db_error)?;

        if new_level.id != account.level_id {
            let rank = level_rank(&levels, new_level.id);
            let snapshot_name = truncate_chars(&new_level.name, 20);
            sqlx::query(
                "UPDATE \"user\" SET level_value = $2, level_name = $3, updated_at = $4 WHERE id = $1",
            )
            .bind(user_id)
            .bind(rank)
            .bind(snapshot_name)
            .bind(now)
            .execute(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        }

        if actual_delta != 0 {
            let insert = sqlx::query(
                "INSERT INTO growth_ledger \
                 (user_id, change_value, balance_after, source, order_no, idempotency_key, \
                  level_before, level_after, remark, created_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
            )
            .bind(user_id)
            .bind(actual_delta)
            .bind(new_balance_i32)
            .bind(source)
            .bind(order_no)
            .bind(idempotency_key)
            .bind(&level_before)
            .bind(&level_after)
            .bind(remark)
            .bind(now)
            .execute(&mut *conn)
            .await;
            if let Err(err) = insert {
                if Self::is_unique_violation(&err, "uk_growth_idem") {
                    return Err(AppError::conflict(
                        "IDEMPOTENCY_CONFLICT",
                        "成长值幂等键已被占用",
                    ));
                }
                return Err(Self::db_error(err));
            }
        }

        Ok(GrowthChangeOutcome { actual_delta })
    }

    // ---------------- quote ----------------

    pub async fn internal_quote(
        &self,
        req: InternalQuoteRequest,
    ) -> Result<InternalQuoteResponse, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        self.internal_quote_on(&mut conn, req).await
    }

    /// 03 订单内部契约：在订单事务连接上完成营销报价，禁止持事务再取连接。
    pub async fn quote_contract_on(
        &self,
        conn: &mut PgConnection,
        request: shop_domain::order::MarketingQuoteRequest,
    ) -> Result<shop_domain::order::MarketingQuoteResult, AppError> {
        let internal = InternalQuoteRequest {
            idempotency_key: request.idempotency_key,
            order_no: request.order_no,
            user_id: request.user_id,
            items: request
                .items
                .into_iter()
                .map(|item| InternalQuoteItem {
                    sku_id: item.sku_id,
                    product_id: item.product_id,
                    product_name: Some(item.product_name),
                    qty: item.qty,
                    unit_price_cents: item.unit_price_cents,
                    item_amount_cents: item.item_amount_cents,
                    exclude_member_discount: item.exclude_member_discount,
                })
                .collect(),
            coupon_instance_id: request.coupon_instance_id,
            coupon_instance_ids: None,
            address: None,
        };
        let response = self.internal_quote_on(conn, internal).await?;
        Ok(shop_domain::order::MarketingQuoteResult {
            item_amount: response.item_amount,
            member_discount_amount: response.member_discount_amount,
            coupon_discount_amount: response.coupon_discount_amount,
            pay_amount: response.pay_amount,
            coupon_instance_id: response.coupon_instance_id,
        })
    }

    pub async fn internal_quote_on(
        &self,
        conn: &mut PgConnection,
        req: InternalQuoteRequest,
    ) -> Result<InternalQuoteResponse, AppError> {
        let idempotency_key = validate_idempotency_key("idempotency_key", &req.idempotency_key)?;
        let order_no = validate_order_no(&req.order_no)?;
        if req.user_id <= 0 {
            return Err(AppError::validation("user_id", "用户 ID 无效"));
        }
        if req.items.is_empty() {
            return Err(AppError::validation("items", "商品明细不能为空"));
        }
        let mut item_amount: i64 = 0;
        let mut participating: i64 = 0;
        for item in &req.items {
            if item.qty < 1 {
                return Err(AppError::validation("items", "商品数量必须大于 0"));
            }
            if item.unit_price_cents < 1 {
                return Err(AppError::validation("items", "商品单价必须大于 0"));
            }
            let expected = item.unit_price_cents as i64 * item.qty as i64;
            if item.item_amount_cents < 1 || item.item_amount_cents as i64 != expected {
                return Err(AppError::validation("items", "商品小计与单价数量不一致"));
            }
            item_amount += item.item_amount_cents as i64;
            if !item.exclude_member_discount {
                participating += item.item_amount_cents as i64;
            }
        }
        if item_amount < 1 || item_amount > i32::MAX as i64 {
            return Err(AppError::validation("items", "商品金额无效"));
        }

        // 幂等：同一幂等键或同一订单号已报价则返回原结果；键与订单号不一致视为冲突。
        if let Some(existing) = Self::load_quote_on(conn, &order_no, &idempotency_key).await? {
            return self.quote_replay(existing, &order_no, &idempotency_key);
        }

        // 一单一张：多张不同券直接 409 COUPON_STACK_FORBIDDEN，只保留首张。
        let mut coupon_ids: Vec<i64> = Vec::new();
        if let Some(id) = req.coupon_instance_id {
            coupon_ids.push(id);
        }
        if let Some(list) = &req.coupon_instance_ids {
            for id in list {
                if !coupon_ids.contains(id) {
                    coupon_ids.push(*id);
                }
            }
        }
        if coupon_ids.len() > 1 {
            return Err(
                AppError::conflict("COUPON_STACK_FORBIDDEN", "一单仅可使用一张优惠券")
                    .with_details(json!({
                        "kept_coupon_instance_id": coupon_ids[0],
                        "rejected_coupon_instance_ids": coupon_ids[1..].to_vec(),
                    })),
            );
        }
        let coupon_instance_id = coupon_ids.first().copied();

        // 02 用户存在性
        let user_exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM \"user\" WHERE id = $1)")
                .bind(req.user_id)
                .fetch_one(&mut *conn)
                .await
                .map_err(Self::db_error)?;
        if !user_exists {
            return Err(AppError::not_found(ORDER_USER_MISSING, "用户不存在"));
        }

        let now = self.now();

        // 会员等级与折扣率（读取 10 自身成长账户；未建立成长账户的用户按最低启用等级）。
        let discount_rate = self.member_discount_rate_on(conn, req.user_id).await?;
        let member_discount_amount =
            compute_member_discount(participating, item_amount, discount_rate);
        let discounted = item_amount - member_discount_amount as i64;

        // 优惠券校验与分摊：门槛按商品原价，优惠在会员折扣后扣减，券后实付最低 1 分。
        let (pay_amount, coupon_discount_amount) = match coupon_instance_id {
            None => (discounted.max(1) as i32, 0),
            Some(coupon_id) => {
                let (coupon_amount, threshold) = self
                    .validate_coupon_for_quote_on(conn, coupon_id, req.user_id, item_amount, now)
                    .await?;
                let (pay, discount) = compute_coupon_settlement(discounted, coupon_amount);
                if item_amount < threshold as i64 {
                    return Err(
                        AppError::conflict("COUPON_THRESHOLD", "未满足优惠券使用门槛")
                            .with_details(json!({
                                "threshold": threshold,
                                "item_amount": item_amount,
                            })),
                    );
                }
                (pay, discount)
            }
        };

        let response = InternalQuoteResponse {
            item_amount: item_amount as i32,
            member_discount_amount,
            coupon_discount_amount,
            pay_amount,
            coupon_instance_id,
        };
        let inserted = sqlx::query(
            "INSERT INTO marketing_quote \
             (idempotency_key, order_no, user_id, coupon_instance_id, item_amount, \
              member_discount_amount, coupon_discount_amount, pay_amount, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
             ON CONFLICT DO NOTHING RETURNING id",
        )
        .bind(&idempotency_key)
        .bind(&order_no)
        .bind(req.user_id)
        .bind(coupon_instance_id)
        .bind(response.item_amount)
        .bind(response.member_discount_amount)
        .bind(response.coupon_discount_amount)
        .bind(response.pay_amount)
        .bind(now)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        if inserted.is_none() {
            // 并发同订单 / 同幂等键报价：读取已落库结果并校验一致。
            if let Some(existing) = Self::load_quote_on(conn, &order_no, &idempotency_key).await? {
                return self.quote_replay(existing, &order_no, &idempotency_key);
            }
            return Err(AppError::conflict(
                "IDEMPOTENCY_CONFLICT",
                "幂等键已被其他请求占用",
            ));
        }
        Ok(response)
    }

    async fn load_quote_on(
        conn: &mut PgConnection,
        order_no: &str,
        idempotency_key: &str,
    ) -> Result<Option<MarketingQuoteRow>, AppError> {
        sqlx::query_as::<_, MarketingQuoteRow>(
            "SELECT id, idempotency_key, order_no, user_id, coupon_instance_id, item_amount, \
             member_discount_amount, coupon_discount_amount, pay_amount, created_at \
             FROM marketing_quote WHERE order_no = $1 OR idempotency_key = $2 LIMIT 1",
        )
        .bind(order_no)
        .bind(idempotency_key)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)
    }

    fn quote_replay(
        &self,
        existing: MarketingQuoteRow,
        order_no: &str,
        idempotency_key: &str,
    ) -> Result<InternalQuoteResponse, AppError> {
        if existing.order_no != order_no || existing.idempotency_key != idempotency_key {
            return Err(AppError::conflict(
                "IDEMPOTENCY_CONFLICT",
                "幂等键或订单号已被其他报价占用",
            ));
        }
        Ok(InternalQuoteResponse {
            item_amount: existing.item_amount,
            member_discount_amount: existing.member_discount_amount,
            coupon_discount_amount: existing.coupon_discount_amount,
            pay_amount: existing.pay_amount,
            coupon_instance_id: existing.coupon_instance_id,
        })
    }

    async fn member_discount_rate_on(
        &self,
        conn: &mut PgConnection,
        user_id: i64,
    ) -> Result<i32, AppError> {
        let level: Option<MemberLevelRow> = sqlx::query_as(&format!(
            "SELECT {cols} FROM member_level WHERE id = COALESCE(\
                (SELECT level_id FROM growth_account WHERE user_id = $1),\
                (SELECT id FROM member_level ORDER BY threshold ASC, id ASC LIMIT 1)\
             ) LIMIT 1",
            cols = LEVEL_COLUMNS
        ))
        .bind(user_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        if let Some(level) = level {
            if level.status == LEVEL_STATUS_ENABLED {
                return Ok(level.discount_rate);
            }
        }
        // 当前等级停用或缺失：回退到 01 最低启用等级；仍无则不打折。
        let fallback: Option<i32> = sqlx::query_scalar(
            "SELECT discount_rate FROM member_level WHERE status = 'enabled' \
             ORDER BY threshold ASC, id ASC LIMIT 1",
        )
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        Ok(fallback.unwrap_or(10_000))
    }

    async fn validate_coupon_for_quote_on(
        &self,
        conn: &mut PgConnection,
        coupon_id: i64,
        user_id: i64,
        item_amount: i64,
        now: DateTime<Utc>,
    ) -> Result<(i32, i32), AppError> {
        let row: Option<CouponInstanceRow> = sqlx::query_as(
            "SELECT id, template_id, user_id, status, valid_from, valid_to, used_order_no, \
             used_at, created_at, updated_at FROM coupon_instance WHERE id = $1",
        )
        .bind(coupon_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let Some(instance) = row else {
            return Err(AppError::not_found("COUPON_NOT_FOUND", "优惠券不存在"));
        };
        if instance.user_id != user_id {
            return Err(AppError::not_found("COUPON_NOT_FOUND", "优惠券不存在"));
        }
        match instance.status.as_str() {
            COUPON_STATUS_UNUSED => {}
            COUPON_STATUS_USED => return Err(coupon_used_error()),
            COUPON_STATUS_EXPIRED => return Err(coupon_expired_error()),
            COUPON_STATUS_VOIDED => {
                return Err(AppError::conflict("COUPON_VOIDED", "优惠券已作废"));
            }
            _ => return Err(coupon_unavailable_error()),
        }
        if instance.valid_to < now {
            // 惰性过期：未使用且已过有效期的券落库为已过期。
            let _ = sqlx::query(
                "UPDATE coupon_instance SET status = 'expired', updated_at = $2 \
                 WHERE id = $1 AND status = 'unused'",
            )
            .bind(coupon_id)
            .bind(now)
            .execute(&mut *conn)
            .await;
            return Err(coupon_expired_error());
        }
        if instance.valid_from > now {
            return Err(AppError::conflict(
                "COUPON_NOT_STARTED",
                "优惠券尚未到生效时间",
            ));
        }
        let template: Option<CouponTemplateRow> = sqlx::query_as(&format!(
            "SELECT {} FROM coupon_template WHERE id = $1",
            TEMPLATE_COLUMNS
        ))
        .bind(instance.template_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let Some(template) = template else {
            return Err(coupon_unavailable_error());
        };
        if item_amount < template.threshold as i64 {
            return Err(
                AppError::conflict("COUPON_THRESHOLD", "未满足优惠券使用门槛").with_details(
                    json!({
                        "threshold": template.threshold,
                        "item_amount": item_amount,
                    }),
                ),
            );
        }
        Ok((template.amount, template.threshold))
    }

    // ---------------- paid ----------------

    pub async fn internal_paid(
        &self,
        req: InternalPaidRequest,
    ) -> Result<InternalPaidResponse, AppError> {
        let idempotency_key = validate_idempotency_key("idempotency_key", &req.idempotency_key)?;
        let order_no = validate_order_no(&req.order_no)?;
        if req.user_id <= 0 {
            return Err(AppError::validation("user_id", "用户 ID 无效"));
        }
        if req.pay_amount < 1 {
            return Err(AppError::validation("pay_amount", "实付金额必须大于 0"));
        }
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;

        // 1) 以订单号占用幂等：同一订单只生效一次。
        let inserted: Option<MarketingOrderRow> = sqlx::query_as(
            "INSERT INTO marketing_order \
             (order_no, idempotency_key, user_id, pay_amount, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $5) \
             ON CONFLICT DO NOTHING \
             RETURNING id, order_no, idempotency_key, user_id, pay_amount, points_awarded, \
             growth_awarded, points_reversed, growth_reversed, refunded_amount, \
             coupon_instance_id, created_at, updated_at",
        )
        .bind(&order_no)
        .bind(&idempotency_key)
        .bind(req.user_id)
        .bind(req.pay_amount)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;

        let order_row = match inserted {
            Some(row) => row,
            None => {
                let existing: Option<MarketingOrderRow> = sqlx::query_as(
                    "SELECT id, order_no, idempotency_key, user_id, pay_amount, points_awarded, \
                     growth_awarded, points_reversed, growth_reversed, refunded_amount, \
                     coupon_instance_id, created_at, updated_at \
                     FROM marketing_order WHERE order_no = $1 FOR UPDATE",
                )
                .bind(&order_no)
                .fetch_optional(&mut *tx)
                .await
                .map_err(Self::db_error)?;
                tx.rollback().await.ok();
                if let Some(existing) = existing {
                    if existing.idempotency_key != idempotency_key
                        || existing.user_id != req.user_id
                        || existing.pay_amount != req.pay_amount
                    {
                        return Err(AppError::conflict(
                            "IDEMPOTENCY_CONFLICT",
                            "订单号已被其他支付通知占用",
                        ));
                    }
                    return Ok(InternalPaidResponse {
                        points_awarded: existing.points_awarded,
                        idempotent: true,
                    });
                }
                return Err(AppError::conflict(
                    "IDEMPOTENCY_CONFLICT",
                    "幂等键已被其他请求占用",
                ));
            }
        };
        let _ = order_row;

        // 2) 用户存在性
        let user_exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM \"user\" WHERE id = $1)")
                .bind(req.user_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(Self::db_error)?;
        if !user_exists {
            tx.rollback().await.ok();
            return Err(AppError::not_found(ORDER_USER_MISSING, "用户不存在"));
        }

        // 3) 券核销：仅未使用、在有效期内、属于该用户的券可核销；条件更新保证同券并发只成功一次。
        let quote: Option<MarketingQuoteRow> = sqlx::query_as(
            "SELECT id, idempotency_key, order_no, user_id, coupon_instance_id, item_amount, \
             member_discount_amount, coupon_discount_amount, pay_amount, created_at \
             FROM marketing_quote WHERE order_no = $1",
        )
        .bind(&order_no)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let coupon_instance_id = quote.and_then(|row| row.coupon_instance_id);
        if let Some(coupon_id) = coupon_instance_id {
            let consumed: Option<i64> = sqlx::query_scalar(
                "UPDATE coupon_instance SET status = 'used', used_order_no = $2, used_at = $3, \
                 updated_at = $3 \
                 WHERE id = $1 AND user_id = $4 AND status = 'unused' \
                   AND valid_from <= $3 AND valid_to >= $3 \
                 RETURNING id",
            )
            .bind(coupon_id)
            .bind(&order_no)
            .bind(now)
            .bind(req.user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            if consumed.is_none() {
                let err = self
                    .diagnose_coupon_consume_failure(
                        &mut tx,
                        coupon_id,
                        req.user_id,
                        &order_no,
                        now,
                    )
                    .await?;
                tx.rollback().await.ok();
                return Err(err);
            }
        }

        // 4) 成长值：实付每 1 元 +1，自动升级并写流水。
        let growth_units = growth_for_pay_amount(req.pay_amount);
        let growth = self
            .change_growth(
                &mut tx,
                req.user_id,
                growth_units,
                GROWTH_SOURCE_ORDER,
                Some(&order_no),
                &format!("growth:{order_no}"),
                Some("订单支付成长值"),
                now,
            )
            .await?;

        // 5) 返积分：调用 02 同事务入账，幂等键 point:{order_no}；比例取当前生效规则。
        let ratio_tenths: i32 = sqlx::query_scalar(
            "SELECT ratio_tenths FROM point_rule WHERE id = 1 OR status = 'enabled' \
             ORDER BY id ASC LIMIT 1",
        )
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?
        .unwrap_or(10);
        let points_awarded = points_for_pay_amount(req.pay_amount, ratio_tenths);
        if points_awarded > 0 {
            let point_req = InternalPointChangeRequest {
                change_amount: points_awarded as i64,
                biz_type: POINT_BIZ_ORDER_AWARD.to_string(),
                biz_id: order_no.clone(),
                idempotency_key: Some(format!("point:{order_no}")),
                remark: Some("订单支付返积分".to_string()),
            };
            if let Err(err) = self
                .users
                .internal_point_change_on(&mut tx, req.user_id, point_req)
                .await
            {
                tx.rollback().await.ok();
                return Err(err);
            }
        }

        // 6) 回写订单营销结果
        sqlx::query(
            "UPDATE marketing_order SET points_awarded = $2, growth_awarded = $3, \
             coupon_instance_id = $4, updated_at = $5 WHERE id = $1",
        )
        .bind(order_row.id)
        .bind(points_awarded)
        .bind(growth.actual_delta)
        .bind(coupon_instance_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        Ok(InternalPaidResponse {
            points_awarded,
            idempotent: false,
        })
    }

    async fn diagnose_coupon_consume_failure(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        coupon_id: i64,
        user_id: i64,
        order_no: &str,
        now: DateTime<Utc>,
    ) -> Result<AppError, AppError> {
        let row: Option<CouponInstanceRow> = sqlx::query_as(
            "SELECT id, template_id, user_id, status, valid_from, valid_to, used_order_no, \
             used_at, created_at, updated_at FROM coupon_instance WHERE id = $1 FOR UPDATE",
        )
        .bind(coupon_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(Self::db_error)?;
        let Some(instance) = row else {
            return Ok(AppError::not_found("COUPON_NOT_FOUND", "优惠券不存在"));
        };
        if instance.user_id != user_id {
            return Ok(coupon_unavailable_error());
        }
        Ok(match instance.status.as_str() {
            COUPON_STATUS_UNUSED => {
                if instance.valid_to < now {
                    coupon_expired_error()
                } else if instance.valid_from > now {
                    AppError::conflict("COUPON_NOT_STARTED", "优惠券尚未到生效时间")
                } else if instance.used_order_no.as_deref() == Some(order_no) {
                    coupon_used_error()
                } else {
                    coupon_unavailable_error()
                }
            }
            COUPON_STATUS_USED => coupon_used_error(),
            COUPON_STATUS_EXPIRED => coupon_expired_error(),
            COUPON_STATUS_VOIDED => AppError::conflict("COUPON_VOIDED", "优惠券已作废"),
            _ => coupon_unavailable_error(),
        })
    }

    // ---------------- refund ----------------

    pub async fn internal_refund(
        &self,
        req: InternalRefundRequest,
    ) -> Result<InternalRefundResponse, AppError> {
        let idempotency_key = validate_idempotency_key("idempotency_key", &req.idempotency_key)?;
        let order_no = validate_order_no(&req.order_no)?;
        let refund_no = validate_doc_no("refund_no", &req.refund_no)?;
        if req.user_id <= 0 {
            return Err(AppError::validation("user_id", "用户 ID 无效"));
        }
        if req.amount < 1 {
            return Err(AppError::validation("amount", "退款金额必须大于 0"));
        }
        if req.pay_amount < 1 {
            return Err(AppError::validation("pay_amount", "订单实付金额必须大于 0"));
        }
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;

        // 同一退款单号串行化，保证幂等重放不重复扣回。
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
            .bind(format!("marketing:refund:{refund_no}"))
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;

        if let Some(existing) = self
            .find_refund(&mut tx, &refund_no, &idempotency_key)
            .await?
        {
            if existing.order_no != order_no || existing.user_id != req.user_id {
                tx.rollback().await.ok();
                return Err(AppError::conflict(
                    "IDEMPOTENCY_CONFLICT",
                    "退款单号或幂等键已被其他退款占用",
                ));
            }
            tx.rollback().await.ok();
            return Ok(InternalRefundResponse {
                refund_no: existing.refund_no,
                idempotent: true,
                growth_reversed: existing.growth_reversed,
                points_reversed: existing.points_reversed,
                coupon_returned: existing.coupon_returned,
            });
        }

        let order: Option<MarketingOrderRow> = sqlx::query_as(
            "SELECT id, order_no, idempotency_key, user_id, pay_amount, points_awarded, \
             growth_awarded, points_reversed, growth_reversed, refunded_amount, \
             coupon_instance_id, created_at, updated_at \
             FROM marketing_order WHERE order_no = $1 FOR UPDATE",
        )
        .bind(&order_no)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some(order) = order else {
            tx.rollback().await.ok();
            return Err(AppError::not_found(
                "MARKETING_ORDER_NOT_FOUND",
                "订单营销记录不存在，无法发起退款扣回",
            ));
        };
        if order.user_id != req.user_id {
            tx.rollback().await.ok();
            return Err(AppError::conflict(
                "REFUND_ORDER_MISMATCH",
                "退款用户与订单归属不一致",
            ));
        }
        let new_refunded = order.refunded_amount as i64 + req.amount as i64;
        if new_refunded > order.pay_amount as i64 {
            tx.rollback().await.ok();
            return Err(AppError::conflict(
                "REFUND_EXCEEDS_PAID",
                "累计退款金额超过订单实付金额",
            ));
        }

        // 1) 成长值扣回：按累计退款元向下取整，不超过原奖励成长值。
        let growth_target = refund_growth_target(new_refunded, order.growth_awarded);
        let growth_delta = (growth_target - order.growth_reversed).clamp(0, order.growth_awarded);
        if growth_delta > 0 {
            self.change_growth(
                &mut tx,
                order.user_id,
                -growth_delta,
                GROWTH_SOURCE_REFUND,
                Some(&order_no),
                &format!("growth_refund:{refund_no}"),
                Some("退款扣回成长值"),
                now,
            )
            .await?;
        }

        // 2) 积分扣回：按退款占实付比例，扣至 0 为止；全额退款最后差额补足到原返还积分。
        let points_target =
            refund_points_target(new_refunded, order.pay_amount, order.points_awarded);
        let points_delta = (points_target - order.points_reversed).max(0);
        let mut points_reversed_now = 0i32;
        if points_delta > 0 {
            let outcome = self
                .users
                .internal_point_debit_up_to_on(
                    &mut tx,
                    order.user_id,
                    points_delta as i64,
                    &refund_no,
                    &format!("point_refund:{refund_no}"),
                    Some("退款扣回积分"),
                )
                .await?;
            points_reversed_now = outcome.debited_cents as i32;
        }

        // 3) 退券：仅原券未过期时退回未使用（有效期不变）；已过期不退并落库为已过期。
        let mut coupon_returned = false;
        if let Some(coupon_id) = req.coupon_instance_id.or(order.coupon_instance_id) {
            let expired: Option<i64> = sqlx::query_scalar(
                "UPDATE coupon_instance SET status = 'expired', updated_at = $4 \
                 WHERE id = $1 AND user_id = $2 AND status = 'used' AND used_order_no = $3 \
                   AND valid_to < $4 RETURNING id",
            )
            .bind(coupon_id)
            .bind(order.user_id)
            .bind(&order_no)
            .bind(now)
            .fetch_optional(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            if expired.is_none() {
                let returned: Option<i64> = sqlx::query_scalar(
                    "UPDATE coupon_instance SET status = 'unused', used_order_no = NULL, \
                     used_at = NULL, updated_at = $4 \
                     WHERE id = $1 AND user_id = $2 AND status = 'used' AND used_order_no = $3 \
                       AND valid_to >= $4 RETURNING id",
                )
                .bind(coupon_id)
                .bind(order.user_id)
                .bind(&order_no)
                .bind(now)
                .fetch_optional(&mut *tx)
                .await
                .map_err(Self::db_error)?;
                coupon_returned = returned.is_some();
            }
        }

        // 4) 落退款记录并累计订单扣回值
        sqlx::query(
            "INSERT INTO marketing_refund \
             (refund_no, idempotency_key, order_no, user_id, amount, growth_reversed, \
              points_reversed, coupon_returned, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(&refund_no)
        .bind(&idempotency_key)
        .bind(&order_no)
        .bind(order.user_id)
        .bind(req.amount)
        .bind(growth_delta)
        .bind(points_reversed_now)
        .bind(coupon_returned)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        sqlx::query(
            "UPDATE marketing_order SET refunded_amount = $2, \
             growth_reversed = growth_reversed + $3, points_reversed = points_reversed + $4, \
             updated_at = $5 WHERE id = $1",
        )
        .bind(order.id)
        .bind(new_refunded as i32)
        .bind(growth_delta)
        .bind(points_reversed_now)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;

        Ok(InternalRefundResponse {
            refund_no,
            idempotent: false,
            growth_reversed: growth_delta,
            points_reversed: points_reversed_now,
            coupon_returned,
        })
    }

    async fn find_refund(
        &self,
        conn: &mut PgConnection,
        refund_no: &str,
        idempotency_key: &str,
    ) -> Result<Option<MarketingRefundRow>, AppError> {
        sqlx::query_as::<_, MarketingRefundRow>(
            "SELECT id, refund_no, idempotency_key, order_no, user_id, amount, growth_reversed, \
             points_reversed, coupon_returned, created_at \
             FROM marketing_refund WHERE refund_no = $1 OR idempotency_key = $2 LIMIT 1",
        )
        .bind(refund_no)
        .bind(idempotency_key)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)
    }
}

fn validate_order_no(raw: &str) -> Result<String, AppError> {
    let value = raw.trim();
    if value.is_empty() || value.chars().count() > 32 {
        return Err(AppError::validation(
            "order_no",
            "订单号必填且不超过 32 个字符",
        ));
    }
    Ok(value.to_string())
}

fn validate_doc_no(field: &str, raw: &str) -> Result<String, AppError> {
    let value = raw.trim();
    if value.is_empty() || value.chars().count() > 32 {
        return Err(AppError::validation(field, "单号必填且不超过 32 个字符"));
    }
    Ok(value.to_string())
}

pub(crate) fn coupon_used_error() -> AppError {
    AppError::conflict("COUPON_USED", "优惠券已使用")
}

pub(crate) fn coupon_expired_error() -> AppError {
    AppError::conflict("COUPON_EXPIRED", "优惠券已过期")
}

pub(crate) fn coupon_unavailable_error() -> AppError {
    AppError::conflict("COUPON_UNAVAILABLE", "优惠券当前不可用")
}

pub(crate) fn reject_points_insufficient(err: AppError) -> AppError {
    if err.kind == ErrorKind::Conflict && err.code == "INSUFFICIENT_POINTS" {
        AppError::conflict("POINTS_INSUFFICIENT", "积分不足")
    } else {
        err
    }
}
