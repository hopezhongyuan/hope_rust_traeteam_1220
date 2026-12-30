//! 09 设置模块基础设施：密码/令牌/手机号加密、会话与权限服务、操作日志持久化。

pub mod crypto;
pub mod gateway;
pub mod login_guard;
#[allow(clippy::module_inception)]
pub mod service;

pub use crypto::{
    encrypt_phone, generate_password, generate_token, hash_password, hash_phone, hash_token,
    phone_key_from_str, sha256_hex, verify_password,
};
pub use gateway::SqlOperationLogGateway;
pub use login_guard::{LoginVerifyGate, LOGIN_VERIFY_PERMITS, LOGIN_VERIFY_WAIT_MS};
pub use service::SettingsService;
