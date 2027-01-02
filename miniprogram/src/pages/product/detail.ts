import { MpApiError, fetchMpProductDetail } from '../../api/request';
import { bindDistribution } from '../../api/distribution';
import { addProductSkuToCart } from '../../api/cart';
import { getAccessToken } from '../../utils/session';
import { cartRowMaxQty } from '../../utils/cart';
import { extractDistFromQuery } from '../../utils/distribution';
import type { MpProductDetail, MpSkuDto } from '../../types';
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
    floatTop: 46,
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
    swiperIndex: 0,
    sheetQty: 1,
    sheetMaxQty: 99,
    sheetMaxDisabled: false,
    addCartBusy: false,
    cartErrorTip: '',
  },

  autoOpenSheet: false,
  presetValueIds: [] as number[],

  onLoad(query: Record<string, string | undefined>) {
    const id = Number(query.id || 0);
    const statusBarHeight = getStatusBarHeight();
    this.setData({ statusBarHeight, floatTop: statusBarHeight + 2, productId: id });
    const dist = extractDistFromQuery(query || {});
    if (dist) void this.handleDistParam(dist);
    this.autoOpenSheet = query.sheet === '1';
    this.presetValueIds = query.valueIds
      ? query.valueIds
          .split(',')
          .map((s) => Number(s))
          .filter((n) => Number.isFinite(n) && n > 0)
      : [];
    if (!id) {
      this.setData({ loading: false, errorKind: 'not_found', errorMessage: '缺少商品 ID 参数' });
      return;
    }
    void this.loadDetail();
  },

  async loadDetail() {
    this.setData({ loading: true, errorKind: '', errorMessage: '' });
    try {
      const product = await fetchMpProductDetail(this.data.productId);
      const selectedIdsInit = alignSelectionToGroups(product, initialSelectedSku(product));
      let selectedIds = selectedIdsInit;
      if (this.presetValueIds.length) {
        selectedIds = product.spec_groups.map((g, i) => {
          const candidate = this.presetValueIds[i];
          return g.values.some((v) => v.id === candidate) ? candidate : selectedIds[i];
        });
      }
      this.applySelection(product, selectedIds, { sheetVisible: this.autoOpenSheet });
    } catch (err) {
      if (err instanceof MpApiError && (err.statusCode === 409 || err.code === 'PRODUCT_OFF_SALE')) {
        this.setData({
          loading: false,
          errorKind: 'off_sale',
          errorMessage: '这件商品已停止销售，去看看其他在售好物吧',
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
    extra: { sheetVisible?: boolean } = {},
  ) {
    const summary = buildDetailSummary(product);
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
      ...this.sheetQtyMeta(product, nextSheet, this.data.sheetQty),
    });
  },

  /** 数量上限：可售规格受库存 / 限购 / 99 约束；库存不足（0 件或售罄）时数量不可调。 */
  sheetQtyMeta(product: MpProductDetail, sheetState: ReturnType<typeof computeSheetState>, desiredQty: number) {
    const sku = product.skus.find((s) => s.id === sheetState.selectedSkuId) || null;
    const stock =
      product.inventory_connected && sku && sku.available_stock !== null && sku.available_stock !== undefined
        ? sku.available_stock
        : null;
    const purchaseLimit = product.purchase_limit || 0;
    const sellable = !sheetState.confirmDisabled;
    const maxQty = sellable
      ? cartRowMaxQty({
          available_stock: stock ?? 0,
          purchase_limit: purchaseLimit,
          remaining_purchasable: purchaseLimit > 0 ? purchaseLimit : undefined,
        })
      : 0;
    const qty = sellable ? Math.min(maxQty, Math.max(1, desiredQty)) : Math.max(1, desiredQty);
    return {
      sheetQty: qty,
      sheetMaxQty: maxQty,
      sheetMaxDisabled: !sellable || qty >= maxQty,
    };
  },

  onSwiperChange(e: WechatMiniprogram.CustomEvent<{ current: number }>) {
    this.setData({ swiperIndex: e.detail.current || 0 });
  },

  onRetry() {
    void this.loadDetail();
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
    this.setData({ sheetVisible: true, cartErrorTip: '' });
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
      cartErrorTip: '',
      sheetQty: 1,
      ...(product && sheet ? this.sheetQtyMeta(product, sheet, 1) : {}),
    });
  },

  onSheetMinusQty() {
    if (this.data.sheet && this.data.sheet.stockInsufficient) return;
    if (this.data.sheetQty <= 1) return;
    const qty = this.data.sheetQty - 1;
    this.setData({ sheetQty: qty, sheetMaxDisabled: qty >= this.data.sheetMaxQty });
  },

  onSheetPlusQty() {
    const sheet = this.data.sheet;
    if (sheet && sheet.stockInsufficient) {
      wx.showToast({ title: '该规格库存不足，请选择其他规格', icon: 'none', duration: 2200 });
      return;
    }
    const next = this.data.sheetQty + 1;
    if (next > this.data.sheetMaxQty) {
      const tip =
        this.data.sheetMaxQty > 0
          ? `库存不足，最多可购 ${this.data.sheetMaxQty} 件`
          : '该规格库存不足，请选择其他规格';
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
      this.setData({ sheetVisible: false });
      wx.showToast({ title: outcome.message, icon: 'none', duration: 1200 });
    } else {
      this.setData({ cartErrorTip: outcome.message });
      wx.showToast({ title: outcome.message.slice(0, 28), icon: 'none', duration: 2000 });
      if (outcome.code === 'CART_SKU_OFF_SHELF' || outcome.code === 'CART_SKU_SOLD_OUT') {
        void this.loadDetail();
      }
    }
  },

  onSheetBuyNow() {
    const product = this.data.product;
    const sheet = this.data.sheet;
    if (!product || !sheet || !sheet.selectedSkuId || sheet.confirmDisabled) {
      wx.showToast({ title: '该规格库存不足，请选择其他规格', icon: 'none' });
      return;
    }
    const sku = this.selectedSheetSku();
    if (!sku || sku.available_stock === 0 || sku.sold_out === true) {
      this.setData({ cartErrorTip: '该规格库存不足，请选择其他规格' });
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

  onBuyNow() {
    const product = this.data.product;
    const sheet = this.data.sheet;
    if (!product || this.data.summary?.bottomSoldOut) return;
    if (!sheet || !sheet.selectedSkuId || sheet.confirmDisabled) {
      this.setData({ sheetVisible: true, cartErrorTip: '' });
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

  /** 保留分销参数归属绑定；详情页不再展示分销提示横幅。 */
  async handleDistParam(dist: string) {
    if (!getAccessToken()) {
      try { wx.setStorageSync('hope.mp.pending_dist', dist); } catch { /* ignore */ }
      return;
    }
    try {
      await bindDistribution(dist);
      try { wx.removeStorageSync('hope.mp.pending_dist'); } catch { /* ignore */ }
    } catch { /* 绑定失败不展示内部错误 */ }
  },
});
