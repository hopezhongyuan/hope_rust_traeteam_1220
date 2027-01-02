use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};

use crate::analytics;
use crate::asset::{admin as asset_admin, internal as asset_internal};
use crate::cart;
use crate::decoration::{admin as deco_admin, internal as deco_internal, mp as deco_mp};
use crate::distribution::{admin as dist_admin, internal as dist_internal, mp as dist_mp};
use crate::inventory::{admin as inventory_admin, internal as inventory_internal};
use crate::marketing::{admin as mkt_admin, internal as mkt_internal, mp as mkt_mp};
use crate::order::{admin as order_admin, mp as order_mp, notify as order_notify};
use crate::platform;
use crate::product::{admin, mp};
use crate::settings;
use crate::state::AppState;
use crate::user::{admin as user_admin, internal as user_internal, mp as user_mp};

async fn healthz() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "status": "ok" }))
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        // 09 设置：登录、会话与后台设置
        .route("/admin/auth/login", post(settings::login))
        .route("/admin/auth/logout", post(settings::logout))
        .route(
            "/admin/auth/change-password",
            post(settings::change_password),
        )
        .route("/admin/auth/self-reset", post(settings::self_reset))
        .route("/admin/auth/me", get(settings::me))
        .route(
            "/admin/settings/accounts",
            get(settings::list_accounts).post(settings::create_account),
        )
        .route(
            "/admin/settings/accounts/{id}",
            get(settings::get_account)
                .patch(settings::update_account)
                .delete(settings::delete_account),
        )
        .route(
            "/admin/settings/accounts/{id}/disable",
            post(settings::disable_account),
        )
        .route(
            "/admin/settings/accounts/{id}/enable",
            post(settings::enable_account),
        )
        .route(
            "/admin/settings/accounts/{id}/reset-password",
            post(settings::reset_password),
        )
        .route(
            "/admin/settings/accounts/{id}/unlock",
            post(settings::unlock_account),
        )
        .route(
            "/admin/settings/roles",
            get(settings::list_roles).post(settings::create_role),
        )
        .route(
            "/admin/settings/roles/{id}",
            get(settings::get_role)
                .patch(settings::update_role)
                .delete(settings::delete_role),
        )
        .route(
            "/admin/settings/roles/{id}/permissions",
            put(settings::save_role_permissions).post(settings::save_role_permissions),
        )
        .route(
            "/admin/settings/permissions",
            get(settings::permission_tree),
        )
        .route("/admin/settings/logs", get(settings::list_logs))
        .route("/admin/settings/logs/{id}", get(settings::get_log))
        // 09 设置：平台参数（读 platform:read；写仅超管；删除需 confirm=true）
        .route(
            "/admin/settings/platform",
            get(platform::get_platform_settings).put(platform::update_platform_settings),
        )
        .route(
            "/admin/settings/platform/self-check",
            post(platform::run_platform_self_check),
        )
        .route(
            "/admin/settings/platform/{field}",
            delete(platform::delete_platform_field),
        )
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
            "/admin/products/batch/publish",
            post(admin::batch_publish_products),
        )
        .route(
            "/admin/products/batch/off-sale",
            post(admin::batch_off_sale_products),
        )
        .route(
            "/admin/products/batch/schedule",
            post(admin::batch_set_schedule).delete(admin::batch_cancel_schedule),
        )
        .route(
            "/admin/products/{id}/purchase-limit",
            get(admin::get_purchase_limit)
                .put(admin::update_purchase_limit)
                .patch(admin::update_purchase_limit),
        )
        .route(
            "/admin/products/{id}/skus/generate-codes",
            post(admin::generate_sku_codes),
        )
        .route("/mp/categories", get(mp::list_categories))
        .route("/mp/products", get(mp::list_products))
        .route("/mp/products/{id}", get(mp::get_product))
        // 11 购物车与商品级限购（02 用户会话，归属登录 user_id）
        .route("/mp/cart", get(cart::get_cart))
        .route("/mp/cart/items", post(cart::add_item))
        .route("/mp/cart/items/remove", post(cart::remove_items))
        .route("/mp/cart/items/{sku_id}", patch(cart::update_item))
        .route(
            "/mp/cart/items/{sku_id}/selected",
            patch(cart::set_item_selected),
        )
        .route("/mp/cart/invalid/clear", post(cart::clear_invalid))
        .route("/mp/cart/select", post(cart::select_items))
        .route("/mp/cart/select-all", post(cart::select_all))
        .route("/mp/cart/merge", post(cart::merge))
        // 02 用户：小程序登录、个人中心、资料与流水
        .route("/mp/auth/login", post(user_mp::login))
        .route("/mp/auth/refresh", post(user_mp::refresh))
        .route("/mp/auth/logout", post(user_mp::logout))
        .route("/mp/me", get(user_mp::me))
        .route(
            "/mp/me/profile",
            patch(user_mp::update_profile).put(user_mp::update_profile),
        )
        .route("/mp/me/avatar-ticket", post(user_mp::avatar_ticket))
        .route("/mp/me/points/ledger", get(user_mp::point_ledger))
        .route("/mp/me/balance/ledger", get(user_mp::balance_ledger))
        // 02 用户：后台用户管理
        .route("/admin/users", get(user_admin::list_users))
        .route("/admin/users/{id}", get(user_admin::get_user))
        .route(
            "/admin/users/{id}/points/ledger",
            get(user_admin::list_user_points),
        )
        .route(
            "/admin/users/{id}/balance/ledger",
            get(user_admin::list_user_balances),
        )
        .route("/admin/users/{id}/disable", post(user_admin::disable_user))
        .route("/admin/users/{id}/enable", post(user_admin::enable_user))
        // 08 库存后台
        .route(
            "/admin/inventory/balances",
            get(inventory_admin::list_balances),
        )
        .route("/admin/inventory/ledger", get(inventory_admin::list_ledger))
        .route(
            "/admin/inventory/in",
            get(inventory_admin::list_stock_in).post(inventory_admin::create_stock_in),
        )
        .route(
            "/admin/inventory/in/{id}",
            get(inventory_admin::get_stock_in)
                .patch(inventory_admin::update_stock_in)
                .delete(inventory_admin::delete_stock_in),
        )
        .route(
            "/admin/inventory/in/{id}/submit",
            post(inventory_admin::submit_stock_in),
        )
        .route(
            "/admin/inventory/out",
            get(inventory_admin::list_stock_out).post(inventory_admin::create_stock_out),
        )
        .route(
            "/admin/inventory/out/{id}",
            get(inventory_admin::get_stock_out)
                .patch(inventory_admin::update_stock_out)
                .delete(inventory_admin::delete_stock_out),
        )
        .route(
            "/admin/inventory/out/{id}/submit",
            post(inventory_admin::submit_stock_out),
        )
        .route(
            "/admin/inventory/stocktake",
            get(inventory_admin::list_stocktake).post(inventory_admin::create_stocktake),
        )
        .route(
            "/admin/inventory/stocktake/{id}",
            get(inventory_admin::get_stocktake)
                .patch(inventory_admin::update_stocktake)
                .delete(inventory_admin::delete_stocktake),
        )
        .route(
            "/admin/inventory/stocktake/{id}/recalculate",
            post(inventory_admin::recalculate_stocktake),
        )
        .route(
            "/admin/inventory/stocktake/{id}/submit",
            post(inventory_admin::submit_stocktake),
        )
        // 05 素材后台与选择器
        .route(
            "/admin/assets/groups",
            get(asset_admin::list_groups).post(asset_admin::create_group),
        )
        .route(
            "/admin/assets/groups/{id}",
            patch(asset_admin::update_group).delete(asset_admin::delete_group),
        )
        .route(
            "/admin/assets/upload-ticket",
            post(asset_admin::upload_ticket),
        )
        .route(
            "/admin/assets/upload-tickets",
            post(asset_admin::upload_tickets),
        )
        .route("/admin/assets/move", post(asset_admin::move_assets))
        .route(
            "/admin/assets/batch-delete",
            post(asset_admin::batch_delete_assets),
        )
        .route("/admin/assets/picker", get(asset_admin::picker))
        .route(
            "/admin/assets",
            get(asset_admin::list_assets).post(asset_admin::complete_upload),
        )
        .route(
            "/admin/assets/{id}",
            get(asset_admin::get_asset)
                .patch(asset_admin::update_asset)
                .delete(asset_admin::delete_asset),
        )
        .route(
            "/admin/assets/{id}/restore",
            post(asset_admin::restore_asset),
        )
        .route("/admin/assets/{id}/purge", post(asset_admin::purge_asset))
        // 05 内部引用契约（01 / 06 / 10 调用）
        .route(
            "/internal/assets/references",
            post(asset_internal::register_reference).delete(asset_internal::unregister_reference),
        )
        // 08 内部契约（03 / 01 服务间）
        .route("/internal/inventory/lock", post(inventory_internal::lock))
        .route(
            "/internal/inventory/deduct",
            post(inventory_internal::deduct),
        )
        .route(
            "/internal/inventory/release",
            post(inventory_internal::release),
        )
        .route(
            "/internal/inventory/initial-stock",
            post(inventory_internal::initial_stock),
        )
        // 02 内部契约：10 营销积分记账 / 04 佣金入账与回冲
        .route(
            "/internal/users/{user_id}/points/change",
            post(user_internal::point_change),
        )
        .route(
            "/internal/users/{user_id}/balance/credit",
            post(user_internal::balance_credit),
        )
        .route(
            "/internal/users/{user_id}/balance/reversal",
            post(user_internal::balance_reversal),
        )
        // 03 订单：小程序地址簿、下单、订单、支付与售后
        .route(
            "/mp/addresses",
            get(order_mp::list_addresses).post(order_mp::create_address),
        )
        .route(
            "/mp/addresses/{id}",
            patch(order_mp::update_address)
                .put(order_mp::update_address)
                .delete(order_mp::delete_address),
        )
        .route(
            "/mp/addresses/{id}/default",
            post(order_mp::set_default_address),
        )
        .route(
            "/mp/orders",
            get(order_mp::list_orders).post(order_mp::create_order),
        )
        .route("/mp/orders/{id}", get(order_mp::get_order))
        .route("/mp/orders/{id}/cancel", post(order_mp::cancel_order))
        .route(
            "/mp/orders/{id}/confirm-receipt",
            post(order_mp::confirm_receipt),
        )
        .route("/mp/orders/{id}/pay", post(order_mp::pay_order))
        .route(
            "/mp/orders/{id}/query-payment",
            post(order_mp::query_payment),
        )
        .route(
            "/mp/orders/{id}/after-sales",
            post(order_mp::create_after_sale),
        )
        .route("/mp/after-sales", get(order_mp::list_after_sales))
        .route("/mp/after-sales/{id}", get(order_mp::get_after_sale))
        .route(
            "/mp/after-sales/{id}/cancel",
            post(order_mp::cancel_after_sale),
        )
        .route(
            "/mp/payments/wechat/notify",
            post(order_notify::wechat_notify),
        )
        // 03 订单：后台订单与售后
        .route("/admin/orders", get(order_admin::list_orders))
        .route("/admin/orders/{id}", get(order_admin::get_order))
        .route("/admin/orders/{id}/ship", post(order_admin::ship_order))
        .route(
            "/admin/orders/{id}/shipment",
            patch(order_admin::update_shipment),
        )
        .route("/admin/orders/{id}/remark", post(order_admin::remark_order))
        .route("/admin/orders/{id}/cancel", post(order_admin::cancel_order))
        .route("/admin/after-sales", get(order_admin::list_after_sales))
        .route("/admin/after-sales/{id}", get(order_admin::get_after_sale))
        .route(
            "/admin/after-sales/{id}/approve",
            post(order_admin::approve_after_sale),
        )
        .route(
            "/admin/after-sales/{id}/reject",
            post(order_admin::reject_after_sale),
        )
        .route(
            "/admin/after-sales/{id}/confirm-return",
            post(order_admin::confirm_return),
        )
        // 04 分销员：后台佣金配置、分销员、佣金流水、提现审核
        .route("/admin/distribution/rules", get(dist_admin::list_rules))
        .route(
            "/admin/distribution/rules/{product_id}",
            put(dist_admin::save_rule).patch(dist_admin::save_rule),
        )
        .route(
            "/admin/distribution/rules/batch-by-category",
            post(dist_admin::batch_rules),
        )
        .route(
            "/admin/distribution/rules/batch",
            post(dist_admin::batch_rules),
        )
        .route(
            "/admin/distribution/distributors",
            get(dist_admin::list_distributors),
        )
        .route(
            "/admin/distribution/distributors/{id}",
            get(dist_admin::get_distributor),
        )
        .route(
            "/admin/distribution/distributors/{id}/enable",
            post(dist_admin::enable_distributor),
        )
        .route(
            "/admin/distribution/distributors/{id}/disable",
            post(dist_admin::disable_distributor),
        )
        .route(
            "/admin/distribution/distributors/{id}/unbind",
            post(dist_admin::unbind_distributor),
        )
        .route(
            "/admin/distribution/commissions",
            get(dist_admin::list_commissions),
        )
        .route(
            "/admin/distribution/settlements",
            get(dist_admin::list_settlements),
        )
        .route(
            "/admin/distribution/withdrawals",
            get(dist_admin::list_withdrawals),
        )
        .route(
            "/admin/distribution/withdrawals/{id}/approve",
            post(dist_admin::approve_withdraw),
        )
        .route(
            "/admin/distribution/withdrawals/{id}/reject",
            post(dist_admin::reject_withdraw),
        )
        .route(
            "/admin/distribution/withdrawals/{id}/payout",
            post(dist_admin::payout_withdraw),
        )
        .route(
            "/admin/distribution/withdrawals/{id}/payout-fail",
            post(dist_admin::payout_fail_withdraw),
        )
        // 04 分销员：小程序绑定、分销中心、团队、明细、提现、分享
        .route("/mp/distribution/bind", post(dist_mp::bind))
        .route("/mp/distribution/center", get(dist_mp::center))
        .route("/mp/distribution/team", get(dist_mp::team))
        .route("/mp/distribution/commissions", get(dist_mp::commissions))
        .route(
            "/mp/distribution/withdrawals",
            get(dist_mp::list_withdrawals).post(dist_mp::apply_withdraw),
        )
        .route("/mp/distribution/share", get(dist_mp::share))
        // 04 内部佣金契约（03 调用）
        .route(
            "/internal/commission/snapshot",
            post(dist_internal::snapshot),
        )
        .route(
            "/internal/commission/reversal",
            post(dist_internal::reversal),
        )
        // 06 装修：后台管理（09 真实会话与权限码）
        .route(
            "/admin/pages",
            get(deco_admin::list_pages).post(deco_admin::create_page),
        )
        .route(
            "/admin/pages/{id}",
            get(deco_admin::get_page)
                .patch(deco_admin::update_page)
                .delete(deco_admin::delete_page),
        )
        .route("/admin/pages/{id}/preview", get(deco_admin::preview_page))
        .route("/admin/pages/{id}/publish", post(deco_admin::publish_page))
        .route("/admin/pages/{id}/offline", post(deco_admin::offline_page))
        // 07 数据分析：总览、多维分析、元信息、导出任务、角色数据范围
        .route("/admin/analytics/overview", get(analytics::overview))
        .route("/admin/analytics/goods", get(analytics::goods))
        .route("/admin/analytics/category", get(analytics::category))
        .route(
            "/admin/analytics/distributors",
            get(analytics::distributors),
        )
        .route("/admin/analytics/users", get(analytics::users))
        .route("/admin/analytics/meta", get(analytics::meta))
        .route(
            "/admin/analytics/exports",
            get(analytics::list_exports).post(analytics::create_export),
        )
        .route(
            "/admin/analytics/exports/{id}/retry",
            post(analytics::retry_export),
        )
        .route(
            "/admin/analytics/exports/{id}/url",
            get(analytics::export_url),
        )
        .route(
            "/admin/analytics/exports/{id}/download",
            get(analytics::download_export),
        )
        .route("/admin/analytics/scopes", get(analytics::list_scopes))
        .route(
            "/admin/analytics/roles/{id}/scope",
            put(analytics::update_role_scope),
        )
        .route(
            "/admin/pages/{id}/rollback",
            post(deco_admin::rollback_page),
        )
        .route("/admin/pages/{id}/versions", get(deco_admin::list_versions))
        .route(
            "/admin/nav",
            get(deco_admin::get_nav)
                .put(deco_admin::save_nav)
                .patch(deco_admin::save_nav)
                .post(deco_admin::save_nav),
        )
        .route("/admin/nav/publish", post(deco_admin::publish_nav))
        .route(
            "/admin/theme",
            get(deco_admin::get_theme)
                .post(deco_admin::save_theme)
                .put(deco_admin::save_theme)
                .patch(deco_admin::save_theme),
        )
        .route(
            "/admin/shop",
            get(deco_admin::get_shop)
                .patch(deco_admin::update_shop)
                .put(deco_admin::update_shop),
        )
        // 任意已登录后台账号可读的店铺品牌（只读，不放宽 /admin/shop 写权限）
        .route("/admin/brand", get(deco_admin::get_brand))
        .route(
            "/admin/terms",
            get(deco_admin::list_terms).post(deco_admin::publish_terms),
        )
        .route("/admin/terms/consents", get(deco_admin::list_consents))
        // 06 装修：小程序取数与条款同意
        .route("/api/page/{id}", get(deco_mp::get_page))
        .route("/api/nav", get(deco_mp::get_nav))
        .route("/api/theme", get(deco_mp::get_theme))
        .route("/api/shop", get(deco_mp::get_shop))
        .route("/api/brand", get(deco_mp::get_public_brand))
        .route("/api/terms/current", get(deco_mp::get_terms_current))
        .route("/api/terms/consent", post(deco_mp::submit_consent))
        // 06 装修：内部契约（x-service-token）
        .route(
            "/internal/decoration/pages/{id}",
            get(deco_internal::get_published_page),
        )
        .route(
            "/internal/decoration/terms/status/{user_id}",
            get(deco_internal::get_terms_status),
        )
        // 10 营销：后台管理（09 真实会话 + marketing:read/config/coupon/community）
        .route(
            "/admin/marketing/levels",
            get(mkt_admin::list_levels).post(mkt_admin::create_level),
        )
        .route(
            "/admin/marketing/levels/{id}",
            patch(mkt_admin::update_level),
        )
        .route(
            "/admin/marketing/growth-level-recalc",
            get(mkt_admin::list_growth_level_recalc),
        )
        .route(
            "/admin/marketing/growth-level-recalc/{id}",
            get(mkt_admin::get_growth_level_recalc),
        )
        .route(
            "/admin/marketing/growth-level-recalc/{id}/retry",
            post(mkt_admin::retry_growth_level_recalc),
        )
        .route(
            "/admin/marketing/points/rule",
            get(mkt_admin::get_point_rule)
                .put(mkt_admin::update_point_rule)
                .patch(mkt_admin::update_point_rule),
        )
        .route(
            "/admin/marketing/exchange-goods",
            get(mkt_admin::list_exchange_goods).post(mkt_admin::create_exchange_goods),
        )
        .route(
            "/admin/marketing/exchange-goods/products",
            get(mkt_admin::list_exchange_product_options),
        )
        .route(
            "/admin/marketing/exchange-goods/products/{product_id}/skus",
            get(mkt_admin::list_exchange_sku_options),
        )
        .route(
            "/admin/marketing/exchange-goods/{id}",
            patch(mkt_admin::update_exchange_goods),
        )
        .route("/admin/marketing/exchanges", get(mkt_admin::list_exchanges))
        .route(
            "/admin/marketing/coupons",
            get(mkt_admin::list_coupons).post(mkt_admin::create_coupon),
        )
        .route(
            "/admin/marketing/coupons/{id}",
            get(mkt_admin::get_coupon).patch(mkt_admin::update_coupon),
        )
        .route(
            "/admin/marketing/coupons/{id}/enable",
            post(mkt_admin::enable_coupon),
        )
        .route(
            "/admin/marketing/coupons/{id}/disable",
            post(mkt_admin::disable_coupon),
        )
        .route(
            "/admin/marketing/coupons/{id}/grant",
            post(mkt_admin::grant_coupon),
        )
        .route(
            "/admin/marketing/coupons/{id}/tag-grant/preview",
            get(mkt_admin::coupon_tag_preview),
        )
        .route(
            "/admin/marketing/coupons/{id}/tag-grant-batches",
            get(mkt_admin::list_coupon_tag_batches).post(mkt_admin::create_coupon_tag_batch),
        )
        .route(
            "/admin/marketing/coupons/{id}/tag-grant-batches/{batch_id}",
            get(mkt_admin::get_coupon_tag_batch),
        )
        .route(
            "/admin/marketing/coupons/{id}/tag-grant-batches/{batch_id}/execute",
            post(mkt_admin::execute_coupon_tag_batch),
        )
        .route(
            "/admin/marketing/coupons/{id}/tag-grant-batches/{batch_id}/retry",
            post(mkt_admin::retry_coupon_tag_batch),
        )
        .route(
            "/admin/marketing/coupons/{id}/tag-grant-batches/{batch_id}/items",
            get(mkt_admin::list_coupon_tag_items),
        )
        .route(
            "/admin/marketing/coupons/{id}/tag-grant-batches/{batch_id}/items/export",
            get(mkt_admin::export_coupon_tag_items),
        )
        .route(
            "/admin/marketing/coupon-grants",
            get(mkt_admin::list_coupon_grants),
        )
        .route(
            "/admin/marketing/ads",
            get(mkt_admin::list_ads).post(mkt_admin::create_ad),
        )
        .route("/admin/marketing/ads/{id}", patch(mkt_admin::update_ad))
        .route(
            "/admin/marketing/ads/{id}/enable",
            post(mkt_admin::enable_ad),
        )
        .route(
            "/admin/marketing/ads/{id}/disable",
            post(mkt_admin::disable_ad),
        )
        .route(
            "/admin/marketing/community/items",
            get(mkt_admin::list_community_items),
        )
        .route(
            "/admin/marketing/community/topics/{id}",
            get(mkt_admin::get_community_topic),
        )
        .route(
            "/admin/marketing/community/topics/{id}/approve",
            post(mkt_admin::approve_topic),
        )
        .route(
            "/admin/marketing/community/topics/{id}/reject",
            post(mkt_admin::reject_topic),
        )
        .route(
            "/admin/marketing/community/topics/{id}/hide",
            post(mkt_admin::hide_topic),
        )
        .route(
            "/admin/marketing/community/comments/{id}",
            get(mkt_admin::get_community_comment),
        )
        .route(
            "/admin/marketing/community/comments/{id}/approve",
            post(mkt_admin::approve_comment),
        )
        .route(
            "/admin/marketing/community/comments/{id}/reject",
            post(mkt_admin::reject_comment),
        )
        .route(
            "/admin/marketing/community/comments/{id}/hide",
            post(mkt_admin::hide_comment),
        )
        // 10 营销：小程序 C 端（02 用户会话）
        .route("/api/member/center", get(mkt_mp::member_center))
        .route("/api/member/growth-ledger", get(mkt_mp::growth_ledger))
        .route("/api/points/goods", get(mkt_mp::list_exchange_goods))
        .route(
            "/api/points/exchanges",
            get(mkt_mp::list_exchanges).post(mkt_mp::exchange),
        )
        .route(
            "/api/points/exchanges/{exchange_no}",
            get(mkt_mp::get_exchange),
        )
        .route(
            "/api/points/exchanges/{exchange_no}/cancel",
            post(mkt_mp::cancel_exchange),
        )
        .route("/api/coupons/center", get(mkt_mp::coupon_center))
        .route("/api/coupons/mine", get(mkt_mp::my_coupons))
        .route(
            "/api/coupons/{template_id}/claim",
            post(mkt_mp::claim_coupon),
        )
        .route("/api/popup-ad", get(mkt_mp::get_popup_ad))
        .route("/api/popup-ad/{id}/close", post(mkt_mp::close_popup_ad))
        .route(
            "/api/community/topics",
            get(mkt_mp::list_topics).post(mkt_mp::create_topic),
        )
        .route("/api/community/my/topics", get(mkt_mp::my_topics))
        .route("/api/community/topics/{id}", get(mkt_mp::get_topic))
        .route(
            "/api/community/topics/{id}/resubmit",
            post(mkt_mp::resubmit_topic),
        )
        .route(
            "/api/community/topics/{id}/comments",
            post(mkt_mp::create_comment),
        )
        // 10 营销：内部契约（x-service-token，03 订单调用）
        .route("/internal/marketing/quote", post(mkt_internal::quote))
        .route("/internal/marketing/paid", post(mkt_internal::paid))
        .route("/internal/marketing/refund", post(mkt_internal::refund))
        .merge(crate::tag::admin_router())
        .with_state(state)
        .layer(axum::middleware::from_fn(
            crate::auth::request_context_middleware,
        ))
}
