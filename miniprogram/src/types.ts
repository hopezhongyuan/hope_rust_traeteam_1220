export interface MpCategoryChild {
  id: number;
  name: string;
  image_url: string | null;
  image_placeholder: boolean;
  sort_no: number;
}

export interface MpCategoryNode {
  id: number;
  name: string;
  image_url: string | null;
  image_placeholder: boolean;
  sort_no: number;
  children: MpCategoryChild[];
}

export interface MpCategoryTreeResponse {
  items: MpCategoryNode[];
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

export interface MpProductCard {
  id: number;
  name: string;
  category_id: number;
  main_image_url: string | null;
  price_min_cents: number | null;
  price_max_cents: number | null;
  price_display: string | null;
  sku_count: number;
  stock_total: number | null;
  inventory_connected: boolean;
  sold_out: boolean | null;
  published_at: string | null;
  sales_30d: number;
  sales_pending: boolean;
}

export interface MpProductListResponse {
  items: MpProductCard[];
  page: number;
  page_size: number;
  total: number;
  has_more: boolean;
  sales_pending: boolean;
  inventory_connected: boolean;
}

export type MpSort = 'comprehensive' | 'price_asc' | 'price_desc' | 'sales_desc' | 'sales_asc';

export interface MpSkuDto {
  id: number;
  price_cents: number;
  price_display: string;
  spec_text: string;
  spec_value_ids: number[];
  available_stock: number | null;
  sellable: boolean | null;
  sold_out: boolean | null;
}

export interface MpProductDetail {
  id: number;
  name: string;
  category_id: number;
  status: string;
  main_image_url: string | null;
  image_urls: string[];
  detail_html: string;
  price_min_cents: number | null;
  price_max_cents: number | null;
  price_display: string | null;
  sku_count: number;
  stock_total: number | null;
  inventory_connected: boolean;
  sold_out: boolean | null;
  all_sold_out: boolean | null;
  purchasable: boolean | null;
  published_at: string | null;
  exclude_member_discount: boolean;
  purchase_limit?: number;
  sales_30d: number;
  sales_pending: boolean;
  spec_groups: SpecGroupDto[];
  skus: MpSkuDto[];
}

// ---------------- 02 用户模块 ----------------

export interface PointAccountView {
  balance: number;
  total_earned: number;
  total_spent: number;
}

export interface BalanceAccountView {
  balance_cents: number;
  balance_yuan: string;
}

export interface MpUserProfile {
  version: number;
  user_no: string;
  nickname: string;
  avatar_url: string;
  avatar_is_default: boolean;
  phone_masked: string;
  level_value: number;
  level_name: string;
  status: number;
  points: PointAccountView;
  balance: BalanceAccountView;
  profile_completed: boolean;
  need_profile: boolean;
  registered_at: string;
  last_login_at: string | null;
}

export interface MpLoginRequestBody {
  code: string;
  phone_code?: string;
  confirm_rebind?: boolean;
  agreed_terms: boolean;
  agreed_privacy: boolean;
  agreement_version?: string;
}

export interface MpLoginResponse {
  status: 'authenticated' | 'phone_required' | string;
  token?: string;
  expires_at?: string;
  is_new_user: boolean;
  user?: MpUserProfile;
  terms_required?: boolean;
  pending_terms?: string[];
}

export interface MpRefreshResponse {
  token: string;
  expires_at: string;
  user: MpUserProfile;
}

export interface AvatarTicketResponse {
  object_key: string;
  upload_url: string;
  headers: Record<string, string>;
  expires_at: string;
}

export interface PointLedgerItem {
  id: number;
  user_id: number;
  biz_type: string;
  change_amount: number;
  balance_after: number;
  biz_id: string;
  idempotency_key: string;
  remark: string | null;
  created_at: string;
}

export interface PointLedgerListResponse {
  items: PointLedgerItem[];
  total: number;
  page: number;
  page_size: number;
  has_more: boolean;
  account: PointAccountView;
}

export interface BalanceLedgerItem {
  id: number;
  user_id: number;
  biz_type: string;
  change_cents: number;
  balance_after_cents: number;
  biz_id: string;
  idempotency_key: string;
  remark: string | null;
  created_at: string;
}

export interface BalanceLedgerListResponse {
  items: BalanceLedgerItem[];
  total: number;
  page: number;
  page_size: number;
  has_more: boolean;
  account: BalanceAccountView;
}
