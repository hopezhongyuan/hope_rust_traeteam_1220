import { ApiClientError, apiRequest, type RequestOptions } from './client';
import { authHeaders } from '../stores/session';

export interface MetricDefinition {
  code: string;
  name: string;
  definition: string;
}

export interface RangeView {
  start: string;
  end: string;
  days: number;
}

export interface CacheView {
  hit: boolean;
  ttl_seconds: number;
  refreshed_at: string | null;
}

export interface FreshnessView {
  status: string;
  status_label: string;
  cache_mode: string;
  data_updated_to: string | null;
  data_updated_to_label: string | null;
  batch_no: string | null;
  batch_date: string | null;
  delayed: boolean;
  retry_count: number;
  delay_message: string | null;
  partial_missing: boolean;
  missing_dates: string[];
  missing_notice: string | null;
  archived: boolean;
  archived_dates: string[];
  cal_version: string;
  cal_versions: string[];
  legacy_cal_version: boolean;
  cache: CacheView;
  reconciliation_alerted: boolean;
  reconciliation_message: string | null;
  message: string | null;
}

export interface ReconciliationItem {
  metric: string;
  stat_value: number;
  live_value: number;
  diff_bps: number;
  exceeded: boolean;
}

export interface ReconciliationView {
  alerted: boolean;
  threshold_bps: number;
  max_diff_bps: number;
  stat_date: string | null;
  items: ReconciliationItem[];
  message: string | null;
}

export interface MetricCompare {
  current: number | null;
  previous: number | null;
  delta: number | null;
  change_rate_bps: number | null;
  change_pp_bps: number | null;
  direction: string | null;
}

export interface OverviewMetrics {
  gmv: number | null;
  paid_orders: number | null;
  avg_order_amount: number | null;
  refund_amount: number | null;
  refund_rate_bps: number | null;
  refund_orders: number | null;
  net_gmv: number | null;
  new_users: number | null;
  order_users: number | null;
  conversion_rate_bps: number | null;
  commission_l1: number | null;
  commission_l2: number | null;
  commission_total: number | null;
  commission_settled: number | null;
  commission_pending: number | null;
  commission_reversal: number | null;
}

export interface OverviewComparison {
  gmv: MetricCompare;
  paid_orders: MetricCompare;
  avg_order_amount: MetricCompare;
  net_gmv: MetricCompare;
  refund_amount: MetricCompare;
  refund_rate: MetricCompare;
  new_users: MetricCompare;
  conversion_rate: MetricCompare;
  commission_total: MetricCompare;
}

export interface TrendPoint {
  date: string;
  gmv: number | null;
  refund_amount: number | null;
  net_gmv: number | null;
  paid_orders: number | null;
  refund_orders: number | null;
  new_users: number | null;
  has_data: boolean;
  missing: boolean;
  archived: boolean;
  cal_version: string | null;
  batch_no: string | null;
}

export interface StockTurnoverView {
  available: boolean;
  period_days: number;
  start: string;
  end: string;
  out_qty: number;
  begin_stock: number;
  end_stock: number;
  avg_stock: number;
  turnover_ratio_bps: number | null;
  turnover_days_bps: number | null;
  label: string;
  source: string;
}

export interface ScopeFields {
  scope: string;
  scope_label: string;
  scope_locked: boolean;
  scope_category_ids: number[];
}

export interface OverviewResponse extends ScopeFields {
  range: RangeView;
  compare_range: RangeView | null;
  metrics: OverviewMetrics;
  comparison: OverviewComparison | null;
  trend: TrendPoint[];
  stock_turnover: StockTurnoverView;
  freshness: FreshnessView;
  reconciliation: ReconciliationView;
  empty: boolean;
  degraded: boolean;
  degradation_tip: string | null;
  cal_version: string;
  cal_versions: string[];
  legacy_cal_version: boolean;
  definitions: MetricDefinition[];
  generated_at: string;
}

export type AnalyticsSort = 'sales_amount' | 'sales_qty' | 'refund_rate';
export type SortOrder = 'desc' | 'asc';

