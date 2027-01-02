//! 06 装修模块核心服务：微页面/区块/版本发布回滚、底部导航、主题、店铺信息与小程序取数。

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde_json::{json, Map, Value};
use sqlx::{FromRow, PgConnection, PgPool};

use shop_domain::decoration::*;
use shop_domain::marketing::{COUPON_STATE_ENDED, COUPON_STATE_UPCOMING};
use shop_domain::product::{
    AppError, AssetGateway, AssetInfo, Clock, GatewayError, OperationLogEntry, OperationLogGateway,
};
use shop_domain::settings::RequestMeta;

use crate::asset::AssetService;
use crate::cache::cache_from_env;

const DEFAULT_PAGE_CACHE_TTL: u64 = 120;
pub(crate) const DEFAULT_CONFIG_CACHE_TTL: u64 = 300;
const DEFAULT_PRIMARY: &str = "#0071E3";

#[derive(Debug, Clone, FromRow)]
#[allow(dead_code)]
pub(crate) struct PageRow {
    pub id: i64,
    pub name: String,
    pub status: String,
    pub is_home: bool,
    pub draft_json: Value,
    pub published_version_id: Option<i64>,
    pub has_unpublished: bool,
    pub version: i64,
    pub created_by: i64,
    pub updated_by: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub published_at: Option<DateTime<Utc>>,
    pub deleted_at: Option<DateTime<Utc>>,
    pub deleted_by: Option<i64>,
    pub published_version_no: Option<i32>,
}

#[derive(Debug, Clone, FromRow)]
#[allow(dead_code)]
pub(crate) struct VersionRow {
    pub id: i64,
    pub page_id: i64,
    pub version_no: i32,
    pub snapshot: Value,
    pub block_count: i32,
    pub published_by: i64,
    pub published_at: DateTime<Utc>,
    pub op_key: Option<String>,
}

