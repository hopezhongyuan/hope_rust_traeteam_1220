//! 05 素材模块领域模型、校验规则与外部契约。

use std::collections::{BTreeMap, HashSet};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize};

use crate::product::AppError;

pub const MAX_UPLOAD_BYTES: u64 = 5 * 1024 * 1024;
pub const DECODE_PREFIX_BYTES: usize = 512 * 1024;
pub const MAX_BATCH_UPLOAD: usize = 20;
pub const MAX_CONCURRENT_UPLOADS: usize = 3;
pub const MIN_RECOMMENDED_SIDE: u32 = 600;
pub const TICKET_TTL_SECS: i64 = 900;
pub const PICKER_DEFAULT_LIMIT: u32 = 9;
pub const MAX_ASSET_NAME_CHARS: usize = 60;
pub const MAX_GROUP_NAME_CHARS: usize = 20;
pub const SOFT_DELETE_RETENTION_DAYS: i64 = 30;
pub const SUPER_ADMIN_PERMISSION: &str = "super_admin";

pub const ALLOWED_MODULES: [&str; 5] = [
    "product",
    "category",
    "decoration",
    "marketing",
    "community",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageKind {
    pub ext: &'static str,
    pub mime: &'static str,
}

pub fn kind_from_ext(raw: &str) -> Option<ImageKind> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => Some(ImageKind {
            ext: "jpg",
            mime: "image/jpeg",
        }),
        "png" => Some(ImageKind {
            ext: "png",
            mime: "image/png",
        }),
        "webp" => Some(ImageKind {
            ext: "webp",
            mime: "image/webp",
        }),
        _ => None,
    }
}

pub fn kind_from_filename(filename: &str) -> Result<ImageKind, AppError> {
    let trimmed = filename.trim();
    let ext = trimmed
        .rsplit_once('.')
        .map(|(_, ext)| ext)
        .ok_or_else(unsupported_type)?;
    kind_from_ext(ext).ok_or_else(unsupported_type)
}

pub fn kind_from_object_key(object_key: &str) -> Option<ImageKind> {
    let filename = object_key.rsplit('/').next().unwrap_or(object_key);
    let (_, ext) = filename.rsplit_once('.')?;
    kind_from_ext(ext)
}

