import type { ApiErrorPayload } from './types';
import { authHeaders } from '../stores/session';

export class ApiClientError extends Error {
  status: number;
  code: string;
  field?: string | null;
  details?: ApiErrorPayload['details'];

  constructor(status: number, payload: Partial<ApiErrorPayload>, fallback: string) {
    super(payload.message || fallback);
    this.name = 'ApiClientError';
    this.status = status;
    this.code = payload.code || 'UNKNOWN_ERROR';
    this.field = payload.field;
    this.details = payload.details;
  }
}

type ForbiddenHandler = (err: ApiClientError, path: string, requiredPermission?: string) => void;
type UnauthorizedHandler = (err: ApiClientError, path: string) => void;
type PasswordChangeRequiredHandler = (err: ApiClientError) => void;

let forbiddenHandler: ForbiddenHandler | null = null;
let unauthorizedHandler: UnauthorizedHandler | null = null;
let passwordChangeRequiredHandler: PasswordChangeRequiredHandler | null = null;

export function onForbidden(handler: ForbiddenHandler | null): void {
  forbiddenHandler = handler;
}

export function onUnauthorized(handler: UnauthorizedHandler | null): void {
  unauthorizedHandler = handler;
}

export function onPasswordChangeRequired(handler: PasswordChangeRequiredHandler | null): void {
  passwordChangeRequiredHandler = handler;
}

export interface RequestOptions {
  method?: 'GET' | 'POST' | 'PATCH' | 'PUT' | 'DELETE';
  body?: unknown;
  query?: Record<string, string | number | boolean | null | undefined>;

  skipForbiddenRedirect?: boolean;
  skipAuthRedirect?: boolean;
  requiredPermission?: string;
}

function requestId(): string {
  try {
    return crypto.randomUUID().replace(/-/g, '');
  } catch {
    return `${Date.now().toString(16)}${Math.random().toString(16).slice(2, 10)}`;
  }
}

export function inferRequiredPermission(method: string, path: string): string | undefined {
  const m = method.toUpperCase();
  if (path === '/admin/settings/platform' || path.startsWith('/admin/settings/platform/')) return 'platform:read';
  if (path.startsWith('/admin/settings/')) return m === 'GET' ? undefined : 'role:write';
  if (path.includes('/schedule')) return 'product:schedule';
  if (path.startsWith('/admin/categories') || path.startsWith('/admin/products')) {
    return m === 'GET' ? undefined : 'product:write';
  }
  if (path.startsWith('/admin/inventory/in')) return m === 'GET' ? 'inventory:read' : 'inventory:in';
  if (path.startsWith('/admin/inventory/out')) return m === 'GET' ? 'inventory:read' : 'inventory:out';
  if (path.startsWith('/admin/inventory/stocktake')) return m === 'GET' ? 'inventory:read' : 'inventory:stocktake';
  if (path.startsWith('/admin/inventory/')) return 'inventory:read';
  if (path.startsWith('/admin/assets')) {
    if (m === 'GET') return 'asset:read';
    if (path.includes('upload') || path.includes('ticket')) return 'asset:upload';
    return 'asset:manage';
  }
  if (path.startsWith('/admin/tags')) {
    if (m === 'GET') return 'tag:read';
    if (path.includes('/members/')) return 'tag:assign';
    return 'tag:manage';
  }
  if (path === '/admin/users/tags/batch' || /^\/admin\/users\/\d+\/tags$/.test(path)) return 'tag:assign';
  if (path.startsWith('/admin/users')) return m === 'GET' ? 'user:read' : 'user:write';
  if (path.startsWith('/admin/after-sales/')) {
    if (m === 'GET') return 'order:read';
    if (path.endsWith('/reject')) return 'order:aftersale';
    return 'order:refund';
  }
  if (path.startsWith('/admin/after-sales')) return 'order:read';
  if (path.startsWith('/admin/orders/')) {
    if (m === 'GET') return 'order:read';
    if (path.endsWith('/ship') || path.endsWith('/shipment') || path.endsWith('/remark')) return 'order:ship';
    return 'order:refund';
  }
  if (path.startsWith('/admin/orders')) return 'order:read';
  if (path.startsWith('/admin/distribution/rules')) return m === 'GET' ? 'distribution:read' : 'distribution:config';
  if (path.startsWith('/admin/distribution/withdrawals/')) return m === 'GET' ? 'distribution:read' : 'distribution:withdraw';
  if (path.startsWith('/admin/distribution/distributors/') && m !== 'GET') return 'distribution:manage';
  if (path.startsWith('/admin/distribution')) return 'distribution:read';
  if (path.startsWith('/admin/pages')) {
    if (m === 'GET') return 'decoration:read';
    if (path.endsWith('/publish') || path.endsWith('/rollback') || path.endsWith('/offline')) return 'decoration:publish';
    return 'decoration:edit';
  }
  if (path.startsWith('/admin/nav')) {
    if (m === 'GET') return 'decoration:read';
    return path.endsWith('/publish') ? 'decoration:publish' : 'decoration:edit';
  }
  if (path.startsWith('/admin/theme')) return m === 'GET' ? 'decoration:read' : 'decoration:edit';
  if (path.startsWith('/admin/shop')) return m === 'GET' ? 'decoration:read' : 'shop:manage';
  if (path.startsWith('/admin/terms')) {
    if (m === 'GET' || path.endsWith('/consents')) return 'decoration:read';
    return 'shop:manage';
  }
  if (path.startsWith('/admin/marketing')) {
    if (m === 'GET') return 'marketing:read';
    if (path.includes('/community/')) return 'marketing:community';
    if (path.startsWith('/admin/marketing/coupons') || path.startsWith('/admin/marketing/coupon-grants')) return 'marketing:coupon';
    return 'marketing:config';
  }
  if (path.startsWith('/admin/analytics')) {
    if (path.includes('/roles/') && path.endsWith('/scope')) return 'role:write';
    if (path.startsWith('/admin/analytics/exports')) return 'analytics:export';
    return 'analytics:read';
  }
  return undefined;
}

