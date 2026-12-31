#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap, HashSet};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::Router;
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use shop_api::{build_router, AppState};
use shop_domain::analytics::{AnalyticsAlertGateway, CAL_VERSION, QUERY_TIMEOUT_MS};
use shop_domain::asset::{OssError, OssGateway, OssObjectHead, OssUploadTicket};
use shop_domain::decoration::{CouponCard, CouponGateway, DecorationCache};
use shop_domain::distribution::DistributionAlertGateway;
use shop_domain::order::*;
use shop_domain::product::*;
use shop_infra::analytics::{AnalyticsService, AnalyticsServiceDeps};
use shop_infra::asset::{AssetService, SqlAssetGateway};
use shop_infra::cache::{MemoryCache, NoopCache};
use shop_infra::decoration::{DecorationService, DecorationServiceDeps};
use shop_infra::distribution::{
    DistributionService, DistributionServiceDeps, MockDistributionShareGateway, UserBalanceGateway,
};
use shop_infra::inventory::{InventoryService, SqlInventoryGateway};
use shop_infra::marketing::{MarketingService, MarketingServiceDeps};
use shop_infra::order::{MockWechatPayGateway, OrderService, OrderServiceDeps};
use shop_infra::product::ProductService;
use shop_infra::settings::{hash_phone, hash_token, sha256_hex, SqlOperationLogGateway};
use shop_infra::tag::{TagService, TagServiceDeps};
use shop_infra::user::{MockWechatGateway, UserService};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::PgPool;
use tower::ServiceExt;

pub const SERVICE_TOKEN: &str = "test-service-token";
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

pub const ASSET_READ: &str = "asset:read";
pub const ASSET_UPLOAD: &str = "asset:upload";
pub const ASSET_MANAGE: &str = "asset:manage";
pub const ASSET_INTERNAL: &str = "asset:internal";
pub const ASSET_SUPER_ADMIN: &str = "super_admin";
pub const ASSET_ALL: &str = "asset:read,asset:upload,asset:manage";
pub const ASSET_OPERATOR: i64 = 300;

static SCHEMA_SEQ: AtomicU64 = AtomicU64::new(0);
static TEST_NONCE_SEQ: AtomicU64 = AtomicU64::new(0);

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
                deleted: false,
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
                deleted: false,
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

#[derive(Debug, Clone)]
pub struct FakeObject {
    pub content: Vec<u8>,
    pub content_type: String,
}

pub struct FakeOss {
    configured: AtomicBool,
    pub objects: Mutex<HashMap<String, FakeObject>>,
    pub deleted: Mutex<Vec<String>>,
}

impl FakeOss {
    pub fn new() -> Self {
        Self {
            configured: AtomicBool::new(true),
            objects: Mutex::new(HashMap::new()),
            deleted: Mutex::new(Vec::new()),
        }
    }

    pub fn set_configured(&self, configured: bool) {
        self.configured.store(configured, Ordering::SeqCst);
    }

    pub fn put_object(&self, key: &str, content_type: &str, content: Vec<u8>) {
        self.objects.lock().unwrap().insert(
            key.to_string(),
            FakeObject {
                content,
                content_type: content_type.to_string(),
            },
        );
    }

    pub fn deleted_keys(&self) -> Vec<String> {
        self.deleted.lock().unwrap().clone()
    }
}

#[async_trait]
impl OssGateway for FakeOss {
    fn is_configured(&self) -> bool {
        self.configured.load(Ordering::SeqCst)
    }

    fn public_url(&self, object_key: &str) -> String {
        format!("https://oss.test.example.com/{object_key}")
    }

    async fn presign_post(
        &self,
        object_key: &str,
        content_type: &str,
        expires_at: DateTime<Utc>,
    ) -> Result<OssUploadTicket, OssError> {
        if !self.is_configured() {
            return Err(OssError::NotConfigured);
        }
        let mut headers = BTreeMap::new();
        headers.insert("key".to_string(), object_key.to_string());
        headers.insert("Content-Type".to_string(), content_type.to_string());
        Ok(OssUploadTicket {
            upload_url: "https://oss.test.example.com/upload".to_string(),
            headers,
            expires_at,
        })
    }

    async fn head_object(&self, object_key: &str) -> Result<Option<OssObjectHead>, OssError> {
        if !self.is_configured() {
            return Err(OssError::NotConfigured);
        }
        let objects = self.objects.lock().unwrap();
        Ok(objects.get(object_key).map(|object| OssObjectHead {
            content_length: object.content.len() as u64,
            content_type: Some(object.content_type.clone()),
        }))
    }

