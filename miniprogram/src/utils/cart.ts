import type { MpApiError } from '../api/request';
import { formatCents } from './format';

export const GUEST_CART_STORAGE_KEY = 'hope_cart_guest_v1';
export const GUEST_CART_MAX_SKUS = 50;
export const CART_QTY_MAX = 99;
export const GUEST_CART_VERSION = 1;

export type GuestValidHint = 'valid' | 'off_shelf' | 'sold_out';

export interface GuestCartSnapshot {
  product_id: number;
  name: string;
  spec_text: string;
  price_cents: number;
  image_url: string;
  valid_hint: GuestValidHint;
  available_stock: number | null;
}

export interface GuestCartItem {
  sku_id: number;
  qty: number;
  added_at: string;
  snapshot: GuestCartSnapshot;
}

export interface GuestAddInput {
  sku_id: number;
  product_id: number;
  name: string;
  spec_text: string;
  price_cents: number;
  image_url: string;
  available_stock: number | null;
  qty: number;
  nowIso?: string;
}

export interface GuestAddResult {
  ok: boolean;
  items: GuestCartItem[];
  qty: number;
  adjusted: boolean;
  adjustedReason: string | null;
  code?: string;
  message?: string;
}

export function formatCartBadge(qty: number | null | undefined): string {
  const n = Math.max(0, Math.trunc(Number(qty || 0)));
  if (n <= 0) return '';
  return n > 99 ? '99+' : String(n);
}

/** 单 SKU 购物车可改上限：min(可售库存, 99)，商品级限购开启时再按该商品剩余可购数收紧。 */
export function cartRowMaxQty(input: {
  available_stock: number;
  purchase_limit?: number;
  remaining_purchasable?: number;
  currentQty?: number;
}): number {
  const stockCap = input.available_stock > 0 ? Math.min(input.available_stock, CART_QTY_MAX) : CART_QTY_MAX;
  let cap = stockCap;
  if (input.purchase_limit && input.purchase_limit > 0 && typeof input.remaining_purchasable === 'number') {
    cap = Math.min(cap, Math.max(1, input.remaining_purchasable));
  }
  return Math.max(1, Math.min(cap, CART_QTY_MAX));
}

export function cartMaxQtyReason(maxQty: number, availableStock: number, purchaseLimit = 0): string {
  if (availableStock > 0 && maxQty <= availableStock && maxQty < CART_QTY_MAX) {
    return `库存仅剩 ${availableStock} 件`;
  }
  if (purchaseLimit > 0 && maxQty < CART_QTY_MAX && maxQty < availableStock) {
    return `每人限购 ${purchaseLimit} 件，已达可购上限`;
  }
  if (availableStock > 0 && maxQty < CART_QTY_MAX) return `库存仅剩 ${availableStock} 件`;
  return '单件商品最多购买 99 件';
}

/** 购物车错误码逐项映射为可操作提示，避免笼统「操作失败」。 */
export function cartErrorMessage(err: unknown, fallback = '购物车操作未完成，请稍后重试'): string {
  const e = err as Partial<MpApiError> | null | undefined;
  if (!e || typeof e !== 'object') return fallback;
  const details = (e.details || {}) as Record<string, unknown>;
  const num = (key: string): number | null => {
    const v = Number(details[key]);
    return Number.isFinite(v) ? v : null;
  };
  switch (e.code) {
    case 'PURCHASE_LIMIT_EXCEEDED': {
      const limit = num('purchase_limit');
      const remaining = num('remaining_purchasable') ?? num('remaining_qty');
      if (limit !== null && remaining !== null) {
        return remaining > 0
          ? `每人限购 ${limit} 件，剩余可购 ${remaining} 件，请减少数量后再试`
          : `已达每人限购 ${limit} 件上限（剩余可购 0 件），暂不可继续加购或改量`;
      }
      return e.message || '已达商品每人限购上限，请减少购买数量后再试';
    }
    case 'CART_SKU_OFF_SHELF':
      return '商品已下架或已删除，无法加入或修改购物车，可在购物车清理失效商品';
    case 'CART_SKU_SOLD_OUT':
      return '商品已售罄（可售库存 0 件），暂时无法加购，请选择其他规格或商品';
    case 'CART_QTY_LIMIT_EXCEEDED':
      return '单件商品最多购买 99 件，请将数量调至 1–99 后重试';
    case 'CART_LIMIT_EXCEEDED':
      return '购物车最多容纳 100 款商品，请先删除或清理部分商品后再添加';
    case 'CART_GUEST_LIMIT_EXCEEDED':
      return '未登录最多暂存 50 款商品，登录后可继续添加';
    case 'CART_ITEM_NOT_FOUND':
      return '该商品已不在购物车中（可能已结算或在其他端移除），下拉刷新即可同步';
    case 'CART_ITEM_INVALID':
      return '失效商品不可勾选或改量，请查看已下架/已售罄标签或一键清理';
    case 'CART_RATE_LIMITED':
      return '购物车操作太频繁，请稍候约 1 分钟后再试';
    case 'SKU_NOT_FOUND':
      return '商品或规格不存在，无法加购，请返回商品列表重新选择';
    case 'UNAUTHORIZED':
      return '登录状态已失效，请重新登录后再操作购物车';
    case 'VALIDATION_ERROR':
      return `数量或参数不符合要求（${e.field || 'qty'}）：需为 1–99 的整数`;
    case 'NETWORK_ERROR':
      return `${fallback}：网络异常或请求超时，请检查网络后重试`;
    default:
      break;
  }
  if (e.statusCode === 401) return '登录状态已失效，请重新登录后再操作购物车';
  if (e.statusCode === 429) return '购物车操作太频繁，请稍候约 1 分钟后再试';
  if (!e.statusCode || e.statusCode === 0) return `${fallback}：网络异常，请检查网络连接后重试`;
  return e.message ? `${e.message}（${e.code || e.statusCode}）` : fallback;
}

