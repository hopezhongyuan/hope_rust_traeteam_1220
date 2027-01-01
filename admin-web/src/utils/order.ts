import { ApiClientError } from '../api/client';
import type { AddressSnapshotView, AfterSaleDetail, OrderLogView, ShipmentView } from '../api/orders';
import { permissionLabel, sanitizeMerchantMessage } from './merchantError';
import { beijingDateOffset, beijingTodayDateStr } from './time';

/** 订单/售后列表默认近 30 天（含今日，北京时间自然日），可一键切回全部时间。 */
export function defaultRecentRange(days = 30, nowMs: number = Date.now()): { from: string; to: string } {
  return {
    from: beijingDateOffset(-(days - 1), nowMs),
    to: beijingTodayDateStr(nowMs),
  };
}

export const ORDER_STATUS_OPTIONS = [
  { value: 'pending_pay', label: '待支付' },
  { value: 'paid', label: '待发货' },
  { value: 'shipped', label: '待收货' },
  { value: 'completed', label: '已完成' },
  { value: 'cancelled', label: '已取消' },
  { value: 'refunded', label: '已退款' },
] as const;

const ORDER_STATUS_META: Record<string, { label: string; chip: string; desc: string }> = {
  pending_pay: { label: '待支付', chip: 'chip-amber', desc: '等待买家支付；30 分钟内未支付将自动取消并释放锁定库存。' },
  paid: { label: '待发货', chip: 'chip-blue', desc: '支付成功，等待仓库发货；自动确认收货自发货起 10 天计算。' },
  shipped: { label: '待收货', chip: 'chip-blue', desc: '商家已发货，等待买家确认收货；发货 10 天后自动确认。' },
  completed: { label: '已完成', chip: 'chip-green', desc: '订单已确认收货完成；7 天售后窗口内支持按明细行申请售后。' },
  cancelled: { label: '已取消', chip: 'chip-gray', desc: '订单已关闭；待支付取消已释放锁定库存，已支付取消已发起原路退款。' },
  refunded: { label: '已退款', chip: 'chip-red', desc: '订单已全部退款完成，资金原路退回微信支付。' },
};

export const AFTER_SALE_STATUS_OPTIONS = [
  { value: 'pending', label: '待处理' },
  { value: 'approved', label: '已同意' },
  { value: 'returning', label: '退货中' },
  { value: 'completed', label: '已完成' },
  { value: 'rejected', label: '已拒绝' },
  { value: 'closed', label: '已关闭' },
] as const;

const AFTER_SALE_STATUS_META: Record<string, { label: string; chip: string }> = {
  pending: { label: '待处理', chip: 'chip-amber' },
  approved: { label: '已同意', chip: 'chip-blue' },
  returning: { label: '退货中', chip: 'chip-blue' },
  completed: { label: '已完成', chip: 'chip-green' },
  rejected: { label: '已拒绝', chip: 'chip-red' },
  closed: { label: '已关闭', chip: 'chip-gray' },
};

export const SHIPPING_COMPANIES = ['顺丰速运', '京东物流', '中通快递', '圆通速递', '申通快递', '韵达快递', '邮政快递包裹'];

export function orderStatusLabel(status: string | null | undefined): string {
  if (!status) return '—';
  return ORDER_STATUS_META[status]?.label || status;
}

export function orderStatusChip(status: string | null | undefined): string {
  if (!status) return 'chip-gray';
  return ORDER_STATUS_META[status]?.chip || 'chip-gray';
}

export function orderStatusDesc(status: string | null | undefined): string {
  if (!status) return '';
  return ORDER_STATUS_META[status]?.desc || '';
}

export function afterSaleStatusLabel(status: string | null | undefined): string {
  if (!status) return '—';
  return AFTER_SALE_STATUS_META[status]?.label || status;
}

export function afterSaleStatusChip(status: string | null | undefined): string {
  if (!status) return 'chip-gray';
  return AFTER_SALE_STATUS_META[status]?.chip || 'chip-gray';
}

