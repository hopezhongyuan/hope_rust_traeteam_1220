use async_trait::async_trait;
use sqlx::PgPool;

use shop_domain::product::{GatewayError, OperationLogEntry, OperationLogGateway};
use shop_domain::settings::sanitize_log_value;

/// 将 01 / 03 / 04 / 05 / 06 / 07 / 08 / 10 既有业务写操作的审计记录持久化到 09 `operation_log`，
/// 并从当前请求上下文补齐 `ip/user_agent/request_id`（无请求上下文时为 NULL）。
pub struct SqlOperationLogGateway {
    pool: PgPool,
}

impl SqlOperationLogGateway {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl OperationLogGateway for SqlOperationLogGateway {
    async fn record(&self, entry: OperationLogEntry) -> Result<(), GatewayError> {
        let actor_id = (entry.operator_id != 0).then_some(entry.operator_id);
        let actor: Option<(String, String)> = if let Some(actor_id) = actor_id {
            sqlx::query_as(
                "SELECT u.name, r.name FROM admin_user u JOIN role r ON r.id = u.role_id \
                 WHERE u.id = $1",
            )
            .bind(actor_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|err| GatewayError::Remote {
                code: "LOG_LOOKUP_FAILED".to_string(),
                message: err.to_string(),
            })?
        } else {
            None
        };
        let (actor_name, actor_role) = actor.unwrap_or_else(|| (String::new(), String::new()));
        let before = entry.before.as_ref().map(sanitize_log_value);
        let after = entry.after.as_ref().map(sanitize_log_value);
        let object_id = Some(entry.target_id.to_string());
        let object_label = entry
            .target_no
            .as_ref()
            .map(|value| value.chars().take(80).collect::<String>());
        let action: String = entry.action.chars().take(40).collect();
        let meta = crate::request_context::current_request_meta();
        let request_id = meta
            .as_ref()
            .map(|meta| meta.request_id.chars().take(40).collect::<String>());
        let ip = meta
            .as_ref()
            .and_then(|meta| meta.ip.clone())
            .filter(|value| value.parse::<std::net::IpAddr>().is_ok());
        let user_agent = meta
            .as_ref()
            .and_then(|meta| meta.user_agent.as_ref())
            .map(|value| value.chars().take(255).collect::<String>());
        sqlx::query(
            "INSERT INTO operation_log \
             (actor_id, actor_name, actor_role, module, action, object_type, object_id, object_label, \
              before_json, after_json, result, request_id, ip, user_agent, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, 1, $11, $12::inet, $13, now())",
        )
        .bind(actor_id)
        .bind(actor_name.chars().take(32).collect::<String>())
        .bind(actor_role.chars().take(20).collect::<String>())
        .bind(entry.module)
        .bind(action)
        .bind(entry.target_type)
        .bind(object_id)
        .bind(object_label)
        .bind(before)
        .bind(after)
        .bind(request_id)
        .bind(ip)
        .bind(user_agent)
        .execute(&self.pool)
        .await
        .map_err(|err| GatewayError::Remote {
            code: "LOG_WRITE_FAILED".to_string(),
            message: err.to_string(),
        })?;
        Ok(())
    }
}
