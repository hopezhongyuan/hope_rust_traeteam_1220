//! 10 弹窗广告：后台配置（图片走 05 素材并登记引用）、启停；小程序按自然日每人最多展示 1 次，
//! 按优先级取当前时段内跳转目标仍有效的启用广告，关闭即计次。

use serde_json::json;
use sqlx::PgConnection;

use shop_domain::marketing::*;
use shop_domain::product::AppError;
use shop_domain::settings::RequestMeta;

use super::exchange::validate_config_status;
use super::model::*;
use super::{truncate_chars, MarketingService};

impl MarketingService {
    async fn fetch_ad(&self, id: i64) -> Result<Option<AdConfigRow>, AppError> {
        sqlx::query_as::<_, AdConfigRow>(&format!(
            "SELECT {} FROM ad_config WHERE id = $1",
            AD_COLUMNS
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)
    }

    pub async fn admin_list_ads(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        query: AdQuery,
    ) -> Result<AdListResponse, AppError> {
        self.require_permission(actor, PERM_MARKETING_READ, "ad.list", "ad_config", meta)
            .await?;
        let (page, page_size) = normalize_page(query.page, query.page_size, 20, 100);
        let offset = page_offset(page, page_size);
        let keyword =
            clean_text(query.keyword.as_deref()).map(|value| format!("%{}%", escape_like(&value)));
        let status = clean_text(query.status.as_deref());
        if let Some(status) = &status {
            validate_config_status(status)?;
        }
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ad_config a \
             WHERE ($1::text IS NULL OR a.title ILIKE $1 ESCAPE '\\') \
               AND ($2::text IS NULL OR a.status = $2)",
        )
        .bind(&keyword)
        .bind(&status)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let rows: Vec<AdConfigRow> = sqlx::query_as(&format!(
            "SELECT {AD_COLUMNS} FROM ad_config a \
             WHERE ($1::text IS NULL OR a.title ILIKE $1 ESCAPE '\\') \
               AND ($2::text IS NULL OR a.status = $2) \
             ORDER BY a.priority DESC, a.id DESC LIMIT $3 OFFSET $4"
        ))
        .bind(&keyword)
        .bind(&status)
        .bind(page_size as i64)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(AdListResponse {
            items: rows.into_iter().map(AdConfigRow::into_item).collect(),
            total,
            page,
            page_size,
            has_more: offset + (page_size as i64) < total,
        })
    }

    pub async fn admin_create_ad(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        req: CreateAdRequest,
    ) -> Result<AdItem, AppError> {
        self.require_permission(actor, PERM_MARKETING_CONFIG, "ad.create", "ad_config", meta)
            .await?;
        let asset = self
            .resolve_assets_required(&[req.asset_id])
            .await?
            .get(&req.asset_id)
            .cloned()
            .ok_or_else(|| AppError::not_found("ASSET_NOT_FOUND", "素材不存在"))?;
        let input = AdInput {
            title: req.title.trim().to_string(),
            asset_id: req.asset_id,
            jump_type: req.jump_type.trim().to_string(),
            jump_target: req.jump_target.trim().to_string(),
            start_at: req.start_at,
            end_at: req.end_at,
            priority: req.priority.unwrap_or(0),
            status: match req.status.as_deref() {
                Some(raw) => validate_config_status(raw)?,
                None => STATUS_ENABLED.to_string(),
            },
        };
        input.validate()?;
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let row: AdConfigRow = sqlx::query_as(&format!(
            "INSERT INTO ad_config \
             (title, image_url, asset_id, jump_type, jump_target, start_at, end_at, priority, \
              status, created_by, updated_by, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $10, $11, $11) \
             RETURNING {AD_COLUMNS}"
        ))
        .bind(&input.title)
        .bind(&asset.url)
        .bind(input.asset_id)
        .bind(&input.jump_type)
        .bind(&input.jump_target)
        .bind(input.start_at)
        .bind(input.end_at)
        .bind(input.priority)
        .bind(&input.status)
        .bind(actor.operator_id)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let new_refs = vec![(input.asset_id, "image".to_string())];
        if let Err(err) = self
            .sync_ad_refs_on(&mut tx, row.id, Some(input.title.clone()), &[], &new_refs)
            .await
        {
            tx.rollback().await.ok();
            if self.realtime_assets.is_none() {
                let _ = self
                    .sync_ad_refs(row.id, Some(input.title.clone()), &new_refs, &[])
                    .await;
            }
            return Err(err);
        }
        if let Err(err) = tx.commit().await {
            if self.realtime_assets.is_none() {
                let _ = self
                    .sync_ad_refs(row.id, Some(input.title.clone()), &new_refs, &[])
                    .await;
            }
            return Err(Self::db_error(err));
        }
        let item = row.into_item();
        self.record_admin_action(
            actor,
            "ad.create",
            "ad_config",
            item.id,
            Some(item.title.clone()),
            None,
            Some(ad_log(&item)),
        )
        .await;
        Ok(item)
    }

