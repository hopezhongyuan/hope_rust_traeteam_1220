//! 10 社区：主题/评论先审后发、敏感词命中转人工复核（不自动拒绝）、拒绝理由作者可见、
//! 已通过内容可隐藏、被拒绝主题修改重提生成新的待审记录（旧记录保留）、审核日志只追加。

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::{FromRow, PgConnection};

use shop_domain::marketing::*;
use shop_domain::product::AppError;
use shop_domain::settings::RequestMeta;

use super::model::*;
use super::{json_list, truncate_chars, MarketingService};

const TOPIC_COLUMNS: &str = "t.id, t.user_id, t.title, t.content, t.images, t.asset_ids, \
    t.status, t.reject_reason, t.hit_words, t.resubmit_of, t.reviewed_by, t.reviewed_at, \
    t.created_at, t.updated_at";

const COMMENT_COLUMNS: &str = "c.id, c.topic_id, c.user_id, c.content, c.status, \
    c.reject_reason, c.hit_words, c.reviewed_by, c.reviewed_at, c.created_at, c.updated_at";

#[derive(Debug, FromRow)]
struct TopicWithCountRow {
    id: i64,
    user_id: i64,
    title: String,
    content: String,
    images: serde_json::Value,
    asset_ids: serde_json::Value,
    status: String,
    reject_reason: Option<String>,
    hit_words: serde_json::Value,
    resubmit_of: Option<i64>,
    reviewed_by: Option<i64>,
    reviewed_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    comment_count: i64,
}

impl TopicWithCountRow {
    fn into_row(self) -> (CommunityTopicRow, i64) {
        (
            CommunityTopicRow {
                id: self.id,
                user_id: self.user_id,
                title: self.title,
                content: self.content,
                images: self.images,
                asset_ids: self.asset_ids,
                status: self.status,
                reject_reason: self.reject_reason,
                hit_words: self.hit_words,
                resubmit_of: self.resubmit_of,
                reviewed_by: self.reviewed_by,
                reviewed_at: self.reviewed_at,
                created_at: self.created_at,
                updated_at: self.updated_at,
            },
            self.comment_count,
        )
    }
}

#[derive(Debug, FromRow)]
struct AdminCommunityRow {
    target_type: String,
    id: i64,
    topic_id: Option<i64>,
    title: String,
    content: String,
    images: serde_json::Value,
    asset_ids: serde_json::Value,
    user_id: i64,
    status: String,
    hit_words: serde_json::Value,
    reject_reason: Option<String>,
    resubmit_of: Option<i64>,
    reviewed_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    author_user_no: Option<String>,
    author_nickname: Option<String>,
    author_avatar_url: Option<String>,
}

