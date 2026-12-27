import { fetchMpAddresses, createMpOrder, type AddressView } from '../../api/order';
import { fetchMyCoupons, type CouponInstanceItem } from '../../api/marketing';
import { fetchMpCart } from '../../api/cart';
import { normalizeCheckoutItems } from '../../utils/cart';
import { fetchMpProductDetail } from '../../api/request';
import type { MpProductDetail, MpSkuDto } from '../../types';
import { getAccessToken } from '../../utils/session';
import { getStatusBarHeight } from '../../utils/userFormat';
import { formatMoney, fullRegionAddress, makeNonce, orderActionErrorText } from '../../utils/order';
import { runOrderPayFlow } from '../../utils/payFlow';
import {
  ensureTermsBeforeCoreAction,
  initialTermsModalData,
  isTermsNotAcceptedError,
  onTermsModalClose,
  onTermsModalToggleDoc,
  onTermsModalViewDoc,
  submitTermsModalConsents,
  syncTermsGateModal,
} from '../../utils/termsGate';

function toSkuView(product: MpProductDetail, sku: MpSkuDto) {
  return {
    id: sku.id,
    specText: sku.spec_text || '默认规格',
    unitPriceCents: sku.price_cents,
    unitPriceText: formatMoney(sku.price_cents),
    imageUrl: product.main_image_url || '',
    stockText: sku.available_stock !== null && sku.available_stock !== undefined ? `可用库存 ${sku.available_stock} 件` : '库存以锁库结果为准',
  };
}

interface CouponOptionView {
  id: number;
  name: string;
  amount: number;
  threshold: number;
  amountText: string;
  thresholdText: string;
  validText: string;
  eligibleNow: boolean;
  stateHint: string;
}

function toCouponOption(c: CouponInstanceItem, itemAmountCents: number): CouponOptionView {
  const eligibleNow = itemAmountCents >= c.threshold;
  const amountText = formatMoney(c.amount);
  return {
    id: c.id,
    name: c.template_name,
    amount: c.amount,
    threshold: c.threshold,
    amountText,
    thresholdText: c.threshold > 0 ? formatMoney(c.threshold) : '',
    validText: `有效期至 ${new Date(Date.parse(c.valid_to) + 8 * 3600_000).toISOString().slice(0, 10)}`,
    eligibleNow,
    stateHint: c.threshold > 0 ? (eligibleNow ? `已满 ${formatMoney(c.threshold)}` : `未达 ${formatMoney(c.threshold)} 门槛`) : '无门槛可用',
  };
}

