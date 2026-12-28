use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, Utc};

use super::dto::{ImageInput, ImageMeta, SpecGroupInput};
use super::error::AppError;

pub const MAX_PRICE_CENTS: i32 = 999_999_999;
pub const MAX_SKU_COUNT: usize = 200;
pub const MAX_SPEC_GROUPS: usize = 3;
pub const MAX_CAROUSEL_IMAGES: usize = 9;
pub const MAX_BATCH_PRODUCT_COUNT: usize = 100;

pub const CATEGORY_IMAGE_RULE: &str = "需 1:1、≥600×600、≤2MB";
pub const PRODUCT_IMAGE_RULE: &str = "需 1:1、≥800×800、≤5MB";

const CATEGORY_IMAGE_MIN_SIDE: u32 = 600;
const CATEGORY_IMAGE_MAX_BYTES: u64 = 2 * 1024 * 1024;
const PRODUCT_IMAGE_MIN_SIDE: u32 = 800;
const PRODUCT_IMAGE_MAX_BYTES: u64 = 5 * 1024 * 1024;

pub fn trim_required(value: &str, field: &str, message: &str) -> Result<String, AppError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(AppError::validation(field, message));
    }
    Ok(trimmed.to_string())
}

pub fn validate_product_name(name: &str) -> Result<String, AppError> {
    let trimmed = name.trim();
    let len = trimmed.chars().count();
    if !(2..=60).contains(&len) {
        return Err(AppError::validation("name", "商品名称需为 2–60 个字符"));
    }
    Ok(trimmed.to_string())
}

pub fn validate_category_name(name: &str) -> Result<String, AppError> {
    let trimmed = name.trim();
    let len = trimmed.chars().count();
    if !(1..=20).contains(&len) {
        return Err(AppError::validation("name", "分类名称需为 1–20 个字符"));
    }
    Ok(trimmed.to_string())
}

