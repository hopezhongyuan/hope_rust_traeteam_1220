use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use argon2::password_hash::SaltString;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use base64::Engine;
use rand::rngs::OsRng;
use rand::seq::SliceRandom;
use rand::RngCore;
use sha2::{Digest, Sha256};

use shop_domain::product::AppError;
use shop_domain::settings::normalize_phone;

const DEV_PHONE_KEY_SEED: &str = "hope-dev-phone-encryption-key-change-me";

pub fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn hash_token(token: &str) -> String {
    sha256_hex(token)
}

pub fn hash_phone(phone: &str) -> String {
    sha256_hex(&normalize_phone(phone))
}

/// 手机号密文（AES-256-GCM，随机 nonce），格式 `v1:<nonce_hex>:<cipher_hex>`。
pub fn encrypt_phone(phone: &str, key: &[u8; 32]) -> Result<String, AppError> {
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
    let mut nonce_bytes = [0u8; 12];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, normalize_phone(phone).as_bytes())
        .map_err(|_| AppError::internal("手机号加密失败"))?;
    Ok(format!(
        "v1:{}:{}",
        hex::encode(nonce_bytes),
        hex::encode(ciphertext)
    ))
}

pub fn decrypt_phone(cipher_text: &str, key: &[u8; 32]) -> Result<String, AppError> {
    let mut parts = cipher_text.split(':');
    if parts.next() != Some("v1") {
        return Err(AppError::internal("手机号密文格式无效"));
    }
    let nonce_hex = parts.next().unwrap_or_default();
    let data_hex = parts.next().unwrap_or_default();
    let nonce_bytes =
        hex::decode(nonce_hex).map_err(|_| AppError::internal("手机号密文格式无效"))?;
    let data = hex::decode(data_hex).map_err(|_| AppError::internal("手机号密文格式无效"))?;
    if nonce_bytes.len() != 12 {
        return Err(AppError::internal("手机号密文格式无效"));
    }
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
    let plain = cipher
        .decrypt(Nonce::from_slice(&nonce_bytes), data.as_ref())
        .map_err(|_| AppError::internal("手机号解密失败"))?;
    String::from_utf8(plain).map_err(|_| AppError::internal("手机号解密失败"))
}

pub fn phone_key_from_env() -> [u8; 32] {
    let raw = std::env::var("PHONE_ENCRYPTION_KEY").unwrap_or_default();
    if crate::config::is_production_from_env() {
        return parse_phone_key_strict(&raw).unwrap_or_else(|| {
            panic!(
                "生产环境 PHONE_ENCRYPTION_KEY 缺失或格式非法（需 64 位 hex 或 base64 编码的 32 字节密钥）"
            )
        });
    }
    phone_key_from_str(&raw)
}

/// 严格解析手机号加密密钥：仅接受 64 位 hex 或 base64 编码的 32 字节；不接受占位符或任意字符串。
pub fn parse_phone_key_strict(raw: &str) -> Option<[u8; 32]> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('<') || trimmed.contains('>') {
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
    if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(trimmed) {
        if bytes.len() == 32 {
            let mut key = [0u8; 32];
            key.copy_from_slice(&bytes);
            return Some(key);
        }
    }
    None
}

pub fn phone_key_from_str(raw: &str) -> [u8; 32] {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return *sha256(DEV_PHONE_KEY_SEED);
    }
    if let Some(key) = parse_phone_key_strict(trimmed) {
        return key;
    }
    *sha256(trimmed)
}

fn sha256(input: &str) -> Box<[u8; 32]> {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    let digest = hasher.finalize();
    let mut out = Box::new([0u8; 32]);
    out.copy_from_slice(&digest);
    out
}

pub fn hash_password(password: &str) -> Result<String, AppError> {
    // Argon2id 默认 m=19456KiB, t=2, p=1（OWASP 建议档位），可用环境变量调整。
    let memory_kib = env_u32("PASSWORD_HASH_MEMORY_KIB", 19_456);
    let iterations = env_u32("PASSWORD_HASH_ITERATIONS", 2);
    let parallelism = env_u32("PASSWORD_HASH_PARALLELISM", 1);
    let params = argon2::Params::new(memory_kib, iterations, parallelism, None)
        .map_err(|_| AppError::internal("密码哈希参数无效"))?;
    let argon = Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let salt = SaltString::generate(&mut OsRng);
    argon
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|_| AppError::internal("密码哈希失败"))
}

fn env_u32(name: &str, default: u32) -> u32 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.trim().parse::<u32>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(default)
}

pub fn verify_password(password: &str, password_hash: &str) -> bool {
    match PasswordHash::new(password_hash) {
        Ok(parsed) => Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    }
}

pub fn generate_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

pub fn generate_password() -> String {
    const UPPER: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
    const LOWER: &[u8] = b"abcdefghijkmnopqrstuvwxyz";
    const DIGIT: &[u8] = b"23456789";
    let mut rng = OsRng;
    let mut chars: Vec<char> = Vec::with_capacity(12);
    for _ in 0..4 {
        chars.push(UPPER[rng.next_u32() as usize % UPPER.len()] as char);
    }
    for _ in 0..4 {
        chars.push(LOWER[rng.next_u32() as usize % LOWER.len()] as char);
    }
    for _ in 0..4 {
        chars.push(DIGIT[rng.next_u32() as usize % DIGIT.len()] as char);
    }
    chars.shuffle(&mut rng);
    chars.into_iter().collect()
}

pub fn validate_phone_cipher(cipher_text: &str, key: &[u8; 32]) -> Option<String> {
    decrypt_phone(cipher_text, key).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_hash_and_verify_roundtrip() {
        let hash = hash_password("Abcd1234").unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(verify_password("Abcd1234", &hash));
        assert!(!verify_password("Abcd12345", &hash));
    }

    #[test]
    fn phone_cipher_roundtrip_and_mask() {
        let key = phone_key_from_str("test-key");
        let cipher = encrypt_phone("13800006621", &key).unwrap();
        assert!(!cipher.contains("13800006621"));
        assert_eq!(decrypt_phone(&cipher, &key).unwrap(), "13800006621");
        assert_eq!(hash_phone("13800006621").len(), 64);
    }

    #[test]
    fn generated_password_meets_strength() {
        let pwd = generate_password();
        assert!(shop_domain::settings::validate_password_strength(&pwd, "password").is_ok());
    }
}
