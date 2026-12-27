import { authApiRequest } from './user';
import { MpApiError } from './request';
import { fetchMpProductDetail } from './request';
import { getAccessToken } from '../utils/session';
import {
  addToGuestItems as addToGuestItemsPure,
  buildMergeSummaryText,
  cartErrorMessage,
  formatCartBadge,
  guestValidQty,
  parseGuestCart,
  readGuestCartStorage,
  serializeGuestCart,
  toMergeItemsPayload,
  clearGuestCartStorage,
  writeGuestCartStorage,
  type GuestCartItem,
} from '../utils/cart';

export interface CartItemView {
  id: number;
  sku_id: number;
  product_id: number;
  product_name: string;
  spec_text: string;
  image_url: string;
  price_cents: number;
  qty: number;
  available_stock: number;
  purchase_limit: number;
  purchased_qty: number;
  remaining_purchasable: number;
  selected: boolean;
  valid: boolean;
  status: string;
  invalid_reason: string | null;
  invalid_label: string | null;
  line_amount_cents: number;
  created_at: string;
  updated_at: string;
}

export interface CartSummaryView {
  selected_qty: number;
  selected_amount_cents: number;
  selected_amount: string;
  valid_count: number;
  invalid_count: number;
  valid_qty: number;
  total_qty: number;
  all_selected: boolean;
}

export interface CartAdjustmentView {
  sku_id: number;
  previous_qty: number;
  qty: number;
  reason: string;
  message: string;
}

export interface CartResponse {
  items: CartItemView[];
  valid_items: CartItemView[];
  invalid_items: CartItemView[];
  summary: CartSummaryView;
  adjustments: CartAdjustmentView[];
  page: number;
  page_size: number;
  total: number;
  has_more: boolean;
}

export interface CartItemMutationResponse {
  sku_id: number;
  product_id: number;
  requested_qty: number;
  qty: number;
  adjusted: boolean;
  adjusted_reason: string | null;
  available_stock: number;
  purchase_limit: number;
  purchased_qty: number;
  remaining_purchasable: number;
  created: boolean;
  item: CartItemView | null;
}

export interface CartRemoveResponse {
  removed: number;
  removed_count: number;
  sku_ids: number[];
}

export interface CartSelectResponse {
  selected: boolean;
  updated_count: number;
  summary: CartSummaryView;
}

export interface CartMergeSummary {
  merged_qty: number;
  clamped_qty: number;
  invalid_items: number;
  limit_clamped_qty: number;
  invalid_sku_ids: number[];
  limit_rejected_sku_ids: number[];
}

export interface CartMergeResponse {
  items: CartItemView[];
  valid_items: CartItemView[];
  invalid_cart_items: CartItemView[];
  summary: CartSummaryView;
  adjustments: CartAdjustmentView[];
  page: number;
  page_size: number;
  total: number;
  has_more: boolean;
  merged_qty: number;
  clamped_qty: number;
  invalid_items: number;
  limit_clamped_qty: number;
  invalid_sku_ids: number[];
  limit_rejected_sku_ids: number[];
  merge_summary: CartMergeSummary;
}

export function fetchMpCart(query: { page?: number; page_size?: number } = {}): Promise<CartResponse> {
  return authApiRequest<CartResponse>('/mp/cart', {
    method: 'GET',
    query: { page: query.page ?? 1, page_size: query.page_size ?? 20 },
  });
}

/** 请求体严格只有 sku_id 与 qty，不携带分销员或分享参数。 */
export function addMpCartItem(body: { sku_id: number; qty: number }): Promise<CartItemMutationResponse> {
  return authApiRequest<CartItemMutationResponse>('/mp/cart/items', {
    method: 'POST',
    data: { sku_id: body.sku_id, qty: body.qty },
  });
}

export function updateMpCartItemQty(skuId: number, qty: number): Promise<CartItemMutationResponse> {
  return authApiRequest<CartItemMutationResponse>(`/mp/cart/items/${encodeURIComponent(String(skuId))}`, {
    method: 'PATCH',
    data: { qty },
  });
}

export function setMpCartItemSelected(skuId: number, selected: boolean): Promise<CartSelectResponse> {
  return authApiRequest<CartSelectResponse>(`/mp/cart/items/${encodeURIComponent(String(skuId))}/selected`, {
    method: 'PATCH',
    data: { selected },
  });
}

export function removeMpCartItems(skuIds: number[]): Promise<CartRemoveResponse> {
  return authApiRequest<CartRemoveResponse>('/mp/cart/items/remove', {
    method: 'POST',
    data: { sku_ids: skuIds },
  });
}

export function clearMpCartInvalid(): Promise<CartRemoveResponse> {
  return authApiRequest<CartRemoveResponse>('/mp/cart/invalid/clear', {
    method: 'POST',
    data: {},
  });
}

