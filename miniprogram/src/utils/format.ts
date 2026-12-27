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

export interface CardViewModel extends MpProductCard {
  priceValue: string;
  priceFrom: boolean;
  pricePending: boolean;
  skuTag: string;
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
    stockLabel:
      card.inventory_connected && card.stock_total !== null && card.stock_total !== undefined
        ? `可售 ${card.stock_total} 件`
        : '库存未联通(08)',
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

export function nextSort(current: MpSort, tapped: 'comprehensive' | 'price' | 'sales'): MpSort {
  if (tapped === 'comprehensive') return 'comprehensive';
  if (tapped === 'sales') return 'sales';
  if (current === 'price_asc') return 'price_desc';
  return 'price_asc';
}

export function findCategoryPath(tree: MpCategoryNode[], categoryId: number): string {
  for (const parent of tree) {
    for (const child of parent.children) {
      if (child.id === categoryId) return `${parent.name} / ${child.name}`;
    }
  }
  return '精选分类';
}
