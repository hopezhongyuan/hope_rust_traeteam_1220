import { fetchMpNav, fetchMpShop, fetchMpTheme } from '../../api/decoration';
import { formatMinuteBj, getStatusBarHeight } from '../../utils/userFormat';
import { buildNavViewItems, executeLinkAction, isShopNotConfiguredError, isShopUnconfigured, resolveLinkAction, type NavItemView } from '../../utils/decoration';

Page({
  data: {
    statusBarHeight: 20,
    loading: true,
    loadError: '',
    isEmpty: false,
    name: '',
    logoUrl: '',
    intro: '',
    servicePhone: '',
    businessHours: '',
    updatedAtText: '',
    primaryColor: '#0071E3',
    navItems: [] as NavItemView[],
  },

  onLoad() {
    this.setData({ statusBarHeight: getStatusBarHeight() });
    void this.loadShop();
  },

  onShow() {
    if (!this.data.loading && (this.data.name || this.data.loadError)) void this.loadShop(true);
  },

  async loadShop(silent = false) {
    if (!silent) this.setData({ loading: true, loadError: '', isEmpty: false });
    try {
      const [shop, theme, nav] = await Promise.all([fetchMpShop(), fetchMpTheme().catch(() => null), fetchMpNav().catch(() => null)]);
      const empty = isShopUnconfigured(shop);
      this.setData({
        loading: false,
        loadError: '',
        isEmpty: empty,
        name: shop.name || '',
        logoUrl: shop.logo_url || '',
        intro: shop.intro,
        servicePhone: shop.service_phone,
        businessHours: shop.business_hours,
        updatedAtText: shop.updated_at ? formatMinuteBj(shop.updated_at) : '',
        primaryColor: theme?.primary_color || '#0071E3',
        navItems: buildNavViewItems(nav, undefined, false),
      });
    } catch (err) {
      if (isShopNotConfiguredError(err)) {
        this.setData({ loading: false, loadError: '', isEmpty: true });
        return;
      }
      if (!silent) this.setData({ loading: false, isEmpty: false, loadError: (err as { message?: string })?.message || '网络异常，请稍后重试' });
    }
  },

  onRetry() {
    void this.loadShop();
  },

  onBack() {
    wx.navigateBack({
      delta: 1,
      fail: () => wx.reLaunch({ url: '/pages/index/index' }),
    });
  },

  onGoHome() {
    wx.reLaunch({ url: '/pages/index/index' });
  },

  onCall() {
    if (!this.data.servicePhone) return;
    if (typeof wx.makePhoneCall === 'function') {
      wx.makePhoneCall({ phoneNumber: this.data.servicePhone });
    }
  },

  onTabTap(e: { currentTarget?: { dataset?: Record<string, any> } }) {
    const ds = e?.currentTarget?.dataset || {};
    executeLinkAction(resolveLinkAction(String(ds.navType || ''), ds.navTarget as string | number));
  },
});
