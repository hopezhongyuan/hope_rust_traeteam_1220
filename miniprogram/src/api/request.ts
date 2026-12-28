import { API_BASE_URL, REQUEST_TIMEOUT } from '../config';
import type { MpCategoryTreeResponse, MpProductDetail, MpProductListResponse, MpSort } from '../types';

export class MpApiError extends Error {
  statusCode: number;
  code: string;
  field?: string;
  details?: Record<string, unknown>;
  /** 429 等限流响应携带的 Retry-After 秒数（已从响应头解析并归一化）。 */
  retryAfterSec?: number;

  constructor(
    statusCode: number,
    code: string,
    message: string,
    field?: string,
    details?: Record<string, unknown>,
    retryAfterSec?: number,
  ) {
    super(message);
    this.name = 'MpApiError';
    this.statusCode = statusCode;
    this.code = code;
    this.field = field;
    this.details = details;
    this.retryAfterSec = retryAfterSec;
  }
}

export interface RequestResult<T> {
  statusCode: number;
  data: T;
  headers?: Record<string, string>;
}

function normalizeResponseHeaders(raw: unknown): Record<string, string> {
  const out: Record<string, string> = {};
  if (!raw || typeof raw !== 'object') return out;
  for (const [key, value] of Object.entries(raw as Record<string, unknown>)) {
    if (value === undefined || value === null) continue;
    out[key.toLowerCase()] = Array.isArray(value) ? value.join(', ') : String(value);
  }
  return out;
}

/** 解析 Retry-After（秒数或 HTTP 日期），限制在 0–300 秒，缺失或非法返回 undefined。 */
export function parseRetryAfterHeader(headers?: Record<string, string> | null): number | undefined {
  if (!headers) return undefined;
  let raw: string | undefined;
  for (const [key, value] of Object.entries(headers)) {
    if (key.toLowerCase() === 'retry-after') {
      raw = value;
      break;
    }
  }
  if (raw === undefined || raw === null) return undefined;
  const text = String(raw).trim();
  if (!text) return undefined;
  if (/^\d+$/.test(text)) {
    const n = Number.parseInt(text, 10);
    return Number.isFinite(n) ? Math.max(0, Math.min(300, n)) : undefined;
  }
  const ts = Date.parse(text);
  if (Number.isNaN(ts)) return undefined;
  return Math.max(0, Math.min(300, Math.ceil((ts - Date.now()) / 1000)));
}

/** 供浏览器预览适配层替换底层发送器；原生环境默认使用 wx.request。 */
export type HttpMethod = 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE';

export type RawRequest = <T = unknown>(params: {
  url: string;
  method: HttpMethod;
  data?: Record<string, unknown>;
  header?: Record<string, string>;
  timeout: number;
}) => Promise<RequestResult<T>>;

const defaultRawRequest: RawRequest = <T>({ url, method, data, header, timeout }: Parameters<RawRequest>[0]) =>
  new Promise<RequestResult<T>>((resolve, reject) => {
    wx.request({
      url,
      method: method as 'GET' | 'POST' | 'PUT' | 'DELETE',
      data,
      timeout,
      header: {
        Accept: 'application/json',
        ...(method !== 'GET' ? { 'Content-Type': 'application/json' } : {}),
        ...(header || {}),
      },
      success: (res) => resolve({
        statusCode: res.statusCode,
        data: res.data as T,
        headers: normalizeResponseHeaders(res.header),
      }),
      fail: () => reject(new MpApiError(0, 'NETWORK_ERROR', '网络异常，请检查网络连接后重试')),
    });
  });

let rawRequest: RawRequest = defaultRawRequest;

export function setRawRequest(fn: RawRequest | null): void {
  if (fn) rawRequest = fn;
  else rawRequest = defaultRawRequest;
}

/** 底层请求：query 拼入 URL，data 仅作非 GET 请求体，支持自定义请求头与 Bearer 令牌。 */
export async function rawApiRequest<T>(
  path: string,
  options: {
    method?: HttpMethod;
    query?: Record<string, string | number | boolean | undefined>;
    data?: Record<string, unknown>;
    token?: string;
  } = {},
): Promise<T> {
  const method = options.method || 'GET';
  const parts: string[] = [];
  for (const [key, value] of Object.entries(options.query || {})) {
    if (value !== undefined && value !== null && value !== '') {
      parts.push(`${encodeURIComponent(key)}=${encodeURIComponent(String(value))}`);
    }
  }
  const qs = parts.join('&');
  const base = API_BASE_URL.replace(/\/$/, '');
  const url = `${base}${path}${qs ? `?${qs}` : ''}`;
  const header: Record<string, string> = { Accept: 'application/json' };
  if (method !== 'GET') header['Content-Type'] = 'application/json';
  if (options.token) header.Authorization = `Bearer ${options.token}`;

  const res = await rawRequest<unknown>({
    url,
    method,
    data: method !== 'GET' ? options.data : undefined,
    header,
    timeout: REQUEST_TIMEOUT,
  });
  if (res.statusCode < 200 || res.statusCode >= 300) {
    const body = (res.data && typeof res.data === 'object' ? res.data : {}) as {
      code?: string;
      message?: string;
      field?: string | null;
      details?: Record<string, unknown>;
    };
    throw new MpApiError(
      res.statusCode,
      body.code || (res.statusCode === 0 ? 'NETWORK_ERROR' : `HTTP_${res.statusCode}`),
      body.message || (res.statusCode === 404 ? '资源不存在' : '请求失败，请稍后重试'),
      body.field || undefined,
      body.details,
      parseRetryAfterHeader(res.headers),
    );
  }
  return res.data as T;
}

export async function request<T>(
  path: string,
  query: Record<string, string | number | undefined> = {},
): Promise<T> {
  return rawApiRequest<T>(path, { method: 'GET', query });
}

export function fetchMpCategories(): Promise<MpCategoryTreeResponse> {
  return request<MpCategoryTreeResponse>('/mp/categories');
}

export function fetchMpProducts(params: {
  category_id?: number;
  keyword?: string;
  sort?: MpSort;
  page: number;
  page_size?: number;
}): Promise<MpProductListResponse> {
  const query: Record<string, string | number | undefined> = {
    page: params.page,
    page_size: params.page_size ?? 20,
    sort: params.sort || 'comprehensive',
  };
  if (params.category_id) query.category_id = params.category_id;
  if (params.keyword && params.keyword.trim()) query.keyword = params.keyword.trim();
  return request<MpProductListResponse>('/mp/products', query);
}

export function fetchMpProductDetail(id: number): Promise<MpProductDetail> {
  return request<MpProductDetail>(`/mp/products/${id}`);
}
