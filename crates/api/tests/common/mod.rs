#![allow(dead_code)]

use std::collections::HashMap;
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::Router;
use chrono::{DateTime, TimeZone, Utc};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use shop_api::{build_router, AppState};
use shop_domain::product::*;
use shop_infra::inventory::{InventoryService, SqlInventoryGateway};
use shop_infra::product::ProductService;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::PgPool;
use tower::ServiceExt;

pub const WRITE: &str = "product:write";
pub const SCHEDULE: &str = "product:schedule";
pub const OPERATOR: i64 = 100;
pub const ADMIN_USER: i64 = 900;

pub const INV_READ: &str = "inventory:read";
pub const INV_IN: &str = "inventory:in";
pub const INV_OUT: &str = "inventory:out";
pub const INV_STOCKTAKE: &str = "inventory:stocktake";
pub const INV_INTERNAL: &str = "inventory:internal";
pub const INV_OPERATOR: i64 = 200;

static SCHEMA_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn fixed_now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 19, 2, 0, 0).unwrap()
}

pub struct FixedClock {
    pub now: DateTime<Utc>,
}

impl Clock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        self.now
    }
}

#[derive(Default)]
pub struct FakeInventory {
    pub connected: bool,
    pub initial_calls: Mutex<Vec<InitialStockItem>>,
    pub available_calls: Mutex<Vec<Vec<i64>>>,
    pub stock: Mutex<HashMap<i64, i64>>,
}

impl FakeInventory {
    pub fn new() -> Self {
        Self {
            connected: true,
            initial_calls: Mutex::new(Vec::new()),
            available_calls: Mutex::new(Vec::new()),
            stock: Mutex::new(HashMap::new()),
        }
    }

    pub fn set_stock(&self, sku_id: i64, qty: i64) {
        self.stock.lock().unwrap().insert(sku_id, qty);
    }

    pub fn initial_calls(&self) -> Vec<InitialStockItem> {
        self.initial_calls.lock().unwrap().clone()
    }

    pub fn available_calls(&self) -> Vec<Vec<i64>> {
        self.available_calls.lock().unwrap().clone()
    }
}

#[async_trait]
impl InventoryGateway for FakeInventory {
    fn is_connected(&self) -> bool {
        self.connected
    }

    async fn initial_stock(&self, item: InitialStockItem) -> Result<(), GatewayError> {
        if !self.connected {
            return Err(GatewayError::NotConnected {
                service: "08 库存服务",
            });
        }
        self.initial_calls.lock().unwrap().push(item);
        Ok(())
    }

    async fn available_stock(&self, sku_ids: &[i64]) -> Result<HashMap<i64, i64>, GatewayError> {
        self.available_calls.lock().unwrap().push(sku_ids.to_vec());
        if !self.connected {
            return Err(GatewayError::NotConnected {
                service: "08 库存服务",
            });
        }
        let stock = self.stock.lock().unwrap();
        Ok(sku_ids
            .iter()
            .map(|id| (*id, stock.get(id).copied().unwrap_or(0)))
            .collect())
    }
}

pub struct FakeAssets {
    pub connected: bool,
    pub assets: Mutex<HashMap<i64, AssetInfo>>,
    pub references: Mutex<Vec<AssetReference>>,
}

impl FakeAssets {
    pub fn new() -> Self {
        Self {
            connected: true,
            assets: Mutex::new(HashMap::new()),
            references: Mutex::new(Vec::new()),
        }
    }

    pub fn add_asset(&self, asset_id: i64, url: &str) {
        self.assets.lock().unwrap().insert(
            asset_id,
            AssetInfo {
                asset_id,
                url: url.to_string(),
                width: Some(1200),
                height: Some(1200),
                size_bytes: Some(200 * 1024),
                mime: Some("image/jpeg".to_string()),
            },
        );
    }

    pub fn add_asset_with_meta(
        &self,
        asset_id: i64,
        url: &str,
        width: u32,
        height: u32,
        size_bytes: u64,
        mime: &str,
    ) {
        self.assets.lock().unwrap().insert(
            asset_id,
            AssetInfo {
                asset_id,
                url: url.to_string(),
                width: Some(width),
                height: Some(height),
                size_bytes: Some(size_bytes),
                mime: Some(mime.to_string()),
            },
        );
    }

    pub fn reference_count(&self, asset_id: i64) -> usize {
        self.references
            .lock()
            .unwrap()
            .iter()
            .filter(|reference| reference.asset_id == asset_id)
            .count()
    }

