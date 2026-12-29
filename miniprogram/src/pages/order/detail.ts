import { confirmMpOrderReceipt, fetchMpOrder, type OrderDetail } from '../../api/order';
import { getStatusBarHeight } from '../../utils/userFormat';
import { afterSaleStatusLabel, afterSaleTypeLabel, formatMinusMoney, formatMoney, fullRegionAddress, isAfterSaleWindowOpen, isAnomalyRefunding, orderActionErrorText, orderStatusLabel, orderErrorKind, payExpiresAtIso, payRemainingText, paymentStatusLabel } from '../../utils/order';
import { runOrderPayFlow } from '../../utils/payFlow';
import { formatBeijingDateTime } from '../../utils/time';

function orderStatusDesc(status: string, expiresIso: string, deadlineIso?: string | null): string {
  switch (status) {
    case 'pending_pay':
      return `请在 30 分钟内完成支付，超时自动取消并释放库存（${payRemainingText(expiresIso)}）`;
    case 'paid': return '支付成功，商家正在备货发货';
    case 'shipped': return '商家已发货，请查收后确认收货（发货 10 天后自动确认）';
    case 'completed': return deadlineIso ? `已完成，售后申请截止 ${formatBeijingDateTime(deadlineIso)}` : '订单已完成';
    case 'cancelled': return '订单已取消，库存锁定已释放（如已支付仅原路退款）';
    case 'refunded': return '退款已完成，资金原路退回微信支付';
    default: return '';
  }
}

