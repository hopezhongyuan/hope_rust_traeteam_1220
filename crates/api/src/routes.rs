use axum::routing::{get, patch, post};
use axum::{Json, Router};

use crate::product::{admin, mp};
use crate::state::AppState;

async fn healthz() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "status": "ok" }))
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route(
            "/admin/categories",
            get(admin::list_categories).post(admin::create_category),
        )
        .route(
            "/admin/categories/{id}",
            patch(admin::update_category).delete(admin::delete_category),
        )
        .route("/admin/categories/{id}/move", post(admin::move_category))
        .route(
            "/admin/products",
            get(admin::list_products).post(admin::create_product),
        )
        .route(
            "/admin/products/spu-code/generate",
            post(admin::generate_spu_code),
        )
        .route(
            "/admin/products/{id}",
            get(admin::get_product)
                .patch(admin::update_product)
                .delete(admin::delete_product),
        )
        .route("/admin/products/{id}/publish", post(admin::publish_product))
        .route(
            "/admin/products/{id}/off-sale",
            post(admin::off_sale_product),
        )
        .route(
            "/admin/products/{id}/schedule",
            post(admin::set_schedule).delete(admin::cancel_schedule),
        )
        .route(
            "/admin/products/{id}/skus/generate-codes",
            post(admin::generate_sku_codes),
        )
        .route("/mp/categories", get(mp::list_categories))
        .route("/mp/products", get(mp::list_products))
        .route("/mp/products/{id}", get(mp::get_product))
        .with_state(state)
}
