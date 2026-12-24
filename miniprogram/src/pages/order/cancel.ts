import { cancelMpOrder, fetchMpOrder } from '../../api/order';
import { getStatusBarHeight } from '../../utils/userFormat';
import { formatMoney, orderActionErrorText, orderStatusLabel } from '../../utils/order';

const REASONS = ['不想要了', '地址填写错误', '重复下单', '其他原因'];

Page({
  data: {
    statusBarHeight: 20,
    loading: true,
    loadError: '',
    orderId: 0,
    orderNo: '',
    status: '',
    statusLabel: '',
    payAmountText: '',
    qty: 0,
    productName: '',
    cancelable: false,
    reasons: REASONS.map((label, i) => ({ label, active: i === 0 })),
    selectedReason: REASONS[0],
    note: '',
    submitting: false,
    errorMessage: '',
  },

  orderRef: '',

  onLoad(query: Record<string, string | undefined>) {
    const ref = String(query.id || query.order_no || '');
    this.orderRef = ref;
    this.setData({ statusBarHeight: getStatusBarHeight(), orderId: Number(ref) || 0 });
    if (!ref) {
      this.setData({ loading: false, loadError: '缺少订单参数' });
      return;
    }
    void this.loadOrder();
  },

  async loadOrder() {
    this.setData({ loading: true, loadError: '' });
    try {
      const order = await fetchMpOrder(this.orderRef);
      const first = order.items[0];
      this.setData({
        loading: false,
        orderId: order.id,
        orderNo: order.order_no,
        status: order.status,
        statusLabel: orderStatusLabel(order.status),
        payAmountText: formatMoney(order.pay_amount),
        qty: order.items.reduce((sum, it) => sum + it.qty, 0),
        productName: first?.product_name || '商品',
        cancelable: order.status === 'pending_pay',
      });
    } catch (err) {
      this.setData({ loading: false, loadError: orderActionErrorText(err, '订单信息加载失败') });
    }
  },

  onSelectReason(e: WechatMiniprogram.CustomEvent<{ label: string }>) {
    const label = String(e.currentTarget.dataset.label || '');
    this.setData({
      selectedReason: label,
      reasons: this.data.reasons.map((r: { label: string }) => ({ label: r.label, active: r.label === label })),
    });
  },

  onNoteInput(e: WechatMiniprogram.CustomEvent<{ value: string }>) {
    this.setData({ note: e.detail.value });
  },

  onRetry() {
    void this.loadOrder();
  },

  onBack() {
    const pages = typeof getCurrentPages === 'function' ? getCurrentPages() : [];
    if (pages.length > 1) wx.navigateBack({ delta: 1 });
    else wx.redirectTo({ url: `/pages/order/detail?id=${this.data.orderId}` });
  },

  async onConfirmCancel() {
    if (this.data.submitting || !this.data.orderId) return;
    if (!this.data.cancelable) {
      this.setData({ errorMessage: `当前订单状态为「${orderStatusLabel(this.data.status)}」，仅待支付订单可由用户取消（409 ORDER_NOT_CANCELABLE）` });
      return;
    }
    const reasonLabel = this.data.selectedReason || '不想要了';
    void reasonLabel; // 取消接口不接收 body，原因由后端固定记录 close_reason=user
    this.setData({ submitting: true, errorMessage: '' });
    try {
      await cancelMpOrder(this.data.orderId);
      wx.showToast({ title: '已取消订单并释放锁定库存', icon: 'none' });
      wx.redirectTo({ url: `/pages/order/detail?id=${this.data.orderId}` });
    } catch (err) {
      this.setData({ submitting: false, errorMessage: orderActionErrorText(err, '取消订单失败，请稍后重试') });
      if ((err as { statusCode?: number })?.statusCode === 409) void this.loadOrder();
    }
  },
});
