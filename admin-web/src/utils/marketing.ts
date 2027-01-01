import { ApiClientError } from '../api/client';
import { centsToYuanInput, yuanToCents } from './format';

export const MARKETING_STATUS_LABEL: Record<string, string> = {
  enabled: '启用',
  disabled: '停用',
  active: '进行中',
  upcoming: '未开始',
  ended: '已结束',
  completed: '已完成',
  failed: '失败',
  unused: '未使用',
  used: '已使用',
  expired: '已过期',
  voided: '已作废',
  pending: '待审核',
  approved: '已通过',
  rejected: '已拒绝',
  hidden: '已隐藏',
};

export function marketingStatusLabel(status: string | null | undefined): string {
  return status ? MARKETING_STATUS_LABEL[status] || status : '—';
}

export function marketingStatusChipClass(status: string | null | undefined): string {
  switch (status) {
    case 'enabled':
    case 'active':
    case 'completed':
    case 'approved':
      return 'chip-green';
    case 'pending':
    case 'upcoming':
      return 'chip-amber';
    case 'rejected':
    case 'failed':
      return 'chip-red';
    case 'disabled':
    case 'hidden':
    case 'expired':
      return 'chip-gray';
    case 'unused':
      return 'chip-blue';
    case 'used':
      return 'chip-gray';
    default:
      return 'chip-blue';
  }
}

export function discountRateLabel(bps: number): string {
  if (bps >= 10000) return '无折扣';
  if (bps <= 0) return '0 折';
  const zhe = bps / 1000;
  return `${Number.isInteger(zhe) ? zhe.toFixed(0) : zhe.toFixed(1)} 折`;
}

export function formatPoints(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) return '0';
  return Math.trunc(value).toLocaleString('en-US');
}

export function formatMoney(cents: number | null | undefined): string {
  const value = Number(cents || 0);
  const neg = value < 0;
  const abs = Math.abs(Math.trunc(value));
  return `${neg ? '-' : ''}¥${Math.floor(abs / 100).toLocaleString('en-US')}.${String(abs % 100).padStart(2, '0')}`;
}

/** 操作人展示：系统自动处理统一显示为“系统”，避免暴露内部账号名。 */
export function operatorLabel(operator: string | null | undefined): string {
  const raw = (operator || '').trim();
  if (!raw || raw.toLowerCase() === 'system') return '系统';
  return raw;
}

export function channelLabel(channel: string): string {
  return ({ claim: '领券中心', grant: '定向发放', exchange: '积分兑换' } as Record<string, string>)[channel] || channel || '—';
}

export function couponValidityText(item: { valid_type: string; valid_from?: string | null; valid_to?: string | null; valid_days?: number | null }, formatTime: (iso?: string | null) => string): string {
  if (item.valid_type === 'relative') return `领取后 ${item.valid_days ?? 0} 天`;
  return `${formatTime(item.valid_from)} 至 ${formatTime(item.valid_to)}`;
}

export function percentInputToBps(raw: string): { bps: number | null; error: string } {
  const value = String(raw).trim();
  if (!/^\d{1,3}(\.\d{1,2})?$/.test(value)) return { bps: null, error: '折扣率需为 0–100 的数值，最多两位小数' };
  const bps = Math.round(Number(value) * 100);
  if (bps < 0 || bps > 10000) return { bps: null, error: '折扣率必须在 0–100% 之间' };
  return { bps, error: '' };
}

export function formatPointRatio(value: number | null | undefined): string {
  const n = Number.isFinite(Number(value)) ? Number(value) : 0;
  return String(Number(n.toFixed(1)));
}

export function parsePointRatioInput(raw: string | number): { ratio: number | null; error: string } {
  const s = String(raw).trim();
  if (s.endsWith('%')) {
    const pctRaw = s.slice(0, -1).trim();
    if (!/^\d{1,4}$/.test(pctRaw)) return { ratio: null, error: '按百分比填写时请填整数（如 100%、250%）' };
    const pct = Number(pctRaw);
    if (pct > 1000 || pct % 10 !== 0) return { ratio: null, error: '百分比须为 0%–1000% 之间 10% 的整数倍' };
    return { ratio: pct / 100, error: '' };
  }
  if (!/^\d{1,2}(\.\d)?$/.test(s)) return { ratio: null, error: '每元返积分需为 0–10 的数值，最多 1 位小数' };
  const n = Number(s);
  if (n < 0 || n > 10) return { ratio: null, error: '每元返积分须在 0–10 之间' };
  return { ratio: n, error: '' };
}

export function pointRuleExamplePoints(ratio: number | null | undefined, amountYuan = 80): number {
  const tenths = Math.max(0, Math.min(100, Math.round(Number(ratio || 0) * 10)));
  return Math.floor((Math.round(amountYuan * 100) * tenths) / 1000);
}

export function parseNonNegativeInt(raw: string): number | null {
  if (!/^\d+$/.test(String(raw).trim())) return null;
  const n = Number(raw);
  return Number.isSafeInteger(n) && n >= 0 ? n : null;
}

