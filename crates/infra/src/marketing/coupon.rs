//! 10 优惠券：模板管理、定向发放、领券中心、我的券、发放记录。
//! 并发口径：发放量由 `coupon_template.issued_qty < total_qty` 条件更新保证不超发；
//! 每人限领由 `coupon_claim_counter` 主键 + 条件更新保证同人并发不超领；
//! 一单一券由 `uk_coupon_use` 部分唯一索引 + 条件更新保证。

use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::{FromRow, PgConnection};

use shop_domain::decoration::CouponCard;
use shop_domain::marketing::*;
use shop_domain::product::AppError;
use shop_domain::settings::RequestMeta;
use shop_domain::user::InternalPointChangeRequest;

use super::exchange::validate_config_status;
use super::model::*;
use super::{truncate_chars, MarketingService};

const TEMPLATE_STATS_SELECT: &str = "SELECT t.id, t.name, t.\"type\" AS kind, t.amount, \
    t.threshold, t.valid_type, t.valid_from, t.valid_to, t.valid_days, t.total_qty, \
    t.issued_qty, t.per_user_limit, t.status, t.created_by, t.updated_by, t.created_at, \
    t.updated_at, COALESCE(s.used_count, 0) AS used_count, \
    COALESCE(s.unused_count, 0) AS unused_count, COALESCE(s.expired_count, 0) AS expired_count \
    FROM coupon_template t \
    LEFT JOIN LATERAL ( \
        SELECT COUNT(*) FILTER (WHERE i.status = 'used') AS used_count, \
               COUNT(*) FILTER (WHERE i.status = 'unused' AND i.valid_to >= $NOW) AS unused_count, \
               COUNT(*) FILTER (WHERE i.status = 'expired' \
                   OR (i.status = 'unused' AND i.valid_to < $NOW)) AS expired_count \
        FROM coupon_instance i WHERE i.template_id = t.id \
    ) s ON TRUE";

const INSTANCE_SELECT: &str = "SELECT i.id, i.template_id, t.name AS template_name, i.user_id, \
    u.user_no, u.nickname, t.\"type\" AS kind, t.amount, t.threshold, i.status, i.valid_from, \
    i.valid_to, i.used_order_no, i.used_at, g.channel, g.operator, i.created_at \
    FROM coupon_instance i \
    JOIN coupon_template t ON t.id = i.template_id \
    LEFT JOIN \"user\" u ON u.id = i.user_id \
    LEFT JOIN coupon_grant g ON g.instance_id = i.id";

#[derive(Debug, FromRow)]
struct CouponCenterRow {
    id: i64,
    name: String,
    kind: String,
    amount: i32,
    threshold: i32,
    valid_type: String,
    valid_from: Option<DateTime<Utc>>,
    valid_to: Option<DateTime<Utc>>,
    valid_days: Option<i32>,
    total_qty: i32,
    issued_qty: i32,
    per_user_limit: i32,
    claimed_qty: i32,
}

fn clean_filter(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("all"))
        .map(str::to_string)
}

async fn coupon_template_item(
    conn: &mut PgConnection,
    id: i64,
    now: DateTime<Utc>,
) -> Result<Option<CouponTemplateItem>, AppError> {
    let sql = TEMPLATE_STATS_SELECT.replace("$NOW", "$2");
    let row: Option<CouponTemplateStatsRow> = sqlx::query_as(&format!("{sql} WHERE t.id = $1"))
        .bind(id)
        .bind(now)
        .fetch_optional(&mut *conn)
        .await
        .map_err(MarketingService::db_error)?;
    Ok(row.map(|row| row.into_item(now)))
}

