//! OSS 方案 C 应用层图片 URL 策略：H1 出口读时映射、按比例灰度、两档缩略图参数与存储回正。

use serde_json::Map as JsonMap;
use serde_json::Value;
use sha2::{Digest, Sha256};
use shop_domain::asset::AssetItem;
use shop_domain::cart::{CartItemMutationResponse, CartItemView, CartMergeResponse, CartResponse};
use shop_domain::distribution::{DistributorDetail, MpTeamResponse};
use shop_domain::order::{AfterSaleDetail, OrderDetail, OrderListResponse};
use shop_domain::product::MpProductDetail;
use shop_domain::tag::TagMemberListResponse;
use shop_domain::user::{
    AdminUserDetail, AdminUserListResponse, MpLoginResponse, MpRefreshResponse, MpUserProfile,
};

use shop_domain::asset::{AssetDetail, AssetListResponse, PickerResponse};
use shop_domain::decoration::{
    BrandView, InternalPageResponse, MpNavResponse, MpPageResponse, MpShopResponse,
    NavAdminResponse, PageDetail, PagePreviewResponse, PageVersionListResponse, ShopView,
};
use shop_domain::marketing::{
    AdItem, AdListResponse, AdminCommentDetail, AdminCommunityItem, AdminCommunityListResponse,
    AdminTopicDetail, AuthorBrief, CommunityCommentItem, CommunityCommentResponse, CommunityImage,
    CommunityTopicDetail, CommunityTopicItem, CommunityTopicListResponse,
    ExchangeProductOptionListResponse, PopupAdResponse,
};
use shop_domain::product::{
    CategoryAdminItem, CategoryListResponse, MpCategoryTreeResponse, MpProductListResponse,
    ProductAdminDetail, ProductAdminListResponse,
};

pub const DEFAULT_LEGACY_PROXY_BASE: &str = "https://test3.aition.xin/oss-file";
pub const RELATIVE_PROXY_PREFIX: &str = "/oss-file/";

/// OSS 图片处理源文件大小上限：20 MiB = 20 × 1024 × 1024 = 20,971,520 字节。
/// 方案文档中的“20 MB”统一按 20 MiB 执行。
pub const OSS_PROCESS_MAX_SOURCE_BYTES: i64 = 20 * 1024 * 1024;

pub const LIST_PROCESS_WEBP: &str =
    "image/auto-orient,1/resize,m_lfit,w_480,h_480,limit_1/format,webp/quality,Q_80";
pub const LIST_PROCESS_FALLBACK: &str = "image/auto-orient,1/resize,m_lfit,w_480,h_480,limit_1";
pub const DETAIL_PROCESS_WEBP: &str =
    "image/auto-orient,1/resize,m_lfit,w_1080,h_4800,limit_1/format,webp/quality,Q_82";
pub const DETAIL_PROCESS_FALLBACK: &str = "image/auto-orient,1/resize,m_lfit,w_1080,h_4800,limit_1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThumbnailTier {
    List,
    Detail,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageUrlConfig {
    pub normalize_enabled: bool,
    pub normalize_percent: u8,
    pub legacy_proxy_base: String,
    pub direct_base_url: String,
    pub thumbnail_enabled: bool,
    pub thumbnail_webp_enabled: bool,
}

impl Default for ImageUrlConfig {
    fn default() -> Self {
        Self {
            normalize_enabled: false,
            normalize_percent: 0,
            legacy_proxy_base: DEFAULT_LEGACY_PROXY_BASE.to_string(),
            direct_base_url: String::new(),
            thumbnail_enabled: false,
            thumbnail_webp_enabled: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ImageUrlPolicy {
    cfg: ImageUrlConfig,
    legacy_prefixes: Vec<String>,
    direct_prefix: String,
    direct_is_proxy: bool,
}

impl Default for ImageUrlPolicy {
    fn default() -> Self {
        Self::from_config(ImageUrlConfig::default())
    }
}

fn parse_bool_env<F>(get: &F, name: &str) -> bool
where
    F: Fn(&str) -> Option<String>,
{
    let Some(raw) = get(name) else {
        return false;
    };
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => true,
        "false" | "0" | "no" | "off" | "" => false,
        _ => {
            tracing::warn!(env = name, "非法布尔环境变量，按 false 安全回退");
            false
        }
    }
}

fn parse_percent_env<F>(get: &F) -> u8
where
    F: Fn(&str) -> Option<String>,
{
    let Some(raw) = get("ASSET_URL_NORMALIZE_PERCENT") else {
        return 0;
    };
    let value = raw.trim();
    if value.is_empty() {
        return 0;
    }
    if value.bytes().all(|b| b.is_ascii_digit()) {
        if let Ok(n) = value.parse::<u16>() {
            if n <= 100 {
                return n as u8;
            }
        }
    }
    tracing::warn!("非法 ASSET_URL_NORMALIZE_PERCENT（须为 0-100 整数），按 0% 安全回退");
    0
}

fn non_empty_trimmed<F>(get: &F, name: &str) -> Option<String>
where
    F: Fn(&str) -> Option<String>,
{
    get(name)
        .map(|v| v.trim().trim_end_matches('/').to_string())
        .filter(|v| !v.is_empty())
}

fn bucket_base_from_endpoint(endpoint: &str, bucket: &str) -> String {
    let host = endpoint
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_end_matches('/');
    let prefix = format!("{bucket}.");
    if host.starts_with(&prefix) {
        format!("https://{host}")
    } else {
        format!("https://{bucket}.{host}")
    }
}

fn thumbnail_process(tier: ThumbnailTier, webp: bool) -> &'static str {
    match (tier, webp) {
        (ThumbnailTier::List, true) => LIST_PROCESS_WEBP,
        (ThumbnailTier::List, false) => LIST_PROCESS_FALLBACK,
        (ThumbnailTier::Detail, true) => DETAIL_PROCESS_WEBP,
        (ThumbnailTier::Detail, false) => DETAIL_PROCESS_FALLBACK,
    }
}

/// 大小写不敏感识别 `x-oss-process` 参数（含裸参数与 `x-oss-process=...` 形式）。
fn is_oss_process_param(param: &str) -> bool {
    let key = param.split_once('=').map_or(param, |(k, _)| k).trim();
    key.eq_ignore_ascii_case("x-oss-process")
}

fn split_valid_key_and_tail(rest: &str) -> Option<(&str, &str)> {
    let split = rest.find(['?', '#']).unwrap_or(rest.len());
    let (key, tail) = rest.split_at(split);
    if key.is_empty() || key.starts_with('/') {
        return None;
    }
    if key.split('/').any(|seg| seg == "..") {
        return None;
    }
    if key
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return None;
    }
    Some((key, tail))
}

fn find_tag_end(bytes: &[u8], lt: usize) -> usize {
    let mut quote = 0u8;
    let mut i = lt + 1;
    while i < bytes.len() {
        let b = bytes[i];
        if quote != 0 {
            if b == quote {
                quote = 0;
            }
        } else if b == b'"' || b == b'\'' {
            quote = b;
        } else if b == b'>' {
            return i;
        }
        i += 1;
    }
    bytes.len()
}

fn find_subslice_ci(bytes: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || from >= bytes.len() || bytes.len() - from < needle.len() {
        return None;
    }
    bytes[from..=bytes.len() - needle.len()]
        .windows(needle.len())
        .position(|w| w.eq_ignore_ascii_case(needle))
        .map(|p| from + p)
}

fn is_tag_boundary(b: u8) -> bool {
    b.is_ascii_whitespace() || b == b'>' || b == b'/'
}

fn is_raw_text_tag(name: &str) -> bool {
    ["script", "style", "textarea", "title"]
        .iter()
        .any(|t| name.eq_ignore_ascii_case(t))
}

/// 仅改写 `<img>` 标签首个 `src` 属性值；保留原标签其余字节、引号风格、实体与非目标内容。
fn rewrite_img_src<F>(html: &str, mut map_src: F) -> String
where
    F: FnMut(&str) -> String,
{
    let bytes = html.as_bytes();
    let mut out = String::with_capacity(html.len());
    let mut last_copied = 0usize;
    let mut pos = 0usize;

    while pos < bytes.len() {
        let Some(rel) = bytes[pos..].iter().position(|&b| b == b'<') else {
            break;
        };
        let lt = pos + rel;

        if html[lt..].starts_with("<!--") {
            pos = html[lt + 4..]
                .find("-->")
                .map(|end| lt + 4 + end + 3)
                .unwrap_or(bytes.len());
            continue;
        }

        let name_start = lt + 1;
        if name_start >= bytes.len() || !bytes[name_start].is_ascii_alphabetic() {
            pos = lt + 1;
            continue;
        }
        let mut name_end = name_start;
        while name_end < bytes.len() && bytes[name_end].is_ascii_alphabetic() {
            name_end += 1;
        }
        if name_end >= bytes.len() || !is_tag_boundary(bytes[name_end]) {
            pos = lt + 1;
            continue;
        }
        let name = &html[name_start..name_end];

        if is_raw_text_tag(name) {
            let open_end = find_tag_end(bytes, lt);
            if open_end >= bytes.len() {
                break;
            }
            let mut close_pat = Vec::with_capacity(name.len() + 2);
            close_pat.extend_from_slice(b"</");
            close_pat.extend_from_slice(name.as_bytes());
            let Some(close_lt) = find_subslice_ci(bytes, open_end + 1, &close_pat) else {
                break;
            };
            let close_end = find_tag_end(bytes, close_lt);
            if close_end >= bytes.len() {
                break;
            }
            pos = close_end + 1;
            continue;
        }

        if !name.eq_ignore_ascii_case("img") {
            pos = lt + 1;
            continue;
        }

        let tag_end = find_tag_end(bytes, lt);
        if tag_end >= bytes.len() {
            break;
        }

        let mut j = name_end;
        let mut found: Option<(usize, usize, String)> = None;
        while j < tag_end {
            while j < tag_end && (bytes[j].is_ascii_whitespace() || bytes[j] == b'/') {
                j += 1;
            }
            if j >= tag_end {
                break;
            }
            let attr_start = j;
            while j < tag_end
                && !bytes[j].is_ascii_whitespace()
                && !matches!(bytes[j], b'=' | b'>' | b'/')
            {
                j += 1;
            }
            if j == attr_start {
                j += 1;
                continue;
            }
            let attr_name = &html[attr_start..j];
            let mut k = j;
            while k < tag_end && bytes[k].is_ascii_whitespace() {
                k += 1;
            }
            let mut next_j = j;
            let mut value_span = None;
            if k < tag_end && bytes[k] == b'=' {
                k += 1;
                while k < tag_end && bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
                if k < tag_end && (bytes[k] == b'"' || bytes[k] == b'\'') {
                    let quote = bytes[k];
                    let vs = k + 1;
                    let mut ve = vs;
                    while ve < tag_end && bytes[ve] != quote {
                        ve += 1;
                    }
                    value_span = Some((vs, ve));
                    next_j = if ve < tag_end { ve + 1 } else { ve };
                } else {
                    let vs = k;
                    let mut ve = vs;
                    while ve < tag_end && !bytes[ve].is_ascii_whitespace() {
                        ve += 1;
                    }
                    value_span = Some((vs, ve));
                    next_j = ve;
                }
            }

            if attr_name.eq_ignore_ascii_case("src") {
                if let Some((s, e)) = value_span {
                    let orig = &html[s..e];
                    let mapped = map_src(orig);
                    if mapped != orig {
                        found = Some((s, e, mapped));
                    }
                }
                break;
            }
            j = next_j.max(j);
        }

        if let Some((s, e, mapped)) = found {
            out.push_str(&html[last_copied..s]);
            out.push_str(&mapped);
            out.push_str(&html[e..=tag_end]);
            last_copied = tag_end + 1;
        }
        pos = tag_end + 1;
    }

    out.push_str(&html[last_copied..]);
    out
}

