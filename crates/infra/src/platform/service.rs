//! 平台参数服务：读取视图、按组原子保存、删除回落 env、自检与审计。
//!
//! 保存事务内使用 advisory lock 串行化平台参数写入，提交前从事务内读取全量行并逐行解密校验，
//! 校验失败整组回滚；提交成功后原子替换运行时内存快照（无需重启）并自动执行本地自检。

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::{PgExecutor, PgPool};

use shop_domain::platform::*;
use shop_domain::product::{AppError, ErrorKind};
use shop_domain::settings::{AuthenticatedAdmin, RequestMeta};

use super::cert::{
    cert_expiry_status, inspect_platform_key, inspect_private_key, CertExpiryStatus,
};
use super::crypto::{config_key_from_env, encrypt_config_value};
use super::provider::{
    db_error, fetch_all_rows_with, verify_rows_decryptable, PlatformConfigProvider,
};
use super::self_check::{build_metadata, run_local_self_check, validate_field_value};

/// 平台参数写入串行化 advisory lock 常量。
const PLATFORM_WRITE_LOCK_ID: i64 = 7_122_026_122_700;
/// 非超管 DELETE 未知字段时写入审计的固定归一化标记（不记原始路径片段）。
const UNKNOWN_FIELD_AUDIT_OBJECT: &str = "unknown_field";

#[derive(Clone)]
pub struct PlatformSettingsService {
    provider: Arc<PlatformConfigProvider>,
}

impl PlatformSettingsService {
    pub fn new(pool: PgPool) -> Self {
        let provider = Arc::new(PlatformConfigProvider::new(pool, config_key_from_env()));
        Self { provider }
    }

    pub fn new_with_provider(provider: Arc<PlatformConfigProvider>) -> Self {
        Self { provider }
    }

    pub fn provider(&self) -> Arc<PlatformConfigProvider> {
        self.provider.clone()
    }

    pub async fn reload(&self) -> Result<(), AppError> {
        self.provider.reload().await
    }

    // ---------------- 读取 ----------------

    pub async fn get_settings(&self) -> Result<PlatformSettingsResponse, AppError> {
        let now = Utc::now();
        self.provider.reload().await?;
        let report = match self.provider.last_self_check() {
            Some(report) => report,
            None => {
                let report = run_local_self_check(&self.provider, now)?;
                self.provider.set_last_self_check(report.clone());
                report
            }
        };
        build_settings_view(&self.provider, report, now)
    }

    pub async fn run_self_check(&self) -> Result<PlatformSelfCheckReport, AppError> {
        let now = Utc::now();
        self.provider.reload().await?;
        let report = run_local_self_check(&self.provider, now)?;
        self.provider.set_last_self_check(report.clone());
        Ok(report)
    }

    // ---------------- 写入：按组原子保存 ----------------

