import { describe, expect, it } from 'vitest';
import type { PlatformFieldView, PlatformSettingsResponse } from '../../api/platform';
import {
  buildGroupSubmitValues,
  canonicalPlatformFieldKey,
  certExpiryBadge,
  computeExpiryStatus,
  computeGroupStatus,
  DELETE_CONFIRM_WORD,
  extractServerFieldErrors,
  fieldDisplayValue,
  inspectPlatformKeyText,
  inspectPrivateKeyText,
  isHighRiskField,
  selfCheckItemBadge,
  selfCheckOverallLabel,
  serverFormErrorMessage,
  sourceChipClass,
  sourceText,
  validateFieldInput,
  validateFileSelection,
  validateGroupInputs,
} from '../platform';
import {
  CERT_EXPIRED,
  CERT_VALID_60D,
  CERT_WARN_30D_18D,
  CERT_WARN_7D_5D,
  RSA_PKCS1_PRIVATE_KEY_2048,
  RSA_PRIVATE_KEY_1024,
  RSA_PRIVATE_KEY_2048,
} from './platformFixtures';

const DAY = 86_400_000;

function mkField(partial: Partial<PlatformFieldView> & { field: string; group: string }): PlatformFieldView {
  return {
    label: partial.field,
    sensitive: false,
    configured: false,
    masked: null,
    source: 'missing',
    ...partial,
  };
}

describe('平台参数 key 归一化与来源格式化', () => {
  it('规范 key、点分别名与环境变量名映射到后端规范字段', () => {
    expect(canonicalPlatformFieldKey('miniprogram.app_id')).toBe('wechat_app_id');
    expect(canonicalPlatformFieldKey('mp.app_secret')).toBe('wechat_app_secret');
    expect(canonicalPlatformFieldKey('pay.platform_cert')).toBe('wechat_pay_platform_public_key');
    expect(canonicalPlatformFieldKey('share.link_base')).toBe('share_link_base');
    expect(canonicalPlatformFieldKey('share.share_link_base')).toBeNull();
    expect(canonicalPlatformFieldKey('WECHAT_PAY_MCH_ID')).toBe('wechat_pay_mch_id');
    expect(canonicalPlatformFieldKey('unknown_field')).toBeNull();
  });

  it('来源标签与徽标颜色固定', () => {
    expect(sourceText('db')).toBe('库内配置');
    expect(sourceText('env')).toBe('环境变量');
    expect(sourceText('missing')).toBe('未配置');
    expect(sourceChipClass('db')).toBe('chip-blue');
    expect(sourceChipClass('env')).toBe('chip-gray');
  });

  it('敏感字段与私钥展示不回显明文或 PEM，私钥无查看/复制/下载文案', () => {
    const secret = mkField({ field: 'wechat_app_secret', group: 'miniprogram', sensitive: true, configured: true, masked: '********', source: 'db' });
    const secretDisplay = fieldDisplayValue(secret);
    expect(secretDisplay.primary).toBe('********');
    expect(secretDisplay.primary).not.toContain('envAppSecret');

    const key = mkField({
      field: 'wechat_pay_private_key',
      group: 'pay',
      sensitive: true,
      configured: true,
      masked: '********',
      source: 'db',
      metadata: { pem_type: 'PRIVATE KEY', rsa_bits: 2048 },
    });
    const keyDisplay = fieldDisplayValue(key);
    expect(keyDisplay.primary).toContain('不可查看');
    expect(keyDisplay.secondary).toContain('RSA 2048 位');
    expect(keyDisplay.secondary).toContain('下载');
    expect(JSON.stringify(keyDisplay)).not.toContain('BEGIN');
  });

  it('高危字段识别与移除确认词固定且与移除库内覆盖值一致', () => {
    expect(isHighRiskField('pay.private_key')).toBe(true);
    expect(isHighRiskField('wechat_pay_api_v3_key')).toBe(true);
    expect(isHighRiskField('pay.notify_url')).toBe(false);
    expect(DELETE_CONFIRM_WORD).toBe('确认移除');
    expect(DELETE_CONFIRM_WORD).not.toBe('确认删除');
    expect(DELETE_CONFIRM_WORD).toContain('移除');
  });
});

