//! 02 用户模块基础设施：SQLx 服务实现与微信平台适配。

#[allow(clippy::module_inception)]
pub mod service;
pub mod wechat;

pub use service::UserService;
pub use wechat::{
    wechat_gateway_from_env, wechat_gateway_with_provider, MockWechatGateway, RealWechatGateway,
};
