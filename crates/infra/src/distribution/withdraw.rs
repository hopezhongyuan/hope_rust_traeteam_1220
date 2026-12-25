//! 04 提现：小程序申请/记录，后台审核/拒绝/人工打款（成功与失败）。

use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::PgConnection;

use shop_domain::distribution::*;
use shop_domain::order::parse_time_bound;
use shop_domain::product::AppError;
use shop_domain::settings::RequestMeta;

use super::model::*;
use super::service::{
    clean_text, next_withdraw_no, search_keyword_filters, truncate_chars, DistributionService,
};

const WITHDRAW_LIST_SELECT: &str = "SELECT w.id, w.withdraw_no, w.distributor_id, w.user_id, \
        u.nickname AS distributor_name, u.phone_masked, w.amount, w.status, w.reject_reason, \
        w.fail_reason, w.reviewed_by, au.name AS reviewer_name, w.reviewed_at, w.paid_at, \
        w.payout_ref, w.payout_note, w.created_at, w.updated_at \
    FROM withdraw_order w \
    LEFT JOIN distributor d ON d.id = w.distributor_id \
    LEFT JOIN \"user\" u ON u.id = d.user_id \
    LEFT JOIN admin_user au ON au.id = w.reviewed_by";

impl DistributionService {
    pub(crate) async fn fetch_withdraw_list_row(
        conn: &mut PgConnection,
        id: i64,
    ) -> Result<WithdrawListRow, AppError> {
        sqlx::query_as::<_, WithdrawListRow>(&format!("{WITHDRAW_LIST_SELECT} WHERE w.id = $1"))
            .bind(id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(Self::db_error)?
            .ok_or_else(|| AppError::not_found("WITHDRAW_NOT_FOUND", "提现单不存在"))
    }

    async fn resolve_withdraw_ref(
        conn: &mut PgConnection,
        reference: &str,
    ) -> Result<WithdrawRow, AppError> {
        let trimmed = reference.trim();
        let row = if let Ok(id) = trimmed.parse::<i64>() {
            sqlx::query_as::<_, WithdrawRow>(&format!(
                "SELECT {WITHDRAW_COLUMNS} FROM withdraw_order WHERE id = $1"
            ))
            .bind(id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(Self::db_error)?
        } else {
            sqlx::query_as::<_, WithdrawRow>(&format!(
                "SELECT {WITHDRAW_COLUMNS} FROM withdraw_order WHERE withdraw_no = $1"
            ))
            .bind(trimmed.to_ascii_uppercase())
            .fetch_optional(&mut *conn)
            .await
            .map_err(Self::db_error)?
        };
        row.ok_or_else(|| AppError::not_found("WITHDRAW_NOT_FOUND", "提现单不存在"))
    }

    async fn insert_withdraw_log(
        conn: &mut PgConnection,
        withdraw_id: i64,
        action: &str,
        operator: &str,
        operator_id: Option<i64>,
        detail: serde_json::Value,
        now: DateTime<Utc>,
    ) -> Result<(), AppError> {
        sqlx::query(
            "INSERT INTO withdraw_log (withdraw_id, action, operator, operator_id, detail, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(withdraw_id)
        .bind(action)
        .bind(truncate_chars(operator, 32))
        .bind(operator_id)
        .bind(detail)
        .bind(now)
        .execute(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        Ok(())
    }

    // ---------------- 小程序：申请与记录 ----------------

    pub async fn mp_apply_withdraw(
        &self,
        user_id: i64,
        meta: &RequestMeta,
        req: MpWithdrawRequest,
    ) -> Result<MpWithdrawItem, AppError> {
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let distributor = Self::lock_distributor_by_user(&mut tx, user_id)
            .await?
            .ok_or_else(|| AppError::not_found("NOT_A_DISTRIBUTOR", "当前用户不是分销员"))?;
        if req.amount < MIN_WITHDRAW_CENTS {
            return Err(AppError::new(
                shop_domain::product::ErrorKind::BadRequest,
                "WITHDRAW_BELOW_MIN",
                "提现金额不得低于 1 元（100 分）",
            )
            .with_field("amount"));
        }
        let pending_exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM withdraw_order WHERE distributor_id = $1 AND status = 'pending')",
        )
        .bind(distributor.id)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        if pending_exists {
            return Err(AppError::conflict(
                "WITHDRAW_PENDING",
                "已有待审核的提现申请，请等待处理",
            ));
        }
        let withdrawable = distributor.withdrawable();
        let amount = validate_withdraw_amount(req.amount, withdrawable)?;
        let updated: Option<i32> = sqlx::query_scalar(
            "UPDATE distributor SET frozen_amount = frozen_amount + $2, updated_at = $3 \
             WHERE id = $1 AND settled_commission - frozen_amount - withdrawn_amount >= $2 \
             RETURNING frozen_amount",
        )
        .bind(distributor.id)
        .bind(amount)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        if updated.is_none() {
            return Err(AppError::conflict(
                "WITHDRAW_EXCEEDS",
                format!("提现金额超过可提现余额 {withdrawable} 分"),
            ));
        }
        let seq: i64 = sqlx::query_scalar("SELECT nextval('withdraw_no_seq')")
            .fetch_one(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        let withdraw_no = next_withdraw_no(now, seq);
        let inserted = sqlx::query_as::<_, WithdrawRow>(&format!(
            "INSERT INTO withdraw_order \
             (withdraw_no, distributor_id, user_id, amount, status, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, 'pending', $5, $5) RETURNING {WITHDRAW_COLUMNS}"
        ))
        .bind(&withdraw_no)
        .bind(distributor.id)
        .bind(user_id)
        .bind(amount)
        .bind(now)
        .fetch_one(&mut *tx)
        .await;
        let row = match inserted {
            Ok(row) => row,
            Err(err) if Self::is_unique_violation(&err, "uk_withdraw_pending") => {
                return Err(AppError::conflict(
                    "WITHDRAW_PENDING",
                    "已有待审核的提现申请，请等待处理",
                ));
            }
            Err(err) => return Err(Self::db_error(err)),
        };
        Self::insert_withdraw_log(
            &mut tx,
            row.id,
            "submit",
            "system",
            None,
            json!({ "amount": amount, "distributor_id": distributor.id }),
            now,
        )
        .await?;
        self.write_c_end_operation_log(
            &mut tx,
            user_id,
            "distribution.withdraw_apply",
            "withdraw_order",
            &row.withdraw_no,
            &row.withdraw_no,
            json!({ "amount": amount, "status": "pending", "distributor_id": distributor.id }),
            meta,
            now,
        )
        .await;
        tx.commit().await.map_err(Self::db_error)?;
        Ok(row.to_mp_item())
    }

    pub async fn mp_list_withdrawals(
        &self,
        user_id: i64,
        query: MpWithdrawQuery,
    ) -> Result<MpWithdrawListResponse, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let distributor = Self::load_distributor_by_user(&mut conn, user_id)
            .await?
            .ok_or_else(|| AppError::not_found("NOT_A_DISTRIBUTOR", "当前用户不是分销员"))?;
        let (page, page_size) = normalize_page(
            query.page,
            query.page_size,
            DEFAULT_PAGE_SIZE,
            MP_MAX_PAGE_SIZE,
        );
        let status = super::service::normalize_filter(query.status.as_deref());
        let condition = "FROM withdraw_order w \
             WHERE w.distributor_id = $1 AND ($2::text IS NULL OR w.status = $2)";
        let total: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) {condition}"))
            .bind(distributor.id)
            .bind(&status)
            .fetch_one(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        let rows = sqlx::query_as::<_, WithdrawRow>(&format!(
            "SELECT {} {condition} ORDER BY w.id DESC LIMIT $3 OFFSET $4",
            WITHDRAW_COLUMNS
                .split(", ")
                .map(|col| format!("w.{col}"))
                .collect::<Vec<_>>()
                .join(", ")
        ))
        .bind(distributor.id)
        .bind(&status)
        .bind(page_size as i64)
        .bind(((page - 1) * page_size) as i64)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let has_more = (page as i64 * page_size as i64) < total;
        Ok(MpWithdrawListResponse {
            items: rows.iter().map(WithdrawRow::to_mp_item).collect(),
            total,
            page,
            page_size,
            has_more,
            withdrawable_amount: distributor.withdrawable(),
            frozen_amount: distributor.frozen_amount,
        })
    }

    // ---------------- 后台：列表、审核、拒绝、打款 ----------------

    pub async fn admin_list_withdrawals(
        &self,
        actor: &AdminDistributionActor,
        query: AdminWithdrawQuery,
    ) -> Result<WithdrawListResponse, AppError> {
        if !actor.has_read() {
            return Err(AppError::forbidden());
        }
        let (page, page_size) = normalize_page(
            query.page,
            query.page_size,
            DEFAULT_PAGE_SIZE,
            MAX_PAGE_SIZE,
        );
        let status = super::service::normalize_filter(query.status.as_deref());
        let (keyword_like, keyword_raw, phone_hash) =
            search_keyword_filters(query.keyword.as_deref());
        let from = query
            .from
            .as_deref()
            .and_then(|value| parse_time_bound(value, false));
        let to = query
            .to
            .as_deref()
            .and_then(|value| parse_time_bound(value, true));
        let condition = "WHERE ($1::text IS NULL OR w.status = $1) \
               AND ($2::text IS NULL OR w.withdraw_no ILIKE '%' || $2 || '%' ESCAPE '\\' \
                    OR u.nickname ILIKE '%' || $2 || '%' ESCAPE '\\' \
                    OR u.phone_masked ILIKE '%' || $2 || '%' ESCAPE '\\' \
                    OR u.user_no ILIKE '%' || $2 || '%' ESCAPE '\\' \
                    OR d.dist_code ILIKE '%' || $2 || '%' ESCAPE '\\' \
                    OR CAST(w.id AS text) = $3 OR CAST(w.distributor_id AS text) = $3) \
               AND ($4::text IS NULL OR u.phone_hash = $4) \
               AND ($5::timestamptz IS NULL OR w.created_at >= $5) \
               AND ($6::timestamptz IS NULL OR w.created_at <= $6)";
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let total: i64 = sqlx::query_scalar(&format!(
            "SELECT COUNT(*) FROM withdraw_order w \
             LEFT JOIN distributor d ON d.id = w.distributor_id \
             LEFT JOIN \"user\" u ON u.id = d.user_id {condition}"
        ))
        .bind(&status)
        .bind(&keyword_like)
        .bind(&keyword_raw)
        .bind(&phone_hash)
        .bind(from)
        .bind(to)
        .fetch_one(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let rows = sqlx::query_as::<_, WithdrawListRow>(&format!(
            "{WITHDRAW_LIST_SELECT} {condition} ORDER BY w.id DESC LIMIT $7 OFFSET $8"
        ))
        .bind(&status)
        .bind(&keyword_like)
        .bind(&keyword_raw)
        .bind(&phone_hash)
        .bind(from)
        .bind(to)
        .bind(page_size as i64)
        .bind(((page - 1) * page_size) as i64)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let has_more = (page as i64 * page_size as i64) < total;
        Ok(WithdrawListResponse {
            items: rows.iter().map(WithdrawListRow::to_item).collect(),
            total,
            page,
            page_size,
            has_more,
        })
    }

    pub async fn admin_approve_withdraw(
        &self,
        actor: &AdminDistributionActor,
        meta: &RequestMeta,
        reference: &str,
    ) -> Result<WithdrawItem, AppError> {
        if !actor.has_withdraw() {
            self.write_denied_log(
                actor,
                "distribution.withdraw_approve",
                "withdraw_order",
                Some(reference.to_string()),
                None,
                meta,
            )
            .await;
            return Err(AppError::forbidden());
        }
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let row = Self::resolve_withdraw_ref(&mut tx, reference).await?;
        let locked = sqlx::query_as::<_, WithdrawRow>(&format!(
            "SELECT {WITHDRAW_COLUMNS} FROM withdraw_order WHERE id = $1 FOR UPDATE"
        ))
        .bind(row.id)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        if locked.status == WITHDRAW_STATUS_APPROVED {
            tx.rollback().await.ok();
            let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
            return Ok(Self::fetch_withdraw_list_row(&mut conn, locked.id)
                .await?
                .to_item());
        }
        if locked.status != WITHDRAW_STATUS_PENDING {
            return Err(AppError::conflict(
                "WITHDRAW_NOT_PENDING",
                "仅待审核提现可通过审核",
            ));
        }
        sqlx::query(
            "UPDATE withdraw_order SET status = 'approved', reviewed_by = $2, reviewed_at = $3, \
                    updated_at = $3 WHERE id = $1",
        )
        .bind(locked.id)
        .bind(actor.operator_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        Self::insert_withdraw_log(
            &mut tx,
            locked.id,
            "approve",
            &actor.operator_name,
            Some(actor.operator_id),
            json!({ "amount": locked.amount, "status": "approved" }),
            now,
        )
        .await?;
        tx.commit().await.map_err(Self::db_error)?;
        self.record_admin_action(
            actor,
            "distribution.withdraw_approve",
            "withdraw_order",
            locked.id,
            Some(locked.withdraw_no.clone()),
            Some(json!({ "status": locked.status })),
            Some(json!({ "status": "approved", "amount": locked.amount })),
        )
        .await;
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        Ok(Self::fetch_withdraw_list_row(&mut conn, locked.id)
            .await?
            .to_item())
    }

    pub async fn admin_reject_withdraw(
        &self,
        actor: &AdminDistributionActor,
        meta: &RequestMeta,
        reference: &str,
        req: RejectWithdrawRequest,
    ) -> Result<WithdrawItem, AppError> {
        if !actor.has_withdraw() {
            self.write_denied_log(
                actor,
                "distribution.withdraw_reject",
                "withdraw_order",
                Some(reference.to_string()),
                None,
                meta,
            )
            .await;
            return Err(AppError::forbidden());
        }
        let reason = clean_text(Some(req.reason.as_str()))
            .map(|value| truncate_chars(&value, MAX_REASON_CHARS))
            .ok_or_else(|| AppError::validation("reason", "拒绝原因必填"))?;
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let row = Self::resolve_withdraw_ref(&mut tx, reference).await?;
        let locked = sqlx::query_as::<_, WithdrawRow>(&format!(
            "SELECT {WITHDRAW_COLUMNS} FROM withdraw_order WHERE id = $1 FOR UPDATE"
        ))
        .bind(row.id)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        if locked.status == WITHDRAW_STATUS_REJECTED {
            tx.rollback().await.ok();
            let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
            return Ok(Self::fetch_withdraw_list_row(&mut conn, locked.id)
                .await?
                .to_item());
        }
        if locked.status != WITHDRAW_STATUS_PENDING {
            return Err(AppError::conflict(
                "WITHDRAW_NOT_PENDING",
                "仅待审核提现可拒绝",
            ));
        }
        sqlx::query(
            "UPDATE withdraw_order SET status = 'rejected', reject_reason = $2, reviewed_by = $3, \
                    reviewed_at = $4, updated_at = $4 WHERE id = $1",
        )
        .bind(locked.id)
        .bind(&reason)
        .bind(actor.operator_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let updated = sqlx::query_scalar::<_, i32>(
            "UPDATE distributor SET frozen_amount = frozen_amount - $2, updated_at = $3 \
             WHERE id = $1 AND frozen_amount >= $2 RETURNING frozen_amount",
        )
        .bind(locked.distributor_id)
        .bind(locked.amount)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        if updated.is_none() {
            return Err(AppError::internal("提现冻结金额不足，无法解冻"));
        }
        Self::insert_withdraw_log(
            &mut tx,
            locked.id,
            "reject",
            &actor.operator_name,
            Some(actor.operator_id),
            json!({ "reason": reason, "amount": locked.amount, "unfrozen": true }),
            now,
        )
        .await?;
        tx.commit().await.map_err(Self::db_error)?;
        self.record_admin_action(
            actor,
            "distribution.withdraw_reject",
            "withdraw_order",
            locked.id,
            Some(locked.withdraw_no.clone()),
            Some(json!({ "status": locked.status })),
            Some(json!({ "status": "rejected", "reason": reason, "amount": locked.amount })),
        )
        .await;
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        Ok(Self::fetch_withdraw_list_row(&mut conn, locked.id)
            .await?
            .to_item())
    }

    pub async fn admin_payout_withdraw(
        &self,
        actor: &AdminDistributionActor,
        meta: &RequestMeta,
        reference: &str,
        req: PayoutRequest,
    ) -> Result<WithdrawItem, AppError> {
        if !actor.has_withdraw() {
            self.write_denied_log(
                actor,
                "distribution.withdraw_payout",
                "withdraw_order",
                Some(reference.to_string()),
                None,
                meta,
            )
            .await;
            return Err(AppError::forbidden());
        }
        let payout_ref = clean_text(Some(req.payout_ref.as_str()))
            .map(|value| truncate_chars(&value, MAX_PAYOUT_REF_CHARS))
            .ok_or_else(|| AppError::validation("payout_ref", "打款单号必填"))?;
        let payout_note =
            clean_text(req.note.as_deref()).map(|value| truncate_chars(&value, MAX_NOTE_CHARS));
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let row = Self::resolve_withdraw_ref(&mut tx, reference).await?;
        let locked = sqlx::query_as::<_, WithdrawRow>(&format!(
            "SELECT {WITHDRAW_COLUMNS} FROM withdraw_order WHERE id = $1 FOR UPDATE"
        ))
        .bind(row.id)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        if locked.status == WITHDRAW_STATUS_COMPLETED {
            tx.rollback().await.ok();
            let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
            return Ok(Self::fetch_withdraw_list_row(&mut conn, locked.id)
                .await?
                .to_item());
        }
        if locked.status != WITHDRAW_STATUS_APPROVED {
            return Err(AppError::conflict(
                "WITHDRAW_NOT_APPROVED",
                "仅待打款提现可记录打款成功",
            ));
        }
        sqlx::query(
            "UPDATE withdraw_order SET status = 'completed', paid_at = $2, payout_ref = $3, \
                    payout_note = $4, fail_reason = NULL, updated_at = $2 WHERE id = $1",
        )
        .bind(locked.id)
        .bind(now)
        .bind(&payout_ref)
        .bind(&payout_note)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let updated = sqlx::query_scalar::<_, i32>(
            "UPDATE distributor SET frozen_amount = frozen_amount - $2, \
                    withdrawn_amount = withdrawn_amount + $2, updated_at = $3 \
             WHERE id = $1 AND frozen_amount >= $2 RETURNING frozen_amount",
        )
        .bind(locked.distributor_id)
        .bind(locked.amount)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        if updated.is_none() {
            return Err(AppError::internal("提现冻结金额不足，无法完成打款"));
        }
        Self::insert_withdraw_log(
            &mut tx,
            locked.id,
            "payout_success",
            &actor.operator_name,
            Some(actor.operator_id),
            json!({ "payout_ref": payout_ref, "note": payout_note, "amount": locked.amount }),
            now,
        )
        .await?;
        tx.commit().await.map_err(Self::db_error)?;
        self.record_admin_action(
            actor,
            "distribution.withdraw_payout",
            "withdraw_order",
            locked.id,
            Some(locked.withdraw_no.clone()),
            Some(json!({ "status": locked.status, "fail_reason": locked.fail_reason })),
            Some(json!({
                "status": "completed",
                "payout_ref": payout_ref,
                "payout_note": payout_note,
                "amount": locked.amount,
            })),
        )
        .await;
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        Ok(Self::fetch_withdraw_list_row(&mut conn, locked.id)
            .await?
            .to_item())
    }

    pub async fn admin_payout_fail_withdraw(
        &self,
        actor: &AdminDistributionActor,
        meta: &RequestMeta,
        reference: &str,
        req: PayoutFailRequest,
    ) -> Result<WithdrawItem, AppError> {
        if !actor.has_withdraw() {
            self.write_denied_log(
                actor,
                "distribution.withdraw_payout_fail",
                "withdraw_order",
                Some(reference.to_string()),
                None,
                meta,
            )
            .await;
            return Err(AppError::forbidden());
        }
        let reason = clean_text(Some(req.reason.as_str()))
            .map(|value| truncate_chars(&value, MAX_REASON_CHARS))
            .ok_or_else(|| AppError::validation("reason", "打款失败原因必填"))?;
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let row = Self::resolve_withdraw_ref(&mut tx, reference).await?;
        let locked = sqlx::query_as::<_, WithdrawRow>(&format!(
            "SELECT {WITHDRAW_COLUMNS} FROM withdraw_order WHERE id = $1 FOR UPDATE"
        ))
        .bind(row.id)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        if locked.status == WITHDRAW_STATUS_COMPLETED {
            return Err(AppError::conflict(
                "WITHDRAW_ALREADY_COMPLETED",
                "提现已完成打款，不能标记失败",
            ));
        }
        if locked.status != WITHDRAW_STATUS_APPROVED {
            return Err(AppError::conflict(
                "WITHDRAW_NOT_APPROVED",
                "仅待打款提现可记录打款失败",
            ));
        }
        // 重复失败且原因一致：幂等返回，不重复追加失败原因与日志（不自动重试）。
        if locked.fail_reason.as_deref() == Some(reason.as_str()) {
            tx.rollback().await.ok();
            let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
            return Ok(Self::fetch_withdraw_list_row(&mut conn, locked.id)
                .await?
                .to_item());
        }
        sqlx::query("UPDATE withdraw_order SET fail_reason = $2, updated_at = $3 WHERE id = $1")
            .bind(locked.id)
            .bind(&reason)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        Self::insert_withdraw_log(
            &mut tx,
            locked.id,
            "payout_fail",
            &actor.operator_name,
            Some(actor.operator_id),
            json!({ "reason": reason, "amount": locked.amount, "status": "approved" }),
            now,
        )
        .await?;
        tx.commit().await.map_err(Self::db_error)?;
        self.record_admin_action(
            actor,
            "distribution.withdraw_payout_fail",
            "withdraw_order",
            locked.id,
            Some(locked.withdraw_no.clone()),
            Some(json!({ "status": locked.status, "fail_reason": locked.fail_reason })),
            Some(json!({ "status": "approved", "fail_reason": reason, "amount": locked.amount })),
        )
        .await;
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        Ok(Self::fetch_withdraw_list_row(&mut conn, locked.id)
            .await?
            .to_item())
    }
}
