//! 06 装修模块领域模型、校验规则、DTO 与外部契约 trait。

use std::collections::HashSet;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use serde_json::{json, Map, Value};

use crate::product::{AppError, ErrorKind};

pub const PERM_DECORATION_READ: &str = "decoration:read";
pub const PERM_DECORATION_EDIT: &str = "decoration:edit";
pub const PERM_DECORATION_PUBLISH: &str = "decoration:publish";
pub const PERM_SHOP_MANAGE: &str = "shop:manage";

pub const MAX_PAGE_NAME_CHARS: usize = 30;
pub const MAX_PAGES: i64 = 20;
pub const MAX_BLOCKS_PER_PAGE: usize = 20;
pub const MAX_BANNER_IMAGES: usize = 10;
pub const MAX_IMAGE_BLOCK_IMAGES: usize = 10;
pub const MAX_GOODS: usize = 30;
pub const MIN_CATEGORY_ITEMS: usize = 2;
pub const MAX_CATEGORY_ITEMS: usize = 10;
pub const MAX_COUPON_ITEMS: usize = 6;
pub const MIN_NAV_ITEMS: usize = 2;
pub const MAX_NAV_ITEMS: usize = 5;
pub const MAX_NAV_TEXT_CHARS: usize = 6;
pub const MAX_NOTICE_TEXT_CHARS: usize = 200;
pub const MAX_SHOP_NAME_CHARS: usize = 20;
pub const MAX_SHOP_INTRO_CHARS: usize = 100;
pub const MAX_TERMS_TITLE_CHARS: usize = 60;
pub const MAX_KEEP_VERSIONS: i64 = 5;
pub const MAX_OP_KEY_CHARS: usize = 64;

pub const BLOCK_TYPES: [&str; 7] = [
    "banner", "image", "goods", "category", "richtext", "coupon", "notice",
];

pub const DOC_AGREEMENT: &str = "agreement";
pub const DOC_PRIVACY: &str = "privacy";

pub const KEY_THEME: &str = "deco:theme";
pub const KEY_NAV: &str = "deco:nav";
pub const KEY_SHOP: &str = "deco:shop";
pub const KEY_TERMS_CURRENT: &str = "deco:terms:current";

pub fn page_cache_key(page_id: i64) -> String {
    format!("deco:page:{page_id}")
}

pub const KEY_PAGE_HOME: &str = "deco:page:home";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationStage {
    Draft,
    Publish,
}

#[derive(Debug, Clone, Default)]
pub struct AdminDecorationActor {
    pub operator_id: i64,
    pub operator_name: String,
    pub role_name: String,
    pub is_super: bool,
    pub can_read: bool,
    pub can_edit: bool,
    pub can_publish: bool,
    pub can_shop_manage: bool,
}

impl AdminDecorationActor {
    pub fn has_read(&self) -> bool {
        self.is_super || self.can_read
    }

    pub fn has_edit(&self) -> bool {
        self.is_super || self.can_edit
    }

    pub fn has_publish(&self) -> bool {
        self.is_super || self.can_publish
    }

    pub fn has_shop_manage(&self) -> bool {
        self.is_super || self.can_shop_manage
    }
}

/// 10 营销券模板展示卡：字段与领券中心 `CouponCenterItem` 同名口径对齐（金额单位：分）。
#[derive(Debug, Clone, Serialize)]
pub struct CouponCard {
    pub template_id: i64,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub amount: i32,
    pub threshold: i32,
    pub valid_type: String,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub valid_from: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub valid_to: Option<DateTime<Utc>>,
    pub valid_days: Option<i32>,
    pub status: String,
    pub state: String,
}

/// 装修保存/发布非阻断警告（当前用于未开始/已结束的券引用）。
#[derive(Debug, Clone, Serialize)]
pub struct DecorationWarning {
    pub code: String,
    pub message: String,
    pub block_index: usize,
    pub block_no: usize,
    pub block_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coupon_template_id: Option<i64>,
    pub location: String,
}

/// 区块定位文案：`第 N 个区块 · 优惠券 → #ID`（N 从 1 开始）。
pub fn coupon_block_location(block_no: usize, coupon_template_id: i64) -> String {
    format!("第 {block_no} 个区块 · 优惠券 → #{coupon_template_id}")
}

/// 10 营销（优惠券）契约适配：06 只引用既有券模板，渲染时仅展示启用中的券；停用/不可用整块隐藏。
#[async_trait]
pub trait CouponGateway: Send + Sync {
    fn is_connected(&self) -> bool {
        false
    }

    async fn active_coupon_ids(
        &self,
        coupon_template_ids: &[i64],
    ) -> Result<HashSet<i64>, AppError>;

    /// 批量读取券模板展示卡（含停用/未开始/已结束，供保存发布校验、警告与渲染使用）。
    /// 未联通实现默认返回空集，调用方不得据此判定券不存在。
    async fn coupon_cards(
        &self,
        _coupon_template_ids: &[i64],
    ) -> Result<Vec<CouponCard>, AppError> {
        Ok(Vec::new())
    }
}

/// 10 未实现时的默认实现：无法确认券启用状态，渲染时按「不可用」隐藏优惠券区块。
pub struct UnconnectedCouponGateway;

#[async_trait]
impl CouponGateway for UnconnectedCouponGateway {
    fn is_connected(&self) -> bool {
        false
    }

    async fn active_coupon_ids(
        &self,
        _coupon_template_ids: &[i64],
    ) -> Result<HashSet<i64>, AppError> {
        Ok(HashSet::new())
    }
}

/// Redis 等缓存适配 trait；缓存不可用时由服务降级直读数据库。
#[async_trait]
pub trait DecorationCache: Send + Sync {
    async fn get(&self, key: &str) -> Result<Option<String>, String>;
    async fn set(&self, key: &str, value: &str, ttl_seconds: u64) -> Result<(), String>;
    async fn del(&self, keys: &[String]) -> Result<(), String>;
}

// ---------------- 通用校验辅助 ----------------

pub fn trim_to(raw: &str, max: usize) -> String {
    raw.chars().take(max).collect()
}

pub fn validate_page_name(raw: &str) -> Result<String, AppError> {
    let name = raw.trim().to_string();
    if name.is_empty() {
        return Err(AppError::validation("name", "页面名称必填"));
    }
    if name.chars().count() > MAX_PAGE_NAME_CHARS {
        return Err(AppError::validation(
            "name",
            format!("页面名称不能超过 {MAX_PAGE_NAME_CHARS} 字"),
        ));
    }
    Ok(name)
}

pub fn validate_shop_name(raw: &str) -> Result<String, AppError> {
    let name = raw.trim().to_string();
    if name.is_empty() {
        return Err(AppError::bad_request("VALIDATION_ERROR", "店铺名称必填").with_field("name"));
    }
    if name.chars().count() > MAX_SHOP_NAME_CHARS {
        return Err(AppError::bad_request(
            "VALIDATION_ERROR",
            format!("店铺名称不能超过 {MAX_SHOP_NAME_CHARS} 字"),
        )
        .with_field("name"));
    }
    Ok(name)
}

pub fn validate_shop_intro(raw: &str) -> Result<String, AppError> {
    let intro = raw.trim().to_string();
    if intro.chars().count() > MAX_SHOP_INTRO_CHARS {
        return Err(AppError::bad_request(
            "VALIDATION_ERROR",
            format!("店铺简介不能超过 {MAX_SHOP_INTRO_CHARS} 字"),
        )
        .with_field("intro"));
    }
    Ok(intro)
}

