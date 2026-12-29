import { cancelMpAfterSale, fetchMpAfterSale, type AfterSaleDetail } from '../../api/order';
import { getStatusBarHeight } from '../../utils/userFormat';
import { afterSaleStatusLabel, afterSaleTypeLabel, formatMoney, isAfterSaleWindowOpen, orderActionErrorText, orderStatusLabel, statusToneClass } from '../../utils/order';
import { formatBeijingDateTime } from '../../utils/time';

function statusHint(d: AfterSaleDetail): string {
  switch (d.status) {
    case 'pending': return '商家将在 48 小时内处理，退款原路退回微信支付';
    case 'approved': return d.type === 'refund_only' ? '商家已同意，正在发起原路退款' : '商家已同意退货退款，请按约定寄回商品';
    case 'returning': return d.type === 'return_refund' ? '售后已进入退货流程，商家确认收到退货后发起退款' : '退款处理中，请留意微信支付原路退回';
    case 'completed': return '退款已完成并原路退回，预计 1–3 个工作日到账';
    case 'rejected': return '商家已拒绝本次申请，可查看拒绝理由并在售后窗口内重新申请';
    case 'closed': return '你已撤销本次申请，订单可在 7 天窗口内重新申请售后';
    default: return '';
  }
}

function refundStatusText(status?: string): string {
  if (status === 'success') return '退款成功';
  if (status === 'failed') return '退款失败（转人工处理）';
  return '退款处理中';
}

function buildSteps(d: AfterSaleDetail) {
  const steps: Array<{ key: string; title: string; time: string; desc: string; state: string }> = [
    {
      key: 'submit',
      title: '已提交申请',
      time: formatBeijingDateTime(d.created_at),
      desc: `${afterSaleTypeLabel(d.type)} · 申请金额 ${formatMoney(d.amount)}`,
      state: 'done',
    },
  ];
  if (d.status === 'rejected') {
    steps.push({ key: 'reject', title: '商家已拒绝申请', time: formatBeijingDateTime(d.updated_at), desc: d.reject_reason || '—', state: 'reject' });
  } else if (d.status === 'closed') {
    steps.push({ key: 'closed', title: '买家已撤销申请', time: formatBeijingDateTime(d.updated_at), desc: '售后单已关闭，未发生退款', state: 'done' });
  } else {
    steps.push({
      key: 'review',
      title: d.status === 'pending' ? '商家处理中' : d.type === 'return_refund' ? '商家已同意，等待退货确认' : '商家已同意并发起退款',
      time: d.approved_at ? formatBeijingDateTime(d.approved_at) : '',
      desc: d.status === 'pending' ? '预计 48 小时内完成审核，超时提醒负责人' : d.type === 'return_refund' && !d.refund ? '收到退货后由商家点击确认退货触发退款' : '微信原路退款执行中',
      state: d.status === 'pending' ? 'current' : 'done',
    });
    steps.push({
      key: 'refund',
      title: d.refund ? refundStatusText(d.refund.status) : '退款到账',
      time: d.refund ? formatBeijingDateTime(d.refund.refunded_at || d.refund.created_at) : d.completed_at ? formatBeijingDateTime(d.completed_at) : '',
      desc: d.refund?.fail_reason ? `失败原因：${d.refund.fail_reason}（不自动重试，转人工处理）` : '审核通过后 1–3 个工作日原路退回微信支付',
      state: d.refund?.status === 'success' || d.status === 'completed' ? 'done' : d.status === 'pending' || d.status === 'returning' || d.status === 'approved' ? (d.refund ? 'current' : 'todo') : 'current',
    });
  }
  return steps;
}

