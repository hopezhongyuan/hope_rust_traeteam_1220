/**
 * 本地模拟微信支付回调构造器（仅限非生产本地预览 / e2e 使用，非真实微信支付）。
 * 使用后端 MockWechatPayGateway 内置测试密钥（crates/infra/src/order/wechat_pay.rs 已公开），
 * 严格按微信支付 API v3 协议执行 AES-256-GCM 加密与 RSA-SHA256 签名，最终请求真实
 * `POST /mp/payments/wechat/notify` 接口，由服务端验签、解密与幂等状态机记账。
 */
import crypto from 'node:crypto';

const MOCK_API_V3_KEY = '0123456789abcdef0123456789abcdef';
const MOCK_MCH_ID = '1900000109';
const MOCK_APP_ID = 'wxmockappid000001';
const MOCK_PLATFORM_SERIAL = 'MOCK_PLATFORM_SERIAL_001';

const MOCK_PLATFORM_PRIVATE_KEY = `-----BEGIN PRIVATE KEY-----
MIIEvgIBADANBgkqhkiG9w0BAQEFAASCBKgwggSkAgEAAoIBAQDa9rOA9dl7tdhF
yRJ+QNMY9/KRqZFZmSHEaZHUY8aUzCj1NbV5zsmSb8CVQ8RAMPvvuYqOaLwpgdf8
1W0PigsY8vmxj9gu6TNFu0lek2fthzNItK68JYwPItwIl0rHv5DGK7YQVVvXtql1
vy4daOD18lewlolyt95AOdGld6opFUX/NUo3LDnus1Gv6+q8hCe+0wCv8pXElCgC
Jo/I5/oetSwPsLRbEiNHsDNaQmJURULEOekExgp/o16uNuprgzFiOx3r5oYwdWuU
wBCCixfRZ3qw1zFJt/CkO7WgqvD7GxtMoiw1MuzDm8OlO9wegJrnvgAhurjYvBy8
pjEkKsJdAgMBAAECggEABnliY9cBE/MTvrZ8BT8h7rxQEAYBPfK06KONdAfyNG6X
7G4m3D/kvl9vBIrRJ+u620LzaZQHsjt8WSWvWJUGkHmIr/sWk4aCJVbtC66UlVWY
ytbKztXWXxEzC877X04W+AENXEzFzyo/tvNM6AI0mpkMhjRhQoLUv7Xl8LxJy/ae
xRcTccy7yhRiNkxifd3J3oW4JaBY8TpnI3BnQrl1Jm1WursxvXNbDr9SBY6DOASg
6S38SZOMb+yTjqX/v4O3BQzIM807l72eEDTmrrT1QcXd5sAWbvJfEkCFwL4MMVIC
GIdFZyLQ3etD+LhjqXuD5f5+3myjBp3mMkYqlJ7L8QKBgQD/u9G4QzyrOLVyKja4
AFGval24nMCBUN03d2QkAbiahEjGsJn1bUyh6Nn0sm6R7H3DnW4LwBwv9G5E6KwP
Bgv0tHa1l+Qhd21mPmsQNya8Mcj9PMUK9/1vKL5ym1pj+cUo2GqgS3rOkqXUuVor
73l2nRMigwKKEIKq3rFTp0pqsQKBgQDbMRQqjwL/yljcGKtqpsILbbZ9TbBesF/c
x3WawpC5OTDCgErEyeP0wbSvj77WgvLOR2iemx6SpTtP+VKoM3/R3UEv30wG3Ffx
A+YbmCnev0bPi6eC030BWbjo4qlfJZLthyjbsBbobHWqwOXEJkj7d8PA/swSegYk
2xnopXvlbQKBgQCyjLLvQNqR/UUKEZkkvOxLWitXYvIxF4FsYYpkbWMzVtrtBo5n
wck4XjgW1aHHdmOUeU1FHPtRLAr1R7Ihxyn/zyP2w7b++sBCG6BqsOb1jJj03kIA
14Z13u+hWwAwP0o9q2Q+yJRUuCTaMhNYC5o1i5O5i9jxBngEzvjmHC4j8QKBgQCt
QEC5Vuq+9diAt3seRIrR77kzl6mVXoGXB40cczdjQCIbSr5Oh2mH92fy8IKeGUkD
5Qt7eg6TSMj18JL14ibg4ap5xVzZe2aDWVqTaxWFO9kjiTYxQSroW1u9sBLB4vgc
iR2xb6Dbu4bSHcA+5yf+o+51aLAy1oJutUPoUIz6jQKBgC0JnfSWnDy8xyC//1q6
diG/m2tL5HPXSRXKdi2L5D3c+5Q5dw0B467s9yVPb+z4SZeAW8YTQ0RIQ0cAnOcs
LwNCAEXphFBtRXJrKnlIVn1Y1jT3bcI2h1+va0DEFBIXI+gl2PPc2LorDWxNQP2w
+AqT3yDp507dG9oYlGGAluQS
-----END PRIVATE KEY-----`;

