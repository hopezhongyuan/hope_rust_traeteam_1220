//! 04 分销员数据行与 SQL 列清单。

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::FromRow;

use shop_domain::distribution::*;

pub const DISTRIBUTOR_COLUMNS: &str = "id, user_id, dist_code, status, total_commission, \
    settled_commission, withdrawn_amount, frozen_amount, bound_at, created_at, updated_at";

pub const RELATION_COLUMNS: &str = "user_id, parent_id, depth, source, bound_at";

pub const SNAPSHOT_COLUMNS: &str = "id, order_no, idempotency_key, user_id, pay_amount, \
    distributor_id, product_id, self_purchase, l1_bps, l1_amount, l2_bps, l2_amount, created_at";

pub const LEDGER_COLUMNS: &str = "id, order_no, order_item_id, distributor_id, user_id, level, \
    base_amount, rate_bps, amount, status, reversed_amount, pending_offset, offset_amount, \
    settlement_id, idempotency_key, settled_at, created_at, updated_at";

pub const REVERSAL_COLUMNS: &str = "id, idempotency_key, order_no, refund_no, after_sale_no, \
    refund_amount, pay_amount, l1_reversed, l2_reversed, l1_debited, l2_debited, refunded_at, created_at";

pub const SETTLEMENT_COLUMNS: &str =
    "id, distributor_id, period, amount, status, settled_at, created_at";

pub const WITHDRAW_COLUMNS: &str = "id, withdraw_no, distributor_id, user_id, amount, status, \
    reject_reason, fail_reason, reviewed_by, reviewed_at, paid_at, payout_ref, payout_note, \
    created_at, updated_at";

