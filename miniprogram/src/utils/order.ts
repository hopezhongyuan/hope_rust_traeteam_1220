import type { OrderItemView } from '../api/order';
import { formatCents } from './format';
import { orderCouponErrorText } from './marketing';

export const ORDER_LIST_TABS = [
  { key: 'all', label: '全部', status: '' },
  { key: 'pending_pay', label: '待支付', status: 'pending_pay' },
  { key: 'paid', label: '待发货', status: 'paid' },
  { key: 'shipped', label: '待收货', status: 'shipped' },
  { key: 'completed', label: '已完成', status: 'completed' },
  { key: 'after_sale', label: '售后', status: '' },
] as const;

const STATUS_LABEL: Record<string, string> = {
  pending_pay: '待支付',
  paid: '待发货',
  shipped: '待收货',
  completed: '已完成',
  cancelled: '已取消',
  refunded: '已退款',
};

const AS_STATUS_LABEL: Record<string, string> = {
  pending: '待处理',
  approved: '已同意',
  returning: '退货中',
  completed: '已完成',
  rejected: '已拒绝',
  closed: '已关闭',
};

export function orderStatusLabel(status: string | null | undefined): string {
  return status ? STATUS_LABEL[status] || status : '—';
}

/** 已取消订单收到支付成功款后自动发起的异常退款是否仍在处理中。 */
export function isAnomalyRefunding(order: {
  status: string;
  refunds?: Array<{ after_sale_id?: number | null; status?: string }>;
  logs?: Array<{ action?: string }>;
} | null | undefined): boolean {
  if (!order || order.status !== 'cancelled') return false;
  const anomalyRefunds = (order.refunds || []).filter((r) => r.after_sale_id === null || r.after_sale_id === undefined);
  if (anomalyRefunds.length) {
    return anomalyRefunds.some((r) => r.status !== 'success' && r.status !== 'failed');
  }
  return (order.logs || []).some((l) => l.action === 'payment_anomaly_refund');
}

/** 支付状态文案：待支付 / 已支付 / 已取消 / 异常退款中（与订单履约状态文案区分）。 */
export function paymentStatusLabel(status: string | null | undefined, anomalyRefunding = false): string {
  if (anomalyRefunding) return '异常退款中';
  switch (status) {
    case 'pending_pay': return '待支付';
    case 'paid':
    case 'shipped':
    case 'completed':
    case 'refunded': return '已支付';
    case 'cancelled': return '已取消';
    default: return status ? orderStatusLabel(status) : '—';
  }
}

export function statusToneClass(status: string | null | undefined): string {
  switch (status) {
    case 'pending_pay': return 'st-amber';
    case 'paid':
    case 'shipped':
    case 'approved':
    case 'returning': return 'st-blue';
    case 'completed': return 'st-green';
    case 'rejected':
    case 'refunded': return 'st-red';
    default: return 'st-gray';
  }
}

export function afterSaleStatusLabel(status: string | null | undefined): string {
  return status ? AS_STATUS_LABEL[status] || status : '—';
}

export function afterSaleTypeLabel(type: string | null | undefined): string {
  return type === 'return_refund' ? '退货退款' : type === 'refund_only' ? '仅退款' : type || '—';
}

export function formatMoney(cents: number | null | undefined): string {
  return formatCents(cents ?? 0);
}

export function formatMinusMoney(cents: number | null | undefined): string {
  const v = Math.max(0, Number(cents || 0));
  return v === 0 ? '¥0.00' : `−${formatMoney(v)}`;
}

export function formatYuanPlain(cents: number): string {
  const abs = Math.max(0, Math.trunc(cents));
  return `${Math.floor(abs / 100)}.${String(abs % 100).padStart(2, '0')}`;
}

/** 严格元转分：仅允许非负数字、最多两位小数，返回整数分或 null。 */
export function yuanInputToCents(raw: string): number | null {
  const value = String(raw || '').trim();
  if (!/^\d{1,8}(\.\d{1,2})?$/.test(value)) return null;
  const [yuanPart, fracPart = ''] = value.split('.');
  const yuan = Number.parseInt(yuanPart, 10);
  const frac = Number.parseInt(fracPart.padEnd(2, '0') || '0', 10);
  const cents = yuan * 100 + frac;
  if (!Number.isSafeInteger(cents) || cents > 999_999_999) return null;
  return cents;
}

function pad2(n: number): string {
  return n < 10 ? `0${n}` : String(n);
}

export function formatMpTime(iso: string | null | undefined, withYear = false): string {
  if (!iso) return '—';
  const ts = Date.parse(iso);
  if (Number.isNaN(ts)) return '—';
  const d = new Date(ts + 8 * 3600_000);
  const datePart = withYear
    ? `${d.getUTCFullYear()}-${pad2(d.getUTCMonth() + 1)}-${pad2(d.getUTCDate())}`
    : `${pad2(d.getUTCMonth() + 1)}-${pad2(d.getUTCDate())}`;
  return `${datePart} ${pad2(d.getUTCHours())}:${pad2(d.getUTCMinutes())}`;
}

export function payExpiresAtIso(createdAt: string, expiresAt?: string | null): string {
  if (expiresAt) return expiresAt;
  const ts = Date.parse(createdAt);
  return Number.isNaN(ts) ? '' : new Date(ts + 30 * 60_000).toISOString();
}

export function payRemainingText(expiresIso: string, nowMs = Date.now()): string {
  const ts = Date.parse(expiresIso);
  if (Number.isNaN(ts)) return '';
  const diff = Math.floor((ts - nowMs) / 1000);
  if (diff <= 0) return '即将自动取消';
  const mm = Math.floor(diff / 60);
  const ss = diff % 60;
  return `剩余 ${pad2(mm)}:${pad2(ss)}`;
}

