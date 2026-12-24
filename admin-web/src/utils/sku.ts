import type { SkuAdminDto, SkuInput, SpecGroupInput } from '../api/types';
import { centsToYuanInput, isValidBusinessCode, yuanToCents } from './format';

export interface SpecGroupDraft {
  key: string;
  name: string;
  values: string[];
}

export interface SkuDraft {
  key: string;
  values: string[];
  specText: string;
  id?: number;
  code: string;
  priceInput: string;
  initialStockInput: string;
  initialStockSaved: number | null;
  priceSavedCents: number | null;
  availableStock: number | null;
  soldOut: boolean | null;
}

export const MAX_SKU_COUNT = 200;
export const MAX_SPEC_GROUPS = 3;
export const MAX_SPEC_VALUES = 20;

export function comboKey(values: string[]): string {
  return values.join('\u001f');
}

export function cartesianCount(groups: Array<{ values: string[] }>): number {
  if (groups.length === 0) return 1;
  return groups.reduce((acc, g) => acc * g.values.length, 1);
}

export function cartesianCombos(groups: Array<{ values: string[] }>): string[][] {
  if (groups.length === 0) return [[]];
  let combos: string[][] = [[]];
  for (const group of groups) {
    const next: string[][] = [];
    for (const combo of combos) {
      for (const value of group.values) next.push([...combo, value]);
    }
    combos = next;
  }
  return combos;
}

export function buildSpecInputs(groups: SpecGroupDraft[]): SpecGroupInput[] {
  return groups
    .map((g) => ({ name: g.name.trim(), values: g.values.map((v) => v.trim()) }))
    .filter((g) => g.name || g.values.length > 0);
}

export function reconcileSkuDrafts(
  groups: Array<{ name: string; values: string[] }>,
  previous: SkuDraft[],
  serverSkus?: SkuAdminDto[],
): SkuDraft[] {
  const prevByKey = new Map(previous.map((row) => [comboKey(row.values), row]));
  const serverByCombo = new Map<string, SkuAdminDto>();
  for (const sku of serverSkus || []) {
    const key = comboKey(sku.spec_values || []);
    serverByCombo.set(key, sku);
  }

  return cartesianCombos(groups).map((values) => {
    const key = comboKey(values);
    const prev = prevByKey.get(key);
    const lookupKey = comboKey(values);
    const server = serverByCombo.get(lookupKey);
    const specText = values.length ? values.join(' / ') : '默认';
    if (prev) {
      return {
        ...prev,
        id: server?.id ?? prev.id,
        availableStock: server ? server.available_stock : prev.availableStock,
        soldOut: server ? server.sold_out : prev.soldOut,
      };
    }
    return {
      key,
      values,
      specText,
      id: server?.id,
      code: server?.code || '',
      priceInput: centsToYuanInput(server?.price_cents),
      priceSavedCents: server?.price_cents ?? null,
      initialStockInput:
        server?.initial_stock !== null && server?.initial_stock !== undefined
          ? String(server.initial_stock)
          : '',
      initialStockSaved: server?.initial_stock ?? null,
      availableStock: server?.available_stock ?? null,
      soldOut: server?.sold_out ?? null,
    };
  });
}

export interface SkuRowErrors {
  code?: string;
  price?: string;
  initialStock?: string;
}

export function validateSkuRow(
  row: SkuDraft,
  allRows: SkuDraft[],
  options: { forPublish: boolean; showEmptyHints: boolean },
): SkuRowErrors {
  const errs: SkuRowErrors = {};
  const code = row.code.trim();
  if (!code) {
    if (options.forPublish || options.showEmptyHints) errs.code = '编码未填写';
  } else if (!isValidBusinessCode(code)) {
    errs.code = '编码需为 4–32 位字母、数字、- 或 _';
  } else if (allRows.some((other) => other !== row && other.code.trim() === code)) {
    errs.code = '编码重复，请使用全局唯一编码';
  }

  const priceRaw = row.priceInput.trim();
  if (!priceRaw) {
    if (options.forPublish || options.showEmptyHints) errs.price = '请填写价格';
  } else if (yuanToCents(priceRaw) === null) {
    errs.price = '价格需为 ¥0.01–¥9,999,999.99';
  }

  const stockRaw = row.initialStockInput.trim();
  if (stockRaw !== '') {
    if (!/^\d{1,3}$/.test(stockRaw) || Number.parseInt(stockRaw, 10) > 999) {
      errs.initialStock = '初始库存需为 0–999 的整数';
    }
  }
  return errs;
}

export function buildSkuInputs(
  rows: SkuDraft[],
  options: { specsReadonly: boolean },
): { inputs: SkuInput[]; blockers: string[] } {
  const inputs: SkuInput[] = [];
  const blockers: string[] = [];
  for (const row of rows) {
    const item: SkuInput = {};
    if (row.id) item.id = row.id;
    if (row.values.length) item.spec_values = row.values;

    const code = row.code.trim();
    const priceRaw = row.priceInput.trim();
    if (!options.specsReadonly && code) item.code = code;
    else if (!code && row.id && !options.specsReadonly) {
      blockers.push(`SKU「${row.specText}」编码不支持清空为null，请填写新编码`);
    }
    const cents = priceRaw ? yuanToCents(priceRaw) : null;
    if (cents !== null) {
      item.price_cents = cents;
    } else if (priceRaw) {
      blockers.push(`SKU「${row.specText}」价格格式无效`);
    } else if (row.priceSavedCents !== null) {
      blockers.push(`SKU「${row.specText}」已有价格不支持清空，请输入新价格`);
    }

    const stockRaw = row.initialStockInput.trim();
    if (row.initialStockSaved === null && stockRaw !== '') {
      item.initial_stock = Number.parseInt(stockRaw, 10);
    }
    inputs.push(item);
  }
  return { inputs, blockers };
}