export function parseGuestCart(raw: unknown): GuestCartItem[] {
  let parsed: unknown = raw;
  if (typeof raw === 'string') {
    if (!raw.trim()) return [];
    try {
      parsed = JSON.parse(raw);
    } catch {
      return [];
    }
  }
  const list = Array.isArray(parsed)
    ? parsed
    : parsed && typeof parsed === 'object' && Array.isArray((parsed as { items?: unknown }).items)
      ? ((parsed as { items: unknown[] }).items)
      : [];
  const bySku = new Map<number, GuestCartItem>();
  for (const entry of list) {
    if (!entry || typeof entry !== 'object') continue;
    const item = entry as Partial<GuestCartItem>;
    const skuId = Number(item.sku_id);
    const qty = Number(item.qty);
    if (!Number.isInteger(skuId) || skuId <= 0 || !Number.isInteger(qty) || qty < 1) continue;
    const s = (item.snapshot && typeof item.snapshot === 'object' ? item.snapshot : {}) as Partial<GuestCartSnapshot>;
    const hint: GuestValidHint = s.valid_hint === 'off_shelf' || s.valid_hint === 'sold_out' ? s.valid_hint : 'valid';
    const stock = s.available_stock === null || s.available_stock === undefined ? null : Number(s.available_stock);
    const prev = bySku.get(skuId);
    const nextItem: GuestCartItem = {
      sku_id: skuId,
      qty: Math.min(99, prev ? prev.qty + qty : qty),
      added_at: typeof item.added_at === 'string' && item.added_at ? item.added_at : new Date(0).toISOString(),
      snapshot: {
        product_id: Number(s.product_id || 0),
        name: String(s.name || ''),
        spec_text: String(s.spec_text || ''),
        price_cents: Math.max(0, Math.trunc(Number(s.price_cents || 0))),
        image_url: String(s.image_url || ''),
        valid_hint: hint,
        available_stock: stock !== null && Number.isFinite(stock) ? stock : null,
      },
    };
    bySku.set(skuId, nextItem);
  }
  return Array.from(bySku.values()).slice(0, GUEST_CART_MAX_SKUS);
}

export function serializeGuestCart(items: GuestCartItem[]): string {
  return JSON.stringify({ version: GUEST_CART_VERSION, items });
}

export function guestItemMaxQty(item: GuestCartItem): number {
  const stock = item.snapshot.available_stock;
  return stock !== null && stock > 0 ? Math.min(stock, CART_QTY_MAX) : CART_QTY_MAX;
}

export function guestItemValid(item: GuestCartItem): boolean {
  return item.snapshot.valid_hint !== 'off_shelf' && item.snapshot.valid_hint !== 'sold_out';
}