pub fn validate_service_phone(raw: &str) -> Result<String, AppError> {
    let phone = raw.trim().to_string();
    if phone.is_empty() || phone.chars().count() > 20 {
        return Err(AppError::bad_request(
            "VALIDATION_ERROR",
            "客服电话需为 5–20 位数字，可带区号与连字符",
        )
        .with_field("service_phone"));
    }
    let digits = phone.chars().filter(|c| c.is_ascii_digit()).count();
    let valid_chars = phone
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '-' | ' ' | '+' | '(' | ')'));
    if !valid_chars || !(5..=20).contains(&digits) {
        return Err(AppError::bad_request(
            "VALIDATION_ERROR",
            "客服电话需为 5–20 位数字，可带区号与连字符",
        )
        .with_field("service_phone"));
    }
    Ok(phone)
}

fn parse_hhmm(raw: &str) -> Option<(u32, u32)> {
    let (hh, mm) = raw.trim().split_once(':')?;
    if hh.len() != 2 || mm.len() != 2 {
        return None;
    }
    let h: u32 = hh.parse().ok()?;
    let m: u32 = mm.parse().ok()?;
    if h > 23 || m > 59 {
        return None;
    }
    Some((h, m))
}

/// 24 小时制起止时间（如 `09:00-22:00` 或 `09:00–22:00`），结束需晚于开始；统一存为 `HH:MM-HH:MM`。
pub fn validate_business_hours(raw: &str) -> Result<String, AppError> {
    let text = raw.trim();
    if text.is_empty() || text.chars().count() > 24 {
        return Err(AppError::bad_request(
            "VALIDATION_ERROR",
            "营业时间格式应为 24 小时制起止时间，如 09:00-22:00",
        )
        .with_field("business_hours"));
    }
    let normalized = text.replace(['–', '—', '~', '－'], "-");
    let mut parts = normalized
        .split('-')
        .map(str::trim)
        .filter(|v| !v.is_empty());
    let start = parts.next();
    let end = parts.next();
    if parts.next().is_some() {
        return Err(AppError::bad_request(
            "VALIDATION_ERROR",
            "营业时间格式应为 24 小时制起止时间，如 09:00-22:00",
        )
        .with_field("business_hours"));
    }
    let (Some(start), Some(end)) = (start, end) else {
        return Err(AppError::bad_request(
            "VALIDATION_ERROR",
            "营业时间格式应为 24 小时制起止时间，如 09:00-22:00",
        )
        .with_field("business_hours"));
    };
    let (Some((sh, sm)), Some((eh, em))) = (parse_hhmm(start), parse_hhmm(end)) else {
        return Err(AppError::bad_request(
            "VALIDATION_ERROR",
            "营业时间格式应为 24 小时制起止时间，如 09:00-22:00",
        )
        .with_field("business_hours"));
    };
    if (eh * 60 + em) <= (sh * 60 + sm) {
        return Err(
            AppError::bad_request("VALIDATION_ERROR", "营业时间结束时间需晚于开始时间")
                .with_field("business_hours"),
        );
    }
    Ok(format!("{sh:02}:{sm:02}-{eh:02}:{em:02}"))
}

// ---------------- 主题派生色与对比度 ----------------

pub fn normalize_hex_color(raw: &str) -> Result<String, AppError> {
    let value = raw.trim();
    if value.len() != 7 || !value.starts_with('#') {
        return Err(AppError::bad_request(
            "COLOR_INVALID",
            "主色必须为 6 位 hex，如 #0071E3",
        ));
    }
    if !value[1..].chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(AppError::bad_request(
            "COLOR_INVALID",
            "主色必须为 6 位 hex，如 #0071E3",
        ));
    }
    Ok(format!("#{}", value[1..].to_ascii_uppercase()))
}

fn hex_to_rgb(hex: &str) -> (u8, u8, u8) {
    let r = u8::from_str_radix(&hex[1..3], 16).unwrap_or(0);
    let g = u8::from_str_radix(&hex[3..5], 16).unwrap_or(0);
    let b = u8::from_str_radix(&hex[5..7], 16).unwrap_or(0);
    (r, g, b)
}

fn rgb_to_hex(r: f64, g: f64, b: f64) -> String {
    let to_u8 = |v: f64| -> u8 { (v.clamp(0.0, 1.0) * 255.0).round() as u8 };
    format!("#{:02X}{:02X}{:02X}", to_u8(r), to_u8(g), to_u8(b))
}

