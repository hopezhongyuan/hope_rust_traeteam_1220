//! 12 用户标签领域模型、规则白名单校验、权限码与外部引用契约。

use std::collections::HashSet;

use async_trait::async_trait;
use chrono::{DateTime, TimeZone, Utc};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::product::AppError;

pub const TAG_LAYER_TRADE: &str = "trade";
pub const TAG_LAYER_BEHAVIOR: &str = "behavior";
pub const TAG_LAYER_SOURCE: &str = "source";
pub const TAG_LAYER_MANUAL: &str = "manual";

pub const TAG_STATUS_ENABLED: &str = "enabled";
pub const TAG_STATUS_DISABLED: &str = "disabled";
pub const TAG_STATUS_MERGED: &str = "merged";

pub const TAG_MEMBER_SOURCE_AUTO: &str = "auto";
pub const TAG_MEMBER_SOURCE_MANUAL: &str = "manual";
pub const TAG_MEMBER_SOURCE_MERGE: &str = "merge";

pub const TAG_MAX_TOTAL: i64 = 100;
pub const TAG_MAX_PER_USER: i64 = 20;
pub const TAG_NAME_MAX_CHARS: usize = 16;
pub const TAG_REASON_MAX_CHARS: usize = 100;
pub const TAG_DESC_MAX_CHARS: usize = 200;
pub const TAG_RULE_MAX_CONDITIONS: usize = 5;
pub const TAG_RULE_MAX_ATTEMPTS: u32 = 3;

pub const PERM_TAG_READ: &str = "tag:read";
pub const PERM_TAG_MANAGE: &str = "tag:manage";
pub const PERM_TAG_ASSIGN: &str = "tag:assign";

pub fn is_valid_layer(layer: &str) -> bool {
    matches!(
        layer,
        TAG_LAYER_TRADE | TAG_LAYER_BEHAVIOR | TAG_LAYER_SOURCE | TAG_LAYER_MANUAL
    )
}

pub fn is_auto_layer(layer: &str) -> bool {
    matches!(
        layer,
        TAG_LAYER_TRADE | TAG_LAYER_BEHAVIOR | TAG_LAYER_SOURCE
    )
}

pub fn validate_layer(layer: &str) -> Result<(), AppError> {
    if is_valid_layer(layer) {
        Ok(())
    } else {
        Err(AppError::validation(
            "layer",
            "标签层须为 trade/behavior/source/manual",
        ))
    }
}

pub fn normalize_tag_name(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    let len = trimmed.chars().count();
    if (1..=TAG_NAME_MAX_CHARS).contains(&len) {
        Ok(trimmed.to_string())
    } else {
        Err(
            AppError::validation("name", "标签名称 trim 后需为 1–16 个字")
                .with_details(serde_json::json!({"limit": TAG_NAME_MAX_CHARS, "length": len})),
        )
    }
}

pub fn normalize_reason(reason: Option<&str>, required: bool) -> Result<Option<String>, AppError> {
    let trimmed = reason.unwrap_or("").trim();
    if trimmed.is_empty() {
        return if required {
            Err(AppError::validation("reason", "移除标签必须填写原因"))
        } else {
            Ok(None)
        };
    }
    let len = trimmed.chars().count();
    if len > TAG_REASON_MAX_CHARS {
        return Err(AppError::validation("reason", "打标原因不能超过 100 字")
            .with_details(serde_json::json!({"limit": TAG_REASON_MAX_CHARS, "length": len})));
    }
    Ok(Some(trimmed.to_string()))
}

pub fn normalize_description(raw: Option<&str>) -> Result<String, AppError> {
    let trimmed = raw.unwrap_or("").trim();
    if trimmed.chars().count() > TAG_DESC_MAX_CHARS {
        return Err(
            AppError::validation("description", "标签描述不能超过 200 字")
                .with_field("description"),
        );
    }
    Ok(trimmed.to_string())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuleCondition {
    pub field: String,
    pub op: String,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TagRule {
    pub match_mode: String,
    pub conditions: Vec<RuleCondition>,
}

impl Serialize for TagRule {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut st = serializer.serialize_struct("TagRule", 2)?;
        st.serialize_field("match", &self.match_mode)?;
        st.serialize_field("conditions", &self.conditions)?;
        st.end()
    }
}

impl<'de> Deserialize<'de> for TagRule {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Wire {
            Object {
                #[serde(rename = "match")]
                match_mode: Option<String>,
                conditions: Vec<RuleCondition>,
            },
            Array(Vec<RuleCondition>),
        }
        Ok(match Wire::deserialize(deserializer)? {
            Wire::Object {
                match_mode,
                conditions,
            } => Self {
                match_mode: match_mode.unwrap_or_else(|| "all".to_string()),
                conditions,
            },
            Wire::Array(conditions) => Self {
                match_mode: "all".to_string(),
                conditions,
            },
        })
    }
}