    pub async fn admin_update_ad(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        id: i64,
        req: UpdateAdRequest,
    ) -> Result<AdItem, AppError> {
        self.require_permission(actor, PERM_MARKETING_CONFIG, "ad.update", "ad_config", meta)
            .await?;
        let existing = self
            .fetch_ad(id)
            .await?
            .ok_or_else(|| AppError::not_found("AD_NOT_FOUND", "弹窗广告不存在"))?;
        let new_asset_id = req.asset_id.unwrap_or(existing.asset_id);
        let image_url = if new_asset_id != existing.asset_id {
            let asset = self
                .resolve_assets_required(&[new_asset_id])
                .await?
                .get(&new_asset_id)
                .cloned()
                .ok_or_else(|| AppError::not_found("ASSET_NOT_FOUND", "素材不存在"))?;
            asset.url
        } else {
            existing.image_url.clone()
        };
        let input = AdInput {
            title: req
                .title
                .map(|value| value.trim().to_string())
                .unwrap_or(existing.title.clone()),
            asset_id: new_asset_id,
            jump_type: req
                .jump_type
                .map(|value| value.trim().to_string())
                .unwrap_or(existing.jump_type.clone()),
            jump_target: req
                .jump_target
                .map(|value| value.trim().to_string())
                .unwrap_or(existing.jump_target.clone()),
            start_at: req.start_at.or(existing.start_at),
            end_at: req.end_at.or(existing.end_at),
            priority: req.priority.unwrap_or(existing.priority),
            status: match req.status.as_deref() {
                Some(raw) => validate_config_status(raw)?,
                None => existing.status.clone(),
            },
        };
        input.validate()?;
        let now = self.now();
        let before = existing.clone().into_item();
        let old_refs = vec![(existing.asset_id, "image".to_string())];
        let new_refs = vec![(input.asset_id, "image".to_string())];
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let row: AdConfigRow = sqlx::query_as(&format!(
            "UPDATE ad_config SET title = $2, image_url = $3, asset_id = $4, jump_type = $5, \
             jump_target = $6, start_at = $7, end_at = $8, priority = $9, status = $10, \
             updated_by = $11, updated_at = $12 WHERE id = $1 RETURNING {AD_COLUMNS}"
        ))
        .bind(id)
        .bind(&input.title)
        .bind(&image_url)
        .bind(input.asset_id)
        .bind(&input.jump_type)
        .bind(&input.jump_target)
        .bind(input.start_at)
        .bind(input.end_at)
        .bind(input.priority)
        .bind(&input.status)
        .bind(actor.operator_id)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?
        .ok_or_else(|| AppError::not_found("AD_NOT_FOUND", "弹窗广告不存在"))?;
        if let Err(err) = self
            .sync_ad_refs_on(&mut tx, id, Some(input.title.clone()), &old_refs, &new_refs)
            .await
        {
            tx.rollback().await.ok();
            if self.realtime_assets.is_none() {
                let _ = self
                    .sync_ad_refs(id, Some(input.title.clone()), &new_refs, &old_refs)
                    .await;
            }
            return Err(err);
        }
        if let Err(err) = tx.commit().await {
            if self.realtime_assets.is_none() {
                let _ = self
                    .sync_ad_refs(id, Some(input.title.clone()), &new_refs, &old_refs)
                    .await;
            }
            return Err(Self::db_error(err));
        }
        let item = row.into_item();
        self.record_admin_action(
            actor,
            "ad.update",
            "ad_config",
            id,
            Some(item.title.clone()),
            Some(ad_log(&before)),
            Some(ad_log(&item)),
        )
        .await;
        Ok(item)
    }