export function selectAllMpCart(selected: boolean): Promise<CartSelectResponse> {
  return authApiRequest<CartSelectResponse>('/mp/cart/select-all', {
    method: 'POST',
    data: { selected },
  });
}

export function mergeMpCart(body: {
  batch_id: string;
  items: Array<{ sku_id: number; qty: number }>;
}): Promise<CartMergeResponse> {
  return authApiRequest<CartMergeResponse>('/mp/cart/merge', {
    method: 'POST',
    data: { batch_id: body.batch_id, items: body.items },
  });
}

/** 刷新本机暂存商品的服务端状态快照（仅只读详情接口，用于未登录态失效展示与合并前提示）。 */
export async function refreshGuestCartStatus(items: GuestCartItem[]): Promise<GuestCartItem[]> {
  if (!items.length) return items;
  const productIds = Array.from(new Set(items.map((i) => i.snapshot.product_id).filter((id) => id > 0)));
  const detailMap = new Map<number, Awaited<ReturnType<typeof fetchMpProductDetail>> | 'off_shelf' | null>();
  await Promise.all(productIds.slice(0, 30).map(async (pid) => {
    try {
      const d = await fetchMpProductDetail(pid);
      detailMap.set(pid, d);
    } catch (err) {
      if (err instanceof MpApiError && (err.statusCode === 404 || err.statusCode === 409 || err.code === 'PRODUCT_OFF_SALE')) {
        detailMap.set(pid, 'off_shelf');
      } else {
        detailMap.set(pid, null);
      }
    }
  }));
  return items.map((item) => {
    const d = detailMap.get(item.snapshot.product_id);
    if (!d || d === 'off_shelf' || d.status !== 'on_sale') {
      if (d === 'off_shelf' || (d && d.status !== 'on_sale')) {
        return { ...item, snapshot: { ...item.snapshot, valid_hint: 'off_shelf' as const } };
      }
      return item;
    }
    const sku = d.skus.find((s) => s.id === item.sku_id);
    if (!sku) return { ...item, snapshot: { ...item.snapshot, valid_hint: 'off_shelf' as const } };
    const stock = sku.available_stock === null || sku.available_stock === undefined ? null : sku.available_stock;
    const soldOut = sku.sold_out === true || stock === 0;
    return {
      ...item,
      snapshot: {
        ...item.snapshot,
        name: d.name || item.snapshot.name,
        spec_text: sku.spec_text || item.snapshot.spec_text,
        price_cents: sku.price_cents || item.snapshot.price_cents,
        image_url: d.main_image_url || item.snapshot.image_url,
        valid_hint: soldOut ? ('sold_out' as const) : ('valid' as const),
        available_stock: stock,
      },
    };
  });
}

export async function getCartBadgeText(): Promise<string> {
  if (getAccessToken()) {
    try {
      const res = await fetchMpCart({ page: 1, page_size: 1 });
      return formatCartBadge(res.summary.valid_qty);
    } catch {
      return '';
    }
  }
  return formatCartBadge(guestValidQty(readGuestCartStorage()));
}

export interface GuestMergeOutcome {
  attempted: boolean;
  ok: boolean;
  message: string;
  response?: CartMergeResponse;
}

let inflightMerge: Promise<GuestMergeOutcome> | null = null;
let pendingBatch: { batch_id: string; signature: string } | null = null;
let lastMergeNotice = '';
let mergeFailurePending = false;

export function consumeMergeFailurePending(): boolean {
  const failed = mergeFailurePending;
  mergeFailurePending = false;
  return failed;
}

function newBatchId(): string {
  const rand = Math.random().toString(36).slice(2, 10);
  return `cb_${Date.now().toString(36)}_${rand}`;
}

export function peekLastMergeNotice(): string {
  return lastMergeNotice;
}

export function consumeLastMergeNotice(): string {
  const msg = lastMergeNotice;
  lastMergeNotice = '';
  return msg;
}

export function setMergeNotice(message: string): void {
  lastMergeNotice = message;
}

