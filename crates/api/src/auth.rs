use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use axum::extract::{ConnectInfo, FromRequestParts, Request};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue};
use axum::middleware::Next;
use axum::response::Response;
use shop_domain::asset::permission_set_has_super_admin;
use shop_domain::product::{AppError, ErrorKind};
use shop_domain::settings::RequestMeta;

use crate::error::ApiError;
use crate::state::AppState;

/// 当前后台操作人身份与权限点（由 09 真实会话令牌解析，忽略任何伪造的 x-operator-id / x-permissions）。
#[derive(Debug, Clone)]
pub struct Principal {
    pub operator_id: i64,
    pub operator_name: String,
    pub role_id: i64,
    pub role_name: String,
    pub role_code: String,
    pub permissions: HashSet<String>,
    pub is_super: bool,
    pub session_id: i64,
}

impl Principal {
    pub fn require(&self, permission: &str) -> Result<(), ApiError> {
        if self.is_super_admin() || self.permissions.contains(permission) {
            Ok(())
        } else {
            tracing::warn!(
                operator_id = self.operator_id,
                required_permission = permission,
                "permission denied"
            );
            Err(ApiError(AppError::forbidden()))
        }
    }

    pub fn is_super_admin(&self) -> bool {
        self.is_super || permission_set_has_super_admin(&self.permissions)
    }

    pub fn has_permission(&self, permission: &str) -> bool {
        self.is_super_admin() || self.permissions.contains(permission)
    }
}

impl FromRequestParts<AppState> for Principal {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = bearer_token(&parts.headers).ok_or_else(|| {
            ApiError(AppError::new(
                ErrorKind::Unauthorized,
                "UNAUTHORIZED",
                "未登录或缺少会话令牌",
            ))
        })?;
        let admin = state
            .settings
            .authenticate_session(&token, parts.uri.path())
            .await?;
        Ok(Self {
            operator_id: admin.operator_id,
            operator_name: admin.operator_name,
            role_id: admin.role_id,
            role_name: admin.role_name,
            role_code: admin.role_code,
            permissions: admin.permissions,
            is_super: admin.is_super,
            session_id: admin.session_id,
        })
    }
}

/// 小程序 C 端用户会话（独立于后台 admin_session；后台令牌无法访问，C 端令牌亦无法访问后台）。
#[derive(Debug, Clone)]
pub struct MpUser {
    pub user_id: i64,
    pub user_no: String,
    pub session_id: i64,
}

impl FromRequestParts<AppState> for MpUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = bearer_token(&parts.headers).ok_or_else(|| {
            ApiError(AppError::new(
                ErrorKind::Unauthorized,
                "UNAUTHORIZED",
                "未登录或缺少会话令牌",
            ))
        })?;
        let user = state.users.authenticate_session(&token).await?;
        Ok(Self {
            user_id: user.user_id,
            user_no: user.user_no,
            session_id: user.session_id,
        })
    }
}

/// 服务间内部接口凭证：请求头 `x-service-token` 必须匹配环境变量 `SERVICE_API_TOKEN`。
#[derive(Debug, Clone, Copy)]
pub struct ServiceAuth;

impl FromRequestParts<AppState> for ServiceAuth {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let expected = state.service_token.as_deref().ok_or_else(|| {
            ApiError(AppError::new(
                ErrorKind::ServiceUnavailable,
                "SERVICE_AUTH_NOT_CONFIGURED",
                "服务间凭证未配置",
            ))
        })?;
        let provided = parts
            .headers
            .get("x-service-token")
            .and_then(|value| value.to_str().ok())
            .map(str::trim)
            .unwrap_or_default();
        if provided.is_empty() || !constant_time_eq(provided.as_bytes(), expected.as_bytes()) {
            return Err(ApiError(AppError::new(
                ErrorKind::Unauthorized,
                "UNAUTHORIZED",
                "服务凭证无效",
            )));
        }
        Ok(Self)
    }
}