    pub async fn update_group(
        &self,
        principal: &AuthenticatedAdmin,
        req: PlatformUpdateRequest,
        meta: &RequestMeta,
    ) -> Result<PlatformUpdateResponse, AppError> {
        let action = "platform.config_update";
        let req = PlatformUpdateRequest {
            group: req.group,
            values: req
                .values
                .into_iter()
                .map(|(key, value)| {
                    (
                        canonical_field_key(&key).map(str::to_string).unwrap_or(key),
                        value,
                    )
                })
                .collect(),
        };
        let requested_fields = known_fields(&req.values);
        let before_sources = self.sources_of(&requested_fields);

        if !principal.is_super {
            let _ = self
                .audit_failure(
                    principal,
                    action,
                    Some("group"),
                    None,
                    &requested_fields,
                    &before_sources,
                    "SUPER_ADMIN_ONLY",
                    meta,
                )
                .await;
            return Err(AppError::new(
                ErrorKind::Forbidden,
                "SUPER_ADMIN_ONLY",
                "平台参数写操作仅超级管理员可执行",
            ));
        }

        let Some(group) = PlatformGroup::parse(&req.group) else {
            let _ = self
                .audit_failure(
                    principal,
                    action,
                    None,
                    None,
                    &requested_fields,
                    &before_sources,
                    "INVALID_GROUP",
                    meta,
                )
                .await;
            return Err(AppError::new(
                ErrorKind::BadRequest,
                "INVALID_GROUP",
                "分组仅支持 miniprogram / pay / share",
            )
            .with_field("group")
            .with_details(json!({ "allowed": ["miniprogram", "pay", "share"] })));
        };
        let object_label = group.as_str().to_string();

        if req.values.is_empty() {
            let _ = self
                .audit_failure(
                    principal,
                    action,
                    Some(&object_label),
                    Some(&object_label),
                    &requested_fields,
                    &before_sources,
                    "EMPTY_VALUES",
                    meta,
                )
                .await;
            return Err(
                AppError::new(ErrorKind::BadRequest, "EMPTY_VALUES", "至少提交一个字段")
                    .with_field("values")
                    .with_details(json!({ "group": group.as_str() })),
            );
        }

        let now = Utc::now();
        let mut validated: Vec<(String, String, Value, ConfigSource)> = Vec::new();
        for (field, raw) in &req.values {
            let Some(spec) = field_spec(field) else {
                let _ = self
                    .audit_failure(
                        principal,
                        action,
                        Some(&object_label),
                        Some(&object_label),
                        &requested_fields,
                        &before_sources,
                        "UNKNOWN_PLATFORM_FIELD",
                        meta,
                    )
                    .await;
                return Err(AppError::new(
                    ErrorKind::BadRequest,
                    "UNKNOWN_PLATFORM_FIELD",
                    "未知的平台参数字段",
                )
                .with_field(field.clone()));
            };
            if spec.group != group {
                let _ = self
                    .audit_failure(
                        principal,
                        action,
                        Some(&object_label),
                        Some(&object_label),
                        &requested_fields,
                        &before_sources,
                        "FIELD_GROUP_MISMATCH",
                        meta,
                    )
                    .await;
                return Err(AppError::new(
                    ErrorKind::BadRequest,
                    "FIELD_GROUP_MISMATCH",
                    "字段不属于所选分组",
                )
                .with_field(field.clone())
                .with_details(json!({
                    "field": field,
                    "expected_group": spec.group.as_str(),
                    "group": group.as_str(),
                })));
            }
            match validate_field_value(field, raw, now) {
                Ok(checked) => {
                    let before = self.provider.source(field);
                    validated.push((field.clone(), checked.normalized, checked.metadata, before));
                }
                Err(err) => {
                    let _ = self
                        .audit_failure(
                            principal,
                            action,
                            Some(&object_label),
                            Some(&object_label),
                            &requested_fields,
                            &before_sources,
                            &err.code,
                            meta,
                        )
                        .await;
                    return Err(err);
                }
            }
        }

        let updated_fields: Vec<String> = validated
            .iter()
            .map(|(field, _, _, _)| field.clone())
            .collect();
        let before_sources: BTreeMap<String, String> = validated
            .iter()
            .map(|(field, _, _, source)| (field.clone(), source.as_str().to_string()))
            .collect();
        let after_sources: BTreeMap<String, String> = validated
            .iter()
            .map(|(field, _, _, _)| (field.clone(), ConfigSource::Db.as_str().to_string()))
            .collect();

        let mut tx = self.provider.pool().begin().await.map_err(db_error)?;
        if let Err(err) = sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(PLATFORM_WRITE_LOCK_ID)
            .execute(&mut *tx)
            .await
        {
            tx.rollback().await.ok();
            let app_err = db_error(err);
            let _ = self
                .audit_failure(
                    principal,
                    action,
                    Some(&object_label),
                    Some(&object_label),
                    &updated_fields,
                    &before_sources,
                    &app_err.code,
                    meta,
                )
                .await;
            return Err(app_err);
        }
        for (field, normalized, metadata, _) in &validated {
            let cipher = match encrypt_config_value(normalized, self.provider.key()) {
                Ok(cipher) => cipher,
                Err(err) => {
                    tx.rollback().await.ok();
                    let _ = self
                        .audit_failure(
                            principal,
                            action,
                            Some(&object_label),
                            Some(&object_label),
                            &updated_fields,
                            &before_sources,
                            &err.code,
                            meta,
                        )
                        .await;
                    return Err(err);
                }
            };
            let result = sqlx::query(
                "INSERT INTO platform_config \
                 (field, group_code, cipher_text, metadata, version, updated_by, \
                  updated_by_name, created_at, updated_at) \
                 VALUES ($1, $2, $3, $4, 1, $5, $6, now(), now()) \
                 ON CONFLICT (field) DO UPDATE SET \
                  group_code = EXCLUDED.group_code, \
                  cipher_text = EXCLUDED.cipher_text, \
                  metadata = EXCLUDED.metadata, \
                  version = platform_config.version + 1, \
                  updated_by = EXCLUDED.updated_by, \
                  updated_by_name = EXCLUDED.updated_by_name, \
                  updated_at = now()",
            )
            .bind(field)
            .bind(group.as_str())
            .bind(&cipher)
            .bind(metadata)
            .bind(principal.operator_id)
            .bind(truncate_chars(&principal.operator_name, 32))
            .execute(&mut *tx)
            .await;
            if let Err(err) = result {
                tx.rollback().await.ok();
                let app_err = db_error(err);
                let _ = self
                    .audit_failure(
                        principal,
                        action,
                        Some(&object_label),
                        Some(&object_label),
                        &updated_fields,
                        &before_sources,
                        &app_err.code,
                        meta,
                    )
                    .await;
                return Err(app_err);
            }
        }

        // 提交前切换校验：从事务内读取全量行并逐行解密，失败整组回滚并保留旧运行时值。
        let rows = match fetch_all_rows_with(&mut *tx).await {
            Ok(rows) => rows,
            Err(err) => {
                tx.rollback().await.ok();
                let app_err = db_error(err);
                let _ = self
                    .audit_failure(
                        principal,
                        action,
                        Some(&object_label),
                        Some(&object_label),
                        &updated_fields,
                        &before_sources,
                        &app_err.code,
                        meta,
                    )
                    .await;
                return Err(app_err);
            }
        };
        if let Err(err) = verify_rows_decryptable(&rows, self.provider.key()) {
            tx.rollback().await.ok();
            let _ = self
                .audit_failure(
                    principal,
                    action,
                    Some(&object_label),
                    Some(&object_label),
                    &updated_fields,
                    &before_sources,
                    &err.code,
                    meta,
                )
                .await;
            return Err(err);
        }
        let before_payload = source_payload(&updated_fields, &before_sources, "source_before");
        let after_payload = source_payload(&updated_fields, &after_sources, "source_after");
        if let Err(err) = insert_audit_with_executor(
            &mut *tx,
            &PlatformAudit {
                actor: principal,
                action,
                object_type: "platform_config",
                object_id: Some(&object_label),
                object_label: Some(&object_label),
                before: Some(before_payload),
                after: Some(after_payload),
                result: 1,
                error_code: None,
                meta,
            },
        )
        .await
        {
            tx.rollback().await.ok();
            let app_err = db_error(err);
            let _ = self
                .audit_failure(
                    principal,
                    action,
                    Some(&object_label),
                    Some(&object_label),
                    &updated_fields,
                    &before_sources,
                    &app_err.code,
                    meta,
                )
                .await;
            return Err(app_err);
        }
        if let Err(err) = tx.commit().await {
            let app_err = db_error(err);
            let _ = self
                .audit_failure(
                    principal,
                    action,
                    Some(&object_label),
                    Some(&object_label),
                    &updated_fields,
                    &before_sources,
                    &app_err.code,
                    meta,
                )
                .await;
            return Err(app_err);
        }

        // 提交成功：原子切换运行时快照并自动自检（无需重启）。
        self.provider.install_rows(rows);
        let checked_at = Utc::now();
        let report = match run_local_self_check(&self.provider, checked_at) {
            Ok(report) => report,
            Err(err) => {
                tracing::error!(code = %err.code, "platform post-save self check failed to run");
                PlatformSelfCheckReport {
                    checked_at,
                    overall: "fail".to_string(),
                    items: Vec::new(),
                    unverified: Vec::new(),
                }
            }
        };
        self.provider.set_last_self_check(report.clone());
        let sources: BTreeMap<String, String> = after_sources.clone();
        let settings = build_settings_view(&self.provider, report.clone(), checked_at)?;
        Ok(PlatformUpdateResponse {
            saved: true,
            group: group.as_str().to_string(),
            updated_fields,
            sources,
            self_check: report,
            settings,
        })
    }

