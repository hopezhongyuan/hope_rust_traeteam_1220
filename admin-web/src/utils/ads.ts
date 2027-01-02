import type { AdItem, AdJumpTargetProduct } from '../api/marketing';
import { validateJumpTarget } from './marketing';
import type { ProductSelectorOption } from './productSelector';

/** 弹窗广告（需求 7 / 交互稿 2.4 / TECH §43.4.3）。 */
export const AD_PRODUCT_UNAVAILABLE_TIP = '该商品当前不可售，保存后广告将无法展示，建议重新选择';
export const AD_PRODUCT_UNAVAILABLE_NAME = '已选商品（暂不可用）';
export const AD_PRODUCT_MISSING_NAME = '已失效';

export interface AdProductPreview {
  id: number;
  name: string;
  price_min_cents: number | null;
  price_max_cents: number | null;
  spec_summary: string | null;
  available: boolean;
  /** 仅超管技术详情展示 */
  spu_code?: string | null;
}

export function adProductPreviewFromTarget(id: number, target: AdJumpTargetProduct | null | undefined): AdProductPreview {
  if (!target || !target.name) {
    return {
      id,
      name: AD_PRODUCT_UNAVAILABLE_NAME,
      price_min_cents: null,
      price_max_cents: null,
      spec_summary: null,
      available: false,
      spu_code: null,
    };
  }
  return {
    id,
    name: target.name,
    price_min_cents: target.price_min_cents ?? null,
    price_max_cents: target.price_max_cents ?? null,
    spec_summary: target.spec_summary ?? null,
    available: target.available !== false,
    spu_code: null,
  };
}

export function adProductPreviewFromOption(option: ProductSelectorOption): AdProductPreview {
  return {
    id: option.id,
    name: option.name,
    price_min_cents: option.price_min_cents ?? null,
    price_max_cents: option.price_max_cents ?? null,
    spec_summary: option.spec_summary ?? null,
    available: option.status === 'on_sale',
    spu_code: option.spu_code ?? null,
  };
}

/** 保存前校验：商品跳转必须通过选择器选中商品，不再接受手填 ID。 */
export function validateAdJumpTarget(type: string, target: string): string {
  if (type === 'product') {
    return /^[1-9]\d*$/.test(target.trim()) ? '' : '请选择跳转商品';
  }
  return validateJumpTarget(type, target);
}

export interface AdListJumpContext {
  isSuper: boolean;
  categoryName?: string | null;
}

/**
 * 广告列表「跳转」列展示：
 * - 商品：读 jump_target_product.name，缺失/未返回一律「已失效」，任何角色都不显示内部编号；
 * - 分类：优先展示分类名称，缺失显示「已失效」，不向非超管暴露编号；
 * - 微页面：沿用 home / 页面编号展示。
 */
export function adJumpListText(item: Pick<AdItem, 'jump_type' | 'jump_target' | 'jump_target_product'>, ctx: AdListJumpContext): string {
  if (item.jump_type === 'product') {
    const name = item.jump_target_product?.name;
    return name ? `商品 · ${name}` : `商品 · ${AD_PRODUCT_MISSING_NAME}`;
  }
  if (item.jump_type === 'category') {
    const name = ctx.categoryName;
    if (name) return `分类 · ${name}`;
    return `分类 · ${AD_PRODUCT_MISSING_NAME}`;
  }
  if (item.jump_type === 'page') {
    return `微页面 · ${item.jump_target || 'home'}`;
  }
  return `${item.jump_type || '—'} · ${item.jump_target || '—'}`;
}

/** 超管技术详情展示文本（商品编号与 SPU 编码），非超管不得渲染该区块。 */
export function adProductTechDetails(preview: AdProductPreview | null): Array<{ label: string; value: string }> {
  if (!preview) return [];
  return [
    { label: '商品编号', value: `#${preview.id}` },
    { label: 'SPU 编码', value: preview.spu_code || '—' },
  ];
}
