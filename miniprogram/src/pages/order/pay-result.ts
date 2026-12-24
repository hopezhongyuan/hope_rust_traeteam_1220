import { fetchMpOrder, type OrderDetail } from '../../api/order';
import { getStatusBarHeight } from '../../utils/userFormat';
import { formatMoney, formatMpTime, orderActionErrorText, orderStatusLabel } from '../../utils/order';
import { runOrderPayFlow } from '../../utils/payFlow';

Page({
  data: {
    statusBarHeight: 20,
    orderRef: '',
    loading: true,
    loadError: '',
    viewKind: 'pending' as 'success' | 'pending' | 'fail',
    title: '支付结果确认中',
    subtitle: '支付结果以微信回调为准，若状态未更新请稍后刷新',
    amountText: '',
    orderNo: '',
    itemSummary: '',
    receiverLine: '',
    statusText: '',
    paidAtText: '',
    reason: '',
    canPay: false,
    canCancel: false,
    paying: false,
    isMock: false,
  },

  initialState: '',

  onLoad(query: Record<string, string | undefined>) {
    this.initialState = String(query.state || '');
    const orderRef = String(query.id || query.order_no || '');
    this.setData({
      statusBarHeight: getStatusBarHeight(),
      orderRef,
      isMock: query.mock === '1',
      reason: query.reason ? decodeURIComponent(String(query.reason)) : '',
    });
    if (!orderRef) {
      this.setData({ loading: false, loadError: '缺少订单参数，无法查询支付结果' });
      return;
    }
    void this.loadResult();
  },

  applyOrder(order: OrderDetail | null, stateHint: string, reason: string) {
    if (!order) {
      this.setData({
        loading: false,
        viewKind: 'fail',
        title: stateHint === 'cancel' ? '支付已取消' : '支付未完成',
        subtitle: reason || '暂未查询到订单支付结果，可稍后重试或进入订单列表查看',
        canPay: false,
        canCancel: false,
      });
      return;
    }
    const first = order.items[0];
    let viewKind: 'success' | 'pending' | 'fail' = 'pending';
    let title = '支付结果确认中';
    let subtitle = '支付结果以微信回调为准，若状态未更新请稍后刷新';
    if (order.status === 'paid' || order.status === 'shipped' || order.status === 'completed') {
      viewKind = 'success';
      title = '支付成功';
      subtitle = `微信 JSAPI 支付 · ${formatMpTime(order.paid_at || order.payment?.paid_at, true)}`;
    } else if (order.status === 'cancelled') {
      viewKind = 'fail';
      title = '订单已取消';
      subtitle = reason || '订单已取消，锁定库存已释放或按原路退款处理';
    } else if (stateHint === 'cancel') {
      viewKind = 'fail';
      title = '支付已取消';
      subtitle = reason || '你已取消支付，订单仍保留 30 分钟，可重新发起支付';
    } else if (stateHint === 'fail') {
      viewKind = 'fail';
      title = '支付未完成';
      subtitle = reason || '本次支付未完成，订单仍保留在待支付状态，可重新支付或取消';
    }
    this.setData({
      loading: false,
      viewKind,
      title,
      subtitle,
      amountText: formatMoney(order.pay_amount),
      orderNo: order.order_no,
      itemSummary: `${first?.product_name || '商品'}${first?.sku_spec ? ` · ${first.sku_spec}` : ''} ×${first?.qty || 1}`,
      receiverLine: order.address ? `${order.address.receiver} · ${order.address.phone_masked}` : '—',
      statusText: orderStatusLabel(order.status),
      paidAtText: formatMpTime(order.paid_at, true),
      canPay: order.status === 'pending_pay',
      canCancel: order.status === 'pending_pay',
      reason,
    });
  },

  async loadResult(stateOverride?: string) {
    if (!this.data.orderRef) return;
    this.setData({ loading: true, loadError: '' });
    try {
      const order = await fetchMpOrder(this.data.orderRef);
      this.applyOrder(order, stateOverride !== undefined ? stateOverride : this.initialState, this.data.reason);
    } catch (err) {
      this.setData({ loading: false, loadError: orderActionErrorText(err, '支付结果查询失败，请稍后重试') });
    }
  },

  onRetryLoad() {
    void this.loadResult('');
  },

  onRefreshStatus() {
    void this.loadResult('pending');
  },

  async onPayAgain() {
    if (this.data.paying || !this.data.orderRef) return;
    this.setData({ paying: true });
    const result = await runOrderPayFlow(this.data.orderRef);
    this.setData({ paying: false, isMock: result.adapter === 'mock' ? true : this.data.isMock, reason: result.message });
    await this.loadResult(result.outcome === 'paid' ? '' : result.outcome);
  },

  onViewOrder() {
    wx.redirectTo({ url: `/pages/order/detail?id=${encodeURIComponent(this.data.orderRef)}` });
  },

  onGoCancel() {
    wx.redirectTo({ url: `/pages/order/cancel?id=${encodeURIComponent(this.data.orderRef)}` });
  },

  onGoHome() {
    wx.reLaunch({ url: '/pages/category/index' });
  },

  onBack() {
    wx.reLaunch({ url: '/pages/order/list' });
  },
});
