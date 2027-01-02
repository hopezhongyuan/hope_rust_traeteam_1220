import type { ExchangeGoodsPayload } from '../api/marketing';
import { defaultExchangeGoodsName, parsePositiveInt } from './marketing';
import type { ProductSelectorOption } from './productSelector';

/** 兑换商品弹窗（需求 6）：先选类型再选内容、切换清空并提示、编辑锁类型、不做历史兼容。 */
export type ExchangeType = '' | 'goods' | 'coupon';

export interface ExchangeTypeOption {
  value: 'goods' | 'coupon';
  label: string;
  desc: string;
}

export const EXCHANGE_TYPE_OPTIONS: readonly ExchangeTypeOption[] = [
  { value: 'goods', label: '实物商品', desc: '绑定商品与可售规格，库存取 SKU 实时可售' },
  { value: 'coupon', label: '优惠券', desc: '兑换后即时发放指定券模板' },
];

export const EXCHANGE_TYPE_LOCK_NOTE = '兑换类型创建后不可修改';
export const EXCHANGE_TYPE_PLACEHOLDER_TITLE = '请先选择兑换类型';
export const EXCHANGE_TYPE_PLACEHOLDER_DESC = '选择后下方显示对应内容';

export function exchangeTypeLabel(type: string): string {
  if (type === 'goods') return '实物商品';
  if (type === 'coupon') return '优惠券';
  return '未选择';
}

export interface ExchangeFormState {
  type: ExchangeType;
  name: string;
  points: string;
  status: string;
  product: ProductSelectorOption | null;
  skuId: string;
  couponTemplateId: string;
}

export function exchangeHasContent(state: Pick<ExchangeFormState, 'type' | 'product' | 'skuId' | 'couponTemplateId'>): boolean {
  if (state.type === 'goods') return Boolean(state.product || state.skuId);
  if (state.type === 'coupon') return Boolean(state.couponTemplateId);
  return false;
}

export function exchangeSwitchConfirmBody(target: 'goods' | 'coupon'): string {
  return target === 'coupon'
    ? '切换后将清空已选的商品与规格，已填写的积分和状态保留。'
    : '切换后将清空已选的券模板，已填写的积分和状态保留。';
}

export function exchangeSwitchHint(target: 'goods' | 'coupon', cleared: boolean): string {
  const label = target === 'coupon' ? '优惠券' : '实物商品';
  return cleared ? `已切换为「${label}」，原已选内容已清空。` : `已切换为「${label}」。`;
}

/** 切换类型：清空已选内容（商品/规格/券模板），保留手填名称/积分/状态；名称等于旧自动命名时清空。 */
export function applyExchangeTypeSwitch(
  state: ExchangeFormState,
  target: 'goods' | 'coupon',
  oldAutoName = '',
): { state: ExchangeFormState; cleared: boolean } {
  const cleared = exchangeHasContent(state);
  const keepName = oldAutoName && state.name.trim() === oldAutoName.trim() ? '' : state.name;
  return {
    state: {
      ...state,
      type: target,
      name: keepName,
      product: null,
      skuId: '',
      couponTemplateId: '',
    },
    cleared,
  };
}

export interface ExchangeSaveInput {
  editing: boolean;
  type: ExchangeType;
  name: string;
  points: string;
  status: string;
  productId: number | null;
  skuId: number | null;
  couponTemplateId: number | null;
  initialBoundSkuId?: number | null;
}

export function validateExchangeForm(input: ExchangeSaveInput): string {
  const nameText = input.name.trim();
  const points = parsePositiveInt(input.points);
  if (input.type !== 'goods' && input.type !== 'coupon') return '请先选择兑换类型';
  if (points === null) return '积分价须为大于 0 的正整数';
  if (!input.editing && nameText.length > 60) return '名称不超过 60 字，或留空自动命名';
  if (input.editing && (!nameText || nameText.length > 60)) return '编辑时名称须为 1–60 字；新建时可留空自动命名';
  if (input.type === 'goods') {
    if (!input.productId) return '请选择绑定商品';
    if (!input.skuId) return '请选择可售规格';
  } else if (!input.editing && !input.couponTemplateId) {
    return '请选择关联券模板';
  }
  return '';
}