Page({
  data: {
    statusBarHeight: 20,
    loading: true,
    loadError: '',
    errorKind: '',
    orderId: 0,
    order: null as OrderDetail | null,
    statusLabel: '',
    statusDesc: '',
    paymentStatusText: '',
    anomalyRefunding: false,
    addressReceiver: '',
    addressPhone: '',
    addressFull: '',
    itemsVm: [] as Array<Record<string, unknown>>,
    moneyVm: { item: '', memberDiscount: '', couponDiscount: '', shipping: '', pay: '', refunded: '' },
    infoVm: { orderNo: '', method: '微信 JSAPI', transactionId: '', logistics: '待发货', buyerNote: '', createdAt: '', paidAt: '', shippedAt: '', completedAt: '', pointAwarded: '' },
    stepsVm: [] as Array<{ label: string; on: boolean }>,
    canPay: false,
    canCancel: false,
    canConfirm: false,
    canAfterSale: false,
    afterSaleClosed: false,
    afterSalesVm: [] as Array<Record<string, unknown>>,
    confirmOpen: false,
    confirming: false,
    paying: false,
    actionError: '',
  },

  orderRef: '',
  loadedOnce: false,

  onLoad(query: Record<string, string | undefined>) {
    const ref = String(query.id || query.order_no || '');
    this.orderRef = ref;
    this.setData({ statusBarHeight: getStatusBarHeight() });
    if (!ref) {
      this.setData({ loading: false, errorKind: 'not_found', loadError: '缺少订单 ID 参数' });
      return;
    }
    void this.loadDetail(false);
  },

  onShow() {
    if (this.loadedOnce) void this.loadDetail(true);
  },

  async loadDetail(silent: boolean) {
    if (!silent) this.setData({ loading: true, loadError: '', errorKind: '', actionError: '' });
    try {
      const order = await fetchMpOrder(this.orderRef);
      this.loadedOnce = true;
      this.orderRef = String(order.id);
      const expiresIso = payExpiresAtIso(order.created_at, order.expires_at);
      const anomalyRefunding = isAnomalyRefunding(order);
      const canAfterSale = isAfterSaleWindowOpen(order.status, order.after_sale_deadline) || order.after_sale_eligible;
      const logistics = order.shipment ? `${order.shipment.company} · ${order.shipment.tracking_no}` : order.status === 'pending_pay' || order.status === 'paid' ? '待发货' : '—';
      const stepIdx = order.status === 'pending_pay' ? 0 : order.status === 'paid' ? 1 : order.status === 'shipped' ? 2 : order.status === 'completed' ? 4 : 0;
      const labels = ['已下单', '已支付', '已发货', '已完成'];
      this.setData({
        loading: false,
        loadError: '',
        errorKind: '',
        order,
        statusLabel: orderStatusLabel(order.status),
        statusDesc: anomalyRefunding
          ? '订单已取消后收到支付款，系统正在自动原路退款（异常退款中），款项将退回原支付账户，无需重复支付。'
          : orderStatusDesc(order.status, expiresIso, order.after_sale_deadline),
        paymentStatusText: paymentStatusLabel(order.status, anomalyRefunding),
        anomalyRefunding,
        addressReceiver: order.address?.receiver || '',
        addressPhone: order.address?.phone_masked || '',
        addressFull: fullRegionAddress(order.address),
        itemsVm: order.items.map((it) => ({
          id: it.id,
          imageUrl: it.image_url || '',
          name: it.product_name,
          spec: it.sku_spec,
          skuCode: it.sku_code || `SKU ${it.sku_id}`,
          unitPriceText: formatMoney(it.unit_price),
          qty: it.qty,
          paidText: formatMoney(it.paid_amount),
          refundedText: it.refunded_qty > 0 ? `已退 ${it.refunded_qty} 件 / ${formatMoney(it.refunded_amount)}` : '',
        })),
        moneyVm: {
          item: formatMoney(order.item_amount),
          memberDiscount: formatMinusMoney(order.member_discount_amount),
          couponDiscount: formatMinusMoney(order.coupon_discount_amount),
          shipping: formatMoney(order.shipping_fee),
          pay: formatMoney(order.pay_amount),
          refunded: order.refunded_amount > 0 ? formatMoney(order.refunded_amount) : '',
        },
        infoVm: {
          orderNo: order.order_no,
          method: '微信 JSAPI',
          transactionId: order.payment?.transaction_id || '—',
          logistics,
          buyerNote: order.buyer_note || '—',
          createdAt: formatBeijingDateTime(order.created_at),
          paidAt: order.paid_at ? formatBeijingDateTime(order.paid_at) : '—',
          shippedAt: order.shipped_at ? formatBeijingDateTime(order.shipped_at) : '—',
          completedAt: order.completed_at ? formatBeijingDateTime(order.completed_at) : '—',
          pointAwarded: order.payment ? String(order.point_awarded) : '—',
        },
        stepsVm: labels.map((label, i) => ({ label, on: stepIdx > i })),
        canPay: order.status === 'pending_pay',
        canCancel: order.status === 'pending_pay',
        canConfirm: order.status === 'shipped',
        canAfterSale: canAfterSale,
        afterSaleClosed: order.status === 'completed' && !canAfterSale,
        afterSalesVm: (order.after_sales || []).map((a) => ({
          id: a.id,
          no: a.after_sale_no,
          typeLabel: afterSaleTypeLabel(a.type),
          statusLabel: afterSaleStatusLabel(a.status),
          amountText: formatMoney(a.amount),
          rejectReason: a.reject_reason || '',
        })),
      });
    } catch (err) {
      const kind = orderErrorKind(err);
      this.setData({
        loading: false,
        errorKind: kind,
        loadError: kind === 'not_found' ? '订单不存在或不属于当前账号' : kind === 'forbidden' ? '无权查看该订单（对象归属校验已拦截）' : orderActionErrorText(err, '订单详情加载失败，请稍后重试'),
      });
    }
  },

  onRetry() {
    void this.loadDetail(false);
  },

  onBack() {
    const pages = typeof getCurrentPages === 'function' ? getCurrentPages() : [];
    if (pages.length > 1) wx.navigateBack({ delta: 1 });
    else wx.reLaunch({ url: '/pages/order/list' });
  },

  onGoOrders() {
    wx.reLaunch({ url: '/pages/order/list' });
  },

  onGoLogin() {
    wx.navigateTo({ url: '/pages/login/index' });
  },

  onQueryPaid() {
    if (!this.data.order) return;
    wx.navigateTo({ url: `/pages/order/pay-result?id=${this.data.order.id}&state=query` });
  },

  async onPayNow() {
    if (this.data.paying || !this.data.order) return;
    this.setData({ paying: true, actionError: '' });
    const result = await runOrderPayFlow(this.data.order.id);
    this.setData({ paying: false });
    const mockFlag = result.adapter === 'mock' ? '&mock=1' : '';
    wx.redirectTo({
      url: `/pages/order/pay-result?id=${this.data.order.id}&state=${result.outcome}&reason=${encodeURIComponent(result.message)}${mockFlag}`,
    });
  },

  onGoCancel() {
    if (!this.data.order) return;
    wx.navigateTo({ url: `/pages/order/cancel?id=${this.data.order.id}` });
  },

  onAskConfirm() {
    this.setData({ confirmOpen: true });
  },

  onCloseConfirm() {
    if (!this.data.confirming) this.setData({ confirmOpen: false });
  },

  async onConfirmNow() {
    if (!this.data.order || this.data.confirming) return;
    this.setData({ confirming: true });
    try {
      await confirmMpOrderReceipt(this.data.order.id);
      this.setData({ confirmOpen: false, confirming: false });
      wx.showToast({ title: '已确认收货', icon: 'none' });
      await this.loadDetail(true);
    } catch (err) {
      this.setData({ confirmOpen: false, confirming: false, actionError: orderActionErrorText(err, '确认收货失败') });
      await this.loadDetail(true);
    }
  },

  onApplyAfterSale() {
    if (!this.data.order || !this.data.canAfterSale) return;
    wx.navigateTo({ url: `/pages/after-sale/apply?id=${this.data.order.id}` });
  },

  onOpenAfterSale(e: WechatMiniprogram.CustomEvent<{ id: number }>) {
    const id = Number(e.currentTarget.dataset.id);
    if (id) wx.navigateTo({ url: `/pages/after-sale/progress?id=${id}` });
  },
});
