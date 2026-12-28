import { getStatusBarHeight } from '../../utils/userFormat';
import { formatCents } from '../../utils/format';
import { getAccessToken } from '../../utils/session';
import { buildSharedTabBar, handleSharedTabBarTap, loadSharedTabBar } from '../../utils/tabBar';
import {
  CART_QTY_MAX,
  buildCartSummary,
  buildCartCheckoutUrl,
  cartErrorMessage,
  cartMaxQtyReason,
  cartRowMaxQty,
  formatCartBadge,
  guestItemMaxQty,
  guestItemValid,
  guestValidQty,
  readGuestCartStorage,
  removeGuestItemsBySku,
  updateGuestItemQty,
  writeGuestCartStorage,
  type CartRowViewModel,
  type GuestCartItem,
} from '../../utils/cart';
import {
  clearMpCartInvalid,
  consumeLastMergeNotice,
  consumeMergeFailurePending,
  ensureGuestCartMerged,
  fetchMpCart,
  refreshGuestCartStatus,
  removeMpCartItems,
  selectAllMpCart,
  setMpCartItemSelected,
  updateMpCartItemQty,
  type CartItemView,
  type CartSummaryView,
} from '../../api/cart';

const SWIPE_DELETE_WIDTH = -80;

function toServerRow(item: CartItemView): CartRowViewModel {
  const maxQty = item.valid
    ? cartRowMaxQty({
        available_stock: item.available_stock,
        purchase_limit: item.purchase_limit,
        remaining_purchasable: item.remaining_purchasable,
      })
    : item.qty;
  return {
    sku_id: item.sku_id,
    product_id: item.product_id,
    product_name: item.product_name,
    spec_text: item.spec_text || '默认规格',
    image_url: item.image_url || '',
    price_cents: item.price_cents,
    priceText: formatCents(item.price_cents),
    qty: item.qty,
    selected: Boolean(item.valid && item.selected),
    valid: Boolean(item.valid),
    invalid_label: item.valid ? '' : item.invalid_label || (item.invalid_reason === 'sold_out' ? '已售罄' : '已下架'),
    available_stock: item.available_stock,
    purchase_limit: item.purchase_limit || 0,
    maxQty,
    minusDisabled: !item.valid || item.qty <= 1,
    plusDisabled: !item.valid || item.qty >= maxQty,
    limitTip: cartMaxQtyReason(maxQty, item.available_stock, item.purchase_limit || 0),
    limitText: item.purchase_limit > 0 ? `限购 ${item.purchase_limit} 件` : '',
    refTag: '',
    swipeX: 0,
  };
}

function toGuestRow(item: GuestCartItem, unchecked: Set<number>): CartRowViewModel {
  const valid = guestItemValid(item);
  const maxQty = guestItemMaxQty(item);
  return {
    sku_id: item.sku_id,
    product_id: item.snapshot.product_id,
    product_name: item.snapshot.name || `商品 #${item.sku_id}`,
    spec_text: item.snapshot.spec_text || '默认规格',
    image_url: item.snapshot.image_url || '',
    price_cents: item.snapshot.price_cents,
    priceText: formatCents(item.snapshot.price_cents),
    qty: item.qty,
    selected: valid && !unchecked.has(item.sku_id),
    valid,
    invalid_label: valid ? '' : item.snapshot.valid_hint === 'sold_out' ? '已售罄' : '已下架',
    available_stock: item.snapshot.available_stock ?? 0,
    purchase_limit: 0,
    maxQty,
    minusDisabled: !valid || item.qty <= 1,
    plusDisabled: !valid || item.qty >= maxQty,
    limitTip: cartMaxQtyReason(maxQty, item.snapshot.available_stock || 0),
    limitText: '',
    refTag: '参考价',
    swipeX: 0,
  };
}

function applyLocalSummary(rows: CartRowViewModel[]) {
  const s = buildCartSummary(rows);
  return {
    summarySelectedQty: s.selectedQty,
    summaryAmountText: s.selectedAmountText,
    allSelected: s.allSelected,
  };
}

