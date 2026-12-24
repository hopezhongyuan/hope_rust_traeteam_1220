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
let forbiddenHandler: ForbiddenHandler | null = null;

export function onForbidden(handler: ForbiddenHandler | null): void {
  forbiddenHandler = handler;
}

export interface RequestOptions {
  method?: 'GET' | 'POST' | 'PATCH' | 'DELETE';
  body?: unknown;
  query?: Record<string, string | number | boolean | null | undefined>;
  skipForbiddenRedirect?: boolean;
  requiredPermission?: string;
}

export async function apiRequest<T>(path: string, options: RequestOptions = {}): Promise<T> {
  const params = new URLSearchParams();
  for (const [key, value] of Object.entries(options.query || {})) {
    if (value !== undefined && value !== null && value !== '') params.set(key, String(value));
  }
  const qs = params.toString();
  const url = `${path}${qs ? `?${qs}` : ''}`;
  const headers: Record<string, string> = { ...authHeaders() };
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
    if (res.status === 403 && !options.skipForbiddenRedirect && forbiddenHandler) {
      forbiddenHandler(err, path, options.requiredPermission);
    }
    throw err;
  }
  return data as T;
}