impl ImageUrlPolicy {
    pub fn from_env() -> Self {
        Self::from_getter(|key| std::env::var(key).ok())
    }

    pub fn from_getter<F>(get: F) -> Self
    where
        F: Fn(&str) -> Option<String>,
    {
        let direct_base_url = non_empty_trimmed(&get, "OSS_PUBLIC_BASE_URL").unwrap_or_else(|| {
            match (
                non_empty_trimmed(&get, "OSS_BUCKET"),
                get("OSS_ENDPOINT").filter(|v| !v.trim().is_empty()),
            ) {
                (Some(bucket), Some(endpoint)) => bucket_base_from_endpoint(&endpoint, &bucket),
                _ => String::new(),
            }
        });
        Self::from_config(ImageUrlConfig {
            normalize_enabled: parse_bool_env(&get, "ASSET_URL_NORMALIZE_ENABLED"),
            normalize_percent: parse_percent_env(&get),
            legacy_proxy_base: non_empty_trimmed(&get, "ASSET_LEGACY_PROXY_BASE")
                .unwrap_or_else(|| DEFAULT_LEGACY_PROXY_BASE.to_string()),
            direct_base_url,
            thumbnail_enabled: parse_bool_env(&get, "OSS_THUMBNAIL_ENABLED"),
            thumbnail_webp_enabled: parse_bool_env(&get, "OSS_THUMBNAIL_WEBP_ENABLED"),
        })
    }

    pub fn from_config(mut cfg: ImageUrlConfig) -> Self {
        cfg.legacy_proxy_base = cfg
            .legacy_proxy_base
            .trim()
            .trim_end_matches('/')
            .to_string();
        if cfg.legacy_proxy_base.is_empty() {
            cfg.legacy_proxy_base = DEFAULT_LEGACY_PROXY_BASE.to_string();
        }
        cfg.direct_base_url = cfg.direct_base_url.trim().trim_end_matches('/').to_string();
        cfg.normalize_percent = cfg.normalize_percent.min(100);

        let mut legacy_prefixes = vec![
            format!("{}/", cfg.legacy_proxy_base),
            RELATIVE_PROXY_PREFIX.to_string(),
        ];
        if let Some(https_rest) = cfg.legacy_proxy_base.strip_prefix("https://") {
            legacy_prefixes.push(format!("http://{https_rest}/"));
        }
        legacy_prefixes.dedup();

        let direct_prefix = if cfg.direct_base_url.is_empty() {
            String::new()
        } else {
            format!("{}/", cfg.direct_base_url)
        };
        let legacy_path_is_oss_file = cfg
            .legacy_proxy_base
            .split("://")
            .nth(1)
            .map(|rest| {
                let path = rest.split_once('/').map(|(_, p)| p).unwrap_or("");
                path == "oss-file" || path.ends_with("/oss-file")
            })
            .unwrap_or(false);
        let direct_path_is_oss_file = cfg
            .direct_base_url
            .split("://")
            .nth(1)
            .map(|rest| {
                let path = rest.split_once('/').map(|(_, p)| p).unwrap_or("");
                path == "oss-file" || path.ends_with("/oss-file")
            })
            .unwrap_or(false);
        let direct_is_proxy = cfg.direct_base_url == cfg.legacy_proxy_base
            || (direct_path_is_oss_file && legacy_path_is_oss_file)
            || cfg.direct_base_url.ends_with("/oss-file");

        Self {
            cfg,
            legacy_prefixes,
            direct_prefix,
            direct_is_proxy,
        }
    }

    pub fn config(&self) -> &ImageUrlConfig {
        &self.cfg
    }

    pub fn normalize_active(&self) -> bool {
        self.cfg.normalize_enabled
            && self.cfg.normalize_percent > 0
            && !self.direct_prefix.is_empty()
    }

    pub fn thumbnail_active(&self) -> bool {
        self.cfg.thumbnail_enabled && !self.direct_prefix.is_empty() && !self.direct_is_proxy
    }

    pub fn is_noop(&self) -> bool {
        !self.normalize_active() && !self.thumbnail_active()
    }

    fn in_gray_bucket(&self, subject: &str) -> bool {
        if self.cfg.normalize_percent >= 100 {
            return true;
        }
        if self.cfg.normalize_percent == 0 {
            return false;
        }
        let mut hasher = Sha256::new();
        hasher.update(b"hope-oss-h1-gray-v1\0");
        hasher.update(subject.as_bytes());
        let digest = hasher.finalize();
        let mut first8 = [0u8; 8];
        first8.copy_from_slice(&digest[..8]);
        let bucket = u64::from_be_bytes(first8) % 10_000;
        bucket < u64::from(self.cfg.normalize_percent) * 100
    }

    pub fn normalize_asset_url(&self, raw: &str, subject: Option<&str>) -> String {
        if !self.normalize_active() {
            return raw.to_string();
        }
        for prefix in &self.legacy_prefixes {
            if let Some(rest) = raw.strip_prefix(prefix.as_str()) {
                let Some((key, tail)) = split_valid_key_and_tail(rest) else {
                    return raw.to_string();
                };
                let bucket_subject = subject.unwrap_or(key);
                if !self.in_gray_bucket(bucket_subject) {
                    return raw.to_string();
                }
                return format!("{}/{key}{tail}", self.cfg.direct_base_url);
            }
        }
        raw.to_string()
    }

    pub fn thumbnail_url(&self, raw: &str, tier: ThumbnailTier) -> String {
        self.thumbnail_url_checked(raw, tier, None, None, None)
    }

    fn thumbnail_url_checked(
        &self,
        raw: &str,
        tier: ThumbnailTier,
        bytes: Option<i64>,
        width: Option<i32>,
        height: Option<i32>,
    ) -> String {
        if !self.thumbnail_active() || !raw.starts_with(&self.direct_prefix) {
            return raw.to_string();
        }
        let rest = &raw[self.direct_prefix.len()..];
        if rest.is_empty() || rest.starts_with('/') {
            return raw.to_string();
        }

        let frag_pos = raw.find('#').unwrap_or(raw.len());
        let before_frag = &raw[..frag_pos];
        let frag = &raw[frag_pos..];
        if let Some(q_pos) = before_frag.find('?') {
            let query = &before_frag[q_pos + 1..];
            if query.split('&').any(is_oss_process_param) {
                return raw.to_string();
            }
        }

        if let Some(b) = bytes {
            if b > OSS_PROCESS_MAX_SOURCE_BYTES {
                return raw.to_string();
            }
        }
        if let (Some(w), Some(h)) = (width, height) {
            if w > 0 && h > 0 {
                let max_side = if self.cfg.thumbnail_webp_enabled {
                    16_383
                } else {
                    30_000
                };
                let pixels = i64::from(w) * i64::from(h);
                if w > max_side || h > max_side || pixels > 250_000_000 {
                    return raw.to_string();
                }
            }
        }

        let process = thumbnail_process(tier, self.cfg.thumbnail_webp_enabled);
        if !before_frag.contains('?') {
            format!("{before_frag}?x-oss-process={process}{frag}")
        } else if before_frag.ends_with('?') || before_frag.ends_with('&') {
            format!("{before_frag}x-oss-process={process}{frag}")
        } else {
            format!("{before_frag}&x-oss-process={process}{frag}")
        }
    }

    pub fn map_image_url(
        &self,
        raw: &str,
        tier: Option<ThumbnailTier>,
        subject: Option<&str>,
    ) -> String {
        if self.is_noop() {
            return raw.to_string();
        }
        let normalized = self.normalize_asset_url(raw, subject);
        match tier {
            Some(tier) => self.thumbnail_url(&normalized, tier),
            None => normalized,
        }
    }

    pub fn map_html_images(
        &self,
        html: &str,
        tier: Option<ThumbnailTier>,
        subject: Option<&str>,
    ) -> String {
        if self.is_noop() || !html.contains('<') {
            return html.to_string();
        }
        rewrite_img_src(html, |src| self.map_image_url(src, tier, subject))
    }

    pub fn canonicalize_storage_url(&self, raw: &str) -> String {
        if self.is_noop() {
            return raw.to_string();
        }
        let on_direct = !self.direct_prefix.is_empty() && raw.starts_with(&self.direct_prefix);
        let on_proxy = self
            .legacy_prefixes
            .iter()
            .any(|p| raw.starts_with(p.as_str()));
        if !on_direct && !on_proxy {
            return raw.to_string();
        }

        let frag_pos = raw.find('#').unwrap_or(raw.len());
        let before_frag = &raw[..frag_pos];
        let frag = &raw[frag_pos..];
        let cleaned = match before_frag.find('?') {
            Some(q_pos) => {
                let base = &before_frag[..q_pos];
                let query = &before_frag[q_pos + 1..];
                let kept: Vec<&str> = query
                    .split('&')
                    .filter(|p| !p.is_empty() && !is_oss_process_param(p))
                    .collect();
                if kept.is_empty() {
                    format!("{base}{frag}")
                } else {
                    format!("{base}?{}{frag}", kept.join("&"))
                }
            }
            None => raw.to_string(),
        };

        if on_direct && !self.direct_is_proxy && self.cfg.normalize_enabled {
            if let Some(rest) = cleaned.strip_prefix(&self.direct_prefix) {
                return format!("{}/{rest}", self.cfg.legacy_proxy_base);
            }
        }
        cleaned
    }

    pub fn canonicalize_storage_html(&self, html: &str) -> String {
        if self.is_noop() || !html.contains('<') {
            return html.to_string();
        }
        rewrite_img_src(html, |src| self.canonicalize_storage_url(src))
    }

