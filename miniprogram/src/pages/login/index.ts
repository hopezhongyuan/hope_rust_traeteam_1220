import { mpLogin, requestWxLoginCode } from '../../api/user';
import { fetchMpBrand, fetchMpTermsCurrent } from '../../api/decoration';
import { ensureGuestCartMerged } from '../../api/cart';
import { MpApiError } from '../../api/request';
import { saveSession } from '../../utils/session';
import { callShopServicePhone } from '../../utils/customerService';
import { LOGIN_PAPER_TEXTURE } from '../../config';
import {
  LOGIN_AGREEMENT_UPDATED_MESSAGE,
  LOGIN_AGREE_BLOCK_MESSAGE,
  LOGIN_FAILED_MESSAGE,
  LOGIN_PHONE_CANCEL_MESSAGE,
  resolveLoginBrandView,
} from '../../utils/login';
import {
  buildAgreementVersionParam,
  getStatusBarHeight,
} from '../../utils/userFormat';

function loginErrorText(err: unknown): string {
  const code = (err as { code?: string })?.code || '';
  if (code === 'PHONE_AUTH_FAILED') return LOGIN_PHONE_CANCEL_MESSAGE;
  if (code === 'CODE_INVALID') return '登录凭证已失效，请重新点击登录';
  if (code === 'NETWORK_ERROR') return '网络异常，请稍后重试';
  return LOGIN_FAILED_MESSAGE;
}