    // ---------------- 删除：回落 env ----------------

    pub async fn delete_field(
        &self,
        principal: &AuthenticatedAdmin,
        field: &str,
        confirm: bool,
        meta: &RequestMeta,
    ) -> Result<PlatformDeleteResponse, AppError> {
        let action = "platform.config_delete";
        let field = canonical_field_key(field).unwrap_or(field);
        let known = field_spec(field).is_some();
        let fields_vec = if known {
            vec![field.to_string()]
        } else {
            Vec::new()
        };
        let before_sources = self.sources_of(&fields_vec);
        // 非超管越权尝试的审计对象只记规范字段名；未知路径片段记为固定标记，不落原始路径。
        let denied_audit_object = if known {
            field
        } else {
            UNKNOWN_FIELD_AUDIT_OBJECT
        };

        if !principal.is_super {
            let _ = self
                .audit_failure(
                    principal,
                    action,
                    Some(denied_audit_object),
                    Some(denied_audit_object),
                    &fields_vec,
                    &before_sources,
                    "SUPER_ADMIN_ONLY",
                    meta,
                )
                .await;
            return Err(AppError::new(
                ErrorKind::Forbidden,
                "SUPER_ADMIN_ONLY",
                "平台参数写操作仅超级管理员可执行",
            ));
        }
        let Some(spec) = field_spec(field) else {
            let _ = self
                .audit_failure(
                    principal,
                    action,
                    None,
                    None,
                    &fields_vec,
                    &before_sources,
                    "UNKNOWN_PLATFORM_FIELD",
                    meta,
                )
                .await;
            return Err(AppError::not_found(
                "UNKNOWN_PLATFORM_FIELD",
                "未知的平台参数字段",
            ));
        };
        if !confirm {
            let _ = self
                .audit_failure(
                    principal,
                    action,
                    Some(field),
                    Some(spec.key),
                    &fields_vec,
                    &before_sources,
                    "CONFIRM_REQUIRED",
                    meta,
                )
                .await;
            return Err(AppError::new(
                ErrorKind::BadRequest,
                "CONFIRM_REQUIRED",
                "删除库内值并回落 env 需要 confirm=true",
            )
            .with_field("confirm"));
        }

        let mut tx = self.provider.pool().begin().await.map_err(db_error)?;
        if let Err(err) = sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(PLATFORM_WRITE_LOCK_ID)
            .execute(&mut *tx)
            .await
        {
            tx.rollback().await.ok();
            let app_err = db_error(err);
            let _ = self
                .audit_failure(
                    principal,
                    action,
                    Some(field),
                    Some(field),
                    &fields_vec,
                    &before_sources,
                    &app_err.code,
                    meta,
                )
                .await;
            return Err(app_err);
        }
        let deleted: Option<(String, String)> = match sqlx::query_as(
            "DELETE FROM platform_config WHERE field = $1 RETURNING field, group_code",
        )
        .bind(field)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(rows) => rows,
            Err(err) => {
                tx.rollback().await.ok();
                let app_err = db_error(err);
                let _ = self
                    .audit_failure(
                        principal,
                        action,
                        Some(field),
                        Some(field),
                        &fields_vec,
                        &before_sources,
                        &app_err.code,
                        meta,
                    )
                    .await;
                return Err(app_err);
            }
        };
        let Some(_) = deleted else {
            tx.rollback().await.ok();
            let _ = self
                .audit_failure(
                    principal,
                    action,
                    Some(field),
                    Some(field),
                    &fields_vec,
                    &before_sources,
                    "PLATFORM_CONFIG_NOT_FOUND",
                    meta,
                )
                .await;
            return Err(AppError::not_found(
                "PLATFORM_CONFIG_NOT_FOUND",
                "该字段在库内没有配置值",
            ));
        };

