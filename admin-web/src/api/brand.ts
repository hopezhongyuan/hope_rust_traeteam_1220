import { authHeaders } from '../stores/session';

/** 03 提供的只读店铺品牌接口：任意已登录后台会话可读，返回 { configured, name, logo_url }。 */
export const SHOP_BRAND_ENDPOINT = '/admin/brand';

export interface ShopBrandProfile {
  configured?: boolean;
  name: string;
  logoUrl: string;
}

export function normalizeBrandPayload(payload: unknown): ShopBrandProfile | null {
  if (!payload || typeof payload !== 'object') return null;
  const root = payload as Record<string, unknown>;
  const data = (root.data && typeof root.data === 'object' ? root.data : root) as Record<string, unknown>;
  const rawName = data.name ?? data.shop_name ?? data.shopName;
  const rawLogo = data.logo_url ?? data.logoUrl;
  const name = typeof rawName === 'string' ? rawName.trim() : '';
  const logoUrl = typeof rawLogo === 'string' ? rawLogo.trim() : '';
  const configured = data.configured !== false && Boolean(name || logoUrl);
  return { configured, name, logoUrl };
}

/** 读取只读店铺品牌：不触发全局 403/401 跳转，缺省或失败由 store 回落统一占位。 */
export async function fetchShopBrand(endpoint: string = SHOP_BRAND_ENDPOINT): Promise<ShopBrandProfile | null> {
  try {
    const res = await fetch(endpoint, {
      method: 'GET',
      headers: { Accept: 'application/json', ...authHeaders() },
      signal: AbortSignal.timeout(8000),
    });
    if (!res.ok) return null;
    return normalizeBrandPayload(await res.json());
  } catch {
    return null;
  }
}
