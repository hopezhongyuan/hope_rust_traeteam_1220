import { API_BASE_URL, REQUEST_TIMEOUT } from '../config';
import type { MpCategoryTreeResponse, MpProductDetail, MpProductListResponse, MpSort } from '../types';

export class MpApiError extends Error {
  statusCode: number;
  code: string;
  field?: string;
  details?: Record<string, unknown>;

  constructor(
    statusCode: number,
    code: string,
    message: string,
    field?: string,
    details?: Record<string, unknown>,
  ) {
    super(message);
    this.name = 'MpApiError';
    this.statusCode = statusCode;
    this.code = code;
    this.field = field;
    this.details = details;
  }
}

export interface RequestResult<T> {
  statusCode: number;
  data: T;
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
      success: (res) => resolve({ statusCode: res.statusCode, data: res.data as T }),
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