export interface GoodsItem {
  goods_id: number;
  name: string;
  spu_code: string | null;
  category_id: number | null;
  category_name: string | null;
  sales_qty: number;
  sales_amount: number;
  refund_amount: number;
  refund_qty: number;
  refund_rate_bps: number | null;
  order_users: number;
  paid_orders: number;
  conversion_rate_bps: number | null;
  has_data: boolean;
  archived: boolean;
  cal_versions: string[];
}

export interface GoodsListResponse extends ScopeFields {
  range: RangeView;
  items: GoodsItem[];
  total: number;
  page: number;
  page_size: number;
  has_more: boolean;
  sort: AnalyticsSort;
  order: SortOrder;
  empty: boolean;
  freshness: FreshnessView;
  degraded: boolean;
  degradation_tip: string | null;
  definitions: MetricDefinition[];
  note: string;
}

export interface CategoryItem {
  category_id: number;
  name: string;
  level: number;
  parent_id: number | null;
  sub_category_count: number;
  goods_count: number;
  sales_qty: number;
  sales_amount: number;
  refund_amount: number;
  refund_qty: number;
  refund_rate_bps: number | null;
  order_users: number;
  paid_orders: number;
  conversion_rate_bps: number | null;
  has_data: boolean;
  archived: boolean;
  cal_versions: string[];
  scope_limited: boolean;
}

export interface CategoryListResponse extends ScopeFields {
  range: RangeView;
  level: number;
  parent_id: number | null;
  items: CategoryItem[];
  total: number;
  page: number;
  page_size: number;
  has_more: boolean;
  sort: AnalyticsSort;
  order: SortOrder;
  empty: boolean;
  freshness: FreshnessView;
  degraded: boolean;
  degradation_tip: string | null;
  definitions: MetricDefinition[];
  note: string;
}

export interface DistributorSummary {
  distributor_total: number;
  distributor_new: number;
  commission_l1: number;
  commission_l2: number;
  commission_total: number;
  settled_amount: number;
  pending_amount: number;
  pending_offset: number;
  reversal_amount: number;
  orders: number;
}

export interface DistributorTopItem {
  rank: number;
  distributor_id: number;
  name: string;
  phone_masked: string | null;
  dist_code: string | null;
  commission: number;
  orders: number;
  avg_order_amount: number | null;
  settled_amount: number;
  pending_amount: number;
  reversal_amount: number;
}

export interface DistributorItem {
  distributor_id: number;
  name: string;
  phone_masked: string | null;
  dist_code: string | null;
  levels: number[];
  commission: number;
  settled_amount: number;
  pending_amount: number;
  pending_offset: number;
  reversal_amount: number;
  orders: number;
  gmv: number;
  avg_order_amount: number | null;
  has_data: boolean;
  archived: boolean;
  cal_versions: string[];
}

export interface DistributorTrendPoint {
  date: string;
  commission_l1: number;
  commission_l2: number;
  commission_total: number;
  settled_amount: number;
  pending_amount: number;
  reversal_amount: number;
  has_data: boolean;
}

export interface DistributorListResponse extends ScopeFields {
  range: RangeView;
  summary: DistributorSummary;
  top: DistributorTopItem[];
  items: DistributorItem[];
  trend: DistributorTrendPoint[];
  total: number;
  page: number;
  page_size: number;
  has_more: boolean;
  empty: boolean;
  freshness: FreshnessView;
  degraded: boolean;
  degradation_tip: string | null;
  definitions: MetricDefinition[];
  note: string;
}

export interface UserSegment {
  segment: string;
  label: string;
  definition: string;
  paying_users: number;
  paid_orders: number;
  repeat_users: number;
  repeat_rate_bps: number | null;
  gmv: number;
  avg_order_amount: number | null;
}

export interface UserNewTrendPoint {
  date: string;
  new_users: number;
  has_data: boolean;
  archived: boolean;
}

