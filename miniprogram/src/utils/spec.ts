import type { MpProductDetail, MpSkuDto } from '../types';
import { formatCents, formatPriceRange } from './format';

export interface GroupValueView {
  id: number;
  value: string;
  isActive: boolean;
  soldClass: boolean;
  showSoldBadge: boolean;
}

export interface GroupView {
  id: number;
  name: string;
  countText: string;
  values: GroupValueView[];
}

/** 按商品规格组顺序提取选中规格值 ID，确保索引与 spec_groups 对齐。 */
export function alignSelectionToGroups(detail: MpProductDetail, sku: MpSkuDto | null): number[] {
  if (!detail.spec_groups.length) return [];
  if (sku) {
    const aligned = detail.spec_groups.map((g) => {
      const found = g.values.find((v) => sku.spec_value_ids.indexOf(v.id) >= 0);
      return found ? found.id : 0;
    });
    if (aligned.every((id) => id > 0)) return aligned;
  }
  return detail.spec_groups.map((g) => (g.values[0] ? g.values[0].id : 0));
}

export function initialSelectedSku(detail: MpProductDetail): MpSkuDto | null {
  if (!detail.skus.length) return null;
  const sellable = detail.skus.find((s) => s.sold_out !== true);
  return sellable || detail.skus[0];
}

export function findSkuBySelection(detail: MpProductDetail, selectedIds: number[]): MpSkuDto | null {
  if (!detail.spec_groups.length) return detail.skus[0] || null;
  if (selectedIds.length !== detail.spec_groups.length || selectedIds.some((id) => !id)) return null;
  return (
    detail.skus.find(
      (sku) =>
        sku.spec_value_ids.length === selectedIds.length &&
        selectedIds.every((id) => sku.spec_value_ids.indexOf(id) >= 0),
    ) || null
  );
}

export function selectedLabel(detail: MpProductDetail, selectedIds: number[]): string {
  if (!detail.spec_groups.length) return '默认规格';
  const labels = detail.spec_groups.map((g) => {
    const found = g.values.find((v) => selectedIds.indexOf(v.id) >= 0);
    return found ? found.value : '';
  });
  return labels.some((s) => !s) ? '请选择完整规格' : labels.join(' / ');
}

export function buildGroupViews(detail: MpProductDetail, selectedIds: number[]): GroupView[] {
  return detail.spec_groups.map((group, gi) => ({
    id: group.id,
    name: group.name,
    countText: `${group.values.length} 个`,
    values: group.values.map((value) => {
      const isActive = selectedIds[gi] === value.id;
      const valueSold = value.sold_out === true;
      return {
        id: value.id,
        value: value.value,
        isActive,
        soldClass: valueSold,
        showSoldBadge: valueSold,
      };
    }),
  }));
}

export interface SheetViewState {
  selectedText: string;
  priceText: string;
  stockText: string;
  stockLabel: string;
  stockInsufficient: boolean;
  selectedSkuId: number | null;
  selectedComboSoldOut: boolean;
  alertVisible: boolean;
  alertText: string;
  confirmDisabled: boolean;
  confirmText: string;
}

export const SPEC_STOCK_INSUFFICIENT_TEXT = '该规格库存不足，请选择其他规格';

export function computeSheetState(detail: MpProductDetail, selectedIds: number[]): SheetViewState {
  const sku = findSkuBySelection(detail, selectedIds);
  const selText = selectedLabel(detail, selectedIds);
  const stockKnown =
    detail.inventory_connected && sku !== null && sku.available_stock !== null && sku.available_stock !== undefined;
  const stockNum = stockKnown ? Math.max(0, Number(sku!.available_stock)) : null;
  const stockText = stockKnown ? `${stockNum} 件` : '待确认';
  const comboSoldOut = sku?.sold_out === true;
  const stockZero = stockNum !== null && stockNum <= 0;
  const insufficient = comboSoldOut || stockZero;
  const priceText = sku ? sku.price_display || formatCents(sku.price_cents) : formatPriceRange(detail.price_min_cents, detail.price_max_cents);

  let confirmDisabled = insufficient || !sku;
  let confirmText = insufficient ? '库存不足' : '确定';
  let alertVisible = insufficient;
  const alertText = SPEC_STOCK_INSUFFICIENT_TEXT;
  if (!detail.spec_groups.length && sku) {
    confirmText = insufficient ? '库存不足' : '确定';
  }
  if (!sku) {
    confirmDisabled = true;
    confirmText = '请选择规格';
    alertVisible = false;
  }

  return {
    selectedText: selText,
    priceText: priceText.replace(/¥/g, ''),
    stockText,
    stockLabel: stockKnown ? `库存 ${stockNum} 件` : '库存待确认',
    stockInsufficient: insufficient,
    selectedSkuId: sku ? sku.id : null,
    selectedComboSoldOut: comboSoldOut,
    alertVisible,
    alertText,
    confirmDisabled,
    confirmText,
  };
}

export function selectSpecValue(
  detail: MpProductDetail,
  currentIds: number[],
  groupId: number,
  valueId: number,
): { nextIds: number[]; blockedMessage: string } {
  const gi = detail.spec_groups.findIndex((g) => g.id === groupId);
  if (gi < 0) return { nextIds: currentIds, blockedMessage: '' };
  const group = detail.spec_groups[gi];
  const value = group.values.find((v) => v.id === valueId);
  if (!value) return { nextIds: currentIds, blockedMessage: '' };
  if (value.sold_out === true) {
    return { nextIds: currentIds, blockedMessage: '该规格值已售罄，请选择其他规格' };
  }
  const next = [...currentIds];
  while (next.length < detail.spec_groups.length) next.push(0);
  next[gi] = valueId;
  return { nextIds: next, blockedMessage: '' };
}

/** 详情页精简口径：仅保留主图轮播、价格、库存、标题、规格行与图文详情所需字段。 */
export function buildDetailSummary(detail: MpProductDetail) {
  const allSoldOut = detail.all_sold_out === true || detail.sold_out === true;
  const slides = detail.image_urls.length
    ? detail.image_urls
    : detail.main_image_url
      ? [detail.main_image_url]
      : [];
  const priceRangeText = detail.price_display || formatPriceRange(detail.price_min_cents, detail.price_max_cents);
  const stockKnown =
    detail.inventory_connected === true && detail.stock_total !== null && detail.stock_total !== undefined;
  const stockCount = stockKnown ? Math.max(0, Math.trunc(Number(detail.stock_total))) : null;
  const stockLabel =
    stockCount === null
      ? '库存待确认'
      : stockCount <= 0
        ? '库存 0 件'
        : stockCount <= 5
          ? `仅剩 ${stockCount} 件`
          : `库存 ${stockCount} 件`;
  return {
    slides,
    slideCount: slides.length,
    priceRangeText,
    priceValue: priceRangeText.replace(/¥/g, ''),
    stockLabel,
    stockLow: stockCount !== null && stockCount <= 5,
    bottomSoldOut: allSoldOut,
    hasDetailHtml: Boolean(detail.detail_html && detail.detail_html.trim()),
  };
}
