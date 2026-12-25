use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};
use shop_domain::order::{
    CommissionReversalRequest, CommissionSnapshot, CommissionSnapshotRequest,
};

use crate::auth::ServiceAuth;
use crate::error::ApiError;
use crate::state::AppState;

/// 03 支付成功调用：计算两级佣金并回写快照（03 不自行计算）。
pub async fn snapshot(
    State(state): State<AppState>,
    _auth: ServiceAuth,
    Json(req): Json<CommissionSnapshotRequest>,
) -> Result<Json<CommissionSnapshot>, ApiError> {
    Ok(Json(state.distribution.snapshot_commission(req).await?))
}

/// 03 退款完成调用：按比例回冲，幂等。
pub async fn reversal(
    State(state): State<AppState>,
    _auth: ServiceAuth,
    Json(req): Json<CommissionReversalRequest>,
) -> Result<Json<Value>, ApiError> {
    state.distribution.reversal_commission(req).await?;
    Ok(Json(json!({ "ok": true })))
}
