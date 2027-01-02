import type { ShopBrandProfile } from '../api/brand';

/** 登录页品牌区文案与回退资源（交互稿 2.1 / TECH §43.3.3）。 */
export const LOGIN_BRAND_FALLBACK_NAME = 'HOPE 商城';
export const LOGIN_BRAND_FALLBACK_LOGO = '/brand/brand-mark-180.png';
export const LOGIN_BRAND_SUBTITLE = '管理后台 · 内部员工专属入口';
export const LOGIN_CARD_SUBTITLE = '登录状态最长 8 小时，到期需重新登录';
export const LOGIN_OLD_SESSION_NOTICE = '当前设备已有登录会话，登录新账号将替换当前会话。';

export interface LoginBrandView {
  name: string;
  logoUrl: string;
  usingFallbackLogo: boolean;
}

/**
 * 将公开品牌接口结果转换为登录页展示：
 * - 未配置 / 接口失败 / 名称为空 → 回退 `HOPE 商城`；
 * - 未配置 Logo 或 Logo 为空 → 回退随包品牌标记 `/brand/brand-mark-180.png`；
 * - 已配置 Logo 加载失败（img @error）由组件把 logoFailed 置真后再次调用本函数回退。
 */
export function resolveLoginBrand(
  profile: ShopBrandProfile | null | undefined,
  options: { logoFailed?: boolean } = {},
): LoginBrandView {
  const name = (profile?.name || '').trim() || LOGIN_BRAND_FALLBACK_NAME;
  const configuredLogo = (profile?.logoUrl || '').trim();
  if (configuredLogo && !options.logoFailed) {
    return { name, logoUrl: configuredLogo, usingFallbackLogo: false };
  }
  return { name, logoUrl: LOGIN_BRAND_FALLBACK_LOGO, usingFallbackLogo: true };
}
