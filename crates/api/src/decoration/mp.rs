//! 06 装修模块小程序取数与条款同意接口。

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use shop_domain::decoration::*;

use crate::auth::{bearer_token, request_meta, MpUser};
use crate::error::ApiError;
use crate::image_urls::{map_json, mp_gray_subject};
use crate::state::AppState;
use shop_infra::image_url::ImageUrlPolicy;

pub async fn get_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<MpPageResponse>, ApiError> {
    let subject = mp_gray_subject(&state, &headers, None).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state.decoration.mp_get_page(&id).await?,
        ImageUrlPolicy::map_mp_page,
    ))
}

pub async fn get_nav(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<MpNavResponse>, ApiError> {
    let subject = mp_gray_subject(&state, &headers, None).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state.decoration.mp_get_nav().await?,
        ImageUrlPolicy::map_mp_nav,
    ))
}

pub async fn get_theme(State(state): State<AppState>) -> Result<Json<MpThemeResponse>, ApiError> {
    Ok(Json(state.decoration.mp_get_theme().await?))
}

pub async fn get_shop(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<MpShopResponse>, ApiError> {
    let subject = mp_gray_subject(&state, &headers, None).await;
    Ok(map_json(
        &state.image_urls,
        Some(subject.as_str()),
        state.decoration.mp_get_shop().await?,
        ImageUrlPolicy::map_mp_shop,
    ))
}

pub async fn get_terms_current(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(_query): Query<TermsCurrentQuery>,
) -> Result<Json<TermsCurrentResponse>, ApiError> {
    let user_id = match bearer_token(&headers) {
        Some(token) => Some(state.users.authenticate_session(&token).await?.user_id),
        None => None,
    };
    Ok(Json(state.decoration.mp_get_terms_current(user_id).await?))
}

pub async fn submit_consent(
    State(state): State<AppState>,
    user: MpUser,
    headers: HeaderMap,
    Json(req): Json<ConsentRequest>,
) -> Result<Json<ConsentResponse>, ApiError> {
    let meta = request_meta(&headers);
    Ok(Json(
        state
            .decoration
            .mp_consent(user.user_id, &meta, req)
            .await?,
    ))
}

/// §43.3 公开品牌：`GET /api/brand` 匿名可读，限流先于缓存与 DB，仅返回 configured/name/logo_url。
pub async fn get_public_brand(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> axum::response::Response {
    use axum::http::{header, HeaderValue};
    use axum::response::IntoResponse;
    use serde_json::json;
    use shop_domain::product::{AppError, ErrorKind};

    use crate::image_urls::gray_subject;
    use crate::state::{BRAND_RATE_LIMIT, BRAND_RATE_WINDOW_SECS};

    let ip = request_meta(&headers)
        .ip
        .unwrap_or_else(|| "unknown".to_string());
    if !state
        .brand_rate_limiter
        .check(&ip, std::time::Instant::now())
    {
        let err = AppError::new(
            ErrorKind::TooManyRequests,
            "BRAND_RATE_LIMITED",
            "请求过于频繁，请稍后重试",
        )
        .with_details(json!({
            "limit": BRAND_RATE_LIMIT,
            "window_secs": BRAND_RATE_WINDOW_SECS,
        }));
        let mut resp = ApiError::from(err).into_response();
        let h = resp.headers_mut();
        h.insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        return resp;
    }

    match state.decoration.get_public_brand().await {
        Ok(brand) => {
            let subject = gray_subject(&headers, None, None);
            let mut resp = map_json(
                &state.image_urls,
                subject.as_deref(),
                brand,
                ImageUrlPolicy::map_brand,
            )
            .into_response();
            resp.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=60"),
            );
            resp
        }
        Err(err) => {
            let mut resp = ApiError::from(err).into_response();
            resp.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            resp
        }
    }
}