pub fn normalize_mime(raw: &str) -> String {
    raw.trim()
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

pub fn normalize_ext(raw: &str) -> Option<ImageKind> {
    kind_from_ext(raw)
}

fn unsupported_type() -> AppError {
    AppError::unsupported_media_type(
        "ASSET_TYPE_UNSUPPORTED",
        "仅支持 jpg / png / webp 格式的图片",
    )
}

fn mime_mismatch() -> AppError {
    AppError::unsupported_media_type("ASSET_MIME_MISMATCH", "文件真实内容与扩展名或 MIME 不一致")
}

#[derive(Debug, Clone)]
pub struct PreparedUpload {
    pub filename: String,
    pub ext: &'static str,
    pub mime: &'static str,
}

/// 上传凭据发放前的扩展名、MIME 与字节数校验（BR-UP-01/02/03/04）。
pub fn validate_upload_meta(
    filename: &str,
    size_bytes: u64,
    mime: Option<&str>,
) -> Result<PreparedUpload, AppError> {
    let filename = filename.trim().to_string();
    if filename.is_empty() || filename.chars().count() > 255 {
        return Err(AppError::validation(
            "filename",
            "文件名必填且不超过 255 字符",
        ));
    }
    let kind = kind_from_filename(&filename)?;
    if size_bytes == 0 {
        return Err(AppError::validation("size_bytes", "文件大小需大于 0"));
    }
    if size_bytes > MAX_UPLOAD_BYTES {
        return Err(AppError::payload_too_large(
            "ASSET_TOO_LARGE",
            "单张图片不能超过 5MB",
        ));
    }
    if let Some(raw_mime) = mime.filter(|value| !value.trim().is_empty()) {
        let normalized = normalize_mime(raw_mime);
        let allowed = ["image/jpeg", "image/png", "image/webp"];
        if !allowed.contains(&normalized.as_str()) {
            return Err(unsupported_type());
        }
        if normalized != kind.mime {
            return Err(mime_mismatch());
        }
    }
    Ok(PreparedUpload {
        filename,
        ext: kind.ext,
        mime: kind.mime,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageSniff {
    Jpeg,
    Png,
    Webp,
    Gif,
    Unknown,
}

impl ImageSniff {
    pub fn mime(self) -> Option<&'static str> {
        match self {
            ImageSniff::Jpeg => Some("image/jpeg"),
            ImageSniff::Png => Some("image/png"),
            ImageSniff::Webp => Some("image/webp"),
            ImageSniff::Gif => Some("image/gif"),
            ImageSniff::Unknown => None,
        }
    }

    pub fn ext(self) -> Option<&'static str> {
        match self {
            ImageSniff::Jpeg => Some("jpg"),
            ImageSniff::Png => Some("png"),
            ImageSniff::Webp => Some("webp"),
            ImageSniff::Gif => Some("gif"),
            ImageSniff::Unknown => None,
        }
    }
}

/// 根据文件头识别真实图片类型，防止伪造扩展名（BR-UP-03）。
pub fn detect_image_mime(prefix: &[u8]) -> ImageSniff {
    if prefix.len() >= 3 && prefix[0] == 0xFF && prefix[1] == 0xD8 && prefix[2] == 0xFF {
        return ImageSniff::Jpeg;
    }
    if prefix.len() >= 8 && prefix[..8] == [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A] {
        return ImageSniff::Png;
    }
    if prefix.len() >= 12 && &prefix[..4] == b"RIFF" && &prefix[8..12] == b"WEBP" {
        return ImageSniff::Webp;
    }
    if prefix.len() >= 6 && (&prefix[..6] == b"GIF87a" || &prefix[..6] == b"GIF89a") {
        return ImageSniff::Gif;
    }
    ImageSniff::Unknown
}

/// 从图片文件头解码真实宽高（支持 JPEG / PNG / WebP），无法解析返回 None。
pub fn decode_image_dimensions(kind: ImageKind, bytes: &[u8]) -> Option<(u32, u32)> {
    match kind.ext {
        "png" => decode_png_dimensions(bytes),
        "jpg" => decode_jpeg_dimensions(bytes),
        "webp" => decode_webp_dimensions(bytes),
        _ => None,
    }
}

fn decode_png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 {
        return None;
    }
    if bytes[..8] != [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A] {
        return None;
    }
    if &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    (width > 0 && height > 0).then_some((width, height))
}

fn decode_jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let mut pos = 2usize;
    let mut orientation: Option<u8> = None;
    while pos < bytes.len() {
        if bytes[pos] != 0xFF {
            return None;
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            return None;
        }
        let marker = bytes[pos];
        pos += 1;
        if marker == 0xD8 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            continue;
        }
        if marker == 0xD9 || marker == 0xDA {
            return None;
        }
        if pos + 2 > bytes.len() {
            return None;
        }
        let seg_len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > bytes.len() {
            return None;
        }
        if marker == 0xE1 && orientation.is_none() {
            if let Some(tiff) = bytes[pos + 2..pos + seg_len].strip_prefix(b"Exif\0\0") {
                orientation = parse_exif_orientation(tiff);
            }
        }
        if matches!(
            marker,
            0xC0 | 0xC1
                | 0xC2
                | 0xC3
                | 0xC5
                | 0xC6
                | 0xC7
                | 0xC9
                | 0xCA
                | 0xCB
                | 0xCD
                | 0xCE
                | 0xCF
        ) {
            if seg_len < 7 {
                return None;
            }
            let mut height = u16::from_be_bytes([bytes[pos + 3], bytes[pos + 4]]) as u32;
            let mut width = u16::from_be_bytes([bytes[pos + 5], bytes[pos + 6]]) as u32;
            if width == 0 || height == 0 {
                return None;
            }
            // 浏览器 createImageBitmap 按 EXIF 方向显示；5–8 表示存在 90° 旋转，宽高互换以与显示方向一致。
            if matches!(orientation, Some(5..=8)) {
                std::mem::swap(&mut width, &mut height);
            }
            return Some((width, height));
        }
        pos += seg_len;
    }
    None
}

