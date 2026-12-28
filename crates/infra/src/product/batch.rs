use chrono::{DateTime, Utc};
use serde_json::json;
use shop_domain::product::*;

use super::service::ProductService;

impl ProductService {
    fn batch_item(product_id: i64, outcome: Result<(), AppError>) -> BatchItemResult {
        match outcome {
            Ok(()) => BatchItemResult {
                product_id,
                success: true,
                code: None,
                message: None,
            },
            Err(err) => BatchItemResult {
                product_id,
                success: false,
                code: Some(err.code),
                message: Some(err.message),
            },
        }
    }

    async fn record_batch_operation(
        &self,
        operator_id: i64,
        log_action: &str,
        action: &str,
        items: &[BatchItemResult],
        scheduled_at: Option<DateTime<Utc>>,
    ) {
        let product_count = items.len();
        let success_count = items.iter().filter(|item| item.success).count();
        let failure_count = product_count - success_count;
        let mut after = json!({
            "action": action,
            "product_count": product_count,
            "success_count": success_count,
            "failure_count": failure_count,
        });
        if let Some(scheduled_at) = scheduled_at {
            after["scheduled_at"] = json!(scheduled_at);
        }
        self.record_operation_log(OperationLogEntry {
            operator_id,
            module: "product",
            action: log_action.to_string(),
            target_type: "spu_batch",
            target_id: 0,
            target_no: None,
            before: None,
            after: Some(after),
        })
        .await;
    }

    fn build_batch_response(
        action: &str,
        items: Vec<BatchItemResult>,
        scheduled_at: Option<DateTime<Utc>>,
    ) -> BatchOperationResponse {
        let total = items.len() as u32;
        let success_count = items.iter().filter(|item| item.success).count() as u32;
        BatchOperationResponse {
            action: action.to_string(),
            total,
            success_count,
            failure_count: total - success_count,
            scheduled_at,
            items,
        }
    }

    async fn publish_one_for_batch(
        &self,
        operator_id: i64,
        product_id: i64,
    ) -> Result<(), AppError> {
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let before = Self::lock_product(&mut tx, product_id).await?;
        if before.status == "on_sale" {
            return Err(AppError::conflict("PRODUCT_ALREADY_ON_SALE", "商品已上架"));
        }
        let skus = Self::load_active_skus(&mut tx, product_id).await?;
        self.validate_publish(&mut tx, &before, &skus).await?;
        sqlx::query(
            "UPDATE product SET status = 'on_sale', published_at = now(), scheduled_action = NULL, \
             scheduled_at = NULL, schedule_failed_at = NULL, schedule_fail_reason = NULL, \
             version = version + 1, updated_at = now(), updated_by = $2 WHERE id = $1",
        )
        .bind(product_id)
        .bind(operator_id)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        Ok(())
    }

    async fn off_sale_one_for_batch(
        &self,
        operator_id: i64,
        product_id: i64,
    ) -> Result<(), AppError> {
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let before = Self::lock_product(&mut tx, product_id).await?;
        if before.status != "on_sale" {
            return Err(AppError::conflict("PRODUCT_NOT_ON_SALE", "商品未上架"));
        }
        sqlx::query(
            "UPDATE product SET status = 'off_sale', off_shelf_at = now(), scheduled_action = NULL, \
             scheduled_at = NULL, version = version + 1, updated_at = now(), updated_by = $2 \
             WHERE id = $1",
        )
        .bind(product_id)
        .bind(operator_id)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        Ok(())
    }

    async fn set_schedule_one_for_batch(
        &self,
        operator_id: i64,
        product_id: i64,
        action: &str,
        scheduled_at: DateTime<Utc>,
    ) -> Result<(), AppError> {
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
        sqlx::query(
            "UPDATE product SET scheduled_action = $2, scheduled_at = $3, \
             schedule_failed_at = NULL, schedule_fail_reason = NULL, version = version + 1, \
             updated_at = now(), updated_by = $4 WHERE id = $1",
        )
        .bind(product_id)
        .bind(action)
        .bind(scheduled_at)
        .bind(operator_id)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        Ok(())
    }

    async fn cancel_schedule_one_for_batch(
        &self,
        operator_id: i64,
        product_id: i64,
    ) -> Result<(), AppError> {
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let before = Self::lock_product(&mut tx, product_id).await?;
        if before.scheduled_action.is_none() && before.scheduled_at.is_none() {
            // 取消幂等：无挂起定时任务时保持原状态并返回成功。
            return Ok(());
        }
        sqlx::query(
            "UPDATE product SET scheduled_action = NULL, scheduled_at = NULL, version = version + 1, \
             updated_at = now(), updated_by = $2 WHERE id = $1",
        )
        .bind(product_id)
        .bind(operator_id)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        Ok(())
    }

    pub async fn batch_publish_products(
        &self,
        operator_id: i64,
        product_ids: &[i64],
    ) -> Result<BatchOperationResponse, AppError> {
        let ids = normalize_batch_product_ids(product_ids)?;
        let mut items = Vec::with_capacity(ids.len());
        for product_id in ids {
            let outcome = self.publish_one_for_batch(operator_id, product_id).await;
            items.push(Self::batch_item(product_id, outcome));
        }
        self.record_batch_operation(
            operator_id,
            "product.batch_publish",
            "publish",
            &items,
            None,
        )
        .await;
        Ok(Self::build_batch_response("publish", items, None))
    }

    pub async fn batch_off_sale_products(
        &self,
        operator_id: i64,
        product_ids: &[i64],
    ) -> Result<BatchOperationResponse, AppError> {
        let ids = normalize_batch_product_ids(product_ids)?;
        let mut items = Vec::with_capacity(ids.len());
        for product_id in ids {
            let outcome = self.off_sale_one_for_batch(operator_id, product_id).await;
            items.push(Self::batch_item(product_id, outcome));
        }
        self.record_batch_operation(
            operator_id,
            "product.batch_off_sale",
            "off_sale",
            &items,
            None,
        )
        .await;
        Ok(Self::build_batch_response("off_sale", items, None))
    }

    pub async fn batch_set_schedule(
        &self,
        operator_id: i64,
        req: BatchScheduleRequest,
    ) -> Result<BatchOperationResponse, AppError> {
        let ids = normalize_batch_product_ids(&req.product_ids)?;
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
        validate_schedule_time(self.now(), req.scheduled_at)?;
        let mut items = Vec::with_capacity(ids.len());
        for product_id in ids {
            let outcome = self
                .set_schedule_one_for_batch(operator_id, product_id, action, req.scheduled_at)
                .await;
            items.push(Self::batch_item(product_id, outcome));
        }
        self.record_batch_operation(
            operator_id,
            &format!("product.batch_schedule.{action}"),
            action,
            &items,
            Some(req.scheduled_at),
        )
        .await;
        Ok(Self::build_batch_response(
            action,
            items,
            Some(req.scheduled_at),
        ))
    }

    pub async fn batch_cancel_schedule(
        &self,
        operator_id: i64,
        product_ids: &[i64],
    ) -> Result<BatchOperationResponse, AppError> {
        let ids = normalize_batch_product_ids(product_ids)?;
        let mut items = Vec::with_capacity(ids.len());
        for product_id in ids {
            let outcome = self
                .cancel_schedule_one_for_batch(operator_id, product_id)
                .await;
            items.push(Self::batch_item(product_id, outcome));
        }
        self.record_batch_operation(
            operator_id,
            "product.batch_schedule.cancel",
            "cancel",
            &items,
            None,
        )
        .await;
        Ok(Self::build_batch_response("cancel", items, None))
    }
}