    async fn read_prefix(
        &self,
        object_key: &str,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, OssError> {
        if !self.is_configured() {
            return Err(OssError::NotConfigured);
        }
        let objects = self.objects.lock().unwrap();
        Ok(objects.get(object_key).map(|object| {
            let mut prefix = object.content.clone();
            prefix.truncate(max_bytes);
            prefix
        }))
    }

    async fn delete_object(&self, object_key: &str) -> Result<(), OssError> {
        if !self.is_configured() {
            return Err(OssError::NotConfigured);
        }
        let removed = self.objects.lock().unwrap().remove(object_key);
        if removed.is_some() {
            self.deleted.lock().unwrap().push(object_key.to_string());
        }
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

#[derive(Default)]
pub struct FakeMarketing {
    pub inner: Mutex<FakeMarketingState>,
}

#[derive(Default)]
pub struct FakeMarketingState {
    pub quote_override: Option<MarketingQuoteResult>,
    pub coupon_unavailable: bool,
    pub points_override: Option<i32>,
    pub quote_calls: Vec<MarketingQuoteRequest>,
    pub paid_calls: Vec<MarketingPaidRequest>,
    pub paid_effective: HashMap<String, MarketingPaidResult>,
    pub paid_failing: bool,
    pub refund_calls: Vec<MarketingRefundRequest>,
    pub refund_effective: HashMap<String, MarketingRefundRequest>,
}

impl FakeMarketing {
    pub fn set_quote_override(&self, value: MarketingQuoteResult) {
        self.inner.lock().unwrap().quote_override = Some(value);
    }

    pub fn clear_quote_override(&self) {
        self.inner.lock().unwrap().quote_override = None;
    }

    pub fn set_coupon_unavailable(&self) {
        self.inner.lock().unwrap().coupon_unavailable = true;
    }

    pub fn set_points_awarded(&self, points: i32) {
        self.inner.lock().unwrap().points_override = Some(points);
    }

    pub fn set_paid_failing(&self, failing: bool) {
        self.inner.lock().unwrap().paid_failing = failing;
    }

    pub fn quote_call_count(&self) -> usize {
        self.inner.lock().unwrap().quote_calls.len()
    }

    pub fn paid_call_count(&self) -> usize {
        self.inner.lock().unwrap().paid_calls.len()
    }

    pub fn paid_effective_count(&self) -> usize {
        self.inner.lock().unwrap().paid_effective.len()
    }

    pub fn refund_call_count(&self) -> usize {
        self.inner.lock().unwrap().refund_calls.len()
    }

    pub fn refund_effective_count(&self) -> usize {
        self.inner.lock().unwrap().refund_effective.len()
    }

    pub fn quote_calls(&self) -> Vec<MarketingQuoteRequest> {
        self.inner.lock().unwrap().quote_calls.clone()
    }
}

#[async_trait]
impl MarketingGateway for FakeMarketing {
    async fn quote(
        &self,
        request: MarketingQuoteRequest,
    ) -> Result<MarketingQuoteResult, AppError> {
        let mut state = self.inner.lock().unwrap();
        state.quote_calls.push(request.clone());
        if state.coupon_unavailable {
            return Err(AppError::conflict(
                "COUPON_UNAVAILABLE",
                "优惠券已使用或不可用",
            ));
        }
        if let Some(result) = state.quote_override.clone() {
            return Ok(result);
        }
        let item_amount: i32 = request
            .items
            .iter()
            .map(|item| item.item_amount_cents)
            .sum();
        Ok(MarketingQuoteResult {
            item_amount,
            member_discount_amount: 0,
            coupon_discount_amount: 0,
            pay_amount: item_amount,
            coupon_instance_id: request.coupon_instance_id,
        })
    }

    async fn paid(&self, request: MarketingPaidRequest) -> Result<MarketingPaidResult, AppError> {
        let mut state = self.inner.lock().unwrap();
        state.paid_calls.push(request.clone());
        if state.paid_failing {
            return Err(AppError::service_unavailable(
                "MARKETING_PAID_UNAVAILABLE",
                "注入营销入账失败",
            ));
        }
        if let Some(existing) = state.paid_effective.get(&request.idempotency_key) {
            let mut cloned = existing.clone();
            cloned.idempotent = Some(true);
            return Ok(cloned);
        }
        let points = state
            .points_override
            .unwrap_or((request.pay_amount / 100).max(0));
        let result = MarketingPaidResult {
            points_awarded: points,
            idempotent: Some(false),
        };
        state
            .paid_effective
            .insert(request.idempotency_key.clone(), result.clone());
        Ok(result)
    }

    async fn refund(&self, request: MarketingRefundRequest) -> Result<(), AppError> {
        let mut state = self.inner.lock().unwrap();
        state.refund_calls.push(request.clone());
        state
            .refund_effective
            .entry(request.idempotency_key.clone())
            .or_insert(request);
        Ok(())
    }
}

#[derive(Default)]
pub struct FakeCommission {
    pub inner: Mutex<FakeCommissionState>,
}

#[derive(Default)]
pub struct FakeCommissionState {
    pub snapshot_override: Option<CommissionSnapshot>,
    pub snapshot_calls: Vec<CommissionSnapshotRequest>,
    pub snapshot_effective: HashMap<String, CommissionSnapshot>,
    pub reversal_calls: Vec<CommissionReversalRequest>,
    pub reversal_effective: HashMap<String, CommissionReversalRequest>,
}

impl FakeCommission {
    pub fn set_snapshot(&self, snapshot: CommissionSnapshot) {
        self.inner.lock().unwrap().snapshot_override = Some(snapshot);
    }

    pub fn snapshot_call_count(&self) -> usize {
        self.inner.lock().unwrap().snapshot_calls.len()
    }

    pub fn snapshot_effective_count(&self) -> usize {
        self.inner.lock().unwrap().snapshot_effective.len()
    }

    pub fn reversal_call_count(&self) -> usize {
        self.inner.lock().unwrap().reversal_calls.len()
    }

    pub fn reversal_effective_count(&self) -> usize {
        self.inner.lock().unwrap().reversal_effective.len()
    }

    pub fn reversal_calls(&self) -> Vec<CommissionReversalRequest> {
        self.inner.lock().unwrap().reversal_calls.clone()
    }

    pub fn snapshot_calls(&self) -> Vec<CommissionSnapshotRequest> {
        self.inner.lock().unwrap().snapshot_calls.clone()
    }
}

#[async_trait]
impl CommissionGateway for FakeCommission {
    async fn snapshot(
        &self,
        request: CommissionSnapshotRequest,
    ) -> Result<CommissionSnapshot, AppError> {
        let mut state = self.inner.lock().unwrap();
        state.snapshot_calls.push(request.clone());
        if let Some(existing) = state.snapshot_effective.get(&request.idempotency_key) {
            return Ok(existing.clone());
        }
        let snapshot = match state.snapshot_override.clone() {
            Some(value) => value,
            None if request.distributor_id.is_some() => CommissionSnapshot {
                l1_bps: 1000,
                l1_amount: ((request.pay_amount as i64 * 1000) / 10_000) as i32,
                l2_bps: 500,
                l2_amount: ((request.pay_amount as i64 * 500) / 10_000) as i32,
            },
            None => CommissionSnapshot::default(),
        };
        state
            .snapshot_effective
            .insert(request.idempotency_key.clone(), snapshot.clone());
        Ok(snapshot)
    }

    async fn reversal(&self, request: CommissionReversalRequest) -> Result<(), AppError> {
        let mut state = self.inner.lock().unwrap();
        state.reversal_calls.push(request.clone());
        state
            .reversal_effective
            .entry(request.idempotency_key.clone())
            .or_insert(request);
        Ok(())
    }
}

#[derive(Default)]
pub struct FakeDistributor {
    pub distributor_id: Mutex<Option<i64>>,
}

impl FakeDistributor {
    pub fn set(&self, value: Option<i64>) {
        *self.distributor_id.lock().unwrap() = value;
    }
}

#[async_trait]
impl DistributorResolver for FakeDistributor {
    async fn resolve_distributor(&self, _user_id: i64) -> Result<Option<i64>, AppError> {
        Ok(*self.distributor_id.lock().unwrap())
    }
}

#[derive(Default)]
pub struct FakeOrderAlert {
    pub after_sale_timeouts: Mutex<Vec<(String, String)>>,
    pub anomalies: Mutex<Vec<(String, Option<String>)>>,
}

impl FakeOrderAlert {
    pub fn after_sale_timeout_count(&self) -> usize {
        self.after_sale_timeouts.lock().unwrap().len()
    }

    pub fn anomaly_kinds(&self) -> Vec<String> {
        self.anomalies
            .lock()
            .unwrap()
            .iter()
            .map(|(kind, _)| kind.clone())
            .collect()
    }
}

#[async_trait]
impl OrderAlertGateway for FakeOrderAlert {
    async fn after_sale_timeout(
        &self,
        after_sale_no: &str,
        order_no: &str,
        _created_at: chrono::DateTime<chrono::Utc>,
    ) -> Result<(), AppError> {
        self.after_sale_timeouts
            .lock()
            .unwrap()
            .push((after_sale_no.to_string(), order_no.to_string()));
        Ok(())
    }

    async fn operation_anomaly(
        &self,
        kind: &str,
        order_no: Option<&str>,
        _detail: &serde_json::Value,
    ) -> Result<(), AppError> {
        self.anomalies
            .lock()
            .unwrap()
            .push((kind.to_string(), order_no.map(str::to_string)));
        Ok(())
    }
}

#[derive(Default)]
pub struct FakeDistributionAlert {
    pub failures: Mutex<Vec<(String, i64, String)>>,
}

impl FakeDistributionAlert {
    pub fn failures(&self) -> Vec<(String, i64, String)> {
        self.failures.lock().unwrap().clone()
    }
}

impl DistributionAlertGateway for FakeDistributionAlert {
    fn settlement_failed(&self, order_no: &str, ledger_id: i64, error: &str) {
        self.failures
            .lock()
            .unwrap()
            .push((order_no.to_string(), ledger_id, error.to_string()));
    }
}

pub fn default_coupon_card(id: i64) -> CouponCard {
    CouponCard {
        template_id: id,
        name: format!("测试券#{id}"),
        kind: "full_reduction".to_string(),
        amount: 500,
        threshold: 1000,
        valid_type: "fixed".to_string(),
        valid_from: Some(Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap()),
        valid_to: Some(Utc.with_ymd_and_hms(2027, 1, 1, 0, 0, 0).unwrap()),
        valid_days: None,
        status: "enabled".to_string(),
        state: "active".to_string(),
    }
}

#[derive(Default)]
pub struct FakeCoupon {
    pub active: Mutex<HashSet<i64>>,
    pub calls: Mutex<Vec<Vec<i64>>>,
    pub cards: Mutex<HashMap<i64, CouponCard>>,
}

impl FakeCoupon {
    pub fn new(active: &[i64]) -> Self {
        let cards: HashMap<i64, CouponCard> = active
            .iter()
            .map(|id| (*id, default_coupon_card(*id)))
            .collect();
        Self {
            active: Mutex::new(active.iter().copied().collect()),
            calls: Mutex::new(Vec::new()),
            cards: Mutex::new(cards),
        }
    }

    pub fn with_cards(cards: Vec<CouponCard>) -> Self {
        let active: HashSet<i64> = cards
            .iter()
            .filter(|card| card.status == "enabled")
            .map(|card| card.template_id)
            .collect();
        Self {
            active: Mutex::new(active),
            calls: Mutex::new(Vec::new()),
            cards: Mutex::new(
                cards
                    .into_iter()
                    .map(|card| (card.template_id, card))
                    .collect(),
            ),
        }
    }

    pub fn set_active(&self, active: &[i64]) {
        *self.active.lock().unwrap() = active.iter().copied().collect();
    }

    pub fn set_cards(&self, cards: Vec<CouponCard>) {
        *self.cards.lock().unwrap() = cards
            .into_iter()
            .map(|card| (card.template_id, card))
            .collect();
    }

    pub fn calls(&self) -> Vec<Vec<i64>> {
        self.calls.lock().unwrap().clone()
    }
}

#[async_trait]
impl CouponGateway for FakeCoupon {
    fn is_connected(&self) -> bool {
        true
    }

    async fn active_coupon_ids(
        &self,
        coupon_template_ids: &[i64],
    ) -> Result<HashSet<i64>, AppError> {
        self.calls
            .lock()
            .unwrap()
            .push(coupon_template_ids.to_vec());
        let active = self.active.lock().unwrap();
        Ok(coupon_template_ids
            .iter()
            .copied()
            .filter(|id| active.contains(id))
            .collect())
    }

    async fn coupon_cards(&self, coupon_template_ids: &[i64]) -> Result<Vec<CouponCard>, AppError> {
        let cards = self.cards.lock().unwrap();
        Ok(coupon_template_ids
            .iter()
            .filter_map(|id| cards.get(id).cloned())
            .collect())
    }
}

#[derive(Default)]
pub struct FakeAnalyticsAlert {
    pub batch_failed: Mutex<Vec<(NaiveDate, u32, String)>>,
    pub reconciliation: Mutex<Vec<(NaiveDate, i64, Value)>>,
}

impl FakeAnalyticsAlert {
    pub fn batch_failed_calls(&self) -> Vec<(NaiveDate, u32, String)> {
        self.batch_failed.lock().unwrap().clone()
    }

    pub fn reconciliation_calls(&self) -> Vec<(NaiveDate, i64, Value)> {
        self.reconciliation.lock().unwrap().clone()
    }
}

impl AnalyticsAlertGateway for FakeAnalyticsAlert {
    fn batch_failed(&self, stat_date: NaiveDate, attempts: u32, error: &str) {
        self.batch_failed
            .lock()
            .unwrap()
            .push((stat_date, attempts, error.to_string()));
    }

    fn reconciliation_alert(&self, stat_date: NaiveDate, max_diff_bps: i64, detail: &Value) {
        self.reconciliation
            .lock()
            .unwrap()
            .push((stat_date, max_diff_bps, detail.clone()));
    }
}

/// 可手动推进的测试时钟：用于 10 营销有效期 / 自然日切换边界测试。
pub struct MutableClock {
    now: Mutex<DateTime<Utc>>,
}

impl MutableClock {
    pub fn new(now: DateTime<Utc>) -> Self {
        Self {
            now: Mutex::new(now),
        }
    }

    pub fn set(&self, now: DateTime<Utc>) {
        *self.now.lock().unwrap() = now;
    }
}

impl Clock for MutableClock {
    fn now(&self) -> DateTime<Utc> {
        *self.now.lock().unwrap()
    }
}

pub struct TestEnv {
    pub router: Router,
    pub service: Arc<ProductService>,
    pub inventory: Arc<FakeInventory>,
    pub inventory_service: Arc<InventoryService>,
    pub asset_service: Arc<AssetService>,
    pub oss: Arc<FakeOss>,
    pub assets: Arc<FakeAssets>,
    pub notifications: Arc<FakeNotifications>,
    pub operation_log: Arc<FakeOperationLog>,
    pub users: Arc<UserService>,
    pub order: Arc<OrderService>,
    pub distribution: Arc<DistributionService>,
    pub decoration: Arc<DecorationService>,
    pub clock: Arc<dyn Clock>,
    pub distribution_alert: Arc<FakeDistributionAlert>,
    pub distribution_share: Arc<MockDistributionShareGateway>,
    pub payment_gateway: Arc<MockWechatPayGateway>,
    pub marketing: Arc<FakeMarketing>,
    pub marketing_service: Arc<MarketingService>,
    pub marketing_clock: Arc<MutableClock>,
    pub analytics: Arc<AnalyticsService>,
    pub analytics_cache: Arc<MemoryCache>,
    pub analytics_clock: Arc<MutableClock>,
    pub analytics_alerts: Arc<FakeAnalyticsAlert>,
    pub commission: Arc<FakeCommission>,
    pub distributor: Arc<FakeDistributor>,
    pub order_alert: Arc<FakeOrderAlert>,
    pub pool: PgPool,
    base_pool: PgPool,
    pub schema: String,
    pub tags: Arc<TagService>,
    pub tag_clock: Arc<MutableClock>,
    pub tag_coupon_refs: Arc<FakeCouponTagRefs>,
}

#[derive(Default)]
pub struct FakeCouponTagRefs {
    refs: Mutex<HashMap<i64, Vec<shop_domain::tag::TagCouponReference>>>,
}

impl FakeCouponTagRefs {
    pub fn set(&self, tag_id: i64, refs: Vec<shop_domain::tag::TagCouponReference>) {
        self.refs.lock().unwrap().insert(tag_id, refs);
    }
}

#[async_trait]
impl shop_domain::tag::CouponTagReferenceGateway for FakeCouponTagRefs {
    async fn referencing_templates(
        &self,
        tag_id: i64,
    ) -> Result<Vec<shop_domain::tag::TagCouponReference>, shop_domain::product::AppError> {
        Ok(self
            .refs
            .lock()
            .unwrap()
            .get(&tag_id)
            .cloned()
            .unwrap_or_default())
    }
}

impl TestEnv {
    pub async fn new() -> Option<Self> {
        Self::new_with_mode(false, false, false).await
    }

    /// 01 与 08 真实联调环境：ProductService 使用 SqlInventoryGateway 而非未联通桩/假网关。
    pub async fn new_with_real_inventory() -> Option<Self> {
        Self::new_with_mode(true, false, false).await
    }

    /// 01 与 05 真实联调环境：ProductService 使用 SqlAssetGateway 与真实素材表。
    pub async fn new_with_real_assets() -> Option<Self> {
        Self::new_with_mode(false, true, false).await
    }

    /// 01 / 05 / 08 使用真实 `SqlOperationLogGateway` 与真实库存/素材联调，用于断言成功日志元数据落库。
    pub async fn new_with_sql_logs() -> Option<Self> {
        Self::new_with_mode(true, true, true).await
    }

    async fn new_with_mode(
        use_real_inventory: bool,
        use_real_assets: bool,
        use_sql_logs: bool,
    ) -> Option<Self> {
        // 集成测试使用低开销 Argon2id 参数，生产默认 m=19456/t=2。
        std::env::set_var("PASSWORD_HASH_MEMORY_KIB", "4096");
        std::env::set_var("PASSWORD_HASH_ITERATIONS", "1");
        std::env::set_var("PASSWORD_HASH_PARALLELISM", "1");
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
            // 与生产默认 DATABASE_ACQUIRE_TIMEOUT_SECS=3 对齐，避免用 sqlx 默认 30s 掩盖连接池排队超时。
            .acquire_timeout(std::time::Duration::from_secs(3))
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
        let oss = Arc::new(FakeOss::new());
        let notifications = Arc::new(FakeNotifications::new(vec![ADMIN_USER]));
        let operation_log = Arc::new(FakeOperationLog::default());
        let core_operation_log: Arc<dyn OperationLogGateway> = if use_sql_logs {
            Arc::new(SqlOperationLogGateway::new(pool.clone()))
        } else {
            operation_log.clone()
        };
        let clock: Arc<dyn Clock> = Arc::new(FixedClock { now: fixed_now() });
        let inventory_service = Arc::new(InventoryService::new(
            pool.clone(),
            core_operation_log.clone(),
            clock.clone(),
        ));
        let asset_service = Arc::new(AssetService::new(
            pool.clone(),
            oss.clone(),
            core_operation_log.clone(),
            clock.clone(),
        ));
        let gateway: Arc<dyn InventoryGateway> = if use_real_inventory {
            Arc::new(SqlInventoryGateway::new(inventory_service.clone()))
        } else {
            inventory.clone()
        };
        let asset_gateway: Arc<dyn AssetGateway> = if use_real_assets {
            Arc::new(SqlAssetGateway::new(asset_service.clone()))
        } else {
            assets.clone()
        };
        let mut product_service = ProductService::new(
            pool.clone(),
            gateway,
            asset_gateway,
            notifications.clone(),
            core_operation_log.clone(),
            clock.clone(),
        );
        if use_real_inventory {
            product_service = product_service.with_realtime_inventory(inventory_service.clone());
        }
        if use_real_assets {
            product_service = product_service.with_realtime_assets(asset_service.clone());
        }
        let service = Arc::new(product_service);
        let users = Arc::new(UserService::new(
            pool.clone(),
            oss.clone(),
            Arc::new(MockWechatGateway::new()),
        ));
        let payment_gateway = Arc::new(MockWechatPayGateway::new());
        let marketing = Arc::new(FakeMarketing::default());
        let commission = Arc::new(FakeCommission::default());
        let distributor = Arc::new(FakeDistributor::default());
        let order_alert = Arc::new(FakeOrderAlert::default());
        let order_operation_log: Arc<dyn OperationLogGateway> =
            Arc::new(SqlOperationLogGateway::new(pool.clone()));
        let order = Arc::new(OrderService::new(OrderServiceDeps {
            pool: pool.clone(),
            operation_log: order_operation_log,
            clock: clock.clone(),
            inventory_service: inventory_service.clone(),
            marketing_internal: None,
            payment: payment_gateway.clone(),
            marketing: marketing.clone(),
            commission: commission.clone(),
            distributor: distributor.clone(),
            alert: order_alert.clone(),
        }));
        let distribution_alert = Arc::new(FakeDistributionAlert::default());
        let distribution_share = Arc::new(MockDistributionShareGateway::new());
        let distribution = Arc::new(DistributionService::new(DistributionServiceDeps {
            pool: pool.clone(),
            operation_log: Arc::new(SqlOperationLogGateway::new(pool.clone())),
            clock: clock.clone(),
            balance: Arc::new(UserBalanceGateway::new(users.clone())),
            share: distribution_share.clone(),
            alert: distribution_alert.clone(),
        }));
        let decoration = Arc::new(
            DecorationService::new(DecorationServiceDeps {
                pool: pool.clone(),
                assets: Arc::new(SqlAssetGateway::new(asset_service.clone())),
                coupons: Arc::new(shop_domain::decoration::UnconnectedCouponGateway),
                operation_log: Arc::new(SqlOperationLogGateway::new(pool.clone())),
                clock: clock.clone(),
                cache: Arc::new(NoopCache),
            })
            .with_asset_service(asset_service.clone()),
        );
        let marketing_clock = Arc::new(MutableClock::new(fixed_now()));
        let marketing_assets: Arc<dyn AssetGateway> = if use_real_assets {
            Arc::new(SqlAssetGateway::new(asset_service.clone()))
        } else {
            assets.clone()
        };
        let mut marketing_impl = MarketingService::new(MarketingServiceDeps {
            pool: pool.clone(),
            assets: marketing_assets,
            users: users.clone(),
            operation_log: Arc::new(SqlOperationLogGateway::new(pool.clone())),
            clock: marketing_clock.clone(),
        });
        if use_real_assets {
            marketing_impl = marketing_impl.with_realtime_assets(asset_service.clone());
        }
        let marketing_service = Arc::new(marketing_impl);
        let analytics_clock = Arc::new(MutableClock::new(fixed_now()));
        let analytics_cache = Arc::new(MemoryCache::new());
        let analytics_alerts = Arc::new(FakeAnalyticsAlert::default());
        let analytics = Arc::new(AnalyticsService::new(AnalyticsServiceDeps {
            pool: pool.clone(),
            operation_log: Arc::new(SqlOperationLogGateway::new(pool.clone())),
            clock: analytics_clock.clone(),
            cache: analytics_cache.clone(),
            alert: analytics_alerts.clone(),
            cal_version: CAL_VERSION.to_string(),
            query_timeout_ms: QUERY_TIMEOUT_MS,
            export_signing_secret: "test-analytics-export-secret".to_string(),
        }));
        let tag_clock = Arc::new(MutableClock::new(fixed_now()));
        let tag_coupon_refs = Arc::new(FakeCouponTagRefs::default());
        let tags = Arc::new(TagService::new(TagServiceDeps {
            pool: pool.clone(),
            clock: tag_clock.clone(),
            coupon_refs: tag_coupon_refs.clone(),
        }));
        let router = build_router(
            AppState::new_with_services(
                service.clone(),
                inventory_service.clone(),
                asset_service.clone(),
            )
            .with_service_token(Some(SERVICE_TOKEN.to_string()))
            .with_user_service(users.clone())
            .with_order_service(order.clone())
            .with_distribution_service(distribution.clone())
            .with_decoration_service(decoration.clone())
            .with_marketing_service(marketing_service.clone())
            .with_analytics_service(analytics.clone())
            .with_tag_service(tags.clone()),
        );
        Some(Self {
            router,
            service,
            inventory,
            inventory_service,
            asset_service,
            oss,
            assets,
            notifications,
            operation_log,
            users,
            order,
            distribution,
            decoration,
            clock,
            distribution_alert,
            distribution_share,
            payment_gateway,
            marketing,
            marketing_service,
            marketing_clock,
            analytics,
            analytics_cache,
            analytics_clock,
            analytics_alerts,
            commission,
            distributor,
            order_alert,
            pool,
            base_pool,
            schema,
            tags,
            tag_clock,
            tag_coupon_refs,
        })
    }

    /// 重建装修服务依赖（缓存与 10 优惠券替身）并刷新路由。
    pub fn set_decoration_deps(
        &mut self,
        cache: Arc<dyn DecorationCache>,
        coupons: Arc<dyn CouponGateway>,
    ) {
        let decoration = Arc::new(
            DecorationService::new(DecorationServiceDeps {
                pool: self.pool.clone(),
                assets: Arc::new(SqlAssetGateway::new(self.asset_service.clone())),
                coupons,
                operation_log: Arc::new(SqlOperationLogGateway::new(self.pool.clone())),
                clock: self.clock.clone(),
                cache,
            })
            .with_asset_service(self.asset_service.clone()),
        );
        let state = AppState::new_with_services(
            self.service.clone(),
            self.inventory_service.clone(),
            self.asset_service.clone(),
        )
        .with_service_token(Some(SERVICE_TOKEN.to_string()))
        .with_user_service(self.users.clone())
        .with_order_service(self.order.clone())
        .with_distribution_service(self.distribution.clone())
        .with_decoration_service(decoration.clone())
        .with_marketing_service(self.marketing_service.clone())
        .with_analytics_service(self.analytics.clone())
        .with_tag_service(self.tags.clone());
        self.decoration = decoration;
        self.router = build_router(state);
    }

    /// 注入共享内存装修缓存（验证 H1/缩略图出口映射不污染缓存原值）。
    pub fn set_memory_decoration_cache(&mut self) -> Arc<MemoryCache> {
        let cache = Arc::new(MemoryCache::new());
        self.set_decoration_deps(
            cache.clone(),
            Arc::new(shop_domain::decoration::UnconnectedCouponGateway),
        );
        cache
    }

    /// 基于当前服务与共享装修缓存构造指定图片 URL 策略的路由（不改写数据库与环境变量）。
    pub fn router_with_image_url_policy(
        &self,
        policy: shop_infra::image_url::ImageUrlPolicy,
    ) -> Router {
        let state = AppState::new_with_services(
            self.service.clone(),
            self.inventory_service.clone(),
            self.asset_service.clone(),
        )
        .with_service_token(Some(SERVICE_TOKEN.to_string()))
        .with_user_service(self.users.clone())
        .with_order_service(self.order.clone())
        .with_distribution_service(self.distribution.clone())
        .with_decoration_service(self.decoration.clone())
        .with_marketing_service(self.marketing_service.clone())
        .with_analytics_service(self.analytics.clone())
        .with_tag_service(self.tags.clone())
        .with_image_url_policy(policy);
        build_router(state)
    }

    /// 重建分析服务查询超时（用于 8 秒超时降级断言，可注入 0ms）。
    pub fn set_analytics_timeout(&mut self, timeout_ms: u64) {
        self.rebuild_analytics(CAL_VERSION.to_string(), timeout_ms);
    }

    /// 重建分析服务口径版本（用于口径升级历史数据不重算断言）。
    pub fn set_analytics_cal_version(&mut self, cal_version: &str) {
        self.rebuild_analytics(cal_version.to_string(), QUERY_TIMEOUT_MS);
    }

    fn rebuild_analytics(&mut self, cal_version: String, timeout_ms: u64) {
        let analytics = Arc::new(AnalyticsService::new(AnalyticsServiceDeps {
            pool: self.pool.clone(),
            operation_log: Arc::new(SqlOperationLogGateway::new(self.pool.clone())),
            clock: self.analytics_clock.clone(),
            cache: self.analytics_cache.clone(),
            alert: self.analytics_alerts.clone(),
            cal_version,
            query_timeout_ms: timeout_ms,
            export_signing_secret: "test-analytics-export-secret".to_string(),
        }));
        let state = AppState::new_with_services(
            self.service.clone(),
            self.inventory_service.clone(),
            self.asset_service.clone(),
        )
        .with_service_token(Some(SERVICE_TOKEN.to_string()))
        .with_user_service(self.users.clone())
        .with_order_service(self.order.clone())
        .with_distribution_service(self.distribution.clone())
        .with_decoration_service(self.decoration.clone())
        .with_marketing_service(self.marketing_service.clone())
        .with_analytics_service(analytics.clone())
        .with_tag_service(self.tags.clone());
        self.analytics = analytics;
        self.router = build_router(state);
    }

    /// 重建营销服务依赖（可替换素材网关 / 时钟）并刷新路由。
    pub fn set_marketing_deps(&mut self, assets: Arc<dyn AssetGateway>, clock: Arc<dyn Clock>) {
        let marketing_service = Arc::new(MarketingService::new(MarketingServiceDeps {
            pool: self.pool.clone(),
            assets,
            users: self.users.clone(),
            operation_log: Arc::new(SqlOperationLogGateway::new(self.pool.clone())),
            clock,
        }));
        let state = AppState::new_with_services(
            self.service.clone(),
            self.inventory_service.clone(),
            self.asset_service.clone(),
        )
        .with_service_token(Some(SERVICE_TOKEN.to_string()))
        .with_user_service(self.users.clone())
        .with_order_service(self.order.clone())
        .with_distribution_service(self.distribution.clone())
        .with_decoration_service(self.decoration.clone())
        .with_marketing_service(marketing_service.clone())
        .with_analytics_service(self.analytics.clone())
        .with_tag_service(self.tags.clone());
        self.marketing_service = marketing_service;
        self.router = build_router(state);
    }

    /// 为测试身份惰性创建角色、子账号与会话，并返回真实会话令牌（不再使用伪造请求头）。
    pub async fn auth_token(&self, operator_id: i64, permissions: &str) -> String {
        let mut is_super = false;
        let mut codes: Vec<String> = Vec::new();
        for raw in permissions.split(',') {
            let code = raw.trim();
            if code.is_empty() {
                continue;
            }
            if code == ASSET_SUPER_ADMIN {
                is_super = true;
            } else {
                codes.push(code.to_string());
            }
        }
        let schema_hash = sha256_hex(&self.schema);
        let role_code = format!("test_role_{operator_id}");
        let role_name = format!("测试角色{operator_id}_{}", &schema_hash[..6]);
        let user_name = format!("测试账号{operator_id}");
        let phone_hash = sha256_hex(&format!("test-phone-{}-{}", self.schema, operator_id));
        let token = format!(
            "test-token-{}-{}-{}",
            self.schema,
            operator_id,
            &sha256_hex(permissions)[..12]
        );
        let token_hash = hash_token(&token);
        let mut tx = self.pool.begin().await.expect("begin auth tx");
        sqlx::query(
            "INSERT INTO role (code, name, description, is_preset, is_system) \
             VALUES ($1, $2, 'test', 0, 0) \
             ON CONFLICT DO NOTHING",
        )
        .bind(&role_code)
        .bind(&role_name)
        .execute(&mut *tx)
        .await
        .expect("insert test role");
        let role_id: i64 = sqlx::query_scalar("SELECT id FROM role WHERE code = $1 FOR UPDATE")
            .bind(&role_code)
            .fetch_one(&mut *tx)
            .await
            .expect("select test role");
        sqlx::query("DELETE FROM role_permission WHERE role_id = $1")
            .bind(role_id)
            .execute(&mut *tx)
            .await
            .expect("clear test role permissions");
        if !codes.is_empty() {
            sqlx::query(
                "INSERT INTO role_permission (role_id, permission_id) \
                 SELECT $1, id FROM permission WHERE code = ANY($2) \
                  AND (type <> 'menu' OR code = 'platform:read') \
                 ON CONFLICT DO NOTHING",
            )
            .bind(role_id)
            .bind(&codes)
            .execute(&mut *tx)
            .await
            .expect("insert test role permissions");
        }
        if is_super {
            sqlx::query("UPDATE admin_user SET is_super = 0 WHERE is_super = 1 AND id <> $1")
                .bind(operator_id)
                .execute(&mut *tx)
                .await
                .expect("clear previous super");
        }
        let is_super_value: i16 = if is_super { 1 } else { 0 };
        sqlx::query(
            "INSERT INTO admin_user \
             (id, name, phone_cipher, phone_hash, phone_masked, password_hash, role_id, is_super, \
              status, must_change_password, failed_count, created_by) \
             VALUES ($1, $2, 'test', $3, '138****0000', 'test', $4, $5, 1, 0, 0, 1) \
             ON CONFLICT (id) DO UPDATE SET role_id = EXCLUDED.role_id, is_super = EXCLUDED.is_super, \
              status = 1, must_change_password = 0, failed_count = 0, locked_until = NULL, \
              updated_at = now()",
        )
        .bind(operator_id)
        .bind(&user_name)
        .bind(&phone_hash)
        .bind(role_id)
        .bind(is_super_value)
        .execute(&mut *tx)
        .await
        .expect("upsert test admin_user");
        sqlx::query(
            "SELECT setval(pg_get_serial_sequence('admin_user', 'id'), \
             GREATEST((SELECT COALESCE(MAX(id), 1) FROM admin_user), 10000))",
        )
        .execute(&mut *tx)
        .await
        .expect("bump admin_user sequence");
        sqlx::query(
            "INSERT INTO admin_session \
             (admin_user_id, token_hash, issued_at, expires_at, last_seen_at, revoked_at, ip, user_agent) \
             VALUES ($1, $2, now(), now() + interval '8 hours', now(), NULL, '127.0.0.1', 'test-agent') \
             ON CONFLICT (token_hash) DO UPDATE SET revoked_at = NULL, \
              expires_at = EXCLUDED.expires_at, last_seen_at = now()",
        )
        .bind(operator_id)
        .bind(&token_hash)
        .execute(&mut *tx)
        .await
        .expect("upsert test session");
        tx.commit().await.expect("commit auth tx");
        token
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

pub async fn request_on(
    env: &TestEnv,
    router: &Router,
    method: Method,
    uri: &str,
    operator: Option<(i64, &str)>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some((operator_id, permissions)) = operator {
        let token = env.auth_token(operator_id, permissions).await;
        builder = builder.header("authorization", format!("Bearer {token}"));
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

pub async fn request(
    env: &TestEnv,
    method: Method,
    uri: &str,
    operator: Option<(i64, &str)>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    request_on(env, &env.router, method, uri, operator, body).await
}

/// 使用服务凭证调用内部接口（不携带用户会话）。
pub async fn internal_request(
    env: &TestEnv,
    method: Method,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        builder = builder.header("x-service-token", token);
    }
    let request = if let Some(body) = body {
        builder
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_vec(&body).unwrap()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };
    let response = env.router.clone().oneshot(request).await.unwrap();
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
    request(env, Method::GET, uri, Some((OPERATOR, "")), None).await
}

pub async fn admin_write(
    env: &TestEnv,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    request(env, method, uri, Some((OPERATOR, WRITE)), body).await
}

pub async fn admin_schedule(
    env: &TestEnv,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    request(env, method, uri, Some((OPERATOR, SCHEDULE)), body).await
}

pub async fn mp_get(env: &TestEnv, uri: &str) -> (StatusCode, Value) {
    request(env, Method::GET, uri, None, None).await
}

pub async fn inv_request(
    env: &TestEnv,
    method: Method,
    uri: &str,
    permissions: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    request(env, method, uri, Some((INV_OPERATOR, permissions)), body).await
}

pub async fn inv_read(env: &TestEnv, uri: &str) -> (StatusCode, Value) {
    inv_request(env, Method::GET, uri, INV_READ, None).await
}

pub async fn inv_internal(env: &TestEnv, uri: &str, body: Value) -> (StatusCode, Value) {
    internal_request(env, Method::POST, uri, Some(SERVICE_TOKEN), Some(body)).await
}

pub async fn asset_internal_request(
    env: &TestEnv,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    internal_request(env, method, uri, Some(SERVICE_TOKEN), body).await
}

pub async fn request_with_headers(
    env: &TestEnv,
    method: Method,
    uri: &str,
    headers: &[(&str, String)],
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        builder = builder.header(*name, value);
    }
    let request = if let Some(body) = body {
        builder
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_vec(&body).unwrap()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };
    let response = env.router.clone().oneshot(request).await.unwrap();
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

pub async fn asset_request_as(
    env: &TestEnv,
    operator_id: i64,
    permissions: &str,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    request(env, method, uri, Some((operator_id, permissions)), body).await
}

pub async fn asset_request(
    env: &TestEnv,
    method: Method,
    uri: &str,
    permissions: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    asset_request_as(env, ASSET_OPERATOR, permissions, method, uri, body).await
}

pub async fn asset_read(env: &TestEnv, uri: &str) -> (StatusCode, Value) {
    asset_request(env, Method::GET, uri, ASSET_READ, None).await
}

pub fn jpeg_image(size: usize, width: u32, height: u32) -> Vec<u8> {
    jpeg_image_bytes(size, width, height, None)
}

/// 带 EXIF Orientation 的 JPEG：原始 SOF 宽高为 width×height，浏览器按 orientation 旋转显示。
pub fn jpeg_image_with_exif(size: usize, width: u32, height: u32, orientation: u16) -> Vec<u8> {
    jpeg_image_bytes(size, width, height, Some(orientation))
}

fn jpeg_image_bytes(size: usize, width: u32, height: u32, orientation: Option<u16>) -> Vec<u8> {
    let mut header = vec![0xFF, 0xD8];
    if let Some(orientation) = orientation {
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"MM");
        tiff.extend_from_slice(&42u16.to_be_bytes());
        tiff.extend_from_slice(&8u32.to_be_bytes());
        tiff.extend_from_slice(&1u16.to_be_bytes());
        tiff.extend_from_slice(&0x0112u16.to_be_bytes());
        tiff.extend_from_slice(&3u16.to_be_bytes());
        tiff.extend_from_slice(&1u32.to_be_bytes());
        tiff.extend_from_slice(&orientation.to_be_bytes());
        tiff.extend_from_slice(&[0, 0]);
        tiff.extend_from_slice(&0u32.to_be_bytes());
        header.extend_from_slice(&[0xFF, 0xE1]);
        header.extend_from_slice(&((tiff.len() + 2 + 6) as u16).to_be_bytes());
        header.extend_from_slice(b"Exif\0\0");
        header.extend_from_slice(&tiff);
    }
    header.extend_from_slice(&[0xFF, 0xE0, 0x00, 0x10]);
    header.extend_from_slice(b"JFIF\0");
    header.extend_from_slice(&[0x01, 0x01, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00]);
    header.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x11, 0x08]);
    header.extend_from_slice(&(height as u16).to_be_bytes());
    header.extend_from_slice(&(width as u16).to_be_bytes());
    header.extend_from_slice(&[0x03, 0x01, 0x22, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11, 0x01]);
    let mut bytes = vec![0x11u8; size.max(header.len())];
    bytes[..header.len()].copy_from_slice(&header);
    bytes
}

pub fn png_image(size: usize, width: u32, height: u32) -> Vec<u8> {
    let magic = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
    let mut bytes = vec![0x22u8; size.max(33)];
    bytes[..8].copy_from_slice(&magic);
    bytes[8..12].copy_from_slice(&13u32.to_be_bytes());
    bytes[12..16].copy_from_slice(b"IHDR");
    bytes[16..20].copy_from_slice(&width.to_be_bytes());
    bytes[20..24].copy_from_slice(&height.to_be_bytes());
    bytes[24] = 8;
    bytes[25] = 2;
    bytes
}

pub fn webp_image(size: usize, width: u32, height: u32) -> Vec<u8> {
    let mut bytes = vec![0x33u8; size.max(30)];
    let riff_size = (bytes.len() - 8) as u32;
    bytes[..4].copy_from_slice(b"RIFF");
    bytes[4..8].copy_from_slice(&riff_size.to_le_bytes());
    bytes[8..12].copy_from_slice(b"WEBP");
    bytes[12..16].copy_from_slice(b"VP8X");
    bytes[16..20].copy_from_slice(&10u32.to_le_bytes());
    let width = width - 1;
    let height = height - 1;
    bytes[24..27].copy_from_slice(&[width as u8, (width >> 8) as u8, (width >> 16) as u8]);
    bytes[27..30].copy_from_slice(&[height as u8, (height >> 8) as u8, (height >> 16) as u8]);
    bytes
}

pub fn gif_bytes(size: usize) -> Vec<u8> {
    let mut bytes = vec![0x44u8; size.max(6)];
    bytes[..6].copy_from_slice(b"GIF89a");
    bytes
}

#[allow(clippy::too_many_arguments)]
pub async fn upload_asset_with_operator(
    env: &TestEnv,
    operator_id: i64,
    permissions: &str,
    filename: &str,
    content: Vec<u8>,
    content_type: &str,
    width: u32,
    height: u32,
    group_id: Option<i64>,
    name: Option<&str>,
    idempotency_key: Option<&str>,
) -> (StatusCode, Value) {
    let mut ticket_body = json!({
        "filename": filename,
        "size_bytes": content.len(),
        "mime": content_type
    });
    if let Some(key) = idempotency_key {
        ticket_body["idempotency_key"] = json!(key);
    }
    let (status, ticket) = asset_request_as(
        env,
        operator_id,
        permissions,
        Method::POST,
        "/admin/assets/upload-ticket",
        Some(ticket_body),
    )
    .await;
    if status != StatusCode::OK {
        return (status, ticket);
    }
    let object_key = ticket["object_key"].as_str().unwrap().to_string();
    let key = ticket["idempotency_key"].as_str().unwrap().to_string();
    env.oss.put_object(&object_key, content_type, content);
    let complete = json!({
        "object_key": object_key,
        "name": name.unwrap_or(filename),
        "group_id": group_id,
        "width": width,
        "height": height,
        "idempotency_key": key
    });
    asset_request_as(
        env,
        operator_id,
        permissions,
        Method::POST,
        "/admin/assets",
        Some(complete),
    )
    .await
}

pub async fn upload_asset_ok(
    env: &TestEnv,
    filename: &str,
    content: Vec<u8>,
    content_type: &str,
    width: u32,
    height: u32,
    group_id: Option<i64>,
) -> i64 {
    let (status, body) = upload_asset_with_operator(
        env,
        ASSET_OPERATOR,
        ASSET_ALL,
        filename,
        content,
        content_type,
        width,
        height,
        group_id,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "upload asset failed: {body}");
    body["id"].as_i64().unwrap()
}

pub async fn create_asset_group(env: &TestEnv, name: &str) -> i64 {
    let (status, body) = asset_request(
        env,
        Method::POST,
        "/admin/assets/groups",
        ASSET_ALL,
        Some(json!({ "name": name })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create asset group failed: {body}");
    body["id"].as_i64().unwrap()
}

pub async fn register_asset_reference(
    env: &TestEnv,
    asset_id: i64,
    module: &str,
    target_type: &str,
    target_id: i64,
    target_no: Option<&str>,
    field: &str,
) -> (StatusCode, Value) {
    asset_internal_request(
        env,
        Method::POST,
        "/internal/assets/references",
        Some(json!({
            "asset_id": asset_id,
            "module": module,
            "target_type": target_type,
            "target_id": target_id,
            "target_no": target_no,
            "field": field
        })),
    )
    .await
}

pub fn unique_nonce() -> String {
    let nanos = chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0);
    format!(
        "n{}{}",
        nanos,
        TEST_NONCE_SEQ.fetch_add(1, Ordering::SeqCst)
    )
}

/// 通过 02 真实 C 端登录接口创建/登录小程序用户，返回 (token, user_id)。
pub async fn mp_login_user(env: &TestEnv, openid: &str, phone: &str) -> (String, i64) {
    let nonce = unique_nonce();
    let code = format!(
        "mock-login:{}:{}:{}",
        chrono::Utc::now().timestamp(),
        openid,
        nonce
    );
    let phone_code = format!(
        "mock-phone:{}:{}:{}",
        chrono::Utc::now().timestamp(),
        phone,
        nonce
    );
    let body = json!({
        "code": code,
        "phone_code": phone_code,
        "agreed_terms": true,
        "agreed_privacy": true,
        "agreement_version": "v1"
    });
    let (status, response) = request(env, Method::POST, "/mp/auth/login", None, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "mp login failed: {response}");
    assert_eq!(response["status"], "authenticated", "{response}");
    let token = response["token"].as_str().expect("token").to_string();
    let user_id: i64 = sqlx::query_scalar("SELECT id FROM \"user\" WHERE phone_hash = $1")
        .bind(hash_phone(phone))
        .fetch_one(&env.pool)
        .await
        .expect("find mp user by phone hash");
    (token, user_id)
}

pub async fn mp_authed(
    env: &TestEnv,
    method: Method,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let headers = [("authorization", format!("Bearer {token}"))];
    request_with_headers(env, method, uri, &headers, body).await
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