pub fn is_valid_business_code(code: &str) -> bool {
    let len = code.len();
    (4..=32).contains(&len)
        && code
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub fn validate_spu_code(code: &str) -> Result<String, AppError> {
    let trimmed = code.trim();
    if !is_valid_business_code(trimmed) {
        return Err(AppError::validation(
            "spu_code",
            "SPU 编码需为 4–32 位字母、数字、- 或 _，或按 SPU-YYYYMMDD-NNN 生成",
        ));
    }
    Ok(trimmed.to_string())
}

pub fn validate_sku_code(code: &str) -> Result<String, AppError> {
    let trimmed = code.trim();
    if !is_valid_business_code(trimmed) {
        return Err(AppError::validation(
            "code",
            "SKU 编码需为 4–32 位字母、数字、- 或 _",
        ));
    }
    Ok(trimmed.to_string())
}

pub fn validate_price_cents(price: i32) -> Result<i32, AppError> {
    if !(1..=MAX_PRICE_CENTS).contains(&price) {
        return Err(AppError::validation(
            "price_cents",
            "价格需为 ¥0.01–¥9,999,999.99（1–999999999 分）",
        ));
    }
    Ok(price)
}

pub fn validate_initial_stock(qty: i32) -> Result<i32, AppError> {
    if !(0..=999).contains(&qty) {
        return Err(AppError::validation(
            "initial_stock",
            "初始库存需为 0–999 的整数",
        ));
    }
    Ok(qty)
}

/// 商品级限购：0 表示不限；正整数为每人累计可购件数上限（1–9999）。
pub fn validate_purchase_limit(limit: i32) -> Result<i32, AppError> {
    if !(0..=crate::cart::PURCHASE_LIMIT_MAX).contains(&limit) {
        return Err(AppError::validation(
            "purchase_limit",
            format!(
                "商品限购需为 0–{} 的整数（0 表示不限）",
                crate::cart::PURCHASE_LIMIT_MAX
            ),
        ));
    }
    Ok(limit)
}

pub fn validate_status(status: i16) -> Result<i16, AppError> {
    if status == 0 || status == 1 {
        Ok(status)
    } else {
        Err(AppError::validation(
            "status",
            "状态只能为 1（启用）或 0（停用）",
        ))
    }
}

pub fn validate_schedule_time(
    now: DateTime<Utc>,
    scheduled_at: DateTime<Utc>,
) -> Result<(), AppError> {
    if scheduled_at <= now + Duration::minutes(5) {
        return Err(AppError::new(
            super::error::ErrorKind::BadRequest,
            "SCHEDULE_TIME_TOO_SOON",
            "定时时间需晚于当前时间 5 分钟以上",
        ));
    }
    Ok(())
}

/// 批量商品 ID 校验与去重：非空、提交数组长度 ≤100（超出整批 400 `BATCH_LIMIT`），
/// 重复 ID 按首次出现顺序去重后逐条处理。
pub fn normalize_batch_product_ids(product_ids: &[i64]) -> Result<Vec<i64>, AppError> {
    if product_ids.is_empty() {
        return Err(AppError::validation("product_ids", "请至少选择一个商品"));
    }
    if product_ids.len() > MAX_BATCH_PRODUCT_COUNT {
        return Err(AppError::new(
            super::error::ErrorKind::BadRequest,
            "BATCH_LIMIT",
            format!("单批最多 {MAX_BATCH_PRODUCT_COUNT} 个商品，整批不处理"),
        )
        .with_field("product_ids")
        .with_details(serde_json::json!({
            "limit": MAX_BATCH_PRODUCT_COUNT,
            "count": product_ids.len(),
        })));
    }
    let mut seen = std::collections::HashSet::with_capacity(product_ids.len());
    let mut normalized = Vec::with_capacity(product_ids.len());
    for product_id in product_ids {
        if seen.insert(*product_id) {
            normalized.push(*product_id);
        }
    }
    Ok(normalized)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedSpecGroup {
    pub name: String,
    pub values: Vec<String>,
}

pub fn normalize_spec_groups(
    groups: &[SpecGroupInput],
) -> Result<Vec<NormalizedSpecGroup>, AppError> {
    if groups.len() > MAX_SPEC_GROUPS {
        return Err(AppError::validation("spec_groups", "规格项最多 3 个"));
    }
    let mut normalized = Vec::with_capacity(groups.len());
    for group in groups {
        let name = group.name.trim().to_string();
        let name_len = name.chars().count();
        if !(1..=6).contains(&name_len) {
            return Err(AppError::validation(
                "spec_groups",
                "规格项名称需为 1–6 个字符",
            ));
        }
        if normalized
            .iter()
            .any(|g: &NormalizedSpecGroup| g.name == name)
        {
            return Err(AppError::validation(
                "spec_groups",
                "同一商品下规格项名称不能重复",
            ));
        }
        if group.values.is_empty() || group.values.len() > 20 {
            return Err(AppError::validation(
                "spec_groups",
                "每个规格项需包含 1–20 个规格值",
            ));
        }
        let mut values = Vec::with_capacity(group.values.len());
        for raw in &group.values {
            let value = raw.trim().to_string();
            let value_len = value.chars().count();
            if !(1..=12).contains(&value_len) {
                return Err(AppError::validation(
                    "spec_groups",
                    "规格值需为 1–12 个字符",
                ));
            }
            if values.contains(&value) {
                return Err(AppError::validation(
                    "spec_groups",
                    "同一规格项下规格值不能重复",
                ));
            }
            values.push(value);
        }
        normalized.push(NormalizedSpecGroup { name, values });
    }
    let count = cartesian_count(&normalized);
    if count > MAX_SKU_COUNT {
        return Err(AppError::new(
            super::error::ErrorKind::BadRequest,
            "SKU_COMBINATION_LIMIT",
            format!("当前组合 {count} 个，超过上限 {MAX_SKU_COUNT}"),
        ));
    }
    Ok(normalized)
}

pub fn cartesian_count(groups: &[NormalizedSpecGroup]) -> usize {
    if groups.is_empty() {
        return 1;
    }
    groups
        .iter()
        .fold(1usize, |acc, g| acc.saturating_mul(g.values.len()))
}

pub fn cartesian_combos(groups: &[NormalizedSpecGroup]) -> Vec<Vec<(String, String)>> {
    if groups.is_empty() {
        return vec![Vec::new()];
    }
    let mut combos: Vec<Vec<(String, String)>> = vec![Vec::new()];
    for group in groups {
        let mut next = Vec::with_capacity(combos.len() * group.values.len());
        for combo in &combos {
            for value in &group.values {
                let mut extended = combo.clone();
                extended.push((group.name.clone(), value.clone()));
                next.push(extended);
            }
        }
        combos = next;
    }
    combos
}

pub fn validate_image_meta(meta: &ImageMeta, category: bool) -> Result<(), AppError> {
    let (min_side, max_bytes, rule) = if category {
        (
            CATEGORY_IMAGE_MIN_SIDE,
            CATEGORY_IMAGE_MAX_BYTES,
            CATEGORY_IMAGE_RULE,
        )
    } else {
        (
            PRODUCT_IMAGE_MIN_SIDE,
            PRODUCT_IMAGE_MAX_BYTES,
            PRODUCT_IMAGE_RULE,
        )
    };
    let mime = meta.mime.trim().to_ascii_lowercase();
    let mime_ok = matches!(
        mime.as_str(),
        "image/jpeg" | "image/jpg" | "image/png" | "image/webp"
    );
    if !mime_ok {
        return Err(AppError::validation("image", "仅支持 jpg/png/webp 格式"));
    }
    if meta.width != meta.height || meta.width < min_side || meta.size_bytes > max_bytes {
        return Err(AppError::validation("image", rule));
    }
    Ok(())
}

pub fn image_meta_from_input(input: &ImageInput) -> Option<ImageMeta> {
    match (
        input.width,
        input.height,
        input.size_bytes,
        input.mime.as_ref(),
    ) {
        (Some(width), Some(height), Some(size_bytes), Some(mime)) => Some(ImageMeta {
            width,
            height,
            size_bytes,
            mime: mime.clone(),
        }),
        _ => None,
    }
}

pub fn format_cents(cents: i32) -> String {
    let negative = cents < 0;
    let abs = cents.unsigned_abs();
    let yuan = abs / 100;
    let frac = abs % 100;
    let digits = yuan.to_string();
    let mut grouped = String::new();
    for (idx, ch) in digits.chars().enumerate() {
        if idx > 0 && (digits.len() - idx).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let sign = if negative { "-" } else { "" };
    format!("{sign}¥{grouped}.{frac:02}")
}

pub fn format_price_range(min_cents: i32, max_cents: i32) -> String {
    if min_cents == max_cents {
        format_cents(min_cents)
    } else {
        format!("{}–{}", format_cents(min_cents), format_cents(max_cents))
    }
}

pub fn shanghai_date(now: DateTime<Utc>) -> NaiveDate {
    let offset = FixedOffset::east_opt(8 * 3600).expect("valid +08:00 offset");
    now.with_timezone(&offset).date_naive()
}

pub fn format_generated_code(prefix: &str, date: NaiveDate, seq: u32) -> String {
    format!(
        "{prefix}-{:04}{:02}{:02}-{seq:03}",
        date.year(),
        date.month(),
        date.day()
    )
}

pub fn parse_code_sequence(code: &str, prefix_with_date: &str) -> Option<u32> {
    let suffix = code.strip_prefix(prefix_with_date)?;
    if suffix.is_empty() || !suffix.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    suffix.parse::<u32>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn spec(groups: &[(&str, &[&str])]) -> Vec<SpecGroupInput> {
        groups
            .iter()
            .map(|(name, values)| SpecGroupInput {
                name: (*name).to_string(),
                values: values.iter().map(|v| (*v).to_string()).collect(),
            })
            .collect()
    }

    #[test]
    fn spu_and_sku_code_validation() {
        assert!(validate_spu_code("SPU-20261219-001").is_ok());
        assert!(validate_spu_code("P1001-01").is_ok());
        assert!(validate_spu_code("ab_12").is_ok());
        assert!(validate_spu_code("编码-001").is_err());
        assert!(validate_spu_code("SPU 001").is_err());
        assert!(validate_spu_code(&"A".repeat(33)).is_err());
        assert!(validate_sku_code("SKU-20261219-001").is_ok());
        assert!(validate_sku_code("中文编码").is_err());
        assert!(validate_sku_code("P1001 01").is_err());
        assert!(validate_sku_code(&"1".repeat(33)).is_err());
    }

    #[test]
    fn price_validation_and_formatting() {
        assert_eq!(validate_price_cents(1).unwrap(), 1);
        assert_eq!(validate_price_cents(8900).unwrap(), 8900);
        assert_eq!(
            validate_price_cents(MAX_PRICE_CENTS).unwrap(),
            MAX_PRICE_CENTS
        );
        assert!(validate_price_cents(0).is_err());
        assert!(validate_price_cents(-1).is_err());
        assert!(validate_price_cents(1_000_000_000).is_err());
        assert_eq!(format_cents(8900), "¥89.00");
        assert_eq!(format_price_range(8900, 12900), "¥89.00–¥129.00");
        assert_eq!(format_price_range(8900, 8900), "¥89.00");
        assert_eq!(format_cents(MAX_PRICE_CENTS), "¥9,999,999.99");
    }

    #[test]
    fn product_and_category_names() {
        assert_eq!(
            validate_product_name("  云感圆领针织衫  ").unwrap(),
            "云感圆领针织衫"
        );
        assert!(validate_product_name(" ").is_err());
        assert!(validate_product_name("A").is_err());
        assert!(validate_product_name(&"字".repeat(61)).is_err());
        assert_eq!(validate_category_name(" 女装 ").unwrap(), "女装");
        assert!(validate_category_name("").is_err());
        assert!(validate_category_name(&"字".repeat(21)).is_err());
    }

    #[test]
    fn spec_limits_and_cartesian() {
        let ok = normalize_spec_groups(&spec(&[
            ("颜色", &["云白", "黑", "灰"]),
            ("尺码", &["S", "M", "L", "XL"]),
        ]))
        .unwrap();
        assert_eq!(cartesian_count(&ok), 12);
        let too_many = normalize_spec_groups(&spec(&[
            ("颜色", &["1", "2", "3", "4", "5", "6"]),
            ("尺码", &["1", "2", "3", "4", "5", "6"]),
            ("版型", &["1", "2", "3", "4", "5", "6"]),
        ]));
        let err = too_many.unwrap_err();
        assert_eq!(err.code, "SKU_COMBINATION_LIMIT");
        assert_eq!(err.message, "当前组合 216 个，超过上限 200");

        assert!(normalize_spec_groups(&spec(&[
            ("a", &["1"]),
            ("b", &["1"]),
            ("c", &["1"]),
            ("d", &["1"]),
        ]))
        .is_err());
        assert!(normalize_spec_groups(&spec(&[("一二三四五六七", &["1"])])).is_err());
        assert!(
            normalize_spec_groups(&spec(&[("颜色", &["一二三四五六七八九十十一十"])])).is_err()
        );
        let empty = normalize_spec_groups(&[]).unwrap();
        assert_eq!(cartesian_count(&empty), 1);
    }

    #[test]
    fn image_validation_rules() {
        let ok = ImageMeta {
            width: 600,
            height: 600,
            size_bytes: 1024,
            mime: "image/jpeg".into(),
        };
        assert!(validate_image_meta(&ok, true).is_ok());
        let small = ImageMeta {
            width: 500,
            height: 500,
            size_bytes: 1024,
            mime: "image/jpeg".into(),
        };
        let err = validate_image_meta(&small, true).unwrap_err();
        assert_eq!(err.message, "需 1:1、≥600×600、≤2MB");
        let big = ImageMeta {
            width: 600,
            height: 600,
            size_bytes: 3 * 1024 * 1024,
            mime: "image/jpeg".into(),
        };
        assert!(validate_image_meta(&big, true).is_err());
        let product_ok = ImageMeta {
            width: 1200,
            height: 1200,
            size_bytes: 1024,
            mime: "image/png".into(),
        };
        assert!(validate_image_meta(&product_ok, false).is_ok());
        let product_small = ImageMeta {
            width: 600,
            height: 600,
            size_bytes: 1024,
            mime: "image/png".into(),
        };
        assert!(validate_image_meta(&product_small, false).is_err());
    }

    #[test]
    fn schedule_time_and_generated_codes() {
        let now = Utc.with_ymd_and_hms(2026, 12, 19, 2, 0, 0).unwrap();
        assert!(validate_schedule_time(now, now + Duration::minutes(3)).is_err());
        assert!(validate_schedule_time(now, now + Duration::minutes(6)).is_ok());
        let date = shanghai_date(now);
        assert_eq!(date.to_string(), "2026-12-19");
        assert_eq!(format_generated_code("SPU", date, 1), "SPU-20261219-001");
        assert_eq!(format_generated_code("SKU", date, 12), "SKU-20261219-012");
        assert_eq!(
            parse_code_sequence("SPU-20261219-001", "SPU-20261219-"),
            Some(1)
        );
        assert_eq!(
            parse_code_sequence("SPU-20261219-abc", "SPU-20261219-"),
            None
        );
    }

    #[test]
    fn batch_product_ids_limit_and_dedup() {
        assert_eq!(
            normalize_batch_product_ids(&[]).unwrap_err().code,
            "VALIDATION_ERROR"
        );
        let hundred: Vec<i64> = (1..=100).collect();
        assert_eq!(normalize_batch_product_ids(&hundred).unwrap().len(), 100);
        let over: Vec<i64> = (1..=101).collect();
        let err = normalize_batch_product_ids(&over).unwrap_err();
        assert_eq!(err.code, "BATCH_LIMIT");
        assert_eq!(err.message, "单批最多 100 个商品，整批不处理");
        assert_eq!(err.field.as_deref(), Some("product_ids"));
        assert_eq!(
            normalize_batch_product_ids(&[3, 1, 3, 2, 1]).unwrap(),
            vec![3, 1, 2]
        );
    }
}
