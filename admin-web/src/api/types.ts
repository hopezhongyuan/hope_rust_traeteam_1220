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
  purchase_limit?: number;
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
  purchase_limit?: number;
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
  purchase_limit?: number;
  price_min_cents: number | null;
  price_max_cents: number | null;
  price_display: string | null;
  sku_count: number;
  /** TECH §43.4.2：服务端统一计算的规格摘要（如「3 个规格：S / M / L」），旧后端缺失时按「—」兜底。 */
  spec_summary?: string;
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

export interface PurchaseLimitView {
  product_id: number;
  purchase_limit: number;
  updated_at: string;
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

export interface BatchOperationItem {
  product_id: number;
  success: boolean;
  code?: string | null;
  message?: string | null;
}

export interface BatchOperationResponse {
  action: string;
  total: number;
  success_count: number;
  failure_count: number;
  scheduled_at?: string | null;
  items: BatchOperationItem[];
}

export interface BatchScheduleRequest {
  product_ids: number[];
  action: 'on_sale' | 'off_sale';
  scheduled_at: string;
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
    references?: AssetReferenceView[];
    ref_count?: number;
    assets?: Array<{ asset_id: number; name: string; references?: AssetReferenceView[] }>;
    asset_count?: number;
    limit?: number;
    count?: number;
    selected_count?: number;
    [key: string]: unknown;
  } | null;
}

// ---------- 09 设置模块 DTO（与 /admin/auth/*、/admin/settings/* 对齐） ----------

export interface AdminProfile {
  id: number;
  name: string;
  phone_masked: string;
  role_id: number;
  role_code: string;
  role_name: string;
  is_super: boolean;
  status: number;
  must_change_password: boolean;
  last_login_at: string | null;
  last_login_ip: string | null;
}

export interface LoginResponse {
  token: string;
  expires_at: string;
  must_change_password: boolean;
  user: AdminProfile;
  permissions: string[];
}

export interface MeResponse {
  user: AdminProfile;
  permissions: string[];
  /** TECH §43.2.2：当前会话绝对到期时间（ISO8601 +08:00）。 */
  expires_at?: string;
}

export interface ChangePasswordResponse {
  changed: boolean;
}

export interface SelfResetRequest {
  current_password: string;
  new_phone?: string;
  new_password?: string;
}

export interface SelfResetResponse {
  account_id: number;
  changed_fields: string[];
  other_sessions_revoked: number;
}

export interface LogoutResponse {
  logged_out: boolean;
}

export interface AdminAccountItem {
  id: number;
  name: string;
  phone_masked: string;
  role_id: number;
  role_code: string;
  role_name: string;
  is_super: boolean;
  status: number;
  must_change_password: boolean;
  failed_count: number;
  locked_until: string | null;
  last_login_at: string | null;
  last_login_ip: string | null;
  remark: string | null;
  disabled_at: string | null;
  disabled_reason: string | null;
  created_at: string;
  updated_at: string;
}

export interface AccountListResponse {
  items: AdminAccountItem[];
  total: number;
  page: number;
  page_size: number;
}

export interface AccountCreateRequest {
  name: string;
  phone: string;
  role_id: number;
  password?: string;
  remark?: string;
}

export interface AccountCreateResponse {
  account: AdminAccountItem;
  generated_password: string | null;
}

export interface AccountUpdateRequest {
  name?: string;
  role_id?: number;
  remark?: string;
}

export interface ResetPasswordResponse {
  account_id: number;
  generated_password: string | null;
}

export interface RoleItem {
  id: number;
  code: string;
  name: string;
  description: string;
  is_preset: boolean;
  is_system: boolean;
  member_count: number;
  permission_count: number;
  updated_at: string;
}

export interface RoleListResponse {
  items: RoleItem[];
}

export interface RoleDetail {
  id: number;
  code: string;
  name: string;
  description: string;
  is_preset: boolean;
  is_system: boolean;
  member_count: number;
  permission_count: number;
  permission_codes: string[];
  updated_at: string;
}

export interface PermissionNode {
  code: string;
  name: string;
  type: string;
  module: string;
  children: PermissionNode[];
}

export interface PermissionTreeResponse {
  items: PermissionNode[];
  total: number;
}

