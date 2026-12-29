//! 平台证书 / 公钥 / 私钥的本地结构与元数据解析（不访问外部服务）。
//!
//! - 私钥：支持 PKCS#8（PRIVATE KEY）与 PKCS#1（RSA PRIVATE KEY），提取 RSA 位数与公钥指纹；
//! - 平台证书：支持 X.509（CERTIFICATE），本地 DER 解析序列号、有效期与 SPKI，校验 RSA 位数与指纹；
//! - 平台公钥：支持 PUBLIC KEY / RSA PUBLIC KEY，无有效期。

use base64::Engine;
use chrono::{DateTime, NaiveDateTime, TimeZone, Utc};
use rsa::pkcs1::{DecodeRsaPrivateKey, DecodeRsaPublicKey};
use rsa::pkcs8::{DecodePrivateKey, DecodePublicKey, EncodePublicKey, LineEnding};
use rsa::traits::PublicKeyParts;
use rsa::{RsaPrivateKey, RsaPublicKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone)]
pub struct CertError {
    pub rule: &'static str,
    pub message: String,
}

impl CertError {
    fn new(rule: &'static str, message: &str) -> Self {
        Self {
            rule,
            message: message.to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrivateKeyInfo {
    pub pem_type: String,
    pub rsa_bits: usize,
    pub fingerprint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformKeyInfo {
    pub pem_type: String,
    pub rsa_bits: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub serial_no: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "shop_domain::time::serde_beijing_opt::serialize"
    )]
    pub not_before: Option<DateTime<Utc>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "shop_domain::time::serde_beijing_opt::serialize"
    )]
    pub not_after: Option<DateTime<Utc>>,
    pub fingerprint: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CertExpiryStatus {
    Valid { days_left: i64 },
    Warn30 { days_left: i64 },
    Warn7 { days_left: i64 },
    Expired { days_left: i64 },
}

/// 解析输入：支持 `\n` 转义的 PEM 内容；`allow_file` 为真时兼容读取 PEM 文件（仅 env 兼容路径使用）。
pub fn normalize_pem_input(raw: &str, allow_file: bool) -> String {
    let value = raw.replace("\\n", "\n");
    let trimmed = value.trim();
    if trimmed.contains("-----BEGIN ") {
        value
    } else if allow_file {
        match std::fs::read_to_string(trimmed) {
            Ok(content) => content,
            Err(_) => value,
        }
    } else {
        value
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

fn decode_one_pem(pem: &str, allowed: &[&str]) -> Result<(String, Vec<u8>), CertError> {
    let trimmed = pem.trim();
    let begin_idx = trimmed
        .find("-----BEGIN ")
        .ok_or_else(|| CertError::new("PEM_STRUCTURE", "缺少 PEM BEGIN 标记"))?;
    let after_begin = &trimmed[begin_idx + "-----BEGIN ".len()..];
    let label_end = after_begin
        .find("-----")
        .ok_or_else(|| CertError::new("PEM_STRUCTURE", "PEM BEGIN 标记格式无效"))?;
    let label = after_begin[..label_end].trim().to_string();
    if !allowed.contains(&label.as_str()) {
        return Err(CertError::new("PEM_STRUCTURE", "PEM 类型不受支持"));
    }
    let body_start = begin_idx + "-----BEGIN ".len() + label_end + "-----".len();
    let rest = &trimmed[body_start..];
    let end_marker = format!("-----END {label}-----");
    let end_idx = rest
        .find(&end_marker)
        .ok_or_else(|| CertError::new("PEM_STRUCTURE", "缺少 PEM END 标记或类型不匹配"))?;
    let body = &rest[..end_idx];
    let trailing = rest[end_idx + end_marker.len()..].trim();
    if !trailing.is_empty() {
        return Err(CertError::new("PEM_STRUCTURE", "PEM 内容包含多余尾部数据"));
    }
    let compact: String = body
        .chars()
        .filter(|ch| !ch.is_whitespace() && !ch.is_control())
        .collect();
    if compact.is_empty() {
        return Err(CertError::new("PEM_STRUCTURE", "PEM 内容为空"));
    }
    if !compact
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '/' | '='))
    {
        return Err(CertError::new("PEM_STRUCTURE", "PEM 内容包含非法字符"));
    }
    let der = base64::engine::general_purpose::STANDARD
        .decode(compact.as_bytes())
        .map_err(|_| CertError::new("PEM_STRUCTURE", "PEM base64 解码失败"))?;
    Ok((label, der))
}

pub fn inspect_private_key(raw: &str, allow_file: bool) -> Result<PrivateKeyInfo, CertError> {
    let pem = normalize_pem_input(raw, allow_file);
    let (label, _) = decode_one_pem(&pem, &["PRIVATE KEY", "RSA PRIVATE KEY"])?;
    let key = if label == "RSA PRIVATE KEY" {
        RsaPrivateKey::from_pkcs1_pem(pem.trim())
            .map_err(|_| CertError::new("PRIVATE_KEY_PARSE", "私钥 PEM 无法解析为 RSA 私钥"))?
    } else {
        RsaPrivateKey::from_pkcs8_pem(pem.trim())
            .map_err(|_| CertError::new("PRIVATE_KEY_PARSE", "私钥 PEM 无法解析为 RSA 私钥"))?
    };
    let rsa_bits = key.n().bits();
    let public_der = key
        .to_public_key()
        .to_public_key_der()
        .map_err(|_| CertError::new("PRIVATE_KEY_PARSE", "私钥公钥部分导出失败"))?;
    Ok(PrivateKeyInfo {
        pem_type: label,
        rsa_bits,
        fingerprint: sha256_hex(public_der.as_bytes()),
    })
}

pub fn inspect_platform_key(raw: &str, allow_file: bool) -> Result<PlatformKeyInfo, CertError> {
    let pem = normalize_pem_input(raw, allow_file);
    let (label, der) = decode_one_pem(&pem, &["CERTIFICATE", "PUBLIC KEY", "RSA PUBLIC KEY"])?;
    if label == "CERTIFICATE" {
        inspect_certificate_der(&der)
    } else {
        let key = if label == "RSA PUBLIC KEY" {
            RsaPublicKey::from_pkcs1_der(&der).map_err(|_| {
                CertError::new("PLATFORM_KEY_PARSE", "平台公钥 PEM 无法解析为 RSA 公钥")
            })?
        } else {
            RsaPublicKey::from_public_key_der(&der).map_err(|_| {
                CertError::new("PLATFORM_KEY_PARSE", "平台公钥 PEM 无法解析为 RSA 公钥")
            })?
        };
        let rsa_bits = key.n().bits();
        let spki = key
            .to_public_key_der()
            .map_err(|_| CertError::new("PLATFORM_KEY_PARSE", "平台公钥导出失败"))?;
        Ok(PlatformKeyInfo {
            pem_type: "public_key".to_string(),
            rsa_bits,
            serial_no: None,
            not_before: None,
            not_after: None,
            fingerprint: sha256_hex(spki.as_bytes()),
        })
    }
}

struct DerReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> DerReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn peek_tag(&self) -> Option<u8> {
        self.data.get(self.pos).copied()
    }

