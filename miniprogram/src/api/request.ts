import { API_BASE_URL, REQUEST_TIMEOUT } from '../config';
import type { MpCategoryTreeResponse, MpProductDetail, MpProductListResponse, MpSort } from '../types';

export class MpApiError extends Error {
  statusCode: number;
  code: string;

  constructor(statusCode: number, code: string, message: string) {
    super(message);
    this.name = 'MpApiError';
    this.statusCode = statusCode;
    this.code = code;
  }
}

export interface RequestResult<T> {
  statusCode: number;
  data: T;
}

/** 供浏览器预览适配层替换底层发送器；原生环境默认使用 wx.request。 */
export type RawRequest = <T = unknown>(params: {
  url: string;
  method: 'GET' | 'POST';
  data?: Record<string, string | number | undefined>;
  timeout: number;
}) => Promise<RequestResult<T>>;

const defaultRawRequest: RawRequest = <T>({ url, method, data, timeout }: { url: string; method: 'GET' | 'POST'; data?: Record<string, string | number | undefined>; timeout: number }) =>
  new Promise<RequestResult<T>>((resolve, reject) => {
    wx.request({
      url,
      method,
      data,
      timeout,
      header: { Accept: 'application/json' },
      success: (res) => resolve({ statusCode: res.statusCode, data: res.data as T }),
      fail: () => reject(new MpApiError(0, 'NETWORK_ERROR', '网络异常，请检查网络连接后重试')),
    });
  });

let rawRequest: RawRequest = defaultRawRequest;

export function setRawRequest(fn: RawRequest | null): void {
  if (fn) rawRequest = fn;
}

export async function request<T>(
  path: string,
  query: Record<string, string | number | undefined> = {},
): Promise<T> {
  const url = `${API_BASE_URL.replace(/\/$/, '')}${path}`;
  const res = await rawRequest<unknown>({ url, method: 'GET', data: query, timeout: REQUEST_TIMEOUT });
  if (res.statusCode < 200 || res.statusCode >= 300) {
    const body = (res.data || {}) as { code?: string; message?: string };
    throw new MpApiError(
      res.statusCode,
      body.code || `HTTP_${res.statusCode}`,
      body.message || (res.statusCode === 404 ? '资源不存在' : '请求失败，请稍后重试'),
    );
  }
  return res.data as T;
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