impl MarketingService {
    async fn fetch_template(
        &self,
        conn: &mut PgConnection,
        id: i64,
    ) -> Result<Option<CouponTemplateRow>, AppError> {
        sqlx::query_as::<_, CouponTemplateRow>(&format!(
            "SELECT {} FROM coupon_template WHERE id = $1",
            TEMPLATE_COLUMNS
        ))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)
    }

    async fn load_template_item(&self, id: i64) -> Result<Option<CouponTemplateItem>, AppError> {
        let now = self.now();
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        coupon_template_item(&mut conn, id, now).await
    }

    // ---------------- 后台：券模板 ----------------

    pub async fn admin_list_coupons(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        query: CouponTemplateQuery,
    ) -> Result<CouponTemplateListResponse, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_READ,
            "coupon.list",
            "coupon_template",
            meta,
        )
        .await?;
        let (page, page_size) = normalize_page(query.page, query.page_size, 20, 100);
        let offset = page_offset(page, page_size);
        let now = self.now();
        let keyword =
            clean_text(query.keyword.as_deref()).map(|value| format!("%{}%", escape_like(&value)));
        let kind = clean_text(query.kind.as_deref());
        if let Some(kind) = &kind {
            if kind != COUPON_TYPE_FULL_REDUCTION && kind != COUPON_TYPE_NO_THRESHOLD {
                return Err(AppError::validation(
                    "type",
                    "券类型仅支持 full_reduction / no_threshold",
                ));
            }
        }
        let status = clean_text(query.status.as_deref());
        let state = clean_filter(query.state.as_deref());
        if let Some(state) = &state {
            if !matches!(
                state.as_str(),
                COUPON_STATE_ACTIVE
                    | COUPON_STATE_UPCOMING
                    | COUPON_STATE_ENDED
                    | COUPON_STATE_DISABLED
            ) {
                return Err(AppError::validation("state", "券状态筛选项无效"));
            }
        }
        let where_clause = "WHERE ($1::text IS NULL OR t.name ILIKE $1 ESCAPE '\\') \
             AND ($2::text IS NULL OR t.\"type\" = $2) \
             AND ($3::text IS NULL OR t.status = $3) \
             AND ($4::text IS NULL OR (CASE \
                 WHEN t.status = 'disabled' THEN 'disabled' \
                 WHEN t.valid_type = 'fixed' AND t.valid_to < $5 THEN 'ended' \
                 WHEN t.valid_type = 'fixed' AND t.valid_from > $5 THEN 'upcoming' \
                 ELSE 'active' END) = $4)";
        let total: i64 = sqlx::query_scalar(&format!(
            "SELECT COUNT(*) FROM coupon_template t {where_clause}"
        ))
        .bind(&keyword)
        .bind(&kind)
        .bind(&status)
        .bind(&state)
        .bind(now)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let sql = TEMPLATE_STATS_SELECT.replace("$NOW", "$5");
        let rows: Vec<CouponTemplateStatsRow> = sqlx::query_as(&format!(
            "{sql} {where_clause} ORDER BY t.id DESC LIMIT $6 OFFSET $7"
        ))
        .bind(&keyword)
        .bind(&kind)
        .bind(&status)
        .bind(&state)
        .bind(now)
        .bind(page_size as i64)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(CouponTemplateListResponse {
            items: rows.into_iter().map(|row| row.into_item(now)).collect(),
            total,
            page,
            page_size,
            has_more: offset + (page_size as i64) < total,
        })
    }

    pub async fn admin_get_coupon(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        id: i64,
    ) -> Result<CouponTemplateItem, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_READ,
            "coupon.read",
            "coupon_template",
            meta,
        )
        .await?;
        self.load_template_item(id)
            .await?
            .ok_or_else(|| AppError::not_found("COUPON_TEMPLATE_NOT_FOUND", "优惠券模板不存在"))
    }

    pub async fn admin_create_coupon(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        req: CreateCouponTemplateRequest,
    ) -> Result<CouponTemplateItem, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_COUPON,
            "coupon.create",
            "coupon_template",
            meta,
        )
        .await?;
        if let Some(kind) = req.kind.as_deref() {
            if kind.trim() != COUPON_TYPE_FULL_REDUCTION && kind.trim() != COUPON_TYPE_NO_THRESHOLD
            {
                return Err(AppError::validation(
                    "type",
                    "券类型仅支持 full_reduction / no_threshold",
                ));
            }
        }
        let threshold = req.threshold.unwrap_or(0);
        let valid_type = match req.valid_type.as_deref().map(str::trim) {
            Some(value) if !value.is_empty() => value.to_string(),
            _ => {
                if req.valid_days.is_some() && req.valid_from.is_none() && req.valid_to.is_none() {
                    COUPON_VALID_RELATIVE.to_string()
                } else {
                    COUPON_VALID_FIXED.to_string()
                }
            }
        };
        let mut input = CouponTemplateInput {
            name: req.name,
            kind: req
                .kind
                .unwrap_or_else(|| COUPON_TYPE_FULL_REDUCTION.to_string()),
            amount: req.amount,
            threshold,
            valid_type,
            valid_from: req.valid_from,
            valid_to: req.valid_to,
            valid_days: req.valid_days,
            total_qty: req.total_qty,
            per_user_limit: req.per_user_limit.unwrap_or(1),
            status: match req.status.as_deref() {
                Some(raw) => validate_config_status(raw)?,
                None => STATUS_ENABLED.to_string(),
            },
        };
        input.normalize();
        input.validate()?;
        let now = self.now();
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO coupon_template \
             (name, \"type\", amount, threshold, valid_type, valid_from, valid_to, valid_days, \
              total_qty, issued_qty, per_user_limit, status, created_by, updated_by, \
              created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 0, $10, $11, $12, $12, $13, $13) \
             RETURNING id",
        )
        .bind(&input.name)
        .bind(&input.kind)
        .bind(input.amount)
        .bind(input.threshold)
        .bind(&input.valid_type)
        .bind(input.valid_from)
        .bind(input.valid_to)
        .bind(input.valid_days)
        .bind(input.total_qty)
        .bind(input.per_user_limit)
        .bind(&input.status)
        .bind(actor.operator_id)
        .bind(now)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let item = self
            .load_template_item(id)
            .await?
            .ok_or_else(|| AppError::internal("券模板创建后读取失败"))?;
        self.record_admin_action(
            actor,
            "coupon.create",
            "coupon_template",
            id,
            Some(item.name.clone()),
            None,
            Some(coupon_template_log(&item)),
        )
        .await;
        Ok(item)
    }

    pub async fn admin_update_coupon(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        id: i64,
        req: UpdateCouponTemplateRequest,
    ) -> Result<CouponTemplateItem, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_COUPON,
            "coupon.update",
            "coupon_template",
            meta,
        )
        .await?;
        let existing_item = self
            .load_template_item(id)
            .await?
            .ok_or_else(|| AppError::not_found("COUPON_TEMPLATE_NOT_FOUND", "优惠券模板不存在"))?;
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let existing = self
            .fetch_template(&mut conn, id)
            .await?
            .ok_or_else(|| AppError::not_found("COUPON_TEMPLATE_NOT_FOUND", "优惠券模板不存在"))?;
        drop(conn);
        if let Some(kind) = req.kind.as_deref() {
            if kind.trim() != COUPON_TYPE_FULL_REDUCTION && kind.trim() != COUPON_TYPE_NO_THRESHOLD
            {
                return Err(AppError::validation(
                    "type",
                    "券类型仅支持 full_reduction / no_threshold",
                ));
            }
        }
        let valid_type = match req.valid_type.as_deref().map(str::trim) {
            Some(value) if !value.is_empty() => value.to_string(),
            _ => existing.valid_type.clone(),
        };
        let (valid_from, valid_to, valid_days) = if valid_type == COUPON_VALID_FIXED {
            let from = req.valid_from.or_else(|| {
                if existing.valid_type == COUPON_VALID_FIXED {
                    existing.valid_from
                } else {
                    None
                }
            });
            let to = req.valid_to.or_else(|| {
                if existing.valid_type == COUPON_VALID_FIXED {
                    existing.valid_to
                } else {
                    None
                }
            });
            (from, to, None)
        } else if valid_type == COUPON_VALID_RELATIVE {
            let days = req.valid_days.or_else(|| {
                if existing.valid_type == COUPON_VALID_RELATIVE {
                    existing.valid_days
                } else {
                    None
                }
            });
            (None, None, days)
        } else {
            return Err(AppError::validation(
                "valid_type",
                "有效期类型仅支持 fixed / relative",
            ));
        };
        let total_qty = req.total_qty.unwrap_or(existing.total_qty);
        if total_qty < existing.issued_qty {
            return Err(
                AppError::conflict("TOTAL_QTY_BELOW_ISSUED", "发放总量不能小于已发放数量")
                    .with_field("total_qty"),
            );
        }
        let mut input = CouponTemplateInput {
            name: req.name.unwrap_or(existing.name),
            kind: existing.kind,
            amount: req.amount.unwrap_or(existing.amount),
            threshold: req.threshold.unwrap_or(existing.threshold),
            valid_type,
            valid_from,
            valid_to,
            valid_days,
            total_qty,
            per_user_limit: req.per_user_limit.unwrap_or(existing.per_user_limit),
            status: match req.status.as_deref() {
                Some(raw) => validate_config_status(raw)?,
                None => existing.status.clone(),
            },
        };
        input.normalize();
        input.validate()?;
        let now = self.now();
        sqlx::query(
            "UPDATE coupon_template SET name = $2, \"type\" = $3, amount = $4, threshold = $5, \
             valid_type = $6, valid_from = $7, valid_to = $8, valid_days = $9, total_qty = $10, \
             per_user_limit = $11, status = $12, updated_by = $13, updated_at = $14 WHERE id = $1",
        )
        .bind(id)
        .bind(&input.name)
        .bind(&input.kind)
        .bind(input.amount)
        .bind(input.threshold)
        .bind(&input.valid_type)
        .bind(input.valid_from)
        .bind(input.valid_to)
        .bind(input.valid_days)
        .bind(input.total_qty)
        .bind(input.per_user_limit)
        .bind(&input.status)
        .bind(actor.operator_id)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let item = self
            .load_template_item(id)
            .await?
            .ok_or_else(|| AppError::not_found("COUPON_TEMPLATE_NOT_FOUND", "优惠券模板不存在"))?;
        self.record_admin_action(
            actor,
            "coupon.update",
            "coupon_template",
            id,
            Some(item.name.clone()),
            Some(coupon_template_log(&existing_item)),
            Some(coupon_template_log(&item)),
        )
        .await;
        Ok(item)
    }

    pub async fn admin_set_coupon_status(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        id: i64,
        enable: bool,
    ) -> Result<CouponTemplateItem, AppError> {
        let action = if enable {
            "coupon.enable"
        } else {
            "coupon.disable"
        };
        self.require_permission(
            actor,
            PERM_MARKETING_COUPON,
            action,
            "coupon_template",
            meta,
        )
        .await?;
        let existing = self
            .load_template_item(id)
            .await?
            .ok_or_else(|| AppError::not_found("COUPON_TEMPLATE_NOT_FOUND", "优惠券模板不存在"))?;
        let target = if enable {
            STATUS_ENABLED
        } else {
            STATUS_DISABLED
        };
        if existing.status == target {
            return Ok(existing);
        }
        let now = self.now();
        sqlx::query(
            "UPDATE coupon_template SET status = $2, updated_by = $3, updated_at = $4 WHERE id = $1",
        )
        .bind(id)
        .bind(target)
        .bind(actor.operator_id)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let item = self
            .load_template_item(id)
            .await?
            .ok_or_else(|| AppError::not_found("COUPON_TEMPLATE_NOT_FOUND", "优惠券模板不存在"))?;
        self.record_admin_action(
            actor,
            action,
            "coupon_template",
            id,
            Some(item.name.clone()),
            Some(json!({"status": existing.status})),
            Some(json!({"status": item.status})),
        )
        .await;
        Ok(item)
    }

    // ---------------- 后台：定向发放与发放记录 ----------------

    pub async fn admin_grant_coupon(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        id: i64,
        req: GrantCouponRequest,
    ) -> Result<GrantCouponResponse, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_COUPON,
            "coupon.grant",
            "coupon_template",
            meta,
        )
        .await?;
        let target = validate_coupon_grant_target(&req.target)?;
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;

        let template: Option<CouponTemplateRow> = sqlx::query_as(&format!(
            "SELECT {} FROM coupon_template WHERE id = $1 FOR UPDATE",
            TEMPLATE_COLUMNS
        ))
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some(template) = template else {
            tx.rollback().await.ok();
            return Err(AppError::not_found(
                "COUPON_TEMPLATE_NOT_FOUND",
                "优惠券模板不存在",
            ));
        };
        if template.status != STATUS_ENABLED {
            tx.rollback().await.ok();
            return Err(AppError::conflict(
                "COUPON_OFF_SHELF",
                "优惠券模板已停用，不能发放",
            ));
        }
        if template.valid_type == COUPON_VALID_FIXED
            && template.valid_to.map(|to| to < now).unwrap_or(false)
        {
            tx.rollback().await.ok();
            return Err(AppError::conflict(
                "COUPON_EXPIRED",
                "优惠券模板已过期，不能发放",
            ));
        }

        // 1) 确定发放对象并占用每人限领计数（条件更新 claimed_qty < per_user_limit）。
        let mut skipped: usize = 0;
        let mut recipients: Vec<i64> = Vec::new();
        match target.as_str() {
            "users" => {
                let raw_ids = req.user_ids.clone().unwrap_or_default();
                if raw_ids.is_empty() {
                    tx.rollback().await.ok();
                    return Err(AppError::validation("user_ids", "请选择发放用户"));
                }
                let mut ids: Vec<i64> = Vec::new();
                for uid in raw_ids {
                    if uid > 0 && !ids.contains(&uid) {
                        ids.push(uid);
                    }
                }
                if ids.is_empty() {
                    tx.rollback().await.ok();
                    return Err(AppError::validation("user_ids", "请选择发放用户"));
                }
                if ids.len() > 10_000 {
                    tx.rollback().await.ok();
                    return Err(AppError::validation(
                        "user_ids",
                        "单次发放用户不能超过 10000 人",
                    ));
                }
                let existing_ids: Vec<i64> =
                    sqlx::query_scalar("SELECT id FROM \"user\" WHERE id = ANY($1)")
                        .bind(&ids)
                        .fetch_all(&mut *tx)
                        .await
                        .map_err(Self::db_error)?;
                let missing: Vec<i64> = ids
                    .iter()
                    .copied()
                    .filter(|uid| !existing_ids.contains(uid))
                    .collect();
                if !missing.is_empty() {
                    tx.rollback().await.ok();
                    return Err(
                        AppError::validation("user_ids", "发放用户中包含不存在的用户")
                            .with_details(json!({"missing_user_ids": missing})),
                    );
                }
                for uid in ids {
                    let claimed =
                        increment_claim_counter(&mut tx, id, uid, template.per_user_limit, now)
                            .await?;
                    if claimed.is_none() {
                        tx.rollback().await.ok();
                        return Err(AppError::conflict(
                            "COUPON_LIMIT_EXCEEDED",
                            "存在用户已达该券每人限领数量",
                        )
                        .with_details(json!({"user_id": uid})));
                    }
                    recipients.push(uid);
                }
            }
            _ => {
                let total_enabled: i64 =
                    sqlx::query_scalar("SELECT COUNT(*) FROM \"user\" WHERE status = 1")
                        .fetch_one(&mut *tx)
                        .await
                        .map_err(Self::db_error)?;
                let eligible: Vec<i64> = sqlx::query_scalar(
                    "SELECT u.id FROM \"user\" u \
                     LEFT JOIN coupon_claim_counter c ON c.template_id = $1 AND c.user_id = u.id \
                     WHERE u.status = 1 AND COALESCE(c.claimed_qty, 0) < $2 ORDER BY u.id ASC",
                )
                .bind(id)
                .bind(template.per_user_limit)
                .fetch_all(&mut *tx)
                .await
                .map_err(Self::db_error)?;
                let mut skipped_race = 0usize;
                for uid in eligible {
                    match increment_claim_counter(&mut tx, id, uid, template.per_user_limit, now)
                        .await?
                    {
                        Some(_) => recipients.push(uid),
                        None => skipped_race += 1,
                    }
                }
                skipped = ((total_enabled as usize)
                    .saturating_sub(recipients.len() + skipped_race))
                    + skipped_race;
                if recipients.is_empty() {
                    tx.rollback().await.ok();
                    return Err(AppError::conflict(
                        "COUPON_SOLD_OUT",
                        "没有可发放的用户（已达每人限领）",
                    ));
                }
            }
        }

        // 2) 条件更新发放量：issued_qty + n <= total_qty 才成功，防超发。
        let granted = recipients.len();
        let updated: Option<(i32, i32)> = sqlx::query_as(
            "UPDATE coupon_template SET issued_qty = issued_qty + $2, updated_at = $3 \
             WHERE id = $1 AND status = 'enabled' AND issued_qty + $2 <= total_qty \
             RETURNING issued_qty, total_qty",
        )
        .bind(id)
        .bind(granted as i32)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some((issued_qty, total_qty)) = updated else {
            tx.rollback().await.ok();
            return Err(AppError::conflict(
                "COUPON_SOLD_OUT",
                "优惠券发放量不足，无法完成发放",
            ));
        };

        // 3) 生成券实例与发放记录
        let input = template.to_input();
        let (valid_from, valid_to) = input.resolve_instance_validity(now);
        let operator = truncate_chars(&actor.operator_name, 64);
        let mut instance_ids = Vec::with_capacity(granted);
        for uid in &recipients {
            let instance_id: i64 = sqlx::query_scalar(
                "INSERT INTO coupon_instance \
                 (template_id, user_id, status, valid_from, valid_to, created_at, updated_at) \
                 VALUES ($1, $2, 'unused', $3, $4, $5, $5) RETURNING id",
            )
            .bind(id)
            .bind(uid)
            .bind(valid_from)
            .bind(valid_to)
            .bind(now)
            .fetch_one(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            sqlx::query(
                "INSERT INTO coupon_grant \
                 (template_id, user_id, instance_id, channel, operator, operator_id, created_at) \
                 VALUES ($1, $2, $3, 'grant', $4, $5, $6)",
            )
            .bind(id)
            .bind(uid)
            .bind(instance_id)
            .bind(&operator)
            .bind(actor.operator_id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            instance_ids.push(instance_id);
        }
        tx.commit().await.map_err(Self::db_error)?;

        self.record_admin_action(
            actor,
            "coupon.grant",
            "coupon_template",
            id,
            Some(template.name.clone()),
            Some(json!({"issued_qty": template.issued_qty, "total_qty": template.total_qty})),
            Some(json!({
                "target": target,
                "granted": granted,
                "skipped": skipped,
                "issued_qty": issued_qty,
                "total_qty": total_qty,
                "remarked": clean_text(req.remark.as_deref()),
            })),
        )
        .await;
        Ok(GrantCouponResponse {
            template_id: id,
            granted,
            skipped,
            instance_ids,
        })
    }

    pub async fn admin_list_coupon_grants(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        query: AdminCouponGrantQuery,
    ) -> Result<AdminCouponGrantListResponse, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_READ,
            "coupon_grant.list",
            "coupon_grant",
            meta,
        )
        .await?;
        let (page, page_size) = normalize_page(query.page, query.page_size, 20, 100);
        let offset = page_offset(page, page_size);
        let channel = clean_text(query.channel.as_deref());
        if let Some(channel) = &channel {
            if !matches!(
                channel.as_str(),
                COUPON_CHANNEL_CLAIM | COUPON_CHANNEL_GRANT | COUPON_CHANNEL_EXCHANGE
            ) {
                return Err(AppError::validation(
                    "channel",
                    "渠道仅支持 claim / grant / exchange",
                ));
            }
        }
        let from = parse_time_bound(query.from.as_deref(), false)?;
        let to = parse_time_bound(query.to.as_deref(), true)?;
        let now = self.now();
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM coupon_grant g \
             WHERE ($1::bigint IS NULL OR g.template_id = $1) \
               AND ($2::bigint IS NULL OR g.user_id = $2) \
               AND ($3::text IS NULL OR g.channel = $3) \
               AND ($4::timestamptz IS NULL OR g.created_at >= $4) \
               AND ($5::timestamptz IS NULL OR g.created_at < $5)",
        )
        .bind(query.template_id)
        .bind(query.user_id)
        .bind(&channel)
        .bind(from)
        .bind(to)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let rows: Vec<CouponGrantJoinedRow> = sqlx::query_as(
            "SELECT g.id, g.template_id, t.name AS template_name, g.user_id, \
             COALESCE(u.user_no, '') AS user_no, COALESCE(u.nickname, '') AS nickname, \
             g.instance_id, g.channel, g.operator, i.status, i.valid_from, i.valid_to, \
             i.used_order_no, i.used_at, g.created_at \
             FROM coupon_grant g \
             JOIN coupon_template t ON t.id = g.template_id \
             JOIN coupon_instance i ON i.id = g.instance_id \
             LEFT JOIN \"user\" u ON u.id = g.user_id \
             WHERE ($1::bigint IS NULL OR g.template_id = $1) \
               AND ($2::bigint IS NULL OR g.user_id = $2) \
               AND ($3::text IS NULL OR g.channel = $3) \
               AND ($4::timestamptz IS NULL OR g.created_at >= $4) \
               AND ($5::timestamptz IS NULL OR g.created_at < $5) \
             ORDER BY g.created_at DESC, g.id DESC LIMIT $6 OFFSET $7",
        )
        .bind(query.template_id)
        .bind(query.user_id)
        .bind(&channel)
        .bind(from)
        .bind(to)
        .bind(page_size as i64)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(AdminCouponGrantListResponse {
            items: rows.into_iter().map(|row| row.into_item(now)).collect(),
            total,
            page,
            page_size,
            has_more: offset + (page_size as i64) < total,
        })
    }

    // ---------------- 小程序：领券中心 / 领取 / 我的券 ----------------

    pub async fn mp_coupon_center(&self, user_id: i64) -> Result<CouponCenterResponse, AppError> {
        let now = self.now();
        let rows: Vec<CouponCenterRow> = sqlx::query_as(
            "SELECT t.id, t.name, t.\"type\" AS kind, t.amount, t.threshold, t.valid_type, \
             t.valid_from, t.valid_to, t.valid_days, t.total_qty, t.issued_qty, t.per_user_limit, \
             COALESCE(c.claimed_qty, 0) AS claimed_qty \
             FROM coupon_template t \
             LEFT JOIN coupon_claim_counter c ON c.template_id = t.id AND c.user_id = $2 \
             WHERE t.status = 'enabled' \
               AND (t.valid_type = 'relative' OR t.valid_to >= $1) \
             ORDER BY t.id ASC",
        )
        .bind(now)
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let items = rows
            .into_iter()
            .map(|row| {
                let sold_out = row.issued_qty >= row.total_qty;
                let limit_reached = row.claimed_qty >= row.per_user_limit;
                CouponCenterItem {
                    remaining_qty: (row.total_qty - row.issued_qty).max(0),
                    sold_out,
                    claimed_count: row.claimed_qty,
                    per_user_limit: row.per_user_limit,
                    limit_reached,
                    claimable: !sold_out && !limit_reached,
                    template_id: row.id,
                    name: row.name,
                    kind: row.kind,
                    amount: row.amount,
                    threshold: row.threshold,
                    valid_type: row.valid_type,
                    valid_from: row.valid_from,
                    valid_to: row.valid_to,
                    valid_days: row.valid_days,
                    total_qty: row.total_qty,
                    issued_qty: row.issued_qty,
                }
            })
            .collect();
        Ok(CouponCenterResponse { items })
    }

    pub async fn mp_claim_coupon(
        &self,
        user_id: i64,
        template_id: i64,
    ) -> Result<CouponClaimResponse, AppError> {
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let template: Option<CouponTemplateRow> = sqlx::query_as(&format!(
            "SELECT {} FROM coupon_template WHERE id = $1",
            TEMPLATE_COLUMNS
        ))
        .bind(template_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some(template) = template else {
            tx.rollback().await.ok();
            return Err(AppError::not_found(
                "COUPON_TEMPLATE_NOT_FOUND",
                "优惠券不存在",
            ));
        };
        if template.status != STATUS_ENABLED {
            tx.rollback().await.ok();
            return Err(AppError::conflict("COUPON_OFF_SHELF", "优惠券已停用"));
        }
        if template.valid_type == COUPON_VALID_FIXED
            && template.valid_to.map(|to| to < now).unwrap_or(false)
        {
            tx.rollback().await.ok();
            return Err(AppError::conflict("COUPON_EXPIRED", "优惠券已过期"));
        }

        // 1) 每人限领：主键 (template_id, user_id) + 条件更新，保证同人并发不超领。
        let claimed =
            increment_claim_counter(&mut tx, template_id, user_id, template.per_user_limit, now)
                .await?;
        if claimed.is_none() {
            tx.rollback().await.ok();
            return Err(AppError::conflict(
                "COUPON_LIMIT_EXCEEDED",
                "已领取该券，达到每人限领数量",
            ));
        }

        // 2) 发放量条件更新：issued_qty < total_qty 才 +1，保证并发不超发，已领不受影响。
        let updated: Option<(i32, i32)> = sqlx::query_as(
            "UPDATE coupon_template SET issued_qty = issued_qty + 1, updated_at = $2 \
             WHERE id = $1 AND status = 'enabled' AND issued_qty < total_qty \
             RETURNING issued_qty, total_qty",
        )
        .bind(template_id)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some((issued_qty, total_qty)) = updated else {
            tx.rollback().await.ok();
            return Err(AppError::conflict("COUPON_SOLD_OUT", "优惠券已领完"));
        };

        // 3) 写券实例与领取记录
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
             VALUES ($1, $2, $3, 'claim', 'system', NULL, $4)",
        )
        .bind(template_id)
        .bind(user_id)
        .bind(instance_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let instance: Option<CouponInstanceJoinedRow> =
            sqlx::query_as(&format!("{INSTANCE_SELECT} WHERE i.id = $1"))
                .bind(instance_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        let instance = instance
            .ok_or_else(|| AppError::internal("券实例读取失败"))?
            .into_item(now);
        Ok(CouponClaimResponse {
            instance,
            remaining_qty: (total_qty - issued_qty).max(0),
        })
    }

    pub async fn mp_my_coupons(
        &self,
        user_id: i64,
        query: MyCouponQuery,
    ) -> Result<MyCouponListResponse, AppError> {
        let now = self.now();
        // 惰性过期：未使用且已过有效期的券落库为已过期（已使用券保持已使用）。
        sqlx::query(
            "UPDATE coupon_instance SET status = 'expired', updated_at = $2 \
             WHERE user_id = $1 AND status = 'unused' AND valid_to < $2",
        )
        .bind(user_id)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let filter = clean_filter(query.status.as_deref());
        if let Some(status) = &filter {
            if !matches!(
                status.as_str(),
                COUPON_STATUS_UNUSED
                    | COUPON_STATUS_USED
                    | COUPON_STATUS_EXPIRED
                    | COUPON_STATUS_VOIDED
            ) {
                return Err(AppError::validation(
                    "status",
                    "券状态仅支持 unused / used / expired / voided",
                ));
            }
        }
        let rows: Vec<CouponInstanceJoinedRow> = sqlx::query_as(&format!(
            "{INSTANCE_SELECT} WHERE i.user_id = $1 ORDER BY i.id DESC"
        ))
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let all: Vec<CouponInstanceItem> = rows.into_iter().map(|row| row.into_item(now)).collect();
        let mut counts = CouponCounts::default();
        for item in &all {
            counts.total += 1;
            match item.status.as_str() {
                COUPON_STATUS_UNUSED => counts.unused += 1,
                COUPON_STATUS_USED => counts.used += 1,
                COUPON_STATUS_EXPIRED => counts.expired += 1,
                COUPON_STATUS_VOIDED => counts.voided += 1,
                _ => {}
            }
        }
        let items = match filter {
            Some(status) => all
                .into_iter()
                .filter(|item| item.status == status)
                .collect(),
            None => all,
        };
        Ok(MyCouponListResponse { items, counts })
    }

    /// 06 装修优惠券区块使用：返回给定模板中「启用」状态券模板 ID。
    pub async fn active_coupon_template_ids(
        &self,
        template_ids: &[i64],
    ) -> Result<std::collections::HashSet<i64>, AppError> {
        if template_ids.is_empty() {
            return Ok(std::collections::HashSet::new());
        }
        let ids: Vec<i64> = sqlx::query_scalar(
            "SELECT id FROM coupon_template WHERE id = ANY($1) AND status = 'enabled'",
        )
        .bind(template_ids)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(ids.into_iter().collect())
    }

    /// 06 装修保存/发布校验、警告与券卡渲染：按模板 ID 批量返回展示卡（含停用/未开始/已结束）。
    pub async fn coupon_template_cards(
        &self,
        template_ids: &[i64],
    ) -> Result<Vec<CouponCard>, AppError> {
        if template_ids.is_empty() {
            return Ok(Vec::new());
        }
        let now = self.now();
        let rows: Vec<CouponCardRow> = sqlx::query_as(
            "SELECT id, name, \"type\" AS kind, amount, threshold, valid_type, valid_from, \
                    valid_to, valid_days, status \
             FROM coupon_template WHERE id = ANY($1)",
        )
        .bind(template_ids)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(rows
            .into_iter()
            .map(|row| {
                let state = coupon_template_state(
                    &row.status,
                    &row.valid_type,
                    row.valid_from,
                    row.valid_to,
                    now,
                );
                CouponCard {
                    template_id: row.id,
                    name: row.name,
                    kind: row.kind,
                    amount: row.amount,
                    threshold: row.threshold,
                    valid_type: row.valid_type,
                    valid_from: row.valid_from,
                    valid_to: row.valid_to,
                    valid_days: row.valid_days,
                    status: row.status,
                    state,
                }
            })
            .collect())
    }
}

#[derive(Debug, sqlx::FromRow)]
struct CouponCardRow {
    id: i64,
    name: String,
    kind: String,
    amount: i32,
    threshold: i32,
    valid_type: String,
    valid_from: Option<DateTime<Utc>>,
    valid_to: Option<DateTime<Utc>>,
    valid_days: Option<i32>,
    status: String,
}

async fn increment_claim_counter(
    conn: &mut PgConnection,
    template_id: i64,
    user_id: i64,
    per_user_limit: i32,
    now: DateTime<Utc>,
) -> Result<Option<i32>, AppError> {
    sqlx::query_scalar(
        "INSERT INTO coupon_claim_counter (template_id, user_id, claimed_qty, updated_at) \
         VALUES ($1, $2, 1, $4) \
         ON CONFLICT (template_id, user_id) DO UPDATE SET \
         claimed_qty = coupon_claim_counter.claimed_qty + 1, updated_at = EXCLUDED.updated_at \
         WHERE coupon_claim_counter.claimed_qty < $3 \
         RETURNING claimed_qty",
    )
    .bind(template_id)
    .bind(user_id)
    .bind(per_user_limit)
    .bind(now)
    .fetch_optional(&mut *conn)
    .await
    .map_err(MarketingService::db_error)
}

fn coupon_template_log(item: &CouponTemplateItem) -> serde_json::Value {
    json!({
        "id": item.id,
        "name": item.name,
        "type": item.kind,
        "amount": item.amount,
        "threshold": item.threshold,
        "valid_type": item.valid_type,
        "valid_from": item.valid_from,
        "valid_to": item.valid_to,
        "valid_days": item.valid_days,
        "total_qty": item.total_qty,
        "per_user_limit": item.per_user_limit,
        "status": item.status,
    })
}

#[allow(dead_code)]
pub(crate) async fn coupon_dummy(_: &dyn Fn(InternalPointChangeRequest)) {}