    fn read_tlv(&mut self) -> Result<(u8, &'a [u8]), CertError> {
        let tag = *self
            .data
            .get(self.pos)
            .ok_or_else(|| CertError::new("CERT_PARSE", "证书 DER 结构截断"))?;
        self.pos += 1;
        let first = *self
            .data
            .get(self.pos)
            .ok_or_else(|| CertError::new("CERT_PARSE", "证书 DER 长度缺失"))?;
        self.pos += 1;
        let len = if first & 0x80 == 0 {
            first as usize
        } else {
            let count = (first & 0x7f) as usize;
            if count == 0 || count > 4 {
                return Err(CertError::new("CERT_PARSE", "证书 DER 长度编码非法"));
            }
            let mut len = 0usize;
            for _ in 0..count {
                let byte = *self
                    .data
                    .get(self.pos)
                    .ok_or_else(|| CertError::new("CERT_PARSE", "证书 DER 长度截断"))?;
                self.pos += 1;
                len = (len << 8) | byte as usize;
            }
            len
        };
        let end = self
            .pos
            .checked_add(len)
            .ok_or_else(|| CertError::new("CERT_PARSE", "证书 DER 长度溢出"))?;
        if end > self.data.len() {
            return Err(CertError::new("CERT_PARSE", "证书 DER 内容截断"));
        }
        let value = &self.data[self.pos..end];
        self.pos = end;
        Ok((tag, value))
    }
}

fn parse_cert_time(tag: u8, value: &[u8]) -> Result<DateTime<Utc>, CertError> {
    let text = std::str::from_utf8(value)
        .map_err(|_| CertError::new("CERT_PARSE", "证书时间字段无法解码"))?;
    let naive = match tag {
        0x17 => NaiveDateTime::parse_from_str(text, "%y%m%d%H%M%SZ"),
        0x18 => NaiveDateTime::parse_from_str(text, "%Y%m%d%H%M%SZ"),
        _ => return Err(CertError::new("CERT_PARSE", "证书时间字段类型非法")),
    }
    .map_err(|_| CertError::new("CERT_PARSE", "证书时间字段无法解析"))?;
    Ok(Utc.from_utc_datetime(&naive))
}