Page({
  data: {
    statusBarHeight: 20,
    isLoggedIn: false,
    loading: true,
    loadingMore: false,
    loadError: '',
    validRows: [] as CartRowViewModel[],
    invalidRows: [] as CartRowViewModel[],
    hasMore: false,
    page: 1,
    summarySelectedQty: 0,
    summaryAmountText: '¥0.00',
    allSelected: false,
    cartBadgeText: '',
    navItems: buildSharedTabBar(null, { page: 'cart' }),
    guestSkuCount: 0,
    mergeState: 'idle' as 'idle' | 'merging' | 'failed',
    mergeNotice: '',
    adjustNotice: '',
    actionTip: '',
    actionTipKind: 'info' as 'info' | 'error',
    clearConfirmVisible: false,
    clearBusy: false,
    swipeSkuId: 0,
  },

  loadedOnce: false,
  allLoadedCount: 0,
  guestUnchecked: undefined as unknown as Set<number>,
  autoMergeAttempted: false,
  touchStartX: 0,
  touchStartY: 0,
  touchBaseOffset: 0,
  touchSkuId: 0,
  touchTracking: false,

  onLoad() {
    this.guestUnchecked = new Set<number>();
    this.setData({ statusBarHeight: getStatusBarHeight() });
    void this.loadCart('initial');
  },

  onShow() {
    if (this.loadedOnce) void this.syncOnShow();
    void this.loadTabBar();
  },

  async loadTabBar() {
    const navItems = await loadSharedTabBar({ page: 'cart' });
    this.setData({ navItems });
  },

  onPullDownRefresh() {
    void this.loadCart('refresh').finally(() => {
      if (typeof wx.stopPullDownRefresh === 'function') wx.stopPullDownRefresh();
    });
  },

  onReachBottom() {
    void this.loadCart('more');
  },

  onUnload() {
    this.touchTracking = false;
  },

  async syncOnShow() {
    const loggedIn = Boolean(getAccessToken());
    if (loggedIn !== this.data.isLoggedIn) {
      this.autoMergeAttempted = false;
      await this.loadCart('refresh');
      return;
    }
    if (loggedIn) {
      const localNotice = consumeLastMergeNotice();
      if (localNotice) this.setData({ mergeNotice: localNotice });
      await this.loadCart('refresh');
    } else {
      await this.loadCart('refresh');
    }
  },

  async runAutoMergeIfNeeded(): Promise<void> {
    if (!getAccessToken()) return;
    if (consumeMergeFailurePending()) {
      this.autoMergeAttempted = true;
      this.setData({ mergeState: 'failed' });
      return;
    }
    if (this.autoMergeAttempted) return;
    if (!readGuestCartStorage().length) return;
    this.autoMergeAttempted = true;
    this.setData({ mergeState: 'merging', actionTip: '' });
    const outcome = await ensureGuestCartMerged();
    if (outcome.ok) {
      this.setData({ mergeState: 'idle', mergeNotice: outcome.message || '' });
    } else {
      this.setData({ mergeState: 'failed', mergeNotice: '' });
      this.showActionTip(outcome.message || '合并失败，点击重试', 'error');
    }
  },

  async loadCart(mode: 'initial' | 'refresh' | 'more') {
    if (mode === 'initial') this.setData({ loading: true, loadError: '' });
    const loggedIn = Boolean(getAccessToken());
    this.setData({ isLoggedIn: loggedIn });
    try {
      if (!loggedIn) {
        const raw = readGuestCartStorage();
        const items = await refreshGuestCartStatus(raw);
        writeGuestCartStorage(items);
        const validRows = items.filter((i) => guestItemValid(i)).map((i) => toGuestRow(i, this.guestUnchecked));
        const invalidRows = items.filter((i) => !guestItemValid(i)).map((i) => toGuestRow(i, this.guestUnchecked));
        const allRows = [...validRows, ...invalidRows];
        this.allLoadedCount = items.length;
        this.loadedOnce = true;
        this.setData({
          loading: false,
          loadError: '',
          validRows,
          invalidRows,
          hasMore: false,
          page: 1,
          guestSkuCount: items.length,
          cartBadgeText: formatCartBadge(guestValidQty(items)),
          ...applyLocalSummary(allRows),
        });
        return;
      }

      if (mode !== 'more') {
        await this.runAutoMergeIfNeeded();
        const localNotice = consumeLastMergeNotice();
        if (localNotice && !this.data.mergeNotice) this.setData({ mergeNotice: localNotice });
      }

      const targetPage = mode === 'more' ? this.data.page + 1 : 1;
      if (mode === 'more') {
        if (this.data.loadingMore || !this.data.hasMore) return;
        this.setData({ loadingMore: true });
      }
      const res = await fetchMpCart({ page: targetPage, page_size: 20 });
      const prevItems: CartItemView[] = mode === 'more' ? this.prevRawItems() : [];
      const mergedItems = mode === 'more' ? [...prevItems, ...res.items] : res.items;
      const allRows = mergedItems.map(toServerRow);
      const validRows = allRows.filter((r) => r.valid);
      const invalidRows = allRows.filter((r) => !r.valid);
      this.allLoadedCount = mergedItems.length;
      this.rawPageItems = mergedItems;
      this.loadedOnce = true;

      const adjustNotice = (res.adjustments || [])
        .map((a) => (a.reason === 'stock' ? `库存仅剩 ${a.qty} 件，数量已调整` : a.message))
        .join('；');
      const patch: Record<string, unknown> = {
        loading: false,
        loadingMore: false,
        loadError: '',
        validRows,
        invalidRows,
        hasMore: Boolean(res.has_more),
        page: res.page || targetPage,
        guestSkuCount: itemsCountForSummary(res.summary),
        cartBadgeText: formatCartBadge(res.summary.valid_qty),
        summarySelectedQty: res.summary.selected_qty,
        summaryAmountText: formatCents(res.summary.selected_amount_cents),
        allSelected: Boolean(res.summary.all_selected && res.summary.valid_count > 0),
      };
      if (mode !== 'more' && adjustNotice) {
        patch.adjustNotice = adjustNotice;
        wx.showToast({ title: adjustNotice.slice(0, 28), icon: 'none', duration: 2600 });
      }
      this.setData(patch);
    } catch (err) {
      this.loadedOnce = true;
      const msg = cartErrorMessage(err, '购物车加载失败');
      if (mode === 'more') {
        this.setData({ loading: false, loadingMore: false });
        wx.showToast({ title: '加载更多失败，点击重试', icon: 'none' });
      } else if (this.data.validRows.length || this.data.invalidRows.length) {
        this.setData({ loading: false });
        wx.showToast({ title: msg.slice(0, 28), icon: 'none', duration: 2600 });
        this.showActionTip(msg, 'error');
      } else {
        this.setData({ loading: false, loadError: msg });
      }
    } finally {
      if (typeof wx.stopPullDownRefresh === 'function') wx.stopPullDownRefresh();
    }
  },

  rawPageItems: [] as CartItemView[],

  prevRawItems(): CartItemView[] {
    return this.rawPageItems || [];
  },

  onLoadMore() {
    void this.loadCart('more');
  },

  onRefreshTap() {
    void this.loadCart('refresh');
  },

  onRetryInitial() {
    void this.loadCart('initial');
  },

  async onRetryMerge() {
    if (this.data.mergeState === 'merging') return;
    this.setData({ mergeState: 'merging' });
    const outcome = await ensureGuestCartMerged();
    if (outcome.ok) {
      this.setData({ mergeState: 'idle', mergeNotice: outcome.message || '', actionTip: '' });
      await this.loadCart('refresh');
    } else {
      this.setData({ mergeState: 'failed' });
      this.showActionTip(outcome.message || '合并失败，点击重试', 'error');
      wx.showToast({ title: '合并失败，点击重试', icon: 'none' });
    }
  },

  showActionTip(text: string, kind: 'info' | 'error' = 'info') {
    this.setData({ actionTip: text, actionTipKind: kind });
  },

  onDismissTip() {
    this.setData({ actionTip: '', adjustNotice: '' });
  },

  onDismissMergeNotice() {
    this.setData({ mergeNotice: '' });
  },

  recomputeLocalSummary(validRows: CartRowViewModel[]) {
    const summaryRows = [...validRows, ...this.data.invalidRows];
    return applyLocalSummary(summaryRows);
  },

  async syncSummaryFromServer() {
    try {
      const res = await fetchMpCart({ page: 1, page_size: 1 });
      this.applyServerSummary(res.summary);
    } catch { /* 汇总同步失败时保留本地乐观汇总 */ }
  },

  applyServerSummary(s: CartSummaryView) {
    this.setData({
      summarySelectedQty: s.selected_qty,
      summaryAmountText: formatCents(s.selected_amount_cents),
      allSelected: Boolean(s.all_selected && s.valid_count > 0),
      cartBadgeText: formatCartBadge(s.valid_qty),
      guestSkuCount: s.valid_count + s.invalid_count,
    });
  },

  onToggleSelect(e: WechatMiniprogram.CustomEvent<{ skuId?: number }>) {
    const skuId = Number(e.currentTarget.dataset.skuId || e.currentTarget.dataset.sku_id || 0);
    const row = this.data.validRows.find((r) => r.sku_id === skuId);
    if (!row) return;
    const nextSelected = !row.selected;
    const nextValid = this.data.validRows.map((r) => (r.sku_id === skuId ? { ...r, selected: nextSelected } : r));
    this.setData({ validRows: nextValid, ...this.recomputeLocalSummary(nextValid), actionTip: '' });
    if (!this.data.isLoggedIn) {
      if (nextSelected) this.guestUnchecked.delete(skuId);
      else this.guestUnchecked.add(skuId);
      return;
    }
    void setMpCartItemSelected(skuId, nextSelected)
      .then((res) => this.applyServerSummary(res.summary))
      .catch((err) => {
        const rollback = this.data.validRows.map((r) => (r.sku_id === skuId ? { ...r, selected: !nextSelected } : r));
        this.setData({ validRows: rollback, ...this.recomputeLocalSummary(rollback) });
        const msg = cartErrorMessage(err, '勾选未保存');
        this.showActionTip(msg, 'error');
        wx.showToast({ title: msg.slice(0, 28), icon: 'none', duration: 2600 });
      });
  },

  onInvalidSelectTap() {
    const msg = cartErrorMessage({ code: 'CART_ITEM_INVALID' });
    this.showActionTip(msg, 'error');
    wx.showToast({ title: '失效商品不可勾选，不计入合计', icon: 'none' });
  },

  onToggleSelectAll() {
    if (!this.data.validRows.length) {
      wx.showToast({ title: '暂无有效商品可勾选', icon: 'none' });
      return;
    }
    const next = !this.data.allSelected;
    const nextValid = this.data.validRows.map((r) => ({ ...r, selected: next }));
    this.setData({ validRows: nextValid, ...this.recomputeLocalSummary(nextValid), actionTip: '' });
    if (!this.data.isLoggedIn) {
      this.guestUnchecked.clear();
      if (!next) for (const r of nextValid) this.guestUnchecked.add(r.sku_id);
      return;
    }
    void selectAllMpCart(next)
      .then((res) => {
        const nextRows = this.data.validRows.map((r) => ({ ...r, selected: next }));
        this.setData({ validRows: nextRows });
        this.applyServerSummary(res.summary);
      })
      .catch((err) => {
        const rollback = this.data.validRows.map((r) => ({ ...r, selected: !next }));
        this.setData({ validRows: rollback, ...this.recomputeLocalSummary(rollback) });
        const msg = cartErrorMessage(err, '全选操作未完成');
        this.showActionTip(msg, 'error');
      });
  },

  onMinusQty(e: WechatMiniprogram.CustomEvent<{ skuId?: number }>) {
    const skuId = Number(e.currentTarget.dataset.skuId || 0);
    const row = this.data.validRows.find((r) => r.sku_id === skuId);
    if (!row || row.qty <= 1) {
      if (row && row.qty <= 1) wx.showToast({ title: '商品数量最少为 1 件', icon: 'none' });
      return;
    }
    this.applyQtyChange(row, row.qty - 1);
  },

  onPlusQty(e: WechatMiniprogram.CustomEvent<{ skuId?: number }>) {
    const skuId = Number(e.currentTarget.dataset.skuId || 0);
    const row = this.data.validRows.find((r) => r.sku_id === skuId);
    if (!row) return;
    if (row.qty >= row.maxQty) {
      const tip = row.limitTip || cartMaxQtyReason(row.maxQty, row.available_stock, row.purchase_limit);
      wx.showToast({ title: tip, icon: 'none', duration: 2200 });
      this.showActionTip(tip, 'info');
      return;
    }
    this.applyQtyChange(row, row.qty + 1);
  },

  applyQtyChange(row: CartRowViewModel, nextQty: number) {
    const skuId = row.sku_id;
    const prevQty = row.qty;
    const applyLocal = (qty: number) => {
      const nextValid = this.data.validRows.map((r) =>
        r.sku_id === skuId
          ? { ...r, qty, minusDisabled: qty <= 1, plusDisabled: qty >= r.maxQty }
          : r,
      );
      this.setData({ validRows: nextValid, ...this.recomputeLocalSummary(nextValid) });
    };
    applyLocal(nextQty);

    if (!this.data.isLoggedIn) {
      const items = updateGuestItemQty(readGuestCartStorage(), skuId, nextQty);
      writeGuestCartStorage(items);
      this.setData({ cartBadgeText: formatCartBadge(guestValidQty(items)) });
      return;
    }

    void updateMpCartItemQty(skuId, nextQty)
      .then((res) => {
        if (res.qty !== nextQty || res.adjusted) {
          applyLocal(res.qty);
          const tip = res.qty < CART_QTY_MAX ? `库存仅剩 ${res.available_stock} 件，已调整为 ${res.qty} 件` : '单件商品最多购买 99 件';
          wx.showToast({ title: tip, icon: 'none', duration: 2400 });
        }
        void this.syncSummaryFromServer();
      })
      .catch((err) => {
        applyLocal(prevQty);
        const msg = cartErrorMessage(err, '修改数量失败，已恢复原数量');
        this.showActionTip(msg, 'error');
        wx.showToast({ title: msg.slice(0, 30), icon: 'none', duration: 2600 });
      });
  },

  onRowTouchStart(e: WechatMiniprogram.TouchEvent) {
    const touch = e.touches && e.touches[0];
    if (!touch) return;
    const skuId = Number(e.currentTarget.dataset.skuId || 0);
    if (!skuId) return;
    this.touchTracking = true;
    this.touchStartX = touch.clientX;
    this.touchStartY = touch.clientY;
    this.touchSkuId = skuId;
    this.touchBaseOffset = this.data.swipeSkuId === skuId ? Number((this.data.validRows.find((r) => r.sku_id === skuId) as { swipeX?: number } | undefined)?.swipeX || 0) : 0;
    // 点击其他行时收起已展开行
    if (this.data.swipeSkuId && this.data.swipeSkuId !== skuId) {
      const reset = this.data.validRows.map((r) => (r.sku_id === this.data.swipeSkuId ? { ...r, swipeX: 0 } : r));
      this.setData({ validRows: reset });
    }
  },

  onRowTouchMove(e: WechatMiniprogram.TouchEvent) {
    if (!this.touchTracking || !this.touchSkuId) return;
    const touch = e.touches && e.touches[0];
    if (!touch) return;
    const dx = touch.clientX - this.touchStartX;
    const dy = touch.clientY - this.touchStartY;
    if (Math.abs(dy) > Math.abs(dx) && Math.abs(dy) > 8) return;
    const nextOffset = Math.max(SWIPE_DELETE_WIDTH, Math.min(0, Math.round(this.touchBaseOffset + dx)));
    const skuId = this.touchSkuId;
    const nextValid = this.data.validRows.map((r) => (r.sku_id === skuId ? { ...r, swipeX: nextOffset } : r.swipeX !== 0 ? { ...r, swipeX: 0 } : r));
    this.setData({ validRows: nextValid, swipeSkuId: skuId });
  },

  onRowTouchEnd() {
    if (!this.touchTracking) return;
    this.touchTracking = false;
    const skuId = this.touchSkuId;
    const row = this.data.validRows.find((r) => r.sku_id === skuId);
    const target = row && row.swipeX < -34 ? SWIPE_DELETE_WIDTH : 0;
    const nextValid = this.data.validRows.map((r) => (r.sku_id === skuId ? { ...r, swipeX: target } : r));
    this.setData({ validRows: nextValid, swipeSkuId: target === 0 ? 0 : skuId });
  },

  closeAllSwipe() {
    const reset = this.data.validRows.map((r) => (r.swipeX ? { ...r, swipeX: 0 } : r));
    this.setData({ validRows: reset, swipeSkuId: 0 });
  },

  onDeleteRow(e: WechatMiniprogram.CustomEvent<{ skuId?: number }>) {
    const skuId = Number(e.currentTarget.dataset.skuId || 0);
    const index = this.data.validRows.findIndex((r) => r.sku_id === skuId);
    if (index < 0) return;
    const snapshot = this.data.validRows[index];
    const nextValid = this.data.validRows.filter((r) => r.sku_id !== skuId);
    this.setData({ validRows: nextValid, swipeSkuId: 0, ...this.recomputeLocalSummary(nextValid) });

    if (!this.data.isLoggedIn) {
      const items = removeGuestItemsBySku(readGuestCartStorage(), [skuId]);
      writeGuestCartStorage(items);
      this.setData({
        cartBadgeText: formatCartBadge(guestValidQty(items)),
        guestSkuCount: items.length,
        actionTip: '',
      });
      wx.showToast({ title: '已移除', icon: 'none' });
      return;
    }

    void removeMpCartItems([skuId])
      .then(() => {
        wx.showToast({ title: '已移除', icon: 'none' });
        void this.syncSummaryFromServer();
      })
      .catch((err) => {
        const restored = [...this.data.validRows];
        restored.splice(Math.min(index, restored.length), 0, snapshot);
        this.setData({ validRows: restored, ...this.recomputeLocalSummary(restored) });
        const msg = cartErrorMessage(err, '删除失败，请重试');
        this.showActionTip(msg, 'error');
        wx.showToast({ title: '删除失败，请重试', icon: 'none', duration: 2400 });
        void this.syncSummaryFromServer();
      });
  },

  onOpenItemDetail(e: WechatMiniprogram.CustomEvent<{ productId?: number }>) {
    const pid = Number(e.currentTarget.dataset.productId || 0);
    if (!pid) return;
    this.closeAllSwipe();
    wx.navigateTo({ url: `/pages/product/detail?id=${pid}` });
  },

  onOpenClearConfirm() {
    if (!this.data.invalidRows.length) return;
    this.setData({ clearConfirmVisible: true });
  },

  onCancelClear() {
    if (this.data.clearBusy) return;
    this.setData({ clearConfirmVisible: false });
  },

  onConfirmClear() {
    if (this.data.clearBusy) return;
    if (!this.data.isLoggedIn) {
      const all = readGuestCartStorage();
      const invalidIds = all.filter((i) => !guestItemValid(i)).map((i) => i.sku_id);
      const remain = removeGuestItemsBySku(all, invalidIds);
      writeGuestCartStorage(remain);
      const invalidSet = new Set(invalidIds);
      for (const id of invalidIds) this.guestUnchecked.delete(id);
      const validRows = this.data.validRows.filter((r) => !invalidSet.has(r.sku_id));
      const tip = `已清理 ${invalidIds.length} 件失效商品`;
      this.setData({
        invalidRows: [],
        validRows,
        guestSkuCount: remain.length,
        clearConfirmVisible: false,
        clearBusy: false,
        cartBadgeText: formatCartBadge(guestValidQty(remain)),
        ...applyLocalSummary([...validRows]),
      });
      this.showActionTip(tip, 'info');
      wx.showToast({ title: tip, icon: 'none', duration: 2400 });
      return;
    }

    this.setData({ clearBusy: true });
    void clearMpCartInvalid()
      .then((res) => {
        const tip = `已清理 ${res.removed_count} 件失效商品`;
        this.setData({
          invalidRows: [],
          clearConfirmVisible: false,
          clearBusy: false,
        });
        this.showActionTip(tip, 'info');
        wx.showToast({ title: tip, icon: 'none', duration: 2400 });
        void this.syncSummaryFromServer();
      })
      .catch((err) => {
        this.setData({ clearConfirmVisible: false, clearBusy: false });
        const msg = cartErrorMessage(err, '清理失效商品失败');
        this.showActionTip(msg, 'error');
        wx.showToast({ title: msg.slice(0, 28), icon: 'none', duration: 2600 });
      });
  },

  async onCheckout() {
    if (!getAccessToken()) {
      this.onGoLogin();
      return;
    }
    try {
      const res = await fetchMpCart({ page: 1, page_size: 100 });
      const chosen = res.items
        .filter((i) => i.valid && i.selected)
        .map((i) => ({ sku_id: i.sku_id, qty: Math.min(CART_QTY_MAX, i.qty) }));
      if (!chosen.length) {
        const tip = '请先勾选要结算的商品（失效商品不参与结算）';
        wx.showToast({ title: tip, icon: 'none' });
        this.showActionTip(tip, 'info');
        return;
      }
      wx.navigateTo({ url: buildCartCheckoutUrl(chosen) });
    } catch (err) {
      const msg = cartErrorMessage(err, '读取结算商品失败，请稍后重试');
      this.showActionTip(msg, 'error');
      wx.showToast({ title: msg.slice(0, 28), icon: 'none' });
    }
  },

  onGoLogin() {
    const redirect = encodeURIComponent('/pages/cart/index');
    wx.navigateTo({ url: `/pages/login/index?redirect=${redirect}` });
  },

  onGoShopping() {
    wx.reLaunch({ url: '/pages/category/index' });
  },

  onTabTap(e: WechatMiniprogram.CustomEvent<{ navType?: string; navTarget?: string | number }>) {
    if (this.data.clearConfirmVisible) return;
    handleSharedTabBarTap(e);
  },
});

function itemsCountForSummary(s: CartSummaryView): number {
  return s.valid_count + s.invalid_count;
}
