import type { MpCategoryNode, MpProductCard } from '../types';

export function formatCents(cents: number | null | undefined): string {
  if (cents === null || cents === undefined || !Number.isFinite(cents)) return '价格待定';
  const neg = cents < 0;
  const abs = Math.abs(Math.trunc(cents));
  const yuan = Math.floor(abs / 100);
  const frac = abs % 100;
  const grouped = String(yuan).replace(/\B(?=(\d{3})+(?!\d))/g, ',');
  return `${neg ? '-' : ''}¥${grouped}.${String(frac).padStart(2, '0')}`;
}

export function formatPriceRange(min: number | null | undefined, max: number | null | undefined): string {
  if (min === null || min === undefined) return '价格待定';
  if (max === null || max === undefined || min === max) return formatCents(min);
  return `${formatCents(min)}–${formatCents(max)}`;
}

/** 近 30 天支付件数（不扣退款）文案：千分位，0 显示 0 件。 */
export function formatSales30dLabel(n: number | null | undefined): string {
  const value = Number.isFinite(Number(n)) ? Math.max(0, Math.trunc(Number(n))) : 0;
  const grouped = String(value).replace(/\B(?=(\d{3})+(?!\d))/g, ',');
  return `近 30 天售出 ${grouped} 件`;
}

export interface CardViewModel extends MpProductCard {
  priceValue: string;
  priceFrom: boolean;
  pricePending: boolean;
  skuTag: string;
  salesLabel: string;
  stockLabel: string;
  allSoldOutLabel: boolean;
  addDisabled: boolean;
}

export function toCardViewModel(card: MpProductCard): CardViewModel {
  const hasMin = card.price_min_cents !== null && card.price_min_cents !== undefined;
  const multi = hasMin && card.price_max_cents !== null && card.price_min_cents !== card.price_max_cents;
  const minFormatted = hasMin ? formatCents(card.price_min_cents).replace(/^¥/, '') : '';
  return {
    ...card,
    priceValue: hasMin ? minFormatted : '价格待定',
    priceFrom: Boolean(multi),
    pricePending: !hasMin,
    skuTag: `${card.sku_count} 个 SKU`,
    salesLabel: formatSales30dLabel(card.sales_30d),
    stockLabel:
      card.inventory_connected && card.stock_total !== null && card.stock_total !== undefined
        ? `可售 ${card.stock_total} 件`
        : '库存待确认',
    allSoldOutLabel: card.sold_out === true,
    addDisabled:
      card.sold_out === true ||
      (card.inventory_connected === true && card.stock_total !== null && card.stock_total !== undefined && card.stock_total <= 0),
  };
}

/** 合并分页结果并按商品 id 去重，避免上拉重复或跨页重复。 */
export function mergeProductPages(existing: CardViewModel[], incoming: MpProductCard[], page: number): CardViewModel[] {
  const base = page === 1 ? [] : existing;
  const seen = new Set(base.map((item) => item.id));
  const out = [...base];
  for (const raw of incoming) {
    if (seen.has(raw.id)) continue;
    seen.add(raw.id);
    out.push(toCardViewModel(raw));
  }
  return out;
}

import type { MpSort } from '../types';

/**
 * 排序栏点击规则：综合不参与升降切换；价格首次升序再降序循环；销量首次降序再升序循环；
 * 从其他维度切回时重新从该维度首次方向开始。
 */
export function nextSort(current: MpSort, tapped: 'comprehensive' | 'price' | 'sales'): MpSort {
  if (tapped === 'comprehensive') return 'comprehensive';
  if (tapped === 'price') return current === 'price_asc' ? 'price_desc' : 'price_asc';
  return current === 'sales_desc' ? 'sales_asc' : 'sales_desc';
}

/** 排序切换轻提示文案（综合：仅从其他排序切回时提示）。 */
export function sortToastText(sort: MpSort): string {
  if (sort === 'price_asc') return '已按价格从低到高排序';
  if (sort === 'price_desc') return '已按价格从高到低排序';
  if (sort === 'sales_desc') return '已按销量从高到低排序';
  if (sort === 'sales_asc') return '已按销量从低到高排序';
  return '已恢复综合排序';
}

/** 仅销量升 / 降序时在商品卡片展示「近 30 天售出 N 件」。 */
export function isSalesSort(sort: MpSort | string): boolean {
  return sort === 'sales_desc' || sort === 'sales_asc';
}

export function findCategoryPath(tree: MpCategoryNode[], categoryId: number): string {
  for (const parent of tree) {
    for (const child of parent.children) {
      if (child.id === categoryId) return `${parent.name} / ${child.name}`;
    }
  }
  return '精选分类';
}
