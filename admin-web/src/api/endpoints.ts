import { apiRequest, type RequestOptions } from './client';
import type {
  CategoryAdminItem,
  CategoryCreateRequest,
  CategoryListResponse,
  CategoryUpdateRequest,
  GenerateSkuCodesResponse,
  ProductAdminDetail,
  ProductAdminListItem,
  BatchOperationResponse,
  BatchScheduleRequest,
  ProductAdminListResponse,
  ProductCreateRequest,
  ProductUpdateRequest,
  PurchaseLimitView,
  ScheduleRequest,
  ScheduleState,
  InventoryBalanceListResponse,
  InventoryLedgerListResponse,
  StockInCreateRequest,
  StockInOrderDetail,
  StockInOrderListResponse,
  StockInUpdateRequest,
  StockOutCreateRequest,
  StockOutOrderDetail,
  StockOutOrderListResponse,
  StockOutUpdateRequest,
  StocktakeCreateRequest,
  StocktakeOrderDetail,
  StocktakeOrderListResponse,
  StocktakeSubmitRequest,
  StocktakeUpdateRequest,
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
  productPurchaseLimit: (id: number) =>
    apiRequest<PurchaseLimitView>(`/admin/products/${id}/purchase-limit`),
  updateProductPurchaseLimit: (id: number, purchaseLimit: number) =>
    apiRequest<PurchaseLimitView>(`/admin/products/${id}/purchase-limit`, opts('PUT', { purchase_limit: purchaseLimit })),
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

  // 25 商品批量上下架与批量定时（请求级 403/400 由调用方展示明确提示，不跳转 403 页）
  batchPublishProducts: (productIds: number[]) =>
    apiRequest<BatchOperationResponse>('/admin/products/batch/publish', {
      ...opts('POST', { product_ids: productIds }),
      requiredPermission: 'product:write',
      skipForbiddenRedirect: true,
    }),
  batchOffSaleProducts: (productIds: number[]) =>
    apiRequest<BatchOperationResponse>('/admin/products/batch/off-sale', {
      ...opts('POST', { product_ids: productIds }),
      requiredPermission: 'product:write',
      skipForbiddenRedirect: true,
    }),
  batchScheduleProducts: (body: BatchScheduleRequest) =>
    apiRequest<BatchOperationResponse>('/admin/products/batch/schedule', {
      ...opts('POST', body),
      requiredPermission: 'product:schedule',
      skipForbiddenRedirect: true,
    }),
  batchCancelScheduleProducts: (productIds: number[]) =>
    apiRequest<BatchOperationResponse>('/admin/products/batch/schedule', {
      ...opts('DELETE', { product_ids: productIds }),
      requiredPermission: 'product:schedule',
      skipForbiddenRedirect: true,
    }),

  // 08 库存后台：读接口 inventory:read，写接口按 in / out / stocktake 区分
  inventoryBalances: (query: Record<string, string | number | undefined>) =>
    apiRequest<InventoryBalanceListResponse>('/admin/inventory/balances', {
      query,
      requiredPermission: 'inventory:read',
    }),
  inventoryLedger: (query: Record<string, string | number | undefined>) =>
    apiRequest<InventoryLedgerListResponse>('/admin/inventory/ledger', {
      query,
      requiredPermission: 'inventory:read',
    }),

  stockInList: (query: Record<string, string | number | undefined>) =>
    apiRequest<StockInOrderListResponse>('/admin/inventory/in', {
      query,
      requiredPermission: 'inventory:read',
    }),
  stockInCreate: (body: StockInCreateRequest) =>
    apiRequest<StockInOrderDetail>('/admin/inventory/in', {
      ...opts('POST', body),
      requiredPermission: 'inventory:in',
    }),
  stockInDetail: (id: number) =>
    apiRequest<StockInOrderDetail>(`/admin/inventory/in/${id}`, {
      requiredPermission: 'inventory:read',
    }),
  stockInUpdate: (id: number, body: StockInUpdateRequest) =>
    apiRequest<StockInOrderDetail>(`/admin/inventory/in/${id}`, {
      ...opts('PATCH', body),
      requiredPermission: 'inventory:in',
    }),
  stockInDelete: (id: number) =>
    apiRequest<{ id: number; deleted: boolean }>(`/admin/inventory/in/${id}`, {
      ...opts('DELETE'),
      requiredPermission: 'inventory:in',
    }),
  stockInSubmit: (id: number) =>
    apiRequest<StockInOrderDetail>(`/admin/inventory/in/${id}/submit`, {
      method: 'POST',
      requiredPermission: 'inventory:in',
    }),

  stockOutList: (query: Record<string, string | number | undefined>) =>
    apiRequest<StockOutOrderListResponse>('/admin/inventory/out', {
      query,
      requiredPermission: 'inventory:read',
    }),
  stockOutCreate: (body: StockOutCreateRequest) =>
    apiRequest<StockOutOrderDetail>('/admin/inventory/out', {
      ...opts('POST', body),
      requiredPermission: 'inventory:out',
    }),
  stockOutDetail: (id: number) =>
    apiRequest<StockOutOrderDetail>(`/admin/inventory/out/${id}`, {
      requiredPermission: 'inventory:read',
    }),
  stockOutUpdate: (id: number, body: StockOutUpdateRequest) =>
    apiRequest<StockOutOrderDetail>(`/admin/inventory/out/${id}`, {
      ...opts('PATCH', body),
      requiredPermission: 'inventory:out',
    }),
  stockOutDelete: (id: number) =>
    apiRequest<{ id: number; deleted: boolean }>(`/admin/inventory/out/${id}`, {
      ...opts('DELETE'),
      requiredPermission: 'inventory:out',
    }),
  stockOutSubmit: (id: number) =>
    apiRequest<StockOutOrderDetail>(`/admin/inventory/out/${id}/submit`, {
      method: 'POST',
      requiredPermission: 'inventory:out',
    }),

  stocktakeList: (query: Record<string, string | number | undefined>) =>
    apiRequest<StocktakeOrderListResponse>('/admin/inventory/stocktake', {
      query,
      requiredPermission: 'inventory:read',
    }),
  stocktakeCreate: (body: StocktakeCreateRequest) =>
    apiRequest<StocktakeOrderDetail>('/admin/inventory/stocktake', {
      ...opts('POST', body),
      requiredPermission: 'inventory:stocktake',
    }),
  stocktakeDetail: (id: number) =>
    apiRequest<StocktakeOrderDetail>(`/admin/inventory/stocktake/${id}`, {
      requiredPermission: 'inventory:read',
    }),
  stocktakeUpdate: (id: number, body: StocktakeUpdateRequest) =>
    apiRequest<StocktakeOrderDetail>(`/admin/inventory/stocktake/${id}`, {
      ...opts('PATCH', body),
      requiredPermission: 'inventory:stocktake',
    }),
  stocktakeRecalculate: (id: number) =>
    apiRequest<StocktakeOrderDetail>(`/admin/inventory/stocktake/${id}/recalculate`, {
      method: 'POST',
      requiredPermission: 'inventory:stocktake',
    }),
  stocktakeSubmit: (id: number, body: StocktakeSubmitRequest = {}) =>
    apiRequest<StocktakeOrderDetail>(`/admin/inventory/stocktake/${id}/submit`, {
      ...opts('POST', body),
      requiredPermission: 'inventory:stocktake',
    }),
  stocktakeDelete: (id: number) =>
    apiRequest<{ id: number; deleted: boolean }>(`/admin/inventory/stocktake/${id}`, {
      ...opts('DELETE'),
      requiredPermission: 'inventory:stocktake',
    }),
};

export type { ProductAdminListItem };
