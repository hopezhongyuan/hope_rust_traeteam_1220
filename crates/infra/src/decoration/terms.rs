//! 06 条款与隐私：版本发布、同意记录、小程序当前版本/同意上报，以及登录/下单的同意门禁。

use std::collections::HashSet;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{FromRow, PgConnection, PgPool};

use shop_domain::decoration::*;
use shop_domain::product::{AppError, OperationLogEntry};
use shop_domain::settings::RequestMeta;

use super::service::{DecorationService, DEFAULT_CONFIG_CACHE_TTL};

#[derive(Debug, Clone, FromRow)]
#[allow(dead_code)]
pub(crate) struct TermsVersionRow {
    pub id: i64,
    pub doc_type: String,
    pub version_no: String,
    pub title: String,
    pub content: String,
    pub status: String,
    pub published_by: Option<i64>,
    pub published_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
struct TermsVersionWithNameRow {
    id: i64,
    doc_type: String,
    version_no: String,
    title: String,
    content: String,
    status: String,
    published_by: Option<i64>,
    published_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    published_by_name: Option<String>,
}

impl TermsVersionWithNameRow {
    fn into_view(self) -> TermsVersionView {
        TermsVersionView {
            id: self.id,
            doc_type: self.doc_type,
            version_no: self.version_no,
            title: self.title,
            content: self.content,
            status: self.status,
            published_by: self.published_by,
            published_by_name: self.published_by_name,
            published_at: self.published_at,
            created_at: self.created_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct CachedTermItem {
    id: i64,
    doc_type: String,
    version_no: String,
    title: String,
    content: String,
    published_at: Option<DateTime<Utc>>,
}

impl CachedTermItem {
    fn into_public(self, accepted: Option<bool>) -> TermsPublicItem {
        TermsPublicItem {
            id: self.id,
            doc_type: self.doc_type,
            version_no: self.version_no,
            title: self.title,
            content: self.content,
            published_at: self.published_at,
            accepted,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct CachedTermsCurrent {
    agreement: Option<CachedTermItem>,
    privacy: Option<CachedTermItem>,
}

impl CachedTermsCurrent {
    fn items(&self) -> Vec<&CachedTermItem> {
        let mut out = Vec::new();
        if let Some(item) = self.agreement.as_ref() {
            out.push(item);
        }
        if let Some(item) = self.privacy.as_ref() {
            out.push(item);
        }
        out
    }

    fn version_ids(&self) -> Vec<i64> {
        self.items().iter().map(|item| item.id).collect()
    }
}

/// 登录与业务门禁使用的当前条款元数据。
#[derive(Debug, Clone, Default)]
pub struct CurrentTermsMeta {
    pub agreement_version_no: Option<String>,
    pub privacy_version_no: Option<String>,
    pub docs: Vec<(String, i64, String)>,
}

impl CurrentTermsMeta {
    pub fn is_empty(&self) -> bool {
        self.docs.is_empty()
    }
}

pub async fn load_current_terms_meta(pool: &PgPool) -> Result<CurrentTermsMeta, AppError> {
    let mut conn = pool.acquire().await.map_err(|err| {
        tracing::error!(error = %err, "acquire conn for terms meta failed");
        AppError::internal("数据库操作失败")
    })?;
    load_current_terms_meta_on(&mut conn).await
}

pub async fn load_current_terms_meta_on(
    conn: &mut PgConnection,
) -> Result<CurrentTermsMeta, AppError> {
    let rows: Vec<(String, i64, String)> = sqlx::query_as(
        "SELECT doc_type, id, version_no FROM terms_version WHERE status = 'current' \
         ORDER BY CASE doc_type WHEN 'agreement' THEN 0 ELSE 1 END, id DESC",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|err| {
        tracing::error!(error = %err, "load current terms meta failed");
        AppError::internal("数据库操作失败")
    })?;
    let mut meta = CurrentTermsMeta::default();
    for (doc_type, id, version_no) in rows {
        if doc_type == DOC_AGREEMENT {
            meta.agreement_version_no = Some(version_no.clone());
        } else if doc_type == DOC_PRIVACY {
            meta.privacy_version_no = Some(version_no.clone());
        }
        meta.docs.push((doc_type, id, version_no));
    }
    Ok(meta)
}

/// 返回用户尚未同意的当前文档类型（无当前版本时为空）。
pub async fn pending_terms_for_user(pool: &PgPool, user_id: i64) -> Result<Vec<String>, AppError> {
    let mut conn = pool.acquire().await.map_err(|err| {
        tracing::error!(error = %err, "acquire conn for terms pending failed");
        AppError::internal("数据库操作失败")
    })?;
    pending_terms_for_user_on(&mut conn, user_id).await
}

pub async fn pending_terms_for_user_on(
    conn: &mut PgConnection,
    user_id: i64,
) -> Result<Vec<String>, AppError> {
    let meta = load_current_terms_meta_on(&mut *conn).await?;
    if meta.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<i64> = meta.docs.iter().map(|(_, id, _)| *id).collect();
    let accepted: Vec<i64> = sqlx::query_scalar(
        "SELECT version_id FROM terms_consent WHERE user_id = $1 AND version_id = ANY($2)",
    )
    .bind(user_id)
    .bind(&ids)
    .fetch_all(&mut *conn)
    .await
    .map_err(|err| {
        tracing::error!(error = %err, "load user consents failed");
        AppError::internal("数据库操作失败")
    })?;
    let accepted_set: HashSet<i64> = accepted.into_iter().collect();
    let pending: Vec<String> = meta
        .docs
        .iter()
        .filter(|(_, id, _)| !accepted_set.contains(id))
        .map(|(doc_type, _, _)| doc_type.clone())
        .collect();
    Ok(pending)
}

/// 未同意当前全部条款时拒绝核心操作（下单/领券），无当前条款时不限制。
pub async fn ensure_terms_accepted(pool: &PgPool, user_id: i64) -> Result<(), AppError> {
    let pending = pending_terms_for_user(pool, user_id).await?;
    ensure_terms_pending(pending)
}

pub async fn ensure_terms_accepted_on(
    conn: &mut PgConnection,
    user_id: i64,
) -> Result<(), AppError> {
    let pending = pending_terms_for_user_on(conn, user_id).await?;
    ensure_terms_pending(pending)
}

fn ensure_terms_pending(pending: Vec<String>) -> Result<(), AppError> {
    if pending.is_empty() {
        return Ok(());
    }
    Err(AppError::new(
        shop_domain::product::ErrorKind::Forbidden,
        "TERMS_NOT_ACCEPTED",
        "请先阅读并同意最新的用户协议与隐私政策",
    )
    .with_details(json!({ "pending": pending })))
}

/// 登录成功后处理首次同意的记录与待同意列表。
/// - 首次登录（无任何历史同意记录）且已勾选：按当前版本写同意记录，来源 login；
/// - 已有历史同意记录但当前版本变化：不自动写入，返回待同意列表由用户显式确认；
/// - 当前无条款版本：不处理。
pub async fn apply_login_terms(
    pool: &PgPool,
    user_id: i64,
    meta: &RequestMeta,
    now: DateTime<Utc>,
) -> Result<Vec<String>, AppError> {
    let current = load_current_terms_meta(pool).await?;
    if current.is_empty() {
        return Ok(Vec::new());
    }
    let prior: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM terms_consent WHERE user_id = $1)")
            .bind(user_id)
            .fetch_one(pool)
            .await
            .map_err(|err| {
                tracing::error!(error = %err, "check prior term consent failed");
                AppError::internal("数据库操作失败")
            })?;
    if !prior {
        let ip = meta
            .ip
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .unwrap_or("127.0.0.1");
        let ip = trim_to(ip, 45);
        for (doc_type, version_id, version_no) in &current.docs {
            sqlx::query(
                "INSERT INTO terms_consent \
                 (user_id, doc_type, version_id, version_no, agreed_at, ip, source) \
                 VALUES ($1, $2, $3, $4, $5, $6, 'login') \
                 ON CONFLICT (user_id, version_id) DO NOTHING",
            )
            .bind(user_id)
            .bind(doc_type)
            .bind(version_id)
            .bind(version_no)
            .bind(now)
            .bind(&ip)
            .execute(pool)
            .await
            .map_err(|err| {
                tracing::error!(error = %err, "insert login term consent failed");
                AppError::internal("数据库操作失败")
            })?;
        }
    }
    pending_terms_for_user(pool, user_id).await
}

fn parse_consent_time(raw: &str, end_of_day: bool) -> Option<DateTime<Utc>> {
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(value) = DateTime::parse_from_rfc3339(text) {
        return Some(value.with_timezone(&Utc));
    }
    let date = NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?;
    let start = date.and_hms_opt(0, 0, 0)?.and_utc();
    if end_of_day {
        Some(start + chrono::Duration::days(1))
    } else {
        Some(start)
    }
}

impl DecorationService {
    pub async fn list_terms_admin(
        &self,
        query: TermsListQuery,
    ) -> Result<TermsAdminResponse, AppError> {
        let doc_filter = match query.doc_type.as_deref() {
            Some(raw) if !raw.trim().is_empty() && !raw.trim().eq_ignore_ascii_case("all") => {
                Some(validate_doc_type(raw)?)
            }
            _ => None,
        };
        let rows = sqlx::query_as::<_, TermsVersionWithNameRow>(
            "SELECT t.id, t.doc_type, t.version_no, t.title, t.content, t.status, \
                    t.published_by, t.published_at, t.created_at, u.name AS published_by_name \
             FROM terms_version t LEFT JOIN admin_user u ON u.id = t.published_by \
             WHERE ($1::text IS NULL OR t.doc_type = $1) \
             ORDER BY CASE t.doc_type WHEN 'agreement' THEN 0 ELSE 1 END, \
                      COALESCE(NULLIF(regexp_replace(t.version_no, '[^0-9]', '', 'g'), '')::bigint, 0) DESC, \
                      t.id DESC",
        )
        .bind(doc_filter)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let mut items = Vec::with_capacity(rows.len());
        let mut current = TermsCurrentPair::default();
        for row in rows {
            let view = row.into_view();
            if view.status == "current" {
                if view.doc_type == DOC_AGREEMENT {
                    current.agreement = Some(view.clone());
                } else {
                    current.privacy = Some(view.clone());
                }
            }
            items.push(view);
        }
        Ok(TermsAdminResponse { items, current })
    }

    pub async fn publish_terms(
        &self,
        actor: &AdminDecorationActor,
        meta: &RequestMeta,
        req: TermsPublishRequest,
    ) -> Result<TermsPublishResponse, AppError> {
        if !actor.has_shop_manage() {
            self.record_denied(actor, "terms.publish", "terms_version", None, None, meta)
                .await;
            return Err(error_code_for_forbidden());
        }
        let doc_type = validate_doc_type(&req.doc_type)?;
        if req.content.trim().is_empty() {
            return Err(AppError::bad_request("TERMS_EMPTY", "条款内容不能为空"));
        }
        let title = validate_terms_title(req.title.as_deref(), &doc_type)?;
        let content = validate_terms_content(&req.content)?;
        let explicit_version = match req.version_no.as_deref() {
            Some(raw) if !raw.trim().is_empty() => Some(validate_terms_version_no(raw)?),
            _ => None,
        };
        let now = self.now();
        let lock_key = format!("deco:terms:{doc_type}");
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        sqlx::query(
            "SELECT pg_advisory_xact_lock(hashtext($1 || ':' || current_schema())::bigint)",
        )
        .bind(&lock_key)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let existing_versions: Vec<String> = sqlx::query_scalar(
            "SELECT version_no FROM terms_version WHERE doc_type = $1 ORDER BY id",
        )
        .bind(&doc_type)
        .fetch_all(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let version_no = match explicit_version {
            Some(explicit) => {
                if existing_versions.contains(&explicit) {
                    return Err(AppError::conflict(
                        "TERMS_VERSION_EXISTS",
                        format!("{doc_type} 已存在版本 {explicit}"),
                    ));
                }
                let next_allowed = next_terms_version_no(&existing_versions);
                let explicit_num: i64 = explicit.trim_start_matches('v').parse().unwrap_or(0);
                let next_num: i64 = next_allowed.trim_start_matches('v').parse().unwrap_or(1);
                if explicit_num < next_num {
                    return Err(AppError::conflict(
                        "TERMS_VERSION_EXISTS",
                        format!("版本号需递增，最新版本为 {}", next_allowed),
                    ));
                }
                explicit
            }
            None => next_terms_version_no(&existing_versions),
        };
        let previous_version_no: Option<String> = sqlx::query_scalar(
            "UPDATE terms_version SET status = 'history', updated_at = $2 \
             WHERE doc_type = $1 AND status = 'current' RETURNING version_no",
        )
        .bind(&doc_type)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let inserted = sqlx::query_as::<_, TermsVersionRow>(
            "INSERT INTO terms_version \
             (doc_type, version_no, title, content, status, published_by, published_at, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, 'current', $5, $6, $6, $6) \
             RETURNING id, doc_type, version_no, title, content, status, published_by, published_at, created_at, updated_at",
        )
        .bind(&doc_type)
        .bind(&version_no)
        .bind(&title)
        .bind(&content)
        .bind(actor.operator_id)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| {
            if Self::is_unique_violation(&err, "uk_terms_version") {
                AppError::conflict("TERMS_VERSION_EXISTS", "条款版本号已存在")
            } else {
                Self::db_error(err)
            }
        })?;
        let reconsent_users: i64 = sqlx::query_scalar(
            "SELECT COUNT(DISTINCT user_id) FROM terms_consent WHERE doc_type = $1",
        )
        .bind(&doc_type)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        self.cache_invalidate(&[KEY_TERMS_CURRENT]).await;
        let name = self.admin_name(Some(actor.operator_id)).await;
        self.record_operation_log(OperationLogEntry {
            operator_id: actor.operator_id,
            module: "decoration",
            action: "terms.publish".to_string(),
            target_type: "terms_version",
            target_id: inserted.id,
            target_no: Some(format!("{doc_type} {version_no}")),
            before: Some(json!({
                "doc_type": doc_type,
                "previous_version_no": previous_version_no,
            })),
            after: Some(json!({
                "doc_type": doc_type,
                "version_no": version_no,
                "title": title,
                "status": "current",
            })),
        })
        .await;
        let version_view = TermsVersionView {
            id: inserted.id,
            doc_type: inserted.doc_type,
            version_no: inserted.version_no,
            title: inserted.title,
            content: inserted.content,
            status: inserted.status,
            published_by: inserted.published_by,
            published_by_name: name,
            published_at: inserted.published_at,
            created_at: inserted.created_at,
        };
        Ok(TermsPublishResponse {
            version: version_view.clone(),
            version_flat: version_view,
            previous_version_no,
            reconsent_users,
        })
    }

    pub async fn list_consents(
        &self,
        query: ConsentListQuery,
    ) -> Result<ConsentListResponse, AppError> {
        let doc_type = match query.doc_type.as_deref() {
            Some(raw) if !raw.trim().is_empty() && !raw.trim().eq_ignore_ascii_case("all") => {
                Some(validate_doc_type(raw)?)
            }
            _ => None,
        };
        let version_no = query
            .version_no
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(validate_terms_version_no)
            .transpose()?;
        let from_time = match query.from_date.as_deref() {
            Some(raw) if !raw.trim().is_empty() => Some(
                parse_consent_time(raw, false)
                    .ok_or_else(|| AppError::validation("from", "from 时间格式不合法"))?,
            ),
            _ => None,
        };
        let to_time = match query.to_date.as_deref() {
            Some(raw) if !raw.trim().is_empty() => Some(
                parse_consent_time(raw, true)
                    .ok_or_else(|| AppError::validation("to", "to 时间格式不合法"))?,
            ),
            _ => None,
        };
        let (keyword_pattern, keyword_id) = match query.user.as_deref().map(str::trim) {
            Some(value) if !value.is_empty() => {
                let pattern = format!("%{}%", shop_domain::asset::escape_like(value));
                let id = value.parse::<i64>().ok();
                (Some(pattern), id)
            }
            _ => (None, None),
        };
        let page = query.page.unwrap_or(1).max(1);
        let page_size = query.page_size.or(query.size).unwrap_or(20).clamp(1, 100);
        let offset = (page - 1) * page_size;
        let where_sql = "FROM terms_consent c LEFT JOIN \"user\" u ON u.id = c.user_id \
             WHERE ($1::text IS NULL OR c.doc_type = $1) \
               AND ($2::bigint IS NULL OR c.version_id = $2) \
               AND ($3::text IS NULL OR c.version_no = $3) \
               AND ($4::text IS NULL OR u.nickname ILIKE $4 ESCAPE '!' \
                    OR u.phone_masked ILIKE $4 ESCAPE '!' \
                    OR u.user_no ILIKE $4 ESCAPE '!' \
                    OR ($5::bigint IS NOT NULL AND c.user_id = $5)) \
               AND ($6::timestamptz IS NULL OR c.agreed_at >= $6) \
               AND ($7::timestamptz IS NULL OR c.agreed_at < $7)";
        let count_sql = format!("SELECT COUNT(*) {where_sql}");
        let total: i64 = sqlx::query_scalar(&count_sql)
            .bind(doc_type.as_deref())
            .bind(query.version_id)
            .bind(version_no.as_deref())
            .bind(keyword_pattern.as_deref())
            .bind(keyword_id)
            .bind(from_time)
            .bind(to_time)
            .fetch_one(&self.pool)
            .await
            .map_err(Self::db_error)?;
        let list_sql = format!(
            "SELECT c.id, c.user_id, u.user_no, u.nickname, u.phone_masked, c.doc_type, \
                    c.version_id, c.version_no, c.agreed_at, c.ip, c.source {where_sql} \
             ORDER BY c.agreed_at DESC, c.id DESC LIMIT $8 OFFSET $9"
        );
        let rows: Vec<ConsentRow> = sqlx::query_as(&list_sql)
            .bind(doc_type.as_deref())
            .bind(query.version_id)
            .bind(version_no.as_deref())
            .bind(keyword_pattern.as_deref())
            .bind(keyword_id)
            .bind(from_time)
            .bind(to_time)
            .bind(page_size)
            .bind(offset)
            .fetch_all(&self.pool)
            .await
            .map_err(Self::db_error)?;
        let items: Vec<ConsentItemView> = rows
            .into_iter()
            .map(|row| ConsentItemView {
                id: row.id,
                user_id: row.user_id,
                user_no: row.user_no,
                nickname: row.nickname,
                phone_masked: row.phone_masked,
                doc_type: row.doc_type,
                version_id: row.version_id,
                version_no: row.version_no,
                agreed_at: row.agreed_at,
                ip: row.ip,
                source: row.source,
            })
            .collect();
        Ok(ConsentListResponse {
            has_more: offset + (items.len() as i64) < total,
            items,
            total,
            page,
            page_size,
        })
    }

    async fn load_current_terms_cached(&self) -> Result<CachedTermsCurrent, AppError> {
        if let Some(cached) = self
            .cache_get_json::<CachedTermsCurrent>(KEY_TERMS_CURRENT)
            .await
        {
            return Ok(cached);
        }
        let rows = sqlx::query_as::<_, TermsVersionRow>(
            "SELECT id, doc_type, version_no, title, content, status, published_by, published_at, \
                    created_at, updated_at \
             FROM terms_version WHERE status = 'current' ORDER BY doc_type",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let mut current = CachedTermsCurrent::default();
        for row in rows {
            let item = CachedTermItem {
                id: row.id,
                doc_type: row.doc_type.clone(),
                version_no: row.version_no,
                title: row.title,
                content: row.content,
                published_at: row.published_at,
            };
            if row.doc_type == DOC_AGREEMENT {
                current.agreement = Some(item);
            } else {
                current.privacy = Some(item);
            }
        }
        self.cache_set_json(KEY_TERMS_CURRENT, &current, DEFAULT_CONFIG_CACHE_TTL)
            .await;
        Ok(current)
    }

    pub async fn mp_get_terms_current(
        &self,
        user_id: Option<i64>,
    ) -> Result<TermsCurrentResponse, AppError> {
        let current = self.load_current_terms_cached().await?;
        let accepted_ids: HashSet<i64> = if let Some(user_id) = user_id {
            let ids = current.version_ids();
            if ids.is_empty() {
                HashSet::new()
            } else {
                let rows: Vec<i64> = sqlx::query_scalar(
                    "SELECT version_id FROM terms_consent WHERE user_id = $1 AND version_id = ANY($2)",
                )
                .bind(user_id)
                .bind(&ids)
                .fetch_all(&self.pool)
                .await
                .map_err(Self::db_error)?;
                rows.into_iter().collect()
            }
        } else {
            HashSet::new()
        };
        let mut pending = Vec::new();
        let agreement = current.agreement.clone().map(|item| {
            let accepted = user_id.map(|_| accepted_ids.contains(&item.id));
            if user_id.is_some() && !accepted_ids.contains(&item.id) {
                pending.push(DOC_AGREEMENT.to_string());
            }
            item.into_public(accepted)
        });
        let privacy = current.privacy.clone().map(|item| {
            let accepted = user_id.map(|_| accepted_ids.contains(&item.id));
            if user_id.is_some() && !accepted_ids.contains(&item.id) {
                pending.push(DOC_PRIVACY.to_string());
            }
            item.into_public(accepted)
        });
        let items: Vec<TermsPublicItem> = current
            .items()
            .into_iter()
            .map(|item| {
                let accepted = user_id.map(|_| accepted_ids.contains(&item.id));
                item.clone().into_public(accepted)
            })
            .collect();
        let terms_required = user_id.is_some() && !pending.is_empty();
        Ok(TermsCurrentResponse {
            agreement,
            privacy,
            items,
            pending,
            terms_required,
        })
    }

    pub async fn mp_consent(
        &self,
        user_id: i64,
        meta: &RequestMeta,
        req: ConsentRequest,
    ) -> Result<ConsentResponse, AppError> {
        let doc_type = validate_doc_type(&req.doc_type)?;
        let current: Option<TermsVersionRow> = sqlx::query_as(
            "SELECT id, doc_type, version_no, title, content, status, published_by, published_at, \
                    created_at, updated_at \
             FROM terms_version WHERE doc_type = $1 AND status = 'current'",
        )
        .bind(&doc_type)
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let Some(current) = current else {
            return Err(AppError::not_found(
                "TERMS_NOT_PUBLISHED",
                "该文档尚未发布当前版本",
            ));
        };
        if let Some(version_id) = req.version_id {
            if version_id != current.id {
                return Err(AppError::bad_request(
                    "TERMS_VERSION_INVALID",
                    "条款版本已更新，请重新阅读当前版本",
                ));
            }
        }
        if let Some(raw) = req.version_no.as_deref() {
            let normalized = validate_terms_version_no(raw)?;
            if normalized != current.version_no {
                return Err(AppError::bad_request(
                    "TERMS_VERSION_INVALID",
                    "条款版本已更新，请重新阅读当前版本",
                ));
            }
        }
        let source = req
            .source
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(|v| trim_to(v, 32))
            .unwrap_or_else(|| "consent".to_string());
        let ip = trim_to(
            meta.ip
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .unwrap_or("127.0.0.1"),
            45,
        );
        let now = self.now();
        let inserted: Option<(i64,)> = sqlx::query_as(
            "INSERT INTO terms_consent \
             (user_id, doc_type, version_id, version_no, agreed_at, ip, source) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) \
             ON CONFLICT (user_id, version_id) DO NOTHING RETURNING id",
        )
        .bind(user_id)
        .bind(&doc_type)
        .bind(current.id)
        .bind(&current.version_no)
        .bind(now)
        .bind(&ip)
        .bind(&source)
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)?;
        if let Some((id,)) = inserted {
            return Ok(ConsentResponse {
                ok: true,
                id,
                user_id,
                doc_type,
                version_id: current.id,
                version_no: current.version_no,
                agreed_at: now,
                ip,
                source,
                idempotent: false,
            });
        }
        let existing: ConsentRow = sqlx::query_as(
            "SELECT c.id, c.user_id, u.user_no, u.nickname, u.phone_masked, c.doc_type, \
                    c.version_id, c.version_no, c.agreed_at, c.ip, c.source \
             FROM terms_consent c LEFT JOIN \"user\" u ON u.id = c.user_id \
             WHERE c.user_id = $1 AND c.version_id = $2",
        )
        .bind(user_id)
        .bind(current.id)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(ConsentResponse {
            ok: true,
            id: existing.id,
            user_id,
            doc_type: existing.doc_type,
            version_id: existing.version_id,
            version_no: existing.version_no,
            agreed_at: existing.agreed_at,
            ip: existing.ip,
            source: existing.source,
            idempotent: true,
        })
    }

    pub async fn internal_terms_status(
        &self,
        user_id: i64,
    ) -> Result<InternalTermsStatusResponse, AppError> {
        let meta = load_current_terms_meta(&self.pool).await?;
        let pending = pending_terms_for_user(&self.pool, user_id).await?;
        Ok(InternalTermsStatusResponse {
            user_id,
            agreement_version_no: meta.agreement_version_no,
            privacy_version_no: meta.privacy_version_no,
            terms_required: !pending.is_empty(),
            pending,
        })
    }
}

#[derive(Debug, Clone, FromRow)]
struct ConsentRow {
    id: i64,
    user_id: i64,
    user_no: Option<String>,
    nickname: Option<String>,
    phone_masked: Option<String>,
    doc_type: String,
    version_id: i64,
    version_no: String,
    agreed_at: DateTime<Utc>,
    ip: String,
    source: String,
}
