import { createMpAfterSale, fetchMpOrder } from '../../api/order';
import { getStatusBarHeight } from '../../utils/userFormat';
import { formatMoney, formatYuanPlain, isAfterSaleWindowOpen, lineRefundCapCents, orderActionErrorText, yuanInputToCents } from '../../utils/order';
import { formatBeijingDateTime } from '../../utils/time';

const REASON_PRESETS = ['商品与描述不符', '质量问题', '收到商品破损', '少发漏发', '其他原因'];
const TYPE_OPTIONS = [
  { key: 'refund_only', label: '仅退款' },
  { key: 'return_refund', label: '退货退款' },
];

interface LineDraft {
  orderItemId: number;
  name: string;
  spec: string;
  skuText: string;
  imageUrl: string;
  itemPaidText: string;
  maxQty: number;
  qty: number;
  capAmountText: string;
  amountYuan: string;
  amountError: string;
  disabled: boolean;
}

function makeDraft(item: import('../../api/order').OrderItemView, qty: number): LineDraft {
  const maxQty = Math.max(0, item.refundable_qty);
  const actualQty = Math.max(0, Math.min(maxQty, qty));
  const cap = lineRefundCapCents(item, actualQty);
  return {
    orderItemId: item.id,
    name: item.product_name,
    spec: item.sku_spec,
    skuText: `SKU ${item.sku_id}`,
    imageUrl: item.image_url || '',
    itemPaidText: formatMoney(item.paid_amount),
    maxQty,
    qty: actualQty,
    capAmountText: formatMoney(cap),
    amountYuan: formatYuanPlain(cap),
    amountError: '',
    disabled: maxQty <= 0,
  };
}