impl AdminCommunityRow {
    fn into_item(self) -> AdminCommunityItem {
        AdminCommunityItem {
            target_type: self.target_type,
            id: self.id,
            topic_id: self.topic_id,
            title: self.title,
            content: self.content,
            images: parse_json_list(&self.images),
            asset_ids: parse_json_list(&self.asset_ids),
            author: AuthorBrief {
                user_id: self.user_id,
                user_no: self
                    .author_user_no
                    .unwrap_or_else(|| format!("U{:06}", self.user_id)),
                nickname: self.author_nickname.unwrap_or_else(|| "用户".to_string()),
                avatar_url: self.author_avatar_url.unwrap_or_default(),
            },
            status: self.status,
            hit_words: parse_json_list(&self.hit_words),
            reject_reason: self.reject_reason,
            resubmit_of: self.resubmit_of,
            reviewed_at: self.reviewed_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

async fn load_authors(
    conn: &mut PgConnection,
    user_ids: &[i64],
) -> Result<HashMap<i64, AuthorBrief>, AppError> {
    let mut ids: Vec<i64> = Vec::new();
    for id in user_ids {
        if !ids.contains(id) {
            ids.push(*id);
        }
    }
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<UserBriefRow> = sqlx::query_as(
        "SELECT id, user_no, nickname, avatar_url, status FROM \"user\" WHERE id = ANY($1)",
    )
    .bind(&ids)
    .fetch_all(&mut *conn)
    .await
    .map_err(MarketingService::db_error)?;
    let mut map = HashMap::new();
    for row in rows {
        map.insert(row.id, row.into_author());
    }
    Ok(map)
}

fn author_or_default(map: &HashMap<i64, AuthorBrief>, user_id: i64) -> AuthorBrief {
    map.get(&user_id).cloned().unwrap_or_else(|| AuthorBrief {
        user_id,
        user_no: format!("U{:06}", user_id),
        nickname: "用户".to_string(),
        avatar_url: String::new(),
    })
}

fn clean_filter(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("all"))
        .map(str::to_string)
}

fn validate_community_status(raw: &str) -> Result<(), AppError> {
    match raw {
        COMMUNITY_STATUS_PENDING
        | COMMUNITY_STATUS_APPROVED
        | COMMUNITY_STATUS_REJECTED
        | COMMUNITY_STATUS_HIDDEN => Ok(()),
        _ => Err(AppError::validation("status", "内容状态筛选无效")),
    }
}

fn topic_item_from(
    row: CommunityTopicRow,
    comment_count: i64,
    author: AuthorBrief,
    viewer: Option<i64>,
    viewer_is_admin: bool,
) -> CommunityTopicItem {
    let is_own = viewer == Some(row.user_id);
    let visible = is_own || viewer_is_admin;
    CommunityTopicItem {
        id: row.id,
        user_id: row.user_id,
        author,
        title: row.title,
        content: row.content,
        images: parse_json_list(&row.images),
        asset_ids: parse_json_list(&row.asset_ids),
        status: row.status,
        reject_reason: if visible { row.reject_reason } else { None },
        hit_words: if visible {
            parse_json_list(&row.hit_words)
        } else {
            Vec::new()
        },
        resubmit_of: row.resubmit_of,
        reviewed_at: row.reviewed_at,
        created_at: row.created_at,
        updated_at: row.updated_at,
        comment_count,
        is_own,
    }
}

fn comment_item_from(
    row: CommunityCommentRow,
    author: AuthorBrief,
    viewer: Option<i64>,
    viewer_is_admin: bool,
) -> CommunityCommentItem {
    let is_own = viewer == Some(row.user_id);
    let visible = is_own || viewer_is_admin;
    CommunityCommentItem {
        id: row.id,
        topic_id: row.topic_id,
        user_id: row.user_id,
        author,
        content: row.content,
        status: row.status,
        reject_reason: if visible { row.reject_reason } else { None },
        hit_words: if visible {
            parse_json_list(&row.hit_words)
        } else {
            Vec::new()
        },
        created_at: row.created_at,
        updated_at: row.updated_at,
        is_own,
    }
}

fn admin_item_from_topic(row: CommunityTopicRow, author: AuthorBrief) -> AdminCommunityItem {
    AdminCommunityItem {
        target_type: AUDIT_TARGET_TOPIC.to_string(),
        id: row.id,
        topic_id: None,
        title: row.title,
        content: row.content,
        images: parse_json_list(&row.images),
        asset_ids: parse_json_list(&row.asset_ids),
        author,
        status: row.status,
        hit_words: parse_json_list(&row.hit_words),
        reject_reason: row.reject_reason,
        resubmit_of: row.resubmit_of,
        reviewed_at: row.reviewed_at,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

fn admin_item_from_comment(
    row: CommunityCommentRow,
    topic_title: String,
    author: AuthorBrief,
) -> AdminCommunityItem {
    AdminCommunityItem {
        target_type: AUDIT_TARGET_COMMENT.to_string(),
        id: row.id,
        topic_id: Some(row.topic_id),
        title: topic_title,
        content: row.content,
        images: Vec::new(),
        asset_ids: Vec::new(),
        author,
        status: row.status,
        hit_words: parse_json_list(&row.hit_words),
        reject_reason: row.reject_reason,
        resubmit_of: None,
        reviewed_at: row.reviewed_at,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

struct PreparedTopic {
    title: String,
    content: String,
    asset_ids: Vec<i64>,
    images: Vec<CommunityImage>,
    hit_words: Vec<String>,
}

impl MarketingService {
    async fn prepare_topic(&self, input: &TopicInput) -> Result<PreparedTopic, AppError> {
        input.validate()?;
        let title = input.title.trim().to_string();
        let content = input.content.trim().to_string();
        if title.is_empty() || content.is_empty() {
            return Err(AppError::validation("title", "标题与正文必填"));
        }
        let resolved = self.resolve_assets_required(&input.asset_ids).await?;
        let images: Vec<CommunityImage> = input
            .asset_ids
            .iter()
            .filter_map(|asset_id| {
                resolved.get(asset_id).map(|info| CommunityImage {
                    asset_id: *asset_id,
                    url: info.url.clone(),
                })
            })
            .collect();
        let hit_words = scan_sensitive_words(&format!("{title}\n{content}"));
        Ok(PreparedTopic {
            title,
            content,
            asset_ids: input.asset_ids.clone(),
            images,
            hit_words,
        })
    }

    async fn sync_topic_refs(
        &self,
        topic_id: i64,
        old_refs: &[(i64, String)],
        new_refs: &[(i64, String)],
    ) -> Result<(), AppError> {
        self.assets
            .sync_references("community", "topic", topic_id, None, old_refs, new_refs)
            .await
            .map_err(Self::map_asset_error)
    }

    async fn sync_topic_refs_on(
        &self,
        conn: &mut PgConnection,
        topic_id: i64,
        old_refs: &[(i64, String)],
        new_refs: &[(i64, String)],
    ) -> Result<(), AppError> {
        if let Some(service) = &self.realtime_assets {
            return service
                .sync_references_on(
                    conn,
                    "community",
                    "topic",
                    topic_id,
                    None,
                    old_refs,
                    new_refs,
                )
                .await;
        }
        self.sync_topic_refs(topic_id, old_refs, new_refs).await
    }

    async fn fetch_topic_row(
        &self,
        conn: &mut PgConnection,
        id: i64,
        for_update: bool,
    ) -> Result<Option<CommunityTopicRow>, AppError> {
        let lock = if for_update { " FOR UPDATE" } else { "" };
        sqlx::query_as::<_, CommunityTopicRow>(&format!(
            "SELECT {TOPIC_COLUMNS} FROM community_topic t WHERE t.id = $1{lock}"
        ))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)
    }

    async fn fetch_comment_row(
        &self,
        conn: &mut PgConnection,
        id: i64,
        for_update: bool,
    ) -> Result<Option<CommunityCommentRow>, AppError> {
        let lock = if for_update { " FOR UPDATE" } else { "" };
        sqlx::query_as::<_, CommunityCommentRow>(&format!(
            "SELECT {COMMENT_COLUMNS} FROM community_comment c WHERE c.id = $1{lock}"
        ))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)
    }

    #[allow(clippy::too_many_arguments)]
    async fn insert_audit_log(
        &self,
        conn: &mut PgConnection,
        target_type: &str,
        target_id: i64,
        action: &str,
        from_status: Option<&str>,
        to_status: &str,
        operator: &str,
        operator_id: Option<i64>,
        reason: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<(), AppError> {
        sqlx::query(
            "INSERT INTO audit_log \
             (target_type, target_id, action, from_status, to_status, operator, operator_id, \
              reason, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(target_type)
        .bind(target_id)
        .bind(action)
        .bind(from_status)
        .bind(to_status)
        .bind(truncate_chars(operator, 64))
        .bind(operator_id)
        .bind(reason.map(|value| truncate_chars(value, 200)))
        .bind(now)
        .execute(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        Ok(())
    }

    // ---------------- 小程序：主题与评论 ----------------

    pub async fn mp_list_topics(
        &self,
        viewer: i64,
        query: CommunityTopicQuery,
    ) -> Result<CommunityTopicListResponse, AppError> {
        let (page, page_size) = normalize_page(query.page, query.page_size, 20, 50);
        let offset = page_offset(page, page_size);
        let keyword =
            clean_text(query.keyword.as_deref()).map(|value| format!("%{}%", escape_like(&value)));
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM community_topic t \
             WHERE (t.status = 'approved' OR (t.user_id = $1 AND t.status IN ('pending', 'rejected'))) \
               AND ($2::text IS NULL OR t.title ILIKE $2 ESCAPE '\\' OR t.content ILIKE $2 ESCAPE '\\')",
        )
        .bind(viewer)
        .bind(&keyword)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let rows: Vec<TopicWithCountRow> = sqlx::query_as(
            "SELECT t.id, t.user_id, t.title, t.content, t.images, t.asset_ids, t.status, \
             t.reject_reason, t.hit_words, t.resubmit_of, t.reviewed_by, t.reviewed_at, \
             t.created_at, t.updated_at, \
             (SELECT COUNT(*) FROM community_comment c \
              WHERE c.topic_id = t.id AND c.status = 'approved') AS comment_count \
             FROM community_topic t \
             WHERE (t.status = 'approved' OR (t.user_id = $1 AND t.status IN ('pending', 'rejected'))) \
               AND ($2::text IS NULL OR t.title ILIKE $2 ESCAPE '\\' OR t.content ILIKE $2 ESCAPE '\\') \
             ORDER BY t.created_at DESC, t.id DESC LIMIT $3 OFFSET $4",
        )
        .bind(viewer)
        .bind(&keyword)
        .bind(page_size as i64)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let pairs: Vec<(CommunityTopicRow, i64)> =
            rows.into_iter().map(TopicWithCountRow::into_row).collect();
        let author_ids: Vec<i64> = pairs.iter().map(|(row, _)| row.user_id).collect();
        let authors = load_authors(&mut conn, &author_ids).await?;
        drop(conn);
        let items = pairs
            .into_iter()
            .map(|(row, count)| {
                let author = author_or_default(&authors, row.user_id);
                topic_item_from(row, count, author, Some(viewer), false)
            })
            .collect();
        Ok(CommunityTopicListResponse {
            items,
            total,
            page,
            page_size,
            has_more: offset + (page_size as i64) < total,
        })
    }

    pub async fn mp_get_topic(
        &self,
        viewer: i64,
        id: i64,
    ) -> Result<CommunityTopicDetail, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let row: Option<TopicWithCountRow> = sqlx::query_as(
            "SELECT t.id, t.user_id, t.title, t.content, t.images, t.asset_ids, t.status, \
             t.reject_reason, t.hit_words, t.resubmit_of, t.reviewed_by, t.reviewed_at, \
             t.created_at, t.updated_at, \
             (SELECT COUNT(*) FROM community_comment c \
              WHERE c.topic_id = t.id AND c.status = 'approved') AS comment_count \
             FROM community_topic t WHERE t.id = $1",
        )
        .bind(id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let Some(row) = row else {
            return Err(AppError::not_found("TOPIC_NOT_FOUND", "主题不存在"));
        };
        let (topic_row, count) = row.into_row();
        let is_own = topic_row.user_id == viewer;
        // 待审/已拒绝仅作者可见；已隐藏对所有人不可见。
        if topic_row.status == COMMUNITY_STATUS_HIDDEN
            || (topic_row.status != COMMUNITY_STATUS_APPROVED && !is_own)
        {
            return Err(AppError::not_found("TOPIC_NOT_FOUND", "主题不存在"));
        }
        let authors = load_authors(&mut conn, &[topic_row.user_id]).await?;
        let author = author_or_default(&authors, topic_row.user_id);
        let can_see_comments = topic_row.status == COMMUNITY_STATUS_APPROVED;
        let comments = if can_see_comments {
            let rows: Vec<CommunityCommentRow> = sqlx::query_as(&format!(
                "SELECT {COMMENT_COLUMNS} FROM community_comment c \
                 WHERE c.topic_id = $1 \
                   AND (c.status = 'approved' OR (c.user_id = $2 AND c.status IN ('pending', 'rejected'))) \
                 ORDER BY c.created_at ASC, c.id ASC"
            ))
            .bind(id)
            .bind(viewer)
            .fetch_all(&mut *conn)
            .await
            .map_err(Self::db_error)?;
            let ids: Vec<i64> = rows.iter().map(|row| row.user_id).collect();
            let comment_authors = load_authors(&mut conn, &ids).await?;
            rows.into_iter()
                .map(|row| {
                    let author = author_or_default(&comment_authors, row.user_id);
                    comment_item_from(row, author, Some(viewer), false)
                })
                .collect()
        } else {
            Vec::new()
        };
        Ok(CommunityTopicDetail {
            topic: topic_item_from(topic_row, count, author, Some(viewer), false),
            comments,
        })
    }

    async fn author_of(&self, user_id: i64) -> Result<AuthorBrief, AppError> {
        let row: Option<UserBriefRow> = sqlx::query_as(
            "SELECT id, user_no, nickname, avatar_url, status FROM \"user\" WHERE id = $1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(row.map(UserBriefRow::into_author).unwrap_or(AuthorBrief {
            user_id,
            user_no: format!("U{:06}", user_id),
            nickname: "用户".to_string(),
            avatar_url: String::new(),
        }))
    }

    pub async fn mp_create_topic(
        &self,
        user_id: i64,
        req: CreateTopicRequest,
    ) -> Result<CommunityTopicItem, AppError> {
        let input = TopicInput {
            title: req.title,
            content: req.content,
            asset_ids: req.asset_ids,
        };
        let prepared = self.prepare_topic(&input).await?;
        let author = self.author_of(user_id).await?;
        let user_no = author.user_no.clone();
        let now = self.now();
        let hit_words_json = json_list(&prepared.hit_words);
        let images_json = json_list(&prepared.images);
        let asset_ids_json = json_list(&prepared.asset_ids);
        let operator = format!("user:{user_no}");
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let row: (i64, DateTime<Utc>, DateTime<Utc>) = sqlx::query_as(
            "INSERT INTO community_topic \
             (user_id, title, content, images, asset_ids, status, reject_reason, hit_words, \
              resubmit_of, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, 'pending', NULL, $6, NULL, $7, $7) \
             RETURNING id, created_at, updated_at",
        )
        .bind(user_id)
        .bind(&prepared.title)
        .bind(&prepared.content)
        .bind(&images_json)
        .bind(&asset_ids_json)
        .bind(&hit_words_json)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        self.insert_audit_log(
            &mut tx,
            AUDIT_TARGET_TOPIC,
            row.0,
            AUDIT_ACTION_SUBMIT,
            None,
            COMMUNITY_STATUS_PENDING,
            &operator,
            None,
            None,
            now,
        )
        .await?;
        let new_refs = topic_refs(&prepared.asset_ids);
        if let Err(err) = self
            .sync_topic_refs_on(&mut tx, row.0, &[], &new_refs)
            .await
        {
            tx.rollback().await.ok();
            let _ = self.sync_topic_refs(row.0, &new_refs, &[]).await;
            return Err(err);
        }
        if let Err(err) = tx.commit().await {
            let _ = self.sync_topic_refs(row.0, &new_refs, &[]).await;
            return Err(Self::db_error(err));
        }
        Ok(CommunityTopicItem {
            id: row.0,
            user_id,
            author,
            title: prepared.title,
            content: prepared.content,
            images: prepared.images,
            asset_ids: prepared.asset_ids,
            status: COMMUNITY_STATUS_PENDING.to_string(),
            reject_reason: None,
            hit_words: prepared.hit_words,
            resubmit_of: None,
            reviewed_at: None,
            created_at: row.1,
            updated_at: row.2,
            comment_count: 0,
            is_own: true,
        })
    }

    /// 被拒绝主题修改重提：每次生成新的待审记录（resubmit_of 指向旧记录），旧记录与拒绝理由保留。
    pub async fn mp_resubmit_topic(
        &self,
        user_id: i64,
        id: i64,
        req: ResubmitTopicRequest,
    ) -> Result<CommunityTopicItem, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let old = self
            .fetch_topic_row(&mut conn, id, false)
            .await?
            .ok_or_else(|| AppError::not_found("TOPIC_NOT_FOUND", "主题不存在"))?;
        drop(conn);
        if old.user_id != user_id || old.status == COMMUNITY_STATUS_HIDDEN {
            return Err(AppError::not_found("TOPIC_NOT_FOUND", "主题不存在"));
        }
        if old.status != COMMUNITY_STATUS_REJECTED {
            return Err(AppError::conflict(
                "TOPIC_NOT_REJECTED",
                "仅已拒绝的主题可重新提交",
            ));
        }
        let input = TopicInput {
            title: req.title,
            content: req.content,
            asset_ids: req.asset_ids,
        };
        let prepared = self.prepare_topic(&input).await?;
        let author = self.author_of(user_id).await?;
        let user_no = author.user_no.clone();
        let now = self.now();
        let hit_words_json = json_list(&prepared.hit_words);
        let images_json = json_list(&prepared.images);
        let asset_ids_json = json_list(&prepared.asset_ids);
        let operator = format!("user:{user_no}");
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let row: (i64, DateTime<Utc>, DateTime<Utc>) = sqlx::query_as(
            "INSERT INTO community_topic \
             (user_id, title, content, images, asset_ids, status, reject_reason, hit_words, \
              resubmit_of, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, 'pending', NULL, $6, $7, $8, $8) \
             RETURNING id, created_at, updated_at",
        )
        .bind(user_id)
        .bind(&prepared.title)
        .bind(&prepared.content)
        .bind(&images_json)
        .bind(&asset_ids_json)
        .bind(&hit_words_json)
        .bind(old.id)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        self.insert_audit_log(
            &mut tx,
            AUDIT_TARGET_TOPIC,
            row.0,
            AUDIT_ACTION_RESUBMIT,
            Some(COMMUNITY_STATUS_REJECTED),
            COMMUNITY_STATUS_PENDING,
            &operator,
            None,
            None,
            now,
        )
        .await?;
        let new_refs = topic_refs(&prepared.asset_ids);
        if let Err(err) = self
            .sync_topic_refs_on(&mut tx, row.0, &[], &new_refs)
            .await
        {
            tx.rollback().await.ok();
            let _ = self.sync_topic_refs(row.0, &new_refs, &[]).await;
            return Err(err);
        }
        if let Err(err) = tx.commit().await {
            let _ = self.sync_topic_refs(row.0, &new_refs, &[]).await;
            return Err(Self::db_error(err));
        }
        Ok(CommunityTopicItem {
            id: row.0,
            user_id,
            author,
            title: prepared.title,
            content: prepared.content,
            images: prepared.images,
            asset_ids: prepared.asset_ids,
            status: COMMUNITY_STATUS_PENDING.to_string(),
            reject_reason: None,
            hit_words: prepared.hit_words,
            resubmit_of: Some(old.id),
            reviewed_at: None,
            created_at: row.1,
            updated_at: row.2,
            comment_count: 0,
            is_own: true,
        })
    }

    pub async fn mp_create_comment(
        &self,
        user_id: i64,
        topic_id: i64,
        req: CreateCommentRequest,
    ) -> Result<CommunityCommentItem, AppError> {
        let content = validate_comment_content(&req.content)?;
        let author = self.author_of(user_id).await?;
        let user_no = author.user_no.clone();
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let topic = self.fetch_topic_row(&mut tx, topic_id, false).await?;
        let Some(topic) = topic else {
            tx.rollback().await.ok();
            return Err(AppError::not_found("TOPIC_NOT_FOUND", "主题不存在"));
        };
        if topic.status == COMMUNITY_STATUS_HIDDEN {
            tx.rollback().await.ok();
            return Err(AppError::not_found("TOPIC_NOT_FOUND", "主题不存在"));
        }
        if topic.status != COMMUNITY_STATUS_APPROVED {
            tx.rollback().await.ok();
            return Err(AppError::conflict(
                "TOPIC_NOT_APPROVED",
                "仅已通过审核的主题可发表评论",
            ));
        }
        let hit_words = scan_sensitive_words(&content);
        let hit_words_json = json_list(&hit_words);
        let operator = format!("user:{user_no}");
        let row: (i64, DateTime<Utc>, DateTime<Utc>) = sqlx::query_as(
            "INSERT INTO community_comment \
             (topic_id, user_id, content, status, reject_reason, hit_words, created_at, updated_at) \
             VALUES ($1, $2, $3, 'pending', NULL, $4, $5, $5) \
             RETURNING id, created_at, updated_at",
        )
        .bind(topic_id)
        .bind(user_id)
        .bind(&content)
        .bind(&hit_words_json)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        self.insert_audit_log(
            &mut tx,
            AUDIT_TARGET_COMMENT,
            row.0,
            AUDIT_ACTION_SUBMIT,
            None,
            COMMUNITY_STATUS_PENDING,
            &operator,
            None,
            None,
            now,
        )
        .await?;
        tx.commit().await.map_err(Self::db_error)?;
        Ok(CommunityCommentItem {
            id: row.0,
            topic_id,
            user_id,
            author,
            content,
            status: COMMUNITY_STATUS_PENDING.to_string(),
            reject_reason: None,
            hit_words,
            created_at: row.1,
            updated_at: row.2,
            is_own: true,
        })
    }

    pub async fn mp_list_my_topics(
        &self,
        user_id: i64,
        query: CommunityTopicQuery,
    ) -> Result<CommunityTopicListResponse, AppError> {
        let (page, page_size) = normalize_page(query.page, query.page_size, 20, 50);
        let offset = page_offset(page, page_size);
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM community_topic t \
             WHERE t.user_id = $1 AND t.status IN ('pending', 'approved', 'rejected')",
        )
        .bind(user_id)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let rows: Vec<TopicWithCountRow> = sqlx::query_as(
            "SELECT t.id, t.user_id, t.title, t.content, t.images, t.asset_ids, t.status, \
             t.reject_reason, t.hit_words, t.resubmit_of, t.reviewed_by, t.reviewed_at, \
             t.created_at, t.updated_at, \
             (SELECT COUNT(*) FROM community_comment c \
              WHERE c.topic_id = t.id AND c.status = 'approved') AS comment_count \
             FROM community_topic t \
             WHERE t.user_id = $1 AND t.status IN ('pending', 'approved', 'rejected') \
             ORDER BY t.created_at DESC, t.id DESC LIMIT $2 OFFSET $3",
        )
        .bind(user_id)
        .bind(page_size as i64)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let authors = load_authors(&mut conn, &[user_id]).await?;
        drop(conn);
        let author = author_or_default(&authors, user_id);
        let items = rows
            .into_iter()
            .map(|row| {
                let (topic, count) = row.into_row();
                topic_item_from(topic, count, author.clone(), Some(user_id), false)
            })
            .collect();
        Ok(CommunityTopicListResponse {
            items,
            total,
            page,
            page_size,
            has_more: offset + (page_size as i64) < total,
        })
    }

    // ---------------- 后台：审核列表、详情、通过/拒绝/隐藏 ----------------

    pub async fn admin_list_community(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        query: AdminCommunityQuery,
    ) -> Result<AdminCommunityListResponse, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_READ,
            "community.list",
            "community",
            meta,
        )
        .await?;
        let (page, page_size) = normalize_page(query.page, query.page_size, 20, 100);
        let offset = page_offset(page, page_size);
        let kind = clean_filter(query.kind.as_deref());
        if let Some(kind) = &kind {
            if kind != AUDIT_TARGET_TOPIC && kind != AUDIT_TARGET_COMMENT {
                return Err(AppError::validation(
                    "type",
                    "内容类型仅支持 topic / comment",
                ));
            }
        }
        let status = clean_filter(query.status.as_deref());
        if let Some(status) = &status {
            validate_community_status(status)?;
        }
        let keyword =
            clean_text(query.keyword.as_deref()).map(|value| format!("%{}%", escape_like(&value)));
        let union = "SELECT 'topic'::text AS target_type, t.id, NULL::bigint AS topic_id, \
                t.title, t.content, t.images, t.asset_ids, t.user_id, t.status, t.hit_words, \
                t.reject_reason, t.resubmit_of, t.reviewed_at, t.created_at, t.updated_at \
            FROM community_topic t \
            UNION ALL \
            SELECT 'comment'::text AS target_type, c.id, c.topic_id, t.title, c.content, \
                '[]'::jsonb AS images, '[]'::jsonb AS asset_ids, c.user_id, c.status, \
                c.hit_words, c.reject_reason, NULL::bigint AS resubmit_of, c.reviewed_at, \
                c.created_at, c.updated_at \
            FROM community_comment c JOIN community_topic t ON t.id = c.topic_id";
        let where_clause = "WHERE ($1::text IS NULL OR x.target_type = $1) \
             AND ($2::text IS NULL OR x.status = $2) \
             AND ($3::text IS NULL OR x.title ILIKE $3 ESCAPE '\\' OR x.content ILIKE $3 ESCAPE '\\' \
                  OR COALESCE(u.nickname, '') ILIKE $3 ESCAPE '\\' OR COALESCE(u.user_no, '') ILIKE $3 ESCAPE '\\')";
        let total: i64 = sqlx::query_scalar(&format!(
            "SELECT COUNT(*) FROM ({union}) x LEFT JOIN \"user\" u ON u.id = x.user_id {where_clause}"
        ))
        .bind(&kind)
        .bind(&status)
        .bind(&keyword)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let rows: Vec<AdminCommunityRow> = sqlx::query_as(&format!(
            "SELECT x.target_type, x.id, x.topic_id, x.title, x.content, x.images, x.asset_ids, \
             x.user_id, x.status, x.hit_words, x.reject_reason, x.resubmit_of, x.reviewed_at, \
             x.created_at, x.updated_at, u.user_no AS author_user_no, \
             u.nickname AS author_nickname, u.avatar_url AS author_avatar_url \
             FROM ({union}) x LEFT JOIN \"user\" u ON u.id = x.user_id {where_clause} \
             ORDER BY x.created_at DESC, x.id DESC LIMIT $4 OFFSET $5"
        ))
        .bind(&kind)
        .bind(&status)
        .bind(&keyword)
        .bind(page_size as i64)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let summary = self.community_summary().await?;
        Ok(AdminCommunityListResponse {
            items: rows.into_iter().map(AdminCommunityRow::into_item).collect(),
            total,
            page,
            page_size,
            has_more: offset + (page_size as i64) < total,
            summary,
        })
    }