    pub fn canonicalize_storage_blocks(&self, blocks: &mut [Value]) {
        if self.is_noop() {
            return;
        }
        self.transform_blocks(blocks, None, false, true);
    }

    fn transform_opt_str(
        &self,
        obj: &mut JsonMap<String, Value>,
        key: &str,
        tier: Option<ThumbnailTier>,
        subject: Option<&str>,
        storage: bool,
    ) {
        let Some(Value::String(s)) = obj.get(key) else {
            return;
        };
        let next = if storage {
            self.canonicalize_storage_url(s)
        } else {
            self.map_image_url(s, tier, subject)
        };
        if next != *s {
            obj.insert(key.to_string(), Value::String(next));
        }
    }

    fn transform_url_array(
        &self,
        obj: &mut JsonMap<String, Value>,
        array_key: &str,
        item_key: &str,
        tier: Option<ThumbnailTier>,
        subject: Option<&str>,
        storage: bool,
    ) {
        let Some(Value::Array(arr)) = obj.get_mut(array_key) else {
            return;
        };
        for item in arr {
            if let Some(m) = item.as_object_mut() {
                self.transform_opt_str(m, item_key, tier, subject, storage);
            }
        }
    }

    fn transform_html_prop(
        &self,
        obj: &mut JsonMap<String, Value>,
        key: &str,
        tier: Option<ThumbnailTier>,
        subject: Option<&str>,
        storage: bool,
    ) {
        let Some(Value::String(html)) = obj.get(key) else {
            return;
        };
        let next = if storage {
            self.canonicalize_storage_html(html)
        } else {
            self.map_html_images(html, tier, subject)
        };
        if next != *html {
            obj.insert(key.to_string(), Value::String(next));
        }
    }

    fn transform_blocks(
        &self,
        blocks: &mut [Value],
        subject: Option<&str>,
        with_thumbnails: bool,
        storage: bool,
    ) {
        for block in blocks {
            let ty = block
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let Some(props) = block.get_mut("props").and_then(Value::as_object_mut) else {
                continue;
            };
            if storage {
                self.transform_url_array(props, "images", "url", None, None, true);
                self.transform_url_array(props, "items", "main_image_url", None, None, true);
                self.transform_url_array(props, "items", "icon_url", None, None, true);
                self.transform_opt_str(props, "icon_url", None, None, true);
                self.transform_opt_str(props, "image_url", None, None, true);
                self.transform_html_prop(props, "html", None, None, true);
                if ty == "richtext" {
                    self.transform_html_prop(props, "content", None, None, true);
                    self.transform_html_prop(props, "text", None, None, true);
                }
                continue;
            }
            let detail_tier = with_thumbnails.then_some(ThumbnailTier::Detail);
            let list_tier = with_thumbnails.then_some(ThumbnailTier::List);
            match ty.as_str() {
                "banner" | "image" => {
                    self.transform_url_array(props, "images", "url", detail_tier, subject, false);
                }
                "goods" => {
                    self.transform_url_array(
                        props,
                        "items",
                        "main_image_url",
                        list_tier,
                        subject,
                        false,
                    );
                }
                "category" => {
                    self.transform_url_array(props, "items", "icon_url", list_tier, subject, false);
                }
                "richtext" => {
                    self.transform_html_prop(props, "html", detail_tier, subject, false);
                    self.transform_html_prop(props, "content", detail_tier, subject, false);
                    self.transform_html_prop(props, "text", detail_tier, subject, false);
                    self.transform_url_array(props, "images", "url", detail_tier, subject, false);
                }
                _ => {}
            }
        }
    }

    fn transform_snapshot(
        &self,
        snapshot: &mut Value,
        subject: Option<&str>,
        with_thumbnails: bool,
    ) {
        if snapshot.is_array() {
            if let Some(arr) = snapshot.as_array_mut() {
                self.transform_blocks(arr, subject, with_thumbnails, false);
            }
        } else if let Some(obj) = snapshot.as_object_mut() {
            if let Some(Value::Array(arr)) = obj.get_mut("blocks") {
                self.transform_blocks(arr, subject, with_thumbnails, false);
            }
        }
    }

    fn transform_nav_items(&self, items: &mut [Value], subject: Option<&str>) {
        for item in items {
            if let Some(obj) = item.as_object_mut() {
                self.transform_opt_str(obj, "icon_url", None, subject, false);
                self.transform_opt_str(obj, "iconUrl", None, subject, false);
                self.transform_opt_str(obj, "icon", None, subject, false);
                if let Some(Value::Object(icon)) = obj.get_mut("icon") {
                    self.transform_opt_str(icon, "url", None, subject, false);
                }
            }
        }
    }

    fn map_h1_opt(&self, value: &mut Option<String>, subject: Option<&str>) {
        if let Some(s) = value {
            let next = self.normalize_asset_url(s, subject);
            if next != *s {
                *s = next;
            }
        }
    }

    fn map_asset_item_inner(&self, item: &mut AssetItem, subject: Option<&str>) {
        let next_url = self.normalize_asset_url(&item.url, subject);
        if next_url != item.url {
            item.url = next_url;
        }
        if self.thumbnail_active() {
            let t = self.thumbnail_url_checked(
                &item.url,
                ThumbnailTier::List,
                Some(item.bytes),
                Some(item.width),
                Some(item.height),
            );
            item.thumbnail_url = if t != item.url { Some(t) } else { None };
        } else {
            item.thumbnail_url = None;
        }
    }

    pub fn map_asset_list(&self, resp: &mut AssetListResponse, subject: Option<&str>) {
        if self.is_noop() {
            return;
        }
        for item in &mut resp.items {
            self.map_asset_item_inner(item, subject);
        }
    }

    pub fn map_asset_detail(&self, resp: &mut AssetDetail, subject: Option<&str>) {
        if self.is_noop() {
            return;
        }
        self.map_asset_item_inner(&mut resp.asset, subject);
    }

    pub fn map_picker(&self, resp: &mut PickerResponse, subject: Option<&str>) {
        if self.is_noop() {
            return;
        }
        for item in &mut resp.items {
            self.map_asset_item_inner(&mut item.asset, subject);
        }
        for selected in &mut resp.selected {
            let next = self.normalize_asset_url(&selected.url, subject);
            if next != selected.url {
                selected.url = next;
            }
            if self.thumbnail_active() {
                let t = self.thumbnail_url_checked(
                    &selected.url,
                    ThumbnailTier::List,
                    None,
                    Some(selected.width),
                    Some(selected.height),
                );
                selected.thumbnail_url = if t != selected.url { Some(t) } else { None };
            } else {
                selected.thumbnail_url = None;
            }
        }
    }

    pub fn map_product_admin_list(
        &self,
        resp: &mut ProductAdminListResponse,
        subject: Option<&str>,
    ) {
        if self.is_noop() {
            return;
        }
        for item in &mut resp.items {
            self.map_h1_opt_with_tier(&mut item.main_image_url, Some(ThumbnailTier::List), subject);
        }
    }

    fn map_h1_opt_with_tier(
        &self,
        value: &mut Option<String>,
        tier: Option<ThumbnailTier>,
        subject: Option<&str>,
    ) {
        if let Some(s) = value {
            let next = self.map_image_url(s, tier, subject);
            if next != *s {
                *s = next;
            }
        }
    }

    pub fn map_product_admin_detail(&self, resp: &mut ProductAdminDetail, subject: Option<&str>) {
        if !self.normalize_active() {
            return;
        }
        self.map_h1_opt(&mut resp.main_image_url, subject);
        for u in &mut resp.image_urls {
            let next = self.normalize_asset_url(u, subject);
            if next != *u {
                *u = next;
            }
        }
        let html = self.map_html_images(&resp.detail_html, None, subject);
        if html != resp.detail_html {
            resp.detail_html = html;
        }
    }

    pub fn map_mp_product_list(&self, resp: &mut MpProductListResponse, subject: Option<&str>) {
        if self.is_noop() {
            return;
        }
        for item in &mut resp.items {
            self.map_h1_opt_with_tier(&mut item.main_image_url, Some(ThumbnailTier::List), subject);
        }
    }

    pub fn map_mp_product_detail(&self, resp: &mut MpProductDetail, subject: Option<&str>) {
        if self.is_noop() {
            return;
        }
        self.map_h1_opt_with_tier(
            &mut resp.main_image_url,
            Some(ThumbnailTier::Detail),
            subject,
        );
        for u in &mut resp.image_urls {
            let next = self.map_image_url(u, Some(ThumbnailTier::Detail), subject);
            if next != *u {
                *u = next;
            }
        }
        let html = self.map_html_images(&resp.detail_html, Some(ThumbnailTier::Detail), subject);
        if html != resp.detail_html {
            resp.detail_html = html;
        }
    }

    pub fn map_categories_mp(&self, resp: &mut MpCategoryTreeResponse, subject: Option<&str>) {
        if self.is_noop() {
            return;
        }
        for node in &mut resp.items {
            self.map_h1_opt_with_tier(&mut node.image_url, Some(ThumbnailTier::List), subject);
            for child in &mut node.children {
                self.map_h1_opt_with_tier(&mut child.image_url, Some(ThumbnailTier::List), subject);
            }
        }
    }

    pub fn map_categories_admin(&self, resp: &mut CategoryListResponse, subject: Option<&str>) {
        if !self.normalize_active() {
            return;
        }
        for item in &mut resp.items {
            self.map_category_admin_item(item, subject);
        }
    }

    pub fn map_category_admin_item(&self, item: &mut CategoryAdminItem, subject: Option<&str>) {
        self.map_h1_opt(&mut item.image_url, subject);
    }

    pub fn map_shop(&self, view: &mut ShopView, subject: Option<&str>) {
        self.map_h1_opt(&mut view.logo_url, subject);
    }

    pub fn map_mp_shop(&self, view: &mut MpShopResponse, subject: Option<&str>) {
        self.map_h1_opt(&mut view.logo_url, subject);
    }

    pub fn map_brand(&self, view: &mut BrandView, subject: Option<&str>) {
        self.map_h1_opt(&mut view.logo_url, subject);
    }

    pub fn map_mp_nav(&self, resp: &mut MpNavResponse, subject: Option<&str>) {
        if self.normalize_active() {
            self.transform_nav_items(&mut resp.items, subject);
        }
    }

    pub fn map_nav_admin(&self, resp: &mut NavAdminResponse, subject: Option<&str>) {
        if self.normalize_active() {
            self.transform_nav_items(&mut resp.items, subject);
            self.transform_nav_items(&mut resp.published_items, subject);
        }
    }

    pub fn map_mp_page(&self, resp: &mut MpPageResponse, subject: Option<&str>) {
        if self.is_noop() {
            return;
        }
        self.transform_blocks(&mut resp.blocks, subject, true, false);
    }