    pub async fn admin_set_ad_status(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        id: i64,
        enable: bool,
    ) -> Result<AdItem, AppError> {
        let action = if enable { "ad.enable" } else { "ad.disable" };
        self.require_permission(actor, PERM_MARKETING_CONFIG, action, "ad_config", meta)
            .await?;
        let existing = self
            .fetch_ad(id)
            .await?
            .ok_or_else(|| AppError::not_found("AD_NOT_FOUND", "弹窗广告不存在"))?;
        let target = if enable {
            STATUS_ENABLED
        } else {
            STATUS_DISABLED
        };
        if existing.status == target {
            return Ok(existing.into_item());
        }
        let now = self.now();
        let row: AdConfigRow = sqlx::query_as(&format!(
            "UPDATE ad_config SET status = $2, updated_by = $3, updated_at = $4 \
             WHERE id = $1 RETURNING {AD_COLUMNS}"
        ))
        .bind(id)
        .bind(target)
        .bind(actor.operator_id)
        .bind(now)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let item = row.into_item();
        self.record_admin_action(
            actor,
            action,
            "ad_config",
            id,
            Some(item.title.clone()),
            Some(json!({"status": existing.status})),
            Some(json!({"status": item.status})),
        )
        .await;
        Ok(item)
    }

    async fn sync_ad_refs(
        &self,
        id: i64,
        title: Option<String>,
        old_refs: &[(i64, String)],
        new_refs: &[(i64, String)],
    ) -> Result<(), AppError> {
        self.assets
            .sync_references(
                "marketing",
                "ad",
                id,
                title.map(|value| truncate_chars(&value, 32)),
                old_refs,
                new_refs,
            )
            .await
            .map_err(Self::map_asset_error)
    }

    /// 在调用方事务内同步广告素材引用（真实 05 服务同连接）；测试替身仍走内存网关。
    async fn sync_ad_refs_on(
        &self,
        conn: &mut PgConnection,
        id: i64,
        title: Option<String>,
        old_refs: &[(i64, String)],
        new_refs: &[(i64, String)],
    ) -> Result<(), AppError> {
        let title = title.map(|value| truncate_chars(&value, 32));
        if let Some(service) = &self.realtime_assets {
            return service
                .sync_references_on(conn, "marketing", "ad", id, title, old_refs, new_refs)
                .await;
        }
        self.assets
            .sync_references("marketing", "ad", id, title, old_refs, new_refs)
            .await
            .map_err(Self::map_asset_error)
    }

    // ---------------- 小程序：弹窗展示与关闭 ----------------

