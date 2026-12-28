import { fetchMpMe, mpLogout, refreshSessionToken } from '../../api/user';
import { getCartBadgeText } from '../../api/cart';
import { MpApiError } from '../../api/request';
import { clearSession, getAccessToken, updateCachedUser } from '../../utils/session';
import { formatCount, getStatusBarHeight, mpUserErrorMessage } from '../../utils/userFormat';
import { buildSharedTabBar, handleSharedTabBarTap, loadSharedTabBar } from '../../utils/tabBar';
import { callShopServicePhone } from '../../utils/customerService';
import type { MpUserProfile } from '../../types';

Page({
  data: {
    statusBarHeight: 20,
    loading: true,
    loadError: '',
    disabledBlocked: false,
    hasProfile: false,
    nickname: '',
    avatarUrl: '',
    avatarIsDefault: true,
    levelName: '',
    phoneMasked: '',
    userNo: '',
    pointsText: '0',
    balanceText: '¥0.00',
    needProfile: false,
    settingsOpen: false,
    refreshingToken: false,
    loggingOut: false,
    cartBadgeText: '',
    navItems: buildSharedTabBar(null, { page: 'mine' }),
  },

  loadedOnce: false,

  onLoad() {
    this.setData({ statusBarHeight: getStatusBarHeight() });
    void this.loadMe(false);
  },

  onShow() {
    if (this.loadedOnce) void this.loadMe(true);
    void getCartBadgeText().then((cartBadgeText) => this.setData({ cartBadgeText })).catch(() => {});
    void this.loadTabBar();
  },

  async loadTabBar() {
    const navItems = await loadSharedTabBar({ page: 'mine' });
    this.setData({ navItems });
  },

  applyUser(me: MpUserProfile) {
    updateCachedUser(me);
    this.setData({
      hasProfile: true,
      nickname: me.nickname,
      avatarUrl: me.avatar_url,
      avatarIsDefault: me.avatar_is_default,
      levelName: me.level_name,
      phoneMasked: me.phone_masked,
      userNo: me.user_no,
      pointsText: formatCount(me.points.balance),
      balanceText: `¥${me.balance.balance_yuan}`,
      needProfile: me.need_profile,
      loading: false,
      loadError: '',
      disabledBlocked: false,
    });
  },

  async loadMe(silent: boolean) {
    if (!getAccessToken()) {
      wx.reLaunch({ url: '/pages/login/index' });
      return;
    }
    if (!silent) this.setData({ loading: true, loadError: '', disabledBlocked: false });
    try {
      const me = await fetchMpMe();
      this.loadedOnce = true;
      this.applyUser(me);
    } catch (err) {
      this.loadedOnce = true;
      if (err instanceof MpApiError && err.code === 'ACCOUNT_DISABLED') {
        this.setData({ loading: false, disabledBlocked: true, hasProfile: false, loadError: '' });
        return;
      }
      if (err instanceof MpApiError && err.statusCode === 401) {
        clearSession();
        wx.reLaunch({ url: '/pages/login/index' });
        return;
      }
      if (silent && this.data.hasProfile) {
        wx.showToast({ title: '刷新失败，已保留当前展示', icon: 'none' });
      } else {
        this.setData({ loading: false, loadError: mpUserErrorMessage(err) });
      }
    }
  },

  onRetry() {
    void this.loadMe(false);
  },

  goPoints() {
    wx.navigateTo({ url: '/pages/points/ledger' });
  },

  goBalance() {
    wx.navigateTo({ url: '/pages/balance/ledger' });
  },

  goSetup() {
    wx.navigateTo({ url: '/pages/profile/setup?from=mine' });
  },

  onOrderTap() {
    wx.navigateTo({ url: '/pages/order/list' });
  },

  onAddressTap() {
    wx.navigateTo({ url: '/pages/address/list' });
  },

  onDistributionTap() {
    wx.navigateTo({ url: '/pages/distribution/center' });
  },

  onCouponTap() {
    wx.navigateTo({ url: '/pages/coupons/mine' });
  },

  onMemberCenterTap() {
    wx.navigateTo({ url: '/pages/member/center' });
  },

  onPointsMallTap() {
    wx.navigateTo({ url: '/pages/points/mall' });
  },

  onCommunityTap() {
    wx.navigateTo({ url: '/pages/community/index' });
  },

  onToggleSettings() {
    this.setData({ settingsOpen: !this.data.settingsOpen });
  },

  async onRefreshToken() {
    if (this.data.refreshingToken) return;
    this.setData({ refreshingToken: true });
    try {
      await refreshSessionToken();
      await this.loadMe(true);
      wx.showToast({ title: '登录态已续期（7 天有效期）', icon: 'none' });
    } catch (err) {
      if (err instanceof MpApiError && err.code === 'ACCOUNT_DISABLED') {
        this.setData({ disabledBlocked: true, hasProfile: false, settingsOpen: false });
      } else {
        wx.showToast({ title: mpUserErrorMessage(err), icon: 'none' });
      }
    } finally {
      this.setData({ refreshingToken: false });
    }
  },

  async onLogout() {
    if (this.data.loggingOut) return;
    this.setData({ loggingOut: true });
    try {
      await mpLogout();
    } finally {
      clearSession();
      this.setData({ loggingOut: false, settingsOpen: false });
      wx.reLaunch({ url: '/pages/login/index' });
    }
  },

  onGoLogin() {
    wx.reLaunch({ url: '/pages/login/index' });
  },

  onContactService() {
    return callShopServicePhone();
  },

  onTabCategory() {
    wx.reLaunch({ url: '/pages/category/index' });
  },

  onTabHome() {
    wx.reLaunch({ url: '/pages/index/index' });
  },

  onTabCart() {
    wx.reLaunch({ url: '/pages/cart/index' });
  },

  onTabTap(e: WechatMiniprogram.CustomEvent<{ navType?: string; navTarget?: string | number }>) {
    handleSharedTabBarTap(e);
  },
});
