/** 商品列表表头列定义（需求 5：删除复制编号/编号列，仅表头复选框 + title 提示，宽度重分配给商品名与价格）。 */
export interface ProductListColumn {
  key: string;
  label: string;
  width: number;
  title?: string;
}

export const PRODUCT_TABLE_COLUMNS: readonly ProductListColumn[] = [
  { key: 'select', label: '', width: 36, title: '全选本页' },
  { key: 'product', label: '商品', width: 210 },
  { key: 'category', label: '分类', width: 88 },
  { key: 'price', label: '价格', width: 136 },
  { key: 'skuCount', label: 'SKU 数', width: 64 },
  { key: 'stock', label: '库存', width: 62 },
  { key: 'purchaseLimit', label: '每人限购', width: 74 },
  { key: 'status', label: '状态', width: 84 },
  { key: 'schedule', label: '定时状态', width: 100 },
  { key: 'updatedAt', label: '更新时间', width: 142 },
  { key: 'actions', label: '操作', width: 144 },
];

export const PRODUCT_TABLE_MIN_WIDTH = 1140;
export const PRODUCT_TABLE_FREEZE_FIRST_COL_WIDTH = 36;

export function productTableTotalWidth(columns: readonly ProductListColumn[] = PRODUCT_TABLE_COLUMNS): number {
  return columns.reduce((sum, col) => sum + col.width, 0);
}