#[derive(Debug, Clone, Copy)]
enum FieldValueKind {
    Int { min: i64, max: i64 },
    IntList,
    Bool,
}

struct RuleFieldSpec {
    field: &'static str,
    layer: &'static str,
    label: &'static str,
    ops: &'static [&'static str],
    kind: FieldValueKind,
}

const RULE_FIELD_SPECS: &[RuleFieldSpec] = &[
    RuleFieldSpec {
        field: "total_paid_amount",
        layer: TAG_LAYER_TRADE,
        label: "累计实付金额",
        ops: &["gte", "lt"],
        kind: FieldValueKind::Int {
            min: 0,
            max: 1_000_000_000,
        },
    },
    RuleFieldSpec {
        field: "paid_order_count",
        layer: TAG_LAYER_TRADE,
        label: "已支付订单数",
        ops: &["gte", "eq", "lt"],
        kind: FieldValueKind::Int {
            min: 0,
            max: 1_000_000_000,
        },
    },
    RuleFieldSpec {
        field: "last_paid_at",
        layer: TAG_LAYER_TRADE,
        label: "最近下单时间",
        ops: &["within_days", "before_days"],
        kind: FieldValueKind::Int { min: 1, max: 365 },
    },
    RuleFieldSpec {
        field: "member_level_id",
        layer: TAG_LAYER_TRADE,
        label: "会员等级",
        ops: &["in"],
        kind: FieldValueKind::IntList,
    },
    RuleFieldSpec {
        field: "cart_item_count",
        layer: TAG_LAYER_BEHAVIOR,
        label: "加购商品数",
        ops: &["gte"],
        kind: FieldValueKind::Int { min: 1, max: 99 },
    },
    RuleFieldSpec {
        field: "unused_coupon_count",
        layer: TAG_LAYER_BEHAVIOR,
        label: "未使用券张数",
        ops: &["gte"],
        kind: FieldValueKind::Int { min: 1, max: 99 },
    },
    RuleFieldSpec {
        field: "pending_pay_order_count",
        layer: TAG_LAYER_BEHAVIOR,
        label: "未支付订单数",
        ops: &["gte"],
        kind: FieldValueKind::Int { min: 1, max: 99 },
    },
    RuleFieldSpec {
        field: "approved_topic_count",
        layer: TAG_LAYER_BEHAVIOR,
        label: "已发布主题数",
        ops: &["gte"],
        kind: FieldValueKind::Int { min: 1, max: 99 },
    },
    RuleFieldSpec {
        field: "exchange_order_count",
        layer: TAG_LAYER_BEHAVIOR,
        label: "积分兑换成功单数",
        ops: &["gte"],
        kind: FieldValueKind::Int { min: 1, max: 99 },
    },
    RuleFieldSpec {
        field: "has_distributor_relation",
        layer: TAG_LAYER_SOURCE,
        label: "分销绑定",
        ops: &["eq"],
        kind: FieldValueKind::Bool,
    },
    RuleFieldSpec {
        field: "registered_days",
        layer: TAG_LAYER_SOURCE,
        label: "注册天数",
        ops: &["gte", "lt"],
        kind: FieldValueKind::Int { min: 1, max: 3650 },
    },
];

fn rule_invalid(message: &str, field_name: &str) -> AppError {
    AppError::bad_request("TAG_RULE_INVALID", message)
        .with_field("rule")
        .with_details(serde_json::json!({"field": field_name}))
}

