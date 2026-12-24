use chrono::{DateTime, Utc};
use serde_json::json;
use shop_domain::product::*;

use super::model::{ProductRow, PRODUCT_COLUMNS};
use super::service::ProductService;

impl ProductService {
    fn schedule_state(product: &ProductRow) -> ScheduleState {
        ScheduleState {
            product_id: product.id,
            scheduled_action: product.scheduled_action.clone(),
            scheduled_at: product.scheduled_at,
            schedule_failed: product.schedule_failed_at.is_some(),
            schedule_fail_reason: product.schedule_fail_reason.clone(),
        }
    }

    pub async fn set_schedule(
        &self,
        operator_id: i64,
        product_id: i64,
        req: ScheduleRequest,
    ) -> Result<ScheduleState, AppError> {
        let action = match req.action.trim() {
            "on_sale" => "on_sale",
            "off_sale" => "off_sale",
            _ => {
                return Err(AppError::validation(
                    "action",
                    "action 只能为 on_sale 或 off_sale",
                ))
            }
        };
        let now = self.now();
        validate_schedule_time(now, req.scheduled_at)?;

        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let before = Self::lock_product(&mut tx, product_id).await?;
        match action {
            "on_sale" => {
                if before.status == "on_sale" {
                    return Err(AppError::conflict(
                        "SCHEDULE_ACTION_NOT_ALLOWED",
                        "当前已上架，不能设置定时上架",
                    ));
                }
                if before.status != "draft" && before.status != "off_sale" {
                    return Err(AppError::conflict(
                        "SCHEDULE_ACTION_NOT_ALLOWED",
                        "当前状态不能设置定时上架",
                    ));
                }
            }
            "off_sale" => {
                if before.status != "on_sale" {
                    return Err(AppError::conflict(
                        "SCHEDULE_ACTION_NOT_ALLOWED",
                        "当前未上架，不能设置定时下架",
                    ));
                }
            }
            _ => unreachable!(),
        }

        let sql = format!(
            "UPDATE product SET scheduled_action = $2, scheduled_at = $3, \
             schedule_failed_at = NULL, schedule_fail_reason = NULL, version = version + 1, \
             updated_at = now(), updated_by = $4 WHERE id = $1 RETURNING {PRODUCT_COLUMNS}"
        );
        let updated = sqlx::query_as::<_, ProductRow>(&sql)
            .bind(product_id)
            .bind(action)
            .bind(req.scheduled_at)
            .bind(operator_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;

        self.record_operation_log(OperationLogEntry {
            operator_id,
            module: "product",
            action: format!("product.schedule.{action}"),
            target_type: "spu",
            target_id: product_id,
            target_no: updated
                .spu_code
                .clone()
                .or_else(|| Some(updated.name.clone())),
            before: Some(json!({
                "scheduled_action": before.scheduled_action,
                "scheduled_at": before.scheduled_at,
            })),
            after: Some(json!({
                "scheduled_action": updated.scheduled_action,
                "scheduled_at": updated.scheduled_at,
            })),
        })
        .await;
        Ok(Self::schedule_state(&updated))
    }

    pub async fn cancel_schedule(
        &self,
        operator_id: i64,
        product_id: i64,
    ) -> Result<ScheduleState, AppError> {
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let before = Self::lock_product(&mut tx, product_id).await?;
        let sql = format!(
            "UPDATE product SET scheduled_action = NULL, scheduled_at = NULL, version = version + 1, \
             updated_at = now(), updated_by = $2 WHERE id = $1 RETURNING {PRODUCT_COLUMNS}"
        );
        let updated = sqlx::query_as::<_, ProductRow>(&sql)
            .bind(product_id)
            .bind(operator_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;

        self.record_operation_log(OperationLogEntry {
            operator_id,
            module: "product",
            action: "product.schedule.cancel".to_string(),
            target_type: "spu",
            target_id: product_id,
            target_no: updated
                .spu_code
                .clone()
                .or_else(|| Some(updated.name.clone())),
            before: Some(json!({
                "scheduled_action": before.scheduled_action,
                "scheduled_at": before.scheduled_at,
            })),
            after: Some(json!({
                "scheduled_action": updated.scheduled_action,
                "scheduled_at": updated.scheduled_at,
            })),
        })
        .await;
        Ok(Self::schedule_state(&updated))
    }

    async fn notify_schedule_failure(&self, product: &ProductRow, action: &str, reason: &str) {
        let mut recipients = vec![product.created_by];
        match self.notifications.product_admin_ids().await {
            Ok(admin_ids) => {
                for admin_id in admin_ids {
                    if !recipients.contains(&admin_id) {
                        recipients.push(admin_id);
                    }
                }
            }
            Err(err) => {
                tracing::warn!(error = %err, "load product admins failed");
            }
        }
        let action_text = if action == "on_sale" {
            "上架"
        } else {
            "下架"
        };
        let title = format!("商品定时{action_text}失败");
        let content = format!("商品「{}」定时{action_text}失败：{reason}", product.name);
        for user_id in recipients {
            if let Err(err) = self
                .notifications
                .send_in_app(user_id, &title, &content)
                .await
            {
                tracing::warn!(user_id, error = %err, "send in-app notification failed");
            }
        }
    }

    pub async fn execute_due_schedules(
        &self,
        now: DateTime<Utc>,
    ) -> Result<ScheduleRunReport, AppError> {
        let mut report = ScheduleRunReport {
            processed: 0,
            succeeded: 0,
            failed: 0,
        };
        loop {
            let due_ids: Vec<i64> = sqlx::query_scalar(
                "SELECT id FROM product \
                 WHERE scheduled_action IS NOT NULL AND scheduled_at IS NOT NULL \
                   AND scheduled_at <= $1 AND deleted_at IS NULL \
                 ORDER BY scheduled_at, id LIMIT 50",
            )
            .bind(now)
            .fetch_all(&self.pool)
            .await
            .map_err(Self::db_error)?;
            if due_ids.is_empty() {
                break;
            }
            let mut progressed = 0u32;
            for product_id in due_ids {
                let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
                let sql = format!(
                    "SELECT {PRODUCT_COLUMNS} FROM product \
                     WHERE id = $1 AND deleted_at IS NULL FOR UPDATE SKIP LOCKED"
                );
                let product = sqlx::query_as::<_, ProductRow>(&sql)
                    .bind(product_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(Self::db_error)?;
                let Some(product) = product else {
                    continue;
                };
                let due = product.scheduled_action.is_some()
                    && product
                        .scheduled_at
                        .map(|scheduled_at| scheduled_at <= now)
                        .unwrap_or(false);
                if !due {
                    continue;
                }
                let action = product.scheduled_action.clone().unwrap_or_default();
                let outcome: Result<ProductRow, AppError> = match action.as_str() {
                    "on_sale" => {
                        if product.status == "on_sale" {
                            Err(AppError::conflict(
                                "SCHEDULE_ACTION_NOT_ALLOWED",
                                "当前已上架，定时上架未执行",
                            ))
                        } else {
                            let skus = Self::load_active_skus(&mut tx, product_id).await?;
                            match self.validate_publish(&mut tx, &product, &skus).await {
                                Ok(()) => {
                                    let update_sql = format!(
                                        "UPDATE product SET status = 'on_sale', published_at = now(), \
                                         scheduled_action = NULL, scheduled_at = NULL, \
                                         schedule_failed_at = NULL, schedule_fail_reason = NULL, \
                                         version = version + 1, updated_at = now() \
                                         WHERE id = $1 RETURNING {PRODUCT_COLUMNS}"
                                    );
                                    sqlx::query_as::<_, ProductRow>(&update_sql)
                                        .bind(product_id)
                                        .fetch_one(&mut *tx)
                                        .await
                                        .map_err(Self::db_error)
                                }
                                Err(err) => Err(err),
                            }
                        }
                    }
                    "off_sale" => {
                        if product.status != "on_sale" {
                            Err(AppError::conflict(
                                "SCHEDULE_ACTION_NOT_ALLOWED",
                                "当前未上架，定时下架未执行",
                            ))
                        } else {
                            let update_sql = format!(
                                "UPDATE product SET status = 'off_sale', off_shelf_at = now(), \
                                 scheduled_action = NULL, scheduled_at = NULL, \
                                 schedule_failed_at = NULL, schedule_fail_reason = NULL, \
                                 version = version + 1, updated_at = now() \
                                 WHERE id = $1 RETURNING {PRODUCT_COLUMNS}"
                            );
                            sqlx::query_as::<_, ProductRow>(&update_sql)
                                .bind(product_id)
                                .fetch_one(&mut *tx)
                                .await
                                .map_err(Self::db_error)
                        }
                    }
                    _ => Err(AppError::internal("未知定时动作")),
                };

                match outcome {
                    Ok(updated) => {
                        tx.commit().await.map_err(Self::db_error)?;
                        report.processed += 1;
                        report.succeeded += 1;
                        progressed += 1;
                        self.record_operation_log(OperationLogEntry {
                            operator_id: product.created_by,
                            module: "product",
                            action: format!("product.schedule_execute.{action}"),
                            target_type: "spu",
                            target_id: product_id,
                            target_no: updated
                                .spu_code
                                .clone()
                                .or_else(|| Some(updated.name.clone())),
                            before: Some(json!({
                                "status": product.status,
                                "scheduled_action": product.scheduled_action,
                                "scheduled_at": product.scheduled_at,
                            })),
                            after: Some(json!({
                                "status": updated.status,
                                "published_at": updated.published_at,
                                "off_shelf_at": updated.off_shelf_at,
                            })),
                        })
                        .await;
                    }
                    Err(err) => {
                        sqlx::query(
                            "UPDATE product SET scheduled_action = NULL, scheduled_at = NULL, \
                             schedule_failed_at = now(), schedule_fail_reason = $2, \
                             version = version + 1, updated_at = now() WHERE id = $1",
                        )
                        .bind(product_id)
                        .bind(&err.message)
                        .execute(&mut *tx)
                        .await
                        .map_err(Self::db_error)?;
                        tx.commit().await.map_err(Self::db_error)?;
                        report.processed += 1;
                        report.failed += 1;
                        progressed += 1;
                        self.notify_schedule_failure(&product, &action, &err.message)
                            .await;
                        self.record_operation_log(OperationLogEntry {
                            operator_id: product.created_by,
                            module: "product",
                            action: format!("product.schedule_failed.{action}"),
                            target_type: "spu",
                            target_id: product_id,
                            target_no: product
                                .spu_code
                                .clone()
                                .or_else(|| Some(product.name.clone())),
                            before: Some(json!({
                                "status": product.status,
                                "scheduled_action": product.scheduled_action,
                                "scheduled_at": product.scheduled_at,
                            })),
                            after: Some(json!({
                                "status": product.status,
                                "schedule_failed": true,
                                "reason": err.message,
                            })),
                        })
                        .await;
                    }
                }
            }
            if progressed == 0 {
                break;
            }
        }
        Ok(report)
    }
}
