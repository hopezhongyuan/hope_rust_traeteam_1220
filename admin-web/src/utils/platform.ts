import type {
  PlatformExpiryStatus,
  PlatformFieldView,
  PlatformGroupCode,
  PlatformSettingsResponse,
} from '../api/platform';

export interface PlatformFieldSpecMeta {
  key: string;
  group: PlatformGroupCode;
  dotKey: string;
  label: string;
  envName: string;
  sensitive: boolean;
  inputKind: 'text' | 'password' | 'private_key' | 'cert';
  ruleText: string;
}

export interface PlatformGroupMeta {
  group: PlatformGroupCode;
  title: string;
  shortTitle: string;
  groupKeyText: string;
  desc: string;
}

export const PLATFORM_GROUP_META: PlatformGroupMeta[] = [
  {
    group: 'miniprogram',
    title: '微信小程序',
    shortTitle: '小程序',
    groupKeyText: 'miniprogram · 2 字段',
    desc: '小程序登录与手机号授权依赖此组凭据；AppSecret 仅回显固定掩码，不回显明文。',
  },
  {
    group: 'pay',
    title: '微信支付',
    shortTitle: '支付',
    groupKeyText: 'pay · 6 字段',
    desc: '支付预支付、回调验签与退款依赖此组凭据；商户 API 私钥仅可上传替换，无查看、复制、下载入口。',
  },
  {
    group: 'share',
    title: '分享链接',
    shortTitle: '分享',
    groupKeyText: 'share · 1 字段',
    desc: '分销分享链接的基础域名；合法 http/https URL，不含用户信息、查询串或片段。',
  },
];

export const PLATFORM_FIELD_SPECS: PlatformFieldSpecMeta[] = [
  {
    key: 'wechat_app_id',
    group: 'miniprogram',
    dotKey: 'miniprogram.app_id',
    label: '小程序 AppID',
    envName: 'WECHAT_APP_ID',
    sensitive: false,
    inputKind: 'text',
    ruleText: 'wx 开头、至少 8 位、仅字母数字',
  },
  {
    key: 'wechat_app_secret',
    group: 'miniprogram',
    dotKey: 'miniprogram.app_secret',
    label: '小程序 AppSecret',
    envName: 'WECHAT_APP_SECRET',
    sensitive: true,
    inputKind: 'password',
    ruleText: '8–128 位可打印 ASCII，不含空白或占位符；留空保持原值',
  },
  {
    key: 'wechat_pay_mch_id',
    group: 'pay',
    dotKey: 'pay.mch_id',
    label: '微信支付商户号',
    envName: 'WECHAT_PAY_MCH_ID',
    sensitive: false,
    inputKind: 'text',
    ruleText: '恰好 10 位数字',
  },
  {
    key: 'wechat_pay_mch_serial_no',
    group: 'pay',
    dotKey: 'pay.mch_serial_no',
    label: '商户证书序列号',
    envName: 'WECHAT_PAY_MCH_SERIAL_NO',
    sensitive: false,
    inputKind: 'text',
    ruleText: '8–64 位十六进制字符',
  },
  {
    key: 'wechat_pay_private_key',
    group: 'pay',
    dotKey: 'pay.private_key',
    label: '商户 API 私钥',
    envName: 'WECHAT_PAY_PRIVATE_KEY',
    sensitive: true,
    inputKind: 'private_key',
    ruleText: 'PKCS#8 / PKCS#1 RSA 私钥 PEM，RSA ≥ 2048 位，≤8KB；不可查看 / 复制 / 下载',
  },
  {
    key: 'wechat_pay_api_v3_key',
    group: 'pay',
    dotKey: 'pay.api_v3_key',
    label: 'APIv3 密钥',
    envName: 'WECHAT_PAY_API_V3_KEY',
    sensitive: true,
    inputKind: 'password',
    ruleText: '恰好 32 字节 ASCII，不含空白 / 控制字符 / 占位符',
  },
  {
    key: 'wechat_pay_platform_public_key',
    group: 'pay',
    dotKey: 'pay.platform_cert',
    label: '微信支付平台证书 / 公钥',
    envName: 'WECHAT_PAY_PLATFORM_PUBLIC_KEY',
    sensitive: false,
    inputKind: 'cert',
    ruleText: 'X.509 CERTIFICATE 或 RSA 公钥 PEM，RSA ≥ 2048 位，≤16KB；过期禁止保存',
  },
  {
    key: 'wechat_pay_notify_url',
    group: 'pay',
    dotKey: 'pay.notify_url',
    label: '支付回调地址',
    envName: 'WECHAT_PAY_NOTIFY_URL',
    sensitive: false,
    inputKind: 'text',
    ruleText: '必须 https，有主机，路径非 / 且不含 ..、//、空白',
  },
  {
    key: 'share_link_base',
    group: 'share',
    dotKey: 'share.link_base',
    label: '分享链接基础域名',
    envName: 'SHARE_LINK_BASE',
    sensitive: false,
    inputKind: 'text',
    ruleText: '合法 http/https URL，有主机，无用户信息 / 查询串 / 片段，路径为空或 /',
  },
];