/// 将三种平台公钥/证书输入统一解析为 RSA 公钥（内部统一按 SPKI 语义使用）：
/// - `BEGIN PUBLIC KEY`（SPKI）
/// - `BEGIN RSA PUBLIC KEY`（PKCS#1）
/// - `BEGIN CERTIFICATE`（X.509 证书，提取 SPKI 公钥）
///
/// 错误信息只含静态原因，不回显 PEM / 密钥内容。
pub fn parse_platform_rsa_public_key(
    raw: &str,
    allow_file: bool,
) -> Result<RsaPublicKey, CertError> {
    let pem = normalize_pem_input(raw, allow_file);
    let (label, der) = decode_one_pem(&pem, &["CERTIFICATE", "PUBLIC KEY", "RSA PUBLIC KEY"])?;
    let key = match label.as_str() {
        "CERTIFICATE" => {
            let (_, spki_der) = parse_certificate_der(&der)?;
            RsaPublicKey::from_public_key_der(&spki_der)
                .map_err(|_| CertError::new("CERT_PARSE", "证书公钥无法解析为 RSA 公钥"))?
        }
        "RSA PUBLIC KEY" => RsaPublicKey::from_pkcs1_der(&der).map_err(|_| {
            CertError::new("PLATFORM_KEY_PARSE", "平台公钥 PEM 无法解析为 RSA 公钥")
        })?,
        _ => RsaPublicKey::from_public_key_der(&der).map_err(|_| {
            CertError::new("PLATFORM_KEY_PARSE", "平台公钥 PEM 无法解析为 RSA 公钥")
        })?,
    };
    if key.n().bits() < 256 {
        return Err(CertError::new(
            "PLATFORM_KEY_PARSE",
            "平台 RSA 公钥模数长度异常",
        ));
    }
    Ok(key)
}

/// 将三种输入规范化为标准 SPKI PEM（`BEGIN PUBLIC KEY`）。
pub fn platform_spki_pem(raw: &str, allow_file: bool) -> Result<String, CertError> {
    let key = parse_platform_rsa_public_key(raw, allow_file)?;
    key.to_public_key_pem(LineEnding::LF)
        .map_err(|_| CertError::new("PLATFORM_KEY_PARSE", "平台公钥导出 SPKI 失败"))
}

fn inspect_certificate_der(der: &[u8]) -> Result<PlatformKeyInfo, CertError> {
    parse_certificate_der(der).map(|(info, _)| info)
}

fn parse_certificate_der(der: &[u8]) -> Result<(PlatformKeyInfo, Vec<u8>), CertError> {
    let mut outer = DerReader::new(der);
    let (outer_tag, cert_body) = outer.read_tlv()?;
    if outer_tag != 0x30 || !cert_body.is_empty() && outer.pos != der.len() {
        return Err(CertError::new("CERT_PARSE", "证书 DER 顶层结构非法"));
    }
    let mut body = DerReader::new(cert_body);
    let (tbs_tag, tbs_body) = body.read_tlv()?;
    if tbs_tag != 0x30 {
        return Err(CertError::new("CERT_PARSE", "证书 TBSCertificate 结构非法"));
    }
    // signatureAlgorithm + signatureValue
    body.read_tlv()?;
    body.read_tlv()?;

    let mut tbs = DerReader::new(tbs_body);
    if tbs.peek_tag() == Some(0xA0) {
        tbs.read_tlv()?; // [0] version
    }
    let (serial_tag, serial_bytes) = tbs.read_tlv()?;
    if serial_tag != 0x02 || serial_bytes.is_empty() {
        return Err(CertError::new("CERT_PARSE", "证书序列号字段非法"));
    }
    let serial_start = serial_bytes
        .iter()
        .position(|byte| *byte != 0)
        .unwrap_or(serial_bytes.len().saturating_sub(1));
    let serial_no = hex::encode_upper(&serial_bytes[serial_start..]);

    tbs.read_tlv()?; // signature AlgorithmIdentifier
    tbs.read_tlv()?; // issuer
    let (validity_tag, validity_body) = tbs.read_tlv()?;
    if validity_tag != 0x30 {
        return Err(CertError::new("CERT_PARSE", "证书有效期字段非法"));
    }
    let mut validity = DerReader::new(validity_body);
    let (nb_tag, nb_val) = validity.read_tlv()?;
    let not_before = parse_cert_time(nb_tag, nb_val)?;
    let (na_tag, na_val) = validity.read_tlv()?;
    let not_after = parse_cert_time(na_tag, na_val)?;

    tbs.read_tlv()?; // subject
    let spki_start = tbs.pos;
    let (spki_tag, _) = tbs.read_tlv()?;
    if spki_tag != 0x30 {
        return Err(CertError::new("CERT_PARSE", "证书公钥字段非法"));
    }
    let spki_der = &tbs_body[spki_start..tbs.pos];
    let key = RsaPublicKey::from_public_key_der(spki_der)
        .map_err(|_| CertError::new("CERT_PARSE", "证书公钥无法解析为 RSA 公钥"))?;
    Ok((
        PlatformKeyInfo {
            pem_type: "certificate".to_string(),
            rsa_bits: key.n().bits(),
            serial_no: Some(serial_no),
            not_before: Some(not_before),
            not_after: Some(not_after),
            fingerprint: sha256_hex(der),
        },
        spki_der.to_vec(),
    ))
}