#[derive(Debug, Clone, FromRow)]
pub(crate) struct NavRow {
    pub id: i64,
    pub items: Value,
    pub published_items: Value,
    pub status: String,
    pub has_unpublished: bool,
    pub published_at: Option<DateTime<Utc>>,
    pub updated_by: Option<i64>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub(crate) struct ThemeRow {
    pub id: i64,
    pub primary_color: String,
    pub light_color: String,
    pub dark_color: String,
    pub updated_by: Option<i64>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub(crate) struct ShopRow {
    pub id: i64,
    pub name: String,
    pub logo_asset_id: Option<i64>,
    pub logo_url: Option<String>,
    pub intro: String,
    pub service_phone: String,
    pub business_hours: String,
    pub updated_by: Option<i64>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub(crate) struct PreparedBlocks {
    pub blocks: Vec<Value>,
}

pub struct DecorationService {
    pub(crate) pool: PgPool,
    pub(crate) assets: Arc<dyn AssetGateway>,
    pub(crate) asset_service: Option<Arc<AssetService>>,
    pub(crate) coupons: Arc<dyn CouponGateway>,
    pub(crate) operation_log: Arc<dyn OperationLogGateway>,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) cache: Arc<dyn DecorationCache>,
}

pub struct DecorationServiceDeps {
    pub pool: PgPool,
    pub assets: Arc<dyn AssetGateway>,
    pub coupons: Arc<dyn CouponGateway>,
    pub operation_log: Arc<dyn OperationLogGateway>,
    pub clock: Arc<dyn Clock>,
    pub cache: Arc<dyn DecorationCache>,
}

impl DecorationService {
    pub fn new(deps: DecorationServiceDeps) -> Self {
        Self {
            pool: deps.pool,
            assets: deps.assets,
            asset_service: None,
            coupons: deps.coupons,
            operation_log: deps.operation_log,
            clock: deps.clock,
            cache: deps.cache,
        }
    }

    /// 注入同库 05 素材服务：事务内引用同步/素材解析复用调用方连接，避免持连接再取连接。
    pub fn with_asset_service(mut self, service: Arc<AssetService>) -> Self {
        self.asset_service = Some(service);
        self
    }

    pub fn from_parts(
        pool: PgPool,
        assets: Arc<dyn AssetGateway>,
        operation_log: Arc<dyn OperationLogGateway>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self::new(DecorationServiceDeps {
            pool,
            assets,
            coupons: Arc::new(UnconnectedCouponGateway),
            operation_log,
            clock,
            cache: cache_from_env(),
        })
    }

    /// 装配真实依赖（10 营销优惠券网关 + 缓存适配）。
    pub fn from_parts_with_coupons(
        pool: PgPool,
        assets: Arc<dyn AssetGateway>,
        coupons: Arc<dyn CouponGateway>,
        operation_log: Arc<dyn OperationLogGateway>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self::new(DecorationServiceDeps {
            pool,
            assets,
            coupons,
            operation_log,
            clock,
            cache: cache_from_env(),
        })
    }

    pub fn now(&self) -> DateTime<Utc> {
        self.clock.now()
    }

    pub fn db_error(err: sqlx::Error) -> AppError {
        tracing::error!(error = %err, "decoration database error");
        AppError::internal("数据库操作失败")
    }

    pub fn is_unique_violation(err: &sqlx::Error, constraint: &str) -> bool {
        let sqlx::Error::Database(db) = err else {
            return false;
        };
        db.code().as_deref() == Some("23505") && db.constraint() == Some(constraint)
    }

    pub(crate) fn map_asset_error(err: GatewayError) -> AppError {
        match err {
            GatewayError::NotConnected { .. } => AppError::service_unavailable(
                "ASSET_SERVICE_NOT_CONNECTED",
                "05 素材服务未联通，无法完成操作",
            ),
            GatewayError::Remote { code, message } => match code.as_str() {
                "ASSET_DELETED" => AppError::conflict("ASSET_DELETED", "素材已删除"),
                "ASSET_NOT_FOUND" => AppError::not_found("ASSET_NOT_FOUND", "素材不存在"),
                _ => {
                    tracing::warn!(code, message, "asset gateway error");
                    AppError::service_unavailable("ASSET_SERVICE_ERROR", "05 素材服务调用失败")
                }
            },
        }
    }

    async fn resolve_assets_on(
        &self,
        conn: &mut PgConnection,
        asset_ids: &[i64],
    ) -> Result<HashMap<i64, AssetInfo>, AppError> {
        if let Some(service) = &self.asset_service {
            service.resolve_assets_on(conn, asset_ids).await
        } else {
            self.assets
                .resolve(asset_ids)
                .await
                .map_err(Self::map_asset_error)
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn sync_refs_on(
        &self,
        conn: &mut PgConnection,
        module: &'static str,
        target_type: &'static str,
        target_id: i64,
        target_no: Option<String>,
        old_refs: &[(i64, String)],
        new_refs: &[(i64, String)],
    ) -> Result<(), AppError> {
        if let Some(service) = &self.asset_service {
            service
                .sync_references_on(
                    conn,
                    module,
                    target_type,
                    target_id,
                    target_no,
                    old_refs,
                    new_refs,
                )
                .await
        } else {
            self.assets
                .sync_references(
                    module,
                    target_type,
                    target_id,
                    target_no,
                    old_refs,
                    new_refs,
                )
                .await
                .map_err(Self::map_asset_error)
        }
    }

    pub(crate) async fn record_operation_log(&self, entry: OperationLogEntry) {
        if let Err(err) = self.operation_log.record(entry).await {
            tracing::warn!(error = %err, "decoration operation log gateway failed");
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn record_admin_action(
        &self,
        actor: &AdminDecorationActor,
        action: &'static str,
        target_type: &'static str,
        target_id: i64,
        target_no: Option<String>,
        before: Option<Value>,
        after: Option<Value>,
    ) {
        self.record_operation_log(OperationLogEntry {
            operator_id: actor.operator_id,
            module: "decoration",
            action: action.to_string(),
            target_type,
            target_id,
            target_no: target_no.map(|v| trim_to(&v, 80)),
            before,
            after,
        })
        .await;
    }

    pub(crate) async fn record_denied(
        &self,
        actor: &AdminDecorationActor,
        action: &'static str,
        target_type: &'static str,
        target_id: Option<String>,
        target_label: Option<String>,
        meta: &RequestMeta,
    ) {
        let ip = meta
            .ip
            .as_deref()
            .filter(|value| value.parse::<std::net::IpAddr>().is_ok());
        let result = sqlx::query(
            "INSERT INTO operation_log \
             (actor_id, actor_name, actor_role, module, action, object_type, object_id, object_label, \
              before_json, after_json, result, error_code, request_id, ip, user_agent, created_at) \
             VALUES ($1, $2, $3, 'decoration', $4, $5, $6, $7, NULL, NULL, 0, 'FORBIDDEN', $8, $9::inet, $10, $11)",
        )
        .bind(actor.operator_id)
        .bind(trim_to(&actor.operator_name, 32))
        .bind(trim_to(&actor.role_name, 20))
        .bind(trim_to(action, 40))
        .bind(target_type)
        .bind(target_id.map(|v| trim_to(&v, 64)))
        .bind(target_label.map(|v| trim_to(&v, 80)))
        .bind(trim_to(&meta.request_id, 40))
        .bind(ip)
        .bind(meta.user_agent.as_ref().map(|v| trim_to(v, 255)))
        .bind(self.now())
        .execute(&self.pool)
        .await;
        if let Err(err) = result {
            tracing::error!(error = %err, "write decoration denied operation log failed");
        }
    }

    // ---------------- 缓存辅助 ----------------

    pub(crate) async fn cache_get_json<T: serde::de::DeserializeOwned>(
        &self,
        key: &str,
    ) -> Option<T> {
        match self.cache.get(key).await {
            Ok(Some(raw)) => match serde_json::from_str::<T>(&raw) {
                Ok(value) => Some(value),
                Err(err) => {
                    tracing::warn!(key, error = %err, "decoration cache value invalid, fallback to db");
                    let _ = self.cache.del(&[key.to_string()]).await;
                    None
                }
            },
            Ok(None) => None,
            Err(err) => {
                tracing::warn!(key, error = %err, "decoration cache get failed, fallback to db");
                None
            }
        }
    }

    pub(crate) async fn cache_set_json<T: serde::Serialize>(&self, key: &str, value: &T, ttl: u64) {
        match serde_json::to_string(value) {
            Ok(raw) => {
                if let Err(err) = self.cache.set(key, &raw, ttl).await {
                    tracing::warn!(key, error = %err, "decoration cache set failed");
                }
            }
            Err(err) => tracing::warn!(key, error = %err, "decoration cache serialize failed"),
        }
    }

    pub(crate) async fn cache_invalidate(&self, keys: &[&str]) {
        let owned: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
        if let Err(err) = self.cache.del(&owned).await {
            tracing::warn!(error = %err, keys = ?keys, "decoration cache invalidate failed");
        }
    }

    pub(crate) async fn cache_page_invalidate(&self, page_id: i64, is_home: bool) {
        let key = page_cache_key(page_id);
        if is_home {
            self.cache_invalidate(&[key.as_str(), KEY_PAGE_HOME]).await;
        } else {
            self.cache_invalidate(&[key.as_str()]).await;
        }
    }

    // ---------------- 通用读取 ----------------

    pub(crate) async fn load_page_row(pool: &PgPool, id: i64) -> Result<Option<PageRow>, AppError> {
        sqlx::query_as::<_, PageRow>(
            "SELECT p.id, p.name, p.status, p.is_home, p.draft_json, p.published_version_id, \
                    p.has_unpublished, p.version, p.created_by, p.updated_by, p.created_at, \
                    p.updated_at, p.published_at, p.deleted_at, p.deleted_by, \
                    v.version_no AS published_version_no \
             FROM micro_page p LEFT JOIN page_version v ON v.id = p.published_version_id \
             WHERE p.id = $1 AND p.deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(Self::db_error)
    }

    pub(crate) async fn load_page_row_for_update(
        conn: &mut sqlx::PgConnection,
        id: i64,
    ) -> Result<Option<PageRow>, AppError> {
        sqlx::query_as::<_, PageRow>(
            "SELECT p.id, p.name, p.status, p.is_home, p.draft_json, p.published_version_id, \
                    p.has_unpublished, p.version, p.created_by, p.updated_by, p.created_at, \
                    p.updated_at, p.published_at, p.deleted_at, p.deleted_by, \
                    v.version_no AS published_version_no \
             FROM micro_page p LEFT JOIN page_version v ON v.id = p.published_version_id \
             WHERE p.id = $1 AND p.deleted_at IS NULL FOR UPDATE OF p",
        )
        .bind(id)
        .fetch_optional(conn)
        .await
        .map_err(Self::db_error)
    }

    pub(crate) async fn load_version_by_id(
        conn: &mut sqlx::PgConnection,
        id: i64,
    ) -> Result<Option<VersionRow>, AppError> {
        sqlx::query_as::<_, VersionRow>(
            "SELECT id, page_id, version_no, snapshot, block_count, published_by, published_at, op_key \
             FROM page_version WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(conn)
        .await
        .map_err(Self::db_error)
    }

    pub(crate) async fn load_published_blocks(
        &self,
        version_id: Option<i64>,
    ) -> Result<Vec<Value>, AppError> {
        let Some(version_id) = version_id else {
            return Ok(Vec::new());
        };
        let snapshot: Option<Value> =
            sqlx::query_scalar("SELECT snapshot FROM page_version WHERE id = $1")
                .bind(version_id)
                .fetch_optional(&self.pool)
                .await
                .map_err(Self::db_error)?;
        Ok(extract_blocks(snapshot.as_ref()))
    }

    pub(crate) async fn admin_name(&self, id: Option<i64>) -> Option<String> {
        let id = id?;
        sqlx::query_scalar::<_, String>("SELECT name FROM admin_user WHERE id = $1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .ok()
            .flatten()
    }

    pub(crate) fn page_summary(page: &PageRow) -> PageSummary {
        let block_count = page
            .draft_json
            .as_array()
            .map(|items| items.len())
            .unwrap_or(0);
        PageSummary {
            id: page.id,
            name: page.name.clone(),
            status: page.status.clone(),
            is_home: page.is_home,
            builtin: page.is_home,
            block_count,
            published_version_id: page.published_version_id,
            published_version_no: page.published_version_no,
            has_unpublished: page.has_unpublished,
            last_published_at: page.published_at,
            published_at: page.published_at,
            created_by: page.created_by,
            updated_by: page.updated_by,
            created_at: page.created_at,
            updated_at: page.updated_at,
        }
    }

    pub(crate) async fn page_detail(&self, page: PageRow) -> Result<PageDetail, AppError> {
        let blocks = page.draft_json.as_array().cloned().unwrap_or_default();
        let warnings = self.coupon_warnings_for_blocks(&blocks).await;
        let updated_by_name = self.admin_name(Some(page.updated_by)).await;
        let published_by_id: Option<i64> = match page.published_version_id {
            Some(version_id) => {
                sqlx::query_scalar("SELECT published_by FROM page_version WHERE id = $1")
                    .bind(version_id)
                    .fetch_optional(&self.pool)
                    .await
                    .map_err(Self::db_error)?
            }
            None => None,
        };
        let published_by_name = self.admin_name(published_by_id).await;
        let summary = Self::page_summary(&page);
        Ok(PageDetail {
            summary,
            draft_json: blocks.clone(),
            blocks,
            updated_by_name,
            published_by_name,
            warnings,
        })
    }

    // ---------------- 微页面后台 ----------------

    pub async fn list_pages(&self, query: PageListQuery) -> Result<PageListResponse, AppError> {
        let status = query
            .status
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("all"))
            .map(|v| v.to_ascii_lowercase());
        if let Some(status) = status.as_deref() {
            if !matches!(status, "draft" | "published" | "offline") {
                return Err(AppError::validation(
                    "status",
                    "status 仅支持 draft / published / offline / all",
                ));
            }
        }
        let keyword = query
            .q
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(|v| format!("%{}%", shop_domain::asset::escape_like(v)));
        let rows = sqlx::query_as::<_, PageRow>(
            "SELECT p.id, p.name, p.status, p.is_home, p.draft_json, p.published_version_id, \
                    p.has_unpublished, p.version, p.created_by, p.updated_by, p.created_at, \
                    p.updated_at, p.published_at, p.deleted_at, p.deleted_by, \
                    v.version_no AS published_version_no \
             FROM micro_page p LEFT JOIN page_version v ON v.id = p.published_version_id \
             WHERE p.deleted_at IS NULL \
               AND ($1::text IS NULL OR p.status = $1) \
               AND ($2::text IS NULL OR p.name ILIKE $2 ESCAPE '!') \
             ORDER BY p.is_home DESC, p.updated_at DESC, p.id DESC",
        )
        .bind(status)
        .bind(keyword)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let total = rows.len();
        let page = query.page.unwrap_or(1).max(1);
        let page_size = query.page_size.unwrap_or(20).clamp(1, 100);
        let start = ((page - 1) * page_size) as usize;
        let items: Vec<PageSummary> = rows
            .iter()
            .skip(start)
            .take(page_size as usize)
            .map(Self::page_summary)
            .collect();
        Ok(PageListResponse {
            items,
            total,
            page,
            page_size,
        })
    }

    pub async fn create_page(
        &self,
        actor: &AdminDecorationActor,
        meta: &RequestMeta,
        req: PageCreateRequest,
    ) -> Result<PageDetail, AppError> {
        if !actor.has_edit() {
            self.record_denied(actor, "page.create", "micro_page", None, None, meta)
                .await;
            return Err(error_code_for_forbidden());
        }
        let name = validate_page_name(&req.name)?;
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        sqlx::query(
            "SELECT pg_advisory_xact_lock(hashtext('deco:page:create:' || current_schema())::bigint)",
        )
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM micro_page WHERE deleted_at IS NULL")
                .fetch_one(&mut *tx)
                .await
                .map_err(Self::db_error)?;
        if count >= MAX_PAGES {
            return Err(AppError::bad_request(
                "PAGE_LIMIT",
                format!("微页面总数已达上限 {MAX_PAGES}（含内置首页）"),
            ));
        }
        let row = sqlx::query_as::<_, PageRow>(
            "INSERT INTO micro_page \
             (name, status, is_home, draft_json, has_unpublished, version, created_by, updated_by, \
              created_at, updated_at) \
             VALUES ($1, 'draft', FALSE, '[]'::jsonb, FALSE, 0, $2, $2, $3, $3) \
             RETURNING id, name, status, is_home, draft_json, published_version_id, has_unpublished, \
                       version, created_by, updated_by, created_at, updated_at, published_at, \
                       deleted_at, deleted_by, NULL::int AS published_version_no",
        )
        .bind(&name)
        .bind(actor.operator_id)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        self.record_admin_action(
            actor,
            "page.create",
            "micro_page",
            row.id,
            Some(row.name.clone()),
            None,
            Some(json!({ "id": row.id, "name": row.name, "status": row.status })),
        )
        .await;
        self.page_detail(row).await
    }

    pub async fn get_page(&self, page_id: i64) -> Result<PageDetail, AppError> {
        let row = Self::load_page_row(&self.pool, page_id)
            .await?
            .ok_or_else(|| AppError::not_found("PAGE_NOT_FOUND", "微页面不存在"))?;
        self.page_detail(row).await
    }

    pub async fn update_page(
        &self,
        actor: &AdminDecorationActor,
        meta: &RequestMeta,
        page_id: i64,
        req: PageUpdateRequest,
    ) -> Result<PageDetail, AppError> {
        if !actor.has_edit() {
            self.record_denied(
                actor,
                "page.update",
                "micro_page",
                Some(page_id.to_string()),
                None,
                meta,
            )
            .await;
            return Err(error_code_for_forbidden());
        }
        let existing = Self::load_page_row(&self.pool, page_id)
            .await?
            .ok_or_else(|| AppError::not_found("PAGE_NOT_FOUND", "微页面不存在"))?;
        let new_name = match req.name.as_deref() {
            Some(raw) => validate_page_name(raw)?,
            None => existing.name.clone(),
        };
        let old_draft_blocks = extract_blocks(Some(&existing.draft_json));
        let old_published_blocks = self
            .load_published_blocks(existing.published_version_id)
            .await?;
        let new_blocks = match req.blocks.as_ref() {
            Some(raw) => {
                let prepared = self
                    .prepare_blocks(raw, ValidationStage::Draft, Some(page_id))
                    .await?;
                prepared.blocks
            }
            None => old_draft_blocks.clone(),
        };
        let has_unpublished =
            existing.published_version_id.is_some() && new_blocks != old_published_blocks;
        let now = self.now();
        let new_draft_json = Value::Array(new_blocks.clone());
        let old_refs = merge_refs(
            collect_block_asset_refs(&old_draft_blocks),
            collect_block_asset_refs(&old_published_blocks),
        );
        let new_refs = merge_refs(
            collect_block_asset_refs(&new_blocks),
            collect_block_asset_refs(&old_published_blocks),
        );

        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let locked = Self::load_page_row_for_update(&mut tx, page_id)
            .await?
            .ok_or_else(|| AppError::not_found("PAGE_NOT_FOUND", "微页面不存在"))?;
        sqlx::query(
            "UPDATE micro_page SET name = $2, draft_json = $3, has_unpublished = $4, \
                    updated_by = $5, updated_at = $6 WHERE id = $1",
        )
        .bind(page_id)
        .bind(&new_name)
        .bind(&new_draft_json)
        .bind(has_unpublished)
        .bind(actor.operator_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        replace_page_blocks(&mut tx, page_id, &new_blocks, now).await?;
        self.sync_page_refs_on(&mut tx, page_id, &new_name, &old_refs, &new_refs)
            .await?;
        if let Err(err) = tx.commit().await {
            let _ = self
                .sync_page_refs(page_id, &new_name, &new_refs, &old_refs)
                .await;
            return Err(Self::db_error(err));
        }
        if !req.autosave {
            self.record_admin_action(
                actor,
                "page.update",
                "micro_page",
                page_id,
                Some(new_name.clone()),
                Some(json!({
                    "name": locked.name,
                    "status": locked.status,
                    "block_count": old_draft_blocks.len(),
                })),
                Some(json!({
                    "name": new_name,
                    "status": locked.status,
                    "block_count": new_blocks.len(),
                    "has_unpublished": has_unpublished,
                })),
            )
            .await;
        }
        let updated = Self::load_page_row(&self.pool, page_id)
            .await?
            .ok_or_else(|| AppError::not_found("PAGE_NOT_FOUND", "微页面不存在"))?;
        self.page_detail(updated).await
    }

    pub async fn delete_page(
        &self,
        actor: &AdminDecorationActor,
        meta: &RequestMeta,
        page_id: i64,
    ) -> Result<Value, AppError> {
        if !actor.has_edit() {
            self.record_denied(
                actor,
                "page.delete",
                "micro_page",
                Some(page_id.to_string()),
                None,
                meta,
            )
            .await;
            return Err(error_code_for_forbidden());
        }
        let existing = Self::load_page_row(&self.pool, page_id)
            .await?
            .ok_or_else(|| AppError::not_found("PAGE_NOT_FOUND", "微页面不存在"))?;
        if existing.is_home {
            return Err(AppError::bad_request(
                "HOME_PAGE_PROTECTED",
                "内置首页不可删除",
            ));
        }
        let old_draft = extract_blocks(Some(&existing.draft_json));
        let old_published = self
            .load_published_blocks(existing.published_version_id)
            .await?;
        let old_refs = merge_refs(
            collect_block_asset_refs(&old_draft),
            collect_block_asset_refs(&old_published),
        );
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let locked = Self::load_page_row_for_update(&mut tx, page_id)
            .await?
            .ok_or_else(|| AppError::not_found("PAGE_NOT_FOUND", "微页面不存在"))?;
        if locked.is_home {
            return Err(AppError::bad_request(
                "HOME_PAGE_PROTECTED",
                "内置首页不可删除",
            ));
        }
        sqlx::query(
            "UPDATE micro_page SET deleted_at = $2, deleted_by = $3, updated_by = $3, updated_at = $2 \
             WHERE id = $1",
        )
        .bind(page_id)
        .bind(now)
        .bind(actor.operator_id)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        self.sync_page_refs_on(&mut tx, page_id, &locked.name, &old_refs, &[])
            .await?;
        if let Err(err) = tx.commit().await {
            let _ = self
                .sync_page_refs(page_id, &locked.name, &[], &old_refs)
                .await;
            return Err(Self::db_error(err));
        }
        self.cache_page_invalidate(page_id, locked.is_home).await;
        self.cache_invalidate(&[KEY_NAV]).await;
        self.record_admin_action(
            actor,
            "page.delete",
            "micro_page",
            page_id,
            Some(locked.name),
            Some(json!({ "status": locked.status, "block_count": old_draft.len() })),
            Some(json!({ "deleted": true })),
        )
        .await;
        Ok(json!({ "ok": true, "deleted": true, "page_id": page_id }))
    }

    pub async fn offline_page(
        &self,
        actor: &AdminDecorationActor,
        meta: &RequestMeta,
        page_id: i64,
    ) -> Result<PageDetail, AppError> {
        if !actor.has_publish() {
            self.record_denied(
                actor,
                "page.offline",
                "micro_page",
                Some(page_id.to_string()),
                None,
                meta,
            )
            .await;
            return Err(error_code_for_forbidden());
        }
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let locked = Self::load_page_row_for_update(&mut tx, page_id)
            .await?
            .ok_or_else(|| AppError::not_found("PAGE_NOT_FOUND", "微页面不存在"))?;
        if locked.is_home {
            return Err(AppError::bad_request(
                "HOME_PAGE_PROTECTED",
                "内置首页不可下线",
            ));
        }
        if locked.status != "published" {
            return Err(AppError::conflict(
                "PAGE_NOT_PUBLISHED",
                "仅已发布页面可以下线",
            ));
        }
        sqlx::query(
            "UPDATE micro_page SET status = 'offline', version = version + 1, \
                    updated_by = $2, updated_at = $3 WHERE id = $1",
        )
        .bind(page_id)
        .bind(actor.operator_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        self.cache_page_invalidate(page_id, locked.is_home).await;
        self.cache_invalidate(&[KEY_NAV]).await;
        self.record_admin_action(
            actor,
            "page.offline",
            "micro_page",
            page_id,
            Some(locked.name.clone()),
            Some(json!({
                "status": locked.status,
                "published_version_no": locked.published_version_no,
            })),
            Some(json!({
                "status": "offline",
                "published_version_no": locked.published_version_no,
            })),
        )
        .await;
        let updated = Self::load_page_row(&self.pool, page_id)
            .await?
            .ok_or_else(|| AppError::not_found("PAGE_NOT_FOUND", "微页面不存在"))?;
        self.page_detail(updated).await
    }

    pub async fn publish_page(
        &self,
        actor: &AdminDecorationActor,
        meta: &RequestMeta,
        page_id: i64,
        req: PagePublishRequest,
    ) -> Result<PagePublishResponse, AppError> {
        if !actor.has_publish() {
            self.record_denied(
                actor,
                "page.publish",
                "micro_page",
                Some(page_id.to_string()),
                None,
                meta,
            )
            .await;
            return Err(error_code_for_forbidden());
        }
        let op_key = normalize_op_key(req.idempotency_key.as_deref())?;
        let expected_base = match req.base_version.as_ref() {
            Some(Value::Null) | None => None,
            Some(value) => Some(parse_version_ref(value).ok_or_else(|| {
                AppError::validation("base_version", "base_version 需为版本号整数或 vN")
            })?),
        };
        let pre = Self::load_page_row(&self.pool, page_id)
            .await?
            .ok_or_else(|| AppError::not_found("PAGE_NOT_FOUND", "微页面不存在"))?;
        let pre_version_no = pre.published_version_no.unwrap_or(0);
        let now = self.now();

        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let lock_key = format!("deco:publish:{page_id}");
        let locked_ok: bool = sqlx::query_scalar(
            "SELECT pg_try_advisory_xact_lock(hashtext($1 || ':' || current_schema())::bigint)",
        )
        .bind(&lock_key)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        if !locked_ok {
            return Err(AppError::conflict(
                "PUBLISH_CONFLICT",
                "该页面正在发布或回滚，请稍后重试",
            ));
        }
        let page = Self::load_page_row_for_update(&mut tx, page_id)
            .await?
            .ok_or_else(|| AppError::not_found("PAGE_NOT_FOUND", "微页面不存在"))?;
        if let Some(op_key) = op_key.as_deref() {
            if let Some(existing) = find_version_by_op_key(&mut tx, page_id, op_key).await? {
                tx.commit().await.map_err(Self::db_error)?;
                return Ok(PagePublishResponse {
                    page_id,
                    version_id: existing.id,
                    version_no: existing.version_no,
                    block_count: existing.block_count as usize,
                    published_by: existing.published_by,
                    published_at: existing.published_at,
                    status: page.status,
                    has_unpublished: page.has_unpublished,
                    idempotent: true,
                    warnings: Vec::new(),
                });
            }
        }
        let current_version_no = page.published_version_no.unwrap_or(0);
        if let Some(expected) = expected_base {
            if expected != current_version_no {
                return Err(AppError::conflict(
                    "PUBLISH_CONFLICT",
                    "页面版本已变化，请刷新后重试",
                ));
            }
        }
        if pre_version_no != current_version_no {
            return Err(AppError::conflict(
                "PUBLISH_CONFLICT",
                "页面已被其他操作发布，请刷新后重试",
            ));
        }
        if page.status == "published" && !page.has_unpublished {
            if let Some(version_id) = page.published_version_id {
                let version = Self::load_version_by_id(&mut tx, version_id)
                    .await?
                    .ok_or_else(|| AppError::not_found("VERSION_NOT_FOUND", "当前版本不存在"))?;
                tx.commit().await.map_err(Self::db_error)?;
                return Ok(PagePublishResponse {
                    page_id,
                    version_id: version.id,
                    version_no: version.version_no,
                    block_count: version.block_count as usize,
                    published_by: version.published_by,
                    published_at: version.published_at,
                    status: page.status,
                    has_unpublished: false,
                    idempotent: true,
                    warnings: Vec::new(),
                });
            }
        }

        let draft_blocks = extract_blocks(Some(&page.draft_json));
        let old_published_blocks = match page.published_version_id {
            Some(id) => {
                let v = Self::load_version_by_id(&mut tx, id)
                    .await?
                    .ok_or_else(|| AppError::not_found("VERSION_NOT_FOUND", "当前版本不存在"))?;
                extract_blocks(Some(&v.snapshot))
            }
            None => Vec::new(),
        };
        let prepared = self
            .prepare_blocks_on(
                &mut tx,
                &draft_blocks,
                ValidationStage::Publish,
                Some(page_id),
            )
            .await?;
        let final_blocks = prepared.blocks;
        let theme = self.load_theme_row(&mut tx).await?;
        let snapshot = json!({
            "blocks": final_blocks,
            "theme_ref": {
                "theme_config_id": theme.id,
                "primary_color": theme.primary_color.trim(),
            }
        });
        let next_version_no: i32 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(version_no), 0) + 1 FROM page_version WHERE page_id = $1",
        )
        .bind(page_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let version = sqlx::query_as::<_, VersionRow>(
            "INSERT INTO page_version \
             (page_id, version_no, snapshot, block_count, published_by, published_at, op_key) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) \
             RETURNING id, page_id, version_no, snapshot, block_count, published_by, published_at, op_key",
        )
        .bind(page_id)
        .bind(next_version_no)
        .bind(&snapshot)
        .bind(final_blocks.len() as i32)
        .bind(actor.operator_id)
        .bind(now)
        .bind(op_key.as_deref())
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| {
            if Self::is_unique_violation(&err, "uk_version_no") {
                AppError::conflict("PUBLISH_CONFLICT", "版本号冲突，请重试")
            } else {
                Self::db_error(err)
            }
        })?;
        sqlx::query(
            "DELETE FROM page_version WHERE page_id = $1 AND id NOT IN (\
                 SELECT id FROM page_version WHERE page_id = $1 \
                 ORDER BY version_no DESC LIMIT $2)",
        )
        .bind(page_id)
        .bind(MAX_KEEP_VERSIONS)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let new_draft_json = Value::Array(final_blocks.clone());
        sqlx::query(
            "UPDATE micro_page SET draft_json = $2, status = 'published', published_version_id = $3, \
                    has_unpublished = FALSE, version = version + 1, published_at = $4, \
                    updated_by = $5, updated_at = $4 WHERE id = $1",
        )
        .bind(page_id)
        .bind(&new_draft_json)
        .bind(version.id)
        .bind(now)
        .bind(actor.operator_id)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        replace_page_blocks(&mut tx, page_id, &final_blocks, now).await?;
        let old_refs = merge_refs(
            collect_block_asset_refs(&draft_blocks),
            collect_block_asset_refs(&old_published_blocks),
        );
        let new_refs = collect_block_asset_refs(&final_blocks);
        self.sync_page_refs_on(&mut tx, page_id, &page.name, &old_refs, &new_refs)
            .await?;
        if let Err(err) = tx.commit().await {
            let _ = self
                .sync_page_refs(page_id, &page.name, &new_refs, &old_refs)
                .await;
            return Err(Self::db_error(err));
        }
        self.cache_page_invalidate(page_id, page.is_home).await;
        self.cache_invalidate(&[KEY_NAV]).await;
        self.record_admin_action(
            actor,
            "page.publish",
            "micro_page",
            page_id,
            Some(page.name.clone()),
            Some(json!({
                "status": page.status,
                "published_version_no": page.published_version_no,
            })),
            Some(json!({
                "status": "published",
                "version_no": version.version_no,
                "version_id": version.id,
                "block_count": final_blocks.len(),
                "has_unpublished": false,
            })),
        )
        .await;
        let warnings = self.coupon_warnings_for_blocks(&final_blocks).await;
        Ok(PagePublishResponse {
            page_id,
            version_id: version.id,
            version_no: version.version_no,
            block_count: final_blocks.len(),
            published_by: actor.operator_id,
            published_at: now,
            status: "published".to_string(),
            has_unpublished: false,
            idempotent: false,
            warnings,
        })
    }

    pub async fn rollback_page(
        &self,
        actor: &AdminDecorationActor,
        meta: &RequestMeta,
        page_id: i64,
        req: PageRollbackRequest,
    ) -> Result<PagePublishResponse, AppError> {
        if !actor.has_publish() {
            self.record_denied(
                actor,
                "page.rollback",
                "micro_page",
                Some(page_id.to_string()),
                None,
                meta,
            )
            .await;
            return Err(error_code_for_forbidden());
        }
        let op_key = normalize_op_key(req.idempotency_key.as_deref())?;
        let target_version_no = match req.version_no.as_ref() {
            Some(value) => Some(parse_version_ref(value).ok_or_else(|| {
                AppError::validation("version_no", "version_no 需为版本号整数或 vN")
            })?),
            None => None,
        };
        if target_version_no.is_none() && req.version_id.is_none() {
            return Err(AppError::validation(
                "version_no",
                "请提供要回滚的版本号或版本 ID",
            ));
        }
        let expected_base = match req.base_version.as_ref() {
            Some(Value::Null) | None => None,
            Some(value) => Some(parse_version_ref(value).ok_or_else(|| {
                AppError::validation("base_version", "base_version 需为版本号整数或 vN")
            })?),
        };
        let pre = Self::load_page_row(&self.pool, page_id)
            .await?
            .ok_or_else(|| AppError::not_found("PAGE_NOT_FOUND", "微页面不存在"))?;
        let pre_version_no = pre.published_version_no.unwrap_or(0);
        let now = self.now();

        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let lock_key = format!("deco:publish:{page_id}");
        let locked_ok: bool = sqlx::query_scalar(
            "SELECT pg_try_advisory_xact_lock(hashtext($1 || ':' || current_schema())::bigint)",
        )
        .bind(&lock_key)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        if !locked_ok {
            return Err(AppError::conflict(
                "PUBLISH_CONFLICT",
                "该页面正在发布或回滚，请稍后重试",
            ));
        }
        let page = Self::load_page_row_for_update(&mut tx, page_id)
            .await?
            .ok_or_else(|| AppError::not_found("PAGE_NOT_FOUND", "微页面不存在"))?;
        if let Some(op_key) = op_key.as_deref() {
            if let Some(existing) = find_version_by_op_key(&mut tx, page_id, op_key).await? {
                tx.commit().await.map_err(Self::db_error)?;
                return Ok(PagePublishResponse {
                    page_id,
                    version_id: existing.id,
                    version_no: existing.version_no,
                    block_count: existing.block_count as usize,
                    published_by: existing.published_by,
                    published_at: existing.published_at,
                    status: page.status,
                    has_unpublished: page.has_unpublished,
                    idempotent: true,
                    warnings: Vec::new(),
                });
            }
        }
        let current_version_no = page.published_version_no.unwrap_or(0);
        if let Some(expected) = expected_base {
            if expected != current_version_no {
                return Err(AppError::conflict(
                    "PUBLISH_CONFLICT",
                    "页面版本已变化，请刷新后重试",
                ));
            }
        }
        if pre_version_no != current_version_no {
            return Err(AppError::conflict(
                "PUBLISH_CONFLICT",
                "页面已被其他操作发布，请刷新后重试",
            ));
        }
        let target: Option<VersionRow> = if let Some(version_id) = req.version_id {
            let row = Self::load_version_by_id(&mut tx, version_id).await?;
            row.filter(|v| v.page_id == page_id)
        } else {
            let version_no = target_version_no.unwrap_or(0);
            sqlx::query_as::<_, VersionRow>(
                "SELECT id, page_id, version_no, snapshot, block_count, published_by, published_at, op_key \
                 FROM page_version WHERE page_id = $1 AND version_no = $2",
            )
            .bind(page_id)
            .bind(version_no)
            .fetch_optional(&mut *tx)
            .await
            .map_err(Self::db_error)?
        };
        let Some(target) = target else {
            return Err(AppError::not_found(
                "VERSION_NOT_FOUND",
                "目标版本不存在或已超过保留期",
            ));
        };
        if page.status == "published" && page.published_version_id == Some(target.id) {
            return Err(AppError::bad_request(
                "VERSION_IS_CURRENT",
                "目标版本即当前线上版本，无需回滚",
            ));
        }
        let target_blocks = extract_blocks(Some(&target.snapshot));
        let old_published_blocks = match page.published_version_id {
            Some(id) => {
                let v = Self::load_version_by_id(&mut tx, id)
                    .await?
                    .ok_or_else(|| AppError::not_found("VERSION_NOT_FOUND", "当前版本不存在"))?;
                extract_blocks(Some(&v.snapshot))
            }
            None => Vec::new(),
        };
        let old_draft_blocks = extract_blocks(Some(&page.draft_json));
        let theme = self.load_theme_row(&mut tx).await?;
        let snapshot = json!({
            "blocks": target_blocks,
            "theme_ref": {
                "theme_config_id": theme.id,
                "primary_color": theme.primary_color.trim(),
            }
        });
        let next_version_no: i32 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(version_no), 0) + 1 FROM page_version WHERE page_id = $1",
        )
        .bind(page_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let version = sqlx::query_as::<_, VersionRow>(
            "INSERT INTO page_version \
             (page_id, version_no, snapshot, block_count, published_by, published_at, op_key) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) \
             RETURNING id, page_id, version_no, snapshot, block_count, published_by, published_at, op_key",
        )
        .bind(page_id)
        .bind(next_version_no)
        .bind(&snapshot)
        .bind(target_blocks.len() as i32)
        .bind(actor.operator_id)
        .bind(now)
        .bind(op_key.as_deref())
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| {
            if Self::is_unique_violation(&err, "uk_version_no") {
                AppError::conflict("PUBLISH_CONFLICT", "版本号冲突，请重试")
            } else {
                Self::db_error(err)
            }
        })?;
        sqlx::query(
            "DELETE FROM page_version WHERE page_id = $1 AND id NOT IN (\
                 SELECT id FROM page_version WHERE page_id = $1 \
                 ORDER BY version_no DESC LIMIT $2)",
        )
        .bind(page_id)
        .bind(MAX_KEEP_VERSIONS)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let new_draft_json = Value::Array(target_blocks.clone());
        sqlx::query(
            "UPDATE micro_page SET draft_json = $2, status = 'published', published_version_id = $3, \
                    has_unpublished = FALSE, version = version + 1, published_at = $4, \
                    updated_by = $5, updated_at = $4 WHERE id = $1",
        )
        .bind(page_id)
        .bind(&new_draft_json)
        .bind(version.id)
        .bind(now)
        .bind(actor.operator_id)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        replace_page_blocks(&mut tx, page_id, &target_blocks, now).await?;
        // D-06-01 修复：old_refs 仅取「当前草稿 ∪ 当前线上」引用，不得并入目标版本区块；
        // 目标版本独有素材需作为 added 重新登记（并校验未软删），否则 05 计数少计、可误删线上素材。
        let old_refs = merge_refs(
            collect_block_asset_refs(&old_draft_blocks),
            collect_block_asset_refs(&old_published_blocks),
        );
        let new_refs = collect_block_asset_refs(&target_blocks);
        self.sync_page_refs_on(&mut tx, page_id, &page.name, &old_refs, &new_refs)
            .await?;
        if let Err(err) = tx.commit().await {
            let _ = self
                .sync_page_refs(page_id, &page.name, &new_refs, &old_refs)
                .await;
            return Err(Self::db_error(err));
        }
        self.cache_page_invalidate(page_id, page.is_home).await;
        self.cache_invalidate(&[KEY_NAV]).await;
        self.record_admin_action(
            actor,
            "page.rollback",
            "micro_page",
            page_id,
            Some(page.name.clone()),
            Some(json!({
                "status": page.status,
                "published_version_no": page.published_version_no,
            })),
            Some(json!({
                "status": "published",
                "version_no": version.version_no,
                "rollback_to_version_no": target.version_no,
                "block_count": target_blocks.len(),
            })),
        )
        .await;
        Ok(PagePublishResponse {
            page_id,
            version_id: version.id,
            version_no: version.version_no,
            block_count: target_blocks.len(),
            published_by: actor.operator_id,
            published_at: now,
            status: "published".to_string(),
            has_unpublished: false,
            idempotent: false,
            warnings: Vec::new(),
        })
    }

    pub async fn list_versions(&self, page_id: i64) -> Result<PageVersionListResponse, AppError> {
        let page = Self::load_page_row(&self.pool, page_id)
            .await?
            .ok_or_else(|| AppError::not_found("PAGE_NOT_FOUND", "微页面不存在"))?;
        let rows = sqlx::query_as::<_, VersionRow>(
            "SELECT id, page_id, version_no, snapshot, block_count, published_by, published_at, op_key \
             FROM page_version WHERE page_id = $1 ORDER BY version_no DESC LIMIT $2",
        )
        .bind(page_id)
        .bind(MAX_KEEP_VERSIONS)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let mut items = Vec::with_capacity(rows.len());
        for row in rows {
            let name = self.admin_name(Some(row.published_by)).await;
            items.push(PageVersionView {
                id: row.id,
                page_id: row.page_id,
                version_no: row.version_no,
                block_count: row.block_count,
                published_by: row.published_by,
                published_by_name: name,
                published_at: row.published_at,
                snapshot: row.snapshot,
                is_current: page.published_version_id == Some(row.id),
            });
        }
        Ok(PageVersionListResponse {
            page_id,
            current_version_id: page.published_version_id,
            current_version_no: page.published_version_no,
            versions: items,
        })
    }

    pub async fn preview_page(&self, page_id: i64) -> Result<PagePreviewResponse, AppError> {
        let page = Self::load_page_row(&self.pool, page_id)
            .await?
            .ok_or_else(|| AppError::not_found("PAGE_NOT_FOUND", "微页面不存在"))?;
        let draft_blocks = extract_blocks(Some(&page.draft_json));
        let normalized = normalize_blocks(&draft_blocks, ValidationStage::Draft)
            .map(|v| v.blocks)
            .unwrap_or(draft_blocks);
        let (rendered, degraded) = self.render_blocks(&normalized).await?;
        let warnings = self.coupon_warnings_for_blocks(&normalized).await;
        let unpublished = page.status != "published" || page.has_unpublished;
        let badge = if unpublished {
            "未发布"
        } else {
            "已发布"
        };
        Ok(PagePreviewResponse {
            page_id: page.id,
            name: page.name,
            status: page.status,
            is_home: page.is_home,
            unpublished,
            badge: badge.to_string(),
            published_version_id: page.published_version_id,
            published_version_no: page.published_version_no,
            empty: rendered.is_empty(),
            degraded,
            blocks: rendered,
            warnings,
        })
    }

    /// 非阻断警告：未开始 / 已结束的启用券。网关未联通或查询失败时降级为空（不影响主流程）。
    pub(crate) async fn coupon_warnings_for_blocks(
        &self,
        blocks: &[Value],
    ) -> Vec<DecorationWarning> {
        if !self.coupons.is_connected() {
            return Vec::new();
        }
        let mut ids: Vec<i64> = collect_coupon_blocks(blocks)
            .into_iter()
            .flat_map(|(_, ids)| ids)
            .collect();
        if ids.is_empty() {
            return Vec::new();
        }
        ids.sort_unstable();
        ids.dedup();
        match self.coupons.coupon_cards(&ids).await {
            Ok(cards) => {
                let cards: HashMap<i64, CouponCard> = cards
                    .into_iter()
                    .map(|card| (card.template_id, card))
                    .collect();
                build_coupon_warnings(blocks, &cards)
            }
            Err(err) => {
                tracing::warn!(error = %err, "decoration coupon warnings lookup failed");
                Vec::new()
            }
        }
    }

    // ---------------- 区块准备与引用同步 ----------------

    pub(crate) async fn prepare_blocks(
        &self,
        blocks: &[Value],
        stage: ValidationStage,
        context_page_id: Option<i64>,
    ) -> Result<PreparedBlocks, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        self.prepare_blocks_on(&mut conn, blocks, stage, context_page_id)
            .await
    }

    pub(crate) async fn prepare_blocks_on(
        &self,
        conn: &mut PgConnection,
        blocks: &[Value],
        stage: ValidationStage,
        context_page_id: Option<i64>,
    ) -> Result<PreparedBlocks, AppError> {
        let normalized = normalize_blocks(blocks, stage)?;
        let mut out_blocks = normalized.blocks;
        let asset_refs = collect_block_asset_refs(&out_blocks);
        if !asset_refs.is_empty() {
            let mut ids: Vec<i64> = asset_refs.iter().map(|(id, _)| *id).collect();
            ids.sort_unstable();
            ids.dedup();
            let map = self.resolve_assets_on(conn, &ids).await?;
            for id in &ids {
                match map.get(id) {
                    None => {
                        return Err(AppError::not_found(
                            "ASSET_NOT_FOUND",
                            format!("素材 {id} 不存在"),
                        ))
                    }
                    Some(info) if info.deleted => {
                        return Err(AppError::conflict(
                            "ASSET_DELETED",
                            format!("素材 {id} 已删除"),
                        ))
                    }
                    _ => {}
                }
            }
            enrich_asset_urls(&mut out_blocks, &map);
        }
        self.validate_block_refs_on(conn, &mut out_blocks, stage, context_page_id)
            .await?;
        Ok(PreparedBlocks { blocks: out_blocks })
    }

    async fn validate_block_refs_on(
        &self,
        conn: &mut PgConnection,
        blocks: &mut [Value],
        stage: ValidationStage,
        context_page_id: Option<i64>,
    ) -> Result<(), AppError> {
        let mut product_ids: Vec<i64> = Vec::new();
        let mut category_ids: Vec<i64> = Vec::new();
        let mut goods_category_ids: Vec<i64> = Vec::new();
        let mut goods_manual_sets: Vec<(usize, Vec<i64>)> = Vec::new();
        let mut category_block_sets: Vec<(usize, Vec<i64>)> = Vec::new();
        let mut coupon_block_sets: Vec<(usize, Vec<i64>)> = Vec::new();
        for (index, block) in blocks.iter().enumerate() {
            let block_type = block.get("type").and_then(Value::as_str).unwrap_or("");
            let Some(props) = block.get("props").and_then(Value::as_object) else {
                continue;
            };
            match block_type {
                "goods" => {
                    let mode = props
                        .get("mode")
                        .and_then(Value::as_str)
                        .unwrap_or("manual");
                    if mode == "manual" {
                        let ids: Vec<i64> = props
                            .get("product_ids")
                            .and_then(Value::as_array)
                            .map(|arr| arr.iter().filter_map(Value::as_i64).collect())
                            .unwrap_or_default();
                        product_ids.extend(ids.iter().copied());
                        goods_manual_sets.push((index, ids));
                    } else if let Some(cid) = props.get("category_id").and_then(Value::as_i64) {
                        goods_category_ids.push(cid);
                        category_ids.push(cid);
                    }
                }
                "category" => {
                    let ids: Vec<i64> = props
                        .get("items")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|item| item.get("category_id").and_then(Value::as_i64))
                                .collect()
                        })
                        .unwrap_or_default();
                    category_ids.extend(ids.iter().copied());
                    category_block_sets.push((index, ids));
                }
                "coupon" => {
                    let ids = block_coupon_ids(block);
                    if !ids.is_empty() {
                        coupon_block_sets.push((index, ids));
                    }
                }
                _ => {}
            }
        }
        if !product_ids.is_empty() {
            product_ids.sort_unstable();
            product_ids.dedup();
            let found: Vec<i64> = sqlx::query_scalar(
                "SELECT id FROM product WHERE id = ANY($1) AND deleted_at IS NULL",
            )
            .bind(&product_ids)
            .fetch_all(&mut *conn)
            .await
            .map_err(Self::db_error)?;
            let found_set: HashSet<i64> = found.into_iter().collect();
            if let Some(missing) = product_ids.iter().find(|id| !found_set.contains(id)) {
                return Err(AppError::not_found(
                    "PRODUCT_NOT_FOUND",
                    format!("商品 {missing} 不存在或已删除"),
                ));
            }
        }
        let mut category_names: HashMap<i64, String> = HashMap::new();
        if !category_ids.is_empty() {
            category_ids.sort_unstable();
            category_ids.dedup();
            let rows: Vec<(i64, String)> = sqlx::query_as(
                "SELECT id, name FROM category WHERE id = ANY($1) AND deleted_at IS NULL",
            )
            .bind(&category_ids)
            .fetch_all(&mut *conn)
            .await
            .map_err(Self::db_error)?;
            for (id, name) in rows {
                category_names.insert(id, name);
            }
            if let Some(missing) = category_ids
                .iter()
                .find(|id| !category_names.contains_key(id))
            {
                return Err(AppError::not_found(
                    "CATEGORY_NOT_FOUND",
                    format!("分类 {missing} 不存在或已删除"),
                ));
            }
        }
        for (index, ids) in &goods_manual_sets {
            if stage == ValidationStage::Publish && ids.is_empty() {
                return Err(AppError::bad_request(
                    "GOODS_EMPTY",
                    "商品区块发布时至少需要 1 个商品",
                ));
            }
            if stage == ValidationStage::Publish {
                let live: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM product WHERE id = ANY($1) AND status = 'on_sale' \
                     AND deleted_at IS NULL",
                )
                .bind(ids)
                .fetch_one(&mut *conn)
                .await
                .map_err(Self::db_error)?;
                if live == 0 {
                    return Err(AppError::bad_request(
                        "GOODS_EMPTY",
                        "商品区块没有可展示的上架商品",
                    )
                    .with_details(json!({ "block_index": index })));
                }
            }
        }
        for category_id in &goods_category_ids {
            if stage == ValidationStage::Publish {
                let live: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM product WHERE (category_id = $1 OR category_id IN (\
                        SELECT id FROM category WHERE parent_id = $1 AND deleted_at IS NULL)) \
                     AND status = 'on_sale' AND deleted_at IS NULL",
                )
                .bind(category_id)
                .fetch_one(&mut *conn)
                .await
                .map_err(Self::db_error)?;
                if live == 0 {
                    return Err(AppError::bad_request(
                        "GOODS_EMPTY",
                        "商品区块所选分类下没有可展示的上架商品",
                    ));
                }
            }
        }
        for (index, ids) in &category_block_sets {
            if stage == ValidationStage::Publish {
                let block = &mut blocks[*index];
                let has_icon = block
                    .get("props")
                    .and_then(|p| p.get("items"))
                    .and_then(Value::as_array)
                    .map(|items| {
                        items.iter().all(|item| {
                            item.get("icon_asset_id").and_then(Value::as_i64).is_some()
                                || item
                                    .get("icon_url")
                                    .and_then(Value::as_str)
                                    .map(|v| !v.trim().is_empty())
                                    .unwrap_or(false)
                        })
                    })
                    .unwrap_or(true);
                if !has_icon {
                    return Err(AppError::bad_request(
                        "ICON_REQUIRED",
                        "分类导航每一项都必须选择图标",
                    ));
                }
            }
            let _ = ids;
            // 补齐分类名称（若前端未回填）
            if let Some(props) = blocks[*index]
                .get_mut("props")
                .and_then(Value::as_object_mut)
            {
                if let Some(items) = props.get_mut("items").and_then(Value::as_array_mut) {
                    for item in items.iter_mut() {
                        let Some(cid) = item.get("category_id").and_then(Value::as_i64) else {
                            continue;
                        };
                        let need_name = item
                            .get("name")
                            .and_then(Value::as_str)
                            .map(|v| v.trim().is_empty())
                            .unwrap_or(true);
                        if need_name {
                            if let (Some(name), Some(map)) =
                                (category_names.get(&cid), item.as_object_mut())
                            {
                                map.insert("name".to_string(), json!(name));
                            }
                        }
                    }
                }
            }
        }
        // 券引用校验：不存在 / 已停用阻断（保存与发布同规则）；未开始 / 已结束仅 warning 不阻断。
        if !coupon_block_sets.is_empty() && self.coupons.is_connected() {
            let mut all_ids: Vec<i64> = coupon_block_sets
                .iter()
                .flat_map(|(_, ids)| ids.iter().copied())
                .collect();
            all_ids.sort_unstable();
            all_ids.dedup();
            let cards = self.coupons.coupon_cards(&all_ids).await?;
            let cards: HashMap<i64, CouponCard> = cards
                .into_iter()
                .map(|card| (card.template_id, card))
                .collect();
            for (index, ids) in &coupon_block_sets {
                let block = &blocks[*index];
                for id in ids {
                    match cards.get(id) {
                        None => {
                            return Err(coupon_ref_error(
                                stage,
                                *index,
                                block,
                                *id,
                                "COUPON_TEMPLATE_NOT_FOUND",
                                "不存在或已删除",
                            ))
                        }
                        Some(card) if card.status != "enabled" => {
                            return Err(coupon_ref_error(
                                stage,
                                *index,
                                block,
                                *id,
                                "COUPON_DISABLED",
                                "已停用",
                            ))
                        }
                        _ => {}
                    }
                }
            }
        }
        // 校验区块跳转链接
        for block in blocks.iter() {
            if let Some(link) = block.get("props").and_then(|p| p.get("link")) {
                self.validate_link_target_on(conn, link, stage, context_page_id, false)
                    .await?;
            }
        }
        Ok(())
    }