pub(crate) fn bearer_token(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get("authorization")?.to_str().ok()?.trim();
    let (scheme, token) = raw.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = token.trim();
    if token.is_empty() {
        None
    } else {
        Some(token.to_string())
    }
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// 统一请求上下文中间件：解析一次 `RequestMeta` 并注入当前异步任务（供统一操作日志网关落库），
/// 同时无条件回填 `x-request-id` 请求头并向响应回写，保证缺失/空串/纯空白统一生成新 id、
/// 下游（含 02/09 直写路径）与响应头读到同一个值。
pub async fn request_context_middleware(mut request: Request, next: Next) -> Response {
    let peer = request
        .extensions()
        .get::<ConnectInfo<std::net::SocketAddr>>()
        .map(|connect_info| connect_info.0.ip());
    let meta = request_meta_with_peer(request.headers(), peer);
    if let Ok(value) = HeaderValue::from_str(&meta.request_id) {
        request.headers_mut().insert("x-request-id", value);
    }
    let request_id = meta.request_id.clone();
    let mut response =
        shop_infra::request_context::scope_request_meta(meta, next.run(request)).await;
    if let Ok(value) = HeaderValue::from_str(&request_id) {
        response.headers_mut().insert("x-request-id", value);
    }
    response
}

/// 解析单个客户端 IP 候选值：支持 IPv4、IPv4:port、IPv6、[IPv6]、[IPv6]:port、
/// 含 zone 的 IPv6（`fe80::1%eth0`、`[fe80::1%eth0]:8080`）；输出不带端口与 zone 的规范 IP。
fn parse_ip_candidate(raw: &str) -> Option<IpAddr> {
    let raw = raw.trim();
    if raw.is_empty() || raw.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return None;
    }
    if let Some(rest) = raw.strip_prefix('[') {
        let (inside, after) = rest.split_once(']')?;
        if !after.is_empty() {
            let port = after.strip_prefix(':')?;
            if port.is_empty()
                || !port.chars().all(|ch| ch.is_ascii_digit())
                || port.parse::<u16>().is_err()
            {
                return None;
            }
        }
        return parse_host_with_zone(inside);
    }
    if let Ok(ip) = raw.parse::<IpAddr>() {
        return Some(ip);
    }
    if raw.contains(':') {
        // 不带方括号的 IPv6 含 zone（无端口）
        if let Some((addr, zone)) = raw.split_once('%') {
            if zone.is_empty() || zone.contains(':') || zone.contains('%') {
                return None;
            }
            return addr.parse::<Ipv6Addr>().ok().map(IpAddr::V6);
        }
        // IPv4:port
        let (host, port) = raw.rsplit_once(':')?;
        if host.contains(':') || host.contains('%') {
            return None;
        }
        let ipv4 = host.parse::<Ipv4Addr>().ok()?;
        if port.is_empty()
            || !port.chars().all(|ch| ch.is_ascii_digit())
            || port.parse::<u16>().is_err()
        {
            return None;
        }
        return Some(IpAddr::V4(ipv4));
    }
    None
}

fn parse_host_with_zone(raw: &str) -> Option<IpAddr> {
    let raw = raw.trim();
    if raw.is_empty() || raw.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return None;
    }
    if let Some((addr, zone)) = raw.split_once('%') {
        if zone.is_empty()
            || zone.contains(':')
            || zone.contains('%')
            || zone.contains(']')
            || zone.contains('[')
        {
            return None;
        }
        return addr.parse::<Ipv6Addr>().ok().map(IpAddr::V6);
    }
    raw.parse::<IpAddr>().ok()
}

/// 解析审计来源 IP：优先 `X-Forwarded-For` 首项（多级代理时取网关覆盖后的客户端值），
/// 其次 `X-Real-IP`，非法时回退 socket 地址（无 socket 上下文时回退 127.0.0.1）并返回告警明细。
fn resolve_client_ip(headers: &HeaderMap, peer: Option<IpAddr>) -> (String, Option<String>) {
    let mut invalid: Option<String> = None;
    if let Some(value) = headers.get("x-forwarded-for") {
        match value.to_str() {
            Ok(raw) => {
                let first = raw.split(',').next().unwrap_or("").trim();
                if !first.is_empty() {
                    if let Some(ip) = parse_ip_candidate(first) {
                        return (ip.to_string(), None);
                    }
                    let preview: String = first.chars().take(64).collect();
                    invalid = Some(format!("x-forwarded-for={preview}"));
                }
            }
            Err(_) => invalid = Some("x-forwarded-for=<non-utf8>".to_string()),
        }
    }
    if invalid.is_none() {
        if let Some(value) = headers.get("x-real-ip") {
            match value.to_str() {
                Ok(raw) => {
                    let raw = raw.trim();
                    if !raw.is_empty() {
                        if let Some(ip) = parse_ip_candidate(raw) {
                            return (ip.to_string(), None);
                        }
                        let preview: String = raw.chars().take(64).collect();
                        invalid = Some(format!("x-real-ip={preview}"));
                    }
                }
                Err(_) => invalid = Some("x-real-ip=<non-utf8>".to_string()),
            }
        }
    }
    let fallback = peer
        .map(|ip| ip.to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    (fallback, invalid)
}

/// 使用请求头与 socket 地址解析 `RequestMeta`（供中间件调用，非法 IP 头记录一次警告）。
pub fn request_meta_with_peer(headers: &HeaderMap, peer: Option<IpAddr>) -> RequestMeta {
    let request_id = headers
        .get("x-request-id")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.chars().take(40).collect::<String>())
        .unwrap_or_else(|| {
            shop_infra::settings::generate_token()
                .chars()
                .take(16)
                .collect()
        });
    let (ip, invalid) = resolve_client_ip(headers, peer);
    if let Some(detail) = invalid {
        tracing::warn!(detail = %detail, "invalid client IP header; falling back to socket IP");
    }
    let user_agent = headers
        .get("user-agent")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.chars().take(255).collect::<String>());
    RequestMeta {
        ip: Some(ip),
        user_agent,
        request_id,
    }
}

