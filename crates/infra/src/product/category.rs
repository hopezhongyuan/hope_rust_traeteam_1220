use std::collections::HashMap;

use serde_json::json;
use shop_domain::product::*;
use sqlx::PgConnection;

use super::model::*;
use super::service::{ProductService, ResolvedImage};

impl ProductService {
    async fn lock_category(conn: &mut PgConnection, id: i64) -> Result<CategoryRow, AppError> {
        let sql = format!("SELECT {CATEGORY_COLUMNS} FROM category WHERE id = $1 FOR UPDATE");
        let row = sqlx::query_as::<_, CategoryRow>(&sql)
            .bind(id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        match row {
            Some(category) if category.deleted_at.is_none() => Ok(category),
            _ => Err(AppError::not_found("CATEGORY_NOT_FOUND", "分类不存在")),
        }
    }

    async fn load_category_row(conn: &mut PgConnection, id: i64) -> Result<CategoryRow, AppError> {
        let sql = format!("SELECT {CATEGORY_COLUMNS} FROM category WHERE id = $1");
        let row = sqlx::query_as::<_, CategoryRow>(&sql)
            .bind(id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        match row {
            Some(category) if category.deleted_at.is_none() => Ok(category),
            _ => Err(AppError::not_found("CATEGORY_NOT_FOUND", "分类不存在")),
        }
    }

    fn category_log_value(category: &CategoryRow) -> serde_json::Value {
        json!({
            "id": category.id,
            "parent_id": category.parent_id,
            "level": category.level,
            "name": category.name,
            "sort_no": category.sort_no,
            "status": category.status,
            "image_url": category.image_url,
            "image_asset_id": category.image_asset_id,
        })
    }

    async fn ensure_unique_category_name(
        conn: &mut PgConnection,
        parent_id: Option<i64>,
        name: &str,
        exclude_id: Option<i64>,
    ) -> Result<(), AppError> {
        let parent_key = parent_id.unwrap_or(0);
        let existing: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM category \
             WHERE COALESCE(parent_id, 0) = $1 AND name = $2 AND deleted_at IS NULL \
               AND ($3::bigint IS NULL OR id <> $3)",
        )
        .bind(parent_key)
        .bind(name)
        .bind(exclude_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        if existing.is_some() {
            return Err(
                AppError::conflict("CATEGORY_NAME_TAKEN", "同级分类名称已存在").with_field("name"),
            );
        }
        Ok(())
    }

    async fn category_product_counts(
        conn: &mut PgConnection,
    ) -> Result<HashMap<i64, i64>, AppError> {
        let rows: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT category_id, COUNT(*) FROM product \
             WHERE deleted_at IS NULL AND category_id IS NOT NULL GROUP BY category_id",
        )
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        Ok(rows.into_iter().collect())
    }

    fn to_admin_item(category: &CategoryRow, product_count: i64) -> CategoryAdminItem {
        CategoryAdminItem {
            id: category.id,
            parent_id: category.parent_id,
            level: category.level,
            name: category.name.clone(),
            sort_no: category.sort_no,
            status: category.status,
            image_url: category.image_url.clone(),
            image_asset_id: category.image_asset_id,
            image_placeholder: category.image_url.is_none(),
            product_count,
            created_at: category.created_at,
            created_by: category.created_by,
            updated_at: category.updated_at,
            updated_by: category.updated_by,
        }
    }

    pub async fn list_categories_admin(&self) -> Result<CategoryListResponse, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let sql = format!(
            "SELECT {CATEGORY_COLUMNS} FROM category WHERE deleted_at IS NULL ORDER BY sort_no, id"
        );
        let rows = sqlx::query_as::<_, CategoryRow>(&sql)
            .fetch_all(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        let counts = Self::category_product_counts(&mut conn).await?;
        let mut level1: Vec<&CategoryRow> = rows.iter().filter(|c| c.level == 1).collect();
        let mut level2: Vec<&CategoryRow> = rows.iter().filter(|c| c.level == 2).collect();
        level1.sort_by_key(|c| (c.sort_no, c.id));
        level2.sort_by_key(|c| (c.sort_no, c.id));
        let mut items = Vec::with_capacity(rows.len());
        for parent in level1 {
            items.push(Self::to_admin_item(
                parent,
                counts.get(&parent.id).copied().unwrap_or(0),
            ));
            for child in level2.iter().filter(|c| c.parent_id == Some(parent.id)) {
                items.push(Self::to_admin_item(
                    child,
                    counts.get(&child.id).copied().unwrap_or(0),
                ));
            }
        }
        Ok(CategoryListResponse { items })
    }

    pub async fn create_category(
        &self,
        operator_id: i64,
        req: CategoryCreateRequest,
    ) -> Result<CategoryAdminItem, AppError> {
        let name = validate_category_name(&req.name)?;
        let status = validate_status(req.status.unwrap_or(1))?;
        let sort_no = req.sort_no.unwrap_or(100);

        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let level = match req.parent_id {
            Some(parent_id) => {
                let parent = Self::load_category_row(&mut tx, parent_id).await?;
                if parent.level != 1 {
                    return Err(AppError::new(
                        ErrorKind::BadRequest,
                        "CATEGORY_LEVEL_LIMIT",
                        "分类固定两级，不能在二级分类下创建子级",
                    ));
                }
                Self::ensure_unique_category_name(&mut tx, Some(parent_id), &name, None).await?;
                2
            }
            None => {
                Self::ensure_unique_category_name(&mut tx, None, &name, None).await?;
                1
            }
        };

        let image_input = req
            .image
            .ok_or_else(|| AppError::validation("image", "新分类必须上传分类图"))?;
        let resolved = self
            .resolve_images_on(&mut tx, &[image_input], true)
            .await?
            .into_iter()
            .next()
            .ok_or_else(|| AppError::validation("image", "新分类必须上传分类图"))?;

        let sql = format!(
            "INSERT INTO category (parent_id, level, name, sort_no, status, image_url, image_asset_id, \
             created_by, updated_by) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8) RETURNING {CATEGORY_COLUMNS}"
        );
        let created = sqlx::query_as::<_, CategoryRow>(&sql)
            .bind(req.parent_id)
            .bind(level)
            .bind(&name)
            .bind(sort_no)
            .bind(status)
            .bind(&resolved.url)
            .bind(resolved.asset_id)
            .bind(operator_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(Self::db_error)?;

        let new_refs: Vec<(i64, String)> = resolved
            .asset_id
            .map(|id| vec![(id, "image".to_string())])
            .unwrap_or_default();
        self.sync_asset_references_on(
            &mut tx,
            "category",
            "category",
            created.id,
            Some(created.name.clone()),
            &[],
            &new_refs,
        )
        .await?;
        if let Err(err) = tx.commit().await.map_err(Self::db_error) {
            self.rollback_asset_references(
                "category",
                "category",
                created.id,
                Some(created.name.clone()),
                &[],
                &new_refs,
            )
            .await;
            return Err(err);
        }

        self.record_operation_log(OperationLogEntry {
            operator_id,
            module: "product",
            action: "category.create".to_string(),
            target_type: "category",
            target_id: created.id,
            target_no: Some(created.name.clone()),
            before: None,
            after: Some(Self::category_log_value(&created)),
        })
        .await;

        Ok(Self::to_admin_item(&created, 0))
    }

    pub async fn update_category(
        &self,
        operator_id: i64,
        category_id: i64,
        req: CategoryUpdateRequest,
    ) -> Result<CategoryAdminItem, AppError> {
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let before = Self::lock_category(&mut tx, category_id).await?;
        let mut name = before.name.clone();
        if let Some(raw_name) = req.name {
            name = validate_category_name(&raw_name)?;
            Self::ensure_unique_category_name(&mut tx, before.parent_id, &name, Some(category_id))
                .await?;
        }
        let sort_no = req.sort_no.unwrap_or(before.sort_no);
        let status = match req.status {
            Some(value) => validate_status(value)?,
            None => before.status,
        };
        let mut image_url = before.image_url.clone();
        let mut image_asset_id = before.image_asset_id;
        let mut new_refs: Vec<(i64, String)> = image_asset_id
            .map(|id| vec![(id, "image".to_string())])
            .unwrap_or_default();
        if let Some(image_input) = req.image {
            let resolved: ResolvedImage = self
                .resolve_images_on(&mut tx, &[image_input], true)
                .await?
                .into_iter()
                .next()
                .ok_or_else(|| AppError::validation("image", "分类图不能为空"))?;
            image_url = Some(resolved.url);
            image_asset_id = resolved.asset_id;
            new_refs = image_asset_id
                .map(|id| vec![(id, "image".to_string())])
                .unwrap_or_default();
        }
        let old_refs: Vec<(i64, String)> = before
            .image_asset_id
            .map(|id| vec![(id, "image".to_string())])
            .unwrap_or_default();

        let sql = format!(
            "UPDATE category SET name = $2, sort_no = $3, status = $4, image_url = $5, \
             image_asset_id = $6, updated_at = now(), updated_by = $7 WHERE id = $1 \
             RETURNING {CATEGORY_COLUMNS}"
        );
        let updated = sqlx::query_as::<_, CategoryRow>(&sql)
            .bind(category_id)
            .bind(&name)
            .bind(sort_no)
            .bind(status)
            .bind(&image_url)
            .bind(image_asset_id)
            .bind(operator_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(Self::db_error)?;

        self.sync_asset_references_on(
            &mut tx,
            "category",
            "category",
            category_id,
            Some(updated.name.clone()),
            &old_refs,
            &new_refs,
        )
        .await?;
        if let Err(err) = tx.commit().await.map_err(Self::db_error) {
            self.rollback_asset_references(
                "category",
                "category",
                category_id,
                Some(updated.name.clone()),
                &old_refs,
                &new_refs,
            )
            .await;
            return Err(err);
        }

        self.record_operation_log(OperationLogEntry {
            operator_id,
            module: "product",
            action: "category.update".to_string(),
            target_type: "category",
            target_id: category_id,
            target_no: Some(updated.name.clone()),
            before: Some(Self::category_log_value(&before)),
            after: Some(Self::category_log_value(&updated)),
        })
        .await;

        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let count = Self::category_product_counts(&mut conn)
            .await?
            .get(&category_id)
            .copied()
            .unwrap_or(0);
        Ok(Self::to_admin_item(&updated, count))
    }

    pub async fn move_category(
        &self,
        operator_id: i64,
        category_id: i64,
        direction: &str,
    ) -> Result<CategoryListResponse, AppError> {
        if direction != "up" && direction != "down" {
            return Err(AppError::validation(
                "direction",
                "direction 只能为 up 或 down",
            ));
        }
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let target = Self::lock_category(&mut tx, category_id).await?;
        let sql = format!(
            "SELECT {CATEGORY_COLUMNS} FROM category \
             WHERE deleted_at IS NULL AND parent_id IS NOT DISTINCT FROM $1 \
             ORDER BY sort_no, id FOR UPDATE"
        );
        let mut siblings = sqlx::query_as::<_, CategoryRow>(&sql)
            .bind(target.parent_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        if let Some(index) = siblings.iter().position(|c| c.id == category_id) {
            let swap_with = if direction == "up" {
                index.checked_sub(1)
            } else if index + 1 < siblings.len() {
                Some(index + 1)
            } else {
                None
            };
            if let Some(other) = swap_with {
                siblings.swap(index, other);
                for (idx, sibling) in siblings.iter().enumerate() {
                    let new_sort = ((idx as i32) + 1) * 10;
                    if sibling.sort_no != new_sort {
                        sqlx::query(
                            "UPDATE category SET sort_no = $2, updated_at = now(), updated_by = $3 WHERE id = $1",
                        )
                        .bind(sibling.id)
                        .bind(new_sort)
                        .bind(operator_id)
                        .execute(&mut *tx)
                        .await
                        .map_err(Self::db_error)?;
                    }
                }
            }
        }
        tx.commit().await.map_err(Self::db_error)?;

        self.record_operation_log(OperationLogEntry {
            operator_id,
            module: "product",
            action: format!("category.move.{direction}"),
            target_type: "category",
            target_id: category_id,
            target_no: Some(target.name.clone()),
            before: Some(Self::category_log_value(&target)),
            after: None,
        })
        .await;

        self.list_categories_admin().await
    }

    pub async fn delete_category(
        &self,
        operator_id: i64,
        category_id: i64,
    ) -> Result<(), AppError> {
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let before = Self::lock_category(&mut tx, category_id).await?;
        if before.level == 1 {
            let child_count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM category WHERE parent_id = $1 AND deleted_at IS NULL",
            )
            .bind(category_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            if child_count > 0 {
                return Err(AppError::conflict(
                    "CATEGORY_HAS_CHILDREN",
                    format!("该分类下还有 {child_count} 个二级分类，请先删除或迁移二级分类"),
                ));
            }
        } else {
            let product_count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM product WHERE category_id = $1 AND deleted_at IS NULL",
            )
            .bind(category_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(Self::db_error)?;
            if product_count > 0 {
                return Err(AppError::conflict(
                    "CATEGORY_HAS_PRODUCTS",
                    format!("该分类下还有 {product_count} 个商品"),
                ));
            }
        }

        let old_refs: Vec<(i64, String)> = before
            .image_asset_id
            .map(|id| vec![(id, "image".to_string())])
            .unwrap_or_default();
        self.sync_asset_references_on(
            &mut tx,
            "category",
            "category",
            category_id,
            Some(before.name.clone()),
            &old_refs,
            &[],
        )
        .await?;

        let update_result = sqlx::query(
            "UPDATE category SET deleted_at = now(), deleted_by = $2, updated_at = now(), \
             updated_by = $2 WHERE id = $1",
        )
        .bind(category_id)
        .bind(operator_id)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error);
        match update_result {
            Ok(_) => {
                if let Err(err) = tx.commit().await.map_err(Self::db_error) {
                    self.rollback_asset_references(
                        "category",
                        "category",
                        category_id,
                        Some(before.name.clone()),
                        &old_refs,
                        &[],
                    )
                    .await;
                    return Err(err);
                }
            }
            Err(err) => {
                let _ = tx.rollback().await;
                self.rollback_asset_references(
                    "category",
                    "category",
                    category_id,
                    Some(before.name.clone()),
                    &old_refs,
                    &[],
                )
                .await;
                return Err(err);
            }
        }

        self.record_operation_log(OperationLogEntry {
            operator_id,
            module: "product",
            action: "category.delete".to_string(),
            target_type: "category",
            target_id: category_id,
            target_no: Some(before.name.clone()),
            before: Some(Self::category_log_value(&before)),
            after: None,
        })
        .await;
        Ok(())
    }
}