    pub(crate) async fn validate_link_target_on(
        &self,
        conn: &mut PgConnection,
        link: &Value,
        stage: ValidationStage,
        context_page_id: Option<i64>,
        nav_strict: bool,
    ) -> Result<(), AppError> {
        let Some(obj) = link.as_object() else {
            return Ok(());
        };
        let link_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
        let target_id = obj.get("target_id").and_then(Value::as_i64);
        match link_type {
            "page" => {
                let Some(id) = target_id else {
                    return Err(AppError::bad_request(
                        "LINK_INVALID",
                        "跳转微页面缺少目标 ID",
                    ));
                };
                let row: Option<(String, Option<DateTime<Utc>>)> =
                    sqlx::query_as("SELECT status, deleted_at FROM micro_page WHERE id = $1")
                        .bind(id)
                        .fetch_optional(&mut *conn)
                        .await
                        .map_err(Self::db_error)?;
                let Some((status, deleted_at)) = row else {
                    return Err(AppError::bad_request(
                        "LINK_INVALID",
                        "跳转目标微页面不存在",
                    ));
                };
                if deleted_at.is_some() {
                    return Err(AppError::bad_request(
                        "LINK_INVALID",
                        "跳转目标微页面已删除",
                    ));
                }
                let require_published = nav_strict || stage == ValidationStage::Publish;
                if require_published && status != "published" && context_page_id != Some(id) {
                    return Err(AppError::bad_request(
                        "LINK_INVALID",
                        "跳转目标微页面尚未发布",
                    ));
                }
            }
            "product" => {
                let Some(id) = target_id else {
                    return Err(AppError::bad_request("LINK_INVALID", "跳转商品缺少目标 ID"));
                };
                let row: Option<(String, Option<DateTime<Utc>>)> =
                    sqlx::query_as("SELECT status, deleted_at FROM product WHERE id = $1")
                        .bind(id)
                        .fetch_optional(&mut *conn)
                        .await
                        .map_err(Self::db_error)?;
                let Some((status, deleted_at)) = row else {
                    return Err(AppError::bad_request("LINK_INVALID", "跳转目标商品不存在"));
                };
                if deleted_at.is_some() {
                    return Err(AppError::bad_request("LINK_INVALID", "跳转目标商品已删除"));
                }
                if nav_strict && status != "on_sale" {
                    return Err(AppError::bad_request(
                        "LINK_INVALID",
                        "导航目标商品必须为已上架状态",
                    ));
                }
            }
            "category" => {
                let Some(id) = target_id else {
                    return Err(AppError::bad_request("LINK_INVALID", "跳转分类缺少目标 ID"));
                };
                let row: Option<(i16, Option<DateTime<Utc>>)> =
                    sqlx::query_as("SELECT status, deleted_at FROM category WHERE id = $1")
                        .bind(id)
                        .fetch_optional(&mut *conn)
                        .await
                        .map_err(Self::db_error)?;
                let Some((status, deleted_at)) = row else {
                    return Err(AppError::bad_request("LINK_INVALID", "跳转目标分类不存在"));
                };
                if deleted_at.is_some() {
                    return Err(AppError::bad_request("LINK_INVALID", "跳转目标分类已删除"));
                }
                if nav_strict && status != 1 {
                    return Err(AppError::bad_request(
                        "LINK_INVALID",
                        "导航目标分类必须为启用状态",
                    ));
                }
            }
            "coupon" | "community" | "mine" | "cart" | "path" | "product_list" => {}
            _ => {
                return Err(AppError::bad_request("LINK_INVALID", "不支持的跳转目标"));
            }
        }
        Ok(())
    }

