//! 09 设置 · 平台参数模块：AES-256-GCM 密文存储、运行时提供者（库 > env）、
//! 13 项本地自检与按组原子保存。

pub mod cert;
pub mod crypto;
pub mod provider;
pub mod self_check;
#[allow(clippy::module_inception)]
pub mod service;

pub use crypto::{
    config_key_from_env, config_key_from_raw, decrypt_config_value, dev_config_key,
    encrypt_config_value, parse_config_key_strict,
};
pub use provider::{fetch_all_rows, PlatformConfigProvider, PlatformConfigRow};
pub use self_check::{run_local_self_check, validate_field_value};
pub use service::{reload_and_collect_missing, PlatformSettingsService};
