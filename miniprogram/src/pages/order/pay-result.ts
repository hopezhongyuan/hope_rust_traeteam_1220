import { fetchMpOrder, type OrderDetail } from '../../api/order';
import { callShopServicePhone } from '../../utils/customerService';
import { getStatusBarHeight } from '../../utils/userFormat';
import { formatMoney, isAnomalyRefunding, orderActionErrorText, orderStatusLabel } from '../../utils/order';
import { NOT_PAID_MAX_RETRIES, canForegroundRequery, mapPaymentQueryOutcome, markNotPaidExhausted, planNotPaidRetry, rateLimitSubtitle, runPaymentQuery, tickCountdown, type PaymentQueryOutcome, type PaymentUiState, type PaymentViewState } from '../../utils/paymentQuery';
import { runOrderPayFlow } from '../../utils/payFlow';
import { formatBeijingDateTime } from '../../utils/time';

type QueryMode = 'initial' | 'manual' | 'auto' | 'foreground';

Page({
  data: {
    statusBarHeight: 20,
    orderRef: '',
    loading: true,
    loadError: '',
    querying: false,
    viewKind: 'pending' as 'success' | 'pending' | 'fail',
    queryState: '' as PaymentUiState | '',
    title: '支付结果确认中',
    subtitle: '正在向微信查询支付结果，请稍候',
    amountText: '',
    orderNo: '',
    itemSummary: '',
    receiverLine: '',
    statusText: '',
    paidAtText: '',
    reason: '',
    canPay: false,
    canCancel: false,
    canRetry: false,
    retryDisabled: false,
    retryBtnText: '重新查询',
    noticeText: '',
    countdownSec: 0,
    autoRetryAttempt: 0,
    autoRetrying: false,
    showService: false,
    showLogin: false,
    paying: false,
    isMock: false,
  },

  initialState: '',
  destroyed: false,
  querySeq: 0,
  queryInFlight: false,
  retryTimer: null as ReturnType<typeof setTimeout> | null,
  countdownTimer: null as ReturnType<typeof setInterval> | null,
  autoRetryAttempts: 0,
  resumeQueryCount: 0,
  hasShownOnce: false,
  currentQueryState: '' as PaymentUiState | '',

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
    if (this.initialState === 'cancel' || this.initialState === 'fail') {
      void this.loadOrderOnly(this.initialState);
      return;
    }
    // 微信收银台成功 / 用户主动「我已支付，查询结果」/ 直接进入结果页：一律先调后端主动查单。
    void this.runPaymentQueryFlow('initial');
  },

  onShow() {
    if (!this.hasShownOnce) {
      this.hasShownOnce = true;
      return;
    }
    if (!this.data.orderRef || this.destroyed) return;
    if (this.initialState === 'cancel' || this.initialState === 'fail') return;
    // 用户从小程序后台返回前台时若仍停留在结果页，自动再查一次（有上限，不无限轮询）。
    if (!canForegroundRequery({
      state: this.currentQueryState,
      resumeCount: this.resumeQueryCount,
      countdownSec: this.data.countdownSec,
    })) {
      return;
    }
    this.resumeQueryCount += 1;
    void this.runPaymentQueryFlow('foreground');
  },

  onUnload() {
    this.destroyed = true;
    this.clearTimers();
  },

  clearRetryTimer() {
    if (this.retryTimer) {
      clearTimeout(this.retryTimer);
      this.retryTimer = null;
    }
  },

  clearCountdownTimer() {
    if (this.countdownTimer) {
      clearInterval(this.countdownTimer);
      this.countdownTimer = null;
    }
  },

  clearTimers() {
    this.clearRetryTimer();
    this.clearCountdownTimer();
  },

  startCountdown(sec: number) {
    this.clearCountdownTimer();
    let remaining = Math.max(0, Math.floor(sec));
    if (remaining <= 0) return;
    this.setData({
      countdownSec: remaining,
      retryDisabled: true,
      retryBtnText: `重新查询（${remaining}s）`,
      subtitle: rateLimitSubtitle(remaining),
    });
    this.countdownTimer = setInterval(() => {
      if (this.destroyed) {
        this.clearCountdownTimer();
        return;
      }
      remaining = tickCountdown(remaining);
      if (remaining <= 0) {
        this.clearCountdownTimer();
        this.setData({
          countdownSec: 0,
          retryDisabled: this.data.querying,
          retryBtnText: this.data.querying ? '查询中…' : '重新查询',
          subtitle: this.currentQueryState === 'rate_limited' ? rateLimitSubtitle(0) : this.data.subtitle,
        });
        return;
      }
      this.setData({
        countdownSec: remaining,
        retryDisabled: true,
        retryBtnText: `重新查询（${remaining}s）`,
        subtitle: this.currentQueryState === 'rate_limited' ? rateLimitSubtitle(remaining) : this.data.subtitle,
      });
    }, 1000);
  },

  applyView(view: PaymentViewState, order: OrderDetail | null) {
    const first = order?.items?.[0];
    const orderStatus = view.orderStatus || order?.status || '';
    let statusText = orderStatus ? orderStatusLabel(orderStatus) : (this.data.statusText || '');
    if (view.state === 'anomaly_refund' || isAnomalyRefunding(order)) {
      statusText = '异常退款中';
    }
    const anomaly = view.state === 'anomaly_refund' || isAnomalyRefunding(order);
    let subtitle = view.subtitle;
    if (view.state === 'success' && order) {
      const paidAt = order.paid_at || order.payment?.paid_at;
      subtitle = paidAt ? `微信 JSAPI 支付 · ${formatBeijingDateTime(paidAt)}` : view.subtitle;
    }
    if (anomaly && view.state !== 'anomaly_refund') {
      subtitle = '订单已取消后收到支付款，系统正在自动原路退款（异常退款中），款项将退回原支付账户，无需重复支付。';
    }
    const pendingOrder = order?.status === 'pending_pay';
    const canCancel = pendingOrder && ['not_paid', 'not_paid_exhausted', 'trade_not_success'].includes(view.state);
    const canPay = view.state === 'trade_not_success' ? (view.canPay && pendingOrder) : view.canPay;
    const noticeText = this.noticeForState(view.state);
    const retryBtnText = view.countdownSec > 0 ? `重新查询（${view.countdownSec}s）` : (this.data.querying ? '查询中…' : '重新查询');
    this.currentQueryState = view.state;
    this.setData({
      loading: false,
      loadError: '',
      viewKind: view.viewKind,
      queryState: view.state,
      title: view.title,
      subtitle,
      amountText: view.payAmount !== null ? formatMoney(view.payAmount) : order ? formatMoney(order.pay_amount) : this.data.amountText,
      orderNo: view.orderNo || order?.order_no || this.data.orderNo,
      itemSummary: first
        ? `${first.product_name}${first.sku_spec ? ` · ${first.sku_spec}` : ''} ×${first.qty}`
        : (this.data.itemSummary || '—'),
      receiverLine: order?.address
        ? `${order.address.receiver} · ${order.address.phone_masked}`
        : (this.data.receiverLine || '—'),
      statusText,
      paidAtText: formatBeijingDateTime(order?.paid_at || order?.payment?.paid_at),
      canPay,
      canCancel,
      canRetry: view.canRetry,
      retryDisabled: view.canRetry && (view.countdownSec > 0 || this.data.querying),
      retryBtnText,
      noticeText,
      countdownSec: view.countdownSec,
      autoRetryAttempt: this.autoRetryAttempts,
      autoRetrying: view.autoRetry,
      showService: view.showService,
      showLogin: view.showLogin,
      reason: this.data.reason,
    });
  },

  noticeForState(state: PaymentUiState | ''): string {
    switch (state) {
      case 'success': return '';
      case 'not_paid':
      case 'not_paid_exhausted':
        return '若已完成扣款但订单状态未更新，请点击「重新查询」；请勿重复支付，重复支付与重复回调均按幂等键只记账一次。';
      case 'timeout':
      case 'error':
        return '暂未确认支付结果，请勿重复支付；可稍后点击「重新查询」或进入订单列表查看最新状态。';
      case 'manual_review':
        return '请勿重复支付或再次发起支付；请点击下方「联系客服」由人工核对支付结果，款项以核实结果为准。';
      case 'anomaly_refund':
        return '已取消订单收到的支付款将自动原路退回原支付账户，无需重复支付，请留意退款到账。';
      case 'trade_not_success':
        return '按微信侧交易状态处理；如对扣款或退款有疑问，可联系客服核实。';
      case 'rate_limited':
        return '查询过于频繁，倒计时结束后可重新查询；期间请勿重复支付。';
      case 'auth_required':
        return '请重新登录后再查询支付结果；登录前请勿重复支付。';
      default:
        return '订单保留 30 分钟内可再次发起支付；取消待支付订单将释放锁定库存，不会产生退款。';
    }
  },

  applyQueryOutcome(outcome: PaymentQueryOutcome, order: OrderDetail | null, mode: QueryMode) {
    const baseView = mapPaymentQueryOutcome(outcome, {
      orderStatus: order?.status,
      autoRetryAttempt: mode === 'auto' ? this.autoRetryAttempts : 0,
    });

    if (baseView.state === 'not_paid') {
      if (mode === 'foreground') {
        // 前台恢复只自动再查一次，不再开启新一轮自动重试，避免无限轮询。
        this.applyView(markNotPaidExhausted(baseView), order);
        return;
      }
      const plan = planNotPaidRetry(this.autoRetryAttempts);
      if (plan.shouldRetry) {
        this.autoRetryAttempts = plan.nextAttempt;
        const retryView: PaymentViewState = {
          ...baseView,
          subtitle: `微信支付侧尚未确认到账，${Math.round(plan.delayMs / 1000)} 秒后自动重试（第 ${plan.nextAttempt}/${NOT_PAID_MAX_RETRIES} 次）…`,
        };
        this.applyView(retryView, order);
        this.clearRetryTimer();
        this.retryTimer = setTimeout(() => {
          this.retryTimer = null;
          void this.runPaymentQueryFlow('auto');
        }, plan.delayMs);
        return;
      }
      this.applyView(markNotPaidExhausted(baseView), order);
      return;
    }

    if (baseView.state === 'rate_limited') {
      this.autoRetryAttempts = 0;
      this.applyView(baseView, order);
      this.startCountdown(baseView.countdownSec);
      return;
    }

    this.autoRetryAttempts = 0;
    this.applyView(baseView, order);
  },

  async runPaymentQueryFlow(mode: QueryMode) {
    if (!this.data.orderRef || this.destroyed || this.queryInFlight) return;
    if (mode === 'initial' || mode === 'manual') {
      this.clearTimers();
      this.autoRetryAttempts = 0;
      this.setData({
        querying: true,
        retryDisabled: true,
        countdownSec: 0,
        ...(mode === 'initial' ? { loading: true, loadError: '' } : {}),
      });
    } else {
      this.clearRetryTimer();
      this.setData({ querying: true, retryDisabled: true });
    }
    this.queryInFlight = true;
    const seq = ++this.querySeq;
    const [outcome, order] = await Promise.all([
      runPaymentQuery(this.data.orderRef),
      fetchMpOrder(this.data.orderRef).catch(() => null),
    ]);
    if (seq !== this.querySeq || this.destroyed) {
      this.queryInFlight = false;
      return;
    }
    this.queryInFlight = false;
    this.setData({ querying: false });
    this.applyQueryOutcome(outcome, order, mode);
  },

  async loadOrderOnly(stateHint: string) {
    this.clearTimers();
    this.queryInFlight = false;
    this.querySeq += 1;
    this.setData({ loading: true, loadError: '' });
    try {
      const order = await fetchMpOrder(this.data.orderRef);
      this.applyCancelOrFail(order, stateHint);
    } catch (err) {
      this.setData({ loading: false, loadError: orderActionErrorText(err, '支付结果查询失败，请稍后重试') });
    }
  },

  applyCancelOrFail(order: OrderDetail | null, stateHint: string) {
    const reason = this.data.reason;
    if (!order) {
      this.setData({
        loading: false,
        viewKind: 'fail',
        queryState: '',
        title: stateHint === 'cancel' ? '支付已取消' : '支付未完成',
        subtitle: reason || '暂未查询到订单支付结果，可稍后重试或进入订单列表查看',
        canPay: false,
        canCancel: false,
        canRetry: false,
        retryDisabled: false,
        retryBtnText: '重新查询',
        noticeText: '订单保留 30 分钟内可再次发起支付；取消待支付订单将释放锁定库存，不会产生退款。',
      });
      return;
    }
    const first = order.items[0];
    let viewKind: 'success' | 'pending' | 'fail' = 'pending';
    let title = '支付结果确认中';
    let subtitle = '支付结果以服务端查单结果为准，若状态未更新请点击重新查询';
    if (order.status === 'paid' || order.status === 'shipped' || order.status === 'completed') {
      viewKind = 'success';
      title = '支付成功';
      subtitle = `微信 JSAPI 支付 · ${formatBeijingDateTime(order.paid_at || order.payment?.paid_at)}`;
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
    this.currentQueryState = '';
    this.setData({
      loading: false,
      viewKind,
      queryState: '',
      title,
      subtitle,
      amountText: formatMoney(order.pay_amount),
      orderNo: order.order_no,
      itemSummary: `${first?.product_name || '商品'}${first?.sku_spec ? ` · ${first.sku_spec}` : ''} ×${first?.qty || 1}`,
      receiverLine: order.address ? `${order.address.receiver} · ${order.address.phone_masked}` : '—',
      statusText: orderStatusLabel(order.status),
      paidAtText: formatBeijingDateTime(order.paid_at),
      canPay: order.status === 'pending_pay',
      canCancel: order.status === 'pending_pay',
      canRetry: false,
      retryDisabled: false,
      retryBtnText: '重新查询',
      noticeText: '订单保留 30 分钟内可再次发起支付；取消待支付订单将释放锁定库存，不会产生退款。',
      countdownSec: 0,
      autoRetrying: false,
      showService: false,
      showLogin: false,
      reason,
    });
  },

  onRetryLoad() {
    if (!this.data.orderRef) return;
    this.initialState = 'query';
    void this.runPaymentQueryFlow('initial');
  },

  onRetryQuery() {
    if (this.data.retryDisabled || this.data.querying) return;
    void this.runPaymentQueryFlow('manual');
  },

  onRefreshStatus() {
    this.onRetryQuery();
  },

  async onPayAgain() {
    if (this.data.paying || !this.data.orderRef) return;
    this.setData({ paying: true });
    const result = await runOrderPayFlow(this.data.orderRef);
    this.setData({ isMock: result.adapter === 'mock' ? true : this.data.isMock, reason: result.message });
    if (result.outcome === 'query') {
      this.initialState = 'query';
      await this.runPaymentQueryFlow('manual');
      this.setData({ paying: false });
      return;
    }
    this.initialState = result.outcome;
    await this.loadOrderOnly(result.outcome);
    this.setData({ paying: false });
  },

  onContactService() {
    void callShopServicePhone();
  },

  onGoLogin() {
    wx.navigateTo({ url: '/pages/login/index' });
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

  onGoList() {
    wx.reLaunch({ url: '/pages/order/list' });
  },
});
