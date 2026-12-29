import type { MpCommissionItem, MpShareResponse, MpWithdrawItem } from '../api/distribution';
import { formatYuanText, getStatusBarHeight } from './userFormat';
import { formatBeijingDateTime } from './time';

export { getStatusBarHeight };

export function formatYuan(cents: number): string {
  return formatYuanText(cents || 0);
}

export function formatSignedCommission(cents: number, status: string): string {
  const absText = formatYuan(Math.abs(cents));
  if (status === 'reversed') return `−${absText}`;
  if (status === 'offset') return absText;
  return `+${absText}`;
}

export function formatRatePercent(bps: number): string {
  const n = Number.isFinite(bps) ? bps : 0;
  const s = (n / 100).toFixed(2).replace(/\.00$/, '').replace(/(\.\d)0$/, '$1');
  return `${s}%`;
}

export function parseYuanToCents(raw: string): number | null {
  const value = (raw || '').trim();
  if (!/^\d{1,7}(\.\d{1,2})?$/.test(value)) return null;
  const [y, f = ''] = value.split('.');
  const cents = Number.parseInt(y, 10) * 100 + Number.parseInt(f.padEnd(2, '0'), 10);
  return Number.isSafeInteger(cents) ? cents : null;
}

export interface WithdrawValidation {
  ok: boolean;
  cents: number | null;
  code: string;
  message: string;
}

export function validateWithdrawInput(raw: string, withdrawableCents: number): WithdrawValidation {
  const cents = parseYuanToCents(raw);
  if (cents === null) {
    return { ok: false, cents: null, code: 'INVALID_FORMAT', message: '请输入有效金额（最多两位小数，单位：元）' };
  }
  if (cents < 100) {
    return { ok: false, cents, code: 'WITHDRAW_BELOW_MIN', message: '最低提现金额为 ¥1.00（100 分）' };
  }
  if (cents > Math.max(0, withdrawableCents)) {
    return {
      ok: false,
      cents,
      code: 'WITHDRAW_EXCEEDS',
      message: `提现金额超过可提现余额 ${formatYuan(withdrawableCents)}`,
    };
  }
  return { ok: true, cents, code: '', message: '' };
}

export function normalizeDistCode(raw: string): string {
  return (raw || '').trim().toUpperCase();
}

/** 从页面参数或小程序码 scene 中提取推广码；兼容 dist=CODE 与纯 CODE。 */
export function extractDistFromQuery(query: Record<string, string | undefined>): string {
  const direct = query.dist ? normalizeDistCode(query.dist) : '';
  if (direct) return direct;
  if (!query.scene) return '';
  let scene = String(query.scene).trim();
  try {
    scene = decodeURIComponent(scene);
  } catch {
    // 保留原始 scene
  }
  const match = /(?:^|[?&])dist=([^&]+)/i.exec(scene);
  const candidate = match ? match[1] : scene;
  const code = normalizeDistCode(candidate || '');
  return /^[A-Z0-9]{4,16}$/.test(code) ? code : '';
}

/** 微信原生 onShareAppMessage 使用的小程序页面路径；后端 share.path 为 /p/{key} 推广链接路径，不直接当原生页面路径。 */
export function buildMiniSharePagePath(productId: number, distCode: string): string {
  return `/pages/product/detail?id=${productId}&dist=${encodeURIComponent(normalizeDistCode(distCode))}`;
}

export function commissionStatusLabel(status: string): string {
  const map: Record<string, string> = {
    pending: '待结算',
    settled: '已入账',
    reversed: '已回冲',
    offset: '待抵扣',
  };
  return map[status] || status || '—';
}

export function withdrawStatusLabel(status: string): string {
  const map: Record<string, string> = {
    pending: '待审核',
    approved: '待打款',
    completed: '已完成',
    rejected: '已拒绝',
  };
  return map[status] || status || '—';
}

export function withdrawStatusChipClass(status: string): string {
  switch (status) {
    case 'pending': return 'd04-tag-amber';
    case 'approved': return 'd04-tag-blue';
    case 'completed': return 'd04-tag-green';
    default: return 'd04-tag-gray';
  }
}

export function commissionStatusChipClass(status: string): string {
  switch (status) {
    case 'settled': return 'd04-tag-green';
    case 'pending': return 'd04-tag-amber';
    case 'reversed': return 'd04-tag-red';
    case 'offset': return 'd04-tag-amber';
    default: return 'd04-tag-gray';
  }
}

export interface CommissionRowView {
  id: number;
  orderText: string;
  metaText: string;
  amountText: string;
  statusLabel: string;
  tagClass: string;
  noteText: string;
  amountClass: string;
}