const SPEC_BY_KEY = new Map(PLATFORM_FIELD_SPECS.map((spec) => [spec.key, spec]));

export function canonicalPlatformFieldKey(raw: string): string | null {
  const trimmed = raw.trim();
  if (SPEC_BY_KEY.has(trimmed)) return trimmed;
  const lower = trimmed.toLowerCase();
  for (const spec of PLATFORM_FIELD_SPECS) {
    if (spec.envName.toLowerCase() === lower || spec.dotKey.toLowerCase() === lower) return spec.key;
  }
  const aliasMap: Record<string, string> = {
    'mp.app_id': 'wechat_app_id',
    'mp.app_secret': 'wechat_app_secret',
    'pay.platform_public_key': 'wechat_pay_platform_public_key',
    'share.link_base': 'share_link_base',
    'share.base_url': 'share_link_base',
  };
  return aliasMap[lower] || null;
}

export function fieldSpecOf(field: string): PlatformFieldSpecMeta | undefined {
  const key = canonicalPlatformFieldKey(field) || field;
  return SPEC_BY_KEY.get(key);
}

export const PRIVATE_KEY_MAX_BYTES = 8 * 1024;
export const PLATFORM_CERT_MAX_BYTES = 16 * 1024;
export const DELETE_CONFIRM_WORD = '确认删除';

const HIGH_RISK_FIELDS = new Set([
  'wechat_app_secret',
  'wechat_pay_mch_id',
  'wechat_pay_mch_serial_no',
  'wechat_pay_private_key',
  'wechat_pay_api_v3_key',
  'wechat_pay_platform_public_key',
]);

export function isHighRiskField(field: string): boolean {
  return HIGH_RISK_FIELDS.has(canonicalPlatformFieldKey(field) || field);
}

export function byteLength(value: string): number {
  return new TextEncoder().encode(value).length;
}

interface Tlv {
  tag: number;
  fullStart: number;
  start: number;
  end: number;
  next: number;
}

function readTlv(bytes: Uint8Array, offset: number): Tlv {
  if (offset >= bytes.length) throw new Error('DER 越界');
  const tag = bytes[offset];
  let len = bytes[offset + 1];
  if (len === undefined) throw new Error('DER 缺少长度');
  let pos = offset + 2;
  if (len & 0x80) {
    const count = len & 0x7f;
    if (count === 0 || count > 4 || pos + count > bytes.length) throw new Error('DER 长度非法');
    len = 0;
    for (let i = 0; i < count; i++) len = (len * 256) + bytes[pos + i];
    pos += count;
  }
  const end = pos + len;
  if (end > bytes.length) throw new Error('DER 内容越界');
  return { tag, fullStart: offset, start: pos, end, next: end };
}

function childrenOf(bytes: Uint8Array, tlv: Tlv): Tlv[] {
  const out: Tlv[] = [];
  let pos = tlv.start;
  while (pos < tlv.end) {
    const child = readTlv(bytes, pos);
    out.push(child);
    pos = child.next;
  }
  if (pos !== tlv.end) throw new Error('DER 子项不完整');
  return out;
}

function integerBitLength(bytes: Uint8Array, tlv: Tlv): number {
  if (tlv.tag !== 0x02) throw new Error('期望 INTEGER');
  let start = tlv.start;
  while (start < tlv.end - 1 && bytes[start] === 0) start++;
  const len = tlv.end - start;
  if (len <= 0) return 0;
  return (len - 1) * 8 + (32 - Math.clz32(bytes[start]));
}