fn validate_condition_value(spec: &RuleFieldSpec, cond: &RuleCondition) -> Result<(), AppError> {
    match spec.kind {
        FieldValueKind::Int { min, max } => {
            let Some(v) = cond.value.as_i64() else {
                return Err(rule_invalid("条件值须为整数", spec.field));
            };
            if v < min || v > max {
                return Err(rule_invalid(
                    &format!("条件值须在 {min}–{max} 之间"),
                    spec.field,
                ));
            }
        }
        FieldValueKind::IntList => {
            let Some(items) = cond.value.as_array() else {
                return Err(rule_invalid("条件值须为非空整数数组", spec.field));
            };
            if items.is_empty() || items.len() > 50 {
                return Err(rule_invalid("条件值数组长度须为 1–50", spec.field));
            }
            for item in items {
                match item.as_i64() {
                    Some(id) if id >= 1 => {}
                    _ => return Err(rule_invalid("条件值数组元素须为正整数 ID", spec.field)),
                }
            }
        }
        FieldValueKind::Bool => {
            if !cond.value.is_boolean() {
                return Err(rule_invalid("条件值须为布尔值 true/false", spec.field));
            }
        }
    }
    Ok(())
}

pub fn validate_rule_for_layer(layer: &str, rule: &TagRule) -> Result<(), AppError> {
    validate_layer(layer)?;
    if layer == TAG_LAYER_MANUAL {
        return Err(
            AppError::bad_request("TAG_RULE_NOT_ALLOWED", "手工标签不允许配置自动规则")
                .with_field("rule"),
        );
    }
    if rule.match_mode != "all" {
        return Err(rule_invalid("规则组合方式固定为 all（AND）", ""));
    }
    if rule.conditions.is_empty() || rule.conditions.len() > TAG_RULE_MAX_CONDITIONS {
        return Err(rule_invalid("自动规则须包含 1–5 个条件", ""));
    }
    let mut seen = HashSet::new();
    for cond in &rule.conditions {
        if !seen.insert(cond.field.as_str()) {
            return Err(rule_invalid("同一字段不允许多个条件重复出现", &cond.field));
        }
        if cond.field == "register_channel" {
            return Err(AppError::bad_request(
                "TAG_RULE_FIELD_UNSUPPORTED",
                "注册渠道字段本期不可用（库中无该字段）",
            )
            .with_field("rule")
            .with_details(serde_json::json!({"field": cond.field})));
        }
        let Some(spec) = RULE_FIELD_SPECS.iter().find(|s| s.field == cond.field) else {
            return Err(AppError::bad_request(
                "TAG_RULE_FIELD_UNSUPPORTED",
                format!("条件字段 {} 不在白名单内，不支持", cond.field),
            )
            .with_field("rule")
            .with_details(serde_json::json!({"field": cond.field})));
        };
        if spec.layer != layer {
            return Err(AppError::bad_request(
                "TAG_RULE_FIELD_UNSUPPORTED",
                format!("条件字段 {} 属于 {} 层，不能用于 {} 层标签", cond.field, spec.layer, layer),
            )
            .with_field("rule")
            .with_details(serde_json::json!({"field": cond.field, "field_layer": spec.layer, "tag_layer": layer})));
        }
        if !spec.ops.contains(&cond.op.as_str()) {
            return Err(rule_invalid(
                &format!("字段 {} 不支持运算符 {}", cond.field, cond.op),
                spec.field,
            ));
        }
        validate_condition_value(spec, cond)?;
    }
    Ok(())
}

fn op_label(op: &str) -> &str {
    match op {
        "gte" => "≥",
        "lt" => "<",
        "eq" => "=",
        _ => op,
    }
}

