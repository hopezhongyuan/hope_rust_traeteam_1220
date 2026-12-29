import type { BatchOperationItem, BatchOperationResponse, ProductAdminListItem } from '../api/types';
import { ApiClientError } from '../api/client';
import { formatFullTime, formatBeijingDateTime } from './format';

export const BATCH_PRODUCT_LIMIT = 100;
export const SCHEDULE_MIN_LEAD_MS = 5 * 60_000;

export type BatchActionKey = 'publish' | 'off_sale' | 'schedule' | 'cancel_schedule';

export interface BatchPermissionState {
  canWrite: boolean;
  canSchedule: boolean;
}

/** 按权限码决定批量操作条展示哪些动作：缺 product:write 隐藏上下架，缺 product:schedule 隐藏定时与取消定时。 */
export function visibleBatchActions(perm: BatchPermissionState): BatchActionKey[] {
  const actions: BatchActionKey[] = [];
  if (perm.canWrite) actions.push('publish', 'off_sale');
  if (perm.canSchedule) actions.push('schedule', 'cancel_schedule');
  return actions;
}

export interface BatchSelectionCheck {
  ok: boolean;
  error: string;
  ids: number[];
}

/** 批量选择前端拦截：空选不可提交；去重后超过 100 个提示并阻止提交。 */
export function checkBatchSelection(rawIds: number[]): BatchSelectionCheck {
  const ids = Array.from(new Set(rawIds));
  if (ids.length === 0) {
    return { ok: false, error: '请先选择要操作的商品', ids };
  }
  if (ids.length > BATCH_PRODUCT_LIMIT) {
    return {
      ok: false,
      error: `一次最多操作 ${BATCH_PRODUCT_LIMIT} 个商品（当前已选 ${ids.length} 个），请减少选择后重试`,
      ids,
    };
  }
  return { ok: true, error: '', ids };
}

export interface BatchScheduleTimeCheck {
  ok: boolean;
  error: string;
}

/** 批量定时时间前端校验：必须为合法时间且晚于当前时间 5 分钟以上。 */
export function checkBatchScheduleTime(iso: string | null | undefined, nowMs: number = Date.now()): BatchScheduleTimeCheck {
  if (!iso) return { ok: false, error: '请选择有效的执行时间' };
  const ts = Date.parse(iso);
  if (Number.isNaN(ts)) return { ok: false, error: '请选择有效的执行时间' };
  if (ts <= nowMs + SCHEDULE_MIN_LEAD_MS) {
    return { ok: false, error: '定时时间需晚于当前时间 5 分钟以上' };
  }
  return { ok: true, error: '' };
}

export const BATCH_ERROR_CODE_LABELS: Record<string, string> = {
  PRODUCT_NOT_FOUND: '商品不存在',
  PRODUCT_ALREADY_ON_SALE: '商品已上架',
  PRODUCT_NOT_ON_SALE: '商品未上架',
  PUBLISH_VALIDATION_FAILED: '上架校验未通过',
  SCHEDULE_ACTION_NOT_ALLOWED: '当前状态不允许该定时操作',
  SCHEDULE_TIME_TOO_SOON: '定时时间需晚于当前时间 5 分钟以上',
  BATCH_LIMIT: '一次最多操作 100 个商品',
  VALIDATION_ERROR: '请求参数不合法',
  FORBIDDEN: '无权限执行该操作',
  UNAUTHORIZED: '登录状态已失效，请重新登录',
  NETWORK_ERROR: '网络连接失败，请确认后端服务已启动',
};

export function batchActionLabel(action: string): string {
  if (action === 'publish') return '批量上架';
  if (action === 'off_sale') return '批量下架';
  if (action === 'on_sale') return '批量定时上架';
  if (action === 'cancel') return '批量取消定时';
  return '批量操作';
}

export function batchResponseLabel(action: string, scheduledAt?: string | null): string {
  if (action === 'off_sale' && scheduledAt) return '批量定时下架';
  return batchActionLabel(action);
}