export async function apiRequest<T>(path: string, options: RequestOptions = {}): Promise<T> {
  const params = new URLSearchParams();
  for (const [key, value] of Object.entries(options.query || {})) {
    if (value !== undefined && value !== null && value !== '') params.set(key, String(value));
  }
  // tag_ids 逗号分隔参数需保留字面逗号（后端 parse_tag_ids_param 按原始 raw_query 逗号切分，不做二次解码）
  const qs = params.toString().replace(/%2C/gi, ',');
  const url = `${path}${qs ? `?${qs}` : ''}`;
  const headers: Record<string, string> = { ...authHeaders(), 'x-request-id': requestId() };
  if (options.body !== undefined) headers['Content-Type'] = 'application/json';

  let res: Response;
  try {
    res = await fetch(url, {
      method: options.method || 'GET',
      headers,
      body: options.body !== undefined ? JSON.stringify(options.body) : undefined,
    });
  } catch {
    throw new ApiClientError(0, { code: 'NETWORK_ERROR' }, '网络连接失败，请确认后端服务已启动');
  }

  let data: unknown = null;
  const text = await res.text();
  if (text) {
    try {
      data = JSON.parse(text);
    } catch {
      data = { message: text };
    }
  }
  if (!res.ok) {
    const payload = (data || {}) as ApiErrorPayload;
    const err = new ApiClientError(res.status, payload, `请求失败（HTTP ${res.status}）`);
    if (res.status === 401) {
      if (!options.skipAuthRedirect && unauthorizedHandler) {
        unauthorizedHandler(err, path);
      }
    } else if (res.status === 403) {
      if (err.code === 'PASSWORD_CHANGE_REQUIRED') {
        passwordChangeRequiredHandler?.(err);
      } else if (!options.skipForbiddenRedirect && !path.startsWith('/admin/auth/') && forbiddenHandler) {
        forbiddenHandler(err, path, options.requiredPermission || inferRequiredPermission(options.method || 'GET', path));
      }
    }
    throw err;
  }
  return data as T;
}
