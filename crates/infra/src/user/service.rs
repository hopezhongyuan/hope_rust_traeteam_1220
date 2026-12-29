//! 02 用户模块服务：微信登录/换绑、资料与头像、积分/余额账户与流水、后台管理、
//! 内部记账契约与超期流水归档。

use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use sqlx::{FromRow, PgConnection, PgPool};

use shop_domain::asset::{
    decode_image_dimensions, detect_image_mime, kind_from_ext, kind_from_object_key, ImageSniff,
    OssError, OssGateway, DECODE_PREFIX_BYTES,
};
use shop_domain::product::{AppError, ErrorKind};
use shop_domain::settings::{mask_phone, sanitize_log_value, RequestMeta};
use shop_domain::user::*;

use crate::settings::crypto::{
    decrypt_phone, encrypt_phone, generate_token, hash_phone, hash_token, phone_key_from_env,
    sha256_hex,
};
use crate::settings::service::session_last_seen_stale;

const PROFILE_SELECT: &str = "SELECT u.user_no, u.nickname, u.avatar_url, u.phone_masked, \
    u.level_value, u.level_name, u.status, u.version, u.registered_at, u.last_login_at, \
    COALESCE(pa.balance, 0) AS points_balance, COALESCE(pa.total_earned, 0) AS total_earned, \
    COALESCE(pa.total_spent, 0) AS total_spent, COALESCE(ba.balance_cents, 0) AS balance_cents \
    FROM \"user\" u \
    LEFT JOIN point_account pa ON pa.user_id = u.id \
    LEFT JOIN balance_account ba ON ba.user_id = u.id";

#[derive(Debug, FromRow)]
struct ExistingPhoneUserRow {
    id: i64,
    status: i16,
    phone_masked: String,
}

#[derive(Debug, FromRow)]
struct ProfileUpdateUserRow {
    nickname: String,
    avatar_url: String,
    status: i16,
    version: i32,
}

#[derive(Debug, FromRow)]
struct ProfileRow {
    user_no: String,
    nickname: String,
    avatar_url: String,
    phone_masked: String,
    level_value: i16,
    level_name: String,
    status: i16,
    version: i32,
    registered_at: DateTime<Utc>,
    last_login_at: Option<DateTime<Utc>>,
    points_balance: i32,
    total_earned: i32,
    total_spent: i32,
    balance_cents: i64,
}

