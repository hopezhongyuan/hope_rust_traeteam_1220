use std::collections::HashSet;

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use shop_domain::asset::permission_set_has_super_admin;
use shop_domain::product::AppError;

use crate::error::ApiError;
use crate::state::AppState;

/// 当前操作人身份与权限点。
///
/// 09 设置模块尚未实现，本层暂以受信任网关头 `x-operator-id` / `x-permissions` 作为本地鉴权适配，
/// 生产环境必须由 09 的会话/令牌鉴权替换，不能直接暴露给公网。
#[derive(Debug, Clone)]
pub struct Principal {
    pub operator_id: i64,
    pub permissions: HashSet<String>,
}

impl Principal {
    pub fn require(&self, permission: &str) -> Result<(), ApiError> {
        if self.permissions.contains(permission) {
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
        permission_set_has_super_admin(&self.permissions)
    }
}

impl FromRequestParts<AppState> for Principal {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        _state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let operator_id = parts
            .headers
            .get("x-operator-id")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse::<i64>().ok())
            .ok_or_else(|| ApiError(AppError::unauthorized()))?;
        let permissions = parts
            .headers
            .get("x-permissions")
            .and_then(|value| value.to_str().ok())
            .map(|value| {
                value
                    .split(',')
                    .map(str::trim)
                    .filter(|item| !item.is_empty())
                    .map(ToString::to_string)
                    .collect::<HashSet<_>>()
            })
            .unwrap_or_default();
        Ok(Self {
            operator_id,
            permissions,
        })
    }
}