export function afterSaleTypeLabel(type: string | null | undefined): string {
  if (type === 'refund_only') return '仅退款';
  if (type === 'return_refund') return '退货退款';
  return type || '—';
}

export function refundStatusLabel(status: string | null | undefined): string {
  if (status === 'success') return '退款成功';
  if (status === 'pending') return '退款处理中';
  if (status === 'failed') return '退款失败';
  return status || '—';
}

export function refundStatusChip(status: string | null | undefined): string {
  if (status === 'success') return 'chip-green';
  if (status === 'pending') return 'chip-amber';
  if (status === 'failed') return 'chip-red';
  return 'chip-gray';
}

export function closeReasonLabel(reason: string | null | undefined): string {
  switch (reason) {
    case 'timeout': return '超时未支付自动取消';
    case 'user': return '买家主动取消';
    case 'admin': return '后台取消';
    case 'refund': return '退款关闭';
    default: return reason || '—';
  }
}

export function formatBps(bps: number | null | undefined): string {
  const value = Number(bps || 0);
  return `${(value / 100).toFixed(2)}%`;
}

export function maskPhone(raw: string | null | undefined): string {
  if (!raw) return '—';
  if (raw.includes('*')) return raw;
  const digits = raw.replace(/\D/g, '');
  if (digits.length === 11) return `${digits.slice(0, 3)}****${digits.slice(-4)}`;
  return raw.length > 4 ? `${raw.slice(0, 3)}****${raw.slice(-2)}` : '****';
}

export function snapshotPhone(addr: AddressSnapshotView | null | undefined): string {
  if (!addr) return '—';
  return maskPhone(addr.phone_masked || addr.phone);
}

export function fullAddress(addr: AddressSnapshotView | null | undefined): string {
  if (!addr) return '暂无地址快照';
  return [addr.province, addr.city, addr.district, addr.detail].filter(Boolean).join(' ');
}

export function isValidTrackingNo(trackingNo: string): boolean {
  return /^[A-Za-z0-9]{6,32}$/.test(trackingNo.trim());
}

export function isValidCompany(company: string): boolean {
  const t = company.trim();
  return t.length >= 1 && t.length <= 32;
}

export function canShipOrder(status: string): boolean {
  return status === 'paid';
}

export function canAdminCancelOrder(status: string): boolean {
  return status === 'pending_pay' || status === 'paid';
}

export function canEditShipment(shipment: ShipmentView | null | undefined, status?: string): boolean {
  if (!shipment || (status !== 'shipped' && status !== 'completed')) return false;
  if (shipment.tracking_change_count >= 1) return false;
  const shippedMs = Date.parse(shipment.shipped_at);
  if (Number.isNaN(shippedMs)) return false;
  return Date.now() <= shippedMs + 24 * 3600 * 1000;
}

export function trackingDeadlineText(shipment: ShipmentView): string {
  const deadline = Date.parse(shipment.shipped_at) + 24 * 3600 * 1000;
  if (shipment.tracking_change_count >= 1) return `已更正 ${shipment.tracking_change_count} 次（已达上限）`;
  if (Date.now() > deadline) return '已超过发货后 24 小时，不可更正';
  return `剩余约 ${Math.max(1, Math.ceil((deadline - Date.now()) / 3600_000))} 小时可更正一次`;
}

const LOG_ACTION_MAP: Record<string, string> = {
  create: '创建订单',
  order_create: '创建订单',
  pay: '支付成功',
  payment_success: '支付成功',
  ship: '订单发货',
  tracking_update: '更正物流运单',
  confirm_receipt: '确认收货',
  auto_confirm: '系统自动确认收货',
  auto_confirm_receipt: '系统自动确认收货',
  cancel: '取消订单',
  timeout_cancel: '超时取消订单',
  remark: '更新内部备注',
  after_sale_apply: '买家申请售后',
  after_sale_approved: '售后审核同意',
  after_sale_rejected: '售后审核拒绝',
  after_sale_closed: '售后撤销关闭',
  after_sale_completed: '售后退款完成',
  after_sale_reminder: '售后超时提醒',
  refund: '发起原路退款',
  refund_success: '退款成功',
  refund_failed: '退款失败',
};