impl ProfileRow {
    fn into_profile(self) -> MpUserProfile {
        let avatar_default = avatar_is_default(&self.avatar_url);
        let completed = profile_completed(&self.nickname, &self.avatar_url);
        MpUserProfile {
            user_no: self.user_no,
            nickname: self.nickname,
            avatar_url: self.avatar_url,
            avatar_is_default: avatar_default,
            phone_masked: self.phone_masked,
            level_value: self.level_value,
            level_name: self.level_name,
            status: self.status,
            points: PointAccountView {
                balance: self.points_balance as i64,
                total_earned: self.total_earned as i64,
                total_spent: self.total_spent as i64,
            },
            balance: BalanceAccountView {
                balance_cents: self.balance_cents,
                balance_yuan: format_yuan(self.balance_cents),
            },
            profile_completed: completed,
            need_profile: !completed,
            version: self.version,
            registered_at: self.registered_at,
            last_login_at: self.last_login_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct AdminUserListRow {
    id: i64,
    user_no: String,
    nickname: String,
    avatar_url: String,
    phone_cipher: String,
    phone_masked: String,
    level_value: i16,
    level_name: String,
    status: i16,
    points_balance: i32,
    balance_cents: i64,
    wechat_bound: bool,
    disabled_reason: Option<String>,
    registered_at: DateTime<Utc>,
    last_login_at: Option<DateTime<Utc>>,
}

impl AdminUserListRow {
    fn into_item(self) -> AdminUserItem {
        let avatar_url = synced_avatar_url(&self.avatar_url);
        AdminUserItem {
            id: self.id,
            user_no: self.user_no,
            avatar_is_default: avatar_url.is_empty(),
            nickname: self.nickname,
            avatar_url,
            phone_masked: self.phone_masked,
            level_value: self.level_value,
            level_name: self.level_name,
            status: self.status,
            points_balance: self.points_balance as i64,
            balance_cents: self.balance_cents,
            balance_yuan: format_yuan(self.balance_cents),
            wechat_bound: self.wechat_bound,
            disabled_reason: self.disabled_reason,
            registered_at: self.registered_at,
            last_login_at: self.last_login_at,
            tags: Vec::new(),
        }
    }
}

#[derive(Debug, FromRow)]
struct AdminUserDetailRow {
    id: i64,
    user_no: String,
    nickname: String,
    avatar_url: String,
    phone_cipher: String,
    phone_masked: String,
    level_value: i16,
    level_name: String,
    status: i16,
    registered_at: DateTime<Utc>,
    last_login_at: Option<DateTime<Utc>>,
    disabled_at: Option<DateTime<Utc>>,
    disabled_by: Option<i64>,
    disabled_reason: Option<String>,
    version: i32,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    points_balance: i32,
    total_earned: i32,
    total_spent: i32,
    balance_cents: i64,
    wechat_bound: bool,
    disabled_by_name: Option<String>,
}

#[derive(Debug, FromRow)]
struct IdentityRow {
    id: i64,
    provider: String,
    openid: String,
    unionid: Option<String>,
    bound_at: DateTime<Utc>,
    unbound_at: Option<DateTime<Utc>>,
}

#[derive(Debug, FromRow)]
struct StatusLogRow {
    id: i64,
    user_id: i64,
    action: String,
    reason: Option<String>,
    operator_id: Option<i64>,
    operator_name: String,
    before_status: Option<i16>,
    after_status: Option<i16>,
    created_at: DateTime<Utc>,
}

impl StatusLogRow {
    fn into_view(self) -> UserStatusLogView {
        UserStatusLogView {
            id: self.id,
            user_id: self.user_id,
            action: self.action,
            reason: self.reason,
            operator_id: self.operator_id,
            operator_name: self.operator_name,
            before_status: self.before_status,
            after_status: self.after_status,
            created_at: self.created_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct PointLedgerRow {
    id: i64,
    user_id: i64,
    biz_type: String,
    change_amount: i32,
    balance_after: i32,
    biz_id: String,
    idempotency_key: String,
    remark: Option<String>,
    created_at: DateTime<Utc>,
}

impl PointLedgerRow {
    fn into_item(self) -> PointLedgerItem {
        PointLedgerItem {
            id: self.id,
            user_id: self.user_id,
            biz_type: self.biz_type,
            change_amount: self.change_amount as i64,
            balance_after: self.balance_after as i64,
            biz_id: self.biz_id,
            idempotency_key: self.idempotency_key,
            remark: self.remark,
            created_at: self.created_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct BalanceLedgerRow {
    id: i64,
    user_id: i64,
    biz_type: String,
    change_cents: i64,
    balance_after_cents: i64,
    biz_id: String,
    idempotency_key: String,
    remark: Option<String>,
    created_at: DateTime<Utc>,
}

impl BalanceLedgerRow {
    fn into_item(self) -> BalanceLedgerItem {
        BalanceLedgerItem {
            id: self.id,
            user_id: self.user_id,
            biz_type: self.biz_type,
            change_cents: self.change_cents,
            balance_after_cents: self.balance_after_cents,
            biz_id: self.biz_id,
            idempotency_key: self.idempotency_key,
            remark: self.remark,
            created_at: self.created_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct PointAccountRow {
    balance: i32,
    total_earned: i32,
    total_spent: i32,
}

impl PointAccountRow {
    fn view(&self) -> PointAccountView {
        PointAccountView {
            balance: self.balance as i64,
            total_earned: self.total_earned as i64,
            total_spent: self.total_spent as i64,
        }
    }
}

#[derive(Debug, FromRow)]
struct BalanceAccountRow {
    balance_cents: i64,
}

impl BalanceAccountRow {
    fn view(&self) -> BalanceAccountView {
        BalanceAccountView {
            balance_cents: self.balance_cents,
            balance_yuan: format_yuan(self.balance_cents),
        }
    }
}

#[derive(Debug, FromRow)]
struct UserSessionRow {
    session_id: i64,
    user_id: i64,
    user_no: String,
    status: i16,
    expires_at: DateTime<Utc>,
    revoked_at: Option<DateTime<Utc>>,
    #[sqlx(default)]
    last_seen_at: DateTime<Utc>,
}

struct OpLog {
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
    request_id: String,
    ip: Option<String>,
    user_agent: Option<String>,
}

impl OpLog {
    fn admin(actor: &AdminActor, action: &'static str, object_type: &'static str) -> Self {
        Self {
            actor_id: Some(actor.operator_id),
            actor_name: actor.operator_name.clone(),
            actor_role: actor.role_name.clone(),
            module: "user",
            action,
            object_type,
            object_id: None,
            object_label: None,
            before: None,
            after: None,
            result: 1,
            error_code: None,
            request_id: String::new(),
            ip: None,
            user_agent: None,
        }
    }

    fn with_object(mut self, id: Option<String>, label: Option<String>) -> Self {
        self.object_id = id.map(|value| truncate_chars(&value, 64));
        self.object_label = label.map(|value| truncate_chars(&value, 80));
        self
    }

    fn with_before(mut self, before: Option<Value>) -> Self {
        self.before = before;
        self
    }

    fn with_after(mut self, after: Option<Value>) -> Self {
        self.after = after;
        self
    }

    fn with_result(mut self, result: i16, error_code: Option<&'static str>) -> Self {
        self.result = result;
        self.error_code = error_code;
        self
    }

    fn with_meta(mut self, meta: &RequestMeta) -> Self {
        self.request_id = truncate_chars(&meta.request_id, 40);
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

pub struct UserService {
    pool: PgPool,
    oss: Arc<dyn OssGateway>,
    wechat: Arc<dyn WechatGateway>,
    phone_key: [u8; 32],
}

impl UserService {
    pub fn new(pool: PgPool, oss: Arc<dyn OssGateway>, wechat: Arc<dyn WechatGateway>) -> Self {
        Self {
            pool,
            oss,
            wechat,
            phone_key: phone_key_from_env(),
        }
    }

    pub fn new_with_phone_key(
        pool: PgPool,
        oss: Arc<dyn OssGateway>,
        wechat: Arc<dyn WechatGateway>,
        phone_key: [u8; 32],
    ) -> Self {
        Self {
            pool,
            oss,
            wechat,
            phone_key,
        }
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    pub async fn user_id_by_user_no(&self, user_no: &str) -> Option<i64> {
        sqlx::query_scalar::<_, i64>("SELECT id FROM \"user\" WHERE user_no = $1")
            .bind(user_no)
            .fetch_optional(&self.pool)
            .await
            .ok()
            .flatten()
    }

    // ---------------- C 端鉴权 ----------------

    pub async fn authenticate_session(&self, token: &str) -> Result<MpSessionUser, AppError> {
        let token = token.trim();
        if token.is_empty() {
            return Err(unauthorized());
        }
        let token_hash = hash_token(token);
        let now = Utc::now();
        let row: Option<UserSessionRow> = sqlx::query_as(
            "SELECT s.id AS session_id, s.user_id, u.user_no, u.status, s.expires_at, s.last_seen_at, \
                    s.revoked_at \
             FROM user_session s JOIN \"user\" u ON u.id = s.user_id WHERE s.token_hash = $1",
        )
        .bind(&token_hash)
        .fetch_optional(&self.pool)
        .await
        .map_err(db_error)?;
        let Some(row) = row else {
            return Err(unauthorized());
        };
        if row.status != USER_STATUS_NORMAL {
            return Err(account_disabled());
        }
        if user_session_expired(row.revoked_at, row.expires_at, now) {
            return Err(session_expired());
        }
        if session_last_seen_stale(row.last_seen_at, now) {
            sqlx::query(USER_SESSION_TOUCH_SQL)
                .bind(row.session_id)
                .bind(now)
                .execute(&self.pool)
                .await
                .map_err(db_error)?;
        }
        Ok(MpSessionUser {
            user_id: row.user_id,
            user_no: row.user_no,
            session_id: row.session_id,
        })
    }

    pub async fn mp_refresh(
        &self,
        token: &str,
        meta: &RequestMeta,
    ) -> Result<MpRefreshResponse, AppError> {
        let token = token.trim();
        if token.is_empty() {
            return Err(unauthorized());
        }
        let token_hash = hash_token(token);
        let now = Utc::now();
        let row: Option<UserSessionRow> = sqlx::query_as(
            "SELECT s.id AS session_id, s.user_id, u.user_no, u.status, s.expires_at, s.revoked_at \
             FROM user_session s JOIN \"user\" u ON u.id = s.user_id WHERE s.token_hash = $1",
        )
        .bind(&token_hash)
        .fetch_optional(&self.pool)
        .await
        .map_err(db_error)?;
        let Some(row) = row else {
            return Err(unauthorized());
        };
        if row.status != USER_STATUS_NORMAL {
            return Err(account_disabled());
        }
        if row.revoked_at.is_some() || now >= row.expires_at {
            return Err(session_expired());
        }
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        sqlx::query("UPDATE user_session SET revoked_at = $2, last_seen_at = $2 WHERE id = $1")
            .bind(row.session_id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        let (new_token, expires_at) = insert_session(&mut tx, row.user_id, now, meta).await?;
        sqlx::query("UPDATE \"user\" SET last_login_at = $2, updated_at = $2 WHERE id = $1")
            .bind(row.user_id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        let user = self.mp_profile(row.user_id).await?;
        Ok(MpRefreshResponse {
            token: new_token,
            expires_at,
            user,
        })
    }

    pub async fn mp_logout(&self, session_id: i64) -> Result<LogoutResponse, AppError> {
        let now = Utc::now();
        sqlx::query("UPDATE user_session SET revoked_at = $2 WHERE id = $1 AND revoked_at IS NULL")
            .bind(session_id)
            .bind(now)
            .execute(&self.pool)
            .await
            .map_err(db_error)?;
        Ok(LogoutResponse { logged_out: true })
    }

    // ---------------- 微信登录 / 手机号绑定 / 换绑 ----------------

    pub async fn mp_login(
        &self,
        req: MpLoginRequest,
        meta: &RequestMeta,
    ) -> Result<MpLoginResponse, AppError> {
        // 06 条款模块：未勾选用户协议/隐私政策直接拒绝（403 TERMS_NOT_ACCEPTED），不建立登录态。
        let current_terms = crate::decoration::load_current_terms_meta(&self.pool)
            .await
            .unwrap_or_default();
        if !req.agreed_terms || !req.agreed_privacy {
            let mut missing = Vec::new();
            if !req.agreed_terms {
                missing.push("agreement");
            }
            if !req.agreed_privacy {
                missing.push("privacy");
            }
            let field = if !req.agreed_terms {
                "agreed_terms"
            } else {
                "agreed_privacy"
            };
            return Err(AppError::new(
                ErrorKind::Forbidden,
                "TERMS_NOT_ACCEPTED",
                "请先阅读并同意用户协议与隐私政策",
            )
            .with_field(field)
            .with_details(json!({
                "missing": missing,
                "agreement_version": current_terms.agreement_version_no,
                "privacy_version_no": current_terms.privacy_version_no,
            })));
        }
        let agreement_version = validate_agreements(
            req.agreed_terms,
            req.agreed_privacy,
            req.agreement_version.as_deref(),
        )?;
        let code = req.code.trim();
        if code.is_empty() {
            return Err(code_invalid());
        }
        let identity = self
            .wechat
            .exchange_login_code(code)
            .await
            .map_err(map_wechat_error)?;
        let code_used_at = Utc::now();
        self.record_code_usage("login", code, code_used_at).await?;

        let active: Option<(i64, i16, String)> = sqlx::query_as(
            "SELECT i.user_id, u.status, u.user_no FROM user_identity i \
             JOIN \"user\" u ON u.id = i.user_id WHERE i.openid = $1 AND i.unbound_at IS NULL",
        )
        .bind(&identity.openid)
        .fetch_optional(&self.pool)
        .await
        .map_err(db_error)?;
        if let Some((user_id, status, _user_no)) = active {
            if status != USER_STATUS_NORMAL {
                return Err(account_disabled());
            }
            let now = Utc::now();
            let mut tx = self.pool.begin().await.map_err(db_error)?;
            if let Some(unionid) = identity.unionid.as_deref() {
                sqlx::query(
                    "UPDATE user_identity SET unionid = COALESCE(unionid, $2), updated_at = $3 \
                     WHERE openid = $1 AND unbound_at IS NULL",
                )
                .bind(&identity.openid)
                .bind(unionid)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
            }
            sqlx::query("UPDATE \"user\" SET last_login_at = $2, updated_at = $2 WHERE id = $1")
                .bind(user_id)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
            let (token, expires_at) = insert_session(&mut tx, user_id, now, meta).await?;
            let reason = login_reason(agreement_version.as_deref());
            write_status_log(
                &mut tx,
                user_id,
                "login",
                Some(&reason),
                None,
                "system",
                None,
                Some(USER_STATUS_NORMAL),
                now,
            )
            .await?;
            tx.commit().await.map_err(db_error)?;
            let user = self.mp_profile(user_id).await?;
            let pending_terms =
                crate::decoration::apply_login_terms(&self.pool, user_id, meta, now)
                    .await
                    .unwrap_or_default();
            return Ok(MpLoginResponse {
                status: "authenticated".to_string(),
                token: Some(token),
                expires_at: Some(expires_at),
                is_new_user: false,
                user: Some(user),
                terms_required: !pending_terms.is_empty(),
                pending_terms,
            });
        }

        let Some(phone_code) = req
            .phone_code
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            return Ok(MpLoginResponse {
                status: "phone_required".to_string(),
                token: None,
                expires_at: None,
                is_new_user: false,
                user: None,
                terms_required: false,
                pending_terms: Vec::new(),
            });
        };
        let phone = self
            .wechat
            .resolve_phone(phone_code)
            .await
            .map_err(map_wechat_error)?;
        let phone = phone.trim().to_string();
        if !is_valid_wechat_phone(&phone) {
            return Err(phone_auth_failed());
        }
        self.record_code_usage("phone", phone_code, Utc::now())
            .await?;
        let phone_hash = hash_phone(&phone);
        let phone_cipher = encrypt_phone(&phone, &self.phone_key)?;
        let phone_masked = mask_phone(&phone);
        let now = Utc::now();

        let mut tx = self.pool.begin().await.map_err(db_error)?;
        // 同一手机号串行化，避免并发首次登录创建两个主账号。
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1)::bigint)")
            .bind(&phone_hash)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        let existing: Option<ExistingPhoneUserRow> = sqlx::query_as(
            "SELECT id, status, phone_masked FROM \"user\" WHERE phone_hash = $1 FOR UPDATE",
        )
        .bind(&phone_hash)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;

        let identity_openid = identity.openid.as_str();
        let identity_unionid = identity.unionid.as_deref();
        let (user_id, is_new_user) = if let Some(user) = existing {
            if user.status != USER_STATUS_NORMAL {
                return Err(account_disabled());
            }
            let openid_row: Option<(i64, i64)> = sqlx::query_as(
                "SELECT id, user_id FROM user_identity WHERE openid = $1 FOR UPDATE",
            )
            .bind(identity_openid)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?;
            if let Some((_id, bound_user_id)) = openid_row {
                if bound_user_id != user.id {
                    return Err(openid_bound_other());
                }
            }
            let active_rows: Vec<(i64, String)> = sqlx::query_as(
                "SELECT id, openid FROM user_identity \
                 WHERE user_id = $1 AND provider = 'wechat' AND unbound_at IS NULL FOR UPDATE",
            )
            .bind(user.id)
            .fetch_all(&mut *tx)
            .await
            .map_err(db_error)?;
            let same_openid_active = active_rows
                .iter()
                .any(|(_, openid)| openid == identity_openid);
            let other_active: Vec<String> = active_rows
                .into_iter()
                .filter(|(_, openid)| openid != identity_openid)
                .map(|(_, openid)| openid)
                .collect();
            if !same_openid_active {
                if !other_active.is_empty() {
                    if !req.confirm_rebind {
                        tx.rollback().await.ok();
                        return Err(AppError::conflict(
                            "PHONE_BOUND_OTHER",
                            "该手机号已绑定其他微信，是否换绑",
                        )
                        .with_details(json!({
                            "phone_masked": user.phone_masked,
                            "rebind_required": true
                        })));
                    }
                    sqlx::query(
                        "UPDATE user_identity SET unbound_at = $2, updated_at = $2 \
                         WHERE user_id = $1 AND provider = 'wechat' AND unbound_at IS NULL",
                    )
                    .bind(user.id)
                    .bind(now)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_error)?;
                    sqlx::query(
                        "UPDATE user_session SET revoked_at = $2 \
                         WHERE user_id = $1 AND revoked_at IS NULL",
                    )
                    .bind(user.id)
                    .bind(now)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_error)?;
                    bind_identity(&mut tx, user.id, identity_openid, identity_unionid, now).await?;
                    let old_masked: Vec<String> = other_active
                        .iter()
                        .map(|openid| mask_openid(openid))
                        .collect();
                    let reason = truncate_chars(
                        &format!(
                            "换绑微信：旧 {} 解绑，新 {} 绑定",
                            old_masked.join("、"),
                            mask_openid(identity_openid)
                        ),
                        100,
                    );
                    write_status_log(
                        &mut tx,
                        user.id,
                        "rebind",
                        Some(&reason),
                        None,
                        "system",
                        Some(user.status),
                        Some(user.status),
                        now,
                    )
                    .await?;
                } else {
                    bind_identity(&mut tx, user.id, identity_openid, identity_unionid, now).await?;
                    let reason = truncate_chars(
                        &format!("绑定新微信：{}", mask_openid(identity_openid)),
                        100,
                    );
                    write_status_log(
                        &mut tx,
                        user.id,
                        "rebind",
                        Some(&reason),
                        None,
                        "system",
                        Some(user.status),
                        Some(user.status),
                        now,
                    )
                    .await?;
                }
                sqlx::query(
                    "UPDATE \"user\" SET version = version + 1, updated_at = $2 WHERE id = $1",
                )
                .bind(user.id)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
            }
            (user.id, false)
        } else {
            let level: (i16, String) = sqlx::query_as(
                "SELECT level_value, level_name FROM user_level \
                 WHERE level_value = $1 AND status = 1",
            )
            .bind(DEFAULT_LEVEL_VALUE)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?
            .unwrap_or((DEFAULT_LEVEL_VALUE, DEFAULT_LEVEL_NAME.to_string()));
            let user_no: String =
                sqlx::query_scalar("SELECT 'U' || lpad(nextval('user_no_seq')::text, 6, '0')")
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(db_error)?;
            let user_id: i64 = sqlx::query_scalar(
                "INSERT INTO \"user\" \
                 (user_no, nickname, avatar_url, phone_cipher, phone_hash, phone_masked, \
                  level_value, level_name, status, registered_at, last_login_at, version, \
                  created_at, updated_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 1, $9, $9, 0, $9, $9) RETURNING id",
            )
            .bind(&user_no)
            .bind(DEFAULT_NICKNAME)
            .bind(DEFAULT_AVATAR_URL)
            .bind(&phone_cipher)
            .bind(&phone_hash)
            .bind(&phone_masked)
            .bind(level.0)
            .bind(&level.1)
            .bind(now)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_error)?;
            sqlx::query("INSERT INTO point_account (user_id) VALUES ($1)")
                .bind(user_id)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
            sqlx::query("INSERT INTO balance_account (user_id) VALUES ($1)")
                .bind(user_id)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
            bind_identity(&mut tx, user_id, identity_openid, identity_unionid, now).await?;
            (user_id, true)
        };

        sqlx::query("UPDATE \"user\" SET last_login_at = $2, updated_at = $2 WHERE id = $1")
            .bind(user_id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        let (token, expires_at) = insert_session(&mut tx, user_id, now, meta).await?;
        let reason = login_reason(agreement_version.as_deref());
        write_status_log(
            &mut tx,
            user_id,
            "login",
            Some(&reason),
            None,
            "system",
            if is_new_user {
                None
            } else {
                Some(USER_STATUS_NORMAL)
            },
            Some(USER_STATUS_NORMAL),
            now,
        )
        .await?;
        tx.commit().await.map_err(db_error)?;
        let user = self.mp_profile(user_id).await?;
        let pending_terms = crate::decoration::apply_login_terms(&self.pool, user_id, meta, now)
            .await
            .unwrap_or_default();
        Ok(MpLoginResponse {
            status: "authenticated".to_string(),
            token: Some(token),
            expires_at: Some(expires_at),
            is_new_user,
            user: Some(user),
            terms_required: !pending_terms.is_empty(),
            pending_terms,
        })
    }

    async fn record_code_usage(
        &self,
        purpose: &str,
        code: &str,
        now: DateTime<Utc>,
    ) -> Result<(), AppError> {
        let code_hash = sha256_hex(&format!("{purpose}:{}", code.trim()));
        let inserted: Option<String> = sqlx::query_scalar(
            "INSERT INTO wechat_code_usage (code_hash, purpose, used_at, expires_at) \
             VALUES ($1, $2, $3, $4) ON CONFLICT (code_hash) DO NOTHING RETURNING code_hash",
        )
        .bind(&code_hash)
        .bind(purpose)
        .bind(now)
        .bind(now + Duration::minutes(CODE_TTL_MINUTES))
        .fetch_optional(&self.pool)
        .await
        .map_err(db_error)?;
        if inserted.is_none() {
            return Err(code_invalid());
        }
        Ok(())
    }

    // ---------------- 小程序个人中心 / 资料 / 头像 ----------------

    pub async fn mp_profile(&self, user_id: i64) -> Result<MpUserProfile, AppError> {
        let row: Option<ProfileRow> = sqlx::query_as(&format!("{PROFILE_SELECT} WHERE u.id = $1"))
            .bind(user_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(db_error)?;
        let Some(row) = row else {
            return Err(user_not_found());
        };
        Ok(row.into_profile())
    }

    pub async fn mp_avatar_ticket(
        &self,
        user_id: i64,
        req: AvatarTicketRequest,
    ) -> Result<AvatarTicketResponse, AppError> {
        let meta = validate_avatar_upload_meta(&req.filename, req.size_bytes, req.mime.as_deref())?;
        if !self.oss.is_configured() {
            return Err(AppError::service_unavailable(
                "OSS_NOT_CONFIGURED",
                "OSS 未配置，无法上传头像",
            ));
        }
        let expires_at = Utc::now() + Duration::seconds(AVATAR_TICKET_TTL_SECS);
        let token = generate_token();
        let object_key = format!(
            "{AVATAR_OBJECT_PREFIX}/{user_id}/{}.{}",
            &token[..24],
            meta.ext
        );
        let ticket = self
            .oss
            .presign_post(&object_key, meta.mime, expires_at)
            .await
            .map_err(map_oss_error)?;
        Ok(AvatarTicketResponse {
            object_key,
            upload_url: ticket.upload_url,
            headers: ticket.headers,
            expires_at: ticket.expires_at,
        })
    }

    pub async fn mp_update_profile(
        &self,
        user_id: i64,
        req: MpProfileUpdateRequest,
    ) -> Result<MpUserProfile, AppError> {
        if req.avatar_url.is_some() {
            return Err(AppError::bad_request(
                "AVATAR_URL_NOT_ALLOWED",
                "头像须先直传 OSS 并提交 object_key，不保存微信临时链接",
            )
            .with_field("avatar_url"));
        }
        let new_nickname = match req.nickname.as_deref() {
            Some(raw) => Some(validate_nickname(raw)?),
            None => None,
        };
        let new_avatar_url = if let Some(key) = req.avatar_object_key.as_deref() {
            let key = key.trim();
            validate_avatar_object_key(user_id, key)?;
            self.verify_avatar_object(key).await?;
            Some(self.oss.public_url(key))
        } else {
            None
        };

        let now = Utc::now();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let user: Option<ProfileUpdateUserRow> = sqlx::query_as(
            "SELECT nickname, avatar_url, status, version FROM \"user\" WHERE id = $1 FOR UPDATE",
        )
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        let Some(user) = user else {
            return Err(user_not_found());
        };
        let desired_nickname = new_nickname.unwrap_or_else(|| user.nickname.clone());
        let desired_avatar = new_avatar_url.unwrap_or_else(|| user.avatar_url.clone());
        let unchanged = desired_nickname == user.nickname && desired_avatar == user.avatar_url;
        if let Some(version) = req.version {
            if version != user.version {
                if unchanged {
                    drop(tx);
                    return self.mp_profile(user_id).await;
                }
                return Err(
                    AppError::conflict("VERSION_CONFLICT", "资料已被修改，请刷新后重试")
                        .with_field("version"),
                );
            }
        }
        if unchanged {
            drop(tx);
            return self.mp_profile(user_id).await;
        }
        let mut changed_fields = Vec::new();
        if desired_nickname != user.nickname {
            changed_fields.push("昵称");
        }
        if desired_avatar != user.avatar_url {
            changed_fields.push("头像");
        }
        sqlx::query(
            "UPDATE \"user\" SET nickname = $2, avatar_url = $3, version = version + 1, \
             updated_at = $4 WHERE id = $1",
        )
        .bind(user_id)
        .bind(&desired_nickname)
        .bind(&desired_avatar)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        let reason = format!("修改资料：{}", changed_fields.join("、"));
        write_status_log(
            &mut tx,
            user_id,
            "profile_update",
            Some(&reason),
            None,
            "system",
            Some(user.status),
            Some(user.status),
            now,
        )
        .await?;
        tx.commit().await.map_err(db_error)?;
        self.mp_profile(user_id).await
    }

    async fn verify_avatar_object(&self, object_key: &str) -> Result<(), AppError> {
        if !self.oss.is_configured() {
            return Err(AppError::service_unavailable(
                "OSS_NOT_CONFIGURED",
                "OSS 未配置，无法保存头像",
            ));
        }
        let head = match self.oss.head_object(object_key).await {
            Ok(Some(head)) => head,
            Ok(None) => {
                return Err(AppError::bad_request(
                    "AVATAR_OBJECT_MISSING",
                    "OSS 中未找到已上传头像",
                ));
            }
            Err(err) => return Err(map_oss_error(err)),
        };
        if head.content_length == 0 {
            return Err(AppError::bad_request(
                "AVATAR_OBJECT_MISSING",
                "头像文件为空",
            ));
        }
        if head.content_length > MAX_AVATAR_BYTES {
            return Err(AppError::payload_too_large(
                "AVATAR_TOO_LARGE",
                "头像不能超过 2MB",
            ));
        }
        let prefix = match self.oss.read_prefix(object_key, DECODE_PREFIX_BYTES).await {
            Ok(Some(prefix)) => prefix,
            Ok(None) => {
                return Err(AppError::bad_request(
                    "AVATAR_OBJECT_MISSING",
                    "OSS 中未找到已上传头像",
                ));
            }
            Err(err) => return Err(map_oss_error(err)),
        };
        let sniff_kind = match detect_image_mime(&prefix) {
            ImageSniff::Jpeg => kind_from_ext("jpg"),
            ImageSniff::Png => kind_from_ext("png"),
            ImageSniff::Webp => kind_from_ext("webp"),
            _ => None,
        }
        .ok_or_else(|| {
            AppError::unsupported_media_type(
                "AVATAR_TYPE_UNSUPPORTED",
                "头像仅支持 jpg / png / webp 图片",
            )
        })?;
        let key_kind = kind_from_object_key(object_key).ok_or_else(|| {
            AppError::unsupported_media_type(
                "AVATAR_TYPE_UNSUPPORTED",
                "头像仅支持 jpg / png / webp 图片",
            )
        })?;
        if key_kind.mime != sniff_kind.mime {
            return Err(AppError::unsupported_media_type(
                "AVATAR_MIME_MISMATCH",
                "头像文件内容与扩展名不一致",
            ));
        }
        if let Some(content_type) = head
            .content_type
            .as_deref()
            .map(shop_domain::asset::normalize_mime)
            .filter(|value| !value.is_empty())
        {
            if content_type != sniff_kind.mime {
                return Err(AppError::unsupported_media_type(
                    "AVATAR_MIME_MISMATCH",
                    "头像文件内容与 Content-Type 不一致",
                ));
            }
        }
        let (width, height) = decode_image_dimensions(sniff_kind, &prefix).ok_or_else(|| {
            AppError::unsupported_media_type("AVATAR_TYPE_UNSUPPORTED", "无法解析头像图片尺寸")
        })?;
        if width != height {
            return Err(
                AppError::bad_request("AVATAR_NOT_SQUARE", "头像须为 1:1 正方形")
                    .with_field("avatar_object_key"),
            );
        }
        Ok(())
    }

    // ---------------- 流水分页 ----------------

    pub async fn mp_point_ledger(
        &self,
        user_id: i64,
        query: LedgerQuery,
    ) -> Result<PointLedgerListResponse, AppError> {
        self.load_point_ledger(user_id, query).await
    }

    pub async fn mp_balance_ledger(
        &self,
        user_id: i64,
        query: LedgerQuery,
    ) -> Result<BalanceLedgerListResponse, AppError> {
        self.load_balance_ledger(user_id, query).await
    }

    async fn load_point_ledger(
        &self,
        user_id: i64,
        query: LedgerQuery,
    ) -> Result<PointLedgerListResponse, AppError> {
        self.ensure_user_exists(user_id).await?;
        let (page, page_size) = normalize_ledger_page(&query);
        let biz_type = normalized_biz_type(&query);
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM point_ledger \
             WHERE user_id = $1 AND ($2::text IS NULL OR biz_type = $2)",
        )
        .bind(user_id)
        .bind(&biz_type)
        .fetch_one(&self.pool)
        .await
        .map_err(db_error)?;
        let offset = (page as i64 - 1) * page_size as i64;
        let rows: Vec<PointLedgerRow> = sqlx::query_as(
            "SELECT id, user_id, biz_type, change_amount, balance_after, biz_id, \
             idempotency_key, remark, created_at FROM point_ledger \
             WHERE user_id = $1 AND ($2::text IS NULL OR biz_type = $2) \
             ORDER BY id DESC LIMIT $3 OFFSET $4",
        )
        .bind(user_id)
        .bind(&biz_type)
        .bind(page_size as i64)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(db_error)?;
        let account = self.fetch_point_account_view(user_id).await?;
        let items: Vec<PointLedgerItem> = rows.into_iter().map(PointLedgerRow::into_item).collect();
        let has_more = offset + (items.len() as i64) < total;
        Ok(PointLedgerListResponse {
            items,
            total,
            page,
            page_size,
            has_more,
            account,
        })
    }

    async fn load_balance_ledger(
        &self,
        user_id: i64,
        query: LedgerQuery,
    ) -> Result<BalanceLedgerListResponse, AppError> {
        self.ensure_user_exists(user_id).await?;
        let (page, page_size) = normalize_ledger_page(&query);
        let biz_type = normalized_biz_type(&query);
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM balance_ledger \
             WHERE user_id = $1 AND ($2::text IS NULL OR biz_type = $2)",
        )
        .bind(user_id)
        .bind(&biz_type)
        .fetch_one(&self.pool)
        .await
        .map_err(db_error)?;
        let offset = (page as i64 - 1) * page_size as i64;
        let rows: Vec<BalanceLedgerRow> = sqlx::query_as(
            "SELECT id, user_id, biz_type, change_cents, balance_after_cents, biz_id, \
             idempotency_key, remark, created_at FROM balance_ledger \
             WHERE user_id = $1 AND ($2::text IS NULL OR biz_type = $2) \
             ORDER BY id DESC LIMIT $3 OFFSET $4",
        )
        .bind(user_id)
        .bind(&biz_type)
        .bind(page_size as i64)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(db_error)?;
        let account = self.fetch_balance_account_view(user_id).await?;
        let items: Vec<BalanceLedgerItem> =
            rows.into_iter().map(BalanceLedgerRow::into_item).collect();
        let has_more = offset + (items.len() as i64) < total;
        Ok(BalanceLedgerListResponse {
            items,
            total,
            page,
            page_size,
            has_more,
            account,
        })
    }

    // ---------------- 后台用户管理 ----------------

    pub async fn admin_list_users(
        &self,
        actor: &AdminActor,
        query: AdminUserListQuery,
    ) -> Result<AdminUserListResponse, AppError> {
        if !actor.can_read {
            return Err(AppError::forbidden());
        }
        let page = query.page.unwrap_or(1).max(1);
        let page_size = query.page_size.unwrap_or(20).clamp(1, 100);
        let rows: Vec<AdminUserListRow> = sqlx::query_as(
            "SELECT u.id, u.user_no, u.nickname, u.avatar_url, u.phone_cipher, u.phone_masked, \
                u.level_value, u.level_name, u.status, COALESCE(pa.balance, 0) AS points_balance, \
                COALESCE(ba.balance_cents, 0) AS balance_cents, \
                EXISTS(SELECT 1 FROM user_identity i WHERE i.user_id = u.id AND i.unbound_at IS NULL) \
                    AS wechat_bound, \
                u.disabled_reason, u.registered_at, u.last_login_at \
             FROM \"user\" u \
             LEFT JOIN point_account pa ON pa.user_id = u.id \
             LEFT JOIN balance_account ba ON ba.user_id = u.id \
             WHERE ($1::smallint IS NULL OR u.status = $1) \
               AND ($2::smallint IS NULL OR u.level_value = $2) \
             ORDER BY u.registered_at DESC, u.id DESC",
        )
        .bind(query.status)
        .bind(query.level_value)
        .fetch_all(&self.pool)
        .await
        .map_err(db_error)?;
        let mut tag_ids: Vec<i64> = query
            .tag_ids
            .iter()
            .copied()
            .filter(|id| *id > 0)
            .collect::<std::collections::HashSet<_>>()
            .into_iter()
            .collect();
        tag_ids.sort_unstable();
        let tag_filter_users: Option<std::collections::HashSet<i64>> = if tag_ids.is_empty() {
            None
        } else {
            let want_all = query.tag_match.as_deref() == Some("all");
            let ids: Vec<i64> = if want_all {
                sqlx::query_scalar(
                    "SELECT m.user_id FROM user_tag_member m \
                     JOIN user_tag t ON t.id = m.tag_id \
                     WHERE m.tag_id = ANY($1) AND t.status = 'enabled' AND t.deleted_at IS NULL \
                     GROUP BY m.user_id HAVING COUNT(DISTINCT m.tag_id) = $2",
                )
                .bind(&tag_ids)
                .bind(tag_ids.len() as i64)
                .fetch_all(&self.pool)
                .await
                .map_err(db_error)?
            } else {
                sqlx::query_scalar(
                    "SELECT DISTINCT m.user_id FROM user_tag_member m \
                     JOIN user_tag t ON t.id = m.tag_id \
                     WHERE m.tag_id = ANY($1) AND t.status = 'enabled' AND t.deleted_at IS NULL",
                )
                .bind(&tag_ids)
                .fetch_all(&self.pool)
                .await
                .map_err(db_error)?
            };
            Some(ids.into_iter().collect())
        };
        let keyword = query.keyword.as_deref().map(str::trim).unwrap_or_default();
        let phone_search = !keyword.is_empty()
            && keyword.bytes().all(|byte| byte.is_ascii_digit())
            && keyword.chars().count() >= 3;
        let keyword_lower = keyword.to_lowercase();
        let mut filtered = Vec::new();
        for row in rows {
            if let Some(allowed) = &tag_filter_users {
                if !allowed.contains(&row.id) {
                    continue;
                }
            }
            let matched = if keyword.is_empty() {
                true
            } else {
                let phone_match = if phone_search {
                    decrypt_phone(&row.phone_cipher, &self.phone_key)
                        .map(|phone| phone.starts_with(keyword))
                        .unwrap_or(false)
                } else {
                    false
                };
                row.user_no.eq_ignore_ascii_case(keyword)
                    || row.nickname.to_lowercase().contains(&keyword_lower)
                    || phone_match
            };
            if matched {
                filtered.push(row.into_item());
            }
        }
        let total = filtered.len() as i64;
        let offset = ((page - 1) as usize).saturating_mul(page_size as usize);
        let mut items: Vec<AdminUserItem> = filtered
            .into_iter()
            .skip(offset)
            .take(page_size as usize)
            .collect();
        let page_user_ids: Vec<i64> = items.iter().map(|item| item.id).collect();
        if !page_user_ids.is_empty() {
            let mut tag_map = crate::tag::load_user_tag_briefs(&self.pool, &page_user_ids)
                .await
                .map_err(db_error)?;
            for item in &mut items {
                item.tags = tag_map.remove(&item.id).unwrap_or_default();
            }
        }
        Ok(AdminUserListResponse {
            items,
            total,
            page,
            page_size,
        })
    }

    pub async fn admin_get_user(
        &self,
        actor: &AdminActor,
        id: i64,
        include_phone: Option<bool>,
        meta: &RequestMeta,
    ) -> Result<AdminUserDetail, AppError> {
        if !actor.can_read {
            return Err(AppError::forbidden());
        }
        let row = self.fetch_detail_row(id).await?;
        let want_full = match include_phone {
            Some(true) => true,
            Some(false) => false,
            None => actor.can_phone_read,
        };
        let mut phone_full = None;
        if want_full {
            if !actor.can_phone_read {
                self.log_phone_view(actor, &row, false, Some("FORBIDDEN"), meta)
                    .await;
                return Err(AppError::forbidden());
            }
            let phone = decrypt_phone(&row.phone_cipher, &self.phone_key)?;
            phone_full = Some(phone);
            self.log_phone_view(actor, &row, true, None, meta).await;
        }
        self.build_detail(row, phone_full).await
    }

    async fn log_phone_view(
        &self,
        actor: &AdminActor,
        row: &AdminUserDetailRow,
        success: bool,
        error_code: Option<&'static str>,
        meta: &RequestMeta,
    ) {
        let log = OpLog::admin(actor, "user.phone_view", "user")
            .with_object(Some(row.id.to_string()), Some(row.user_no.clone()))
            .with_after(Some(json!({ "phone_masked": row.phone_masked })))
            .with_result(if success { 1 } else { 0 }, error_code)
            .with_meta(meta);
        if let Err(err) = write_operation_log(&self.pool, &log).await {
            tracing::error!(error = %err, "write user phone_view log failed");
        }
    }

    async fn fetch_detail_row(&self, id: i64) -> Result<AdminUserDetailRow, AppError> {
        let row: Option<AdminUserDetailRow> = sqlx::query_as(
            "SELECT u.id, u.user_no, u.nickname, u.avatar_url, u.phone_cipher, u.phone_masked, \
                u.level_value, u.level_name, u.status, u.registered_at, u.last_login_at, \
                u.disabled_at, u.disabled_by, u.disabled_reason, u.version, u.created_at, \
                u.updated_at, COALESCE(pa.balance, 0) AS points_balance, \
                COALESCE(pa.total_earned, 0) AS total_earned, \
                COALESCE(pa.total_spent, 0) AS total_spent, \
                COALESCE(ba.balance_cents, 0) AS balance_cents, \
                EXISTS(SELECT 1 FROM user_identity i WHERE i.user_id = u.id AND i.unbound_at IS NULL) \
                    AS wechat_bound, \
                du.name AS disabled_by_name \
             FROM \"user\" u \
             LEFT JOIN point_account pa ON pa.user_id = u.id \
             LEFT JOIN balance_account ba ON ba.user_id = u.id \
             LEFT JOIN admin_user du ON du.id = u.disabled_by \
             WHERE u.id = $1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(db_error)?;
        row.ok_or_else(user_not_found)
    }

    async fn build_detail(
        &self,
        row: AdminUserDetailRow,
        phone_full: Option<String>,
    ) -> Result<AdminUserDetail, AppError> {
        let identities: Vec<IdentityRow> = sqlx::query_as(
            "SELECT id, provider, openid, unionid, bound_at, unbound_at FROM user_identity \
             WHERE user_id = $1 ORDER BY (unbound_at IS NULL) DESC, bound_at DESC, id DESC",
        )
        .bind(row.id)
        .fetch_all(&self.pool)
        .await
        .map_err(db_error)?;
        let identity_views: Vec<UserIdentityView> = identities
            .into_iter()
            .map(|identity| UserIdentityView {
                id: identity.id,
                provider: identity.provider,
                openid_masked: mask_openid(&identity.openid),
                unionid_masked: identity.unionid.as_deref().map(mask_unionid),
                bound_at: identity.bound_at,
                unbound_at: identity.unbound_at,
                active: identity.unbound_at.is_none(),
            })
            .collect();
        let status_logs: Vec<StatusLogRow> = sqlx::query_as(
            "SELECT id, user_id, action, reason, operator_id, operator_name, before_status, \
             after_status, created_at FROM user_status_log WHERE user_id = $1 \
             ORDER BY id DESC LIMIT 20",
        )
        .bind(row.id)
        .fetch_all(&self.pool)
        .await
        .map_err(db_error)?;
        let status_views: Vec<UserStatusLogView> = status_logs
            .into_iter()
            .map(StatusLogRow::into_view)
            .collect();
        let latest_status_log = status_views.first().cloned();
        let mut item = AdminUserItem {
            id: row.id,
            user_no: row.user_no,
            nickname: row.nickname.clone(),
            avatar_url: row.avatar_url.clone(),
            avatar_is_default: avatar_is_default(&row.avatar_url),
            phone_masked: row.phone_masked,
            level_value: row.level_value,
            level_name: row.level_name,
            status: row.status,
            points_balance: row.points_balance as i64,
            balance_cents: row.balance_cents,
            balance_yuan: format_yuan(row.balance_cents),
            wechat_bound: row.wechat_bound,
            disabled_reason: row.disabled_reason,
            registered_at: row.registered_at,
            last_login_at: row.last_login_at,
            tags: Vec::new(),
        };
        let item_tags = crate::tag::load_user_tag_briefs(&self.pool, &[item.id])
            .await
            .map_err(db_error)?;
        item.tags = item_tags.get(&item.id).cloned().unwrap_or_default();
        Ok(AdminUserDetail {
            profile_completed: profile_completed(&row.nickname, &row.avatar_url),
            user: item,
            phone_full,
            disabled_at: row.disabled_at,
            disabled_by: row.disabled_by,
            disabled_by_name: row.disabled_by_name,
            version: row.version,
            created_at: row.created_at,
            updated_at: row.updated_at,
            identities: identity_views,
            points: PointAccountView {
                balance: row.points_balance as i64,
                total_earned: row.total_earned as i64,
                total_spent: row.total_spent as i64,
            },
            balance: BalanceAccountView {
                balance_cents: row.balance_cents,
                balance_yuan: format_yuan(row.balance_cents),
            },
            latest_status_log,
            status_logs: status_views,
        })
    }

    pub async fn admin_disable_user(
        &self,
        actor: &AdminActor,
        id: i64,
        req: AdminUserDisableRequest,
        meta: &RequestMeta,
    ) -> Result<AdminUserDetail, AppError> {
        if !actor.can_write {
            let label = self.user_label(id).await;
            self.log_denied_write(actor, "user.disable", id, label, meta)
                .await;
            return Err(AppError::forbidden());
        }
        let reason = validate_disable_reason(&req.reason, req.note.as_deref())?;
        let now = Utc::now();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let user: Option<(i64, String, i16, String)> = sqlx::query_as(
            "SELECT id, user_no, status, phone_masked FROM \"user\" WHERE id = $1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        let Some((id, user_no, status, masked)) = user else {
            return Err(user_not_found());
        };
        if status == USER_STATUS_DISABLED {
            return Err(AppError::conflict("USER_ALREADY_DISABLED", "已是禁用状态"));
        }
        sqlx::query(
            "UPDATE \"user\" SET status = 0, disabled_at = $2, disabled_by = $3, \
             disabled_reason = $4, version = version + 1, updated_at = $2 WHERE id = $1",
        )
        .bind(id)
        .bind(now)
        .bind(actor.operator_id)
        .bind(&reason)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        sqlx::query(
            "UPDATE user_session SET revoked_at = $2 WHERE user_id = $1 AND revoked_at IS NULL",
        )
        .bind(id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        write_status_log(
            &mut tx,
            id,
            "disable",
            Some(&reason),
            Some(actor.operator_id),
            &actor.operator_name,
            Some(USER_STATUS_NORMAL),
            Some(USER_STATUS_DISABLED),
            now,
        )
        .await?;
        let log = OpLog::admin(actor, "user.disable", "user")
            .with_object(Some(id.to_string()), Some(user_no))
            .with_before(Some(json!({ "status": USER_STATUS_NORMAL })))
            .with_after(Some(json!({
                "status": USER_STATUS_DISABLED,
                "reason": reason,
                "phone_masked": masked
            })))
            .with_result(1, None)
            .with_meta(meta);
        write_operation_log(&mut *tx, &log)
            .await
            .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        let row = self.fetch_detail_row(id).await?;
        self.build_detail(row, None).await
    }

    pub async fn admin_enable_user(
        &self,
        actor: &AdminActor,
        id: i64,
        meta: &RequestMeta,
    ) -> Result<AdminUserDetail, AppError> {
        if !actor.can_write {
            let label = self.user_label(id).await;
            self.log_denied_write(actor, "user.enable", id, label, meta)
                .await;
            return Err(AppError::forbidden());
        }
        let now = Utc::now();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let user: Option<(i64, String, i16, Option<String>)> = sqlx::query_as(
            "SELECT id, user_no, status, disabled_reason FROM \"user\" WHERE id = $1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        let Some((id, user_no, status, old_reason)) = user else {
            return Err(user_not_found());
        };
        if status == USER_STATUS_NORMAL {
            return Err(AppError::conflict("USER_ALREADY_ENABLED", "已是正常状态"));
        }
        sqlx::query(
            "UPDATE \"user\" SET status = 1, disabled_at = NULL, disabled_by = NULL, \
             disabled_reason = NULL, version = version + 1, updated_at = $2 WHERE id = $1",
        )
        .bind(id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        write_status_log(
            &mut tx,
            id,
            "enable",
            None,
            Some(actor.operator_id),
            &actor.operator_name,
            Some(USER_STATUS_DISABLED),
            Some(USER_STATUS_NORMAL),
            now,
        )
        .await?;
        let log = OpLog::admin(actor, "user.enable", "user")
            .with_object(Some(id.to_string()), Some(user_no))
            .with_before(Some(json!({
                "status": USER_STATUS_DISABLED,
                "reason": old_reason
            })))
            .with_after(Some(json!({ "status": USER_STATUS_NORMAL })))
            .with_result(1, None)
            .with_meta(meta);
        write_operation_log(&mut *tx, &log)
            .await
            .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        let row = self.fetch_detail_row(id).await?;
        self.build_detail(row, None).await
    }

    async fn log_denied_write(
        &self,
        actor: &AdminActor,
        action: &'static str,
        id: i64,
        label: Option<String>,
        meta: &RequestMeta,
    ) {
        let log = OpLog::admin(actor, action, "user")
            .with_object(Some(id.to_string()), label)
            .with_result(0, Some("FORBIDDEN"))
            .with_meta(meta);
        if let Err(err) = write_operation_log(&self.pool, &log).await {
            tracing::error!(error = %err, "write user denied log failed");
        }
    }

    async fn user_label(&self, id: i64) -> Option<String> {
        sqlx::query_scalar("SELECT user_no FROM \"user\" WHERE id = $1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .ok()
            .flatten()
    }

    // ---------------- 内部契约：积分记账 / 余额入账与回冲 ----------------

    pub async fn internal_point_change(
        &self,
        user_id: i64,
        req: InternalPointChangeRequest,
    ) -> Result<InternalPointChangeResponse, AppError> {
        let key = validate_required_idempotency_key(
            req.idempotency_key.as_deref(),
            MAX_POINT_IDEMPOTENCY_KEY_CHARS,
        )?;
        let biz_type = validate_biz_type(&req.biz_type)?;
        let biz_id = validate_biz_id(&req.biz_id)?;
        let remark = validate_remark(req.remark.as_deref())?;
        if req.change_amount == 0 {
            return Err(AppError::validation("change_amount", "积分变动值不能为 0"));
        }
        let change_i32 = i32::try_from(req.change_amount)
            .map_err(|_| AppError::validation("change_amount", "积分变动值超出范围"))?;
        let now = Utc::now();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let account = lock_or_create_point_account(&mut tx, user_id).await?;
        if let Some(existing) = find_point_ledger_by_key(&mut tx, &key).await? {
            if existing.user_id == user_id
                && existing.biz_type == biz_type
                && existing.biz_id == biz_id
                && existing.change_amount == change_i32
            {
                let view = account.view();
                tx.rollback().await.ok();
                return Ok(InternalPointChangeResponse {
                    user_id,
                    idempotent: true,
                    ledger: existing.into_item(),
                    account: view,
                });
            }
            tx.rollback().await.ok();
            return Err(idempotency_conflict());
        }
        let new_balance = account.balance as i64 + req.change_amount;
        if new_balance < 0 {
            tx.rollback().await.ok();
            return Err(insufficient_points());
        }
        let earned_add = if req.change_amount > 0 {
            req.change_amount
        } else {
            0
        };
        let spent_add = if req.change_amount < 0 {
            -req.change_amount
        } else {
            0
        };
        let new_earned = account.total_earned as i64 + earned_add;
        let new_spent = account.total_spent as i64 + spent_add;
        let new_balance_i32 = i32::try_from(new_balance)
            .map_err(|_| AppError::validation("change_amount", "积分余额超出范围"))?;
        let new_earned_i32 = i32::try_from(new_earned)
            .map_err(|_| AppError::validation("change_amount", "累计获得积分超出范围"))?;
        let new_spent_i32 = i32::try_from(new_spent)
            .map_err(|_| AppError::validation("change_amount", "累计消耗积分超出范围"))?;
        let updated: Option<i32> = sqlx::query_scalar(
            "UPDATE point_account SET balance = $2, total_earned = $3, total_spent = $4, \
             version = version + 1, updated_at = $5 WHERE user_id = $1 AND $2 >= 0 RETURNING balance",
        )
        .bind(user_id)
        .bind(new_balance_i32)
        .bind(new_earned_i32)
        .bind(new_spent_i32)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        if updated.is_none() {
            tx.rollback().await.ok();
            return Err(insufficient_points());
        }
        let inserted: Option<PointLedgerRow> = sqlx::query_as(
            "INSERT INTO point_ledger \
             (user_id, change_amount, balance_after, biz_type, biz_id, idempotency_key, remark, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
             ON CONFLICT (idempotency_key) DO NOTHING RETURNING id, user_id, biz_type, \
             change_amount, balance_after, biz_id, idempotency_key, remark, created_at",
        )
        .bind(user_id)
        .bind(change_i32)
        .bind(new_balance_i32)
        .bind(&biz_type)
        .bind(&biz_id)
        .bind(&key)
        .bind(&remark)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        let Some(inserted) = inserted else {
            tx.rollback().await.ok();
            return self
                .resolve_point_race(user_id, &key, &biz_type, &biz_id, change_i32, &account)
                .await;
        };
        tx.commit().await.map_err(db_error)?;
        Ok(InternalPointChangeResponse {
            user_id,
            idempotent: false,
            ledger: inserted.into_item(),
            account: PointAccountView {
                balance: new_balance_i32 as i64,
                total_earned: new_earned_i32 as i64,
                total_spent: new_spent_i32 as i64,
            },
        })
    }

    async fn resolve_point_race(
        &self,
        user_id: i64,
        key: &str,
        biz_type: &str,
        biz_id: &str,
        change_i32: i32,
        fallback_account: &PointAccountRow,
    ) -> Result<InternalPointChangeResponse, AppError> {
        let existing: PointLedgerRow = sqlx::query_as(
            "SELECT id, user_id, biz_type, change_amount, balance_after, biz_id, \
             idempotency_key, remark, created_at FROM point_ledger WHERE idempotency_key = $1",
        )
        .bind(key)
        .fetch_optional(&self.pool)
        .await
        .map_err(db_error)?
        .ok_or_else(|| AppError::internal("幂等键冲突但未找到原积分流水"))?;
        if existing.user_id == user_id
            && existing.biz_type == biz_type
            && existing.biz_id == biz_id
            && existing.change_amount == change_i32
        {
            let account = self
                .fetch_point_account_view(user_id)
                .await
                .unwrap_or_else(|_| fallback_account.view());
            return Ok(InternalPointChangeResponse {
                user_id,
                idempotent: true,
                ledger: existing.into_item(),
                account,
            });
        }
        Err(idempotency_conflict())
    }

    /// 10 营销的同事务积分增减版本：使用调用方连接，不自行提交/回滚；幂等键重复返回原结果。
    /// 扣减余额不足返回 409 `INSUFFICIENT_POINTS`，由调用方决定映射与回滚。
    pub async fn internal_point_change_on(
        &self,
        conn: &mut PgConnection,
        user_id: i64,
        req: InternalPointChangeRequest,
    ) -> Result<InternalPointChangeResponse, AppError> {
        let key = validate_required_idempotency_key(
            req.idempotency_key.as_deref(),
            MAX_POINT_IDEMPOTENCY_KEY_CHARS,
        )?;
        let biz_type = validate_biz_type(&req.biz_type)?;
        let biz_id = validate_biz_id(&req.biz_id)?;
        let remark = validate_remark(req.remark.as_deref())?;
        if req.change_amount == 0 {
            return Err(AppError::validation("change_amount", "积分变动值不能为 0"));
        }
        let change_i32 = i32::try_from(req.change_amount)
            .map_err(|_| AppError::validation("change_amount", "积分变动值超出范围"))?;
        let now = Utc::now();
        let account = lock_or_create_point_account_conn(conn, user_id).await?;
        if let Some(existing) = find_point_ledger_by_key(conn, &key).await? {
            if existing.user_id == user_id
                && existing.biz_type == biz_type
                && existing.biz_id == biz_id
                && existing.change_amount == change_i32
            {
                return Ok(InternalPointChangeResponse {
                    user_id,
                    idempotent: true,
                    ledger: existing.into_item(),
                    account: account.view(),
                });
            }
            return Err(idempotency_conflict());
        }
        let new_balance = account.balance as i64 + req.change_amount;
        if new_balance < 0 {
            return Err(insufficient_points());
        }
        let earned_add = if req.change_amount > 0 {
            req.change_amount
        } else {
            0
        };
        let spent_add = if req.change_amount < 0 {
            -req.change_amount
        } else {
            0
        };
        let new_earned = account.total_earned as i64 + earned_add;
        let new_spent = account.total_spent as i64 + spent_add;
        let new_balance_i32 = i32::try_from(new_balance)
            .map_err(|_| AppError::validation("change_amount", "积分余额超出范围"))?;
        let new_earned_i32 = i32::try_from(new_earned)
            .map_err(|_| AppError::validation("change_amount", "累计获得积分超出范围"))?;
        let new_spent_i32 = i32::try_from(new_spent)
            .map_err(|_| AppError::validation("change_amount", "累计消耗积分超出范围"))?;
        let updated: Option<i32> = sqlx::query_scalar(
            "UPDATE point_account SET balance = $2, total_earned = $3, total_spent = $4, \
             version = version + 1, updated_at = $5 WHERE user_id = $1 AND $2 >= 0 RETURNING balance",
        )
        .bind(user_id)
        .bind(new_balance_i32)
        .bind(new_earned_i32)
        .bind(new_spent_i32)
        .bind(now)
        .fetch_optional(&mut *conn)
        .await
        .map_err(db_error)?;
        if updated.is_none() {
            return Err(insufficient_points());
        }
        let inserted: Option<PointLedgerRow> = sqlx::query_as(
            "INSERT INTO point_ledger \
             (user_id, change_amount, balance_after, biz_type, biz_id, idempotency_key, remark, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
             ON CONFLICT (idempotency_key) DO NOTHING RETURNING id, user_id, biz_type, \
             change_amount, balance_after, biz_id, idempotency_key, remark, created_at",
        )
        .bind(user_id)
        .bind(change_i32)
        .bind(new_balance_i32)
        .bind(&biz_type)
        .bind(&biz_id)
        .bind(&key)
        .bind(&remark)
        .bind(now)
        .fetch_optional(&mut *conn)
        .await
        .map_err(db_error)?;
        let Some(inserted) = inserted else {
            return Err(idempotency_conflict());
        };
        Ok(InternalPointChangeResponse {
            user_id,
            idempotent: false,
            ledger: inserted.into_item(),
            account: PointAccountView {
                balance: new_balance_i32 as i64,
                total_earned: new_earned_i32 as i64,
                total_spent: new_spent_i32 as i64,
            },
        })
    }

    /// 10 营销退款扣回积分「扣至 0 为止」同事务版本：实际扣减 min(当前积分余额, max_points)，
    /// 余额不足不扣为负、不扣减时不写流水；同一幂等键重复返回首次扣减结果。
    pub async fn internal_point_debit_up_to_on(
        &self,
        conn: &mut PgConnection,
        user_id: i64,
        max_points: i64,
        biz_id: &str,
        idempotency_key: &str,
        remark: Option<&str>,
    ) -> Result<InternalPartialDebitOutcome, AppError> {
        let key = validate_required_idempotency_key(
            Some(idempotency_key),
            MAX_POINT_IDEMPOTENCY_KEY_CHARS,
        )?;
        let biz_id = validate_biz_id(biz_id)?;
        let remark = validate_remark(remark)?;
        if max_points <= 0 {
            return Err(AppError::validation("points", "扣减积分必须大于 0"));
        }
        let now = Utc::now();
        let account = lock_or_create_point_account_conn(conn, user_id).await?;
        if let Some(existing) = find_point_ledger_by_key(conn, &key).await? {
            if existing.user_id == user_id
                && existing.biz_id == biz_id
                && existing.change_amount < 0
            {
                return Ok(InternalPartialDebitOutcome {
                    idempotent: true,
                    debited_cents: -(existing.change_amount as i64),
                    balance_after_cents: account.balance as i64,
                    ledger_id: Some(existing.id),
                });
            }
            return Err(idempotency_conflict());
        }
        let actual = (account.balance as i64).min(max_points);
        if actual <= 0 {
            return Ok(InternalPartialDebitOutcome {
                idempotent: false,
                debited_cents: 0,
                balance_after_cents: account.balance as i64,
                ledger_id: None,
            });
        }
        let actual_i32 = i32::try_from(actual)
            .map_err(|_| AppError::validation("points", "扣减积分超出范围"))?;
        let spent_i32 = i32::try_from(account.total_spent as i64 + actual)
            .map_err(|_| AppError::validation("points", "累计消耗积分超出范围"))?;
        let balance_after: Option<i32> = sqlx::query_scalar(
            "UPDATE point_account SET balance = balance - $2, total_spent = $3, \
             version = version + 1, updated_at = $4 \
             WHERE user_id = $1 AND balance >= $2 RETURNING balance",
        )
        .bind(user_id)
        .bind(actual_i32)
        .bind(spent_i32)
        .bind(now)
        .fetch_optional(&mut *conn)
        .await
        .map_err(db_error)?;
        let Some(balance_after) = balance_after else {
            return Err(insufficient_points());
        };
        let inserted: Option<PointLedgerRow> = sqlx::query_as(
            "INSERT INTO point_ledger \
             (user_id, change_amount, balance_after, biz_type, biz_id, idempotency_key, remark, created_at) \
             VALUES ($1, $2, $3, 'refund_reversal', $4, $5, $6, $7) \
             ON CONFLICT (idempotency_key) DO NOTHING RETURNING id, user_id, biz_type, \
             change_amount, balance_after, biz_id, idempotency_key, remark, created_at",
        )
        .bind(user_id)
        .bind(-actual_i32)
        .bind(balance_after)
        .bind(&biz_id)
        .bind(&key)
        .bind(&remark)
        .bind(now)
        .fetch_optional(&mut *conn)
        .await
        .map_err(db_error)?;
        let Some(inserted) = inserted else {
            return Err(idempotency_conflict());
        };
        Ok(InternalPartialDebitOutcome {
            idempotent: false,
            debited_cents: actual,
            balance_after_cents: balance_after as i64,
            ledger_id: Some(inserted.id),
        })
    }

    pub async fn internal_balance_credit(
        &self,
        user_id: i64,
        req: InternalBalanceChangeRequest,
    ) -> Result<InternalBalanceChangeResponse, AppError> {
        let key = validate_required_idempotency_key(
            req.idempotency_key.as_deref(),
            MAX_IDEMPOTENCY_KEY_CHARS,
        )?;
        let biz_id = validate_biz_id(&req.biz_id)?;
        let remark = validate_remark(req.remark.as_deref())?;
        if req.amount_cents <= 0 {
            return Err(AppError::validation("amount_cents", "入账金额必须大于 0"));
        }
        let now = Utc::now();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let account = lock_or_create_balance_account(&mut tx, user_id).await?;
        if let Some(existing) = find_balance_ledger_by_key(&mut tx, &key).await? {
            if existing.user_id == user_id
                && existing.biz_type == BALANCE_BIZ_COMMISSION
                && existing.biz_id == biz_id
                && existing.change_cents == req.amount_cents
            {
                let view = account.view();
                tx.rollback().await.ok();
                return Ok(InternalBalanceChangeResponse {
                    user_id,
                    idempotent: true,
                    ledger: existing.into_item(),
                    account: view,
                });
            }
            tx.rollback().await.ok();
            return Err(idempotency_conflict());
        }
        let new_balance = account
            .balance_cents
            .checked_add(req.amount_cents)
            .ok_or_else(|| AppError::validation("amount_cents", "余额超出范围"))?;
        let updated: Option<i64> = sqlx::query_scalar(
            "UPDATE balance_account SET balance_cents = balance_cents + $2, version = version + 1, \
             updated_at = $3 WHERE user_id = $1 RETURNING balance_cents",
        )
        .bind(user_id)
        .bind(req.amount_cents)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        let Some(balance_after) = updated else {
            tx.rollback().await.ok();
            return Err(user_not_found());
        };
        if balance_after != new_balance {
            tx.rollback().await.ok();
            return Err(AppError::internal("余额更新结果不一致"));
        }
        let inserted: Option<BalanceLedgerRow> = sqlx::query_as(
            "INSERT INTO balance_ledger \
             (user_id, change_cents, balance_after_cents, biz_type, biz_id, idempotency_key, remark, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
             ON CONFLICT (idempotency_key) DO NOTHING RETURNING id, user_id, biz_type, \
             change_cents, balance_after_cents, biz_id, idempotency_key, remark, created_at",
        )
        .bind(user_id)
        .bind(req.amount_cents)
        .bind(balance_after)
        .bind(BALANCE_BIZ_COMMISSION)
        .bind(&biz_id)
        .bind(&key)
        .bind(&remark)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        let Some(inserted) = inserted else {
            tx.rollback().await.ok();
            return self
                .resolve_balance_race(
                    user_id,
                    &key,
                    BALANCE_BIZ_COMMISSION,
                    &biz_id,
                    req.amount_cents,
                    &account,
                )
                .await;
        };
        tx.commit().await.map_err(db_error)?;
        Ok(InternalBalanceChangeResponse {
            user_id,
            idempotent: false,
            ledger: inserted.into_item(),
            account: BalanceAccountView {
                balance_cents: balance_after,
                balance_yuan: format_yuan(balance_after),
            },
        })
    }

    pub async fn internal_balance_reversal(
        &self,
        user_id: i64,
        req: InternalBalanceChangeRequest,
    ) -> Result<InternalBalanceChangeResponse, AppError> {
        let key = validate_required_idempotency_key(
            req.idempotency_key.as_deref(),
            MAX_IDEMPOTENCY_KEY_CHARS,
        )?;
        let biz_id = validate_biz_id(&req.biz_id)?;
        let remark = validate_remark(req.remark.as_deref())?;
        if req.amount_cents <= 0 {
            return Err(AppError::validation("amount_cents", "扣减金额必须大于 0"));
        }
        let now = Utc::now();
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let account = lock_or_create_balance_account(&mut tx, user_id).await?;
        if let Some(existing) = find_balance_ledger_by_key(&mut tx, &key).await? {
            if existing.user_id == user_id
                && existing.biz_type == BALANCE_BIZ_REVERSAL
                && existing.biz_id == biz_id
                && existing.change_cents == -req.amount_cents
            {
                let view = account.view();
                tx.rollback().await.ok();
                return Ok(InternalBalanceChangeResponse {
                    user_id,
                    idempotent: true,
                    ledger: existing.into_item(),
                    account: view,
                });
            }
            tx.rollback().await.ok();
            return Err(idempotency_conflict());
        }
        let updated: Option<i64> = sqlx::query_scalar(
            "UPDATE balance_account SET balance_cents = balance_cents - $2, version = version + 1, \
             updated_at = $3 WHERE user_id = $1 AND balance_cents >= $2 RETURNING balance_cents",
        )
        .bind(user_id)
        .bind(req.amount_cents)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        let Some(balance_after) = updated else {
            tx.rollback().await.ok();
            return Err(insufficient_balance());
        };
        let inserted: Option<BalanceLedgerRow> = sqlx::query_as(
            "INSERT INTO balance_ledger \
             (user_id, change_cents, balance_after_cents, biz_type, biz_id, idempotency_key, remark, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
             ON CONFLICT (idempotency_key) DO NOTHING RETURNING id, user_id, biz_type, \
             change_cents, balance_after_cents, biz_id, idempotency_key, remark, created_at",
        )
        .bind(user_id)
        .bind(-req.amount_cents)
        .bind(balance_after)
        .bind(BALANCE_BIZ_REVERSAL)
        .bind(&biz_id)
        .bind(&key)
        .bind(&remark)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        let Some(inserted) = inserted else {
            tx.rollback().await.ok();
            return self
                .resolve_balance_race(
                    user_id,
                    &key,
                    BALANCE_BIZ_REVERSAL,
                    &biz_id,
                    -req.amount_cents,
                    &account,
                )
                .await;
        };
        tx.commit().await.map_err(db_error)?;
        Ok(InternalBalanceChangeResponse {
            user_id,
            idempotent: false,
            ledger: inserted.into_item(),
            account: BalanceAccountView {
                balance_cents: balance_after,
                balance_yuan: format_yuan(balance_after),
            },
        })
    }

    /// 04 佣金入账的同事务版本：使用调用方连接，不自行提交/回滚；幂等键重复返回原结果。
    pub async fn internal_balance_credit_on(
        &self,
        conn: &mut PgConnection,
        user_id: i64,
        req: InternalBalanceChangeRequest,
    ) -> Result<InternalBalanceCreditOutcome, AppError> {
        let key = validate_required_idempotency_key(
            req.idempotency_key.as_deref(),
            MAX_IDEMPOTENCY_KEY_CHARS,
        )?;
        let biz_id = validate_biz_id(&req.biz_id)?;
        let remark = validate_remark(req.remark.as_deref())?;
        if req.amount_cents <= 0 {
            return Err(AppError::validation("amount_cents", "入账金额必须大于 0"));
        }
        let now = Utc::now();
        let account = lock_or_create_balance_account_conn(conn, user_id).await?;
        if let Some(existing) = find_balance_ledger_by_key(conn, &key).await? {
            if existing.user_id == user_id
                && existing.biz_type == BALANCE_BIZ_COMMISSION
                && existing.biz_id == biz_id
                && existing.change_cents == req.amount_cents
            {
                return Ok(InternalBalanceCreditOutcome {
                    idempotent: true,
                    ledger_id: existing.id,
                    change_cents: existing.change_cents,
                    balance_after_cents: account.balance_cents,
                });
            }
            return Err(idempotency_conflict());
        }
        let new_balance = account
            .balance_cents
            .checked_add(req.amount_cents)
            .ok_or_else(|| AppError::validation("amount_cents", "余额超出范围"))?;
        let updated: Option<i64> = sqlx::query_scalar(
            "UPDATE balance_account SET balance_cents = balance_cents + $2, version = version + 1, \
             updated_at = $3 WHERE user_id = $1 RETURNING balance_cents",
        )
        .bind(user_id)
        .bind(req.amount_cents)
        .bind(now)
        .fetch_optional(&mut *conn)
        .await
        .map_err(db_error)?;
        let Some(balance_after) = updated else {
            return Err(user_not_found());
        };
        if balance_after != new_balance {
            return Err(AppError::internal("余额更新结果不一致"));
        }
        let inserted: Option<BalanceLedgerRow> = sqlx::query_as(
            "INSERT INTO balance_ledger \
             (user_id, change_cents, balance_after_cents, biz_type, biz_id, idempotency_key, remark, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
             ON CONFLICT (idempotency_key) DO NOTHING RETURNING id, user_id, biz_type, \
             change_cents, balance_after_cents, biz_id, idempotency_key, remark, created_at",
        )
        .bind(user_id)
        .bind(req.amount_cents)
        .bind(balance_after)
        .bind(BALANCE_BIZ_COMMISSION)
        .bind(&biz_id)
        .bind(&key)
        .bind(&remark)
        .bind(now)
        .fetch_optional(&mut *conn)
        .await
        .map_err(db_error)?;
        let Some(inserted) = inserted else {
            return Err(idempotency_conflict());
        };
        Ok(InternalBalanceCreditOutcome {
            idempotent: false,
            ledger_id: inserted.id,
            change_cents: inserted.change_cents,
            balance_after_cents: balance_after,
        })
    }

    /// 04 退款回冲的同事务「最多扣减」版本：扣减 min(当前余额, max_amount_cents)，余额不足不写负余额，
    /// 不扣减时不写流水；同一幂等键重复返回首次扣减结果（幂等）。
    pub async fn internal_balance_debit_up_to_on(
        &self,
        conn: &mut PgConnection,
        user_id: i64,
        max_amount_cents: i64,
        biz_id: &str,
        idempotency_key: &str,
        remark: Option<&str>,
    ) -> Result<InternalPartialDebitOutcome, AppError> {
        let key =
            validate_required_idempotency_key(Some(idempotency_key), MAX_IDEMPOTENCY_KEY_CHARS)?;
        let biz_id = validate_biz_id(biz_id)?;
        let remark = validate_remark(remark)?;
        if max_amount_cents <= 0 {
            return Err(AppError::validation("amount_cents", "扣减金额必须大于 0"));
        }
        let now = Utc::now();
        let account = lock_or_create_balance_account_conn(conn, user_id).await?;
        if let Some(existing) = find_balance_ledger_by_key(conn, &key).await? {
            if existing.user_id == user_id
                && existing.biz_type == BALANCE_BIZ_REVERSAL
                && existing.biz_id == biz_id
                && existing.change_cents < 0
            {
                return Ok(InternalPartialDebitOutcome {
                    idempotent: true,
                    debited_cents: -existing.change_cents,
                    balance_after_cents: account.balance_cents,
                    ledger_id: Some(existing.id),
                });
            }
            return Err(idempotency_conflict());
        }
        let actual = account.balance_cents.min(max_amount_cents);
        if actual <= 0 {
            return Ok(InternalPartialDebitOutcome {
                idempotent: false,
                debited_cents: 0,
                balance_after_cents: account.balance_cents,
                ledger_id: None,
            });
        }
        let updated: Option<i64> = sqlx::query_scalar(
            "UPDATE balance_account SET balance_cents = balance_cents - $2, version = version + 1, \
             updated_at = $3 WHERE user_id = $1 AND balance_cents >= $2 RETURNING balance_cents",
        )
        .bind(user_id)
        .bind(actual)
        .bind(now)
        .fetch_optional(&mut *conn)
        .await
        .map_err(db_error)?;
        let Some(balance_after) = updated else {
            return Err(insufficient_balance());
        };
        let inserted: Option<BalanceLedgerRow> = sqlx::query_as(
            "INSERT INTO balance_ledger \
             (user_id, change_cents, balance_after_cents, biz_type, biz_id, idempotency_key, remark, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
             ON CONFLICT (idempotency_key) DO NOTHING RETURNING id, user_id, biz_type, \
             change_cents, balance_after_cents, biz_id, idempotency_key, remark, created_at",
        )
        .bind(user_id)
        .bind(-actual)
        .bind(balance_after)
        .bind(BALANCE_BIZ_REVERSAL)
        .bind(&biz_id)
        .bind(&key)
        .bind(&remark)
        .bind(now)
        .fetch_optional(&mut *conn)
        .await
        .map_err(db_error)?;
        let Some(inserted) = inserted else {
            return Err(idempotency_conflict());
        };
        Ok(InternalPartialDebitOutcome {
            idempotent: false,
            debited_cents: actual,
            balance_after_cents: balance_after,
            ledger_id: Some(inserted.id),
        })
    }

    async fn resolve_balance_race(
        &self,
        user_id: i64,
        key: &str,
        biz_type: &str,
        biz_id: &str,
        change_cents: i64,
        fallback_account: &BalanceAccountRow,
    ) -> Result<InternalBalanceChangeResponse, AppError> {
        let existing: BalanceLedgerRow = sqlx::query_as(
            "SELECT id, user_id, biz_type, change_cents, balance_after_cents, biz_id, \
             idempotency_key, remark, created_at FROM balance_ledger WHERE idempotency_key = $1",
        )
        .bind(key)
        .fetch_optional(&self.pool)
        .await
        .map_err(db_error)?
        .ok_or_else(|| AppError::internal("幂等键冲突但未找到原余额流水"))?;
        if existing.user_id == user_id
            && existing.biz_type == biz_type
            && existing.biz_id == biz_id
            && existing.change_cents == change_cents
        {
            let account = self
                .fetch_balance_account_view(user_id)
                .await
                .unwrap_or_else(|_| fallback_account.view());
            return Ok(InternalBalanceChangeResponse {
                user_id,
                idempotent: true,
                ledger: existing.into_item(),
                account,
            });
        }
        Err(idempotency_conflict())
    }

    // ---------------- 超期流水归档 ----------------

    /// 将超过 2 年（730 天）的积分/余额流水移入归档表；账户余额与累计值不变。
    pub async fn archive_expired_ledgers(
        &self,
        now: DateTime<Utc>,
    ) -> Result<ArchiveResult, AppError> {
        let cutoff = now - Duration::days(LEDGER_RETENTION_DAYS);
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        sqlx::query("SET LOCAL app.ledger_archive = 'on'")
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        let point_archived = sqlx::query(
            "WITH moved AS (\
                DELETE FROM point_ledger WHERE created_at < $1 \
                RETURNING id, user_id, change_amount, balance_after, biz_type, biz_id, \
                          idempotency_key, remark, created_at\
             ) \
             INSERT INTO point_ledger_archive \
             (id, user_id, change_amount, balance_after, biz_type, biz_id, idempotency_key, \
              remark, created_at, archived_at) \
             SELECT id, user_id, change_amount, balance_after, biz_type, biz_id, idempotency_key, \
                    remark, created_at, $2 FROM moved",
        )
        .bind(cutoff)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?
        .rows_affected();
        let balance_archived = sqlx::query(
            "WITH moved AS (\
                DELETE FROM balance_ledger WHERE created_at < $1 \
                RETURNING id, user_id, change_cents, balance_after_cents, biz_type, biz_id, \
                          idempotency_key, remark, created_at\
             ) \
             INSERT INTO balance_ledger_archive \
             (id, user_id, change_cents, balance_after_cents, biz_type, biz_id, idempotency_key, \
              remark, created_at, archived_at) \
             SELECT id, user_id, change_cents, balance_after_cents, biz_type, biz_id, \
                    idempotency_key, remark, created_at, $2 FROM moved",
        )
        .bind(cutoff)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?
        .rows_affected();
        tx.commit().await.map_err(db_error)?;
        Ok(ArchiveResult {
            cutoff,
            point_archived,
            balance_archived,
        })
    }

    // ---------------- 公共查询辅助 ----------------

    async fn ensure_user_exists(&self, user_id: i64) -> Result<(), AppError> {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM \"user\" WHERE id = $1)")
                .bind(user_id)
                .fetch_one(&self.pool)
                .await
                .map_err(db_error)?;
        if !exists {
            return Err(user_not_found());
        }
        Ok(())
    }

    async fn fetch_point_account_view(&self, user_id: i64) -> Result<PointAccountView, AppError> {
        let row: Option<PointAccountRow> = sqlx::query_as(
            "SELECT balance, total_earned, total_spent FROM point_account WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(db_error)?;
        Ok(row.map(|row| row.view()).unwrap_or(PointAccountView {
            balance: 0,
            total_earned: 0,
            total_spent: 0,
        }))
    }

    async fn fetch_balance_account_view(
        &self,
        user_id: i64,
    ) -> Result<BalanceAccountView, AppError> {
        let row: Option<BalanceAccountRow> =
            sqlx::query_as("SELECT balance_cents FROM balance_account WHERE user_id = $1")
                .bind(user_id)
                .fetch_optional(&self.pool)
                .await
                .map_err(db_error)?;
        Ok(row.map(|row| row.view()).unwrap_or(BalanceAccountView {
            balance_cents: 0,
            balance_yuan: format_yuan(0),
        }))
    }
}

// ---------------- 事务内辅助函数 ----------------

async fn insert_session(
    conn: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: i64,
    now: DateTime<Utc>,
    meta: &RequestMeta,
) -> Result<(String, DateTime<Utc>), AppError> {
    let token = generate_token();
    let token_hash = hash_token(&token);
    let expires_at = now + Duration::days(SESSION_TTL_DAYS);
    let ip = meta
        .ip
        .clone()
        .filter(|value| value.parse::<std::net::IpAddr>().is_ok());
    let user_agent = meta
        .user_agent
        .as_ref()
        .map(|value| truncate_chars(value, 255));
    sqlx::query(
        "INSERT INTO user_session \
         (user_id, token_hash, issued_at, expires_at, last_seen_at, ip, user_agent) \
         VALUES ($1, $2, $3, $4, $3, $5::inet, $6)",
    )
    .bind(user_id)
    .bind(token_hash)
    .bind(now)
    .bind(expires_at)
    .bind(ip)
    .bind(user_agent)
    .execute(&mut **conn)
    .await
    .map_err(db_error)?;
    Ok((token, expires_at))
}

#[allow(clippy::too_many_arguments)]
async fn write_status_log(
    conn: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: i64,
    action: &str,
    reason: Option<&str>,
    operator_id: Option<i64>,
    operator_name: &str,
    before_status: Option<i16>,
    after_status: Option<i16>,
    now: DateTime<Utc>,
) -> Result<(), AppError> {
    let reason = reason.map(|value| truncate_chars(value, 100));
    let operator_name = truncate_chars(operator_name, 32);
    sqlx::query(
        "INSERT INTO user_status_log \
         (user_id, action, reason, operator_id, operator_name, before_status, after_status, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(user_id)
    .bind(action)
    .bind(reason)
    .bind(operator_id)
    .bind(operator_name)
    .bind(before_status)
    .bind(after_status)
    .bind(now)
    .execute(&mut **conn)
    .await
    .map_err(db_error)?;
    Ok(())
}

async fn bind_identity(
    conn: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: i64,
    openid: &str,
    unionid: Option<&str>,
    now: DateTime<Utc>,
) -> Result<(), AppError> {
    let existing: Option<(i64, Option<DateTime<Utc>>)> =
        sqlx::query_as("SELECT id, unbound_at FROM user_identity WHERE openid = $1 FOR UPDATE")
            .bind(openid)
            .fetch_optional(&mut **conn)
            .await
            .map_err(db_error)?;
    if let Some((id, unbound_at)) = existing {
        if unbound_at.is_none() {
            let bound_user: i64 =
                sqlx::query_scalar("SELECT user_id FROM user_identity WHERE id = $1")
                    .bind(id)
                    .fetch_one(&mut **conn)
                    .await
                    .map_err(db_error)?;
            if bound_user != user_id {
                return Err(openid_bound_other());
            }
            if let Some(unionid) = unionid {
                sqlx::query(
                    "UPDATE user_identity SET unionid = COALESCE(unionid, $2), updated_at = $3 \
                     WHERE id = $1",
                )
                .bind(id)
                .bind(unionid)
                .bind(now)
                .execute(&mut **conn)
                .await
                .map_err(db_error)?;
            }
            return Ok(());
        }
        sqlx::query(
            "UPDATE user_identity SET user_id = $2, unionid = COALESCE($3, unionid), \
             bound_at = $4, unbound_at = NULL, updated_at = $4 WHERE id = $1",
        )
        .bind(id)
        .bind(user_id)
        .bind(unionid)
        .bind(now)
        .execute(&mut **conn)
        .await
        .map_err(db_error)?;
    } else {
        sqlx::query(
            "INSERT INTO user_identity \
             (user_id, provider, openid, unionid, bound_at, created_at, updated_at) \
             VALUES ($1, 'wechat', $2, $3, $4, $4, $4)",
        )
        .bind(user_id)
        .bind(openid)
        .bind(unionid)
        .bind(now)
        .execute(&mut **conn)
        .await
        .map_err(db_error)?;
    }
    Ok(())
}

async fn lock_or_create_point_account(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: i64,
) -> Result<PointAccountRow, AppError> {
    let existing: Option<PointAccountRow> = sqlx::query_as(
        "SELECT balance, total_earned, total_spent FROM point_account \
         WHERE user_id = $1 FOR UPDATE",
    )
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    if let Some(row) = existing {
        return Ok(row);
    }
    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM \"user\" WHERE id = $1)")
        .bind(user_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)?;
    if !exists {
        return Err(user_not_found());
    }
    sqlx::query("INSERT INTO point_account (user_id) VALUES ($1) ON CONFLICT (user_id) DO NOTHING")
        .bind(user_id)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    sqlx::query_as(
        "SELECT balance, total_earned, total_spent FROM point_account \
         WHERE user_id = $1 FOR UPDATE",
    )
    .bind(user_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_error)
}

async fn lock_or_create_point_account_conn(
    conn: &mut PgConnection,
    user_id: i64,
) -> Result<PointAccountRow, AppError> {
    let existing: Option<PointAccountRow> = sqlx::query_as(
        "SELECT balance, total_earned, total_spent FROM point_account \
         WHERE user_id = $1 FOR UPDATE",
    )
    .bind(user_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(db_error)?;
    if let Some(row) = existing {
        return Ok(row);
    }
    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM \"user\" WHERE id = $1)")
        .bind(user_id)
        .fetch_one(&mut *conn)
        .await
        .map_err(db_error)?;
    if !exists {
        return Err(user_not_found());
    }
    sqlx::query("INSERT INTO point_account (user_id) VALUES ($1) ON CONFLICT (user_id) DO NOTHING")
        .bind(user_id)
        .execute(&mut *conn)
        .await
        .map_err(db_error)?;
    sqlx::query_as(
        "SELECT balance, total_earned, total_spent FROM point_account \
         WHERE user_id = $1 FOR UPDATE",
    )
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(db_error)
}

async fn lock_or_create_balance_account(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: i64,
) -> Result<BalanceAccountRow, AppError> {
    let existing: Option<BalanceAccountRow> =
        sqlx::query_as("SELECT balance_cents FROM balance_account WHERE user_id = $1 FOR UPDATE")
            .bind(user_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_error)?;
    if let Some(row) = existing {
        return Ok(row);
    }
    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM \"user\" WHERE id = $1)")
        .bind(user_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)?;
    if !exists {
        return Err(user_not_found());
    }
    sqlx::query(
        "INSERT INTO balance_account (user_id) VALUES ($1) ON CONFLICT (user_id) DO NOTHING",
    )
    .bind(user_id)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    sqlx::query_as("SELECT balance_cents FROM balance_account WHERE user_id = $1 FOR UPDATE")
        .bind(user_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)
}

async fn lock_or_create_balance_account_conn(
    conn: &mut PgConnection,
    user_id: i64,
) -> Result<BalanceAccountRow, AppError> {
    let existing: Option<BalanceAccountRow> =
        sqlx::query_as("SELECT balance_cents FROM balance_account WHERE user_id = $1 FOR UPDATE")
            .bind(user_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(db_error)?;
    if let Some(row) = existing {
        return Ok(row);
    }
    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM \"user\" WHERE id = $1)")
        .bind(user_id)
        .fetch_one(&mut *conn)
        .await
        .map_err(db_error)?;
    if !exists {
        return Err(user_not_found());
    }
    sqlx::query(
        "INSERT INTO balance_account (user_id) VALUES ($1) ON CONFLICT (user_id) DO NOTHING",
    )
    .bind(user_id)
    .execute(&mut *conn)
    .await
    .map_err(db_error)?;
    sqlx::query_as("SELECT balance_cents FROM balance_account WHERE user_id = $1 FOR UPDATE")
        .bind(user_id)
        .fetch_one(&mut *conn)
        .await
        .map_err(db_error)
}

async fn find_point_ledger_by_key(
    conn: &mut PgConnection,
    key: &str,
) -> Result<Option<PointLedgerRow>, AppError> {
    sqlx::query_as(
        "SELECT id, user_id, biz_type, change_amount, balance_after, biz_id, \
         idempotency_key, remark, created_at FROM point_ledger WHERE idempotency_key = $1",
    )
    .bind(key)
    .fetch_optional(conn)
    .await
    .map_err(db_error)
}

async fn find_balance_ledger_by_key(
    conn: &mut PgConnection,
    key: &str,
) -> Result<Option<BalanceLedgerRow>, AppError> {
    sqlx::query_as(
        "SELECT id, user_id, biz_type, change_cents, balance_after_cents, biz_id, \
         idempotency_key, remark, created_at FROM balance_ledger WHERE idempotency_key = $1",
    )
    .bind(key)
    .fetch_optional(conn)
    .await
    .map_err(db_error)
}

async fn write_operation_log<'e, E: sqlx::PgExecutor<'e>>(
    executor: E,
    log: &OpLog,
) -> Result<(), sqlx::Error> {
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

// ---------------- 通用映射辅助 ----------------

fn truncate_chars(value: &str, max: usize) -> String {
    value.chars().take(max).collect()
}

fn normalize_ledger_page(query: &LedgerQuery) -> (u32, u32) {
    let page = query.page.unwrap_or(1).max(1);
    let page_size = query
        .page_size
        .unwrap_or(LEDGER_PAGE_SIZE)
        .clamp(1, LEDGER_MAX_PAGE_SIZE);
    (page, page_size)
}

fn normalized_biz_type(query: &LedgerQuery) -> Option<String> {
    query
        .biz_type
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn login_reason(agreement_version: Option<&str>) -> String {
    match agreement_version {
        Some(version) => truncate_chars(&format!("微信登录（协议版本 {version}）"), 100),
        None => "微信登录".to_string(),
    }
}

fn db_error(err: sqlx::Error) -> AppError {
    if let sqlx::Error::Database(db) = &err {
        let constraint = db.constraint().unwrap_or_default();
        if constraint.contains("uk_user_phone_hash") {
            return AppError::conflict("PHONE_EXISTS", "该手机号已存在");
        }
        if constraint.contains("uk_identity_openid") {
            return openid_bound_other();
        }
        if constraint.contains("ck_balance_non_negative") {
            return insufficient_balance();
        }
        if constraint.contains("ck_point_balance_non_negative") {
            return insufficient_points();
        }
    }
    tracing::error!(error = %err, "user database error");
    AppError::internal("数据库操作失败")
}

fn map_wechat_error(err: WechatError) -> AppError {
    match err {
        WechatError::InvalidCode => code_invalid(),
        WechatError::PhoneAuthDenied | WechatError::PhoneDecryptFailed => phone_auth_failed(),
        WechatError::NotConfigured => AppError::service_unavailable(
            "WECHAT_NOT_CONFIGURED",
            "微信登录能力未配置，请联系管理员",
        ),
        WechatError::ConfigDecrypt(code) => AppError::new(
            ErrorKind::ServiceUnavailable,
            if code.is_empty() {
                "PLATFORM_SECRET_DECRYPT_FAILED".to_string()
            } else {
                code
            },
            "平台参数解密失败，请检查 CONFIG_ENCRYPTION_KEY",
        ),
        WechatError::Upstream(message) => {
            tracing::warn!(error = %message, "wechat upstream error");
            AppError::service_unavailable("WECHAT_UPSTREAM_ERROR", "微信服务暂时不可用，请稍后重试")
        }
    }
}

fn map_oss_error(err: OssError) -> AppError {
    match err {
        OssError::NotConfigured => {
            AppError::service_unavailable("OSS_NOT_CONFIGURED", "OSS 未配置，无法上传头像")
        }
        OssError::NotFound(key) => {
            tracing::warn!(object_key = %key, "avatar object not found");
            AppError::bad_request("AVATAR_OBJECT_MISSING", "OSS 中未找到已上传头像")
        }
        OssError::Remote { code, message } => {
            tracing::warn!(%code, %message, "oss gateway error");
            AppError::service_unavailable("OSS_UNAVAILABLE", "OSS 调用失败，请稍后重试")
        }
    }
}

fn unauthorized() -> AppError {
    AppError::new(
        ErrorKind::Unauthorized,
        "UNAUTHORIZED",
        "未登录或缺少会话令牌",
    )
}

fn session_expired() -> AppError {
    AppError::new(
        ErrorKind::Unauthorized,
        "SESSION_EXPIRED",
        "登录态已失效，请重新登录",
    )
}

fn code_invalid() -> AppError {
    AppError::new(
        ErrorKind::Unauthorized,
        "CODE_INVALID",
        "登录凭证无效或已过期，请重试",
    )
}

fn account_disabled() -> AppError {
    AppError::new(
        ErrorKind::Forbidden,
        "ACCOUNT_DISABLED",
        "账号已被禁用，请联系客服",
    )
}

fn phone_auth_failed() -> AppError {
    AppError::bad_request("PHONE_AUTH_FAILED", "手机号授权失败或已取消，请重新授权")
        .with_details(json!({ "retryable": true }))
}

fn openid_bound_other() -> AppError {
    AppError::conflict("OPENID_BOUND_OTHER", "该微信已绑定其他账号")
}

fn user_not_found() -> AppError {
    AppError::not_found("USER_NOT_FOUND", "用户不存在")
}

fn idempotency_conflict() -> AppError {
    AppError::conflict("IDEMPOTENCY_CONFLICT", "幂等键已被其他请求占用")
}

fn insufficient_balance() -> AppError {
    AppError::conflict("INSUFFICIENT_BALANCE", "余额不足")
}

fn insufficient_points() -> AppError {
    AppError::conflict("INSUFFICIENT_POINTS", "积分余额不足")
}

const USER_SESSION_TOUCH_SQL: &str = "UPDATE user_session SET last_seen_at = $2 \
     WHERE id = $1 AND last_seen_at <= $2 - interval '30 seconds'";

pub(crate) fn user_session_expired(
    revoked_at: Option<DateTime<Utc>>,
    expires_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> bool {
    revoked_at.is_some() || now >= expires_at
}

#[cfg(test)]
mod perf_batch1_user_session_tests {
    use super::*;
    use crate::settings::service::session_last_seen_stale;

    #[test]
    fn perf_mp_session_throttle_and_7d_expiry_independence() {
        let now = Utc::now();
        // 前台 7 天 expires_at 判定不受 last_seen_at 5 天前影响：未过期，但因超过 30 秒触发 touch
        let last_seen_5d = now - Duration::days(5);
        let expires_future = now + Duration::days(2);
        assert!(!user_session_expired(None, expires_future, now));
        assert!(session_last_seen_stale(last_seen_5d, now));

        // 7 天到期临界：now >= expires_at
        assert!(user_session_expired(None, now, now));
        assert!(user_session_expired(None, now - Duration::seconds(1), now));
        assert!(!user_session_expired(
            None,
            now + Duration::milliseconds(1),
            now
        ));

        // 已撤销：即使 expires_at 未到期也不放行
        assert!(user_session_expired(
            Some(now - Duration::seconds(1)),
            now + Duration::days(7),
            now
        ));

        // 刚更新过不 touch；恰好 30 秒与超过 30 秒均 touch；SQL 守护同样为闭区间 30 秒
        assert!(!session_last_seen_stale(now, now));
        assert!(session_last_seen_stale(now - Duration::seconds(30), now));
        assert!(!session_last_seen_stale(now - Duration::seconds(29), now));
        assert!(USER_SESSION_TOUCH_SQL
            .contains("WHERE id = $1 AND last_seen_at <= $2 - interval '30 seconds'"));
    }
}
