use std::collections::HashMap;
use std::sync::Arc;

use shop_domain::product::*;
use sqlx::{PgConnection, PgPool};

use super::model::*;
use crate::asset::AssetService;
use crate::inventory::InventoryService;

#[derive(Debug, Clone)]
pub(crate) struct ResolvedImage {
    pub asset_id: Option<i64>,
    pub url: String,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct StockSnapshot {
    pub connected: bool,
    pub map: HashMap<i64, i64>,
}

impl StockSnapshot {
    pub(crate) fn available(&self, sku_id: i64) -> Option<i64> {
        self.connected
            .then(|| self.map.get(&sku_id).copied().unwrap_or(0))
    }
}

pub struct ProductService {
    pub(crate) pool: PgPool,
    pub(crate) inventory: Arc<dyn InventoryGateway>,
    pub(crate) assets: Arc<dyn AssetGateway>,
    pub(crate) realtime_inventory: Option<Arc<InventoryService>>,
    pub(crate) realtime_assets: Option<Arc<AssetService>>,
    pub(crate) notifications: Arc<dyn NotificationGateway>,
    pub(crate) operation_log: Arc<dyn OperationLogGateway>,
    pub(crate) clock: Arc<dyn Clock>,
}

impl ProductService {
    pub fn new(
        pool: PgPool,
        inventory: Arc<dyn InventoryGateway>,
        assets: Arc<dyn AssetGateway>,
        notifications: Arc<dyn NotificationGateway>,
        operation_log: Arc<dyn OperationLogGateway>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            pool,
            inventory,
            assets,
            realtime_inventory: None,
            realtime_assets: None,
            notifications,
            operation_log,
            clock,
        }
    }

    /// 注入同库 08 库存服务：读取/初始入库复用调用方连接/事务，避免持连接再取连接。
    pub fn with_realtime_inventory(mut self, service: Arc<InventoryService>) -> Self {
        self.realtime_inventory = Some(service);
        self
    }

    /// 注入同库 05 素材服务：解析/引用同步复用调用方连接/事务，避免持连接再取连接。
    pub fn with_realtime_assets(mut self, service: Arc<AssetService>) -> Self {
        self.realtime_assets = Some(service);
        self
    }

    pub(crate) fn now(&self) -> chrono::DateTime<chrono::Utc> {
        self.clock.now()
    }

    /// 暴露同一连接池供 09 设置模块构造会话/权限/操作日志服务。
    pub fn pool(&self) -> PgPool {
        self.pool.clone()
    }

    /// 以相同连接池、时钟与操作日志构造 08 库存服务，供 API 状态与真实网关使用。
    pub fn inventory_service(&self) -> crate::inventory::InventoryService {
        crate::inventory::InventoryService::new(
            self.pool.clone(),
            self.operation_log.clone(),
            self.clock.clone(),
        )
    }

    /// 以相同连接池、时钟与操作日志构造 05 素材服务。
    pub fn asset_service(
        &self,
        oss: Arc<dyn shop_domain::asset::OssGateway>,
    ) -> crate::asset::AssetService {
        crate::asset::AssetService::new(
            self.pool.clone(),
            oss,
            self.operation_log.clone(),
            self.clock.clone(),
        )
    }

    pub(crate) fn db_error(err: sqlx::Error) -> AppError {
        let text = err.to_string();
        if text.contains("uk_product_spu_code") {
            return AppError::conflict("SPU_CODE_TAKEN", "SPU 编码已被占用（含已删除商品）")
                .with_field("spu_code");
        }
        if text.contains("uk_sku_code") {
            return AppError::conflict("SKU_CODE_TAKEN", "编码已被占用（含已删除 SKU）")
                .with_field("code");
        }
        if text.contains("uk_category_name") {
            return AppError::conflict("CATEGORY_NAME_TAKEN", "同级分类名称已存在")
                .with_field("name");
        }
        tracing::error!(error = %err, "database error");
        AppError::internal("数据库操作失败")
    }

    pub(crate) fn gateway_error(
        err: GatewayError,
        code: &'static str,
        service: &'static str,
    ) -> AppError {
        match err {
            GatewayError::NotConnected { .. } => {
                AppError::service_unavailable(code, format!("{service}未联通，无法完成操作"))
            }
            GatewayError::Remote {
                code: remote_code,
                message,
            } => {
                tracing::warn!(service, remote_code, message, "external service error");
                AppError::service_unavailable(code, format!("{service}调用失败"))
            }
        }
    }

