import { rawApiRequest } from './request';
import { authApiRequest } from './user';
import type { MpApiError } from './request';

export interface MpDecoImage {
  asset_id?: number;
  url?: string;
  [key: string]: unknown;
}

export interface MpDecoBlock {
  key?: string;
  type: string;
  props: Record<string, any>;
}

/** 预览/小程序同源券卡（TECH §31.2.3，与服务端 render_blocks props.coupons 对齐）。 */
export interface MpDecoCouponCard {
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

export interface MpThemeData {
  primary_color: string;
  light_color: string;
  dark_color: string;
  contrast_ratio?: number;
  contrast_warning?: boolean;
  warning?: string;
  updated_at?: string | null;
}

export interface MpPageData {
  page_id: number;
  name: string;
  version_no: number;
  published_at: string;
  is_home: boolean;
  blocks: MpDecoBlock[];
  empty: boolean;
  degraded: boolean;
  theme: MpThemeData;
}

export interface MpNavData {
  items: Array<Record<string, any>>;
  fallback: boolean;
  hidden_count: number;
  published_at: string | null;
}

export interface MpShopData {
  name: string;
  logo_asset_id: number | null;
  logo_url: string | null;
  intro: string;
  service_phone: string;
  business_hours: string;
  updated_at?: string | null;
}

export interface MpTermsItem {
  id: number;
  doc_type: string;
  version_no: string;
  title: string;
  content: string;
  published_at: string | null;
  accepted: boolean | null;
}

export interface MpTermsCurrentData {
  agreement: MpTermsItem | null;
  privacy: MpTermsItem | null;
  items: MpTermsItem[];
  pending: string[];
  terms_required: boolean;
}

export interface MpConsentResult {
  ok: boolean;
  id: number;
  user_id: number;
  doc_type: string;
  version_id: number;
  version_no: string;
  agreed_at: string;
  ip: string;
  source: string;
  idempotent: boolean;
}

/** 公开品牌只读口径：GET /api/brand 匿名可读，仅返回 configured/name/logo_url，不自动初始化店铺。 */
export interface MpBrandData {
  configured: boolean;
  name: string | null;
  logo_url: string | null;
}

export function fetchMpBrand(): Promise<MpBrandData> {
  return rawApiRequest<MpBrandData>('/api/brand', { method: 'GET' });
}

/** 公开读取已发布微页面（草稿/下线服务端返回 404，不带 C 端 token 也不受登录态影响）。 */
export function fetchMpDecoPage(idOrHome: string | number = 'home'): Promise<MpPageData> {
  return rawApiRequest<MpPageData>(`/api/page/${encodeURIComponent(String(idOrHome || 'home'))}`, { method: 'GET' });
}

export function fetchMpNav(): Promise<MpNavData> {
  return rawApiRequest<MpNavData>('/api/nav', { method: 'GET' });
}

export function fetchMpTheme(): Promise<MpThemeData> {
  return rawApiRequest<MpThemeData>('/api/theme', { method: 'GET' });
}

export function fetchMpShop(): Promise<MpShopData> {
  return rawApiRequest<MpShopData>('/api/shop', { method: 'GET' });
}

/** 查询当前条款；携带 C 端 token 时返回各文档 accepted / pending / terms_required。token 过期时回退公开版本信息。 */
export async function fetchMpTermsCurrent(token?: string): Promise<MpTermsCurrentData> {
  if (token) {
    try {
      return await rawApiRequest<MpTermsCurrentData>('/api/terms/current', { method: 'GET', token });
    } catch (err) {
      if ((err as MpApiError)?.statusCode !== 401) throw err;
    }
  }
  return rawApiRequest<MpTermsCurrentData>('/api/terms/current', { method: 'GET' });
}

/** C 端上报同意（需 C 端会话；服务端按 user+version 唯一幂等）。 */
export function submitMpTermsConsent(body: {
  doc_type: 'agreement' | 'privacy';
  version_no?: string;
  version_id?: number;
  source?: string;
}): Promise<MpConsentResult> {
  return authApiRequest<MpConsentResult>('/api/terms/consent', {
    method: 'POST',
    data: body as unknown as Record<string, unknown>,
  });
}
