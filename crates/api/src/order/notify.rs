use axum::body::Bytes;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::Json;
use shop_domain::order::*;
use shop_domain::product::AppError;

use crate::error::ApiError;
use crate::state::AppState;

fn header_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// 微信支付结果通知（公开回调，以官方协议签名验签 + AES-256-GCM 解密为准）。
pub async fn wechat_notify(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<PaymentNotifyResponse>, ApiError> {
    let raw_body = String::from_utf8(body.to_vec()).map_err(|_| {
        ApiError(AppError::bad_request(
            "PAYMENT_NOTIFY_INVALID",
            "回调报文不是合法 UTF-8",
        ))
    })?;
    let notify_headers = PaymentNotifyHeaders {
        timestamp: header_value(&headers, "wechatpay-timestamp"),
        nonce: header_value(&headers, "wechatpay-nonce"),
        signature: header_value(&headers, "wechatpay-signature"),
        serial: header_value(&headers, "wechatpay-serial"),
    };
    Ok(Json(
        state
            .order
            .handle_payment_notify(notify_headers, &raw_body)
            .await?,
    ))
}