    pub(crate) async fn sync_page_refs(
        &self,
        page_id: i64,
        page_name: &str,
        old_refs: &[(i64, String)],
        new_refs: &[(i64, String)],
    ) -> Result<(), AppError> {
        self.assets
            .sync_references(
                "decoration",
                "page",
                page_id,
                Some(trim_to(page_name, 32)),
                old_refs,
                new_refs,
            )
            .await
            .map_err(Self::map_asset_error)
    }

    pub(crate) async fn sync_page_refs_on(
        &self,
        conn: &mut PgConnection,
        page_id: i64,
        page_name: &str,
        old_refs: &[(i64, String)],
        new_refs: &[(i64, String)],
    ) -> Result<(), AppError> {
        self.sync_refs_on(
            conn,
            "decoration",
            "page",
            page_id,
            Some(trim_to(page_name, 32)),
            old_refs,
            new_refs,
        )
        .await
    }

    async fn sync_nav_refs_on(
        &self,
        conn: &mut PgConnection,
        old_refs: &[(i64, String)],
        new_refs: &[(i64, String)],
    ) -> Result<(), AppError> {
        self.sync_refs_on(
            conn,
            "decoration",
            "nav",
            1,
            Some("底部导航".to_string()),
            old_refs,
            new_refs,
        )
        .await
    }

