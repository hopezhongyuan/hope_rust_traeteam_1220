import { confirmMpOrderReceipt, fetchMpAfterSales, fetchMpOrders, type AfterSaleListItem, type OrderListItem } from '../../api/order';
import { getStatusBarHeight } from '../../utils/userFormat';
import { ORDER_LIST_TABS, afterSaleStatusLabel, afterSaleTypeLabel, formatMoney, isAfterSaleWindowOpen, orderActionErrorText, orderStatusLabel, payExpiresAtIso, payRemainingText, paymentStatusLabel, statusToneClass } from '../../utils/order';
import { isQueryConfirmedPaid, runPaymentQuery } from '../../utils/paymentQuery';
import { runOrderPayFlow } from '../../utils/payFlow';
import { formatBeijingDateTime } from '../../utils/time';

function toOrderCard(item: OrderListItem) {
  const first = item.items[0] || { product_name: '商品', sku_spec: '', image_url: '', qty: 0 };
  const deadline = item.after_sale_deadline || '';
  const windowOpen = isAfterSaleWindowOpen(item.status, deadline);
  return {
    id: item.id,
    orderNo: item.order_no,
    status: item.status,
    statusLabel: orderStatusLabel(item.status),
    paymentStatusLabel: paymentStatusLabel(item.status),
    statusClass: statusToneClass(item.status),
    remainText: item.status === 'pending_pay' ? payRemainingText(payExpiresAtIso(item.created_at, item.expires_at)) : '',
    timeText: formatBeijingDateTime(item.created_at),
    payAmountText: formatMoney(item.pay_amount),
    totalQty: item.total_qty,
    imageUrl: first.image_url || '',
    productName: first.product_name,
    specText: first.sku_spec || '',
    shipmentText: item.shipment ? `${item.shipment.company} ${item.shipment.tracking_no}` : '',
    hasAfterSale: item.has_after_sale,
    canPay: item.status === 'pending_pay',
    canCancel: item.status === 'pending_pay',
    canConfirm: item.status === 'shipped',
    canAfterSale: windowOpen,
    afterSaleClosedHint: item.status === 'completed' && !windowOpen,
  };
}

function toAsCard(item: AfterSaleListItem) {
  return {
    id: item.id,
    afterSaleNo: item.after_sale_no,
    orderNo: item.order_no,
    orderId: item.order_id,
    statusLabel: afterSaleStatusLabel(item.status),
    statusClass: statusToneClass(item.status),
    typeLabel: afterSaleTypeLabel(item.type),
    amountText: formatMoney(item.amount),
    itemCount: item.item_count,
    timeText: formatBeijingDateTime(item.created_at),
    rejectReason: item.reject_reason || '',
  };
}