Page({
  data: {
    statusBarHeight: 20,
    loading: true,
    loadError: '',
    errorKind: '',
    productId: 0,
    skuId: 0,
    qty: 1,
    sku: null as ReturnType<typeof toSkuView> | null,
    source: '',
    cartMode: false,
    cartItems: [] as Array<{ sku_id: number; qty: number }>,
    cartLines: [] as Array<{
      sku_id: number;
      product_id: number;
      name: string;
      specText: string;
      imageUrl: string;
      unitPriceCents: number;
      unitPriceText: string;
      qty: number;
      lineAmountText: string;
      stockText: string;
      invalidLabel: string;
    }>,
    productName: '',
    itemAmountText: '¥0.00',
    estimatedPayText: '¥0.00',
    buyerNote: '',
    couponText: '',
    couponPickerOpen: false,
    couponsLoading: false,
    couponsError: '',
    couponOptions: [] as CouponOptionView[],
    selectedCouponId: 0,
    selectedCouponLabel: '不使用优惠券',
    couponDiscountPreviewText: '未使用',
    addressesCount: 0,
    selectedAddressId: 0,
    selectedAddress: null as { id: number; receiver: string; phoneText: string; fullText: string } | null,
    hasDefaultAddress: false,
    submitError: '',
    submitting: false,
    nonce: '',
    ...initialTermsModalData(),
  },

  rawAddresses: [] as AddressView[],
  lastNonceSignature: '',
  loadedOnce: false,
  initialCouponId: 0,
  rawCoupons: [] as CouponInstanceItem[],

  onLoad(query: Record<string, string | undefined>) {
    if (query.source === 'cart') {
      const normalized = normalizeCheckoutItems(query.items);
      this.setData({
        statusBarHeight: getStatusBarHeight(),
        source: 'cart',
        cartMode: true,
        cartItems: normalized.items,
        nonce: makeNonce(),
        selectedAddressId: Number(query.address_id || 0),
      });
      const initialCouponId = Number(query.coupon_instance_id || 0);
      if (Number.isInteger(initialCouponId) && initialCouponId > 0) {
        this.initialCouponId = initialCouponId;
        this.setData({ couponText: String(initialCouponId) });
      }
      if (normalized.error) {
        this.setData({ loading: false, errorKind: 'param', loadError: normalized.error });
        return;
      }
      void this.loadAll(false);
      return;
    }
    const productId = Number(query.id || query.product_id || 0);
    const skuId = Number(query.sku_id || 0);
    const qty = Math.min(99, Math.max(1, Number(query.qty) || 1));
    this.setData({
      statusBarHeight: getStatusBarHeight(),
      productId,
      skuId,
      qty,
      nonce: makeNonce(),
      selectedAddressId: Number(query.address_id || 0),
    });
    const initialCouponId = Number(query.coupon_instance_id || 0);
    if (Number.isInteger(initialCouponId) && initialCouponId > 0) {
      this.initialCouponId = initialCouponId;
      this.setData({ couponText: String(initialCouponId) });
    }
    if (!productId || !skuId) {
      this.setData({ loading: false, errorKind: 'param', loadError: '缺少商品或 SKU 参数，请从商品详情点击「立即购买」进入' });
      return;
    }
    void this.loadAll(false);
  },

  onShow() {
    if (this.loadedOnce && !this.data.submitting) {
      void this.refreshAddresses(true);
      void this.refreshMyCoupons();
    }
  },

  async loadAll(silent: boolean) {
    if (!silent) this.setData({ loading: true, loadError: '', errorKind: '' });
    if (this.data.cartMode) {
      try {
        const [cart, addrRes] = await Promise.all([
          fetchMpCart({ page: 1, page_size: 100 }),
          fetchMpAddresses(),
        ]);
        this.loadedOnce = true;
        this.rawAddresses = addrRes.items;
        const bySku = new Map(cart.items.map((i) => [i.sku_id, i]));
        const lines = this.data.cartItems.map((entry) => {
          const item = bySku.get(entry.sku_id);
          const unit = item ? item.price_cents : 0;
          const valid = Boolean(item && item.valid);
          return {
            sku_id: entry.sku_id,
            product_id: item ? item.product_id : 0,
            name: item ? item.product_name : '购物车商品已移除',
            specText: item ? item.spec_text : '',
            imageUrl: item ? item.image_url : '',
            unitPriceCents: unit,
            unitPriceText: formatMoney(unit),
            qty: entry.qty,
            lineAmountText: formatMoney(unit * entry.qty),
            stockText: !item
              ? '已不在购物车'
              : valid
                ? (item.available_stock > 0 ? `可用库存 ${item.available_stock} 件` : '已售罄')
                : (item.invalid_label || '已失效'),
            invalidLabel: valid ? '' : item ? item.invalid_label || '已失效' : '已移除',
          };
        });
        this.applyAddressSelection(addrRes.items, this.data.selectedAddressId);
        this.setData({
          loading: false,
          loadError: '',
          errorKind: '',
          cartLines: lines,
          addressesCount: addrRes.items.length,
        });
        this.refreshAmounts();
        void this.refreshMyCoupons();
      } catch (err) {
        const e = err as { statusCode?: number; code?: string };
        this.setData({
          loading: false,
          errorKind: e?.statusCode === 401 ? 'unauthorized' : e?.code === 'ACCOUNT_DISABLED' ? 'disabled' : 'network',
          loadError: orderActionErrorText(err, '购物车结算信息加载失败，请稍后重试'),
        });
      }
      return;
    }
    try {
      const [product, addrRes] = await Promise.all([
        fetchMpProductDetail(this.data.productId),
        fetchMpAddresses(),
      ]);
      this.loadedOnce = true;
      this.rawAddresses = addrRes.items;
      const sku = product.skus.find((s) => s.id === this.data.skuId) || product.skus[0];
      const skuView = sku ? toSkuView(product, sku) : null;
      this.applyAddressSelection(addrRes.items, this.data.selectedAddressId);
      this.setData({
        loading: false,
        skuId: sku ? sku.id : 0,
        sku: skuView,
        productName: product.name,
        addressesCount: addrRes.items.length,
      });
      this.refreshAmounts();
      void this.refreshMyCoupons();
    } catch (err) {
      const e = err as { statusCode?: number; code?: string };
      this.setData({
        loading: false,
        errorKind: e?.statusCode === 401 ? 'unauthorized' : e?.code === 'ACCOUNT_DISABLED' ? 'disabled' : 'network',
        loadError: orderActionErrorText(err, '确认订单信息加载失败，请稍后重试'),
      });
    }
  },

  applyAddressSelection(addresses: AddressView[], preferredId?: number) {
    const explicit = preferredId ? addresses.find((a) => a.id === preferredId) : undefined;
    const current = this.data.selectedAddressId ? addresses.find((a) => a.id === this.data.selectedAddressId) : undefined;
    const defaultAddr = addresses.find((a) => a.is_default);
    const chosen = explicit || current || defaultAddr || null;
    const view = chosen
      ? {
          id: chosen.id,
          receiver: chosen.receiver,
          phoneText: chosen.phone,
          fullText: fullRegionAddress(chosen),
        }
      : null;
    this.setData({
      selectedAddressId: chosen ? chosen.id : 0,
      selectedAddress: view,
      hasDefaultAddress: Boolean(defaultAddr),
      addressesCount: addresses.length,
    });
  },

  async refreshAddresses(silent: boolean) {
    try {
      const res = await fetchMpAddresses();
      this.rawAddresses = res.items;
      this.applyAddressSelection(res.items, 0);
    } catch (err) {
      if (!silent) this.setData({ submitError: orderActionErrorText(err, '地址刷新失败') });
    }
  },

  currentItemTotalCents(): number {
    if (this.data.cartMode) {
      return this.data.cartLines.reduce((sum, l) => sum + l.unitPriceCents * l.qty, 0);
    }
    return (this.data.sku ? this.data.sku.unitPriceCents : 0) * this.data.qty;
  },

  refreshAmounts() {
    const total = this.currentItemTotalCents();
    const options = this.rawCoupons.map((c) => toCouponOption(c, total));
    const selected = options.find((o) => o.id === this.data.selectedCouponId);
    const discount = selected && selected.eligibleNow ? selected.amount : 0;
    this.setData({
      itemAmountText: formatMoney(total),
      estimatedPayText: formatMoney(Math.max(1, total - discount)),
      couponDiscountPreviewText: selected ? (discount > 0 ? `−${formatMoney(discount)}` : '未达门槛') : '未使用',
    });
  },

  async refreshMyCoupons() {
    if (!getAccessToken()) return;
    this.setData({ couponsLoading: true, couponsError: '' });
    try {
      const itemAmount = this.currentItemTotalCents();
      const res = await fetchMyCoupons('unused');
      this.rawCoupons = res.items;
      const options = res.items.map((c) => toCouponOption(c, itemAmount));
      const wantedId = this.data.selectedCouponId || this.initialCouponId;
      const chosen = wantedId ? options.find((o) => o.id === wantedId) : undefined;
      const keepDeepLinkId = !chosen && this.initialCouponId > 0;
      this.setData({
        couponsLoading: false,
        couponOptions: options,
        selectedCouponId: chosen ? chosen.id : 0,
        couponText: chosen ? String(chosen.id) : keepDeepLinkId ? String(this.initialCouponId) : '',
        selectedCouponLabel: chosen ? `${chosen.name}（减 ${chosen.amountText}）` : keepDeepLinkId ? `券实例 #${this.initialCouponId}（提交时校验）` : '不使用优惠券',
      });
      this.refreshAmounts();
    } catch (err) {
      this.setData({ couponsLoading: false, couponsError: orderActionErrorText(err, '可用优惠券加载失败') });
    }
  },

  openCouponPicker() {
    this.setData({ couponPickerOpen: true });
    void this.refreshMyCoupons();
  },
  closeCouponPicker() { this.setData({ couponPickerOpen: false }); },
  noopConfirm() {},
  onSelectCoupon(e: { currentTarget?: { dataset?: { id?: number } } }) {
    this.initialCouponId = 0;
    const id = Number(e?.currentTarget?.dataset?.id || 0);
    const chosen = id ? this.data.couponOptions.find((o) => o.id === id) : undefined;
    if (id && !chosen) return;
    this.setData({
      couponPickerOpen: false,
      selectedCouponId: chosen ? chosen.id : 0,
      couponText: chosen ? String(chosen.id) : '',
      selectedCouponLabel: chosen ? `${chosen.name}（减 ${chosen.amountText}）` : '不使用优惠券',
      submitError: '',
    });
    this.refreshAmounts();
  },

  onRetry() {
    void this.loadAll(false);
  },

  onBack() {
    const pages = typeof getCurrentPages === 'function' ? getCurrentPages() : [];
    if (pages.length > 1) wx.navigateBack({ delta: 1 });
    else wx.reLaunch({ url: '/pages/category/index' });
  },

  onGoLogin() {
    wx.navigateTo({ url: '/pages/login/index' });
  },

  onMinusQty() {
    if (this.data.cartMode || this.data.qty <= 1) return;
    this.setData({ qty: this.data.qty - 1, submitError: '' });
    this.refreshAmounts();
  },

  onPlusQty() {
    if (this.data.cartMode) return;
    if (this.data.qty >= 99) {
      wx.showToast({ title: '单次购买数量上限为 99 件', icon: 'none' });
      return;
    }
    this.setData({ qty: this.data.qty + 1, submitError: '' });
    this.refreshAmounts();
  },

  onNoteInput(e: WechatMiniprogram.CustomEvent<{ value: string }>) {
    this.setData({ buyerNote: e.detail.value });
  },

  onCouponInput(e: WechatMiniprogram.CustomEvent<{ value: string }>) {
    this.setData({ couponText: e.detail.value, submitError: '' });
  },

  onChooseAddress() {
    if (this.data.cartMode) {
      const itemsParam = encodeURIComponent(JSON.stringify(this.data.cartItems));
      wx.navigateTo({
        url: `/pages/address/list?select=1&source=cart&items=${itemsParam}`,
      });
      return;
    }
    if (!this.data.productId || !this.data.skuId) return;
    wx.navigateTo({
      url: `/pages/address/list?select=1&product_id=${this.data.productId}&sku_id=${this.data.skuId}&qty=${this.data.qty}`,
    });
  },

  async onSubmit() {
    if (this.data.submitting) return;
    if (!getAccessToken()) {
      this.setData({ submitError: '请先登录微信账号后再提交订单' });
      return;
    }
    if (this.data.cartMode) {
      if (!this.data.cartLines.length || !this.data.cartItems.length) {
        this.setData({ submitError: '没有可结算的商品明细，请返回购物车重新勾选' });
        return;
      }
      const invalidLine = this.data.cartLines.find((l) => l.invalidLabel || l.qty < 1 || l.qty > 99);
      if (invalidLine) {
        this.setData({
          submitError: invalidLine.invalidLabel
            ? `商品「${invalidLine.name}」${invalidLine.invalidLabel}，请返回购物车移除后再结算`
            : `商品「${invalidLine.name}」数量需为 1–99 的整数`,
        });
        return;
      }
    } else {
      if (!this.data.skuId || !this.data.sku) {
        this.setData({ submitError: '未找到可购买的 SKU，请返回商品详情重新选择规格' });
        return;
      }
    }
    if (!this.data.selectedAddressId) {
      this.setData({ submitError: '请选择收货地址后再提交订单（无地址请先新增）' });
      return;
    }
    const qty = Number(this.data.qty);
    if (!this.data.cartMode && (!Number.isInteger(qty) || qty < 1 || qty > 99)) {
      this.setData({ submitError: '购买数量需为 1–99 的整数' });
      return;
    }
    let couponId: number | undefined;
    if (this.data.couponText.trim()) {
      const n = Number(this.data.couponText.trim());
      if (!Number.isInteger(n) || n <= 0) {
        this.setData({ submitError: '优惠券实例 ID 需为正整数，留空则不使用优惠券' });
        return;
      }
      couponId = n;
    }
    const signature = this.data.cartMode
      ? `cart:${this.data.cartItems.map((i) => `${i.sku_id}x${i.qty}`).join(',')}:${this.data.selectedAddressId}:${couponId || 0}`
      : `${this.data.skuId}:${qty}:${this.data.selectedAddressId}:${couponId || 0}`;
    let nonce = this.data.nonce || makeNonce();
    if (signature !== this.lastNonceSignature) {
      if (this.lastNonceSignature) nonce = makeNonce();
      this.lastNonceSignature = signature;
    }

    this.setData({ submitting: true, submitError: '', nonce });
    try {
      if (getAccessToken()) {
        const allowed = await ensureTermsBeforeCoreAction(this);
        if (!allowed) {
          this.setData({ submitting: false, submitError: '请先同意最新《用户协议》和《隐私政策》后再提交订单（未同意前限制下单）' });
          return;
        }
      }
      const order = await createMpOrder(
        this.data.cartMode
          ? {
              items: this.data.cartItems.map((i) => ({ sku_id: i.sku_id, qty: i.qty })),
              address_id: this.data.selectedAddressId,
              coupon_instance_id: couponId,
              nonce,
              buyer_note: this.data.buyerNote.trim() || undefined,
            }
          : {
              sku_id: this.data.skuId,
              qty,
              address_id: this.data.selectedAddressId,
              coupon_instance_id: couponId,
              nonce,
              buyer_note: this.data.buyerNote.trim() || undefined,
            },
      );
      const payResult = await runOrderPayFlow(order.id);
      const mockFlag = payResult.adapter === 'mock' ? '&mock=1' : '';
      if (payResult.outcome === 'paid') {
        wx.redirectTo({ url: `/pages/order/pay-result?id=${order.id}&mock=${mockFlag ? '1' : '0'}` });
      } else {
        wx.redirectTo({
          url: `/pages/order/pay-result?id=${order.id}&state=${payResult.outcome}&reason=${encodeURIComponent(payResult.message)}${mockFlag}`,
        });
      }
    } catch (err) {
      if (isTermsNotAcceptedError(err)) {
        this.setData({ submitError: '未同意最新条款（403 TERMS_NOT_ACCEPTED），请在弹窗中分别勾选同意后重新提交', submitting: false });
        try {
          await syncTermsGateModal(this, 'gate', true);
        } catch { /* 保留顶部 403 引导提示 */ }
        if (!this.data.termsModalVisible) {
          this.setData({ submitError: '未同意最新条款（403 TERMS_NOT_ACCEPTED）。可前往「我的 / 条款页」阅读并同意后重试' });
        }
        return;
      }
      this.setData({ submitError: orderActionErrorText(err, '提交订单失败，请稍后重试'), submitting: false });
      void this.refreshAddresses(true);
      if (this.data.cartMode) {
        void this.loadAll(true);
        return;
      }
      // 库存或商品状态可能变化，静默刷新 SKU 库存提示但保留表单
      try {
        const p = await fetchMpProductDetail(this.data.productId);
        const sku = p.skus.find((s) => s.id === this.data.skuId);
        if (sku) this.setData({ sku: toSkuView(p, sku) });
      } catch { /* ignore */ }
    }
  },

  onTermsToggleDoc(e: { currentTarget?: { dataset?: Record<string, unknown> } }) {
    onTermsModalToggleDoc(this, e);
  },

  onTermsCloseModal() {
    onTermsModalClose(this);
  },

  onTermsModalViewDoc(e: { currentTarget?: { dataset?: Record<string, unknown> } }) {
    onTermsModalViewDoc(e);
  },

  async onTermsSubmit() {
    const source = this.data.termsModalMode === 'gate' ? 'order_gate' : 'version_update';
    const ok = await submitTermsModalConsents(this, source);
    if (ok) this.setData({ submitError: '' });
  },
});