export function logActionLabel(action: string): string {
  return LOG_ACTION_MAP[action] || action || '状态变更';
}

export function logCategory(log: OrderLogView): string {
  const a = log.action;
  if (a.includes('after_sale')) return '售后';
  if (a.includes('refund')) return '退款';
  if (a === 'cancel') {
    const detail = log.detail || '';
    return log.from_status === 'paid' || detail.includes('refund_no') || detail.includes('"refund_required":true') || detail.includes('"refund_required": true') ? '退款' : '订单';
  }
  if (a.includes('ship') || a.includes('tracking')) return '发货';
  if (a.includes('pay')) return '支付';
  if (a.includes('remark')) return '备注';
  return '订单';
}

function formatValue(val: unknown): string {
  if (val === null || val === undefined || val === '') return '—';
  if (typeof val === 'string') return val;
  if (typeof val === 'number' || typeof val === 'boolean') return String(val);
  return JSON.stringify(val);
}

export function formatLogDetail(detail: string | null | undefined): string {
  if (!detail) return '';
  let obj: Record<string, unknown> | null = null;
  try {
    const parsed = JSON.parse(detail);
    if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) obj = parsed as Record<string, unknown>;
  } catch {
    return detail.length > 140 ? `${detail.slice(0, 140)}…` : detail;
  }
  if (!obj) return detail;
  const parts: string[] = [];
  if (obj.company || obj.tracking_no) {
    parts.push(`${formatValue(obj.company)} ${formatValue(obj.tracking_no)}`.trim());
  }
  if (obj.after && typeof obj.after === 'object' && obj.after !== null) {
    const after = obj.after as Record<string, unknown>;
    if (after.tracking_no) parts.push(`更正后 ${formatValue(after.company)} ${formatValue(after.tracking_no)}`);
  }
  if (obj.after_sale_no) parts.push(`售后单 ${String(obj.after_sale_no)}`);
  if (obj.refund_no) parts.push(`退款单 ${String(obj.refund_no)}`);
  if (typeof obj.amount === 'number') parts.push(`金额 ${(obj.amount / 100).toFixed(2)} 元`);
  if (typeof obj.refund_amount === 'number') parts.push(`退款 ${(obj.refund_amount / 100).toFixed(2)} 元`);
  if (obj.reason) parts.push(`原因：${formatValue(obj.reason)}`);
  if (obj.remark) parts.push(`备注：${formatValue(obj.remark)}`);
  if (obj.release_required === true) parts.push('释放锁定库存');
  if (obj.release_required === false && (obj.refund_required === true || obj.refund_no || obj.refund_amount)) parts.push('仅原路退款，不调用 release、不回补库存');
  if (parts.length) return parts.join(' · ');
  return Object.entries(obj).slice(0, 4).map(([k, v]) => `${k}: ${formatValue(v)}`).join(' · ');
}

export interface TimelineItem {
  key: string;
  title: string;
  time: string;
  desc: string;
  done: boolean;
  tone: 'blue' | 'green' | 'red' | 'gray';
}