Page({
  data: {
    statusBarHeight: 20,
    loading: true,
    loadError: '',
    errorKind: '',
    afterSaleRef: '',
    detailId: 0,
    orderId: 0,
    afterSaleNo: '',
    orderNo: '',
    status: '',
    statusLabel: '',
    statusClass: 'st-amber',
    statusHint: '',
    typeLabel: '',
    amountText: '',
    reason: '',
    description: '',
    createdAtText: '',
    deadlineText: '',
    orderStatusText: '',
    rejectReason: '',
    itemsVm: [] as Array<Record<string, unknown>>,
    steps: [] as ReturnType<typeof buildSteps>,
    refundVm: null as { refundNo: string; statusText: string; amountText: string; timeText: string; failReason: string } | null,
    evidenceUrls: [] as string[],
    canCancel: false,
    canReapply: false,
    cancelOpen: false,
    canceling: false,
    actionError: '',
  },

  onLoad(query: Record<string, string | undefined>) {
    const ref = String(query.id || query.after_sale_no || '');
    this.setData({ statusBarHeight: getStatusBarHeight(), afterSaleRef: ref });
    if (!ref) {
      this.setData({ loading: false, loadError: '缺少售后单参数' });
      return;
    }
    void this.loadProgress();
  },

  async loadProgress(silent = false) {
    if (!silent) this.setData({ loading: true, loadError: '', actionError: '' });
    try {
      const d = await fetchMpAfterSale(this.data.afterSaleRef);
      const windowOpen = isAfterSaleWindowOpen('completed', d.after_sale_deadline);
      this.setData({
        loading: false,
        loadError: '',
        detailId: d.id,
        afterSaleRef: String(d.id),
        orderId: d.order_id,
        afterSaleNo: d.after_sale_no,
        orderNo: d.order_no,
        status: d.status,
        statusLabel: afterSaleStatusLabel(d.status),
        statusClass: statusToneClass(d.status),
        statusHint: statusHint(d),
        typeLabel: afterSaleTypeLabel(d.type),
        amountText: formatMoney(d.amount),
        reason: d.reason,
        description: d.description || '无补充说明',
        createdAtText: formatBeijingDateTime(d.created_at),
        deadlineText: d.after_sale_deadline ? formatBeijingDateTime(d.after_sale_deadline) : '—',
        orderStatusText: orderStatusLabel(d.order_status),
        rejectReason: d.reject_reason || '',
        itemsVm: d.items.map((it) => ({
          id: it.id,
          name: it.product_name,
          spec: it.sku_spec,
          imageUrl: it.image_url || '',
          qty: it.qty,
          refundAmountText: formatMoney(it.refund_amount),
        })),
        steps: buildSteps(d),
        refundVm: d.refund
          ? {
              refundNo: d.refund.refund_no,
              statusText: refundStatusText(d.refund.status),
              amountText: formatMoney(d.refund.amount),
              timeText: formatBeijingDateTime(d.refund.refunded_at || d.refund.created_at),
              failReason: d.refund.fail_reason || '',
            }
          : null,
        evidenceUrls: d.evidence_urls || [],
        canCancel: d.status === 'pending',
        canReapply: (d.status === 'rejected' || d.status === 'closed') && windowOpen,
      });
    } catch (err) {
      const e = err as { statusCode?: number };
      this.setData({
        loading: false,
        errorKind: e?.statusCode === 404 ? 'not_found' : e?.statusCode === 403 ? 'forbidden' : e?.statusCode === 401 ? 'unauthorized' : 'network',
        loadError: orderActionErrorText(err, '售后进度加载失败，请稍后重试'),
      });
    }
  },

  onRetry() {
    void this.loadProgress();
  },

  onBack() {
    const pages = typeof getCurrentPages === 'function' ? getCurrentPages() : [];
    if (pages.length > 1) wx.navigateBack({ delta: 1 });
    else wx.reLaunch({ url: '/pages/order/list?status=after_sale' });
  },

  onOpenOrder() {
    wx.redirectTo({ url: `/pages/order/detail?id=${this.data.orderId}` });
  },

  onReapply() {
    wx.redirectTo({ url: `/pages/after-sale/apply?id=${this.data.orderId}` });
  },

  onAskCancel() {
    this.setData({ cancelOpen: true });
  },

  onCloseCancel() {
    if (!this.data.canceling) this.setData({ cancelOpen: false });
  },

  async onConfirmCancel() {
    if (!this.data.detailId || this.data.canceling) return;
    this.setData({ canceling: true, actionError: '' });
    try {
      await cancelMpAfterSale(this.data.detailId);
      this.setData({ cancelOpen: false, canceling: false });
      wx.showToast({ title: '已撤销申请，售后单已关闭', icon: 'none' });
      await this.loadProgress(true);
    } catch (err) {
      this.setData({ cancelOpen: false, canceling: false, actionError: orderActionErrorText(err, '撤销失败，请刷新最新状态') });
      await this.loadProgress(true);
    }
  },

  onPreviewEvidence(e: WechatMiniprogram.CustomEvent<{ url: string }>) {
    const url = String(e.currentTarget.dataset.url || '');
    if (url && typeof wx.previewImage === 'function') wx.previewImage({ current: url, urls: this.data.evidenceUrls });
  },
});
