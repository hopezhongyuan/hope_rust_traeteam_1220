import { describe, expect, it } from 'vitest';
import { evalTemplate } from '../../../preview/wxml';

describe('WXML 浏览器预览插值渲染', () => {
  it('同一文本节点包含多个插值时不会跨段误合并表达式', () => {
    expect(evalTemplate('{{item.spec}} · {{item.skuCode}}', { item: { spec: '黑 / M', skuCode: 'SKU-01' } })).toBe('黑 / M · SKU-01');
    expect(evalTemplate('退款 {{total}} · 共 {{count}} 件', { total: '¥99.00', count: 2 })).toBe('退款 ¥99.00 · 共 2 件');
  });

  it('单插值保留原始类型、条件与缺省空值渲染正常', () => {
    expect(evalTemplate('{{ok ? "是" : "否"}}', { ok: true })).toBe('是');
    expect(evalTemplate('共 {{count}} 件', { count: 0 })).toBe('共 0 件');
    expect(evalTemplate('状态 {{missing}}', { missing: null })).toBe('状态 ');
  });
});
