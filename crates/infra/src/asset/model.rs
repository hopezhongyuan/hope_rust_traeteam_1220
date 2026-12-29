use chrono::{DateTime, Utc};
use shop_domain::asset::{size_warning, AssetGroupItem, AssetItem, AssetReferenceView};
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow)]
pub struct AssetGroupRow {
    pub id: i64,
    pub name: String,
    pub sort: i32,
    pub asset_count: i32,
    pub created_by: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<&AssetGroupRow> for AssetGroupItem {
    fn from(row: &AssetGroupRow) -> Self {
        Self {
            id: row.id,
            name: row.name.clone(),
            sort: row.sort,
            asset_count: row.asset_count,
            created_by: row.created_by,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct AssetRow {
    pub id: i64,
    pub group_id: Option<i64>,
    pub name: String,
    pub object_key: String,
    pub url: String,
    pub mime: String,
    pub ext: String,
    pub bytes: i32,
    pub width: i32,
    pub height: i32,
    pub ref_count: i32,
    pub uploaded_by: i64,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
    pub deleted_by: Option<i64>,
}

#[derive(Debug, Clone, FromRow)]
pub struct AssetViewRow {
    pub id: i64,
    pub group_id: Option<i64>,
    pub group_name: Option<String>,
    pub name: String,
    pub object_key: String,
    pub url: String,
    pub mime: String,
    pub ext: String,
    pub bytes: i32,
    pub width: i32,
    pub height: i32,
    pub ref_count: i32,
    pub uploaded_by: i64,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
    pub deleted_by: Option<i64>,
}

impl AssetViewRow {
    pub fn to_item(&self) -> AssetItem {
        AssetItem {
            id: self.id,
            name: self.name.clone(),
            group_id: self.group_id,
            group_name: self.group_name.clone(),
            object_key: self.object_key.clone(),
            url: self.url.clone(),
            thumbnail_url: None,
            mime: self.mime.clone(),
            ext: self.ext.clone(),
            bytes: i64::from(self.bytes),
            width: self.width,
            height: self.height,
            ref_count: self.ref_count,
            uploaded_by: self.uploaded_by,
            status: self.status.clone(),
            size_warning: size_warning(self.width, self.height),
            created_at: self.created_at,
            updated_at: self.updated_at,
            deleted_at: self.deleted_at,
            deleted_by: self.deleted_by,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct AssetReferenceRow {
    pub id: i64,
    pub asset_id: i64,
    pub module: String,
    pub target_type: String,
    pub target_id: i64,
    pub target_no: Option<String>,
    pub field: String,
    pub created_at: DateTime<Utc>,
}

impl From<&AssetReferenceRow> for AssetReferenceView {
    fn from(row: &AssetReferenceRow) -> Self {
        Self {
            id: row.id,
            asset_id: row.asset_id,
            module: row.module.clone(),
            target_type: row.target_type.clone(),
            target_id: row.target_id,
            target_no: row.target_no.clone(),
            field: row.field.clone(),
            created_at: row.created_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct UploadTaskRow {
    pub id: i64,
    pub idempotency_key: String,
    pub object_key: String,
    pub file_name: String,
    pub status: String,
    pub error_code: Option<String>,
    pub asset_id: Option<i64>,
    pub created_by: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

pub const ASSET_COLUMNS: &str = "id, group_id, name, object_key, url, mime, ext, bytes, width, height, ref_count, uploaded_by, status, created_at, updated_at, deleted_at, deleted_by";

pub const ASSET_VIEW_COLUMNS: &str = "a.id, a.group_id, g.name AS group_name, a.name, a.object_key, a.url, a.mime, a.ext, a.bytes, a.width, a.height, a.ref_count, a.uploaded_by, a.status, a.created_at, a.updated_at, a.deleted_at, a.deleted_by";

pub const GROUP_COLUMNS: &str = "id, name, sort, asset_count, created_by, created_at, updated_at";

pub const REFERENCE_COLUMNS: &str =
    "id, asset_id, module, target_type, target_id, target_no, field, created_at";

pub const TASK_COLUMNS: &str = "id, idempotency_key, object_key, file_name, status, error_code, asset_id, created_by, created_at, updated_at";