Page({
  data: {
    statusBarHeight: 20,
    brandTop: 156,
    textureEnabled: LOGIN_PAPER_TEXTURE,
    brandLoading: true,
    brandState: 'loading' as 'loading' | 'ready' | 'fallback',
    brandName: '',
    brandLogoUrl: '',
    brandShowLogo: false,
    brandInitial: '',
    brandDesc: '',
    agreedTerms: false,
    agreedPrivacy: false,
    bothAgreed: false,
    agreeBlocked: false,
    loading: false,
    tipMessage: '',
    tipKind: '' as '' | 'error' | 'warn',
    disabledBlocked: false,
    rebindVisible: false,
    rebindPhoneMasked: '',
    rebindLoading: false,
  },

  termsVersionsLoaded: false,
  redirectUrl: '',
  agreementVersionText: '',
  privacyVersionText: '',

  onLoad(query: Record<string, string | undefined> = {}) {
    const rawRedirect = query.redirect || '';
    let decoded = rawRedirect;
    try {
      decoded = decodeURIComponent(rawRedirect);
    } catch { /* keep raw */ }
    this.redirectUrl = decoded.startsWith('/pages/') && !decoded.startsWith('/pages/login/index') ? decoded : '';
    const statusBarHeight = getStatusBarHeight();
    this.setData({
      statusBarHeight,
      brandTop: Math.max(120, 200 - statusBarHeight),
    });
    void this.loadBrand();
    void this.loadTermsVersions();
  },

  onShow() {
    if (this.termsVersionsLoaded) void this.loadTermsVersions();
  },

  async loadBrand() {
    this.setData({ brandLoading: true, brandState: 'loading' });
    try {
      const brand = await fetchMpBrand();
      const view = resolveLoginBrandView(brand, false);
      this.setData({
        brandLoading: false,
        brandState: view.state,
        brandName: view.name,
        brandLogoUrl: view.logoUrl,
        brandShowLogo: view.showLogo,
        brandInitial: view.initial,
        brandDesc: view.desc,
      });
    } catch {
      // 品牌请求失败 / 限流 / 超时走中性回退，不阻塞勾选与登录
      const view = resolveLoginBrandView(null, true);
      this.setData({
        brandLoading: false,
        brandState: view.state,
        brandName: view.name,
        brandLogoUrl: view.logoUrl,
        brandShowLogo: view.showLogo,
        brandInitial: view.initial,
        brandDesc: view.desc,
      });
    }
  },

  onBrandLogoError() {
    const view = resolveLoginBrandView(
      { configured: this.data.brandState === 'ready', name: this.data.brandName, logo_url: this.data.brandLogoUrl },
      true,
    );
    this.setData({
      brandLoading: false,
      brandState: view.state,
      brandName: view.name,
      brandLogoUrl: view.logoUrl,
      brandShowLogo: view.showLogo,
      brandInitial: view.initial,
      brandDesc: view.desc,
    });
  },

  async loadTermsVersions() {
    try {
      const res = await fetchMpTermsCurrent();
      this.termsVersionsLoaded = true;
      this.agreementVersionText = res.agreement?.version_no || '';
      this.privacyVersionText = res.privacy?.version_no || '';
    } catch { /* 条款查询失败不阻塞登录交互，提交时由服务端门禁裁决 */ }
  },

  onViewAgreement() {
    wx.navigateTo({ url: '/pages/terms/index?doc_type=agreement' });
  },

  onViewPrivacy() {
    wx.navigateTo({ url: '/pages/terms/index?doc_type=privacy' });
  },

  onToggleAgree() {
    const next = !this.data.bothAgreed;
    this.setData({
      agreedTerms: next,
      agreedPrivacy: next,
      bothAgreed: next,
      agreeBlocked: false,
      tipMessage: '',
      tipKind: '',
    });
  },

  onBlockedLoginTap() {
    if (this.data.loading) return;
    // 未勾选：只高亮协议行并提示，不调用 wx.login / 不拉起手机号授权
    this.setData({
      agreeBlocked: true,
      tipMessage: LOGIN_AGREE_BLOCK_MESSAGE,
      tipKind: 'error',
    });
  },

  onGetPhoneNumber(e: { detail?: { code?: string } }) {
    if (this.data.loading) return;
    if (!this.data.bothAgreed) {
      this.onBlockedLoginTap();
      return;
    }
    const phoneCode = e && e.detail ? e.detail.code : '';
    if (!phoneCode) {
      this.setData({ tipMessage: LOGIN_PHONE_CANCEL_MESSAGE, tipKind: 'error' });
      return;
    }
    void this.runLogin({ phone_code: phoneCode, confirm_rebind: false });
  },

  onCancelRebind() {
    if (this.data.rebindLoading) return;
    this.setData({ rebindVisible: false, rebindPhoneMasked: '' });
  },

  onConfirmRebind(e: { detail?: { code?: string } }) {
    if (this.data.rebindLoading || this.data.loading) return;
    if (!this.data.bothAgreed) {
      this.setData({ rebindVisible: false, agreeBlocked: true, tipMessage: LOGIN_AGREE_BLOCK_MESSAGE, tipKind: 'error' });
      return;
    }
    const phoneCode = e && e.detail ? e.detail.code : '';
    if (!phoneCode) {
      this.setData({ rebindVisible: false, tipMessage: LOGIN_PHONE_CANCEL_MESSAGE, tipKind: 'error' });
      return;
    }
    void this.runLogin({ phone_code: phoneCode, confirm_rebind: true });
  },

  onDisabledRetry() {
    this.setData({ disabledBlocked: false, tipMessage: '', tipKind: '' });
  },

  onContactService() {
    return callShopServicePhone();
  },

  async runLogin(extra: { phone_code?: string; confirm_rebind?: boolean }) {
    if (this.data.loading) return;
    this.setData({
      loading: true,
      tipMessage: '',
      tipKind: '',
      rebindLoading: Boolean(extra.confirm_rebind),
    });
    try {
      // 登录 code 单次有效（5 分钟）：每次提交及换绑重试都重新 wx.login 获取新 code
      const code = await requestWxLoginCode();
      const res = await mpLogin({
        code,
        phone_code: extra.phone_code,
        confirm_rebind: extra.confirm_rebind || false,
        agreed_terms: this.data.agreedTerms,
        agreed_privacy: this.data.agreedPrivacy,
        agreement_version: buildAgreementVersionParam(this.agreementVersionText, this.privacyVersionText),
      });
      if (res.status === 'authenticated' && res.token && res.user) {
        saveSession(res.token, res.expires_at || '', res.user);
        this.setData({ rebindVisible: false });
        // 登录成功后合并本机暂存购物车（失败保留本机暂存，由购物车页顶部条重试，不阻塞登录）
        let mergeToast = '';
        try {
          const mergeRes = await ensureGuestCartMerged();
          if (mergeRes.ok && mergeRes.attempted && mergeRes.message) mergeToast = mergeRes.message;
        } catch { /* 合并失败保留暂存 */ }
        if (mergeToast) wx.showToast({ title: mergeToast.slice(0, 26), icon: 'none', duration: 2600 });
        // 版本更新导致存在待同意文档时，登录后落到首页并弹出重新同意窗（DEC-N-09）
        if (res.terms_required) {
          wx.reLaunch({ url: '/pages/index/index' });
        } else {
          const fallback = res.is_new_user && res.user.need_profile ? '/pages/profile/setup' : '/pages/mine/index';
          wx.reLaunch({ url: this.redirectUrl || fallback });
        }
      } else {
        this.setData({ tipMessage: '请点击「微信手机号快捷登录」完成手机号绑定', tipKind: 'error' });
      }
    } catch (err) {
      if (err instanceof MpApiError && err.code === 'PHONE_BOUND_OTHER') {
        const details = (err.details || {}) as { phone_masked?: string };
        this.setData({
          rebindVisible: true,
          rebindPhoneMasked: details.phone_masked || '',
          tipMessage: '',
          tipKind: '',
        });
      } else if (err instanceof MpApiError && err.code === 'TERMS_NOT_ACCEPTED') {
        // 403 条款未同意：不建立登录态，自动取消勾选并提示重新同意，不暴露技术字段
        this.setData({
          agreedTerms: false,
          agreedPrivacy: false,
          bothAgreed: false,
          agreeBlocked: false,
          tipMessage: LOGIN_AGREEMENT_UPDATED_MESSAGE,
          tipKind: 'warn',
          disabledBlocked: false,
          rebindVisible: false,
        });
      } else if (err instanceof MpApiError && err.code === 'ACCOUNT_DISABLED') {
        this.setData({ disabledBlocked: true, rebindVisible: false, tipMessage: '', tipKind: '' });
      } else {
        this.setData({ tipMessage: loginErrorText(err), tipKind: 'error' });
      }
    } finally {
      this.setData({ loading: false, rebindLoading: false });
    }
  },
});