fn rgb_to_hsl(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < f64::EPSILON {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let mut h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h /= 6.0;
    (h, s, l)
}

fn hue_to_rgb(p: f64, q: f64, mut t: f64) -> f64 {
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        return p + (q - p) * 6.0 * t;
    }
    if t < 0.5 {
        return q;
    }
    if t < 2.0 / 3.0 {
        return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
    }
    p
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> (f64, f64, f64) {
    if s.abs() < f64::EPSILON {
        return (l, l, l);
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    (
        hue_to_rgb(p, q, h + 1.0 / 3.0),
        hue_to_rgb(p, q, h),
        hue_to_rgb(p, q, h - 1.0 / 3.0),
    )
}

/// 浅色 = HSL 亮度 +8%，深色 = 亮度 -8%，保持色相与饱和度。
pub fn derive_theme_colors(primary: &str) -> (String, String) {
    let (r, g, b) = hex_to_rgb(primary);
    let (r, g, b) = (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
    let (h, s, l) = rgb_to_hsl(r, g, b);
    let (lr, lg, lb) = hsl_to_rgb(h, s, (l + 0.08).clamp(0.0, 1.0));
    let (dr, dg, db) = hsl_to_rgb(h, s, (l - 0.08).clamp(0.0, 1.0));
    (rgb_to_hex(lr, lg, lb), rgb_to_hex(dr, dg, db))
}

fn linearize_channel(v: f64) -> f64 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// 主色与白色（#FFFFFF）的 WCAG 对比度。
pub fn contrast_ratio_with_white(hex: &str) -> f64 {
    let (r, g, b) = hex_to_rgb(hex);
    let r = linearize_channel(r as f64 / 255.0);
    let g = linearize_channel(g as f64 / 255.0);
    let b = linearize_channel(b as f64 / 255.0);
    let luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    (1.05) / (luminance + 0.05)
}

// ---------------- 富文本清洗 ----------------

const ALLOWED_TAGS: [&str; 24] = [
    "p",
    "br",
    "hr",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "strong",
    "b",
    "em",
    "i",
    "u",
    "s",
    "ul",
    "ol",
    "li",
    "blockquote",
    "a",
    "img",
    "span",
    "div",
    "pre",
];

fn strip_dangerous_blocks(input: &str, tag: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let open = format!("<{tag}");
    let close = format!("</{tag}");
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0usize;
    loop {
        let Some(rel) = lower[cursor..].find(&open) else {
            out.push_str(&input[cursor..]);
            break;
        };
        let start = cursor + rel;
        // 只有在标签名后为空白、'>' 或 '/' 时才算目标标签，避免误伤 <scriptx>
        let after = start + open.len();
        let boundary_ok = input[after..]
            .chars()
            .next()
            .map(|c| c.is_ascii_whitespace() || c == '>' || c == '/')
            .unwrap_or(false);
        if !boundary_ok {
            out.push_str(&input[cursor..after]);
            cursor = after;
            continue;
        }
        out.push_str(&input[cursor..start]);
        let Some(close_rel) = lower[after..].find(&close) else {
            // 未闭合的危险标签：丢弃剩余内容更安全
            break;
        };
        let close_start = after + close_rel;
        let Some(close_end_rel) = lower[close_start..].find('>') else {
            break;
        };
        cursor = close_start + close_end_rel + 1;
        if cursor >= input.len() {
            break;
        }
    }
    out
}

fn is_safe_url(raw: &str, allow_data_image: bool) -> bool {
    let value = raw.trim();
    if value.is_empty() {
        return false;
    }
    let lower = value.to_ascii_lowercase();
    if lower.starts_with("javascript:")
        || lower.starts_with("vbscript:")
        || lower.starts_with("data:")
        || lower.contains("expression(")
    {
        return allow_data_image && lower.starts_with("data:image/");
    }
    if lower.contains("://") {
        return lower.starts_with("http://") || lower.starts_with("https://");
    }
    if lower.starts_with("//") {
        return false;
    }
    value.starts_with('/') || value.starts_with('#') || value.starts_with("pages/")
}

/// 富文本入库前清洗：移除脚本/样式/iframe 等内容，过滤事件属性与 javascript: 协议，仅保留安全标签与属性。
pub fn sanitize_html(input: &str) -> String {
    let mut cleaned = input.to_string();
    for tag in [
        "script", "style", "iframe", "object", "embed", "svg", "math",
    ] {
        cleaned = strip_dangerous_blocks(&cleaned, tag);
    }
    // 移除 HTML 注释
    while let Some(start) = cleaned.find("<!--") {
        if let Some(end_rel) = cleaned[start + 4..].find("-->") {
            cleaned.replace_range(start..start + 4 + end_rel + 3, "");
        } else {
            cleaned.truncate(start);
            break;
        }
    }
    let mut out = String::with_capacity(cleaned.len());
    let chars: Vec<char> = cleaned.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] != '<' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let Some(gt_rel) = chars[i + 1..].iter().position(|c| *c == '>') else {
            out.push_str("&lt;");
            i += 1;
            continue;
        };
        let gt = i + 1 + gt_rel;
        let inner: String = chars[i + 1..gt].iter().collect();
        let inner_trim = inner.trim();
        if inner_trim.is_empty() || inner_trim.starts_with('!') || inner_trim.starts_with('?') {
            i = gt + 1;
            continue;
        }
        let closing = inner_trim.starts_with('/');
        let body = if closing {
            inner_trim[1..].trim_start()
        } else {
            inner_trim
        };
        let self_closing = body.ends_with('/');
        let body = body.trim_end_matches('/').trim_end();
        let tag_name: String = body
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        if tag_name.is_empty() || !ALLOWED_TAGS.contains(&tag_name.as_str()) {
            i = gt + 1;
            continue;
        }
        if closing {
            out.push_str(&format!("</{tag_name}>"));
            i = gt + 1;
            continue;
        }
        let attrs_str = body[tag_name.len()..].trim();
        let mut attrs = String::new();
        if tag_name == "a" {
            if let Some(href) = extract_attr(attrs_str, "href") {
                if is_safe_url(&href, false) {
                    attrs.push_str(&format!(" href=\"{}\"", href.replace('"', "&quot;")));
                }
            }
        } else if tag_name == "img" {
            if let Some(src) = extract_attr(attrs_str, "src") {
                if is_safe_url(&src, true) {
                    attrs.push_str(&format!(" src=\"{}\"", src.replace('"', "&quot;")));
                }
            }
            if let Some(alt) = extract_attr(attrs_str, "alt") {
                attrs.push_str(&format!(" alt=\"{}\"", alt.replace('"', "&quot;")));
            }
        }
        out.push_str(&format!(
            "<{tag_name}{attrs}{}>",
            if self_closing { "/" } else { "" }
        ));
        i = gt + 1;
    }
    out
}

fn extract_attr(input: &str, name: &str) -> Option<String> {
    let lower = input.to_ascii_lowercase();
    let mut search_from = 0usize;
    while let Some(rel) = lower[search_from..].find(name) {
        let pos = search_from + rel;
        let before_ok = pos == 0
            || input[..pos]
                .chars()
                .next_back()
                .map(|c| c.is_ascii_whitespace())
                .unwrap_or(true);
        let after = pos + name.len();
        let after_ok = input[after..]
            .chars()
            .next()
            .map(|c| c == '=' || c.is_ascii_whitespace())
            .unwrap_or(false);
        if before_ok && after_ok {
            let rest = input[after..].trim_start();
            let rest = rest.strip_prefix('=')?.trim_start();
            if let Some(quote) = rest.chars().next() {
                if quote == '"' || quote == '\'' {
                    let body = &rest[1..];
                    if let Some(end) = body.find(quote) {
                        return Some(body[..end].trim().to_string());
                    }
                }
            }
            let end = rest
                .find(|c: char| c.is_ascii_whitespace())
                .unwrap_or(rest.len());
            return Some(rest[..end].trim().to_string());
        }
        search_from = after;
    }
    None
}

// ---------------- 链接校验 ----------------

pub fn normalize_link(value: &Value, allowed_types: &[&str]) -> Result<Value, AppError> {
    match value {
        Value::Null => Ok(Value::Null),
        Value::String(raw) => {
            let text = raw.trim();
            if text.is_empty() {
                return Ok(Value::Null);
            }
            let lower = text.to_ascii_lowercase();
            if lower.contains("://")
                || lower.starts_with("//")
                || lower.starts_with("javascript:")
                || lower.starts_with("data:")
                || lower.starts_with("vbscript:")
                || !(text.starts_with('/') || text.starts_with("pages/"))
                || !allowed_types.contains(&"path")
            {
                return Err(AppError::bad_request(
                    "LINK_INVALID",
                    "跳转链接仅支持站内路径或站内对象",
                ));
            }
            Ok(json!({ "type": "path", "path": text }))
        }
        Value::Object(map) => {
            let link_type = map
                .get("type")
                .or_else(|| map.get("link_type"))
                .or_else(|| map.get("target_type"))
                .and_then(Value::as_str)
                .map(|v| v.trim().to_ascii_lowercase());
            let Some(link_type) = link_type.filter(|v| !v.is_empty()) else {
                return Err(AppError::bad_request("LINK_INVALID", "跳转目标缺少类型"));
            };
            if !allowed_types.contains(&link_type.as_str()) {
                return Err(AppError::bad_request(
                    "LINK_INVALID",
                    format!("不支持的跳转目标类型: {link_type}"),
                ));
            }
            let target_id = map
                .get("target_id")
                .or_else(|| map.get("id"))
                .or_else(|| map.get("targetId"))
                .and_then(value_as_i64);
            if matches!(
                link_type.as_str(),
                "page" | "product" | "category" | "coupon"
            ) {
                let Some(target_id) = target_id.filter(|v| *v > 0) else {
                    return Err(AppError::bad_request(
                        "LINK_INVALID",
                        "跳转目标需提供有效的 target_id",
                    ));
                };
                return Ok(json!({ "type": link_type, "target_id": target_id }));
            }
            Ok(json!({ "type": link_type, "target_id": target_id }))
        }
        _ => Err(AppError::bad_request("LINK_INVALID", "跳转链接格式不合法")),
    }
}

fn value_as_i64(value: &Value) -> Option<i64> {
    if let Some(v) = value.as_i64() {
        return Some(v);
    }
    value.as_str().and_then(|s| s.trim().parse::<i64>().ok())
}

pub fn parse_version_ref(value: &Value) -> Option<i32> {
    if let Some(v) = value.as_i64() {
        return i32::try_from(v).ok();
    }
    let raw = value.as_str()?.trim();
    let raw = raw
        .strip_prefix('v')
        .or_else(|| raw.strip_prefix('V'))
        .unwrap_or(raw);
    raw.parse::<i32>().ok()
}

fn validate_image_url(raw: &str) -> Result<String, AppError> {
    let text = raw.trim();
    if text.is_empty() || text.chars().count() > 512 {
        return Err(AppError::validation(
            "url",
            "图片 URL 必填且不超过 512 字符",
        ));
    }
    if !is_safe_url(text, false) {
        return Err(AppError::bad_request(
            "LINK_INVALID",
            "图片 URL 仅支持 http/https 或站内路径",
        ));
    }
    Ok(text.to_string())
}

type ImageListResult = Result<(Vec<Value>, Vec<(i64, String)>), AppError>;

fn normalize_image_list(
    raw: Option<&Value>,
    field_prefix: &str,
    max: Option<usize>,
    code_over: &str,
) -> ImageListResult {
    let Some(value) = raw else {
        return Ok((Vec::new(), Vec::new()));
    };
    if value.is_null() {
        return Ok((Vec::new(), Vec::new()));
    }
    let Some(items) = value.as_array() else {
        return Err(AppError::validation(field_prefix, "图片列表需为数组"));
    };
    if let Some(max) = max {
        if items.len() > max {
            return Err(AppError::bad_request(
                code_over,
                format!("图片数量不能超过 {max} 张"),
            ));
        }
    }
    let mut out = Vec::with_capacity(items.len());
    let mut refs = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let Some(obj) = item.as_object() else {
            return Err(AppError::validation(
                format!("{field_prefix}[{index}]"),
                "图片项需包含 asset_id 与 url",
            ));
        };
        let asset_id = obj
            .get("asset_id")
            .or_else(|| obj.get("assetId"))
            .and_then(value_as_i64);
        if let Some(id) = asset_id {
            if id <= 0 {
                return Err(AppError::validation(
                    format!("{field_prefix}[{index}].asset_id"),
                    "asset_id 需为正整数",
                ));
            }
        }
        let url_raw = obj
            .get("url")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty());
        if asset_id.is_none() && url_raw.is_none() {
            return Err(AppError::validation(
                format!("{field_prefix}[{index}]"),
                "图片需提供 05 素材 asset_id 或原图 URL",
            ));
        }
        let url = match url_raw {
            Some(url) => validate_image_url(url)?,
            None => String::new(),
        };
        let mut normalized = Map::new();
        if let Some(id) = asset_id {
            normalized.insert("asset_id".to_string(), json!(id));
            refs.push((id, format!("{field_prefix}{index}")));
        }
        normalized.insert("url".to_string(), json!(url));
        for (key, val) in obj {
            if !matches!(key.as_str(), "asset_id" | "assetId" | "url") {
                normalized.insert(key.clone(), val.clone());
            }
        }
        out.push(Value::Object(normalized));
    }
    Ok((out, refs))
}