    pub(crate) fn asset_gateway_error(err: GatewayError) -> AppError {
        match err {
            GatewayError::NotConnected { .. } => AppError::service_unavailable(
                "ASSET_SERVICE_NOT_CONNECTED",
                "05 素材服务未联通，无法完成操作",
            ),
            GatewayError::Remote { code, message } => match code.as_str() {
                "ASSET_DELETED" => AppError::conflict("ASSET_DELETED", "素材已删除"),
                "ASSET_NOT_FOUND" => AppError::not_found("ASSET_NOT_FOUND", "素材不存在"),
                _ => {
                    tracing::warn!(code, message, "asset gateway error");
                    AppError::service_unavailable("ASSET_SERVICE_ERROR", "05 素材服务调用失败")
                }
            },
        }
    }

    async fn resolve_assets_map(
        &self,
        conn: Option<&mut PgConnection>,
        asset_ids: &[i64],
    ) -> Result<HashMap<i64, AssetInfo>, AppError> {
        if let Some(service) = &self.realtime_assets {
            if let Some(conn) = conn {
                return service.resolve_assets_on(conn, asset_ids).await;
            }
            let mut owned = self.pool.acquire().await.map_err(Self::db_error)?;
            return service.resolve_assets_on(&mut owned, asset_ids).await;
        }
        self.assets
            .resolve(asset_ids)
            .await
            .map_err(Self::asset_gateway_error)
    }

    pub(crate) async fn resolve_images(
        &self,
        inputs: &[ImageInput],
        category: bool,
    ) -> Result<Vec<ResolvedImage>, AppError> {
        self.resolve_images_with(None, inputs, category).await
    }

    pub(crate) async fn resolve_images_on(
        &self,
        conn: &mut PgConnection,
        inputs: &[ImageInput],
        category: bool,
    ) -> Result<Vec<ResolvedImage>, AppError> {
        self.resolve_images_with(Some(conn), inputs, category).await
    }