export function buildMockNotifyRequest({ outTradeNo, transactionId, amountCents, tradeState = 'SUCCESS', forgedSignature = false }) {
  const txnId = transactionId || `420000${Date.now()}${crypto.randomInt(100000, 999999)}`;
  const transaction = {
    mchid: MOCK_MCH_ID,
    appid: MOCK_APP_ID,
    out_trade_no: String(outTradeNo),
    transaction_id: String(txnId),
    trade_type: 'JSAPI',
    trade_state: tradeState,
    trade_state_desc: tradeState === 'SUCCESS' ? '支付成功' : tradeState,
    success_time: new Date().toISOString(),
    payer: { openid: 'mock-openid' },
    amount: { total: Number(amountCents), payer_total: Number(amountCents), currency: 'CNY' },
  };
  const nonce = crypto.randomBytes(6).toString('hex'); // 12 字符，与后端校验一致
  const associatedData = 'transaction';
  const cipher = crypto.createCipheriv('aes-256-gcm', Buffer.from(MOCK_API_V3_KEY, 'utf8'), Buffer.from(nonce, 'utf8'));
  cipher.setAAD(Buffer.from(associatedData, 'utf8'));
  const encrypted = Buffer.concat([cipher.update(JSON.stringify(transaction), 'utf8'), cipher.final()]);
  const ciphertext = Buffer.concat([encrypted, cipher.getAuthTag()]).toString('base64');

  const body = JSON.stringify({
    id: `mock-notify-${crypto.randomBytes(6).toString('hex')}`,
    create_time: new Date().toISOString(),
    resource_type: 'encrypt-resource',
    event_type: 'TRANSACTION.SUCCESS',
    summary: '支付成功',
    resource: {
      original_type: 'transaction',
      algorithm: 'AEAD_AES_256_GCM',
      ciphertext,
      associated_data: associatedData,
      nonce,
    },
  });
  const timestamp = String(Math.floor(Date.now() / 1000));
  const signNonce = crypto.randomBytes(16).toString('hex');
  const message = `${timestamp}\n${signNonce}\n${body}\n`;
  let signature = crypto.sign('RSA-SHA256', Buffer.from(message, 'utf8'), MOCK_PLATFORM_PRIVATE_KEY).toString('base64');
  if (forgedSignature) signature = Buffer.from('forged-signature-value').toString('base64');

  return {
    transactionId: txnId,
    rawBody: body,
    headers: {
      'Wechatpay-Timestamp': timestamp,
      'Wechatpay-Nonce': signNonce,
      'Wechatpay-Signature': signature,
      'Wechatpay-Serial': MOCK_PLATFORM_SERIAL,
    },
  };
}

export async function postMockNotify(apiBase, options) {
  const req = buildMockNotifyRequest(options);
  const res = await fetch(`${apiBase.replace(/\/$/, '')}/mp/payments/wechat/notify`, {
    method: 'POST',
    headers: { 'content-type': 'application/json', ...req.headers },
    body: req.rawBody,
  });
  return { status: res.status, body: await res.json().catch(() => ({})), transactionId: req.transactionId };
}
