//! 03 订单模块核心服务：地址簿、下单（10 quote → 08 锁库 → 落单）、订单查询/取消/确认收货与公共辅助。

use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::{Connection, PgConnection, PgPool};

use shop_domain::cart::purchase_limit_exceeded;
use shop_domain::inventory::InternalStockRequest;
use shop_domain::order::*;
use shop_domain::product::{
    shanghai_date, AppError, Clock, OperationLogEntry, OperationLogGateway,
};
use shop_domain::settings::{sanitize_log_value, RequestMeta};

use crate::inventory::InventoryService;
use crate::marketing::MarketingService;

use super::model::*;

struct PreparedOrderLine {
    sku: SkuSnapshotRow,
    qty: i32,
    item_amount: i32,
}

pub struct OrderServiceDeps {
    pub pool: PgPool,
    pub operation_log: Arc<dyn OperationLogGateway>,
    pub clock: Arc<dyn Clock>,
    pub inventory_service: Arc<InventoryService>,
    pub marketing_internal: Option<Arc<MarketingService>>,
    pub payment: Arc<dyn PaymentGateway>,
    pub marketing: Arc<dyn MarketingGateway>,
    pub commission: Arc<dyn CommissionGateway>,
    pub distributor: Arc<dyn DistributorResolver>,
    pub alert: Arc<dyn OrderAlertGateway>,
}

pub struct OrderService {
    pub(crate) pool: PgPool,
    pub(crate) operation_log: Arc<dyn OperationLogGateway>,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) inventory_service: Arc<InventoryService>,
    pub(crate) marketing_internal: Option<Arc<MarketingService>>,
    pub(crate) payment: Arc<dyn PaymentGateway>,
    pub(crate) marketing: Arc<dyn MarketingGateway>,
    pub(crate) commission: Arc<dyn CommissionGateway>,
    pub(crate) distributor: Arc<dyn DistributorResolver>,
    pub(crate) alert: Arc<dyn OrderAlertGateway>,
    pub(crate) payment_query_timeout: std::time::Duration,
    pub(crate) payment_query_limiter: std::sync::Mutex<super::payment::PaymentQueryRateLimiter>,
}

impl OrderService {
    pub fn new(deps: OrderServiceDeps) -> Self {
        Self {
            pool: deps.pool,
            operation_log: deps.operation_log,
            clock: deps.clock,
            inventory_service: deps.inventory_service,
            marketing_internal: deps.marketing_internal,
            payment: deps.payment,
            marketing: deps.marketing,
            commission: deps.commission,
            distributor: deps.distributor,
            alert: deps.alert,
            payment_query_timeout: super::payment::default_payment_query_timeout(),
            payment_query_limiter: std::sync::Mutex::new(
                super::payment::PaymentQueryRateLimiter::from_env(),
            ),
        }
    }

    /// 覆盖主动查单整体超时（测试与特定部署调优用）。
    pub fn with_payment_query_timeout(mut self, timeout: std::time::Duration) -> Self {
        self.payment_query_timeout = timeout;
        self
    }

    /// 覆盖主动查单频率限制（每窗口每用户 / 每订单最大请求数与窗口长度）。
    pub fn with_payment_query_rate_limit(
        mut self,
        max_per_user: usize,
        max_per_order: usize,
        window: std::time::Duration,
    ) -> Self {
        self.payment_query_limiter = std::sync::Mutex::new(
            super::payment::PaymentQueryRateLimiter::new(max_per_user, max_per_order, window),
        );
        self
    }

    /// 注入进程内 10 营销服务：下单报价复用订单事务连接，禁止持事务再取连接。
    pub fn with_marketing_internal(mut self, service: Option<Arc<MarketingService>>) -> Self {
        self.marketing_internal = service;
        self
    }

    pub(crate) fn inventory_request(biz_no: &str, sku_id: i64, qty: i32) -> InternalStockRequest {
        InternalStockRequest {
            biz_no: biz_no.to_string(),
            sku_id,
            qty,
            idempotency_key: None,
        }
    }

    pub(crate) async fn record_inventory_logs(&self, logs: Vec<OperationLogEntry>) {
        for log in logs {
            self.inventory_service.record_operation_log(log).await;
        }
    }

    pub(crate) fn now(&self) -> DateTime<Utc> {
        self.clock.now()
    }

    pub(crate) fn db_error(err: sqlx::Error) -> AppError {
        tracing::error!(error = %err, "order database error");
        AppError::internal("数据库操作失败")
    }

    pub(crate) fn is_unique_violation(err: &sqlx::Error, constraint: &str) -> bool {
        let sqlx::Error::Database(db) = err else {
            return false;
        };
        db.code().as_deref() == Some("23505") && db.constraint() == Some(constraint)
    }

