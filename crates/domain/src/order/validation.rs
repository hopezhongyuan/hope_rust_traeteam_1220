//! 03 订单模块校验、金额分摊、退款上限与时间窗口规则。

use chrono::{DateTime, Datelike, Duration, FixedOffset, TimeZone, Utc};

use crate::product::AppError;
use crate::settings::mask_phone;

use super::model::*;

pub fn normalize_phone_field(raw: &str, field: &str) -> Result<String, AppError> {
    let trimmed: String = raw
        .chars()
        .filter(|ch| !ch.is_whitespace() && *ch != '-')
        .collect();
    if trimmed.len() == 11
        && trimmed.chars().all(|ch| ch.is_ascii_digit())
        && trimmed.starts_with('1')
    {
        Ok(trimmed)
    } else {
        Err(AppError::validation(field, "手机号需为 11 位数字"))
    }
}

pub fn validate_receiver(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    let count = trimmed.chars().count();
    if (2..=20).contains(&count) {
        Ok(trimmed.to_string())
    } else {
        Err(AppError::validation("receiver", "收货人需为 2–20 个字"))
    }
}

pub fn validate_region_field(raw: &str, field: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 32 {
        return Err(AppError::validation(field, "省市区不能为空且不超过 32 字"));
    }
    Ok(trimmed.to_string())
}

pub fn validate_address_detail(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    let count = trimmed.chars().count();
    if (5..=120).contains(&count) {
        Ok(trimmed.to_string())
    } else {
        Err(AppError::validation("detail", "详细地址需为 5–120 个字"))
    }
}

pub fn validate_order_qty(qty: i32) -> Result<i32, AppError> {
    if (1..=MAX_ORDER_QTY).contains(&qty) {
        Ok(qty)
    } else {
        Err(AppError::validation("qty", "购买数量需为 1–99 的整数"))
    }
}

pub fn validate_nonce(raw: Option<&str>) -> Result<String, AppError> {
    let trimmed = raw.map(str::trim).filter(|value| !value.is_empty());
    let Some(value) = trimmed else {
        return Err(AppError::validation("nonce", "幂等随机串不能为空"));
    };
    if value.chars().count() > MAX_NONCE_CHARS
        || value
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(AppError::validation(
            "nonce",
            "幂等随机串需为 1–64 个非空白字符",
        ));
    }
    Ok(value.to_string())
}

pub fn create_idempotency_key(user_id: i64, sku_id: i64, nonce: &str) -> String {
    format!("create:{user_id}:{sku_id}:{nonce}")
}

/// 多明细下单幂等键：仍由用户 + nonce 唯一确定，与旧版单 SKU 键空间隔离。
pub fn create_idempotency_key_multi(user_id: i64, items: &[OrderItemInput], nonce: &str) -> String {
    let sku_hash = items
        .iter()
        .map(|item| format!("{}-{}", item.sku_id, item.qty))
        .collect::<Vec<_>>()
        .join("_");
    // 键长度上限 128：保留 user/nonce，明细摘要超长时退化为条数 + 首条，避免超长。
    let candidate = format!("create:{user_id}:items:{sku_hash}:{nonce}");
    if candidate.len() <= 128 {
        candidate
    } else {
        format!("create:{user_id}:items:{}:{nonce}", items.len())
    }
}

pub const MAX_ORDER_ITEMS: usize = 100;

/// 归一化下单入参：`items[]` 非空时按多明细校验（SKU 不可重复）；否则回退旧版单 SKU 入参。
/// 返回 (明细列表, 是否多明细入参)。
pub fn normalize_order_items(
    sku_id: i64,
    qty: i32,
    items: &[OrderItemInput],
) -> Result<(Vec<OrderItemInput>, bool), AppError> {
    if items.is_empty() {
        if sku_id <= 0 {
            return Err(AppError::validation("sku_id", "sku_id 需为正整数"));
        }
        let qty = validate_order_qty(qty)?;
        return Ok((vec![OrderItemInput { sku_id, qty }], false));
    }
    if items.len() > MAX_ORDER_ITEMS {
        return Err(AppError::validation(
            "items",
            format!("一笔订单最多 {MAX_ORDER_ITEMS} 条明细"),
        ));
    }
    let mut normalized = Vec::with_capacity(items.len());
    let mut seen = std::collections::HashSet::new();
    for item in items {
        if item.sku_id <= 0 {
            return Err(AppError::validation("items", "sku_id 需为正整数"));
        }
        validate_order_qty(item.qty)?;
        if !seen.insert(item.sku_id) {
            return Err(AppError::validation("items", "明细中 SKU 不能重复"));
        }
        normalized.push(item.clone());
    }
    Ok((normalized, true))
}

