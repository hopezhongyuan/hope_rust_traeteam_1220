import { fetchMpCategories } from '../../api/request';
import { getCartBadgeText } from '../../api/cart';
import type { MpCategoryNode } from '../../types';
import { buildSharedTabBar, handleSharedTabBarTap, loadSharedTabBar } from '../../utils/tabBar';

function getStatusBarHeight(): number {
  try {
    if (typeof wx.getWindowInfo === 'function') {
      const info = wx.getWindowInfo();
      if (info && typeof info.statusBarHeight === 'number' && info.statusBarHeight > 0) return info.statusBarHeight;
    }
  } catch {
    // fallback
  }
  return 20;
}

Page({
  data: {
    statusBarHeight: 20,
    loading: true,
    loadError: '',
    refreshError: '',
    nodes: [] as MpCategoryNode[],
    activeIndex: 0,
    activeNode: null as MpCategoryNode | null,
    cartBadgeText: '',
    navItems: buildSharedTabBar(null, { page: 'category' }),
  },

  firstLoaded: false,

  onLoad() {
    this.setData({ statusBarHeight: getStatusBarHeight() });
    void this.loadCategories(false);
  },

  onShow() {
    if (this.firstLoaded) void this.loadCategories(true);
    void getCartBadgeText().then((cartBadgeText) => this.setData({ cartBadgeText })).catch(() => {});
    void this.loadTabBar();
  },

  async loadTabBar() {
    const navItems = await loadSharedTabBar({ page: 'category' });
    this.setData({ navItems });
  },

  onPullDownRefresh() {
    void this.loadCategories(true, true);
  },

  async loadCategories(silent = false, fromPull = false) {
    if (silent) this.setData({ refreshError: '' });
    else this.setData({ loading: true, loadError: '' });
    try {
      const res = await fetchMpCategories();
      const nodes = res.items || [];
      let activeIndex = this.data.activeIndex;
      if (activeIndex >= nodes.length) activeIndex = 0;
      this.firstLoaded = true;
      this.setData({
        nodes,
        activeIndex,
        activeNode: nodes[activeIndex] || null,
        loading: false,
        loadError: '',
        refreshError: '',
      });
      try {
        const app = getApp<{ globalData?: { lastCategoryId?: string } }>();
        if (app && app.globalData && nodes[activeIndex]) app.globalData.lastCategoryId = String(nodes[activeIndex].id);
      } catch {
        // ignore globalData absence
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : '加载失败，请重试';
      if (silent && this.data.nodes.length > 0) {
        this.setData({ refreshError: msg });
      } else {
        this.setData({ loadError: msg, loading: false });
      }
    } finally {
      if (fromPull && typeof wx.stopPullDownRefresh === 'function') wx.stopPullDownRefresh();
    }
  },

  onRetry() {
    void this.loadCategories(this.data.nodes.length > 0, false);
  },

  onSelectRail(e: WechatMiniprogram.CustomEvent<{ index: number }>) {
    const index = Number(e.currentTarget.dataset.index);
    const node = this.data.nodes[index] || null;
    this.setData({ activeIndex: index, activeNode: node });
  },

  onTapChild(e: WechatMiniprogram.CustomEvent<{ id: number; name: string }>) {
    const { id, name } = e.currentTarget.dataset;
    wx.navigateTo({
      url: `/pages/product/list?category_id=${id}&title=${encodeURIComponent(name)}`,
    });
  },

  onTabTap(e: WechatMiniprogram.CustomEvent<{ navType?: string; navTarget?: string | number }>) {
    handleSharedTabBarTap(e);
  },
});
