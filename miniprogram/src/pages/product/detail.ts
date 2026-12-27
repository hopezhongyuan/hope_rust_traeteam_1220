import { MpApiError, fetchMpCategories, fetchMpProductDetail } from '../../api/request';
import { bindDistribution } from '../../api/distribution';
import { addProductSkuToCart, getCartBadgeText } from '../../api/cart';
import { getAccessToken } from '../../utils/session';
import { cartMaxQtyReason, cartRowMaxQty } from '../../utils/cart';
import { bindNoticeFromResponse, distMpErrorMessage, extractDistFromQuery } from '../../utils/distribution';
import type { MpCategoryNode, MpProductDetail, MpSkuDto } from '../../types';
import { findCategoryPath } from '../../utils/format';
import {
  alignSelectionToGroups,
  buildDetailSummary,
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
    productId: 0,
    loading: true,
    errorKind: '',
    errorMessage: '',
    product: null as MpProductDetail | null,
    summary: null as ReturnType<typeof buildDetailSummary> | null,
    groupViews: [] as ReturnType<typeof buildGroupViews>,
    sheet: null as ReturnType<typeof computeSheetState> | null,
    selectedIds: [] as number[],
    sheetVisible: false,
    chosenSummary: '',
    hasChosenSpec: false,
    swiperIndex: 0,
    distBanner: '',
    distBannerKind: 'info',
    sheetMode: 'select' as 'select' | 'cart',
    sheetQty: 1,
    sheetMaxQty: 99,
    sheetMaxDisabled: false,
    sheetQtySub: '单件最多 99 件',
    cartBadgeText: '',
    addCartBusy: false,
    cartErrorTip: '',
    cartSuccessTip: '',
  },

  autoOpenSheet: false,
  presetValueIds: [] as number[],
  categoryTree: [] as MpCategoryNode[],
  distBoundThisPage: false,

  onLoad(query: Record<string, string | undefined>) {
    const id = Number(query.id || 0);
    const dist = extractDistFromQuery(query || {});
    if (dist) void this.handleDistParam(dist);
    this.autoOpenSheet = query.sheet === '1';
    this.presetValueIds = query.valueIds
      ? query.valueIds
          .split(',')
          .map((s) => Number(s))
          .filter((n) => Number.isFinite(n) && n > 0)
      : [];
    this.setData({ statusBarHeight: getStatusBarHeight(), productId: id });
    void getCartBadgeText().then((cartBadgeText) => this.setData({ cartBadgeText })).catch(() => {});
    if (!id) {
      this.setData({ loading: false, errorKind: 'not_found', errorMessage: '缺少商品 ID 参数' });
      return;
    }
    void this.loadDetail();
  },

  async loadDetail() {
    this.setData({ loading: true, errorKind: '', errorMessage: '' });
    try {
      const [product, catRes] = await Promise.all([
        fetchMpProductDetail(this.data.productId),
        fetchMpCategories().catch(() => null),
      ]);
      if (catRes && catRes.items) this.categoryTree = catRes.items;
      const selectedIdsInit = alignSelectionToGroups(product, initialSelectedSku(product));
      let selectedIds = selectedIdsInit;
      if (this.presetValueIds.length) {
        selectedIds = product.spec_groups.map((g, i) => {
          const candidate = this.presetValueIds[i];
          return g.values.some((v) => v.id === candidate) ? candidate : selectedIds[i];
        });
      }
      this.applySelection(product, selectedIds, {
        sheetVisible: this.autoOpenSheet,
        chosenSummary: '',
        hasChosenSpec: false,
      });
    } catch (err) {
      if (err instanceof MpApiError && (err.statusCode === 409 || err.code === 'PRODUCT_OFF_SALE')) {
        this.setData({
          loading: false,
          errorKind: 'off_sale',
          errorMessage: '该商品已下架，暂时无法在小程序浏览购买，可返回分类查看其他在售商品。',
        });
      } else if (err instanceof MpApiError && err.statusCode === 404) {
        this.setData({ loading: false, errorKind: 'not_found', errorMessage: err.message || '商品不存在或已删除' });
      } else {
        this.setData({
          loading: false,
          errorKind: 'network',
          errorMessage: err instanceof Error ? err.message : '网络异常，请稍后重试',
        });
      }
    }
  },

  applySelection(
    product: MpProductDetail,
    selectedIds: number[],
    extra: { sheetVisible?: boolean; chosenSummary?: string; hasChosenSpec?: boolean } = {},
  ) {
    const categoryPath = this.categoryTree.length ? findCategoryPath(this.categoryTree, product.category_id) : '精选分类';
    const summary = buildDetailSummary(product, categoryPath);
    const nextSheet = computeSheetState(product, selectedIds);
    this.setData({
      product,
      summary,
      loading: false,
      errorKind: '',
      selectedIds,
      groupViews: buildGroupViews(product, selectedIds),
      sheet: nextSheet,
      sheetVisible: extra.sheetVisible !== undefined ? extra.sheetVisible : this.data.sheetVisible,
      chosenSummary: extra.chosenSummary !== undefined ? extra.chosenSummary : this.data.chosenSummary,
      hasChosenSpec: extra.hasChosenSpec !== undefined ? extra.hasChosenSpec : this.data.hasChosenSpec,
      ...this.sheetQtyMeta(product, nextSheet, this.data.sheetQty),
    });
  },

  sheetQtyMeta(product: MpProductDetail, sheetState: ReturnType<typeof computeSheetState>, desiredQty: number) {
    const sku = product.skus.find((s) => s.id === sheetState.selectedSkuId) || null;
    const stock = sku && sku.available_stock !== null && sku.available_stock !== undefined ? sku.available_stock : null;
    const purchaseLimit = product.purchase_limit || 0;
    const maxQty = cartRowMaxQty({
      available_stock: stock ?? 0,
      purchase_limit: purchaseLimit,
      remaining_purchasable: purchaseLimit > 0 ? purchaseLimit : undefined,
    });
    const qty = Math.min(maxQty, Math.max(1, desiredQty));
    const stockText = stock !== null ? `库存 ${stock} 件` : '库存以服务端为准';
    const limitPart = product.purchase_limit && product.purchase_limit > 0 ? ` · 每人限购 ${product.purchase_limit} 件` : '';
    return {
      sheetQty: qty,
      sheetMaxQty: maxQty,
      sheetMaxDisabled: qty >= maxQty,
      sheetQtySub: `${stockText} · 单件最多 99 件${limitPart}`,
    };
  },

  onSwiperChange(e: WechatMiniprogram.CustomEvent<{ current: number }>) {
    this.setData({ swiperIndex: e.detail.current || 0 });
  },

  onRetry() {
    void this.loadDetail();
  },

  onShow() {
    void getCartBadgeText().then((cartBadgeText) => this.setData({ cartBadgeText })).catch(() => {});
  },

  onBack() {
    const pages = typeof getCurrentPages === 'function' ? getCurrentPages() : [];
    if (pages.length > 1) wx.navigateBack({ delta: 1 });
    else wx.redirectTo({ url: '/pages/category/index' });
  },

  onBackCategory() {
    wx.redirectTo({ url: '/pages/category/index' });
  },

  onOpenSheet() {
    if (this.data.summary && this.data.summary.bottomSoldOut) return;
    this.setData({ sheetVisible: true, sheetMode: 'select', cartErrorTip: '' });
  },

  onAddCartEntry() {
    if (this.data.summary && this.data.summary.bottomSoldOut) {
      wx.showToast({ title: '商品已售罄或已下架，无法加入购物车', icon: 'none' });
      return;
    }
    const product = this.data.product;
    const sheet = this.data.sheet;
    this.setData({
      sheetVisible: true,
      sheetMode: 'cart',
      cartErrorTip: '',
      cartSuccessTip: '',
      sheetQty: 1,
      ...(product && sheet ? this.sheetQtyMeta(product, sheet, 1) : {}),
    });
  },

  onGoCart() {
    wx.navigateTo({ url: '/pages/cart/index' });
  },

  onDismissCartTip() {
    this.setData({ cartSuccessTip: '', cartErrorTip: '' });
  },

  onSheetMinusQty() {
    if (this.data.sheetQty <= 1) return;
    const qty = this.data.sheetQty - 1;
    this.setData({ sheetQty: qty, sheetMaxDisabled: false });
  },

  onSheetPlusQty() {
    const product = this.data.product;
    const next = this.data.sheetQty + 1;
    if (next > this.data.sheetMaxQty) {
      const sku = this.selectedSheetSku();
      const stock = sku && sku.available_stock !== null && sku.available_stock !== undefined ? sku.available_stock : 0;
      const tip = cartMaxQtyReason(this.data.sheetMaxQty, stock, product?.purchase_limit || 0);
      wx.showToast({ title: tip, icon: 'none', duration: 2200 });
      return;
    }
    this.setData({ sheetQty: next, sheetMaxDisabled: next >= this.data.sheetMaxQty });
  },

  selectedSheetSku(): MpSkuDto | null {
    const product = this.data.product;
    const sheet = this.data.sheet;
    if (!product || !sheet || !sheet.selectedSkuId) return null;
    return product.skus.find((s) => s.id === sheet.selectedSkuId) || null;
  },

  async onSheetAddCart() {
    if (this.data.addCartBusy) return;
    const product = this.data.product;
    const sheet = this.data.sheet;
    if (!product || !sheet || sheet.confirmDisabled) {
      wx.showToast({ title: sheet?.alertText || '请选择有货规格后再加入购物车', icon: 'none' });
      return;
    }
    const sku = this.selectedSheetSku();
    if (!sku) {
      wx.showToast({ title: '请选择完整规格后再加入购物车', icon: 'none' });
      return;
    }
    this.setData({ addCartBusy: true, cartErrorTip: '' });
    const outcome = await addProductSkuToCart(
      { product_id: product.id, name: product.name, image_url: product.main_image_url || '' },
      sku,
      this.data.sheetQty,
    );
    this.setData({ addCartBusy: false });
    if (outcome.ok) {
      this.setData({
        sheetVisible: false,
        cartSuccessTip: outcome.message,
        ...(outcome.badgeText ? { cartBadgeText: outcome.badgeText } : {}),
        hasChosenSpec: true,
        chosenSummary: `${sheet.selectedText} · 库存 ${sheet.stockText}`,
      });
      wx.showToast({ title: outcome.message, icon: 'none', duration: 2400 });
    } else {
      if (outcome.badgeText) this.setData({ cartBadgeText: outcome.badgeText });
      this.setData({ cartErrorTip: outcome.message });
      wx.showToast({ title: outcome.message.slice(0, 28), icon: 'none', duration: 2600 });
      if (outcome.code === 'CART_SKU_OFF_SHELF' || outcome.code === 'CART_SKU_SOLD_OUT') {
        void this.loadDetail();
      }
    }
  },

  onSheetBuyNow() {
    const product = this.data.product;
    const sheet = this.data.sheet;
    if (!product || !sheet || !sheet.selectedSkuId || sheet.confirmDisabled) return;
    const sku = this.selectedSheetSku();
    if (!sku || sku.available_stock === 0 || sku.sold_out === true) {
      this.setData({ cartErrorTip: '该规格已售罄，请选择其他规格' });
      return;
    }
    this.setData({ sheetVisible: false });
    wx.navigateTo({ url: `/pages/order/confirm?id=${product.id}&sku_id=${sku.id}&qty=${this.data.sheetQty}` });
  },

  onCloseSheet() {
    this.setData({ sheetVisible: false });
  },

  onSelectValue(e: WechatMiniprogram.CustomEvent<{ groupId: number; valueId: number }>) {
    const product = this.data.product;
    if (!product) return;
    const { groupId, valueId } = e.currentTarget.dataset;
    const res = selectSpecValue(product, this.data.selectedIds, Number(groupId), Number(valueId));
    if (res.blockedMessage) {
      wx.showToast({ title: res.blockedMessage, icon: 'none' });
      return;
    }
    this.applySelection(product, res.nextIds);
    this.setData({ cartErrorTip: '' });
  },

  onConfirmSpec() {
    const { product, sheet } = this.data;
    if (!product || !sheet || sheet.confirmDisabled) return;
    const stockNote = product.inventory_connected ? `库存 ${sheet.stockText}` : '08 库存未联通，库存待确认';
    this.setData({
      sheetVisible: false,
      hasChosenSpec: true,
      chosenSummary: `${sheet.selectedText} · ${stockNote}`,
    });
    wx.showToast({
      title: product.inventory_connected ? '规格已选择，可立即购买' : '已选规格；08 库存未联通',
      icon: 'none',
    });
  },

  onBuyNow() {
    const product = this.data.product;
    const sheet = this.data.sheet;
    if (!product || this.data.summary?.bottomSoldOut) return;
    if (!sheet || !sheet.selectedSkuId || sheet.confirmDisabled) {
      this.setData({ sheetVisible: true });
      wx.showToast({ title: '请先选择有货规格', icon: 'none' });
      return;
    }
    const sku = product.skus.find((s) => s.id === sheet.selectedSkuId);
    if (!sku) {
      wx.showToast({ title: '请选择购买规格', icon: 'none' });
      return;
    }
    if (sku.available_stock !== null && sku.available_stock !== undefined && sku.available_stock <= 0) {
      this.setData({ sheetVisible: true });
      return;
    }
    wx.navigateTo({ url: `/pages/order/confirm?id=${product.id}&sku_id=${sku.id}&qty=1` });
  },

  async handleDistParam(dist: string) {
    if (!getAccessToken()) {
      try { wx.setStorageSync('hope.mp.pending_dist', dist); } catch { /* ignore */ }
      this.setData({ distBanner: `已识别推广码 ${dist}，登录后进入分销中心将自动校验归属绑定`, distBannerKind: 'info' });
      return;
    }
    try {
      const res = await bindDistribution(dist);
      this.distBoundThisPage = true;
      const n = bindNoticeFromResponse(res);
      try { wx.removeStorageSync('hope.mp.pending_dist'); } catch { /* ignore */ }
      this.setData({ distBanner: n.text, distBannerKind: n.kind });
    } catch (err) {
      this.setData({ distBanner: distMpErrorMessage(err), distBannerKind: 'error' });
    }
  },

  onDismissDistBanner() {
    this.setData({ distBanner: '' });
  },

  onShareTap() {
    if (!getAccessToken()) {
      wx.showToast({ title: '请先登录后生成专属推广链接', icon: 'none' });
      return;
    }
    wx.navigateTo({ url: `/pages/distribution/share?product_id=${this.data.productId}` });
  },

  onStubService(e: WechatMiniprogram.CustomEvent<{ type: string }>) {
    const type = e.currentTarget.dataset.type;
    wx.showToast({ title: type === 'shop' ? '店铺装修模块未开发（06）' : '在线客服模块未开发', icon: 'none' });
  },
});