pub fn validate_buyer_note(raw: Option<&str>) -> Result<Option<String>, AppError> {
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) if value.chars().count() > MAX_BUYER_NOTE_CHARS => Err(AppError::validation(
            "buyer_note",
            format!("订单备注最多 {MAX_BUYER_NOTE_CHARS} 个字"),
        )),
        Some(value) => Ok(Some(value.to_string())),
        None => Ok(None),
    }
}

pub fn validate_remark(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::validation("remark", "备注内容不能为空"));
    }
    if trimmed.chars().count() > MAX_REMARK_CHARS {
        return Err(AppError::validation(
            "remark",
            format!("备注最多 {MAX_REMARK_CHARS} 个字"),
        ));
    }
    Ok(trimmed.to_string())
}

pub fn validate_company(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 32 {
        return Err(AppError::validation(
            "company",
            "快递公司必填且不超过 32 字",
        ));
    }
    Ok(trimmed.to_string())
}

pub fn validate_tracking_no(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    let len = trimmed.chars().count();
    if !(MIN_TRACKING_NO_CHARS..=MAX_TRACKING_NO_CHARS).contains(&len)
        || !trimmed.chars().all(|ch| ch.is_ascii_alphanumeric())
    {
        return Err(AppError::validation(
            "tracking_no",
            "运单号仅支持字母与数字，长度 6–32 位",
        ));
    }
    Ok(trimmed.to_string())
}

pub fn normalize_after_sale_type(raw: Option<&str>) -> Result<String, AppError> {
    let value = raw.map(str::trim).unwrap_or(AFTER_SALE_TYPE_REFUND_ONLY);
    match value {
        "" | "refund_only" | "refund" | "仅退款" => Ok(AFTER_SALE_TYPE_REFUND_ONLY.to_string()),
        "return_refund" | "return" | "退货退款" => {
            Ok(AFTER_SALE_TYPE_RETURN_REFUND.to_string())
        }
        _ => Err(AppError::validation(
            "type",
            "售后类型仅支持 refund_only / return_refund",
        )),
    }
}

pub fn validate_reason(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_REASON_CHARS {
        return Err(AppError::validation(
            "reason",
            format!("申请原因必填且不超过 {MAX_REASON_CHARS} 字"),
        ));
    }
    Ok(trimmed.to_string())
}

pub fn validate_description(raw: Option<&str>) -> Result<String, AppError> {
    let trimmed = raw.map(str::trim).unwrap_or_default();
    if trimmed.chars().count() > MAX_DESCRIPTION_CHARS {
        return Err(AppError::validation(
            "description",
            format!("问题说明不能超过 {MAX_DESCRIPTION_CHARS} 字"),
        ));
    }
    Ok(trimmed.to_string())
}

pub fn validate_reject_reason(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::validation("reason", "拒绝理由不能为空"));
    }
    if trimmed.chars().count() > MAX_REJECT_REASON_CHARS {
        return Err(AppError::validation(
            "reason",
            format!("拒绝理由不能超过 {MAX_REJECT_REASON_CHARS} 字"),
        ));
    }
    Ok(trimmed.to_string())
}

