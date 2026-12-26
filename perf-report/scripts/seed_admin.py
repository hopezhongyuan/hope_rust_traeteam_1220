#!/usr/bin/env python3
"""Seed a super admin into the isolated perf DB (local test only)."""
import base64
import hashlib
import os
import re
import subprocess

from argon2.low_level import Type, hash_secret
from cryptography.hazmat.primitives.ciphers.aead import AESGCM

phone = os.environ.get("SEED_ADMIN_PHONE", "13800000001").strip()
password = os.environ.get("SEED_ADMIN_PASSWORD", "AdminPass1")
name = os.environ.get("SEED_ADMIN_NAME", "系统超管").strip()
db_url = os.environ["SEED_DATABASE_URL"]
psql = os.environ["PSQL_BIN"]

assert re.fullmatch(r"1[3-9]\d{9}", phone)
m = int(os.environ.get("PASSWORD_HASH_MEMORY_KIB", "19456"))
t = int(os.environ.get("PASSWORD_HASH_ITERATIONS", "2"))
p = int(os.environ.get("PASSWORD_HASH_PARALLELISM", "1"))
pwd_hash = hash_secret(
    password.encode(), os.urandom(16), time_cost=t, memory_cost=m, parallelism=p, hash_len=32, type=Type.ID
).decode()

raw_key = os.environ.get("PHONE_ENCRYPTION_KEY", "").strip()
if not raw_key:
    key = hashlib.sha256(b"hope-dev-phone-encryption-key-change-me").digest()
elif len(raw_key) == 64 and re.fullmatch(r"[0-9a-fA-F]{64}", raw_key):
    key = bytes.fromhex(raw_key)
else:
    key = hashlib.sha256(raw_key.encode()).digest()

nonce = os.urandom(12)
ct = AESGCM(key).encrypt(nonce, phone.encode(), None)
cipher_text = f"v1:{nonce.hex()}:{ct.hex()}"
phone_hash = hashlib.sha256(phone.encode()).hexdigest()
phone_masked = f"{phone[:3]}****{phone[-4:]}"

sql = f"""
INSERT INTO admin_user (
  name, phone_cipher, phone_hash, phone_masked, password_hash, password_history,
  role_id, is_super, status, must_change_password, failed_count, created_by
)
SELECT '{name}', '{cipher_text}', '{phone_hash}', '{phone_masked}', '{pwd_hash}', '[]'::jsonb,
       id, 1, 1, 0, 0, 1
FROM role WHERE code = 'super_admin'
ON CONFLICT (phone_hash) DO UPDATE SET
  name = EXCLUDED.name,
  phone_cipher = EXCLUDED.phone_cipher,
  phone_masked = EXCLUDED.phone_masked,
  password_hash = EXCLUDED.password_hash,
  role_id = EXCLUDED.role_id,
  status = 1,
  must_change_password = 0,
  failed_count = 0,
  locked_until = NULL,
  updated_at = now();
"""
subprocess.run([psql, db_url, "-v", "ON_ERROR_STOP=1", "-q"], input=sql, text=True, check=True)
print(f"seeded super admin {phone}")