    async fn community_summary(&self) -> Result<CommunitySummary, AppError> {
        let now = self.now();
        let day_start = shanghai_day_start(shanghai_date(now));
        let day_end = day_start + chrono::Duration::days(1);
        let row: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT \
             (SELECT COUNT(*) FROM community_topic WHERE status = 'pending') + \
             (SELECT COUNT(*) FROM community_comment WHERE status = 'pending'), \
             (SELECT COUNT(*) FROM community_topic WHERE status = 'approved' \
                  AND reviewed_at >= $1 AND reviewed_at < $2) + \
             (SELECT COUNT(*) FROM community_comment WHERE status = 'approved' \
                  AND reviewed_at >= $1 AND reviewed_at < $2), \
             (SELECT COUNT(*) FROM community_topic WHERE status = 'rejected' \
                  AND reviewed_at >= $1 AND reviewed_at < $2) + \
             (SELECT COUNT(*) FROM community_comment WHERE status = 'rejected' \
                  AND reviewed_at >= $1 AND reviewed_at < $2), \
             (SELECT COUNT(*) FROM community_topic WHERE status = 'pending' \
                  AND jsonb_array_length(hit_words) > 0) + \
             (SELECT COUNT(*) FROM community_comment WHERE status = 'pending' \
                  AND jsonb_array_length(hit_words) > 0)",
        )
        .bind(day_start)
        .bind(day_end)
        .fetch_one(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(CommunitySummary {
            pending_count: row.0,
            today_approved: row.1,
            today_rejected: row.2,
            hit_pending_count: row.3,
        })
    }