export function parsePositiveInt(raw: string): number | null {
  const n = parseNonNegativeInt(raw);
  return n !== null && n > 0 ? n : null;
}

export function defaultExchangeGoodsName(productName: string, specText: string): string {
  const product = String(productName || '').trim();
  const spec = String(specText || '').trim();
  const raw = spec ? `${product} ${spec}` : product;
  return Array.from(raw).slice(0, 60).join('');
}

export interface BoundSkuStockTarget {
  id: number;
  sku_id: number | null;
  sku_code?: string | null;
  name?: string | null;
}

export interface BoundSkuStockRow {
  id: number;
  sku_id: number | null;
  sku_available_stock: number | null;
  stock: number;
}

export type BoundSkuStockPageFetcher = (query: { keyword: string; page: number; page_size: number }) => Promise<{
  items: BoundSkuStockRow[];
  has_more: boolean;
}>;

export async function fetchBoundSkuStock(fetchPage: BoundSkuStockPageFetcher, target: BoundSkuStockTarget): Promise<number | null> {
  if (target.sku_id === null || target.sku_id === undefined) return null;
  const keyword = String(target.sku_code || target.name || '').trim();
  for (let page = 1; page <= 50; page += 1) {
    const res = await fetchPage({ keyword, page, page_size: 100 });
    const items = Array.isArray(res.items) ? res.items : [];
    const found = items.find((g) => g.id === target.id);
    if (found) {
      if (found.sku_id !== target.sku_id) return null;
      const raw = found.sku_available_stock ?? found.stock ?? 0;
      const n = Number(raw);
      return Number.isFinite(n) ? Math.max(0, Math.trunc(n)) : 0;
    }
    if (!res.has_more || !items.length) return null;
  }
  return null;
}

export function nonNegativeYuanToCents(raw: string): number | null {
  const value = String(raw).trim();
  if (value === '0' || value === '0.0' || value === '0.00') return 0;
  return yuanToCents(value);
}

export function nonNegativeCentsInput(cents: number | null | undefined): string {
  return centsToYuanInput(cents ?? 0);
}

export function parseUserIds(raw: string): { ids: number[]; error: string } {
  const parts = raw.split(/[\s,，、;；]+/).filter(Boolean);
  if (!parts.length) return { ids: [], error: '请输入至少一个用户 ID' };
  const ids = new Set<number>();
  for (const part of parts) {
    if (!/^\d+$/.test(part) || Number(part) <= 0) return { ids: [], error: `用户 ID「${part}」无效，须为正整数` };
    ids.add(Number(part));
  }
  return { ids: [...ids], error: '' };
}

export function validateJumpTarget(type: string, target: string): string {
  const value = target.trim();
  if (type === 'product' || type === 'category') {
    return /^[1-9]\d*$/.test(value) ? '' : '跳转目标需为正整数 ID';
  }
  if (type === 'page') {
    return value === 'home' || /^[1-9]\d*$/.test(value) ? '' : '微页面目标需为 home 或正整数页面 ID';
  }
  return '请选择跳转类型';
}

export function highlightSegments(text: string, hitWords: string[]): Array<{ text: string; hit: boolean }> {
  const words = [...new Set((hitWords || []).map((w) => String(w || '')).filter(Boolean))].sort((a, b) => b.length - a.length);
  if (!text || !words.length) return [{ text: text || '', hit: false }];
  const escaped = words.map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'));
  const re = new RegExp(`(${escaped.join('|')})`, 'g');
  const out: Array<{ text: string; hit: boolean }> = [];
  let last = 0;
  for (const match of text.matchAll(re)) {
    const idx = match.index ?? 0;
    if (idx > last) out.push({ text: text.slice(last, idx), hit: false });
    out.push({ text: match[0], hit: true });
    last = idx + match[0].length;
  }
  if (last < text.length) out.push({ text: text.slice(last), hit: false });
  return out.length ? out : [{ text, hit: false }];
}

