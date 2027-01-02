use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use serde_json::{json, Value};
use sqlx::{FromRow, PgExecutor, PgPool, Postgres, QueryBuilder};

use shop_domain::product::{AppError, ErrorKind};
use shop_domain::settings::*;

use super::crypto::{
    encrypt_phone, generate_password, generate_token, hash_password, hash_phone, hash_token,
    phone_key_from_env, sha256_hex, verify_password,
};
use super::login_guard;

// ---------------- internal row models ----------------

const LOGIN_SELECT_BY_PHONE_FOR_UPDATE: &str =
    "SELECT u.id, u.name, u.phone_masked, u.password_hash, u.role_id, \
        u.is_super, u.status, u.must_change_password, u.failed_count, u.locked_until, \
        r.name AS role_name \
     FROM admin_user u JOIN role r ON r.id = u.role_id \
     WHERE u.phone_hash = $1 FOR UPDATE OF u";

const LOGIN_SELECT_BY_ID_FOR_UPDATE: &str =
    "SELECT u.id, u.name, u.phone_masked, u.password_hash, u.role_id, \
        u.is_super, u.status, u.must_change_password, u.failed_count, u.locked_until, \
        r.name AS role_name \
     FROM admin_user u JOIN role r ON r.id = u.role_id \
     WHERE u.id = $1 FOR UPDATE OF u";

#[derive(Debug, FromRow)]
struct LoginRow {
    id: i64,
    name: String,
    phone_masked: String,
    password_hash: String,
    role_id: i64,
    is_super: i16,
    status: i16,
    must_change_password: i16,
    failed_count: i16,
    locked_until: Option<DateTime<Utc>>,
    role_name: String,
}

#[derive(Debug, FromRow)]
struct SessionRow {
    session_id: i64,
    expires_at: DateTime<Utc>,
    revoked_at: Option<DateTime<Utc>>,
    user_id: i64,
    user_name: String,
    role_id: i64,
    role_name: String,
    role_code: String,
    is_super: i16,
    status: i16,
    must_change_password: i16,
}