#[derive(Debug, Clone, FromRow)]
pub struct DistributorRow {
    pub id: i64,
    pub user_id: i64,
    pub dist_code: String,
    pub status: String,
    pub total_commission: i32,
    pub settled_commission: i32,
    pub withdrawn_amount: i32,
    pub frozen_amount: i32,
    pub bound_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl DistributorRow {
    pub fn withdrawable(&self) -> i32 {
        withdrawable_amount(
            self.settled_commission,
            self.frozen_amount,
            self.withdrawn_amount,
        )
    }

    pub fn brief(&self) -> DistributorBrief {
        DistributorBrief {
            id: self.id,
            user_id: self.user_id,
            dist_code: self.dist_code.clone(),
            status: self.status.clone(),
            bound_at: self.bound_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct RelationRow {
    pub user_id: i64,
    pub parent_id: i64,
    pub depth: i16,
    pub source: String,
    pub bound_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct RuleRow {
    pub product_id: i64,
    pub level1_bps: i32,
    pub level2_bps: i32,
    pub updated_by: i64,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct SnapshotRow {
    pub id: i64,
    pub order_no: String,
    pub idempotency_key: String,
    pub user_id: i64,
    pub pay_amount: i32,
    pub distributor_id: Option<i64>,
    pub product_id: Option<i64>,
    pub self_purchase: bool,
    pub l1_bps: i32,
    pub l1_amount: i32,
    pub l2_bps: i32,
    pub l2_amount: i32,
    pub created_at: DateTime<Utc>,
}

impl SnapshotRow {
    pub fn snapshot(&self) -> shop_domain::order::CommissionSnapshot {
        shop_domain::order::CommissionSnapshot {
            l1_bps: self.l1_bps,
            l1_amount: self.l1_amount,
            l2_bps: self.l2_bps,
            l2_amount: self.l2_amount,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct LedgerRow {
    pub id: i64,
    pub order_no: String,
    pub order_item_id: Option<i64>,
    pub distributor_id: i64,
    pub user_id: i64,
    pub level: i16,
    pub base_amount: i32,
    pub rate_bps: i32,
    pub amount: i32,
    pub status: String,
    pub reversed_amount: i32,
    pub pending_offset: i32,
    pub offset_amount: i32,
    pub settlement_id: Option<i64>,
    pub idempotency_key: String,
    pub settled_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl LedgerRow {
    pub fn credited_amount(&self) -> i32 {
        if self.settled_at.is_some() {
            (self.amount - self.offset_amount).max(0)
        } else {
            0
        }
    }

    pub fn note(&self) -> String {
        match self.status.as_str() {
            LEDGER_STATUS_PENDING => {
                if self.reversed_amount > 0 {
                    format!(
                        "部分退款已回冲 {} 分，完成 T+7 入账剩余 {} 分",
                        self.reversed_amount,
                        (self.amount - self.reversed_amount).max(0)
                    )
                } else {
                    "完成 T+7 入账".to_string()
                }
            }
            LEDGER_STATUS_SETTLED => {
                if self.offset_amount > 0 {
                    format!(
                        "02 余额已入账（实入 {} 分，抵扣待抵扣 {} 分）",
                        self.credited_amount(),
                        self.offset_amount
                    )
                } else {
                    "02 余额已入账".to_string()
                }
            }
            LEDGER_STATUS_REVERSED => {
                if self.settled_at.is_none() {
                    "退款 · 已作废".to_string()
                } else {
                    format!("退款回冲 {} 分", self.reversed_amount)
                }
            }
            LEDGER_STATUS_OFFSET => format!("余额不足，待抵扣 {} 分", self.pending_offset),
            _ => String::new(),
        }
    }

    pub fn to_admin_item(&self, distributor_name: Option<String>) -> AdminCommissionItem {
        AdminCommissionItem {
            id: self.id,
            order_no: self.order_no.clone(),
            distributor_id: self.distributor_id,
            distributor_name,
            user_id: self.user_id,
            level: self.level,
            base_amount: self.base_amount,
            rate_bps: self.rate_bps,
            amount: self.amount,
            status: self.status.clone(),
            reversed_amount: self.reversed_amount,
            pending_offset: self.pending_offset,
            offset_amount: self.offset_amount,
            credited_amount: self.credited_amount(),
            idempotency_key: self.idempotency_key.clone(),
            settled_at: self.settled_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
            note: self.note(),
        }
    }

    pub fn to_mp_item(&self) -> MpCommissionItem {
        MpCommissionItem {
            id: self.id,
            order_no: self.order_no.clone(),
            level: self.level,
            base_amount: self.base_amount,
            rate_bps: self.rate_bps,
            amount: self.amount,
            status: self.status.clone(),
            reversed_amount: self.reversed_amount,
            pending_offset: self.pending_offset,
            offset_amount: self.offset_amount,
            credited_amount: self.credited_amount(),
            settled_at: self.settled_at,
            created_at: self.created_at,
            note: self.note(),
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct ReversalRow {
    pub id: i64,
    pub idempotency_key: String,
    pub order_no: String,
    pub refund_no: String,
    pub after_sale_no: Option<String>,
    pub refund_amount: i32,
    pub pay_amount: i32,
    pub l1_reversed: i32,
    pub l2_reversed: i32,
    pub l1_debited: i32,
    pub l2_debited: i32,
    pub refunded_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct SettlementRow {
    pub id: i64,
    pub distributor_id: i64,
    pub period: String,
    pub amount: i32,
    pub status: String,
    pub settled_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct WithdrawRow {
    pub id: i64,
    pub withdraw_no: String,
    pub distributor_id: i64,
    pub user_id: i64,
    pub amount: i32,
    pub status: String,
    pub reject_reason: Option<String>,
    pub fail_reason: Option<String>,
    pub reviewed_by: Option<i64>,
    pub reviewed_at: Option<DateTime<Utc>>,
    pub paid_at: Option<DateTime<Utc>>,
    pub payout_ref: Option<String>,
    pub payout_note: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl WithdrawRow {
    pub fn to_mp_item(&self) -> MpWithdrawItem {
        MpWithdrawItem {
            id: self.id,
            withdraw_no: self.withdraw_no.clone(),
            amount: self.amount,
            status: self.status.clone(),
            reject_reason: self.reject_reason.clone(),
            fail_reason: self.fail_reason.clone(),
            reviewed_at: self.reviewed_at,
            paid_at: self.paid_at,
            payout_ref: self.payout_ref.clone(),
            created_at: self.created_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct BindLogRow {
    pub id: i64,
    pub user_id: i64,
    pub parent_id: Option<i64>,
    pub action: String,
    pub source: String,
    pub operator: String,
    pub operator_id: Option<i64>,
    pub detail: Value,
    pub created_at: DateTime<Utc>,
}

impl BindLogRow {
    pub fn to_item(&self) -> BindLogItem {
        BindLogItem {
            id: self.id,
            user_id: self.user_id,
            parent_id: self.parent_id,
            action: self.action.clone(),
            source: self.source.clone(),
            operator: self.operator.clone(),
            detail: self.detail.clone(),
            created_at: self.created_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct RuleListRow {
    pub product_id: i64,
    pub name: String,
    pub spu_code: Option<String>,
    pub category_id: Option<i64>,
    pub category_name: Option<String>,
    pub level1_bps: i32,
    pub level2_bps: i32,
    pub configured: bool,
    pub updated_by: Option<i64>,
    pub updated_by_name: Option<String>,
    pub updated_at: Option<DateTime<Utc>>,
}

impl RuleListRow {
    pub fn to_item(&self) -> RuleItem {
        RuleItem {
            product_id: self.product_id,
            name: self.name.clone(),
            spu_code: self.spu_code.clone(),
            category_id: self.category_id,
            category_name: self.category_name.clone(),
            level1_bps: self.level1_bps,
            level2_bps: self.level2_bps,
            configured: self.configured,
            updated_by: self.updated_by,
            updated_by_name: self.updated_by_name.clone(),
            updated_at: self.updated_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct DistributorListRow {
    pub id: i64,
    pub user_id: i64,
    pub user_no: Option<String>,
    pub nickname: Option<String>,
    pub phone_masked: Option<String>,
    pub dist_code: String,
    pub status: String,
    pub parent_id: Option<i64>,
    pub parent_nickname: Option<String>,
    pub direct_count: i64,
    pub second_level_count: i64,
    pub total_commission: i32,
    pub settled_commission: i32,
    pub withdrawn_amount: i32,
    pub frozen_amount: i32,
    pub bound_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl DistributorListRow {
    pub fn team_count(&self) -> i64 {
        self.direct_count + self.second_level_count
    }

    pub fn to_item(&self) -> DistributorListItem {
        DistributorListItem {
            id: self.id,
            user_id: self.user_id,
            user_no: self.user_no.clone(),
            nickname: self.nickname.clone(),
            phone_masked: self.phone_masked.clone(),
            dist_code: self.dist_code.clone(),
            status: self.status.clone(),
            parent_id: self.parent_id,
            parent_nickname: self.parent_nickname.clone(),
            direct_count: self.direct_count,
            second_level_count: self.second_level_count,
            team_count: self.team_count(),
            total_commission: self.total_commission,
            settled_commission: self.settled_commission,
            withdrawn_amount: self.withdrawn_amount,
            frozen_amount: self.frozen_amount,
            withdrawable_amount: withdrawable_amount(
                self.settled_commission,
                self.frozen_amount,
                self.withdrawn_amount,
            ),
            bound_at: self.bound_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct ParentRow {
    pub id: i64,
    pub user_id: i64,
    pub user_no: Option<String>,
    pub nickname: Option<String>,
    pub dist_code: String,
    pub status: String,
    pub bound_at: DateTime<Utc>,
    pub depth: i16,
}

impl ParentRow {
    pub fn to_view(&self) -> ParentView {
        ParentView {
            id: self.id,
            user_id: self.user_id,
            user_no: self.user_no.clone(),
            nickname: self.nickname.clone(),
            dist_code: self.dist_code.clone(),
            status: self.status.clone(),
            bound_at: self.bound_at,
            depth: self.depth,
        }
    }

    pub fn to_brief(&self) -> ParentBrief {
        ParentBrief {
            id: self.id,
            user_id: self.user_id,
            nickname: self.nickname.clone(),
            dist_code: self.dist_code.clone(),
            bound_at: self.bound_at,
            depth: self.depth,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct DownlineRow {
    pub user_id: i64,
    pub distributor_id: Option<i64>,
    pub nickname: Option<String>,
    pub avatar_url: Option<String>,
    pub bound_at: DateTime<Utc>,
    pub depth: i16,
    pub total_commission: Option<i32>,
}

impl DownlineRow {
    pub fn to_item(&self) -> DownlineItem {
        DownlineItem {
            user_id: self.user_id,
            distributor_id: self.distributor_id,
            nickname: self.nickname.clone(),
            avatar_url: self.avatar_url.clone(),
            bound_at: self.bound_at,
            depth: self.depth,
        }
    }

    pub fn to_mp_item(&self) -> MpDownlineItem {
        MpDownlineItem {
            user_id: self.user_id,
            distributor_id: self.distributor_id,
            nickname: self.nickname.clone(),
            avatar_url: self.avatar_url.clone(),
            bound_at: self.bound_at,
            depth: self.depth,
            total_commission: self.total_commission.unwrap_or(0),
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct CommissionListRow {
    pub id: i64,
    pub order_no: String,
    pub distributor_id: i64,
    pub distributor_name: Option<String>,
    pub user_id: i64,
    pub level: i16,
    pub base_amount: i32,
    pub rate_bps: i32,
    pub amount: i32,
    pub status: String,
    pub reversed_amount: i32,
    pub pending_offset: i32,
    pub offset_amount: i32,
    pub idempotency_key: String,
    pub settled_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl CommissionListRow {
    pub fn to_item(&self) -> AdminCommissionItem {
        let ledger = LedgerRow {
            id: self.id,
            order_no: self.order_no.clone(),
            order_item_id: None,
            distributor_id: self.distributor_id,
            user_id: self.user_id,
            level: self.level,
            base_amount: self.base_amount,
            rate_bps: self.rate_bps,
            amount: self.amount,
            status: self.status.clone(),
            reversed_amount: self.reversed_amount,
            pending_offset: self.pending_offset,
            offset_amount: self.offset_amount,
            settlement_id: None,
            idempotency_key: self.idempotency_key.clone(),
            settled_at: self.settled_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
        };
        ledger.to_admin_item(self.distributor_name.clone())
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct CommissionSummaryRow {
    pub pending_count: i64,
    pub pending_amount: i64,
    pub settled_count: i64,
    pub settled_amount: i64,
    pub reversed_amount: i64,
    pub offset_count: i64,
    pub offset_amount: i64,
}

impl CommissionSummaryRow {
    pub fn to_summary(&self) -> CommissionListSummary {
        CommissionListSummary {
            pending_count: self.pending_count,
            pending_amount: self.pending_amount,
            settled_count: self.settled_count,
            settled_amount: self.settled_amount,
            reversed_amount: self.reversed_amount,
            offset_count: self.offset_count,
            offset_amount: self.offset_amount,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct SettlementListRow {
    pub id: i64,
    pub distributor_id: i64,
    pub distributor_name: Option<String>,
    pub period: String,
    pub amount: i32,
    pub status: String,
    pub settled_at: DateTime<Utc>,
}

impl SettlementListRow {
    pub fn to_item(&self) -> SettlementItem {
        SettlementItem {
            id: self.id,
            distributor_id: self.distributor_id,
            distributor_name: self.distributor_name.clone(),
            period: self.period.clone(),
            amount: self.amount,
            status: self.status.clone(),
            settled_at: self.settled_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct WithdrawListRow {
    pub id: i64,
    pub withdraw_no: String,
    pub distributor_id: i64,
    pub user_id: i64,
    pub distributor_name: Option<String>,
    pub phone_masked: Option<String>,
    pub amount: i32,
    pub status: String,
    pub reject_reason: Option<String>,
    pub fail_reason: Option<String>,
    pub reviewed_by: Option<i64>,
    pub reviewer_name: Option<String>,
    pub reviewed_at: Option<DateTime<Utc>>,
    pub paid_at: Option<DateTime<Utc>>,
    pub payout_ref: Option<String>,
    pub payout_note: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl WithdrawListRow {
    pub fn to_item(&self) -> WithdrawItem {
        WithdrawItem {
            id: self.id,
            withdraw_no: self.withdraw_no.clone(),
            distributor_id: self.distributor_id,
            user_id: self.user_id,
            distributor_name: self.distributor_name.clone(),
            phone_masked: self.phone_masked.clone(),
            amount: self.amount,
            status: self.status.clone(),
            reject_reason: self.reject_reason.clone(),
            fail_reason: self.fail_reason.clone(),
            reviewed_by: self.reviewed_by,
            reviewer_name: self.reviewer_name.clone(),
            reviewed_at: self.reviewed_at,
            paid_at: self.paid_at,
            payout_ref: self.payout_ref.clone(),
            payout_note: self.payout_note.clone(),
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct ProductShareRow {
    pub id: i64,
    pub name: String,
    pub spu_code: Option<String>,
}

#[derive(Debug, Clone, FromRow)]
pub struct PendingSettlementRow {
    pub id: i64,
    pub order_no: String,
}
