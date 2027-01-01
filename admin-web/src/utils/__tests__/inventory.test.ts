import { describe, expect, it } from 'vitest';
import { categoryFilterOptions } from '../inventory-data';
import type { CategoryAdminItem } from '../../api/types';
import {
  formatQty,
  formatSignedQty,
  idemKeyLabel,
  insufficientRowsFromError,
  parseIntegerInput,
  requiredInventoryPermission,
  scopeLabel,
  stockStatusMeta,
} from '../inventory';

describe('08 库存前端纯逻辑', () => {
  it('权限矩阵按 read / in / out / stocktake 区分，查看模式只需 read', () => {
    expect(requiredInventoryPermission('/admin/inventory')).toBe('inventory:read');
    expect(requiredInventoryPermission('/admin/inventory/in/new', {})).toBe('inventory:in');
    expect(requiredInventoryPermission('/admin/inventory/in/new', { mode: 'view' })).toBe('inventory:read');
    expect(requiredInventoryPermission('/admin/inventory/out/new')).toBe('inventory:out');
    expect(requiredInventoryPermission('/admin/inventory/stocktake/12')).toBe('inventory:stocktake');
    expect(requiredInventoryPermission('/admin/inventory/ledger')).toBe('inventory:read');
    expect(requiredInventoryPermission('/admin/product')).toBeNull();
    expect(requiredInventoryPermission('/admin/403')).toBeNull();
  });

  it('整数录入严格拒绝小数、空值、负数与超上限', () => {
    expect(parseIntegerInput('100', 1, 99999)).toBe(100);
    expect(parseIntegerInput('0', 1)).toBeNull();
    expect(parseIntegerInput('-5', 0)).toBeNull();
    expect(parseIntegerInput('1.5', 0)).toBeNull();
    expect(parseIntegerInput('', 0)).toBeNull();
    expect(parseIntegerInput('100000', 1, 99999)).toBeNull();
    expect(parseIntegerInput('0', 0)).toBe(0);
  });

  it('库存状态边界：0 为零库存，1–10 为低库存，大于 10 为有货', () => {
    expect(stockStatusMeta('in_stock').label).toBe('有货');
    expect(stockStatusMeta('low_stock').label).toBe('低库存');
    expect(stockStatusMeta('zero_stock').label).toBe('零库存');
    expect(stockStatusMeta('unknown').label).toBe('零库存');
  });

  it('带符号数量与千分位格式化符合台账及盘点口径', () => {
    expect(formatSignedQty(10)).toBe('+10');
    expect(formatSignedQty(-5)).toBe('−5');
    expect(formatSignedQty(0)).toBe('0');
    expect(formatSignedQty(null)).toBe('—');
    expect(formatQty(1284)).toBe('1,284');
  });

  it('幂等键与范围文案不伪造服务端单号', () => {
    expect(idemKeyLabel('in', null)).toContain('保存草稿后生成');
    expect(idemKeyLabel('out', 'CK20261219001')).toBe('out:CK20261219001');
    expect(scopeLabel('category', '针织衫')).toBe('分类 · 针织衫');
    expect(scopeLabel('sku', null, 3)).toContain('3');
  });

  it('409 超可用 details 正确映射为拦截行', () => {
    const rows = insufficientRowsFromError(
      { sku_id: 9, available: 8, requested: 30 },
      { 9: 'HP-HD-204-NVY-L' },
    );
    expect(rows).toEqual([
      { sku_id: 9, sku_label: 'HP-HD-204-NVY-L', available: 8, requested: 30 },
    ]);
    expect(insufficientRowsFromError({})).toEqual([]);
  });

  it('分类下拉去重：同名分类只保留首个且仅展示启用分类', () => {
    const cats = [
      { id: 1, name: '白酒', level: 1, parent_id: null, status: 1 },
      { id: 2, name: '白酒', level: 2, parent_id: 1, status: 1 },
      { id: 3, name: '白酒精选', level: 2, parent_id: 1, status: 1 },
      { id: 4, name: '停用分类', level: 1, parent_id: null, status: 0 },
    ] as CategoryAdminItem[];
    const options = categoryFilterOptions(cats);
    expect(options.map((o) => o.label)).toEqual(['白酒', '└ 白酒精选']);
    expect(options.map((o) => o.id)).toEqual([1, 3]);
    expect(options.map((o) => o.label)).not.toContain('停用分类');
    expect(new Set(options.map((o) => o.label.replace('└ ', ''))).size).toBe(options.length);
  });
});
