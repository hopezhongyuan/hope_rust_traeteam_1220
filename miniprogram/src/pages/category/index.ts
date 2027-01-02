import { fetchMpCategories, fetchMpProductDetail, fetchMpProducts } from '../../api/request';
import { addProductSkuToCart, getCartBadgeText } from '../../api/cart';
import type { MpCategoryChild, MpCategoryNode, MpProductDetail, MpSkuDto, MpSort } from '../../types';
import { mergeProductPages, nextSort, sortToastText, type CardViewModel } from '../../utils/format';
import { cartMaxQtyReason, cartRowMaxQty } from '../../utils/cart';
import { buildSharedTabBar, handleSharedTabBarTap, loadSharedTabBar } from '../../utils/tabBar';
import {
  alignSelectionToGroups,
  buildGroupViews,
  computeSheetState,
  initialSelectedSku,
  selectSpecValue,
} from '../../utils/spec';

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

function sortLabelOf(sort: MpSort): string {
  if (sort === 'price_asc') return '价格从低到高';
  if (sort === 'price_desc') return '价格从高到低';
  if (sort === 'sales_desc') return '销量从高到低';
  if (sort === 'sales_asc') return '销量从低到高';
  return '综合排序';
}

function bannerToneOf(index: number): string {
  return `b${(index % 5) + 1}`;
}

