export const INVENTORY_READ = 'inventory:read';
export const INVENTORY_IN = 'inventory:in';
export const INVENTORY_OUT = 'inventory:out';
export const INVENTORY_STOCKTAKE = 'inventory:stocktake';
export const MAX_LINE_QTY = 99_999;
export const MAX_STOCKTAKE_SKUS = 50;

export function isInventoryPath(path: string): boolean {
  return path === '/admin/inventory' || path.startsWith('/admin/inventory/');
}

export function requiredInventoryPermission(
  path: string,
  query: Record<string, string> = {},
): string | null {
  if (!isInventoryPath(path)) return null;
  if (path === '/admin/inventory/in/new') {
    return query.mode === 'view' ? INVENTORY_READ : INVENTORY_IN;
  }
  if (path === '/admin/inventory/out/new') {
    return query.mode === 'view' ? INVENTORY_READ : INVENTORY_OUT;
  }
  if (path.startsWith('/admin/inventory/stocktake/')) {
    return query.mode === 'view' ? INVENTORY_READ : INVENTORY_STOCKTAKE;
  }
  return INVENTORY_READ;
}

export function formatQty(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) return '—';
  return Math.trunc(value).toLocaleString('en-US');
}

export function formatSignedQty(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) return '—';
  const n = Math.trunc(value);
  if (n > 0) return `+${formatQty(n)}`;
  if (n < 0) return `−${formatQty(Math.abs(n))}`;
  return '0';
}

export function parseIntegerInput(
  raw: string,
  min: number,
  max = Number.MAX_SAFE_INTEGER,
): number | null {
  const trimmed = raw.trim();
  if (!/^-?\d+$/.test(trimmed)) return null;
  const value = Number.parseInt(trimmed, 10);
  if (!Number.isSafeInteger(value) || value < min || value > max) return null;
  return value;
}

export function stockStatusMeta(status: string): { label: string; chip: string } {
  if (status === 'in_stock') return { label: '有货', chip: 'chip-green' };
  if (status === 'low_stock') return { label: '低库存', chip: 'chip-amber' };
  return { label: '零库存', chip: 'chip-gray' };
}

export function docStatusMeta(status: string): { label: string; cls: string } {
  return status === 'submitted'
    ? { label: '已提交', cls: 'done' }
    : { label: '草稿', cls: 'draft' };
}

export function bizTypeMeta(type: string): { label: string; chip: string } {
  switch (type) {
    case 'in':
      return { label: '入库', chip: 'chip-blue' };
    case 'initial':
      return { label: '初始入库', chip: 'chip-green' };
    case 'out':
      return { label: '出库', chip: 'chip-red' };
    case 'gain':
      return { label: '盘盈', chip: 'chip-green' };
    case 'loss':
      return { label: '盘亏', chip: 'chip-red' };
    case 'lock':
      return { label: '锁定', chip: 'chip-amber' };
    case 'unlock':
      return { label: '释放', chip: 'chip-gray' };
    case 'deduct':
      return { label: '扣减', chip: 'chip-gray' };
    default:
      return { label: type, chip: 'chip-gray' };
  }
}

export function outReasonLabel(reason: string): string {
  switch (reason) {
    case 'other':
      return '其他出库';
    case 'sample':
      return '样品';
    case 'damage':
      return '报损';
    case 'internal_use':
      return '内部领用';
    default:
      return reason || '—';
  }
}

export function scopeLabel(scope: string, categoryName?: string | null, itemCount?: number): string {
  if (scope === 'all') return '全盘';
  if (scope === 'category') return categoryName ? `分类 · ${categoryName}` : '按分类';
  if (scope === 'sku') {
    return itemCount !== undefined ? `指定 SKU · ${formatQty(itemCount)} 个` : '按 SKU 抽盘';
  }
  return scope || '—';
}

export function sourceTypeLabel(source: string): string {
  return source === 'initial' ? '初始入库' : source === 'manual' ? '手工入库' : source || '—';
}

export function idemKeyLabel(kind: 'in' | 'out', docNo?: string | null): string {
  return docNo ? `${kind}:${docNo}` : `${kind}:保存草稿后生成`;
}

export function creatorLabel(
  createdBy: number | null | undefined,
  currentId?: number,
  currentName?: string,
): string {
  if (createdBy === null || createdBy === undefined || createdBy === 0) return 'system';
  if (currentId === createdBy && currentName) return currentName;
  return `操作员 #${createdBy}`;
}

export interface OverLineInfo {
  sku_id: number;
  sku_label: string;
  available: number;
  requested: number;
}

export interface SnapshotDiffInfo {
  sku_id: number;
  sku_label: string;
  snapshot_qty: number;
  current_on_hand: number;
  actual_qty: number | null;
}

export function insufficientRowsFromError(
  details: unknown,
  labels: Record<number, string> = {},
): OverLineInfo[] {
  const d = details as { sku_id?: unknown; available?: unknown; requested?: unknown } | null;
  if (d && typeof d.sku_id === 'number' && typeof d.available === 'number' && typeof d.requested === 'number') {
    return [
      {
        sku_id: d.sku_id,
        sku_label: labels[d.sku_id] || `SKU #${d.sku_id}`,
        available: d.available,
        requested: d.requested,
      },
    ];
  }
  return [];
}
