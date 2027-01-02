import { describe, expect, it } from 'vitest';
import type { MpProductCard, MpProductDetail } from '../../types';
import { formatCents, formatPriceRange, mergeProductPages, nextSort, toCardViewModel } from '../format';
import {
  buildDetailSummary,
  buildGroupViews,
  computeSheetState,
  initialSelectedSku,
  selectSpecValue,
} from '../spec';
import { request, setRawRequest } from '../../api/request';

function makeSku(id: number, colorId: number, sizeId: number, text: string, stock: number | null) {
  return {
    id,
    price_cents: 8900 + (id - 1) * 2000,
    price_display: `¥${(89 + (id - 1) * 20).toFixed(2)}`,
    spec_text: text,
    spec_value_ids: [colorId, sizeId],
    available_stock: stock,
    sellable: stock === null ? null : stock > 0,
    sold_out: stock === null ? null : stock === 0,
  };
}

function makeDetail(inventoryConnected = true): MpProductDetail {
  const stocks = [12, 8, 0, 21, 2, 0];
  return {
    id: 1,
    name: '云感圆领针织衫',
    category_id: 3,
    status: 'on_sale',
    main_image_url: null,
    image_urls: ['http://img/1.png', 'http://img/2.png'],
    detail_html: '<p>详情</p>',
    price_min_cents: 8900,
    price_max_cents: 12900,
    price_display: '¥89.00–¥129.00',
    sku_count: 6,
    stock_total: inventoryConnected ? 43 : null,
    inventory_connected: inventoryConnected,
    sold_out: inventoryConnected ? false : null,
    all_sold_out: inventoryConnected ? false : null,
    purchasable: inventoryConnected ? true : null,
    published_at: '2026-12-19T10:00:00Z',
    exclude_member_discount: false,
    sales_30d: 0,
    sales_pending: true,
    spec_groups: [
      {
        id: 11,
        name: '颜色',
        sort_no: 10,
        values: [
          { id: 101, value: '云白', sort_no: 10, sold_out: false },
          { id: 102, value: '曜石黑', sort_no: 20, sold_out: false },
        ],
      },
      {
        id: 12,
        name: '尺码',
        sort_no: 20,
        values: [
          { id: 201, value: 'S', sort_no: 10, sold_out: false },
          { id: 202, value: 'M', sort_no: 20, sold_out: false },
          { id: 203, value: 'L', sort_no: 30, sold_out: inventoryConnected ? true : null },
        ],
      },
    ],
    skus: [
      makeSku(1, 101, 201, '云白 / S', inventoryConnected ? stocks[0] : null),
      makeSku(2, 101, 202, '云白 / M', inventoryConnected ? stocks[1] : null),
      makeSku(3, 101, 203, '云白 / L', inventoryConnected ? stocks[2] : null),
      makeSku(4, 102, 201, '曜石黑 / S', inventoryConnected ? stocks[3] : null),
      makeSku(5, 102, 202, '曜石黑 / M', inventoryConnected ? stocks[4] : null),
      makeSku(6, 102, 203, '曜石黑 / L', inventoryConnected ? stocks[5] : null),
    ],
  };
}

describe('小程序金额与列表口径', () => {
  it('价格区间与列表起价', () => {
    expect(formatCents(8900)).toBe('¥89.00');
    expect(formatPriceRange(8900, 12900)).toBe('¥89.00–¥129.00');
    const card: MpProductCard = {
      id: 1, name: '测试', category_id: 3, main_image_url: null,
      price_min_cents: 8900, price_max_cents: 12900, price_display: null,
      sku_count: 6, stock_total: null, inventory_connected: false, sold_out: null,
      published_at: null, sales_30d: 0, sales_pending: true,
    };
    const vm = toCardViewModel(card);
    expect(vm.priceValue).toBe('89.00');
    expect(vm.priceFrom).toBe(true);
    expect(vm.stockLabel).toBe('库存待确认');
    expect(vm.salesLabel).toBe('近 30 天售出 0 件');
  });

  it('分页去重：第一页替换，上拉追加去重', () => {
    const mk = (id: number): MpProductCard => ({
      id, name: `商品${id}`, category_id: 3, main_image_url: null, price_min_cents: 8900,
      price_max_cents: 8900, price_display: null, sku_count: 1, stock_total: 0,
      inventory_connected: false, sold_out: null, published_at: null, sales_30d: 0, sales_pending: true,
    });
    const p1 = mergeProductPages([], [mk(1), mk(2)], 1);
    const p2 = mergeProductPages(p1, [mk(2), mk(3)], 2);
    expect(p2.map((x) => x.id)).toEqual([1, 2, 3]);
    const reset = mergeProductPages(p2, [mk(9)], 1);
    expect(reset.map((x) => x.id)).toEqual([9]);
  });

  it('排序切换：价格首次升序循环、销量首次降序循环、综合不参与切换', () => {
    expect(nextSort('comprehensive', 'price')).toBe('price_asc');
    expect(nextSort('price_asc', 'price')).toBe('price_desc');
    expect(nextSort('price_desc', 'price')).toBe('price_asc');
    expect(nextSort('comprehensive', 'sales')).toBe('sales_desc');
    expect(nextSort('sales_desc', 'sales')).toBe('sales_asc');
    expect(nextSort('sales_asc', 'sales')).toBe('sales_desc');
    expect(nextSort('price_asc', 'sales')).toBe('sales_desc');
    expect(nextSort('sales_asc', 'price')).toBe('price_asc');
    expect(nextSort('comprehensive', 'comprehensive')).toBe('comprehensive');
    expect(nextSort('sales_desc', 'comprehensive')).toBe('comprehensive');
  });
});