    async fn sync_shop_refs_on(
        &self,
        conn: &mut PgConnection,
        shop_name: &str,
        old_refs: &[(i64, String)],
        new_refs: &[(i64, String)],
    ) -> Result<(), AppError> {
        self.sync_refs_on(
            conn,
            "decoration",
            "shop",
            1,
            Some(trim_to(shop_name, 32)),
            old_refs,
            new_refs,
        )
        .await
    }

    // ---------------- 底部导航 ----------------

    pub(crate) async fn load_nav_row(
        &self,
        conn: &mut sqlx::PgConnection,
        for_update: bool,
    ) -> Result<Option<NavRow>, AppError> {
        let sql = if for_update {
            "SELECT id, items, published_items, status, has_unpublished, published_at, updated_by, updated_at \
             FROM nav_config ORDER BY id LIMIT 1 FOR UPDATE"
        } else {
            "SELECT id, items, published_items, status, has_unpublished, published_at, updated_by, updated_at \
             FROM nav_config ORDER BY id LIMIT 1"
        };
        sqlx::query_as::<_, NavRow>(sql)
            .fetch_optional(conn)
            .await
            .map_err(Self::db_error)
    }

    async fn ensure_nav_row(&self) -> Result<NavRow, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        if let Some(row) = self.load_nav_row(&mut conn, false).await? {
            return Ok(row);
        }
        drop(conn);
        sqlx::query(
            "INSERT INTO nav_config (items, published_items, status, has_unpublished, updated_by) \
             VALUES ('[]'::jsonb, '[]'::jsonb, 'draft', FALSE, NULL)",
        )
        .execute(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        self.load_nav_row(&mut conn, false)
            .await?
            .ok_or_else(|| AppError::internal("底部导航配置初始化失败"))
    }

    pub async fn get_nav_admin(&self) -> Result<NavAdminResponse, AppError> {
        let row = self.ensure_nav_row().await?;
        Ok(NavAdminResponse {
            id: row.id,
            items: extract_blocks(Some(&row.items)),
            published_items: extract_blocks(Some(&row.published_items)),
            status: row.status,
            has_unpublished: row.has_unpublished,
            published_at: row.published_at,
            updated_by: row.updated_by,
            updated_at: row.updated_at,
            warnings: Vec::new(),
            idempotent: false,
        })
    }