    pub fn references(&self) -> Vec<AssetReference> {
        self.references.lock().unwrap().clone()
    }
}

#[async_trait]
impl AssetGateway for FakeAssets {
    fn is_connected(&self) -> bool {
        self.connected
    }

    async fn resolve(&self, asset_ids: &[i64]) -> Result<HashMap<i64, AssetInfo>, GatewayError> {
        if !self.connected {
            return Err(GatewayError::NotConnected {
                service: "05 素材服务",
            });
        }
        let assets = self.assets.lock().unwrap();
        Ok(asset_ids
            .iter()
            .filter_map(|id| assets.get(id).map(|info| (*id, info.clone())))
            .collect())
    }

    async fn register_reference(&self, reference: AssetReference) -> Result<(), GatewayError> {
        if !self.connected {
            return Err(GatewayError::NotConnected {
                service: "05 素材服务",
            });
        }
        let mut refs = self.references.lock().unwrap();
        let exists = refs.iter().any(|existing| {
            existing.asset_id == reference.asset_id
                && existing.module == reference.module
                && existing.target_type == reference.target_type
                && existing.target_id == reference.target_id
                && existing.field == reference.field
        });
        if !exists {
            refs.push(reference);
        }
        Ok(())
    }

    async fn unregister_reference(&self, reference: AssetReference) -> Result<(), GatewayError> {
        if !self.connected {
            return Err(GatewayError::NotConnected {
                service: "05 素材服务",
            });
        }
        let mut refs = self.references.lock().unwrap();
        refs.retain(|existing| {
            !(existing.asset_id == reference.asset_id
                && existing.module == reference.module
                && existing.target_type == reference.target_type
                && existing.target_id == reference.target_id
                && existing.field == reference.field)
        });
        Ok(())
    }
}

pub struct FakeNotifications {
    pub admin_ids: Vec<i64>,
    pub messages: Mutex<Vec<(i64, String, String)>>,
}

impl FakeNotifications {
    pub fn new(admin_ids: Vec<i64>) -> Self {
        Self {
            admin_ids,
            messages: Mutex::new(Vec::new()),
        }
    }

    pub fn messages(&self) -> Vec<(i64, String, String)> {
        self.messages.lock().unwrap().clone()
    }
}

#[async_trait]
impl NotificationGateway for FakeNotifications {
    async fn product_admin_ids(&self) -> Result<Vec<i64>, GatewayError> {
        Ok(self.admin_ids.clone())
    }

    async fn send_in_app(
        &self,
        user_id: i64,
        title: &str,
        content: &str,
    ) -> Result<(), GatewayError> {
        self.messages
            .lock()
            .unwrap()
            .push((user_id, title.to_string(), content.to_string()));
        Ok(())
    }
}

#[derive(Default)]
pub struct FakeOperationLog {
    pub entries: Mutex<Vec<OperationLogEntry>>,
}

impl FakeOperationLog {
    pub fn entries(&self) -> Vec<OperationLogEntry> {
        self.entries.lock().unwrap().clone()
    }
}

#[async_trait]
impl OperationLogGateway for FakeOperationLog {
    async fn record(&self, entry: OperationLogEntry) -> Result<(), GatewayError> {
        self.entries.lock().unwrap().push(entry);
        Ok(())
    }
}

pub struct TestEnv {
    pub router: Router,
    pub service: Arc<ProductService>,
    pub inventory: Arc<FakeInventory>,
    pub inventory_service: Arc<InventoryService>,
    pub assets: Arc<FakeAssets>,
    pub notifications: Arc<FakeNotifications>,
    pub operation_log: Arc<FakeOperationLog>,
    pub pool: PgPool,
    base_pool: PgPool,
    pub schema: String,
}

impl TestEnv {
    pub async fn new() -> Option<Self> {
        Self::new_with_mode(false).await
    }

    /// 01 与 08 真实联调环境：ProductService 使用 SqlInventoryGateway 而非未联通桩/假网关。
    pub async fn new_with_real_inventory() -> Option<Self> {
        Self::new_with_mode(true).await
    }

