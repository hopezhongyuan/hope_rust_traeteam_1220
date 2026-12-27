//! 11 购物车与商品级限购基础设施：服务端购物车服务与共享限购占用口径。

pub mod limit;
pub mod model;
pub mod service;

pub use service::CartService;
