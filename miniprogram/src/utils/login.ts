export const LOGIN_AGREE_BLOCK_MESSAGE = '请先阅读并同意《用户协议》和《隐私政策》';
export const LOGIN_AGREEMENT_UPDATED_MESSAGE = '协议已更新，请重新阅读并同意';
export const LOGIN_PHONE_CANCEL_MESSAGE = '手机号授权未完成，请重试';
export const LOGIN_FAILED_MESSAGE = '登录失败，请稍后重试';
export const LOGIN_BRAND_FALLBACK_TITLE = '欢迎光临';
export const LOGIN_BRAND_FALLBACK_DESC = '店铺信息暂未配置';

export interface LoginBrandSource {
  configured?: boolean | null;
  name?: string | null;
  logo_url?: string | null;
}

export interface LoginBrandView {
  /** ready：显示真实店铺名（logo 或首字占位）；fallback：未配置 / 请求失败中性回退。 */
  state: 'ready' | 'fallback';
  name: string;
  logoUrl: string;
  showLogo: boolean;
  initial: string;
  desc: string;
}

/**
 * 登录页品牌回退规则：
 * - configured=true 且 name 非空：真实店铺名；logo_url 有效且未加载失败时展示后台 logo，否则首字占位；
 * - configured=false / name 为空 / 请求失败：中性店铺图标 +「欢迎光临」+「店铺信息暂未配置」。
 */
export function resolveLoginBrandView(source: LoginBrandSource | null | undefined, logoFailed = false): LoginBrandView {
  const configured = source?.configured === true;
  const name = typeof source?.name === 'string' ? source.name.trim() : '';
  if (!configured || !name) {
    return {
      state: 'fallback',
      name: LOGIN_BRAND_FALLBACK_TITLE,
      logoUrl: '',
      showLogo: false,
      initial: '',
      desc: LOGIN_BRAND_FALLBACK_DESC,
    };
  }
  const logoUrl = typeof source?.logo_url === 'string' ? source.logo_url.trim() : '';
  const showLogo = Boolean(logoUrl) && !logoFailed;
  return {
    state: 'ready',
    name,
    logoUrl: showLogo ? logoUrl : '',
    showLogo,
    initial: Array.from(name)[0] || '',
    desc: '',
  };
}
