//! 启动期生产配置校验：通过独立进程直接断言 shop-api 的 fail-fast 行为（不依赖数据库）。

use std::process::{Command, Output};

fn valid_production_env() -> Vec<(&'static str, String)> {
    vec![
        ("APP_ENV", "production".to_string()),
        (
            "DATABASE_URL",
            "postgres://app:pass@127.0.0.1:5432/hope".to_string(),
        ),
        ("PHONE_ENCRYPTION_KEY", "ab".repeat(32)),
        ("CONFIG_ENCRYPTION_KEY", "cd".repeat(32)),
        (
            "SERVICE_API_TOKEN",
            "prod-service-token-0123456789".to_string(),
        ),
        (
            "ANALYTICS_EXPORT_SIGNING_SECRET",
            "prod-analytics-signing-secret-0123456789".to_string(),
        ),
        ("WECHAT_APP_ID", "wx1234567890abcdef".to_string()),
        (
            "WECHAT_APP_SECRET",
            "0123456789abcdef0123456789abcdef".to_string(),
        ),
        ("WECHAT_PAY_MCH_ID", "1234567890".to_string()),
        (
            "WECHAT_PAY_API_V3_KEY",
            "0123456789abcdef0123456789abcdef".to_string(),
        ),
        ("WECHAT_PAY_MCH_SERIAL_NO", "ABC1234567890DEF".to_string()),
        (
            "WECHAT_PAY_PRIVATE_KEY",
            "-----BEGIN PRIVATE KEY-----\\nMIIE\\n-----END PRIVATE KEY-----".to_string(),
        ),
        (
            "WECHAT_PAY_PLATFORM_PUBLIC_KEY",
            "-----BEGIN PUBLIC KEY-----\\nMIIB\\n-----END PUBLIC KEY-----".to_string(),
        ),
        (
            "WECHAT_PAY_NOTIFY_URL",
            "https://shop.example.com/mp/payments/wechat/notify".to_string(),
        ),
        (
            "OSS_ENDPOINT",
            "https://oss-cn-hangzhou.aliyuncs.com".to_string(),
        ),
        ("OSS_BUCKET", "hope-assets-prod".to_string()),
        ("OSS_ACCESS_KEY_ID", "LTAI5tProdKeyId012345".to_string()),
        (
            "OSS_ACCESS_KEY_SECRET",
            "prod-oss-access-key-secret-012345".to_string(),
        ),
        (
            "REDIS_URL",
            "redis://:redis-pass@127.0.0.1:6379/0".to_string(),
        ),
    ]
}

fn run_shop_api(envs: &[(&str, String)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_shop-api"));
    command.env_clear().current_dir(std::env::temp_dir());
    for (name, value) in envs {
        command.env(name, value);
    }
    command.output().expect("spawn shop-api")
}

fn stderr_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}

