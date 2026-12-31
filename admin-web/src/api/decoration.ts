import { apiRequest, type RequestOptions } from './client';

export type BlockType = 'banner' | 'image' | 'goods' | 'category' | 'richtext' | 'coupon' | 'notice';

export interface DecoBlock {
  key?: string;
  type: BlockType;
  props: Record<string, any>;
}

export interface DecorationLink {
  type: 'page' | 'product' | 'category' | 'product_list' | 'coupon' | 'community' | 'mine' | 'cart' | 'path';
  target_id?: number | null;
  path?: string;
}

/** 预览/小程序同源券卡数据（TECH §31.2.3，金额分、时间北京时间 RFC3339）。 */
export interface DecoCouponCard {
  template_id: number;
  name: string;
  type: string;
  amount: number;
  threshold: number;
  valid_type: string;
  valid_from: string | null;
  valid_to: string | null;
  valid_days: number | null;
  status: string;
  state: string;
}

/** 保存/详情/发布/预览响应中的非阻断警告（TECH §31.2.2，目前仅券未开始/已结束）。 */
export interface DecorationWarning {
  code: string;
  message: string;
  block_index?: number;
  block_no?: number;
  block_type?: string;
  block_key?: string;
  coupon_template_id?: number;
  location: string;
}

export interface PageSummary {
  id: number;
  name: string;
  status: 'draft' | 'published' | 'offline' | string;
  is_home: boolean;
  builtin: boolean;
  block_count: number;
  published_version_id: number | null;
  published_version_no: number | null;
  has_unpublished: boolean;
  last_published_at: string | null;
  published_at: string | null;
  created_by: number;
  updated_by: number;
  created_at: string;
  updated_at: string;
}

export interface PageDetail extends PageSummary {
  blocks: DecoBlock[];
  draft_json: DecoBlock[];
  updated_by_name: string | null;
  published_by_name: string | null;
  warnings?: DecorationWarning[];
}

export interface PageListResponse {
  items: PageSummary[];
  total: number;
  page: number;
  page_size: number;
}

export interface PagePublishResponse {
  page_id: number;
  version_id: number;
  version_no: number;
  block_count: number;
  published_by: number;
  published_at: string;
  status: string;
  has_unpublished: boolean;
  idempotent: boolean;
  warnings?: DecorationWarning[];
}

export interface PageVersionView {
  id: number;
  page_id: number;
  version_no: number;
  block_count: number;
  published_by: number;
  published_by_name: string | null;
  published_at: string;
  snapshot: { blocks?: DecoBlock[]; theme_ref?: Record<string, any> } | Record<string, any>;
  is_current: boolean;
}

export interface PageVersionListResponse {
  page_id: number;
  current_version_id: number | null;
  current_version_no: number | null;
  versions: PageVersionView[];
}

export interface PagePreviewResponse {
  page_id: number;
  name: string;
  status: string;
  is_home: boolean;
  unpublished: boolean;
  badge: string;
  published_version_id: number | null;
  published_version_no: number | null;
  blocks: DecoBlock[];
  empty: boolean;
  degraded: boolean;
  warnings?: DecorationWarning[];
}

export interface NavAdminResponse {
  id: number;
  items: Record<string, any>[];
  published_items: Record<string, any>[];
  status: string;
  has_unpublished: boolean;
  published_at: string | null;
  updated_by: number | null;
  updated_at: string;
  warnings: string[];
  idempotent: boolean;
}

export interface ThemeView {
  id: number;
  primary_color: string;
  light_color: string;
  dark_color: string;
  contrast_ratio: number;
  contrast_warning: boolean;
  warning?: string;
  updated_by: number | null;
  updated_at: string;
}

export interface ShopView {
  id: number;
  name: string;
  logo_asset_id: number | null;
  logo_url: string | null;
  intro: string;
  service_phone: string;
  business_hours: string;
  updated_by: number | null;
  updated_at: string;
}

export interface TermsVersionView {
  id: number;
  doc_type: 'agreement' | 'privacy' | string;
  version_no: string;
  title: string;
  content: string;
  status: string;
  published_by: number | null;
  published_by_name: string | null;
  published_at: string | null;
  created_at: string;
}

export interface TermsAdminResponse {
  items: TermsVersionView[];
  current: {
    agreement: TermsVersionView | null;
    privacy: TermsVersionView | null;
  };
}

export interface TermsPublishResponse {
  version: TermsVersionView;
  id: number;
  doc_type: string;
  version_no: string;
  title: string;
  content: string;
  status: string;
  previous_version_no: string | null;
  reconsent_users: number;
}

