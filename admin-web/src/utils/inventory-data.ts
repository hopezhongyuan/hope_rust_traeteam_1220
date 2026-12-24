import { api } from '../api/endpoints';
import type { CategoryAdminItem, InventoryBalanceItem } from '../api/types';

let categoriesCache: CategoryAdminItem[] | null = null;

export async function loadCategories(force = false): Promise<CategoryAdminItem[]> {
  if (!force && categoriesCache) return categoriesCache;
  const res = await api.categories();
  categoriesCache = res.items;
  return res.items;
}

export function categoryDisplayName(
  categories: CategoryAdminItem[],
  categoryId: number | null | undefined,
  fallbackName?: string | null,
): string {
  if (!categoryId) return fallbackName || '未分类';
  const found = categories.find((c) => c.id === categoryId);
  if (!found) return fallbackName || `分类 #${categoryId}`;
  const parent = found.parent_id ? categories.find((c) => c.id === found.parent_id) : null;
  return parent ? `${parent.name} / ${found.name}` : found.name;
}

export async function fetchBalanceMap(
  refs: Array<{ sku_id: number; sku_code?: string | null }>,
): Promise<Map<number, InventoryBalanceItem>> {
  const map = new Map<number, InventoryBalanceItem>();
  if (!refs.length) return map;
  try {
    const first = await api.inventoryBalances({ page: 1, page_size: 100 });
    for (const item of first.items) map.set(item.sku_id, item);
  } catch {
    // 单条补查仍可回退
  }
  const missing = refs.filter((r) => !map.has(r.sku_id) && r.sku_code);
  await Promise.all(
    missing.map(async (ref) => {
      try {
        const res = await api.inventoryBalances({ keyword: ref.sku_code || '', page: 1, page_size: 20 });
        const hit = res.items.find((item) => item.sku_id === ref.sku_id);
        if (hit) map.set(hit.sku_id, hit);
      } catch {
        // 保留单据自身快照字段展示
      }
    }),
  );
  return map;
}