export function buildExchangePayload(input: ExchangeSaveInput): ExchangeGoodsPayload {
  const nameText = input.name.trim();
  const points = parsePositiveInt(input.points) ?? 0;
  if (input.type === 'coupon') {
    // 券类新建/编辑只提交券模板口径字段，不补 SKU、商品或库存兜底。
    return {
      ...(nameText ? { name: nameText } : {}),
      type: 'coupon',
      points,
      ...(input.couponTemplateId !== null ? { coupon_template_id: input.couponTemplateId } : {}),
      status: input.status,
    };
  }
  if (!input.editing) {
    return {
      ...(nameText ? { name: nameText } : {}),
      type: 'goods',
      points,
      product_id: input.productId,
      sku_id: input.skuId,
      status: input.status,
    };
  }
  const payload: ExchangeGoodsPayload = { name: nameText, points, status: input.status };
  if (input.skuId && input.skuId !== (input.initialBoundSkuId ?? null)) {
    payload.product_id = input.productId;
    payload.sku_id = input.skuId;
  }
  return payload;
}

export type ExchangeStockMode = 'sku' | 'coupon_template' | 'legacy_goods';

export interface ExchangeGoodsDisplayItem {
  type: string;
  sku_id: number | null;
  stock: number;
  sku_available_stock: number | null;
}

/**
 * 库存与绑定展示口径：绑定 SKU（含显式绑 SKU 的券类）取 SKU 可售；
 * 未绑 SKU 的券类按券模板余量展示与发放；未绑 SKU 的实物为早期兑换商品（自管库存）。
 * 券类不得凭 legacy 判断为实物自管库存。
 */
export function exchangeStockMode(item: Pick<ExchangeGoodsDisplayItem, 'type' | 'sku_id'>): ExchangeStockMode {
  if (item.sku_id !== null && item.sku_id !== undefined) return 'sku';
  if (item.type === 'coupon') return 'coupon_template';
  return 'legacy_goods';
}

export function exchangeGoodsStockValue(item: ExchangeGoodsDisplayItem): number {
  return exchangeStockMode(item) === 'sku' ? (item.sku_available_stock ?? item.stock) : item.stock;
}

export function exchangeGoodsStockHint(item: Pick<ExchangeGoodsDisplayItem, 'type' | 'sku_id'>): string {
  const mode = exchangeStockMode(item);
  if (mode === 'coupon_template') return '券模板余量';
  if (mode === 'sku') return 'SKU 可售';
  return '自管库存';
}

/** 列表绑定列：未绑 SKU 券类显示券模板发放，未绑 SKU 实物显示早期兑换商品；绑定 SKU 项展示商品与规格。 */
export function exchangeGoodsBindingChip(item: Pick<ExchangeGoodsDisplayItem, 'type' | 'sku_id'>): string {
  const mode = exchangeStockMode(item);
  if (mode === 'coupon_template') return '券模板发放';
  if (mode === 'legacy_goods') return '早期兑换商品';
  return '';
}

export interface ExchangeRecordDisplayItem {
  goods_type: string;
  goods_name: string;
  sku_id?: number | null;
  legacy?: boolean;
  coupon?: { name: string; instance_id: number } | null;
}

export function isCouponExchangeRecord(item: Pick<ExchangeRecordDisplayItem, 'goods_type'>): boolean {
  return item.goods_type === 'coupon';
}

/** 兑换记录库存口径：券类按券模板余量发放；未绑 SKU 实物为自管库存；绑定 SKU 实物为 SKU 可售库存。 */
export function exchangeRecordStockSource(item: Pick<ExchangeRecordDisplayItem, 'goods_type' | 'sku_id'>): string {
  if (isCouponExchangeRecord(item)) return '按券模板余量发放';
  return item.sku_id === null || item.sku_id === undefined ? '自管库存' : 'SKU 可售库存';
}

export function exchangeRecordCouponName(item: Pick<ExchangeRecordDisplayItem, 'goods_name' | 'coupon'>): string {
  return item.coupon?.name || item.goods_name || '—';
}

/** 新建弹窗自动命名提示（按类型显示）。 */
export function exchangeAutoNamePreview(type: ExchangeType, productName: string, specText: string, couponName: string): string {
  if (type === 'goods') return defaultExchangeGoodsName(productName, specText);
  if (type === 'coupon') return couponName.trim();
  return '';
}