/// 解析 EXIF APP1 载荷（去掉 `Exif\0\0` 后）的 TIFF 结构，读取 IFD0 的 Orientation（0x0112）。
/// 结构不合法或标签缺失时返回 None（按默认方向 1 处理，不影响图片其余校验）。
fn parse_exif_orientation(tiff: &[u8]) -> Option<u8> {
    if tiff.len() < 8 {
        return None;
    }
    let big_endian = match &tiff[..2] {
        b"II" => false,
        b"MM" => true,
        _ => return None,
    };
    let read_u16 = |offset: usize| -> Option<u16> {
        let raw: [u8; 2] = tiff.get(offset..offset.checked_add(2)?)?.try_into().ok()?;
        Some(if big_endian {
            u16::from_be_bytes(raw)
        } else {
            u16::from_le_bytes(raw)
        })
    };
    let read_u32 = |offset: usize| -> Option<u32> {
        let raw: [u8; 4] = tiff.get(offset..offset.checked_add(4)?)?.try_into().ok()?;
        Some(if big_endian {
            u32::from_be_bytes(raw)
        } else {
            u32::from_le_bytes(raw)
        })
    };
    if read_u16(2)? != 42 {
        return None;
    }
    let ifd_offset = read_u32(4)? as usize;
    let count = read_u16(ifd_offset)? as usize;
    for index in 0..count {
        let entry = ifd_offset
            .checked_add(2)?
            .checked_add(index.checked_mul(12)?)?;
        if read_u16(entry)? != 0x0112 {
            continue;
        }
        if read_u16(entry + 2)? != 3 || read_u32(entry + 4)? != 1 {
            return None;
        }
        let orientation = read_u16(entry + 8)?;
        return (1..=8).contains(&orientation).then_some(orientation as u8);
    }
    None
}

fn decode_webp_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 16 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return None;
    }
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let fourcc = &bytes[pos..pos + 4];
        let chunk_size = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().ok()?) as usize;
        let payload = pos + 8;
        if fourcc == b"VP8X" {
            if payload + 10 > bytes.len() {
                return None;
            }
            let width = 1
                + (u32::from(bytes[payload + 4])
                    | (u32::from(bytes[payload + 5]) << 8)
                    | (u32::from(bytes[payload + 6]) << 16));
            let height = 1
                + (u32::from(bytes[payload + 7])
                    | (u32::from(bytes[payload + 8]) << 8)
                    | (u32::from(bytes[payload + 9]) << 16));
            return (width > 0 && height > 0).then_some((width, height));
        }
        if fourcc == b"VP8 " {
            if payload + 10 > bytes.len() || bytes[payload + 3..payload + 6] != [0x9D, 0x01, 0x2A] {
                return None;
            }
            let width =
                (u16::from_le_bytes([bytes[payload + 6], bytes[payload + 7]]) & 0x3FFF) as u32;
            let height =
                (u16::from_le_bytes([bytes[payload + 8], bytes[payload + 9]]) & 0x3FFF) as u32;
            return (width > 0 && height > 0).then_some((width, height));
        }
        if fourcc == b"VP8L" {
            if payload + 5 > bytes.len() || bytes[payload] != 0x2F {
                return None;
            }
            let bits = u32::from_le_bytes(bytes[payload + 1..payload + 5].try_into().ok()?);
            let width = (bits & 0x3FFF) + 1;
            let height = ((bits >> 14) & 0x3FFF) + 1;
            return Some((width, height));
        }
        let advance = 8usize
            .checked_add(chunk_size)?
            .checked_add(chunk_size & 1)?;
        pos = pos.checked_add(advance)?;
    }
    None
}