    async fn resolve_images_with(
        &self,
        conn: Option<&mut PgConnection>,
        inputs: &[ImageInput],
        category: bool,
    ) -> Result<Vec<ResolvedImage>, AppError> {
        if inputs.is_empty() {
            return Ok(Vec::new());
        }
        let asset_ids: Vec<i64> = inputs.iter().filter_map(|i| i.asset_id).collect();
        let mut resolved_assets = HashMap::new();
        if !asset_ids.is_empty() {
            resolved_assets = self.resolve_assets_map(conn, &asset_ids).await?;
        }
        let mut out = Vec::with_capacity(inputs.len());
        for input in inputs {
            if let Some(asset_id) = input.asset_id {
                let info = resolved_assets.get(&asset_id).cloned().ok_or_else(|| {
                    AppError::not_found("ASSET_NOT_FOUND", format!("素材 {asset_id} 不存在"))
                })?;
                if info.deleted {
                    return Err(AppError::conflict(
                        "ASSET_DELETED",
                        format!("素材 {asset_id} 已删除"),
                    ));
                }
                if let (Some(width), Some(height), Some(size_bytes), Some(mime)) =
                    (info.width, info.height, info.size_bytes, info.mime.as_ref())
                {
                    validate_image_meta(
                        &ImageMeta {
                            width,
                            height,
                            size_bytes,
                            mime: mime.clone(),
                        },
                        category,
                    )?;
                } else if let Some(meta) = image_meta_from_input(input) {
                    validate_image_meta(&meta, category)?;
                }
                out.push(ResolvedImage {
                    asset_id: Some(asset_id),
                    url: info.url,
                });
            } else if let Some(url) = input
                .url
                .as_ref()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
            {
                if let Some(meta) = image_meta_from_input(input) {
                    validate_image_meta(&meta, category)?;
                }
                out.push(ResolvedImage {
                    asset_id: None,
                    url,
                });
            } else {
                return Err(AppError::validation(
                    "image",
                    "请提供素材 asset_id 或图片 URL",
                ));
            }
        }
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn sync_asset_references_on(
        &self,
        conn: &mut PgConnection,
        module: &'static str,
        target_type: &'static str,
        target_id: i64,
        target_no: Option<String>,
        old_refs: &[(i64, String)],
        new_refs: &[(i64, String)],
    ) -> Result<(), AppError> {
        if let Some(service) = &self.realtime_assets {
            return service
                .sync_references_on(
                    conn,
                    module,
                    target_type,
                    target_id,
                    target_no,
                    old_refs,
                    new_refs,
                )
                .await;
        }
        self.assets
            .sync_references(
                module,
                target_type,
                target_id,
                target_no,
                old_refs,
                new_refs,
            )
            .await
            .map_err(Self::asset_gateway_error)
    }

    /// 01 主事务失败时对已提交的外部引用做补偿回滚，避免留下悬空引用。
    pub(crate) async fn rollback_asset_references(
        &self,
        module: &'static str,
        target_type: &'static str,
        target_id: i64,
        target_no: Option<String>,
        applied_old: &[(i64, String)],
        applied_new: &[(i64, String)],
    ) {
        if let Err(err) = self
            .assets
            .sync_references(
                module,
                target_type,
                target_id,
                target_no,
                applied_new,
                applied_old,
            )
            .await
        {
            tracing::error!(error = %err, "asset reference rollback failed");
        }
    }

    pub(crate) async fn fetch_stock(&self, sku_ids: &[i64]) -> StockSnapshot {
        if sku_ids.is_empty() {
            return StockSnapshot {
                connected: self.inventory.is_connected(),
                map: HashMap::new(),
            };
        }
        match self.inventory.available_stock(sku_ids).await {
            Ok(map) => StockSnapshot {
                connected: true,
                map,
            },
            Err(GatewayError::NotConnected { service }) => {
                tracing::warn!(service, "inventory gateway not connected");
                StockSnapshot {
                    connected: false,
                    map: HashMap::new(),
                }
            }
            Err(err) => {
                tracing::warn!(error = %err, "inventory available_stock failed");
                StockSnapshot {
                    connected: false,
                    map: HashMap::new(),
                }
            }
        }
    }

    pub(crate) async fn fetch_stock_on(
        &self,
        conn: &mut PgConnection,
        sku_ids: &[i64],
    ) -> StockSnapshot {
        if let Some(service) = &self.realtime_inventory {
            if sku_ids.is_empty() {
                return StockSnapshot {
                    connected: true,
                    map: HashMap::new(),
                };
            }
            return match service.available_stock_on(conn, sku_ids).await {
                Ok(map) => StockSnapshot {
                    connected: true,
                    map,
                },
                Err(err) => {
                    tracing::warn!(error = %err, "inventory available_stock_on failed");
                    StockSnapshot {
                        connected: false,
                        map: HashMap::new(),
                    }
                }
            };
        }
        self.fetch_stock(sku_ids).await
    }

    pub(crate) async fn submit_initial_stock_on(
        &self,
        conn: &mut PgConnection,
        product_id: i64,
        newly_initial: &[(i64, i32)],
    ) -> Result<Vec<OperationLogEntry>, AppError> {
        let mut logs = Vec::new();
        for (sku_id, qty) in newly_initial {
            if *qty <= 0 {
                continue;
            }
            if let Some(service) = &self.realtime_inventory {
                let (_response, log) = service
                    .initial_stock_trusted_on(conn, product_id, *sku_id, *qty)
                    .await?;
                if let Some(log) = log {
                    logs.push(log);
                }
                continue;
            }
            let item = InitialStockItem {
                product_id,
                sku_id: *sku_id,
                qty: *qty,
                idempotency_key: format!("initial:{product_id}"),
            };
            self.inventory.initial_stock(item).await.map_err(|err| {
                Self::gateway_error(err, "INVENTORY_NOT_CONNECTED", "08 库存服务")
            })?;
        }
        Ok(logs)
    }

    pub(crate) async fn record_operation_log(&self, entry: OperationLogEntry) {
        if let Err(err) = self.operation_log.record(entry).await {
            tracing::warn!(error = %err, "operation log gateway failed");
        }
    }

    pub(crate) fn parse_string_vec(value: &serde_json::Value) -> Vec<String> {
        serde_json::from_value::<Vec<String>>(value.clone()).unwrap_or_default()
    }

    pub(crate) fn parse_optional_i64_vec(value: &serde_json::Value) -> Vec<Option<i64>> {
        serde_json::from_value::<Vec<Option<i64>>>(value.clone()).unwrap_or_default()
    }

    pub(crate) fn parse_i64_vec(value: &serde_json::Value) -> Vec<i64> {
        Self::parse_optional_i64_vec(value)
            .into_iter()
            .flatten()
            .collect()
    }

    pub(crate) fn escape_like(keyword: &str) -> String {
        keyword
            .replace('!', "!!")
            .replace('%', "!%")
            .replace('_', "!_")
    }

    pub(crate) fn normalize_pagination(
        page: Option<u32>,
        page_size: Option<u32>,
        default_size: u32,
    ) -> Result<(u32, u32), AppError> {
        let page = page.unwrap_or(1);
        let page_size = page_size.unwrap_or(default_size);
        if page == 0 {
            return Err(AppError::validation("page", "页码需从 1 开始"));
        }
        if !(1..=100).contains(&page_size) {
            return Err(AppError::validation("page_size", "每页条数需为 1–100"));
        }
        Ok((page, page_size))
    }

    pub(crate) fn price_display(min: Option<i32>, max: Option<i32>) -> Option<String> {
        match (min, max) {
            (Some(min), Some(max)) => Some(format_price_range(min, max)),
            (Some(min), None) => Some(format_cents(min)),
            _ => None,
        }
    }

    pub(crate) fn price_range_from_skus(skus: &[SkuRow]) -> (Option<i32>, Option<i32>) {
        let prices: Vec<i32> = skus.iter().filter_map(|sku| sku.price_cents).collect();
        match (prices.iter().min(), prices.iter().max()) {
            (Some(min), Some(max)) => (Some(*min), Some(*max)),
            _ => (None, None),
        }
    }

    pub(crate) async fn lock_product(
        conn: &mut PgConnection,
        product_id: i64,
    ) -> Result<ProductRow, AppError> {
        let sql = format!("SELECT {PRODUCT_COLUMNS} FROM product WHERE id = $1 FOR UPDATE");
        let row = sqlx::query_as::<_, ProductRow>(&sql)
            .bind(product_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        match row {
            Some(product) if product.deleted_at.is_none() => Ok(product),
            _ => Err(AppError::not_found("PRODUCT_NOT_FOUND", "商品不存在")),
        }
    }

    pub(crate) async fn load_product(
        conn: &mut PgConnection,
        product_id: i64,
    ) -> Result<ProductRow, AppError> {
        let sql = format!("SELECT {PRODUCT_COLUMNS} FROM product WHERE id = $1");
        let row = sqlx::query_as::<_, ProductRow>(&sql)
            .bind(product_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        row.ok_or_else(|| AppError::not_found("PRODUCT_NOT_FOUND", "商品不存在"))
    }

    pub(crate) async fn load_category_name(
        conn: &mut PgConnection,
        category_id: Option<i64>,
    ) -> Result<Option<String>, AppError> {
        let Some(category_id) = category_id else {
            return Ok(None);
        };
        let name = sqlx::query_scalar::<_, String>("SELECT name FROM category WHERE id = $1")
            .bind(category_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        Ok(name)
    }

    pub(crate) async fn validate_category_for_product(
        conn: &mut PgConnection,
        category_id: i64,
    ) -> Result<(), AppError> {
        let row = sqlx::query_as::<_, CategoryRow>(&format!(
            "SELECT {CATEGORY_COLUMNS} FROM category WHERE id = $1"
        ))
        .bind(category_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let Some(category) = row else {
            return Err(AppError::not_found("CATEGORY_NOT_FOUND", "分类不存在"));
        };
        if category.deleted_at.is_some() {
            return Err(AppError::validation("category_id", "分类不存在或已删除"));
        }
        if category.level != 2 {
            return Err(AppError::validation("category_id", "商品只能挂二级分类"));
        }
        if category.status != 1 {
            return Err(AppError::validation(
                "category_id",
                "分类已停用，不能挂商品",
            ));
        }
        Ok(())
    }

    pub(crate) async fn load_active_groups(
        conn: &mut PgConnection,
        product_id: i64,
    ) -> Result<Vec<(SpecGroupRow, Vec<SpecValueRow>)>, AppError> {
        let groups = sqlx::query_as::<_, SpecGroupRow>(
            "SELECT id, product_id, name, sort_no, deleted_at FROM spec_group \
             WHERE product_id = $1 AND deleted_at IS NULL ORDER BY sort_no, id",
        )
        .bind(product_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let mut out = Vec::with_capacity(groups.len());
        for group in groups {
            let values = sqlx::query_as::<_, SpecValueRow>(
                "SELECT id, group_id, value, sort_no, deleted_at FROM spec_value \
                 WHERE group_id = $1 AND deleted_at IS NULL ORDER BY sort_no, id",
            )
            .bind(group.id)
            .fetch_all(&mut *conn)
            .await
            .map_err(Self::db_error)?;
            out.push((group, values));
        }
        Ok(out)
    }

    pub(crate) async fn load_active_skus(
        conn: &mut PgConnection,
        product_id: i64,
    ) -> Result<Vec<SkuRow>, AppError> {
        let sql = format!(
            "SELECT {SKU_COLUMNS} FROM sku WHERE product_id = $1 AND deleted_at IS NULL ORDER BY id"
        );
        sqlx::query_as::<_, SkuRow>(&sql)
            .bind(product_id)
            .fetch_all(&mut *conn)
            .await
            .map_err(Self::db_error)
    }

    pub(crate) async fn load_sku_relations(
        conn: &mut PgConnection,
        product_id: i64,
    ) -> Result<Vec<SkuRelationRow>, AppError> {
        sqlx::query_as::<_, SkuRelationRow>(
            "SELECT ssv.sku_id, sv.id AS spec_value_id, sv.value, sg.name AS group_name, \
                    sg.sort_no AS group_sort_no, sv.sort_no AS value_sort_no \
             FROM sku_spec_value ssv \
             JOIN sku s ON s.id = ssv.sku_id \
             JOIN spec_value sv ON sv.id = ssv.spec_value_id \
             JOIN spec_group sg ON sg.id = sv.group_id \
             WHERE s.product_id = $1 AND s.deleted_at IS NULL \
               AND sv.deleted_at IS NULL AND sg.deleted_at IS NULL \
             ORDER BY ssv.sku_id, sg.sort_no, sv.sort_no, sv.id",
        )
        .bind(product_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)
    }

    pub(crate) fn build_spec_groups(
        groups: &[(SpecGroupRow, Vec<SpecValueRow>)],
        relations: &[SkuRelationRow],
        stock: &StockSnapshot,
    ) -> Vec<SpecGroupDto> {
        let mut value_to_skus: HashMap<i64, Vec<i64>> = HashMap::new();
        for rel in relations {
            value_to_skus
                .entry(rel.spec_value_id)
                .or_default()
                .push(rel.sku_id);
        }
        groups
            .iter()
            .map(|(group, values)| SpecGroupDto {
                id: group.id,
                name: group.name.clone(),
                sort_no: group.sort_no,
                values: values
                    .iter()
                    .map(|value| {
                        let sold_out = if !stock.connected {
                            None
                        } else {
                            let sku_ids = value_to_skus.get(&value.id);
                            match sku_ids {
                                Some(ids) if !ids.is_empty() => Some(
                                    ids.iter().all(|id| stock.available(*id).unwrap_or(0) == 0),
                                ),
                                _ => Some(false),
                            }
                        };
                        SpecValueDto {
                            id: value.id,
                            value: value.value.clone(),
                            sort_no: value.sort_no,
                            sold_out,
                        }
                    })
                    .collect(),
            })
            .collect()
    }

    pub(crate) fn build_admin_sku_dtos(
        skus: &[SkuRow],
        relations: &[SkuRelationRow],
        stock: &StockSnapshot,
    ) -> Vec<SkuAdminDto> {
        let mut relation_map: HashMap<i64, Vec<&SkuRelationRow>> = HashMap::new();
        for rel in relations {
            relation_map.entry(rel.sku_id).or_default().push(rel);
        }
        skus.iter()
            .map(|sku| {
                let rels = relation_map
                    .get(&sku.id)
                    .map(|v| v.as_slice())
                    .unwrap_or(&[]);
                let spec_value_ids = rels.iter().map(|r| r.spec_value_id).collect::<Vec<_>>();
                let spec_values = rels.iter().map(|r| r.value.clone()).collect::<Vec<_>>();
                let mut validation_errors = Vec::new();
                match &sku.code {
                    None => validation_errors.push("编码未填写".to_string()),
                    Some(code) => {
                        if let Err(err) = validate_sku_code(code) {
                            validation_errors.push(err.message);
                        }
                    }
                }
                match sku.price_cents {
                    None => validation_errors.push("价格未填写".to_string()),
                    Some(price) => {
                        if let Err(err) = validate_price_cents(price) {
                            validation_errors.push(err.message);
                        }
                    }
                }
                let available_stock = stock.available(sku.id);
                SkuAdminDto {
                    id: sku.id,
                    code: sku.code.clone(),
                    price_cents: sku.price_cents,
                    price_display: sku.price_cents.map(format_cents),
                    initial_stock: sku.initial_stock,
                    spec_text: sku.spec_text.clone(),
                    spec_value_ids,
                    spec_values,
                    available_stock,
                    sold_out: available_stock.map(|value| value == 0),
                    validation_errors,
                }
            })
            .collect()
    }

    pub(crate) fn sku_stock_summary(
        sku_ids: &[i64],
        stock: &StockSnapshot,
    ) -> (Option<i64>, Option<bool>) {
        if !stock.connected {
            return (None, None);
        }
        let total: i64 = sku_ids
            .iter()
            .map(|id| stock.map.get(id).copied().unwrap_or(0))
            .sum();
        let sold_out = if sku_ids.is_empty() {
            Some(false)
        } else {
            Some(total == 0)
        };
        (Some(total), sold_out)
    }
}
