use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use shop_domain::order::*;
use shop_domain::product::{AppError, ErrorKind};

use crate::state::AppState;

fn header_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// 清理对外/日志展示的错误原因：剔除控制字符、避免日志注入，最长 200 字符；不含密钥与报文。
fn sanitize_reason(raw: &str) -> String {
    raw.chars()
        .filter(|ch| !ch.is_control())
        .take(200)
        .collect::<String>()
}

fn notify_error_status(kind: ErrorKind) -> StatusCode {
    match kind {
        ErrorKind::BadRequest => StatusCode::BAD_REQUEST,
        ErrorKind::Unauthorized => StatusCode::UNAUTHORIZED,
        ErrorKind::Forbidden => StatusCode::FORBIDDEN,
        ErrorKind::NotFound => StatusCode::NOT_FOUND,
        ErrorKind::Conflict => StatusCode::CONFLICT,
        ErrorKind::PayloadTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
        ErrorKind::Gone => StatusCode::GONE,
        ErrorKind::UnsupportedMediaType => StatusCode::UNSUPPORTED_MEDIA_TYPE,
        ErrorKind::TooManyRequests => StatusCode::TOO_MANY_REQUESTS,
        ErrorKind::Locked => StatusCode::LOCKED,
        ErrorKind::ServiceUnavailable => StatusCode::SERVICE_UNAVAILABLE,
        // 任何内部异常一律转为 503 而非 500：微信按非 200 规范重试，绝不触发网关/平台 500。
        ErrorKind::Internal => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(status: StatusCode, err_code: &str, message: &str, retryable: bool) -> Response {
    (
        status,
        Json(json!({
            "code": err_code,
            "message": message,
            "result": "fail",
            "retryable": retryable,
        })),
    )
        .into_response()
}

/// 微信支付结果通知（公开回调，以官方协议签名验签 + AES-256-GCM 解密为准）。
///
/// 微信规范：
/// - 处理成功（含幂等命中）：HTTP 200，Body 含 `"code":"SUCCESS","message":"成功"` 及既有 `result`/`order_status` 字段；
/// - 处理异常：绝不返回 500；永久错误返回 4xx（400/401/403/404/409 等），内部/DB/超时/panic 等可重试异常返回 503，
///   Body 含 `"code"`、`"message"`、`"result":"fail"`、`"retryable"`，微信按非 2xx 规范重试，改单逻辑本身幂等。
/// - 日志仅记录错误码、清理后的原因、平台证书序列号（公开信息）、签名是否存在与报文字节长度；
///   绝不打印签名值、密钥、PEM 或完整回调报文（含 ciphertext）。
pub async fn wechat_notify(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let notify_headers = PaymentNotifyHeaders {
        timestamp: header_value(&headers, "wechatpay-timestamp"),
        nonce: header_value(&headers, "wechatpay-nonce"),
        signature: header_value(&headers, "wechatpay-signature"),
        serial: header_value(&headers, "wechatpay-serial"),
    };
    let serial_log = notify_headers.serial.clone().unwrap_or_default();
    let has_signature = notify_headers.signature.is_some();
    let body_len = body.len();

    // 放到独立任务中执行：即使处理链路 panic，JoinError 也会被捕获并映射为 503，不会泄露 500 或裸断连。
    let task = tokio::spawn(async move {
        let raw_body = String::from_utf8(body.to_vec()).map_err(|_| {
            AppError::bad_request("PAYMENT_NOTIFY_INVALID", "回调报文不是合法 UTF-8")
        })?;
        state
            .order
            .handle_payment_notify(notify_headers, &raw_body)
            .await
    });

    match task.await {
        Ok(Ok(notify_response)) => {
            tracing::info!(
                order_no = %notify_response.order_no.as_deref().unwrap_or(""),
                result = %notify_response.result,
                order_status = %notify_response.order_status.as_deref().unwrap_or(""),
                "wechat payment notify handled"
            );
            let mut payload: Value = serde_json::to_value(&notify_response)
                .unwrap_or_else(|_| json!({ "result": notify_response.result }));
            if let Some(map) = payload.as_object_mut() {
                map.insert("code".to_string(), Value::String("SUCCESS".to_string()));
                map.insert("message".to_string(), Value::String("成功".to_string()));
            }
            (StatusCode::OK, Json(payload)).into_response()
        }
        Ok(Err(err)) => {
            let status = notify_error_status(err.kind);
            let retryable = status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error();
            let safe_message = sanitize_reason(&err.message);
            if status.is_server_error() {
                tracing::error!(
                    code = %err.code,
                    status = status.as_u16(),
                    reason = %safe_message,
                    serial = %serial_log,
                    has_signature,
                    body_len,
                    retryable,
                    "wechat payment notify failed (sanitized)"
                );
            } else {
                tracing::warn!(
                    code = %err.code,
                    status = status.as_u16(),
                    reason = %safe_message,
                    serial = %serial_log,
                    has_signature,
                    body_len,
                    retryable,
                    "wechat payment notify rejected (sanitized)"
                );
            }
            error_response(status, &err.code, &safe_message, retryable)
        }
        Err(join_err) => {
            tracing::error!(
                panicked = join_err.is_panic(),
                serial = %serial_log,
                has_signature,
                body_len,
                "wechat payment notify worker failed before completing (sanitized)"
            );
            error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "PAYMENT_NOTIFY_INTERNAL",
                "支付回调处理异常，请稍后重试",
                true,
            )
        }
    }
}