    /// 单据号发号：在业务事务连接上调用 PostgreSQL 序列 nextval。
    /// nextval 不属于事务状态，业务事务回滚不会回收序号；并发由序列原子递增保证不重号。
    /// 复用事务连接，不额外占用连接池。格式仍为前缀 + Asia/Shanghai 日期 + 定宽序号。
    pub(crate) async fn next_doc_no(
        conn: &mut PgConnection,
        prefix: &str,
        width: usize,
        now: DateTime<Utc>,
    ) -> Result<String, AppError> {
        let date = shanghai_date(now);
        let sql = match prefix {
            "HP" => "SELECT nextval('order_no_seq')",
            "AS" => "SELECT nextval('after_sale_no_seq')",
            "RF" => "SELECT nextval('refund_no_seq')",
            _ => return Err(AppError::internal("未知单据号前缀")),
        };
        let seq: i64 = sqlx::query_scalar(sql)
            .fetch_one(&mut *conn)
            .await
            .map_err(Self::db_error)?;
        let modulus = 10i64.pow(width as u32);
        let daily_seq = seq % modulus;
        Ok(format!(
            "{prefix}{}{daily_seq:0width$}",
            date.format("%Y%m%d"),
            width = width
        ))
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn insert_order_log(
        conn: &mut PgConnection,
        order_id: i64,
        action: &str,
        from_status: Option<&str>,
        to_status: Option<&str>,
        operator_type: &str,
        operator_id: Option<i64>,
        operator_name: &str,
        detail: Option<Value>,
        now: DateTime<Utc>,
    ) -> Result<(), AppError> {
        let detail_text = detail.map(|value| value.to_string());
        sqlx::query(
            "INSERT INTO order_log \
             (order_id, action, from_status, to_status, operator_type, operator_id, operator_name, detail, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(order_id)
        .bind(action)
        .bind(from_status)
        .bind(to_status)
        .bind(operator_type)
        .bind(operator_id)
        .bind(operator_name.chars().take(32).collect::<String>())
        .bind(detail_text)
        .bind(now)
        .execute(conn)
        .await
        .map_err(Self::db_error)?;
        Ok(())
    }

    pub(crate) async fn insert_anomaly(
        conn: &mut PgConnection,
        kind: &str,
        order_no: Option<&str>,
        transaction_id: Option<&str>,
        refund_no: Option<&str>,
        detail: Value,
        status: &str,
    ) -> Result<i64, AppError> {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO order_anomaly \
             (type, order_no, transaction_id, refund_no, detail, status, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, now()) RETURNING id",
        )
        .bind(kind)
        .bind(order_no)
        .bind(transaction_id)
        .bind(refund_no)
        .bind(sanitize_log_value(&detail))
        .bind(status)
        .fetch_one(conn)
        .await
        .map_err(Self::db_error)?;
        Ok(id)
    }

    pub(crate) async fn record_anomaly_on_pool(
        &self,
        kind: &str,
        order_no: Option<&str>,
        transaction_id: Option<&str>,
        refund_no: Option<&str>,
        detail: Value,
        status: &str,
    ) {
        if let Ok(mut conn) = self.pool.acquire().await {
            if let Err(err) = Self::insert_anomaly(
                &mut conn,
                kind,
                order_no,
                transaction_id,
                refund_no,
                detail.clone(),
                status,
            )
            .await
            {
                tracing::error!(error = %err, kind, "insert order anomaly failed");
            }
        }
        if let Err(err) = self.alert.operation_anomaly(kind, order_no, &detail).await {
            tracing::warn!(error = %err, kind, "order anomaly alert failed");
        }
    }

    pub(crate) async fn record_operation_log(&self, entry: OperationLogEntry) {
        if let Err(err) = self.operation_log.record(entry).await {
            tracing::warn!(error = %err, "order operation log gateway failed");
        }
    }

    pub(crate) async fn write_denied_log(
        &self,
        actor: &AdminOrderActor,
        action: &str,
        object_type: &str,
        object_id: Option<String>,
        object_label: Option<String>,
        meta: &RequestMeta,
    ) {
        let ip = meta
            .ip
            .clone()
            .filter(|value| value.parse::<std::net::IpAddr>().is_ok());
        let result = sqlx::query(
            "INSERT INTO operation_log \
             (actor_id, actor_name, actor_role, module, action, object_type, object_id, object_label, \
              before_json, after_json, result, error_code, request_id, ip, user_agent, created_at) \
             VALUES ($1, $2, $3, 'order', $4, $5, $6, $7, NULL, NULL, 0, 'FORBIDDEN', $8, $9::inet, $10, $11)",
        )
        .bind(actor.operator_id)
        .bind(actor.operator_name.chars().take(32).collect::<String>())
        .bind(actor.role_name.chars().take(20).collect::<String>())
        .bind(action.chars().take(40).collect::<String>())
        .bind(object_type)
        .bind(object_id.map(|value| value.chars().take(64).collect::<String>()))
        .bind(object_label.map(|value| value.chars().take(80).collect::<String>()))
        .bind(meta.request_id.chars().take(40).collect::<String>())
        .bind(ip)
        .bind(
            meta.user_agent
                .as_ref()
                .map(|value| value.chars().take(255).collect::<String>()),
        )
        .bind(self.now())
        .execute(&self.pool)
        .await;
        if let Err(err) = result {
            tracing::error!(error = %err, "write order denied operation log failed");
        }
    }

    // ---------------- 行读取 ----------------

    pub(crate) async fn fetch_order_by_id(
        conn: &mut PgConnection,
        id: i64,
    ) -> Result<Option<OrderRow>, AppError> {
        let sql = format!("SELECT {ORDER_COLUMNS} FROM orders WHERE id = $1");
        sqlx::query_as::<_, OrderRow>(&sql)
            .bind(id)
            .fetch_optional(conn)
            .await
            .map_err(Self::db_error)
    }

    pub(crate) async fn fetch_order_by_id_for_update(
        conn: &mut PgConnection,
        id: i64,
    ) -> Result<Option<OrderRow>, AppError> {
        let sql = format!("SELECT {ORDER_COLUMNS} FROM orders WHERE id = $1 FOR UPDATE");
        sqlx::query_as::<_, OrderRow>(&sql)
            .bind(id)
            .fetch_optional(conn)
            .await
            .map_err(Self::db_error)
    }

    pub(crate) async fn fetch_order_by_no(
        conn: &mut PgConnection,
        order_no: &str,
    ) -> Result<Option<OrderRow>, AppError> {
        let sql = format!("SELECT {ORDER_COLUMNS} FROM orders WHERE order_no = $1");
        sqlx::query_as::<_, OrderRow>(&sql)
            .bind(order_no)
            .fetch_optional(conn)
            .await
            .map_err(Self::db_error)
    }

    pub(crate) async fn fetch_order_by_no_for_update(
        conn: &mut PgConnection,
        order_no: &str,
    ) -> Result<Option<OrderRow>, AppError> {
        let sql = format!("SELECT {ORDER_COLUMNS} FROM orders WHERE order_no = $1 FOR UPDATE");
        sqlx::query_as::<_, OrderRow>(&sql)
            .bind(order_no)
            .fetch_optional(conn)
            .await
            .map_err(Self::db_error)
    }

    pub(crate) async fn fetch_order_by_create_key(
        conn: &mut PgConnection,
        key: &str,
    ) -> Result<Option<OrderRow>, AppError> {
        let sql = format!("SELECT {ORDER_COLUMNS} FROM orders WHERE create_idempotency_key = $1");
        sqlx::query_as::<_, OrderRow>(&sql)
            .bind(key)
            .fetch_optional(conn)
            .await
            .map_err(Self::db_error)
    }

    pub(crate) async fn resolve_order_ref(&self, reference: &str) -> Result<OrderRow, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let found = if let Ok(id) = reference.parse::<i64>() {
            Self::fetch_order_by_id(&mut conn, id).await?
        } else {
            Self::fetch_order_by_no(&mut conn, reference).await?
        };
        found.ok_or_else(|| AppError::not_found("ORDER_NOT_FOUND", "订单不存在"))
    }