// ---------------- 区块校验与清洗 ----------------

pub struct NormalizedBlocks {
    pub blocks: Vec<Value>,
    pub asset_refs: Vec<(i64, String)>,
}

pub fn normalize_blocks(
    input: &[Value],
    stage: ValidationStage,
) -> Result<NormalizedBlocks, AppError> {
    if input.len() > MAX_BLOCKS_PER_PAGE {
        return Err(AppError::bad_request(
            "BLOCK_LIMIT",
            format!("单页最多 {MAX_BLOCKS_PER_PAGE} 个区块"),
        ));
    }
    let mut blocks = Vec::with_capacity(input.len());
    let mut asset_refs: Vec<(i64, String)> = Vec::new();
    for (index, raw) in input.iter().enumerate() {
        let Some(obj) = raw.as_object() else {
            return Err(AppError::validation(
                format!("blocks[{index}]"),
                "区块需为对象",
            ));
        };
        let block_type = obj
            .get("type")
            .and_then(Value::as_str)
            .map(|v| v.trim().to_ascii_lowercase())
            .unwrap_or_default();
        if !BLOCK_TYPES.contains(&block_type.as_str()) {
            return Err(AppError::bad_request(
                "BLOCK_TYPE_INVALID",
                format!("不支持的区块类型: {block_type}"),
            ));
        }
        let props = obj
            .get("props")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let mut normalized_props = props.clone();
        let normalizer: Result<Vec<(i64, String)>, AppError> = match block_type.as_str() {
            "banner" => normalize_banner(&props, stage, index, &mut normalized_props),
            "image" => normalize_image_block(&props, stage, index, &mut normalized_props),
            "goods" => normalize_goods(&props, stage, &mut normalized_props),
            "category" => normalize_category_block(&props, stage, index, &mut normalized_props),
            "richtext" => normalize_richtext(&props, index, &mut normalized_props),
            "coupon" => normalize_coupon(&props, &mut normalized_props),
            "notice" => normalize_notice(&props, stage, &mut normalized_props),
            _ => Ok(Vec::new()),
        };
        let mut refs = normalizer?;
        // 为避免同一 asset 在同一区块不同位置字段冲突，字段前缀已包含区块序号。
        asset_refs.append(&mut refs);
        let mut block = Map::new();
        if let Some(key) = obj.get("key").or_else(|| obj.get("id")) {
            if key.is_string() || key.is_i64() {
                block.insert("key".to_string(), key.clone());
            }
        }
        block.insert("type".to_string(), json!(block_type));
        block.insert("props".to_string(), Value::Object(normalized_props));
        blocks.push(Value::Object(block));
    }
    Ok(NormalizedBlocks { blocks, asset_refs })
}

fn normalize_banner(
    props: &Map<String, Value>,
    stage: ValidationStage,
    block_index: usize,
    out: &mut Map<String, Value>,
) -> Result<Vec<(i64, String)>, AppError> {
    let images_raw = props.get("images");
    let (images, mut refs) = normalize_image_list(
        images_raw,
        &format!("b{block_index}.img"),
        Some(MAX_BANNER_IMAGES),
        "BANNER_LIMIT",
    )?;
    if stage == ValidationStage::Publish && images.is_empty() {
        return Err(AppError::bad_request(
            "BANNER_IMAGES_REQUIRED",
            "轮播区块发布时至少需要 1 张图片",
        ));
    }
    out.insert("images".to_string(), Value::Array(images));
    let interval = props
        .get("interval_seconds")
        .or_else(|| props.get("interval"))
        .and_then(value_as_i64)
        .unwrap_or(4);
    if !(2..=8).contains(&interval) {
        return Err(AppError::validation(
            "interval_seconds",
            "自动播放间隔需为 2–8 秒",
        ));
    }
    out.insert("interval_seconds".to_string(), json!(interval));
    let height = props.get("height").and_then(value_as_i64).unwrap_or(172);
    if !(80..=600).contains(&height) {
        return Err(AppError::validation("height", "轮播高度需在 80–600 之间"));
    }
    out.insert("height".to_string(), json!(height));
    if let Some(link) = props.get("link") {
        let normalized = normalize_link(
            link,
            &["page", "product", "category", "coupon", "product_list"],
        )?;
        if normalized.is_null() {
            out.remove("link");
        } else {
            out.insert("link".to_string(), normalized);
        }
    }
    refs.shrink_to_fit();
    Ok(refs)
}

fn normalize_image_block(
    props: &Map<String, Value>,
    stage: ValidationStage,
    block_index: usize,
    out: &mut Map<String, Value>,
) -> Result<Vec<(i64, String)>, AppError> {
    let layout_raw = props
        .get("layout")
        .and_then(Value::as_str)
        .unwrap_or("single")
        .trim()
        .to_ascii_lowercase();
    let layout = match layout_raw.as_str() {
        "single" | "single_column" | "one" => "single",
        "double" | "double_column" | "two_column" | "two" => "double",
        "" => "single",
        _ => {
            return Err(AppError::validation(
                "layout",
                "图片区块排版仅支持 single（单图）或 double（双列）",
            ))
        }
    };
    let images_raw = props.get("images");
    let (images, refs) = normalize_image_list(
        images_raw,
        &format!("b{block_index}.img"),
        Some(MAX_IMAGE_BLOCK_IMAGES),
        "IMAGE_LIMIT",
    )?;
    if stage == ValidationStage::Publish && images.is_empty() {
        return Err(AppError::bad_request(
            "IMAGE_REQUIRED",
            "图片区块发布时至少需要 1 张图片",
        ));
    }
    out.insert("layout".to_string(), json!(layout));
    out.insert("images".to_string(), Value::Array(images));
    if let Some(link) = props.get("link") {
        let normalized = normalize_link(
            link,
            &["page", "product", "category", "coupon", "product_list"],
        )?;
        if normalized.is_null() {
            out.remove("link");
        } else {
            out.insert("link".to_string(), normalized);
        }
    }
    Ok(refs)
}