pub fn validate_evidence_urls(urls: &[String]) -> Result<Vec<String>, AppError> {
    if urls.len() > MAX_EVIDENCE_URLS {
        return Err(AppError::validation(
            "evidence_urls",
            format!("凭证最多上传 {MAX_EVIDENCE_URLS} 张"),
        ));
    }
    let mut out = Vec::with_capacity(urls.len());
    for url in urls {
        let trimmed = url.trim();
        if trimmed.is_empty() || trimmed.chars().count() > 512 {
            return Err(AppError::validation(
                "evidence_urls",
                "凭证地址不能为空且不超过 512 字",
            ));
        }
        if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
            return Err(AppError::validation(
                "evidence_urls",
                "凭证地址需为 http(s) 链接",
            ));
        }
        out.push(trimmed.to_string());
    }
    Ok(out)
}

/// 按各明细商品金额占比把订单实付分摊到行（向下取整，余数按行从后往前补齐）；
/// 每行分摊不超过该行商品金额，且总和恒等于订单实付。单 SKU 订单时该行 paid_amount 恒等于订单实付。
pub fn allocate_order_paid(pay_amount: i32, item_amounts: &[i32]) -> Vec<i32> {
    let total: i64 = item_amounts.iter().map(|amount| i64::from(*amount)).sum();
    if item_amounts.is_empty() || total <= 0 {
        return vec![0; item_amounts.len()];
    }
    let pay = pay_amount.clamp(0, total.min(i64::from(i32::MAX)) as i32);
    let mut allocated = Vec::with_capacity(item_amounts.len());
    let mut used = 0i32;
    for amount in item_amounts {
        let share = ((i64::from(pay) * i64::from(*amount)) / total) as i32;
        let alloc = share.min(*amount).max(0);
        used += alloc;
        allocated.push(alloc);
    }
    let mut remainder = pay - used;
    for index in (0..item_amounts.len()).rev() {
        if remainder <= 0 {
            break;
        }
        let capacity = (item_amounts[index] - allocated[index]).max(0);
        let add = capacity.min(remainder);
        allocated[index] += add;
        remainder -= add;
    }
    allocated
}

/// 行实付按数量平均分摊，除不尽时最后一件补差。
pub fn unit_allocations(paid_amount: i32, qty: i32) -> Vec<i32> {
    if qty <= 0 {
        return Vec::new();
    }
    let base = paid_amount / qty;
    let last = paid_amount - base * (qty - 1);
    let mut units = vec![base; qty as usize];
    if let Some(last_unit) = units.last_mut() {
        *last_unit = last;
    }
    units
}

/// 返回行当前可退数量；负数按 0 处理。
pub fn refundable_qty(total_qty: i32, refunded_qty: i32) -> i32 {
    (total_qty - refunded_qty).max(0)
}

/// 返回行当前剩余可退金额（已退金额不超过行实付）。
pub fn refundable_amount(paid_amount: i32, refunded_amount: i32) -> i32 {
    (paid_amount - refunded_amount).max(0)
}

/// 计算本次选择 `request_qty` 件时可退上限：
/// - 若行已全部退完或剩余可退金额 <= 0，返回 REFUND_EXCEEDS_PAID（409，E-20）
/// - 若请求数量超过可退数量，返回 QTY_EXCEEDS_REFUNDABLE（400，E-19）
/// - 否则上限 = min(剩余可退金额, 剩余单位分摊之和)
pub fn refund_quota_for_request(
    paid_amount: i32,
    qty: i32,
    refunded_qty: i32,
    refunded_amount: i32,
    request_qty: i32,
    field: &str,
) -> Result<i32, AppError> {
    let remaining_amount = refundable_amount(paid_amount, refunded_amount);
    let remaining_qty = refundable_qty(qty, refunded_qty);
    if remaining_amount <= 0 || remaining_qty <= 0 {
        return Err(AppError::conflict(
            "REFUND_EXCEEDS_PAID",
            "退款金额超过所选明细行可退金额",
        ));
    }
    if request_qty <= 0 {
        return Err(AppError::validation(field, "退货数量需为 1–99 的整数"));
    }
    if request_qty > remaining_qty {
        return Err(AppError::new(
            crate::product::ErrorKind::BadRequest,
            "QTY_EXCEEDS_REFUNDABLE",
            "退货数量超过可退数量",
        )
        .with_field(field));
    }
    let units = unit_allocations(paid_amount, qty);
    let start = refunded_qty.max(0) as usize;
    let end = (refunded_qty + request_qty).max(0) as usize;
    let unit_sum: i32 = units
        .iter()
        .skip(start)
        .take(end.saturating_sub(start))
        .sum();
    Ok(remaining_amount.min(unit_sum))
}