/// 评估平台证书有效期：过期 / 剩余 ≤7 天 / 剩余 ≤30 天 / 正常；无有效期的公钥返回 None。
pub fn cert_expiry_status(info: &PlatformKeyInfo, now: DateTime<Utc>) -> Option<CertExpiryStatus> {
    let not_after = info.not_after?;
    let delta = not_after - now;
    let days_left = delta.num_days();
    if delta <= chrono::Duration::zero() {
        Some(CertExpiryStatus::Expired { days_left })
    } else if delta <= chrono::Duration::days(7) {
        Some(CertExpiryStatus::Warn7 { days_left })
    } else if delta <= chrono::Duration::days(30) {
        Some(CertExpiryStatus::Warn30 { days_left })
    } else {
        Some(CertExpiryStatus::Valid { days_left })
    }
}

#[cfg(test)]
pub(crate) use tests::MOCK_MATCH_CERT;

#[cfg(test)]
mod tests {
    use super::*;
    use rsa::pkcs1::EncodeRsaPublicKey;
    use rsa::pkcs8::LineEnding;

    // 2048 位测试私钥（PKCS#8），与 wechat_pay 测试密钥同源，仅用于本地单测。
    const TEST_PRIVATE_KEY: &str = "-----BEGIN PRIVATE KEY-----
MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQDjpYHoGDiVDKJu
/1RYtBsl5NCezhAmo6wrLXlotjgkBTNxv8lSpXZllIjWqSWgaQwdB4aNOm01CQPJ
WfnwnCXGgfpUUWRhF50+p1geAhUnYVT89NPdMyxFU9XoNYMQgP2kpfrGn8iV7tXr
uxbjnCJi8r1w108qCZ/XQoGW8oI98iNtTrTOQGcVPf3cCwI6tfpvPtZTAvuEyZjo
aknG5bv4RkhDU8X4OEiYwsNqZ7sXFzxwPmpbY820/FgBEP9Tkf6T/Oqs+a0lCNp1
nBDia3MWH2Mdml9ee84A2HfiqOPIYA5lsB5YourikqCnJBFELzOuNNdbNdXKfF8v
MQ+WG39BAgMBAAECggEAGXfWxMSQ7/vt4EUohpP/xYmH3XxoSipdhKcdwh1Awqbi
ToOKXnisekjX1kwuLXgTJtxErWAv/5L2nXw3fje58i9wdiZ0+HfP28aVESZif3lg
LLynR0QGW+s5LzVtaFdGCTmYiMgvhLansCvKL8S0BCXsE8fCz40sGMUUAnM3Jv7N
+IIAyAq4cA9tigdT2VXBUobWtzY7dJDb//0MNIzukDHCMerudOq2W8dEsFK9TskM
wXExCUe8Fb15JZ10tirHjyBBe94LfYFBghdS1HiHFm45IBBtWDJQ80wxprrAwEn8
B7H/eHXVHqvf5iBZTrfQpWwjW2SePIZmfOA/0plPAQKBgQD2rUCv+ka9xEdHtqFa
GN72dtBecv1jSNA5tHxwGtJhMovyJ/tKTNJ7zEdLnNBTBUc4X3bPbFj8tdguZjow
CuPRuLxdRi0NE+eq7Bi9gN8iuxFHzzcHRKDX/irMug3FPZJRyTEBoEUSZx/tQQ9k
Hao9Ia2bcQiOXU6A8A7ByIZ2qQKBgQDsQCAhP2R8Y0Ob+oGc76U0ARW9WuQfVEOm
9Zp3J6L1Mu6gR0y9CVllOPFTgVsnxZ1VrkAL+TXsmSI/AUKMHqjyjQxMLNssKdLe
siAiOi+YCd2o1+aTtvyUVJ6xD98nGFM+BOSJJsslR1HKX4INIXPOj/4PGYXoRuO+
ApCcwI3a2QKBgELEtGytlrZIyW5szZHAh6E4mb/m6hUUoV/tLX1+lRFACEc8cTU0
RAjES0v5Hx5JoHRuyo7sac3FPsWYYAme+PlMQpgQpaMTjzJhg3TPzBXvgoboXKG3
/r1YC6eseIu51cATcBNbmTaY+ThT0uGrcefoFMCtQL6gHN6jm6ryJws5AoGAPl4L
XVuT1naKAaJXFyv4i8sBhzR4ZoDjPy81MOGI1nw0nKFV882FCQDITIgonU5A476V
b9PBVY1zifh2LfFmHmn35iAtV/JOlbWmYALGT7fDCXC9kR9MfIf+QLX07igwyX2X
K1HPbS7vu6IM/hRnsw82PZw6SoB0XNPmg0sd57kCgYEAiSifdWoAdSOgh5O9f/uj
jqxkP3E5+Fsn1Mn7vFggjkLCU7mWf6dCUxWvFF6Xv2iRigAdTgmcfD9/OHX/3WUA
zs6xyUY8gVddRNhgH7gAEklBjzRsZLGeh1/x6rkcXZv8J78ytxK5o6zulU6BuqhH
0vy8IL7TnsjyhHAI4J5E/hU=
-----END PRIVATE KEY-----";

