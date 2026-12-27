import { describe, expect, it } from 'vitest';
import {
  GUEST_CART_MAX_SKUS,
  addToGuestItems,
  buildCartCheckoutUrl,
  buildCartSummary,
  buildMergeSummaryText,
  cartErrorMessage,
  cartMaxQtyReason,
  cartRowMaxQty,
  formatCartBadge,
  guestItemValid,
  guestValidQty,
  normalizeCheckoutItems,
  parseGuestCart,
  removeGuestItemsBySku,
  serializeGuestCart,
  toMergeItemsPayload,
  updateGuestItemQty,
  type CartRowViewModel,
  type GuestCartItem,
} from '../cart';
import { orderActionErrorText } from '../order';

function makeRow(over: Partial<CartRowViewModel> = {}): CartRowViewModel {
  return {
    sku_id: 1,
    product_id: 10,
    product_name: '测试商品',
    spec_text: '云白 / M',
    image_url: '',
    price_cents: 8900,
    priceText: '¥89.00',
    qty: 2,
    selected: true,
    valid: true,
    invalid_label: '',
    available_stock: 8,
    purchase_limit: 0,
    maxQty: 8,
    minusDisabled: false,
    plusDisabled: false,
    limitTip: '库存仅剩 8 件',
    limitText: '',
    refTag: '',
    swipeX: 0,
    ...over,
  };
}

describe('11 购物车错误码可操作提示映射', () => {
  it('PURCHASE_LIMIT_EXCEEDED 读取 details 剩余可购数并给出减少数量建议', () => {
    const msg = cartErrorMessage({
      statusCode: 409,
      code: 'PURCHASE_LIMIT_EXCEEDED',
      message: '限购',
      details: { purchase_limit: 5, remaining_purchasable: 2 },
    });
    expect(msg).toContain('每人限购 5 件');
    expect(msg).toContain('剩余可购 2 件');
    expect(msg).toContain('减少数量');

    const zeroMsg = cartErrorMessage({ code: 'PURCHASE_LIMIT_EXCEEDED', details: { purchase_limit: 3, remaining_purchasable: 0 } });
    expect(zeroMsg).toContain('剩余可购 0 件');
  });

  it('其余购物车专属错误码逐类给出非笼统「操作失败」的可操作提示', () => {
    const cases: Array<[string, string]> = [
      ['CART_SKU_OFF_SHELF', '已下架'],
      ['CART_SKU_SOLD_OUT', '已售罄'],
      ['CART_QTY_LIMIT_EXCEEDED', '99 件'],
      ['CART_LIMIT_EXCEEDED', '100 款'],
      ['CART_ITEM_NOT_FOUND', '已不在购物车'],
      ['CART_ITEM_INVALID', '不可勾选'],
      ['CART_RATE_LIMITED', '稍候'],
    ];
    for (const [code, expectedPart] of cases) {
      const msg = cartErrorMessage({ statusCode: code === 'CART_QTY_LIMIT_EXCEEDED' ? 400 : code === 'CART_RATE_LIMITED' ? 429 : 409, code, message: '后端原始消息' });
      expect(msg).toContain(expectedPart);
      expect(msg).not.toBe('操作失败');
    }
  });

  it('网络异常与参数错误给出可执行指引，订单页限购错误同样带剩余可购数', () => {
    expect(cartErrorMessage({ statusCode: 0, code: 'NETWORK_ERROR' }, '修改数量失败')).toContain('检查网络');
    expect(cartErrorMessage({ statusCode: 400, code: 'VALIDATION_ERROR', field: 'qty' })).toContain('1–99');
    const orderMsg = orderActionErrorText({ statusCode: 409, code: 'PURCHASE_LIMIT_EXCEEDED', message: '限购', details: { purchase_limit: 4, remaining_purchasable: 1 } });
    expect(orderMsg).toContain('剩余可购 1 件');
  });
});

describe('11 角标、步进上限与汇总', () => {
  it('角标仅计有效件数且超过 99 显示 99+', () => {
    expect(formatCartBadge(0)).toBe('');
    expect(formatCartBadge(3)).toBe('3');
    expect(formatCartBadge(100)).toBe('99+');
  });

  it('改量上限 min(可售库存, 99) 与限购剩余收紧，达到上限提示对应原因', () => {
    expect(cartRowMaxQty({ available_stock: 8 })).toBe(8);
    expect(cartRowMaxQty({ available_stock: 500 })).toBe(99);
    expect(cartRowMaxQty({ available_stock: 50, purchase_limit: 5, remaining_purchasable: 2 })).toBe(2);
    expect(cartRowMaxQty({ available_stock: 50, purchase_limit: 2, remaining_purchasable: 2 })).toBe(2);
    expect(cartRowMaxQty({ available_stock: 50, purchase_limit: 0, remaining_purchasable: 0 })).toBe(50);
    expect(cartMaxQtyReason(8, 8)).toBe('库存仅剩 8 件');
    expect(cartMaxQtyReason(99, 200)).toBe('单件商品最多购买 99 件');
  });

  it('合计以整数分求和，失效项与未勾选不计入', () => {
    const rows = [
      makeRow({ sku_id: 1, price_cents: 8900, qty: 2, selected: true }),
      makeRow({ sku_id: 2, price_cents: 16900, qty: 1, selected: true }),
      makeRow({ sku_id: 3, price_cents: 25900, qty: 1, selected: false }),
      makeRow({ sku_id: 4, price_cents: 39900, qty: 3, selected: false, valid: false, invalid_label: '已下架' }),
    ];
    const s = buildCartSummary(rows);
    expect(s.selectedQty).toBe(3);
    expect(s.selectedAmountCents).toBe(34700);
    expect(s.selectedAmountText).toBe('¥347.00');
    expect(s.allSelected).toBe(false);
  });
});

