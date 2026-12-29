//! API 层：HTTP 路由、鉴权适配与请求处理。

pub mod analytics;
pub mod asset;
pub mod auth;
pub mod cart;
pub mod decoration;
pub mod distribution;
pub mod error;
pub mod image_urls;
pub mod inventory;
pub mod marketing;
pub mod order;
pub mod platform;
pub mod product;
pub mod routes;
pub mod settings;
pub mod state;
pub mod tag;
pub mod user;

pub use routes::build_router;
pub use state::AppState;
