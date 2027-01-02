import type { CategoryAdminItem, ProductAdminListItem } from '../api/types';

/** 通用商品选择器（交互稿 2.8 / TECH §43.4）。 */
export type ProductSelectorMode = 'single' | 'multiple';
export type ProductSelectorStatus = '' | 'on_sale' | 'off_sale' | 'draft';

export interface ProductSelectorOption {
  id: number;
  name: string;
  main_image_url: string | null;
  price_min_cents: number | null;
  price_max_cents: number | null;
  /** 列表接口需返回；缺失时展示「—」 */
  spec_summary?: string;
  status: string;
  category_id: number | null;
  spu_code?: string | null;
}

export const SELECTOR_PAGE_SIZE = 8;
export const SELECTOR_DEFAULT_MAX = 30;
export const SELECTOR_MAX_IDS_BATCH = 50;
export const UNAVAILABLE_PRODUCT_NAME = '已选商品（暂不可用）';

export interface SelectorSelection {
  order: number[];
  map: Record<number, ProductSelectorOption>;
}

export interface SelectorFilterState {
  keyword: string;
  status: ProductSelectorStatus;
  categoryL1Id: number | null;
  categoryL2Id: number | null;
  onlySellable: boolean;
  page: number;
  pageSize: number;
}

export function productToSelectorOption(item: ProductAdminListItem): ProductSelectorOption {
  return {
    id: item.id,
    name: item.name,
    main_image_url: item.main_image_url ?? null,
    price_min_cents: item.price_min_cents ?? null,
    price_max_cents: item.price_max_cents ?? null,
    spec_summary: item.spec_summary,
    status: item.status,
    category_id: item.category_id ?? null,
    spu_code: item.spu_code ?? null,
  };
}

export function placeholderOption(id: number, name = UNAVAILABLE_PRODUCT_NAME): ProductSelectorOption {
  return {
    id,
    name,
    main_image_url: null,
    price_min_cents: null,
    price_max_cents: null,
    spec_summary: undefined,
    status: '',
    category_id: null,
    spu_code: null,
  };
}

/** 去重保留首次出现顺序；多选超过上限时保留前 max 个并标记 truncated。 */
export function normalizeSelectedIds(
  ids: readonly number[] | null | undefined,
  mode: ProductSelectorMode = 'multiple',
  max: number = SELECTOR_DEFAULT_MAX,
): { ids: number[]; truncated: boolean } {
  const seen = new Set<number>();
  const unique: number[] = [];
  for (const raw of ids || []) {
    const id = Number(raw);
    if (!Number.isInteger(id) || id <= 0 || seen.has(id)) continue;
    seen.add(id);
    unique.push(id);
  }
  if (mode === 'single') return { ids: unique.slice(0, 1), truncated: unique.length > 1 };
  const limit = Math.max(1, Math.floor(max || 1));
  return { ids: unique.slice(0, limit), truncated: unique.length > limit };
}

/** 按 props 重建已选顺序：selectedItems 直接入 map，缺失项以轻量占位等待 ids 批量补齐。 */
export function buildInitialSelection(
  ids: readonly number[] | null | undefined,
  selectedItems: readonly ProductSelectorOption[] | null | undefined,
  mode: ProductSelectorMode,
  max: number,
): { selection: SelectorSelection; truncated: boolean } {
  const { ids: order, truncated } = normalizeSelectedIds(ids, mode, max);
  const map: Record<number, ProductSelectorOption> = {};
  for (const item of selectedItems || []) {
    if (item && Number.isInteger(item.id)) map[item.id] = item;
  }
  for (const id of order) {
    if (!map[id]) map[id] = placeholderOption(id);
  }
  return { selection: { order, map }, truncated };
}

/** 只可售场景锁定状态为上架中，避免 status 与 only_sellable 组合触发 400。 */
export function resolveSelectorStatus(status: ProductSelectorStatus, onlySellable: boolean): ProductSelectorStatus {
  return onlySellable ? 'on_sale' : status;
}

/** 构造 GET /admin/products 查询参数：二级传 category_id，一级传 parent_category_id。 */
export function buildSelectorQuery(state: SelectorFilterState): Record<string, string | number | boolean | undefined> {
  const query: Record<string, string | number | boolean | undefined> = {
    page: Math.max(1, Math.floor(state.page || 1)),
    page_size: state.pageSize,
  };
  const keyword = state.keyword.trim();
  if (keyword) query.keyword = keyword;
  const status = resolveSelectorStatus(state.status, state.onlySellable);
  if (status) query.status = status;
  if (state.categoryL2Id) query.category_id = state.categoryL2Id;
  else if (state.categoryL1Id) query.parent_category_id = state.categoryL1Id;
  if (state.onlySellable) query.only_sellable = true;
  return query;
}