    #[test]
    fn private_key_structure_and_bits() {
        let info = inspect_private_key(TEST_PRIVATE_KEY, false).unwrap();
        assert_eq!(info.rsa_bits, 2048);
        assert_eq!(info.pem_type, "PRIVATE KEY");
        assert_eq!(info.fingerprint.len(), 64);
        for bad in [
            "not-a-pem",
            "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----",
        ] {
            assert!(inspect_private_key(bad, false).is_err(), "bad={bad}");
        }
    }

    const TEST_PUBLIC_KEY: &str = "-----BEGIN PUBLIC KEY-----
MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEA2vazgPXZe7XYRckSfkDT
GPfykamRWZkhxGmR1GPGlMwo9TW1ec7Jkm/AlUPEQDD777mKjmi8KYHX/NVtD4oL
GPL5sY/YLukzRbtJXpNn7YczSLSuvCWMDyLcCJdKx7+Qxiu2EFVb17apdb8uHWjg
9fJXsJaJcrfeQDnRpXeqKRVF/zVKNyw57rNRr+vqvIQnvtMAr/KVxJQoAiaPyOf6
HrUsD7C0WxIjR7AzWkJiVEVCxDnpBMYKf6Nerjbqa4MxYjsd6+aGMHVrlMAQgosX
0Wd6sNcxSbfwpDu1oKrw+xsbTKIsNTLsw5vDpTvcHoCa574AIbq42LwcvKYxJCrC
XQIDAQAB
-----END PUBLIC KEY-----";

    #[test]
    fn public_key_parses_without_expiry() {
        let info = inspect_platform_key(TEST_PUBLIC_KEY, false).unwrap();
        assert_eq!(info.pem_type, "public_key");
        assert_eq!(info.rsa_bits, 2048);
        assert!(info.not_after.is_none());
        assert_eq!(info.fingerprint.len(), 64);
        let broken = TEST_PUBLIC_KEY.replace("XQIDAQAB", "XQIDAQAB!!");
        assert!(inspect_platform_key(&broken, false).is_err());
    }

    #[test]
    fn pem_escape_newlines_are_supported() {
        let escaped = TEST_PRIVATE_KEY.replace('\n', "\\n");
        let info = inspect_private_key(&escaped, false).unwrap();
        assert_eq!(info.rsa_bits, 2048);
    }