#[derive(Debug, FromRow)]
struct AccountRow {
    id: i64,
    name: String,
    phone_masked: String,
    role_id: i64,
    role_code: String,
    role_name: String,
    is_super: i16,
    status: i16,
    must_change_password: i16,
    failed_count: i16,
    locked_until: Option<DateTime<Utc>>,
    last_login_at: Option<DateTime<Utc>>,
    last_login_ip: Option<String>,
    remark: Option<String>,
    disabled_at: Option<DateTime<Utc>>,
    disabled_reason: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<AccountRow> for AdminAccountItem {
    fn from(row: AccountRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            phone_masked: row.phone_masked,
            role_id: row.role_id,
            role_code: row.role_code,
            role_name: row.role_name,
            is_super: row.is_super == 1,
            status: row.status,
            must_change_password: row.must_change_password == 1,
            failed_count: row.failed_count,
            locked_until: row.locked_until,
            last_login_at: row.last_login_at,
            last_login_ip: row.last_login_ip,
            remark: row.remark,
            disabled_at: row.disabled_at,
            disabled_reason: row.disabled_reason,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const ACCOUNT_SELECT: &str =
    "SELECT u.id, u.name, u.phone_masked, u.role_id, r.code AS role_code, \
    r.name AS role_name, u.is_super, u.status, u.must_change_password, u.failed_count, \
    u.locked_until, u.last_login_at, host(u.last_login_ip) AS last_login_ip, u.remark, \
    u.disabled_at, u.disabled_reason, u.created_at, u.updated_at \
    FROM admin_user u JOIN role r ON r.id = u.role_id";

#[derive(Debug, FromRow)]
struct RoleRow {
    id: i64,
    code: String,
    name: String,
    description: String,
    is_preset: i16,
    is_system: i16,
    member_count: i64,
    permission_count: i64,
    updated_at: DateTime<Utc>,
}

impl From<RoleRow> for RoleItem {
    fn from(row: RoleRow) -> Self {
        Self {
            id: row.id,
            code: row.code,
            name: row.name,
            description: row.description,
            is_preset: row.is_preset == 1,
            is_system: row.is_system == 1,
            member_count: row.member_count,
            permission_count: row.permission_count,
            updated_at: row.updated_at,
        }
    }
}

const ROLE_SELECT: &str = "SELECT r.id, r.code, r.name, r.description, r.is_preset, r.is_system, \
    (SELECT COUNT(*) FROM admin_user u WHERE u.role_id = r.id) AS member_count, \
    (SELECT COUNT(*) FROM role_permission rp JOIN permission p ON p.id = rp.permission_id \
      WHERE rp.role_id = r.id AND (p.type <> 'menu' OR p.code = 'platform:read')) AS permission_count, \
    r.updated_at FROM role r";

#[derive(Debug, FromRow)]
struct RoleLockRow {
    id: i64,
    code: String,
    name: String,
    description: String,
    is_preset: i16,
    is_system: i16,
}

#[derive(Debug, FromRow)]
struct PermissionRow {
    id: i64,
    code: String,
    name: String,
    permission_type: String,
    parent_id: Option<i64>,
    module: String,
}

#[derive(Debug, FromRow)]
struct TargetUserRow {
    id: i64,
    name: String,
    phone_masked: String,
    role_id: i64,
    role_name: String,
    role_code: String,
    is_super: i16,
    status: i16,
    failed_count: i16,
    locked_until: Option<DateTime<Utc>>,
    must_change_password: i16,
    password_hash: String,
    password_history: Value,
    remark: Option<String>,
}

#[derive(Debug, FromRow)]
struct LogRow {
    id: i64,
    actor_id: Option<i64>,
    actor_name: String,
    actor_role: String,
    module: String,
    action: String,
    object_type: String,
    object_id: Option<String>,
    object_label: Option<String>,
    before_json: Option<Value>,
    after_json: Option<Value>,
    result: i16,
    error_code: Option<String>,
    request_id: Option<String>,
    ip: Option<String>,
    user_agent: Option<String>,
    created_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LogListRow {
    id: i64,
    actor_id: Option<i64>,
    actor_name: String,
    actor_role: String,
    module: String,
    action: String,
    object_type: String,
    object_id: Option<String>,
    object_label: Option<String>,
    result: i16,
    error_code: Option<String>,
    ip: Option<String>,
    created_at: DateTime<Utc>,
}

struct NewLog {
    actor_id: Option<i64>,
    actor_name: String,
    actor_role: String,
    module: &'static str,
    action: &'static str,
    object_type: &'static str,
    object_id: Option<String>,
    object_label: Option<String>,
    before: Option<Value>,
    after: Option<Value>,
    result: i16,
    error_code: Option<&'static str>,
    request_id: Option<String>,
    ip: Option<String>,
    user_agent: Option<String>,
}

impl NewLog {
    fn new(
        actor_id: Option<i64>,
        actor_name: impl Into<String>,
        actor_role: impl Into<String>,
        module: &'static str,
        action: &'static str,
        object_type: &'static str,
    ) -> Self {
        Self {
            actor_id,
            actor_name: actor_name.into(),
            actor_role: actor_role.into(),
            module,
            action,
            object_type,
            object_id: None,
            object_label: None,
            before: None,
            after: None,
            result: 1,
            error_code: None,
            request_id: None,
            ip: None,
            user_agent: None,
        }
    }

    fn from_principal(
        principal: &AuthenticatedAdmin,
        module: &'static str,
        action: &'static str,
        object_type: &'static str,
    ) -> Self {
        Self::new(
            Some(principal.operator_id),
            principal.operator_name.clone(),
            principal.role_name.clone(),
            module,
            action,
            object_type,
        )
    }

    fn with_object(mut self, id: impl ToString, label: Option<String>) -> Self {
        self.object_id = Some(truncate_chars(&id.to_string(), 64));
        self.object_label = label.map(|value| truncate_chars(&value, 80));
        self
    }

    fn with_before(mut self, value: Option<Value>) -> Self {
        self.before = value;
        self
    }

    fn with_after(mut self, value: Option<Value>) -> Self {
        self.after = value;
        self
    }

    fn with_result(mut self, result: i16, error_code: Option<&'static str>) -> Self {
        self.result = result;
        self.error_code = error_code;
        self
    }

    fn with_meta(mut self, meta: &RequestMeta) -> Self {
        self.request_id = Some(truncate_chars(&meta.request_id, 40));
        self.ip = meta
            .ip
            .clone()
            .filter(|value| value.parse::<std::net::IpAddr>().is_ok());
        self.user_agent = meta
            .user_agent
            .as_ref()
            .map(|value| truncate_chars(value, 255));
        self
    }
}

fn truncate_chars(value: &str, max: usize) -> String {
    value.chars().take(max).collect()
}

fn db_error(err: sqlx::Error) -> AppError {
    if let sqlx::Error::Database(db) = &err {
        let constraint = db.constraint().unwrap_or_default();
        if constraint.contains("uk_admin_phone_hash") {
            return AppError::conflict("PHONE_EXISTS", "该手机号已存在").with_field("phone");
        }
        if constraint.contains("uk_role_code") {
            return AppError::conflict("ROLE_CODE_EXISTS", "角色编码已存在").with_field("code");
        }
        if constraint.contains("uk_role_name") {
            return AppError::conflict("ROLE_NAME_EXISTS", "角色名称已存在").with_field("name");
        }
        if constraint.contains("uk_admin_super") {
            return AppError::conflict("SUPER_ADMIN_PROTECTED", "系统仅保留唯一超级管理员");
        }
        if constraint.contains("admin_user_role_id_fkey") {
            return AppError::conflict("ROLE_IN_USE", "角色不存在或已被删除").with_field("role_id");
        }
    }
    tracing::error!(error = %err, "settings database error");
    AppError::internal("数据库操作失败")
}

/// 超管身份认定：`is_super = 1` 或角色为系统内置 `super_admin`。
/// 最后（当前系统仅保留唯一）超管不可删除、降级或停用。
fn is_super_admin_identity(is_super: i16, role_code: &str) -> bool {
    is_super == 1 || role_code == "super_admin"
}

fn authorize_message() -> AppError {
    AppError::new(
        ErrorKind::Unauthorized,
        "UNAUTHORIZED",
        "未登录或会话无效，请重新登录",
    )
}

fn session_expired(reason: &str, expires_at: Option<DateTime<Utc>>) -> AppError {
    let message = if reason == "absolute_expired" {
        "登录状态已到期，请重新登录"
    } else {
        "登录状态已失效，请重新登录"
    };
    AppError::new(ErrorKind::Unauthorized, "SESSION_EXPIRED", message).with_details(json!({
        "reason": reason,
        "expires_at": expires_at.map(shop_domain::time::format_iso8601_beijing),
    }))
}

async fn write_log<'e, E: PgExecutor<'e>>(executor: E, log: &NewLog) -> Result<(), sqlx::Error> {
    let before = log.before.as_ref().map(sanitize_log_value);
    let after = log.after.as_ref().map(sanitize_log_value);
    sqlx::query(
        "INSERT INTO operation_log \
         (actor_id, actor_name, actor_role, module, action, object_type, object_id, object_label, \
          before_json, after_json, result, error_code, request_id, ip, user_agent, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14::inet, $15, $16)",
    )
    .bind(log.actor_id)
    .bind(truncate_chars(&log.actor_name, 32))
    .bind(truncate_chars(&log.actor_role, 20))
    .bind(log.module)
    .bind(log.action)
    .bind(log.object_type)
    .bind(log.object_id.clone())
    .bind(log.object_label.clone())
    .bind(before)
    .bind(after)
    .bind(log.result)
    .bind(log.error_code)
    .bind(log.request_id.clone())
    .bind(log.ip.clone())
    .bind(log.user_agent.clone())
    .bind(Utc::now())
    .execute(executor)
    .await?;
    Ok(())
}

pub struct SettingsService {
    pool: PgPool,
    phone_key: [u8; 32],
}

impl SettingsService {
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            phone_key: phone_key_from_env(),
        }
    }

    pub fn new_with_phone_key(pool: PgPool, phone_key: [u8; 32]) -> Self {
        Self { pool, phone_key }
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    async fn log_best_effort(&self, log: NewLog) {
        if let Err(err) = write_log(&self.pool, &log).await {
            tracing::error!(error = %err, action = log.action, "write operation_log failed");
        }
    }

    pub async fn record_denied(
        &self,
        principal: &AuthenticatedAdmin,
        action: &'static str,
        object_type: &'static str,
        object_id: Option<String>,
        meta: &RequestMeta,
    ) {
        let mut log = NewLog::from_principal(principal, "settings", action, object_type)
            .with_result(0, Some("FORBIDDEN"))
            .with_meta(meta);
        if let Some(id) = object_id {
            log = log.with_object(id, None);
        }
        self.log_best_effort(log).await;
    }

    // ---------------- 会话与鉴权 ----------------

    async fn load_role_permissions(
        &self,
        role_id: i64,
        is_super: bool,
    ) -> Result<Vec<String>, AppError> {
        if is_super {
            let mut codes: Vec<String> = PERMISSION_CATALOG
                .iter()
                .filter(|item| item.kind != PermissionKind::Menu || item.code == "platform:read")
                .map(|item| item.code.to_string())
                .collect();
            codes.sort();
            return Ok(codes);
        }
        let mut codes: Vec<String> = sqlx::query_scalar(
            "SELECT p.code FROM role_permission rp JOIN permission p ON p.id = rp.permission_id \
             WHERE rp.role_id = $1 AND (p.type <> 'menu' OR p.code = 'platform:read') ORDER BY p.code",
        )
        .bind(role_id)
        .fetch_all(&self.pool)
        .await
        .map_err(db_error)?;
        codes.sort();
        Ok(codes)
    }

    pub async fn authenticate_session(
        &self,
        token: &str,
        path: &str,
    ) -> Result<AuthenticatedAdmin, AppError> {
        if token.trim().is_empty() {
            return Err(authorize_message());
        }
        let token_hash = hash_token(token.trim());
        let row: Option<SessionRow> = sqlx::query_as(
            "SELECT s.id AS session_id, s.expires_at, s.revoked_at, \
                u.id AS user_id, u.name AS user_name, u.role_id, r.name AS role_name, \
                r.code AS role_code, u.is_super, u.status, u.must_change_password \
             FROM admin_session s \
             JOIN admin_user u ON u.id = s.admin_user_id \
             JOIN role r ON r.id = u.role_id \
             WHERE s.token_hash = $1",
        )
        .bind(&token_hash)
        .fetch_optional(&self.pool)
        .await
        .map_err(db_error)?;
        let Some(row) = row else {
            return Err(authorize_message());
        };
        let now = Utc::now();
        if row.revoked_at.is_some() {
            return Err(session_expired("revoked", Some(row.expires_at)));
        }
        if admin_session_expired(row.revoked_at, row.expires_at, now) {
            return Err(session_expired("absolute_expired", Some(row.expires_at)));
        }
        if row.status != 1 {
            return Err(session_expired("account_disabled", Some(row.expires_at)));
        }
        if row.must_change_password == 1 && !is_password_change_allowed_path(path) {
            return Err(AppError::new(
                ErrorKind::Forbidden,
                "PASSWORD_CHANGE_REQUIRED",
                "首次登录需先修改密码",
            ));
        }
        let is_super = row.is_super == 1;
        let permissions = self.load_role_permissions(row.role_id, is_super).await?;
        Ok(AuthenticatedAdmin {
            operator_id: row.user_id,
            operator_name: row.user_name,
            role_id: row.role_id,
            role_name: row.role_name,
            role_code: row.role_code,
            permissions: permissions.into_iter().collect(),
            is_super,
            session_id: row.session_id,
        })
    }

    async fn build_profile(&self, user_id: i64) -> Result<AdminProfile, AppError> {
        let row: AccountRow = sqlx::query_as(&format!("{ACCOUNT_SELECT} WHERE u.id = $1"))
            .bind(user_id)
            .fetch_one(&self.pool)
            .await
            .map_err(db_error)?;
        let item: AdminAccountItem = row.into();
        Ok(AdminProfile {
            id: item.id,
            name: item.name,
            phone_masked: item.phone_masked,
            role_id: item.role_id,
            role_code: item.role_code,
            role_name: item.role_name,
            is_super: item.is_super,
            status: item.status,
            must_change_password: item.must_change_password,
            last_login_at: item.last_login_at,
            last_login_ip: item.last_login_ip,
        })
    }

    /// 事务外执行 Argon2id 校验：名额由调用方在**任何查库之前**取得并移入阻塞任务，
    /// 校验放到 `spawn_blocking` 避免阻塞异步工作线程；名额随阻塞任务结束归还
    /// （成功、失败、panic、请求取消均不泄漏）。
    async fn verify_password_guarded(
        &self,
        password: String,
        password_hash: String,
        permit: tokio::sync::OwnedSemaphorePermit,
    ) -> Result<bool, AppError> {
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            verify_password(&password, &password_hash)
        })
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "login password verification task failed");
            AppError::internal("密码校验失败")
        })
    }

    pub async fn login(
        &self,
        req: LoginRequest,
        meta: &RequestMeta,
    ) -> Result<LoginResponse, AppError> {
        // 闸门准入前移到任何查库之前：饱和期「不存在 / 停用 / 锁定未到期 / 正常」四个分支
        // 一律返回 429 LOGIN_BUSY，不产生任何 SQL、不写审计、不计失败次数；
        // 排队窗口内拿到名额才继续，语义与非饱和期完全一致。
        let permit = login_guard::global_gate().acquire().await?;

        let phone = normalize_phone(&req.phone);
        let phone_hash = hash_phone(&phone);

        // 事务一：读用户并判定状态与锁定；锁定已到期时在同一事务内自动解锁并写 auth.unlock，
        // 随后提交释放连接与 admin_user 行锁。锁定未到期分支直接返回原错误码，不跑 Argon2。
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let user: Option<LoginRow> = sqlx::query_as(LOGIN_SELECT_BY_PHONE_FOR_UPDATE)
            .bind(&phone_hash)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?;
        let Some(user) = user else {
            tx.rollback().await.ok();
            let log = NewLog::new(None, "", "", "auth", "auth.login_fail", "admin_user")
                .with_object("unknown", None)
                .with_result(0, Some("BAD_CREDENTIALS"))
                .with_meta(meta);
            self.log_best_effort(log).await;
            return Err(AppError::new(
                ErrorKind::Unauthorized,
                "BAD_CREDENTIALS",
                "手机号或密码错误",
            ));
        };
        if user.status != 1 {
            tx.rollback().await.ok();
            let log = NewLog::new(
                Some(user.id),
                user.name.clone(),
                user.role_name.clone(),
                "auth",
                "auth.login_fail",
                "admin_user",
            )
            .with_object(user.id, Some(user.phone_masked.clone()))
            .with_result(0, Some("ACCOUNT_DISABLED"))
            .with_meta(meta);
            self.log_best_effort(log).await;
            return Err(AppError::new(
                ErrorKind::Forbidden,
                "ACCOUNT_DISABLED",
                "账号已停用，请联系超级管理员",
            ));
        }
        let now = Utc::now();
        if let Some(locked_until) = user.locked_until {
            if locked_until > now {
                tx.rollback().await.ok();
                let remaining = (locked_until - now).num_seconds().max(1);
                let log = NewLog::new(
                    Some(user.id),
                    user.name.clone(),
                    user.role_name.clone(),
                    "auth",
                    "auth.login_fail",
                    "admin_user",
                )
                .with_object(user.id, Some(user.phone_masked.clone()))
                .with_result(0, Some("ACCOUNT_LOCKED"))
                .with_meta(meta);
                self.log_best_effort(log).await;
                return Err(locked_error(locked_until, remaining));
            }
            // 锁定到期自动解锁并清零失败计数（S-BR-AUTH-03）。
            sqlx::query(
                "UPDATE admin_user SET failed_count = 0, locked_until = NULL, updated_at = $2 \
                 WHERE id = $1",
            )
            .bind(user.id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
            let unlock_log = NewLog::new(
                Some(user.id),
                user.name.clone(),
                user.role_name.clone(),
                "auth",
                "auth.unlock",
                "admin_user",
            )
            .with_object(user.id, Some(user.phone_masked.clone()))
            .with_before(Some(json!({
                "failed_count": user.failed_count,
                "locked_until": locked_until,
            })))
            .with_after(Some(json!({
                "failed_count": 0,
                "locked_until": null,
                "reason": "锁定到期自动解锁",
            })))
            .with_meta(meta);
            write_log(&mut *tx, &unlock_log).await.map_err(db_error)?;
        }
        tx.commit().await.map_err(db_error)?;

        // 事务外校验：此时不持有连接，也不持有 admin_user 行锁；名额移入阻塞任务，校验结束即归还。
        let verified_hash = user.password_hash.clone();
        let verified = self
            .verify_password_guarded(req.password, verified_hash.clone(), permit)
            .await?;

        // 事务二：重新 FOR UPDATE 读同一行，重新校验状态、password_hash 是否与刚才校验的一致、
        // 失败次数与锁定是否被并发改变，再按结果更新失败次数 / 锁定 / 清零 / 写日志。
        let now = Utc::now();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let current: Option<LoginRow> = sqlx::query_as(LOGIN_SELECT_BY_ID_FOR_UPDATE)
            .bind(user.id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?;
        let Some(current) = current else {
            tx.rollback().await.ok();
            let log = NewLog::new(
                Some(user.id),
                user.name.clone(),
                user.role_name.clone(),
                "auth",
                "auth.login_fail",
                "admin_user",
            )
            .with_object(user.id, Some(user.phone_masked.clone()))
            .with_result(0, Some("BAD_CREDENTIALS"))
            .with_meta(meta);
            self.log_best_effort(log).await;
            return Err(AppError::new(
                ErrorKind::Unauthorized,
                "BAD_CREDENTIALS",
                "手机号或密码错误",
            ));
        };
        if current.status != 1 {
            tx.rollback().await.ok();
            let log = NewLog::new(
                Some(current.id),
                current.name.clone(),
                current.role_name.clone(),
                "auth",
                "auth.login_fail",
                "admin_user",
            )
            .with_object(current.id, Some(current.phone_masked.clone()))
            .with_result(0, Some("ACCOUNT_DISABLED"))
            .with_meta(meta);
            self.log_best_effort(log).await;
            return Err(AppError::new(
                ErrorKind::Forbidden,
                "ACCOUNT_DISABLED",
                "账号已停用，请联系超级管理员",
            ));
        }
        let mut base_failed = current.failed_count;
        if let Some(locked_until) = current.locked_until {
            if locked_until > now {
                tx.rollback().await.ok();
                let remaining = (locked_until - now).num_seconds().max(1);
                let log = NewLog::new(
                    Some(current.id),
                    current.name.clone(),
                    current.role_name.clone(),
                    "auth",
                    "auth.login_fail",
                    "admin_user",
                )
                .with_object(current.id, Some(current.phone_masked.clone()))
                .with_result(0, Some("ACCOUNT_LOCKED"))
                .with_meta(meta);
                self.log_best_effort(log).await;
                return Err(locked_error(locked_until, remaining));
            }
            // 校验期间被并发锁定且此刻已到期：按同一口径自动解锁。
            base_failed = 0;
            sqlx::query(
                "UPDATE admin_user SET failed_count = 0, locked_until = NULL, updated_at = $2 \
                 WHERE id = $1",
            )
            .bind(current.id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
            let unlock_log = NewLog::new(
                Some(current.id),
                current.name.clone(),
                current.role_name.clone(),
                "auth",
                "auth.unlock",
                "admin_user",
            )
            .with_object(current.id, Some(current.phone_masked.clone()))
            .with_before(Some(json!({
                "failed_count": current.failed_count,
                "locked_until": locked_until,
            })))
            .with_after(Some(json!({
                "failed_count": 0,
                "locked_until": null,
                "reason": "锁定到期自动解锁",
            })))
            .with_meta(meta);
            write_log(&mut *tx, &unlock_log).await.map_err(db_error)?;
        }
        // 校验期间密码被改过：按登录失败处理，不得放行。
        let password_ok = verified && current.password_hash == verified_hash;
        if !password_ok {
            let next_count = base_failed.saturating_add(1);
            if next_count >= MAX_LOGIN_FAILURES {
                let locked_until = now + Duration::minutes(LOCK_MINUTES);
                sqlx::query(
                    "UPDATE admin_user SET failed_count = $2, locked_until = $3, updated_at = $4 \
                     WHERE id = $1",
                )
                .bind(current.id)
                .bind(MAX_LOGIN_FAILURES)
                .bind(locked_until)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
                tx.commit().await.map_err(db_error)?;
                let fail_log = NewLog::new(
                    Some(current.id),
                    current.name.clone(),
                    current.role_name.clone(),
                    "auth",
                    "auth.login_fail",
                    "admin_user",
                )
                .with_object(current.id, Some(current.phone_masked.clone()))
                .with_result(0, Some("ACCOUNT_LOCKED"))
                .with_meta(meta);
                self.log_best_effort(fail_log).await;
                let lock_log = NewLog::new(
                    Some(current.id),
                    current.name.clone(),
                    current.role_name.clone(),
                    "auth",
                    "auth.lock",
                    "admin_user",
                )
                .with_object(current.id, Some(current.phone_masked.clone()))
                .with_before(Some(
                    json!({ "failed_count": next_count - 1, "locked_until": null }),
                ))
                .with_after(Some(json!({
                    "failed_count": MAX_LOGIN_FAILURES,
                    "locked_until": locked_until,
                })))
                .with_meta(meta);
                self.log_best_effort(lock_log).await;
                return Err(locked_error(locked_until, LOCK_MINUTES * 60));
            }
            sqlx::query("UPDATE admin_user SET failed_count = $2, updated_at = $3 WHERE id = $1")
                .bind(current.id)
                .bind(next_count)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            let log = NewLog::new(
                Some(current.id),
                current.name.clone(),
                current.role_name.clone(),
                "auth",
                "auth.login_fail",
                "admin_user",
            )
            .with_object(current.id, Some(current.phone_masked.clone()))
            .with_result(0, Some("BAD_CREDENTIALS"))
            .with_meta(meta);
            self.log_best_effort(log).await;
            return Err(AppError::new(
                ErrorKind::Unauthorized,
                "BAD_CREDENTIALS",
                "手机号或密码错误",
            ));
        }

        let token = generate_token();
        let token_hash = hash_token(&token);
        let expires_at = now + Duration::hours(SESSION_TTL_HOURS);
        let ip = meta
            .ip
            .clone()
            .filter(|value| value.parse::<std::net::IpAddr>().is_ok());
        let user_agent = meta
            .user_agent
            .as_ref()
            .map(|value| truncate_chars(value, 255));
        sqlx::query(
            "UPDATE admin_user SET failed_count = 0, locked_until = NULL, last_login_at = $2, \
                last_login_ip = $3::inet, updated_at = $2 WHERE id = $1",
        )
        .bind(current.id)
        .bind(now)
        .bind(ip.clone())
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        sqlx::query(
            "INSERT INTO admin_session \
             (admin_user_id, token_hash, issued_at, expires_at, last_seen_at, ip, user_agent) \
             VALUES ($1, $2, $3, $4, $3, $5::inet, $6)",
        )
        .bind(current.id)
        .bind(&token_hash)
        .bind(now)
        .bind(expires_at)
        .bind(ip.clone())
        .bind(user_agent)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        let login_log = NewLog::new(
            Some(current.id),
            current.name.clone(),
            current.role_name.clone(),
            "auth",
            "auth.login_success",
            "admin_user",
        )
        .with_object(current.id, Some(current.phone_masked.clone()))
        .with_after(Some(json!({
            "last_login_at": now,
            "last_login_ip": ip,
            "must_change_password": current.must_change_password == 1,
        })))
        .with_meta(meta);
        write_log(&mut *tx, &login_log).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;

        let is_super = current.is_super == 1;
        let permissions = self
            .load_role_permissions(current.role_id, is_super)
            .await?;
        let profile = self.build_profile(current.id).await?;
        Ok(LoginResponse {
            token,
            expires_at,
            must_change_password: current.must_change_password == 1,
            user: profile,
            permissions,
        })
    }

    pub async fn logout(
        &self,
        principal: &AuthenticatedAdmin,
        meta: &RequestMeta,
    ) -> Result<LogoutResponse, AppError> {
        sqlx::query("UPDATE admin_session SET revoked_at = $2 WHERE id = $1")
            .bind(principal.session_id)
            .bind(Utc::now())
            .execute(&self.pool)
            .await
            .map_err(db_error)?;
        let log = NewLog::from_principal(principal, "auth", "auth.logout", "admin_session")
            .with_object(principal.session_id, None)
            .with_meta(meta);
        self.log_best_effort(log).await;
        Ok(LogoutResponse { logged_out: true })
    }

    pub async fn me(&self, principal: &AuthenticatedAdmin) -> Result<MeResponse, AppError> {
        let expires_at: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT expires_at FROM admin_session WHERE id = $1")
                .bind(principal.session_id)
                .fetch_optional(&self.pool)
                .await
                .map_err(db_error)?;
        let Some(expires_at) = expires_at else {
            return Err(session_expired("revoked", None));
        };
        let profile = self.build_profile(principal.operator_id).await?;
        let permissions = self
            .load_role_permissions(principal.role_id, principal.is_super)
            .await?;
        Ok(MeResponse {
            user: profile,
            permissions,
            expires_at,
        })
    }

    pub async fn change_password(
        &self,
        principal: &AuthenticatedAdmin,
        req: ChangePasswordRequest,
        meta: &RequestMeta,
    ) -> Result<ChangePasswordResponse, AppError> {
        validate_password_strength(&req.new_password, "new_password")?;
        let now = Utc::now();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let row: Option<TargetUserRow> = sqlx::query_as(
            "SELECT u.id, u.name, u.phone_masked, u.role_id, r.name AS role_name, \
                r.code AS role_code, u.is_super, \
                u.status, u.failed_count, u.locked_until, u.must_change_password, \
                u.password_hash, u.password_history, u.remark \
             FROM admin_user u JOIN role r ON r.id = u.role_id WHERE u.id = $1 FOR UPDATE OF u",
        )
        .bind(principal.operator_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        let Some(user) = row else {
            tx.rollback().await.ok();
            return Err(AppError::new(
                ErrorKind::Unauthorized,
                "UNAUTHORIZED",
                "账号不存在",
            ));
        };
        if !verify_password(&req.old_password, &user.password_hash) {
            tx.rollback().await.ok();
            let log =
                NewLog::from_principal(principal, "auth", "auth.password_change", "admin_user")
                    .with_object(user.id, Some(user.phone_masked.clone()))
                    .with_result(0, Some("INVALID_OLD_PASSWORD"))
                    .with_meta(meta);
            self.log_best_effort(log).await;
            return Err(
                AppError::bad_request("INVALID_OLD_PASSWORD", "原密码不正确")
                    .with_field("old_password"),
            );
        }
        let history = history_list(&user.password_history);
        if verify_password(&req.new_password, &user.password_hash)
            || history
                .iter()
                .any(|hash| verify_password(&req.new_password, hash))
        {
            tx.rollback().await.ok();
            let log =
                NewLog::from_principal(principal, "auth", "auth.password_change", "admin_user")
                    .with_object(user.id, Some(user.phone_masked.clone()))
                    .with_result(0, Some("PASSWORD_REUSED"))
                    .with_meta(meta);
            self.log_best_effort(log).await;
            return Err(
                AppError::bad_request("PASSWORD_REUSED", "新密码不得与最近 3 次密码相同")
                    .with_field("new_password"),
            );
        }
        let new_hash = hash_password(&req.new_password)?;
        let mut new_history = vec![user.password_hash.clone()];
        new_history.extend(history.into_iter().take(2));
        sqlx::query(
            "UPDATE admin_user SET password_hash = $2, password_history = $3, \
                must_change_password = 0, updated_at = $4 WHERE id = $1",
        )
        .bind(user.id)
        .bind(&new_hash)
        .bind(serde_json::to_value(new_history).unwrap_or_else(|_| json!([])))
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        sqlx::query(
            "UPDATE admin_session SET revoked_at = $2 \
             WHERE admin_user_id = $1 AND revoked_at IS NULL AND id <> $3",
        )
        .bind(user.id)
        .bind(now)
        .bind(principal.session_id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        let log = NewLog::from_principal(principal, "auth", "auth.password_change", "admin_user")
            .with_object(user.id, Some(user.phone_masked.clone()))
            .with_before(Some(
                json!({ "must_change_password": user.must_change_password == 1 }),
            ))
            .with_after(Some(json!({ "must_change_password": false })))
            .with_meta(meta);
        write_log(&mut *tx, &log).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(ChangePasswordResponse { changed: true })
    }

    /// 超管自助重置：修改当前超管自己的手机号与/或密码。
    /// 选择保留当前会话：改密成功后仅吊销该账号其他会话；仅改手机号不吊销会话。
    /// 审计只记录发生变更的字段名（changed_fields），不记录手机号或密码值。
    pub async fn self_reset(
        &self,
        principal: &AuthenticatedAdmin,
        req: SelfResetRequest,
        meta: &RequestMeta,
    ) -> Result<SelfResetResponse, AppError> {
        if !principal.is_super {
            let log = NewLog::from_principal(principal, "auth", "auth.self_reset", "admin_user")
                .with_object(principal.operator_id, None)
                .with_result(0, Some("FORBIDDEN"))
                .with_meta(meta);
            self.log_best_effort(log).await;
            return Err(AppError::forbidden());
        }
        let new_phone = match req.new_phone.as_deref() {
            Some(raw) => {
                let phone = normalize_phone(raw);
                if !is_valid_phone(&phone) {
                    return Err(AppError::validation("new_phone", "请输入 11 位有效手机号"));
                }
                Some(phone)
            }
            None => None,
        };
        if let Some(password) = req.new_password.as_deref() {
            validate_password_strength(password, "new_password")?;
        }
        if new_phone.is_none() && req.new_password.is_none() {
            return Err(AppError::validation(
                "new_phone",
                "至少提供新手机号或新密码",
            ));
        }
        let now = Utc::now();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let target: Option<TargetUserRow> = sqlx::query_as(
            "SELECT u.id, u.name, u.phone_masked, u.role_id, r.name AS role_name, \
                r.code AS role_code, u.is_super, u.status, u.failed_count, u.locked_until, \
                u.must_change_password, u.password_hash, u.password_history, u.remark \
             FROM admin_user u JOIN role r ON r.id = u.role_id WHERE u.id = $1 FOR UPDATE OF u",
        )
        .bind(principal.operator_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        let Some(user) = target else {
            tx.rollback().await.ok();
            return Err(AppError::new(
                ErrorKind::Unauthorized,
                "UNAUTHORIZED",
                "账号不存在",
            ));
        };
        if !is_super_admin_identity(user.is_super, &user.role_code) {
            tx.rollback().await.ok();
            let log = NewLog::from_principal(principal, "auth", "auth.self_reset", "admin_user")
                .with_object(user.id, None)
                .with_result(0, Some("FORBIDDEN"))
                .with_meta(meta);
            self.log_best_effort(log).await;
            return Err(AppError::forbidden());
        }
        if !verify_password(&req.current_password, &user.password_hash) {
            tx.rollback().await.ok();
            let log = NewLog::from_principal(principal, "auth", "auth.self_reset", "admin_user")
                .with_object(user.id, None)
                .with_result(0, Some("INVALID_OLD_PASSWORD"))
                .with_meta(meta);
            self.log_best_effort(log).await;
            return Err(
                AppError::bad_request("INVALID_OLD_PASSWORD", "当前密码不正确")
                    .with_field("current_password"),
            );
        }
        let history = history_list(&user.password_history);
        if let Some(new_password) = req.new_password.as_deref() {
            if verify_password(new_password, &user.password_hash)
                || history
                    .iter()
                    .any(|hash| verify_password(new_password, hash))
            {
                tx.rollback().await.ok();
                let log =
                    NewLog::from_principal(principal, "auth", "auth.self_reset", "admin_user")
                        .with_object(user.id, None)
                        .with_result(0, Some("PASSWORD_REUSED"))
                        .with_meta(meta);
                self.log_best_effort(log).await;
                return Err(AppError::bad_request(
                    "PASSWORD_REUSED",
                    "新密码不得与最近 3 次密码相同",
                )
                .with_field("new_password"));
            }
        }
        let phone_update = if let Some(phone) = new_phone.as_deref() {
            let phone_hash = hash_phone(phone);
            let existing: Option<i64> =
                sqlx::query_scalar("SELECT id FROM admin_user WHERE phone_hash = $1 AND id <> $2")
                    .bind(&phone_hash)
                    .bind(user.id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(db_error)?;
            if existing.is_some() {
                tx.rollback().await.ok();
                let log =
                    NewLog::from_principal(principal, "auth", "auth.self_reset", "admin_user")
                        .with_object(user.id, None)
                        .with_result(0, Some("PHONE_EXISTS"))
                        .with_meta(meta);
                self.log_best_effort(log).await;
                return Err(
                    AppError::conflict("PHONE_EXISTS", "该手机号已被其他账号使用")
                        .with_field("new_phone"),
                );
            }
            let phone_cipher = encrypt_phone(phone, &self.phone_key)?;
            Some((phone_hash, phone_cipher, mask_phone(phone)))
        } else {
            None
        };
        let mut changed_fields: Vec<String> = Vec::new();
        if let Some((phone_hash, phone_cipher, phone_masked)) = phone_update.as_ref() {
            let updated = sqlx::query(
                "UPDATE admin_user SET phone_hash = $2, phone_cipher = $3, phone_masked = $4, \
                    updated_at = $5 WHERE id = $1",
            )
            .bind(user.id)
            .bind(phone_hash)
            .bind(phone_cipher)
            .bind(phone_masked)
            .bind(now)
            .execute(&mut *tx)
            .await;
            if let Err(err) = updated {
                tx.rollback().await.ok();
                let mapped = db_error(err);
                let error_code: &'static str = if mapped.code == "PHONE_EXISTS" {
                    "PHONE_EXISTS"
                } else {
                    "SELF_RESET_FAILED"
                };
                let log =
                    NewLog::from_principal(principal, "auth", "auth.self_reset", "admin_user")
                        .with_object(user.id, None)
                        .with_result(0, Some(error_code))
                        .with_meta(meta);
                self.log_best_effort(log).await;
                return Err(mapped.with_field("new_phone"));
            }
            changed_fields.push("phone".to_string());
        }
        let mut password_changed = false;
        if let Some(new_password) = req.new_password.as_deref() {
            let new_hash = hash_password(new_password)?;
            let mut new_history = vec![user.password_hash.clone()];
            new_history.extend(history.into_iter().take(2));
            sqlx::query(
                "UPDATE admin_user SET password_hash = $2, password_history = $3, \
                    must_change_password = 0, updated_at = $4 WHERE id = $1",
            )
            .bind(user.id)
            .bind(&new_hash)
            .bind(serde_json::to_value(new_history).unwrap_or_else(|_| json!([])))
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
            password_changed = true;
            changed_fields.push("password".to_string());
        }
        let other_sessions_revoked = if password_changed {
            sqlx::query(
                "UPDATE admin_session SET revoked_at = $2 \
                 WHERE admin_user_id = $1 AND revoked_at IS NULL AND id <> $3",
            )
            .bind(user.id)
            .bind(now)
            .bind(principal.session_id)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?
            .rows_affected()
        } else {
            0
        };
        let log = NewLog::from_principal(principal, "auth", "auth.self_reset", "admin_user")
            .with_object(user.id, None)
            .with_after(Some(json!({ "changed_fields": &changed_fields })))
            .with_meta(meta);
        write_log(&mut *tx, &log).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(SelfResetResponse {
            account_id: user.id,
            changed_fields,
            other_sessions_revoked,
        })
    }

    // ---------------- 子账号管理 ----------------

    pub async fn list_accounts(
        &self,
        query: AccountQuery,
    ) -> Result<AccountListResponse, AppError> {
        let page = query.page.unwrap_or(1).max(1);
        let page_size = query.page_size.unwrap_or(20).clamp(1, 100);
        let keyword = query
            .keyword
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        // 完整 11 位手机号按 phone_hash 精确匹配，其余关键词按姓名/脱敏号模糊匹配。
        let (like, phone_hash) = match keyword.as_deref() {
            Some(value) if is_valid_phone(value) => (None, Some(hash_phone(value))),
            Some(value) => (Some(format!("%{}%", escape_like(value))), None),
            None => (None, None),
        };
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM admin_user u WHERE \
             ($1::text IS NULL OR u.name ILIKE $1 ESCAPE '\\' OR u.phone_masked ILIKE $1 ESCAPE '\\') \
             AND ($2::char(64) IS NULL OR u.phone_hash = $2) \
             AND ($3::bigint IS NULL OR u.role_id = $3) \
             AND ($4::smallint IS NULL OR u.status = $4)",
        )
        .bind(like.clone())
        .bind(phone_hash.clone())
        .bind(query.role_id)
        .bind(query.status)
        .fetch_one(&self.pool)
        .await
        .map_err(db_error)?;
        let rows: Vec<AccountRow> = sqlx::query_as(&format!(
            "{ACCOUNT_SELECT} WHERE \
             ($1::text IS NULL OR u.name ILIKE $1 ESCAPE '\\' OR u.phone_masked ILIKE $1 ESCAPE '\\') \
             AND ($2::char(64) IS NULL OR u.phone_hash = $2) \
             AND ($3::bigint IS NULL OR u.role_id = $3) \
             AND ($4::smallint IS NULL OR u.status = $4) \
             ORDER BY u.id ASC LIMIT $5 OFFSET $6"
        ))
        .bind(like)
        .bind(phone_hash)
        .bind(query.role_id)
        .bind(query.status)
        .bind(page_size as i64)
        .bind(((page - 1) * page_size) as i64)
        .fetch_all(&self.pool)
        .await
        .map_err(db_error)?;
        Ok(AccountListResponse {
            items: rows.into_iter().map(Into::into).collect(),
            total,
            page,
            page_size,
        })
    }

    pub async fn get_account(&self, id: i64) -> Result<AdminAccountItem, AppError> {
        let row: Option<AccountRow> = sqlx::query_as(&format!("{ACCOUNT_SELECT} WHERE u.id = $1"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(db_error)?;
        row.map(Into::into)
            .ok_or_else(|| AppError::not_found("ACCOUNT_NOT_FOUND", "子账号不存在"))
    }

    pub async fn create_account(
        &self,
        principal: &AuthenticatedAdmin,
        req: AccountCreateRequest,
        meta: &RequestMeta,
    ) -> Result<AccountCreateResponse, AppError> {
        let name = validate_account_name(&req.name)?;
        let phone = normalize_phone(&req.phone);
        if !is_valid_phone(&phone) {
            return Err(AppError::validation("phone", "请输入 11 位有效手机号"));
        }
        let remark = validate_remark(req.remark.as_deref())?;
        let phone_masked = mask_phone(&phone);
        let phone_hash = hash_phone(&phone);
        let (password, generated_password) = match req.password {
            Some(value) => {
                validate_password_strength(&value, "password")?;
                (value, None)
            }
            None => {
                let generated = generate_password();
                (generated.clone(), Some(generated))
            }
        };

        // 手机号查重（含停用账号，停用后不释放），失败也留痕。
        let existing: Option<(i64, i16, String)> =
            sqlx::query_as("SELECT id, status, name FROM admin_user WHERE phone_hash = $1")
                .bind(&phone_hash)
                .fetch_optional(&self.pool)
                .await
                .map_err(db_error)?;
        if let Some((existing_id, existing_status, existing_name)) = existing {
            let log = NewLog::from_principal(principal, "settings", "account.create", "admin_user")
                .with_object(existing_id, Some(phone_masked.clone()))
                .with_result(0, Some("PHONE_EXISTS"))
                .with_meta(meta)
                .with_after(Some(json!({
                    "name": name,
                    "phone_masked": phone_masked,
                    "existing_account_id": existing_id,
                    "existing_status": existing_status,
                })));
            self.log_best_effort(log).await;
            return Err(
                AppError::conflict("PHONE_EXISTS", "该手机号已存在，请启用原账号")
                    .with_field("phone")
                    .with_details(json!({
                        "existing_account_id": existing_id,
                        "existing_account_name": existing_name,
                        "existing_status": existing_status,
                    })),
            );
        }

        let role = self.load_role_for_assign(req.role_id).await?;
        if role.is_system == 1 {
            let log = NewLog::from_principal(principal, "settings", "account.create", "admin_user")
                .with_object(0, Some(phone_masked.clone()))
                .with_result(0, Some("SUPER_ADMIN_PROTECTED"))
                .with_meta(meta);
            self.log_best_effort(log).await;
            return Err(AppError::conflict(
                "SUPER_ADMIN_PROTECTED",
                "系统仅保留唯一超级管理员，不可再分配超管角色",
            ));
        }
        let password_hash = hash_password(&password)?;
        let phone_cipher = encrypt_phone(&phone, &self.phone_key)?;
        let now = Utc::now();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let inserted: Result<i64, sqlx::Error> = sqlx::query_scalar(
            "INSERT INTO admin_user \
             (name, phone_cipher, phone_hash, phone_masked, password_hash, password_history, \
              role_id, is_super, status, must_change_password, failed_count, remark, created_by, \
              created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, '[]'::jsonb, $6, 0, 1, 1, 0, $7, $8, $9, $9) \
             RETURNING id",
        )
        .bind(&name)
        .bind(&phone_cipher)
        .bind(&phone_hash)
        .bind(&phone_masked)
        .bind(&password_hash)
        .bind(req.role_id)
        .bind(remark.as_deref())
        .bind(principal.operator_id)
        .bind(now)
        .fetch_one(&mut *tx)
        .await;
        let account_id = match inserted {
            Ok(id) => id,
            Err(err) => {
                tx.rollback().await.ok();
                let mapped = db_error(err);
                let log =
                    NewLog::from_principal(principal, "settings", "account.create", "admin_user")
                        .with_object(0, Some(phone_masked.clone()))
                        .with_result(
                            0,
                            Some(if mapped.code == "PHONE_EXISTS" {
                                "PHONE_EXISTS"
                            } else {
                                "ACCOUNT_CREATE_FAILED"
                            }),
                        )
                        .with_meta(meta);
                self.log_best_effort(log).await;
                return Err(mapped);
            }
        };
        let log = NewLog::from_principal(principal, "settings", "account.create", "admin_user")
            .with_object(account_id, Some(phone_masked.clone()))
            .with_after(Some(json!({
                "name": name,
                "phone_masked": phone_masked,
                "role_id": req.role_id,
                "role_name": role.name,
                "status": 1,
                "must_change_password": true,
                "remark": remark,
            })))
            .with_meta(meta);
        write_log(&mut *tx, &log).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        let account = self.get_account(account_id).await?;
        Ok(AccountCreateResponse {
            account,
            generated_password,
        })
    }

    async fn load_role_for_assign(&self, role_id: i64) -> Result<RoleLockRow, AppError> {
        let role: Option<RoleLockRow> = sqlx::query_as(
            "SELECT id, code, name, description, is_preset, is_system FROM role \
             WHERE id = $1 FOR KEY SHARE",
        )
        .bind(role_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(db_error)?;
        role.ok_or_else(|| {
            AppError::not_found("ROLE_NOT_FOUND", "角色不存在").with_field("role_id")
        })
    }

    pub async fn update_account(
        &self,
        principal: &AuthenticatedAdmin,
        id: i64,
        req: AccountUpdateRequest,
        meta: &RequestMeta,
    ) -> Result<AdminAccountItem, AppError> {
        let now = Utc::now();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let target: Option<TargetUserRow> = sqlx::query_as(
            "SELECT u.id, u.name, u.phone_masked, u.role_id, r.name AS role_name, \
                r.code AS role_code, u.is_super, \
                u.status, u.failed_count, u.locked_until, u.must_change_password, \
                u.password_hash, u.password_history, u.remark \
             FROM admin_user u JOIN role r ON r.id = u.role_id WHERE u.id = $1 FOR UPDATE OF u",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        let Some(target) = target else {
            tx.rollback().await.ok();
            return Err(AppError::not_found("ACCOUNT_NOT_FOUND", "子账号不存在"));
        };
        let new_name = match req.name {
            Some(name) => validate_account_name(&name)?,
            None => target.name.clone(),
        };
        let new_remark = match req.remark {
            Some(remark) => validate_remark(Some(&remark))?,
            None => target.remark.clone(),
        };
        let new_role_id = req.role_id.unwrap_or(target.role_id);
        if new_role_id != target.role_id {
            let role: RoleLockRow = sqlx::query_as(
                "SELECT id, code, name, description, is_preset, is_system FROM role \
                 WHERE id = $1 FOR KEY SHARE",
            )
            .bind(new_role_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?
            .ok_or_else(|| {
                AppError::not_found("ROLE_NOT_FOUND", "角色不存在").with_field("role_id")
            })?;
            if is_super_admin_identity(target.is_super, &target.role_code) || role.is_system == 1 {
                tx.rollback().await.ok();
                let log =
                    NewLog::from_principal(principal, "settings", "account.update", "admin_user")
                        .with_object(target.id, Some(target.phone_masked.clone()))
                        .with_result(0, Some("SUPER_ADMIN_PROTECTED"))
                        .with_meta(meta);
                self.log_best_effort(log).await;
                return Err(AppError::conflict(
                    "SUPER_ADMIN_PROTECTED",
                    "唯一超管不可被降级或分配超管角色",
                ));
            }
        }
        let new_role = sqlx::query_as::<_, RoleLockRow>(
            "SELECT id, code, name, description, is_preset, is_system FROM role WHERE id = $1",
        )
        .bind(new_role_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
        sqlx::query(
            "UPDATE admin_user SET name = $2, role_id = $3, remark = $4, updated_at = $5 \
             WHERE id = $1",
        )
        .bind(id)
        .bind(&new_name)
        .bind(new_role_id)
        .bind(new_remark.as_deref())
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        let mut before = serde_json::Map::new();
        let mut after = serde_json::Map::new();
        if target.name != new_name {
            before.insert("name".to_string(), json!(target.name));
            after.insert("name".to_string(), json!(new_name));
        }
        if target.role_id != new_role_id {
            before.insert("role_id".to_string(), json!(target.role_id));
            before.insert("role_name".to_string(), json!(target.role_name));
            after.insert("role_id".to_string(), json!(new_role_id));
            after.insert("role_name".to_string(), json!(new_role.name));
        } else if target.role_name != new_role.name {
            before.insert("role_name".to_string(), json!(target.role_name));
            after.insert("role_name".to_string(), json!(new_role.name));
        }
        if target.remark != new_remark {
            before.insert("remark".to_string(), json!(target.remark));
            after.insert("remark".to_string(), json!(new_remark));
        }
        let log = NewLog::from_principal(principal, "settings", "account.update", "admin_user")
            .with_object(id, Some(target.phone_masked.clone()))
            .with_before(Some(serde_json::Value::Object(before)))
            .with_after(Some(serde_json::Value::Object(after)))
            .with_meta(meta);
        write_log(&mut *tx, &log).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        self.get_account(id).await
    }

    pub async fn disable_account(
        &self,
        principal: &AuthenticatedAdmin,
        id: i64,
        req: DisableAccountRequest,
        meta: &RequestMeta,
    ) -> Result<AdminAccountItem, AppError> {
        let reason = validate_disable_reason(&req.reason, req.note.as_deref())?;
        let now = Utc::now();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let target: Option<TargetUserRow> = sqlx::query_as(
            "SELECT u.id, u.name, u.phone_masked, u.role_id, r.name AS role_name, \
                r.code AS role_code, u.is_super, \
                u.status, u.failed_count, u.locked_until, u.must_change_password, \
                u.password_hash, u.password_history, u.remark \
             FROM admin_user u JOIN role r ON r.id = u.role_id WHERE u.id = $1 FOR UPDATE OF u",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        let Some(target) = target else {
            tx.rollback().await.ok();
            return Err(AppError::not_found("ACCOUNT_NOT_FOUND", "子账号不存在"));
        };
        if is_super_admin_identity(target.is_super, &target.role_code)
            || target.id == principal.operator_id
        {
            tx.rollback().await.ok();
            let (code, message) = if is_super_admin_identity(target.is_super, &target.role_code) {
                ("SUPER_ADMIN_PROTECTED", "唯一超管不可停用")
            } else {
                ("SELF_PROTECTED", "不可停用自己的账号")
            };
            let log =
                NewLog::from_principal(principal, "settings", "account.disable", "admin_user")
                    .with_object(target.id, Some(target.phone_masked.clone()))
                    .with_result(0, Some(code))
                    .with_meta(meta);
            self.log_best_effort(log).await;
            return Err(AppError::conflict(code, message));
        }
        if target.status == 0 {
            tx.rollback().await.ok();
            return Err(AppError::conflict(
                "ACCOUNT_ALREADY_DISABLED",
                "账号已处于停用状态",
            ));
        }
        sqlx::query(
            "UPDATE admin_user SET status = 0, disabled_at = $2, disabled_by = $3, \
                disabled_reason = $4, updated_at = $2 WHERE id = $1",
        )
        .bind(target.id)
        .bind(now)
        .bind(principal.operator_id)
        .bind(&reason)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        sqlx::query(
            "UPDATE admin_session SET revoked_at = $2 WHERE admin_user_id = $1 AND revoked_at IS NULL",
        )
        .bind(target.id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        let log = NewLog::from_principal(principal, "settings", "account.disable", "admin_user")
            .with_object(target.id, Some(target.phone_masked.clone()))
            .with_before(Some(json!({ "status": 1 })))
            .with_after(Some(json!({ "status": 0, "reason": reason })))
            .with_meta(meta);
        write_log(&mut *tx, &log).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        self.get_account(target.id).await
    }

    pub async fn enable_account(
        &self,
        principal: &AuthenticatedAdmin,
        id: i64,
        meta: &RequestMeta,
    ) -> Result<AdminAccountItem, AppError> {
        let now = Utc::now();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let target: Option<TargetUserRow> = sqlx::query_as(
            "SELECT u.id, u.name, u.phone_masked, u.role_id, r.name AS role_name, \
                r.code AS role_code, u.is_super, \
                u.status, u.failed_count, u.locked_until, u.must_change_password, \
                u.password_hash, u.password_history, u.remark \
             FROM admin_user u JOIN role r ON r.id = u.role_id WHERE u.id = $1 FOR UPDATE OF u",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        let Some(target) = target else {
            tx.rollback().await.ok();
            return Err(AppError::not_found("ACCOUNT_NOT_FOUND", "子账号不存在"));
        };
        if target.status == 1 {
            tx.rollback().await.ok();
            return Err(AppError::conflict(
                "ACCOUNT_ALREADY_ENABLED",
                "账号已处于启用状态",
            ));
        }
        sqlx::query(
            "UPDATE admin_user SET status = 1, disabled_at = NULL, disabled_by = NULL, \
                disabled_reason = NULL, failed_count = 0, locked_until = NULL, updated_at = $2 \
             WHERE id = $1",
        )
        .bind(target.id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        let log = NewLog::from_principal(principal, "settings", "account.enable", "admin_user")
            .with_object(target.id, Some(target.phone_masked.clone()))
            .with_before(Some(json!({ "status": 0 })))
            .with_after(Some(json!({ "status": 1 })))
            .with_meta(meta);
        write_log(&mut *tx, &log).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        self.get_account(target.id).await
    }

    pub async fn reset_password(
        &self,
        principal: &AuthenticatedAdmin,
        id: i64,
        req: ResetPasswordRequest,
        meta: &RequestMeta,
    ) -> Result<ResetPasswordResponse, AppError> {
        let (password, generated_password) = match req.new_password {
            Some(value) => {
                validate_password_strength(&value, "new_password")?;
                (value, None)
            }
            None => {
                let generated = generate_password();
                (generated.clone(), Some(generated))
            }
        };
        let new_hash = hash_password(&password)?;
        let now = Utc::now();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let target: Option<TargetUserRow> = sqlx::query_as(
            "SELECT u.id, u.name, u.phone_masked, u.role_id, r.name AS role_name, \
                r.code AS role_code, u.is_super, \
                u.status, u.failed_count, u.locked_until, u.must_change_password, \
                u.password_hash, u.password_history, u.remark \
             FROM admin_user u JOIN role r ON r.id = u.role_id WHERE u.id = $1 FOR UPDATE OF u",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        let Some(target) = target else {
            tx.rollback().await.ok();
            return Err(AppError::not_found("ACCOUNT_NOT_FOUND", "子账号不存在"));
        };
        let history = history_list(&target.password_history);
        let mut new_history = vec![target.password_hash.clone()];
        new_history.extend(history.into_iter().take(2));
        sqlx::query(
            "UPDATE admin_user SET password_hash = $2, password_history = $3, \
                must_change_password = 1, updated_at = $4 WHERE id = $1",
        )
        .bind(target.id)
        .bind(&new_hash)
        .bind(serde_json::to_value(new_history).unwrap_or_else(|_| json!([])))
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        sqlx::query(
            "UPDATE admin_session SET revoked_at = $2 WHERE admin_user_id = $1 AND revoked_at IS NULL",
        )
        .bind(target.id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        let log = NewLog::from_principal(
            principal,
            "settings",
            "account.reset_password",
            "admin_user",
        )
        .with_object(target.id, Some(target.phone_masked.clone()))
        .with_before(Some(
            json!({ "must_change_password": target.must_change_password == 1 }),
        ))
        .with_after(Some(json!({
            "must_change_password": true,
            "sessions_revoked": true,
            "phone_masked": target.phone_masked,
        })))
        .with_meta(meta);
        write_log(&mut *tx, &log).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(ResetPasswordResponse {
            account_id: target.id,
            generated_password,
        })
    }

    pub async fn unlock_account(
        &self,
        principal: &AuthenticatedAdmin,
        id: i64,
        req: UnlockAccountRequest,
        meta: &RequestMeta,
    ) -> Result<AdminAccountItem, AppError> {
        let reason = validate_required_reason(&req.reason)?;
        let now = Utc::now();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let target: Option<TargetUserRow> = sqlx::query_as(
            "SELECT u.id, u.name, u.phone_masked, u.role_id, r.name AS role_name, \
                r.code AS role_code, u.is_super, \
                u.status, u.failed_count, u.locked_until, u.must_change_password, \
                u.password_hash, u.password_history, u.remark \
             FROM admin_user u JOIN role r ON r.id = u.role_id WHERE u.id = $1 FOR UPDATE OF u",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        let Some(target) = target else {
            tx.rollback().await.ok();
            return Err(AppError::not_found("ACCOUNT_NOT_FOUND", "子账号不存在"));
        };
        let locked = target.locked_until.is_some_and(|until| until > now);
        if !locked {
            tx.rollback().await.ok();
            return Err(AppError::conflict(
                "ACCOUNT_NOT_LOCKED",
                "账号当前未处于锁定状态",
            ));
        }
        sqlx::query(
            "UPDATE admin_user SET failed_count = 0, locked_until = NULL, updated_at = $2 \
             WHERE id = $1",
        )
        .bind(target.id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        let log = NewLog::from_principal(principal, "settings", "account.unlock", "admin_user")
            .with_object(target.id, Some(target.phone_masked.clone()))
            .with_before(Some(json!({
                "failed_count": target.failed_count,
                "locked_until": target.locked_until,
            })))
            .with_after(Some(json!({
                "failed_count": 0,
                "locked_until": null,
                "reason": reason,
            })))
            .with_meta(meta);
        write_log(&mut *tx, &log).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        self.get_account(target.id).await
    }

    pub async fn reject_delete_account(
        &self,
        principal: &AuthenticatedAdmin,
        id: i64,
        meta: &RequestMeta,
    ) -> Result<(), AppError> {
        let target: Option<(i64, String, i16, String, String)> = sqlx::query_as(
            "SELECT u.id, u.name, u.is_super, u.phone_masked, r.code \
             FROM admin_user u JOIN role r ON r.id = u.role_id WHERE u.id = $1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(db_error)?;
        let Some((target_id, _, is_super, phone_masked, role_code)) = target else {
            return Err(AppError::not_found("ACCOUNT_NOT_FOUND", "子账号不存在"));
        };
        let (code, message) = if is_super_admin_identity(is_super, &role_code) {
            ("SUPER_ADMIN_PROTECTED", "系统必须保留唯一超管")
        } else if target_id == principal.operator_id {
            ("SELF_PROTECTED", "不可删除自己的账号")
        } else {
            (
                "ACCOUNT_DELETE_NOT_ALLOWED",
                "子账号仅支持停用，不删除以保留审计",
            )
        };
        let log = NewLog::from_principal(principal, "settings", "account.delete", "admin_user")
            .with_object(target_id, Some(phone_masked))
            .with_result(0, Some(code))
            .with_meta(meta);
        self.log_best_effort(log).await;
        Err(AppError::conflict(code, message))
    }

    // ---------------- 角色与权限 ----------------

    pub async fn list_roles(&self) -> Result<RoleListResponse, AppError> {
        let rows: Vec<RoleRow> = sqlx::query_as(&format!(
            "{ROLE_SELECT} ORDER BY r.is_system DESC, r.is_preset DESC, r.id ASC"
        ))
        .fetch_all(&self.pool)
        .await
        .map_err(db_error)?;
        Ok(RoleListResponse {
            items: rows.into_iter().map(Into::into).collect(),
        })
    }

    pub async fn get_role(&self, id: i64) -> Result<RoleDetail, AppError> {
        let row: Option<RoleRow> = sqlx::query_as(&format!("{ROLE_SELECT} WHERE r.id = $1"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(db_error)?;
        let Some(row) = row else {
            return Err(AppError::not_found("ROLE_NOT_FOUND", "角色不存在"));
        };
        let permission_codes: Vec<String> = sqlx::query_scalar(
            "SELECT p.code FROM role_permission rp JOIN permission p ON p.id = rp.permission_id \
             WHERE rp.role_id = $1 AND (p.type <> 'menu' OR p.code = 'platform:read') ORDER BY p.code",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .map_err(db_error)?;
        Ok(RoleDetail {
            id: row.id,
            code: row.code,
            name: row.name,
            description: row.description,
            is_preset: row.is_preset == 1,
            is_system: row.is_system == 1,
            member_count: row.member_count,
            permission_count: row.permission_count,
            permission_codes,
            updated_at: row.updated_at,
        })
    }

    pub async fn permission_tree(&self) -> Result<PermissionTreeResponse, AppError> {
        let rows: Vec<PermissionRow> = sqlx::query_as(
            "SELECT id, code, name, type AS permission_type, parent_id, module \
             FROM permission ORDER BY sort_no ASC, id ASC",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(db_error)?;
        let total = rows.len();
        let mut children: BTreeMap<Option<i64>, Vec<PermissionRow>> = BTreeMap::new();
        for row in rows {
            children.entry(row.parent_id).or_default().push(row);
        }
        fn build_nodes(
            parent: Option<i64>,
            children: &BTreeMap<Option<i64>, Vec<PermissionRow>>,
        ) -> Vec<PermissionNode> {
            children
                .get(&parent)
                .map(|list| {
                    list.iter()
                        .map(|row| PermissionNode {
                            code: row.code.clone(),
                            name: row.name.clone(),
                            node_type: row.permission_type.clone(),
                            module: row.module.clone(),
                            children: build_nodes(Some(row.id), children),
                        })
                        .collect()
                })
                .unwrap_or_default()
        }
        let items = build_nodes(None, &children);
        Ok(PermissionTreeResponse { items, total })
    }

    async fn validate_and_filter_permissions(
        &self,
        codes: &[String],
    ) -> Result<Vec<String>, AppError> {
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT code, type FROM permission")
            .fetch_all(&self.pool)
            .await
            .map_err(db_error)?;
        let catalog: HashMap<String, String> = rows.into_iter().collect();
        let mut unknown: Vec<String> = Vec::new();
        let mut business: Vec<String> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for raw in codes {
            let code = raw.trim();
            if code.is_empty() || !seen.insert(code.to_string()) {
                continue;
            }
            match catalog.get(code) {
                None => unknown.push(code.to_string()),
                Some(kind) => {
                    if kind != "menu" || code == "platform:read" {
                        business.push(code.to_string());
                    }
                }
            }
        }
        if !unknown.is_empty() {
            unknown.sort();
            return Err(AppError::bad_request(
                "UNKNOWN_PERMISSION_CODE",
                "包含权限清单之外的权限码",
            )
            .with_field("permission_codes")
            .with_details(json!({ "unknown_codes": unknown })));
        }
        business.sort();
        business.dedup();
        Ok(business)
    }

    pub async fn create_role(
        &self,
        principal: &AuthenticatedAdmin,
        req: RoleCreateRequest,
        meta: &RequestMeta,
    ) -> Result<RoleDetail, AppError> {
        let name = validate_role_name(&req.name)?;
        let description = validate_role_description(req.description.as_deref())?;
        let code = match req.code {
            Some(code) => {
                let code = code.trim().to_string();
                if !is_valid_role_code(&code) {
                    return Err(AppError::validation(
                        "code",
                        "角色编码需为 2–32 位小写字母、数字或下划线，且以字母开头",
                    ));
                }
                if PRESET_ROLE_CODES.contains(&code.as_str()) {
                    return Err(AppError::conflict(
                        "SYSTEM_ROLE_PROTECTED",
                        "预置角色编码不可占用",
                    ));
                }
                code
            }
            None => format!(
                "custom_{}",
                &sha256_hex(&format!(
                    "{name}-{}",
                    Utc::now().timestamp_nanos_opt().unwrap_or(0)
                ))[..8]
            ),
        };
        let codes = req.permission_codes.unwrap_or_default();
        let business_codes = self.validate_and_filter_permissions(&codes).await?;
        let now = Utc::now();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let inserted: Result<i64, sqlx::Error> = sqlx::query_scalar(
            "INSERT INTO role (code, name, description, is_preset, is_system, created_at, updated_at) \
             VALUES ($1, $2, $3, 0, 0, $4, $4) RETURNING id",
        )
        .bind(&code)
        .bind(&name)
        .bind(&description)
        .bind(now)
        .fetch_one(&mut *tx)
        .await;
        let role_id = match inserted {
            Ok(id) => id,
            Err(err) => {
                tx.rollback().await.ok();
                let mapped = db_error(err);
                let error_code = if mapped.code == "ROLE_NAME_EXISTS" {
                    "ROLE_NAME_EXISTS"
                } else if mapped.code == "ROLE_CODE_EXISTS" {
                    "ROLE_CODE_EXISTS"
                } else {
                    "ROLE_CREATE_FAILED"
                };
                let log = NewLog::from_principal(principal, "settings", "role.create", "role")
                    .with_object(0, Some(name.clone()))
                    .with_result(0, Some(error_code))
                    .with_meta(meta);
                self.log_best_effort(log).await;
                return Err(mapped);
            }
        };
        if !business_codes.is_empty() {
            let ids: Vec<i64> =
                sqlx::query_scalar("SELECT id FROM permission WHERE code = ANY($1)")
                    .bind(&business_codes)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(db_error)?;
            for permission_id in ids {
                sqlx::query(
                    "INSERT INTO role_permission (role_id, permission_id) VALUES ($1, $2) \
                     ON CONFLICT DO NOTHING",
                )
                .bind(role_id)
                .bind(permission_id)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
            }
        }
        let log = NewLog::from_principal(principal, "settings", "role.create", "role")
            .with_object(role_id, Some(name.clone()))
            .with_after(Some(json!({
                "code": code,
                "name": name,
                "description": description,
                "permission_codes": business_codes,
            })))
            .with_meta(meta);
        write_log(&mut *tx, &log).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        self.get_role(role_id).await
    }

    pub async fn update_role(
        &self,
        principal: &AuthenticatedAdmin,
        id: i64,
        req: RoleUpdateRequest,
        meta: &RequestMeta,
    ) -> Result<RoleDetail, AppError> {
        let now = Utc::now();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let role: Option<RoleLockRow> = sqlx::query_as(
            "SELECT id, code, name, description, is_preset, is_system FROM role \
             WHERE id = $1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        let Some(role) = role else {
            tx.rollback().await.ok();
            return Err(AppError::not_found("ROLE_NOT_FOUND", "角色不存在"));
        };
        if let Some(code) = req.code.as_deref() {
            if code.trim() != role.code {
                tx.rollback().await.ok();
                let (err_code, message) = if role.is_preset == 1 || role.is_system == 1 {
                    ("SYSTEM_ROLE_PROTECTED", "预置角色编码不可修改")
                } else {
                    ("ROLE_CODE_IMMUTABLE", "角色编码不可修改")
                };
                let log = NewLog::from_principal(principal, "settings", "role.update", "role")
                    .with_object(role.id, Some(role.name.clone()))
                    .with_result(0, Some(err_code))
                    .with_meta(meta);
                self.log_best_effort(log).await;
                return Err(AppError::conflict(err_code, message));
            }
        }
        if role.is_system == 1 {
            tx.rollback().await.ok();
            let log = NewLog::from_principal(principal, "settings", "role.update", "role")
                .with_object(role.id, Some(role.name.clone()))
                .with_result(0, Some("SYSTEM_ROLE_PROTECTED"))
                .with_meta(meta);
            self.log_best_effort(log).await;
            return Err(AppError::conflict(
                "SYSTEM_ROLE_PROTECTED",
                "系统内置超管角色不可编辑",
            ));
        }
        let new_name = match req.name {
            Some(name) => validate_role_name(&name)?,
            None => role.name.clone(),
        };
        let new_description = match req.description {
            Some(description) => validate_role_description(Some(&description))?,
            None => role.description.clone(),
        };
        let updated: Result<(), sqlx::Error> = sqlx::query(
            "UPDATE role SET name = $2, description = $3, updated_at = $4 WHERE id = $1",
        )
        .bind(id)
        .bind(&new_name)
        .bind(&new_description)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map(|_| ());
        if let Err(err) = updated {
            tx.rollback().await.ok();
            let mapped = db_error(err);
            let error_code = if mapped.code == "ROLE_NAME_EXISTS" {
                "ROLE_NAME_EXISTS"
            } else {
                "ROLE_UPDATE_FAILED"
            };
            let log = NewLog::from_principal(principal, "settings", "role.update", "role")
                .with_object(role.id, Some(role.name.clone()))
                .with_result(0, Some(error_code))
                .with_meta(meta);
            self.log_best_effort(log).await;
            return Err(mapped);
        }
        let log = NewLog::from_principal(principal, "settings", "role.update", "role")
            .with_object(role.id, Some(new_name.clone()))
            .with_before(Some(json!({
                "name": role.name,
                "description": role.description,
            })))
            .with_after(Some(json!({
                "name": new_name,
                "description": new_description,
            })))
            .with_meta(meta);
        write_log(&mut *tx, &log).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        self.get_role(id).await
    }

    pub async fn delete_role(
        &self,
        principal: &AuthenticatedAdmin,
        id: i64,
        meta: &RequestMeta,
    ) -> Result<(), AppError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let role: Option<RoleLockRow> = sqlx::query_as(
            "SELECT id, code, name, description, is_preset, is_system FROM role \
             WHERE id = $1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        let Some(role) = role else {
            tx.rollback().await.ok();
            return Err(AppError::not_found("ROLE_NOT_FOUND", "角色不存在"));
        };
        if role.is_system == 1 {
            tx.rollback().await.ok();
            let log = NewLog::from_principal(principal, "settings", "role.delete", "role")
                .with_object(role.id, Some(role.name.clone()))
                .with_result(0, Some("SYSTEM_ROLE_PROTECTED"))
                .with_meta(meta);
            self.log_best_effort(log).await;
            return Err(AppError::conflict(
                "SYSTEM_ROLE_PROTECTED",
                "系统内置角色不可删除",
            ));
        }
        let members: Vec<(i64, String, String, i16)> = sqlx::query_as(
            "SELECT id, name, phone_masked, status FROM admin_user WHERE role_id = $1 \
             ORDER BY id ASC",
        )
        .bind(id)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_error)?;
        if !members.is_empty() {
            let detail_members: Vec<Value> = members
                .iter()
                .take(3)
                .map(|(id, name, phone_masked, status)| {
                    json!({
                        "id": id,
                        "name": name,
                        "phone_masked": phone_masked,
                        "status": status,
                    })
                })
                .collect();
            tx.rollback().await.ok();
            let log = NewLog::from_principal(principal, "settings", "role.delete", "role")
                .with_object(role.id, Some(role.name.clone()))
                .with_result(0, Some("ROLE_IN_USE"))
                .with_meta(meta);
            self.log_best_effort(log).await;
            return Err(
                AppError::conflict("ROLE_IN_USE", "该角色仍被成员引用，无法删除").with_details(
                    json!({
                        "member_count": members.len(),
                        "members": detail_members,
                    }),
                ),
            );
        }
        if role.is_preset == 1 {
            tx.rollback().await.ok();
            let log = NewLog::from_principal(principal, "settings", "role.delete", "role")
                .with_object(role.id, Some(role.name.clone()))
                .with_result(0, Some("SYSTEM_ROLE_PROTECTED"))
                .with_meta(meta);
            self.log_best_effort(log).await;
            return Err(AppError::conflict(
                "SYSTEM_ROLE_PROTECTED",
                "预置角色不可删除",
            ));
        }
        let permission_codes: Vec<String> = sqlx::query_scalar(
            "SELECT p.code FROM role_permission rp JOIN permission p ON p.id = rp.permission_id \
             WHERE rp.role_id = $1 ORDER BY p.code",
        )
        .bind(id)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_error)?;
        let deleted: Result<(), sqlx::Error> = async {
            sqlx::query("DELETE FROM role_permission WHERE role_id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM role WHERE id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            Ok(())
        }
        .await;
        if let Err(err) = deleted {
            tx.rollback().await.ok();
            let mapped = db_error(err);
            if mapped.code == "ROLE_IN_USE" {
                return Err(AppError::conflict(
                    "ROLE_IN_USE",
                    "该角色仍被成员引用，无法删除",
                ));
            }
            return Err(mapped);
        }
        let log = NewLog::from_principal(principal, "settings", "role.delete", "role")
            .with_object(role.id, Some(role.name.clone()))
            .with_before(Some(json!({
                "code": role.code,
                "name": role.name,
                "permission_codes": permission_codes,
            })))
            .with_meta(meta);
        write_log(&mut *tx, &log).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(())
    }

    pub async fn save_role_permissions(
        &self,
        principal: &AuthenticatedAdmin,
        id: i64,
        req: RolePermissionsRequest,
        meta: &RequestMeta,
    ) -> Result<RoleDetail, AppError> {
        let business_codes = match self
            .validate_and_filter_permissions(&req.permission_codes)
            .await
        {
            Ok(codes) => codes,
            Err(err) => {
                let error_code: &'static str = if err.code == "UNKNOWN_PERMISSION_CODE" {
                    "UNKNOWN_PERMISSION_CODE"
                } else {
                    "VALIDATION_ERROR"
                };
                let log = NewLog::from_principal(
                    principal,
                    "settings",
                    "role.permissions_update",
                    "role",
                )
                .with_object(id, None)
                .with_result(0, Some(error_code))
                .with_meta(meta);
                self.log_best_effort(log).await;
                return Err(err);
            }
        };
        let now = Utc::now();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let role: Option<RoleLockRow> = sqlx::query_as(
            "SELECT id, code, name, description, is_preset, is_system FROM role \
             WHERE id = $1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        let Some(role) = role else {
            tx.rollback().await.ok();
            return Err(AppError::not_found("ROLE_NOT_FOUND", "角色不存在"));
        };
        if role.is_system == 1 {
            tx.rollback().await.ok();
            let log =
                NewLog::from_principal(principal, "settings", "role.permissions_update", "role")
                    .with_object(role.id, Some(role.name.clone()))
                    .with_result(0, Some("SYSTEM_ROLE_PROTECTED"))
                    .with_meta(meta);
            self.log_best_effort(log).await;
            return Err(AppError::conflict(
                "SYSTEM_ROLE_PROTECTED",
                "超管角色权限不可编辑或裁剪",
            ));
        }
        let before: Vec<String> = sqlx::query_scalar(
            "SELECT p.code FROM role_permission rp JOIN permission p ON p.id = rp.permission_id \
             WHERE rp.role_id = $1 AND (p.type <> 'menu' OR p.code = 'platform:read') ORDER BY p.code",
        )
        .bind(id)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_error)?;
        sqlx::query("DELETE FROM role_permission WHERE role_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        if !business_codes.is_empty() {
            let ids: Vec<i64> =
                sqlx::query_scalar("SELECT id FROM permission WHERE code = ANY($1)")
                    .bind(&business_codes)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(db_error)?;
            for permission_id in ids {
                sqlx::query("INSERT INTO role_permission (role_id, permission_id) VALUES ($1, $2)")
                    .bind(id)
                    .bind(permission_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_error)?;
            }
        }
        sqlx::query("UPDATE role SET updated_at = $2 WHERE id = $1")
            .bind(id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        let log = NewLog::from_principal(principal, "settings", "role.permissions_update", "role")
            .with_object(role.id, Some(role.name.clone()))
            .with_before(Some(json!({ "permission_codes": before })))
            .with_after(Some(json!({ "permission_codes": business_codes })))
            .with_meta(meta);
        write_log(&mut *tx, &log).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        self.get_role(id).await
    }

    // ---------------- 操作日志查询 ----------------

    pub async fn list_logs(
        &self,
        query: OperationLogQuery,
    ) -> Result<OperationLogListResponse, AppError> {
        let now = Utc::now();
        let cutoff = now - Duration::days(LOG_RETENTION_DAYS);
        let requested_from = parse_log_time(query.from.as_deref(), false)?;
        let requested_to = parse_log_time(query.to.as_deref(), true)?;
        let default_from = now - Duration::days(7);
        let effective_from = requested_from.unwrap_or(default_from).max(cutoff);
        let effective_to = requested_to.unwrap_or(now);
        let retention_notice = requested_from.is_some_and(|value| value < cutoff)
            || requested_to.is_some_and(|value| value < cutoff);
        let page = query.page.unwrap_or(1).max(1);
        let page_size = query.page_size.unwrap_or(20).clamp(1, 100);
        let result_filter: Option<i16> = match query.result.as_deref().map(str::trim) {
            None | Some("") => None,
            Some("1") | Some("success") | Some("true") | Some("成功") => Some(1),
            Some("0") | Some("fail") | Some("failed") | Some("failure") | Some("false")
            | Some("失败") => Some(0),
            Some(_) => {
                return Err(AppError::validation(
                    "result",
                    "结果筛选仅支持 1/0 或 success/fail",
                ));
            }
        };
        let actor_text = query
            .actor
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let actor_id = query.actor_id.or_else(|| {
            actor_text
                .as_deref()
                .and_then(|value| value.parse::<i64>().ok())
        });
        let actor_like = match (&actor_text, actor_id) {
            (Some(text), None) => Some(format!("%{}%", escape_like(text))),
            _ => None,
        };
        let module_filter = query
            .module
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let action_filter = query
            .action
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());

        let mut count_qb =
            QueryBuilder::<Postgres>::new("SELECT COUNT(*) FROM operation_log WHERE ");
        push_log_list_filters(
            &mut count_qb,
            LogListFilters {
                effective_from,
                effective_to,
                actor_id,
                actor_like: actor_like.as_deref(),
                module: module_filter.as_deref(),
                action: action_filter.as_deref(),
                result: result_filter,
            },
        );
        let total: i64 = count_qb
            .build_query_scalar()
            .fetch_one(&self.pool)
            .await
            .map_err(db_error)?;

        let mut list_qb = QueryBuilder::<Postgres>::new(LOG_LIST_SELECT);
        push_log_list_filters(
            &mut list_qb,
            LogListFilters {
                effective_from,
                effective_to,
                actor_id,
                actor_like: actor_like.as_deref(),
                module: module_filter.as_deref(),
                action: action_filter.as_deref(),
                result: result_filter,
            },
        );
        list_qb
            .push(" ORDER BY created_at DESC, id DESC LIMIT ")
            .push_bind(page_size as i64)
            .push(" OFFSET ")
            .push_bind(((page - 1) * page_size) as i64);
        let rows: Vec<LogListRow> = list_qb
            .build_query_as()
            .fetch_all(&self.pool)
            .await
            .map_err(db_error)?;

        let items = rows
            .into_iter()
            .map(|row| OperationLogItem {
                id: row.id,
                actor_id: row.actor_id,
                actor_name: row.actor_name,
                actor_role: row.actor_role,
                module: row.module,
                action: row.action,
                object_type: row.object_type,
                object_id: row.object_id,
                object_label: row.object_label,
                result: row.result,
                error_code: row.error_code,
                ip: row.ip,
                created_at: row.created_at,
            })
            .collect();
        Ok(OperationLogListResponse {
            items,
            total,
            page,
            page_size,
            retention_notice: retention_notice
                .then(|| "仅保留近 1 年日志，超期日志不返回".to_string()),
        })
    }

    pub async fn get_log(&self, id: i64) -> Result<OperationLogDetail, AppError> {
        let cutoff = Utc::now() - Duration::days(LOG_RETENTION_DAYS);
        let row: Option<LogRow> = sqlx::query_as(
            "SELECT id, actor_id, actor_name, actor_role, module, action, object_type, object_id, \
                object_label, before_json, after_json, result, error_code, request_id, \
                host(ip) AS ip, user_agent, created_at \
             FROM operation_log WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(db_error)?;
        let Some(row) = row else {
            return Err(AppError::not_found("LOG_NOT_FOUND", "操作日志不存在"));
        };
        if row.created_at < cutoff {
            return Err(AppError::not_found(
                "LOG_EXPIRED",
                "仅保留近 1 年日志，该记录已超期",
            ));
        }
        Ok(OperationLogDetail {
            id: row.id,
            actor_id: row.actor_id,
            actor_name: row.actor_name,
            actor_role: row.actor_role,
            module: row.module,
            action: row.action,
            object_type: row.object_type,
            object_id: row.object_id,
            object_label: row.object_label,
            before_json: row.before_json,
            after_json: row.after_json,
            result: row.result,
            error_code: row.error_code,
            request_id: row.request_id,
            ip: row.ip,
            user_agent: row.user_agent,
            created_at: row.created_at,
        })
    }
}

fn locked_error(locked_until: DateTime<Utc>, remaining_seconds: i64) -> AppError {
    AppError::locked("ACCOUNT_LOCKED", "账号已锁定，请稍后再试")
        .with_details(json!({
            "locked_until": locked_until,
            "remaining_seconds": remaining_seconds,
        }))
        .with_field("phone")
}

fn is_password_change_allowed_path(path: &str) -> bool {
    matches!(
        path,
        "/admin/auth/change-password" | "/admin/auth/self-reset" | "/admin/auth/logout"
    )
}

fn history_list(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn is_valid_role_code(code: &str) -> bool {
    let mut chars = code.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_lowercase() {
        return false;
    }
    let rest: Vec<char> = chars.collect();
    (2..=32).contains(&(rest.len() + 1))
        && rest
            .iter()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || *ch == '_')
}

const LOG_LIST_SELECT: &str =
    "SELECT id, actor_id, actor_name, actor_role, module, action, object_type, object_id, \
            object_label, result, error_code, host(ip) AS ip, created_at \
     FROM operation_log WHERE ";

// C 端 user_session 30 秒节流保留；后台 admin_session 已移除闲置判断与 touch。
pub(crate) const SESSION_LAST_SEEN_THROTTLE_SECS: i64 = 30;

pub(crate) fn session_last_seen_stale(last_seen_at: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    now - last_seen_at >= Duration::seconds(SESSION_LAST_SEEN_THROTTLE_SECS)
}

pub(crate) fn admin_session_expired(
    revoked_at: Option<DateTime<Utc>>,
    expires_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> bool {
    revoked_at.is_some() || now >= expires_at
}

pub(crate) struct LogListFilters<'q> {
    pub effective_from: DateTime<Utc>,
    pub effective_to: DateTime<Utc>,
    pub actor_id: Option<i64>,
    pub actor_like: Option<&'q str>,
    pub module: Option<&'q str>,
    pub action: Option<&'q str>,
    pub result: Option<i16>,
}

pub(crate) fn push_log_list_filters<'q>(
    qb: &mut QueryBuilder<'q, Postgres>,
    filters: LogListFilters<'q>,
) {
    qb.push("created_at >= ")
        .push_bind(filters.effective_from)
        .push(" AND created_at <= ")
        .push_bind(filters.effective_to);
    if let Some(actor_id) = filters.actor_id {
        qb.push(" AND actor_id = ").push_bind(actor_id);
    }
    if let Some(like) = filters.actor_like {
        qb.push(" AND (actor_name ILIKE ")
            .push_bind(like)
            .push(" ESCAPE '\\' OR actor_role ILIKE ")
            .push_bind(like)
            .push(" ESCAPE '\\')");
    }
    if let Some(module) = filters.module {
        qb.push(" AND module = ").push_bind(module);
    }
    if let Some(action) = filters.action {
        qb.push(" AND action = ").push_bind(action);
    }
    if let Some(result) = filters.result {
        qb.push(" AND result = ").push_bind(result);
    }
}

fn escape_like(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

fn parse_log_time(raw: Option<&str>, end_of_day: bool) -> Result<Option<DateTime<Utc>>, AppError> {
    let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if let Ok(parsed) = DateTime::parse_from_rfc3339(raw) {
        return Ok(Some(parsed.with_timezone(&Utc)));
    }
    if let Ok(date) = NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        let time = if end_of_day {
            date.and_hms_opt(23, 59, 59).unwrap()
        } else {
            date.and_hms_opt(0, 0, 0).unwrap()
        };
        return Ok(Some(Utc.from_utc_datetime(&time)));
    }
    Err(AppError::validation(
        "from",
        "时间格式需为 RFC3339 或 YYYY-MM-DD",
    ))
}

#[cfg(test)]
mod perf_batch1_settings_tests {
    use super::*;

    #[test]
    fn session_last_seen_stale_keeps_c_user_30s_boundary() {
        let now = Utc::now();
        assert!(session_last_seen_stale(now - Duration::seconds(30), now));
        assert!(session_last_seen_stale(now - Duration::seconds(31), now));
        assert!(session_last_seen_stale(
            now - Duration::seconds(30) - Duration::microseconds(1),
            now
        ));
        assert!(!session_last_seen_stale(
            now - Duration::seconds(29) - Duration::milliseconds(999),
            now
        ));
        assert!(!session_last_seen_stale(now, now));
        assert!(!session_last_seen_stale(now + Duration::seconds(5), now));
    }

    #[test]
    fn admin_session_expired_only_revoked_and_absolute_boundaries() {
        let now = Utc::now();
        assert!(admin_session_expired(None, now, now));
        assert!(admin_session_expired(
            None,
            now - Duration::milliseconds(1),
            now
        ));
        assert!(!admin_session_expired(
            None,
            now + Duration::milliseconds(1),
            now
        ));
        assert!(admin_session_expired(
            Some(now - Duration::hours(7)),
            now + Duration::hours(1),
            now
        ));
        // last_seen_at 不再参与判定（函数签名仅 3 参），C 端 30 秒节流函数独立保留
        assert!(!admin_session_expired(
            None,
            now + Duration::hours(8),
            now + Duration::hours(7) + Duration::minutes(59)
        ));
    }

    #[test]
    fn session_expired_messages_reasons_and_beijing_expiry_details() {
        let expires_at = Utc.with_ymd_and_hms(2027, 1, 2, 10, 0, 0).unwrap();
        for (reason, expected_message) in [
            ("absolute_expired", "登录状态已到期，请重新登录"),
            ("revoked", "登录状态已失效，请重新登录"),
            ("account_disabled", "登录状态已失效，请重新登录"),
        ] {
            let err = session_expired(reason, Some(expires_at));
            assert_eq!(err.kind, ErrorKind::Unauthorized);
            assert_eq!(err.code, "SESSION_EXPIRED");
            assert_eq!(err.message, expected_message);
            assert!(err.field.is_none());
            let details = err.details.unwrap();
            assert_eq!(details["reason"], json!(reason));
            assert_eq!(details["expires_at"], json!("2027-01-02T18:00:00+08:00"));
        }
    }

    #[test]
    fn perf_log_list_select_drops_four_wide_columns_only_in_list() {
        for dropped in ["before_json", "after_json", "request_id", "user_agent"] {
            assert!(
                !LOG_LIST_SELECT.contains(dropped),
                "list must not select {dropped}"
            );
        }
        assert!(LOG_LIST_SELECT.contains("host(ip) AS ip"));
        assert!(LOG_LIST_SELECT.contains("created_at"));
    }

    #[test]
    fn perf_log_list_filters_actor_id_and_like_all_combinations_strict_and() {
        let from = Utc::now() - Duration::days(7);
        let to = Utc::now();
        let like_str = "%张\\%%".to_string();
        let like = like_str.as_str();
        let expected_cases = [
            (
                None,
                None,
                "created_at >= $1 AND created_at <= $2".to_string(),
            ),
            (
                Some(7),
                None,
                "created_at >= $1 AND created_at <= $2 AND actor_id = $3".to_string(),
            ),
            (
                None,
                Some(like),
                "created_at >= $1 AND created_at <= $2 AND (actor_name ILIKE $3 ESCAPE '\\' OR actor_role ILIKE $4 ESCAPE '\\')"
                    .to_string(),
            ),
            (
                Some(7),
                Some(like),
                "created_at >= $1 AND created_at <= $2 AND actor_id = $3 AND (actor_name ILIKE $4 ESCAPE '\\' OR actor_role ILIKE $5 ESCAPE '\\')"
                    .to_string(),
            ),
        ];
        for (actor_id, actor_like, expected_where) in expected_cases {
            let mut count_qb =
                QueryBuilder::<Postgres>::new("SELECT COUNT(*) FROM operation_log WHERE ");
            push_log_list_filters(
                &mut count_qb,
                LogListFilters {
                    effective_from: from,
                    effective_to: to,
                    actor_id,
                    actor_like,
                    module: None,
                    action: None,
                    result: None,
                },
            );
            assert_eq!(
                count_qb.sql(),
                format!("SELECT COUNT(*) FROM operation_log WHERE {expected_where}")
            );

            let mut list_qb = QueryBuilder::<Postgres>::new(LOG_LIST_SELECT);
            push_log_list_filters(
                &mut list_qb,
                LogListFilters {
                    effective_from: from,
                    effective_to: to,
                    actor_id,
                    actor_like,
                    module: Some("order"),
                    action: None,
                    result: Some(1),
                },
            );
            list_qb
                .push(" ORDER BY created_at DESC, id DESC LIMIT ")
                .push_bind(20_i64)
                .push(" OFFSET ")
                .push_bind(0_i64);
            let where_part = count_qb
                .sql()
                .trim_start_matches("SELECT COUNT(*) FROM operation_log WHERE ");
            // 完整 SQL 校验：OR 被括号严格包裹，limit/offset 占位符连续递增且 ORDER BY 不受 OR 干扰
            let full = list_qb.sql();
            assert!(full.starts_with(LOG_LIST_SELECT));
            assert!(
                full.ends_with(" ORDER BY created_at DESC, id DESC LIMIT ")
                    || full.contains(" ORDER BY created_at DESC, id DESC LIMIT $")
            );
            if let Some((_, after_where)) = full.split_once(" FROM operation_log WHERE ") {
                assert!(after_where.contains(" AND module = $"));
                if actor_id.is_some() && actor_like.is_some() {
                    assert!(after_where.contains(" OR actor_role ILIKE "));
                    // OR 组右括号必须在下一个 AND 之前闭合
                    let or_pos = after_where.find(" OR actor_role ILIKE ").unwrap();
                    let close_pos = after_where[or_pos..].find(')').unwrap() + or_pos;
                    let module_pos = after_where.find(" AND module = ").unwrap();
                    assert!(close_pos < module_pos);
                }
            }
            assert!(!where_part.is_empty());
        }
    }
}
