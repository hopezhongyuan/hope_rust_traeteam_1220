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
  selectedSkuId: number | null;
  selectedComboSoldOut: boolean;
  alertVisible: boolean;
  alertText: string;
  confirmDisabled: boolean;
  confirmText: string;
}

export function computeSheetState(detail: MpProductDetail, selectedIds: number[]): SheetViewState {
  const sku = findSkuBySelection(detail, selectedIds);
  const selText = selectedLabel(detail, selectedIds);
  const stockKnown = detail.inventory_connected && sku !== null && sku.available_stock !== null;
  const stockText = stockKnown ? `${sku!.available_stock} 件` : '待 08 联通';
  const comboSoldOut = sku?.sold_out === true;
  const priceText = sku ? sku.price_display || formatCents(sku.price_cents) : formatPriceRange(detail.price_min_cents, detail.price_max_cents);

  let confirmDisabled = comboSoldOut || !sku;
  let confirmText = comboSoldOut ? '该规格已售罄' : '确定';
  let alertVisible = comboSoldOut;
  const alertText = '该规格组合已售罄，请选择其他规格；库存与可售状态以 SKU 为准。';
  if (!detail.spec_groups.length && sku) {
    confirmText = comboSoldOut ? '该规格已售罄' : '确定';
  }
  if (!sku) {
    confirmDisabled = true;
    confirmText = '请选择规格';
    alertVisible = false;
  }

  return {
    selectedText: selText,
    priceText: priceText.replace(/^¥/, ''),
    stockText,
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

export function buildDetailSummary(detail: MpProductDetail, categoryPath: string) {
  const allSoldOut = detail.all_sold_out === true || detail.sold_out === true;
  const singlePrice = detail.price_min_cents !== null && detail.price_min_cents === detail.price_max_cents;
  const slides = detail.image_urls.length
    ? detail.image_urls
    : detail.main_image_url
      ? [detail.main_image_url]
      : [];
  return {
    slides,
    slideCount: slides.length,
    priceRangeText: detail.price_display || formatPriceRange(detail.price_min_cents, detail.price_max_cents),
    priceTag: allSoldOut ? '全部售罄' : singlePrice ? '单价格' : '多规格',
    stockLabel:
      detail.inventory_connected && detail.stock_total !== null
        ? `库存 ${detail.stock_total} 件`
        : '可用库存待 08 联通',
    catPathLabel: categoryPath,
    discountLabel: detail.exclude_member_discount ? '不参与会员折扣' : '可参与会员折扣',
    skuCountLabel: `${detail.sku_count} 个 SKU`,
    bottomSoldOut: allSoldOut,
    inventoryConnected: detail.inventory_connected,
    hasDetailHtml: Boolean(detail.detail_html && detail.detail_html.trim()),
  };
}