Page({
  data: {
    statusBarHeight: 20,
    loading: true,
    loadError: '',
    refreshError: '',
    nodes: [] as MpCategoryNode[],
    activeL1Index: 0,
    activeL2Index: 0,
    activeL1: null as MpCategoryNode | null,
    activeL2: null as MpCategoryChild | null,
    l1IntoView: 'l1-0',
    l2IntoView: 'r2-0',
    searchKeyword: '',
    sort: 'comprehensive' as MpSort,
    sortLabel: sortLabelOf('comprehensive'),
    items: [] as CardViewModel[],
    page: 1,
    total: 0,
    hasMore: false,
    feedLoading: true,
    loadingMore: false,
    feedError: '',
    moreError: '',
    moreErrorDetail: '',
    retryTargetPage: 1,
    retryTargetMode: 'more' as 'more' | 'switch',
    sortSwitching: false,
    sortSkeletonVisible: false,
    sortToast: '',
    sortToastKind: '' as '' | 'error',
    listScrollTop: 0,
    showFilterSheet: false,
    filterGapNote: '当前接口仅支持按二级分类、关键词与排序查询，暂未提供价格区间等筛选参数。',
    bannerTone: 'b1',
    bannerTitle: '',
    bannerSubtitle: '精选在售好物 · 正品保障',
    noL2: false,
    cartBadgeText: '',
    navItems: buildSharedTabBar(null, { page: 'category' }),
    addSheetVisible: false,
    addSheetProduct: null as MpProductDetail | null,
    addGroupViews: [] as ReturnType<typeof buildGroupViews>,
    addSheet: null as ReturnType<typeof computeSheetState> | null,
    addSelectedIds: [] as number[],
    addSheetQty: 1,
    addSheetMaxQty: 99,
    addSheetMaxDisabled: false,
    addSheetQtySub: '单件最多 99 件',
    addBusy: false,
    addErrorText: '',
  },

  firstLoaded: false,
  requestSeq: 0,
  treeSeq: 0,
  sortSeq: 0,
  lastScrollTop: 0,
  sortToastTimer: null as number | null,
  sortSkeletonTimer: null as number | null,
  sortBase: null as null | {
    sort: MpSort;
    sortLabel: string;
    items: CardViewModel[];
    page: number;
    total: number;
    hasMore: boolean;
    scrollTop: number;
  },

  clearSortTimers() {
    if (this.sortToastTimer !== null) {
      clearTimeout(this.sortToastTimer);
      this.sortToastTimer = null;
    }
    if (this.sortSkeletonTimer !== null) {
      clearTimeout(this.sortSkeletonTimer);
      this.sortSkeletonTimer = null;
    }
  },

  onListScroll(e: WechatMiniprogram.CustomEvent<{ scrollTop: number }>) {
    this.lastScrollTop = e.detail.scrollTop || 0;
  },

  onUnload() {
    this.clearSortTimers();
    this.requestSeq += 1;
    this.sortSeq += 1;
    this.treeSeq += 1;
  },

  onLoad() {
    this.setData({ statusBarHeight: getStatusBarHeight() });
    void this.loadCategories(false);
  },

  onShow() {
    // 从详情 / 列表返回时保留一级、二级、排序与滚动，不重载商品流，仅刷新角标与底栏
    if (!this.data.loading && !this.firstLoaded) void this.loadCategories(false);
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

  rememberActiveL1(node: MpCategoryNode | null) {
    try {
      const app = getApp<{ globalData?: { lastCategoryId?: string } }>();
      if (app && app.globalData && node) app.globalData.lastCategoryId = String(node.id);
    } catch {
      // ignore globalData absence
    }
  },

  async loadCategories(silent = false, fromPull = false) {
    if (silent) this.setData({ refreshError: '' });
    else this.setData({ loading: true, loadError: '', refreshError: '' });
    const seq = ++this.treeSeq;
    try {
      const res = await fetchMpCategories();
      if (seq !== this.treeSeq) return;
      const nodes = res.items || [];
      if (!nodes.length) {
        this.firstLoaded = true;
        this.setData({
          nodes: [],
          activeL1Index: 0,
          activeL2Index: -1,
          activeL1: null,
          activeL2: null,
          bannerTitle: '',
          noL2: false,
          items: [],
          total: 0,
          hasMore: false,
          feedLoading: false,
          loading: false,
          loadError: '',
          refreshError: '',
        });
        return;
      }
      let activeL1Index = this.data.activeL1Index;
      if (activeL1Index < 0 || activeL1Index >= nodes.length) activeL1Index = 0;
      const l1 = nodes[activeL1Index];
      const children = l1.children || [];
      const activeL2Index = children.length ? 0 : -1;
      const l2 = activeL2Index >= 0 ? children[activeL2Index] : null;
      this.firstLoaded = true;
      this.setData({
        nodes,
        activeL1Index,
        activeL2Index,
        activeL1: l1,
        activeL2: l2,
        l1IntoView: `l1-${activeL1Index}`,
        l2IntoView: activeL2Index >= 0 ? `r2-${activeL2Index}` : '',
        bannerTone: bannerToneOf(activeL1Index),
        bannerTitle: l2 ? l2.name : l1.name,
        noL2: !children.length,
        items: [],
        page: 1,
        total: 0,
        hasMore: false,
        feedError: '',
        moreError: '',
        loading: false,
        loadError: '',
        refreshError: '',
      });
      this.rememberActiveL1(l1);
      if (l2) {
        await this.loadPage(1, 'initial');
      } else {
        this.setData({ feedLoading: false, total: 0, hasMore: false });
      }
    } catch (err) {
      if (seq !== this.treeSeq) return;
      const msg = err instanceof Error ? err.message : '加载失败，请重试';
      if (silent && this.data.nodes.length > 0) {
        this.setData({ refreshError: msg });
      } else {
        this.setData({ loadError: msg, loading: false, feedLoading: false });
      }
    } finally {
      if (fromPull && typeof wx.stopPullDownRefresh === 'function') wx.stopPullDownRefresh();
    }
  },

  onRetry() {
    void this.loadCategories(this.data.nodes.length > 0, false);
  },

  onSearchInput(e: WechatMiniprogram.CustomEvent<{ value: string }>) {
    this.setData({ searchKeyword: e.detail.value || '' });
  },

  onSearchSubmit() {
    const keyword = String(this.data.searchKeyword || '').trim();
    const url = keyword
      ? `/pages/product/list?keyword=${encodeURIComponent(keyword)}`
      : '/pages/product/list';
    wx.navigateTo({ url });
  },

  onSelectL1(e: WechatMiniprogram.CustomEvent<{ index: number }>) {
    const index = Number(e.currentTarget.dataset.index);
    const nodes = this.data.nodes;
    if (!Number.isFinite(index) || index < 0 || index >= nodes.length) return;
    if (index === this.data.activeL1Index) return;
    const l1 = nodes[index];
    const children = l1.children || [];
    const l2Index = children.length ? 0 : -1;
    const l2 = l2Index >= 0 ? children[l2Index] : null;
    this.setData({
      activeL1Index: index,
      activeL1: l1,
      activeL2Index: l2Index,
      activeL2: l2,
      l1IntoView: `l1-${index}`,
      l2IntoView: l2Index >= 0 ? 'r2-0' : '',
      bannerTone: bannerToneOf(index),
      bannerTitle: l2 ? l2.name : l1.name,
      noL2: !children.length,
      items: [],
      page: 1,
      total: 0,
      hasMore: false,
      feedError: '',
      moreError: '',
      loadingMore: false,
    });
    this.rememberActiveL1(l1);
    if (l2) {
      void this.loadPage(1, 'switch');
    } else {
      this.requestSeq += 1;
      this.sortSeq += 1;
      this.sortBase = null;
      this.clearSortTimers();
      this.setData({ feedLoading: false, sortSwitching: false, sortSkeletonVisible: false });
    }
  },

  onSelectL2(e: WechatMiniprogram.CustomEvent<{ index: number }>) {
    const index = Number(e.currentTarget.dataset.index);
    const l1 = this.data.activeL1;
    if (!l1) return;
    const children = l1.children || [];
    if (!Number.isFinite(index) || index < 0 || index >= children.length) return;
    if (index === this.data.activeL2Index) return;
    const l2 = children[index];
    this.setData({
      activeL2Index: index,
      activeL2: l2,
      l2IntoView: `r2-${index}`,
      bannerTitle: l2.name,
      noL2: false,
      items: [],
      page: 1,
      total: 0,
      hasMore: false,
      feedError: '',
      moreError: '',
      loadingMore: false,
    });
    void this.loadPage(1, 'switch');
  },

  async loadPage(targetPage: number, mode: 'initial' | 'switch' | 'more' | 'sort') {
    const l2 = this.data.activeL2;
    if (!l2) {
      this.setData({ feedLoading: false, items: [], total: 0, hasMore: false });
      return;
    }
    if (mode === 'more') {
      if (this.data.feedLoading || this.data.loadingMore || !this.data.hasMore) return;
      this.setData({ loadingMore: true, moreError: '' });
    } else {
      // 切换分类 / 重试时结束未完成的排序切换并保留轻提示自动消失
      this.sortBase = null;
      if (this.sortSkeletonTimer !== null) {
        clearTimeout(this.sortSkeletonTimer);
        this.sortSkeletonTimer = null;
      }
      this.setData({
        feedLoading: true,
        loadingMore: false,
        feedError: '',
        moreError: '',
        moreErrorDetail: '',
        sortSwitching: false,
        sortSkeletonVisible: false,
        items: targetPage === 1 ? [] : this.data.items,
      });
    }
    const seq = ++this.requestSeq;
    try {
      const res = await fetchMpProducts({
        category_id: Number(l2.id),
        sort: this.data.sort,
        page: targetPage,
        page_size: 20,
      });
      if (seq !== this.requestSeq) return;
      const merged = mergeProductPages(this.data.items, res.items || [], targetPage);
      this.setData({
        items: merged,
        page: res.page || targetPage,
        total: res.total || 0,
        hasMore: Boolean(res.has_more),
        feedLoading: false,
        loadingMore: false,
        feedError: '',
        moreError: '',
        moreErrorDetail: '',
      });
    } catch (err) {
      if (seq !== this.requestSeq) return;
      const msg = err instanceof Error ? err.message : '网络异常';
      if (mode === 'more') {
        this.setData({
          loadingMore: false,
          moreError: '加载失败，点击重试',
          moreErrorDetail: msg,
          retryTargetPage: targetPage,
          retryTargetMode: 'more',
          hasMore: true,
        });
      } else {
        this.setData({
          feedLoading: false,
          loadingMore: false,
          feedError: msg,
          items: [],
          total: 0,
          hasMore: false,
          retryTargetPage: 1,
          retryTargetMode: 'switch',
        });
      }
    } finally {
      if (typeof wx.stopPullDownRefresh === 'function') wx.stopPullDownRefresh();
    }
  },

  onRetryFeed() {
    void this.loadPage(1, 'switch');
  },

  onReachBottom() {
    void this.loadPage(this.data.page + 1, 'more');
  },

  onLoadMore() {
    void this.loadPage(this.data.page + 1, 'more');
  },

  onRetryMore() {
    if (this.data.retryTargetMode === 'more') {
      void this.loadPage(this.data.retryTargetPage, 'more');
    } else {
      void this.loadPage(1, 'switch');
    }
  },

  onSortTap(e: WechatMiniprogram.CustomEvent<{ sortby: 'comprehensive' | 'price' | 'sales' }>) {
    const current = this.data.sort;
    const next = nextSort(current, e.currentTarget.dataset.sortby);
    // 综合已选中再点不重载；无变化时不请求也不提示
    if (next === current) return;
    void this.switchSort(next);
  },

  /**
   * 与商品列表统一：最后一次点击为准；失败原子回退原排序、原列表、计数与滚动位置；
   * 保留排序栏可继续点击，超过 150ms 才在卡片区显示 3 行骨架。
   */
  async switchSort(next: MpSort) {
    const l2 = this.data.activeL2;
    if (!l2) return;
    const base =
      this.sortBase ||
      ({
        sort: this.data.sort,
        sortLabel: this.data.sortLabel,
        items: this.data.items,
        page: this.data.page,
        total: this.data.total,
        hasMore: this.data.hasMore,
        scrollTop: this.lastScrollTop || 0,
      } as {
        sort: MpSort;
        sortLabel: string;
        items: CardViewModel[];
        page: number;
        total: number;
        hasMore: boolean;
        scrollTop: number;
      });
    this.sortBase = base;
    const sortSeq = ++this.sortSeq;
    const seq = ++this.requestSeq;
    let failed = false;
    this.clearSortTimers();
    this.setData({
      sort: next,
      sortLabel: sortLabelOf(next),
      loadingMore: false,
      feedError: '',
      moreError: '',
      moreErrorDetail: '',
      sortSwitching: true,
      sortSkeletonVisible: false,
      listScrollTop: base.scrollTop,
      sortToast: sortToastText(next),
      sortToastKind: '',
    });
    if (base.scrollTop > 0) {
      setTimeout(() => {
        if (sortSeq === this.sortSeq && !failed) this.setData({ listScrollTop: 0 });
      }, 0);
    }
    this.lastScrollTop = 0;
    this.sortToastTimer = setTimeout(() => {
      this.sortToastTimer = null;
      if (sortSeq === this.sortSeq) this.setData({ sortToast: '', sortToastKind: '' });
    }, 1200) as unknown as number;
    this.sortSkeletonTimer = setTimeout(() => {
      this.sortSkeletonTimer = null;
      if (sortSeq === this.sortSeq) this.setData({ sortSkeletonVisible: true });
    }, 150) as unknown as number;

    try {
      const res = await fetchMpProducts({
        category_id: Number(l2.id),
        sort: next,
        page: 1,
        page_size: 20,
      });
      if (seq !== this.requestSeq || sortSeq !== this.sortSeq) return;
      if (this.sortSkeletonTimer !== null) {
        clearTimeout(this.sortSkeletonTimer);
        this.sortSkeletonTimer = null;
      }
      const merged = mergeProductPages([], res.items || [], 1);
      this.sortBase = null;
      this.setData({
        items: merged,
        page: res.page || 1,
        total: res.total || 0,
        hasMore: Boolean(res.has_more),
        feedLoading: false,
        loadingMore: false,
        sortSwitching: false,
        sortSkeletonVisible: false,
        feedError: '',
        moreError: '',
        moreErrorDetail: '',
      });
    } catch {
      if (seq !== this.requestSeq || sortSeq !== this.sortSeq) return;
      failed = true;
      this.clearSortTimers();
      this.sortBase = null;
      this.lastScrollTop = base.scrollTop;
      this.setData({
        sort: base.sort,
        sortLabel: base.sortLabel,
        items: base.items,
        page: base.page,
        total: base.total,
        hasMore: base.hasMore,
        listScrollTop: base.scrollTop,
        feedLoading: false,
        loadingMore: false,
        sortSwitching: false,
        sortSkeletonVisible: false,
        feedError: '',
        moreError: '',
        moreErrorDetail: '',
        sortToast: '切换排序失败，请重试',
        sortToastKind: 'error',
      });
      this.sortToastTimer = setTimeout(() => {
        this.sortToastTimer = null;
        if (sortSeq === this.sortSeq) this.setData({ sortToast: '', sortToastKind: '' });
      }, 2000) as unknown as number;
    }
  },

  onOpenFilter() {
    this.setData({ showFilterSheet: true });
  },

  onCloseFilter() {
    this.setData({ showFilterSheet: false });
  },

  onGoAllProducts() {
    wx.navigateTo({ url: '/pages/product/list' });
  },

  onTapCard(e: WechatMiniprogram.CustomEvent<{ id: number }>) {
    const id = Number(e.currentTarget.dataset.id);
    wx.navigateTo({ url: `/pages/product/detail?id=${id}` });
  },

  onTabTap(e: WechatMiniprogram.CustomEvent<{ navType?: string; navTarget?: string | number }>) {
    if (this.data.addSheetVisible || this.data.showFilterSheet) return;
    handleSharedTabBarTap(e);
  },

  detailCache: {} as Record<number, MpProductDetail>,

  computeAddQtyMeta(product: MpProductDetail, sheetState: ReturnType<typeof computeSheetState>, desiredQty = 1) {
    const sku = product.skus.find((s) => s.id === sheetState.selectedSkuId) || null;
    const stock = sku && sku.available_stock !== null && sku.available_stock !== undefined ? sku.available_stock : null;
    const purchaseLimit = product.purchase_limit || 0;
    const maxQty = cartRowMaxQty({
      available_stock: stock ?? 0,
      purchase_limit: purchaseLimit,
      remaining_purchasable: purchaseLimit > 0 ? purchaseLimit : undefined,
    });
    const qty = Math.min(maxQty, Math.max(1, desiredQty));
    const stockText = stock !== null ? `库存 ${stock} 件` : '库存待确认';
    const limitPart = product.purchase_limit && product.purchase_limit > 0 ? ` · 限购 ${product.purchase_limit} 件` : '';
    return {
      addSheetQty: qty,
      addSheetMaxQty: maxQty,
      addSheetMaxDisabled: qty >= maxQty,
      addSheetQtySub: `${stockText} · 单件最多 99 件${limitPart}`,
    };
  },

  async onAddToCartTap(e: WechatMiniprogram.CustomEvent<{ id?: number }>) {
    const id = Number(e.currentTarget.dataset.id || 0);
    const card = this.data.items.find((c) => c.id === id);
    if (!card || this.data.addBusy) return;
    if (card.addDisabled) {
      wx.showToast({ title: '商品已售罄或已下架，无法加入购物车', icon: 'none', duration: 2400 });
      return;
    }
    this.setData({ addErrorText: '' });
    try {
      const detail = await fetchMpProductDetail(id);
      this.detailCache[id] = detail;
      if (detail.sku_count <= 1 && detail.skus.length <= 1) {
        const sku = detail.skus[0];
        if (!sku) {
          wx.showToast({ title: '商品暂无可售规格', icon: 'none' });
          return;
        }
        this.setData({ addBusy: true });
        const outcome = await addProductSkuToCart(
          { product_id: detail.id, name: detail.name, image_url: detail.main_image_url || card.main_image_url || '' },
          sku,
          1,
        );
        this.handleAddOutcome(outcome.ok, outcome.message, outcome.badgeText);
        return;
      }
      const initIds = alignSelectionToGroups(detail, initialSelectedSku(detail));
      const sheet = computeSheetState(detail, initIds);
      this.setData({
        addSheetVisible: true,
        addSheetProduct: detail,
        addSelectedIds: initIds,
        addGroupViews: buildGroupViews(detail, initIds),
        addSheet: sheet,
        ...this.computeAddQtyMeta(detail, sheet, 1),
      });
    } catch (err) {
      const msg = err instanceof Error ? err.message : '商品信息加载失败，请稍后重试';
      wx.showToast({ title: msg.slice(0, 26), icon: 'none' });
    }
  },

  onCloseAddSheet() {
    if (this.data.addBusy) return;
    this.setData({ addSheetVisible: false, addErrorText: '' });
  },

  onAddSelectValue(e: WechatMiniprogram.CustomEvent<{ groupId?: number; valueId?: number }>) {
    const product = this.data.addSheetProduct;
    if (!product) return;
    const groupId = Number(e.currentTarget.dataset.groupId || 0);
    const valueId = Number(e.currentTarget.dataset.valueId || 0);
    const res = selectSpecValue(product, this.data.addSelectedIds, groupId, valueId);
    if (res.blockedMessage) {
      wx.showToast({ title: res.blockedMessage, icon: 'none' });
      return;
    }
    const sheet = computeSheetState(product, res.nextIds);
    this.setData({
      addSelectedIds: res.nextIds,
      addGroupViews: buildGroupViews(product, res.nextIds),
      addSheet: sheet,
      addErrorText: '',
      ...this.computeAddQtyMeta(product, sheet, this.data.addSheetQty),
    });
  },

  onAddSheetMinus() {
    if (this.data.addSheetQty <= 1) return;
    this.setData({ addSheetQty: this.data.addSheetQty - 1, addSheetMaxDisabled: false });
  },

  onAddSheetPlus() {
    const next = this.data.addSheetQty + 1;
    if (next > this.data.addSheetMaxQty) {
      const stock = Number(this.data.addSheet?.stockText.replace(/[^0-9]/g, '') || 0);
      wx.showToast({ title: cartMaxQtyReason(this.data.addSheetMaxQty, stock), icon: 'none' });
      return;
    }
    this.setData({ addSheetQty: next, addSheetMaxDisabled: next >= this.data.addSheetMaxQty });
  },

  async onConfirmAddSheet() {
    const product = this.data.addSheetProduct;
    const sheet = this.data.addSheet;
    if (!product || !sheet || sheet.confirmDisabled || !sheet.selectedSkuId || this.data.addBusy) return;
    const sku: MpSkuDto | undefined = product.skus.find((s) => s.id === sheet.selectedSkuId);
    if (!sku) return;
    this.setData({ addBusy: true, addErrorText: '' });
    const outcome = await addProductSkuToCart(
      { product_id: product.id, name: product.name, image_url: product.main_image_url || '' },
      sku,
      this.data.addSheetQty,
    );
    this.handleAddOutcome(outcome.ok, outcome.message, outcome.badgeText, true);
  },

  onAddSheetBuyNow() {
    const product = this.data.addSheetProduct;
    const sheet = this.data.addSheet;
    if (!product || !sheet || !sheet.selectedSkuId || sheet.confirmDisabled) return;
    wx.navigateTo({ url: `/pages/order/confirm?id=${product.id}&sku_id=${sheet.selectedSkuId}&qty=${this.data.addSheetQty}` });
  },

  handleAddOutcome(ok: boolean, message: string, badgeText: string, fromSheet = false) {
    if (badgeText) this.setData({ cartBadgeText: badgeText });
    if (ok) {
      this.setData({
        addBusy: false,
        addErrorText: '',
        addSheetVisible: fromSheet ? false : this.data.addSheetVisible,
      });
      wx.showToast({ title: message, icon: 'none', duration: 2400 });
    } else {
      this.setData({
        addBusy: false,
        addErrorText: message,
        addSheetVisible: fromSheet ? true : this.data.addSheetVisible,
      });
      wx.showToast({ title: message.slice(0, 28), icon: 'none', duration: 2600 });
    }
  },
});
