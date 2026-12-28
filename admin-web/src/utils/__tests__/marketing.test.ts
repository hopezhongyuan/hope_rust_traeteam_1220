import { describe, expect, it } from 'vitest';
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

  it('折扣率百分比精确转换为万分比并拒绝越界', () => {
    expect(percentInputToBps('90')).toEqual({ bps: 9000, error: '' });
    expect(percentInputToBps('9.5')).toEqual({ bps: 950, error: '' });
    expect(percentInputToBps('95').bps).toBe(9500);
    expect(percentInputToBps('110').bps).toBeNull();
    expect(discountRateLabel(9500)).toBe('9.5 折');
    expect(discountRateLabel(10000)).toBe('无折扣');
  });

  it('积分规则用每元积分或百分比表达并保持 0–10、步进 0.1 边界与 80 元示例', () => {
    expect(formatPointRatio(1.0)).toBe('1');
    expect(formatPointRatio(0.5)).toBe('0.5');
    expect(parsePointRatioInput('1')).toEqual({ ratio: 1, error: '' });
    expect(parsePointRatioInput('100%')).toEqual({ ratio: 1, error: '' });
    expect(parsePointRatioInput('250%')).toEqual({ ratio: 2.5, error: '' });
    expect(parsePointRatioInput('2.5').ratio).toBe(2.5);
    for (const bad of ['-1', '10.1', '2.55', '15%', 'abc', '']) expect(parsePointRatioInput(bad).ratio).toBeNull();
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
    };
    for (const [code, keyword] of Object.entries(cases)) {
      const msg = marketingErrorMessage({ code, message: 'raw english message', status: code === 'SKU_NOT_FOUND' ? 404 : 409 });
      expect(msg).toContain(keyword);
      expect(msg).not.toContain('raw english message');
      expect(/[\u4e00-\u9fa5]/.test(msg)).toBe(true);
    }
  });

  it('09 权限推断覆盖 10 读写四类权限码', () => {
    expect(inferRequiredPermission('GET', '/admin/marketing/levels')).toBe('marketing:read');
    expect(inferRequiredPermission('PATCH', '/admin/marketing/levels/1')).toBe('marketing:config');
    expect(inferRequiredPermission('POST', '/admin/marketing/coupons/1/grant')).toBe('marketing:coupon');
    expect(inferRequiredPermission('POST', '/admin/marketing/community/topics/2/reject')).toBe('marketing:community');
  });
});