export function isAfterSaleWindowOpen(status: string, deadlineIso?: string | null, nowMs = Date.now()): boolean {
  if (status !== 'completed') return false;
  if (!deadlineIso) return true;
  const ts = Date.parse(deadlineIso);
  return Number.isNaN(ts) ? true : nowMs <= ts;
}

export function unitAllocations(paidAmount: number, qty: number): number[] {
  if (qty <= 0) return [];
  const base = Math.floor(paidAmount / qty);
  const units = Array.from({ length: qty }, () => base);
  units[units.length - 1] = paidAmount - base * (qty - 1);
  return units;
}

/** 与后端 refund_quota_for_request 一致：计算某行申请 requestQty 件时的默认/上限退款分。 */
export function lineRefundCapCents(
  item: Pick<OrderItemView, 'paid_amount' | 'qty' | 'refunded_qty' | 'refunded_amount'>,
  requestQty: number,
): number {
  const remainingAmount = Math.max(0, item.paid_amount - item.refunded_amount);
  const remainingQty = Math.max(0, item.qty - item.refunded_qty);
  if (remainingAmount <= 0 || remainingQty <= 0 || requestQty <= 0 || requestQty > remainingQty) return 0;
  const units = unitAllocations(item.paid_amount, item.qty);
  let sum = 0;
  for (let i = Math.max(0, item.refunded_qty); i < Math.min(units.length, item.refunded_qty + requestQty); i++) sum += units[i];
  return Math.min(remainingAmount, sum);
}

export function fullRegionAddress(addr: { province?: string; city?: string; district?: string; detail?: string } | null | undefined): string {
  if (!addr) return '';
  return [addr.province, addr.city, addr.district, addr.detail].filter(Boolean).join(' ');
}

export function validateAddressForm(form: { receiver: string; phone: string; province: string; city: string; district: string; detail: string }): { field: string; message: string } | null {
  const receiver = form.receiver.trim();
  if (receiver.length < 2 || receiver.length > 20) return { field: 'receiver', message: '收货人需为 2–20 个字' };
  const phone = form.phone.replace(/[\s-]/g, '');
  if (!/^1\d{10}$/.test(phone)) return { field: 'phone', message: '手机号需为 11 位数字（1 开头）' };
  for (const [key, label] of [['province', '省'], ['city', '市'], ['district', '区']] as const) {
    const v = String(form[key]).trim();
    if (!v || [...v].length > 32) return { field: key, message: `请填写${label}名称（不超过 32 字）` };
  }
  const detailLen = [...form.detail.trim()].length;
  if (detailLen < 5 || detailLen > 120) return { field: 'detail', message: '详细地址需为 5–120 个字' };
  return null;
}

export function orderActionErrorText(err: unknown, fallback = '操作失败，请稍后重试'): string {
  const e = err as { statusCode?: number; code?: string; message?: string; field?: string; details?: Record<string, unknown> } | null;
  if (!e || typeof e !== 'object') return fallback;
  const status = e.statusCode ?? 0;
  const msg = e.message || fallback;
  if (status === 401) return '登录状态已失效，请重新登录后再操作';
  if (status === 0) return `网络异常（结果未知）：${msg}。请勿连续重复提交，可先刷新订单最新状态。`;
  if (e.code === 'INSUFFICIENT_STOCK') {
    const avail = e.details?.available_stock ?? e.details?.available ?? e.details?.available_qty;
    return `库存不足（409）：${msg}${avail !== undefined ? `，当前可用 ${String(avail)} 件` : ''}，订单未创建。`;
  }
  if (e.code === 'PURCHASE_LIMIT_EXCEEDED') {
    const limit = e.details?.purchase_limit;
    const remain = e.details?.remaining_purchasable ?? e.details?.remaining_qty;
    return `超出每人限购：${limit !== undefined ? `每人限购 ${String(limit)} 件，` : ''}${remain !== undefined ? `剩余可购 ${String(remain)} 件，` : ''}请调整数量后再提交订单。`;
  }
  if (e.code === 'REFUND_EXCEEDS_PAID') return `退款金额超过可退金额（409）：${msg}`;
  if (e.code === 'AFTER_SALE_EXISTS') return `已有进行中的售后单（409）：${msg}`;
  if (e.code === 'AFTER_SALE_EXPIRED') return `售后申请已超期（409）：${msg}`;
  const couponText = orderCouponErrorText(e.code || '', msg);
  if (couponText && (status === 409 || e.code === 'COUPON_UNAVAILABLE')) return couponText;
  if (e.code === 'TERMS_NOT_ACCEPTED') return `请先同意最新《用户协议》和《隐私政策》后再下单（403 TERMS_NOT_ACCEPTED）`;
  return `[${status || e.code || 'ERROR'}] ${msg}${e.field ? `（字段 ${e.field}）` : ''}`;
}

export function makeNonce(): string {
  const randomPart = Math.random().toString(36).slice(2, 12);
  return `${Date.now().toString(36)}${randomPart}`.replace(/[^a-zA-Z0-9]/g, '').slice(0, 48);
}

export function orderErrorKind(err: unknown): 'unauthorized' | 'disabled' | 'not_found' | 'forbidden' | 'network' | 'other' {
  const e = err as { statusCode?: number; code?: string } | null;
  if (!e) return 'network';
  if (e.code === 'ACCOUNT_DISABLED') return 'disabled';
  if (e.statusCode === 401) return 'unauthorized';
  if (e.statusCode === 404) return 'not_found';
  if (e.statusCode === 403) return 'forbidden';
  if (e.statusCode === 0) return 'network';
  return 'other';
}