function base64ToBytes(base64: string): Uint8Array {
  const bin = atob(base64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

function decodePem(pem: string, allowedLabels: string[]): { label: string; der: Uint8Array } {
  const trimmed = pem.replace(/\\n/g, '\n').trim();
  const match = /^-----BEGIN ([A-Z0-9 ]+)-----\s*([\s\S]*?)\s*-----END \1-----$/.exec(trimmed);
  if (!match) throw new Error('PEM 结构不完整');
  const label = match[1].trim();
  if (!allowedLabels.includes(label)) throw new Error('PEM 类型不受支持');
  const body = match[2].replace(/\s+/g, '');
  if (!body || !/^[A-Za-z0-9+/]+={0,2}$/.test(body)) throw new Error('PEM Base64 非法');
  const der = base64ToBytes(body);
  if (!der.length) throw new Error('PEM 内容为空');
  return { label, der };
}

function parsePkcs1RsaBits(der: Uint8Array): number {
  const outer = readTlv(der, 0);
  if (outer.tag !== 0x30 || outer.next !== der.length) throw new Error('非 RSA 序列');
  const seq = childrenOf(der, outer);
  if (seq.length < 2) throw new Error('RSA 字段不足');
  return integerBitLength(der, seq[1]);
}

function parsePkcs8RsaBits(der: Uint8Array): number {
  const outer = readTlv(der, 0);
  if (outer.tag !== 0x30) throw new Error('非 PKCS#8 序列');
  const seq = childrenOf(der, outer);
  if (seq.length < 3 || seq[0].tag !== 0x02 || seq[1].tag !== 0x30 || seq[2].tag !== 0x04) {
    throw new Error('PKCS#8 结构不合法');
  }
  return parsePkcs1RsaBits(der.subarray(seq[2].start, seq[2].end));
}

function parseSpkiRsaBits(der: Uint8Array): number {
  const outer = readTlv(der, 0);
  if (outer.tag !== 0x30) throw new Error('非公钥序列');
  const seq = childrenOf(der, outer);
  if (seq.length < 2 || seq[1].tag !== 0x03 || der[seq[1].start] !== 0) throw new Error('SPKI 结构不合法');
  const pkcs1 = der.subarray(seq[1].start + 1, seq[1].end);
  const pubOuter = readTlv(pkcs1, 0);
  const pubSeq = childrenOf(pkcs1, pubOuter);
  if (pubOuter.tag !== 0x30 || pubSeq.length < 2) throw new Error('RSA 公钥结构不合法');
  return integerBitLength(pkcs1, pubSeq[0]);
}

export interface PrivateKeyInspection {
  pemType: string;
  rsaBits: number;
}

export function inspectPrivateKeyText(raw: string): PrivateKeyInspection {
  if (!raw.includes('PRIVATE KEY') || /-----BEGIN [A-Z ]*CERTIFICATE-----/.test(raw)) {
    throw new Error('私钥须为 PEM 私钥且不得包含证书内容');
  }
  const { label, der } = decodePem(raw, ['PRIVATE KEY', 'RSA PRIVATE KEY']);
  const rsaBits = label === 'RSA PRIVATE KEY' ? parsePkcs1RsaBits(der) : parsePkcs8RsaBits(der);
  if (rsaBits < 512) throw new Error('未能解析 RSA 模数位数');
  return { pemType: label, rsaBits };
}

export interface PlatformKeyInspection {
  pemType: string;
  rsaBits: number;
  serialNo?: string;
  notBefore?: string;
  notAfter?: string;
  notBeforeMs?: number;
  notAfterMs?: number;
}

function parseAsn1Time(bytes: Uint8Array, tlv: Tlv): { iso: string; ms: number } {
  const s = new TextDecoder().decode(bytes.subarray(tlv.start, tlv.end));
  let y: number;
  let rest: string;
  if (tlv.tag === 0x17) {
    y = Number(s.slice(0, 2)) >= 50 ? 1900 + Number(s.slice(0, 2)) : 2000 + Number(s.slice(0, 2));
    rest = s.slice(2);
  } else if (tlv.tag === 0x18) {
    y = Number(s.slice(0, 4));
    rest = s.slice(4);
  } else {
    throw new Error('未知时间格式');
  }
  const m = /^(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})(?:\.\d+)?(Z|[+-]\d{4})$/.exec(rest);
  if (!m) throw new Error('时间格式不合法');
  const mo = Number(m[1]);
  const day = Number(m[2]);
  const hour = Number(m[3]);
  const minute = Number(m[4]);
  const sec = Number(m[5]);
  let ms = Date.UTC(y, mo - 1, day, hour, minute, sec);
  const tz = m[6] || 'Z';
  if (tz !== 'Z') {
    const sign = tz[0] === '-' ? -1 : 1;
    const offMin = Number(tz.slice(1, 3)) * 60 + Number(tz.slice(3, 5));
    ms -= sign * offMin * 60_000;
  }
  if (Number.isNaN(ms)) throw new Error('时间超出范围');
  return { iso: new Date(ms).toISOString(), ms };
}

export function inspectPlatformKeyText(raw: string): PlatformKeyInspection {
  if (/-----BEGIN [A-Z ]*PRIVATE KEY-----/.test(raw)) {
    throw new Error('平台证书 / 公钥文件不能包含私钥内容');
  }
  const { label, der } = decodePem(raw, ['CERTIFICATE', 'PUBLIC KEY', 'RSA PUBLIC KEY']);
  if (label === 'PUBLIC KEY') {
    return { pemType: 'public_key', rsaBits: parseSpkiRsaBits(der) };
  }
  if (label === 'RSA PUBLIC KEY') {
    const outer = readTlv(der, 0);
    const seq = childrenOf(der, outer);
    if (seq.length < 2) throw new Error('RSA 公钥结构不合法');
    return { pemType: 'public_key', rsaBits: integerBitLength(der, seq[0]) };
  }

  const outer = readTlv(der, 0);
  if (outer.tag !== 0x30 || outer.next !== der.length) throw new Error('X.509 证书外层结构非法');
  const certSeq = childrenOf(der, outer);
  if (certSeq.length < 1 || certSeq[0].tag !== 0x30) throw new Error('X.509 TBS 缺失');
  const tbs = childrenOf(der, certSeq[0]);
  if (tbs.length < 6) throw new Error('X.509 TBS 结构非法');
  let idx = tbs[0].tag === 0xa0 ? 1 : 0;
  const serialTlv = tbs[idx++];
  if (serialTlv.tag !== 0x02) throw new Error('缺少证书序列号');
  idx += 2; // signature AlgorithmIdentifier, issuer Name
  const validityTlv = tbs[idx++];
  if (!validityTlv || validityTlv.tag !== 0x30) throw new Error('缺少有效期字段');
  const validity = childrenOf(der, validityTlv);
  if (validity.length < 2) throw new Error('有效期字段不完整');
  const notBefore = parseAsn1Time(der, validity[0]);
  const notAfter = parseAsn1Time(der, validity[1]);
  idx++; // subject Name
  const spkiTlv = tbs[idx];
  if (!spkiTlv || spkiTlv.tag !== 0x30) throw new Error('缺少公钥信息');
  let serialStart = serialTlv.start;
  while (serialStart < serialTlv.end - 1 && der[serialStart] === 0) serialStart++;
  let serialHex = '';
  for (let i = serialStart; i < serialTlv.end; i++) serialHex += der[i].toString(16).padStart(2, '0');
  return {
    pemType: 'certificate',
    rsaBits: parseSpkiRsaBits(der.subarray(spkiTlv.fullStart, spkiTlv.end)),
    serialNo: serialHex.toUpperCase(),
    notBefore: notBefore.iso,
    notAfter: notAfter.iso,
    notBeforeMs: notBefore.ms,
    notAfterMs: notAfter.ms,
  };
}

const DAY_MS = 86_400_000;

export function computeExpiryStatus(notAfterMs: number | undefined, nowMs = Date.now()): PlatformExpiryStatus {
  if (!notAfterMs) return 'no_expiry';
  const delta = notAfterMs - nowMs;
  if (delta <= 0) return 'expired';
  if (delta <= 7 * DAY_MS) return 'warn_7d';
  if (delta <= 30 * DAY_MS) return 'warn_30d';
  return 'valid';
}

export const RULE_MESSAGES: Record<string, string> = {
  EMPTY_VALUE: '该字段不能为空；清空库内值请使用删除入口',
  APP_ID_FORMAT: 'AppID 须以 wx 开头、至少 8 位且仅含字母数字',
  APP_SECRET_LENGTH: 'AppSecret 须为 8–128 位可打印 ASCII，且不含空白或占位符',
  MCH_ID_FORMAT: '商户号须为恰好 10 位数字',
  MCH_SERIAL_HEX: '商户证书序列号须为 8–64 位十六进制字符',
  API_V3_KEY_LENGTH: 'APIv3 密钥须为恰好 32 字节 ASCII，且不含空白或占位符',
  PRIVATE_KEY_PEM: '私钥须为可解析的 PKCS#8 或 PKCS#1 RSA 私钥 PEM（不含证书）',
  PRIVATE_KEY_RSA_BITS: '私钥 RSA 位数不得低于 2048 位',
  PLATFORM_KEY_PARSE: '平台证书须为可解析的 X.509 CERTIFICATE，或 RSA 公钥 PEM（不含私钥）',
  PLATFORM_KEY_RSA_BITS: '平台证书 / 公钥 RSA 位数不得低于 2048 位',
  PLATFORM_CERT_EXPIRED: '平台证书已过期，禁止保存',
  PLATFORM_CERT_NOT_YET_VALID: '平台证书尚未生效，禁止保存',
  NOTIFY_URL_HTTPS: '支付回调地址必须使用 https 协议且包含合法主机',
  NOTIFY_URL_PATH: '支付回调地址路径须非 /，且不含 ..、//、空白或非法字符',
  SHARE_LINK_BASE_FORMAT: '分享域名须为合法 http/https URL（无用户信息、查询串、片段，路径为空或 /）',
  VALUE_TOO_LONG: '字段内容超出大小限制',
};

export function ruleMessage(rule: string, fallback = '字段格式不符合要求'): string {
  return RULE_MESSAGES[rule] || fallback;
}

export interface FieldValidationResult {
  valid: boolean;
  error: string;
  rule?: string;
  code?: string;
  info?: {
    rsaBits?: number;
    pemType?: string;
    serialNo?: string;
    notBefore?: string;
    notAfter?: string;
    daysRemaining?: number;
    expiryStatus?: PlatformExpiryStatus;
  };
}

function okResult(info?: FieldValidationResult['info']): FieldValidationResult {
  return { valid: true, error: '', info };
}

function failResult(rule: string, error?: string, code = 'PLATFORM_FIELD_INVALID'): FieldValidationResult {
  return { valid: false, rule, code, error: error || ruleMessage(rule) };
}

/** 本地字段格式校验；留空（空串或全空白）视为「保持原值」，返回通过且不产生提交值。 */
export function validateFieldInput(field: string, raw: string, nowMs = Date.now()): FieldValidationResult {
  const key = canonicalPlatformFieldKey(field) || field;
  const trimmed = raw.trim();
  if (!trimmed) return okResult();

  if (raw.includes('<') || raw.includes('>')) {
    if (key !== 'wechat_pay_private_key' && key !== 'wechat_pay_platform_public_key') {
      return failResult('PLACEHOLDER', '字段不能包含 <...> 占位符标记');
    }
  }

  switch (key) {
    case 'wechat_app_id':
      if (!/^wx[A-Za-z0-9]{6,}$/.test(trimmed)) return failResult('APP_ID_FORMAT');
      return okResult();
    case 'wechat_app_secret':
      if (byteLength(trimmed) < 8 || byteLength(trimmed) > 128 || !/^[\x21-\x7e]+$/.test(trimmed)) {
        return failResult('APP_SECRET_LENGTH');
      }
      return okResult();
    case 'wechat_pay_mch_id':
      if (!/^\d{10}$/.test(trimmed)) return failResult('MCH_ID_FORMAT');
      return okResult();
    case 'wechat_pay_mch_serial_no':
      if (!/^[0-9a-fA-F]{8,64}$/.test(trimmed)) return failResult('MCH_SERIAL_HEX');
      return okResult();
    case 'wechat_pay_api_v3_key':
      if (byteLength(trimmed) !== 32 || !/^[\x21-\x7e]{32}$/.test(trimmed)) {
        return failResult('API_V3_KEY_LENGTH');
      }
      return okResult();
    case 'wechat_pay_private_key': {
      if (byteLength(raw) > PRIVATE_KEY_MAX_BYTES) {
        return failResult('VALUE_TOO_LONG', '私钥内容不能超过 8KB', 'PLATFORM_FILE_TOO_LARGE');
      }
      try {
        const info = inspectPrivateKeyText(raw);
        if (info.rsaBits < 2048) return failResult('PRIVATE_KEY_RSA_BITS');
        return okResult({ rsaBits: info.rsaBits, pemType: info.pemType });
      } catch {
        return failResult('PRIVATE_KEY_PEM');
      }
    }
    case 'wechat_pay_platform_public_key': {
      if (byteLength(raw) > PLATFORM_CERT_MAX_BYTES) {
        return failResult('VALUE_TOO_LONG', '平台证书内容不能超过 16KB', 'PLATFORM_FILE_TOO_LARGE');
      }
      try {
        const info = inspectPlatformKeyText(raw);
        if (info.rsaBits < 2048) return failResult('PLATFORM_KEY_RSA_BITS');
        if (info.notBeforeMs !== undefined && info.notBeforeMs > nowMs) {
          return failResult('PLATFORM_CERT_NOT_YET_VALID', RULE_MESSAGES.PLATFORM_CERT_NOT_YET_VALID, 'PLATFORM_CERT_NOT_YET_VALID');
        }
        if (info.notAfterMs !== undefined && info.notAfterMs <= nowMs) {
          return failResult('PLATFORM_CERT_EXPIRED', RULE_MESSAGES.PLATFORM_CERT_EXPIRED, 'PLATFORM_CERT_EXPIRED');
        }
        const expiryStatus = computeExpiryStatus(info.notAfterMs, nowMs);
        const daysRemaining = info.notAfterMs === undefined
          ? undefined
          : info.notAfterMs - nowMs < 0
            ? Math.ceil((info.notAfterMs - nowMs) / DAY_MS)
            : Math.floor((info.notAfterMs - nowMs) / DAY_MS);
        return okResult({
          rsaBits: info.rsaBits,
          pemType: info.pemType,
          serialNo: info.serialNo,
          notBefore: info.notBefore,
          notAfter: info.notAfter,
          daysRemaining,
          expiryStatus,
        });
      } catch {
        return failResult('PLATFORM_KEY_PARSE');
      }
    }
    case 'wechat_pay_notify_url': {
      if (/\s/.test(raw) || raw.includes('<') || raw.includes('>')) return failResult('NOTIFY_URL_HTTPS');
      try {
        const u = new URL(trimmed);
        if (u.protocol !== 'https:' || !u.hostname) return failResult('NOTIFY_URL_HTTPS');
        if (u.username || u.password) return failResult('NOTIFY_URL_HTTPS');
      } catch {
        return failResult('NOTIFY_URL_HTTPS');
      }
      const u = new URL(trimmed);
      const p = u.pathname;
      if (
        p.length <= 1 ||
        p.includes('..') ||
        p.includes('//') ||
        !p.split('').every((ch) => /[A-Za-z0-9/_\-.~%]/.test(ch))
      ) {
        return failResult('NOTIFY_URL_PATH');
      }
      return okResult();
    }
    case 'share_link_base': {
      if (/\s/.test(raw) || raw.includes('<') || raw.includes('>')) return failResult('SHARE_LINK_BASE_FORMAT');
      try {
        const u = new URL(trimmed);
        if (u.protocol !== 'http:' && u.protocol !== 'https:') return failResult('SHARE_LINK_BASE_FORMAT');
        if (!u.hostname || u.username || u.password || u.search || u.hash) return failResult('SHARE_LINK_BASE_FORMAT');
        if (u.pathname !== '' && u.pathname !== '/') return failResult('SHARE_LINK_BASE_FORMAT');
        return okResult();
      } catch {
        return failResult('SHARE_LINK_BASE_FORMAT');
      }
    }
    default:
      return { valid: false, rule: 'UNKNOWN_FIELD', code: 'UNKNOWN_PLATFORM_FIELD', error: '未知的平台参数字段' };
  }
}

export function validateGroupInputs(
  fields: Array<{ key: string }>,
  values: Record<string, string>,
  nowMs = Date.now(),
): Record<string, string> {
  const errors: Record<string, string> = {};
  for (const f of fields) {
    const res = validateFieldInput(f.key, values[f.key] ?? '', nowMs);
    if (!res.valid) errors[f.key] = res.error;
  }
  return errors;
}

/** 仅收集非空的新值：敏感字段与非敏感字段留空均表示保持原值，绝不提交空字符串。 */
export function buildGroupSubmitValues(values: Record<string, string>): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [k, v] of Object.entries(values)) {
    if (v.trim() !== '') out[k] = v;
  }
  return out;
}