    pub fn map_page_preview(&self, resp: &mut PagePreviewResponse, subject: Option<&str>) {
        if self.is_noop() {
            return;
        }
        self.transform_blocks(&mut resp.blocks, subject, true, false);
    }

    pub fn map_page_detail(&self, resp: &mut PageDetail, subject: Option<&str>) {
        if !self.normalize_active() {
            return;
        }
        self.transform_blocks(&mut resp.blocks, subject, false, false);
        self.transform_blocks(&mut resp.draft_json, subject, false, false);
    }

    pub fn map_version_list(&self, resp: &mut PageVersionListResponse, subject: Option<&str>) {
        if self.is_noop() {
            return;
        }
        for version in &mut resp.versions {
            self.transform_snapshot(&mut version.snapshot, subject, true);
        }
    }

    pub fn map_internal_page(&self, resp: &mut InternalPageResponse, subject: Option<&str>) {
        if self.is_noop() {
            return;
        }
        self.transform_snapshot(&mut resp.snapshot, subject, true);
    }

    pub fn map_popup_ad(&self, resp: &mut PopupAdResponse, subject: Option<&str>) {
        if !self.normalize_active() {
            return;
        }
        if let Some(ad) = &mut resp.ad {
            self.map_ad_item(ad, subject);
        }
    }

    pub fn map_ads(&self, resp: &mut AdListResponse, subject: Option<&str>) {
        if !self.normalize_active() {
            return;
        }
        for item in &mut resp.items {
            self.map_ad_item(item, subject);
        }
    }

    pub fn map_ad_item(&self, item: &mut AdItem, subject: Option<&str>) {
        let next = self.normalize_asset_url(&item.image_url, subject);
        if next != item.image_url {
            item.image_url = next;
        }
    }

    fn map_h1_str(&self, value: &mut String, subject: Option<&str>) {
        if !self.normalize_active() {
            return;
        }
        let next = self.normalize_asset_url(value, subject);
        if next != *value {
            *value = next;
        }
    }

    fn map_cart_item_views(&self, items: &mut [CartItemView], subject: Option<&str>) {
        for item in items {
            self.map_h1_str(&mut item.image_url, subject);
        }
    }

    pub fn map_cart_response(&self, resp: &mut CartResponse, subject: Option<&str>) {
        if !self.normalize_active() {
            return;
        }
        self.map_cart_item_views(&mut resp.items, subject);
        self.map_cart_item_views(&mut resp.valid_items, subject);
        self.map_cart_item_views(&mut resp.invalid_items, subject);
    }

    pub fn map_cart_item_mutation(
        &self,
        resp: &mut CartItemMutationResponse,
        subject: Option<&str>,
    ) {
        if !self.normalize_active() {
            return;
        }
        if let Some(item) = &mut resp.item {
            self.map_h1_str(&mut item.image_url, subject);
        }
    }

    pub fn map_cart_merge(&self, resp: &mut CartMergeResponse, subject: Option<&str>) {
        if !self.normalize_active() {
            return;
        }
        self.map_cart_item_views(&mut resp.items, subject);
        self.map_cart_item_views(&mut resp.valid_items, subject);
        self.map_cart_item_views(&mut resp.invalid_cart_items, subject);
    }

    pub fn map_order_list(&self, resp: &mut OrderListResponse, subject: Option<&str>) {
        if !self.normalize_active() {
            return;
        }
        for order in &mut resp.items {
            for item in &mut order.items {
                self.map_h1_str(&mut item.image_url, subject);
            }
        }
    }

    pub fn map_order_detail(&self, resp: &mut OrderDetail, subject: Option<&str>) {
        if !self.normalize_active() {
            return;
        }
        for item in &mut resp.items {
            self.map_h1_str(&mut item.image_url, subject);
        }
    }

    pub fn map_after_sale_detail(&self, resp: &mut AfterSaleDetail, subject: Option<&str>) {
        if !self.normalize_active() {
            return;
        }
        for item in &mut resp.items {
            self.map_h1_str(&mut item.image_url, subject);
        }
        for url in &mut resp.evidence_urls {
            self.map_h1_str(url, subject);
        }
    }

    pub fn map_exchange_product_options(
        &self,
        resp: &mut ExchangeProductOptionListResponse,
        subject: Option<&str>,
    ) {
        if !self.normalize_active() {
            return;
        }
        for item in &mut resp.items {
            self.map_h1_opt(&mut item.main_image_url, subject);
        }
    }

    fn map_author_brief_inner(&self, author: &mut AuthorBrief, subject: Option<&str>) {
        self.map_h1_str(&mut author.avatar_url, subject);
    }

    fn map_community_images_inner(&self, images: &mut [CommunityImage], subject: Option<&str>) {
        for img in images {
            self.map_h1_str(&mut img.url, subject);
        }
    }

    fn map_community_topic_inner(&self, item: &mut CommunityTopicItem, subject: Option<&str>) {
        self.map_author_brief_inner(&mut item.author, subject);
        self.map_community_images_inner(&mut item.images, subject);
    }

    fn map_community_comment_inner(&self, item: &mut CommunityCommentItem, subject: Option<&str>) {
        self.map_author_brief_inner(&mut item.author, subject);
    }

    pub fn map_community_topic_item(&self, item: &mut CommunityTopicItem, subject: Option<&str>) {
        if !self.normalize_active() {
            return;
        }
        self.map_community_topic_inner(item, subject);
    }

    pub fn map_community_topic_list(
        &self,
        resp: &mut CommunityTopicListResponse,
        subject: Option<&str>,
    ) {
        if !self.normalize_active() {
            return;
        }
        for item in &mut resp.items {
            self.map_community_topic_inner(item, subject);
        }
    }

    pub fn map_community_topic_detail(
        &self,
        resp: &mut CommunityTopicDetail,
        subject: Option<&str>,
    ) {
        if !self.normalize_active() {
            return;
        }
        self.map_community_topic_inner(&mut resp.topic, subject);
        for comment in &mut resp.comments {
            self.map_community_comment_inner(comment, subject);
        }
    }

    pub fn map_community_comment_response(
        &self,
        resp: &mut CommunityCommentResponse,
        subject: Option<&str>,
    ) {
        if !self.normalize_active() {
            return;
        }
        self.map_community_comment_inner(&mut resp.comment, subject);
    }

    fn map_admin_community_inner(&self, item: &mut AdminCommunityItem, subject: Option<&str>) {
        self.map_community_images_inner(&mut item.images, subject);
        self.map_author_brief_inner(&mut item.author, subject);
    }

    pub fn map_admin_community_item(&self, item: &mut AdminCommunityItem, subject: Option<&str>) {
        if !self.normalize_active() {
            return;
        }
        self.map_admin_community_inner(item, subject);
    }

    pub fn map_admin_community_list(
        &self,
        resp: &mut AdminCommunityListResponse,
        subject: Option<&str>,
    ) {
        if !self.normalize_active() {
            return;
        }
        for item in &mut resp.items {
            self.map_admin_community_inner(item, subject);
        }
    }

    pub fn map_admin_topic_detail(&self, resp: &mut AdminTopicDetail, subject: Option<&str>) {
        if !self.normalize_active() {
            return;
        }
        self.map_admin_community_inner(&mut resp.topic, subject);
        for comment in &mut resp.comments {
            self.map_admin_community_inner(comment, subject);
        }
    }

    pub fn map_admin_comment_detail(&self, resp: &mut AdminCommentDetail, subject: Option<&str>) {
        if !self.normalize_active() {
            return;
        }
        self.map_admin_community_inner(&mut resp.comment, subject);
        self.map_admin_community_inner(&mut resp.topic, subject);
    }

    pub fn map_mp_user_profile(&self, profile: &mut MpUserProfile, subject: Option<&str>) {
        if !self.normalize_active() {
            return;
        }
        self.map_h1_str(&mut profile.avatar_url, subject);
    }

    pub fn map_mp_login_response(&self, resp: &mut MpLoginResponse, subject: Option<&str>) {
        if !self.normalize_active() {
            return;
        }
        if let Some(user) = &mut resp.user {
            self.map_h1_str(&mut user.avatar_url, subject);
        }
    }

    pub fn map_mp_refresh_response(&self, resp: &mut MpRefreshResponse, subject: Option<&str>) {
        if !self.normalize_active() {
            return;
        }
        self.map_h1_str(&mut resp.user.avatar_url, subject);
    }

    pub fn map_admin_user_list(&self, resp: &mut AdminUserListResponse, subject: Option<&str>) {
        if !self.normalize_active() {
            return;
        }
        for item in &mut resp.items {
            self.map_h1_str(&mut item.avatar_url, subject);
        }
    }

    pub fn map_admin_user_detail(&self, resp: &mut AdminUserDetail, subject: Option<&str>) {
        if !self.normalize_active() {
            return;
        }
        self.map_h1_str(&mut resp.user.avatar_url, subject);
    }

    pub fn map_distributor_detail(&self, resp: &mut DistributorDetail, subject: Option<&str>) {
        if !self.normalize_active() {
            return;
        }
        self.map_h1_opt(&mut resp.avatar_url, subject);
        for d in &mut resp.direct_downlines {
            self.map_h1_opt(&mut d.avatar_url, subject);
        }
    }

    pub fn map_mp_team(&self, resp: &mut MpTeamResponse, subject: Option<&str>) {
        if !self.normalize_active() {
            return;
        }
        for d in &mut resp.direct_downlines {
            self.map_h1_opt(&mut d.avatar_url, subject);
        }
        for d in &mut resp.second_level_downlines {
            self.map_h1_opt(&mut d.avatar_url, subject);
        }
    }