export interface OperationLogItem {
  id: number;
  actor_id: number | null;
  actor_name: string;
  actor_role: string;
  module: string;
  action: string;
  object_type: string;
  object_id: string | null;
  object_label: string | null;
  result: number;
  error_code: string | null;
  ip: string | null;
  created_at: string;
}

export interface OperationLogDetail {
  id: number;
  actor_id: number | null;
  actor_name: string;
  actor_role: string;
  module: string;
  action: string;
  object_type: string;
  object_id: string | null;
  object_label: string | null;
  before_json: Record<string, unknown> | unknown[] | string | number | boolean | null;
  after_json: Record<string, unknown> | unknown[] | string | number | boolean | null;
  result: number;
  error_code: string | null;
  request_id: string | null;
  ip: string | null;
  user_agent: string | null;
  created_at: string;
}

export interface OperationLogListResponse {
  items: OperationLogItem[];
  total: number;
  page: number;
  page_size: number;
  retention_notice?: string;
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

export interface AssetGroupItem {
  id: number;
  name: string;
  sort: number;
  asset_count: number;
  created_by: number;
  created_at: string;
  updated_at: string;
}

export interface AssetGroupListResponse {
  items: AssetGroupItem[];
}

export interface AssetItem {
  id: number;
  name: string;
  group_id: number | null;
  group_name: string | null;
  object_key: string;
  url: string;
  /** 列表缩略图展示专用 URL（后端缩略图开关开启时下发）；原图与保存值仍用 url。 */
  thumbnail_url?: string | null;
  mime: string;
  ext: string;
  bytes: number;
  width: number;
  height: number;
  ref_count: number;
  uploaded_by: number;
  status: 'active' | 'deleted' | string;
  size_warning: string | null;
  created_at: string;
  updated_at: string;
  deleted_at: string | null;
  deleted_by: number | null;
}

export interface AssetReferenceView {
  id: number;
  asset_id: number;
  module: string;
  target_type: string;
  target_id: number;
  target_no: string | null;
  field: string;
  created_at: string;
}

export interface AssetDetail extends AssetItem {
  references: AssetReferenceView[];
}

export interface AssetListResponse {
  items: AssetItem[];
  total: number;
  page: number;
  size: number;
  has_more: boolean;
}

export interface UploadTicketRequest {
  filename: string;
  size_bytes: number;
  mime?: string | null;
  idempotency_key?: string;
}

export interface UploadTicket {
  idempotency_key: string;
  object_key: string;
  method: string;
  upload_url: string;
  headers: Record<string, string>;
  expires_at: string;
  max_bytes: number;
}

export interface UploadCompleteRequest {
  object_key: string;
  name?: string;
  group_id?: number | null;
  width: number;
  height: number;
  idempotency_key: string;
}

export interface AssetUpdateRequest {
  name?: string;
  group_id?: number | null;
}

export interface AssetMoveResponse {
  moved: number;
  ids: number[];
  group_id: number | null;
}

export interface AssetDeleteResponse {
  id: number;
  deleted: boolean;
  deleted_at: string | null;
}

export interface BatchDeleteResponse {
  deleted: number;
  ids: number[];
}

export interface PickerItem extends AssetItem {
  selected: boolean;
  selectable: boolean;
  unselectable_reason: string | null;
}

export interface PickerSelected {
  asset_id: number;
  url: string;
  thumbnail_url?: string | null;
  name: string;
  ext: string;
  width: number;
  height: number;
}

export interface PickerResponse {
  mode: 'single' | 'multiple' | string;
  limit: number;
  selected_count: number;
  limit_reached: boolean;
  items: PickerItem[];
  selected: PickerSelected[];
  total: number;
  page: number;
  size: number;
  has_more: boolean;
}

export interface AssetListQuery {
  group_id?: string;
  keyword?: string;
  ext?: string;
  width?: number;
  height?: number;
  status?: 'active' | 'deleted' | 'all';
  page?: number;
  size?: number;
}

export interface AssetPickerQuery {
  mode: 'single' | 'multiple';
  limit: number;
  group_id?: string;
  ext?: string;
  keyword?: string;
  width?: number;
  height?: number;
  selected_ids?: string;
  page?: number;
  size?: number;
  compact?: boolean;
}