/// 完成回调时按真实内容、扩展名、HEAD Content-Type 与真实宽高交叉校验。
pub fn validate_completed_object(
    object_key: &str,
    content_length: u64,
    content_type: Option<&str>,
    prefix: &[u8],
) -> Result<(ImageKind, String, (u32, u32)), AppError> {
    if content_length == 0 {
        return Err(AppError::validation("object_key", "上传对象为空"));
    }
    if content_length > MAX_UPLOAD_BYTES {
        return Err(AppError::payload_too_large(
            "ASSET_TOO_LARGE",
            "单张图片不能超过 5MB",
        ));
    }
    let declared = kind_from_object_key(object_key).ok_or_else(unsupported_type)?;
    let sniffed = detect_image_mime(prefix);
    let (real_ext, real_mime) = match (sniffed.ext(), sniffed.mime()) {
        (Some(ext), Some(mime)) if sniffed != ImageSniff::Gif => (ext, mime),
        _ => return Err(mime_mismatch()),
    };
    if real_ext != declared.ext {
        return Err(mime_mismatch());
    }
    if let Some(ct) = content_type.map(normalize_mime).filter(|v| !v.is_empty()) {
        if ct != real_mime {
            return Err(mime_mismatch());
        }
    }
    let kind = ImageKind {
        ext: real_ext,
        mime: real_mime,
    };
    let dimensions = decode_image_dimensions(kind, prefix).ok_or_else(|| {
        AppError::bad_request("ASSET_INVALID_IMAGE", "无法解析图片真实宽高，文件可能损坏")
    })?;
    Ok((kind, real_mime.to_string(), dimensions))
}

pub fn validate_group_name(raw: &str) -> Result<String, AppError> {
    let name = raw.trim().to_string();
    if name.is_empty() || name.chars().count() > MAX_GROUP_NAME_CHARS {
        return Err(
            AppError::bad_request("GROUP_NAME_INVALID", "分组名称必填且不超过 20 字")
                .with_field("name"),
        );
    }
    Ok(name)
}

pub fn validate_asset_name(raw: &str) -> Result<String, AppError> {
    let name = raw.trim().to_string();
    if name.is_empty() || name.chars().count() > MAX_ASSET_NAME_CHARS {
        return Err(AppError::validation("name", "素材名称必填且不超过 60 字"));
    }
    Ok(name)
}

pub fn size_warning(width: i32, height: i32) -> Option<String> {
    if width.min(height) < MIN_RECOMMENDED_SIDE as i32 {
        Some("最短边建议 ≥600px".to_string())
    } else {
        None
    }
}

pub fn validate_reference_target(
    module: &str,
    target_type: &str,
    target_id: i64,
    target_no: Option<&str>,
    field: &str,
) -> Result<(), AppError> {
    if !ALLOWED_MODULES.contains(&module) {
        return Err(AppError::validation(
            "module",
            "module 仅支持 product / category / decoration / marketing / community",
        ));
    }
    let target_type = target_type.trim();
    if target_type.is_empty() || target_type.chars().count() > 24 {
        return Err(AppError::validation(
            "target_type",
            "target_type 必填且不超过 24 字符",
        ));
    }
    if target_id <= 0 {
        return Err(AppError::validation("target_id", "target_id 需为正整数"));
    }
    if let Some(no) = target_no {
        if no.chars().count() > 32 {
            return Err(AppError::validation(
                "target_no",
                "target_no 不超过 32 字符",
            ));
        }
    }
    let field = field.trim();
    if field.is_empty() || field.chars().count() > 24 {
        return Err(AppError::validation("field", "field 必填且不超过 24 字符"));
    }
    Ok(())
}

pub fn escape_like(keyword: &str) -> String {
    keyword
        .replace('!', "!!")
        .replace('%', "!%")
        .replace('_', "!_")
}

pub fn is_super_admin_permission(permission: &str) -> bool {
    permission == SUPER_ADMIN_PERMISSION || permission == "*"
}