    pub fn map_tag_member_list(&self, resp: &mut TagMemberListResponse, subject: Option<&str>) {
        if !self.normalize_active() {
            return;
        }
        for item in &mut resp.items {
            self.map_h1_str(&mut item.avatar_url, subject);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};
    use serde_json::json;
    use shop_domain::asset::{AssetItem, PickerItem, PickerSelected};
    use shop_domain::decoration::{MpThemeResponse, PageVersionView};
    use shop_domain::product::{
        MpCategoryChild, MpCategoryNode, MpProductCard, MpProductDetail, ProductAdminListItem,
    };
    use std::collections::{BTreeMap, HashSet};

    const DIRECT: &str = "https://rust-b2c.oss-cn-beijing.aliyuncs.com";
    const PROXY: &str = "https://test3.aition.xin/oss-file";
    const LIST_Q: &str = "?x-oss-process=image/auto-orient,1/resize,m_lfit,w_480,h_480,limit_1/format,webp/quality,Q_80";
    const DETAIL_Q: &str = "?x-oss-process=image/auto-orient,1/resize,m_lfit,w_1080,h_4800,limit_1/format,webp/quality,Q_82";
    const LIST_FB_Q: &str = "?x-oss-process=image/auto-orient,1/resize,m_lfit,w_480,h_480,limit_1";
    const DETAIL_FB_Q: &str =
        "?x-oss-process=image/auto-orient,1/resize,m_lfit,w_1080,h_4800,limit_1";

    fn ts() -> chrono::DateTime<Utc> {
        Utc.timestamp_opt(1_700_000_000, 0).unwrap()
    }

    fn policy(enabled: bool, percent: u8, thumb: bool, webp: bool) -> ImageUrlPolicy {
        ImageUrlPolicy::from_config(ImageUrlConfig {
            normalize_enabled: enabled,
            normalize_percent: percent,
            legacy_proxy_base: PROXY.to_string(),
            direct_base_url: DIRECT.to_string(),
            thumbnail_enabled: thumb,
            thumbnail_webp_enabled: webp,
        })
    }

    #[test]
    fn defaults_are_off_zero_percent_and_byte_preserving() {
        let p = ImageUrlPolicy::from_getter(|_| None);
        assert!(!p.normalize_active());
        assert!(!p.thumbnail_active());
        assert!(p.is_noop());
        assert_eq!(p.config().normalize_percent, 0);
        assert_eq!(p.config().legacy_proxy_base, DEFAULT_LEGACY_PROXY_BASE);
        let raw = format!("{PROXY}/assets/2026/12/123-1.png?a=1&b=2#frag");
        assert_eq!(p.normalize_asset_url(&raw, Some("user:1")), raw);
        assert_eq!(
            p.map_image_url(&raw, Some(ThumbnailTier::List), Some("user:1")),
            raw
        );
    }

    #[test]
    fn from_getter_parses_env_and_fails_safe_on_invalid_values() {
        let mut vars = BTreeMap::from([
            ("ASSET_URL_NORMALIZE_ENABLED", " true "),
            ("ASSET_URL_NORMALIZE_PERCENT", " 35 "),
            (
                "ASSET_LEGACY_PROXY_BASE",
                "https://img-proxy.example.com/oss-file/",
            ),
            (
                "OSS_PUBLIC_BASE_URL",
                "https://bucket.oss-cn-beijing.aliyuncs.com/",
            ),
            ("OSS_THUMBNAIL_ENABLED", "1"),
            ("OSS_THUMBNAIL_WEBP_ENABLED", "off"),
        ]);
        let p = ImageUrlPolicy::from_getter(|k| vars.get(k).map(|v| (*v).to_string()));
        assert!(p.normalize_active());
        assert_eq!(p.config().normalize_percent, 35);
        assert_eq!(
            p.config().legacy_proxy_base,
            "https://img-proxy.example.com/oss-file"
        );
        assert_eq!(
            p.config().direct_base_url,
            "https://bucket.oss-cn-beijing.aliyuncs.com"
        );
        assert!(p.thumbnail_active());
        assert!(!p.config().thumbnail_webp_enabled);

        for bad in ["101", "-1", "1.5", "abc", ""] {
            vars.insert("ASSET_URL_NORMALIZE_PERCENT", bad);
            let p = ImageUrlPolicy::from_getter(|k| vars.get(k).map(|v| (*v).to_string()));
            assert_eq!(p.config().normalize_percent, 0, "bad percent {bad}");
            assert!(!p.normalize_active());
        }
        vars.insert("ASSET_URL_NORMALIZE_PERCENT", "100");
        vars.insert("ASSET_URL_NORMALIZE_ENABLED", "definitely");
        let p = ImageUrlPolicy::from_getter(|k| vars.get(k).map(|v| (*v).to_string()));
        assert!(!p.normalize_active(), "invalid bool must fail closed");

        let fallback = ImageUrlPolicy::from_getter(|k| match k {
            "OSS_BUCKET" => Some("my-bucket".to_string()),
            "OSS_ENDPOINT" => Some("https://oss-cn-beijing.aliyuncs.com".to_string()),
            _ => None,
        });
        assert_eq!(
            fallback.config().direct_base_url,
            "https://my-bucket.oss-cn-beijing.aliyuncs.com"
        );
    }

    #[test]
    fn h1_maps_proxy_and_relative_links_and_keeps_historical_keys() {
        let p = policy(true, 100, false, false);
        let historical = format!("{PROXY}/assets/2026/12/1798376921684-9.png");
        assert_eq!(
            p.normalize_asset_url(&historical, None),
            format!("{DIRECT}/assets/2026/12/1798376921684-9.png")
        );
        let v2_key = "assets/v2/0123456789abcdef0123456789abcdef.webp";
        assert_eq!(
            p.normalize_asset_url(&format!("/oss-file/{v2_key}?a=1&b=%2F#f"), None),
            format!("{DIRECT}/{v2_key}?a=1&b=%2F#f")
        );
        assert_eq!(
            p.normalize_asset_url("http://test3.aition.xin/oss-file/assets/a.png", None),
            format!("{DIRECT}/assets/a.png")
        );
        let custom = ImageUrlPolicy::from_config(ImageUrlConfig {
            legacy_proxy_base: "https://proxy.internal.example.com/oss-file".to_string(),
            ..p.config().clone()
        });
        assert_eq!(
            custom.normalize_asset_url("https://proxy.internal.example.com/oss-file/k/a.jpg", None),
            format!("{DIRECT}/k/a.jpg")
        );
    }

    #[test]
    fn h1_switch_off_or_zero_percent_restores_exact_input() {
        let raw = format!("{PROXY}/assets/a.png");
        let off = policy(false, 100, false, false);
        assert!(!off.normalize_active());
        assert_eq!(off.normalize_asset_url(&raw, Some("u1")), raw);
        let zero = policy(true, 0, false, false);
        assert!(!zero.normalize_active());
        assert_eq!(zero.normalize_asset_url(&raw, Some("u1")), raw);
        let mapped = policy(true, 100, false, false).normalize_asset_url(&raw, Some("u1"));
        assert_ne!(mapped, raw);
        assert_eq!(off.normalize_asset_url(&mapped, Some("u1")), mapped);
    }

    #[test]
    fn h1_rejects_suffix_domains_userinfo_and_bad_keys_and_is_idempotent() {
        let p = policy(true, 100, false, false);
        let bad = [
            "https://test3.aition.xin.evil.com/oss-file/assets/a.png",
            "https://test3.aition.xin@evil.com/oss-file/assets/a.png",
            "https://evil.com/https://test3.aition.xin/oss-file/assets/a.png",
            "https://other.example.com/oss-file/assets/a.png",
            "https://test3.aition.xin/oss-file/",
            "https://test3.aition.xin/oss-file//assets/a.png",
            "https://test3.aition.xin/oss-file/../secret.png",
            "https://test3.aition.xin/oss-file/a/../b.png",
            "/oss-file/",
            "/oss-file//a.png",
            "data:image/png;base64,AAAA",
            "https://cdn.external.com/a.png",
        ];
        for raw in bad {
            assert_eq!(p.normalize_asset_url(raw, None), raw, "must not map {raw}");
            assert_eq!(
                p.map_html_images(&format!("<img src=\"{raw}\">"), None, None),
                format!("<img src=\"{raw}\">")
            );
        }
        let mapped = p.normalize_asset_url(&format!("{PROXY}/assets/a.png"), None);
        assert_eq!(p.normalize_asset_url(&mapped, None), mapped, "重复映射幂等");
        assert_eq!(
            p.normalize_asset_url(&mapped, Some("other-subject")),
            mapped
        );
    }

    #[test]
    fn gray_percent_boundaries_distribution_and_subject_stability() {
        let mut raw_sample = Vec::new();
        for i in 0..2000 {
            raw_sample.push(format!("{PROXY}/assets/item-{i}.png"));
        }
        let off = policy(false, 100, false, false);
        assert_eq!(
            off.normalize_asset_url(&raw_sample[0], Some("s")),
            raw_sample[0]
        );

        let zero = policy(true, 0, false, false);
        assert!(raw_sample
            .iter()
            .all(|u| zero.normalize_asset_url(u, None) == *u));
        let full = policy(true, 100, false, false);
        assert!(full
            .normalize_asset_url(&raw_sample[1], Some("fixed"))
            .starts_with(DIRECT));

        let pct = policy(true, 37, false, false);
        let mut subject_decisions = HashSet::new();
        for s in 0..20_000 {
            let subject = format!("subject-{s}");
            let first = pct
                .normalize_asset_url(&format!("{PROXY}/assets/0.png"), Some(&subject))
                .starts_with(DIRECT);
            subject_decisions.insert(first);
            for k in 1..5 {
                let other =
                    pct.normalize_asset_url(&format!("{PROXY}/assets/{k}.png"), Some(&subject));
                assert_eq!(other.starts_with(DIRECT), first, "同一主体跨图片决策需一致");
            }
        }
        assert_eq!(
            subject_decisions.len(),
            2,
            "37% 比例应同时存在命中与未命中主体"
        );
        let hits = (0..20_000)
            .filter(|s| {
                pct.normalize_asset_url(
                    &format!("{PROXY}/assets/0.png"),
                    Some(&format!("subject-{s}")),
                )
                .starts_with(DIRECT)
            })
            .count() as f64
            / 20_000.0;
        assert!(
            (0.35..=0.39).contains(&hits),
            "37% 灰度实测比例偏差过大: {hits}"
        );

        let no_subject_a = pct.normalize_asset_url(&format!("{PROXY}/assets/a.png?x=1"), None);
        let no_subject_b = pct.normalize_asset_url(&format!("{PROXY}/assets/a.png?x=2"), None);
        assert_eq!(
            no_subject_a.starts_with(DIRECT),
            no_subject_b.starts_with(DIRECT),
            "无主体时同 key 不同 query 决策一致"
        );
    }

    #[test]
    fn html_rewrites_only_img_src_preserving_quotes_entities_and_non_targets() {
        let p = policy(true, 100, false, false);
        let target = format!("{DIRECT}/assets/a.png?x=1&amp;y=2");
        let html = format!(
            concat!(
                "<p>纯文本 {proxy}/assets/a.png 不改</p>",
                "<a href=\"{proxy}/assets/a.png\">链接</a>",
                "<div data-src=\"{proxy}/assets/a.png\"></div>",
                "<img data-src=\"{proxy}/assets/a.png\">",
                "<img alt=\"a > b src='fake'\" SRC = \"{proxy}/assets/a.png?x=1&amp;y=2\">",
                "<IMG SRC='{proxy}/assets/b.jpg' />",
                "<img src=/oss-file/assets/c.png>",
                "<script>var s = \"<img src=\\\"{proxy}/assets/script.png\\\">\";</script>",
                "<!-- <img src=\"{proxy}/assets/comment.png\"> -->"
            ),
            proxy = PROXY
        );
        let out = p.map_html_images(&html, None, None);
        assert!(
            out.contains(&format!(
                "<img alt=\"a > b src='fake'\" SRC = \"{target}\">"
            )),
            "{out}"
        );
        assert!(
            out.contains(&format!("<IMG SRC='{DIRECT}/assets/b.jpg' />")),
            "{out}"
        );
        assert!(
            out.contains(&format!("<img src={DIRECT}/assets/c.png>")),
            "{out}"
        );
        assert!(
            out.contains(&format!("<img data-src=\"{PROXY}/assets/a.png\">")),
            "{out}"
        );
        assert!(
            out.contains(&format!("<a href=\"{PROXY}/assets/a.png\">链接</a>")),
            "{out}"
        );
        assert!(
            out.contains(&format!("纯文本 {PROXY}/assets/a.png 不改")),
            "{out}"
        );
        assert!(
            out.contains(&format!(
                "<!-- <img src=\"{PROXY}/assets/comment.png\"> -->"
            )),
            "注释内容不改: {out}"
        );
        assert!(
            out.contains(&format!(
                "<script>var s = \"<img src=\\\"{PROXY}/assets/script.png\\\">\";</script>"
            )),
            "script 原文保持: {out}"
        );

        let off = policy(false, 100, false, false);
        assert_eq!(
            off.map_html_images(&html, Some(ThumbnailTier::Detail), None),
            html
        );
    }

    #[test]
    fn thumbnail_tiers_fixed_order_webp_fallback_and_off() {
        let webp = policy(false, 0, true, true);
        let url = format!("{DIRECT}/assets/pic.png");
        assert_eq!(
            webp.thumbnail_url(&url, ThumbnailTier::List),
            format!("{url}{LIST_Q}")
        );
        assert_eq!(
            webp.thumbnail_url(&url, ThumbnailTier::Detail),
            format!("{url}{DETAIL_Q}")
        );
        assert_eq!(
            LIST_PROCESS_WEBP,
            LIST_Q.trim_start_matches("?x-oss-process=")
        );
        assert_eq!(
            DETAIL_PROCESS_WEBP,
            DETAIL_Q.trim_start_matches("?x-oss-process=")
        );

        let fb = policy(false, 0, true, false);
        let list_fb = fb.thumbnail_url(&url, ThumbnailTier::List);
        let detail_fb = fb.thumbnail_url(&url, ThumbnailTier::Detail);
        assert_eq!(list_fb, format!("{url}{LIST_FB_Q}"));
        assert_eq!(detail_fb, format!("{url}{DETAIL_FB_Q}"));
        assert_eq!(
            LIST_PROCESS_FALLBACK,
            LIST_FB_Q.trim_start_matches("?x-oss-process=")
        );
        assert_eq!(
            DETAIL_PROCESS_FALLBACK,
            DETAIL_FB_Q.trim_start_matches("?x-oss-process=")
        );
        assert!(!list_fb.contains("format") && !list_fb.contains("quality"));
        assert!(!detail_fb.contains("format") && !detail_fb.contains("quality"));
        for s in [&list_fb, &detail_fb] {
            assert!(s.find("auto-orient").unwrap() < s.find("resize").unwrap());
        }

        let off = policy(true, 100, false, true);
        assert!(!off.thumbnail_active());
        assert_eq!(off.thumbnail_url(&url, ThumbnailTier::List), url);

        assert_eq!(
            webp.thumbnail_url(&format!("{url}?v=1#top"), ThumbnailTier::List),
            format!(
                "{url}?v=1&x-oss-process=image/auto-orient,1/resize,m_lfit,w_480,h_480,limit_1/format,webp/quality,Q_80#top"
            )
        );
        let existing = format!("{url}?x-oss-process=image/resize,w_100");
        assert_eq!(webp.thumbnail_url(&existing, ThumbnailTier::List), existing);

        assert_eq!(
            webp.thumbnail_url(&format!("{PROXY}/assets/a.png"), ThumbnailTier::List),
            format!("{PROXY}/assets/a.png"),
            "代理链接不拼 OSS 处理参数"
        );
        assert_eq!(
            webp.thumbnail_url("https://external.example.com/a.png", ThumbnailTier::List),
            "https://external.example.com/a.png"
        );
        let proxy_target = ImageUrlPolicy::from_config(ImageUrlConfig {
            direct_base_url: PROXY.to_string(),
            ..webp.config().clone()
        });
        assert_eq!(
            proxy_target.thumbnail_url(&format!("{PROXY}/assets/a.png"), ThumbnailTier::List),
            format!("{PROXY}/assets/a.png"),
            "OSS_PUBLIC_BASE_URL 仍为代理时不拼处理参数"
        );
    }

    #[test]
    fn map_image_url_composes_h1_gray_with_thumbnails_only_on_direct_urls() {
        let p = policy(true, 100, true, true);
        let raw = format!("{PROXY}/assets/2026/12/1798376921684-9.png");
        assert_eq!(
            p.map_image_url(&raw, Some(ThumbnailTier::List), None),
            format!("{DIRECT}/assets/2026/12/1798376921684-9.png{LIST_Q}")
        );
        let zero = policy(true, 0, true, true);
        assert_eq!(
            zero.map_image_url(&raw, Some(ThumbnailTier::List), None),
            raw,
            "未命中 H1 的代理链接不强加缩略图"
        );
        assert_eq!(
            p.map_image_url(
                "https://external.example.com/a.png",
                Some(ThumbnailTier::List),
                None
            ),
            "https://external.example.com/a.png"
        );
    }

    fn sample_asset_item(url: String) -> AssetItem {
        AssetItem {
            id: 11,
            name: "a.png".to_string(),
            group_id: None,
            group_name: None,
            object_key: "assets/2026/12/1-1.png".to_string(),
            url,
            thumbnail_url: None,
            mime: "image/png".to_string(),
            ext: "png".to_string(),
            bytes: 1024,
            width: 800,
            height: 600,
            ref_count: 0,
            uploaded_by: 1,
            status: "ready".to_string(),
            size_warning: None,
            created_at: ts(),
            updated_at: ts(),
            deleted_at: None,
            deleted_by: None,
        }
    }

    fn sample_mp_card(url: &str) -> MpProductCard {
        MpProductCard {
            id: 1,
            name: "商品".to_string(),
            category_id: 2,
            main_image_url: Some(url.to_string()),
            price_min_cents: Some(100),
            price_max_cents: Some(100),
            price_display: None,
            sku_count: 1,
            stock_total: Some(5),
            inventory_connected: true,
            sold_out: Some(false),
            published_at: None,
            sales_30d: 0,
            sales_pending: false,
        }
    }

    fn sample_mp_detail(url: &str, html: String) -> MpProductDetail {
        MpProductDetail {
            id: 1,
            name: "商品".to_string(),
            category_id: 2,
            status: "on_sale".to_string(),
            main_image_url: Some(url.to_string()),
            image_urls: vec![
                url.to_string(),
                "https://external.example.com/keep.png".to_string(),
            ],
            detail_html: html,
            price_min_cents: Some(100),
            price_max_cents: Some(100),
            price_display: None,
            sku_count: 1,
            stock_total: Some(5),
            inventory_connected: true,
            sold_out: Some(false),
            all_sold_out: Some(false),
            purchasable: Some(true),
            published_at: None,
            exclude_member_discount: false,
            purchase_limit: 0,
            sales_30d: 0,
            sales_pending: false,
            spec_groups: vec![],
            skus: vec![],
        }
    }

    fn sample_blocks() -> Vec<Value> {
        vec![
            json!({"id":"b1","type":"banner","props":{"images":[{"url":format!("{PROXY}/assets/banner.png"),"link":"pages/a/b"}]}}),
            json!({"id":"b2","type":"goods","props":{"product_ids":[1],"items":[{"product_id":1,"title":"商品","main_image_url":format!("{PROXY}/assets/goods.png")}]}}),
            json!({"id":"b3","type":"category","props":{"items":[{"category_id":2,"name":"分类","icon_url":format!("{PROXY}/assets/icon.png")}]}}),
            json!({"id":"b4","type":"richtext","props":{"text":"说明文字不改","html":format!("<p>正文 {PROXY}/assets/plain.png</p><img src=\"{PROXY}/assets/rich.png\">"),"images":[{"url":format!("{PROXY}/assets/extra.png")}]}}),
        ]
    }

    fn assert_blocks_mapped(blocks: &[Value], banner_q: &str, expect_thumb: bool) {
        assert_eq!(
            blocks[0]["props"]["images"][0]["url"],
            json!(format!("{DIRECT}/assets/banner.png{banner_q}"))
        );
        assert_eq!(blocks[0]["props"]["images"][0]["link"], json!("pages/a/b"));
        assert_eq!(
            blocks[1]["props"]["items"][0]["main_image_url"],
            json!(format!(
                "{DIRECT}/assets/goods.png{}",
                if expect_thumb { LIST_Q } else { "" }
            ))
        );
        assert_eq!(
            blocks[2]["props"]["items"][0]["icon_url"],
            json!(format!(
                "{DIRECT}/assets/icon.png{}",
                if expect_thumb { LIST_Q } else { "" }
            ))
        );
        assert_eq!(blocks[3]["props"]["text"], json!("说明文字不改"));
        assert_eq!(
            blocks[3]["props"]["html"],
            json!(format!(
                "<p>正文 {PROXY}/assets/plain.png</p><img src=\"{DIRECT}/assets/rich.png{}\">",
                if expect_thumb { DETAIL_Q } else { "" }
            ))
        );
        assert_eq!(
            blocks[3]["props"]["images"][0]["url"],
            json!(format!(
                "{DIRECT}/assets/extra.png{}",
                if expect_thumb { DETAIL_Q } else { "" }
            ))
        );
    }

    #[test]
    fn dto_egress_covers_asset_product_logo_decoration_snapshot_and_ad() {
        let p = policy(true, 100, true, true);
        let legacy = format!("{PROXY}/assets/main.png");

        let mut asset_list = AssetListResponse {
            items: vec![sample_asset_item(legacy.clone())],
            total: 1,
            page: 1,
            size: 20,
            has_more: false,
        };
        p.map_asset_list(&mut asset_list, Some("s"));
        assert_eq!(
            asset_list.items[0].url,
            format!("{DIRECT}/assets/main.png"),
            "asset.url 只映射 H1 原图直链，不污染原图 url"
        );
        assert_eq!(
            asset_list.items[0].thumbnail_url.as_deref(),
            Some(format!("{DIRECT}/assets/main.png{LIST_Q}").as_str())
        );

        let mut picker = PickerResponse {
            mode: "image".to_string(),
            limit: 5,
            selected_count: 1,
            limit_reached: false,
            items: vec![PickerItem {
                asset: sample_asset_item(legacy.clone()),
                selected: false,
                selectable: true,
                unselectable_reason: None,
            }],
            selected: vec![PickerSelected {
                asset_id: 11,
                url: legacy.clone(),
                thumbnail_url: None,
                name: "a.png".to_string(),
                ext: "png".to_string(),
                width: 800,
                height: 600,
            }],
            total: 1,
            page: 1,
            size: 20,
            has_more: false,
        };
        p.map_picker(&mut picker, Some("s"));
        assert_eq!(picker.selected[0].url, format!("{DIRECT}/assets/main.png"));
        assert_eq!(
            picker.selected[0].thumbnail_url.as_deref(),
            Some(format!("{DIRECT}/assets/main.png{LIST_Q}").as_str())
        );

        let mut cards = MpProductListResponse {
            items: vec![sample_mp_card(&legacy)],
            page: 1,
            page_size: 10,
            total: 1,
            has_more: false,
            sales_pending: false,
            inventory_connected: true,
        };
        p.map_mp_product_list(&mut cards, Some("s"));
        assert_eq!(
            cards.items[0].main_image_url.as_deref(),
            Some(format!("{DIRECT}/assets/main.png{LIST_Q}").as_str())
        );

        let html = format!("<p>纯文本 {PROXY}/assets/keep.png</p><img src=\"{legacy}\">");
        let mut detail = sample_mp_detail(&legacy, html);
        p.map_mp_product_detail(&mut detail, Some("s"));
        assert_eq!(
            detail.main_image_url.as_deref(),
            Some(format!("{DIRECT}/assets/main.png{DETAIL_Q}").as_str())
        );
        assert_eq!(
            detail.image_urls[0],
            format!("{DIRECT}/assets/main.png{DETAIL_Q}")
        );
        assert_eq!(
            detail.image_urls[1],
            "https://external.example.com/keep.png"
        );
        assert_eq!(
            detail.detail_html,
            format!("<p>纯文本 {PROXY}/assets/keep.png</p><img src=\"{DIRECT}/assets/main.png{DETAIL_Q}\">")
        );

        let mut admin_detail = ProductAdminDetail {
            id: 1,
            spu_code: None,
            name: "商品".to_string(),
            category_id: Some(2),
            category_name: None,
            status: "on_sale".to_string(),
            main_image_url: Some(legacy.clone()),
            main_image_asset_id: Some(11),
            image_urls: vec![legacy.clone()],
            image_asset_ids: vec![11],
            detail_html: format!("<img src=\"{legacy}\">"),
            exclude_member_discount: false,
            purchase_limit: 0,
            price_min_cents: Some(100),
            price_max_cents: Some(100),
            price_display: None,
            sku_count: 1,
            spec_summary: "默认规格".to_string(),
            stock_total: Some(5),
            inventory_connected: true,
            sold_out: Some(false),
            scheduled_action: None,
            scheduled_at: None,
            schedule_failed: false,
            schedule_fail_reason: None,
            published_at: None,
            off_shelf_at: None,
            version: 1,
            deleted_at: None,
            created_at: ts(),
            created_by: 1,
            updated_at: ts(),
            updated_by: 1,
            spu_code_readonly: false,
            specs_readonly: false,
            spec_groups: vec![],
            skus: vec![],
        };
        p.map_product_admin_detail(&mut admin_detail, Some("s"));
        assert_eq!(
            admin_detail.main_image_url.as_deref(),
            Some(format!("{DIRECT}/assets/main.png").as_str())
        );
        assert_eq!(
            admin_detail.image_urls[0],
            format!("{DIRECT}/assets/main.png")
        );
        assert_eq!(
            admin_detail.detail_html,
            format!("<img src=\"{DIRECT}/assets/main.png\">"),
            "后台可编辑表单不拼缩略图参数"
        );

        let mut shop = MpShopResponse {
            name: "店".to_string(),
            logo_asset_id: Some(11),
            logo_url: Some(format!("{PROXY}/assets/logo.png")),
            intro: String::new(),
            service_phone: String::new(),
            business_hours: String::new(),
            updated_at: None,
        };
        p.map_mp_shop(&mut shop, Some("s"));
        assert_eq!(
            shop.logo_url.as_deref(),
            Some(format!("{DIRECT}/assets/logo.png").as_str())
        );

        let mut mp_page = MpPageResponse {
            page_id: 3,
            name: "首页".to_string(),
            version_no: 2,
            published_at: ts(),
            is_home: true,
            blocks: sample_blocks(),
            empty: false,
            degraded: false,
            theme: MpThemeResponse {
                primary_color: "#000".to_string(),
                light_color: "#eee".to_string(),
                dark_color: "#333".to_string(),
                contrast_ratio: 5.0,
                contrast_warning: false,
                warning: None,
                updated_at: None,
            },
        };
        p.map_mp_page(&mut mp_page, Some("s"));
        assert_blocks_mapped(&mp_page.blocks, DETAIL_Q, true);

        let mut internal = InternalPageResponse {
            page_id: 3,
            name: "首页".to_string(),
            is_home: true,
            status: "published".to_string(),
            version_id: 9,
            version_no: 2,
            published_at: ts(),
            snapshot: json!({"blocks": sample_blocks()}),
        };
        p.map_internal_page(&mut internal, Some("s"));
        let mapped_blocks: Vec<Value> = internal.snapshot["blocks"].as_array().unwrap().clone();
        assert_blocks_mapped(&mapped_blocks, DETAIL_Q, true);

        let mut ad = PopupAdResponse {
            ad: Some(AdItem {
                id: 7,
                title: "弹窗".to_string(),
                image_url: format!("{PROXY}/assets/ad.png"),
                asset_id: 11,
                jump_type: "none".to_string(),
                jump_target: String::new(),
                start_at: None,
                end_at: None,
                priority: 1,
                status: "active".to_string(),
                created_at: ts(),
                updated_at: ts(),
                jump_target_product: None,
            }),
        };
        p.map_popup_ad(&mut ad, Some("s"));
        assert_eq!(ad.ad.unwrap().image_url, format!("{DIRECT}/assets/ad.png"));
    }

    #[test]
    fn admin_lists_categories_and_pixel_guard_for_thumbnails() {
        let p = policy(true, 100, true, true);
        let legacy = format!("{PROXY}/assets/main.png");
        let mut admin_list = ProductAdminListResponse {
            items: vec![ProductAdminListItem {
                id: 1,
                spu_code: None,
                name: "t".to_string(),
                category_id: Some(1),
                category_name: None,
                status: "on_sale".to_string(),
                main_image_url: Some(legacy.clone()),
                main_image_asset_id: Some(11),
                exclude_member_discount: false,
                purchase_limit: 0,
                price_min_cents: Some(1),
                price_max_cents: Some(1),
                price_display: None,
                sku_count: 1,
                spec_summary: "默认规格".to_string(),
                stock_total: Some(1),
                inventory_connected: true,
                sold_out: Some(false),
                scheduled_action: None,
                scheduled_at: None,
                schedule_failed: false,
                schedule_fail_reason: None,
                published_at: None,
                off_shelf_at: None,
                version: 1,
                deleted_at: None,
                created_at: ts(),
                created_by: 1,
                updated_at: ts(),
                updated_by: 1,
            }],
            page: 1,
            page_size: 20,
            total: 1,
            has_more: false,
        };
        p.map_product_admin_list(&mut admin_list, Some("s"));
        assert_eq!(
            admin_list.items[0].main_image_url.as_deref(),
            Some(format!("{DIRECT}/assets/main.png{LIST_Q}").as_str())
        );

        let mut cats = MpCategoryTreeResponse {
            items: vec![MpCategoryNode {
                id: 1,
                name: "一级".to_string(),
                image_url: Some(legacy.clone()),
                image_placeholder: false,
                sort_no: 1,
                children: vec![MpCategoryChild {
                    id: 2,
                    name: "二级".to_string(),
                    image_url: Some(legacy.clone()),
                    image_placeholder: false,
                    sort_no: 1,
                }],
            }],
        };
        p.map_categories_mp(&mut cats, Some("s"));
        assert_eq!(
            cats.items[0].image_url.as_deref(),
            Some(format!("{DIRECT}/assets/main.png{LIST_Q}").as_str())
        );
        assert_eq!(
            cats.items[0].children[0].image_url.as_deref(),
            Some(format!("{DIRECT}/assets/main.png{LIST_Q}").as_str())
        );

        let mut oversized = AssetListResponse {
            items: vec![sample_asset_item(legacy.clone())],
            total: 1,
            page: 1,
            size: 20,
            has_more: false,
        };
        oversized.items[0].width = 20_000;
        oversized.items[0].height = 20_000;
        p.map_asset_list(&mut oversized, Some("s"));
        assert_eq!(
            oversized.items[0].thumbnail_url, None,
            "像素超限素材列表不强转缩略图"
        );
        let fb = policy(true, 100, true, false);
        fb.map_asset_list(&mut oversized, Some("s"));
        assert_eq!(
            oversized.items[0].thumbnail_url, None,
            "宽高超限回退档也不处理"
        );
        oversized.items[0].width = 100;
        oversized.items[0].height = 100;
        oversized.items[0].bytes = 21 * 1024 * 1024;
        p.map_asset_list(&mut oversized, Some("s"));
        assert_eq!(
            oversized.items[0].thumbnail_url, None,
            "字节超限不强转缩略图"
        );
    }

    #[test]
    fn version_preview_detail_and_nav_responses_map_h1() {
        let p = policy(true, 100, false, false);
        let legacy = format!("{PROXY}/assets/nav.png");
        let mut nav = MpNavResponse {
            items: vec![json!({"text":"首页","icon_url":legacy,"page_path":"/pages/index/index"})],
            fallback: false,
            hidden_count: 0,
            published_at: None,
        };
        p.map_mp_nav(&mut nav, Some("s"));
        assert_eq!(
            nav.items[0]["icon_url"],
            json!(format!("{DIRECT}/assets/nav.png"))
        );
        assert_eq!(nav.items[0]["page_path"], json!("/pages/index/index"));

        let mut versions = PageVersionListResponse {
            page_id: 3,
            current_version_id: Some(1),
            current_version_no: Some(1),
            versions: vec![PageVersionView {
                id: 1,
                page_id: 3,
                version_no: 1,
                block_count: 1,
                published_by: 1,
                published_by_name: None,
                published_at: ts(),
                snapshot: json!({"blocks": sample_blocks()}),
                is_current: true,
            }],
        };
        p.map_version_list(&mut versions, Some("s"));
        assert!(
            versions.versions[0].snapshot["blocks"][0]["props"]["images"][0]["url"]
                .as_str()
                .unwrap()
                .starts_with(DIRECT)
        );

        let mut preview = PagePreviewResponse {
            page_id: 3,
            name: "首页".to_string(),
            status: "published".to_string(),
            is_home: true,
            unpublished: false,
            badge: "已发布".to_string(),
            published_version_id: Some(1),
            published_version_no: Some(1),
            blocks: sample_blocks(),
            empty: false,
            degraded: false,
            warnings: Vec::new(),
        };
        p.map_page_preview(&mut preview, Some("s"));
        assert!(preview.blocks[0]["props"]["images"][0]["url"]
            .as_str()
            .unwrap()
            .starts_with(DIRECT));
    }

    #[test]
    fn default_policy_keeps_every_output_byte_identical() {
        let off = ImageUrlPolicy::from_getter(|_| None);
        let legacy = format!("{PROXY}/assets/main.png");
        let html = format!("<p>文本 {PROXY}/assets/t.png</p><img src=\"{legacy}\">");

        let mut a = AssetListResponse {
            items: vec![sample_asset_item(legacy.clone())],
            total: 1,
            page: 1,
            size: 20,
            has_more: false,
        };
        let before = serde_json::to_vec(&a).unwrap();
        off.map_asset_list(&mut a, Some("s"));
        assert_eq!(serde_json::to_vec(&a).unwrap(), before);
        assert!(!String::from_utf8(before).unwrap().contains("thumbnail_url"));

        let mut b = MpProductListResponse {
            items: vec![sample_mp_card(&legacy)],
            page: 1,
            page_size: 10,
            total: 1,
            has_more: false,
            sales_pending: false,
            inventory_connected: true,
        };
        let before = serde_json::to_vec(&b).unwrap();
        off.map_mp_product_list(&mut b, Some("s"));
        assert_eq!(serde_json::to_vec(&b).unwrap(), before);

        let mut c = sample_mp_detail(&legacy, html.clone());
        let before = serde_json::to_vec(&c).unwrap();
        off.map_mp_product_detail(&mut c, Some("s"));
        assert_eq!(serde_json::to_vec(&c).unwrap(), before);

        let mut blocks = sample_blocks();
        let before = serde_json::to_vec(&blocks).unwrap();
        off.canonicalize_storage_blocks(&mut blocks);
        assert_eq!(serde_json::to_vec(&blocks).unwrap(), before);
        assert_eq!(off.canonicalize_storage_html(&html), html);
        assert_eq!(off.canonicalize_storage_url(&legacy), legacy);
    }

    #[test]
    fn storage_canonicalization_with_thumbnails_only_keeps_direct_urls_and_strips_process() {
        let thumb_only = policy(false, 0, true, true);
        assert_eq!(
            thumb_only.canonicalize_storage_url(&format!("{DIRECT}/assets/a.png{LIST_Q}")),
            format!("{DIRECT}/assets/a.png"),
            "仅开缩略图时只剥离处理参数，不把用户直链改写为代理"
        );
        assert_eq!(
            thumb_only.canonicalize_storage_html(&format!(
                "<img src=\"{DIRECT}/assets/a.png{DETAIL_Q}\">"
            )),
            format!("<img src=\"{DIRECT}/assets/a.png\">")
        );
    }

    #[test]
    fn storage_canonicalization_strips_process_and_restores_proxy_base() {
        let p = policy(true, 100, true, true);
        let dirty = format!("{DIRECT}/assets/a.png{LIST_Q}&v=1");
        assert_eq!(
            p.canonicalize_storage_url(&dirty),
            format!("{PROXY}/assets/a.png?v=1")
        );
        assert_eq!(
            p.canonicalize_storage_url(&format!("{DIRECT}/assets/v2/abc.webp{DETAIL_Q}")),
            format!("{PROXY}/assets/v2/abc.webp")
        );
        let external = "https://third-party.example.com/a.png?x-oss-process=keep";
        assert_eq!(p.canonicalize_storage_url(external), external);

        let mut blocks = sample_blocks();
        for b in &mut blocks {
            if let Some(images) = b["props"].get_mut("images").and_then(Value::as_array_mut) {
                for img in images {
                    img["url"] = json!(format!("{DIRECT}/assets/banner.png{LIST_Q}"));
                }
            }
        }
        blocks[3]["props"]["html"] = json!(format!(
            "<img src=\"{DIRECT}/assets/rich.png{DETAIL_Q}\"><span>{DIRECT}/assets/keep-direct.png</span>"
        ));
        p.canonicalize_storage_blocks(&mut blocks);
        assert_eq!(
            blocks[0]["props"]["images"][0]["url"],
            json!(format!("{PROXY}/assets/banner.png"))
        );
        assert_eq!(
            blocks[3]["props"]["html"],
            json!(format!(
                "<img src=\"{PROXY}/assets/rich.png\"><span>{DIRECT}/assets/keep-direct.png</span>"
            ))
        );
    }

    #[test]
    fn oss_process_param_is_case_insensitive_and_20mib_boundary_explicit() {
        assert_eq!(OSS_PROCESS_MAX_SOURCE_BYTES, 20_971_520);
        let p = policy(true, 100, true, true);

        for raw in [
            format!("{DIRECT}/assets/a.png?X-OSS-PROCESS=image/resize,w_100"),
            format!("{DIRECT}/assets/a.png?a=1&X-Oss-Process=foo#frag"),
            format!("{DIRECT}/assets/a.png?X-OSS-PROCESS"),
        ] {
            assert_eq!(
                p.thumbnail_url(&raw, ThumbnailTier::List),
                raw,
                "大写/混合大小写 X-OSS-PROCESS 不得重复追加: {raw}"
            );
        }
        let other_param = format!("{DIRECT}/assets/a.png?x-oss-process-extra=1");
        assert!(p
            .thumbnail_url(&other_param, ThumbnailTier::List)
            .contains("&x-oss-process=image/"));

        assert_eq!(
            p.canonicalize_storage_url(&format!(
                "{DIRECT}/assets/a.png?X-OSS-PROCESS=foo&v=1&x-Oss-PrOcEsS=bar#f"
            )),
            format!("{PROXY}/assets/a.png?v=1#f")
        );

        let mut at_limit = AssetListResponse {
            items: vec![AssetItem {
                bytes: OSS_PROCESS_MAX_SOURCE_BYTES,
                ..sample_asset_item(format!("{PROXY}/assets/limit.png"))
            }],
            total: 1,
            page: 1,
            size: 10,
            has_more: false,
        };
        p.map_asset_list(&mut at_limit, Some("user:1"));
        assert!(at_limit.items[0].thumbnail_url.is_some());

        let mut over_limit = AssetListResponse {
            items: vec![AssetItem {
                bytes: OSS_PROCESS_MAX_SOURCE_BYTES + 1,
                ..sample_asset_item(format!("{PROXY}/assets/over.png"))
            }],
            total: 1,
            page: 1,
            size: 10,
            has_more: false,
        };
        p.map_asset_list(&mut over_limit, Some("user:1"));
        assert!(over_limit.items[0].thumbnail_url.is_none());

        let mut decimal_20mb = AssetListResponse {
            items: vec![AssetItem {
                bytes: 20_000_001,
                ..sample_asset_item(format!("{PROXY}/assets/dec.png"))
            }],
            total: 1,
            page: 1,
            size: 10,
            has_more: false,
        };
        p.map_asset_list(&mut decimal_20mb, Some("user:1"));
        assert!(
            decimal_20mb.items[0].thumbnail_url.is_some(),
            "20 MB 统一按 20 MiB 执行，20,000,001 字节未超 20,971,520"
        );
    }

    #[test]
    fn richtext_aliases_and_nav_icon_forms_canonicalize_and_map() {
        let dirty_img = format!("{DIRECT}/assets/r.png?X-OSS-Process={DETAIL_PROCESS_WEBP}");
        let plain = format!("{DIRECT}/assets/plain-text-keep.png");
        let mut blocks = vec![
            json!({
                "type": "richtext",
                "props": {
                    "content": format!("<p>正文 {plain}</p><img src=\"{dirty_img}\">")
                }
            }),
            json!({
                "type": "richtext",
                "props": {
                    "text": format!("<img src=\"{dirty_img}\">")
                }
            }),
            json!({
                "type": "richtext",
                "props": {
                    "html": format!("<img src=\"{dirty_img}\">"),
                    "content": format!("<img src=\"{dirty_img}\">"),
                    "text": format!("<img src=\"{dirty_img}\">")
                }
            }),
        ];
        policy(true, 100, true, true).canonicalize_storage_blocks(&mut blocks);
        let serialized = serde_json::to_string(&blocks).unwrap();
        assert!(
            !serialized.to_ascii_lowercase().contains("x-oss-process"),
            "别名回正不得残留任何大小写的 x-oss-process: {serialized}"
        );
        assert!(blocks[0]["props"]["content"]
            .as_str()
            .unwrap()
            .contains(&format!("<img src=\"{PROXY}/assets/r.png\"")));
        assert!(blocks[0]["props"]["content"]
            .as_str()
            .unwrap()
            .contains(&format!("正文 {plain}")));
        assert_eq!(
            blocks[1]["props"]["text"],
            json!(format!("<img src=\"{PROXY}/assets/r.png\">"))
        );
        for key in ["html", "content", "text"] {
            assert_eq!(
                blocks[2]["props"][key],
                json!(format!("<img src=\"{PROXY}/assets/r.png\">")),
                "{key}"
            );
        }

        let mut page_blocks = vec![json!({
            "type": "richtext",
            "props": { "content": format!("<img src=\"{PROXY}/assets/r.png\">") }
        })];
        policy(true, 100, false, false).transform_blocks(
            &mut page_blocks,
            Some("user:1"),
            false,
            false,
        );
        assert_eq!(
            page_blocks[0]["props"]["content"],
            json!(format!("<img src=\"{DIRECT}/assets/r.png\">"))
        );

        let mut nav = MpNavResponse {
            items: vec![
                json!({ "text": "A", "icon": format!("{PROXY}/assets/nav-a.png") }),
                json!({ "text": "B", "icon": { "url": format!("{PROXY}/assets/nav-b.png") } }),
            ],
            fallback: false,
            hidden_count: 0,
            published_at: None,
        };
        policy(true, 100, false, false).map_mp_nav(&mut nav, Some("user:1"));
        assert_eq!(
            nav.items[0]["icon"],
            json!(format!("{DIRECT}/assets/nav-a.png"))
        );
        assert_eq!(
            nav.items[1]["icon"]["url"],
            json!(format!("{DIRECT}/assets/nav-b.png"))
        );
    }
}