describe('小程序规格与售罄判定（BR-MP-04 / AC-N-09 / AC-E-14）', () => {
  it('6 个 SKU 库存 12/8/0/21/2/0：默认选中云白/S 库存 12、总库存 43、2 个售罄', () => {
    const detail = makeDetail(true);
    const first = initialSelectedSku(detail)!;
    expect(first.spec_text).toBe('云白 / S');
    expect(first.available_stock).toBe(12);
    const summary = buildDetailSummary(detail);
    expect(summary.stockLabel).toBe('库存 43 件');
    expect(summary.bottomSoldOut).toBe(false);

    const sheet = computeSheetState(detail, [101, 201]);
    expect(sheet.stockText).toBe('12 件');
    expect(sheet.stockLabel).toBe('库存 12 件');
    expect(sheet.confirmDisabled).toBe(false);
  });

  it('组合库存 0：提示条、数量与按钮禁用且文案为库存不足', () => {
    const detail = makeDetail(true);
    const sheet = computeSheetState(detail, [101, 203]);
    expect(sheet.selectedText).toBe('云白 / L');
    expect(sheet.stockText).toBe('0 件');
    expect(sheet.selectedComboSoldOut).toBe(true);
    expect(sheet.stockInsufficient).toBe(true);
    expect(sheet.alertVisible).toBe(true);
    expect(sheet.alertText).toBe('该规格库存不足，请选择其他规格');
    expect(sheet.confirmDisabled).toBe(true);
    expect(sheet.confirmText).toBe('库存不足');
  });

  it('规格值级售罄不可点击（value.sold_out=true 拦截）', () => {
    const detail = makeDetail(true);
    const res = selectSpecValue(detail, [101, 201], 12, 203);
    expect(res.blockedMessage).toContain('已售罄');
    expect(res.nextIds).toEqual([101, 201]);

    const views = buildGroupViews(detail, [101, 201]);
    const sizeL = views[1].values.find((v) => v.value === 'L')!;
    expect(sizeL.soldClass).toBe(true);
    expect(sizeL.showSoldBadge).toBe(true);
  });

  it('全部 SKU 库存 0 -> 底部按钮已售罄；08 未联通(null) 不伪造售罄', () => {
    const allZero = makeDetail(true);
    allZero.skus.forEach((s) => { s.available_stock = 0; s.sold_out = true; s.sellable = false; });
    allZero.all_sold_out = true;
    allZero.sold_out = true;
    expect(buildDetailSummary(allZero).bottomSoldOut).toBe(true);

    const stub = makeDetail(false);
    expect(buildDetailSummary(stub).bottomSoldOut).toBe(false);
    expect(buildDetailSummary(stub).stockLabel).toBe('库存待确认');
    const sheet = computeSheetState(stub, [101, 201]);
    expect(sheet.stockText).toBe('待确认');
    expect(sheet.stockLabel).toBe('库存待确认');
    expect(sheet.confirmDisabled).toBe(false);
  });
});

describe('小程序请求封装：保留服务端错误码与字面关键词', () => {
  it('传递 % 与 _ 原始关键词，后端按字面匹配；非 2xx 抛出服务端 message/code', async () => {
    let capturedUrl = '';
    setRawRequest(async ({ url }) => {
      capturedUrl = url;
      return { statusCode: 200, data: { ok: true } };
    });
    await request('/mp/products', { keyword: '100%_棉' });
    expect(capturedUrl).toContain('/mp/products');

    setRawRequest(async () => ({ statusCode: 409, data: { code: 'PRODUCT_OFF_SALE', message: '商品已下架' } }));
    await expect(request('/mp/products/99')).rejects.toMatchObject({ statusCode: 409, code: 'PRODUCT_OFF_SALE', message: '商品已下架' });
    setRawRequest(null);
  });
});