/** 复用后端 code/message 的中文口径；message 优先，code 补充中文兜底。 */
export function batchFailureReason(item: Pick<BatchOperationItem, 'code' | 'message'>): string {
  const message = (item.message || '').trim();
  const code = (item.code || '').trim();
  if (message && code) return `${message}（${code}）`;
  if (message) return message;
  if (code) return BATCH_ERROR_CODE_LABELS[code] || code;
  return '操作失败（未返回原因）';
}

export interface BatchResultItemView {
  product_id: number;
  product_name: string;
  success: boolean;
  reason: string;
}

export interface BatchResultView {
  action: string;
  label: string;
  total: number;
  success_count: number;
  failure_count: number;
  scheduled_at: string | null;
  items: BatchResultItemView[];
}

export function buildBatchResultView(
  response: BatchOperationResponse,
  names: Record<number, string> | Map<number, string>,
  scheduledAt?: string | null,
): BatchResultView {
  const lookup = names instanceof Map
    ? names
    : new Map(Object.entries(names).map(([key, value]) => [Number(key), value]));
  const items: BatchResultItemView[] = (response.items || []).map((item) => ({
    product_id: item.product_id,
    product_name: lookup.get(item.product_id) || `商品 #${item.product_id}`,
    success: item.success,
    reason: item.success ? '' : batchFailureReason(item),
  }));
  const successCount = typeof response.success_count === 'number'
    ? response.success_count
    : items.filter((item) => item.success).length;
  const total = typeof response.total === 'number' ? response.total : items.length;
  const failureCount = typeof response.failure_count === 'number'
    ? response.failure_count
    : Math.max(0, total - successCount);
  const at = response.scheduled_at ?? scheduledAt ?? null;
  return {
    action: response.action,
    label: batchResponseLabel(response.action, at),
    total,
    success_count: successCount,
    failure_count: failureCount,
    scheduled_at: at,
    items,
  };
}

export function batchResultSummary(
  view: Pick<BatchResultView, 'action' | 'label' | 'total' | 'success_count' | 'failure_count' | 'scheduled_at'>,
): string {
  const prefix = view.action === 'cancel'
    ? '批量取消定时完成'
    : view.scheduled_at
      ? `${view.label}已设置`
      : `${view.label}完成`;
  const counts = `共 ${view.total} 个，成功 ${view.success_count} 个，失败 ${view.failure_count} 个`;
  return view.scheduled_at
    ? `${prefix}：${counts}；执行时间 ${formatFullTime(view.scheduled_at)}`
    : `${prefix}：${counts}`;
}

/** 列表「定时状态」文案：显示动作与执行时间，无挂起任务返回空串。 */
export function scheduleStatusLabel(
  item: Pick<ProductAdminListItem, 'scheduled_action' | 'scheduled_at'>,
): string {
  if (!item.scheduled_action || !item.scheduled_at) return '';
  const verb = item.scheduled_action === 'on_sale'
    ? '定时上架'
    : item.scheduled_action === 'off_sale'
      ? '定时下架'
      : '定时';
  return `${verb} ${formatBeijingDateTime(item.scheduled_at)}`;
}

/** 请求级错误文案：403 明确提示缺失权限码，BATCH_LIMIT 明确提示上限。 */
export function formatBatchRequestError(
  err: unknown,
  permission: 'product:write' | 'product:schedule',
): string {
  if (err instanceof ApiClientError) {
    if (err.status === 403) {
      const code = err.code || 'FORBIDDEN';
      const reason = err.message || '无权限执行该操作';
      return `无权限执行该操作（403 ${code}）：${reason}。请联系超管为当前角色授予 ${permission} 权限。`;
    }
    if (err.code === 'BATCH_LIMIT') {
      const limit = typeof err.details?.limit === 'number' ? err.details.limit : BATCH_PRODUCT_LIMIT;
      const count = typeof err.details?.count === 'number' ? err.details.count : null;
      return count
        ? `一次最多操作 ${limit} 个商品（当前提交 ${count} 个），整批未处理`
        : `一次最多操作 ${limit} 个商品，整批未处理`;
    }
    const message = err.message || '操作失败';
    return err.code ? `${message}（${err.code}）` : message;
  }
  return err instanceof Error && err.message ? err.message : '操作失败，请重试';
}
