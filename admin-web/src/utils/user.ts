export const USER_LEVEL_OPTIONS = [
  { value: 1, label: '普通会员' },
  { value: 2, label: '银卡会员' },
  { value: 3, label: '金卡会员' },
  { value: 4, label: '钻石会员' },
] as const;

export const USER_DISABLE_REASONS = ['违规', '异常交易', '账号安全', '其他'] as const;

export interface DisableValidationResult {
  valid: boolean;
  reasonError: string;
  noteError: string;
}

export function validateDisableInput(reason: string, note: string): DisableValidationResult {
  const reasonError = (USER_DISABLE_REASONS as readonly string[]).includes(reason) ? '' : '请选择禁用原因';
  const noteError = Array.from(note.trim()).length > 100 ? '补充说明不能超过 100 字' : '';
  return { valid: !reasonError && !noteError, reasonError, noteError };
}

export function formatPoints(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) return '0';
  return Math.trunc(value).toLocaleString('en-US');
}

export function formatSignedPoints(value: number): string {
  const abs = formatPoints(Math.abs(value));
  if (value > 0) return `+${abs}`;
  if (value < 0) return `−${abs}`;
  return '0';
}

export function formatSignedYuan(cents: number): string {
  const abs = Math.abs(Math.trunc(cents));
  const yuan = Math.floor(abs / 100).toLocaleString('en-US');
  const frac = String(abs % 100).padStart(2, '0');
  const sign = cents > 0 ? '+' : cents < 0 ? '−' : '';
  return `${sign}¥${yuan}.${frac}`;
}

const POINT_BIZ_LABELS: Record<string, string> = {
  payment_rebate: '支付返还',
  refund_reversal: '退款扣回',
  exchange_deduct: '积分兑换',
  manual_reward: '运营奖励',
  shopping_reward: '购物奖励',
};

const BALANCE_BIZ_LABELS: Record<string, string> = {
  commission: '佣金入账',
  commission_reversal: '佣金回冲',
};

export function pointBizLabel(bizType: string, remark?: string | null): string {
  if (POINT_BIZ_LABELS[bizType]) return POINT_BIZ_LABELS[bizType];
  if (remark && remark.trim() && remark.trim().length <= 16) return remark.trim();
  return bizType || '积分变动';
}

export function balanceBizLabel(bizType: string): string {
  return BALANCE_BIZ_LABELS[bizType] || bizType || '余额变动';
}

export const STATUS_ACTION_LABELS: Record<string, string> = {
  disable: '禁用',
  enable: '启用',
  rebind: '换绑',
  login: '登录',
  profile_update: '资料修改',
};

export function statusActionLabel(action: string): string {
  return STATUS_ACTION_LABELS[action] || action;
}

export function levelChipClass(levelValue: number): string {
  if (levelValue >= 3) return 'chip chip-blue';
  return 'chip chip-gray';
}

export function avatarTone(indexOrId: number): string {
  return `u-avatar-tone-${(Math.abs(indexOrId) % 5) + 1}`;
}

export function formatDisplayPhone(phoneFull: string | null | undefined, masked: string): string {
  return phoneFull && phoneFull.trim() ? phoneFull : masked;
}

export function registeredDaysText(iso: string | null | undefined, nowMs = Date.now()): string {
  if (!iso) return '';
  const ts = Date.parse(iso);
  if (Number.isNaN(ts)) return '';
  const days = Math.max(0, Math.floor((nowMs - ts) / 86_400_000));
  return days === 0 ? '今日注册' : `注册 ${days} 天`;
}
