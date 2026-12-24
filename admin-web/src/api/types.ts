export interface ImageInput {
  asset_id?: number | null;
  url?: string | null;
  width?: number | null;
  height?: number | null;
  size_bytes?: number | null;
  mime?: string | null;
}

export interface CategoryCreateRequest {
  parent_id?: number | null;
  name: string;
  sort_no?: number;
  status?: number;
  image?: ImageInput;
}

export interface CategoryUpdateRequest {
  name?: string;
  sort_no?: number;
  status?: number;
  image?: ImageInput;
}

export interface CategoryAdminItem {
  id: number;
  parent_id: number | null;
  level: number;
  name: string;
  sort_no: number;
  status: number;
  image_url: string | null;
  image_asset_id: number | null;
  image_placeholder: boolean;
  product_count: number;
  created_at: string;
  created_by: number;
  updated_at: string;
  updated_by: number;
}

export interface CategoryListResponse {
  items: CategoryAdminItem[];
}

export interface SpecGroupInput {
  name: string;
  values: string[];
}

export interface SkuInput {
  id?: number | null;
  code?: string | null;
  price_cents?: number | null;
  initial_stock?: number | null;
  spec_values?: string[] | null;
}

export interface ProductCreateRequest {
  name: string;
  spu_code?: string | null;
  category_id?: number | null;
  main_image?: ImageInput | null;
  images?: ImageInput[];
  detail_html?: string | null;
  exclude_member_discount?: boolean;
  spec_groups?: SpecGroupInput[];
  skus?: SkuInput[];
}

export interface ProductUpdateRequest {
  version?: number;
  name?: string;
  spu_code?: string | null;
  category_id?: number | null;
  main_image?: ImageInput | null;
  images?: ImageInput[];
  detail_html?: string | null;
  exclude_member_discount?: boolean;
  spec_groups?: SpecGroupInput[];
  skus?: SkuInput[];
}

export interface SpecValueDto {
  id: number;
  value: string;
  sort_no: number;
  sold_out: boolean | null;
}

export interface SpecGroupDto {
  id: number;
  name: string;
  sort_no: number;
  values: SpecValueDto[];
}

export interface SkuAdminDto {
  id: number;
  code: string | null;
  price_cents: number | null;
  price_display: string | null;
  initial_stock: number | null;
  spec_text: string;
  spec_value_ids: number[];
  spec_values: string[];
  available_stock: number | null;
  sold_out: boolean | null;
  validation_errors: string[];
}

export interface ProductAdminListItem {
  id: number;
  spu_code: string | null;
  name: string;
  category_id: number | null;
  category_name: string | null;
  status: string;
  main_image_url: string | null;
  main_image_asset_id: number | null;
  exclude_member_discount: boolean;
  price_min_cents: number | null;
  price_max_cents: number | null;
  price_display: string | null;
  sku_count: number;
  stock_total: number | null;
  inventory_connected: boolean;
  sold_out: boolean | null;
  scheduled_action: string | null;
  scheduled_at: string | null;
  schedule_failed: boolean;
  schedule_fail_reason: string | null;
  published_at: string | null;
  off_shelf_at: string | null;
  version: number;
  deleted_at: string | null;
  created_at: string;
  created_by: number;
  updated_at: string;
  updated_by: number;
}

export interface ProductAdminDetail extends ProductAdminListItem {
  detail_html: string;
  image_urls: string[];
  image_asset_ids: number[];
  spu_code_readonly: boolean;
  specs_readonly: boolean;
  spec_groups: SpecGroupDto[];
  skus: SkuAdminDto[];
}

export interface ProductAdminListResponse {
  items: ProductAdminListItem[];
  page: number;
  page_size: number;
  total: number;
  has_more: boolean;
}

export interface GenerateSkuCodesResponse {
  items: SkuAdminDto[];
}

export interface ScheduleRequest {
  action: 'on_sale' | 'off_sale';
  scheduled_at: string;
}

export interface ScheduleState {
  product_id: number;
  scheduled_action: string | null;
  scheduled_at: string | null;
  schedule_failed: boolean;
  schedule_fail_reason: string | null;
}

export interface ApiErrorPayload {
  code: string;
  message: string;
  field?: string | null;
  details?: {
    errors?: string[];
    sku_errors?: Array<{ sku_id: number; spec_text: string; errors: string[] }>;
    sku_id?: number;
    available?: number;
    requested?: number;
    actual_qty?: number;
    locked?: number;
    items?: Array<{
      sku_id: number;
      snapshot_qty?: number;
      current_on_hand?: number;
      actual_qty?: number | null;
    }>;
    [key: string]: unknown;
  } | null;
}

// ---------- 08 库存模块 DTO（与 /admin/inventory/* 对齐） ----------

export type StockStatus = 'in_stock' | 'low_stock' | 'zero_stock';
export type BizType = 'in' | 'out' | 'gain' | 'loss' | 'lock' | 'unlock' | 'deduct' | 'initial';
export type OutReason = 'other' | 'sample' | 'damage' | 'internal_use';
export type StocktakeScope = 'all' | 'category' | 'sku';