    async fn new_with_mode(use_real_inventory: bool) -> Option<Self> {
        let url = std::env::var("TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .ok()?;
        if url.trim().is_empty() {
            return None;
        }
        let base_pool = PgPoolOptions::new()
            .max_connections(2)
            .connect(&url)
            .await
            .expect("connect test database");
        let seq = SCHEMA_SEQ.fetch_add(1, Ordering::SeqCst);
        let schema = format!(
            "test_{}_{}_{}",
            std::process::id(),
            seq,
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        );
        sqlx::query(&format!("CREATE SCHEMA \"{schema}\""))
            .execute(&base_pool)
            .await
            .expect("create test schema");

        let options = PgConnectOptions::from_str(&url).expect("parse database url");
        let schema_for_connect = schema.clone();
        let pool = PgPoolOptions::new()
            .max_connections(5)
            .after_connect(move |conn, _meta| {
                let sql = format!("SET search_path TO \"{schema_for_connect}\"");
                Box::pin(async move {
                    sqlx::query(&sql).execute(&mut *conn).await?;
                    Ok(())
                })
            })
            .connect_with(options)
            .await
            .expect("connect schema pool");

        let migrations_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("migrations");
        let mut files: Vec<_> = std::fs::read_dir(&migrations_dir)
            .expect("read migrations dir")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .map(|name| name.ends_with(".up.sql"))
                    .unwrap_or(false)
            })
            .collect();
        files.sort();
        let mut conn = pool.acquire().await.expect("acquire migration conn");
        for file in files {
            let sql = std::fs::read_to_string(&file).expect("read migration");
            sqlx::raw_sql(&sql)
                .execute(&mut *conn)
                .await
                .unwrap_or_else(|err| panic!("apply migration {}: {err}", file.display()));
        }
        drop(conn);

        let inventory = Arc::new(FakeInventory::new());
        let assets = Arc::new(FakeAssets::new());
        let notifications = Arc::new(FakeNotifications::new(vec![ADMIN_USER]));
        let operation_log = Arc::new(FakeOperationLog::default());
        let clock: Arc<dyn Clock> = Arc::new(FixedClock { now: fixed_now() });
        let inventory_service = Arc::new(InventoryService::new(
            pool.clone(),
            operation_log.clone(),
            clock.clone(),
        ));
        let gateway: Arc<dyn InventoryGateway> = if use_real_inventory {
            Arc::new(SqlInventoryGateway::new(inventory_service.clone()))
        } else {
            inventory.clone()
        };
        let service = Arc::new(ProductService::new(
            pool.clone(),
            gateway,
            assets.clone(),
            notifications.clone(),
            operation_log.clone(),
            clock,
        ));
        let router = build_router(AppState::with_inventory(
            service.clone(),
            inventory_service.clone(),
        ));
        Some(Self {
            router,
            service,
            inventory,
            inventory_service,
            assets,
            notifications,
            operation_log,
            pool,
            base_pool,
            schema,
        })
    }

    pub async fn cleanup(&self) {
        let _ = sqlx::query(&format!(
            "DROP SCHEMA IF EXISTS \"{}\" CASCADE",
            self.schema
        ))
        .execute(&self.base_pool)
        .await;
    }
}

pub async fn request(
    router: &Router,
    method: Method,
    uri: &str,
    operator: Option<(i64, &str)>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some((operator_id, permissions)) = operator {
        builder = builder
            .header("x-operator-id", operator_id.to_string())
            .header("x-permissions", permissions);
    }
    let request = if let Some(body) = body {
        builder
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_vec(&body).unwrap()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).to_string()))
    };
    (status, value)
}

pub async fn admin_read(env: &TestEnv, uri: &str) -> (StatusCode, Value) {
    request(&env.router, Method::GET, uri, Some((OPERATOR, "")), None).await
}

pub async fn admin_write(
    env: &TestEnv,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    request(&env.router, method, uri, Some((OPERATOR, WRITE)), body).await
}

pub async fn admin_schedule(
    env: &TestEnv,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    request(&env.router, method, uri, Some((OPERATOR, SCHEDULE)), body).await
}

pub async fn mp_get(env: &TestEnv, uri: &str) -> (StatusCode, Value) {
    request(&env.router, Method::GET, uri, None, None).await
}

pub async fn inv_request(
    env: &TestEnv,
    method: Method,
    uri: &str,
    permissions: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    request(
        &env.router,
        method,
        uri,
        Some((INV_OPERATOR, permissions)),
        body,
    )
    .await
}

pub async fn inv_read(env: &TestEnv, uri: &str) -> (StatusCode, Value) {
    inv_request(env, Method::GET, uri, INV_READ, None).await
}

pub async fn inv_internal(env: &TestEnv, uri: &str, body: Value) -> (StatusCode, Value) {
    inv_request(env, Method::POST, uri, INV_INTERNAL, Some(body)).await
}