fn normalize_goods(
    props: &Map<String, Value>,
    stage: ValidationStage,
    out: &mut Map<String, Value>,
) -> Result<Vec<(i64, String)>, AppError> {
    let mode_raw = props
        .get("mode")
        .and_then(Value::as_str)
        .map(|v| v.trim().to_ascii_lowercase())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| {
            if props.get("category_id").is_some() && props.get("product_ids").is_none() {
                "category".to_string()
            } else {
                "manual".to_string()
            }
        });
    let mode = match mode_raw.as_str() {
        "manual" | "choose" | "selected" => "manual",
        "category" | "by_category" => "category",
        _ => {
            return Err(AppError::validation(
                "mode",
                "商品区块来源仅支持 manual 或 category",
            ))
        }
    };
    let columns = match props.get("columns") {
        None | Some(Value::Null) => 2,
        Some(value) => match value_as_i64(value) {
            Some(2) | Some(3) => value_as_i64(value).unwrap_or(2) as i32,
            _ => return Err(AppError::validation("columns", "商品区块列数仅支持 2 或 3")),
        },
    };
    out.insert("mode".to_string(), json!(mode));
    out.insert("columns".to_string(), json!(columns));
    if mode == "manual" {
        let mut ids: Vec<i64> = Vec::new();
        if let Some(raw) = props.get("product_ids") {
            if !raw.is_null() {
                let Some(arr) = raw.as_array() else {
                    return Err(AppError::validation("product_ids", "product_ids 需为数组"));
                };
                for item in arr {
                    let Some(id) = value_as_i64(item).filter(|v| *v > 0) else {
                        return Err(AppError::validation(
                            "product_ids",
                            "product_ids 仅支持正整数",
                        ));
                    };
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
            }
        }
        if ids.len() > MAX_GOODS {
            return Err(AppError::bad_request(
                "GOODS_LIMIT",
                format!("商品区块最多选择 {MAX_GOODS} 个商品"),
            ));
        }
        if stage == ValidationStage::Publish && ids.is_empty() {
            return Err(AppError::bad_request(
                "GOODS_EMPTY",
                "商品区块发布时至少需要 1 个商品",
            ));
        }
        out.insert("product_ids".to_string(), json!(ids));
        out.remove("category_id");
    } else {
        let category_id = props
            .get("category_id")
            .and_then(value_as_i64)
            .filter(|v| *v > 0)
            .ok_or_else(|| AppError::validation("category_id", "按分类展示需提供 category_id"))?;
        out.insert("category_id".to_string(), json!(category_id));
        out.remove("product_ids");
    }
    Ok(Vec::new())
}

fn normalize_category_block(
    props: &Map<String, Value>,
    stage: ValidationStage,
    block_index: usize,
    out: &mut Map<String, Value>,
) -> Result<Vec<(i64, String)>, AppError> {
    let raw = props.get("items");
    let items = match raw {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => items.clone(),
        _ => return Err(AppError::validation("items", "分类导航 items 需为数组")),
    };
    if items.len() > MAX_CATEGORY_ITEMS {
        return Err(AppError::bad_request(
            "CATEGORY_LIMIT",
            format!("分类导航最多 {MAX_CATEGORY_ITEMS} 个分类"),
        ));
    }
    if stage == ValidationStage::Publish && items.len() < MIN_CATEGORY_ITEMS {
        return Err(AppError::bad_request(
            "CATEGORY_LIMIT",
            format!("分类导航需为 {MIN_CATEGORY_ITEMS}–{MAX_CATEGORY_ITEMS} 个分类"),
        ));
    }
    let mut normalized_items = Vec::with_capacity(items.len());
    let mut refs = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let Some(obj) = item.as_object() else {
            return Err(AppError::validation(
                format!("items[{index}]"),
                "分类项需为对象",
            ));
        };
        let category_id = obj
            .get("category_id")
            .or_else(|| obj.get("id"))
            .and_then(value_as_i64)
            .filter(|v| *v > 0)
            .ok_or_else(|| {
                AppError::validation(format!("items[{index}].category_id"), "分类 ID 需为正整数")
            })?;
        let mut normalized = Map::new();
        normalized.insert("category_id".to_string(), json!(category_id));
        if let Some(name) = obj.get("name").and_then(Value::as_str) {
            let name = name.trim();
            if !name.is_empty() {
                if name.chars().count() > 20 {
                    return Err(AppError::validation(
                        format!("items[{index}].name"),
                        "分类名称不超过 20 字",
                    ));
                }
                normalized.insert("name".to_string(), json!(name));
            }
        }
        let icon_asset_id = obj
            .get("icon_asset_id")
            .or_else(|| obj.get("asset_id"))
            .and_then(value_as_i64);
        if let Some(id) = icon_asset_id {
            if id <= 0 {
                return Err(AppError::validation(
                    format!("items[{index}].icon_asset_id"),
                    "icon_asset_id 需为正整数",
                ));
            }
            normalized.insert("icon_asset_id".to_string(), json!(id));
            refs.push((id, format!("b{block_index}.icon{index}")));
        }
        if let Some(url) = obj.get("icon_url").and_then(Value::as_str) {
            let url = url.trim();
            if !url.is_empty() {
                let url = validate_image_url(url)?;
                normalized.insert("icon_url".to_string(), json!(url));
            }
        }
        if obj
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .is_empty()
            && obj.get("icon_asset_id").is_none()
            && obj.get("icon_url").is_none()
        {
            return Err(AppError::validation(
                format!("items[{index}]"),
                "分类导航项需包含分类 ID",
            ));
        }
        normalized_items.push(Value::Object(normalized));
    }
    out.insert("items".to_string(), Value::Array(normalized_items));
    Ok(refs)
}