export function addToGuestItems(existing: GuestCartItem[], input: GuestAddInput): GuestAddResult {
  const qty = Number(input.qty);
  if (!Number.isInteger(qty) || qty < 1 || qty > CART_QTY_MAX) {
    return { ok: false, items: existing, qty: 0, adjusted: false, adjustedReason: null, code: 'VALIDATION_ERROR', message: '加购数量需为 1–99 的整数' };
  }
  if (input.available_stock === 0) {
    return { ok: false, items: existing, qty: 0, adjusted: false, adjustedReason: null, code: 'CART_SKU_SOLD_OUT', message: cartErrorMessage({ code: 'CART_SKU_SOLD_OUT' }) };
  }
  const cap = input.available_stock !== null && input.available_stock > 0 ? Math.min(input.available_stock, CART_QTY_MAX) : CART_QTY_MAX;
  const found = existing.find((i) => i.sku_id === input.sku_id);
  if (!found && existing.length >= GUEST_CART_MAX_SKUS) {
    return {
      ok: false,
      items: existing,
      qty: 0,
      adjusted: false,
      adjustedReason: null,
      code: 'CART_GUEST_LIMIT_EXCEEDED',
      message: cartErrorMessage({ code: 'CART_GUEST_LIMIT_EXCEEDED' }),
    };
  }
  const snapshot: GuestCartSnapshot = {
    product_id: input.product_id,
    name: input.name,
    spec_text: input.spec_text,
    price_cents: input.price_cents,
    image_url: input.image_url,
    valid_hint: 'valid',
    available_stock: input.available_stock,
  };
  if (found) {
    const sum = found.qty + qty;
    const finalQty = Math.min(sum, cap);
    const next = existing.map((i) => (i.sku_id === input.sku_id ? { ...i, qty: finalQty, snapshot } : i));
    return {
      ok: true,
      items: next,
      qty: finalQty,
      adjusted: finalQty < sum,
      adjustedReason: finalQty < sum ? (cap === CART_QTY_MAX ? 'qty_limit' : 'stock') : null,
    };
  }
  const finalQty = Math.min(qty, cap);
  const next = [
    ...existing,
    { sku_id: input.sku_id, qty: finalQty, added_at: input.nowIso || new Date().toISOString(), snapshot },
  ];
  return {
    ok: true,
    items: next,
    qty: finalQty,
    adjusted: finalQty < qty,
    adjustedReason: finalQty < qty ? (cap === CART_QTY_MAX ? 'qty_limit' : 'stock') : null,
  };
}

export function updateGuestItemQty(items: GuestCartItem[], skuId: number, qty: number): GuestCartItem[] {
  return items.map((i) => (i.sku_id === skuId ? { ...i, qty: Math.min(guestItemMaxQty(i), Math.max(1, Math.trunc(qty))) } : i));
}

export function removeGuestItemsBySku(items: GuestCartItem[], skuIds: number[]): GuestCartItem[] {
  const set = new Set(skuIds);
  return items.filter((i) => !set.has(i.sku_id));
}

export function guestValidQty(items: GuestCartItem[]): number {
  return items.reduce((sum, i) => sum + (guestItemValid(i) ? i.qty : 0), 0);
}

export function toMergeItemsPayload(items: GuestCartItem[]): Array<{ sku_id: number; qty: number }> {
  const bySku = new Map<number, number>();
  for (const i of items) {
    if (i.qty < 1) continue;
    bySku.set(i.sku_id, Math.min(CART_QTY_MAX, (bySku.get(i.sku_id) || 0) + i.qty));
  }
  return Array.from(bySku.entries()).map(([sku_id, qty]) => ({ sku_id, qty }));
}

export function buildMergeSummaryText(input: {
  merged_qty: number;
  clamped_qty: number;
  limit_clamped_qty?: number;
  invalid_items: number;
  soldOutInvalidCount?: number;
  limitRejectedCount?: number;
}): string {
  const parts: string[] = [];
  if (input.merged_qty > 0 || (input.invalid_items === 0 && input.clamped_qty === 0)) {
    parts.push(`已合并 ${input.merged_qty} 件`);
  }
  if (input.clamped_qty > 0) {
    let t = `${input.clamped_qty} 件按库存调整`;
    if (input.limit_clamped_qty && input.limit_clamped_qty > 0) t += `（含 ${input.limit_clamped_qty} 件按限购截断）`;
    parts.push(t);
  }
  if (input.invalid_items > 0) {
    let t = `${input.invalid_items} 件未加入`;
    if (input.soldOutInvalidCount && input.soldOutInvalidCount > 0) t += `，含 ${input.soldOutInvalidCount} 件已售罄未加入`;
    parts.push(t);
  }
  if (input.limitRejectedCount && input.limitRejectedCount > 0) {
    parts.push(`${input.limitRejectedCount} 款已达限购未并入`);
  }
  return parts.join('；');
}

