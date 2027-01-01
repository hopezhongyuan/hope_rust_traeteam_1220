import { formatBeijingDate, formatBeijingDateTime } from './time';
export type RangePreset = 'today' | 'yesterday' | '7d' | '30d' | 'custom';

export interface RangeInputError {
  code: 'RANGE_INVALID' | 'RANGE_TOO_LONG';
  message: string;
  days: number;
}

/** 403 页返回目标：analytics 无读权限时不提供会再次 403 的总览入口。 */
export function resolveForbiddenHomeTarget(input: {
  isAnalyticsContext: boolean;
  canAnalyticsRead: boolean;
}): string | null {
  if (!input.isAnalyticsContext) return '/admin/product';
  return input.canAnalyticsRead ? '/admin/analytics/overview' : null;
}

/** 403「返回来源页」安全目标：无 analytics:read 时不得指回会再次 403 的 overview。 */
export function resolveForbiddenSourceTarget(input: {
  from: string;
  isAnalyticsContext: boolean;
  canAnalyticsRead: boolean;
  isExportDenied: boolean;
}): string {
  const from = input.from || '';
  if (!from.startsWith('/admin/') || from.startsWith('/admin/403') || from === '/admin/login') return '';
  if (input.isExportDenied && from.startsWith('/admin/analytics/exports')) return '';
  if (input.isAnalyticsContext && !input.canAnalyticsRead && from.startsWith('/admin/analytics/overview')) return '';
  return from;
}

const DATE_RE = /^\d{4}-\d{2}-\d{2}$/;
const dayMs = 86_400_000;

function toUtcMs(date: string): number | null {
  if (!DATE_RE.test(date)) return null;
  const [y, m, d] = date.split('-').map(Number);
  const ms = Date.UTC(y, m - 1, d);
  const dt = new Date(ms);
  return dt.getUTCFullYear() === y && dt.getUTCMonth() === m - 1 && dt.getUTCDate() === d ? ms : null;
}

export function formatDateUtc(ms: number): string {
  return new Date(ms).toISOString().slice(0, 10);
}

/** 固定 Asia/Shanghai 自然日，不受浏览器系统时区影响。 */
export function shanghaiToday(now: Date = new Date()): string {
  return formatBeijingDate(now, '');
}

export function addDays(date: string, days: number): string {
  const ms = toUtcMs(date);
  return ms === null ? date : formatDateUtc(ms + days * dayMs);
}

/** 首尾均包含的自然日天数；非法日期返回 0。 */
export function rangeDays(start: string, end: string): number {
  const s = toUtcMs(start);
  const e = toUtcMs(end);
  if (s === null || e === null) return 0;
  return Math.round((e - s) / dayMs) + 1;
}

export function presetRange(preset: Exclude<RangePreset, 'custom'>, today = shanghaiToday()): { start: string; end: string } {
  if (preset === 'today') return { start: today, end: today };
  if (preset === 'yesterday') {
    const y = addDays(today, -1);
    return { start: y, end: y };
  }
  const count = preset === '7d' ? 7 : 30;
  return { start: addDays(today, -(count - 1)), end: today };
}

/** 前端预检：反向区间不发起查询（ANL-E-04）；>366 天给出预检提示并交由服务端返回真实 400。 */
export function checkRange(start: string, end: string): { days: number; localError: RangeInputError | null; overLimit: RangeInputError | null } {
  const days = rangeDays(start, end);
  if (!start || !end || toUtcMs(start) === null || toUtcMs(end) === null) {
    return {
      days: 0,
      localError: { code: 'RANGE_INVALID', message: '请选择完整的开始与结束日期（YYYY-MM-DD）', days: 0 },
      overLimit: null,
    };
  }
  if (end < start) {
    return {
      days,
      localError: { code: 'RANGE_INVALID', message: '结束日期不能早于开始日期', days },
      overLimit: null,
    };
  }
  if (days > 366) {
    return {
      days,
      localError: null,
      overLimit: { code: 'RANGE_TOO_LONG', message: `当前跨度 ${days} 天，超过 366 天上限，请缩小查询范围`, days },
    };
  }
  return { days, localError: null, overLimit: null };
}

export function formatInt(value: number | null | undefined, empty = false): string {
  if (value === null || value === undefined || !Number.isFinite(value) || empty) return '—';
  return new Intl.NumberFormat('zh-CN', { maximumFractionDigits: 0 }).format(value);
}

export function formatYuan(cents: number | null | undefined, empty = false, withSymbol = true): string {
  if (cents === null || cents === undefined || !Number.isFinite(cents) || empty) return '—';
  const yuan = cents / 100;
  const text = new Intl.NumberFormat('zh-CN', { minimumFractionDigits: 2, maximumFractionDigits: 2 }).format(yuan);
  return withSymbol ? `¥${text}` : text;
}

/** 指标卡大金额用万 / 亿缩写（保留 2 位小数），title/表格仍展示精确到分的金额。 */
export function formatCardMoney(cents: number | null | undefined, empty = false): string {
  if (cents === null || cents === undefined || !Number.isFinite(cents) || empty) return '—';
  const abs = Math.abs(cents);
  if (abs >= 10_000_000_000) return `¥${(cents / 10_000_000_000).toFixed(2)} 亿`;
  if (abs >= 1_000_000) return `¥${(cents / 1_000_000).toFixed(2)} 万`;
  return formatYuan(cents);
}

