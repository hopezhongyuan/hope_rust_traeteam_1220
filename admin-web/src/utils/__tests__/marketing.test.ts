import { describe, expect, it, vi } from 'vitest';
import * as marketingUtils from '../marketing';
import {
  defaultExchangeGoodsName,
  marketingErrorMessage,
  discountRateLabel,
  formatMoney,
  formatPointRatio,
  parsePointRatioInput,
  pointRuleExamplePoints,
  highlightSegments,
  nonNegativeYuanToCents,
  parseUserIds,
  percentInputToBps,
  validateJumpTarget,
} from '../marketing';
import { inferRequiredPermission } from '../../api/client';

describe('10 营销后台工具函数', () => {
  it('金额按整数分格式化为元，门槛允许 0', () => {
    expect(formatMoney(10000)).toBe('¥100.00');
    expect(formatMoney(1)).toBe('¥0.01');
    expect(nonNegativeYuanToCents('0')).toBe(0);
    expect(nonNegativeYuanToCents('12.05')).toBe(1205);
    expect(nonNegativeYuanToCents('12.345')).toBeNull();
  });

  it('折扣率百分比精确转换为万分比并拒绝越界，展示只显示百分比', () => {
    expect(percentInputToBps('90')).toEqual({ bps: 9000, error: '' });
    expect(percentInputToBps('9.5')).toEqual({ bps: 950, error: '' });
    expect(percentInputToBps('95').bps).toBe(9500);
    expect(percentInputToBps('110').bps).toBeNull();
    expect(discountRateLabel(9500)).toBe('95%');
    expect(discountRateLabel(10000)).toBe('100%');
    expect(discountRateLabel(9500)).not.toMatch(/折|万分比|9000/);
  });

  it('积分规则统一以积分/元表达并保持 0–10、步进 0.1 边界与 80 元示例，不再接受百分比', () => {
    expect(formatPointRatio(1.0)).toBe('1');
    expect(formatPointRatio(0.5)).toBe('0.5');
    expect(parsePointRatioInput('1')).toEqual({ ratio: 1, error: '' });
    expect(parsePointRatioInput('100%').ratio).toBeNull();
    expect(parsePointRatioInput('100%').error).toContain('积分/元');
    expect(parsePointRatioInput('2.5').ratio).toBe(2.5);
    expect(parsePointRatioInput('2.5').error).toBe('');
    for (const bad of ['-1', '10.1', '2.55', '15%', 'abc', '']) expect(parsePointRatioInput(bad).ratio).toBeNull();
    expect(parsePointRatioInput('15%').error).not.toMatch(/百分比/);
    expect(pointRuleExamplePoints(1, 80)).toBe(80);
    expect(pointRuleExamplePoints(2.5, 80)).toBe(200);
  });

  it('定向发放用户 ID 去重并校验正整数', () => {
    expect(parseUserIds('12, 13 12\n14')).toEqual({ ids: [12, 13, 14], error: '' });
    expect(parseUserIds('12, -1').error).toContain('无效');
    expect(parseUserIds('').ids).toEqual([]);
  });

  it('跳转格式与后端 product/category/page 契约一致', () => {
    expect(validateJumpTarget('product', '12')).toBe('');
    expect(validateJumpTarget('page', 'home')).toBe('');
    expect(validateJumpTarget('page', '15')).toBe('');
    expect(validateJumpTarget('page', 'https://evil.test')).not.toBe('');
  });

  it('敏感词命中安全分段高亮（纯文本不生成 HTML）', () => {
    const segs = highlightSegments('谈到最低价，也谈最低价。', ['最低价']);
    expect(segs.filter((s) => s.hit)).toHaveLength(2);
    expect(segs.map((s) => s.text).join('')).toBe('谈到最低价，也谈最低价。');
  });

  it('兑换商品自动命名留空提示与 SKU 绑定错误码中文映射', () => {
    expect(defaultExchangeGoodsName(' 针织衫 ', ' 云白 / M ')).toBe('针织衫 云白 / M');
    expect(defaultExchangeGoodsName(' 针织衫 ', '')).toBe('针织衫');
    expect(Array.from(defaultExchangeGoodsName('长', '')).length).toBeLessThanOrEqual(60);
    expect(defaultExchangeGoodsName('a'.repeat(70), '均码').length).toBe(60);

    const cases: Record<string, string> = {
      SKU_NOT_FOUND: 'SKU',
      PRODUCT_NOT_ON_SALE: '上架',
      SKU_PRODUCT_MISMATCH: '商品',
      EXCHANGE_SKU_DUPLICATE: 'SKU',
      EXCHANGE_STOCK_INSUFFICIENT: '库存',
      EXCHANGE_GOODS_UNAVAILABLE: '兑换商品',
      COUPON_TEMPLATE_NOT_FOUND: '券模板',
    };
    for (const [code, keyword] of Object.entries(cases)) {
      const msg = marketingErrorMessage({ code, message: 'raw english message', status: code === 'SKU_NOT_FOUND' || code === 'COUPON_TEMPLATE_NOT_FOUND' ? 404 : 409 });
      expect(msg).toContain(keyword);
      expect(msg).not.toContain('raw english message');
      expect(/[\u4e00-\u9fa5]/.test(msg)).toBe(true);
      expect(msg).not.toMatch(/[45]\d{2}|[A-Z]{2,}_[A-Z_]+|HTTP/);
    }
    const couponMissing = marketingErrorMessage({ code: 'COUPON_TEMPLATE_NOT_FOUND', message: '优惠券模板不存在', status: 404 });
    expect(couponMissing).toContain('券模板');
    expect(couponMissing).toContain('重新选择');
    expect(couponMissing).not.toMatch(/404|COUPON_TEMPLATE_NOT_FOUND|HTTP/);
    const threshold = marketingErrorMessage({ code: 'LEVEL_THRESHOLD_DUPLICATE', message: '成长值阈值已存在（409 LEVEL_THRESHOLD_DUPLICATE）', status: 409 });
    expect(threshold).toBe('该阈值已被占用，请换一个数值。');
    expect(threshold).not.toMatch(/409|LEVEL_THRESHOLD_DUPLICATE|HTTP/);
    const dbDown = marketingErrorMessage({ code: 'DB_UNAVAILABLE', message: '数据库暂不可用', status: 500 });
    expect(dbDown).toContain('数据库暂时不可用');
    expect(dbDown).not.toMatch(/500|DB_UNAVAILABLE|HTTP/);
    const unknown = marketingErrorMessage({ code: 'SOME_NEW_CODE', message: '操作失败（409 SOME_NEW_CODE）', status: 409 });
    expect(unknown).toContain('操作失败');
    expect(unknown).not.toMatch(/409|SOME_NEW_CODE|HTTP/);
    const forbidden = marketingErrorMessage({ code: 'FORBIDDEN', message: '缺少权限 marketing:config', status: 403 });
    expect(forbidden).toContain('联系管理员');
    expect(forbidden).not.toMatch(/403|FORBIDDEN|marketing:config/);
  });

  it('09 权限推断覆盖 10 读写四类权限码', () => {
    expect(inferRequiredPermission('GET', '/admin/marketing/levels')).toBe('marketing:read');
    expect(inferRequiredPermission('PATCH', '/admin/marketing/levels/1')).toBe('marketing:config');
    expect(inferRequiredPermission('POST', '/admin/marketing/coupons/1/grant')).toBe('marketing:coupon');
    expect(inferRequiredPermission('POST', '/admin/marketing/community/topics/2/reject')).toBe('marketing:community');
  });
});