/** 登录后合并本机暂存：单飞防重、失败保留暂存与同一 batch_id 供重试、成功清空暂存。 */
export function ensureGuestCartMerged(): Promise<GuestMergeOutcome> {
  if (!getAccessToken()) {
    return Promise.resolve({ attempted: false, ok: false, message: '请先登录后再合并本机商品' });
  }
  if (inflightMerge) return inflightMerge;
  inflightMerge = (async () => {
    const rawItems = readGuestCartStorage();
    if (!rawItems.length) {
      pendingBatch = null;
      return { attempted: false, ok: true, message: '' };
    }
    const items = await refreshGuestCartStatus(rawItems);
    writeGuestCartStorage(items);
    const payload = toMergeItemsPayload(items);
    const signature = payload.map((i) => `${i.sku_id}:${i.qty}`).join(',');
    if (!pendingBatch || pendingBatch.signature !== signature) {
      pendingBatch = { batch_id: newBatchId(), signature };
    }
    const batchId = pendingBatch.batch_id;
    try {
      const res = await mergeMpCart({ batch_id: batchId, items: payload });
      const invalidSkuSet = new Set(res.invalid_sku_ids || []);
      const soldOutInvalidCount = items.filter(
        (i) => invalidSkuSet.has(i.sku_id) && i.snapshot.valid_hint === 'sold_out',
      ).length;
      const message = buildMergeSummaryText({
        merged_qty: res.merged_qty,
        clamped_qty: res.clamped_qty,
        limit_clamped_qty: res.limit_clamped_qty,
        invalid_items: res.invalid_items,
        soldOutInvalidCount,
        limitRejectedCount: (res.limit_rejected_sku_ids || []).length,
      });
      clearGuestCartStorage();
      pendingBatch = null;
      mergeFailurePending = false;
      lastMergeNotice = message;
      return { attempted: true, ok: true, message, response: res };
    } catch (err) {
      const detail = cartErrorMessage(err, '合并失败');
      mergeFailurePending = true;
      return { attempted: true, ok: false, message: `合并失败，点击重试（${detail}）` };
    }
  })().finally(() => {
    inflightMerge = null;
  });
  return inflightMerge;
}

export { parseGuestCart, serializeGuestCart };

export interface AddCartOutcome {
  ok: boolean;
  mode: 'guest' | 'server';
  message: string;
  code?: string;
  badgeText: string;
}

/** 详情底栏与商品列表共用的加购逻辑：未登录写本机暂存，已登录调服务端；请求体仅 sku_id + qty。 */
export async function addProductSkuToCart(
  product: { product_id: number; name: string; image_url: string },
  sku: { id: number; spec_text?: string; price_cents: number; available_stock?: number | null; sold_out?: boolean | null },
  qty: number,
): Promise<AddCartOutcome> {
  const stock = sku.available_stock === undefined ? null : sku.available_stock;
  if (!Number.isInteger(qty) || qty < 1 || qty > 99) {
    return {
      ok: false,
      mode: getAccessToken() ? 'server' : 'guest',
      message: cartErrorMessage({ code: 'VALIDATION_ERROR' }),
      code: 'VALIDATION_ERROR',
      badgeText: formatCartBadge(guestValidQty(readGuestCartStorage())),
    };
  }
  if (sku.sold_out === true || stock === 0) {
    return {
      ok: false,
      mode: getAccessToken() ? 'server' : 'guest',
      message: cartErrorMessage({ code: 'CART_SKU_SOLD_OUT' }),
      code: 'CART_SKU_SOLD_OUT',
      badgeText: formatCartBadge(guestValidQty(readGuestCartStorage())),
    };
  }

  if (!getAccessToken()) {
    const before = readGuestCartStorage();
    const res = addToGuestItemsPure(before, {
      sku_id: sku.id,
      product_id: product.product_id,
      name: product.name,
      spec_text: sku.spec_text || '默认规格',
      price_cents: sku.price_cents,
      image_url: product.image_url,
      available_stock: stock,
      qty,
    });
    if (!res.ok) {
      return {
        ok: false,
        mode: 'guest',
        message: res.message || cartErrorMessage({ code: res.code }),
        code: res.code,
        badgeText: formatCartBadge(guestValidQty(before)),
      };
    }
    writeGuestCartStorage(res.items);
    const message = res.adjusted
      ? res.adjustedReason === 'qty_limit'
        ? '单件商品最多购买 99 件'
        : `库存仅剩 ${res.qty} 件，已按可售数量加入`
      : '已加入购物车';
    return { ok: true, mode: 'guest', message, badgeText: formatCartBadge(guestValidQty(res.items)) };
  }

  try {
    const res = await addMpCartItem({ sku_id: sku.id, qty });
    let badgeText = '';
    try {
      const cart = await fetchMpCart({ page: 1, page_size: 1 });
      badgeText = formatCartBadge(cart.summary.valid_qty);
    } catch { /* 角标读取失败不阻断加购结果提示 */ }
    let message = '已加入购物车';
    if (res.adjusted) {
      message = res.qty < 99 && res.available_stock > 0 && res.available_stock <= 99
        ? `库存仅剩 ${res.available_stock} 件，已调整为 ${res.qty} 件`
        : '单件商品最多购买 99 件';
    }
    return { ok: true, mode: 'server', message, badgeText };
  } catch (err) {
    return {
      ok: false,
      mode: 'server',
      message: cartErrorMessage(err, '加购未完成'),
      code: err instanceof MpApiError ? err.code : undefined,
      badgeText: await getCartBadgeText(),
    };
  }
}