    const VALID_CERT: &str = "-----BEGIN CERTIFICATE-----
MIIDETCCAfmgAwIBAgIQGis8TV5vcIGSo7TF1uf4CTANBgkqhkiG9w0BAQsFADAa
MRgwFgYDVQQDDA9ob3BlLXRlc3QtdmFsaWQwHhcNMjYwMTAxMDAwMDAwWhcNMzUw
MTAxMDAwMDAwWjAaMRgwFgYDVQQDDA9ob3BlLXRlc3QtdmFsaWQwggEiMA0GCSqG
SIb3DQEBAQUAA4IBDwAwggEKAoIBAQDS+DyMEje3hmwTrOJwU7gQ8QCHi5PUr3+L
X8PgwDlc8RV2bxWCn6vBQ1eB91LKv7qSxT91srI33pjHRKlXwxXaJh/C70HYIQjC
bcDhtFXhWaHCYFJdtjxeEMEZyr78t9H4ye7EyAK7fmo+Ug334LOQbIyQkONXdUcf
O8p6xCEnrWjIjFmCMeumnmxPvrqEAUiu9GbQvzlh/ZgNef/NL1wsGAboMFczvLdU
oX/JuTpzUPlZ4uJTg8hJL64Za7ollrRg/dbhseOW2mCIqjaBTq+aGc09srq8xG/q
85yBEspiwTW2T3fQRwNHRHZ7iUlB65HTSQOcxg2WoNUnZg+FRW7tAgMBAAGjUzBR
MB0GA1UdDgQWBBSNBhAbHWTIolXZvmQX2evtawGPhDAfBgNVHSMEGDAWgBSNBhAb
HWTIolXZvmQX2evtawGPhDAPBgNVHRMBAf8EBTADAQH/MA0GCSqGSIb3DQEBCwUA
A4IBAQC1Z5MfoCAcMPcvbzVqPIyGCeCyZZw+SdsnyAzivu9Fw97GU5o/4EuVyrTh
mMt9oAvub00po0toWUHbogiGNKLToW6nEvByrafqwkBOT0nE31/KGu1QdneVbmBj
1WIdoKppIXPSxXyUhIU9EZnD+KhpwxP/QFPn/xj32E42QNpajSZwgelf5ec5E9TZ
QSLQaKNAqJQ/0RPYb4elHHMKsyec2i2JlGxzmG540XNJNGZR3zBp4IjPWfetCxY7
Izr3eezWI1J9NeOr3D6mRC6pXnb554GxMgtM3dVsVpcKMxvzsxIMPapd0p01uENz
krmSWM/xViSPtKuHoiQqBnAC3TSb
-----END CERTIFICATE-----";

    const EXPIRED_CERT: &str = "-----BEGIN CERTIFICATE-----
MIIDFTCCAf2gAwIBAgIQCgsMDQ4PEBESExQVFhcYGTANBgkqhkiG9w0BAQsFADAc
MRowGAYDVQQDDBFob3BlLXRlc3QtZXhwaXJlZDAeFw0xOTAxMDEwMDAwMDBaFw0y
MDAxMDEwMDAwMDBaMBwxGjAYBgNVBAMMEWhvcGUtdGVzdC1leHBpcmVkMIIBIjAN
BgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEA0vg8jBI3t4ZsE6zicFO4EPEAh4uT
1K9/i1/D4MA5XPEVdm8Vgp+rwUNXgfdSyr+6ksU/dbKyN96Yx0SpV8MV2iYfwu9B
2CEIwm3A4bRV4VmhwmBSXbY8XhDBGcq+/LfR+MnuxMgCu35qPlIN9+CzkGyMkJDj
V3VHHzvKesQhJ61oyIxZgjHrpp5sT766hAFIrvRm0L85Yf2YDXn/zS9cLBgG6DBX
M7y3VKF/ybk6c1D5WeLiU4PISS+uGWu6JZa0YP3W4bHjltpgiKo2gU6vmhnNPbK6
vMRv6vOcgRLKYsE1tk930EcDR0R2e4lJQeuR00kDnMYNlqDVJ2YPhUVu7QIDAQAB
o1MwUTAdBgNVHQ4EFgQUjQYQGx1kyKJV2b5kF9nr7WsBj4QwHwYDVR0jBBgwFoAU
jQYQGx1kyKJV2b5kF9nr7WsBj4QwDwYDVR0TAQH/BAUwAwEB/zANBgkqhkiG9w0B
AQsFAAOCAQEAqAfSyjK5KbZ5y+DNXzTAu299wtiQZVCN337SNPVxF1bUSjLv07PZ
4MFmBj0rYwYut+pSyqCYuaqWZycbeaoIrPUaoZcLvZgI1Br6JKr5PxiopXXLorOw
SYmBJYFwtHw+XCNTSk+DFEyed0gIaJxXat3weFrn4EwEQtyY/AlmjC1RCEMca2df
4bH6LR+Rv2R+W9LeSTBDvTNC7F3gk47/v/wJEoU9TeykDg9tvDIcR4UGPP7kFXvK
ulyZdE+aLM0cxyHkVDWFTG2mN7+6DwgHKZglfvWIXKr/WL4KGbJYVbWHtUGi2JAu
pW3+9hgDjJHTLwN+YBcqHw4toGS6bXFdUw==
-----END CERTIFICATE-----";