Page({
  data: {
    statusBarHeight: 20,
    tabs: ORDER_LIST_TABS.map((t) => ({ key: t.key, label: t.label, active: t.key === 'all' })),
    activeTab: 'all',
    loading: true,
    loadError: '',
    needLogin: false,
    items: [] as ReturnType<typeof toOrderCard>[],
    asItems: [] as ReturnType<typeof toAsCard>[],
    total: 0,
    page: 1,
    pageSize: 10,
    hasMore: false,
    loadingMore: false,
    loadMoreError: '',
    refreshError: '',
    payingId: 0,
    confirmReceiptId: 0,
    confirmReceiptNo: '',
    confirmingReceipt: false,
  },

  loadedOnce: false,
  loadSeq: 0,
  pendingSyncRunning: false,
  destroyed: false,

  onUnload() {
    this.destroyed = true;
  },

  onLoad(query: Record<string, string | undefined>) {
    const status = String(query.status || query.tab || '');
    const mapped = status === 'after_sale' || ORDER_LIST_TABS.some((t) => t.key === status) ? (status === 'after_sale' ? 'after_sale' : status) : 'all';
    this.setData({
      statusBarHeight: getStatusBarHeight(),
      activeTab: mapped,
      tabs: ORDER_LIST_TABS.map((t) => ({ key: t.key, label: t.label, active: t.key === mapped })),
    });
    void this.loadList(false);
  },

  onShow() {
    if (this.loadedOnce) void this.loadList(true);
  },

  currentStatusParam(): string {
    const tab = ORDER_LIST_TABS.find((t) => t.key === this.data.activeTab);
    return tab ? tab.status : '';
  },

  async loadList(silent: boolean) {
    const seq = ++this.loadSeq;
    if (!silent || !this.data.items.length) this.setData({ loading: !this.data.items.length && !this.data.asItems.length, loadError: '' });
    this.setData({ loadMoreError: '', refreshError: '', needLogin: false });
    try {
      if (this.data.activeTab === 'after_sale') {
        const res = await fetchMpAfterSales({ page: 1, page_size: this.data.pageSize });
        if (seq !== this.loadSeq) return;
        this.setData({
          asItems: res.items.map(toAsCard),
          total: res.total,
          page: 1,
          hasMore: res.has_more,
          loading: false,
          loadError: '',
          refreshError: '',
        });
      } else {
        const res = await fetchMpOrders({ status: this.currentStatusParam(), page: 1, page_size: this.data.pageSize });
        if (seq !== this.loadSeq) return;
        this.setData({
          items: res.items.map(toOrderCard),
          total: res.total,
          page: 1,
          hasMore: res.has_more,
          loading: false,
          loadError: '',
          refreshError: '',
        });
        // 刷新列表时对待支付订单顺带主动查单一次（单次、失败静默），避免用户必须点进详情。
        const pendingIds = res.items.filter((it) => it.status === 'pending_pay').map((it) => it.id);
        if (pendingIds.length) void this.syncPendingPayments(pendingIds, seq);
      }
      this.loadedOnce = true;
    } catch (err) {
      if (seq !== this.loadSeq) return;
      const e = err as { statusCode?: number };
      const msg = orderActionErrorText(err, '订单列表加载失败，请稍后重试');
      if (silent && (this.data.items.length || this.data.asItems.length)) {
        this.setData({ loading: false, refreshError: msg });
      } else {
        this.setData({ loading: false, loadError: msg, needLogin: e?.statusCode === 401 });
      }
    }
  },

  async syncPendingPayments(ids: number[], seq: number) {
    if (!ids.length || this.pendingSyncRunning) return;
    this.pendingSyncRunning = true;
    let anyPaid = false;
    try {
      for (const id of ids) {
        if (this.destroyed || seq !== this.loadSeq) break;
        const outcome = await runPaymentQuery(id);
        if (outcome.kind === 'response' && isQueryConfirmedPaid(outcome.data)) {
          anyPaid = true;
          break;
        }
      }
    } finally {
      this.pendingSyncRunning = false;
    }
    if (anyPaid && !this.destroyed && seq === this.loadSeq) {
      await this.loadList(true);
    }
  },

  onRetry() {
    void this.loadList(false);
  },

  onTabTap(e: WechatMiniprogram.CustomEvent<{ key: string }>) {
    const key = String(e.currentTarget.dataset.key || 'all');
    if (key === this.data.activeTab) return;
    this.setData({
      activeTab: key,
      items: [],
      asItems: [],
      total: 0,
      page: 1,
      hasMore: false,
      loading: true,
      loadError: '',
      loadMoreError: '',
      tabs: ORDER_LIST_TABS.map((t) => ({ key: t.key, label: t.label, active: t.key === key })),
    });
    void this.loadList(false);
  },

  async onLoadMore() {
    if (this.data.loadingMore || !this.data.hasMore || this.data.loading) return;
    const nextPage = this.data.page + 1;
    this.setData({ loadingMore: true, loadMoreError: '' });
    try {
      if (this.data.activeTab === 'after_sale') {
        const res = await fetchMpAfterSales({ page: nextPage, page_size: this.data.pageSize });
        const existing = this.data.asItems.map((x) => x.id);
        const incoming = res.items.filter((x) => !existing.includes(x.id)).map(toAsCard);
        this.setData({ asItems: [...this.data.asItems, ...incoming], page: nextPage, hasMore: res.has_more, loadingMore: false });
      } else {
        const res = await fetchMpOrders({ status: this.currentStatusParam(), page: nextPage, page_size: this.data.pageSize });
        const existing = this.data.items.map((x) => x.id);
        const incoming = res.items.filter((x) => !existing.includes(x.id)).map(toOrderCard);
        this.setData({ items: [...this.data.items, ...incoming], page: nextPage, hasMore: res.has_more, loadingMore: false });
      }
    } catch (err) {
      this.setData({ loadingMore: false, loadMoreError: orderActionErrorText(err, '加载更多失败，点击重试') });
    }
  },

  onScrollToLower() {
    void this.onLoadMore();
  },

  onOpenOrder(e: WechatMiniprogram.CustomEvent<{ id: number }>) {
    const id = Number(e.currentTarget.dataset.id);
    if (!id) return;
    wx.navigateTo({ url: `/pages/order/detail?id=${id}` });
  },

  onGoCancel(e: WechatMiniprogram.CustomEvent<{ id: number }>) {
    const id = Number(e.currentTarget.dataset.id);
    if (!id) return;
    wx.navigateTo({ url: `/pages/order/cancel?id=${id}` });
  },

  async onPay(e: WechatMiniprogram.CustomEvent<{ id: number }>) {
    const id = Number(e.currentTarget.dataset.id);
    if (!id || this.data.payingId) return;
    this.setData({ payingId: id });
    const result = await runOrderPayFlow(id);
    this.setData({ payingId: 0 });
    const mockFlag = result.adapter === 'mock' ? '&mock=1' : '';
    wx.navigateTo({
      url: `/pages/order/pay-result?id=${id}&state=${result.outcome}&reason=${encodeURIComponent(result.message)}${mockFlag}`,
    });
  },

  onAskConfirmReceipt(e: WechatMiniprogram.CustomEvent<{ id: number; no: string }>) {
    this.setData({ confirmReceiptId: Number(e.currentTarget.dataset.id), confirmReceiptNo: String(e.currentTarget.dataset.no || '') });
  },

  onCancelConfirmReceipt() {
    if (this.data.confirmingReceipt) return;
    this.setData({ confirmReceiptId: 0 });
  },

  async onConfirmReceiptNow() {
    const id = this.data.confirmReceiptId;
    if (!id || this.data.confirmingReceipt) return;
    this.setData({ confirmingReceipt: true });
    try {
      await confirmMpOrderReceipt(id);
      this.setData({ confirmReceiptId: 0, confirmingReceipt: false });
      wx.showToast({ title: '已确认收货，订单完成', icon: 'none' });
      await this.loadList(true);
    } catch (err) {
      this.setData({ confirmReceiptId: 0, confirmingReceipt: false });
      wx.showToast({ title: orderActionErrorText(err, '确认收货失败').slice(0, 30), icon: 'none' });
      await this.loadList(true);
    }
  },

  onApplyAfterSale(e: WechatMiniprogram.CustomEvent<{ id: number }>) {
    const id = Number(e.currentTarget.dataset.id);
    if (!id) return;
    wx.navigateTo({ url: `/pages/after-sale/apply?id=${id}` });
  },

  async onOpenOrderAfterSale(e: WechatMiniprogram.CustomEvent<{ orderNo: string; id: number }>) {
    const orderNo = String(e.currentTarget.dataset.orderNo || '');
    try {
      if (orderNo) {
        const res = await fetchMpAfterSales({ order_no: orderNo, page: 1, page_size: 10 });
        if (res.items.length) {
          wx.navigateTo({ url: `/pages/after-sale/progress?id=${res.items[0].id}` });
          return;
        }
      }
      wx.navigateTo({ url: `/pages/order/detail?id=${Number(e.currentTarget.dataset.id)}` });
    } catch {
      wx.navigateTo({ url: `/pages/order/detail?id=${Number(e.currentTarget.dataset.id)}` });
    }
  },

  onGoAsProgress(e: WechatMiniprogram.CustomEvent<{ id: number }>) {
    const id = Number(e.currentTarget.dataset.id);
    if (id) wx.navigateTo({ url: `/pages/after-sale/progress?id=${id}` });
  },

  onGoBrowse() {
    wx.reLaunch({ url: '/pages/category/index' });
  },

  onGoLogin() {
    wx.navigateTo({ url: '/pages/login/index' });
  },

});