pub fn permission_set_has_super_admin(permissions: &HashSet<String>) -> bool {
    permissions.iter().any(|p| is_super_admin_permission(p))
}

fn double_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Deserialize)]
pub struct UploadTicketRequest {
    #[serde(alias = "file_name")]
    pub filename: String,
    #[serde(alias = "bytes", alias = "size")]
    pub size_bytes: u64,
    #[serde(default)]
    pub mime: Option<String>,
    #[serde(default)]
    pub idempotency_key: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BatchUploadTicketRequest {
    #[serde(default, alias = "items")]
    pub files: Vec<UploadTicketRequest>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UploadTicket {
    pub idempotency_key: String,
    pub object_key: String,
    pub method: String,
    pub upload_url: String,
    pub headers: BTreeMap<String, String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub expires_at: DateTime<Utc>,
    pub max_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct BatchUploadTicketResponse {
    pub tickets: Vec<UploadTicket>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UploadCompleteRequest {
    pub object_key: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub group_id: Option<i64>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssetUpdateRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    pub group_id: Option<Option<i64>>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub object_key: Option<String>,
    #[serde(default)]
    pub replace_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssetMoveRequest {
    #[serde(default)]
    pub ids: Vec<i64>,
    #[serde(default)]
    pub group_id: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BatchDeleteRequest {
    #[serde(default)]
    pub ids: Vec<i64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AssetListQuery {
    #[serde(default)]
    pub group_id: Option<String>,
    #[serde(default)]
    pub keyword: Option<String>,
    #[serde(default)]
    pub ext: Option<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub deleted: Option<bool>,
    #[serde(default)]
    pub include_deleted: Option<bool>,
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub size: Option<u32>,
    #[serde(default)]
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PickerQuery {
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub limit: Option<u32>,
    #[serde(default)]
    pub ext: Option<String>,
    #[serde(default)]
    pub group_id: Option<String>,
    #[serde(default)]
    pub keyword: Option<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub selected_ids: Option<String>,
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub size: Option<u32>,
    #[serde(default)]
    pub page_size: Option<u32>,
    #[serde(default)]
    pub compact: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssetGroupCreateRequest {
    pub name: String,
    #[serde(default)]
    pub sort: Option<i32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssetGroupUpdateRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub sort: Option<i32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssetGroupItem {
    pub id: i64,
    pub name: String,
    pub sort: i32,
    pub asset_count: i32,
    pub created_by: i64,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssetGroupListResponse {
    pub items: Vec<AssetGroupItem>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssetItem {
    pub id: i64,
    pub name: String,
    pub group_id: Option<i64>,
    pub group_name: Option<String>,
    pub object_key: String,
    pub url: String,
    /// 列表缩略图展示专用 URL；仅在缩略图开关开启且 URL 命中直链时下发，原图 `url` 不含处理参数。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_url: Option<String>,
    pub mime: String,
    pub ext: String,
    pub bytes: i64,
    pub width: i32,
    pub height: i32,
    pub ref_count: i32,
    pub uploaded_by: i64,
    pub status: String,
    pub size_warning: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub deleted_at: Option<DateTime<Utc>>,
    pub deleted_by: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssetReferenceView {
    pub id: i64,
    pub asset_id: i64,
    pub module: String,
    pub target_type: String,
    pub target_id: i64,
    pub target_no: Option<String>,
    pub field: String,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssetDetail {
    #[serde(flatten)]
    pub asset: AssetItem,
    pub references: Vec<AssetReferenceView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssetListResponse {
    pub items: Vec<AssetItem>,
    pub total: i64,
    pub page: u32,
    pub size: u32,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssetMoveResponse {
    pub moved: usize,
    pub ids: Vec<i64>,
    pub group_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssetDeleteResponse {
    pub id: i64,
    pub deleted: bool,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub deleted_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BatchDeleteResponse {
    pub deleted: usize,
    pub ids: Vec<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PickerItem {
    #[serde(flatten)]
    pub asset: AssetItem,
    pub selected: bool,
    pub selectable: bool,
    pub unselectable_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PickerSelected {
    pub asset_id: i64,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_url: Option<String>,
    pub name: String,
    pub ext: String,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct PickerResponse {
    pub mode: String,
    pub limit: u32,
    pub selected_count: u32,
    pub limit_reached: bool,
    pub items: Vec<PickerItem>,
    pub selected: Vec<PickerSelected>,
    pub total: i64,
    pub page: u32,
    pub size: u32,
    pub has_more: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReferenceRegisterRequest {
    pub asset_id: i64,
    pub module: String,
    pub target_type: String,
    pub target_id: i64,
    #[serde(default)]
    pub target_no: Option<String>,
    pub field: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReferenceDeleteRequest {
    #[serde(default)]
    pub asset_id: Option<i64>,
    pub module: String,
    pub target_type: String,
    pub target_id: i64,
    pub field: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RegisterReferenceResponse {
    pub asset_id: i64,
    pub created: bool,
    pub ref_count: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeleteReferenceResponse {
    pub asset_id: Option<i64>,
    pub removed: bool,
    pub removed_count: usize,
    pub ref_count: Option<i32>,
}

#[derive(Debug, Clone)]
pub struct OssUploadTicket {
    pub upload_url: String,
    pub headers: BTreeMap<String, String>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct OssObjectHead {
    pub content_length: u64,
    pub content_type: Option<String>,
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum OssError {
    #[error("OSS 未配置")]
    NotConfigured,
    #[error("OSS 对象不存在: {0}")]
    NotFound(String),
    #[error("OSS 调用失败({code}): {message}")]
    Remote { code: String, message: String },
}

/// 对象存储契约：直传凭据预签名、对象 HEAD/前缀读取与清理。
#[async_trait]
pub trait OssGateway: Send + Sync {
    fn is_configured(&self) -> bool;

    fn public_url(&self, object_key: &str) -> String;

    async fn presign_post(
        &self,
        object_key: &str,
        content_type: &str,
        expires_at: DateTime<Utc>,
    ) -> Result<OssUploadTicket, OssError>;

    async fn head_object(&self, object_key: &str) -> Result<Option<OssObjectHead>, OssError>;

    async fn read_prefix(
        &self,
        object_key: &str,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, OssError>;

    async fn delete_object(&self, object_key: &str) -> Result<(), OssError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upload_meta_validation_rules() {
        let ok = validate_upload_meta("a.jpeg", 1024, Some("image/jpeg")).unwrap();
        assert_eq!(ok.ext, "jpg");
        assert_eq!(ok.mime, "image/jpeg");

        let err = validate_upload_meta("a.gif", 1024, None).unwrap_err();
        assert_eq!(err.code, "ASSET_TYPE_UNSUPPORTED");
        assert_eq!(err.kind, crate::product::ErrorKind::UnsupportedMediaType);

        let err = validate_upload_meta("a.jpg", MAX_UPLOAD_BYTES + 1, None).unwrap_err();
        assert_eq!(err.code, "ASSET_TOO_LARGE");
        assert_eq!(err.kind, crate::product::ErrorKind::PayloadTooLarge);

        let err = validate_upload_meta("a.jpg", 1024, Some("image/png")).unwrap_err();
        assert_eq!(err.code, "ASSET_MIME_MISMATCH");
    }

    fn sample_jpeg(width: u16, height: u16) -> Vec<u8> {
        let mut header = vec![0xFF, 0xD8];
        header.extend_from_slice(&jpeg_body(width, height));
        header
    }

    fn jpeg_body(width: u16, height: u16) -> Vec<u8> {
        let mut body = vec![0xFF, 0xE0, 0x00, 0x10];
        body.extend_from_slice(b"JFIF\0");
        body.extend_from_slice(&[0x01, 0x01, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00]);
        body.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x11, 0x08]);
        body.extend_from_slice(&height.to_be_bytes());
        body.extend_from_slice(&width.to_be_bytes());
        body.extend_from_slice(&[0x03, 0x01, 0x22, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11, 0x01]);
        body.resize(body.len() + 16, 0x11);
        body
    }

    fn exif_app1(orientation: u16, little_endian: bool) -> Vec<u8> {
        let mut tiff = Vec::new();
        tiff.extend_from_slice(if little_endian { b"II" } else { b"MM" });
        let u16_bytes = |value: u16| {
            if little_endian {
                value.to_le_bytes()
            } else {
                value.to_be_bytes()
            }
        };
        let u32_bytes = |value: u32| {
            if little_endian {
                value.to_le_bytes()
            } else {
                value.to_be_bytes()
            }
        };
        tiff.extend_from_slice(&u16_bytes(42));
        tiff.extend_from_slice(&u32_bytes(8));
        tiff.extend_from_slice(&u16_bytes(1));
        tiff.extend_from_slice(&u16_bytes(0x0112));
        tiff.extend_from_slice(&u16_bytes(3));
        tiff.extend_from_slice(&u32_bytes(1));
        tiff.extend_from_slice(&u16_bytes(orientation));
        tiff.extend_from_slice(&[0, 0]);
        tiff.extend_from_slice(&u32_bytes(0));
        let mut app1 = vec![0xFF, 0xE1];
        app1.extend_from_slice(&((tiff.len() + 2 + 6) as u16).to_be_bytes());
        app1.extend_from_slice(b"Exif\0\0");
        app1.extend_from_slice(&tiff);
        app1
    }

    fn sample_jpeg_with_exif(width: u16, height: u16, orientation: u16) -> Vec<u8> {
        let mut header = vec![0xFF, 0xD8];
        header.extend_from_slice(&exif_app1(orientation, false));
        header.extend_from_slice(&jpeg_body(width, height));
        header
    }

    fn sample_png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = vec![0x22u8; 33];
        bytes[..8].copy_from_slice(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]);
        bytes[8..12].copy_from_slice(&13u32.to_be_bytes());
        bytes[12..16].copy_from_slice(b"IHDR");
        bytes[16..20].copy_from_slice(&width.to_be_bytes());
        bytes[20..24].copy_from_slice(&height.to_be_bytes());
        bytes[24] = 8;
        bytes[25] = 2;
        bytes
    }

    fn sample_webp(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = vec![0x33u8; 30];
        bytes[..4].copy_from_slice(b"RIFF");
        bytes[4..8].copy_from_slice(&22u32.to_le_bytes());
        bytes[8..12].copy_from_slice(b"WEBP");
        bytes[12..16].copy_from_slice(b"VP8X");
        bytes[16..20].copy_from_slice(&10u32.to_le_bytes());
        let width = width - 1;
        let height = height - 1;
        bytes[24..27].copy_from_slice(&[width as u8, (width >> 8) as u8, (width >> 16) as u8]);
        bytes[27..30].copy_from_slice(&[height as u8, (height >> 8) as u8, (height >> 16) as u8]);
        bytes
    }

    #[test]
    fn detect_real_mime_and_dimensions() {
        let jpeg = sample_jpeg(100, 80);
        assert_eq!(detect_image_mime(&jpeg), ImageSniff::Jpeg);
        let png = sample_png(1200, 600);
        assert_eq!(detect_image_mime(&png), ImageSniff::Png);
        let webp = sample_webp(640, 480);
        assert_eq!(detect_image_mime(&webp), ImageSniff::Webp);
        assert_eq!(detect_image_mime(b"GIF89a"), ImageSniff::Gif);

        assert_eq!(
            decode_image_dimensions(kind_from_ext("jpg").unwrap(), &jpeg),
            Some((100, 80))
        );
        assert_eq!(
            decode_image_dimensions(kind_from_ext("png").unwrap(), &png),
            Some((1200, 600))
        );
        assert_eq!(
            decode_image_dimensions(kind_from_ext("webp").unwrap(), &webp),
            Some((640, 480))
        );
        assert_eq!(
            decode_image_dimensions(kind_from_ext("jpg").unwrap(), &[0xFF, 0xD8, 0xFF]),
            None
        );

        let err =
            validate_completed_object("a.jpg", 10, Some("image/jpeg"), b"GIF89a").unwrap_err();
        assert_eq!(err.code, "ASSET_MIME_MISMATCH");
        let err = validate_completed_object("a.jpg", 10, Some("image/png"), &jpeg).unwrap_err();
        assert_eq!(err.code, "ASSET_MIME_MISMATCH");
        let err = validate_completed_object("a.jpg", 10, Some("image/jpeg"), &[0xFF, 0xD8, 0xFF])
            .unwrap_err();
        assert_eq!(err.code, "ASSET_INVALID_IMAGE");
        let (kind, mime, dims) =
            validate_completed_object("a.jpg", 10, Some("image/jpeg"), &jpeg).unwrap();
        assert_eq!(kind.ext, "jpg");
        assert_eq!(mime, "image/jpeg");
        assert_eq!(dims, (100, 80));
    }

    #[test]
    fn jpeg_exif_orientation_swaps_dimensions() {
        let jpg = kind_from_ext("jpg").unwrap();

        // Orientation=6：原始 SOF 1240×800，显示方向 800×1240。
        let rotated = sample_jpeg_with_exif(1240, 800, 6);
        assert_eq!(decode_image_dimensions(jpg, &rotated), Some((800, 1240)));

        for orientation in 5..=8 {
            let bytes = sample_jpeg_with_exif(1240, 800, orientation);
            assert_eq!(
                decode_image_dimensions(jpg, &bytes),
                Some((800, 1240)),
                "orientation {orientation}"
            );
        }
        for orientation in 1..=4 {
            let bytes = sample_jpeg_with_exif(1240, 800, orientation);
            assert_eq!(
                decode_image_dimensions(jpg, &bytes),
                Some((1240, 800)),
                "orientation {orientation}"
            );
        }

        // 小端 TIFF（II）同样解析。
        let mut little = vec![0xFF, 0xD8];
        little.extend_from_slice(&exif_app1(6, true));
        little.extend_from_slice(&jpeg_body(1240, 800));
        assert_eq!(decode_image_dimensions(jpg, &little), Some((800, 1240)));

        // 非 EXIF 的 APP1（XMP）与畸形 EXIF 不影响原宽高解析。
        let mut xmp = vec![0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x0B];
        xmp.extend_from_slice(b"http://ns");
        xmp.extend_from_slice(&jpeg_body(1240, 800));
        assert_eq!(decode_image_dimensions(jpg, &xmp), Some((1240, 800)));

        let mut malformed = vec![0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x10];
        malformed.extend_from_slice(b"Exif\0\0MM\0\x2a\0\0\0\x08");
        malformed.extend_from_slice(&jpeg_body(1240, 800));
        assert_eq!(decode_image_dimensions(jpg, &malformed), Some((1240, 800)));

        // 伪造宽高仍按交换后的真实宽高校验。
        let (_, _, dims) =
            validate_completed_object("a.jpg", 10, Some("image/jpeg"), &rotated).unwrap();
        assert_eq!(dims, (800, 1240));
    }

    #[test]
    fn group_and_asset_name_validation() {
        assert!(validate_group_name("   ").is_err());
        assert_eq!(validate_group_name(" 商品主图 ").unwrap(), "商品主图");
        let err = validate_group_name(&"字".repeat(21)).unwrap_err();
        assert_eq!(err.code, "GROUP_NAME_INVALID");
        assert_eq!(validate_asset_name("IMG_2041.jpg").unwrap(), "IMG_2041.jpg");
        assert!(validate_asset_name(&"a".repeat(61)).is_err());
        assert!(size_warning(400, 400).is_some());
        assert!(size_warning(1240, 1240).is_none());
    }
}