/** AfterSaleDetail 未单独暴露日志数组，按已返回的各节点时间与退款记录还原处理时间线。 */
export function buildAfterSaleTimeline(detail: AfterSaleDetail): TimelineItem[] {
  const items: TimelineItem[] = [
    {
      key: 'apply',
      title: '买家提交售后申请',
      time: detail.created_at,
      desc: `${afterSaleTypeLabel(detail.type)} · ${detail.reason} · ${(detail.amount / 100).toFixed(2)} 元`,
      done: true,
      tone: 'blue',
    },
  ];
  if (detail.approved_at) {
    items.push({
      key: 'approve',
      title: detail.type === 'return_refund' ? '商家同意退货退款，等待买家退货' : '商家同意仅退款申请',
      time: detail.approved_at,
      desc: detail.type === 'return_refund' ? '收到退货后需在后台确认退货并触发退款' : '按申请金额发起微信原路退款',
      done: true,
      tone: 'blue',
    });
  }
  if (detail.status === 'pending') {
    items.push({
      key: 'pending',
      title: '等待商家审核处理',
      time: detail.created_at,
      desc: '需在 48 小时内处理，超时将提醒负责人且不自动审核；处理前买家可撤销',
      done: false,
      tone: 'gray',
    });
  } else if (detail.reject_reason || detail.status === 'rejected') {
    items.push({
      key: 'reject',
      title: '商家拒绝售后申请',
      time: detail.updated_at,
      desc: `拒绝理由：${detail.reject_reason || '—'}（买家可在 7 天窗口内重新申请）`,
      done: true,
      tone: 'red',
    });
  } else if (detail.status === 'closed') {
    items.push({
      key: 'closed',
      title: '买家撤销售后申请',
      time: detail.updated_at,
      desc: '售后单已关闭，订单恢复可申请状态',
      done: true,
      tone: 'gray',
    });
  } else if (!detail.completed_at) {
    items.push({
      key: 'waiting',
      title: detail.status === 'returning' && detail.type === 'return_refund' ? '等待退货确认后退款' : '退款处理中',
      time: detail.updated_at,
      desc: detail.status === 'returning' ? '退货退款需商家确认收到退货' : '微信原路退回，到账需 1–3 个工作日',
      done: Boolean(detail.refund),
      tone: 'gray',
    });
  }
  if (detail.refund) {
    const failReason = detail.refund.fail_reason ? sanitizeMerchantMessage(detail.refund.fail_reason, '') : '';
    items.push({
      key: 'refund',
      title: detail.refund.status === 'success' ? '原路退款成功' : detail.refund.status === 'failed' ? '原路退款失败（转人工）' : '已发起微信原路退款',
      time: detail.refund.refunded_at || detail.refund.created_at,
      desc: `退款单 ${detail.refund.refund_no}${detail.refund.status === 'pending' ? ' · 退款处理中' : ''}${failReason ? ` · 失败原因：${failReason}` : ''}`,
      done: detail.refund.status !== 'pending',
      tone: detail.refund.status === 'success' ? 'green' : detail.refund.status === 'failed' ? 'red' : 'blue',
    });
  }
  if (detail.completed_at) {
    items.push({
      key: 'complete',
      title: '售后完成',
      time: detail.completed_at,
      desc: '累计退款已同步订单，部分退款订单保持已完成状态',
      done: true,
      tone: 'green',
    });
  }
  return items;
}

export function formatOrderActionError(err: unknown, requiredPermission: string, fallback = '操作失败，请稍后重试'): string {
  if (err instanceof ApiClientError) {
    if (err.status === 403 || err.code === 'FORBIDDEN') {
      return `当前角色没有${permissionLabel(requiredPermission)}权限，请联系管理员。`;
    }
    if (err.status === 409) {
      const detail = sanitizeMerchantMessage(err.message, '');
      return detail ? `订单状态已变化：${detail}，请刷新后重试。` : '订单状态已变化，请刷新后重试。';
    }
    if (err.status === 0) {
      const detail = sanitizeMerchantMessage(err.message, '');
      return `网络异常（结果未知）${detail ? `：${detail}` : ''}。已保留当前弹层，请先查询最新订单状态再决定是否重试。`;
    }
    return sanitizeMerchantMessage(err.message, fallback);
  }
  return err instanceof Error ? sanitizeMerchantMessage(err.message, fallback) : fallback;
}
