import type { CategoryAdminItem } from '../api/types';
import { formatBeijingDateTime, formatBeijingMinute } from './format';

/** 分类管理页表格列（需求 4：列宽按内容分配、无空列占位；总宽 1144 内容区）。 */
export interface CategoryTableColumn {
  key: 'sort' | 'name' | 'productCount' | 'status' | 'updatedAt' | 'actions';
  label: string;
  width: number | null;
}

export const CATEGORY_TABLE_COLUMNS: readonly CategoryTableColumn[] = [
  { key: 'sort', label: '排序', width: 96 },
  { key: 'name', label: '分类名称 / 分类图', width: null },
  { key: 'productCount', label: '商品数', width: 84 },
  { key: 'status', label: '状态', width: 72 },
  { key: 'updatedAt', label: '更新时间', width: 148 },
  { key: 'actions', label: '操作', width: 176 },
];

export const CATEGORY_ROW_HEIGHT_PX = 46;

export interface CategoryRowView {
  name: string;
  isLevel1: boolean;
  showLevelTag: boolean;
  showPlaceholderTag: boolean;
  productCount: number;
  updatedText: string;
  updatedTitle: string;
}

function childrenOf(items: CategoryAdminItem[], parentId: number): CategoryAdminItem[] {
  return items.filter((c) => c.parent_id === parentId);
}

/**
 * 分类行展示字段（需求 4）：
 * 仅保留单行名称/标签、商品数、分钟级更新时间；不返回分类编号、二级数量、父级名称等第二行小字。
 */
export function categoryRowView(item: CategoryAdminItem, items: CategoryAdminItem[]): CategoryRowView {
  const productCount = item.level === 1
    ? item.product_count + childrenOf(items, item.id).reduce((sum, c) => sum + c.product_count, 0)
    : item.product_count;
  return {
    name: item.name,
    isLevel1: item.level === 1,
    showLevelTag: item.level === 1,
    showPlaceholderTag: Boolean(item.image_placeholder && !item.image_url),
    productCount,
    updatedText: formatBeijingMinute(item.updated_at),
    updatedTitle: formatBeijingDateTime(item.updated_at),
  };
}