describe('平台参数本地字段校验', () => {
  it('AppID 规则与留空保持原值', () => {
    expect(validateFieldInput('wechat_app_id', '').valid).toBe(true);
    expect(validateFieldInput('wechat_app_id', '   ').valid).toBe(true);
    expect(validateFieldInput('wechat_app_id', 'wx12345678').valid).toBe(true);
    const bad = validateFieldInput('wechat_app_id', 'bad-id');
    expect(bad.valid).toBe(false);
    expect(bad.rule).toBe('APP_ID_FORMAT');
    expect(validateFieldInput('wechat_app_id', 'wx123').valid).toBe(false);
  });

  it('AppSecret、商户号、序列号、APIv3 精确校验且不回显原值', () => {
    expect(validateFieldInput('wechat_app_secret', 'Secret123456').valid).toBe(true);
    expect(validateFieldInput('wechat_app_secret', 'short').rule).toBe('APP_SECRET_LENGTH');
    expect(validateFieldInput('wechat_app_secret', 'has space123').valid).toBe(false);
    expect(validateFieldInput('wechat_app_secret', '<placeholder>').valid).toBe(false);

    expect(validateFieldInput('wechat_pay_mch_id', '1234567890').valid).toBe(true);
    expect(validateFieldInput('wechat_pay_mch_id', '123456').rule).toBe('MCH_ID_FORMAT');
    expect(validateFieldInput('wechat_pay_mch_id', '12345678901').valid).toBe(false);

    expect(validateFieldInput('wechat_pay_mch_serial_no', '1A2B3C4D5E6F7081').valid).toBe(true);
    expect(validateFieldInput('wechat_pay_mch_serial_no', 'not-hex-serial').rule).toBe('MCH_SERIAL_HEX');

    const apiKey = '0123456789abcdef0123456789abcdef';
    expect(apiKey.length).toBe(32);
    expect(validateFieldInput('wechat_pay_api_v3_key', apiKey).valid).toBe(true);
    const shortApi = validateFieldInput('wechat_pay_api_v3_key', 'short-secret-marker');
    expect(shortApi.rule).toBe('API_V3_KEY_LENGTH');
    expect(shortApi.error).not.toContain('short-secret-marker');
  });

  it('回调地址与分享域名规则与后端一致', () => {
    expect(validateFieldInput('wechat_pay_notify_url', 'https://api.hopemall.cn/mp/payments/wechat/notify').valid).toBe(true);
    expect(validateFieldInput('wechat_pay_notify_url', 'http://api.hopemall.cn/mp/notify').rule).toBe('NOTIFY_URL_HTTPS');
    expect(validateFieldInput('wechat_pay_notify_url', 'https://api.hopemall.cn/').rule).toBe('NOTIFY_URL_PATH');
    expect(validateFieldInput('wechat_pay_notify_url', 'https://api.hopemall.cn/a//b').rule).toBe('NOTIFY_URL_PATH');
    expect(validateFieldInput('wechat_pay_notify_url', 'https://api.hopemall.cn/a b').valid).toBe(false);

    expect(validateFieldInput('share_link_base', 'https://share.example.com').valid).toBe(true);
    expect(validateFieldInput('share_link_base', 'https://share.example.com/').valid).toBe(true);
    expect(validateFieldInput('share_link_base', 'ftp://share.example.com').rule).toBe('SHARE_LINK_BASE_FORMAT');
    expect(validateFieldInput('share_link_base', 'https://share.example.com/path').valid).toBe(false);
    expect(validateFieldInput('share_link_base', 'https://share.example.com?x=1').valid).toBe(false);
    expect(validateFieldInput('share_link_base', 'https://u:p@share.example.com').valid).toBe(false);
  });

  it('私钥 PEM 解析出 RSA 位数并拦截低强度、证书混填与超 8KB', () => {
    expect(inspectPrivateKeyText(RSA_PRIVATE_KEY_2048)).toEqual({ pemType: 'PRIVATE KEY', rsaBits: 2048 });
    expect(inspectPrivateKeyText(RSA_PKCS1_PRIVATE_KEY_2048).rsaBits).toBe(2048);
    expect(inspectPrivateKeyText(RSA_PKCS1_PRIVATE_KEY_2048).pemType).toBe('RSA PRIVATE KEY');

    expect(validateFieldInput('wechat_pay_private_key', RSA_PRIVATE_KEY_2048).valid).toBe(true);
    expect(validateFieldInput('wechat_pay_private_key', RSA_PRIVATE_KEY_1024).rule).toBe('PRIVATE_KEY_RSA_BITS');
    expect(validateFieldInput('wechat_pay_private_key', CERT_VALID_60D).rule).toBe('PRIVATE_KEY_PEM');
    expect(validateFieldInput('wechat_pay_private_key', 'not a pem').rule).toBe('PRIVATE_KEY_PEM');
    const huge = validateFieldInput('wechat_pay_private_key', RSA_PRIVATE_KEY_2048 + '\n'.repeat(9000));
    expect(huge.valid).toBe(false);
    expect(huge.code).toBe('PLATFORM_FILE_TOO_LARGE');
  });

  it('证书解析序列号、RSA 位数、30/7 天预警并本地阻止过期证书', () => {
    const cert = inspectPlatformKeyText(CERT_VALID_60D);
    expect(cert.pemType).toBe('certificate');
    expect(cert.rsaBits).toBe(2048);
    expect(cert.serialNo).toBe('5B90D2E7A1C47F38');
    expect(cert.notAfterMs).toBeTypeOf('number');

    expect(validateFieldInput('wechat_pay_platform_public_key', CERT_VALID_60D).info?.expiryStatus).toBe('valid');
    expect(validateFieldInput('wechat_pay_platform_public_key', CERT_WARN_30D_18D).info?.expiryStatus).toBe('warn_30d');
    expect(validateFieldInput('wechat_pay_platform_public_key', CERT_WARN_7D_5D).info?.expiryStatus).toBe('warn_7d');

    const expired = validateFieldInput('wechat_pay_platform_public_key', CERT_EXPIRED);
    expect(expired.valid).toBe(false);
    expect(expired.code).toBe('PLATFORM_CERT_EXPIRED');

    expect(validateFieldInput('wechat_pay_platform_public_key', RSA_PRIVATE_KEY_2048).rule).toBe('PLATFORM_KEY_PARSE');
  });

  it('30 / 7 天阈值精确边界：=30 天 warn_30d、=7 天 warn_7d、<=0 expired', () => {
    const now = Date.parse('2027-01-01T00:00:00Z');
    expect(computeExpiryStatus(now + 30 * DAY, now)).toBe('warn_30d');
    expect(computeExpiryStatus(now + 30 * DAY + 60_000, now)).toBe('valid');
    expect(computeExpiryStatus(now + 7 * DAY, now)).toBe('warn_7d');
    expect(computeExpiryStatus(now + 7 * DAY + 60_000, now)).toBe('warn_30d');
    expect(computeExpiryStatus(now, now)).toBe('expired');
    expect(computeExpiryStatus(now - 1, now)).toBe('expired');
    expect(computeExpiryStatus(undefined, now)).toBe('no_expiry');
  });

  it('文件扩展名与大小预检', () => {
    expect(validateFileSelection('pay.private_key', 'apiclient_key.pem', 1700)).toBe('');
    expect(validateFileSelection('pay.private_key', 'apiclient_key.key', 1700)).toBe('');
    expect(validateFileSelection('pay.private_key', 'cert.p12', 1700)).not.toBe('');
    expect(validateFileSelection('pay.private_key', 'apiclient_key.key', 9000)).toContain('8KB');
    expect(validateFileSelection('pay.platform_cert', 'platform.cer', 1100)).toBe('');
    expect(validateFileSelection('pay.platform_cert', 'platform.zip', 1100)).not.toBe('');
    expect(validateFileSelection('pay.platform_cert', 'platform.der', 1100)).not.toBe('');
    expect(validateFileSelection('pay.platform_cert', 'platform.pem', 17000)).toContain('16KB');
  });

  it('整组提交过滤空串（留空不覆盖）并汇总本地字段错误', () => {
    const values = { wechat_app_id: 'wx12345678', wechat_app_secret: '', wechat_pay_mch_id: '   ' };
    expect(buildGroupSubmitValues(values)).toEqual({ wechat_app_id: 'wx12345678' });
    const errors = validateGroupInputs(
      [{ key: 'wechat_app_id' }, { key: 'wechat_app_secret' }],
      { wechat_app_id: 'bad', wechat_app_secret: 'validSecret1' },
    );
    expect(Object.keys(errors)).toEqual(['wechat_app_id']);
  });
});