export interface UserSummary {
  new_users: number;
  paying_users: number;
  new_customers: number;
  old_customers: number;
  repeat_users: number;
  repeat_rate_bps: number | null;
  paid_orders: number;
  gmv: number;
  avg_order_amount: number | null;
  new_orders: number;
  old_orders: number;
  new_gmv: number;
  old_gmv: number;
  new_avg_order_amount: number | null;
  old_avg_order_amount: number | null;
  new_gmv_ratio_bps: number | null;
  old_gmv_ratio_bps: number | null;
}

export interface UserAnalyticsResponse extends ScopeFields {
  range: RangeView;
  summary: UserSummary;
  composition: {
    by: string;
    new_gmv: number;
    old_gmv: number;
    new_ratio_bps: number | null;
    old_ratio_bps: number | null;
  };
  segments: UserSegment[];
  new_users_trend: UserNewTrendPoint[];
  freshness: FreshnessView;
  reconciliation_with_user_table: boolean;
  degraded: boolean;
  degradation_tip: string | null;
  definitions: MetricDefinition[];
  note: string;
}

export interface MetaResponse extends ScopeFields {
  range: RangeView;
  data_updated_to: string | null;
  data_updated_to_label: string | null;
  last_batch_no: string | null;
  last_batch_date: string | null;
  batch_status: string;
  batch_error: string | null;
  delayed: boolean;
  retry_count: number;
  status_label: string;
  delay_message: string | null;
  missing_dates: string[];
  partial_missing: boolean;
  archived_dates: string[];
  archive_cutoff_date: string;
  cal_version: string;
  cal_versions: string[];
  legacy_cal_version: boolean;
  cache: CacheView;
  reconciliation: ReconciliationView;
  retention: Record<string, number | string>;
  server_time: string;
  notes: string[];
  definitions: MetricDefinition[];
}

export type ExportDataScope = 'overview' | 'goods' | 'category' | 'distributor' | 'user';
export type ExportStatus = 'queued' | 'running' | 'success' | 'failed' | 'expired';

export interface ExportCreateRequest {
  data_scope: ExportDataScope;
  start: string;
  end: string;
  scope?: string;
  category_id?: number;
  keyword?: string;
  sort?: string;
  order?: string;
  idempotency_key?: string;
}

export interface ExportTaskView {
  id: number;
  task_no: string;
  user_id: number;
  user_name: string;
  data_scope: ExportDataScope;
  data_scope_label: string;
  scope_filter: Record<string, unknown>;
  range_start: string;
  range_end: string;
  status: ExportStatus;
  status_label: string;
  row_count: number;
  file_key: string | null;
  error_message: string | null;
  request_params: Record<string, unknown>;
  created_at: string;
  started_at: string | null;
  finished_at: string | null;
  expire_at: string | null;
  downloadable: boolean;
  expired: boolean;
  retryable: boolean;
  idempotent: boolean;
}

export interface ExportListResponse {
  items: ExportTaskView[];
  total: number;
  page: number;
  page_size: number;
  has_more: boolean;
  active_count: number;
  concurrency_limit: number;
  row_limit: number;
  file_ttl_days: number;
  download_url_ttl_seconds: number;
  counts: Record<string, number>;
}

export interface ExportUrlResponse {
  export_id: number;
  task_no: string;
  url: string;
  expires_at: string;
  expires_in_seconds: number;
  filename: string;
}

export interface RoleScopeView {
  role_id: number;
  role_code: string;
  role_name: string;
  data_scope: string;
  data_scope_label: string;
  category_ids: number[];
  locked: boolean;
  configured: boolean;
  updated_by: number | null;
  updated_at: string | null;
}

export interface RoleScopeListResponse {
  items: RoleScopeView[];
  notes: string[];
}

export interface RoleScopeUpdateResponse {
  role: RoleScopeView;
  changed: boolean;
  before_scope: string;
  before_category_ids: number[];
}

type QueryParams = Record<string, string | number | boolean | null | undefined>;
const get = <T>(path: string, query?: QueryParams, extra?: Partial<RequestOptions>) =>
  apiRequest<T>(path, { query, ...extra });