    #[test]
    fn x509_certificate_metadata_is_extracted() {
        let now = Utc.with_ymd_and_hms(2026, 12, 27, 0, 0, 0).unwrap();
        let info = inspect_platform_key(VALID_CERT, false).unwrap();
        assert_eq!(info.pem_type, "certificate");
        assert_eq!(info.rsa_bits, 2048);
        assert_eq!(
            info.serial_no.as_deref(),
            Some("1A2B3C4D5E6F708192A3B4C5D6E7F809")
        );
        assert_eq!(
            info.not_before,
            Some(Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap())
        );
        assert_eq!(
            info.not_after,
            Some(Utc.with_ymd_and_hms(2035, 1, 1, 0, 0, 0).unwrap())
        );
        assert_eq!(info.fingerprint.len(), 64);
        assert!(matches!(
            cert_expiry_status(&info, now),
            Some(CertExpiryStatus::Valid { .. })
        ));

        let expired = inspect_platform_key(EXPIRED_CERT, false).unwrap();
        assert_eq!(
            expired.serial_no.as_deref(),
            Some("0A0B0C0D0E0F10111213141516171819")
        );
        assert!(matches!(
            cert_expiry_status(&expired, now),
            Some(CertExpiryStatus::Expired { .. })
        ));
    }

    #[test]
    fn expiry_status_thresholds() {
        let now = Utc.with_ymd_and_hms(2026, 12, 27, 0, 0, 0).unwrap();
        let make = |days: i64| PlatformKeyInfo {
            pem_type: "certificate".to_string(),
            rsa_bits: 2048,
            serial_no: Some("AB".to_string()),
            not_before: Some(now - chrono::Duration::days(100)),
            not_after: Some(now + chrono::Duration::days(days)),
            fingerprint: "f".repeat(64),
        };
        assert!(matches!(
            cert_expiry_status(&make(31), now),
            Some(CertExpiryStatus::Valid { .. })
        ));
        assert!(matches!(
            cert_expiry_status(&make(30), now),
            Some(CertExpiryStatus::Warn30 { .. })
        ));
        assert!(matches!(
            cert_expiry_status(&make(8), now),
            Some(CertExpiryStatus::Warn30 { .. })
        ));
        assert!(matches!(
            cert_expiry_status(&make(7), now),
            Some(CertExpiryStatus::Warn7 { .. })
        ));
        assert!(matches!(
            cert_expiry_status(&make(0), now),
            Some(CertExpiryStatus::Expired { .. })
        ));
        assert!(matches!(
            cert_expiry_status(&make(-1), now),
            Some(CertExpiryStatus::Expired { .. })
        ));
    }

    // 与 MOCK_PLATFORM_PUBLIC_KEY / TEST_PUBLIC_KEY 同一 RSA 公钥的 X.509 自签证书（有效期 2026–2036）。
    #[cfg(test)]
    pub(crate) const MOCK_MATCH_CERT: &str = "-----BEGIN CERTIFICATE-----
MIIC7zCCAdegAwIBAgIQGis8TV5vcIGSo7TF1uf4CTANBgkqhkiG9w0BAQsFADAi
MSAwHgYDVQQDDBd3ZWNoYXRwYXktdGVzdC1wbGF0Zm9ybTAeFw0yNjAxMDEwMDAw
MDBaFw0zNjAxMDEwMDAwMDBaMCIxIDAeBgNVBAMMF3dlY2hhdHBheS10ZXN0LXBs
YXRmb3JtMIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEA2vazgPXZe7XY
RckSfkDTGPfykamRWZkhxGmR1GPGlMwo9TW1ec7Jkm/AlUPEQDD777mKjmi8KYHX
/NVtD4oLGPL5sY/YLukzRbtJXpNn7YczSLSuvCWMDyLcCJdKx7+Qxiu2EFVb17ap
db8uHWjg9fJXsJaJcrfeQDnRpXeqKRVF/zVKNyw57rNRr+vqvIQnvtMAr/KVxJQo
AiaPyOf6HrUsD7C0WxIjR7AzWkJiVEVCxDnpBMYKf6Nerjbqa4MxYjsd6+aGMHVr
lMAQgosX0Wd6sNcxSbfwpDu1oKrw+xsbTKIsNTLsw5vDpTvcHoCa574AIbq42Lwc
vKYxJCrCXQIDAQABoyEwHzAdBgNVHQ4EFgQU7AdVi2jsOdKhcPMR0weOEt70wYcw
DQYJKoZIhvcNAQELBQADggEBAI+6rPyKI5eecMtgzufoSB9b5c/k+DEO+78MNlJ0
Amb1MdIkiT41kHOEWm3R2TIk60RJZemkJcSp/4TIKbe34msjQSHndCtkBOswbLNS
UVV7NjwcyX4S6Oynu5T3dOkwEdQCdFQwx5pwSN2hNwQEQ3o0EjuiHD8OVPpy1uC7
xXO6Qdz33CBvD6/FV/QGULF8EA4nGw2YyiQOp4KJ6CigGYTgV06vHnKdklxX5/jw
tLOXssJy5Kw5XKtbba36EgYvhpu6ng7ieQ+Z9Sq0mNOLfen89VEIBMYgVFeH3BHn
Fl2LZW67/WZ8h1QYolH81jKSt3Pq9w9oBxXTMinZieEHMl8=
-----END CERTIFICATE-----";

