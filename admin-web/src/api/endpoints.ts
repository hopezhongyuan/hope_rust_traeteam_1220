import { apiRequest, type RequestOptions } from './client';
import type {
  CategoryAdminItem,
  CategoryCreateRequest,
  CategoryListResponse,
  CategoryUpdateRequest,
  GenerateSkuCodesResponse,
  ProductAdminDetail,
  ProductAdminListItem,
  ProductAdminListResponse,
  ProductCreateRequest,
  ProductUpdateRequest,
  ScheduleRequest,
  ScheduleState,
} from './types';

const opts = (method: string, body?: unknown, extra?: Partial<RequestOptions>): RequestOptions => ({
  method: method as RequestOptions['method'],
  body,
  ...extra,
});

export const api = {
  categories: () => apiRequest<CategoryListResponse>('/admin/categories'),
  createCategory: (body: CategoryCreateRequest) =>
    apiRequest<CategoryAdminItem>('/admin/categories', opts('POST', body)),
  updateCategory: (id: number, body: CategoryUpdateRequest) =>
    apiRequest<CategoryAdminItem>(`/admin/categories/${id}`, opts('PATCH', body)),
  moveCategory: (id: number, direction: 'up' | 'down') =>
    apiRequest<CategoryListResponse>(`/admin/categories/${id}/move`, opts('POST', { direction })),
  deleteCategory: (id: number) =>
    apiRequest<{ id: number; deleted: boolean }>(`/admin/categories/${id}`, opts('DELETE')),

  products: (query: Record<string, string | number | boolean | undefined>) =>
    apiRequest<ProductAdminListResponse>('/admin/products', { query }),
  productDetail: (id: number) => apiRequest<ProductAdminDetail>(`/admin/products/${id}`),
  createProduct: (body: ProductCreateRequest) =>
    apiRequest<ProductAdminDetail>('/admin/products', opts('POST', body)),
  updateProduct: (id: number, body: ProductUpdateRequest) =>
    apiRequest<ProductAdminDetail>(`/admin/products/${id}`, opts('PATCH', body)),
  deleteProduct: (id: number) =>
    apiRequest<{ id: number; deleted: boolean }>(`/admin/products/${id}`, opts('DELETE')),
  publishProduct: (id: number) =>
    apiRequest<ProductAdminDetail>(`/admin/products/${id}/publish`, opts('POST')),
  offSaleProduct: (id: number) =>
    apiRequest<ProductAdminDetail>(`/admin/products/${id}/off-sale`, opts('POST')),
  generateSpuCode: () =>
    apiRequest<{ spu_code: string }>('/admin/products/spu-code/generate', opts('POST')),
  generateSkuCodes: (id: number) =>
    apiRequest<GenerateSkuCodesResponse>(
      `/admin/products/${id}/skus/generate-codes`,
      opts('POST'),
    ),
  setSchedule: (id: number, body: ScheduleRequest) =>
    apiRequest<ScheduleState>(`/admin/products/${id}/schedule`, opts('POST', body)),
  cancelSchedule: (id: number) =>
    apiRequest<ScheduleState>(`/admin/products/${id}/schedule`, opts('DELETE')),
};

export type { ProductAdminListItem };