export const analyticsApi = {
  overview: (query: QueryParams, extra?: Partial<RequestOptions>) =>
    get<OverviewResponse>('/admin/analytics/overview', query, { requiredPermission: 'analytics:read', ...extra }),
  goods: (query: QueryParams, extra?: Partial<RequestOptions>) =>
    get<GoodsListResponse>('/admin/analytics/goods', query, { requiredPermission: 'analytics:read', ...extra }),
  category: (query: QueryParams, extra?: Partial<RequestOptions>) =>
    get<CategoryListResponse>('/admin/analytics/category', query, { requiredPermission: 'analytics:read', ...extra }),
  distributors: (query: QueryParams, extra?: Partial<RequestOptions>) =>
    get<DistributorListResponse>('/admin/analytics/distributors', query, { requiredPermission: 'analytics:read', ...extra }),
  users: (query: QueryParams, extra?: Partial<RequestOptions>) =>
    get<UserAnalyticsResponse>('/admin/analytics/users', query, { requiredPermission: 'analytics:read', ...extra }),
  meta: (query?: QueryParams, extra?: Partial<RequestOptions>) =>
    get<MetaResponse>('/admin/analytics/meta', query, { requiredPermission: 'analytics:read', ...extra }),
  scopes: (extra?: Partial<RequestOptions>) =>
    apiRequest<RoleScopeListResponse>('/admin/analytics/scopes', extra),
  updateRoleScope: (roleId: number, body: { data_scope: string; category_ids?: number[]; reason?: string }, extra?: Partial<RequestOptions>) =>
    apiRequest<RoleScopeUpdateResponse>(`/admin/analytics/roles/${roleId}/scope`, {
      method: 'PUT',
      body,
      requiredPermission: 'role:write',
      ...extra,
    }),
  createExport: (body: ExportCreateRequest, extra?: Partial<RequestOptions>) =>
    apiRequest<ExportTaskView>('/admin/analytics/exports', {
      method: 'POST',
      body,
      requiredPermission: 'analytics:export',
      skipForbiddenRedirect: true,
      ...extra,
    }),
  listExports: (query: QueryParams, extra?: Partial<RequestOptions>) =>
    get<ExportListResponse>('/admin/analytics/exports', query, {
      requiredPermission: 'analytics:export',
      skipForbiddenRedirect: true,
      ...extra,
    }),
  retryExport: (id: number, extra?: Partial<RequestOptions>) =>
    apiRequest<ExportTaskView>(`/admin/analytics/exports/${id}/retry`, {
      method: 'POST',
      requiredPermission: 'analytics:export',
      skipForbiddenRedirect: true,
      ...extra,
    }),
  exportUrl: (id: number, extra?: Partial<RequestOptions>) =>
    get<ExportUrlResponse>(`/admin/analytics/exports/${id}/url`, undefined, {
      requiredPermission: 'analytics:export',
      skipForbiddenRedirect: true,
      ...extra,
    }),
};

/** 使用 Bearer 会话令牌下载签名 CSV，避免直接打开链接丢失鉴权头。 */
export async function fetchExportDownload(urlPath: string): Promise<Blob> {
  const headers: Record<string, string> = { ...authHeaders() };
  let res: Response;
  try {
    res = await fetch(urlPath, { headers });
  } catch {
    throw new ApiClientError(0, { code: 'NETWORK_ERROR' }, '网络连接失败，请稍后重试下载');
  }
  if (!res.ok) {
    const text = await res.text();
    let payload: { code?: string; message?: string; field?: string; details?: Record<string, unknown> } = {};
    try {
      payload = JSON.parse(text);
    } catch {
      payload = { message: text };
    }
    throw new ApiClientError(res.status, payload, `下载失败（HTTP ${res.status}）`);
  }
  return res.blob();
}

export function saveBlobFile(blob: Blob, filename: string): void {
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement('a');
  anchor.href = url;
  anchor.download = filename;
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