#[test]
fn production_missing_secret_fails_startup() {
    let envs: Vec<(&str, String)> = valid_production_env()
        .into_iter()
        .filter(|(name, _)| *name != "PHONE_ENCRYPTION_KEY")
        .collect();
    let output = run_shop_api(&envs);
    assert!(
        !output.status.success(),
        "production missing key must exit non-zero"
    );
    let stderr = stderr_of(&output);
    assert!(
        stderr.contains("生产环境启动配置校验失败"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("PHONE_ENCRYPTION_KEY"), "stderr: {stderr}");
    assert!(
        !stderr.contains("缺少必需变量 DATABASE_URL"),
        "unexpected unrelated missing vars: {stderr}"
    );
}

#[test]
fn production_missing_analytics_secret_fails_without_falling_back_to_service_token() {
    let envs: Vec<(&str, String)> = valid_production_env()
        .into_iter()
        .filter(|(name, _)| *name != "ANALYTICS_EXPORT_SIGNING_SECRET")
        .collect();
    assert!(envs.iter().any(|(name, _)| *name == "SERVICE_API_TOKEN"));
    let output = run_shop_api(&envs);
    assert!(
        !output.status.success(),
        "production missing analytics signing secret must exit non-zero"
    );
    let stderr = stderr_of(&output);
    assert!(
        stderr.contains("生产环境启动配置校验失败"),
        "stderr: {stderr}"
    );
    assert!(
        stderr.contains("ANALYTICS_EXPORT_SIGNING_SECRET"),
        "stderr: {stderr}"
    );
}

#[test]
fn production_mock_adapter_fails_startup_and_names_variable() {
    for adapter in [
        "WECHAT_ADAPTER",
        "WECHAT_PAY_ADAPTER",
        "MARKETING_ADAPTER",
        "DISTRIBUTION_WECHAT_ADAPTER",
    ] {
        let mut envs = valid_production_env();
        envs.push((adapter, "mock".to_string()));
        let output = run_shop_api(&envs);
        assert!(
            !output.status.success(),
            "production {adapter}=mock must exit non-zero"
        );
        let stderr = stderr_of(&output);
        assert!(
            stderr.contains("生产环境启动配置校验失败"),
            "{adapter} stderr: {stderr}"
        );
        assert!(
            stderr.contains(&format!("{adapter}=mock")),
            "{adapter} must be named in stderr: {stderr}"
        );
        assert!(
            !stderr.contains("缺少必需变量"),
            "mock failure should isolate adapter issue: {stderr}"
        );
    }
}

#[test]
fn production_missing_required_vars_lists_all_at_once() {
    let output = run_shop_api(&[("APP_ENV", "production".to_string())]);
    assert!(!output.status.success());
    let stderr = stderr_of(&output);
    for name in [
        "DATABASE_URL",
        "CONFIG_ENCRYPTION_KEY",
        "PHONE_ENCRYPTION_KEY",
        "SERVICE_API_TOKEN",
        "ANALYTICS_EXPORT_SIGNING_SECRET",
        "OSS_ENDPOINT",
        "OSS_BUCKET",
        "OSS_ACCESS_KEY_ID",
        "OSS_ACCESS_KEY_SECRET",
        "REDIS_URL",
    ] {
        assert!(stderr.contains(name), "missing {name} in stderr: {stderr}");
    }
    // 平台参数改为连库后「env 或库内任一存在即可」，连库前不再列缺失。
    for name in [
        "WECHAT_APP_ID",
        "WECHAT_APP_SECRET",
        "WECHAT_PAY_MCH_ID",
        "WECHAT_PAY_API_V3_KEY",
        "WECHAT_PAY_MCH_SERIAL_NO",
        "WECHAT_PAY_PRIVATE_KEY",
        "WECHAT_PAY_PLATFORM_PUBLIC_KEY",
        "WECHAT_PAY_NOTIFY_URL",
    ] {
        assert!(
            !stderr.contains(name),
            "平台参数 {name} 应在连库后校验: {stderr}"
        );
    }
}

#[test]
fn invalid_app_env_typo_fails_startup_with_valid_values() {
    let output = run_shop_api(&[("APP_ENV", "prod".to_string())]);
    assert!(!output.status.success(), "APP_ENV=prod must fail startup");
    let stderr = stderr_of(&output);
    assert!(stderr.contains("APP_ENV=prod"), "stderr: {stderr}");
    assert!(
        stderr.contains("development / test / production"),
        "stderr must list valid values: {stderr}"
    );
}

#[test]
fn development_without_production_config_is_not_blocked_by_strict_checks() {
    let output = run_shop_api(&[("APP_ENV", "development".to_string())]);
    assert!(!output.status.success());
    let stderr = stderr_of(&output);
    assert!(
        !stderr.contains("生产环境启动配置校验失败"),
        "development must skip production strict checks: {stderr}"
    );
    assert!(
        stderr.contains("DATABASE_URL"),
        "development keeps existing DATABASE_URL requirement: {stderr}"
    );
}