describe('D-17-02 绑定 SKU 实时可售库存查询（不得回退列表缓存）', () => {
  const target = { id: 42, sku_id: 9001, sku_code: 'SKU-D17-001', name: '缓存名' };

  function itemRow(patch: Record<string, unknown> = {}) {
    return { id: 42, sku_id: 9001, sku_available_stock: 0, stock: 0, ...patch };
  }

  it('绑定 SKU 售罄时返回接口实时 0，即使 stock 字段或调用方缓存残留 5 也不得兜底成可售', async () => {
    const fetchPage = vi.fn(async () => ({
      items: [itemRow({ sku_available_stock: 0, stock: 5 })],
      has_more: false,
    }));
    const stock = await marketingUtils.fetchBoundSkuStock(fetchPage, target);
    expect(stock).toBe(0);
    expect(fetchPage).toHaveBeenCalledWith(expect.objectContaining({ keyword: 'SKU-D17-001', page: 1 }));
  });

  it('在售时返回接口最新可售库存（如 3），而非列表旧值 5', async () => {
    const fetchPage = vi.fn(async () => ({ items: [itemRow({ sku_available_stock: 3 })], has_more: false }));
    await expect(marketingUtils.fetchBoundSkuStock(fetchPage, target)).resolves.toBe(3);
  });

  it('接口分页跨页查找目标兑换商品记录', async () => {
    const fetchPage = vi
      .fn()
      .mockResolvedValueOnce({ items: [itemRow({ id: 41 })], has_more: true })
      .mockResolvedValueOnce({ items: [itemRow({ sku_available_stock: 0 })], has_more: false });
    await expect(marketingUtils.fetchBoundSkuStock(fetchPage, target)).resolves.toBe(0);
    expect(fetchPage).toHaveBeenCalledTimes(2);
    expect(fetchPage.mock.calls[1][0]).toMatchObject({ page: 2 });
  });

  it('接口未查到记录或 SKU 已变更时返回 null，绝不回退缓存库存；接口异常原样抛出由调用方展示错误态', async () => {
    const missing = vi.fn(async () => ({ items: [], has_more: false }));
    await expect(marketingUtils.fetchBoundSkuStock(missing, target)).resolves.toBeNull();

    const changedSku = vi.fn(async () => ({ items: [itemRow({ sku_id: 9002, sku_available_stock: 8 })], has_more: false }));
    await expect(marketingUtils.fetchBoundSkuStock(changedSku, target)).resolves.toBeNull();

    const failed = vi.fn(async () => { throw new Error('network down'); });
    await expect(marketingUtils.fetchBoundSkuStock(failed, target)).rejects.toThrow('network down');
  });
});
