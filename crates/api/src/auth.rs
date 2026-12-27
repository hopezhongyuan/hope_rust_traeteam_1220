use std::collections::HashSet;

use axum::extract::{FromRequestParts, Request};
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
/// 同时确保缺失的 `x-request-id` 在本请求内保持一致并向响应回写。
pub async fn request_context_middleware(mut request: Request, next: Next) -> Response {
    let meta = request_meta(request.headers());
    if request.headers().get("x-request-id").is_none() {
        if let Ok(value) = HeaderValue::from_str(&meta.request_id) {
            request.headers_mut().insert("x-request-id", value);
        }
    }
    let request_id = meta.request_id.clone();
    let mut response =
        shop_infra::request_context::scope_request_meta(meta, next.run(request)).await;
    if let Ok(value) = HeaderValue::from_str(&request_id) {
        response.headers_mut().insert("x-request-id", value);
    }
    response
}

pub fn request_meta(headers: &HeaderMap) -> RequestMeta {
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
    let ip = headers
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .or_else(|| {
            headers
                .get("x-real-ip")
                .and_then(|value| value.to_str().ok())
        })
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.split(':').next().unwrap_or(value).to_string())
        .filter(|value| value.parse::<std::net::IpAddr>().is_ok())
        .or_else(|| Some("127.0.0.1".to_string()));
    let user_agent = headers
        .get("user-agent")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.chars().take(255).collect::<String>());
    RequestMeta {
        ip,
        user_agent,
        request_id,
    }
}
