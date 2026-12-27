//! 平台参数加解密：AES-256-GCM，密文格式 `v1:<nonce_hex>:<cipher_hex>`。
//!
//! - 密钥来自 `CONFIG_ENCRYPTION_KEY`（64 位 hex 或 base64 编码的 32 字节）；
//! - 生产缺失/非法由启动校验 fail-fast；非生产允许固定测试密钥并在启动时告警；
//! - 解密失败一律返回明确错误码 `PLATFORM_SECRET_DECRYPT_FAILED`，绝不回落 env 或返回空串。

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use base64::Engine;
use rand::rngs::OsRng;
use rand::RngCore;
use sha2::{Digest, Sha256};

use shop_domain::platform::{CONFIG_CIPHER_VERSION, CONFIG_ENCRYPTION_KEY_ENV};
use shop_domain::product::{AppError, ErrorKind};

const DEV_CONFIG_KEY_SEED: &str = "hope-dev-platform-config-encryption-key-change-me";

/// 固定开发/测试密钥（仅非生产使用；生产缺失或非法会启动失败）。
pub fn dev_config_key() -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(DEV_CONFIG_KEY_SEED.as_bytes());
    let digest = hasher.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

/// 严格解析配置加密密钥：仅接受 64 位 hex 或 base64 编码的 32 字节；拒绝占位符与空白。
pub fn parse_config_key_strict(raw: &str) -> Option<[u8; 32]> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains('<')
        || trimmed.contains('>')
        || trimmed
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return None;
    }
    if trimmed.len() == 64 {
        if let Ok(bytes) = hex::decode(trimmed) {
            if bytes.len() == 32 {
                let mut key = [0u8; 32];
                key.copy_from_slice(&bytes);
                return Some(key);
            }
        }
    }
    for engine in [
        base64::engine::general_purpose::STANDARD,
        base64::engine::general_purpose::STANDARD_NO_PAD,
    ] {
        if let Ok(bytes) = engine.decode(trimmed) {
            if bytes.len() == 32 {
                let mut key = [0u8; 32];
                key.copy_from_slice(&bytes);
                return Some(key);
            }
        }
    }
    None
}

pub fn config_key_from_env() -> [u8; 32] {
    let raw = std::env::var(CONFIG_ENCRYPTION_KEY_ENV).unwrap_or_default();
    config_key_from_raw(&raw, crate::config::is_production_from_env())
}

/// 按环境语义解析密钥：生产必须严格合法（否则 panic，正常情况下启动校验已提前拦截）；
/// 非生产缺失/非法回退固定测试密钥（由启动告警提示）。
pub fn config_key_from_raw(raw: &str, production: bool) -> [u8; 32] {
    if production {
        parse_config_key_strict(raw).unwrap_or_else(|| {
            panic!(
                "生产环境 CONFIG_ENCRYPTION_KEY 缺失或格式非法（需 64 位 hex 或 base64 编码的 32 字节密钥）"
            )
        })
    } else {
        parse_config_key_strict(raw).unwrap_or_else(dev_config_key)
    }
}

pub fn encrypt_config_value(plaintext: &str, key: &[u8; 32]) -> Result<String, AppError> {
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
    let mut nonce_bytes = [0u8; 12];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher.encrypt(nonce, plaintext.as_bytes()).map_err(|_| {
        AppError::new(
            ErrorKind::Internal,
            "CONFIG_ENCRYPT_FAILED",
            "平台参数加密失败",
        )
    })?;
    Ok(format!(
        "{CONFIG_CIPHER_VERSION}:{}:{}",
        hex::encode(nonce_bytes),
        hex::encode(ciphertext)
    ))
}

pub fn decrypt_config_value(cipher_text: &str, key: &[u8; 32]) -> Result<String, AppError> {
    let mut parts = cipher_text.split(':');
    let version = parts.next().unwrap_or_default();
    let nonce_hex = parts.next();
    let data_hex = parts.next();
    let trailing = parts.next();
    if trailing.is_some() {
        return Err(decrypt_failed("平台参数密文格式无效"));
    }
    if version != CONFIG_CIPHER_VERSION {
        return Err(decrypt_failed("平台参数密文版本不受支持"));
    }
    let (Some(nonce_hex), Some(data_hex)) = (nonce_hex, data_hex) else {
        return Err(decrypt_failed("平台参数密文格式无效"));
    };
    let nonce_bytes = hex::decode(nonce_hex).map_err(|_| decrypt_failed("平台参数密文格式无效"))?;
    let data = hex::decode(data_hex).map_err(|_| decrypt_failed("平台参数密文格式无效"))?;
    if nonce_bytes.len() != 12 {
        return Err(decrypt_failed("平台参数密文格式无效"));
    }
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
    let plain = cipher
        .decrypt(Nonce::from_slice(&nonce_bytes), data.as_ref())
        .map_err(|_| decrypt_failed("平台参数解密失败"))?;
    String::from_utf8(plain).map_err(|_| decrypt_failed("平台参数解密失败"))
}

fn decrypt_failed(message: &str) -> AppError {
    AppError::service_unavailable("PLATFORM_SECRET_DECRYPT_FAILED", message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_parsing_accepts_hex_and_base64_only() {
        let hex_key = "ab".repeat(32);
        assert_eq!(parse_config_key_strict(&hex_key), Some([0xab; 32]));
        let raw = [0x11u8; 32];
        let b64 = base64::engine::general_purpose::STANDARD.encode(raw);
        assert_eq!(parse_config_key_strict(&b64), Some(raw));
        for invalid in [
            "",
            "short",
            "<placeholder>",
            "zz".repeat(32).as_str(),
            &"ab ".repeat(22),
        ] {
            assert!(
                parse_config_key_strict(invalid).is_none(),
                "must reject {invalid:?}"
            );
        }
    }

    #[test]
    fn encrypt_decrypt_roundtrip_and_version_prefix() {
        let key = [7u8; 32];
        let cipher = encrypt_config_value("wx-secret-0123456789", &key).unwrap();
        assert!(cipher.starts_with("v1:"), "{cipher}");
        let parts: Vec<&str> = cipher.split(':').collect();
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[1].len(), 24);
        assert_eq!(
            decrypt_config_value(&cipher, &key).unwrap(),
            "wx-secret-0123456789"
        );
        // 两次加密 nonce 随机，密文不同。
        let cipher2 = encrypt_config_value("wx-secret-0123456789", &key).unwrap();
        assert_ne!(cipher, cipher2);
    }

    #[test]
    fn decrypt_failure_returns_explicit_error_code_without_empty_fallback() {
        let key = [7u8; 32];
        let cipher = encrypt_config_value("value", &key).unwrap();
        let wrong_key = [8u8; 32];
        for (input, key) in [
            (cipher.clone(), &wrong_key),
            ("v2:00112233445566778899aabb:deadbeef".to_string(), &key),
            ("not-a-cipher".to_string(), &key),
            ("v1:zz:zz".to_string(), &key),
        ] {
            let err = decrypt_config_value(&input, key).unwrap_err();
            assert_eq!(err.code, "PLATFORM_SECRET_DECRYPT_FAILED");
            assert!(!err.message.is_empty());
        }
    }

    #[test]
    fn non_production_falls_back_to_fixed_test_key() {
        assert_eq!(config_key_from_raw("", false), dev_config_key());
        assert_eq!(config_key_from_raw("invalid", false), dev_config_key());
        let hex_key = "cd".repeat(32);
        assert_eq!(config_key_from_raw(&hex_key, false), [0xcd; 32]);
    }
}
