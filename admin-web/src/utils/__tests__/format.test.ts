import { describe, expect, it } from 'vitest';
import {
  beijingInputToIso,
  formatCents,
  formatPriceRange,
  isoToBeijingInput,
  isRichHtmlEmpty,
  isValidBusinessCode,
  yuanToCents,
  parsePurchaseLimitInput,
} from '../format';

describe('金额精确计量（整数分来源、两位小数）', () => {
  it('格式化分金额与区间', () => {
    expect(formatCents(8900)).toBe('¥89.00');
    expect(formatCents(999999999)).toBe('¥9,999,999.99');
    expect(formatCents(null)).toBe('未定价');
    expect(formatPriceRange(8900, 12900)).toBe('¥89.00–¥129.00');
    expect(formatPriceRange(8900, 8900)).toBe('¥89.00');
  });

  it('元字符串严格转整数分：拒绝三位小数、0、负数与超上限', () => {
    expect(yuanToCents('89.00')).toBe(8900);
    expect(yuanToCents('89')).toBe(8900);
    expect(yuanToCents('89.5')).toBe(8950);
    expect(yuanToCents('9999999.99')).toBe(999999999);
    expect(yuanToCents('89.005')).toBeNull();
    expect(yuanToCents('0')).toBeNull();
    expect(yuanToCents('-1')).toBeNull();
    expect(yuanToCents('10000000.00')).toBeNull();
    expect(yuanToCents('0.001')).toBeNull();
  });
});

describe('编码与富文本规则', () => {
  it('编码 4–32 位仅字母数字-_', () => {
    expect(isValidBusinessCode('P1001-01')).toBe(true);
    expect(isValidBusinessCode('SPU-20261219-001')).toBe(true);
    expect(isValidBusinessCode('中文编码')).toBe(false);
    expect(isValidBusinessCode('A 123')).toBe(false);
    expect(isValidBusinessCode('A'.repeat(33))).toBe(false);
    expect(isValidBusinessCode('ABC')).toBe(false);
  });

  it('富文本空值判定考虑纯标签与图片', () => {
    expect(isRichHtmlEmpty('')).toBe(true);
    expect(isRichHtmlEmpty('<p><br></p>')).toBe(true);
    expect(isRichHtmlEmpty('<p>内容</p>')).toBe(false);
    expect(isRichHtmlEmpty('<img src="https://a.com/1.png" />')).toBe(false);
  });
});

describe('北京时间与 UTC ISO 转换', () => {
  it('按 Asia/Shanghai (+08:00) 互转', () => {
    expect(beijingInputToIso('2026-12-20T10:00')).toBe('2026-12-20T02:00:00.000Z');
    expect(isoToBeijingInput('2026-12-20T02:00:00.000Z')).toBe('2026-12-20T10:00');
    expect(beijingInputToIso('2026-02-30T10:00')).toBeNull();
    expect(beijingInputToIso('2026-12-20T25:00')).toBeNull();
  });
});

describe('11 商品每人限购输入校验', () => {
  it('接受 0（不限）与 1–9999 整数，拒绝负数、小数、非数字与超上限', () => {
    expect(parsePurchaseLimitInput('0')).toEqual({ ok: true, value: 0, error: '' });
    expect(parsePurchaseLimitInput(' 2 ').value).toBe(2);
    expect(parsePurchaseLimitInput('9999').ok).toBe(true);
    for (const bad of ['', '-1', '1.5', 'abc', '10000', '2.0']) {
      expect(parsePurchaseLimitInput(bad).ok).toBe(false);
    }
  });
});
