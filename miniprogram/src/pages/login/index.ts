import { mpLogin, requestWxLoginCode } from '../../api/user';
import { MpApiError } from '../../api/request';
import { saveSession } from '../../utils/session';
import {
  AGREEMENT_VERSION,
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
  },

  onLoad() {
    this.setData({ statusBarHeight: getStatusBarHeight() });
  },

  onToggleTerms() {
    const agreedTerms = !this.data.agreedTerms;
    this.setData({ agreedTerms, bothAgreed: agreedTerms && this.data.agreedPrivacy });
  },

  onTogglePrivacy() {
    const agreedPrivacy = !this.data.agreedPrivacy;
    this.setData({ agreedPrivacy, bothAgreed: this.data.agreedTerms && agreedPrivacy });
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
        agreement_version: AGREEMENT_VERSION,
      });
      if (res.status === 'authenticated' && res.token && res.user) {
        saveSession(res.token, res.expires_at || '', res.user);
        this.setData({ rebindVisible: false });
        wx.reLaunch({
          url: res.is_new_user && res.user.need_profile ? '/pages/profile/setup' : '/pages/mine/index',
        });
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
      } else if (err instanceof MpApiError && (err.code === 'ACCOUNT_DISABLED' || err.statusCode === 403)) {
        this.setData({ disabledBlocked: true, rebindVisible: false, errorMessage: '' });
      } else {
        this.setData({ errorMessage: mpUserErrorMessage(err) });
      }
    } finally {
      this.setData({ loading: false, rebindLoading: false });
    }
  },
});