    pub(crate) async fn prepare_nav_items(
        &self,
        raw_items: &[Value],
        stage: ValidationStage,
    ) -> Result<NormalizedNav, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        self.prepare_nav_items_on(&mut conn, raw_items, stage).await
    }

    pub(crate) async fn prepare_nav_items_on(
        &self,
        conn: &mut PgConnection,
        raw_items: &[Value],
        stage: ValidationStage,
    ) -> Result<NormalizedNav, AppError> {
        let mut normalized = normalize_nav_items(raw_items, stage)?;
        let refs = normalized.asset_refs.clone();
        if !refs.is_empty() {
            let mut ids: Vec<i64> = refs.iter().map(|(id, _)| *id).collect();
            ids.sort_unstable();
            ids.dedup();
            let map = self.resolve_assets_on(conn, &ids).await?;
            for id in &ids {
                match map.get(id) {
                    None => {
                        return Err(AppError::not_found(
                            "ASSET_NOT_FOUND",
                            format!("素材 {id} 不存在"),
                        ))
                    }
                    Some(info) if info.deleted => {
                        return Err(AppError::conflict(
                            "ASSET_DELETED",
                            format!("素材 {id} 已删除"),
                        ))
                    }
                    _ => {}
                }
            }
            for item in normalized.items.iter_mut() {
                if let Some(id) = item.get("icon_asset_id").and_then(Value::as_i64) {
                    if let Some(info) = map.get(&id) {
                        if let Some(obj) = item.as_object_mut() {
                            obj.insert("icon_url".to_string(), json!(info.url));
                        }
                    }
                }
            }
        }
        for item in &normalized.items {
            if let Some(link) = item.get("link") {
                self.validate_link_target_on(conn, link, ValidationStage::Publish, None, true)
                    .await?;
            }
        }
        Ok(normalized)
    }

    pub async fn save_nav(
        &self,
        actor: &AdminDecorationActor,
        meta: &RequestMeta,
        raw_items: &[Value],
    ) -> Result<NavAdminResponse, AppError> {
        if !actor.has_edit() {
            self.record_denied(
                actor,
                "nav.save",
                "nav_config",
                Some("1".to_string()),
                None,
                meta,
            )
            .await;
            return Err(error_code_for_forbidden());
        }
        let normalized = self
            .prepare_nav_items(raw_items, ValidationStage::Draft)
            .await?;
        let new_items = Value::Array(normalized.items.clone());
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let row = self
            .load_nav_row(&mut tx, true)
            .await?
            .ok_or_else(|| AppError::internal("底部导航配置未初始化"))?;
        let old_draft_items = extract_blocks(Some(&row.items));
        let old_published_items = extract_blocks(Some(&row.published_items));
        let has_unpublished = new_items != row.published_items || row.status != "published";
        sqlx::query(
            "UPDATE nav_config SET items = $2, has_unpublished = $3, updated_by = $4, updated_at = $5 \
             WHERE id = $1",
        )
        .bind(row.id)
        .bind(&new_items)
        .bind(has_unpublished)
        .bind(actor.operator_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let old_refs = merge_refs(
            collect_nav_asset_refs(&old_draft_items),
            collect_nav_asset_refs(&old_published_items),
        );
        let new_refs = merge_refs(
            normalized.asset_refs.clone(),
            collect_nav_asset_refs(&old_published_items),
        );
        self.sync_nav_refs_on(&mut tx, &old_refs, &new_refs).await?;
        if let Err(err) = tx.commit().await {
            let _ = sync_nav_refs(&self.assets, &new_refs, &old_refs).await;
            return Err(Self::db_error(err));
        }
        self.record_admin_action(
            actor,
            "nav.save",
            "nav_config",
            row.id,
            Some("底部导航".to_string()),
            Some(json!({
                "status": row.status,
                "has_unpublished": row.has_unpublished,
                "item_count": old_draft_items.len(),
            })),
            Some(json!({
                "status": row.status,
                "has_unpublished": has_unpublished,
                "item_count": normalized.items.len(),
            })),
        )
        .await;
        Ok(NavAdminResponse {
            id: row.id,
            items: normalized.items,
            published_items: old_published_items,
            status: row.status,
            has_unpublished,
            published_at: row.published_at,
            updated_by: Some(actor.operator_id),
            updated_at: now,
            warnings: normalized.warnings,
            idempotent: false,
        })
    }

    pub async fn publish_nav(
        &self,
        actor: &AdminDecorationActor,
        meta: &RequestMeta,
        raw_items: Option<&[Value]>,
    ) -> Result<NavAdminResponse, AppError> {
        if !actor.has_publish() {
            self.record_denied(
                actor,
                "nav.publish",
                "nav_config",
                Some("1".to_string()),
                None,
                meta,
            )
            .await;
            return Err(error_code_for_forbidden());
        }
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let row = self
            .load_nav_row(&mut tx, true)
            .await?
            .ok_or_else(|| AppError::internal("底部导航配置未初始化"))?;
        let source_items = match raw_items {
            Some(items) => items.to_vec(),
            None => extract_blocks(Some(&row.items)),
        };
        if source_items.is_empty() {
            return Err(AppError::bad_request(
                "NAV_COUNT_INVALID",
                "底部导航需为 2–5 个 tab",
            ));
        }
        let normalized = self
            .prepare_nav_items_on(&mut tx, &source_items, ValidationStage::Publish)
            .await?;
        let new_items = Value::Array(normalized.items.clone());
        let old_draft_items = extract_blocks(Some(&row.items));
        let old_published_items = extract_blocks(Some(&row.published_items));
        let old_refs = merge_refs(
            collect_nav_asset_refs(&old_draft_items),
            collect_nav_asset_refs(&old_published_items),
        );
        let new_refs = normalized.asset_refs.clone();
        let idempotent =
            row.status == "published" && row.published_items == new_items && row.items == new_items;
        if idempotent {
            tx.commit().await.map_err(Self::db_error)?;
            return Ok(NavAdminResponse {
                id: row.id,
                items: normalized.items,
                published_items: extract_blocks(Some(&new_items)),
                status: row.status,
                has_unpublished: false,
                published_at: row.published_at,
                updated_by: row.updated_by,
                updated_at: row.updated_at,
                warnings: normalized.warnings,
                idempotent: true,
            });
        }
        sqlx::query(
            "UPDATE nav_config SET items = $2, published_items = $2, status = 'published', \
                    has_unpublished = FALSE, published_at = $3, updated_by = $4, updated_at = $3 \
             WHERE id = $1",
        )
        .bind(row.id)
        .bind(&new_items)
        .bind(now)
        .bind(actor.operator_id)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        self.sync_nav_refs_on(&mut tx, &old_refs, &new_refs).await?;
        if let Err(err) = tx.commit().await {
            let _ = sync_nav_refs(&self.assets, &new_refs, &old_refs).await;
            return Err(Self::db_error(err));
        }
        self.cache_invalidate(&[KEY_NAV]).await;
        self.record_admin_action(
            actor,
            "nav.publish",
            "nav_config",
            row.id,
            Some("底部导航".to_string()),
            Some(json!({
                "status": row.status,
                "published_item_count": old_published_items.len(),
            })),
            Some(json!({
                "status": "published",
                "item_count": normalized.items.len(),
                "published_at": now,
            })),
        )
        .await;
        Ok(NavAdminResponse {
            id: row.id,
            items: normalized.items.clone(),
            published_items: normalized.items,
            status: "published".to_string(),
            has_unpublished: false,
            published_at: Some(now),
            updated_by: Some(actor.operator_id),
            updated_at: now,
            warnings: normalized.warnings,
            idempotent: false,
        })
    }

    // ---------------- 主题 ----------------

    pub(crate) async fn load_theme_row(
        &self,
        conn: &mut sqlx::PgConnection,
    ) -> Result<ThemeRow, AppError> {
        let row = sqlx::query_as::<_, ThemeRow>(
            "SELECT id, primary_color, light_color, dark_color, updated_by, updated_at \
             FROM theme_config ORDER BY id LIMIT 1",
        )
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        if let Some(row) = row {
            return Ok(row);
        }
        let (light, dark) = derive_theme_colors(DEFAULT_PRIMARY);
        let row = sqlx::query_as::<_, ThemeRow>(
            "INSERT INTO theme_config (primary_color, light_color, dark_color, updated_by) \
             VALUES ($1, $2, $3, NULL) \
             RETURNING id, primary_color, light_color, dark_color, updated_by, updated_at",
        )
        .bind(DEFAULT_PRIMARY)
        .bind(light)
        .bind(dark)
        .fetch_one(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        Ok(row)
    }

    pub(crate) fn theme_view(row: &ThemeRow) -> ThemeView {
        let ratio = contrast_ratio_with_white(row.primary_color.trim());
        let warning = (ratio < 3.0).then(|| "主色与白色对比度低于 3:1，存在可读性风险".to_string());
        ThemeView {
            id: row.id,
            primary_color: row.primary_color.trim().to_string(),
            light_color: row.light_color.trim().to_string(),
            dark_color: row.dark_color.trim().to_string(),
            contrast_ratio: (ratio * 100.0).round() / 100.0,
            contrast_warning: warning.is_some(),
            warning,
            updated_by: row.updated_by,
            updated_at: row.updated_at,
        }
    }

    pub(crate) fn theme_mp_view(row: &ThemeRow) -> MpThemeResponse {
        let ratio = contrast_ratio_with_white(row.primary_color.trim());
        let warning = (ratio < 3.0).then(|| "主色与白色对比度低于 3:1，存在可读性风险".to_string());
        MpThemeResponse {
            primary_color: row.primary_color.trim().to_string(),
            light_color: row.light_color.trim().to_string(),
            dark_color: row.dark_color.trim().to_string(),
            contrast_ratio: (ratio * 100.0).round() / 100.0,
            contrast_warning: warning.is_some(),
            warning,
            updated_at: Some(row.updated_at),
        }
    }

    pub async fn get_theme_admin(&self) -> Result<ThemeView, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let row = self.load_theme_row(&mut conn).await?;
        Ok(Self::theme_view(&row))
    }

    pub async fn save_theme(
        &self,
        actor: &AdminDecorationActor,
        meta: &RequestMeta,
        req: ThemeSaveRequest,
    ) -> Result<ThemeView, AppError> {
        if !actor.has_edit() {
            self.record_denied(
                actor,
                "theme.save",
                "theme_config",
                Some("1".to_string()),
                None,
                meta,
            )
            .await;
            return Err(error_code_for_forbidden());
        }
        let primary = normalize_hex_color(&req.primary_color)?;
        let (light, dark) = derive_theme_colors(&primary);
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let old = self.load_theme_row(&mut tx).await?;
        let updated = sqlx::query_as::<_, ThemeRow>(
            "UPDATE theme_config SET primary_color = $2, light_color = $3, dark_color = $4, \
                    updated_by = $5, updated_at = $6 WHERE id = $1 \
             RETURNING id, primary_color, light_color, dark_color, updated_by, updated_at",
        )
        .bind(old.id)
        .bind(&primary)
        .bind(&light)
        .bind(&dark)
        .bind(actor.operator_id)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        self.cache_invalidate(&[KEY_THEME]).await;
        self.record_admin_action(
            actor,
            "theme.save",
            "theme_config",
            old.id,
            Some("主题".to_string()),
            Some(json!({
                "primary_color": old.primary_color.trim(),
                "light_color": old.light_color.trim(),
                "dark_color": old.dark_color.trim(),
            })),
            Some(json!({
                "primary_color": primary,
                "light_color": light,
                "dark_color": dark,
            })),
        )
        .await;
        let view = Self::theme_view(&updated);
        Ok(view)
    }

    // ---------------- 店铺信息 ----------------

    pub(crate) async fn load_shop_row(
        &self,
        conn: &mut sqlx::PgConnection,
        for_update: bool,
    ) -> Result<Option<ShopRow>, AppError> {
        let sql = if for_update {
            "SELECT id, name, logo_asset_id, logo_url, intro, service_phone, business_hours, \
                    updated_by, updated_at FROM shop_profile ORDER BY id LIMIT 1 FOR UPDATE"
        } else {
            "SELECT id, name, logo_asset_id, logo_url, intro, service_phone, business_hours, \
                    updated_by, updated_at FROM shop_profile ORDER BY id LIMIT 1"
        };
        sqlx::query_as::<_, ShopRow>(sql)
            .fetch_optional(conn)
            .await
            .map_err(Self::db_error)
    }

    pub(crate) fn shop_view(row: &ShopRow) -> ShopView {
        ShopView {
            id: row.id,
            name: row.name.clone(),
            logo_asset_id: row.logo_asset_id,
            logo_url: row.logo_url.clone(),
            intro: row.intro.clone(),
            service_phone: row.service_phone.clone(),
            business_hours: row.business_hours.clone(),
            updated_by: row.updated_by,
            updated_at: row.updated_at,
        }
    }

    pub(crate) fn shop_mp_view(row: &ShopRow) -> MpShopResponse {
        MpShopResponse {
            name: row.name.clone(),
            logo_asset_id: row.logo_asset_id,
            logo_url: row.logo_url.clone(),
            intro: row.intro.clone(),
            service_phone: row.service_phone.clone(),
            business_hours: row.business_hours.clone(),
            updated_at: Some(row.updated_at),
        }
    }

    async fn ensure_shop_row(&self) -> Result<ShopRow, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        if let Some(row) = self.load_shop_row(&mut conn, false).await? {
            return Ok(row);
        }
        sqlx::query(
            "INSERT INTO shop_profile (name, intro, service_phone, business_hours) \
             VALUES ('HOPE 严选', '', '400-820-1188', '09:00-22:00')",
        )
        .execute(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        self.load_shop_row(&mut conn, false)
            .await?
            .ok_or_else(|| AppError::internal("店铺信息初始化失败"))
    }

    pub async fn get_shop_admin(&self) -> Result<ShopView, AppError> {
        let row = self.ensure_shop_row().await?;
        Ok(Self::shop_view(&row))
    }

    /// 品牌只读口径：读取已保存的店铺信息，不自动初始化、不依赖 decoration:read；
    /// 未配置时返回 200 与明确缺省标记（configured = false，name/logo_url = null）。
    pub async fn get_brand(&self) -> Result<BrandView, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let Some(row) = self.load_shop_row(&mut conn, false).await? else {
            return Ok(BrandView {
                configured: false,
                name: None,
                logo_url: None,
            });
        };
        let name = row.name.trim();
        let logo_url = row
            .logo_url
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string);
        Ok(BrandView {
            configured: !name.is_empty(),
            name: (!name.is_empty()).then(|| name.to_string()),
            logo_url,
        })
    }

    /// §43.3 公开品牌只读视图：读缓存 `brand:public`（原始 `BrandView`），未命中查 `get_brand` 后写缓存 60 秒。
    pub async fn get_public_brand(&self) -> Result<BrandView, AppError> {
        if let Some(cached) = self.cache_get_json::<BrandView>("brand:public").await {
            return Ok(cached);
        }
        let brand = self.get_brand().await?;
        self.cache_set_json("brand:public", &brand, 60).await;
        Ok(brand)
    }

    pub async fn update_shop(
        &self,
        actor: &AdminDecorationActor,
        meta: &RequestMeta,
        req: ShopUpdateRequest,
    ) -> Result<ShopView, AppError> {
        if !actor.has_shop_manage() {
            self.record_denied(
                actor,
                "shop.update",
                "shop_profile",
                Some("1".to_string()),
                None,
                meta,
            )
            .await;
            return Err(error_code_for_forbidden());
        }
        let _ = self.ensure_shop_row().await?;
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let old = self
            .load_shop_row(&mut tx, true)
            .await?
            .ok_or_else(|| AppError::internal("店铺信息未初始化"))?;
        let name = match req.name.as_deref() {
            Some(raw) => validate_shop_name(raw)?,
            None => old.name.clone(),
        };
        let intro = match req.intro.as_deref() {
            Some(raw) => validate_shop_intro(raw)?,
            None => old.intro.clone(),
        };
        let service_phone = match req.service_phone.as_deref() {
            Some(raw) => validate_service_phone(raw)?,
            None => old.service_phone.clone(),
        };
        let business_hours = match req.business_hours.as_deref() {
            Some(raw) => validate_business_hours(raw)?,
            None => old.business_hours.clone(),
        };
        let mut logo_asset_id = old.logo_asset_id;
        let mut logo_url = old.logo_url.clone();
        if let Some(asset_id) = req.logo_asset_id {
            if asset_id <= 0 {
                return Err(AppError::validation(
                    "logo_asset_id",
                    "logo_asset_id 需为正整数",
                ));
            }
            let map = self.resolve_assets_on(&mut tx, &[asset_id]).await?;
            let Some(info) = map.get(&asset_id) else {
                return Err(AppError::not_found(
                    "ASSET_NOT_FOUND",
                    format!("素材 {asset_id} 不存在"),
                ));
            };
            if info.deleted {
                return Err(AppError::conflict(
                    "ASSET_DELETED",
                    format!("素材 {asset_id} 已删除"),
                ));
            }
            logo_asset_id = Some(asset_id);
            logo_url = Some(info.url.clone());
        } else if let Some(raw_url) = req.logo_url.as_deref() {
            let trimmed = raw_url.trim();
            if trimmed.is_empty() {
                logo_url = None;
            } else {
                if trimmed.chars().count() > 512 || !is_safe_image_url(trimmed) {
                    return Err(AppError::validation("logo_url", "Logo URL 不合法"));
                }
                logo_url = Some(trimmed.to_string());
                if req.logo_asset_id.is_none() && old.logo_asset_id.is_none() {
                    logo_asset_id = None;
                }
            }
        }
        let now = self.now();
        let updated = sqlx::query_as::<_, ShopRow>(
            "UPDATE shop_profile SET name = $2, logo_asset_id = $3, logo_url = $4, intro = $5, \
                    service_phone = $6, business_hours = $7, updated_by = $8, updated_at = $9 \
             WHERE id = $1 \
             RETURNING id, name, logo_asset_id, logo_url, intro, service_phone, business_hours, \
                       updated_by, updated_at",
        )
        .bind(old.id)
        .bind(&name)
        .bind(logo_asset_id)
        .bind(&logo_url)
        .bind(&intro)
        .bind(&service_phone)
        .bind(&business_hours)
        .bind(actor.operator_id)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let old_refs: Vec<(i64, String)> = old
            .logo_asset_id
            .map(|id| vec![(id, "logo".to_string())])
            .unwrap_or_default();
        let new_refs: Vec<(i64, String)> = logo_asset_id
            .map(|id| vec![(id, "logo".to_string())])
            .unwrap_or_default();
        self.sync_shop_refs_on(&mut tx, &name, &old_refs, &new_refs)
            .await?;
        if let Err(err) = tx.commit().await {
            let _ = sync_shop_refs(&self.assets, &name, &new_refs, &old_refs).await;
            return Err(Self::db_error(err));
        }
        self.cache_invalidate(&[KEY_SHOP, "brand:public"]).await;
        self.record_admin_action(
            actor,
            "shop.update",
            "shop_profile",
            old.id,
            Some(name.clone()),
            Some(json!({
                "name": old.name,
                "logo_asset_id": old.logo_asset_id,
                "logo_url": old.logo_url,
                "intro": old.intro,
                "service_phone": old.service_phone,
                "business_hours": old.business_hours,
            })),
            Some(json!({
                "name": name,
                "logo_asset_id": logo_asset_id,
                "logo_url": logo_url,
                "intro": intro,
                "service_phone": service_phone,
                "business_hours": business_hours,
            })),
        )
        .await;
        Ok(Self::shop_view(&updated))
    }

    // ---------------- 小程序取数 ----------------

    pub async fn mp_get_page(&self, id_or_home: &str) -> Result<MpPageResponse, AppError> {
        let is_home_key = id_or_home.trim().eq_ignore_ascii_case("home");
        let cache_key = if is_home_key {
            KEY_PAGE_HOME.to_string()
        } else {
            let page_id: i64 = id_or_home
                .trim()
                .parse()
                .ok()
                .filter(|id| *id > 0)
                .ok_or_else(|| AppError::not_found("PAGE_NOT_FOUND", "微页面不存在"))?;
            page_cache_key(page_id)
        };
        if let Some(cached) = self.cache_get_json::<MpPageResponse>(&cache_key).await {
            return Ok(cached);
        }
        let row = if is_home_key {
            sqlx::query_as::<_, PageRow>(
                "SELECT p.id, p.name, p.status, p.is_home, p.draft_json, p.published_version_id, \
                        p.has_unpublished, p.version, p.created_by, p.updated_by, p.created_at, \
                        p.updated_at, p.published_at, p.deleted_at, p.deleted_by, \
                        v.version_no AS published_version_no \
                 FROM micro_page p LEFT JOIN page_version v ON v.id = p.published_version_id \
                 WHERE p.is_home = TRUE AND p.deleted_at IS NULL LIMIT 1",
            )
            .fetch_optional(&self.pool)
            .await
            .map_err(Self::db_error)?
            .ok_or_else(|| AppError::not_found("PAGE_NOT_FOUND", "首页不存在"))?
        } else {
            let page_id: i64 = id_or_home.trim().parse().unwrap_or(0);
            Self::load_page_row(&self.pool, page_id)
                .await?
                .ok_or_else(|| AppError::not_found("PAGE_NOT_FOUND", "微页面不存在"))?
        };
        if row.status != "published" {
            return Err(AppError::not_found(
                "PAGE_NOT_PUBLISHED",
                "页面未发布或已下线",
            ));
        }
        let Some(version_id) = row.published_version_id else {
            return Err(AppError::not_found(
                "PAGE_NOT_PUBLISHED",
                "页面未发布或已下线",
            ));
        };
        let version = sqlx::query_as::<_, VersionRow>(
            "SELECT id, page_id, version_no, snapshot, block_count, published_by, published_at, op_key \
             FROM page_version WHERE id = $1",
        )
        .bind(version_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)?
        .ok_or_else(|| AppError::not_found("PAGE_NOT_PUBLISHED", "线上版本不存在"))?;
        let source_blocks = extract_blocks(Some(&version.snapshot));
        let (blocks, degraded) = self.render_blocks(&source_blocks).await?;
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let theme_row = self.load_theme_row(&mut conn).await?;
        let theme = Self::theme_mp_view(&theme_row);
        let empty = blocks.is_empty();
        let response = MpPageResponse {
            page_id: row.id,
            name: row.name,
            version_no: version.version_no,
            published_at: version.published_at,
            is_home: row.is_home,
            blocks,
            empty,
            degraded: degraded || (empty && !source_blocks.is_empty()),
            theme,
        };
        self.cache_set_json(&cache_key, &response, DEFAULT_PAGE_CACHE_TTL)
            .await;
        Ok(response)
    }

    pub(crate) async fn render_blocks(
        &self,
        blocks: &[Value],
    ) -> Result<(Vec<Value>, bool), AppError> {
        let mut out = Vec::new();
        let mut degraded = false;
        for block in blocks {
            let block_type = block.get("type").and_then(Value::as_str).unwrap_or("");
            let props = block
                .get("props")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            match block_type {
                "banner" | "image" | "notice" => {
                    out.push(block.clone());
                }
                "richtext" => {
                    let mut cloned = block.clone();
                    if let Some(obj) = cloned.as_object_mut() {
                        if let Some(p) = obj.get_mut("props").and_then(Value::as_object_mut) {
                            let html = p
                                .get("html")
                                .and_then(Value::as_str)
                                .map(sanitize_html)
                                .unwrap_or_default();
                            p.insert("html".to_string(), json!(html));
                        }
                    }
                    out.push(cloned);
                }
                "goods" => {
                    let rendered = self.render_goods(&props).await?;
                    out.push(rendered);
                }
                "category" => {
                    let items = self.render_category_block(&props).await?;
                    let original_len = props
                        .get("items")
                        .and_then(Value::as_array)
                        .map(|v| v.len())
                        .unwrap_or(0);
                    if items.is_empty() && original_len > 0 {
                        degraded = true;
                        continue;
                    }
                    if items.len() < original_len {
                        degraded = true;
                    }
                    out.push(json!({
                        "type": "category",
                        "props": { "items": items }
                    }));
                }
                "coupon" => {
                    let ids: Vec<i64> = props
                        .get("coupon_template_ids")
                        .and_then(Value::as_array)
                        .map(|arr| arr.iter().filter_map(Value::as_i64).collect())
                        .unwrap_or_default();
                    let active: HashSet<i64> = self
                        .coupons
                        .active_coupon_ids(&ids)
                        .await
                        .unwrap_or_default();
                    let filtered: Vec<i64> =
                        ids.into_iter().filter(|id| active.contains(id)).collect();
                    if filtered.is_empty() {
                        degraded = true;
                        continue;
                    }
                    let cards: Vec<CouponCard> = self
                        .coupons
                        .coupon_cards(&filtered)
                        .await
                        .unwrap_or_default();
                    let card_map: HashMap<i64, CouponCard> = cards
                        .into_iter()
                        .map(|card| (card.template_id, card))
                        .collect();
                    let coupons: Vec<Value> = filtered
                        .iter()
                        .filter_map(|id| card_map.get(id))
                        .filter_map(|card| serde_json::to_value(card).ok())
                        .collect();
                    out.push(json!({
                        "type": "coupon",
                        "props": {
                            "coupon_template_ids": filtered,
                            "coupons": coupons
                        }
                    }));
                }
                _ => {
                    degraded = true;
                }
            }
        }
        Ok((out, degraded))
    }

    async fn render_goods(&self, props: &Map<String, Value>) -> Result<Value, AppError> {
        let mode = props
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("manual");
        let columns = props.get("columns").and_then(Value::as_i64).unwrap_or(2);
        let mut items: Vec<Value> = Vec::new();
        if mode == "manual" {
            let ids: Vec<i64> = props
                .get("product_ids")
                .and_then(Value::as_array)
                .map(|arr| arr.iter().filter_map(Value::as_i64).collect())
                .unwrap_or_default();
            if !ids.is_empty() {
                let rows: Vec<GoodsProductRow> = sqlx::query_as(
                    "SELECT id, spu_code, name, main_image_url, main_image_asset_id, \
                            price_min_cents, price_max_cents \
                     FROM product WHERE id = ANY($1) AND status = 'on_sale' AND deleted_at IS NULL",
                )
                .bind(&ids)
                .fetch_all(&self.pool)
                .await
                .map_err(Self::db_error)?;
                let mut map: HashMap<i64, GoodsProductRow> =
                    rows.into_iter().map(|r| (r.id, r)).collect();
                for id in ids.into_iter().take(MAX_GOODS) {
                    if let Some(row) = map.remove(&id) {
                        items.push(row.into_json());
                    }
                }
            }
        } else if let Some(category_id) = props.get("category_id").and_then(Value::as_i64) {
            let rows: Vec<GoodsProductRow> = sqlx::query_as(
                "SELECT id, spu_code, name, main_image_url, main_image_asset_id, \
                        price_min_cents, price_max_cents \
                 FROM product \
                 WHERE category_id IN (\
                     SELECT id FROM category WHERE id = $1 OR (parent_id = $1 AND deleted_at IS NULL)\
                 ) AND status = 'on_sale' AND deleted_at IS NULL \
                 ORDER BY published_at DESC NULLS LAST, id DESC LIMIT $2",
            )
            .bind(category_id)
            .bind(MAX_GOODS as i64)
            .fetch_all(&self.pool)
            .await
            .map_err(Self::db_error)?;
            for row in rows {
                items.push(row.into_json());
            }
        }
        Ok(json!({
            "type": "goods",
            "props": {
                "mode": mode,
                "columns": columns,
                "items": items,
            }
        }))
    }

    async fn render_category_block(
        &self,
        props: &Map<String, Value>,
    ) -> Result<Vec<Value>, AppError> {
        let raw_items = props
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let ids: Vec<i64> = raw_items
            .iter()
            .filter_map(|item| item.get("category_id").and_then(Value::as_i64))
            .collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows: Vec<(i64, String, i16)> = sqlx::query_as(
            "SELECT id, name, status FROM category WHERE id = ANY($1) AND deleted_at IS NULL",
        )
        .bind(&ids)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let map: HashMap<i64, (String, i16)> = rows
            .into_iter()
            .map(|(id, name, status)| (id, (name, status)))
            .collect();
        let mut out = Vec::new();
        for item in raw_items {
            let Some(cid) = item.get("category_id").and_then(Value::as_i64) else {
                continue;
            };
            let Some((name, status)) = map.get(&cid) else {
                continue;
            };
            if *status != 1 {
                continue;
            }
            let mut obj = Map::new();
            obj.insert("category_id".to_string(), json!(cid));
            let stored_name = item.get("name").and_then(Value::as_str).unwrap_or("");
            obj.insert(
                "name".to_string(),
                json!(if stored_name.trim().is_empty() {
                    name.clone()
                } else {
                    stored_name.to_string()
                }),
            );
            if let Some(icon_id) = item.get("icon_asset_id").and_then(Value::as_i64) {
                obj.insert("icon_asset_id".to_string(), json!(icon_id));
            }
            if let Some(icon_url) = item.get("icon_url").and_then(Value::as_str) {
                obj.insert("icon_url".to_string(), json!(icon_url));
            }
            out.push(Value::Object(obj));
        }
        Ok(out)
    }

    pub(crate) async fn default_nav_items(&self) -> Vec<Value> {
        let home_id: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM micro_page WHERE is_home = TRUE AND deleted_at IS NULL LIMIT 1",
        )
        .fetch_optional(&self.pool)
        .await
        .ok()
        .flatten();
        let mut items = Vec::new();
        if let Some(home_id) = home_id {
            items.push(json!({
                "text": "首页",
                "link": { "type": "page", "target_id": home_id },
            }));
        }
        items.push(json!({
            "text": "分类",
            "link": { "type": "category", "target_id": null },
        }));
        items.push(json!({
            "text": "社区",
            "link": { "type": "community", "target_id": null },
        }));
        items.push(json!({
            "text": "我的",
            "link": { "type": "mine", "target_id": null },
        }));
        items
    }

    async fn nav_item_target_valid(&self, item: &Value) -> bool {
        let Some(link) = item.get("link") else {
            return false;
        };
        let link_type = link.get("type").and_then(Value::as_str).unwrap_or("");
        let target_id = link.get("target_id").and_then(Value::as_i64);
        match link_type {
            "page" => {
                let Some(id) = target_id else {
                    return false;
                };
                let status: Option<(String, Option<DateTime<Utc>>)> =
                    sqlx::query_as("SELECT status, deleted_at FROM micro_page WHERE id = $1")
                        .bind(id)
                        .fetch_optional(&self.pool)
                        .await
                        .ok()
                        .flatten();
                matches!(status, Some((s, None)) if s == "published")
            }
            "product" => {
                let Some(id) = target_id else {
                    return false;
                };
                let row: Option<(String, Option<DateTime<Utc>>)> =
                    sqlx::query_as("SELECT status, deleted_at FROM product WHERE id = $1")
                        .bind(id)
                        .fetch_optional(&self.pool)
                        .await
                        .ok()
                        .flatten();
                matches!(row, Some((s, None)) if s == "on_sale")
            }
            "category" => {
                let Some(id) = target_id else {
                    return false;
                };
                let row: Option<(i16, Option<DateTime<Utc>>)> =
                    sqlx::query_as("SELECT status, deleted_at FROM category WHERE id = $1")
                        .bind(id)
                        .fetch_optional(&self.pool)
                        .await
                        .ok()
                        .flatten();
                matches!(row, Some((s, None)) if s == 1)
            }
            "community" | "mine" | "cart" | "product_list" => true,
            _ => false,
        }
    }

    pub async fn mp_get_nav(&self) -> Result<MpNavResponse, AppError> {
        if let Some(cached) = self.cache_get_json::<MpNavResponse>(KEY_NAV).await {
            return Ok(cached);
        }
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let row = self.load_nav_row(&mut conn, false).await?;
        drop(conn);
        let response = match row {
            Some(row) if row.status == "published" => {
                let items = extract_blocks(Some(&row.published_items));
                if items.is_empty() {
                    MpNavResponse {
                        items: self.default_nav_items().await,
                        fallback: true,
                        hidden_count: 0,
                        published_at: row.published_at,
                    }
                } else {
                    let total = items.len();
                    let mut visible = Vec::new();
                    for item in items {
                        if self.nav_item_target_valid(&item).await {
                            visible.push(item);
                        }
                    }
                    let hidden_count = total.saturating_sub(visible.len());
                    if visible.len() < MIN_NAV_ITEMS {
                        MpNavResponse {
                            items: self.default_nav_items().await,
                            fallback: true,
                            hidden_count,
                            published_at: row.published_at,
                        }
                    } else {
                        MpNavResponse {
                            items: visible,
                            fallback: false,
                            hidden_count,
                            published_at: row.published_at,
                        }
                    }
                }
            }
            _ => MpNavResponse {
                items: self.default_nav_items().await,
                fallback: true,
                hidden_count: 0,
                published_at: None,
            },
        };
        self.cache_set_json(KEY_NAV, &response, DEFAULT_CONFIG_CACHE_TTL)
            .await;
        Ok(response)
    }

    pub async fn mp_get_theme(&self) -> Result<MpThemeResponse, AppError> {
        if let Some(cached) = self.cache_get_json::<MpThemeResponse>(KEY_THEME).await {
            return Ok(cached);
        }
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let row = self.load_theme_row(&mut conn).await?;
        let response = Self::theme_mp_view(&row);
        self.cache_set_json(KEY_THEME, &response, DEFAULT_CONFIG_CACHE_TTL)
            .await;
        Ok(response)
    }

    pub async fn mp_get_shop(&self) -> Result<MpShopResponse, AppError> {
        if let Some(cached) = self.cache_get_json::<MpShopResponse>(KEY_SHOP).await {
            return Ok(cached);
        }
        let row = self.ensure_shop_row().await?;
        let response = Self::shop_mp_view(&row);
        self.cache_set_json(KEY_SHOP, &response, DEFAULT_CONFIG_CACHE_TTL)
            .await;
        Ok(response)
    }

    // ---------------- 内部契约读取（已发布页面原始快照） ----------------

    pub async fn internal_published_page(
        &self,
        id_or_home: &str,
    ) -> Result<InternalPageResponse, AppError> {
        let row = if id_or_home.trim().eq_ignore_ascii_case("home") {
            sqlx::query_as::<_, PageRow>(
                "SELECT p.id, p.name, p.status, p.is_home, p.draft_json, p.published_version_id, \
                        p.has_unpublished, p.version, p.created_by, p.updated_by, p.created_at, \
                        p.updated_at, p.published_at, p.deleted_at, p.deleted_by, \
                        v.version_no AS published_version_no \
                 FROM micro_page p LEFT JOIN page_version v ON v.id = p.published_version_id \
                 WHERE p.is_home = TRUE AND p.deleted_at IS NULL LIMIT 1",
            )
            .fetch_optional(&self.pool)
            .await
            .map_err(Self::db_error)?
            .ok_or_else(|| AppError::not_found("PAGE_NOT_FOUND", "首页不存在"))?
        } else {
            let page_id: i64 = id_or_home
                .trim()
                .parse()
                .ok()
                .filter(|id| *id > 0)
                .ok_or_else(|| AppError::not_found("PAGE_NOT_FOUND", "微页面不存在"))?;
            Self::load_page_row(&self.pool, page_id)
                .await?
                .ok_or_else(|| AppError::not_found("PAGE_NOT_FOUND", "微页面不存在"))?
        };
        if row.status != "published" {
            return Err(AppError::not_found(
                "PAGE_NOT_PUBLISHED",
                "页面未发布或已下线",
            ));
        }
        let Some(version_id) = row.published_version_id else {
            return Err(AppError::not_found(
                "PAGE_NOT_PUBLISHED",
                "页面未发布或已下线",
            ));
        };
        let version = sqlx::query_as::<_, VersionRow>(
            "SELECT id, page_id, version_no, snapshot, block_count, published_by, published_at, op_key \
             FROM page_version WHERE id = $1",
        )
        .bind(version_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)?
        .ok_or_else(|| AppError::not_found("PAGE_NOT_PUBLISHED", "线上版本不存在"))?;
        Ok(InternalPageResponse {
            page_id: row.id,
            name: row.name,
            is_home: row.is_home,
            status: row.status,
            version_id: version.id,
            version_no: version.version_no,
            published_at: version.published_at,
            snapshot: version.snapshot,
        })
    }
}