fn normalize_richtext(
    props: &Map<String, Value>,
    block_index: usize,
    out: &mut Map<String, Value>,
) -> Result<Vec<(i64, String)>, AppError> {
    let raw_html = props
        .get("html")
        .or_else(|| props.get("content"))
        .or_else(|| props.get("text"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let sanitized = sanitize_html(raw_html);
    out.insert("html".to_string(), json!(sanitized));
    if props.contains_key("content") {
        out.insert("content".to_string(), json!(sanitized));
    }
    let images_raw = props.get("images");
    let (images, refs) = normalize_image_list(
        images_raw,
        &format!("b{block_index}.rich"),
        None,
        "RICH_IMAGE_LIMIT",
    )?;
    if props.contains_key("images") || !images.is_empty() {
        out.insert("images".to_string(), Value::Array(images));
    }
    Ok(refs)
}

fn normalize_coupon(
    props: &Map<String, Value>,
    out: &mut Map<String, Value>,
) -> Result<Vec<(i64, String)>, AppError> {
    let raw = props
        .get("coupon_template_ids")
        .or_else(|| props.get("coupon_ids"));
    let mut ids: Vec<i64> = Vec::new();
    if let Some(value) = raw {
        if !value.is_null() {
            let Some(arr) = value.as_array() else {
                return Err(AppError::validation(
                    "coupon_template_ids",
                    "coupon_template_ids 需为数组",
                ));
            };
            for item in arr {
                let Some(id) = value_as_i64(item).filter(|v| *v > 0) else {
                    return Err(AppError::validation(
                        "coupon_template_ids",
                        "券模板 ID 仅支持正整数",
                    ));
                };
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
    }
    if ids.len() > MAX_COUPON_ITEMS {
        return Err(AppError::bad_request(
            "COUPON_LIMIT",
            format!("优惠券区块最多选择 {MAX_COUPON_ITEMS} 张券"),
        ));
    }
    out.insert("coupon_template_ids".to_string(), json!(ids));
    out.remove("coupon_ids");
    Ok(Vec::new())
}

fn normalize_notice(
    props: &Map<String, Value>,
    stage: ValidationStage,
    out: &mut Map<String, Value>,
) -> Result<Vec<(i64, String)>, AppError> {
    let text = props
        .get("text")
        .or_else(|| props.get("content"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if text.chars().count() > MAX_NOTICE_TEXT_CHARS {
        return Err(AppError::validation(
            "text",
            format!("公告文字不能超过 {MAX_NOTICE_TEXT_CHARS} 字"),
        ));
    }
    if stage == ValidationStage::Publish && text.is_empty() {
        return Err(AppError::bad_request(
            "NOTICE_EMPTY",
            "公告区块发布时内容不能为空",
        ));
    }
    let mode_raw = props
        .get("mode")
        .and_then(Value::as_str)
        .unwrap_or("scroll")
        .trim()
        .to_ascii_lowercase();
    let mode = match mode_raw.as_str() {
        "" | "scroll" | "single" | "single_line" | "marquee" => "scroll",
        "static" | "two_line" | "two_lines" | "double" => "static",
        _ => {
            return Err(AppError::validation(
                "mode",
                "公告展示模式仅支持 scroll（单行滚动）或 static（两行静态）",
            ))
        }
    };
    out.insert("text".to_string(), json!(text));
    out.insert("mode".to_string(), json!(mode));
    if let Some(link) = props.get("link") {
        let normalized = normalize_link(
            link,
            &[
                "page",
                "product",
                "category",
                "coupon",
                "community",
                "mine",
                "product_list",
            ],
        )?;
        if normalized.is_null() {
            out.remove("link");
        } else {
            out.insert("link".to_string(), normalized);
        }
    }
    Ok(Vec::new())
}

/// 从区块中提取素材引用（模块固定 decoration；字段名不超过 24 字符）。
pub fn collect_block_asset_refs(blocks: &[Value]) -> Vec<(i64, String)> {
    let mut refs = Vec::new();
    for (index, block) in blocks.iter().enumerate() {
        let block_type = block.get("type").and_then(Value::as_str).unwrap_or("");
        let Some(props) = block.get("props").and_then(Value::as_object) else {
            continue;
        };
        match block_type {
            "banner" | "image" => {
                if let Some(images) = props.get("images").and_then(Value::as_array) {
                    for (j, image) in images.iter().enumerate() {
                        if let Some(id) = image.get("asset_id").and_then(Value::as_i64) {
                            refs.push((id, format!("b{index}.img{j}")));
                        }
                    }
                }
            }
            "category" => {
                if let Some(items) = props.get("items").and_then(Value::as_array) {
                    for (j, item) in items.iter().enumerate() {
                        if let Some(id) = item
                            .get("icon_asset_id")
                            .or_else(|| item.get("asset_id"))
                            .and_then(Value::as_i64)
                        {
                            refs.push((id, format!("b{index}.icon{j}")));
                        }
                    }
                }
            }
            "richtext" => {
                if let Some(images) = props.get("images").and_then(Value::as_array) {
                    for (j, image) in images.iter().enumerate() {
                        if let Some(id) = image.get("asset_id").and_then(Value::as_i64) {
                            refs.push((id, format!("b{index}.rich{j}")));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    refs.sort();
    refs.dedup();
    refs
}

// ---------------- 底部导航校验 ----------------

pub struct NormalizedNav {
    pub items: Vec<Value>,
    pub asset_refs: Vec<(i64, String)>,
    pub warnings: Vec<String>,
}

pub fn normalize_nav_items(
    raw_items: &[Value],
    stage: ValidationStage,
) -> Result<NormalizedNav, AppError> {
    if !(MIN_NAV_ITEMS..=MAX_NAV_ITEMS).contains(&raw_items.len()) {
        return Err(AppError::bad_request(
            "NAV_COUNT_INVALID",
            format!("底部导航需为 {MIN_NAV_ITEMS}–{MAX_NAV_ITEMS} 个 tab"),
        ));
    }
    let mut items = Vec::with_capacity(raw_items.len());
    let mut asset_refs = Vec::new();
    let mut warnings = Vec::new();
    for (index, raw) in raw_items.iter().enumerate() {
        let Some(obj) = raw.as_object() else {
            return Err(AppError::validation(
                format!("items[{index}]"),
                "导航项需为对象",
            ));
        };
        let text_raw = obj
            .get("text")
            .or_else(|| obj.get("title"))
            .or_else(|| obj.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if text_raw.is_empty() {
            return Err(AppError::validation(
                format!("items[{index}].text"),
                "导航文字必填",
            ));
        }
        let text = if text_raw.chars().count() > MAX_NAV_TEXT_CHARS {
            warnings.push(format!(
                "第 {} 个导航项文字超过 {MAX_NAV_TEXT_CHARS} 字，已截断",
                index + 1
            ));
            trim_to(text_raw, MAX_NAV_TEXT_CHARS)
        } else {
            text_raw.to_string()
        };
        let icon_obj = obj.get("icon").and_then(Value::as_object);
        let icon_asset_id = obj
            .get("icon_asset_id")
            .or_else(|| icon_obj.and_then(|m| m.get("asset_id")))
            .and_then(value_as_i64);
        if let Some(id) = icon_asset_id {
            if id <= 0 {
                return Err(AppError::validation(
                    format!("items[{index}].icon_asset_id"),
                    "icon_asset_id 需为正整数",
                ));
            }
        }
        let icon_url_raw = obj
            .get("icon_url")
            .or_else(|| obj.get("icon"))
            .or_else(|| icon_obj.and_then(|m| m.get("url")))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(validate_image_url)
            .transpose()?;
        if stage == ValidationStage::Publish && icon_asset_id.is_none() && icon_url_raw.is_none() {
            return Err(AppError::bad_request(
                "ICON_REQUIRED",
                "每个导航项必须选择图标",
            ));
        }
        let link_value = if let Some(link) = obj.get("link").filter(|v| !v.is_null()) {
            link.clone()
        } else if let Some(target) = obj.get("target").filter(|v| !v.is_null()) {
            target.clone()
        } else {
            let mut direct = Map::new();
            if let Some(t) = obj
                .get("link_type")
                .or_else(|| obj.get("target_type"))
                .or_else(|| obj.get("type"))
            {
                direct.insert("type".to_string(), t.clone());
            }
            if let Some(id) = obj.get("target_id").or_else(|| obj.get("targetId")) {
                direct.insert("target_id".to_string(), id.clone());
            }
            if direct.is_empty() {
                Value::Null
            } else {
                Value::Object(direct)
            }
        };
        if link_value.is_null() {
            return Err(AppError::bad_request(
                "LINK_INVALID",
                "每个导航项必须配置有效跳转目标",
            ));
        }
        let link = normalize_link(
            &link_value,
            &[
                "page",
                "product",
                "category",
                "community",
                "mine",
                "cart",
                "product_list",
            ],
        )?;
        if link.is_null() {
            return Err(AppError::bad_request(
                "LINK_INVALID",
                "每个导航项必须配置有效跳转目标",
            ));
        }
        let mut normalized = Map::new();
        normalized.insert("text".to_string(), json!(text));
        if let Some(id) = icon_asset_id {
            normalized.insert("icon_asset_id".to_string(), json!(id));
            asset_refs.push((id, format!("t{index}")));
        }
        if let Some(url) = icon_url_raw {
            normalized.insert("icon_url".to_string(), json!(url));
        }
        normalized.insert("link".to_string(), link);
        items.push(Value::Object(normalized));
    }
    Ok(NormalizedNav {
        items,
        asset_refs,
        warnings,
    })
}

pub fn collect_nav_asset_refs(items: &[Value]) -> Vec<(i64, String)> {
    let mut refs = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if let Some(id) = item.get("icon_asset_id").and_then(Value::as_i64) {
            refs.push((id, format!("t{index}")));
        }
    }
    refs.sort();
    refs.dedup();
    refs
}

// ---------------- 条款校验 ----------------

pub fn validate_doc_type(raw: &str) -> Result<String, AppError> {
    let doc = raw.trim().to_ascii_lowercase();
    match doc.as_str() {
        DOC_AGREEMENT | DOC_PRIVACY => Ok(doc),
        _ => Err(AppError::validation(
            "doc_type",
            "doc_type 仅支持 agreement 或 privacy",
        )),
    }
}

pub fn default_terms_title(doc_type: &str) -> &'static str {
    match doc_type {
        DOC_PRIVACY => "隐私政策",
        _ => "用户协议",
    }
}

pub fn validate_terms_title(raw: Option<&str>, doc_type: &str) -> Result<String, AppError> {
    let title = raw.map(str::trim).filter(|v| !v.is_empty()).unwrap_or("");
    let title = if title.is_empty() {
        default_terms_title(doc_type).to_string()
    } else {
        title.to_string()
    };
    if title.chars().count() > MAX_TERMS_TITLE_CHARS {
        return Err(AppError::validation(
            "title",
            format!("条款标题不能超过 {MAX_TERMS_TITLE_CHARS} 字"),
        ));
    }
    Ok(title)
}

pub fn validate_terms_content(raw: &str) -> Result<String, AppError> {
    let sanitized = sanitize_html(raw);
    if sanitized.trim().is_empty() {
        return Err(AppError::bad_request("TERMS_EMPTY", "条款内容不能为空"));
    }
    Ok(sanitized)
}

pub fn next_terms_version_no(existing: &[String]) -> String {
    let max = existing
        .iter()
        .filter_map(|v| {
            v.trim()
                .strip_prefix('v')
                .or_else(|| v.trim().strip_prefix('V'))
                .and_then(|n| n.parse::<i64>().ok())
        })
        .max()
        .unwrap_or(0);
    format!("v{}", max + 1)
}

pub fn validate_terms_version_no(raw: &str) -> Result<String, AppError> {
    let value = raw.trim();
    let number = value
        .strip_prefix('v')
        .or_else(|| value.strip_prefix('V'))
        .and_then(|n| n.parse::<i64>().ok())
        .filter(|n| *n >= 1 && *n <= 999_999);
    match number {
        Some(n) => Ok(format!("v{n}")),
        None => Err(AppError::validation(
            "version_no",
            "版本号格式应为 v1 / v2 / v3",
        )),
    }
}

// ---------------- 请求 DTO ----------------

#[derive(Debug, Clone, Deserialize)]
pub struct PageCreateRequest {
    #[serde(alias = "page_name", alias = "title")]
    pub name: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PageUpdateRequest {
    #[serde(default, alias = "page_name", alias = "title")]
    pub name: Option<String>,
    #[serde(default, alias = "draft_blocks", alias = "draft_json")]
    pub blocks: Option<Vec<Value>>,
    #[serde(default)]
    pub autosave: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PagePublishRequest {
    #[serde(default, alias = "expected_version")]
    pub base_version: Option<Value>,
    #[serde(default, alias = "idempotency_key", alias = "request_id")]
    pub idempotency_key: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PageRollbackRequest {
    #[serde(
        default,
        alias = "target_version_no",
        alias = "target_version",
        alias = "version"
    )]
    pub version_no: Option<Value>,
    #[serde(default, alias = "target_version_id")]
    pub version_id: Option<i64>,
    #[serde(default, alias = "idempotency_key", alias = "request_id")]
    pub idempotency_key: Option<String>,
    #[serde(default, alias = "expected_version")]
    pub base_version: Option<Value>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PageListQuery {
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default, alias = "keyword")]
    pub q: Option<String>,
    #[serde(default)]
    pub page: Option<i64>,
    #[serde(default)]
    pub page_size: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ThemeSaveRequest {
    #[serde(alias = "color", alias = "primary", alias = "primaryColor")]
    pub primary_color: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct ShopUpdateRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub logo_asset_id: Option<i64>,
    #[serde(default)]
    pub logo_url: Option<String>,
    #[serde(default)]
    pub intro: Option<String>,
    #[serde(default)]
    pub service_phone: Option<String>,
    #[serde(default)]
    pub business_hours: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TermsPublishRequest {
    #[serde(alias = "type")]
    pub doc_type: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default, alias = "html")]
    pub content: String,
    #[serde(default)]
    pub version_no: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct TermsListQuery {
    #[serde(default)]
    pub doc_type: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct ConsentListQuery {
    #[serde(default)]
    pub doc_type: Option<String>,
    #[serde(default)]
    pub version_id: Option<i64>,
    #[serde(default)]
    pub version_no: Option<String>,
    #[serde(default, alias = "keyword")]
    pub user: Option<String>,
    #[serde(default, alias = "from")]
    pub from_date: Option<String>,
    #[serde(default, alias = "to")]
    pub to_date: Option<String>,
    #[serde(default)]
    pub page: Option<i64>,
    #[serde(default)]
    pub page_size: Option<i64>,
    #[serde(default)]
    pub size: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct TermsCurrentQuery {
    #[serde(default)]
    pub user_id: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct ConsentRequest {
    #[serde(alias = "type")]
    pub doc_type: String,
    #[serde(default)]
    pub version_no: Option<String>,
    #[serde(default)]
    pub version_id: Option<i64>,
    #[serde(default)]
    pub source: Option<String>,
}

// ---------------- 响应 DTO ----------------

#[derive(Debug, Clone, Serialize)]
pub struct PageSummary {
    pub id: i64,
    pub name: String,
    pub status: String,
    pub is_home: bool,
    pub builtin: bool,
    pub block_count: usize,
    pub published_version_id: Option<i64>,
    pub published_version_no: Option<i32>,
    pub has_unpublished: bool,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub last_published_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub published_at: Option<DateTime<Utc>>,
    pub created_by: i64,
    pub updated_by: i64,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PageDetail {
    #[serde(flatten)]
    pub summary: PageSummary,
    pub blocks: Vec<Value>,
    pub draft_json: Vec<Value>,
    pub updated_by_name: Option<String>,
    pub published_by_name: Option<String>,
    pub warnings: Vec<DecorationWarning>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PageListResponse {
    pub items: Vec<PageSummary>,
    pub total: usize,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PagePublishResponse {
    pub page_id: i64,
    pub version_id: i64,
    pub version_no: i32,
    pub block_count: usize,
    pub published_by: i64,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub published_at: DateTime<Utc>,
    pub status: String,
    pub has_unpublished: bool,
    pub idempotent: bool,
    pub warnings: Vec<DecorationWarning>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PageVersionView {
    pub id: i64,
    pub page_id: i64,
    pub version_no: i32,
    pub block_count: i32,
    pub published_by: i64,
    pub published_by_name: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub published_at: DateTime<Utc>,
    pub snapshot: Value,
    pub is_current: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PageVersionListResponse {
    pub page_id: i64,
    pub current_version_id: Option<i64>,
    pub current_version_no: Option<i32>,
    pub versions: Vec<PageVersionView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PagePreviewResponse {
    pub page_id: i64,
    pub name: String,
    pub status: String,
    pub is_home: bool,
    pub unpublished: bool,
    pub badge: String,
    pub published_version_id: Option<i64>,
    pub published_version_no: Option<i32>,
    pub blocks: Vec<Value>,
    pub empty: bool,
    pub degraded: bool,
    pub warnings: Vec<DecorationWarning>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NavAdminResponse {
    pub id: i64,
    pub items: Vec<Value>,
    pub published_items: Vec<Value>,
    pub status: String,
    pub has_unpublished: bool,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub published_at: Option<DateTime<Utc>>,
    pub updated_by: Option<i64>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
    pub warnings: Vec<String>,
    pub idempotent: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThemeView {
    pub id: i64,
    pub primary_color: String,
    pub light_color: String,
    pub dark_color: String,
    pub contrast_ratio: f64,
    pub contrast_warning: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
    pub updated_by: Option<i64>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ShopView {
    pub id: i64,
    pub name: String,
    pub logo_asset_id: Option<i64>,
    pub logo_url: Option<String>,
    pub intro: String,
    pub service_phone: String,
    pub business_hours: String,
    pub updated_by: Option<i64>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
}

/// 任意已登录后台账号可读的店铺品牌信息（只含侧栏品牌区与浏览器标题所需字段）。
/// `configured = false` 表示尚未保存店铺信息，此时 `name` / `logo_url` 均为 `null`，接口仍返回 200。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrandView {
    pub configured: bool,
    pub name: Option<String>,
    pub logo_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TermsVersionView {
    pub id: i64,
    pub doc_type: String,
    pub version_no: String,
    pub title: String,
    pub content: String,
    pub status: String,
    pub published_by: Option<i64>,
    pub published_by_name: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub published_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TermsAdminResponse {
    pub items: Vec<TermsVersionView>,
    pub current: TermsCurrentPair,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct TermsCurrentPair {
    pub agreement: Option<TermsVersionView>,
    pub privacy: Option<TermsVersionView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TermsPublishResponse {
    pub version: TermsVersionView,
    #[serde(flatten)]
    pub version_flat: TermsVersionView,
    pub previous_version_no: Option<String>,
    pub reconsent_users: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TermsPublicItem {
    pub id: i64,
    pub doc_type: String,
    pub version_no: String,
    pub title: String,
    pub content: String,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub published_at: Option<DateTime<Utc>>,
    pub accepted: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TermsCurrentResponse {
    pub agreement: Option<TermsPublicItem>,
    pub privacy: Option<TermsPublicItem>,
    pub items: Vec<TermsPublicItem>,
    pub pending: Vec<String>,
    pub terms_required: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConsentItemView {
    pub id: i64,
    pub user_id: i64,
    pub user_no: Option<String>,
    pub nickname: Option<String>,
    pub phone_masked: Option<String>,
    pub doc_type: String,
    pub version_id: i64,
    pub version_no: String,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub agreed_at: DateTime<Utc>,
    pub ip: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConsentListResponse {
    pub items: Vec<ConsentItemView>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConsentResponse {
    pub ok: bool,
    pub id: i64,
    pub user_id: i64,
    pub doc_type: String,
    pub version_id: i64,
    pub version_no: String,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub agreed_at: DateTime<Utc>,
    pub ip: String,
    pub source: String,
    pub idempotent: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MpPageResponse {
    pub page_id: i64,
    pub name: String,
    pub version_no: i32,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub published_at: DateTime<Utc>,
    pub is_home: bool,
    pub blocks: Vec<Value>,
    pub empty: bool,
    pub degraded: bool,
    pub theme: MpThemeResponse,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MpNavResponse {
    pub items: Vec<Value>,
    pub fallback: bool,
    pub hidden_count: usize,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub published_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MpThemeResponse {
    pub primary_color: String,
    pub light_color: String,
    pub dark_color: String,
    pub contrast_ratio: f64,
    pub contrast_warning: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MpShopResponse {
    pub name: String,
    pub logo_asset_id: Option<i64>,
    pub logo_url: Option<String>,
    pub intro: String,
    pub service_phone: String,
    pub business_hours: String,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InternalPageResponse {
    pub page_id: i64,
    pub name: String,
    pub is_home: bool,
    pub status: String,
    pub version_id: i64,
    pub version_no: i32,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub published_at: DateTime<Utc>,
    pub snapshot: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct InternalTermsStatusResponse {
    pub user_id: i64,
    pub agreement_version_no: Option<String>,
    pub privacy_version_no: Option<String>,
    pub pending: Vec<String>,
    pub terms_required: bool,
}

pub fn error_code_for_forbidden() -> AppError {
    AppError::new(ErrorKind::Forbidden, "FORBIDDEN", "无权限执行该操作")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_link_cart_keeps_null_or_existing_target_id() {
        let allowed = ["page", "product", "category", "community", "mine", "cart"];
        let link = normalize_link(&json!({ "type": "cart", "target_id": null }), &allowed).unwrap();
        assert_eq!(link, json!({ "type": "cart", "target_id": null }));
        let link = normalize_link(&json!({ "type": "cart", "target_id": 7 }), &allowed).unwrap();
        assert_eq!(link, json!({ "type": "cart", "target_id": 7 }));
        let err = normalize_link(
            &json!({ "type": "cart" }),
            &["page", "product", "category", "community", "mine"],
        )
        .unwrap_err();
        assert_eq!(err.code, "LINK_INVALID");
    }

    #[test]
    fn normalize_nav_items_accepts_cart_and_normalizes_fixed_target() {
        let items = json!([
            { "text": "社区", "link": { "type": "community" } },
            { "text": "购物车", "link": { "type": "cart", "target_id": null } }
        ]);
        let nav = normalize_nav_items(items.as_array().unwrap(), ValidationStage::Draft).unwrap();
        assert_eq!(nav.items.len(), 2);
        assert_eq!(
            nav.items[1]["link"],
            json!({ "type": "cart", "target_id": null })
        );
    }

    #[test]
    fn normalize_blocks_accepts_product_list_links() {
        for stage in [ValidationStage::Draft, ValidationStage::Publish] {
            let input = json!([
                { "type": "banner", "props": { "images": [{ "url": "https://example.com/banner.png" }], "link": { "type": "product_list" } } },
                { "type": "image", "props": { "images": [{ "url": "https://example.com/image.png" }], "link": { "type": "product_list" } } },
                { "type": "notice", "props": { "text": "全部商品", "link": { "type": "product_list" } } }
            ]);
            let normalized = normalize_blocks(input.as_array().unwrap(), stage).unwrap();
            assert_eq!(normalized.blocks.len(), 3);
            for block in &normalized.blocks {
                assert_eq!(
                    block["props"]["link"],
                    json!({ "type": "product_list", "target_id": null })
                );
            }
        }
    }

    #[test]
    fn normalize_nav_items_accepts_product_list_links() {
        for stage in [ValidationStage::Draft, ValidationStage::Publish] {
            let items = json!([
                { "text": "社区", "icon_url": "https://example.com/community.png", "link": { "type": "community" } },
                { "text": "商品列表", "icon_url": "https://example.com/list.png", "link": { "type": "product_list" } }
            ]);
            let nav = normalize_nav_items(items.as_array().unwrap(), stage).unwrap();
            assert_eq!(
                nav.items[1]["link"],
                json!({ "type": "product_list", "target_id": null })
            );
        }
    }

    #[test]
    fn product_list_whitelist_keeps_invalid_link_types_rejected() {
        for block_type in ["banner", "image", "notice"] {
            for link in [
                json!({ "type": "product_lists" }),
                json!({ "type": "cart" }),
            ] {
                let input = json!([{
                    "type": block_type,
                    "props": {
                        "text": "公告",
                        "images": [{ "url": "https://example.com/image.png" }],
                        "link": link,
                    }
                }]);
                let err = normalize_blocks(input.as_array().unwrap(), ValidationStage::Draft)
                    .err()
                    .expect("invalid link must be rejected");
                assert_eq!(err.code, "LINK_INVALID", "block_type={block_type}");
            }
        }

        for link in [
            json!({ "type": "product_lists" }),
            json!({ "type": "coupon", "target_id": 1 }),
        ] {
            let items = json!([
                { "text": "社区", "link": { "type": "community" } },
                { "text": "测试", "link": link }
            ]);
            let err = normalize_nav_items(items.as_array().unwrap(), ValidationStage::Draft)
                .err()
                .expect("invalid nav link must be rejected");
            assert_eq!(err.code, "LINK_INVALID");
        }
    }
}