export function validateFileSelection(field: string, fileName: string, sizeBytes: number): string {
  const key = canonicalPlatformFieldKey(field) || field;
  const lower = fileName.toLowerCase();
  if (key === 'wechat_pay_private_key') {
    if (!/\.(pem|key)$/.test(lower)) return '商户 API 私钥仅接受 .pem / .key 文件（不支持 .p12 / .pfx / .zip / .der）';
    if (sizeBytes > PRIVATE_KEY_MAX_BYTES) return '私钥文件大小不能超过 8KB';
    return '';
  }
  if (key === 'wechat_pay_platform_public_key') {
    if (!/\.(pem|cer)$/.test(lower)) return '平台证书仅接受 .pem / .cer 文件（不支持 .p12 / .pfx / .zip / .der）';
    if (sizeBytes > PLATFORM_CERT_MAX_BYTES) return '平台证书文件大小不能超过 16KB';
    return '';
  }
  return '该字段不支持文件选择';
}

export function sourceText(source: string | undefined): string {
  if (source === 'db') return '库内配置';
  if (source === 'env') return '环境变量';
  return '未配置';
}

export function sourceChipClass(source: string | undefined): string {
  if (source === 'db') return 'chip-blue';
  if (source === 'env') return 'chip-gray';
  return 'chip-gray';
}