export function normalizeCheckoutItems(raw: unknown): { items: Array<{ sku_id: number; qty: number }>; error: string } {
  let parsed: unknown = raw;
  if (typeof raw === 'string') {
    if (!raw.trim()) return { items: [], error: '缺少已选商品明细' };
    let candidate = raw;
    try {
      candidate = decodeURIComponent(raw);
    } catch { /* already decoded */ }
    try {
      parsed = JSON.parse(candidate);
    } catch {
      try {
        parsed = JSON.parse(raw);
      } catch {
        return { items: [], error: '结算商品明细格式不正确，请返回购物车重新勾选' };
      }
    }
  }
  if (!Array.isArray(parsed) || !parsed.length) return { items: [], error: '缺少已选商品明细，请返回购物车勾选商品' };
  if (parsed.length > 100) return { items: [], error: '单笔订单最多 100 条明细，请分批结算' };
  const bySku = new Map<number, number>();
  for (const entry of parsed) {
    if (!entry || typeof entry !== 'object') return { items: [], error: '结算商品明细格式不正确' };
    const skuId = Number((entry as { sku_id?: unknown }).sku_id);
    const qty = Number((entry as { qty?: unknown }).qty);
    if (!Number.isInteger(skuId) || skuId <= 0 || !Number.isInteger(qty) || qty < 1 || qty > CART_QTY_MAX) {
      return { items: [], error: '结算商品数量需为 1–99 的整数' };
    }
    bySku.set(skuId, Math.min(CART_QTY_MAX, (bySku.get(skuId) || 0) + qty));
  }
  return { items: Array.from(bySku.entries()).map(([sku_id, qty]) => ({ sku_id, qty })), error: '' };
}

export function buildCartCheckoutUrl(items: Array<{ sku_id: number; qty: number }>): string {
  return `/pages/order/confirm?source=cart&items=${encodeURIComponent(JSON.stringify(items))}`;
}

export interface CartRowViewModel {
  sku_id: number;
  product_id: number;
  product_name: string;
  spec_text: string;
  image_url: string;
  price_cents: number;
  priceText: string;
  qty: number;
  selected: boolean;
  valid: boolean;
  invalid_label: string;
  available_stock: number;
  purchase_limit: number;
  maxQty: number;
  minusDisabled: boolean;
  plusDisabled: boolean;
  limitTip: string;
  limitText: string;
  refTag: string;
  swipeX: number;
}

export function buildCartSummary(rows: CartRowViewModel[]): {
  selectedQty: number;
  selectedAmountText: string;
  selectedAmountCents: number;
  allSelected: boolean;
  validCount: number;
  validQty: number;
} {
  let selectedQty = 0;
  let selectedAmountCents = 0;
  let validCount = 0;
  let validQty = 0;
  for (const r of rows) {
    if (!r.valid) continue;
    validCount += 1;
    validQty += r.qty;
    if (r.selected) {
      selectedQty += r.qty;
      selectedAmountCents += r.price_cents * r.qty;
    }
  }
  return {
    selectedQty,
    selectedAmountText: formatCents(selectedAmountCents),
    selectedAmountCents,
    allSelected: validCount > 0 && rows.filter((r) => r.valid).every((r) => r.selected),
    validCount,
    validQty,
  };
}

export function readGuestCartStorage(): GuestCartItem[] {
  try {
    if (typeof wx === 'undefined' || typeof wx.getStorageSync !== 'function') return [];
    return parseGuestCart(wx.getStorageSync(GUEST_CART_STORAGE_KEY));
  } catch {
    return [];
  }
}

export function writeGuestCartStorage(items: GuestCartItem[]): void {
  try {
    if (typeof wx === 'undefined' || typeof wx.setStorageSync !== 'function') return;
    if (!items.length) {
      wx.removeStorageSync(GUEST_CART_STORAGE_KEY);
      return;
    }
    wx.setStorageSync(GUEST_CART_STORAGE_KEY, serializeGuestCart(items));
  } catch { /* ignore storage quota errors */ }
}

export function clearGuestCartStorage(): void {
  try {
    if (typeof wx === 'undefined' || typeof wx.removeStorageSync !== 'function') return;
    wx.removeStorageSync(GUEST_CART_STORAGE_KEY);
  } catch { /* ignore */ }
}