Page({
  data: {
    statusBarHeight: 20,
    loading: true,
    loadError: '',
    blockedKind: '' as '' | 'not_completed' | 'expired' | 'active_exists' | 'none_refundable',
    blockedText: '',
    activeAfterSaleId: 0,
    orderId: 0,
    orderNo: '',
    orderPayText: '',
    deadlineText: '',
    refundableSummaryText: '',
    lineDrafts: [] as LineDraft[],
    totalAmountCents: 0,
    totalAmountText: '¥0.00',
    selectedCount: 0,
    kind: 'refund_only',
    types: TYPE_OPTIONS.map((t) => ({ key: t.key, label: t.label, active: t.key === 'refund_only' })),
    reasons: REASON_PRESETS.map((label, i) => ({ label, active: i === 0 })),
    reason: REASON_PRESETS[0],
    description: '',
    evidenceUrls: [] as string[],
    evidenceInput: '',
    evidenceError: '',
    submitting: false,
    submitError: '',
    hasActiveConflict: false,
  },

  rawItems: [] as import('../../api/order').OrderItemView[],
  orderRef: '',

  onLoad(query: Record<string, string | undefined>) {
    const ref = String(query.id || query.order_no || '');
    this.orderRef = ref;
    this.setData({ statusBarHeight: getStatusBarHeight() });
    if (!ref) {
      this.setData({ loading: false, loadError: '缺少订单参数，请从已完成订单详情申请售后' });
      return;
    }
    void this.loadOrder();
  },

  async loadOrder() {
    this.setData({ loading: true, loadError: '', blockedKind: '' });
    try {
      const order = await fetchMpOrder(this.orderRef);
      this.orderRef = String(order.id);
      const active = (order.after_sales || []).find((a) => ['pending', 'approved', 'returning'].includes(a.status));
      const deadlineIso = order.after_sale_deadline;
      let blockedKind: '' | 'not_completed' | 'expired' | 'active_exists' | 'none_refundable' = '';
      let blockedText = '';
      if (active) {
        blockedKind = 'active_exists';
        blockedText = `该订单已有进行中的售后单（${active.after_sale_no}，当前状态请查看进度），同一订单同一时间仅允许一张进行中售后。`;
      } else if (order.status !== 'completed') {
        blockedKind = 'not_completed';
        blockedText = `当前订单状态为「${order.status}」，仅已完成订单可申请售后（ORD-ORD-07）。`;
      } else if (!isAfterSaleWindowOpen(order.status, deadlineIso) && !order.after_sale_eligible) {
        blockedKind = 'expired';
        blockedText = '订单完成已超过 7 天，售后申请入口已关闭（409 AFTER_SALE_EXPIRED）。';
      }
      this.rawItems = order.items;
      const drafts = order.items.map((it, idx) => {
        const firstAvailable = order.items.findIndex((x) => x.refundable_qty > 0);
        return makeDraft(it, idx === firstAvailable ? 1 : 0);
      });
      if (!active && order.status === 'completed' && !drafts.some((d) => d.maxQty > 0)) {
        blockedKind = 'none_refundable';
        blockedText = '该订单所有明细行均已退款完成，无剩余可退数量或金额（REFUND_EXCEEDS_PAID）。';
      }
      const totalMaxQty = order.items.reduce((s, it) => s + Math.max(0, it.refundable_qty), 0);
      const refundableKinds = drafts.filter((d) => d.maxQty > 0).length;
      this.setData({
        loading: false,
        blockedKind,
        blockedText,
        activeAfterSaleId: active ? active.id : 0,
        orderId: order.id,
        orderNo: order.order_no,
        orderPayText: formatMoney(order.pay_amount),
        deadlineText: deadlineIso ? formatBeijingDateTime(deadlineIso) : '完成后第 7 天 23:59',
        refundableSummaryText: `可退 ${refundableKinds} 种 · 共 ${totalMaxQty} 件`,
        lineDrafts: drafts,
      });
      this.syncSummary(drafts);
    } catch (err) {
      this.setData({ loading: false, loadError: orderActionErrorText(err, '订单信息加载失败，请稍后重试') });
    }
  },

  syncSummary(drafts: LineDraft[]) {
    let totalCents = 0;
    let count = 0;
    for (const d of drafts) {
      if (d.qty > 0) {
        count += 1;
        totalCents += yuanInputToCents(d.amountYuan) || 0;
      }
    }
    this.setData({
      lineDrafts: drafts,
      totalAmountCents: totalCents,
      totalAmountText: formatMoney(totalCents),
      selectedCount: count,
    });
  },

  findRawItem(orderItemId: number) {
    return this.rawItems.find((x) => x.id === orderItemId);
  },

  onToggleLine(e: WechatMiniprogram.CustomEvent<{ id: number }>) {
    const id = Number(e.currentTarget.dataset.id);
    const drafts = this.data.lineDrafts.map((d: LineDraft) => {
      if (d.orderItemId !== id || d.disabled) return d;
      return makeDraft(this.findRawItem(id)!, d.qty > 0 ? 0 : 1);
    });
    this.syncSummary(drafts);
  },

  onLineQtyMinus(e: WechatMiniprogram.CustomEvent<{ id: number }>) {
    const id = Number(e.currentTarget.dataset.id);
    const drafts = this.data.lineDrafts.map((d: LineDraft) => {
      if (d.orderItemId !== id) return d;
      const raw = this.findRawItem(id)!;
      return { ...makeDraft(raw, d.qty - 1), amountYuan: d.qty - 1 > 0 ? formatYuanPlain(lineRefundCapCents(raw, d.qty - 1)) : '0.00', capAmountText: formatMoney(lineRefundCapCents(raw, d.qty - 1)) };
    });
    this.syncSummary(drafts);
  },

  onLineQtyPlus(e: WechatMiniprogram.CustomEvent<{ id: number }>) {
    const id = Number(e.currentTarget.dataset.id);
    let overMax = false;
    const drafts = this.data.lineDrafts.map((d: LineDraft) => {
      if (d.orderItemId !== id) return d;
      if (d.qty + 1 > d.maxQty) {
        overMax = true;
        return d;
      }
      const raw = this.findRawItem(id)!;
      const nextQty = d.qty + 1;
      const cap = lineRefundCapCents(raw, nextQty);
      return { ...d, qty: nextQty, amountYuan: formatYuanPlain(cap), capAmountText: formatMoney(cap), amountError: '' };
    });
    if (overMax) {
      wx.showToast({ title: '申请数量不能超过可退数量', icon: 'none' });
      return;
    }
    this.syncSummary(drafts);
  },

  onLineAmountInput(e: WechatMiniprogram.CustomEvent<{ value: string }>) {
    const id = Number(e.currentTarget.dataset.id);
    const drafts = this.data.lineDrafts.map((d: LineDraft) => (d.orderItemId === id ? { ...d, amountYuan: e.detail.value, amountError: '' } : d));
    this.syncSummary(drafts);
  },

  onSelectType(e: WechatMiniprogram.CustomEvent<{ key: string }>) {
    const key = String(e.currentTarget.dataset.key || 'refund_only');
    this.setData({
      kind: key,
      types: TYPE_OPTIONS.map((t) => ({ key: t.key, label: t.label, active: t.key === key })),
    });
  },

  onSelectReason(e: WechatMiniprogram.CustomEvent<{ label: string }>) {
    const label = String(e.currentTarget.dataset.label || '');
    this.setData({
      reason: label,
      reasons: REASON_PRESETS.map((r) => ({ label: r, active: r === label })),
      submitError: '',
    });
  },

  onReasonInput(e: WechatMiniprogram.CustomEvent<{ value: string }>) {
    this.setData({ reason: e.detail.value });
  },

  onDescriptionInput(e: WechatMiniprogram.CustomEvent<{ value: string }>) {
    this.setData({ description: e.detail.value });
  },

  onEvidenceInput(e: WechatMiniprogram.CustomEvent<{ value: string }>) {
    this.setData({ evidenceInput: e.detail.value, evidenceError: '' });
  },

  onAddEvidence() {
    const url = this.data.evidenceInput.trim();
    if (!url) return;
    if (!/^https?:\/\//.test(url) || url.length > 512) {
      this.setData({ evidenceError: '凭证地址需为 http(s) 链接且不超过 512 字符（本地未伪造 OSS 上传）' });
      return;
    }
    if (this.data.evidenceUrls.length >= 3) {
      this.setData({ evidenceError: '售后凭证最多上传 3 张' });
      return;
    }
    if (this.data.evidenceUrls.includes(url)) {
      this.setData({ evidenceError: '该凭证链接已添加' });
      return;
    }
    this.setData({ evidenceUrls: [...this.data.evidenceUrls, url], evidenceInput: '', evidenceError: '' });
  },

  onRemoveEvidence(e: WechatMiniprogram.CustomEvent<{ index: number }>) {
    const idx = Number(e.currentTarget.dataset.index);
    this.setData({ evidenceUrls: this.data.evidenceUrls.filter((_x: string, i: number) => i !== idx), evidenceError: '' });
  },

  onPreviewEvidence(e: WechatMiniprogram.CustomEvent<{ url: string }>) {
    const url = String(e.currentTarget.dataset.url || '');
    if (url && typeof wx.previewImage === 'function') {
      wx.previewImage({ current: url, urls: this.data.evidenceUrls });
    }
  },

  onViewActiveAfterSale() {
    if (this.data.activeAfterSaleId) wx.redirectTo({ url: `/pages/after-sale/progress?id=${this.data.activeAfterSaleId}` });
  },

  onBackOrder() {
    wx.redirectTo({ url: `/pages/order/detail?id=${this.data.orderId || this.orderRef}` });
  },

  async onSubmit() {
    if (this.data.submitting) return;
    if (this.data.blockedKind) return;
    if (!this.data.reason.trim()) {
      this.setData({ submitError: '请填写或选择申请原因' });
      return;
    }
    if ([...this.data.reason.trim()].length > 100) {
      this.setData({ submitError: '申请原因不能超过 100 字' });
      return;
    }
    if ([...this.data.description.trim()].length > 500) {
      this.setData({ submitError: '问题说明不能超过 500 字' });
      return;
    }
    const selected = (this.data.lineDrafts as LineDraft[]).filter((d) => d.qty > 0);
    if (!selected.length) {
      this.setData({ submitError: '请选择至少一行售后商品及退货数量（items 不能为空）' });
      return;
    }
    let amountInvalid = false;
    const nextDrafts = (this.data.lineDrafts as LineDraft[]).map((d) => {
      if (d.qty <= 0) return { ...d, amountError: '' };
      const cents = yuanInputToCents(d.amountYuan);
      if (cents === null || cents < 1) {
        amountInvalid = true;
        return { ...d, amountError: '退款金额需为不小于 0.01 元的金额（至少 1 分）' };
      }
      return { ...d, amountError: '' };
    });
    if (amountInvalid) {
      this.setData({ lineDrafts: nextDrafts, submitError: '退款金额必须不小于 1 分（ORD-E-15）' });
      return;
    }

    const items = selected.map((d) => ({
      order_item_id: d.orderItemId,
      qty: d.qty,
      refund_amount: yuanInputToCents(d.amountYuan) || 0,
    }));
    const amountSum = items.reduce((s, x) => s + x.refund_amount, 0);

    this.setData({ submitting: true, submitError: '', hasActiveConflict: false });
    try {
      const created = await createMpAfterSale(this.data.orderId || this.orderRef, {
        type: this.data.kind,
        reason: this.data.reason.trim(),
        description: this.data.description.trim() || undefined,
        evidence_urls: this.data.evidenceUrls,
        amount: amountSum,
        items,
      });
      wx.showToast({ title: '售后申请已提交', icon: 'none' });
      wx.redirectTo({ url: `/pages/after-sale/progress?id=${created.id}` });
    } catch (err) {
      const code = (err as { code?: string })?.code || '';
      this.setData({
        submitting: false,
        submitError: orderActionErrorText(err, '售后申请提交失败，请稍后重试'),
        hasActiveConflict: code === 'AFTER_SALE_EXISTS',
      });
      if (code === 'REFUND_EXCEEDS_PAID' || code === 'QTY_EXCEEDS_REFUNDABLE') {
        // 保留用户输入的超额数值用于对照修正，展示服务端 409 原始冲突信息
        this.setData({ submitError: orderActionErrorText(err, '退款金额超过所选明细行可退金额') });
      } else if (code === 'AFTER_SALE_EXPIRED') {
        void this.loadOrder();
        this.setData({ submitError: orderActionErrorText(err, '售后申请已超期') });
      }
    }
  },
});