describe('11 未登录本机暂存与登录合并规则', () => {
  const base = {
    product_id: 101,
    name: '针织衫',
    spec_text: '云白 / M',
    price_cents: 8900,
    image_url: '',
    available_stock: 10,
  };

  it('未登录加购本地累加、按库存或 99 截断，不写服务端请求体多余字段', () => {
    const r1 = addToGuestItems([], { ...base, sku_id: 1, qty: 2 });
    expect(r1.ok).toBe(true);
    expect(r1.items.length).toBe(1);
    const r2 = addToGuestItems(r1.items, { ...base, sku_id: 1, qty: 3, nowIso: '2026-12-27T00:00:00.000Z' });
    expect(r2.items[0].qty).toBe(5);
    expect(r2.adjusted).toBe(false);

    const r3 = addToGuestItems(r2.items, { ...base, sku_id: 1, qty: 8, available_stock: 10 });
    expect(r3.qty).toBe(10);
    expect(r3.adjusted).toBe(true);
    expect(r3.adjustedReason).toBe('stock');

    const r99 = addToGuestItems([], { ...base, sku_id: 2, available_stock: 200, qty: 99 });
    const r100 = addToGuestItems(r99.items, { ...base, sku_id: 2, available_stock: 200, qty: 1 });
    expect(r100.qty).toBe(99);
    expect(r100.adjustedReason).toBe('qty_limit');

    const payload = toMergeItemsPayload(r1.items);
    expect(payload).toEqual([{ sku_id: 1, qty: 2 }]);
    expect(Object.keys(payload[0]).sort()).toEqual(['qty', 'sku_id']);
  });

  it('本机暂存 50 款上限拦截第 51 款；售罄不可加购；失效本地清理不影响有效项', () => {
    let items: GuestCartItem[] = [];
    for (let i = 1; i <= 50; i++) {
      const r = addToGuestItems(items, { ...base, sku_id: i, qty: 1 });
      expect(r.ok).toBe(true);
      items = r.items;
    }
    const over = addToGuestItems(items, { ...base, sku_id: 51, qty: 1 });
    expect(over.ok).toBe(false);
    expect(over.code).toBe('CART_GUEST_LIMIT_EXCEEDED');
    expect(over.message).toBe('未登录最多暂存 50 款商品，登录后可继续添加');

    expect(GUEST_CART_MAX_SKUS).toBe(50);
    const soldOut = addToGuestItems([], { ...base, sku_id: 60, available_stock: 0, qty: 1 });
    expect(soldOut.ok).toBe(false);
    expect(soldOut.code).toBe('CART_SKU_SOLD_OUT');

    const localInvalid: GuestCartItem = {
      sku_id: 88,
      qty: 1,
      added_at: '2026-12-27T00:00:00Z',
      snapshot: { ...base, valid_hint: 'off_shelf' },
    };
    const mixed = [...items.slice(0, 1), localInvalid];
    const cleaned = removeGuestItemsBySku(mixed, mixed.filter((i) => !guestItemValid(i)).map((i) => i.sku_id));
    expect(cleaned.length).toBe(1);
    expect(cleaned[0].sku_id).toBe(1);
    expect(guestValidQty(mixed)).toBe(1);
  });

  it('本机暂存序列化/反序列化与改量截断', () => {
    const r = addToGuestItems([], { ...base, sku_id: 7, qty: 3 });
    const serialized = serializeGuestCart(r.items);
    expect(serialized).toContain('"version":1');
    expect(parseGuestCart(serialized)[0].qty).toBe(3);
    const updated = updateGuestItemQty(r.items, 7, 50);
    expect(updated[0].qty).toBe(10); // 已知可售 10 截断
  });

  it('合并摘要文案满足 merged/clamped/invalid/已售罄 断言口径', () => {
    const m12 = buildMergeSummaryText({ merged_qty: 2, clamped_qty: 0, invalid_items: 0 });
    expect(m12).toContain('已合并 2 件');
    const m13 = buildMergeSummaryText({ merged_qty: 2, clamped_qty: 2, invalid_items: 0 });
    expect(m13).toContain('已合并 2 件');
    expect(m13).toContain('2 件按库存调整');
    const m14 = buildMergeSummaryText({ merged_qty: 2, clamped_qty: 0, invalid_items: 1 });
    expect(m14).toContain('1 件未加入');
    const e26 = buildMergeSummaryText({ merged_qty: 0, clamped_qty: 0, invalid_items: 1, soldOutInvalidCount: 1 });
    expect(e26).toContain('1 件未加入');
    expect(e26).toContain('1 件已售罄未加入');
  });
});

describe('11 多明细结算参数解析', () => {
  it('解析 URI 编码 JSON、去重累加同 SKU 并校验 1–99', () => {
    const url = buildCartCheckoutUrl([{ sku_id: 11, qty: 2 }, { sku_id: 12, qty: 1 }]);
    const qs = url.split('?')[1];
    const params = new URLSearchParams(qs);
    expect(params.get('source')).toBe('cart');
    const parsed = normalizeCheckoutItems(params.get('items'));
    expect(parsed.error).toBe('');
    expect(parsed.items).toEqual([{ sku_id: 11, qty: 2 }, { sku_id: 12, qty: 1 }]);

    const dedup = normalizeCheckoutItems([{ sku_id: 11, qty: 60 }, { sku_id: 11, qty: 60 }]);
    expect(dedup.items).toEqual([{ sku_id: 11, qty: 99 }]);
    expect(normalizeCheckoutItems('[]').error).toBeTruthy();
    expect(normalizeCheckoutItems([{ sku_id: 1, qty: 100 }]).error).toContain('1–99');
  });
});
