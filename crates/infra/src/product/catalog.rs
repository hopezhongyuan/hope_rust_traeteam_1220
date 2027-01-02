use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use shop_domain::product::*;
use sqlx::{PgConnection, Postgres, QueryBuilder};

use super::model::*;
use super::service::{ProductService, ResolvedImage, StockSnapshot};

fn combo_key(pairs: &[(String, String)]) -> String {
    let mut sorted = pairs.to_vec();
    sorted.sort();
    sorted
        .iter()
        .map(|(group, value)| format!("{group}\u{1f}{value}"))
        .collect::<Vec<_>>()
        .join("\u{1e}")
}

fn spec_text_for(pairs: &[(String, String)]) -> String {
    if pairs.is_empty() {
        "默认".to_string()
    } else {
        pairs
            .iter()
            .map(|(_, value)| value.clone())
            .collect::<Vec<_>>()
            .join(" / ")
    }
}

fn image_refs(main_asset_id: Option<i64>, carousel_assets: &[Option<i64>]) -> Vec<(i64, String)> {
    let mut refs = Vec::new();
    if let Some(asset_id) = main_asset_id {
        refs.push((asset_id, "main_image".to_string()));
    }
    for (index, asset_id) in carousel_assets.iter().enumerate() {
        if let Some(asset_id) = asset_id {
            refs.push((*asset_id, format!("image_{index}")));
        }
    }
    refs
}

impl ProductService {
    fn product_log_value(product: &ProductRow) -> Value {
        json!({
            "id": product.id,
            "spu_code": product.spu_code,
            "name": product.name,
            "category_id": product.category_id,
            "status": product.status,
            "main_image_url": product.main_image_url,
            "main_image_asset_id": product.main_image_asset_id,
            "image_urls": product.image_urls,
            "image_asset_ids": product.image_asset_ids,
            "detail_html": product.detail_html,
            "exclude_member_discount": product.exclude_member_discount,
            "purchase_limit": product.purchase_limit,
            "price_min_cents": product.price_min_cents,
            "price_max_cents": product.price_max_cents,
            "sku_count": product.sku_count,
            "version": product.version,
        })
    }

    async fn load_sku_maps(
        conn: &mut PgConnection,
        product_id: i64,
    ) -> Result<(Vec<SkuRow>, HashMap<String, i64>, HashMap<i64, String>), AppError> {
        let skus = Self::load_active_skus(&mut *conn, product_id).await?;
        let relations = Self::load_sku_relations(&mut *conn, product_id).await?;
        let mut rel_map: HashMap<i64, Vec<SkuRelationRow>> = HashMap::new();
        for rel in relations {
            rel_map.entry(rel.sku_id).or_default().push(rel);
        }
        let mut key_to_sku = HashMap::new();
        let mut sku_to_key = HashMap::new();
        for sku in &skus {
            let pairs: Vec<(String, String)> = rel_map
                .get(&sku.id)
                .map(|rels| {
                    rels.iter()
                        .map(|r| (r.group_name.clone(), r.value.clone()))
                        .collect()
                })
                .unwrap_or_default();
            let key = combo_key(&pairs);
            key_to_sku.entry(key.clone()).or_insert(sku.id);
            sku_to_key.insert(sku.id, key);
        }
        Ok((skus, key_to_sku, sku_to_key))
    }

