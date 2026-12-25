import { apiRequest } from '../api/client';
import type { CategoryAdminItem } from '../api/types';

let cached: CategoryAdminItem[] | null = null;
let pending: Promise<CategoryAdminItem[]> | null = null;

export function loadAllCategories(force = false): Promise<CategoryAdminItem[]> {
  if (!force && cached) return Promise.resolve(cached);
  if (!force && pending) return pending;
  pending = apiRequest<{ items: CategoryAdminItem[] }>('/admin/categories', { skipForbiddenRedirect: true })
    .then((res) => {
      cached = res.items || [];
      return cached;
    })
    .finally(() => {
      pending = null;
    });
  return pending;
}

export function categoryNameMap(items: CategoryAdminItem[]): Record<number, string> {
  const map: Record<number, string> = {};
  for (const item of items) map[item.id] = item.name;
  return map;
}

export function expandCategoryIds(ids: number[], all: CategoryAdminItem[]): Set<number> {
  const allowed = new Set(ids);
  const changed = true;
  let guard = 0;
  let added = changed;
  // 分类层级仅 1/2 级，循环展开直接子分类即可。
  while (added && guard < 3) {
    added = false;
    guard += 1;
    for (const c of all) {
      if (c.parent_id !== null && allowed.has(c.parent_id) && !allowed.has(c.id)) {
        allowed.add(c.id);
        added = true;
      }
    }
  }
  return allowed;
}
