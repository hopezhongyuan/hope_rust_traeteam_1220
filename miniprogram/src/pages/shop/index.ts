import { fetchMpShop, fetchMpTheme } from '../../api/decoration';
import { getCartBadgeText } from '../../api/cart';
import { getStatusBarHeight } from '../../utils/userFormat';
import { isShopNotConfiguredError, isShopUnconfigured } from '../../utils/decoration';
import { buildSharedTabBar, handleSharedTabBarTap, loadSharedTabBar } from '../../utils/tabBar';
import { callShopServicePhone } from '../../utils/customerService';
import { formatBeijingDateTime } from '../../utils/time';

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
    cartBadgeText: '',
    navItems: buildSharedTabBar(null, { page: 'shop' }),
  },

  onLoad() {
    this.setData({ statusBarHeight: getStatusBarHeight() });
    void this.loadShop();
  },

  onShow() {
    if (!this.data.loading && (this.data.name || this.data.loadError)) void this.loadShop(true);
    void getCartBadgeText().then((cartBadgeText) => this.setData({ cartBadgeText })).catch(() => {});
    void this.loadTabBar();
  },

  async loadTabBar() {
    const navItems = await loadSharedTabBar({ page: 'shop' });
    this.setData({ navItems });
  },

  async loadShop(silent = false) {
    if (!silent) this.setData({ loading: true, loadError: '', isEmpty: false });
    try {
      const [shop, theme] = await Promise.all([fetchMpShop(), fetchMpTheme().catch(() => null)]);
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
        updatedAtText: shop.updated_at ? formatBeijingDateTime(shop.updated_at) : '',
        primaryColor: theme?.primary_color || '#0071E3',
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
    return callShopServicePhone();
  },

  onTabTap(e: { currentTarget?: { dataset?: Record<string, any> } }) {
    handleSharedTabBarTap(e);
  },
});