        let rows = match fetch_all_rows_with(&mut *tx).await {
            Ok(rows) => rows,
            Err(err) => {
                tx.rollback().await.ok();
                let app_err = db_error(err);
                let _ = self
                    .audit_failure(
                        principal,
                        action,
                        Some(field),
                        Some(field),
                        &fields_vec,
                        &before_sources,
                        &app_err.code,
                        meta,
                    )
                    .await;
                return Err(app_err);
            }
        };
        if let Err(err) = verify_rows_decryptable(&rows, self.provider.key()) {
            tx.rollback().await.ok();
            let _ = self
                .audit_failure(
                    principal,
                    action,
                    Some(field),
                    Some(field),
                    &fields_vec,
                    &before_sources,
                    &err.code,
                    meta,
                )
                .await;
            return Err(err);
        }
        let new_source = self.provider.env_source(field);
        let after_sources: BTreeMap<String, String> =
            [(field.to_string(), new_source.as_str().to_string())].into();
        let before_payload = source_payload(&fields_vec, &before_sources, "source_before");
        let after_payload = source_payload(&fields_vec, &after_sources, "source_after");
        if let Err(err) = insert_audit_with_executor(
            &mut *tx,
            &PlatformAudit {
                actor: principal,
                action,
                object_type: "platform_config",
                object_id: Some(field),
                object_label: Some(field),
                before: Some(before_payload),
                after: Some(after_payload),
                result: 1,
                error_code: None,
                meta,
            },
        )
        .await
        {
            tx.rollback().await.ok();
            let app_err = db_error(err);
            let _ = self
                .audit_failure(
                    principal,
                    action,
                    Some(field),
                    Some(field),
                    &fields_vec,
                    &before_sources,
                    &app_err.code,
                    meta,
                )
                .await;
            return Err(app_err);
        }
        if let Err(err) = tx.commit().await {
            let app_err = db_error(err);
            let _ = self
                .audit_failure(
                    principal,
                    action,
                    Some(field),
                    Some(field),
                    &fields_vec,
                    &before_sources,
                    &app_err.code,
                    meta,
                )
                .await;
            return Err(app_err);
        }