/// 创建商品与若干 SKU（不填初始库存，避免触发 01 的初始入库调用）。
pub async fn create_inventory_product(
    env: &TestEnv,
    name: &str,
    category_id: Option<i64>,
    sku_codes: &[&str],
) -> (i64, Vec<i64>) {
    let multiple = sku_codes.len() > 1;
    let spec_groups = if multiple {
        json!([{
            "name": "款式",
            "values": (0..sku_codes.len()).map(|index| format!("款{index}")).collect::<Vec<_>>()
        }])
    } else {
        json!([])
    };
    let skus: Vec<Value> = sku_codes
        .iter()
        .enumerate()
        .map(|(index, code)| {
            if multiple {
                json!({
                    "code": code,
                    "price_cents": 1000,
                    "spec_values": [format!("款{index}")]
                })
            } else {
                json!({ "code": code, "price_cents": 1000 })
            }
        })
        .collect();
    let (status, body) = admin_write(
        env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": name,
            "category_id": category_id,
            "spec_groups": spec_groups,
            "skus": skus
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "create inventory product failed: {body}"
    );
    let product_id = body["id"].as_i64().unwrap();
    let mut ids: Vec<i64> = body["skus"]
        .as_array()
        .unwrap()
        .iter()
        .map(|sku| sku["id"].as_i64().unwrap())
        .collect();
    ids.sort_unstable();
    (product_id, ids)
}

/// 通过后台入库单接口入库并提交，返回入库单详情。
pub async fn seed_inventory(env: &TestEnv, sku_id: i64, qty: i32) -> Value {
    let (status, created) = inv_request(
        env,
        Method::POST,
        "/admin/inventory/in",
        INV_IN,
        Some(json!({
            "items": [{ "sku_id": sku_id, "qty": qty }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create stock-in failed: {created}");
    let order_id = created["id"].as_i64().unwrap();
    let (status, submitted) = inv_request(
        env,
        Method::POST,
        &format!("/admin/inventory/in/{order_id}/submit"),
        INV_IN,
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "submit stock-in failed: {submitted}"
    );
    submitted
}

pub async fn create_category(env: &TestEnv, name: &str, parent_id: Option<i64>) -> i64 {
    let (status, body) = admin_write(
        env,
        Method::POST,
        "/admin/categories",
        Some(json!({
            "parent_id": parent_id,
            "name": name,
            "image": { "url": "https://oss.example.com/cat.jpg" }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create category failed: {body}");
    body["id"].as_i64().unwrap()
}

pub async fn create_leaf_category(env: &TestEnv, leaf_name: &str, root_name: &str) -> i64 {
    let root = create_category(env, root_name, None).await;
    create_category(env, leaf_name, Some(root)).await
}

pub async fn create_publishable_product(
    env: &TestEnv,
    name: &str,
    spu_code: &str,
    category_id: i64,
    sku_code: &str,
    price_cents: i32,
) -> (i64, i64) {
    let (status, body) = admin_write(
        env,
        Method::POST,
        "/admin/products",
        Some(json!({
            "name": name,
            "spu_code": spu_code,
            "category_id": category_id,
            "main_image": { "url": "https://oss.example.com/main.jpg" },
            "images": [{ "url": "https://oss.example.com/banner.jpg" }],
            "detail_html": "<p>商品详情</p>",
            "spec_groups": [],
            "skus": [{
                "code": sku_code,
                "price_cents": price_cents
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create product failed: {body}");
    let product_id = body["id"].as_i64().unwrap();
    let sku_id = body["skus"][0]["id"].as_i64().unwrap();
    let (status, body) = admin_write(
        env,
        Method::POST,
        &format!("/admin/products/{product_id}/publish"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "publish failed: {body}");
    (product_id, sku_id)
}

pub fn spec_groups_12() -> Value {
    json!([
        { "name": "颜色", "values": ["云白", "松针绿", "雾灰"] },
        { "name": "尺码", "values": ["S", "M", "L", "XL"] }
    ])
}

pub fn url_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        let ch = *byte as char;
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '~') {
            out.push(ch);
        } else {
            out.push_str(&format!("%{:02X}", byte));
        }
    }
    out
}

pub fn require_env() -> bool {
    let has = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .map(|value| !value.trim().is_empty())
        .unwrap_or(false);
    if !has {
        eprintln!("skip integration test: DATABASE_URL / TEST_DATABASE_URL not set");
    }
    has
}