    pub(crate) async fn load_order_items(
        conn: &mut PgConnection,
        order_id: i64,
    ) -> Result<Vec<OrderItemRow>, AppError> {
        sqlx::query_as::<_, OrderItemRow>(
            "SELECT id, order_id, spu_id, sku_id, product_name, sku_code, sku_spec, image_url, \
                    unit_price, qty, item_amount, paid_amount, refunded_qty, refunded_amount, created_at \
             FROM order_item WHERE order_id = $1 ORDER BY id ASC",
        )
        .bind(order_id)
        .fetch_all(conn)
        .await
        .map_err(Self::db_error)
    }

    pub(crate) async fn load_user_brief(
        conn: &mut PgConnection,
        user_id: i64,
    ) -> Result<Option<UserBriefRow>, AppError> {
        sqlx::query_as::<_, UserBriefRow>(
            "SELECT id, user_no, nickname, phone_masked FROM \"user\" WHERE id = $1",
        )
        .bind(user_id)
        .fetch_optional(conn)
        .await
        .map_err(Self::db_error)
    }

    // ---------------- 地址簿 ----------------

    async fn lock_address_book(conn: &mut PgConnection, user_id: i64) -> Result<(), AppError> {
        let key = format!("order:address:{user_id}");
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1)::bigint)")
            .bind(key)
            .execute(conn)
            .await
            .map_err(Self::db_error)?;
        Ok(())
    }

    pub async fn mp_list_addresses(&self, user_id: i64) -> Result<AddressListResponse, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let rows = sqlx::query_as::<_, AddressRow>(
            "SELECT id, user_id, receiver, phone, province, city, district, detail, is_default, \
                    created_at, updated_at \
             FROM user_address WHERE user_id = $1 ORDER BY is_default DESC, id DESC",
        )
        .bind(user_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let total = rows.len() as i64;
        let items = rows.into_iter().map(AddressRow::into_view).collect();
        Ok(AddressListResponse {
            items,
            total,
            limit: MAX_ADDRESS_COUNT,
        })
    }

    pub async fn mp_create_address(
        &self,
        user_id: i64,
        req: AddressCreateRequest,
    ) -> Result<AddressView, AppError> {
        let receiver = validate_receiver(&req.receiver)?;
        let phone = normalize_phone_field(&req.phone, "phone")?;
        let province = validate_region_field(&req.province, "province")?;
        let city = validate_region_field(&req.city, "city")?;
        let district = validate_region_field(&req.district, "district")?;
        let detail = validate_address_detail(&req.detail)?;
        let is_default = req.is_default.unwrap_or(false);
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        Self::lock_address_book(&mut tx, user_id).await?;
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_address WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        if count >= MAX_ADDRESS_COUNT {
            return Err(AppError::bad_request(
                "ADDRESS_LIMIT",
                format!("地址簿最多保存 {MAX_ADDRESS_COUNT} 条，请删除后再新增"),
            ));
        }
        if is_default {
            sqlx::query("UPDATE user_address SET is_default = false, updated_at = $2 WHERE user_id = $1 AND is_default = true")
                .bind(user_id)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(Self::db_error)?;
        }
        let row = sqlx::query_as::<_, AddressRow>(
            "INSERT INTO user_address \
             (user_id, receiver, phone, province, city, district, detail, is_default, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9) \
             RETURNING id, user_id, receiver, phone, province, city, district, detail, is_default, created_at, updated_at",
        )
        .bind(user_id)
        .bind(&receiver)
        .bind(&phone)
        .bind(&province)
        .bind(&city)
        .bind(&district)
        .bind(&detail)
        .bind(is_default)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        Ok(row.into_view())
    }

    pub async fn mp_update_address(
        &self,
        user_id: i64,
        address_id: i64,
        req: AddressUpdateRequest,
    ) -> Result<AddressView, AppError> {
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        Self::lock_address_book(&mut tx, user_id).await?;
        let existing = sqlx::query_as::<_, AddressRow>(
            "SELECT id, user_id, receiver, phone, province, city, district, detail, is_default, \
                    created_at, updated_at \
             FROM user_address WHERE id = $1 AND user_id = $2 FOR UPDATE",
        )
        .bind(address_id)
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?
        .ok_or_else(|| AppError::not_found("ADDRESS_NOT_FOUND", "收货地址不存在"))?;
        let receiver = match req.receiver.as_deref() {
            Some(value) => validate_receiver(value)?,
            None => existing.receiver.clone(),
        };
        let phone = match req.phone.as_deref() {
            Some(value) => normalize_phone_field(value, "phone")?,
            None => existing.phone.clone(),
        };
        let province = match req.province.as_deref() {
            Some(value) => validate_region_field(value, "province")?,
            None => existing.province.clone(),
        };
        let city = match req.city.as_deref() {
            Some(value) => validate_region_field(value, "city")?,
            None => existing.city.clone(),
        };
        let district = match req.district.as_deref() {
            Some(value) => validate_region_field(value, "district")?,
            None => existing.district.clone(),
        };
        let detail = match req.detail.as_deref() {
            Some(value) => validate_address_detail(value)?,
            None => existing.detail.clone(),
        };
        let is_default = req.is_default.unwrap_or(existing.is_default);
        if is_default && !existing.is_default {
            sqlx::query("UPDATE user_address SET is_default = false, updated_at = $2 WHERE user_id = $1 AND is_default = true")
                .bind(user_id)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(Self::db_error)?;
        }
        let row = sqlx::query_as::<_, AddressRow>(
            "UPDATE user_address SET receiver = $3, phone = $4, province = $5, city = $6, \
                    district = $7, detail = $8, is_default = $9, updated_at = $10 \
             WHERE id = $1 AND user_id = $2 \
             RETURNING id, user_id, receiver, phone, province, city, district, detail, is_default, created_at, updated_at",
        )
        .bind(address_id)
        .bind(user_id)
        .bind(&receiver)
        .bind(&phone)
        .bind(&province)
        .bind(&city)
        .bind(&district)
        .bind(&detail)
        .bind(is_default)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        Ok(row.into_view())
    }

    pub async fn mp_delete_address(&self, user_id: i64, address_id: i64) -> Result<(), AppError> {
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        Self::lock_address_book(&mut tx, user_id).await?;
        let affected = sqlx::query("DELETE FROM user_address WHERE id = $1 AND user_id = $2")
            .bind(address_id)
            .bind(user_id)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?
            .rows_affected();
        if affected == 0 {
            return Err(AppError::not_found("ADDRESS_NOT_FOUND", "收货地址不存在"));
        }
        tx.commit().await.map_err(Self::db_error)?;
        Ok(())
    }

    pub async fn mp_set_default_address(
        &self,
        user_id: i64,
        address_id: i64,
    ) -> Result<AddressView, AppError> {
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        Self::lock_address_book(&mut tx, user_id).await?;
        let exists: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM user_address WHERE id = $1 AND user_id = $2 FOR UPDATE",
        )
        .bind(address_id)
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        if exists.is_none() {
            return Err(AppError::not_found("ADDRESS_NOT_FOUND", "收货地址不存在"));
        }
        sqlx::query(
            "UPDATE user_address SET is_default = false, updated_at = $2 \
             WHERE user_id = $1 AND is_default = true",
        )
        .bind(user_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        sqlx::query(
            "UPDATE user_address SET is_default = true, updated_at = $3 \
             WHERE id = $2 AND user_id = $1",
        )
        .bind(user_id)
        .bind(address_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let row = sqlx::query_as::<_, AddressRow>(
            "SELECT id, user_id, receiver, phone, province, city, district, detail, is_default, \
                    created_at, updated_at \
             FROM user_address WHERE id = $1 AND user_id = $2",
        )
        .bind(address_id)
        .bind(user_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        tx.commit().await.map_err(Self::db_error)?;
        Ok(row.into_view())
    }

    // ---------------- 下单 ----------------

    pub async fn mp_create_order(
        &self,
        user_id: i64,
        req: OrderCreateRequest,
    ) -> Result<OrderDetail, AppError> {
        let (items_input, multi) = normalize_order_items(req.sku_id, req.qty, &req.items)?;
        let nonce = validate_nonce(req.nonce.as_deref())?;
        let buyer_note = validate_buyer_note(req.buyer_note.as_deref())?;
        let create_key = if multi {
            create_idempotency_key_multi(user_id, &items_input, &nonce)
        } else {
            create_idempotency_key(user_id, items_input[0].sku_id, &nonce)
        };
        let now = self.now();
        // 分销员解析为外部/只读适配，先于主事务完成，避免持事务连接再取连接。
        let distributor_id = self.distributor.resolve_distributor(user_id).await?;

        // 单连接贯穿本请求：条款门禁 -> 发号/报价/锁库存/建单/明细/日志 -> 提交，全程不二次取连接。
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        // 06 条款同意门禁：存在当前条款版本且用户未同意时限制下单（浏览不受限）。
        crate::decoration::ensure_terms_accepted_on(&mut conn, user_id).await?;
        let mut tx = conn.begin().await.map_err(Self::db_error)?;
        let advisory_key = format!("order:create:{create_key}");
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1)::bigint)")
            .bind(&advisory_key)
            .execute(&mut *tx)
            .await
            .map_err(Self::db_error)?;
        if let Some(existing) = Self::fetch_order_by_create_key(&mut tx, &create_key).await? {
            tx.commit().await.map_err(Self::db_error)?;
            drop(conn);
            return self.build_order_detail(existing.id, false).await;
        }

        let sku_ids: Vec<i64> = items_input.iter().map(|item| item.sku_id).collect();
        let sku_rows = sqlx::query_as::<_, SkuSnapshotRow>(
            "SELECT s.id AS sku_id, p.id AS product_id, p.name AS product_name, s.code AS sku_code, \
                    s.spec_text AS sku_spec, COALESCE(p.main_image_url, '') AS image_url, \
                    COALESCE(s.price_cents, 0) AS unit_price, p.status AS product_status, \
                    p.deleted_at AS product_deleted_at, s.deleted_at AS sku_deleted_at, \
                    p.exclude_member_discount, p.purchase_limit \
             FROM sku s JOIN product p ON p.id = s.product_id WHERE s.id = ANY($1)",
        )
        .bind(&sku_ids)
        .fetch_all(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let mut sku_by_id: std::collections::HashMap<i64, SkuSnapshotRow> =
            sku_rows.into_iter().map(|row| (row.sku_id, row)).collect();
        let mut lines: Vec<PreparedOrderLine> = Vec::with_capacity(items_input.len());
        for input in &items_input {
            let Some(sku) = sku_by_id.remove(&input.sku_id) else {
                return Err(AppError::not_found(
                    "SKU_NOT_FOUND",
                    format!("SKU {} 不存在", input.sku_id),
                ));
            };
            if sku.sku_deleted_at.is_some() || sku.product_deleted_at.is_some() {
                return Err(AppError::not_found("SKU_NOT_FOUND", "商品或 SKU 已删除"));
            }
            if sku.product_status != "on_sale" {
                return Err(AppError::conflict("PRODUCT_OFF_SALE", "商品已下架"));
            }
            if sku.unit_price < 1 {
                return Err(AppError::conflict("PRODUCT_OFF_SALE", "商品价格未设置"));
            }
            let item_amount = sku
                .unit_price
                .checked_mul(input.qty)
                .ok_or_else(|| AppError::validation("qty", "商品金额超出范围"))?;
            lines.push(PreparedOrderLine {
                sku,
                qty: input.qty,
                item_amount,
            });
        }
        let total_item_amount: i64 = lines.iter().map(|line| i64::from(line.item_amount)).sum();
        if total_item_amount < 1 || total_item_amount > i64::from(i32::MAX) {
            return Err(AppError::validation("items", "商品金额超出范围"));
        }
        let item_amount = total_item_amount as i32;
        let total_qty: i32 = lines
            .iter()
            .map(|line| line.qty)
            .fold(0i32, |acc, qty| acc.saturating_add(qty));

        // 商品级限购强校验：按商品聚合本单请求件数，按商品 ID 升序加锁，防止并发超额。
        let mut product_requested: std::collections::BTreeMap<i64, (i64, i64)> =
            std::collections::BTreeMap::new();
        for line in &lines {
            let entry = product_requested
                .entry(line.sku.product_id)
                .or_insert((0, line.sku.sku_id));
            entry.0 += i64::from(line.qty);
        }
        let product_ids: Vec<i64> = product_requested.keys().copied().collect();
        crate::cart::limit::lock_purchase_limit_products(&mut tx, user_id, &product_ids).await?;
        for (product_id, (requested, first_sku_id)) in &product_requested {
            let limit = lines
                .iter()
                .find(|line| line.sku.product_id == *product_id)
                .map(|line| line.sku.purchase_limit)
                .unwrap_or(0);
            if limit > 0 {
                let occupied =
                    crate::cart::limit::occupied_purchase_qty(&mut tx, user_id, *product_id)
                        .await?;
                if i64::from(occupied) + *requested > i64::from(limit) {
                    tx.rollback().await.ok();
                    return Err(purchase_limit_exceeded(
                        *product_id,
                        *first_sku_id,
                        limit,
                        occupied,
                        0,
                        *requested as i32,
                    ));
                }
            }
        }

        let address = sqlx::query_as::<_, AddressRow>(
            "SELECT id, user_id, receiver, phone, province, city, district, detail, is_default, \
                    created_at, updated_at \
             FROM user_address WHERE id = $1 AND user_id = $2",
        )
        .bind(req.address_id)
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?
        .ok_or_else(|| AppError::not_found("ADDRESS_NOT_FOUND", "收货地址不存在"))?;

        let nickname: String = sqlx::query_scalar("SELECT nickname FROM \"user\" WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(Self::db_error)?
            .unwrap_or_else(|| "用户".to_string());

        let order_no = Self::next_doc_no(&mut tx, "HP", 8, now).await?;

        let quote_request = MarketingQuoteRequest {
            idempotency_key: format!("quote:{order_no}"),
            order_no: order_no.clone(),
            user_id,
            items: lines
                .iter()
                .map(|line| QuoteItemInput {
                    sku_id: line.sku.sku_id,
                    product_id: line.sku.product_id,
                    product_name: line.sku.product_name.clone(),
                    qty: line.qty,
                    unit_price_cents: line.sku.unit_price,
                    item_amount_cents: line.item_amount,
                    exclude_member_discount: line.sku.exclude_member_discount,
                })
                .collect(),
            coupon_instance_id: req.coupon_instance_id,
            address: QuoteAddressInput {
                receiver: address.receiver.clone(),
                phone: address.phone.clone(),
                province: address.province.clone(),
                city: address.city.clone(),
                district: address.district.clone(),
                detail: address.detail.clone(),
            },
        };
        // 进程内 10 营销报价复用订单事务连接；一笔订单只 quote 一次；外部 HTTP/模拟适配不占连接。
        let quote = match &self.marketing_internal {
            Some(service) => service.quote_contract_on(&mut tx, quote_request).await,
            None => self.marketing.quote(quote_request).await,
        };
        let quote = match quote {
            Ok(value) => value,
            Err(err) => {
                tx.rollback().await.ok();
                return Err(err);
            }
        };
        if let Err(err) = validate_quote_result(item_amount, &quote) {
            tx.rollback().await.ok();
            return Err(err);
        }
        let coupon_instance_id = quote.coupon_instance_id.or(req.coupon_instance_id);

        // 08 按 SKU 逐条锁库，按 sku_id 升序加锁避免多明细并发死锁；与建单同一事务整体提交/回滚。
        let mut lock_order: Vec<usize> = (0..lines.len()).collect();
        lock_order.sort_by_key(|index| lines[*index].sku.sku_id);
        let mut inventory_logs = Vec::new();
        for index in lock_order {
            let line = &lines[index];
            let lock_outcome = match self
                .inventory_service
                .lock_stock_on(
                    &mut tx,
                    None,
                    Self::inventory_request(&order_no, line.sku.sku_id, line.qty),
                )
                .await
            {
                Ok(outcome) => outcome,
                Err(err) => {
                    tx.rollback().await.ok();
                    return Err(err);
                }
            };
            if let Some(log) = lock_outcome.log {
                inventory_logs.push(log);
            }
        }

        let inserted = sqlx::query_as::<_, OrderRow>(&format!(
            "INSERT INTO orders \
             (order_no, user_id, status, item_amount, member_discount_amount, coupon_discount_amount, \
              coupon_instance_id, discount_amount, shipping_fee, pay_amount, distributor_id, \
              buyer_note, create_idempotency_key, created_at, updated_at) \
             VALUES ($1, $2, 'pending_pay', $3, $4, $5, $6, $7, 0, $8, $9, $10, $11, $12, $12) \
             RETURNING {ORDER_COLUMNS}"
        ))
        .bind(&order_no)
        .bind(user_id)
        .bind(item_amount)
        .bind(quote.member_discount_amount)
        .bind(quote.coupon_discount_amount)
        .bind(coupon_instance_id)
        .bind(quote.member_discount_amount + quote.coupon_discount_amount)
        .bind(quote.pay_amount)
        .bind(distributor_id)
        .bind(&buyer_note)
        .bind(&create_key)
        .bind(now)
        .fetch_one(&mut *tx)
        .await;

        let order = match inserted {
            Ok(order) => order,
            Err(err) => {
                tx.rollback().await.ok();
                if Self::is_unique_violation(&err, "uk_orders_create_idem") {
                    return Err(AppError::conflict("IDEMPOTENCY_CONFLICT", "重复提交订单"));
                }
                return Err(Self::db_error(err));
            }
        };

        let item_amounts: Vec<i32> = lines.iter().map(|line| line.item_amount).collect();
        let paid_allocations = allocate_order_paid(quote.pay_amount, &item_amounts);
        for (line, paid_amount) in lines.iter().zip(paid_allocations.iter()) {
            let item_insert = sqlx::query(
                "INSERT INTO order_item \
                 (order_id, spu_id, sku_id, product_name, sku_code, sku_spec, image_url, unit_price, qty, \
                  item_amount, paid_amount, created_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
            )
            .bind(order.id)
            .bind(line.sku.product_id)
            .bind(line.sku.sku_id)
            .bind(&line.sku.product_name)
            .bind(&line.sku.sku_code)
            .bind(&line.sku.sku_spec)
            .bind(&line.sku.image_url)
            .bind(line.sku.unit_price)
            .bind(line.qty)
            .bind(line.item_amount)
            .bind(*paid_amount)
            .bind(now)
            .execute(&mut *tx)
            .await;
            if let Err(err) = item_insert {
                tx.rollback().await.ok();
                return Err(Self::db_error(err));
            }
        }

        let address_insert = sqlx::query(
            "INSERT INTO order_address \
             (order_id, receiver, phone, province, city, district, detail, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(order.id)
        .bind(&address.receiver)
        .bind(&address.phone)
        .bind(&address.province)
        .bind(&address.city)
        .bind(&address.district)
        .bind(&address.detail)
        .bind(now)
        .execute(&mut *tx)
        .await;
        if let Err(err) = address_insert {
            tx.rollback().await.ok();
            return Err(Self::db_error(err));
        }

        // 订单创建（锁库成功）后按订单号幂等清理已结算 sku_id，同一事务提交。
        let ordered_sku_ids: Vec<i64> = lines.iter().map(|line| line.sku.sku_id).collect();
        if let Err(err) = crate::cart::service::CartService::clear_ordered_items_on(
            &mut tx,
            user_id,
            &order_no,
            &ordered_sku_ids,
            now,
        )
        .await
        {
            tx.rollback().await.ok();
            return Err(err);
        }

        let items_snapshot: Vec<Value> = lines
            .iter()
            .map(|line| {
                json!({
                    "sku_id": line.sku.sku_id,
                    "product_id": line.sku.product_id,
                    "qty": line.qty,
                    "unit_price": line.sku.unit_price,
                    "item_amount": line.item_amount,
                })
            })
            .collect();
        if let Err(err) = Self::insert_order_log(
            &mut tx,
            order.id,
            "create",
            None,
            Some(ORDER_STATUS_PENDING_PAY),
            "user",
            Some(user_id),
            &nickname,
            Some(json!({
                "order_no": order.order_no,
                "pay_amount": order.pay_amount,
                "item_amount": order.item_amount,
                "item_count": lines.len(),
                "qty": total_qty,
                "locked_qty": total_qty,
                "items": items_snapshot,
            })),
            now,
        )
        .await
        {
            tx.rollback().await.ok();
            return Err(err);
        }

        tx.commit().await.map_err(Self::db_error)?;
        drop(conn);
        self.record_inventory_logs(inventory_logs).await;
        self.build_order_detail(order.id, false).await
    }

    // ---------------- 查询与详情 ----------------

    pub async fn mp_list_orders(
        &self,
        user_id: i64,
        query: OrderQuery,
    ) -> Result<OrderListResponse, AppError> {
        let (page, page_size) = normalize_page(query.page, query.page_size, 20);
        let status = normalize_order_status_filter(query.status.as_deref());
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM orders WHERE user_id = $1 AND ($2::text IS NULL OR status = $2)",
        )
        .bind(user_id)
        .bind(&status)
        .fetch_one(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let rows = sqlx::query_as::<_, OrderRow>(&format!(
            "SELECT {ORDER_COLUMNS} FROM orders \
             WHERE user_id = $1 AND ($2::text IS NULL OR status = $2) \
             ORDER BY id DESC LIMIT $3 OFFSET $4"
        ))
        .bind(user_id)
        .bind(&status)
        .bind(page_size as i64)
        .bind(((page - 1) * page_size) as i64)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?;
        let mut items = Vec::with_capacity(rows.len());
        for row in &rows {
            items.push(Self::build_order_list_item(&mut conn, row, false).await?);
        }
        let has_more = (page as i64 * page_size as i64) < total;
        Ok(OrderListResponse {
            items,
            total,
            page,
            page_size,
            has_more,
        })
    }

    pub async fn mp_get_order(
        &self,
        user_id: i64,
        reference: &str,
    ) -> Result<OrderDetail, AppError> {
        let order = self.resolve_order_ref(reference).await?;
        if order.user_id != user_id {
            return Err(AppError::forbidden());
        }
        self.build_order_detail(order.id, false).await
    }

    pub(crate) async fn build_order_list_item(
        conn: &mut PgConnection,
        order: &OrderRow,
        admin: bool,
    ) -> Result<OrderListItem, AppError> {
        let item_rows = Self::load_order_items(conn, order.id).await?;
        let items: Vec<OrderItemBrief> = item_rows.iter().map(OrderItemRow::into_brief).collect();
        let total_qty: i32 = item_rows.iter().map(|item| item.qty).sum();
        let address = sqlx::query_as::<_, OrderAddressRow>(
            "SELECT order_id, receiver, phone, province, city, district, detail, created_at \
             FROM order_address WHERE order_id = $1",
        )
        .bind(order.id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(OrderService::db_error)?
        .map(|row| row.into_view(admin));
        let shipment = sqlx::query_as::<_, ShipmentRow>(
            "SELECT id, order_id, company, tracking_no, original_tracking_no, tracking_change_count, \
                    shipped_by, shipped_at, updated_at \
             FROM shipment WHERE order_id = $1",
        )
        .bind(order.id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(OrderService::db_error)?
        .map(ShipmentRow::into_view);
        let has_after_sale: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM after_sale WHERE order_id = $1)")
                .bind(order.id)
                .fetch_one(&mut *conn)
                .await
                .map_err(OrderService::db_error)?;
        let user = if admin {
            Self::load_user_brief(conn, order.user_id)
                .await?
                .map(UserBriefRow::into_view)
        } else {
            None
        };
        Ok(OrderListItem {
            id: order.id,
            order_no: order.order_no.clone(),
            user_id: order.user_id,
            user,
            status: order.status.clone(),
            item_amount: order.item_amount,
            member_discount_amount: order.member_discount_amount,
            coupon_discount_amount: order.coupon_discount_amount,
            discount_amount: order.discount_amount,
            shipping_fee: order.shipping_fee,
            pay_amount: order.pay_amount,
            refunded_amount: order.refunded_amount,
            item_count: items.len() as i32,
            total_qty,
            items,
            address,
            has_after_sale,
            created_at: order.created_at,
            paid_at: order.paid_at,
            shipped_at: order.shipped_at,
            completed_at: order.completed_at,
            cancelled_at: order.cancelled_at,
            close_reason: order.close_reason.clone(),
            expires_at: (order.status == ORDER_STATUS_PENDING_PAY)
                .then(|| pay_expires_at(order.created_at)),
            after_sale_deadline: matches!(
                order.status.as_str(),
                ORDER_STATUS_COMPLETED | ORDER_STATUS_REFUNDED
            )
            .then(|| order.completed_at.map(after_sale_deadline))
            .flatten(),
            shipment,
        })
    }

    pub(crate) async fn build_order_detail(
        &self,
        order_id: i64,
        admin: bool,
    ) -> Result<OrderDetail, AppError> {
        let mut conn = self.pool.acquire().await.map_err(Self::db_error)?;
        let order = Self::fetch_order_by_id(&mut conn, order_id)
            .await?
            .ok_or_else(|| AppError::not_found("ORDER_NOT_FOUND", "订单不存在"))?;
        let item_rows = Self::load_order_items(&mut conn, order.id).await?;
        let items: Vec<OrderItemView> = item_rows
            .iter()
            .cloned()
            .map(|row| row.into_view())
            .collect();
        let address = sqlx::query_as::<_, OrderAddressRow>(
            "SELECT order_id, receiver, phone, province, city, district, detail, created_at \
             FROM order_address WHERE order_id = $1",
        )
        .bind(order.id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?
        .map(|row| row.into_view(admin));
        let payment = sqlx::query_as::<_, PaymentRow>(
            "SELECT id, order_id, transaction_id, pay_amount, status, idempotency_key, paid_at, created_at \
             FROM payment WHERE order_id = $1 ORDER BY id DESC LIMIT 1",
        )
        .bind(order.id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?
        .map(PaymentRow::into_view);
        let refunds = sqlx::query_as::<_, RefundRow>(
            "SELECT id, refund_no, order_id, after_sale_id, amount, status, idempotency_key, \
                    refunded_at, fail_reason, created_at \
             FROM refund WHERE order_id = $1 ORDER BY id DESC",
        )
        .bind(order.id)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?
        .into_iter()
        .map(RefundRow::into_view)
        .collect();
        let shipment = sqlx::query_as::<_, ShipmentRow>(
            "SELECT id, order_id, company, tracking_no, original_tracking_no, tracking_change_count, \
                    shipped_by, shipped_at, updated_at \
             FROM shipment WHERE order_id = $1",
        )
        .bind(order.id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Self::db_error)?
        .map(ShipmentRow::into_view);
        let logs = sqlx::query_as::<_, OrderLogRow>(
            "SELECT id, order_id, action, from_status, to_status, operator_type, operator_id, \
                    operator_name, detail, created_at \
             FROM order_log WHERE order_id = $1 ORDER BY id DESC",
        )
        .bind(order.id)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?
        .into_iter()
        .map(OrderLogRow::into_view)
        .collect();
        let after_sales = sqlx::query_as::<_, AfterSaleSummaryRow>(
            "SELECT id, after_sale_no, type, amount, status, reject_reason, created_at, completed_at \
             FROM after_sale WHERE order_id = $1 ORDER BY id DESC",
        )
        .bind(order.id)
        .fetch_all(&mut *conn)
        .await
        .map_err(Self::db_error)?
        .into_iter()
        .map(AfterSaleSummaryRow::into_view)
        .collect::<Vec<_>>();
        let active_after_sale = after_sales.iter().any(|item| {
            matches!(
                item.status.as_str(),
                AFTER_SALE_STATUS_PENDING
                    | AFTER_SALE_STATUS_APPROVED
                    | AFTER_SALE_STATUS_RETURNING
            )
        });
        let user = if admin {
            Self::load_user_brief(&mut conn, order.user_id)
                .await?
                .map(UserBriefRow::into_view)
        } else {
            None
        };
        let now = self.now();
        let within_window = order
            .completed_at
            .map(|completed_at| is_within_after_sale_window(completed_at, now))
            .unwrap_or(false);
        let after_sale_eligible = order.status == ORDER_STATUS_COMPLETED
            && within_window
            && order.refunded_amount < order.pay_amount
            && !active_after_sale;
        let expires_at =
            (order.status == ORDER_STATUS_PENDING_PAY).then(|| pay_expires_at(order.created_at));
        let deadline = order
            .completed_at
            .filter(|_| {
                matches!(
                    order.status.as_str(),
                    ORDER_STATUS_COMPLETED | ORDER_STATUS_REFUNDED
                )
            })
            .map(after_sale_deadline);
        Ok(OrderDetail {
            id: order.id,
            order_no: order.order_no,
            user_id: order.user_id,
            user,
            status: order.status,
            item_amount: order.item_amount,
            member_discount_amount: order.member_discount_amount,
            coupon_discount_amount: order.coupon_discount_amount,
            coupon_instance_id: order.coupon_instance_id,
            discount_amount: order.discount_amount,
            shipping_fee: order.shipping_fee,
            pay_amount: order.pay_amount,
            refunded_amount: order.refunded_amount,
            distributor_id: order.distributor_id,
            l1_bps: order.l1_bps,
            l1_amount: order.l1_amount,
            l2_bps: order.l2_bps,
            l2_amount: order.l2_amount,
            point_awarded: order.point_awarded,
            remark: if admin { order.remark.clone() } else { None },
            buyer_note: order.buyer_note.clone(),
            items,
            address,
            payment,
            refunds,
            shipment,
            logs,
            after_sales,
            created_at: order.created_at,
            paid_at: order.paid_at,
            shipped_at: order.shipped_at,
            completed_at: order.completed_at,
            cancelled_at: order.cancelled_at,
            close_reason: order.close_reason,
            expires_at,
            after_sale_deadline: deadline,
            after_sale_eligible,
        })
    }

    // ---------------- 取消 / 确认收货 ----------------

    pub async fn mp_cancel_order(
        &self,
        user_id: i64,
        reference: &str,
    ) -> Result<OrderDetail, AppError> {
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let mut order = if let Ok(id) = reference.parse::<i64>() {
            Self::fetch_order_by_id_for_update(&mut tx, id).await?
        } else {
            Self::fetch_order_by_no_for_update(&mut tx, reference).await?
        }
        .ok_or_else(|| AppError::not_found("ORDER_NOT_FOUND", "订单不存在"))?;
        if order.user_id != user_id {
            return Err(AppError::forbidden());
        }
        if order.status == ORDER_STATUS_CANCELLED
            && order.close_reason.as_deref() == Some(CLOSE_REASON_USER)
        {
            tx.commit().await.map_err(Self::db_error)?;
            return self.build_order_detail(order.id, false).await;
        }
        if order.status != ORDER_STATUS_PENDING_PAY {
            return Err(AppError::conflict(
                "ORDER_NOT_CANCELABLE",
                "仅待支付订单可由用户取消",
            ));
        }
        let items = Self::load_order_items(&mut tx, order.id).await?;
        let updated: Option<OrderRow> = sqlx::query_as::<_, OrderRow>(&format!(
            "UPDATE orders SET status = 'cancelled', close_reason = 'user', cancelled_at = $2, updated_at = $2 \
             WHERE id = $1 AND status = 'pending_pay' RETURNING {ORDER_COLUMNS}"
        ))
        .bind(order.id)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some(updated) = updated else {
            return Err(AppError::conflict(
                "ORDER_NOT_CANCELABLE",
                "订单状态已变化，无法取消",
            ));
        };
        Self::insert_order_log(
            &mut tx,
            order.id,
            "cancel",
            Some(ORDER_STATUS_PENDING_PAY),
            Some(ORDER_STATUS_CANCELLED),
            "user",
            Some(user_id),
            "用户",
            Some(json!({ "reason": "用户取消", "release_required": true })),
            now,
        )
        .await?;
        // 取消状态与释放锁定同事务：任一失败整体回滚，避免已取消未释放/无主锁定。
        let mut inventory_logs = Vec::new();
        for item in &items {
            let outcome = self
                .inventory_service
                .release_stock_on(
                    &mut tx,
                    None,
                    Self::inventory_request(&order.order_no, item.sku_id, item.qty),
                )
                .await?;
            if let Some(log) = outcome.log {
                inventory_logs.push(log);
            }
        }
        tx.commit().await.map_err(Self::db_error)?;
        self.record_inventory_logs(inventory_logs).await;
        order = updated;
        self.build_order_detail(order.id, false).await
    }

    pub async fn mp_confirm_receipt(
        &self,
        user_id: i64,
        reference: &str,
    ) -> Result<OrderDetail, AppError> {
        let now = self.now();
        let mut tx = self.pool.begin().await.map_err(Self::db_error)?;
        let order = if let Ok(id) = reference.parse::<i64>() {
            Self::fetch_order_by_id_for_update(&mut tx, id).await?
        } else {
            Self::fetch_order_by_no_for_update(&mut tx, reference).await?
        }
        .ok_or_else(|| AppError::not_found("ORDER_NOT_FOUND", "订单不存在"))?;
        if order.user_id != user_id {
            return Err(AppError::forbidden());
        }
        if order.status == ORDER_STATUS_COMPLETED {
            tx.commit().await.map_err(Self::db_error)?;
            return self.build_order_detail(order.id, false).await;
        }
        if order.status != ORDER_STATUS_SHIPPED {
            return Err(AppError::conflict(
                "ORDER_NOT_CONFIRMABLE",
                "仅待收货订单可确认收货",
            ));
        }
        let updated: Option<OrderRow> = sqlx::query_as::<_, OrderRow>(&format!(
            "UPDATE orders SET status = 'completed', completed_at = $2, updated_at = $2 \
             WHERE id = $1 AND status = 'shipped' RETURNING {ORDER_COLUMNS}"
        ))
        .bind(order.id)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Self::db_error)?;
        let Some(updated) = updated else {
            return Err(AppError::conflict(
                "ORDER_NOT_CONFIRMABLE",
                "订单状态已变化，无法确认收货",
            ));
        };
        let nickname: String = sqlx::query_scalar("SELECT nickname FROM \"user\" WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(Self::db_error)?
            .unwrap_or_else(|| "用户".to_string());
        Self::insert_order_log(
            &mut tx,
            order.id,
            "confirm_receipt",
            Some(ORDER_STATUS_SHIPPED),
            Some(ORDER_STATUS_COMPLETED),
            "user",
            Some(user_id),
            &nickname,
            Some(json!({ "source": "user" })),
            now,
        )
        .await?;
        tx.commit().await.map_err(Self::db_error)?;
        self.build_order_detail(updated.id, false).await
    }
}

pub(crate) fn normalize_page(
    page: Option<u32>,
    page_size: Option<u32>,
    default_size: u32,
) -> (u32, u32) {
    let page = page.unwrap_or(1).max(1);
    let size = page_size.unwrap_or(default_size).clamp(1, 100);
    (page, size)
}

pub(crate) fn validate_quote_result(
    expected_item_amount: i32,
    quote: &MarketingQuoteResult,
) -> Result<(), AppError> {
    let member = quote.member_discount_amount;
    let coupon = quote.coupon_discount_amount;
    if quote.item_amount != expected_item_amount
        || member < 0
        || coupon < 0
        || member.checked_add(coupon).is_none()
    {
        return Err(AppError::service_unavailable(
            "QUOTE_AMOUNT_INVALID",
            "10 quote 返回金额与商品金额不一致",
        ));
    }
    let discount = member + coupon;
    let expected_pay = expected_item_amount - discount;
    if quote.pay_amount != expected_pay || quote.pay_amount < 1 {
        return Err(AppError::service_unavailable(
            "QUOTE_AMOUNT_INVALID",
            "10 quote 返回实付金额不合法（券后实付最低 1 分）",
        ));
    }
    Ok(())
}
