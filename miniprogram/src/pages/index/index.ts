import { fetchMpDecoPage, fetchMpShop, fetchMpTheme } from '../../api/decoration';
import { closePopupAd, fetchPopupAd, type AdItem } from '../../api/marketing';
import { getCartBadgeText } from '../../api/cart';
import { POPUP_AD_UNAVAILABLE_TIP, hasValidPopupAdImage, resolveAdJumpUrl } from '../../utils/marketing';
import { MpApiError } from '../../api/request';
import { getStatusBarHeight } from '../../utils/userFormat';
import {
  DEFAULT_THEME,
  buildBlockViewModels,
  executeLinkAction,
  resolveLinkAction,
  type NavItemView,
} from '../../utils/decoration';
import {
  buildSharedTabBar,
  handleSharedTabBarTap,
  loadSharedTabBar,
  refreshSharedTabBarActive,
} from '../../utils/tabBar';
import { getAccessToken } from '../../utils/session';
import {
  ensureTermsBeforeCoreAction,
  initialTermsModalData,
  onTermsModalClose,
  onTermsModalToggleDoc,
  onTermsModalViewDoc,
  submitTermsModalConsents,
  syncTermsGateModal,
} from '../../utils/termsGate';

Page({
  data: {
      statusBarHeight: 20,
      loading: true,
      fatalError: '',
      notFound: false,
      notFoundCode: '',
      notFoundMessage: '',
      requestedId: 'home',
      pageId: 0,
      pageName: '',
      isHome: true,
      versionNo: 0,
      isEmpty: false,
      degraded: false,
      shopName: 'HOPE 严选',
      shopLogo: '',
      primaryColor: '#0071E3',
      primaryDark: '#005DBA',
      blocks: [] as ReturnType<typeof buildBlockViewModels>,
      bannerSwiperIndex: {} as Record<string, number>,
    navItems: buildSharedTabBar(null, { page: 'home' }) as NavItemView[],
    cartBadgeText: '',
    _couponBusy: false,
    popupAd: null as AdItem | null,
    popupVisible: false,
    popupImageState: 'loading' as 'loading' | 'ok' | 'error',
    popupImageSrc: '',
    ...initialTermsModalData(),
  },
    requestedPageKey: 'home',
    hasLoadedOnce: false,
    popupRetryCount: 0,
    popupJumpAt: 0,

    onLoad(query?: Record<string, string | undefined>) {
      const key = query?.id ? String(query.id) : 'home';
      this.requestedPageKey = key;
      this.setData({ statusBarHeight: getStatusBarHeight(), requestedId: key });
      void this.loadPage();
    },

    onShow() {
      if (this.hasLoadedOnce) {
        void this.loadPage(true);
      }
      void getCartBadgeText().then((cartBadgeText) => this.setData({ cartBadgeText })).catch(() => {});
      void this.loadTabBar();
      void this.checkTerms(false);
      void this.checkPopupAd();
    },

    async loadTabBar() {
      const navItems = await loadSharedTabBar({ page: 'home', pageId: this.data.pageId || undefined, isHome: this.data.isHome });
      this.setData({
        navItems: refreshSharedTabBarActive(navItems, {
          page: 'home',
          pageId: this.data.pageId || undefined,
          isHome: this.data.isHome,
        }),
      });
    },

    onPullDownRefresh() {
      void this.loadPage().finally(() => wx.stopPullDownRefresh());
    },

    async checkTerms(forceOpen = false): Promise<void> {
      if (!getAccessToken()) {
        this.setData({ termsRequired: false, termsPendingCount: 0 });
        return;
      }
      try {
        await syncTermsGateModal(this, 'version_update', forceOpen);
      } catch { /* 网络异常不阻断首页浏览 */ }
    },

    async loadPage(silent = false): Promise<void> {
      if (!silent) this.setData({ loading: true, fatalError: '', notFound: false });
      const key = this.requestedPageKey || 'home';
      let pageData;
      try {
        pageData = await fetchMpDecoPage(key);
      } catch (err) {
        if (err instanceof MpApiError && (err.statusCode === 404 || err.code === 'PAGE_NOT_PUBLISHED' || err.code === 'PAGE_NOT_FOUND')) {
          this.setData({
            loading: false,
            notFound: true,
            notFoundCode: `404 ${err.code || 'PAGE_NOT_PUBLISHED'}`,
            notFoundMessage: err.message || '页面尚未发布或已下线',
            blocks: [],
            isEmpty: false,
            shopName: '',
          });
          return;
        }
        this.setData({
          loading: false,
          fatalError: err instanceof MpApiError ? `${err.message}（${err.statusCode || '网络异常'}）` : '网络异常，请稍后重试',
        });
        return;
      }

      const [theme, shop] = await Promise.all([
        fetchMpTheme().catch(() => null),
        fetchMpShop().catch(() => null),
      ]);
      const t = theme || pageData.theme || DEFAULT_THEME;
      const primaryColor = t.primary_color || DEFAULT_THEME.primary_color;
      const blockViews = buildBlockViewModels(pageData.blocks, primaryColor);
      const isEmpty = blockViews.length === 0;

      this.setData({
        loading: false,
        fatalError: '',
        notFound: false,
        pageId: pageData.page_id,
        pageName: pageData.name,
        isHome: Boolean(pageData.is_home),
        versionNo: pageData.version_no,
        degraded: Boolean(pageData.degraded),
        isEmpty,
        shopName: shop?.name || 'HOPE 严选',
        shopLogo: shop?.logo_url || '',
        primaryColor,
        primaryDark: t.dark_color || '#005DBA',
        blocks: blockViews,
        navItems: refreshSharedTabBarActive(this.data.navItems, {
          page: 'home',
          pageId: pageData.page_id,
          isHome: Boolean(pageData.is_home),
        }),
      });
      this.hasLoadedOnce = true;
      void this.checkTerms(false);
    },

    onBannerSwiperChange(e: WechatMiniprogram.CustomEvent<{ current: number }>) {
      const blockKey = String(e.currentTarget?.dataset?.blockKey || '');
      if (!blockKey) return;
      this.setData({
        bannerSwiperIndex: {
          ...this.data.bannerSwiperIndex,
          [blockKey]: Number(e.detail?.current || 0),
        },
      });
    },

    onRetryLoad() {
      void this.loadPage();
    },

    onBackHome() {
      wx.reLaunch({ url: '/pages/index/index' });
    },

    onOpenShop() {
      wx.navigateTo({ url: '/pages/shop/index' });
    },

    onOpenTerms() {
      wx.navigateTo({ url: '/pages/terms/index' });
    },

    onGoProducts() {
      wx.navigateTo({ url: '/pages/product/list' });
    },

    onGoCategory() {
      wx.navigateTo({ url: '/pages/category/index' });
    },

    onBlockLinkTap(e: { currentTarget?: { dataset?: Record<string, any> } }) {
      const ds = e?.currentTarget?.dataset || {};
      executeLinkAction(resolveLinkAction(String(ds.linkType || ''), ds.linkTarget as string | number));
    },

    onGoodsTap(e: { currentTarget?: { dataset?: Record<string, any> } }) {
      const id = e?.currentTarget?.dataset?.goodsId;
      if (!id) return;
      wx.navigateTo({ url: `/pages/product/detail?id=${id}` });
    },

    onCategoryItemTap(e: { currentTarget?: { dataset?: Record<string, any> } }) {
      const cid = e?.currentTarget?.dataset?.categoryId;
      if (!cid) return;
      wx.navigateTo({ url: `/pages/product/list?category_id=${cid}` });
    },

    onTabTap(e: { currentTarget?: { dataset?: Record<string, any> } }) {
      handleSharedTabBarTap(e);
    },

    async onCouponTap(_e: { currentTarget?: { dataset?: Record<string, any> } }) {
      if (this.data._couponBusy) return;
      this.setData({ _couponBusy: true });
      try {
        if (!getAccessToken()) {
          wx.showToast({ title: '请先登录并同意条款后领券', icon: 'none' } as Parameters<typeof wx.showToast>[0]);
          wx.navigateTo({ url: '/pages/login/index' });
          return;
        }
        const allowed = await ensureTermsBeforeCoreAction(this);
        if (!allowed) {
          wx.showToast({ title: '请先同意最新条款后再领券', icon: 'none' } as Parameters<typeof wx.showToast>[0]);
          return;
        }
        wx.navigateTo({ url: '/pages/coupons/center' });
      } finally {
        this.setData({ _couponBusy: false });
      }
    },

    async checkPopupAd(): Promise<void> {
      if (!getAccessToken() || this.data.popupVisible) return;
      try {
        const res = await fetchPopupAd();
        if (res.ad && hasValidPopupAdImage(res.ad)) {
          this.setData({
            popupAd: res.ad,
            popupVisible: true,
            popupImageState: 'loading',
            popupImageSrc: String(res.ad.image_url || '').trim(),
          });
        }
      } catch { /* 弹窗为非阻断能力，请求失败不打扰首页浏览 */ }
    },

    onPopupImageLoad() {
      if (!this.data.popupVisible) return;
      this.setData({ popupImageState: 'ok' });
    },

    onPopupImageError() {
      if (!this.data.popupVisible) return;
      this.setData({ popupImageState: 'error' });
    },

    onPopupRetry() {
      const ad = this.data.popupAd;
      if (!ad || !this.data.popupVisible) return;
      const base = String(ad.image_url || '').trim();
      if (!base) return;
      this.popupRetryCount += 1;
      const sep = base.indexOf('?') >= 0 ? '&' : '?';
      this.setData({
        popupImageState: 'loading',
        popupImageSrc: `${base}${sep}mp_retry=${this.popupRetryCount}`,
      });
    },

    onClosePopupAd() {
      if (!this.data.popupVisible) return;
      const ad = this.data.popupAd;
      this.setData({ popupVisible: false, popupImageState: 'loading', popupImageSrc: '' });
      if (ad) void closePopupAd(ad.id).catch(() => {});
    },

    onPopupImageTap() {
      const ad = this.data.popupAd;
      if (!ad || this.data.popupImageState !== 'ok') return;
      const now = Date.now();
      if (now - this.popupJumpAt < 500) return;
      const url = resolveAdJumpUrl(ad);
      if (!url) {
        this.popupJumpAt = now;
        wx.showToast({ title: POPUP_AD_UNAVAILABLE_TIP, icon: 'none' } as Parameters<typeof wx.showToast>[0]);
        return;
      }
      this.popupJumpAt = now;
      this.setData({ popupVisible: false, popupImageState: 'loading', popupImageSrc: '' });
      void closePopupAd(ad.id).catch(() => {});
      wx.navigateTo({ url, fail: () => wx.reLaunch({ url }) } as Parameters<typeof wx.navigateTo>[0]);
    },

    onTermsToggleDoc(e: Parameters<typeof onTermsModalToggleDoc>[1]) {
      onTermsModalToggleDoc(this, e);
    },

    onTermsCloseModal() {
      onTermsModalClose(this);
    },

    onTermsModalViewDoc(e: { currentTarget?: { dataset?: Record<string, unknown> } }) {
      onTermsModalViewDoc(e);
    },

    async onTermsSubmit() {
      const ok = await submitTermsModalConsents(this, 'version_update');
      if (ok) void this.loadPage(true);
    },

    onTermsOpenBanner() {
      void this.checkTerms(true);
    },

    onNoop() {},
});