pub fn rule_summary(rule_json: &Value) -> Option<String> {
    let rule: TagRule = serde_json::from_value(rule_json.clone()).ok()?;
    if rule.conditions.is_empty() {
        return None;
    }
    let parts: Vec<String> = rule
        .conditions
        .iter()
        .map(|cond| {
            let Some(spec) = RULE_FIELD_SPECS.iter().find(|s| s.field == cond.field) else {
                return cond.field.clone();
            };
            match spec.field {
                "total_paid_amount" => {
                    format!("累计实付金额 {} {} 元", op_label(&cond.op), cond.value)
                }
                "paid_order_count" => {
                    format!("已支付订单数 {} {} 单", op_label(&cond.op), cond.value)
                }
                "last_paid_at" => {
                    if cond.op == "within_days" {
                        format!("近 {} 天有下单", cond.value)
                    } else {
                        format!("超过 {} 天未下单", cond.value)
                    }
                }
                "member_level_id" => {
                    let ids: Vec<String> = cond
                        .value
                        .as_array()
                        .map(|items| items.iter().map(|v| v.to_string()).collect::<Vec<_>>())
                        .unwrap_or_default();
                    format!("会员等级 ∈ [{}]", ids.join(", "))
                }
                "has_distributor_relation" => {
                    if cond.value.as_bool() == Some(true) {
                        "已绑定分销关系".to_string()
                    } else {
                        "未绑定分销关系".to_string()
                    }
                }
                "registered_days" => {
                    format!("注册天数 {} {} 天", op_label(&cond.op), cond.value)
                }
                _ => format!("{} {} {}", spec.label, op_label(&cond.op), cond.value),
            }
        })
        .collect();
    Some(parts.join(" 且 "))
}

pub fn next_shanghai_0300(now: DateTime<Utc>) -> DateTime<Utc> {
    let offset = chrono::FixedOffset::east_opt(8 * 3600).expect("valid +08:00 offset");
    let local = now.with_timezone(&offset);
    let today = local.date_naive();
    let candidate = offset
        .from_local_datetime(&today.and_hms_opt(3, 0, 0).expect("03:00 is always valid"))
        .single()
        .expect("03:00 Asia/Shanghai unambiguous")
        .with_timezone(&Utc);
    if candidate > now {
        candidate
    } else {
        candidate + chrono::Duration::days(1)
    }
}

#[derive(Debug, Clone)]
pub struct TagActor {
    pub operator_id: i64,
    pub operator_name: String,
    pub role_name: String,
    pub is_super: bool,
    pub permissions: HashSet<String>,
}

