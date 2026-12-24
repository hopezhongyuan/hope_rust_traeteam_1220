import type { PointAccountView, PointLedgerItem, PointLedgerListResponse } from '../types';

export type PointFilter = 'all' | 'earn' | 'spend';

export interface PointPageResult {
  items: PointLedgerItem[];
  hasMore: boolean;
  account: PointAccountView;
  total: number | null;
}

/**
 * 积分流水分页（每页固定 20）：
 * - all：直接请求后端第 viewPage 页，使用后端 has_more。
 * - earn / spend：后端仅支持精确 biz_type 过滤，不支持正负方向过滤；
 *   因此按后端页（每页 20）顺序拉取并筛选正负变动，凑满当前视图页 20 条 + 1 条探测 hasMore。
 */
export async function fetchPointViewPage(
  fetchPage: (backendPage: number) => Promise<PointLedgerListResponse>,
  filter: PointFilter,
  viewPage: number,
): Promise<PointPageResult> {
  const pageSize = 20;
  const safePage = Math.max(1, Math.floor(viewPage));
  if (filter === 'all') {
    const res = await fetchPage(safePage);
    return { items: res.items, hasMore: Boolean(res.has_more), account: res.account, total: res.total };
  }

  const target = safePage * pageSize + 1;
  const matched: PointLedgerItem[] = [];
  let account: PointAccountView | null = null;
  let backendPage = 1;
  let more = true;
  const maxBackendPages = 200;

  while (more && matched.length < target && backendPage <= maxBackendPages) {
    const res: PointLedgerListResponse = await fetchPage(backendPage);
    account = res.account;
    more = Boolean(res.has_more);
    for (const item of res.items) {
      const ok = filter === 'earn' ? item.change_amount > 0 : item.change_amount < 0;
      if (ok) matched.push(item);
    }
    backendPage += 1;
    if (!res.items.length && more) break;
  }

  const start = (safePage - 1) * pageSize;
  return {
    items: matched.slice(start, start + pageSize),
    hasMore: matched.length > start + pageSize,
    account: account || { balance: 0, total_earned: 0, total_spent: 0 },
    total: null,
  };
}