        self.provider.install_rows(rows);
        let checked_at = Utc::now();
        let report = match run_local_self_check(&self.provider, checked_at) {
            Ok(report) => report,
            Err(err) => {
                tracing::error!(code = %err.code, "platform post-delete self check failed to run");
                PlatformSelfCheckReport {
                    checked_at,
                    overall: "fail".to_string(),
                    items: Vec::new(),
                    unverified: Vec::new(),
                }
            }
        };
        self.provider.set_last_self_check(report.clone());
        let settings = build_settings_view(&self.provider, report.clone(), checked_at)?;
        Ok(PlatformDeleteResponse {
            deleted: true,
            field: field.to_string(),
            source: new_source.as_str().to_string(),
            self_check: report,
            settings,
        })
    }

    // ---------------- 审计 ----------------

    fn sources_of(&self, fields: &[String]) -> BTreeMap<String, String> {
        fields
            .iter()
            .map(|field| {
                (
                    field.clone(),
                    self.provider.source(field).as_str().to_string(),
                )
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    async fn audit_failure(
        &self,
        principal: &AuthenticatedAdmin,
        action: &str,
        object_id: Option<&str>,
        object_label: Option<&str>,
        fields: &[String],
        sources: &BTreeMap<String, String>,
        error_code: &str,
        meta: &RequestMeta,
    ) -> Result<(), sqlx::Error> {
        let before = source_payload(fields, sources, "source_before");
        let after = json!({ "fields": fields, "result": "failed" });
        let audit = PlatformAudit {
            actor: principal,
            action,
            object_type: "platform_config",
            object_id,
            object_label,
            before: Some(before),
            after: Some(after),
            result: 0,
            error_code: Some(error_code),
            meta,
        };
        match insert_audit_with_executor(self.provider.pool(), &audit).await {
            Ok(()) => Ok(()),
            Err(err) => {
                tracing::error!(error = %err, "write platform failure audit failed");
                Err(err)
            }
        }
    }
}

fn known_fields(values: &BTreeMap<String, String>) -> Vec<String> {
    values
        .keys()
        .filter(|key| field_spec(key).is_some())
        .cloned()
        .collect()
}

/// 审计载荷只含字段名与来源：同时提供 `sources` 与 `source_before/source_after` 兼容读取，
/// 绝不包含值、掩码、长度、指纹、PEM 或证书序列号。
fn source_payload(fields: &[String], sources: &BTreeMap<String, String>, side_key: &str) -> Value {
    let mut sorted_fields = fields.to_vec();
    sorted_fields.sort();
    let mut payload = json!({
        "fields": sorted_fields,
        "sources": sources,
    });
    if let Some(obj) = payload.as_object_mut() {
        obj.insert(side_key.to_string(), json!(sources));
    }
    payload
}

fn truncate_chars(value: &str, max: usize) -> String {
    value.chars().take(max).collect()
}

struct PlatformAudit<'a> {
    actor: &'a AuthenticatedAdmin,
    action: &'a str,
    object_type: &'a str,
    object_id: Option<&'a str>,
    object_label: Option<&'a str>,
    before: Option<Value>,
    after: Option<Value>,
    result: i16,
    error_code: Option<&'a str>,
    meta: &'a RequestMeta,
}

async fn insert_audit_with_executor<'e, E: PgExecutor<'e>>(
    executor: E,
    audit: &PlatformAudit<'_>,
) -> Result<(), sqlx::Error> {
    let actor_id = Some(audit.actor.operator_id);
    let actor_name = truncate_chars(&audit.actor.operator_name, 32);
    let actor_role = truncate_chars(&audit.actor.role_name, 20);
    let object_id = audit.object_id.map(|value| truncate_chars(value, 64));
    let object_label = audit.object_label.map(|value| truncate_chars(value, 80));
    let error_code = audit.error_code.map(|value| truncate_chars(value, 40));
    let request_id = Some(truncate_chars(&audit.meta.request_id, 40));
    let ip = audit
        .meta
        .ip
        .clone()
        .filter(|value| value.parse::<std::net::IpAddr>().is_ok());
    let user_agent = audit
        .meta
        .user_agent
        .as_ref()
        .map(|value| truncate_chars(value, 255));
    sqlx::query(
        "INSERT INTO operation_log \
         (actor_id, actor_name, actor_role, module, action, object_type, object_id, object_label, \
          before_json, after_json, result, error_code, request_id, ip, user_agent, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14::inet, $15, $16)",
    )
    .bind(actor_id)
    .bind(actor_name)
    .bind(actor_role)
    .bind(PLATFORM_AUDIT_MODULE)
    .bind(audit.action)
    .bind(audit.object_type)
    .bind(object_id)
    .bind(object_label)
    .bind(audit.before.clone())
    .bind(audit.after.clone())
    .bind(audit.result)
    .bind(error_code)
    .bind(request_id)
    .bind(ip)
    .bind(user_agent)
    .bind(Utc::now())
    .execute(executor)
    .await?;
    Ok(())
}

// ---------------- 视图构建 ----------------

fn build_settings_view(
    provider: &PlatformConfigProvider,
    report: PlatformSelfCheckReport,
    now: DateTime<Utc>,
) -> Result<PlatformSettingsResponse, AppError> {
    let mut groups = Vec::new();
    for group in PLATFORM_GROUPS {
        let mut fields = Vec::new();
        for spec in PLATFORM_FIELDS.iter().filter(|spec| spec.group == group) {
            let (value, source) = provider.resolve(spec.key)?;
            let row = provider.row_snapshot(spec.key);
            let metadata = if let Some(row) = row.as_ref() {
                let stored = row.metadata.clone();
                if stored.as_object().map(|obj| obj.is_empty()).unwrap_or(true) {
                    None
                } else {
                    Some(enrich_key_metadata(spec.key, stored, now))
                }
            } else if let Some(value) = value.as_deref() {
                value_metadata(spec.key, value, now)
            } else {
                None
            };
            let masked = value
                .as_deref()
                .map(|value| mask_platform_value(spec, value));
            fields.push(PlatformFieldView {
                field: spec.key.to_string(),
                label: spec.label.to_string(),
                group: spec.group.as_str().to_string(),
                sensitive: spec.sensitive,
                configured: value.is_some(),
                masked,
                source: source.as_str().to_string(),
                metadata,
                version: row.as_ref().map(|row| row.version),
                updated_by_name: row
                    .as_ref()
                    .map(|row| row.updated_by_name.clone())
                    .filter(|name| !name.is_empty()),
                updated_at: row.as_ref().map(|row| row.updated_at),
            });
        }
        groups.push(PlatformGroupView {
            group: group.as_str().to_string(),
            label: group.label().to_string(),
            fields,
        });
    }
    Ok(PlatformSettingsResponse {
        groups,
        last_self_check: report,
    })
}

fn value_metadata(field: &str, value: &str, now: DateTime<Utc>) -> Option<Value> {
    let metadata = match field {
        "wechat_pay_private_key" => {
            let info = inspect_private_key(value, true).ok()?;
            serde_json::to_value(info).ok()?
        }
        "wechat_pay_platform_public_key" => {
            let info = inspect_platform_key(value, true).ok()?;
            serde_json::to_value(info).ok()?
        }
        _ => return None,
    };
    Some(enrich_key_metadata(field, metadata, now))
}

fn enrich_key_metadata(field: &str, mut metadata: Value, now: DateTime<Utc>) -> Value {
    if field != "wechat_pay_platform_public_key" {
        return metadata;
    }
    let Ok(info) = serde_json::from_value::<super::cert::PlatformKeyInfo>(metadata.clone()) else {
        return metadata;
    };
    let (status, days_left) = match cert_expiry_status(&info, now) {
        None => ("no_expiry", None),
        Some(CertExpiryStatus::Valid { days_left }) => ("valid", Some(days_left)),
        Some(CertExpiryStatus::Warn30 { days_left }) => ("warn_30d", Some(days_left)),
        Some(CertExpiryStatus::Warn7 { days_left }) => ("warn_7d", Some(days_left)),
        Some(CertExpiryStatus::Expired { days_left }) => ("expired", Some(days_left)),
    };
    if let Some(obj) = metadata.as_object_mut() {
        // 历史落库 JSONB 中可能为 UTC `Z` 字符串，读取出口统一归一化为 `+08:00`（不做数据迁移）。
        if let Some(ts) = info.not_before {
            obj.insert(
                "not_before".to_string(),
                json!(shop_domain::time::format_iso8601_beijing(ts)),
            );
        }
        if let Some(ts) = info.not_after {
            obj.insert(
                "not_after".to_string(),
                json!(shop_domain::time::format_iso8601_beijing(ts)),
            );
        }
        obj.insert("expiry_status".to_string(), json!(status));
        if let Some(days) = days_left {
            obj.insert("days_remaining".to_string(), json!(days));
        }
    }
    metadata
}

/// 供启动校验与测试使用的辅助：构建单字段视图（不触达数据库，仅运行时快照）。
pub fn resolve_metadata_for_test(field: &str, value: &str) -> Option<Value> {
    build_metadata(field, value).ok()
}

/// 从库中读取行（供生产启动校验重载后检查缺失字段）。
pub async fn reload_and_collect_missing(
    provider: &PlatformConfigProvider,
) -> Result<Vec<(&'static str, &'static str)>, AppError> {
    provider.reload().await?;
    let mut missing = Vec::new();
    for key in PRODUCTION_REQUIRED_PLATFORM_FIELDS {
        let (value, _) = provider.resolve(key)?;
        if value.is_none() {
            if let Some(spec) = field_spec(key) {
                missing.push((spec.key, spec.env_name));
            }
        }
    }
    Ok(missing)
}

/// 删除操作后当前来源文案（测试与响应复用）。
pub fn source_label(source: ConfigSource) -> String {
    source.as_str().to_string()
}

#[cfg(test)]
mod time_meta_tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn enrich_key_metadata_normalizes_legacy_utc_z_strings_to_beijing_offset() {
        let now = Utc.with_ymd_and_hms(2026, 12, 29, 3, 0, 0).unwrap();
        let legacy = json!({
            "pem_type": "certificate",
            "rsa_bits": 2048,
            "serial_no": "1A2B",
            "not_before": "2025-01-01T00:00:00Z",
            "not_after": "2035-01-01T00:00:00Z",
            "fingerprint": "a".repeat(64)
        });
        let enriched = enrich_key_metadata("wechat_pay_platform_public_key", legacy, now);
        assert_eq!(enriched["not_before"], "2025-01-01T08:00:00+08:00");
        assert_eq!(enriched["not_after"], "2035-01-01T08:00:00+08:00");
        assert_eq!(enriched["fingerprint"], "a".repeat(64));
        assert_eq!(enriched["serial_no"], "1A2B");
        assert_eq!(enriched["expiry_status"], "valid");

        // 非证书字段不改动
        let plain = json!({ "foo": "bar" });
        assert_eq!(
            enrich_key_metadata("wechat_app_secret", plain.clone(), now),
            plain
        );
    }
}