impl TagActor {
    pub fn has(&self, permission: &str) -> bool {
        self.is_super || self.permissions.contains(permission)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct TagCreateRequest {
    pub name: String,
    pub layer: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default, alias = "rule_json")]
    pub rule: Option<TagRule>,
    #[serde(default)]
    pub status: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TagUpdateRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default, alias = "rule_json")]
    pub rule: Option<TagRule>,
    #[serde(default)]
    pub status: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TagListQuery {
    #[serde(default)]
    pub layer: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub keyword: Option<String>,
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TagDetail {
    pub id: i64,
    pub name: String,
    pub layer: String,
    pub description: String,
    pub rule: Option<Value>,
    pub rule_json: Option<Value>,
    pub rule_summary: Option<String>,
    pub rule_version: i32,
    pub status: String,
    pub merged_into: Option<i64>,
    pub member_count: i64,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub last_run_at: Option<DateTime<Utc>>,
    pub last_run_status: Option<String>,
    pub last_run_error: Option<String>,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing_opt::serialize")]
    pub deleted_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TagListStats {
    pub total: i64,
    pub enabled: i64,
    pub auto: i64,
    pub manual: i64,
    pub covered_users: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TagListResponse {
    pub items: Vec<TagDetail>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    pub stats: TagListStats,
}

#[derive(Debug, Clone, Serialize)]
pub struct TagMemberItem {
    pub user_id: i64,
    pub tag_id: i64,
    pub user_no: String,
    pub nickname: String,
    pub avatar_url: String,
    pub phone_masked: String,
    pub user_status: i16,
    pub source: String,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub matched_at: DateTime<Utc>,
    pub rule_version: Option<i32>,
    pub operator_id: Option<i64>,
    pub reason: Option<String>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TagMemberQuery {
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub page_size: Option<u32>,
    #[serde(default)]
    pub keyword: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TagMemberListResponse {
    pub items: Vec<TagMemberItem>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TagMergeQuery {
    #[serde(default, alias = "target_id")]
    pub target_tag_id: Option<i64>,
}

impl TagMergeQuery {
    pub fn resolved_target_id(&self) -> Option<i64> {
        self.target_tag_id
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct TagMergeRequest {
    #[serde(default, alias = "target_id")]
    pub target_tag_id: Option<i64>,
    #[serde(default)]
    pub confirm: Option<bool>,
}

impl TagMergeRequest {
    pub fn resolved_target_id(&self) -> Option<i64> {
        self.target_tag_id
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TagMergeResponse {
    pub source_tag_id: i64,
    pub target_tag_id: i64,
    pub source_member_count: i64,
    pub target_member_count: i64,
    pub overlap_count: i64,
    pub expected_new_count: i64,
    pub added_count: i64,
    pub target_member_count_after: i64,
    pub requires_confirmation: bool,
    pub merged: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UserTagBrief {
    pub id: i64,
    pub name: String,
    pub layer: String,
    pub source: String,
    pub status: String,
    #[serde(serialize_with = "crate::time::serde_beijing::serialize")]
    pub matched_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UserTagAssignRequest {
    #[serde(default)]
    pub tag_ids: Vec<i64>,
    #[serde(default)]
    pub tag_id: Option<i64>,
    #[serde(default)]
    pub reason: Option<String>,
}

impl UserTagAssignRequest {
    pub fn resolved_tag_ids(&self) -> Vec<i64> {
        let mut ids = self.tag_ids.clone();
        if let Some(id) = self.tag_id {
            ids.push(id);
        }
        ids
    }
}

pub type UserTagRevokeRequest = UserTagAssignRequest;

#[derive(Debug, Clone, Deserialize)]
pub struct UserTagBatchAssignRequest {
    #[serde(default)]
    pub user_ids: Vec<i64>,
    #[serde(default)]
    pub tag_ids: Vec<i64>,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UserTagMutationResponse {
    pub tags: Vec<UserTagBrief>,
    pub added_count: i64,
    pub removed_count: i64,
    pub tag_count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TagBatchAssignResponse {
    pub requested_user_count: i64,
    pub requested_tag_count: i64,
    pub affected_user_count: i64,
    pub added_count: i64,
    pub skipped_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TagCouponReference {
    pub template_id: i64,
    pub template_name: String,
}

#[async_trait]
pub trait CouponTagReferenceGateway: Send + Sync {
    async fn referencing_templates(&self, tag_id: i64)
        -> Result<Vec<TagCouponReference>, AppError>;
}

#[derive(Debug, Default)]
pub struct NoopCouponTagReferenceGateway;

#[async_trait]
impl CouponTagReferenceGateway for NoopCouponTagReferenceGateway {
    async fn referencing_templates(
        &self,
        tag_id: i64,
    ) -> Result<Vec<TagCouponReference>, AppError> {
        let _ = tag_id;
        Ok(Vec::new())
    }
}

#[derive(Debug, Clone)]
pub struct TagRunOutcome {
    pub tag_id: i64,
    pub status: String,
    pub scanned: i64,
    pub added: i64,
    pub removed: i64,
    pub member_count: i64,
}

#[derive(Debug, Clone, Default)]
pub struct DailyTagRunReport {
    pub tags_total: usize,
    pub succeeded: usize,
    pub failed: usize,
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use serde_json::json;

    use super::*;

    fn cond(field: &str, op: &str, value: Value) -> RuleCondition {
        RuleCondition {
            field: field.to_string(),
            op: op.to_string(),
            value,
        }
    }

    fn rule(conditions: Vec<RuleCondition>) -> TagRule {
        TagRule {
            match_mode: "all".to_string(),
            conditions,
        }
    }

    #[test]
    fn tag_rule_whitelist_accepts_valid_examples_for_all_layers() {
        assert!(validate_rule_for_layer(
            "trade",
            &rule(vec![
                cond("total_paid_amount", "gte", json!(100)),
                cond("paid_order_count", "gte", json!(2)),
                cond("last_paid_at", "within_days", json!(30)),
                cond("member_level_id", "in", json!([1, 3])),
            ])
        )
        .is_ok());
        assert!(validate_rule_for_layer(
            "trade",
            &rule(vec![cond("total_paid_amount", "lt", json!(50))])
        )
        .is_ok());
        assert!(validate_rule_for_layer(
            "trade",
            &rule(vec![
                cond("paid_order_count", "eq", json!(3)),
                cond("paid_order_count", "lt", json!(3)),
            ])
        )
        .is_err()); // 同字段不可重复

        for field in [
            "cart_item_count",
            "unused_coupon_count",
            "pending_pay_order_count",
            "approved_topic_count",
            "exchange_order_count",
        ] {
            assert!(
                validate_rule_for_layer("behavior", &rule(vec![cond(field, "gte", json!(1))]))
                    .is_ok(),
                "{field}"
            );
        }

        assert!(validate_rule_for_layer(
            "source",
            &rule(vec![
                cond("has_distributor_relation", "eq", json!(true)),
                cond("registered_days", "gte", json!(30)),
            ])
        )
        .is_ok());
        assert!(validate_rule_for_layer(
            "source",
            &rule(vec![
                cond("has_distributor_relation", "eq", json!(false)),
                cond("registered_days", "lt", json!(30)),
            ])
        )
        .is_ok());
    }

    #[test]
    fn tag_rule_rejects_register_channel_and_unknown_fields() {
        for field in ["register_channel", "page_view_count", "search_keyword"] {
            let err = validate_rule_for_layer("source", &rule(vec![cond(field, "eq", json!(1))]))
                .expect_err(field);
            assert_eq!(err.kind, crate::product::ErrorKind::BadRequest);
            assert_eq!(err.code, "TAG_RULE_FIELD_UNSUPPORTED", "{field}");
        }
        let err = validate_rule_for_layer(
            "behavior",
            &rule(vec![cond("register_channel", "gte", json!(1))]),
        )
        .expect_err("register_channel not in behavior whitelist");
        assert_eq!(err.code, "TAG_RULE_FIELD_UNSUPPORTED");
    }

    #[test]
    fn tag_rule_rejects_count_bounds_duplicate_field_and_cross_layer() {
        for conditions in [
            vec![],
            vec![
                cond("total_paid_amount", "gte", json!(1)),
                cond("paid_order_count", "gte", json!(1)),
                cond("last_paid_at", "within_days", json!(1)),
                cond("member_level_id", "in", json!([1])),
                cond("total_paid_amount", "lt", json!(5)),
                cond("paid_order_count", "lt", json!(9)),
            ],
        ] {
            let err = validate_rule_for_layer("trade", &rule(conditions)).unwrap_err();
            assert_eq!(err.code, "TAG_RULE_INVALID");
            assert_eq!(err.kind, crate::product::ErrorKind::BadRequest);
        }

        let dup = validate_rule_for_layer(
            "trade",
            &rule(vec![
                cond("total_paid_amount", "gte", json!(100)),
                cond("total_paid_amount", "lt", json!(200)),
            ]),
        )
        .unwrap_err();
        assert_eq!(dup.code, "TAG_RULE_INVALID");

        // 跨层字段不可用
        let cross = validate_rule_for_layer(
            "trade",
            &rule(vec![cond("cart_item_count", "gte", json!(1))]),
        )
        .unwrap_err();
        assert_eq!(cross.code, "TAG_RULE_FIELD_UNSUPPORTED");
        assert_eq!(cross.kind, crate::product::ErrorKind::BadRequest);

        // match 仅允许 all
        let any_rule = TagRule {
            match_mode: "any".to_string(),
            conditions: vec![cond("paid_order_count", "gte", json!(1))],
        };
        assert!(validate_rule_for_layer("trade", &any_rule).is_err());
    }

    #[test]
    fn tag_rule_rejects_invalid_ops_and_value_types_ranges() {
        let bad_cases = [
            ("trade", "total_paid_amount", "eq", json!(100)),
            ("trade", "total_paid_amount", "gte", json!(10.5)),
            ("trade", "total_paid_amount", "gte", json!("100")),
            ("trade", "total_paid_amount", "gte", json!(-1)),
            ("trade", "paid_order_count", "in", json!([1])),
            ("trade", "paid_order_count", "gte", json!(-1)),
            ("trade", "last_paid_at", "within_days", json!(0)),
            ("trade", "last_paid_at", "before_days", json!(366)),
            ("trade", "last_paid_at", "gte", json!(30)),
            ("trade", "member_level_id", "in", json!([])),
            ("trade", "member_level_id", "in", json!([1, "x"])),
            ("trade", "member_level_id", "eq", json!(1)),
            ("behavior", "cart_item_count", "gte", json!(0)),
            ("behavior", "cart_item_count", "gte", json!(100)),
            ("behavior", "unused_coupon_count", "lt", json!(1)),
            ("behavior", "pending_pay_order_count", "gte", json!(true)),
            ("behavior", "approved_topic_count", "gte", json!(0)),
            ("behavior", "exchange_order_count", "eq", json!(1)),
            ("source", "has_distributor_relation", "eq", json!(1)),
            ("source", "has_distributor_relation", "gte", json!(true)),
            ("source", "registered_days", "gte", json!(0)),
            ("source", "registered_days", "gte", json!(3651)),
            ("source", "registered_days", "lte", json!(10)),
        ];
        for (layer, field, op, value) in bad_cases {
            let err = validate_rule_for_layer(layer, &rule(vec![cond(field, op, value)]))
                .expect_err(&format!("{layer}.{field} {op} should fail"));
            assert_eq!(err.code, "TAG_RULE_INVALID", "{layer}.{field} {op}");
            assert_eq!(err.kind, crate::product::ErrorKind::BadRequest);
        }
    }

    #[test]
    fn tag_manual_rules_name_and_reason_validations() {
        let err = validate_rule_for_layer(
            "manual",
            &rule(vec![cond("paid_order_count", "gte", json!(1))]),
        )
        .unwrap_err();
        assert_eq!(err.code, "TAG_RULE_NOT_ALLOWED");
        assert_eq!(err.kind, crate::product::ErrorKind::BadRequest);

        assert_eq!(normalize_tag_name(" 高价值 ").unwrap(), "高价值");
        assert!(normalize_tag_name("   ").is_err());
        assert!(normalize_tag_name("").is_err());
        assert!(normalize_tag_name(&"长".repeat(17)).is_err());
        assert!(normalize_tag_name(&"长".repeat(16)).is_ok());

        assert!(normalize_reason(None, true).is_err());
        assert!(normalize_reason(Some("  "), true).is_err());
        assert!(normalize_reason(Some(&"原".repeat(101)), false).is_err());
        assert_eq!(normalize_reason(None, false).unwrap(), None);
        assert_eq!(
            normalize_reason(Some(" 回访 "), false).unwrap(),
            Some("回访".to_string())
        );
    }

    #[test]
    fn tag_rule_deserializes_object_and_array_and_summarizes() {
        let from_obj: TagRule = serde_json::from_value(json!({
            "match": "all",
            "conditions": [{"field": "total_paid_amount", "op": "gte", "value": 100}]
        }))
        .unwrap();
        let from_arr: TagRule = serde_json::from_value(
            json!([{"field": "total_paid_amount", "op": "gte", "value": 100}]),
        )
        .unwrap();
        assert_eq!(from_obj, from_arr);
        assert_eq!(from_obj.match_mode, "all");
        let ser = serde_json::to_value(&from_obj).unwrap();
        assert_eq!(ser["match"], "all");
        assert!(ser["conditions"].is_array());
        let summary = rule_summary(&ser).expect("summary");
        assert!(summary.contains("累计实付"), "{summary}");
        assert!(summary.contains("100"), "{summary}");
    }

    #[test]
    fn next_shanghai_0300_handles_before_and_after_window() {
        // 北京时间 2026-12-29 02:59:59 = UTC 2026-12-28 18:59:59
        let before = Utc.with_ymd_and_hms(2026, 12, 28, 18, 59, 59).unwrap();
        assert_eq!(
            next_shanghai_0300(before),
            Utc.with_ymd_and_hms(2026, 12, 28, 19, 0, 0).unwrap()
        );
        // 恰好 03:00 应顺延到次日 03:00，避免同一轮重复触发
        let at = Utc.with_ymd_and_hms(2026, 12, 28, 19, 0, 0).unwrap();
        assert_eq!(
            next_shanghai_0300(at),
            Utc.with_ymd_and_hms(2026, 12, 29, 19, 0, 0).unwrap()
        );
        // 北京时间 2026-12-29 02:00:00 -> 当天 03:00
        let early = Utc.with_ymd_and_hms(2026, 12, 28, 18, 0, 0).unwrap();
        assert_eq!(
            next_shanghai_0300(early),
            Utc.with_ymd_and_hms(2026, 12, 28, 19, 0, 0).unwrap()
        );
    }
}