    async fn load_audit_logs(
        &self,
        conn: &mut PgConnection,
        target_type: &str,
        target_id: i64,
    ) -> Result<Vec<AuditLogItem>, AppError> {
        let rows: Vec<AuditLogRow> = sqlx::query_as(
            "SELECT id, target_type, target_id, action, from_status, to_status, operator, \
             operator_id, reason, created_at FROM audit_log \
             WHERE target_type = $1 AND target_id = $2 ORDER BY id ASC",
        )
        .bind(target_type)
        .bind(target_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        Ok(rows.into_iter().map(AuditLogRow::into_item).collect())
    }

    pub async fn admin_get_topic(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        id: i64,
    ) -> Result<AdminTopicDetail, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_READ,
            "community.read",
            "community",
            meta,
        )
        .await?;
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let topic = self
            .fetch_topic_row(&mut conn, id, false)
            .await?
            .ok_or_else(|| AppError::not_found("TOPIC_NOT_FOUND", "主题不存在"))?;
        let authors = load_authors(&mut conn, &[topic.user_id]).await?;
        let topic_author = author_or_default(&authors, topic.user_id);
        let topic_item = admin_item_from_topic(topic, topic_author);
        let comments: Vec<CommunityCommentRow> = sqlx::query_as(&format!(
            "SELECT {COMMENT_COLUMNS} FROM community_comment c \
             WHERE c.topic_id = $1 ORDER BY c.created_at ASC, c.id ASC"
        ))
        .bind(id)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let comment_ids: Vec<i64> = comments.iter().map(|row| row.user_id).collect();
        let comment_authors = load_authors(&mut conn, &comment_ids).await?;
        let topic_title = topic_item.title.clone();
        let comment_items: Vec<AdminCommunityItem> = comments
            .into_iter()
            .map(|row| {
                let author = author_or_default(&comment_authors, row.user_id);
                admin_item_from_comment(row, topic_title.clone(), author)
            })
            .collect();
        let audit_logs = self
            .load_audit_logs(&mut conn, AUDIT_TARGET_TOPIC, id)
            .await?;
        Ok(AdminTopicDetail {
            topic: topic_item,
            comments: comment_items,
            audit_logs,
        })
    }

    pub async fn admin_get_comment(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        id: i64,
    ) -> Result<AdminCommentDetail, AppError> {
        self.require_permission(
            actor,
            PERM_MARKETING_READ,
            "community.read",
            "community",
            meta,
        )
        .await?;
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let comment = self
            .fetch_comment_row(&mut conn, id, false)
            .await?
            .ok_or_else(|| AppError::not_found("COMMENT_NOT_FOUND", "评论不存在"))?;
        let topic = self
            .fetch_topic_row(&mut conn, comment.topic_id, false)
            .await?
            .ok_or_else(|| AppError::not_found("TOPIC_NOT_FOUND", "主题不存在"))?;
        let authors = load_authors(&mut conn, &[comment.user_id, topic.user_id]).await?;
        let comment_author = author_or_default(&authors, comment.user_id);
        let topic_author = author_or_default(&authors, topic.user_id);
        let topic_item = admin_item_from_topic(topic, topic_author);
        let comment_item =
            admin_item_from_comment(comment, topic_item.title.clone(), comment_author);
        let audit_logs = self
            .load_audit_logs(&mut conn, AUDIT_TARGET_COMMENT, id)
            .await?;
        Ok(AdminCommentDetail {
            comment: comment_item,
            topic: topic_item,
            audit_logs,
        })
    }

    /// 审核动作：通过（pending→approved）、拒绝（pending→rejected，必须填理由）、
    /// 隐藏（approved→hidden）。所有动作写审核日志与操作日志。
    pub async fn admin_review_community(
        &self,
        actor: &AdminMarketingActor,
        meta: &RequestMeta,
        target_type: &str,
        id: i64,
        action: &str,
        reason_raw: Option<&str>,
    ) -> Result<AdminCommunityItem, AppError> {
        let (log_action, op_action, expected_from, to_status): (
            &'static str,
            &'static str,
            &str,
            &str,
        ) = match action {
            "approve" => (
                "community.approve",
                "community.approve",
                COMMUNITY_STATUS_PENDING,
                COMMUNITY_STATUS_APPROVED,
            ),
            "reject" => (
                "community.reject",
                "community.reject",
                COMMUNITY_STATUS_PENDING,
                COMMUNITY_STATUS_REJECTED,
            ),
            "hide" => (
                "community.hide",
                "community.hide",
                COMMUNITY_STATUS_APPROVED,
                COMMUNITY_STATUS_HIDDEN,
            ),
            _ => {
                return Err(AppError::validation(
                    "action",
                    "审核动作仅支持 approve / reject / hide",
                ))
            }
        };
        let object_type = if target_type == AUDIT_TARGET_TOPIC {
            "community_topic"
        } else if target_type == AUDIT_TARGET_COMMENT {
            "community_comment"
        } else {
            return Err(AppError::validation(
                "target_type",
                "仅支持 topic / comment",
            ));
        };
        self.require_permission(
            actor,
            PERM_MARKETING_COMMUNITY,
            log_action,
            object_type,
            meta,
        )
        .await?;
        let reason: Option<String> = if action == "reject" {
            Some(validate_reject_reason(reason_raw)?)
        } else {
            reason_raw
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(|value| truncate_chars(value, 200))
        };
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let (before_status, title_or_content): (String, String) =
            if target_type == AUDIT_TARGET_TOPIC {
                let row = self
                    .fetch_topic_row(&mut tx, id, true)
                    .await?
                    .ok_or_else(|| AppError::not_found("TOPIC_NOT_FOUND", "主题不存在"))?;
                (row.status, row.title)
            } else {
                let row = self
                    .fetch_comment_row(&mut tx, id, true)
                    .await?
                    .ok_or_else(|| AppError::not_found("COMMENT_NOT_FOUND", "评论不存在"))?;
                (row.status, truncate_chars(&row.content, 60))
            };
        if before_status != expected_from {
            tx.rollback().await.ok();
            return Err(
                AppError::conflict("COMMUNITY_STATUS_INVALID", "当前状态不允许该审核操作")
                    .with_details(json!({
                        "current_status": before_status,
                        "action": action,
                    })),
            );
        }
        if target_type == AUDIT_TARGET_TOPIC {
            if action == "reject" {
                sqlx::query(
                    "UPDATE community_topic SET status = $2, reject_reason = $3, \
                     reviewed_by = $4, reviewed_at = $5, updated_at = $5 WHERE id = $1",
                )
                .bind(id)
                .bind(to_status)
                .bind(&reason)
                .bind(actor.operator_id)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(Self::db_error)?;
            } else if action == "approve" {
                sqlx::query(
                    "UPDATE community_topic SET status = $2, reject_reason = NULL, \
                     reviewed_by = $3, reviewed_at = $4, updated_at = $4 WHERE id = $1",
                )
                .bind(id)
                .bind(to_status)
                .bind(actor.operator_id)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(Self::db_error)?;
            } else {
                sqlx::query(
                    "UPDATE community_topic SET status = $2, reject_reason = COALESCE($3, reject_reason), \
                     reviewed_by = $4, reviewed_at = $5, updated_at = $5 WHERE id = $1",
                )
                .bind(id)
                .bind(to_status)
                .bind(&reason)
                .bind(actor.operator_id)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(Self::db_error)?;
            }
        } else if action == "reject" {
            sqlx::query(
                "UPDATE community_comment SET status = $2, reject_reason = $3, \
                 reviewed_by = $4, reviewed_at = $5, updated_at = $5 WHERE id = $1",
            )
            .bind(id)
            .bind(to_status)
            .bind(&reason)
            .bind(actor.operator_id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        } else if action == "approve" {
            sqlx::query(
                "UPDATE community_comment SET status = $2, reject_reason = NULL, \
                 reviewed_by = $3, reviewed_at = $4, updated_at = $4 WHERE id = $1",
            )
            .bind(id)
            .bind(to_status)
            .bind(actor.operator_id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        } else {
            sqlx::query(
                "UPDATE community_comment SET status = $2, reject_reason = COALESCE($3, reject_reason), \
                 reviewed_by = $4, reviewed_at = $5, updated_at = $5 WHERE id = $1",
            )
            .bind(id)
            .bind(to_status)
            .bind(&reason)
            .bind(actor.operator_id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        }
        self.insert_audit_log(
            &mut tx,
            target_type,
            id,
            action,
            Some(&before_status),
            to_status,
            &actor.operator_name,
            Some(actor.operator_id),
            reason.as_deref(),
            now,
        )
        .await?;
        tx.commit().await.map_err(Self::db_error)?;

        self.record_admin_action(
            actor,
            op_action,
            object_type,
            id,
            Some(title_or_content),
            Some(json!({"status": before_status})),
            Some(json!({"status": to_status, "reason": reason})),
        )
        .await;

        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        if target_type == AUDIT_TARGET_TOPIC {
            let row = self
                .fetch_topic_row(&mut conn, id, false)
                .await?
                .ok_or_else(|| AppError::not_found("TOPIC_NOT_FOUND", "主题不存在"))?;
            let authors = load_authors(&mut conn, &[row.user_id]).await?;
            let author = author_or_default(&authors, row.user_id);
            Ok(admin_item_from_topic(row, author))
        } else {
            let row = self
                .fetch_comment_row(&mut conn, id, false)
                .await?
                .ok_or_else(|| AppError::not_found("COMMENT_NOT_FOUND", "评论不存在"))?;
            let topic_title: Option<String> =
                sqlx::query_scalar("SELECT title FROM community_topic WHERE id = $1")
                    .bind(row.topic_id)
                    .fetch_optional(&mut *conn)
                    .await
                    .map_err(Self::db_error)?
                    .flatten();
            let authors = load_authors(&mut conn, &[row.user_id]).await?;
            let author = author_or_default(&authors, row.user_id);
            Ok(admin_item_from_comment(
                row,
                topic_title.unwrap_or_default(),
                author,
            ))
        }
    }
}

fn topic_refs(asset_ids: &[i64]) -> Vec<(i64, String)> {
    asset_ids
        .iter()
        .map(|asset_id| (*asset_id, "images".to_string()))
        .collect()
}