/// 请求内复用中间件已解析的 `RequestMeta`（保证日志/响应与 socket IP 口径一致），
/// 无请求上下文时按请求头解析（测试/非 HTTP 调用）。
pub fn request_meta(headers: &HeaderMap) -> RequestMeta {
    if let Some(meta) = shop_infra::request_context::current_request_meta() {
        return meta;
    }
    request_meta_with_peer(headers, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn headers_with(name: &'static str, value: &'static str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(name, HeaderValue::from_static(value));
        headers
    }

    #[test]
    fn parses_ipv4_and_ipv4_with_port() {
        assert_eq!(
            parse_ip_candidate("203.0.113.88").unwrap().to_string(),
            "203.0.113.88"
        );
        assert_eq!(
            parse_ip_candidate("203.0.113.88:54321")
                .unwrap()
                .to_string(),
            "203.0.113.88"
        );
    }

    #[test]
    fn parses_ipv6_bracketed_and_with_port() {
        assert_eq!(
            parse_ip_candidate("2001:db8::1").unwrap().to_string(),
            "2001:db8::1"
        );
        assert_eq!(
            parse_ip_candidate("[2001:db8::2]").unwrap().to_string(),
            "2001:db8::2"
        );
        assert_eq!(
            parse_ip_candidate("[2001:db8::3]:8080")
                .unwrap()
                .to_string(),
            "2001:db8::3"
        );
    }

    #[test]
    fn parses_ipv6_with_zone_and_strips_zone() {
        assert_eq!(
            parse_ip_candidate("fe80::1%eth0").unwrap().to_string(),
            "fe80::1"
        );
        assert_eq!(
            parse_ip_candidate("[fe80::2%eth0]:8080")
                .unwrap()
                .to_string(),
            "fe80::2"
        );
        assert_eq!(
            parse_ip_candidate("[fe80::3%en0]").unwrap().to_string(),
            "fe80::3"
        );
    }

    #[test]
    fn rejects_malformed_candidates() {
        for raw in [
            "not-an-ip",
            "999.1.1.1",
            "203.0.113.1:abc",
            "[2001:db8::1",
            "[2001:db8::1]:99999",
            "fe80::1%",
            "fe80::1%eth0:80",
            "127.0.0.1%eth0",
        ] {
            assert!(parse_ip_candidate(raw).is_none(), "must reject {raw}");
        }
    }

    #[test]
    fn multi_proxy_forwarded_for_takes_gateway_overwritten_first_value() {
        let headers = headers_with("x-forwarded-for", "203.0.113.10, 10.0.0.1, 10.0.0.2");
        let (ip, invalid) = resolve_client_ip(&headers, Some("192.168.1.9".parse().unwrap()));
        assert_eq!(ip, "203.0.113.10");
        assert!(invalid.is_none());
    }

    #[test]
    fn forwarded_for_ipv6_forms_resolve() {
        for (raw, expected) in [
            ("2001:db8::10", "2001:db8::10"),
            ("[2001:db8::11]:8080", "2001:db8::11"),
            ("fe80::12%eth0", "fe80::12"),
            ("[fe80::13%eth0]:9000", "fe80::13"),
            ("198.51.100.7:443", "198.51.100.7"),
        ] {
            let headers = headers_with("x-forwarded-for", raw);
            let (ip, invalid) = resolve_client_ip(&headers, Some("::1".parse().unwrap()));
            assert_eq!(ip, expected, "raw={raw}");
            assert!(invalid.is_none(), "raw={raw}");
        }
    }

    #[test]
    fn real_ip_used_when_forwarded_for_absent_or_empty() {
        let headers = headers_with("x-real-ip", "[2001:db8::20]:8080");
        let (ip, invalid) = resolve_client_ip(&headers, Some("127.0.0.1".parse().unwrap()));
        assert_eq!(ip, "2001:db8::20");
        assert!(invalid.is_none());

        let mut headers = headers_with("x-forwarded-for", "   ");
        headers.insert("x-real-ip", HeaderValue::from_static("203.0.113.21"));
        let (ip, invalid) = resolve_client_ip(&headers, Some("127.0.0.1".parse().unwrap()));
        assert_eq!(ip, "203.0.113.21");
        assert!(invalid.is_none());
    }

    #[test]
    fn invalid_header_falls_back_to_socket_ip_and_reports_warning_detail() {
        let headers = headers_with("x-forwarded-for", "not-an-ip");
        let (ip, invalid) = resolve_client_ip(&headers, Some("2001:db8::30".parse().unwrap()));
        assert_eq!(ip, "2001:db8::30");
        let detail = invalid.expect("invalid header must report warning detail");
        assert!(detail.contains("x-forwarded-for"), "{detail}");
        assert!(detail.contains("not-an-ip"), "{detail}");

        let (ip, invalid) = resolve_client_ip(&headers, None);
        assert_eq!(ip, "127.0.0.1");
        assert!(invalid.is_some());
    }

    #[test]
    fn socket_ip_used_without_forwarding_headers() {
        let headers = HeaderMap::new();
        let (ip, invalid) = resolve_client_ip(&headers, Some("::1".parse().unwrap()));
        assert_eq!(ip, "::1");
        assert!(invalid.is_none());
        let meta = request_meta_with_peer(&headers, Some("203.0.113.40".parse().unwrap()));
        assert_eq!(meta.ip.as_deref(), Some("203.0.113.40"));
    }
}