export interface InventoryBalanceItem {
  sku_id: number;
  sku_code: string | null;
  spec_text: string;
  product_id: number;
  product_name: string;
  spu_code: string | null;
  category_id: number | null;
  category_name: string | null;
  on_hand: number;
  locked: number;
  available: number;
  stock_status: string;
  low_stock: boolean;
  version: number;
  updated_at: string | null;
}

export interface InventorySummary {
  sku_count: number;
  on_hand_total: number;
  locked_total: number;
  available_total: number;
  low_stock_count: number;
  zero_stock_count: number;
  low_stock_threshold: number;
}

export interface InventoryBalanceListResponse {
  items: InventoryBalanceItem[];
  page: number;
  page_size: number;
  total: number;
  has_more: boolean;
  summary: InventorySummary;
}

export interface InventoryLedgerItem {
  id: number;
  sku_id: number;
  sku_code: string | null;
  product_name: string | null;
  spec_text: string | null;
  biz_type: string;
  change_qty: number;
  on_hand_before: number;
  on_hand_after: number;
  locked_before: number;
  locked_after: number;
  doc_type: string;
  doc_no: string;
  idempotency_key: string;
  operator_id: number | null;
  operator_name: string;
  created_at: string;
}

export interface InventoryLedgerListResponse {
  items: InventoryLedgerItem[];
  page: number;
  page_size: number;
  total: number;
  has_more: boolean;
  retention_notice?: string;
}

export interface StockDocItemInput {
  sku_id: number;
  qty: number;
  remark?: string | null;
}

export interface StockInCreateRequest {
  remark?: string | null;
  items: StockDocItemInput[];
}

export interface StockInUpdateRequest {
  remark?: string | null;
  items?: StockDocItemInput[];
}

export interface StockInItemDto {
  id: number;
  sku_id: number;
  sku_code: string | null;
  product_name: string | null;
  spec_text: string | null;
  qty: number;
  remark: string | null;
}

export interface StockInOrderDto {
  id: number;
  doc_no: string;
  status: string;
  source_type: string;
  source_id: number | null;
  remark: string | null;
  item_count: number;
  total_qty: number;
  created_by: number;
  submitted_at: string | null;
  created_at: string;
}

export interface StockInOrderDetail extends StockInOrderDto {
  items: StockInItemDto[];
}

export interface StockInOrderListResponse {
  items: StockInOrderDto[];
  page: number;
  page_size: number;
  total: number;
  has_more: boolean;
}

export interface StockOutCreateRequest {
  reason: string;
  remark?: string | null;
  items: StockDocItemInput[];
}

export interface StockOutUpdateRequest {
  reason?: string;
  remark?: string | null;
  items?: StockDocItemInput[];
}

export interface StockOutItemDto {
  id: number;
  sku_id: number;
  sku_code: string | null;
  product_name: string | null;
  spec_text: string | null;
  qty: number;
  remark: string | null;
}

export interface StockOutOrderDto {
  id: number;
  doc_no: string;
  status: string;
  reason: string;
  reason_label: string;
  remark: string | null;
  item_count: number;
  total_qty: number;
  created_by: number;
  submitted_at: string | null;
  created_at: string;
}

export interface StockOutOrderDetail extends StockOutOrderDto {
  items: StockOutItemDto[];
}

export interface StockOutOrderListResponse {
  items: StockOutOrderDto[];
  page: number;
  page_size: number;
  total: number;
  has_more: boolean;
}

export interface StocktakeCreateRequest {
  scope: StocktakeScope;
  category_id?: number | null;
  sku_id?: number | null;
  sku_ids?: number[];
  remark?: string | null;
}

export interface StocktakeItemInput {
  sku_id: number;
  actual_qty: number;
  remark?: string | null;
}

export interface StocktakeUpdateRequest {
  remark?: string | null;
  items?: StocktakeItemInput[];
}

export interface StocktakeSubmitRequest {
  recalculate?: boolean;
  confirm?: boolean;
  remark?: string | null;
}

export interface StocktakeItemDto {
  id: number;
  sku_id: number;
  sku_code: string | null;
  product_name: string | null;
  spec_text: string | null;
  snapshot_qty: number;
  actual_qty: number | null;
  diff_qty: number | null;
  current_on_hand: number;
  snapshot_stale: boolean;
  remark: string | null;
}

export interface StocktakeOrderDto {
  id: number;
  doc_no: string;
  scope: string;
  category_id: number | null;
  status: string;
  snapshot_at: string;
  remark: string | null;
  item_count: number;
  created_by: number;
  submitted_at: string | null;
  created_at: string;
  snapshot_stale: boolean;
}

export interface StocktakeOrderDetail extends StocktakeOrderDto {
  stale_skus: number[];
  items: StocktakeItemDto[];
}

export interface StocktakeOrderListResponse {
  items: StocktakeOrderDto[];
  page: number;
  page_size: number;
  total: number;
  has_more: boolean;
}

export interface AdminProductQuery {
  keyword?: string;
  category_id?: number;
  status?: string;
  updated_from?: string;
  updated_to?: string;
  deleted?: boolean;
  page?: number;
  page_size?: number;
}