export function formatDateTimeZh(iso: string | null | undefined): string {
  if (!iso) return '—';
  const ts = Date.parse(iso);
  if (Number.isNaN(ts)) return '—';
  const d = new Date(ts);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

export function certExpiryBadge(
  metadata?: PlatformFieldView['metadata'],
  nowMs = Date.now(),
): { label: string; chipClass: string; status: PlatformExpiryStatus | 'none'; daysRemaining?: number } {
  if (!metadata || (!metadata.expiry_status && !metadata.not_after)) {
    return { label: metadata?.pem_type === 'public_key' ? '公钥（无有效期）' : '—', chipClass: 'chip-gray', status: 'none' };
  }
  const status = metadata.expiry_status || computeExpiryStatus(metadata.not_after ? Date.parse(metadata.not_after) : undefined, nowMs);
  const days = metadata.days_remaining;
  switch (status) {
    case 'warn_30d':
      return { label: '30 天内过期', chipClass: 'chip-amber', status, daysRemaining: days };
    case 'warn_7d':
      return { label: '7 天内过期', chipClass: 'chip-red', status, daysRemaining: days };
    case 'expired':
      return { label: '证书已过期', chipClass: 'chip-red', status, daysRemaining: days };
    case 'valid':
      return { label: '证书正常', chipClass: 'chip-green', status, daysRemaining: days };
    default:
      return { label: '公钥（无有效期）', chipClass: 'chip-gray', status: 'no_expiry' };
  }
}

export function fieldDisplayValue(field: PlatformFieldView): { primary: string; secondary: string } {
  const spec = fieldSpecOf(field.field);
  const meta = field.metadata;
  if (field.field === 'wechat_pay_private_key') {
    if (!field.configured) return { primary: '未配置', secondary: '仅超管可上传或替换 · 不可查看 / 下载' };
    return {
      primary: '已上传 · 不可查看',
      secondary: `${meta?.rsa_bits ? `RSA ${meta.rsa_bits} 位` : 'RSA 私钥'} · 不可复制 / 下载`,
    };
  }
  if (field.sensitive) {
    if (!field.configured) return { primary: '未配置', secondary: '留空保持原值，不以空串覆盖' };
    return { primary: field.masked || '********', secondary: '已配置 · 固定掩码回显，不含明文或长度信息' };
  }
  if (spec?.inputKind === 'cert') {
    if (!field.configured) return { primary: '未配置', secondary: '仅展示解析元数据，不回显 PEM、不提供下载' };
    if (meta?.serial_no) {
      const badge = certExpiryBadge(meta);
      return {
        primary: meta.serial_no,
        secondary: `${meta.rsa_bits ? `RSA ${meta.rsa_bits} 位 · ` : ''}有效期至 ${formatDateTimeZh(meta.not_after)}${badge.daysRemaining !== undefined ? ` · 剩余 ${badge.daysRemaining} 天` : ''}`,
      };
    }
    return { primary: '已配置平台公钥', secondary: `${meta?.rsa_bits ? `RSA ${meta.rsa_bits} 位 · ` : ''}公钥 PEM（无有效期） · 仅展示元数据` };
  }
  if (!field.configured || field.source === 'missing') return { primary: '未配置', secondary: '库内与环境变量均未配置' };
  return { primary: field.masked || '已配置', secondary: '当前生效值 · 掩码回显' };
}

export interface GroupStatusInfo {
  text: '未配置' | '部分配置' | '已配置' | '自检失败' | '主密钥故障';
  chipClass: string;
  configuredCount: number;
  totalCount: number;
  dbCount: number;
  envCount: number;
}

export function computeGroupStatus(
  group: PlatformGroupCode,
  settings: PlatformSettingsResponse | null,
  decryptFailed = false,
): GroupStatusInfo {
  const fields = settings?.groups.find((g) => g.group === group)?.fields || [];
  const totalCount = fields.length;
  const configuredCount = fields.filter((f) => f.configured).length;
  const dbCount = fields.filter((f) => f.source === 'db').length;
  const envCount = fields.filter((f) => f.source === 'env').length;
  if (decryptFailed) return { text: '主密钥故障', chipClass: 'chip-red', configuredCount, totalCount, dbCount, envCount };
  if (totalCount === 0 || configuredCount === 0) return { text: '未配置', chipClass: 'chip-gray', configuredCount, totalCount, dbCount, envCount };
  if (configuredCount < totalCount) return { text: '部分配置', chipClass: 'chip-amber', configuredCount, totalCount, dbCount, envCount };
  const fieldKeys = new Set(fields.map((f) => f.field));
  const failed = (settings?.last_self_check.items || []).some(
    (item) => item.status === 'fail' && Boolean(item.field && fieldKeys.has(item.field)),
  );
  if (failed) return { text: '自检失败', chipClass: 'chip-red', configuredCount, totalCount, dbCount, envCount };
  return { text: '已配置', chipClass: 'chip-green', configuredCount, totalCount, dbCount, envCount };
}

export function selfCheckOverallLabel(overall: string | undefined): string {
  if (overall === 'pass') return '通过';
  if (overall === 'warn') return '通过（带预警）';
  if (overall === 'fail') return '失败';
  return '未验证';
}

export function selfCheckItemBadge(status: string): { text: '通过' | '失败' | '预警' | '未验证'; chipClass: string } {
  if (status === 'pass') return { text: '通过', chipClass: 'chip-green' };
  if (status === 'fail') return { text: '失败', chipClass: 'chip-red' };
  if (status === 'warn') return { text: '预警', chipClass: 'chip-amber' };
  return { text: '未验证', chipClass: 'chip-gray' };
}

const SERVER_CODE_MESSAGES: Record<string, string> = {
  PLATFORM_CERT_EXPIRED: RULE_MESSAGES.PLATFORM_CERT_EXPIRED,
  PLATFORM_CERT_NOT_YET_VALID: RULE_MESSAGES.PLATFORM_CERT_NOT_YET_VALID,
  PLATFORM_FILE_TOO_LARGE: '内容超出大小限制（私钥 ≤8KB，平台证书 ≤16KB）',
  INTERNAL_ERROR: '服务端数据库写入异常，事务已回滚且未产生部分写入，请稍后重试（INTERNAL_ERROR）',
  SUPER_ADMIN_ONLY: '平台参数写操作仅超级管理员可执行（SUPER_ADMIN_ONLY）',
  CONFIRM_REQUIRED: '删除需要显式确认参数 confirm=true（CONFIRM_REQUIRED）',
  PLATFORM_CONFIG_NOT_FOUND: '该字段当前无库内配置可删除（PLATFORM_CONFIG_NOT_FOUND），配置未变更',
  UNKNOWN_PLATFORM_FIELD: '未知的平台参数字段（UNKNOWN_PLATFORM_FIELD）',
  PLATFORM_SECRET_DECRYPT_FAILED: '库内密文解密失败（PLATFORM_SECRET_DECRYPT_FAILED），不回落环境变量，请联系技术处理',
};

/** 将服务端错误安全映射为字段级错误文案：不回显提交值、密文或用户输入片段。 */
export function extractServerFieldErrors(
  err: { code?: string; field?: string | null; details?: Record<string, unknown> | null },
): Record<string, string> {
  const out: Record<string, string> = {};
  const details = err.details || {};
  const rawField = (typeof err.field === 'string' && err.field) || (typeof details.field === 'string' ? details.field : '');
  const key = rawField ? canonicalPlatformFieldKey(rawField) || rawField : '';
  const rule = typeof details.rule === 'string' ? details.rule : '';
  const code = err.code || '';

  if (key && fieldSpecOf(key)) {
    const message = rule
      ? ruleMessage(rule, RULE_MESSAGES[code] || SERVER_CODE_MESSAGES[code] || '字段格式不符合要求')
      : ruleMessage(code, SERVER_CODE_MESSAGES[code] || '字段格式不符合要求');
    out[key] = message;
    return out;
  }
  if (Array.isArray(details.error_fields)) {
    for (const item of details.error_fields) {
      if (typeof item !== 'string') continue;
      const k = canonicalPlatformFieldKey(item);
      if (k) out[k] = SERVER_CODE_MESSAGES[code] || '本地自检未通过（字段已回滚）';
    }
  }
  return out;
}

export function serverFormErrorMessage(err: { status: number; code?: string; message?: string }): string {
  if (err.code && SERVER_CODE_MESSAGES[err.code]) return SERVER_CODE_MESSAGES[err.code];
  if (err.code === 'NETWORK_ERROR' || err.status === 0) return '网络连接失败，提交结果待确认';
  if (err.status === 401) return '登录状态已失效，请重新登录';
  return '保存请求被服务端拒绝，本次未产生部分写入';
}
