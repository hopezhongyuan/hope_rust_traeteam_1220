import { mpLogin, requestWxLoginCode } from '../../api/user';
import { fetchMpTermsCurrent } from '../../api/decoration';
import { ensureGuestCartMerged } from '../../api/cart';
import { MpApiError } from '../../api/request';
import { saveSession } from '../../utils/session';
import { callShopServicePhone } from '../../utils/customerService';
import {
  buildAgreementVersionParam,
  getStatusBarHeight,
  mpUserErrorMessage,
} from '../../utils/userFormat';

Page({
  data: {
    statusBarHeight: 20,
    agreedTerms: false,
    agreedPrivacy: false,
    bothAgreed: false,
    loading: false,
    errorMessage: '',
    infoMessage: '',
    disabledBlocked: false,
    rebindVisible: false,
    rebindPhoneMasked: '',
    rebindLoading: false,
    agreementVersionText: '',
    privacyVersionText: '',
    termsGuideVisible: false,
    termsGuideMessage: '',
  },

  termsVersionsLoaded: false,
  redirectUrl: '',

  onLoad(query: Record<string, string | undefined> = {}) {
    const rawRedirect = query.redirect || '';
    let decoded = rawRedirect;
    try {
      decoded = decodeURIComponent(rawRedirect);
    } catch { /* keep raw */ }
    this.redirectUrl = decoded.startsWith('/pages/') && !decoded.startsWith('/pages/login/index') ? decoded : '';
    this.setData({ statusBarHeight: getStatusBarHeight() });
    void this.loadTermsVersions();
  },

  onShow() {
    if (this.termsVersionsLoaded) void this.loadTermsVersions();
  },

  async loadTermsVersions() {
    try {
      const res = await fetchMpTermsCurrent();
      this.termsVersionsLoaded = true;
      this.setData({
        agreementVersionText: res.agreement?.version_no || '',
        privacyVersionText: res.privacy?.version_no || '',
      });
    } catch { /* 条款查询失败不阻塞登录交互，提交时由服务端门禁裁决 */ }
  },

  onViewAgreement() {
    wx.navigateTo({ url: '/pages/terms/index?doc_type=agreement' });
  },

  onViewPrivacy() {
    wx.navigateTo({ url: '/pages/terms/index?doc_type=privacy' });
  },

  onToggleTerms() {
    const agreedTerms = !this.data.agreedTerms;
    this.setData({
      agreedTerms,
      bothAgreed: agreedTerms && this.data.agreedPrivacy,
      termsGuideVisible: agreedTerms && this.data.agreedPrivacy ? false : this.data.termsGuideVisible,
    });
  },

  onTogglePrivacy() {
    const agreedPrivacy = !this.data.agreedPrivacy;
    this.setData({
      agreedPrivacy,
      bothAgreed: this.data.agreedTerms && agreedPrivacy,
      termsGuideVisible: this.data.agreedTerms && agreedPrivacy ? false : this.data.termsGuideVisible,
    });
  },

  onGetPhoneNumber(e: { detail?: { code?: string } }) {
    if (this.data.loading) return;
    if (!this.data.bothAgreed) {
      this.setData({ errorMessage: '请先勾选并同意《用户协议》和《隐私政策》' });
      return;
    }
    const phoneCode = e && e.detail ? e.detail.code : '';
    if (!phoneCode) {
      this.setData({
        errorMessage: '手机号授权已取消或失败，请点击上方按钮重新授权',
        infoMessage: '',
      });
      return;
    }
    void this.runLogin({ phone_code: phoneCode, confirm_rebind: false });
  },

  onDirectLogin() {
    if (this.data.loading) return;
    if (!this.data.bothAgreed) {
      this.setData({ errorMessage: '请先勾选并同意《用户协议》和《隐私政策》' });
      return;
    }
    void this.runLogin({});
  },

  onCancelRebind() {
    if (this.data.rebindLoading) return;
    this.setData({ rebindVisible: false, rebindPhoneMasked: '' });
  },

  onConfirmRebind(e: { detail?: { code?: string } }) {
    if (this.data.rebindLoading || this.data.loading) return;
    if (!this.data.bothAgreed) {
      this.setData({ rebindVisible: false, errorMessage: '请先勾选并同意《用户协议》和《隐私政策》' });
      return;
    }
    const phoneCode = e && e.detail ? e.detail.code : '';
    if (!phoneCode) {
      this.setData({ rebindVisible: false, errorMessage: '手机号授权已取消或失败，请重新授权后再确认换绑' });
      return;
    }
    void this.runLogin({ phone_code: phoneCode, confirm_rebind: true });
  },

  onDisabledRetry() {
    this.setData({ disabledBlocked: false, errorMessage: '' });
  },

  onContactService() {
    return callShopServicePhone();
  },

  async runLogin(extra: { phone_code?: string; confirm_rebind?: boolean }) {
    if (this.data.loading) return;
    this.setData({
      loading: true,
      errorMessage: '',
      infoMessage: '',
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
        agreement_version: buildAgreementVersionParam(this.data.agreementVersionText, this.data.privacyVersionText),
      });
      if (res.status === 'authenticated' && res.token && res.user) {
        saveSession(res.token, res.expires_at || '', res.user);
        this.setData({ rebindVisible: false, termsGuideVisible: false });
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
        this.setData({
          infoMessage: '当前微信尚未绑定手机号，请点击上方「微信手机号快捷登录」完成绑定。',
        });
      }
    } catch (err) {
      if (err instanceof MpApiError && err.code === 'PHONE_BOUND_OTHER') {
        const details = (err.details || {}) as { phone_masked?: string };
        this.setData({
          rebindVisible: true,
          rebindPhoneMasked: details.phone_masked || '',
          errorMessage: '',
        });
      } else if (err instanceof MpApiError && err.code === 'TERMS_NOT_ACCEPTED') {
        // 403 条款未同意：不建立登录态，展示条款引导而不是「账号已被禁用」（DEC-E-09）
        const details = (err.details || {}) as { missing?: string[] };
        const missing = Array.isArray(details.missing) ? details.missing : [];
        const agreedTerms = missing.includes('agreement') ? false : this.data.agreedTerms;
        const agreedPrivacy = missing.includes('privacy') ? false : this.data.agreedPrivacy;
        this.setData({
          agreedTerms,
          agreedPrivacy,
          bothAgreed: agreedTerms && agreedPrivacy,
          termsGuideVisible: true,
          termsGuideMessage: err.message || '请先阅读并同意当前版本的用户协议与隐私政策',
          disabledBlocked: false,
          rebindVisible: false,
          infoMessage: '',
        });
      } else if (err instanceof MpApiError && err.code === 'ACCOUNT_DISABLED') {
        this.setData({ disabledBlocked: true, rebindVisible: false, errorMessage: '', termsGuideVisible: false });
      } else {
        this.setData({ errorMessage: mpUserErrorMessage(err) });
      }
    } finally {
      this.setData({ loading: false, rebindLoading: false });
    }
  },
});
