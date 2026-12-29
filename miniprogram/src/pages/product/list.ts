import { fetchMpCategories, fetchMpProductDetail, fetchMpProducts } from '../../api/request';
import { addProductSkuToCart, getCartBadgeText } from '../../api/cart';
import type { MpProductDetail, MpSkuDto, MpSort } from '../../types';
import { mergeProductPages, nextSort, type CardViewModel } from '../../utils/format';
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

Page({
  data: {
    statusBarHeight: 20,
    pageTitle: '商品列表',
    categoryId: '',
    initialCategoryId: '',
    keyword: '',
    sort: 'comprehensive' as MpSort,
    chips: [{ id: '', name: '全部' }] as Array<{ id: string; name: string }>,
    items: [] as CardViewModel[],
    page: 1,
    total: 0,
    hasMore: false,
    salesPending: true,
    inventoryConnected: false,
    loading: true,
    loadingMore: false,
    loadError: '',
    moreError: '',
    moreErrorDetail: '',
    retryTargetPage: 1,
    retryTargetMode: 'more' as 'more' | 'refresh',
    showSalesNote: false,
    cartBadgeText: '',
    navItems: buildSharedTabBar(null, { page: 'product-list' }),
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
    addSuccessTip: '',
  },

  searchTimer: null as number | null,
  requestSeq: 0,

  onLoad(query: Record<string, string | undefined>) {
    const initialCat = query.category_id ? String(query.category_id) : '';
    const title = query.title ? decodeURIComponent(query.title) : '商品列表';
    let keyword = '';
    if (query.keyword) {
      try {
        keyword = decodeURIComponent(query.keyword);
      } catch {
        keyword = query.keyword;
      }
    }
    this.setData({
      statusBarHeight: getStatusBarHeight(),
      categoryId: initialCat,
      initialCategoryId: initialCat,
      pageTitle: title,
      keyword,
    });
    void this.buildChips(initialCat);
    void this.loadPage(1, 'initial');
  },

  onShow() {
    void getCartBadgeText().then((cartBadgeText) => this.setData({ cartBadgeText })).catch(() => {});
    void this.loadTabBar();
  },

  async loadTabBar() {
    const navItems = await loadSharedTabBar({ page: 'product-list', categoryId: this.data.categoryId });
    this.setData({ navItems });
  },

  onUnload() {
    if (this.searchTimer !== null) clearTimeout(this.searchTimer);
  },

  onPullDownRefresh() {
    void this.loadPage(1, 'refresh');
  },

  onReachBottom() {
    void this.loadMore();
  },

  async buildChips(initialCat: string) {
    try {
      const res = await fetchMpCategories();
      const tree = res.items || [];
      let groupChildren = tree.flatMap((n) => n.children);
      if (initialCat) {
        for (const parent of tree) {
          if (parent.children.some((c) => String(c.id) === initialCat)) {
            groupChildren = parent.children;
            break;
          }
        }
      }
      this.setData({
        chips: [{ id: '', name: '全部' }, ...groupChildren.map((c) => ({ id: String(c.id), name: c.name }))],
      });
    } catch {
      // chips are optional enhancement; list itself still renders
    }
  },

  async loadPage(targetPage: number, mode: 'initial' | 'refresh' | 'more') {
    if (mode === 'more') {
      if (this.data.loading || this.data.loadingMore || !this.data.hasMore) return;
      this.setData({ loadingMore: true, moreError: '' });
    } else if (mode === 'initial') {
      this.setData({ loading: true, loadError: '', moreError: '' });
    } else {
      this.setData({ moreError: '' });
    }

    const seq = ++this.requestSeq;
    try {
      const res = await fetchMpProducts({
        category_id: this.data.categoryId ? Number(this.data.categoryId) : undefined,
        keyword: this.data.keyword,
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
        salesPending: Boolean(res.sales_pending),
        inventoryConnected: Boolean(res.inventory_connected),
        loading: false,
        loadingMore: false,
        loadError: '',
        moreError: '',
        moreErrorDetail: '',
      });
    } catch (err) {
      if (seq !== this.requestSeq) return;
      const msg = err instanceof Error ? err.message : '网络异常';
      if (mode === 'initial' && this.data.items.length === 0) {
        this.setData({ loading: false, loadError: msg, loadingMore: false });
      } else {
        // 保留已加载内容，展示「加载失败，点击重试」
        this.setData({
          loading: false,
          loadingMore: false,
          moreError: '加载失败，点击重试',
          moreErrorDetail: msg,
          retryTargetPage: mode === 'more' ? targetPage : 1,
          retryTargetMode: mode === 'more' ? 'more' : 'refresh',
          hasMore: true,
        });
      }
    } finally {
      if (typeof wx.stopPullDownRefresh === 'function') wx.stopPullDownRefresh();
    }
  },

  loadMore() {
    return this.loadPage(this.data.page + 1, 'more');
  },

  onLoadMore() {
    void this.loadPage(this.data.page + 1, 'more');
  },

  onRetryInitial() {
    this.setData({ items: [], hasMore: false });
    void this.loadPage(1, 'initial');
  },

  onRetryMore() {
    void this.loadPage(this.data.retryTargetPage, this.data.retryTargetMode);
  },

  onSearchInput(e: WechatMiniprogram.CustomEvent<{ value: string }>) {
    const value = e.detail.value;
    this.setData({ keyword: value });
    if (this.searchTimer !== null) clearTimeout(this.searchTimer);
    this.searchTimer = setTimeout(() => {
      void this.loadPage(1, this.data.items.length ? 'refresh' : 'initial');
    }, 350) as unknown as number;
  },

  onSearchConfirm() {
    if (this.searchTimer !== null) clearTimeout(this.searchTimer);
    void this.loadPage(1, this.data.items.length ? 'refresh' : 'initial');
  },

  onClearSearch() {
    if (this.searchTimer !== null) clearTimeout(this.searchTimer);
    this.setData({ keyword: '' });
    void this.loadPage(1, this.data.items.length ? 'refresh' : 'initial');
  },

  onSortTap(e: WechatMiniprogram.CustomEvent<{ sortby: 'comprehensive' | 'price' | 'sales' }>) {
    const next = nextSort(this.data.sort, e.currentTarget.dataset.sortby);
    if (next === this.data.sort) return;
    this.setData({
      sort: next,
      showSalesNote: next === 'sales',
    });
    void this.loadPage(1, this.data.items.length ? 'refresh' : 'initial');
  },

  onChipTap(e: WechatMiniprogram.CustomEvent<{ catId: string }>) {
    const catId = e.currentTarget.dataset.catId || '';
    if (catId === this.data.categoryId) return;
    this.setData({ categoryId: catId });
    void this.loadTabBar();
    void this.loadPage(1, this.data.items.length ? 'refresh' : 'initial');
  },

  onEmptyPrimary() {
    if (this.data.keyword.trim()) {
      this.onClearSearch();
      return;
    }
    this.onResetCategory();
  },

  onResetCategory() {
    this.setData({ categoryId: '', keyword: '' });
    void this.loadPage(1, 'initial');
  },

  onBack() {
    const pages = typeof getCurrentPages === 'function' ? getCurrentPages() : [];
    if (pages.length > 1) {
      wx.navigateBack({ delta: 1 });
    } else {
      // 商品列表为独立页面：无上一页时回首页，不跳转分类页
      wx.reLaunch({ url: '/pages/index/index' });
    }
  },

  onBackHome() {
    wx.reLaunch({ url: '/pages/index/index' });
  },

  onTapCard(e: WechatMiniprogram.CustomEvent<{ id: number }>) {
    const id = Number(e.currentTarget.dataset.id);
    wx.navigateTo({ url: `/pages/product/detail?id=${id}` });
  },

  onTabTap(e: WechatMiniprogram.CustomEvent<{ navType?: string; navTarget?: string | number }>) {
    if (this.data.addSheetVisible) return;
    handleSharedTabBarTap(e);
  },

  listDetailCache: {} as Record<number, MpProductDetail>,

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
    this.setData({ addErrorText: '', addSuccessTip: '' });
    try {
      const detail = await fetchMpProductDetail(id);
      this.listDetailCache[id] = detail;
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
      this.setData({ addSuccessTip: `商品信息加载失败：${msg}` });
    }
  },

  onCloseAddSheet() {
    if (this.data.addBusy) return;
    this.setData({ addSheetVisible: false, addErrorText: '' });
  },

  onDismissAddTip() {
    this.setData({ addSuccessTip: '' });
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
        addSuccessTip: message,
        addSheetVisible: fromSheet ? false : this.data.addSheetVisible,
      });
      wx.showToast({ title: message, icon: 'none', duration: 2400 });
    } else {
      this.setData({
        addBusy: false,
        addErrorText: message,
        addSuccessTip: message,
        addSheetVisible: fromSheet ? true : this.data.addSheetVisible,
      });
      wx.showToast({ title: message.slice(0, 28), icon: 'none', duration: 2600 });
    }
  },
});