#[derive(Debug, Clone, FromRow)]
struct GoodsProductRow {
    id: i64,
    spu_code: Option<String>,
    name: String,
    main_image_url: Option<String>,
    main_image_asset_id: Option<i64>,
    price_min_cents: Option<i32>,
    price_max_cents: Option<i32>,
}

impl GoodsProductRow {
    fn into_json(self) -> Value {
        json!({
            "id": self.id,
            "spu_code": self.spu_code,
            "name": self.name,
            "main_image_url": self.main_image_url,
            "main_image_asset_id": self.main_image_asset_id,
            "price_min_cents": self.price_min_cents,
            "price_max_cents": self.price_max_cents,
        })
    }
}

pub(crate) fn extract_blocks(value: Option<&Value>) -> Vec<Value> {
    match value {
        Some(Value::Array(items)) => items.clone(),
        Some(Value::Object(map)) => map
            .get("blocks")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

pub(crate) fn merge_refs(
    left: Vec<(i64, String)>,
    right: Vec<(i64, String)>,
) -> Vec<(i64, String)> {
    let mut out = left;
    out.extend(right);
    out.sort();
    out.dedup();
    out
}

pub(crate) fn normalize_op_key(raw: Option<&str>) -> Result<Option<String>, AppError> {
    let Some(value) = raw.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    if value.chars().count() > MAX_OP_KEY_CHARS {
        return Err(AppError::validation(
            "idempotency_key",
            format!("idempotency_key 不能超过 {MAX_OP_KEY_CHARS} 字符"),
        ));
    }
    Ok(Some(value.to_string()))
}

pub(crate) async fn find_version_by_op_key(
    conn: &mut sqlx::PgConnection,
    page_id: i64,
    op_key: &str,
) -> Result<Option<VersionRow>, AppError> {
    sqlx::query_as::<_, VersionRow>(
        "SELECT id, page_id, version_no, snapshot, block_count, published_by, published_at, op_key \
         FROM page_version WHERE page_id = $1 AND op_key = $2",
    )
    .bind(page_id)
    .bind(op_key)
    .fetch_optional(conn)
    .await
    .map_err(DecorationService::db_error)
}

pub(crate) async fn replace_page_blocks(
    conn: &mut sqlx::PgConnection,
    page_id: i64,
    blocks: &[Value],
    now: DateTime<Utc>,
) -> Result<(), AppError> {
    sqlx::query("DELETE FROM page_block WHERE page_id = $1")
        .bind(page_id)
        .execute(&mut *conn)
        .await
        .map_err(DecorationService::db_error)?;
    for (index, block) in blocks.iter().enumerate() {
        let block_type = block
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("banner");
        let props = block.get("props").cloned().unwrap_or_else(|| json!({}));
        sqlx::query(
            "INSERT INTO page_block (page_id, type, sort, props, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $5)",
        )
        .bind(page_id)
        .bind(block_type)
        .bind(index as i32)
        .bind(&props)
        .bind(now)
        .execute(&mut *conn)
        .await
        .map_err(DecorationService::db_error)?;
    }
    Ok(())
}

fn enrich_asset_urls(blocks: &mut [Value], map: &HashMap<i64, AssetInfo>) {
    for block in blocks.iter_mut() {
        let block_type = block
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let Some(props) = block.get_mut("props").and_then(Value::as_object_mut) else {
            continue;
        };
        match block_type.as_str() {
            "banner" | "image" | "richtext" => {
                if let Some(images) = props.get_mut("images").and_then(Value::as_array_mut) {
                    for image in images.iter_mut() {
                        let Some(id) = image.get("asset_id").and_then(Value::as_i64) else {
                            continue;
                        };
                        if let Some(info) = map.get(&id) {
                            if let Some(obj) = image.as_object_mut() {
                                obj.insert("url".to_string(), json!(info.url));
                            }
                        }
                    }
                }
            }
            "category" => {
                if let Some(items) = props.get_mut("items").and_then(Value::as_array_mut) {
                    for item in items.iter_mut() {
                        let Some(id) = item.get("icon_asset_id").and_then(Value::as_i64) else {
                            continue;
                        };
                        if let Some(info) = map.get(&id) {
                            if let Some(obj) = item.as_object_mut() {
                                obj.insert("icon_url".to_string(), json!(info.url));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

async fn sync_nav_refs(
    assets: &Arc<dyn AssetGateway>,
    old_refs: &[(i64, String)],
    new_refs: &[(i64, String)],
) -> Result<(), AppError> {
    assets
        .sync_references(
            "decoration",
            "nav",
            1,
            Some("底部导航".to_string()),
            old_refs,
            new_refs,
        )
        .await
        .map_err(DecorationService::map_asset_error)
}

async fn sync_shop_refs(
    assets: &Arc<dyn AssetGateway>,
    shop_name: &str,
    old_refs: &[(i64, String)],
    new_refs: &[(i64, String)],
) -> Result<(), AppError> {
    assets
        .sync_references(
            "decoration",
            "shop",
            1,
            Some(trim_to(shop_name, 32)),
            old_refs,
            new_refs,
        )
        .await
        .map_err(DecorationService::map_asset_error)
}

fn is_safe_image_url(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    if lower.starts_with("javascript:")
        || lower.starts_with("data:")
        || lower.starts_with("vbscript:")
    {
        return false;
    }
    if lower.contains("://") {
        return lower.starts_with("http://") || lower.starts_with("https://");
    }
    value.starts_with('/')
}

fn coupon_block_ids_from_props(props: &Map<String, Value>) -> Vec<i64> {
    let Some(arr) = props
        .get("coupon_template_ids")
        .or_else(|| props.get("coupon_ids"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    for item in arr {
        let Some(id) = item.as_i64().filter(|v| *v > 0) else {
            continue;
        };
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

fn block_coupon_ids(block: &Value) -> Vec<i64> {
    block
        .get("props")
        .and_then(Value::as_object)
        .map(coupon_block_ids_from_props)
        .unwrap_or_default()
}

fn coupon_block_key(block: &Value) -> Option<String> {
    block
        .get("key")
        .or_else(|| block.get("id"))
        .and_then(|value| match value {
            Value::String(text) if !text.trim().is_empty() => Some(text.clone()),
            Value::Number(num) => Some(num.to_string()),
            _ => None,
        })
}

fn collect_coupon_blocks(blocks: &[Value]) -> Vec<(usize, Vec<i64>)> {
    blocks
        .iter()
        .enumerate()
        .filter_map(|(index, block)| {
            let block_type = block.get("type").and_then(Value::as_str).unwrap_or("");
            if block_type != "coupon" {
                return None;
            }
            let ids = block_coupon_ids(block);
            if ids.is_empty() {
                None
            } else {
                Some((index, ids))
            }
        })
        .collect()
}

fn build_coupon_warnings(
    blocks: &[Value],
    cards: &HashMap<i64, CouponCard>,
) -> Vec<DecorationWarning> {
    let mut warnings = Vec::new();
    for (index, ids) in collect_coupon_blocks(blocks) {
        for id in ids {
            let Some(card) = cards.get(&id) else {
                continue;
            };
            let code = match card.state.as_str() {
                COUPON_STATE_UPCOMING => "COUPON_NOT_STARTED",
                COUPON_STATE_ENDED => "COUPON_ENDED",
                _ => continue,
            };
            let location = coupon_block_location(index + 1, id);
            let message = if code == "COUPON_NOT_STARTED" {
                format!("{location} 尚未开始（未到生效时间）")
            } else {
                format!("{location} 已结束（已过失效时间）")
            };
            warnings.push(DecorationWarning {
                code: code.to_string(),
                message,
                block_index: index,
                block_no: index + 1,
                block_type: "coupon".to_string(),
                block_key: blocks.get(index).and_then(coupon_block_key),
                coupon_template_id: Some(id),
                location,
            });
        }
    }
    warnings
}

fn coupon_ref_error(
    stage: ValidationStage,
    block_index: usize,
    block: &Value,
    coupon_template_id: i64,
    code: &'static str,
    reason: &str,
) -> AppError {
    let block_no = block_index + 1;
    let location = coupon_block_location(block_no, coupon_template_id);
    let message = format!("{location} {reason}");
    let err = if code == "COUPON_TEMPLATE_NOT_FOUND" {
        AppError::not_found(code, message)
    } else {
        AppError::bad_request(code, message)
    };
    let mut details = json!({
        "block_index": block_index,
        "block_no": block_no,
        "block_type": "coupon",
        "coupon_template_id": coupon_template_id,
        "location": location,
        "stage": match stage {
            ValidationStage::Draft => "save",
            ValidationStage::Publish => "publish",
        },
    });
    if let Some(key) = coupon_block_key(block) {
        if let Some(obj) = details.as_object_mut() {
            obj.insert("block_key".to_string(), json!(key));
        }
    }
    err.with_field(format!("blocks[{block_index}].props.coupon_template_ids"))
        .with_details(details)
}
