import { fetchMpTermsCurrent, submitMpTermsConsent, type MpTermsCurrentData, type MpTermsItem } from '../../api/decoration';
import { MpApiError } from '../../api/request';
import { getStatusBarHeight } from '../../utils/userFormat';
import { getAccessToken } from '../../utils/session';
import { formatBeijingDateTime } from '../../utils/time';

Page({
  data: {
    statusBarHeight: 20,
    loading: true,
    loadError: '',
    activeDoc: 'agreement',
    agreementVersion: '',
    privacyVersion: '',
    hasDoc: false,
    currentTitle: '',
    currentVersion: '',
    publishedText: '',
    currentContent: '',
    currentAccepted: null as boolean | null,
    otherVersionText: '',
    isLoggedIn: false,
    consenting: false,
    consentError: '',
    primaryColor: '#0071E3',
  },

  termsCache: null as MpTermsCurrentData | null,

  onLoad(query?: Record<string, string | undefined>) {
    const initial = query?.doc_type === 'privacy' ? 'privacy' : 'agreement';
    this.termsCache = null;
    this.setData({ statusBarHeight: getStatusBarHeight(), activeDoc: initial });
    void this.loadTerms();
  },

  async loadTerms() {
    this.setData({ loading: true, loadError: '', consentError: '' });
    try {
      const res = await fetchMpTermsCurrent(getAccessToken() || undefined);
      this.termsCache = res;
      this.applyActiveDoc(res);
    } catch (err) {
      this.setData({ loading: false, loadError: (err as MpApiError)?.message || '条款加载失败，请稍后重试' });
    }
  },

  applyActiveDoc(res: MpTermsCurrentData) {
    const active = this.data.activeDoc === 'privacy' ? 'privacy' : 'agreement';
    const doc: MpTermsItem | null = active === 'privacy' ? res.privacy : res.agreement;
    const other: MpTermsItem | null = active === 'privacy' ? res.agreement : res.privacy;
    this.setData({
      loading: false,
      loadError: '',
      agreementVersion: res.agreement?.version_no || '',
      privacyVersion: res.privacy?.version_no || '',
      hasDoc: Boolean(doc),
      currentTitle: doc?.title || (active === 'privacy' ? '隐私政策' : '用户协议'),
      currentVersion: doc?.version_no || '',
      publishedText: doc?.published_at ? formatBeijingDateTime(doc.published_at) : '',
      currentContent: doc?.content || '',
      currentAccepted: doc ? doc.accepted : null,
      otherVersionText: other?.version_no || '未发布',
      isLoggedIn: Boolean(getAccessToken()),
      consenting: false,
    });
  },

  onSwitchDoc(e: { currentTarget?: { dataset?: { doc?: string } } }) {
    const doc = e?.currentTarget?.dataset?.doc === 'privacy' ? 'privacy' : 'agreement';
    if (doc === this.data.activeDoc) return;
    this.setData({ activeDoc: doc });
    if (this.termsCache) this.applyActiveDoc(this.termsCache);
    else void this.loadTerms();
  },

  async onConsentCurrentDoc() {
    if (this.data.consenting || !this.data.currentVersion) return;
    this.setData({ consenting: true, consentError: '' });
    try {
      await submitMpTermsConsent({
        doc_type: this.data.activeDoc === 'privacy' ? 'privacy' : 'agreement',
        version_no: this.data.currentVersion,
        source: 'terms_page',
      });
      wx.showToast({ title: '已记录同意', icon: 'success' } as Parameters<typeof wx.showToast>[0]);
      this.termsCache = null;
      await this.loadTerms();
    } catch (err) {
      const e = err as MpApiError;
      this.setData({
        consenting: false,
        consentError: e?.code === 'TERMS_VERSION_INVALID'
          ? `条款已更新至新版本，请重新阅读并勾选同意（${e.message}）`
          : `${e?.message || '同意失败，请稍后重试'}（${e?.statusCode || 0}）`,
      });
      if (e?.code === 'TERMS_VERSION_INVALID') void this.loadTerms();
    }
  },

  onRetry() {
    void this.loadTerms();
  },

  onBack() {
    wx.navigateBack({
      delta: 1,
      fail: () => wx.reLaunch({ url: '/pages/index/index' }),
    });
  },

  onGoShop() {
    wx.navigateTo({ url: '/pages/shop/index' });
  },
});