    async fn rebuild_specs(
        &self,
        conn: &mut PgConnection,
        product_id: i64,
        product_status: &str,
        operator_id: i64,
        normalized: &[NormalizedSpecGroup],
    ) -> Result<(), AppError> {
        let existing_groups = Self::load_active_groups(&mut *conn, product_id).await?;
        let mut group_ids: HashMap<String, i64> = existing_groups
            .iter()
            .map(|(group, _)| (group.name.clone(), group.id))
            .collect();
        let mut existing_value_ids: HashMap<(String, String), i64> = HashMap::new();
        for (group, values) in &existing_groups {
            for value in values {
                existing_value_ids.insert((group.name.clone(), value.value.clone()), value.id);
            }
        }

        let (existing_skus, _, _) = Self::load_sku_maps(&mut *conn, product_id).await?;
        let relations = Self::load_sku_relations(&mut *conn, product_id).await?;
        let mut rel_map: HashMap<i64, Vec<SkuRelationRow>> = HashMap::new();
        for rel in relations {
            rel_map.entry(rel.sku_id).or_default().push(rel);
        }
        let mut existing_by_key: HashMap<String, (i64, HashSet<i64>)> = HashMap::new();
        for sku in &existing_skus {
            let rels = rel_map.get(&sku.id).cloned().unwrap_or_default();
            let pairs: Vec<(String, String)> = rels
                .iter()
                .map(|r| (r.group_name.clone(), r.value.clone()))
                .collect();
            let key = combo_key(&pairs);
            let value_ids: HashSet<i64> = rels.iter().map(|r| r.spec_value_id).collect();
            existing_by_key.entry(key).or_insert((sku.id, value_ids));
        }

        let mut desired_value_ids: HashMap<(String, String), i64> = HashMap::new();
        for (group_index, group) in normalized.iter().enumerate() {
            let group_sort = ((group_index as i32) + 1) * 10;
            let group_id = if let Some(group_id) = group_ids.get(&group.name).copied() {
                sqlx::query(
                    "UPDATE spec_group SET sort_no = $2, updated_at = now(), updated_by = $3 WHERE id = $1",
                )
                .bind(group_id)
                .bind(group_sort)
                .bind(operator_id)
                .execute(&mut *conn)
                .await
                .map_err(Self::db_error)?;
                group_id
            } else {
                let group_id: i64 = sqlx::query_scalar(
                    "INSERT INTO spec_group (product_id, name, sort_no, created_by, updated_by) \
                     VALUES ($1, $2, $3, $4, $4) RETURNING id",
                )
                .bind(product_id)
                .bind(&group.name)
                .bind(group_sort)
                .bind(operator_id)
                .fetch_one(&mut *conn)
                .await
                .map_err(Self::db_error)?;
                group_ids.insert(group.name.clone(), group_id);
                group_id
            };
            for (value_index, value) in group.values.iter().enumerate() {
                let value_sort = ((value_index as i32) + 1) * 10;
                let key = (group.name.clone(), value.clone());
                let value_id = if let Some(value_id) = existing_value_ids.get(&key).copied() {
                    sqlx::query(
                        "UPDATE spec_value SET sort_no = $2, updated_at = now(), updated_by = $3 WHERE id = $1",
                    )
                    .bind(value_id)
                    .bind(value_sort)
                    .bind(operator_id)
                    .execute(&mut *conn)
                    .await
                    .map_err(Self::db_error)?;
                    value_id
                } else {
                    let value_id: i64 = sqlx::query_scalar(
                        "INSERT INTO spec_value (group_id, value, sort_no, created_by, updated_by) \
                         VALUES ($1, $2, $3, $4, $4) RETURNING id",
                    )
                    .bind(group_id)
                    .bind(value)
                    .bind(value_sort)
                    .bind(operator_id)
                    .fetch_one(&mut *conn)
                    .await
                    .map_err(Self::db_error)?;
                    value_id
                };
                desired_value_ids.insert(key, value_id);
            }
        }

        let desired_group_names: HashSet<&str> =
            normalized.iter().map(|group| group.name.as_str()).collect();
        for (group, values) in &existing_groups {
            if !desired_group_names.contains(group.name.as_str()) {
                sqlx::query(
                    "UPDATE spec_value SET deleted_at = now(), deleted_by = $2, updated_at = now(), \
                     updated_by = $2 WHERE group_id = $1 AND deleted_at IS NULL",
                )
                .bind(group.id)
                .bind(operator_id)
                .execute(&mut *conn)
                .await
                .map_err(Self::db_error)?;
                sqlx::query(
                    "UPDATE spec_group SET deleted_at = now(), deleted_by = $2, updated_at = now(), \
                     updated_by = $2 WHERE id = $1",
                )
                .bind(group.id)
                .bind(operator_id)
                .execute(&mut *conn)
                .await
                .map_err(Self::db_error)?;
            } else {
                for value in values {
                    if !desired_value_ids.contains_key(&(group.name.clone(), value.value.clone())) {
                        sqlx::query(
                            "UPDATE spec_value SET deleted_at = now(), deleted_by = $2, updated_at = now(), \
                             updated_by = $2 WHERE id = $1",
                        )
                        .bind(value.id)
                        .bind(operator_id)
                        .execute(&mut *conn)
                        .await
                        .map_err(Self::db_error)?;
                    }
                }
            }
        }

        let combos = cartesian_combos(normalized);
        let mut desired: HashMap<String, (Vec<i64>, String)> = HashMap::new();
        let mut desired_order: Vec<String> = Vec::with_capacity(combos.len());
        for combo in &combos {
            let key = combo_key(combo);
            let value_ids: Vec<i64> = combo
                .iter()
                .filter_map(|pair| desired_value_ids.get(pair).copied())
                .collect();
            desired.insert(key.clone(), (value_ids, spec_text_for(combo)));
            desired_order.push(key);
        }

        let mut removed_ids: Vec<i64> = Vec::new();
        for (key, (sku_id, value_ids)) in &existing_by_key {
            let keep = desired
                .get(key)
                .map(|(desired_ids, _)| {
                    desired_ids.iter().copied().collect::<HashSet<_>>() == *value_ids
                })
                .unwrap_or(false);
            if !keep {
                removed_ids.push(*sku_id);
            }
        }
        if !removed_ids.is_empty() {
            // 从未提交过初始库存（initial_stock 为空/0）的草稿 SKU 不查询 08，
            // 避免仅填名称保存草稿后再添加规格时因 08 未联通而卡死（F-01）。
            // 非草稿 SKU 或已提交过初始库存的草稿 SKU 仍按原规则向 08 校验库存。
            let initial_stock_by_sku: HashMap<i64, Option<i32>> = existing_skus
                .iter()
                .map(|sku| (sku.id, sku.initial_stock))
                .collect();
            let stock_check_ids: Vec<i64> = removed_ids
                .iter()
                .copied()
                .filter(|sku_id| {
                    let initial = initial_stock_by_sku
                        .get(sku_id)
                        .copied()
                        .flatten()
                        .unwrap_or(0);
                    !(product_status == "draft" && initial <= 0)
                })
                .collect();
            if !stock_check_ids.is_empty() {
                let stock = self.fetch_stock_on(&mut *conn, &stock_check_ids).await;
                if !stock.connected {
                    return Err(AppError::service_unavailable(
                        "INVENTORY_NOT_CONNECTED",
                        "08 库存服务未联通，无法校验规格移除时的库存",
                    ));
                }
                for sku_id in &stock_check_ids {
                    let available = stock.map.get(sku_id).copied().unwrap_or(0);
                    if available > 0 {
                        return Err(AppError::conflict(
                            "SKU_HAS_STOCK",
                            format!("该规格下有 {available} 件库存"),
                        ));
                    }
                }
            }
            sqlx::query(
                "UPDATE sku SET deleted_at = now(), deleted_by = $2, updated_at = now(), updated_by = $2 \
                 WHERE id = ANY($1)",
            )
            .bind(&removed_ids)
            .bind(operator_id)
            .execute(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        }

        for key in desired_order {
            let (value_ids, spec_text) = desired.remove(&key).expect("desired combo exists");
            let kept_sku = existing_by_key
                .get(&key)
                .and_then(|(sku_id, existing_ids)| {
                    let desired_set: HashSet<i64> = value_ids.iter().copied().collect();
                    if *existing_ids == desired_set && !removed_ids.contains(sku_id) {
                        Some(*sku_id)
                    } else {
                        None
                    }
                });
            if let Some(sku_id) = kept_sku {
                sqlx::query(
                    "UPDATE sku SET spec_text = $2, updated_at = now(), updated_by = $3 \
                     WHERE id = $1 AND spec_text <> $2",
                )
                .bind(sku_id)
                .bind(&spec_text)
                .bind(operator_id)
                .execute(&mut *conn)
                .await
                .map_err(Self::db_error)?;
            } else {
                let sku_id: i64 = sqlx::query_scalar(
                    "INSERT INTO sku (product_id, spec_text, created_by, updated_by) \
                     VALUES ($1, $2, $3, $3) RETURNING id",
                )
                .bind(product_id)
                .bind(&spec_text)
                .bind(operator_id)
                .fetch_one(&mut *conn)
                .await
                .map_err(Self::db_error)?;
                for value_id in value_ids {
                    sqlx::query(
                        "INSERT INTO sku_spec_value (sku_id, spec_value_id) VALUES ($1, $2)",
                    )
                    .bind(sku_id)
                    .bind(value_id)
                    .execute(&mut *conn)
                    .await
                    .map_err(Self::db_error)?;
                }
            }
        }
        Ok(())
    }

    async fn apply_sku_inputs(
        &self,
        conn: &mut PgConnection,
        product: &ProductRow,
        operator_id: i64,
        inputs: &[SkuInput],
    ) -> Result<Vec<(i64, i32)>, AppError> {
        if inputs.is_empty() {
            return Ok(Vec::new());
        }
        let groups = Self::load_active_groups(&mut *conn, product.id).await?;
        let group_names: Vec<String> = groups.iter().map(|(g, _)| g.name.clone()).collect();
        let (skus, key_to_sku, sku_to_key) = Self::load_sku_maps(&mut *conn, product.id).await?;
        let mut rows_by_id: HashMap<i64, SkuRow> =
            skus.into_iter().map(|sku| (sku.id, sku)).collect();
        let mut newly_initial: Vec<(i64, i32)> = Vec::new();

        for input in inputs {
            let sku_id = if let Some(spec_values) = &input.spec_values {
                if spec_values.len() != group_names.len() {
                    return Err(AppError::validation(
                        "spec_values",
                        "spec_values 数量需与规格项数量一致",
                    ));
                }
                let pairs: Vec<(String, String)> = group_names
                    .iter()
                    .cloned()
                    .zip(spec_values.iter().map(|v| v.trim().to_string()))
                    .collect();
                let key = combo_key(&pairs);
                *key_to_sku
                    .get(&key)
                    .ok_or_else(|| AppError::validation("spec_values", "规格组合不存在"))?
            } else if let Some(id) = input.id {
                if !sku_to_key.contains_key(&id) {
                    return Err(AppError::validation("id", "SKU 不存在或已删除"));
                }
                id
            } else if rows_by_id.len() == 1 {
                *rows_by_id.keys().next().expect("one sku")
            } else {
                return Err(AppError::validation(
                    "skus",
                    "请为每个 SKU 指定 spec_values 或 id",
                ));
            };

            let row = rows_by_id
                .get_mut(&sku_id)
                .ok_or_else(|| AppError::validation("id", "SKU 不存在或已删除"))?;

            if let Some(raw_code) = &input.code {
                let trimmed = raw_code.trim();
                let new_code = if trimmed.is_empty() {
                    None
                } else {
                    Some(validate_sku_code(trimmed)?)
                };
                if product.status == "on_sale" && new_code != row.code {
                    return Err(AppError::conflict(
                        "SKU_CODE_READONLY",
                        "上架后 SKU 编码不可修改",
                    ));
                }
                if let Some(code) = &new_code {
                    if row.code.as_deref() != Some(code.as_str()) {
                        let existing: Option<i64> =
                            sqlx::query_scalar("SELECT id FROM sku WHERE code = $1 AND id <> $2")
                                .bind(code)
                                .bind(row.id)
                                .fetch_optional(&mut *conn)
                                .await
                                .map_err(Self::db_error)?;
                        if existing.is_some() {
                            return Err(AppError::conflict(
                                "SKU_CODE_TAKEN",
                                "编码已被占用（含已删除 SKU）",
                            )
                            .with_field("code"));
                        }
                    }
                }
                row.code = new_code;
            }
            if let Some(price_cents) = input.price_cents {
                validate_price_cents(price_cents)?;
                row.price_cents = Some(price_cents);
            }
            if let Some(qty) = input.initial_stock {
                validate_initial_stock(qty)?;
                if product.status != "draft" {
                    if row.initial_stock != Some(qty) {
                        return Err(AppError::conflict(
                            "INITIAL_STOCK_READONLY",
                            "仅草稿态可填写初始库存",
                        ));
                    }
                } else if let Some(existing) = row.initial_stock {
                    if existing != qty {
                        return Err(AppError::conflict(
                            "INITIAL_STOCK_LOCKED",
                            "初始库存仅可填写一次",
                        ));
                    }
                } else {
                    row.initial_stock = Some(qty);
                    if qty > 0 {
                        newly_initial.push((row.id, qty));
                    }
                }
            }
            sqlx::query(
                "UPDATE sku SET code = $2, price_cents = $3, initial_stock = $4, \
                 updated_at = now(), updated_by = $5 WHERE id = $1",
            )
            .bind(row.id)
            .bind(&row.code)
            .bind(row.price_cents)
            .bind(row.initial_stock)
            .bind(operator_id)
            .execute(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        }
        Ok(newly_initial)
    }

    async fn refresh_product_aggregates(
        conn: &mut PgConnection,
        product_id: i64,
    ) -> Result<Vec<SkuRow>, AppError> {
        let active_skus = Self::load_active_skus(&mut *conn, product_id).await?;
        let (min, max) = Self::price_range_from_skus(&active_skus);
        sqlx::query(
            "UPDATE product SET price_min_cents = $2, price_max_cents = $3, sku_count = $4 \
             WHERE id = $1",
        )
        .bind(product_id)
        .bind(min)
        .bind(max)
        .bind(active_skus.len() as i32)
        .execute(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        Ok(active_skus)
    }

    pub(crate) async fn validate_publish(
        &self,
        conn: &mut PgConnection,
        product: &ProductRow,
        skus: &[SkuRow],
    ) -> Result<(), AppError> {
        let mut errors: Vec<String> = Vec::new();
        let mut sku_errors: Vec<Value> = Vec::new();
        let mut first_sku_error: Option<String> = None;

        if validate_product_name(&product.name).is_err() {
            errors.push("商品名称需为 2–60 个字符".to_string());
        }
        match &product.spu_code {
            None => errors.push("SPU 编码未填写".to_string()),
            Some(code) => {
                if let Err(err) = validate_spu_code(code) {
                    errors.push(err.message);
                }
            }
        }
        match product.category_id {
            None => errors.push("分类未选择".to_string()),
            Some(category_id) => {
                if let Err(err) = Self::validate_category_for_product(&mut *conn, category_id).await
                {
                    errors.push(err.message);
                }
            }
        }
        if product
            .main_image_url
            .as_deref()
            .map(|url| url.trim().is_empty())
            .unwrap_or(true)
        {
            errors.push("主图未上传".to_string());
        }
        if product.detail_html.trim().is_empty() {
            errors.push("详情未填写".to_string());
        }
        if skus.is_empty() {
            errors.push("至少需要 1 个 SKU".to_string());
        }
        for sku in skus {
            let mut sku_errs: Vec<String> = Vec::new();
            match &sku.code {
                None => sku_errs.push("编码未填写".to_string()),
                Some(code) => {
                    if let Err(err) = validate_sku_code(code) {
                        sku_errs.push(err.message);
                    }
                }
            }
            match sku.price_cents {
                None => sku_errs.push("价格未填写".to_string()),
                Some(price) => {
                    if let Err(err) = validate_price_cents(price) {
                        sku_errs.push(err.message);
                    }
                }
            }
            if !sku_errs.is_empty() {
                let summary = format!("SKU「{}」{}", sku.spec_text, sku_errs[0]);
                if first_sku_error.is_none() {
                    first_sku_error = Some(summary);
                }
                sku_errors.push(json!({
                    "sku_id": sku.id,
                    "spec_text": sku.spec_text,
                    "errors": sku_errs,
                }));
            }
        }
        if !errors.is_empty() || !sku_errors.is_empty() {
            let summary = first_sku_error
                .or_else(|| errors.first().cloned())
                .unwrap_or_else(|| "校验未通过".to_string());
            return Err(AppError::bad_request(
                "PUBLISH_VALIDATION_FAILED",
                format!("上架校验未通过：{summary}"),
            )
            .with_details(json!({
                "errors": errors,
                "sku_errors": sku_errors,
            })));
        }
        Ok(())
    }

    pub async fn create_product(
        &self,
        operator_id: i64,
        req: ProductCreateRequest,
    ) -> Result<ProductAdminDetail, AppError> {
        let name = validate_product_name(&req.name)?;
        let purchase_limit = validate_purchase_limit(req.purchase_limit.unwrap_or(0))?;
        let spu_code = match req
            .spu_code
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(code) => Some(validate_spu_code(code)?),
            None => None,
        };
        let normalized_specs = normalize_spec_groups(&req.spec_groups)?;
        if req.images.len() > MAX_CAROUSEL_IMAGES {
            return Err(AppError::validation("images", "轮播图最多 9 张"));
        }
        let main_resolved: Option<ResolvedImage> = match req.main_image.as_ref() {
            Some(input) => self
                .resolve_images(std::slice::from_ref(input), false)
                .await?
                .into_iter()
                .next(),
            None => None,
        };
        let carousel_resolved = self.resolve_images(&req.images, false).await?;

        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        if let Some(code) = &spu_code {
            let existing: Option<i64> =
                sqlx::query_scalar("SELECT id FROM product WHERE spu_code = $1")
                    .bind(code)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(Self::db_error)?;
            if existing.is_some() {
                return Err(AppError::conflict(
                    "SPU_CODE_TAKEN",
                    "SPU 编码已被占用（含已删除商品）",
                )
                .with_field("spu_code"));
            }
        }
        if let Some(category_id) = req.category_id {
            Self::validate_category_for_product(&mut tx, category_id).await?;
        }

        let image_urls = json!(carousel_resolved
            .iter()
            .map(|img| img.url.clone())
            .collect::<Vec<_>>());
        let image_asset_ids = json!(carousel_resolved
            .iter()
            .map(|img| img.asset_id)
            .collect::<Vec<Option<i64>>>());
        let sql = format!(
            "INSERT INTO product (spu_code, name, category_id, main_image_url, main_image_asset_id, \
             image_urls, image_asset_ids, detail_html, exclude_member_discount, purchase_limit, created_by, updated_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $11) RETURNING {PRODUCT_COLUMNS}"
        );
        let mut product = sqlx::query_as::<_, ProductRow>(&sql)
            .bind(&spu_code)
            .bind(&name)
            .bind(req.category_id)
            .bind(main_resolved.as_ref().map(|img| img.url.clone()))
            .bind(main_resolved.as_ref().and_then(|img| img.asset_id))
            .bind(&image_urls)
            .bind(&image_asset_ids)
            .bind(req.detail_html.clone().unwrap_or_default())
            .bind(req.exclude_member_discount.unwrap_or(false))
            .bind(purchase_limit)
            .bind(operator_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(Self::db_error)?;

        self.rebuild_specs(
            &mut tx,
            product.id,
            &product.status,
            operator_id,
            &normalized_specs,
        )
        .await?;
        let newly_initial = self
            .apply_sku_inputs(&mut tx, &product, operator_id, &req.skus)
            .await?;
        Self::refresh_product_aggregates(&mut tx, product.id).await?;
        product = Self::load_product(&mut tx, product.id).await?;

        let new_refs = image_refs(
            product.main_image_asset_id,
            &Self::parse_optional_i64_vec(&product.image_asset_ids),
        );
        let product_no = product
            .spu_code
            .clone()
            .or_else(|| Some(product.name.clone()));
        self.sync_asset_references_on(
            &mut tx,
            "product",
            "spu",
            product.id,
            product_no.clone(),
            &[],
            &new_refs,
        )
        .await?;
        // 初始入库与商品、素材引用共用同一事务/连接：任一步失败连同锁定流水原子回滚。
        let initial_logs = match self
            .submit_initial_stock_on(&mut tx, product.id, &newly_initial)
            .await
        {
            Ok(logs) => logs,
            Err(err) => {
                let _ = tx.rollback().await;
                self.rollback_asset_references(
                    "product",
                    "spu",
                    product.id,
                    product_no,
                    &new_refs,
                    &[],
                )
                .await;
                return Err(err);
            }
        };
        if let Err(err) = tx.commit().await.map_err(Self::db_error) {
            self.rollback_asset_references(
                "product",
                "spu",
                product.id,
                product_no,
                &new_refs,
                &[],
            )
            .await;
            return Err(err);
        }
        if let Some(service) = &self.realtime_inventory {
            for log in initial_logs {
                service.record_operation_log(log).await;
            }
        }

        self.record_operation_log(OperationLogEntry {
            operator_id,
            module: "product",
            action: "product.create".to_string(),
            target_type: "spu",
            target_id: product.id,
            target_no: product
                .spu_code
                .clone()
                .or_else(|| Some(product.name.clone())),
            before: None,
            after: Some(Self::product_log_value(&product)),
        })
        .await;

        self.get_product_admin_detail(product.id).await
    }

    pub async fn update_product(
        &self,
        operator_id: i64,
        product_id: i64,
        req: ProductUpdateRequest,
    ) -> Result<ProductAdminDetail, AppError> {
        let normalized_specs = match &req.spec_groups {
            Some(groups) => Some(normalize_spec_groups(groups)?),
            None => None,
        };
        if let Some(images) = &req.images {
            if images.len() > MAX_CAROUSEL_IMAGES {
                return Err(AppError::validation("images", "轮播图最多 9 张"));
            }
        }
        let main_resolved: Option<ResolvedImage> = match req.main_image.as_ref() {
            Some(input) => self
                .resolve_images(std::slice::from_ref(input), false)
                .await?
                .into_iter()
                .next(),
            None => None,
        };
        let carousel_resolved = match &req.images {
            Some(images) => Some(self.resolve_images(images, false).await?),
            None => None,
        };

        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let before = Self::lock_product(&mut tx, product_id).await?;
        if let Some(expected_version) = req.version {
            if before.version != expected_version {
                return Err(AppError::conflict(
                    "VERSION_CONFLICT",
                    "内容已被他人更新，请刷新后重试",
                ));
            }
        }

        let name = match &req.name {
            Some(raw) => validate_product_name(raw)?,
            None => before.name.clone(),
        };
        let spu_code = match req.spu_code.as_deref() {
            Some(raw) => {
                let trimmed = raw.trim();
                let new_code = if trimmed.is_empty() {
                    None
                } else {
                    Some(validate_spu_code(trimmed)?)
                };
                let readonly = before.status == "on_sale" || before.published_at.is_some();
                if readonly && new_code != before.spu_code {
                    return Err(AppError::conflict(
                        "SPU_CODE_READONLY",
                        "上架后 SPU 编码不可修改",
                    ));
                }
                if !readonly && new_code != before.spu_code {
                    if let Some(code) = &new_code {
                        let existing: Option<i64> = sqlx::query_scalar(
                            "SELECT id FROM product WHERE spu_code = $1 AND id <> $2",
                        )
                        .bind(code)
                        .bind(product_id)
                        .fetch_optional(&mut *tx)
                        .await
                        .map_err(Self::db_error)?;
                        if existing.is_some() {
                            return Err(AppError::conflict(
                                "SPU_CODE_TAKEN",
                                "SPU 编码已被占用（含已删除商品）",
                            )
                            .with_field("spu_code"));
                        }
                    }
                }
                new_code
            }
            None => before.spu_code.clone(),
        };
        let category_id = match req.category_id {
            Some(category_id) => {
                Self::validate_category_for_product(&mut tx, category_id).await?;
                Some(category_id)
            }
            None => before.category_id,
        };
        let main_image_url = match &main_resolved {
            Some(img) => Some(img.url.clone()),
            None => before.main_image_url.clone(),
        };
        let main_image_asset_id = match &main_resolved {
            Some(img) => img.asset_id,
            None => before.main_image_asset_id,
        };
        let image_urls_json = match &carousel_resolved {
            Some(images) => json!(images.iter().map(|img| img.url.clone()).collect::<Vec<_>>()),
            None => before.image_urls.clone(),
        };
        let image_asset_ids_json = match &carousel_resolved {
            Some(images) => json!(images
                .iter()
                .map(|img| img.asset_id)
                .collect::<Vec<Option<i64>>>()),
            None => before.image_asset_ids.clone(),
        };
        let detail_html = req
            .detail_html
            .clone()
            .unwrap_or_else(|| before.detail_html.clone());
        let exclude_member_discount = req
            .exclude_member_discount
            .unwrap_or(before.exclude_member_discount);
        let purchase_limit = match req.purchase_limit {
            Some(limit) => validate_purchase_limit(limit)?,
            None => before.purchase_limit,
        };

        let existing_groups = Self::load_active_groups(&mut tx, product_id).await?;
        let existing_normalized: Vec<NormalizedSpecGroup> = existing_groups
            .iter()
            .map(|(group, values)| NormalizedSpecGroup {
                name: group.name.clone(),
                values: values.iter().map(|value| value.value.clone()).collect(),
            })
            .collect();
        if let Some(normalized) = &normalized_specs {
            let changed = normalized != &existing_normalized;
            if changed && before.status == "on_sale" {
                return Err(AppError::conflict(
                    "SPEC_READONLY",
                    "上架后规格只读，下架后可编辑",
                ));
            }
            if changed {
                self.rebuild_specs(&mut tx, product_id, &before.status, operator_id, normalized)
                    .await?;
            }
        }

        let mut newly_initial = Vec::new();
        if let Some(skus) = &req.skus {
            newly_initial = self
                .apply_sku_inputs(&mut tx, &before, operator_id, skus)
                .await?;
        }
        Self::refresh_product_aggregates(&mut tx, product_id).await?;

        let sql = format!(
            "UPDATE product SET spu_code = $2, name = $3, category_id = $4, main_image_url = $5, \
             main_image_asset_id = $6, image_urls = $7, image_asset_ids = $8, detail_html = $9, \
             exclude_member_discount = $10, purchase_limit = $11, version = version + 1, \
             updated_at = now(), updated_by = $12 \
             WHERE id = $1 RETURNING {PRODUCT_COLUMNS}"
        );
        let updated = sqlx::query_as::<_, ProductRow>(&sql)
            .bind(product_id)
            .bind(&spu_code)
            .bind(&name)
            .bind(category_id)
            .bind(&main_image_url)
            .bind(main_image_asset_id)
            .bind(&image_urls_json)
            .bind(&image_asset_ids_json)
            .bind(&detail_html)
            .bind(exclude_member_discount)
            .bind(purchase_limit)
            .bind(operator_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(Self::db_error)?;

        let old_refs = image_refs(
            before.main_image_asset_id,
            &Self::parse_optional_i64_vec(&before.image_asset_ids),
        );
        let new_refs = image_refs(
            updated.main_image_asset_id,
            &Self::parse_optional_i64_vec(&updated.image_asset_ids),
        );
        let updated_no = updated
            .spu_code
            .clone()
            .or_else(|| Some(updated.name.clone()));
        self.sync_asset_references_on(
            &mut tx,
            "product",
            "spu",
            product_id,
            updated_no.clone(),
            &old_refs,
            &new_refs,
        )
        .await?;
        let initial_logs = match self
            .submit_initial_stock_on(&mut tx, product_id, &newly_initial)
            .await
        {
            Ok(logs) => logs,
            Err(err) => {
                let _ = tx.rollback().await;
                self.rollback_asset_references(
                    "product", "spu", product_id, updated_no, &old_refs, &new_refs,
                )
                .await;
                return Err(err);
            }
        };
        if let Err(err) = tx.commit().await.map_err(Self::db_error) {
            self.rollback_asset_references(
                "product", "spu", product_id, updated_no, &old_refs, &new_refs,
            )
            .await;
            return Err(err);
        }
        if let Some(service) = &self.realtime_inventory {
            for log in initial_logs {
                service.record_operation_log(log).await;
            }
        }

        self.record_operation_log(OperationLogEntry {
            operator_id,
            module: "product",
            action: "product.update".to_string(),
            target_type: "spu",
            target_id: product_id,
            target_no: updated
                .spu_code
                .clone()
                .or_else(|| Some(updated.name.clone())),
            before: Some(Self::product_log_value(&before)),
            after: Some(Self::product_log_value(&updated)),
        })
        .await;

        self.get_product_admin_detail(product_id).await
    }

    pub async fn publish_product(
        &self,
        operator_id: i64,
        product_id: i64,
    ) -> Result<ProductAdminDetail, AppError> {
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let before = Self::lock_product(&mut tx, product_id).await?;
        if before.status == "on_sale" {
            return Err(AppError::conflict("PRODUCT_ALREADY_ON_SALE", "商品已上架"));
        }
        let skus = Self::load_active_skus(&mut tx, product_id).await?;
        self.validate_publish(&mut tx, &before, &skus).await?;

        let sql = format!(
            "UPDATE product SET status = 'on_sale', published_at = now(), scheduled_action = NULL, \
             scheduled_at = NULL, schedule_failed_at = NULL, schedule_fail_reason = NULL, \
             version = version + 1, updated_at = now(), updated_by = $2 WHERE id = $1 \
             RETURNING {PRODUCT_COLUMNS}"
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
            action: "product.publish".to_string(),
            target_type: "spu",
            target_id: product_id,
            target_no: updated
                .spu_code
                .clone()
                .or_else(|| Some(updated.name.clone())),
            before: Some(Self::product_log_value(&before)),
            after: Some(Self::product_log_value(&updated)),
        })
        .await;
        self.get_product_admin_detail(product_id).await
    }

    pub async fn off_sale_product(
        &self,
        operator_id: i64,
        product_id: i64,
    ) -> Result<ProductAdminDetail, AppError> {
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let before = Self::lock_product(&mut tx, product_id).await?;
        if before.status != "on_sale" {
            return Err(AppError::conflict("PRODUCT_NOT_ON_SALE", "商品未上架"));
        }
        let sql = format!(
            "UPDATE product SET status = 'off_sale', off_shelf_at = now(), scheduled_action = NULL, \
             scheduled_at = NULL, version = version + 1, updated_at = now(), updated_by = $2 \
             WHERE id = $1 RETURNING {PRODUCT_COLUMNS}"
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
            action: "product.off_sale".to_string(),
            target_type: "spu",
            target_id: product_id,
            target_no: updated
                .spu_code
                .clone()
                .or_else(|| Some(updated.name.clone())),
            before: Some(Self::product_log_value(&before)),
            after: Some(Self::product_log_value(&updated)),
        })
        .await;
        self.get_product_admin_detail(product_id).await
    }

    pub async fn delete_product(&self, operator_id: i64, product_id: i64) -> Result<(), AppError> {
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let before = Self::lock_product(&mut tx, product_id).await?;
        if before.status == "on_sale" {
            return Err(AppError::conflict(
                "PRODUCT_ON_SALE",
                "上架中商品需先下架后删除",
            ));
        }
        let old_refs = image_refs(
            before.main_image_asset_id,
            &Self::parse_optional_i64_vec(&before.image_asset_ids),
        );
        self.sync_asset_references_on(
            &mut tx,
            "product",
            "spu",
            product_id,
            before
                .spu_code
                .clone()
                .or_else(|| Some(before.name.clone())),
            &old_refs,
            &[],
        )
        .await?;
        let update_result = sqlx::query(
            "UPDATE product SET deleted_at = now(), deleted_by = $2, scheduled_action = NULL, \
             scheduled_at = NULL, version = version + 1, updated_at = now(), updated_by = $2 \
             WHERE id = $1",
        )
        .bind(product_id)
        .bind(operator_id)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error);
        match update_result {
            Ok(_) => {
                if let Err(err) = tx.commit().await.map_err(Self::db_error) {
                    self.rollback_asset_references(
                        "product",
                        "spu",
                        product_id,
                        before
                            .spu_code
                            .clone()
                            .or_else(|| Some(before.name.clone())),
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
                    "product",
                    "spu",
                    product_id,
                    before
                        .spu_code
                        .clone()
                        .or_else(|| Some(before.name.clone())),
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
            action: "product.delete".to_string(),
            target_type: "spu",
            target_id: product_id,
            target_no: before
                .spu_code
                .clone()
                .or_else(|| Some(before.name.clone())),
            before: Some(Self::product_log_value(&before)),
            after: None,
        })
        .await;
        Ok(())
    }

    pub async fn get_purchase_limit(&self, product_id: i64) -> Result<PurchaseLimitView, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let row: Option<(i64, i32, DateTime<Utc>)> = sqlx::query_as(
            "SELECT id, purchase_limit, updated_at FROM product WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(product_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let Some((product_id, purchase_limit, updated_at)) = row else {
            return Err(AppError::not_found("PRODUCT_NOT_FOUND", "商品不存在"));
        };
        Ok(PurchaseLimitView {
            product_id,
            purchase_limit,
            updated_at,
        })
    }

    pub async fn update_purchase_limit(
        &self,
        operator_id: i64,
        product_id: i64,
        purchase_limit: i32,
    ) -> Result<PurchaseLimitView, AppError> {
        let purchase_limit = validate_purchase_limit(purchase_limit)?;
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let before = Self::lock_product(&mut tx, product_id).await?;
        let row: (i64, i32, DateTime<Utc>) = sqlx::query_as(
            "UPDATE product SET purchase_limit = $2, version = version + 1, \
             updated_at = now(), updated_by = $3 WHERE id = $1 \
             RETURNING id, purchase_limit, updated_at",
        )
        .bind(product_id)
        .bind(purchase_limit)
        .bind(operator_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        self.record_operation_log(OperationLogEntry {
            operator_id,
            module: "product",
            action: "product.update_purchase_limit".to_string(),
            target_type: "spu",
            target_id: product_id,
            target_no: before
                .spu_code
                .clone()
                .or_else(|| Some(before.name.clone())),
            before: Some(json!({ "purchase_limit": before.purchase_limit })),
            after: Some(json!({ "purchase_limit": purchase_limit })),
        })
        .await;
        Ok(PurchaseLimitView {
            product_id: row.0,
            purchase_limit: row.1,
            updated_at: row.2,
        })
    }

    pub async fn get_product_admin_detail(
        &self,
        product_id: i64,
    ) -> Result<ProductAdminDetail, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let product = Self::load_product(&mut conn, product_id).await?;
        let category_name = Self::load_category_name(&mut conn, product.category_id).await?;
        let groups = Self::load_active_groups(&mut conn, product_id).await?;
        let skus = Self::load_active_skus(&mut conn, product_id).await?;
        let relations = Self::load_sku_relations(&mut conn, product_id).await?;
        let sku_ids: Vec<i64> = skus.iter().map(|sku| sku.id).collect();
        let stock = self.fetch_stock_on(&mut conn, &sku_ids).await;
        let (stock_total, sold_out) = Self::sku_stock_summary(&sku_ids, &stock);
        let spec_groups = Self::build_spec_groups(&groups, &relations, &stock);
        let sku_dtos = Self::build_admin_sku_dtos(&skus, &relations, &stock);
        let spec_summary = spec_summary_from_texts(skus.iter().map(|sku| sku.spec_text.as_str()));
        let spu_code_readonly = product.status == "on_sale" || product.published_at.is_some();
        let specs_readonly = product.status == "on_sale";
        Ok(ProductAdminDetail {
            id: product.id,
            spu_code: product.spu_code,
            name: product.name,
            category_id: product.category_id,
            category_name,
            status: product.status,
            main_image_url: product.main_image_url,
            main_image_asset_id: product.main_image_asset_id,
            image_urls: Self::parse_string_vec(&product.image_urls),
            image_asset_ids: Self::parse_i64_vec(&product.image_asset_ids),
            detail_html: product.detail_html,
            exclude_member_discount: product.exclude_member_discount,
            purchase_limit: product.purchase_limit,
            price_min_cents: product.price_min_cents,
            price_max_cents: product.price_max_cents,
            price_display: Self::price_display(product.price_min_cents, product.price_max_cents),
            sku_count: product.sku_count,
            spec_summary,
            stock_total,
            inventory_connected: stock.connected,
            sold_out,
            scheduled_action: product.scheduled_action,
            scheduled_at: product.scheduled_at,
            schedule_failed: product.schedule_failed_at.is_some(),
            schedule_fail_reason: product.schedule_fail_reason,
            published_at: product.published_at,
            off_shelf_at: product.off_shelf_at,
            version: product.version,
            deleted_at: product.deleted_at,
            created_at: product.created_at,
            created_by: product.created_by,
            updated_at: product.updated_at,
            updated_by: product.updated_by,
            spu_code_readonly,
            specs_readonly,
            spec_groups,
            skus: sku_dtos,
        })
    }

    fn push_admin_filters(
        qb: &mut QueryBuilder<'_, Postgres>,
        query: &AdminProductQuery,
    ) -> Result<(), AppError> {
        qb.push(" WHERE ");
        if query.deleted.unwrap_or(false) {
            qb.push("p.deleted_at IS NOT NULL");
        } else {
            qb.push("p.deleted_at IS NULL");
        }
        if let Some(keyword) = query
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let pattern = format!("%{}%", Self::escape_like(keyword));
            qb.push(" AND (p.name ILIKE ")
                .push_bind(pattern.clone())
                .push(" ESCAPE '!' OR p.spu_code ILIKE ")
                .push_bind(pattern)
                .push(" ESCAPE '!')");
        }
        if let Some(name) = query
            .name
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let pattern = format!("%{}%", Self::escape_like(name));
            qb.push(" AND p.name ILIKE ")
                .push_bind(pattern)
                .push(" ESCAPE '!'");
        }
        if let Some(spu_code) = query
            .spu_code
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let pattern = format!("%{}%", Self::escape_like(spu_code));
            qb.push(" AND p.spu_code ILIKE ")
                .push_bind(pattern)
                .push(" ESCAPE '!'");
        }
        if let Some(category_id) = query.category_id {
            qb.push(" AND p.category_id = ").push_bind(category_id);
        }
        if let Some(parent_category_id) = query.parent_category_id {
            qb.push(" AND p.category_id IN (SELECT c.id FROM category c WHERE c.parent_id = ")
                .push_bind(parent_category_id)
                .push(" AND c.level = 2 AND c.deleted_at IS NULL)");
        }
        let only_sellable = match query.only_sellable.as_deref() {
            None | Some("false") => false,
            Some("true") => true,
            Some(_) => {
                return Err(AppError::validation(
                    "only_sellable",
                    "only_sellable 只能为 true 或 false",
                ));
            }
        };
        if let Some(status) = query
            .status
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            if !matches!(status, "draft" | "on_sale" | "off_sale") {
                return Err(AppError::validation(
                    "status",
                    "status 只能为 draft / on_sale / off_sale",
                ));
            }
            if only_sellable && status != "on_sale" {
                return Err(AppError::validation(
                    "status",
                    "only_sellable=true 时 status 只能为 on_sale 或省略",
                ));
            }
            qb.push(" AND p.status = ").push_bind(status.to_string());
        }
        if only_sellable {
            qb.push(
                " AND p.status = 'on_sale' AND p.deleted_at IS NULL \
                 AND EXISTS (SELECT 1 FROM sku s JOIN inventory_balance b ON b.sku_id = s.id \
                 WHERE s.product_id = p.id AND s.deleted_at IS NULL AND b.on_hand - b.locked > 0)",
            );
        }
        if let Some(updated_from) = query.updated_from {
            qb.push(" AND p.updated_at >= ").push_bind(updated_from);
        }
        if let Some(updated_to) = query.updated_to {
            qb.push(" AND p.updated_at <= ").push_bind(updated_to);
        }
        Ok(())
    }

    fn parse_admin_product_ids(raw: &str) -> Result<Vec<i64>, AppError> {
        let invalid = || AppError::validation("ids", "ids 需为逗号分隔的正整数，最多 50 个");
        let mut ids: Vec<i64> = Vec::new();
        for part in raw.split(',') {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            let id: i64 = trimmed.parse().map_err(|_| invalid())?;
            if id <= 0 {
                return Err(invalid());
            }
            if !ids.contains(&id) {
                ids.push(id);
                if ids.len() > 50 {
                    return Err(invalid());
                }
            }
        }
        Ok(ids)
    }

    async fn build_admin_list_items(
        &self,
        conn: &mut PgConnection,
        products: Vec<ProductRow>,
    ) -> Result<Vec<ProductAdminListItem>, AppError> {
        let product_ids: Vec<i64> = products.iter().map(|p| p.id).collect();
        let mut category_names: HashMap<i64, String> = HashMap::new();
        if !product_ids.is_empty() {
            let rows: Vec<(i64, String)> =
                sqlx::query_as("SELECT id, name FROM category WHERE id = ANY($1)")
                    .bind(&product_ids)
                    .fetch_all(&mut *conn)
                    .await
                    .map_err(Self::db_error)?;
            category_names = rows.into_iter().collect();
        }

        let mut skus_by_product: HashMap<i64, Vec<(i64, String)>> = HashMap::new();
        let mut all_sku_ids: Vec<i64> = Vec::new();
        if !product_ids.is_empty() {
            let rows: Vec<(i64, i64, String)> = sqlx::query_as(
                "SELECT id, product_id, spec_text FROM sku \
                 WHERE product_id = ANY($1) AND deleted_at IS NULL \
                 ORDER BY product_id, id ASC",
            )
            .bind(&product_ids)
            .fetch_all(&mut *conn)
            .await
            .map_err(Self::db_error)?;
            for (sku_id, product_id, spec_text) in rows {
                skus_by_product
                    .entry(product_id)
                    .or_default()
                    .push((sku_id, spec_text));
                all_sku_ids.push(sku_id);
            }
        }
        let stock = self.fetch_stock_on(conn, &all_sku_ids).await;

        Ok(products
            .into_iter()
            .map(|product| {
                let sku_rows = skus_by_product
                    .get(&product.id)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let sku_ids: Vec<i64> = sku_rows.iter().map(|(id, _)| *id).collect();
                let (stock_total, sold_out) = Self::sku_stock_summary(&sku_ids, &stock);
                let spec_summary =
                    spec_summary_from_texts(sku_rows.iter().map(|(_, text)| text.as_str()));
                let category_id = product.category_id;
                ProductAdminListItem {
                    id: product.id,
                    spu_code: product.spu_code,
                    name: product.name,
                    category_id,
                    category_name: category_id.and_then(|id| category_names.get(&id).cloned()),
                    status: product.status,
                    main_image_url: product.main_image_url,
                    main_image_asset_id: product.main_image_asset_id,
                    exclude_member_discount: product.exclude_member_discount,
                    purchase_limit: product.purchase_limit,
                    price_min_cents: product.price_min_cents,
                    price_max_cents: product.price_max_cents,
                    price_display: Self::price_display(
                        product.price_min_cents,
                        product.price_max_cents,
                    ),
                    sku_count: product.sku_count,
                    spec_summary,
                    stock_total,
                    inventory_connected: stock.connected,
                    sold_out,
                    scheduled_action: product.scheduled_action,
                    scheduled_at: product.scheduled_at,
                    schedule_failed: product.schedule_failed_at.is_some(),
                    schedule_fail_reason: product.schedule_fail_reason,
                    published_at: product.published_at,
                    off_shelf_at: product.off_shelf_at,
                    version: product.version,
                    deleted_at: product.deleted_at,
                    created_at: product.created_at,
                    created_by: product.created_by,
                    updated_at: product.updated_at,
                    updated_by: product.updated_by,
                }
            })
            .collect())
    }

    pub async fn list_products_admin(
        &self,
        query: AdminProductQuery,
    ) -> Result<ProductAdminListResponse, AppError> {
        if let Some(raw_ids) = query.ids.as_deref() {
            let ids = Self::parse_admin_product_ids(raw_ids)?;
            let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
            let products = if ids.is_empty() {
                Vec::new()
            } else {
                sqlx::query_as::<_, ProductRow>(&format!(
                    "SELECT {PRODUCT_COLUMNS} FROM product p \
                     WHERE p.deleted_at IS NULL AND p.id = ANY($1)"
                ))
                .bind(&ids)
                .fetch_all(&mut *conn)
                .await
                .map_err(Self::db_error)?
            };
            let mut by_id: HashMap<i64, ProductRow> =
                products.into_iter().map(|p| (p.id, p)).collect();
            let ordered: Vec<ProductRow> = ids.iter().filter_map(|id| by_id.remove(id)).collect();
            let items = self.build_admin_list_items(&mut conn, ordered).await?;
            let len = items.len();
            return Ok(ProductAdminListResponse {
                items,
                page: 1,
                page_size: len as u32,
                total: len as i64,
                has_more: false,
            });
        }

        if let Some(parent_id) = query.parent_category_id {
            if parent_id <= 0 {
                return Err(AppError::validation(
                    "parent_category_id",
                    "parent_category_id 需为一级分类",
                ));
            }
        }
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        if let Some(parent_id) = query.parent_category_id {
            let category: Option<(i16, Option<DateTime<Utc>>)> =
                sqlx::query_as("SELECT level, deleted_at FROM category WHERE id = $1")
                    .bind(parent_id)
                    .fetch_optional(&mut *conn)
                    .await
                    .map_err(Self::db_error)?;
            match category {
                Some((level, None)) => {
                    if level != 1 {
                        return Err(AppError::validation(
                            "parent_category_id",
                            "parent_category_id 需为一级分类",
                        ));
                    }
                }
                _ => {
                    return Err(AppError::validation(
                        "parent_category_id",
                        "一级分类不存在或已删除",
                    ));
                }
            }
        }
        let (page, page_size) = Self::normalize_pagination(query.page, query.page_size, 20)?;

        let mut count_qb = QueryBuilder::<Postgres>::new("SELECT COUNT(*) FROM product p");
        Self::push_admin_filters(&mut count_qb, &query)?;
        let total: i64 = count_qb
            .build_query_scalar()
            .fetch_one(&mut *conn)
            .await
            .map_err(Self::db_error)?;

        let offset = ((page - 1) as i64) * (page_size as i64);
        let mut select_qb =
            QueryBuilder::<Postgres>::new(format!("SELECT {PRODUCT_COLUMNS} FROM product p"));
        Self::push_admin_filters(&mut select_qb, &query)?;
        select_qb
            .push(" ORDER BY p.updated_at DESC, p.id DESC LIMIT ")
            .push_bind(page_size as i64)
            .push(" OFFSET ")
            .push_bind(offset);
        let products = select_qb
            .build_query_as::<ProductRow>()
            .fetch_all(&mut *conn)
            .await
            .map_err(Self::db_error)?;

        let items = self.build_admin_list_items(&mut conn, products).await?;
        let has_more = offset + (items.len() as i64) < total;
        Ok(ProductAdminListResponse {
            items,
            page,
            page_size,
            total,
            has_more,
        })
    }

    async fn next_spu_code(
        conn: &mut PgConnection,
        now: DateTime<Utc>,
    ) -> Result<String, AppError> {
        let date = shanghai_date(now);
        let prefix = format!("SPU-{}-", date.format("%Y%m%d"));
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1)::bigint)")
            .bind(&prefix)
            .execute(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        let codes: Vec<String> =
            sqlx::query_scalar("SELECT spu_code FROM product WHERE spu_code LIKE $1")
                .bind(format!("{prefix}%"))
                .fetch_all(&mut *conn)
                .await
                .map_err(Self::db_error)?;
        let max_seq = codes
            .iter()
            .filter_map(|code| parse_code_sequence(code, &prefix))
            .max()
            .unwrap_or(0);
        Ok(format_generated_code("SPU", date, max_seq + 1))
    }

    pub async fn generate_spu_code(&self) -> Result<GenerateSpuCodeResponse, AppError> {
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let spu_code = Self::next_spu_code(&mut tx, now).await?;
        tx.commit().await.map_err(Self::db_error)?;
        Ok(GenerateSpuCodeResponse { spu_code })
    }

    pub async fn generate_sku_codes(
        &self,
        operator_id: i64,
        product_id: i64,
    ) -> Result<GenerateSkuCodesResponse, AppError> {
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let product = Self::lock_product(&mut tx, product_id).await?;
        if product.status == "on_sale" {
            return Err(AppError::conflict(
                "SKU_CODE_READONLY",
                "上架后 SKU 编码不可修改",
            ));
        }
        let active_skus = Self::load_active_skus(&mut tx, product_id).await?;
        let now = self.now();
        let date = shanghai_date(now);
        let prefix = format!("SKU-{}-", date.format("%Y%m%d"));
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1)::bigint)")
            .bind(&prefix)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        let existing_codes: Vec<String> =
            sqlx::query_scalar("SELECT code FROM sku WHERE code IS NOT NULL AND code LIKE $1")
                .bind(format!("{prefix}%"))
                .fetch_all(&mut *tx)
                .await
                .map_err(Self::db_error)?;
        let mut used: HashSet<String> = existing_codes.iter().cloned().collect();
        let mut next_seq = existing_codes
            .iter()
            .filter_map(|code| parse_code_sequence(code, &prefix))
            .max()
            .unwrap_or(0)
            + 1;
        for sku in &active_skus {
            let missing = sku
                .code
                .as_deref()
                .map(|code| code.trim().is_empty())
                .unwrap_or(true);
            if !missing {
                continue;
            }
            let code = loop {
                let candidate = format_generated_code("SKU", date, next_seq);
                next_seq += 1;
                if used.insert(candidate.clone()) {
                    break candidate;
                }
            };
            sqlx::query(
                "UPDATE sku SET code = $2, updated_at = now(), updated_by = $3 WHERE id = $1",
            )
            .bind(sku.id)
            .bind(&code)
            .bind(operator_id)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        }
        let active_skus = Self::load_active_skus(&mut tx, product_id).await?;
        let relations = Self::load_sku_relations(&mut tx, product_id).await?;
        let sku_ids: Vec<i64> = active_skus.iter().map(|sku| sku.id).collect();
        let stock: StockSnapshot = self.fetch_stock_on(&mut tx, &sku_ids).await;
        let items = Self::build_admin_sku_dtos(&active_skus, &relations, &stock);
        tx.commit().await.map_err(Self::db_error)?;

        self.record_operation_log(OperationLogEntry {
            operator_id,
            module: "product",
            action: "product.generate_sku_codes".to_string(),
            target_type: "spu",
            target_id: product_id,
            target_no: product
                .spu_code
                .clone()
                .or_else(|| Some(product.name.clone())),
            before: None,
            after: Some(json!({ "sku_count": items.len() })),
        })
        .await;
        Ok(GenerateSkuCodesResponse { items })
    }
}
