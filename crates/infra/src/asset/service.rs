use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};
use rand::RngCore;
use serde_json::{json, Value};
use shop_domain::asset::*;
use shop_domain::product::{AppError, Clock, ErrorKind, OperationLogEntry, OperationLogGateway};
use sqlx::{PgConnection, PgPool, Postgres, QueryBuilder};

use super::model::*;

static ID_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone)]
enum GroupFilter {
    All,
    Ungrouped,
    Id(i64),
}

#[derive(Debug, Clone)]
struct AssetFilters {
    status: String,
    group: GroupFilter,
    keyword: Option<String>,
    ext: Option<String>,
    width: Option<i32>,
    height: Option<i32>,
}

pub struct AssetService {
    pub(crate) pool: PgPool,
    pub(crate) oss: Arc<dyn OssGateway>,
    pub(crate) operation_log: Arc<dyn OperationLogGateway>,
    pub(crate) clock: Arc<dyn Clock>,
}

impl AssetService {
    pub fn new(
        pool: PgPool,
        oss: Arc<dyn OssGateway>,
        operation_log: Arc<dyn OperationLogGateway>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            pool,
            oss,
            operation_log,
            clock,
        }
    }

    fn now(&self) -> DateTime<Utc> {
        self.clock.now()
    }

    fn db_error(err: sqlx::Error) -> AppError {
        let text = err.to_string();
        if text.contains("uk_group_name") {
            return AppError::conflict("GROUP_NAME_DUPLICATE", "分组名称已存在").with_field("name");
        }
        if text.contains("uk_asset_key") {
            return AppError::conflict("OBJECT_KEY_DUPLICATE", "对象 key 已存在");
        }
        if text.contains("uk_task_idem") {
            return AppError::conflict("IDEMPOTENCY_CONFLICT", "幂等键已被占用");
        }
        tracing::error!(error = %err, "asset database error");
        AppError::internal("数据库操作失败")
    }

    fn oss_error(err: OssError, action: &str) -> AppError {
        match err {
            OssError::NotConfigured => {
                AppError::service_unavailable("OSS_NOT_CONFIGURED", "OSS 未配置，无法完成素材操作")
            }
            OssError::NotFound(key) => {
                AppError::bad_request("ASSET_OBJECT_MISSING", format!("OSS 对象不存在: {key}"))
            }
            OssError::Remote { code, message } => {
                tracing::warn!(action, %code, %message, "oss gateway error");
                AppError::service_unavailable("OSS_UNAVAILABLE", "OSS 调用失败，请稍后重试")
            }
        }
    }

    fn ensure_oss_configured(&self) -> Result<(), AppError> {
        if self.oss.is_configured() {
            Ok(())
        } else {
            Err(AppError::service_unavailable(
                "OSS_NOT_CONFIGURED",
                "OSS 未配置，无法完成素材上传",
            ))
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn record_log(
        &self,
        operator_id: i64,
        action: &str,
        target_type: &'static str,
        target_id: i64,
        target_no: Option<String>,
        before: Option<Value>,
        after: Option<Value>,
    ) {
        let entry = OperationLogEntry {
            operator_id,
            module: "asset",
            action: action.to_string(),
            target_type,
            target_id,
            target_no,
            before,
            after,
        };
        if let Err(err) = self.operation_log.record(entry).await {
            tracing::warn!(error = %err, "asset operation log failed");
        }
    }

    pub async fn record_denied(
        &self,
        operator_id: i64,
        action: &str,
        target_type: &'static str,
        target_id: i64,
        required_permission: &str,
    ) {
        self.record_log(
            operator_id,
            &format!("{action}.denied"),
            target_type,
            target_id,
            None,
            None,
            Some(json!({ "required_permission": required_permission, "result": "forbidden" })),
        )
        .await;
    }

    fn parse_filters(query: &AssetListQuery) -> Result<(AssetFilters, u32, u32), AppError> {
        let group = parse_group_filter(query.group_id.as_deref())?;
        let ext = parse_ext_filter(query.ext.as_deref())?;
        let status = parse_status_filter(
            query.status.as_deref(),
            query.deleted,
            query.include_deleted,
        )?;
        let keyword = query
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string);
        let width = query.width.map(|value| value as i32);
        let height = query.height.map(|value| value as i32);
        let (page, size) = normalize_pagination(query.page, query.size, query.page_size, 24)?;
        Ok((
            AssetFilters {
                status,
                group,
                keyword,
                ext,
                width,
                height,
            },
            page,
            size,
        ))
    }

    fn push_filters(qb: &mut QueryBuilder<'_, Postgres>, filters: &AssetFilters) {
        match filters.status.as_str() {
            "active" => {
                qb.push(" AND a.status = 'active'");
            }
            "deleted" => {
                qb.push(" AND a.status = 'deleted'");
            }
            _ => {}
        }
        match &filters.group {
            GroupFilter::All => {}
            GroupFilter::Ungrouped => {
                qb.push(" AND a.group_id IS NULL");
            }
            GroupFilter::Id(id) => {
                qb.push(" AND a.group_id = ").push_bind(*id);
            }
        }
        if let Some(keyword) = &filters.keyword {
            let pattern = format!("%{}%", escape_like(keyword));
            qb.push(" AND a.name ILIKE ")
                .push_bind(pattern)
                .push(" ESCAPE '!'");
        }
        if let Some(ext) = &filters.ext {
            qb.push(" AND a.ext = ").push_bind(ext.clone());
        }
        if let Some(width) = filters.width {
            qb.push(" AND a.width = ").push_bind(width);
        }
        if let Some(height) = filters.height {
            qb.push(" AND a.height = ").push_bind(height);
        }
    }

    async fn fetch_asset_view(
        conn: &mut PgConnection,
        id: i64,
    ) -> Result<Option<AssetViewRow>, AppError> {
        let sql = format!(
            "SELECT {ASSET_VIEW_COLUMNS} FROM asset a \
             LEFT JOIN asset_group g ON g.id = a.group_id WHERE a.id = $1"
        );
        sqlx::query_as::<_, AssetViewRow>(&sql)
            .bind(id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(Self::db_error)
    }

    async fn fetch_references(
        conn: &mut PgConnection,
        asset_id: i64,
    ) -> Result<Vec<AssetReferenceRow>, AppError> {
        let sql = format!(
            "SELECT {REFERENCE_COLUMNS} FROM asset_reference WHERE asset_id = $1 ORDER BY id"
        );
        sqlx::query_as::<_, AssetReferenceRow>(&sql)
            .bind(asset_id)
            .fetch_all(&mut *conn)
            .await
            .map_err(Self::db_error)
    }

    async fn fetch_detail(&self, id: i64, _is_super_admin: bool) -> Result<AssetDetail, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let row = Self::fetch_asset_view(&mut conn, id)
            .await?
            .ok_or_else(|| AppError::not_found("ASSET_NOT_FOUND", "素材不存在"))?;
        let refs = Self::fetch_references(&mut conn, id).await?;
        Ok(AssetDetail {
            asset: row.to_item(),
            references: refs.iter().map(AssetReferenceView::from).collect(),
        })
    }

    async fn lock_asset(conn: &mut PgConnection, id: i64) -> Result<AssetRow, AppError> {
        let sql = format!("SELECT {ASSET_COLUMNS} FROM asset WHERE id = $1 FOR UPDATE");
        sqlx::query_as::<_, AssetRow>(&sql)
            .bind(id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(Self::db_error)?
            .ok_or_else(|| AppError::not_found("ASSET_NOT_FOUND", "素材不存在"))
    }

    async fn ensure_group_exists(conn: &mut PgConnection, group_id: i64) -> Result<(), AppError> {
        let exists: Option<i64> = sqlx::query_scalar("SELECT id FROM asset_group WHERE id = $1")
            .bind(group_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        if exists.is_none() {
            return Err(AppError::not_found("GROUP_NOT_FOUND", "素材分组不存在"));
        }
        Ok(())
    }

    async fn adjust_group_count(
        conn: &mut PgConnection,
        group_id: i64,
        delta: i64,
        now: DateTime<Utc>,
    ) -> Result<(), AppError> {
        sqlx::query(
            "UPDATE asset_group SET asset_count = GREATEST(asset_count + $2, 0), updated_at = $3 \
             WHERE id = $1",
        )
        .bind(group_id)
        .bind(delta)
        .bind(now)
        .execute(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        Ok(())
    }

    // ---------- 分组 ----------

    pub async fn list_groups(&self) -> Result<AssetGroupListResponse, AppError> {
        let sql = format!(
            "SELECT {GROUP_COLUMNS} FROM asset_group ORDER BY sort ASC, created_at DESC, id DESC"
        );
        let rows = sqlx::query_as::<_, AssetGroupRow>(&sql)
            .fetch_all(&self.pool)
            .await
            .map_err(Self::db_error)?;
        Ok(AssetGroupListResponse {
            items: rows.iter().map(AssetGroupItem::from).collect(),
        })
    }

    pub async fn create_group(
        &self,
        operator_id: i64,
        req: AssetGroupCreateRequest,
    ) -> Result<AssetGroupItem, AppError> {
        let name = validate_group_name(&req.name)?;
        let sort = req.sort.unwrap_or(0);
        let now = self.now();
        let sql = format!(
            "INSERT INTO asset_group (name, sort, asset_count, created_by, created_at, updated_at) \
             VALUES ($1, $2, 0, $3, $4, $4) RETURNING {GROUP_COLUMNS}"
        );
        let row = sqlx::query_as::<_, AssetGroupRow>(&sql)
            .bind(&name)
            .bind(sort)
            .bind(operator_id)
            .bind(now)
            .fetch_one(&self.pool)
            .await
            .map_err(Self::db_error)?;
        self.record_log(
            operator_id,
            "asset_group.create",
            "asset_group",
            row.id,
            Some(row.name.clone()),
            None,
            Some(json!({ "id": row.id, "name": row.name, "sort": row.sort })),
        )
        .await;
        Ok(AssetGroupItem::from(&row))
    }

    pub async fn update_group(
        &self,
        operator_id: i64,
        group_id: i64,
        req: AssetGroupUpdateRequest,
    ) -> Result<AssetGroupItem, AppError> {
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let sql = format!("SELECT {GROUP_COLUMNS} FROM asset_group WHERE id = $1 FOR UPDATE");
        let before = sqlx::query_as::<_, AssetGroupRow>(&sql)
            .bind(group_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(Self::db_error)?
            .ok_or_else(|| AppError::not_found("GROUP_NOT_FOUND", "素材分组不存在"))?;
        let name = match &req.name {
            Some(raw) => validate_group_name(raw)?,
            None => before.name.clone(),
        };
        let sort = req.sort.unwrap_or(before.sort);
        if name != before.name {
            let duplicate: Option<i64> =
                sqlx::query_scalar("SELECT id FROM asset_group WHERE name = $1 AND id <> $2")
                    .bind(&name)
                    .bind(group_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(Self::db_error)?;
            if duplicate.is_some() {
                return Err(
                    AppError::conflict("GROUP_NAME_DUPLICATE", "分组名称已存在").with_field("name")
                );
            }
        }
        let now = self.now();
        let sql = format!(
            "UPDATE asset_group SET name = $2, sort = $3, updated_at = $4 WHERE id = $1 \
             RETURNING {GROUP_COLUMNS}"
        );
        let updated = sqlx::query_as::<_, AssetGroupRow>(&sql)
            .bind(group_id)
            .bind(&name)
            .bind(sort)
            .bind(now)
            .fetch_one(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        self.record_log(
            operator_id,
            "asset_group.update",
            "asset_group",
            group_id,
            Some(updated.name.clone()),
            Some(json!({ "id": before.id, "name": before.name, "sort": before.sort })),
            Some(json!({ "id": updated.id, "name": updated.name, "sort": updated.sort })),
        )
        .await;
        Ok(AssetGroupItem::from(&updated))
    }

    pub async fn delete_group(&self, operator_id: i64, group_id: i64) -> Result<(), AppError> {
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let sql = format!("SELECT {GROUP_COLUMNS} FROM asset_group WHERE id = $1 FOR UPDATE");
        let before = sqlx::query_as::<_, AssetGroupRow>(&sql)
            .bind(group_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(Self::db_error)?
            .ok_or_else(|| AppError::not_found("GROUP_NOT_FOUND", "素材分组不存在"))?;
        let active_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM asset WHERE group_id = $1 AND status = 'active'",
        )
        .bind(group_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        if active_count > 0 {
            return Err(
                AppError::conflict("GROUP_NOT_EMPTY", "分组内仍有素材，仅空分组可删除")
                    .with_details(json!({ "asset_count": active_count })),
            );
        }
        sqlx::query("DELETE FROM asset_group WHERE id = $1")
            .bind(group_id)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        self.record_log(
            operator_id,
            "asset_group.delete",
            "asset_group",
            group_id,
            Some(before.name.clone()),
            Some(json!({ "id": before.id, "name": before.name, "sort": before.sort })),
            None,
        )
        .await;
        Ok(())
    }

    // ---------- 素材查询 ----------

    pub async fn list_assets(&self, query: AssetListQuery) -> Result<AssetListResponse, AppError> {
        let (filters, page, size) = Self::parse_filters(&query)?;
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let mut count_qb =
            QueryBuilder::<Postgres>::new("SELECT COUNT(*) FROM asset a WHERE 1 = 1");
        Self::push_filters(&mut count_qb, &filters);
        let total: i64 = count_qb
            .build_query_scalar()
            .fetch_one(&mut *conn)
            .await
            .map_err(Self::db_error)?;

        let mut qb = QueryBuilder::<Postgres>::new(format!(
            "SELECT {ASSET_VIEW_COLUMNS} FROM asset a \
             LEFT JOIN asset_group g ON g.id = a.group_id WHERE 1 = 1"
        ));
        Self::push_filters(&mut qb, &filters);
        qb.push(" ORDER BY a.created_at DESC, a.id DESC LIMIT ")
            .push_bind(i64::from(size))
            .push(" OFFSET ")
            .push_bind(i64::from(page - 1) * i64::from(size));
        let rows = qb
            .build_query_as::<AssetViewRow>()
            .fetch_all(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        let items: Vec<AssetItem> = rows.iter().map(AssetViewRow::to_item).collect();
        let has_more = i64::from(page) * i64::from(size) < total;
        Ok(AssetListResponse {
            items,
            total,
            page,
            size,
            has_more,
        })
    }

    pub async fn get_asset(
        &self,
        asset_id: i64,
        is_super_admin: bool,
    ) -> Result<AssetDetail, AppError> {
        self.fetch_detail(asset_id, is_super_admin).await
    }

    // ---------- 上传 ----------

    fn validate_idempotency_key(raw: &str) -> Result<String, AppError> {
        let key = raw.trim();
        if key.is_empty() || key.chars().count() > 64 {
            return Err(AppError::validation(
                "idempotency_key",
                "幂等键必填且不超过 64 字符",
            ));
        }
        if !key
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | ':'))
        {
            return Err(AppError::validation(
                "idempotency_key",
                "幂等键仅支持字母、数字与 - _ . :",
            ));
        }
        Ok(key.to_string())
    }

    fn generate_idempotency_key(now: DateTime<Utc>, operator_id: i64) -> String {
        let seq = ID_SEQ.fetch_add(1, Ordering::Relaxed);
        format!("upl-{}-{}-{}", now.timestamp_millis(), operator_id, seq)
    }

    /// C-1：128-bit OsRng 随机 hex 对象 key（`assets/v2/{32 hex}.{ext}`），不含时间与序列号；
    /// 历史 `assets/YYYY/MM/...` key 不改名、不迁移，继续可读。
    fn generate_object_key(ext: &str) -> String {
        let mut random = [0u8; 16];
        rand::rngs::OsRng.fill_bytes(&mut random);
        format!("assets/v2/{}.{}", hex::encode(random), ext)
    }

    async fn lock_upload_account(
        conn: &mut PgConnection,
        operator_id: i64,
    ) -> Result<(), AppError> {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1)::bigint)")
            .bind(format!("asset:upload:{operator_id}"))
            .execute(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        Ok(())
    }

    async fn issue_tickets(
        &self,
        operator_id: i64,
        items: Vec<(PreparedUpload, Option<String>)>,
    ) -> Result<Vec<UploadTicket>, AppError> {
        self.ensure_oss_configured()?;
        let now = self.now();
        let expires_at = now + Duration::seconds(TICKET_TTL_SECS);
        let active_since = now - Duration::seconds(TICKET_TTL_SECS);
        let mut prepared = Vec::with_capacity(items.len());
        let mut keys = Vec::with_capacity(items.len());
        let mut seen_keys = HashSet::new();
        for (meta, idempotency_key) in items {
            let key = match idempotency_key {
                Some(raw) => Self::validate_idempotency_key(&raw)?,
                None => Self::generate_idempotency_key(now, operator_id),
            };
            if !seen_keys.insert(key.clone()) {
                return Err(AppError::validation(
                    "idempotency_key",
                    "同一批上传内幂等键不能重复",
                ));
            }
            keys.push(key.clone());
            prepared.push((meta, key));
        }

        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        // 同账号凭据签发串行化，避免先查后插的并发绕过（D1）。
        Self::lock_upload_account(&mut tx, operator_id).await?;
        let pending: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM upload_task \
             WHERE created_by = $1 AND status = 'pending' AND updated_at > $2",
        )
        .bind(operator_id)
        .bind(active_since)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let sql = format!(
            "SELECT {TASK_COLUMNS} FROM upload_task \
             WHERE idempotency_key = ANY($1) ORDER BY id FOR UPDATE"
        );
        let existing_rows = sqlx::query_as::<_, UploadTaskRow>(&sql)
            .bind(&keys)
            .fetch_all(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        let existing_map: HashMap<String, UploadTaskRow> = existing_rows
            .into_iter()
            .map(|task| (task.idempotency_key.clone(), task))
            .collect();

        let mut required_new: i64 = 0;
        for (meta, key) in &prepared {
            if let Some(task) = existing_map.get(key) {
                if task.created_by != operator_id {
                    return Err(AppError::conflict(
                        "IDEMPOTENCY_CONFLICT",
                        "幂等键已被其他账号占用",
                    ));
                }
                let task_kind = kind_from_object_key(&task.object_key).ok_or_else(|| {
                    AppError::conflict("IDEMPOTENCY_CONFLICT", "幂等键对应的对象格式不一致")
                })?;
                if task_kind.ext != meta.ext {
                    return Err(AppError::conflict(
                        "IDEMPOTENCY_CONFLICT",
                        "幂等键对应的文件格式不一致",
                    ));
                }
                let active_pending = task.status == "pending" && task.updated_at > active_since;
                if task.status != "success" && !active_pending {
                    required_new += 1;
                }
            } else {
                required_new += 1;
            }
        }
        let remaining = (MAX_CONCURRENT_UPLOADS as i64 - pending).max(0);
        if required_new > remaining {
            return Err(AppError::too_many_requests(
                "UPLOAD_CONCURRENCY_LIMIT",
                format!(
                    "单账号最多同时进行 {MAX_CONCURRENT_UPLOADS} 个上传，当前剩余额度 {remaining}"
                ),
            )
            .with_details(json!({
                "limit": MAX_CONCURRENT_UPLOADS,
                "pending": pending,
                "remaining": remaining,
                "requested": required_new
            })));
        }

        let mut tickets = Vec::with_capacity(prepared.len());
        for (meta, key) in prepared {
            let object_key = if let Some(task) = existing_map.get(&key) {
                if task.status != "success" {
                    sqlx::query(
                        "UPDATE upload_task SET status = 'pending', error_code = NULL, \
                         file_name = $2, updated_at = $3 WHERE id = $1",
                    )
                    .bind(task.id)
                    .bind(&meta.filename)
                    .bind(now)
                    .execute(&mut *tx)
                    .await
                    .map_err(Self::db_error)?;
                }
                task.object_key.clone()
            } else {
                let object_key = Self::generate_object_key(meta.ext);
                sqlx::query(
                    "INSERT INTO upload_task (idempotency_key, object_key, file_name, status, \
                     error_code, asset_id, created_by, created_at, updated_at) \
                     VALUES ($1, $2, $3, 'pending', NULL, NULL, $4, $5, $5)",
                )
                .bind(&key)
                .bind(&object_key)
                .bind(&meta.filename)
                .bind(operator_id)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(Self::db_error)?;
                object_key
            };
            let signed = self
                .oss
                .presign_post(&object_key, meta.mime, expires_at)
                .await
                .map_err(|err| Self::oss_error(err, "生成上传凭据"))?;
            tickets.push(UploadTicket {
                idempotency_key: key,
                object_key,
                method: "POST".to_string(),
                upload_url: signed.upload_url,
                headers: signed.headers,
                expires_at: signed.expires_at,
                max_bytes: MAX_UPLOAD_BYTES,
            });
        }
        tx.commit().await.map_err(Self::db_error)?;
        Ok(tickets)
    }

    pub async fn upload_ticket(
        &self,
        operator_id: i64,
        req: UploadTicketRequest,
    ) -> Result<UploadTicket, AppError> {
        let meta = validate_upload_meta(&req.filename, req.size_bytes, req.mime.as_deref())?;
        let mut tickets = self
            .issue_tickets(operator_id, vec![(meta, req.idempotency_key)])
            .await?;
        Ok(tickets.remove(0))
    }

    pub async fn upload_tickets(
        &self,
        operator_id: i64,
        req: BatchUploadTicketRequest,
    ) -> Result<BatchUploadTicketResponse, AppError> {
        if req.files.is_empty() {
            return Err(AppError::validation("files", "请至少选择一个文件"));
        }
        if req.files.len() > MAX_BATCH_UPLOAD {
            return Err(AppError::bad_request(
                "BATCH_LIMIT",
                format!("单批上传最多 {MAX_BATCH_UPLOAD} 张，整批不处理"),
            )
            .with_field("files")
            .with_details(json!({ "limit": MAX_BATCH_UPLOAD, "count": req.files.len() })));
        }
        let mut metas = Vec::with_capacity(req.files.len());
        for file in req.files {
            let meta = validate_upload_meta(&file.filename, file.size_bytes, file.mime.as_deref())?;
            metas.push((meta, file.idempotency_key));
        }
        let tickets = self.issue_tickets(operator_id, metas).await?;
        Ok(BatchUploadTicketResponse { tickets })
    }

    async fn mark_task_failed(&self, idempotency_key: &str, error_code: &str) {
        let now = self.now();
        if let Err(err) = sqlx::query(
            "UPDATE upload_task SET status = 'failed', error_code = $2, updated_at = $3 \
             WHERE idempotency_key = $1 AND status <> 'success'",
        )
        .bind(idempotency_key)
        .bind(error_code)
        .bind(now)
        .execute(&self.pool)
        .await
        {
            tracing::warn!(error = %err, "mark upload task failed error");
        }
    }

    fn default_asset_name(file_name: &str, object_key: &str) -> String {
        let candidate = if !file_name.trim().is_empty() {
            file_name.trim()
        } else {
            object_key.rsplit('/').next().unwrap_or("素材")
        };
        candidate.chars().take(MAX_ASSET_NAME_CHARS).collect()
    }

    pub async fn complete_upload(
        &self,
        operator_id: i64,
        req: UploadCompleteRequest,
    ) -> Result<AssetDetail, AppError> {
        let idempotency_key = Self::validate_idempotency_key(&req.idempotency_key)?;
        let object_key = req.object_key.trim().to_string();
        if object_key.is_empty() || object_key.chars().count() > 255 {
            return Err(AppError::validation(
                "object_key",
                "object_key 必填且不超过 255 字符",
            ));
        }
        let width = req
            .width
            .filter(|value| *value > 0 && *value <= 100_000)
            .ok_or_else(|| AppError::validation("width", "图片宽度需为正整数"))?;
        let height = req
            .height
            .filter(|value| *value > 0 && *value <= 100_000)
            .ok_or_else(|| AppError::validation("height", "图片高度需为正整数"))?;

        let sql = format!("SELECT {TASK_COLUMNS} FROM upload_task WHERE idempotency_key = $1");
        let task = sqlx::query_as::<_, UploadTaskRow>(&sql)
            .bind(&idempotency_key)
            .fetch_optional(&self.pool)
            .await
            .map_err(Self::db_error)?
            .ok_or_else(|| AppError::not_found("UPLOAD_TASK_NOT_FOUND", "上传任务不存在"))?;
        if task.created_by != operator_id {
            return Err(AppError::new(
                ErrorKind::Forbidden,
                "FORBIDDEN",
                "无权完成他人上传任务",
            ));
        }
        if task.object_key != object_key {
            return Err(AppError::validation(
                "object_key",
                "object_key 与上传凭据不一致",
            ));
        }
        if task.status == "success" {
            if let Some(asset_id) = task.asset_id {
                return self.fetch_detail(asset_id, true).await;
            }
        }
        self.ensure_oss_configured()?;

        let head = match self.oss.head_object(&object_key).await {
            Ok(Some(head)) => head,
            Ok(None) => {
                self.mark_task_failed(&idempotency_key, "ASSET_OBJECT_MISSING")
                    .await;
                return Err(AppError::bad_request(
                    "ASSET_OBJECT_MISSING",
                    "OSS 中未找到已上传对象",
                ));
            }
            Err(err) => return Err(Self::oss_error(err, "校验上传对象")),
        };
        if head.content_length > MAX_UPLOAD_BYTES {
            self.mark_task_failed(&idempotency_key, "ASSET_TOO_LARGE")
                .await;
            return Err(AppError::payload_too_large(
                "ASSET_TOO_LARGE",
                "单张图片不能超过 5MB",
            ));
        }
        let prefix = match self.oss.read_prefix(&object_key, DECODE_PREFIX_BYTES).await {
            Ok(Some(prefix)) => prefix,
            Ok(None) => {
                self.mark_task_failed(&idempotency_key, "ASSET_OBJECT_MISSING")
                    .await;
                return Err(AppError::bad_request(
                    "ASSET_OBJECT_MISSING",
                    "OSS 中未找到已上传对象",
                ));
            }
            Err(err) => return Err(Self::oss_error(err, "读取上传对象")),
        };
        let (kind, mime, (actual_width, actual_height)) = match validate_completed_object(
            &object_key,
            head.content_length,
            head.content_type.as_deref(),
            &prefix,
        ) {
            Ok(result) => result,
            Err(err) => {
                self.mark_task_failed(&idempotency_key, &err.code).await;
                return Err(err);
            }
        };
        if actual_width != width || actual_height != height {
            self.mark_task_failed(&idempotency_key, "ASSET_DIMENSION_MISMATCH")
                .await;
            return Err(AppError::bad_request(
                "ASSET_DIMENSION_MISMATCH",
                "上报宽高与图片实际宽高不一致",
            )
            .with_field("width")
            .with_details(json!({
                "reported": { "width": width, "height": height },
                "actual": { "width": actual_width, "height": actual_height }
            })));
        }
        let name = match &req.name {
            Some(raw) => validate_asset_name(raw)?,
            None => Self::default_asset_name(&task.file_name, &object_key),
        };
        let url = self.oss.public_url(&object_key);
        let now = self.now();

        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let lock_sql =
            format!("SELECT {TASK_COLUMNS} FROM upload_task WHERE idempotency_key = $1 FOR UPDATE");
        let locked = sqlx::query_as::<_, UploadTaskRow>(&lock_sql)
            .bind(&idempotency_key)
            .fetch_one(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        if locked.status == "success" {
            if let Some(asset_id) = locked.asset_id {
                drop(tx);
                return self.fetch_detail(asset_id, true).await;
            }
        }
        if locked.object_key != object_key {
            return Err(AppError::validation(
                "object_key",
                "object_key 与上传凭据不一致",
            ));
        }
        if let Some(group_id) = req.group_id {
            Self::ensure_group_exists(&mut tx, group_id).await?;
        }
        let inserted: (i64, DateTime<Utc>) = sqlx::query_as(
            "INSERT INTO asset (group_id, name, object_key, url, mime, ext, bytes, width, height, \
             ref_count, uploaded_by, status, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 0, $10, 'active', $11, $11) \
             RETURNING id, created_at",
        )
        .bind(req.group_id)
        .bind(&name)
        .bind(&object_key)
        .bind(&url)
        .bind(&mime)
        .bind(kind.ext)
        .bind(head.content_length as i32)
        .bind(actual_width as i32)
        .bind(actual_height as i32)
        .bind(operator_id)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let asset_id = inserted.0;
        if let Some(group_id) = req.group_id {
            Self::adjust_group_count(&mut tx, group_id, 1, now).await?;
        }
        sqlx::query(
            "UPDATE upload_task SET status = 'success', error_code = NULL, asset_id = $2, \
             updated_at = $3 WHERE id = $1",
        )
        .bind(locked.id)
        .bind(asset_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;

        self.record_log(
            operator_id,
            "asset.upload",
            "asset",
            asset_id,
            Some(name.clone()),
            None,
            Some(json!({
                "id": asset_id,
                "name": name,
                "object_key": object_key,
                "url": url,
                "mime": mime,
                "ext": kind.ext,
                "bytes": head.content_length,
                "width": actual_width,
                "height": actual_height,
                "group_id": req.group_id,
                "size_warning": size_warning(actual_width as i32, actual_height as i32),
            })),
        )
        .await;
        self.fetch_detail(asset_id, true).await
    }

    // ---------- 编辑、移动、删除 ----------

    pub async fn update_asset(
        &self,
        operator_id: i64,
        asset_id: i64,
        req: AssetUpdateRequest,
    ) -> Result<AssetDetail, AppError> {
        if req.url.is_some() || req.object_key.is_some() || req.replace_url.is_some() {
            return Err(AppError::bad_request(
                "ASSET_REPLACE_UNSUPPORTED",
                "不支持替换被引用素材，请由业务方重新选择并重建引用",
            ));
        }
        if req.name.is_none() && req.group_id.is_none() {
            return Err(AppError::validation("name", "请提供名称或分组"));
        }
        let new_name = match &req.name {
            Some(raw) => Some(validate_asset_name(raw)?),
            None => None,
        };
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let before = Self::lock_asset(&mut tx, asset_id).await?;
        if before.status == "deleted" {
            return Err(AppError::conflict("ASSET_DELETED", "素材已删除"));
        }
        let group_id = match req.group_id {
            None => before.group_id,
            Some(None) => None,
            Some(Some(group_id)) => {
                Self::ensure_group_exists(&mut tx, group_id).await?;
                Some(group_id)
            }
        };
        let name = new_name.unwrap_or_else(|| before.name.clone());
        sqlx::query("UPDATE asset SET name = $2, group_id = $3, updated_at = $4 WHERE id = $1")
            .bind(asset_id)
            .bind(&name)
            .bind(group_id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        if group_id != before.group_id {
            if let Some(old_group) = before.group_id {
                Self::adjust_group_count(&mut tx, old_group, -1, now).await?;
            }
            if let Some(new_group) = group_id {
                Self::adjust_group_count(&mut tx, new_group, 1, now).await?;
            }
        }
        tx.commit().await.map_err(Self::db_error)?;
        self.record_log(
            operator_id,
            "asset.update",
            "asset",
            asset_id,
            Some(name.clone()),
            Some(json!({
                "id": before.id,
                "name": before.name,
                "group_id": before.group_id,
                "ref_count": before.ref_count,
            })),
            Some(json!({
                "id": asset_id,
                "name": name,
                "group_id": group_id,
                "ref_count": before.ref_count,
            })),
        )
        .await;
        self.fetch_detail(asset_id, true).await
    }

    pub async fn move_assets(
        &self,
        operator_id: i64,
        req: AssetMoveRequest,
    ) -> Result<AssetMoveResponse, AppError> {
        if req.ids.is_empty() {
            return Err(AppError::validation("ids", "请选择要移动的素材"));
        }
        let mut ids = req.ids.clone();
        ids.sort_unstable();
        ids.dedup();
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        if let Some(group_id) = req.group_id {
            Self::ensure_group_exists(&mut tx, group_id).await?;
        }
        let sql =
            format!("SELECT {ASSET_COLUMNS} FROM asset WHERE id = ANY($1) ORDER BY id FOR UPDATE");
        let rows = sqlx::query_as::<_, AssetRow>(&sql)
            .bind(&ids)
            .fetch_all(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        if rows.len() != ids.len() {
            return Err(AppError::not_found("ASSET_NOT_FOUND", "素材不存在"));
        }
        if rows.iter().any(|row| row.status == "deleted") {
            return Err(AppError::conflict("ASSET_DELETED", "素材已删除"));
        }
        let mut group_changes: HashMap<i64, i64> = HashMap::new();
        let mut changed_ids = Vec::new();
        for row in &rows {
            if row.group_id != req.group_id {
                changed_ids.push(row.id);
                if let Some(old_group) = row.group_id {
                    *group_changes.entry(old_group).or_default() -= 1;
                }
            }
        }
        if let Some(new_group) = req.group_id {
            if !changed_ids.is_empty() {
                *group_changes.entry(new_group).or_default() += changed_ids.len() as i64;
            }
        }
        for (group_id, delta) in group_changes {
            Self::adjust_group_count(&mut tx, group_id, delta, now).await?;
        }
        if !changed_ids.is_empty() {
            sqlx::query(
                "UPDATE asset SET group_id = $2, updated_at = $3 WHERE id = ANY($1) AND status = 'active'",
            )
            .bind(&changed_ids)
            .bind(req.group_id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        }
        tx.commit().await.map_err(Self::db_error)?;
        self.record_log(
            operator_id,
            "asset.move",
            "asset",
            0,
            Some(format!("{} 个素材", changed_ids.len())),
            Some(json!({
                "ids": ids,
                "groups": rows.iter().map(|row| (row.id, row.group_id)).collect::<Vec<_>>(),
            })),
            Some(json!({
                "ids": changed_ids,
                "group_id": req.group_id,
                "moved": changed_ids.len(),
            })),
        )
        .await;
        Ok(AssetMoveResponse {
            moved: changed_ids.len(),
            ids: ids.clone(),
            group_id: req.group_id,
        })
    }

    pub async fn delete_asset(
        &self,
        operator_id: i64,
        asset_id: i64,
    ) -> Result<AssetDeleteResponse, AppError> {
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let before = Self::lock_asset(&mut tx, asset_id).await?;
        if before.status == "deleted" {
            return Err(AppError::not_found("ASSET_NOT_FOUND", "素材不存在"));
        }
        let refs = Self::fetch_references(&mut tx, asset_id).await?;
        if before.ref_count > 0 || !refs.is_empty() {
            let ref_views: Vec<AssetReferenceView> =
                refs.iter().map(AssetReferenceView::from).collect();
            return Err(AppError::conflict("ASSET_IN_USE", "素材已被引用，无法删除")
                .with_details(json!({ "references": ref_views, "ref_count": refs.len() })));
        }
        sqlx::query(
            "UPDATE asset SET status = 'deleted', deleted_at = $2, deleted_by = $3, \
             updated_at = $2 WHERE id = $1",
        )
        .bind(asset_id)
        .bind(now)
        .bind(operator_id)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        if let Some(group_id) = before.group_id {
            Self::adjust_group_count(&mut tx, group_id, -1, now).await?;
        }
        tx.commit().await.map_err(Self::db_error)?;
        self.record_log(
            operator_id,
            "asset.delete",
            "asset",
            asset_id,
            Some(before.name.clone()),
            Some(json!({
                "id": before.id,
                "name": before.name,
                "status": before.status,
                "group_id": before.group_id,
            })),
            Some(json!({
                "id": asset_id,
                "name": before.name,
                "status": "deleted",
                "deleted_at": now,
                "deleted_by": operator_id,
            })),
        )
        .await;
        Ok(AssetDeleteResponse {
            id: asset_id,
            deleted: true,
            deleted_at: Some(now),
        })
    }

    pub async fn batch_delete_assets(
        &self,
        operator_id: i64,
        req: BatchDeleteRequest,
    ) -> Result<BatchDeleteResponse, AppError> {
        if req.ids.is_empty() {
            return Err(AppError::validation("ids", "请选择要删除的素材"));
        }
        let mut ids = req.ids.clone();
        ids.sort_unstable();
        ids.dedup();
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let sql = format!(
            "SELECT {ASSET_COLUMNS} FROM asset WHERE id = ANY($1) AND status = 'active' ORDER BY id FOR UPDATE"
        );
        let rows = sqlx::query_as::<_, AssetRow>(&sql)
            .bind(&ids)
            .fetch_all(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        if rows.len() != ids.len() {
            return Err(AppError::not_found("ASSET_NOT_FOUND", "素材不存在或已删除"));
        }
        let mut blocked = Vec::new();
        for row in &rows {
            let refs = Self::fetch_references(&mut tx, row.id).await?;
            if row.ref_count > 0 || !refs.is_empty() {
                blocked.push(json!({
                    "asset_id": row.id,
                    "name": row.name,
                    "references": refs.iter().map(AssetReferenceView::from).collect::<Vec<_>>(),
                }));
            }
        }
        if !blocked.is_empty() {
            return Err(
                AppError::conflict("ASSET_IN_USE", "部分素材已被引用，批量删除已取消")
                    .with_details(json!({ "assets": blocked })),
            );
        }
        let mut group_changes: HashMap<i64, i64> = HashMap::new();
        for row in &rows {
            if let Some(group_id) = row.group_id {
                *group_changes.entry(group_id).or_default() -= 1;
            }
        }
        for (group_id, delta) in group_changes {
            Self::adjust_group_count(&mut tx, group_id, delta, now).await?;
        }
        sqlx::query(
            "UPDATE asset SET status = 'deleted', deleted_at = $2, deleted_by = $3, \
             updated_at = $2 WHERE id = ANY($1) AND status = 'active'",
        )
        .bind(&ids)
        .bind(now)
        .bind(operator_id)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        self.record_log(
            operator_id,
            "asset.delete",
            "asset",
            0,
            Some(format!("{} 个素材", ids.len())),
            None,
            Some(json!({ "ids": ids, "status": "deleted", "deleted_at": now })),
        )
        .await;
        Ok(BatchDeleteResponse {
            deleted: ids.len(),
            ids,
        })
    }

    pub async fn restore_asset(&self, _asset_id: i64) -> Result<(), AppError> {
        Err(AppError::not_found(
            "ASSET_RESTORE_DISABLED",
            "本期不提供素材恢复，数据保留 30 天",
        ))
    }

    pub async fn purge_asset(&self, operator_id: i64, asset_id: i64) -> Result<(), AppError> {
        self.ensure_oss_configured()?;
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let asset = Self::lock_asset(&mut tx, asset_id).await?;
        if asset.status != "deleted" {
            return Err(AppError::conflict("ASSET_NOT_DELETED", "仅软删素材可清理"));
        }
        let deleted_at = asset
            .deleted_at
            .ok_or_else(|| AppError::conflict("ASSET_NOT_DELETED", "仅软删素材可清理"))?;
        if now - deleted_at < Duration::days(SOFT_DELETE_RETENTION_DAYS) {
            return Err(AppError::conflict(
                "PURGE_NOT_DUE",
                "软删未满 30 天，暂不可清理",
            ));
        }
        self.oss
            .delete_object(&asset.object_key)
            .await
            .map_err(|err| Self::oss_error(err, "清理 OSS 对象"))?;
        sqlx::query("DELETE FROM asset WHERE id = $1")
            .bind(asset_id)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        self.record_log(
            operator_id,
            "asset.purge",
            "asset",
            asset_id,
            Some(asset.name.clone()),
            Some(json!({
                "id": asset.id,
                "object_key": asset.object_key,
                "deleted_at": deleted_at,
            })),
            None,
        )
        .await;
        Ok(())
    }

    // ---------- 选择器 ----------

    pub async fn picker(&self, query: PickerQuery) -> Result<PickerResponse, AppError> {
        let mode = query
            .mode
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("multiple")
            .to_ascii_lowercase();
        if mode != "single" && mode != "multiple" {
            return Err(AppError::validation(
                "mode",
                "mode 仅支持 single 或 multiple",
            ));
        }
        let limit = if mode == "single" {
            1
        } else {
            let limit = query.limit.unwrap_or(PICKER_DEFAULT_LIMIT);
            if limit == 0 || limit > 50 {
                return Err(AppError::validation("limit", "limit 需为 1–50"));
            }
            limit
        };
        let selected_ids = parse_selected_ids(query.selected_ids.as_deref())?;
        if selected_ids.len() as u32 > limit {
            return Err(AppError::bad_request("SELECTION_LIMIT", "已达选择上限")
                .with_details(json!({ "limit": limit, "selected_count": selected_ids.len() })));
        }
        let list_query = AssetListQuery {
            group_id: query.group_id.clone(),
            keyword: query.keyword.clone(),
            ext: query.ext.clone(),
            width: query.width,
            height: query.height,
            status: Some("active".to_string()),
            deleted: None,
            include_deleted: None,
            page: query.page,
            size: query.size,
            page_size: query.page_size,
        };
        let (filters, page, size) = Self::parse_filters(&list_query)?;
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;

        let mut selected_rows = Vec::new();
        if !selected_ids.is_empty() {
            let sql = format!(
                "SELECT {ASSET_VIEW_COLUMNS} FROM asset a \
                 LEFT JOIN asset_group g ON g.id = a.group_id WHERE a.id = ANY($1)"
            );
            let rows = sqlx::query_as::<_, AssetViewRow>(&sql)
                .bind(&selected_ids)
                .fetch_all(&mut *conn)
                .await
                .map_err(Self::db_error)?;
            let map: HashMap<i64, AssetViewRow> =
                rows.into_iter().map(|row| (row.id, row)).collect();
            for id in &selected_ids {
                let row = map.get(id).ok_or_else(|| {
                    AppError::not_found("ASSET_NOT_FOUND", format!("素材 {id} 不存在"))
                })?;
                if row.status == "deleted" {
                    return Err(AppError::conflict(
                        "ASSET_DELETED",
                        format!("素材 {id} 已删除"),
                    ));
                }
                selected_rows.push(row.clone());
            }
        }
        let selected_set: HashSet<i64> = selected_ids.iter().copied().collect();
        let selected_count = selected_rows.len() as u32;
        let limit_reached = selected_count >= limit;

        let mut count_qb =
            QueryBuilder::<Postgres>::new("SELECT COUNT(*) FROM asset a WHERE 1 = 1");
        Self::push_filters(&mut count_qb, &filters);
        let total: i64 = count_qb
            .build_query_scalar()
            .fetch_one(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        let mut qb = QueryBuilder::<Postgres>::new(format!(
            "SELECT {ASSET_VIEW_COLUMNS} FROM asset a \
             LEFT JOIN asset_group g ON g.id = a.group_id WHERE 1 = 1"
        ));
        Self::push_filters(&mut qb, &filters);
        qb.push(" ORDER BY a.created_at DESC, a.id DESC LIMIT ")
            .push_bind(i64::from(size))
            .push(" OFFSET ")
            .push_bind(i64::from(page - 1) * i64::from(size));
        let rows = qb
            .build_query_as::<AssetViewRow>()
            .fetch_all(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        let items: Vec<PickerItem> = rows
            .iter()
            .map(|row| {
                let selected = selected_set.contains(&row.id);
                let selectable = selected || !limit_reached;
                PickerItem {
                    asset: row.to_item(),
                    selected,
                    selectable,
                    unselectable_reason: if selectable {
                        None
                    } else {
                        Some("已达上限".to_string())
                    },
                }
            })
            .collect();
        let selected: Vec<PickerSelected> = selected_rows
            .iter()
            .map(|row| PickerSelected {
                asset_id: row.id,
                url: row.url.clone(),
                thumbnail_url: None,
                name: row.name.clone(),
                ext: row.ext.clone(),
                width: row.width,
                height: row.height,
            })
            .collect();
        Ok(PickerResponse {
            mode,
            limit,
            selected_count,
            limit_reached,
            items,
            selected,
            total,
            page,
            size,
            has_more: i64::from(page) * i64::from(size) < total,
        })
    }

    // ---------- 引用与 01 网关 ----------

    pub async fn register_reference(
        &self,
        req: ReferenceRegisterRequest,
    ) -> Result<RegisterReferenceResponse, AppError> {
        validate_reference_target(
            &req.module,
            &req.target_type,
            req.target_id,
            req.target_no.as_deref(),
            &req.field,
        )?;
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let asset = Self::lock_asset(&mut tx, req.asset_id).await?;
        if asset.status != "active" {
            return Err(AppError::conflict("ASSET_DELETED", "素材已删除"));
        }
        let inserted: Option<i64> = sqlx::query_scalar(
            "INSERT INTO asset_reference (asset_id, module, target_type, target_id, target_no, field, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) \
             ON CONFLICT (asset_id, module, target_type, target_id, field) DO NOTHING RETURNING id",
        )
        .bind(req.asset_id)
        .bind(&req.module)
        .bind(&req.target_type)
        .bind(req.target_id)
        .bind(&req.target_no)
        .bind(&req.field)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let created = inserted.is_some();
        let ref_count = if created {
            sqlx::query_scalar::<_, i32>(
                "UPDATE asset SET ref_count = ref_count + 1, updated_at = $2 WHERE id = $1 RETURNING ref_count",
            )
            .bind(req.asset_id)
            .bind(now)
            .fetch_one(&mut *tx)
            .await
            .map_err(Self::db_error)?
        } else {
            asset.ref_count
        };
        tx.commit().await.map_err(Self::db_error)?;
        Ok(RegisterReferenceResponse {
            asset_id: req.asset_id,
            created,
            ref_count,
        })
    }

    pub async fn unregister_reference(
        &self,
        req: ReferenceDeleteRequest,
    ) -> Result<DeleteReferenceResponse, AppError> {
        validate_reference_target(
            &req.module,
            &req.target_type,
            req.target_id,
            None,
            &req.field,
        )?;
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        if let Some(asset_id) = req.asset_id {
            let asset = Self::lock_asset(&mut tx, asset_id).await?;
            let removed_id: Option<i64> = sqlx::query_scalar(
                "DELETE FROM asset_reference \
                 WHERE asset_id = $1 AND module = $2 AND target_type = $3 AND target_id = $4 AND field = $5 \
                 RETURNING id",
            )
            .bind(asset_id)
            .bind(&req.module)
            .bind(&req.target_type)
            .bind(req.target_id)
            .bind(&req.field)
            .fetch_optional(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            let removed = removed_id.is_some();
            let ref_count = if removed {
                sqlx::query_scalar::<_, i32>(
                    "UPDATE asset SET ref_count = GREATEST(ref_count - 1, 0), updated_at = $2 \
                     WHERE id = $1 RETURNING ref_count",
                )
                .bind(asset_id)
                .bind(now)
                .fetch_optional(&mut *tx)
                .await
                .map_err(Self::db_error)?
            } else {
                Some(asset.ref_count)
            };
            tx.commit().await.map_err(Self::db_error)?;
            return Ok(DeleteReferenceResponse {
                asset_id: Some(asset_id),
                removed,
                removed_count: usize::from(removed),
                ref_count,
            });
        }
        let asset_ids: Vec<i64> = sqlx::query_scalar(
            "SELECT DISTINCT asset_id FROM asset_reference \
             WHERE module = $1 AND target_type = $2 AND target_id = $3 AND field = $4 ORDER BY asset_id",
        )
        .bind(&req.module)
        .bind(&req.target_type)
        .bind(req.target_id)
        .bind(&req.field)
        .fetch_all(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        if asset_ids.is_empty() {
            tx.commit().await.map_err(Self::db_error)?;
            return Ok(DeleteReferenceResponse {
                asset_id: None,
                removed: false,
                removed_count: 0,
                ref_count: None,
            });
        }
        sqlx::query("SELECT id FROM asset WHERE id = ANY($1) ORDER BY id FOR UPDATE")
            .bind(&asset_ids)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        let removed_ids: Vec<i64> = sqlx::query_scalar(
            "DELETE FROM asset_reference \
             WHERE module = $1 AND target_type = $2 AND target_id = $3 AND field = $4 RETURNING id",
        )
        .bind(&req.module)
        .bind(&req.target_type)
        .bind(req.target_id)
        .bind(&req.field)
        .fetch_all(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        for asset_id in &asset_ids {
            sqlx::query(
                "UPDATE asset SET ref_count = GREATEST(ref_count - 1, 0), updated_at = $2 WHERE id = $1",
            )
            .bind(asset_id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        }
        tx.commit().await.map_err(Self::db_error)?;
        Ok(DeleteReferenceResponse {
            asset_id: None,
            removed: !removed_ids.is_empty(),
            removed_count: removed_ids.len(),
            ref_count: None,
        })
    }

    pub async fn sync_references(
        &self,
        module: &str,
        target_type: &str,
        target_id: i64,
        target_no: Option<String>,
        old_refs: &[(i64, String)],
        new_refs: &[(i64, String)],
    ) -> Result<(), AppError> {
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        self.sync_references_on(
            &mut tx,
            module,
            target_type,
            target_id,
            target_no,
            old_refs,
            new_refs,
        )
        .await?;
        tx.commit().await.map_err(Self::db_error)?;
        Ok(())
    }

    /// 在调用方连接/事务上同步素材引用，不自行开事务/提交，保证与业务单据原子。
    #[allow(clippy::too_many_arguments)]
    pub async fn sync_references_on(
        &self,
        conn: &mut PgConnection,
        module: &str,
        target_type: &str,
        target_id: i64,
        target_no: Option<String>,
        old_refs: &[(i64, String)],
        new_refs: &[(i64, String)],
    ) -> Result<(), AppError> {
        let old_set: HashSet<(i64, String)> = old_refs.iter().cloned().collect();
        let new_set: HashSet<(i64, String)> = new_refs.iter().cloned().collect();
        let removed: Vec<(i64, String)> = old_set.difference(&new_set).cloned().collect();
        let added: Vec<(i64, String)> = new_set.difference(&old_set).cloned().collect();
        if removed.is_empty() && added.is_empty() {
            return Ok(());
        }
        for (_, field) in &added {
            validate_reference_target(module, target_type, target_id, target_no.as_deref(), field)?;
        }
        let mut asset_ids: Vec<i64> = removed
            .iter()
            .chain(added.iter())
            .map(|(asset_id, _)| *asset_id)
            .collect();
        asset_ids.sort_unstable();
        asset_ids.dedup();
        let now = self.now();
        let locked: Vec<(i64, String)> = sqlx::query_as(
            "SELECT id, status FROM asset WHERE id = ANY($1) ORDER BY id FOR UPDATE",
        )
        .bind(&asset_ids)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let status_map: HashMap<i64, String> = locked.into_iter().collect();
        for (asset_id, _) in &added {
            match status_map.get(asset_id) {
                None => {
                    return Err(AppError::not_found(
                        "ASSET_NOT_FOUND",
                        format!("素材 {asset_id} 不存在"),
                    ));
                }
                Some(status) if status != "active" => {
                    return Err(AppError::conflict(
                        "ASSET_DELETED",
                        format!("素材 {asset_id} 已删除"),
                    ));
                }
                _ => {}
            }
        }
        let mut decrements: HashMap<i64, i64> = HashMap::new();
        for (asset_id, field) in &removed {
            let deleted: Option<i64> = sqlx::query_scalar(
                "DELETE FROM asset_reference \
                 WHERE asset_id = $1 AND module = $2 AND target_type = $3 AND target_id = $4 AND field = $5 \
                 RETURNING id",
            )
            .bind(asset_id)
            .bind(module)
            .bind(target_type)
            .bind(target_id)
            .bind(field)
            .fetch_optional(&mut *conn)
            .await
            .map_err(Self::db_error)?;
            if deleted.is_some() {
                *decrements.entry(*asset_id).or_default() += 1;
            }
        }
        for (asset_id, delta) in decrements {
            if status_map.contains_key(&asset_id) {
                sqlx::query(
                    "UPDATE asset SET ref_count = GREATEST(ref_count - $2, 0), updated_at = $3 WHERE id = $1",
                )
                .bind(asset_id)
                .bind(delta)
                .bind(now)
                .execute(&mut *conn)
                .await
                .map_err(Self::db_error)?;
            }
        }
        let mut increments: HashMap<i64, i64> = HashMap::new();
        for (asset_id, field) in &added {
            let inserted: Option<i64> = sqlx::query_scalar(
                "INSERT INTO asset_reference (asset_id, module, target_type, target_id, target_no, field, created_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7) \
                 ON CONFLICT (asset_id, module, target_type, target_id, field) DO NOTHING RETURNING id",
            )
            .bind(asset_id)
            .bind(module)
            .bind(target_type)
            .bind(target_id)
            .bind(&target_no)
            .bind(field)
            .bind(now)
            .fetch_optional(&mut *conn)
            .await
            .map_err(Self::db_error)?;
            if inserted.is_some() {
                *increments.entry(*asset_id).or_default() += 1;
            }
        }
        for (asset_id, delta) in increments {
            sqlx::query(
                "UPDATE asset SET ref_count = ref_count + $2, updated_at = $3 WHERE id = $1",
            )
            .bind(asset_id)
            .bind(delta)
            .bind(now)
            .execute(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        }
        Ok(())
    }

    pub async fn resolve_assets(
        &self,
        asset_ids: &[i64],
    ) -> Result<HashMap<i64, shop_domain::product::AssetInfo>, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        self.resolve_assets_on(&mut conn, asset_ids).await
    }

    /// 在调用方连接/事务上解析素材，避免持连接再取连接。
    pub async fn resolve_assets_on(
        &self,
        conn: &mut PgConnection,
        asset_ids: &[i64],
    ) -> Result<HashMap<i64, shop_domain::product::AssetInfo>, AppError> {
        let mut out = HashMap::new();
        if asset_ids.is_empty() {
            return Ok(out);
        }
        let rows: Vec<(i64, String, i32, i32, i32, String, String)> = sqlx::query_as(
            "SELECT id, url, width, height, bytes, mime, status FROM asset WHERE id = ANY($1)",
        )
        .bind(asset_ids)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        for (id, url, width, height, bytes, mime, status) in rows {
            out.insert(
                id,
                shop_domain::product::AssetInfo {
                    asset_id: id,
                    url,
                    width: Some(width as u32),
                    height: Some(height as u32),
                    size_bytes: Some(bytes as u64),
                    mime: Some(mime),
                    deleted: status != "active",
                },
            );
        }
        Ok(out)
    }
}

fn parse_group_filter(raw: Option<&str>) -> Result<GroupFilter, AppError> {
    let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(GroupFilter::All);
    };
    let lower = raw.to_ascii_lowercase();
    if lower == "all" {
        return Ok(GroupFilter::All);
    }
    if matches!(lower.as_str(), "ungrouped" | "none" | "unassigned" | "0") {
        return Ok(GroupFilter::Ungrouped);
    }
    let id: i64 = lower
        .parse()
        .map_err(|_| AppError::validation("group_id", "group_id 需为分组 ID、all 或 ungrouped"))?;
    if id <= 0 {
        return Ok(GroupFilter::Ungrouped);
    }
    Ok(GroupFilter::Id(id))
}

fn parse_ext_filter(raw: Option<&str>) -> Result<Option<String>, AppError> {
    let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let kind = normalize_ext(raw)
        .ok_or_else(|| AppError::validation("ext", "ext 仅支持 jpg / png / webp"))?;
    Ok(Some(kind.ext.to_string()))
}

fn parse_status_filter(
    status: Option<&str>,
    deleted: Option<bool>,
    include_deleted: Option<bool>,
) -> Result<String, AppError> {
    let status = status
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string);
    let chosen = if let Some(status) = status {
        match status.to_ascii_lowercase().as_str() {
            "active" | "normal" => "active".to_string(),
            "deleted" | "deleted_only" => "deleted".to_string(),
            "all" => "all".to_string(),
            _ => {
                return Err(AppError::validation(
                    "status",
                    "status 仅支持 active / deleted / all",
                ))
            }
        }
    } else if deleted == Some(true) {
        "deleted".to_string()
    } else if include_deleted == Some(true) {
        "all".to_string()
    } else {
        "active".to_string()
    };
    Ok(chosen)
}

fn normalize_pagination(
    page: Option<u32>,
    size: Option<u32>,
    page_size: Option<u32>,
    default_size: u32,
) -> Result<(u32, u32), AppError> {
    let page = page.unwrap_or(1);
    let size = size.or(page_size).unwrap_or(default_size);
    if page == 0 {
        return Err(AppError::validation("page", "页码需从 1 开始"));
    }
    if !(1..=100).contains(&size) {
        return Err(AppError::validation("size", "每页条数需为 1–100"));
    }
    Ok((page, size))
}

fn parse_selected_ids(raw: Option<&str>) -> Result<Vec<i64>, AppError> {
    let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for part in raw.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let id: i64 = part.parse().map_err(|_| {
            AppError::validation("selected_ids", "selected_ids 需为逗号分隔的素材 ID")
        })?;
        if id <= 0 {
            return Err(AppError::validation("selected_ids", "素材 ID 需为正整数"));
        }
        if !out.contains(&id) {
            out.push(id);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod oss_plan_c_tests {
    use super::*;

    #[test]
    fn object_key_is_v2_128_bit_osrng_lowercase_hex_and_unique() {
        let mut seen = std::collections::HashSet::new();
        for ext in ["jpg", "png", "webp"] {
            for _ in 0..512 {
                let key = AssetService::generate_object_key(ext);
                let hex_part = key
                    .strip_prefix("assets/v2/")
                    .and_then(|rest| rest.strip_suffix(&format!(".{ext}")))
                    .unwrap_or_else(|| panic!("unexpected key format: {key}"));
                assert_eq!(hex_part.len(), 32, "128-bit hex must be 32 chars: {key}");
                assert!(
                    hex_part
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
                    "only lowercase hex allowed: {key}"
                );
                assert!(
                    seen.insert(key.clone()),
                    "random keys must not collide: {key}"
                );
            }
        }
    }
}