describe('平台状态与自检展示边界', () => {
  it('组状态区分未配置 / 部分配置 / 已配置 / 自检失败 / 主密钥故障', () => {
    const baseReport = { checked_at: '2026-12-27T08:00:00Z', overall: 'pass', items: [], unverified: [] };
    const fields = [
      mkField({ field: 'wechat_app_id', group: 'miniprogram', configured: true, masked: 'wx****5678', source: 'db' }),
      mkField({ field: 'wechat_app_secret', group: 'miniprogram', sensitive: true, configured: true, masked: '********', source: 'env' }),
    ];
    const settings: PlatformSettingsResponse = {
      groups: [{ group: 'miniprogram', label: '小程序', fields }],
      last_self_check: baseReport,
    };
    expect(computeGroupStatus('miniprogram', settings).text).toBe('已配置');
    expect(computeGroupStatus('miniprogram', null).text).toBe('未配置');
    expect(computeGroupStatus('miniprogram', settings, true).text).toBe('主密钥故障');

    const partial: PlatformSettingsResponse = {
      ...settings,
      groups: [{ group: 'miniprogram', label: '小程序', fields: [fields[0], { ...fields[1], configured: false, masked: null, source: 'missing' }] }],
    };
    expect(computeGroupStatus('miniprogram', partial).text).toBe('部分配置');

    const failed: PlatformSettingsResponse = {
      ...settings,
      last_self_check: {
        ...baseReport,
        overall: 'fail',
        items: [{ code: 'APP_ID_FORMAT', name: 'AppID', field: 'wechat_app_id', status: 'fail', message: 'AppID 非法' }],
      },
    };
    expect(computeGroupStatus('miniprogram', failed).text).toBe('自检失败');
  });

  it('证书徽标与自检结果枚举只出现通过 / 失败 / 预警 / 未验证', () => {
    expect(certExpiryBadge({ expiry_status: 'warn_30d', days_remaining: 28, not_after: '2027-01-24T00:00:00Z' }).label).toBe('30 天内过期');
    expect(certExpiryBadge({ expiry_status: 'warn_7d', days_remaining: 5 }).chipClass).toBe('chip-red');
    expect(certExpiryBadge({ expiry_status: 'expired', days_remaining: -2 }).label).toBe('证书已过期');

    expect(selfCheckOverallLabel('pass')).toBe('通过');
    expect(selfCheckOverallLabel('warn')).toBe('通过（带预警）');
    expect(selfCheckOverallLabel('fail')).toBe('失败');
    expect(selfCheckItemBadge('pass').text).toBe('通过');
    expect(selfCheckItemBadge('fail').text).toBe('失败');
    expect(selfCheckItemBadge('unverified').text).toBe('未验证');
  });

  it('服务端字段错误映射安全定位字段且不回显提交内容', () => {
    const secretMarker = 'TopSecretValueThatMustNotLeak';
    const mapped = extractServerFieldErrors({
      code: 'PLATFORM_FIELD_INVALID',
      field: 'miniprogram.app_secret',
      details: { field: 'miniprogram.app_secret', rule: 'APP_SECRET_LENGTH', echo: secretMarker },
    });
    expect(mapped.wechat_app_secret).toContain('AppSecret');
    expect(JSON.stringify(mapped)).not.toContain(secretMarker);

    const generic = serverFormErrorMessage({ status: 400, code: 'UNKNOWN_PLATFORM_FIELD', message: `bad value ${secretMarker}` });
    expect(generic).not.toContain(secretMarker);
    expect(serverFormErrorMessage({ status: 0, code: 'NETWORK_ERROR' })).toContain('待确认');
  });
});