    const EC_CERT: &str = "-----BEGIN CERTIFICATE-----
MIIBgzCCASmgAwIBAgIUM2m0Wyn6dvogdTgoKP/zYoE3qZswCgYIKoZIzj0EAwIw
FzEVMBMGA1UEAwwMZWMtdGVzdC1jZXJ0MB4XDTI2MTIyODA4Mzg1M1oXDTM2MTIy
NTA4Mzg1M1owFzEVMBMGA1UEAwwMZWMtdGVzdC1jZXJ0MFkwEwYHKoZIzj0CAQYI
KoZIzj0DAQcDQgAE0ck6VBIco/ELlRcaE8xoWcaFMJBbtDSebqPwEsJJRTvBqrZr
nZ8d0W8rwDFOr+JNQ6KTg0XPvvPbV6qcScmwvKNTMFEwHQYDVR0OBBYEFPKhTb0y
Vx+44TcM8RXH2W11Os0FMB8GA1UdIwQYMBaAFPKhTb0yVx+44TcM8RXH2W11Os0F
MA8GA1UdEwEB/wQFMAMBAf8wCgYIKoZIzj0EAwIDSAAwRQIgIdGeHJw41ho/OQ4k
kvdcNbXTL/JHHGbq/7rphoQCcDcCIQDBP/jAc0dsUZT05PcD8tQCVnqWDqL8PAeh
CArkX1ZRqQ==
-----END CERTIFICATE-----";

    const EC_PUBLIC_KEY: &str = "-----BEGIN PUBLIC KEY-----
MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEQW2WLB/X0qcrftv93iUh+Fss1P+I
Mr2Xg52dT0d002mjMgGbKAzxjUAZBbnZ5bHrkbFT//ISrVL5+w/ro+Yh8g==
-----END PUBLIC KEY-----";

    #[test]
    fn platform_spki_accepts_spki_pkcs1_and_certificate() {
        let expected_key = RsaPublicKey::from_public_key_pem(TEST_PUBLIC_KEY).unwrap();
        let expected_spki = expected_key.to_public_key_pem(LineEnding::LF).unwrap();
        let pkcs1_pem = expected_key.to_pkcs1_pem(LineEnding::LF).unwrap();

        for input in [
            TEST_PUBLIC_KEY.to_string(),
            pkcs1_pem,
            MOCK_MATCH_CERT.to_string(),
            TEST_PUBLIC_KEY.replace('\n', "\\n"),
        ] {
            let spki = platform_spki_pem(&input, false).unwrap();
            assert_eq!(spki, expected_spki);
            assert!(spki.starts_with("-----BEGIN PUBLIC KEY-----\n"));
            assert!(spki.trim_end().ends_with("-----END PUBLIC KEY-----"));
        }
        // 元数据提取保持原有证书语义，不受影响。
        let cert_info = inspect_platform_key(MOCK_MATCH_CERT, false).unwrap();
        assert_eq!(cert_info.pem_type, "certificate");
        assert_eq!(
            cert_info.serial_no.as_deref(),
            Some("1A2B3C4D5E6F708192A3B4C5D6E7F809")
        );
        assert_eq!(
            cert_info.not_before,
            Some(Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap())
        );
    }

    #[test]
    fn platform_spki_rejects_invalid_cert_pkcs1_and_non_rsa() {
        let der = base64::engine::general_purpose::STANDARD
            .decode(
                MOCK_MATCH_CERT
                    .lines()
                    .filter(|line| !line.starts_with("-----"))
                    .collect::<String>(),
            )
            .unwrap();
        let truncated = format!(
            "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----",
            base64::engine::general_purpose::STANDARD.encode(&der[..der.len() / 2])
        );
        let non_rsa_der_cert = format!(
            "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----",
            base64::engine::general_purpose::STANDARD.encode(b"not a certificate at all")
        );
        for bad in [
            "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----".to_string(),
            truncated,
            non_rsa_der_cert,
            EC_CERT.to_string(),
            EC_PUBLIC_KEY.to_string(),
            "-----BEGIN RSA PUBLIC KEY-----\nAAAA\n-----END RSA PUBLIC KEY-----".to_string(),
            "not a pem".to_string(),
            format!("{TEST_PUBLIC_KEY}\n-----END PUBLIC KEY-----"),
        ] {
            let err = platform_spki_pem(&bad, false).unwrap_err();
            assert!(!err.message.is_empty(), "expected non-empty error");
            assert!(
                !err.message.contains("MIIB") && !err.message.contains("MFkw"),
                "error must not echo key/cert body: {}",
                err.message
            );
        }
    }
}