export function idsBatchQuery(ids: readonly number[]): { ids: string } {
  return { ids: ids.slice(0, SELECTOR_MAX_IDS_BATCH).join(',') };
}

export interface ToggleResult {
  selection: SelectorSelection;
  limitHint: string;
}

/** 勾选/取消：多选按已选顺序追加，移除后序号前移，再次勾选排末尾；超过上限不新增并提示。 */
export function toggleSelection(
  selection: SelectorSelection,
  item: ProductSelectorOption,
  mode: ProductSelectorMode,
  max: number,
): ToggleResult {
  if (mode === 'single') {
    return {
      selection: { order: [item.id], map: { ...selection.map, [item.id]: item } },
      limitHint: '',
    };
  }
  const limit = Math.max(1, Math.floor(max || 1));
  const exists = selection.order.includes(item.id);
  if (exists) {
    const order = selection.order.filter((id) => id !== item.id);
    const map = { ...selection.map };
    delete map[item.id];
    return { selection: { order, map }, limitHint: '' };
  }
  if (selection.order.length >= limit) {
    return {
      selection: { order: [...selection.order], map: { ...selection.map } },
      limitHint: `最多选择 ${limit} 个商品，请先取消部分已选商品`,
    };
  }
  return {
    selection: {
      order: [...selection.order, item.id],
      map: { ...selection.map, [item.id]: item },
    },
    limitHint: '',
  };
}

export function removeSelection(selection: SelectorSelection, id: number): SelectorSelection {
  const order = selection.order.filter((v) => v !== id);
  const map = { ...selection.map };
  delete map[id];
  return { order, map };
}

/** 用批量补齐结果更新已选对象（不改变已选顺序）；未返回的 ID 保留「已选商品（暂不可用）」。 */
export function mergeResolvedItems(selection: SelectorSelection, items: readonly ProductSelectorOption[]): SelectorSelection {
  const map = { ...selection.map };
  for (const item of items) {
    if (selection.order.includes(item.id)) map[item.id] = item;
  }
  for (const id of selection.order) {
    if (!map[id]) map[id] = placeholderOption(id);
  }
  return { order: [...selection.order], map };
}

/** 按已选顺序返回完整对象；未补齐项使用占位对象，避免顺序/数量丢失。 */
export function orderedSelectionItems(selection: SelectorSelection): ProductSelectorOption[] {
  return selection.order.map((id) => selection.map[id] || placeholderOption(id));
}

export function totalPagesOf(total: number, pageSize: number): number {
  const size = Math.max(1, Math.floor(pageSize || 1));
  return Math.max(1, Math.ceil(Math.max(0, total) / size));
}

/** 页码按钮：总页数 ≤5 全显示，>5 显示首尾 + 当前附近 + 省略。 */
export function selectorPageButtons(current: number, totalPages: number): Array<number | '...'> {
  if (totalPages <= 5) return Array.from({ length: totalPages }, (_, i) => i + 1);
  const page = Math.min(totalPages, Math.max(1, current));
  const pages = new Set<number>([1, totalPages, page - 1, page, page + 1]);
  if (page <= 3) [2, 3, 4].forEach((p) => pages.add(p));
  if (page >= totalPages - 2) [totalPages - 3, totalPages - 2, totalPages - 1].forEach((p) => pages.add(p));
  const sorted = [...pages].filter((p) => p >= 1 && p <= totalPages).sort((a, b) => a - b);
  const out: Array<number | '...'> = [];
  for (let i = 0; i < sorted.length; i += 1) {
    if (i > 0 && sorted[i] - sorted[i - 1] > 1) out.push('...');
    out.push(sorted[i]);
  }
  return out;
}

/** 当前页因筛选/删除变空且 total > 0 时返回应回退的最后一页，否则 null。 */
export function fallbackPageWhenEmpty(itemsLength: number, total: number, pageSize: number, currentPage: number): number | null {
  if (itemsLength > 0 || total <= 0) return null;
  const last = totalPagesOf(total, pageSize);
  return currentPage > last ? last : null;
}

export interface CategoryTreeGroup {
  parent: CategoryAdminItem;
  children: CategoryAdminItem[];
}

export function buildCategoryGroups(categories: readonly CategoryAdminItem[]): CategoryTreeGroup[] {
  return categories
    .filter((c) => c.level === 1)
    .map((parent) => ({
      parent,
      children: categories.filter((c) => c.level === 2 && c.parent_id === parent.id),
    }));
}

export function categoryTotalCount(groups: readonly CategoryTreeGroup[]): number {
  return groups.reduce((sum, g) => sum + g.children.reduce((s, c) => s + (c.product_count || 0), 0), 0);
}