export function toCommissionRowView(item: MpCommissionItem): CommissionRowView {
  const isReversed = item.status === 'reversed';
  return {
    id: item.id,
    orderText: `订单 ${item.order_no}`,
    metaText: `${formatBeijingDateTime(item.created_at)} · ${item.level === 1 ? '一级' : '二级'} · ${formatRatePercent(item.rate_bps)}`,
    amountText: formatSignedCommission(item.amount, item.status),
    statusLabel: commissionStatusLabel(item.status),
    tagClass: commissionStatusChipClass(item.status),
    noteText: item.status === 'offset' && item.pending_offset > 0 ? `待抵扣 ${formatYuan(item.pending_offset)}` : item.note,
    amountClass: isReversed ? 'is-minus' : 'is-plus',
  };
}

export interface WithdrawRowView {
  id: number;
  withdrawNo: string;
  amountText: string;
  timeText: string;
  statusLabel: string;
  tagClass: string;
  hintText: string;
  payoutRefText: string;
}

export function toWithdrawRowView(item: MpWithdrawItem): WithdrawRowView {
  let hint = '';
  if (item.status === 'pending') hint = '金额已冻结，等待财务审核';
  else if (item.status === 'approved') hint = item.fail_reason ? `打款失败：${item.fail_reason}（待人工重打，不自动重试）` : '审核已通过，待财务人工打款';
  else if (item.status === 'rejected') hint = `已拒绝并解冻${item.reject_reason ? `：${item.reject_reason}` : ''}`;
  else if (item.status === 'completed') hint = item.paid_at ? `${formatBeijingDateTime(item.paid_at)} 人工打款完成` : '人工打款完成';
  return {
    id: item.id,
    withdrawNo: item.withdraw_no,
    amountText: formatYuan(item.amount),
    timeText: formatBeijingDateTime(item.created_at),
    statusLabel: withdrawStatusLabel(item.status),
    tagClass: withdrawStatusChipClass(item.status),
    hintText: hint,
    payoutRefText: item.payout_ref ? `打款凭证：${item.payout_ref}` : '',
  };
}

const DIST_MP_ERROR_MAP: Record<string, string> = {
  SELF_BIND: '不能绑定自己的推广链接（自绑不计佣）',
  CYCLE_BINDING: '不能绑定自己的下级或祖先，循环关系已拦截，原关系不变',
  DEPTH_EXCEEDED: '分销层级最多两级，超过两级的绑定已拒绝',
  DISTRIBUTOR_DISABLED: '该分销员已停用，推广链接不再建立新绑定或生成新推广参数',
  DISTRIBUTOR_NOT_FOUND: '推广码对应的分销员不存在，请核对推广码',
  NOT_A_DISTRIBUTOR: '你还不是分销员，生成专属推广链接即可开通',
  RELATION_NOT_FOUND: '当前没有可解绑的上级关系',
  WITHDRAW_BELOW_MIN: '提现金额不得低于 1 元（100 分）',
  WITHDRAW_PENDING: '已有待审核的提现申请，请等待处理后再申请',
  WITHDRAW_EXCEEDS: '提现金额超过当前可提现余额，请调低金额',
  WITHDRAW_NOT_FOUND: '提现记录不存在',
  UNAUTHORIZED: '登录态已失效，请重新登录',
  NETWORK_ERROR: '网络异常，请检查网络连接后重试',
};

export function distMpErrorMessage(err: unknown): string {
  const e = (err || {}) as { code?: string; message?: string };
  if (e.code && DIST_MP_ERROR_MAP[e.code]) return DIST_MP_ERROR_MAP[e.code];
  return e.message || '操作失败，请稍后重试';
}

export function bindNoticeFromResponse(res: {
  bound: boolean;
  already_bound: boolean;
  reason: string | null;
  parent: { nickname: string | null } | null;
}): { kind: 'success' | 'info'; text: string } {
  if (res.bound) return { kind: 'success', text: `已绑定上级 ${res.parent?.nickname || ''}，后续购物订单归属永久有效` };
  if (res.already_bound && res.reason === 'already_bound') return { kind: 'info', text: '你已绑定该上级，重复进入不会重复建立关系' };
  return { kind: 'info', text: `你已绑定上级 ${res.parent?.nickname || ''}，按规则不自动换绑，仍归属原上级` };
}

export function shareAdapterNote(share: Pick<MpShareResponse, 'adapter'> | null): string {
  if (!share) return '';
  if (share.adapter === 'mock') return '当前为 mock 分享参数适配器：仅生成模拟链接与推广码，未调用真实微信转发/二维码接口';
  return '链接参数由后端生成；微信原生转发、dist 透传与真机分享仍未联调验证';
}
