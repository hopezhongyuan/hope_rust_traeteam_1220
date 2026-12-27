export const DEFAULT_NICKNAME = '微信用户';
export const MAX_AVATAR_BYTES = 2 * 1024 * 1024;
export const AGREEMENT_VERSION = 'terms-v3/privacy-v2';
export const PROFILE_VERSION_CONFLICT_MESSAGE = '资料已在其他端更新，请刷新后重试';

/** 登录上报协议版本标识（取 06 /api/terms/current 实时版本，缺省回退旧常量格式，长度 ≤32）。 */
export function buildAgreementVersionParam(agreementVersionNo?: string, privacyVersionNo?: string): string {
  const a = String(agreementVersionNo || '').trim().replace(/^[^vV0-9]*([vV]?\d+)$/, '$1') || 'v3';
  const p = String(privacyVersionNo || '').trim().replace(/^[^vV0-9]*([vV]?\d+)$/, '$1') || 'v2';
  const av = a.startsWith('v') || a.startsWith('V') ? a : `v${a}`;
  const pv = p.startsWith('v') || p.startsWith('V') ? p : `v${p}`;
  return `terms-${av}/privacy-${pv}`.slice(0, 32);
}

export function formatCount(n: number | null | undefined): string {
  if (n === null || n === undefined || !Number.isFinite(n)) return '0';
  return String(Math.trunc(n)).replace(/\B(?=(\d{3})+(?!\d))/g, ',');
}

export function formatYuanText(cents: number): string {
  const abs = Math.abs(Math.trunc(cents));
  const yuan = Math.floor(abs / 100).toString().replace(/\B(?=(\d{3})+(?!\d))/g, ',');
  const frac = String(abs % 100).padStart(2, '0');
  return `${cents < 0 ? '−' : ''}¥${yuan}.${frac}`;
}

export function formatSignedPointsText(n: number): string {
  if (n > 0) return `+${formatCount(n)}`;
  if (n < 0) return `−${formatCount(Math.abs(n))}`;
  return '0';
}

export function formatMinuteBj(iso: string | null | undefined): string {
  if (!iso) return '—';
  const ms = Date.parse(iso);
  if (Number.isNaN(ms)) return '—';
  const d = new Date(ms + 8 * 3600_000);
  const mm = String(d.getUTCMonth() + 1).padStart(2, '0');
  const dd = String(d.getUTCDate()).padStart(2, '0');
  const hh = String(d.getUTCHours()).padStart(2, '0');
  const mi = String(d.getUTCMinutes()).padStart(2, '0');
  return `${mm}-${dd} ${hh}:${mi}`;
}

export interface NicknameValidation {
  valid: boolean;
  value: string;
  error: string;
}

export function validateNicknameInput(raw: string): NicknameValidation {
  const value = (raw || '').trim();
  const len = Array.from(value).length;
  if (len < 2 || len > 20) {
    return { valid: false, value, error: '昵称需为 2–20 个字（去首尾空格）' };
  }
  return { valid: true, value, error: '' };
}

export interface AvatarMetaValidation {
  valid: boolean;
  ext: string;
  mime: string;
  error: string;
}

export function validateAvatarMeta(filename: string, sizeBytes: number): AvatarMetaValidation {
  const clean = (filename || '').trim();
  const ext = (clean.includes('.') ? clean.split('.').pop() || '' : '').toLowerCase();
  const mimeMap: Record<string, string> = { jpg: 'image/jpeg', jpeg: 'image/jpeg', png: 'image/png', webp: 'image/webp' };
  const mime = mimeMap[ext] || '';
  if (!mime) return { valid: false, ext, mime: '', error: '头像仅支持 jpg / png / webp 格式' };
  if (!Number.isFinite(sizeBytes) || sizeBytes <= 0) {
    return { valid: false, ext, mime, error: '无法读取头像文件，请重新选择' };
  }
  if (sizeBytes > MAX_AVATAR_BYTES) {
    return { valid: false, ext, mime, error: '头像不能超过 2MB，请重新选择' };
  }
  return { valid: true, ext, mime, error: '' };
}

export function pointBizLabel(bizType: string, remark?: string | null): string {
  const map: Record<string, string> = {
    payment_rebate: '支付返还',
    order_award: '支付返积分',
    refund_reversal: '退款扣回',
    exchange: '积分兑换',
    exchange_deduct: '积分兑换',
    shopping_reward: '购物奖励',
  };
  if (map[bizType]) return map[bizType];
  if (remark && remark.trim() && Array.from(remark.trim()).length <= 14) return remark.trim();
  return bizType || '积分变动';
}

export function balanceBizLabel(bizType: string): string {
  if (bizType === 'commission') return '佣金入账';
  if (bizType === 'commission_reversal') return '佣金回冲';
  return bizType || '余额变动';
}

export function mpUserErrorMessage(err: unknown): string {
  const code = (err as { code?: string })?.code || '';
  const fallback = (err as { message?: string })?.message || '';
  const map: Record<string, string> = {
    AGREEMENT_REQUIRED: '请先勾选并同意《用户协议》和《隐私政策》',
    CODE_INVALID: '微信登录凭证无效、已过期或已使用，请重新点击登录',
    PHONE_AUTH_FAILED: '手机号授权已取消或解密失败，请重新授权手机号',
    ACCOUNT_DISABLED: '账号已被禁用，暂时无法使用，请联系客服',
    PHONE_BOUND_OTHER: '该手机号已绑定其他微信，是否换绑到当前微信？',
    SESSION_EXPIRED: '登录态已失效，请重新登录',
    UNAUTHORIZED: '请先登录后再查看',
    WECHAT_NOT_CONFIGURED: '微信登录服务未配置，请联系管理员',
    WECHAT_UPSTREAM_ERROR: '微信服务暂时繁忙，请稍后重试',
    OSS_NOT_CONFIGURED: '头像存储服务未配置，暂时无法上传头像',
    AVATAR_TOO_LARGE: '头像不能超过 2MB，请重新选择',
    AVATAR_TYPE_UNSUPPORTED: '头像仅支持 jpg / png / webp 格式',
    AVATAR_MIME_MISMATCH: '头像文件类型与扩展名不一致',
    AVATAR_NOT_SQUARE: '头像需为 1:1 正方形图片',
    AVATAR_OBJECT_MISSING: '头像尚未上传成功，请重新选择头像',
    AVATAR_URL_NOT_ALLOWED: '不支持直接保存微信临时头像链接',
    VERSION_CONFLICT: PROFILE_VERSION_CONFLICT_MESSAGE,
    NETWORK_ERROR: '网络异常，请检查网络连接后重试',
  };
  if (map[code]) return map[code];
  return fallback || '操作失败，请稍后重试';
}

export function getStatusBarHeight(): number {
  try {
    if (typeof wx !== 'undefined' && typeof wx.getWindowInfo === 'function') {
      const info = wx.getWindowInfo();
      if (info && typeof info.statusBarHeight === 'number' && info.statusBarHeight > 0) return info.statusBarHeight;
    }
  } catch {
    // fallback below
  }
  return 20;
}

export function formatSignedYuanText(cents: number): string {
  const abs = Math.abs(Math.trunc(cents));
  const yuan = Math.floor(abs / 100).toString().replace(/\B(?=(\d{3})+(?!\d))/g, ',');
  const frac = String(abs % 100).padStart(2, '0');
  const sign = cents > 0 ? '+' : cents < 0 ? '−' : '';
  return `${sign}¥${yuan}.${frac}`;
}