/// 校验并归一化客户端传入的单行退款金额；未传入时默认取该行本次数量对应的可退上限。
pub fn resolve_line_refund_amount(
    paid_amount: i32,
    qty: i32,
    refunded_qty: i32,
    refunded_amount: i32,
    request_qty: i32,
    requested_amount: Option<i32>,
) -> Result<i32, AppError> {
    let cap = refund_quota_for_request(
        paid_amount,
        qty,
        refunded_qty,
        refunded_amount,
        request_qty,
        "qty",
    )?;
    let amount = match requested_amount {
        Some(value) => value,
        None => cap,
    };
    if amount < 1 {
        return Err(AppError::validation(
            "refund_amount",
            "退款金额需为不小于 1 分的整数",
        ));
    }
    if amount > cap {
        return Err(AppError::conflict(
            "REFUND_EXCEEDS_PAID",
            format!("退款金额超过可退上限 {cap} 分"),
        ));
    }
    Ok(amount)
}

pub fn shanghai_offset() -> FixedOffset {
    FixedOffset::east_opt(8 * 3600).expect("valid offset")
}

/// 售后截止时间：完成时间所在 Asia/Shanghai 自然日 + 7 天的 23:59:59.999999999。
/// 例：12-11 完成 → 12-18 23:59:59 截止；12-19 00:00 起超期（ORD-BR-ORD-04 / N-12 / E-06）。
pub fn after_sale_deadline(completed_at: DateTime<Utc>) -> DateTime<Utc> {
    let offset = shanghai_offset();
    let local = completed_at.with_timezone(&offset);
    let date = local.date_naive() + Duration::days(AFTER_SALE_WINDOW_DAYS);
    let end_of_day = date
        .and_hms_nano_opt(23, 59, 59, 999_999_999)
        .unwrap_or_else(|| date.and_hms_opt(23, 59, 59).expect("valid end of day"));
    offset
        .from_local_datetime(&end_of_day)
        .single()
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or(completed_at)
}

pub fn is_within_after_sale_window(completed_at: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    now <= after_sale_deadline(completed_at)
}

pub fn pay_expires_at(created_at: DateTime<Utc>) -> DateTime<Utc> {
    created_at + Duration::minutes(PAY_TIMEOUT_MINUTES)
}

pub fn auto_receipt_at(shipped_at: DateTime<Utc>) -> DateTime<Utc> {
    shipped_at + Duration::days(AUTO_RECEIPT_DAYS)
}

pub fn after_sale_remind_at(created_at: DateTime<Utc>) -> DateTime<Utc> {
    created_at + Duration::hours(AFTER_SALE_REMIND_HOURS)
}

pub fn tracking_correction_deadline(shipped_at: DateTime<Utc>) -> DateTime<Utc> {
    shipped_at + Duration::hours(TRACKING_CHANGE_HOURS)
}

pub fn masked_phone(phone: &str) -> String {
    mask_phone(phone)
}

pub fn full_date_in_shanghai(now: DateTime<Utc>) -> String {
    let local = now.with_timezone(&shanghai_offset());
    format!("{:04}{:02}{:02}", local.year(), local.month(), local.day())
}

/// 支持 RFC3339 或 YYYY-MM-DD（按 Asia/Shanghai 自然日起止）解析时间过滤条件。
pub fn parse_time_bound(raw: &str, end_of_day: bool) -> Option<DateTime<Utc>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.with_timezone(&Utc));
    }
    let date = chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").ok()?;
    let offset = shanghai_offset();
    let naive = if end_of_day {
        date.and_hms_nano_opt(23, 59, 59, 999_999_999)
            .or_else(|| date.and_hms_opt(23, 59, 59))?
    } else {
        date.and_hms_opt(0, 0, 0)?
    };
    offset
        .from_local_datetime(&naive)
        .single()
        .map(|dt| dt.with_timezone(&Utc))
}