    pub async fn mp_get_popup_ad(&self, user_id: i64) -> Result<PopupAdResponse, AppError> {
        let now = self.now();
        let today = shanghai_date(now);
        let displayed: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM ad_display WHERE user_id = $1 AND display_date = $2)",
        )
        .bind(user_id)
        .bind(today)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        if displayed {
            return Ok(PopupAdResponse { ad: None });
        }
        let candidates: Vec<AdConfigRow> = sqlx::query_as(&format!(
            "SELECT {AD_COLUMNS} FROM ad_config \
             WHERE status = 'enabled' \
               AND (start_at IS NULL OR start_at <= $1) \
               AND (end_at IS NULL OR end_at >= $1) \
             ORDER BY priority DESC, id DESC"
        ))
        .bind(now)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        for ad in candidates {
            if !self
                .jump_target_alive(&ad.jump_type, &ad.jump_target)
                .await?
            {
                continue;
            }
            // 自然日每人最多展示 1 次：主键 (user_id, display_date) + ON CONFLICT DO NOTHING 兜底并发。
            let claimed: Option<i64> = sqlx::query_scalar(
                "INSERT INTO ad_display (user_id, display_date, ad_id, created_at) \
                 VALUES ($1, $2, $3, $4) \
                 ON CONFLICT (user_id, display_date) DO NOTHING RETURNING ad_id",
            )
            .bind(user_id)
            .bind(today)
            .bind(ad.id)
            .bind(now)
            .fetch_optional(&self.pool)
            .await
            .map_err(Self::db_error)?;
            if claimed.is_none() {
                return Ok(PopupAdResponse { ad: None });
            }
            return Ok(PopupAdResponse {
                ad: Some(ad.into_item()),
            });
        }
        Ok(PopupAdResponse { ad: None })
    }

    /// 关闭即计次：当天（北京时间自然日）写入展示记录并标记关闭，当天不再展示。
    pub async fn mp_close_popup_ad(
        &self,
        user_id: i64,
        ad_id: i64,
    ) -> Result<ClosePopupAdResponse, AppError> {
        let now = self.now();
        let today = shanghai_date(now);
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM ad_config WHERE id = $1)")
                .bind(ad_id)
                .fetch_one(&self.pool)
                .await
                .map_err(Self::db_error)?;
        if !exists {
            return Err(AppError::not_found("AD_NOT_FOUND", "弹窗广告不存在"));
        }
        sqlx::query(
            "INSERT INTO ad_display (user_id, display_date, ad_id, closed_at, created_at) \
             VALUES ($1, $2, $3, $4, $4) \
             ON CONFLICT (user_id, display_date) DO UPDATE SET \
             closed_at = COALESCE(ad_display.closed_at, EXCLUDED.closed_at)",
        )
        .bind(user_id)
        .bind(today)
        .bind(ad_id)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(ClosePopupAdResponse {
            closed: true,
            ad_id,
        })
    }

    /// 跳转目标有效性：商品须在售未删、分类须启用未删、微页面须已发布未删（home 取首页）。
    async fn jump_target_alive(
        &self,
        jump_type: &str,
        jump_target: &str,
    ) -> Result<bool, AppError> {
        let alive: bool = match jump_type {
            AD_JUMP_PRODUCT => {
                let id = jump_target.parse::<i64>().unwrap_or(0);
                sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM product WHERE id = $1 \
                     AND status = 'on_sale' AND deleted_at IS NULL)",
                )
                .bind(id)
                .fetch_one(&self.pool)
                .await
                .map_err(Self::db_error)?
            }
            AD_JUMP_CATEGORY => {
                let id = jump_target.parse::<i64>().unwrap_or(0);
                sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM category WHERE id = $1 \
                     AND status = 1 AND deleted_at IS NULL)",
                )
                .bind(id)
                .fetch_one(&self.pool)
                .await
                .map_err(Self::db_error)?
            }
            AD_JUMP_PAGE => {
                if jump_target == "home" {
                    sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM micro_page WHERE is_home \
                         AND status = 'published' AND deleted_at IS NULL)",
                    )
                    .fetch_one(&self.pool)
                    .await
                    .map_err(Self::db_error)?
                } else {
                    let id = jump_target.parse::<i64>().unwrap_or(0);
                    sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM micro_page WHERE id = $1 \
                         AND status = 'published' AND deleted_at IS NULL)",
                    )
                    .bind(id)
                    .fetch_one(&self.pool)
                    .await
                    .map_err(Self::db_error)?
                }
            }
            _ => false,
        };
        Ok(alive)
    }
}

fn ad_log(item: &AdItem) -> serde_json::Value {
    json!({
        "id": item.id,
        "title": item.title,
        "asset_id": item.asset_id,
        "image_url": item.image_url,
        "jump_type": item.jump_type,
        "jump_target": item.jump_target,
        "start_at": item.start_at,
        "end_at": item.end_at,
        "priority": item.priority,
        "status": item.status,
    })
}
