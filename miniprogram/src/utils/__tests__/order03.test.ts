import { describe, expect, it } from 'vitest';
import {
  formatMinusMoney,
  formatMoney,
  formatYuanPlain,
  isAfterSaleWindowOpen,
  lineRefundCapCents,
  makeNonce,
  orderActionErrorText,
  orderStatusLabel,
  payRemainingText,
  statusToneClass,
  unitAllocations,
  validateAddressForm,
  yuanInputToCents,
} from '../order';

describe('03 小程序订单金额、售后分摊与校验工具', () => {
  it('整数分展示为元且全程不使用浮点金额', () => {
    expect(formatMoney(19800)).toBe('¥198.00');
    expect(formatMoney(80)).toBe('¥0.80');
    expect(formatMoney(0)).toBe('¥0.00');
    expect(formatMinusMoney(1980)).toBe('−¥19.80');
    expect(formatYuanPlain(9900)).toBe('99.00');
    expect(formatYuanPlain(1)).toBe('0.01');
  });

  it('元转分严格拒绝非法格式与多余小数', () => {
    expect(yuanInputToCents('99.00')).toBe(9900);
    expect(yuanInputToCents('0.01')).toBe(1);
    expect(yuanInputToCents('80')).toBe(8000);
    expect(yuanInputToCents('0')).toBe(0);
    expect(yuanInputToCents('1.234')).toBeNull();
    expect(yuanInputToCents('-1')).toBeNull();
    expect(yuanInputToCents('abc')).toBeNull();
    expect(yuanInputToCents('')).toBeNull();
  });

  it('行实付按数量分摊与最后一件补差与后端口径一致', () => {
    // 行实付 10001 分 2 件：5000 + 5001（最后一件补差）
    const base = { paid_amount: 10001, qty: 2, refunded_qty: 0, refunded_amount: 0 };
    expect(unitAllocations(10001, 2)).toEqual([5000, 5001]);
    expect(lineRefundCapCents(base, 1)).toBe(5000);
    expect(lineRefundCapCents(base, 2)).toBe(10001);
    const afterOne = { ...base, refunded_qty: 1, refunded_amount: 5000 };
    expect(lineRefundCapCents(afterOne, 1)).toBe(5001);
    expect(lineRefundCapCents(afterOne, 2)).toBe(0);
    expect(lineRefundCapCents({ ...base, refunded_amount: 10001 }, 1)).toBe(0);
  });

  it('7 天售后窗口按截止时间判定，非已完成不可申请', () => {
    const deadline = '2026-12-25T15:59:59Z';
    expect(isAfterSaleWindowOpen('completed', deadline, Date.parse(deadline))).toBe(true);
    expect(isAfterSaleWindowOpen('completed', deadline, Date.parse(deadline) + 1)).toBe(false);
    expect(isAfterSaleWindowOpen('shipped', null)).toBe(false);
  });

  it('地址表单校验收货人、11 位手机号、省市区与详细地址长度', () => {
    const ok = { receiver: '林小满', phone: '13866218842', province: '浙江省', city: '杭州市', district: '西湖区', detail: '文三路 90 号 3 幢 502' };
    expect(validateAddressForm(ok)).toBeNull();
    expect(validateAddressForm({ ...ok, receiver: '张' })?.field).toBe('receiver');
    expect(validateAddressForm({ ...ok, phone: '138123456' })?.field).toBe('phone');
    expect(validateAddressForm({ ...ok, province: '' })?.field).toBe('province');
    expect(validateAddressForm({ ...ok, detail: '1号' })?.field).toBe('detail');
    expect(validateAddressForm({ ...ok, phone: '138-6621-8842' })).toBeNull();
  });

  it('待支付倒计时、状态标签与幂等随机串生成', () => {
    const now = Date.parse('2026-12-25T04:00:00Z');
    expect(payRemainingText('2026-12-25T04:12:36Z', now)).toBe('剩余 12:36');
    expect(payRemainingText('2026-12-25T03:59:00Z', now)).toBe('即将自动取消');
    expect(orderStatusLabel('pending_pay')).toBe('待支付');
    expect(statusToneClass('paid')).toBe('st-blue');
    const nonce = makeNonce();
    expect(nonce.length).toBeGreaterThanOrEqual(16);
    expect(nonce.length).toBeLessThanOrEqual(64);
    expect(/^\S+$/.test(nonce)).toBe(true);
  });

  it('库存不足、券不可用、售后冲突与弱网错误文案准确', () => {
    expect(orderActionErrorText({ statusCode: 409, code: 'INSUFFICIENT_STOCK', message: '库存不足', details: { available_stock: 1 } })).toContain('409');
    expect(orderActionErrorText({ statusCode: 409, code: 'COUPON_UNAVAILABLE', message: '券已用' })).toContain('订单未创建');
    expect(orderActionErrorText({ statusCode: 409, code: 'AFTER_SALE_EXISTS', message: '已有售后' })).toContain('售后');
    expect(orderActionErrorText({ statusCode: 409, code: 'REFUND_EXCEEDS_PAID', message: '超额' })).toContain('可退');
    expect(orderActionErrorText({ statusCode: 0, code: 'NETWORK_ERROR', message: '超时' })).toContain('结果未知');
  });
});