const ANALYTICS_FIELD_LABELS: Array<[RegExp, string]> = [
  [/\s*\buser_id\b/g, '用户编号'],
  [/\s*\bgoods_id\b/g, '商品编号'],
  [/\s*\bcategory_id\b/g, '分类编号'],
  [/\s*\bdistributor_id\b/g, '分销员编号'],
  [/\s*\b(?:spu_id|sku_id)\b/g, '规格编号'],
  [/\s*\border_id\b/g, '订单编号'],
  [/\s*\bscope_type\b/g, '数据范围类型'],
  [/\s*\brole_code\b/g, '角色编码'],
];

/** 商户可见文案清洗：去掉内部模块序号、文档条款、错误码编号与字段名，统一商户语言。 */
export function sanitizeAnalyticsCopy(text: string | null | undefined): string {
  let out = String(text || '')
    .replace(/\bTECH\s*§[\d.]+/gi, '')
    .replace(/\b(?:ANL|DEC|BR)-[A-Z]?-?\d+\b/g, '')
    .replace(/\s*0[2-9]\s+(?=[\u4e00-\u9fa5])/g, '')
    .replace(/\s*\+\s*level\b\s*/gi, ' + 层级');
  for (const [pattern, label] of ANALYTICS_FIELD_LABELS) out = out.replace(pattern, label);
  return out
    .replace(/（分）/g, '（元）')
    .replace(/\s{2,}/g, ' ')
    .trim();
}

export function formatBps(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) return '—';
  return `${(value / 100).toFixed(2)}%`;
}

export function formatSignedBps(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) return '—';
  const pct = value / 100;
  const sign = pct > 0 ? '+' : pct < 0 ? '-' : '';
  return `${sign}${Math.abs(pct).toFixed(2)}%`;
}

export function formatPpChange(changePpBps: number | null | undefined): string {
  if (changePpBps === null || changePpBps === undefined || !Number.isFinite(changePpBps)) return '—';
  const pt = changePpBps / 100;
  const sign = pt > 0 ? '+' : pt < 0 ? '-' : '';
  return `${sign}${Math.abs(pt).toFixed(2)}pt`;
}

export function formatTurnoverDays(bps: number | null | undefined): string {
  if (bps === null || bps === undefined || !Number.isFinite(bps)) return '—';
  return `${(bps / 10_000).toFixed(2)} 天`;
}

export function formatTimeLabel(iso: string | null | undefined): string {
  return formatBeijingDateTime(iso);
}

export function scopeFilterLabel(scopeFilter: Record<string, unknown> | undefined): string {
  if (!scopeFilter) return '全部';
  const kind = String(scopeFilter.kind || 'all');
  if (kind === 'category') return `指定分类（${Array.isArray(scopeFilter.category_ids) ? scopeFilter.category_ids.length : 0} 个）`;
  if (kind === 'self') return '仅本人';
  return '全部';
}

export function scopeKindLabel(scope: string): string {
  if (scope === 'category') return '指定分类';
  if (scope === 'self') return '仅本人';
  return '全部';
}

export function batchStatusLabel(status: string): string {
  const map: Record<string, string> = {
    success: '已完成',
    failed: '跑批失败',
    running: '执行中',
    missing: '批次缺失',
    none: '未到跑批时点',
  };
  return map[status] || status;
}

export function exportStatusChipClass(status: string): string {
  if (status === 'success') return 'chip-green';
  if (status === 'failed') return 'chip-red';
  if (status === 'expired') return 'chip-gray';
  if (status === 'running') return 'chip-blue';
  return 'chip-amber';
}

export function reconcileMetricLabel(code: string): string {
  const map: Record<string, string> = {
    gmv: 'GMV',
    paid_orders: '支付订单数',
    refund_amount: '退款额',
    new_users: '新增用户',
    commission_total: '佣金支出',
    commission_l1: '一级佣金',
    commission_l2: '二级佣金',
  };
  return map[code] || code;
}

/** 读取当前 location.hash 上的最新查询参数（内部筛选使用 replaceState，不触发整页重挂载）。 */
export function readHashQuery(): Record<string, string> {
  const qs = window.location.hash.split('?')[1] || '';
  const out: Record<string, string> = {};
  new URLSearchParams(qs).forEach((value, key) => {
    out[key] = value;
  });
  return out;
}

export function replaceHashQuery(path: string, query: Record<string, string | number | undefined | null>): void {
  const params = new URLSearchParams();
  for (const [key, value] of Object.entries(query)) {
    if (value !== undefined && value !== null && value !== '') params.set(key, String(value));
  }
  const hash = `${path}${params.size ? `?${params.toString()}` : ''}`;
  history.replaceState(null, '', `${window.location.pathname}${window.location.search}#${hash}`);
}

export function isPositiveId(value: string | undefined): number | undefined {
  if (!value) return undefined;
  const n = Number(value);
  return Number.isInteger(n) && n > 0 ? n : undefined;
}