export interface ConsentItemView {
  id: number;
  user_id: number;
  user_no: string | null;
  nickname: string | null;
  phone_masked: string | null;
  doc_type: string;
  version_id: number;
  version_no: string;
  agreed_at: string;
  ip: string;
  source: string;
}

export interface ConsentListResponse {
  items: ConsentItemView[];
  total: number;
  page: number;
  page_size: number;
  has_more: boolean;
}

export interface MpPublishedPage {
  page_id: number;
  name: string;
  version_no: number;
  published_at: string;
  is_home: boolean;
  blocks: DecoBlock[];
  empty: boolean;
  degraded: boolean;
  theme: { primary_color: string; light_color: string; dark_color: string };
}

const req = (method: RequestOptions['method'], body?: unknown, extra: Partial<RequestOptions> = {}): RequestOptions => ({
  method,
  body,
  skipForbiddenRedirect: true,
  ...extra,
});

export const decorationApi = {
  listPages: (query: Record<string, string | number | undefined> = {}) =>
    apiRequest<PageListResponse>('/admin/pages', { query, ...req('GET') }),
  createPage: (name: string) =>
    apiRequest<PageDetail>('/admin/pages', req('POST', { name })),
  getPage: (id: number) =>
    apiRequest<PageDetail>(`/admin/pages/${id}`, req('GET')),
  updatePage: (id: number, body: { name?: string; blocks?: DecoBlock[]; autosave?: boolean }) =>
    apiRequest<PageDetail>(`/admin/pages/${id}`, req('PATCH', body)),
  deletePage: (id: number) =>
    apiRequest<{ id: number; deleted: boolean }>(`/admin/pages/${id}`, req('DELETE')),
  offlinePage: (id: number) =>
    apiRequest<PageDetail>(`/admin/pages/${id}/offline`, req('POST', {})),
  publishPage: (id: number, body: { base_version?: number; idempotency_key?: string }) =>
    apiRequest<PagePublishResponse>(`/admin/pages/${id}/publish`, req('POST', body)),
  rollbackPage: (id: number, body: { version_no?: number; version_id?: number; base_version?: number; idempotency_key?: string }) =>
    apiRequest<PagePublishResponse>(`/admin/pages/${id}/rollback`, req('POST', body)),
  listVersions: (id: number) =>
    apiRequest<PageVersionListResponse>(`/admin/pages/${id}/versions`, req('GET')),
  previewPage: (id: number) =>
    apiRequest<PagePreviewResponse>(`/admin/pages/${id}/preview`, req('GET')),

  getNav: () => apiRequest<NavAdminResponse>('/admin/nav', req('GET')),
  saveNav: (items: Record<string, any>[]) =>
    apiRequest<NavAdminResponse>('/admin/nav', req('PUT', { items })),
  publishNav: (items?: Record<string, any>[]) =>
    apiRequest<NavAdminResponse>('/admin/nav/publish', req('POST', items ? { items } : {})),

  getTheme: () => apiRequest<ThemeView>('/admin/theme', req('GET')),
  saveTheme: (primaryColor: string) =>
    apiRequest<ThemeView>('/admin/theme', req('POST', { primary_color: primaryColor })),

  getShop: () => apiRequest<ShopView>('/admin/shop', req('GET')),
  updateShop: (body: Partial<Pick<ShopView, 'name' | 'logo_asset_id' | 'logo_url' | 'intro' | 'service_phone' | 'business_hours'>>) =>
    apiRequest<ShopView>('/admin/shop', req('PATCH', body)),

  listTerms: (docType?: string) =>
    apiRequest<TermsAdminResponse>('/admin/terms', { query: { doc_type: docType || undefined }, ...req('GET') }),
  publishTerms: (body: { doc_type: 'agreement' | 'privacy'; title?: string; content: string; version_no?: string }) =>
    apiRequest<TermsPublishResponse>('/admin/terms', req('POST', body)),
  listConsents: (query: Record<string, string | number | undefined>) =>
    apiRequest<ConsentListResponse>('/admin/terms/consents', { query, ...req('GET') }),

  // 公开只读接口（小程序同源口径）：用于后台预览「线上已发布版本」，不带权限重定向
  getOnlinePage: (idOrHome: string | number) =>
    apiRequest<MpPublishedPage>(`/api/page/${idOrHome}`, { method: 'GET', skipForbiddenRedirect: true, skipAuthRedirect: true }),
  getOnlineNav: () =>
    apiRequest<{ items: Record<string, any>[]; fallback: boolean; hidden_count: number; published_at: string | null }>('/api/nav', { method: 'GET', skipForbiddenRedirect: true, skipAuthRedirect: true }),
};