pub fn normalize_order_status_filter(raw: Option<&str>) -> Option<String> {
    let value = raw?.trim();
    if value.is_empty() || value.eq_ignore_ascii_case("all") {
        return None;
    }
    Some(value.to_string())
}

/// 订单完成后可退金额是否已全部退完（全部明细退完且累计退款等于实付）。
pub fn is_fully_refunded(
    pay_amount: i32,
    refunded_amount: i32,
    line_qty_eq_refunded: bool,
) -> bool {
    line_qty_eq_refunded && refunded_amount >= pay_amount
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Timelike;

    #[test]
    fn after_sale_deadline_is_end_of_day_seven_days_later_in_shanghai() {
        let completed = FixedOffset::east_opt(8 * 3600)
            .unwrap()
            .with_ymd_and_hms(2026, 12, 11, 10, 0, 0)
            .unwrap()
            .with_timezone(&Utc);
        let deadline = after_sale_deadline(completed);
        let local = deadline.with_timezone(&FixedOffset::east_opt(8 * 3600).unwrap());
        assert_eq!(
            local.date_naive(),
            chrono::NaiveDate::from_ymd_opt(2026, 12, 18).unwrap()
        );
        assert_eq!((local.hour(), local.minute(), local.second()), (23, 59, 59));
        assert!(is_within_after_sale_window(completed, deadline));
        assert!(!is_within_after_sale_window(
            completed,
            deadline + Duration::nanoseconds(1)
        ));
        // 12-19 00:00 +08 为第 8 天，入口关闭
        let day8 = FixedOffset::east_opt(8 * 3600)
            .unwrap()
            .with_ymd_and_hms(2026, 12, 19, 0, 0, 0)
            .unwrap()
            .with_timezone(&Utc);
        assert!(!is_within_after_sale_window(completed, day8));
        // 12-12 完成 → 12-19 23:59:59 截止（第 7 天 23:59 可申请）
        let completed_late = FixedOffset::east_opt(8 * 3600)
            .unwrap()
            .with_ymd_and_hms(2026, 12, 12, 23, 59, 59)
            .unwrap()
            .with_timezone(&Utc);
        let day7_late = FixedOffset::east_opt(8 * 3600)
            .unwrap()
            .with_ymd_and_hms(2026, 12, 19, 23, 59, 58)
            .unwrap()
            .with_timezone(&Utc);
        assert!(is_within_after_sale_window(completed_late, day7_late));
    }

    #[test]
    fn paid_amount_allocation_and_unit_split() {
        assert_eq!(
            allocate_order_paid(31100, &[21200, 9900]),
            vec![21200, 9900]
        );
        assert_eq!(
            allocate_order_paid(15001, &[10000, 10000]),
            vec![7500, 7501]
        );
        assert_eq!(allocate_order_paid(8000, &[10000]), vec![8000]);
        assert_eq!(unit_allocations(19800, 2), vec![9900, 9900]);
        assert_eq!(unit_allocations(10000, 3), vec![3333, 3333, 3334]);
        assert_eq!(unit_allocations(1, 1), vec![1]);
    }

    #[test]
    fn refund_quota_and_amount_rules_match_acceptance_assertions() {
        // E-04: 行实付 9900，申请 10000 → 409 REFUND_EXCEEDS_PAID
        let err = resolve_line_refund_amount(9900, 1, 0, 0, 1, Some(10000)).unwrap_err();
        assert_eq!(err.code, "REFUND_EXCEEDS_PAID");
        assert_eq!(err.kind, crate::product::ErrorKind::Conflict);
        // E-19: 行数量 2 已退 1，申请数量 2 → 400 QTY_EXCEEDS_REFUNDABLE
        let err = resolve_line_refund_amount(19800, 2, 1, 9900, 2, Some(9900)).unwrap_err();
        assert_eq!(err.code, "QTY_EXCEEDS_REFUNDABLE");
        assert_eq!(err.field.as_deref(), Some("qty"));
        // E-20: 行实付 9900 已退 9900，再次申请 → 409 REFUND_EXCEEDS_PAID
        let err = resolve_line_refund_amount(9900, 1, 1, 9900, 1, Some(9900)).unwrap_err();
        assert_eq!(err.code, "REFUND_EXCEEDS_PAID");
        // E-15: 金额 0 → 400 字段级错误
        let err = resolve_line_refund_amount(9900, 1, 0, 0, 1, Some(0)).unwrap_err();
        assert_eq!(err.kind, crate::product::ErrorKind::BadRequest);
        assert_eq!(err.field.as_deref(), Some("refund_amount"));
        // N-05: 2 件 19800，选 1 件 9900 合法
        assert_eq!(
            resolve_line_refund_amount(19800, 2, 0, 0, 1, Some(9900)).unwrap(),
            9900
        );
        // 未传金额时取本次数量可退上限（2 件选 1 件 → 9900）
        assert_eq!(
            resolve_line_refund_amount(19800, 2, 0, 0, 1, None).unwrap(),
            9900
        );
        assert_eq!(
            resolve_line_refund_amount(19800, 2, 1, 9900, 1, Some(9900)).unwrap(),
            9900
        );
    }

    #[test]
    fn address_tracking_evidence_and_nonce_validation() {
        assert_eq!(validate_receiver("  林小满 ").unwrap(), "林小满");
        assert!(validate_receiver("林").is_err());
        assert_eq!(
            normalize_phone_field("138-0000-0001", "phone").unwrap(),
            "13800000001"
        );
        assert!(normalize_phone_field("1380000000", "phone").is_err());
        assert_eq!(
            validate_address_detail("文三路 90 号 3 幢 502").unwrap(),
            "文三路 90 号 3 幢 502"
        );
        assert!(validate_address_detail("短地址").is_err());
        assert_eq!(
            validate_tracking_no("SF1234567890").unwrap(),
            "SF1234567890"
        );
        assert!(validate_tracking_no("SF-123").is_err());
        assert!(validate_company("").is_err());
        assert_eq!(validate_order_qty(1).unwrap(), 1);
        assert!(validate_order_qty(0).is_err());
        assert!(validate_order_qty(100).is_err());
        assert!(validate_evidence_urls(&[
            "https://a/1.png".to_string(),
            "https://a/2.png".to_string(),
            "https://a/3.png".to_string()
        ])
        .is_ok());
        assert!(validate_evidence_urls(&[
            "https://a/1.png".to_string(),
            "https://a/2.png".to_string(),
            "https://a/3.png".to_string(),
            "https://a/4.png".to_string()
        ])
        .is_err());
        assert_eq!(normalize_after_sale_type(None).unwrap(), "refund_only");
        assert_eq!(
            normalize_after_sale_type(Some("退货退款")).unwrap(),
            "return_refund"
        );
        assert!(normalize_after_sale_type(Some("exchange")).is_err());
        assert_eq!(create_idempotency_key(7, 9, "abc"), "create:7:9:abc");
        assert!(validate_nonce(Some("bad nonce")).is_err());
    }

    #[test]
    fn parse_time_bounds_supports_date_and_rfc3339_in_shanghai() {
        let start = parse_time_bound("2026-12-19", false).unwrap();
        assert_eq!(
            start,
            FixedOffset::east_opt(8 * 3600)
                .unwrap()
                .with_ymd_and_hms(2026, 12, 19, 0, 0, 0)
                .unwrap()
                .with_timezone(&Utc)
        );
        let end = parse_time_bound("2026-12-19", true).unwrap();
        let local = end.with_timezone(&FixedOffset::east_opt(8 * 3600).unwrap());
        assert_eq!((local.hour(), local.minute(), local.second()), (23, 59, 59));
        assert_eq!(
            parse_time_bound("2026-12-19T02:00:00Z", false).unwrap(),
            Utc.with_ymd_and_hms(2026, 12, 19, 2, 0, 0).unwrap()
        );
        assert!(parse_time_bound("not-a-time", false).is_none());
    }
}
