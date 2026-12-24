import { describe, expect, it } from 'vitest';
import {
  buildSkuInputs,
  cartesianCombos,
  cartesianCount,
  reconcileSkuDrafts,
  validateSkuRow,
} from '../sku';

describe('规格笛卡尔积与 SKU 草稿规则', () => {
  it('组合数计算：6×6×6=216 超上限，默认无规格生成 1 条默认 SKU', () => {
    const groups216 = [
      { name: '颜色', values: ['1', '2', '3', '4', '5', '6'] },
      { name: '尺码', values: ['1', '2', '3', '4', '5', '6'] },
      { name: '版型', values: ['1', '2', '3', '4', '5', '6'] },
    ];
    expect(cartesianCount(groups216)).toBe(216);
    expect(cartesianCount(groups216)).toBeGreaterThan(200);
    expect(cartesianCount([])).toBe(1);
    expect(cartesianCombos([])).toEqual([[]]);
    expect(reconcileSkuDrafts([], [])[0].specText).toBe('默认');
  });

  it('增减规格值时保留既有组合编码与价格，新组合编码价格为空', () => {
    const g1 = [
      { name: '颜色', values: ['云白'] },
      { name: '尺码', values: ['S', 'M'] },
    ];
    const initial = reconcileSkuDrafts(g1, []).map((r, i) => ({
      ...r,
      code: `SKU-TEST-00${i + 1}`,
      priceInput: '89.00',
    }));
    const g2 = [
      { name: '颜色', values: ['云白'] },
      { name: '尺码', values: ['M', 'L'] },
    ];
    const next = reconcileSkuDrafts(g2, initial);
    expect(next).toHaveLength(2);
    expect(next[0].values).toEqual(['云白', 'M']);
    expect(next[0].code).toBe('SKU-TEST-002');
    expect(next[1].code).toBe('');
    expect(next[1].priceInput).toBe('');
  });

  it('不同规格项含相同规格值文案时按位置（组顺序）匹配服务端 SKU，不串行', () => {
    const groups = [
      { name: '颜色', values: ['选项1', '值B'] },
      { name: '尺码', values: ['选项1', '值B'] },
    ];
    const prev = reconcileSkuDrafts(groups, []);
    const serverSkus = prev.map((row, i) => ({
      id: i + 100,
      code: `SKU-CODE-${i + 1}`,
      price_cents: 1000 + i,
      price_display: null,
      initial_stock: null,
      spec_text: row.specText,
      spec_value_ids: [],
      spec_values: row.values,
      available_stock: null,
      sold_out: null,
      validation_errors: [],
    })).reverse(); // 服务端返回顺序与本地顺序不同也应按组合正确对应

    const merged = reconcileSkuDrafts(groups, [], serverSkus);
    // 显式按每个服务端 spec_values 与本地 values 一一核对
    for (const srv of serverSkus) {
      const found = merged.find((m) => m.values.join('|') === srv.spec_values.join('|'));
      expect(found?.code).toBe(srv.code);
    }
  });

  it('编码重复与价格非法逐行提示；空价格在批量生成后提示', () => {
    const base = reconcileSkuDrafts([{ name: '颜色', values: ['A', 'B'] }], []);
    const rows = base.map((r) => ({ ...r, code: 'P1001-01', priceInput: '89.00' }));
    const e0 = validateSkuRow(rows[0], rows, { forPublish: false, showEmptyHints: false });
    expect(e0.code).toContain('重复');
    rows[1].code = '中文 编码';
    expect(validateSkuRow(rows[1], rows, { forPublish: false, showEmptyHints: false }).code).toBeTruthy();

    const emptyPrice = { ...rows[1], code: 'P1001-02', priceInput: '' };
    expect(validateSkuRow(emptyPrice, [rows[0], emptyPrice], { forPublish: false, showEmptyHints: true }).price).toBe('请填写价格');
  });

  it('初始库存仅在草稿未锁定时发送，已锁定行不重复提交', () => {
    const draftRows = reconcileSkuDrafts([{ name: '颜色', values: ['A'] }], []).map((r) => ({
      ...r,
      initialStockInput: '12',
      initialStockSaved: null,
    }));
    const res = buildSkuInputs(draftRows, { specsReadonly: false });
    expect(res.inputs[0].initial_stock).toBe(12);

    const lockedRows = [{ ...draftRows[0], initialStockSaved: 12, code: 'ABCD-1', priceInput: '10' }];
    const lockedRes = buildSkuInputs(lockedRows, { specsReadonly: false });
    expect('initial_stock' in lockedRes.inputs[0]).toBe(false);

    const clearedSavedPrice = [{ ...draftRows[0], priceSavedCents: 8900, priceInput: '', initialStockInput: '', code: 'ABCD-1' }];
    const blocked = buildSkuInputs(clearedSavedPrice, { specsReadonly: false });
    expect(blocked.blockers.length).toBeGreaterThan(0);
  });
});
