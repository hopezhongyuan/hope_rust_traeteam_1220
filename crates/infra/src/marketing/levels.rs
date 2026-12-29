//! 10 会员等级、成长值流水、积分规则与会员中心。

use serde_json::{json, Value};
use sqlx::PgConnection;

use shop_domain::marketing::*;
use shop_domain::product::AppError;
use shop_domain::settings::RequestMeta;

use super::contract::{load_all_levels, pick_level};
use super::model::*;
use super::MarketingService;

impl MarketingService {
    // ---------------- 后台：会员等级 ----------------

    pub async fn admin_list_levels(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
    ) -> Result<MemberLevelListResponse, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_READ,
            "level.list",
            "member_level",
            meta,
        )
        .await?;
        let ids: Vec<i64> =
            sqlx::query_scalar("SELECT id FROM member_level ORDER BY threshold ASC, id ASC")
                .fetch_all(&self.pool)
                .await
                .map_err(Self::db_error)?;
        let mut items = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(item) = self.load_level_item(id).await? {
                items.push(item);
            }
        }
        Ok(MemberLevelListResponse { items })
    }

    async fn load_level_item(&self, id: i64) -> Result<Option<MemberLevelItem>, AppError> {
        let row: Option<MemberLevelRow> = sqlx::query_as(&format!(
            "SELECT {} FROM member_level WHERE id = $1",
            LEVEL_COLUMNS
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let member_count: i64 = sqlx::query_scalar(
            "SELECT (SELECT COUNT(*) FROM growth_account g WHERE g.level_id = $1) + \
             CASE WHEN $1 = (SELECT id FROM member_level ORDER BY threshold ASC, id ASC LIMIT 1) \
                  THEN (SELECT COUNT(*) FROM \"user\" u \
                        WHERE NOT EXISTS (SELECT 1 FROM growth_account g WHERE g.user_id = u.id)) \
                  ELSE 0 END",
        )
        .bind(id)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(Some(MemberLevelItem {
            id: row.id,
            name: row.name,
            threshold: row.threshold,
            discount_rate: row.discount_rate,
            discount_label: discount_label(row.discount_rate),
            status: row.status,
            member_count,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }))
    }

    pub async fn admin_create_level(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        req: MemberLevelRequest,
    ) -> Result<MemberLevelItem, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_CONFIG,
            "level.create",
            "member_level",
            meta,
        )
        .await?;
        let name = validate_member_level_name(req.name.as_deref().unwrap_or_default())?;
        let threshold = validate_member_level_threshold(
            req.threshold
                .ok_or_else(|| AppError::validation("threshold", "成长值阈值必填"))?,
        )?;
        let discount_rate = validate_discount_rate(
            req.discount_rate
                .ok_or_else(|| AppError::validation("discount_rate", "折扣率必填"))?,
        )?;
        let status = validate_level_status(req.status.as_deref().unwrap_or(LEVEL_STATUS_ENABLED))?;
        let now = self.now();
        // G-07：配置写入、重算任务单入队、触发审计同一短事务原子提交，后台异步分批执行
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        super::recalc::lock_growth_level_recalc_enqueue_on(&mut tx).await?;
        let inserted = sqlx::query_scalar::<_, i64>(
            "INSERT INTO member_level (name, threshold, discount_rate, status, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $5) RETURNING id",
        )
        .bind(&name)
        .bind(threshold)
        .bind(discount_rate)
        .bind(&status)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::map_level_unique)?;
        super::recalc::enqueue_growth_level_recalc_on(
            &mut tx,
            inserted,
            "level.create",
            &["threshold", "status"],
            None,
            json!({ "threshold": threshold, "status": status }),
            actor,
            meta,
            self.recalc_batch_size,
        )
        .await?;
        tx.commit().await.map_err(Self::db_error)?;
        let item = self
            .load_level_item(inserted)
            .await?
            .ok_or_else(|| AppError::internal("等级创建后读取失败"))?;
        self.record_admin_action(
            actor,
            "level.create",
            "member_level",
            item.id,
            Some(item.name.clone()),
            None,
            Some(level_log_value(&item)),
        )
        .await;
        self.spawn_growth_level_recalc_worker();
        Ok(item)
    }

    pub async fn admin_update_level(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        id: i64,
        req: MemberLevelRequest,
    ) -> Result<MemberLevelItem, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_CONFIG,
            "level.update",
            "member_level",
            meta,
        )
        .await?;
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        super::recalc::lock_growth_level_recalc_enqueue_on(&mut tx).await?;
        let existing_row: Option<MemberLevelRow> = sqlx::query_as(&format!(
            "SELECT {} FROM member_level WHERE id = $1 FOR UPDATE",
            LEVEL_COLUMNS
        ))
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let existing_row =
            existing_row.ok_or_else(|| AppError::not_found("LEVEL_NOT_FOUND", "会员等级不存在"))?;
        let name = match req.name {
            Some(raw) => validate_member_level_name(&raw)?,
            None => existing_row.name.clone(),
        };
        let threshold = match req.threshold {
            Some(value) => validate_member_level_threshold(value)?,
            None => existing_row.threshold,
        };
        let discount_rate = match req.discount_rate {
            Some(value) => validate_discount_rate(value)?,
            None => existing_row.discount_rate,
        };
        let status = match req.status {
            Some(raw) => validate_level_status(&raw)?,
            None => existing_row.status.clone(),
        };
        let before_log = json!({
            "id": existing_row.id,
            "name": existing_row.name,
            "threshold": existing_row.threshold,
            "discount_rate": existing_row.discount_rate,
            "status": existing_row.status,
        });
        let now = self.now();
        sqlx::query(
            "UPDATE member_level SET name = $2, threshold = $3, discount_rate = $4, \
             status = $5, updated_at = $6 WHERE id = $1",
        )
        .bind(id)
        .bind(&name)
        .bind(threshold)
        .bind(discount_rate)
        .bind(&status)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(Self::map_level_unique)?;

        let changed_fields = growth_level_recalc_changed_fields(
            existing_row.threshold,
            threshold,
            &existing_row.status,
            &status,
        );
        if !changed_fields.is_empty() {
            let mut before_map = serde_json::Map::new();
            let mut after_map = serde_json::Map::new();
            for field in &changed_fields {
                match *field {
                    "threshold" => {
                        before_map.insert("threshold".to_string(), json!(existing_row.threshold));
                        after_map.insert("threshold".to_string(), json!(threshold));
                    }
                    "status" => {
                        before_map.insert("status".to_string(), json!(existing_row.status));
                        after_map.insert("status".to_string(), json!(status));
                    }
                    _ => {}
                }
            }
            super::recalc::enqueue_growth_level_recalc_on(
                &mut tx,
                id,
                "level.update",
                &changed_fields,
                Some(Value::Object(before_map)),
                Value::Object(after_map),
                actor,
                meta,
                self.recalc_batch_size,
            )
            .await?;
        }
        tx.commit().await.map_err(Self::db_error)?;
        let item = self
            .load_level_item(id)
            .await?
            .ok_or_else(|| AppError::not_found("LEVEL_NOT_FOUND", "会员等级不存在"))?;
        self.record_admin_action(
            actor,
            "level.update",
            "member_level",
            id,
            Some(item.name.clone()),
            Some(before_log),
            Some(level_log_value(&item)),
        )
        .await;
        if !changed_fields.is_empty() {
            self.spawn_growth_level_recalc_worker();
        }
        Ok(item)
    }

    fn map_level_unique(err: sqlx::Error) -> AppError {
        if Self::is_unique_violation(&err, "uk_level_name") {
            return AppError::conflict("LEVEL_NAME_DUPLICATE", "等级名称已存在");
        }
        if Self::is_unique_violation(&err, "uk_level_threshold") {
            return AppError::conflict("LEVEL_THRESHOLD_DUPLICATE", "成长值阈值已存在");
        }
        Self::db_error(err)
    }

    // ---------------- 后台：积分规则 ----------------

    pub async fn admin_get_point_rule(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
    ) -> Result<PointRuleView, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_READ,
            "point_rule.read",
            "point_rule",
            meta,
        )
        .await?;
        let row: Option<PointRuleRow> = sqlx::query_as(
            "SELECT id, ratio_tenths, status, updated_by, updated_at FROM point_rule WHERE id = 1",
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(row.map(PointRuleRow::into_view).unwrap_or(PointRuleView {
            id: 1,
            ratio: 1.0,
            ratio_tenths: 10,
            status: STATUS_ENABLED.to_string(),
            updated_by: None,
            updated_at: self.now(),
        }))
    }

    pub async fn admin_update_point_rule(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        req: UpdatePointRuleRequest,
    ) -> Result<PointRuleView, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_CONFIG,
            "point_rule.update",
            "point_rule",
            meta,
        )
        .await?;
        let ratio_tenths = ratio_to_tenths(req.ratio)?;
        let before: Option<PointRuleRow> = sqlx::query_as(
            "SELECT id, ratio_tenths, status, updated_by, updated_at FROM point_rule WHERE id = 1",
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let now = self.now();
        let row: PointRuleRow = sqlx::query_as(
            "INSERT INTO point_rule (id, ratio_tenths, status, updated_by, updated_at) \
             VALUES (1, $1, 'enabled', $2, $3) \
             ON CONFLICT (id) DO UPDATE SET ratio_tenths = EXCLUDED.ratio_tenths, \
             updated_by = EXCLUDED.updated_by, updated_at = EXCLUDED.updated_at \
             RETURNING id, ratio_tenths, status, updated_by, updated_at",
        )
        .bind(ratio_tenths)
        .bind(actor.operator_id)
        .bind(now)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let after = row.clone().into_view();
        self.record_admin_action(
            actor,
            "point_rule.update",
            "point_rule",
            1,
            Some("积分返还比例".to_string()),
            Some(json!({
                "ratio": before.as_ref().map(|row| ratio_from_tenths(row.ratio_tenths)),
                "ratio_tenths": before.as_ref().map(|row| row.ratio_tenths),
            })),
            Some(json!({
                "ratio": after.ratio,
                "ratio_tenths": after.ratio_tenths,
            })),
        )
        .await;
        Ok(after)
    }

    // ---------------- 小程序：会员中心与成长值流水 ----------------

    pub async fn mp_member_center(&self, user_id: i64) -> Result<MemberCenterResponse, AppError> {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM \"user\" WHERE id = $1)")
                .bind(user_id)
                .fetch_one(&self.pool)
                .await
                .map_err(Self::db_error)?;
        if !exists {
            return Err(AppError::not_found("USER_NOT_FOUND", "用户不存在"));
        }
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let levels = load_all_levels(&mut conn).await?;
        let account: Option<GrowthAccountRow> = sqlx::query_as(
            "SELECT user_id, level_id, balance, version, created_at, updated_at \
             FROM growth_account WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let growth_value = account.as_ref().map(|row| row.balance).unwrap_or(0);
        let current = account
            .as_ref()
            .and_then(|row| levels.iter().find(|level| level.id == row.level_id))
            .or_else(|| pick_level(&levels, growth_value))
            .or_else(|| levels.first())
            .ok_or_else(|| AppError::internal("会员等级未初始化"))?;
        let next = levels
            .iter()
            .filter(|level| level.status == LEVEL_STATUS_ENABLED && level.threshold > growth_value)
            .min_by_key(|level| (level.threshold, level.id));
        let points_balance: i64 = sqlx::query_scalar(
            "SELECT COALESCE((SELECT balance FROM point_account WHERE user_id = $1), 0)::bigint",
        )
        .bind(user_id)
        .fetch_one(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        Ok(MemberCenterResponse {
            user_id,
            level: MemberLevelBrief {
                id: current.id,
                name: current.name.clone(),
                threshold: current.threshold,
                discount_rate: current.discount_rate,
                discount_label: discount_label(current.discount_rate),
            },
            growth_value,
            next_level: next.map(|level| NextLevelBrief {
                id: level.id,
                name: level.name.clone(),
                threshold: level.threshold,
                discount_rate: level.discount_rate,
                discount_label: discount_label(level.discount_rate),
                points_needed: (level.threshold - growth_value).max(0),
            }),
            points_balance,
        })
    }

    pub async fn mp_growth_ledger(
        &self,
        user_id: i64,
        query: GrowthLedgerQuery,
    ) -> Result<GrowthLedgerListResponse, AppError> {
        let (page, page_size) = normalize_page(query.page, query.page_size, 20, 50);
        let offset = page_offset(page, page_size);
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let levels = load_all_levels(&mut conn).await?;
        let account: Option<GrowthAccountRow> = sqlx::query_as(
            "SELECT user_id, level_id, balance, version, created_at, updated_at \
             FROM growth_account WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let growth_value = account.as_ref().map(|row| row.balance).unwrap_or(0);
        let level_name = account
            .as_ref()
            .and_then(|row| levels.iter().find(|level| level.id == row.level_id))
            .or_else(|| pick_level(&levels, growth_value))
            .map(|level| level.name.clone())
            .unwrap_or_default();
        let total: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM growth_ledger WHERE user_id = $1")
                .bind(user_id)
                .fetch_one(&mut *conn)
                .await
                .map_err(Self::db_error)?;
        let rows: Vec<GrowthLedgerRow> = sqlx::query_as(
            "SELECT id, user_id, change_value, balance_after, source, order_no, \
             idempotency_key, level_before, level_after, remark, created_at \
             FROM growth_ledger WHERE user_id = $1 ORDER BY id DESC LIMIT $2 OFFSET $3",
        )
        .bind(user_id)
        .bind(page_size as i64)
        .bind(offset)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let items: Vec<GrowthLedgerItem> =
            rows.into_iter().map(GrowthLedgerRow::into_item).collect();
        Ok(GrowthLedgerListResponse {
            items,
            total,
            page,
            page_size,
            has_more: offset + (page_size as i64) < total,
            growth_value,
            level_name,
        })
    }
}

fn level_log_value(item: &MemberLevelItem) -> serde_json::Value {
    json!({
        "id": item.id,
        "name": item.name,
        "threshold": item.threshold,
        "discount_rate": item.discount_rate,
        "status": item.status,
    })
}

#[allow(dead_code)]
pub(crate) async fn ping_level(conn: &mut PgConnection) -> Result<(), AppError> {
    sqlx::query("SELECT 1")
        .execute(conn)
        .await
        .map_err(MarketingService::db_error)?;
    Ok(())
}