const ERROR_TEXT: Record<string, string> = {
  FORBIDDEN: '当前角色缺少操作权限（403 FORBIDDEN），本次操作已写入失败日志。',
  LEVEL_THRESHOLD_DUPLICATE: '成长值阈值已存在（409 LEVEL_THRESHOLD_DUPLICATE），请换一个唯一阈值。',
  LEVEL_NAME_DUPLICATE: '等级名称已存在（409 LEVEL_NAME_DUPLICATE），请修改名称。',
  TOTAL_QTY_BELOW_ISSUED: '发放总量不能小于已发放数量（409 TOTAL_QTY_BELOW_ISSUED）。',
  COUPON_OFF_SHELF: '优惠券已停用，不可领取或发放（409 COUPON_OFF_SHELF）。',
  COUPON_EXPIRED: '优惠券已过期（409 COUPON_EXPIRED）。',
  COUPON_LIMIT_EXCEEDED: '已达到每人限领上限（409 COUPON_LIMIT_EXCEEDED）。',
  COUPON_SOLD_OUT: '优惠券发放量已领完（409 COUPON_SOLD_OUT）。',
  COMMUNITY_STATUS_INVALID: '当前状态不支持该审核动作（409 COMMUNITY_STATUS_INVALID），列表已刷新请重试。',
  EXCHANGE_GOODS_UNAVAILABLE: '兑换商品已下架、绑定商品不可售或规格已失效（409 EXCHANGE_GOODS_UNAVAILABLE）。',
  SKU_NOT_FOUND: '所选 SKU 不存在或已删除，请重新搜索并选择有效规格（404 SKU_NOT_FOUND）。',
  PRODUCT_NOT_ON_SALE: '绑定商品未上架或已下架，请选择已上架的可售商品（409 PRODUCT_NOT_ON_SALE）。',
  SKU_PRODUCT_MISMATCH: '所选规格不属于当前绑定商品，请重新选择商品与规格（409 SKU_PRODUCT_MISMATCH）。',
  EXCHANGE_SKU_DUPLICATE: '该 SKU 已被其他启用中的兑换商品绑定，请更换规格或先停用原绑定项（409 EXCHANGE_SKU_DUPLICATE）。',
  EXCHANGE_STOCK_INSUFFICIENT: 'SKU 可售库存不足，无法创建、绑定或启用，请先补充库存或更换规格（409 EXCHANGE_STOCK_INSUFFICIENT）。',
  ASSET_IN_USE: '素材正在被引用，不能删除（409 ASSET_IN_USE）。',
};

export function marketingErrorMessage(err: unknown, fallback = '操作失败，请稍后重试'): string {
  const e = err as { code?: string; status?: number; message?: string; field?: string | null } | null;
  const code = e?.code || '';
  if (ERROR_TEXT[code]) return ERROR_TEXT[code];
  if (err instanceof ApiClientError || (e && typeof e.message === 'string')) {
    const prefix = e?.status ? `HTTP ${e.status}${code ? ` · ${code}` : ''}：` : '';
    return `${prefix}${e?.message || fallback}${e?.field ? `（字段 ${e.field}）` : ''}`;
  }
  return fallback;
}

export const MARKETING_STATES_GUIDE = [
  { key: 'COUPON_STACK_FORBIDDEN', badge: '409', chip: 'chip-amber', title: '券叠加禁止', desc: '一单仅可用一张券；内部 quote 传多张不同券返回 409，订单页仅从本人未使用券单选。' },
  { key: 'COUPON_EXPIRED / COUPON_USED', badge: '409', chip: 'chip-amber', title: '过期与已用券', desc: '服务端 quote 惰性过期并校验状态，返回 COUPON_EXPIRED / COUPON_USED；退款仅退未过期原券。' },
  { key: 'POINTS_INSUFFICIENT', badge: '409', chip: 'chip-amber', title: '积分不足与库存并发', desc: '积分扣减与库存条件更新同事务，失败整单回滚，不生成半成品兑换单。' },
  { key: 'LEVEL_THRESHOLD_DUPLICATE', badge: '409', chip: 'chip-amber', title: '等级阈值唯一', desc: '重复阈值返回 409 LEVEL_THRESHOLD_DUPLICATE；折扣率限 0–100%，超出返回 400 字段错误。' },
  { key: 'EXCHANGE_FINAL', badge: '409', chip: 'chip-amber', title: '兑换不可撤销', desc: '兑换提交即 completed 终态，不提供撤销入口；cancel 契约固定返回 409 EXCHANGE_FINAL。' },
  { key: 'REJECT_REASON', badge: '400', chip: 'chip-red', title: '拒绝必须填写理由', desc: '主题与评论拒绝理由必填 1–200 字；敏感词命中转人工复核，不自动拒绝。' },
  { key: 'FORBIDDEN', badge: '403', chip: 'chip-red', title: '权限逐接口校验', desc: 'marketing:read 只读；等级/积分/兑换品/广告需 marketing:config，券操作需 marketing:coupon，审核需 marketing:community。' },
  { key: 'LOADING / EMPTY', badge: '四态', chip: 'chip-blue', title: '加载、空态、失败保留', desc: '首屏骨架不跳动；无结果展示空态与清除筛选；刷新失败保留已有列表并提供重试。' },
] as const;

export const UNOPENED_MARKETING_ITEMS = [
  { name: '黑名单', reason: '文档与 TECH §16.4 未实现黑名单能力，本端不提供入口。' },
  { name: '按会员等级限制领券', reason: '券模板无等级限制字段，领券中心与发放页只按每人限领 per_user_limit 展示与校验。' },
  { name: '独立限时活动玩法', reason: '仅支持券固定起止有效期与广告展示时段，不提供拼团/秒杀/限时活动独立配置入口。' },
  { name: '券作废入口', reason: '后端保留 voided 状态枚举但无作废接口，本端不提供作废按钮。' },
  { name: '敏感词后台配置', reason: '词库为服务端内置最小集，后台只展示服务端返回的 hit_words 与人工审核入口，不提供词库维护。' },
  { name: '广告曝光/点击统计', reason: '07 统计未实现且本期明确范围外，仅展示服务端可用的券发放/核销统计。' },
] as const;
