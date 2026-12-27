import {
  createMpAddress,
  deleteMpAddress,
  fetchMpAddresses,
  setMpDefaultAddress,
  updateMpAddress,
  type AddressView,
} from '../../api/order';
import { getStatusBarHeight } from '../../utils/userFormat';
import { clearSession } from '../../utils/session';
import { fullRegionAddress, orderActionErrorText, validateAddressForm } from '../../utils/order';

function formatPhoneDisplay(phone: string): string {
  const digits = String(phone || '').replace(/\D/g, '');
  if (digits.length === 11) return `${digits.slice(0, 3)} ${digits.slice(3, 7)} ${digits.slice(7)}`;
  return phone;
}

function toCard(item: AddressView) {
  return {
    id: item.id,
    receiver: item.receiver,
    phoneText: formatPhoneDisplay(item.phone),
    fullText: fullRegionAddress(item),
    isDefault: item.is_default,
  };
}

Page({
  data: {
    statusBarHeight: 20,
    loading: true,
    loadError: '',
    items: [] as ReturnType<typeof toCard>[],
    total: 0,
    limit: 20,
    limitTip: '',
    selectMode: false,
    editorOpen: false,
    editingId: 0,
    editorTitle: '新增收货地址',
    form: { receiver: '', phone: '', province: '', city: '', district: '', detail: '', is_default: false },
    formError: '',
    formField: '',
    saving: false,
    actionBusy: false,
    deleteTargetId: 0,
    deleteTargetName: '',
  },

  productId: '',
  skuId: '',
  qty: 1,
  source: '',
  cartItems: '',

  onLoad(query: Record<string, string | undefined>) {
    this.productId = query.product_id || query.id || '';
    this.skuId = query.sku_id || '';
    this.source = query.source || '';
    this.cartItems = query.items || '';
    this.qty = Math.max(1, Number(query.qty) || 1);
    const selectMode = query.select === '1' || query.from === 'confirm';
    this.setData({ statusBarHeight: getStatusBarHeight(), selectMode });
    void this.loadAddresses().then(() => {
      if (query.edit === '1' && !this.data.editorOpen) this.openEditorForNew();
    });
  },

  onShow() {
    // 首次加载由 onLoad 完成
  },

  async loadAddresses() {
    this.setData({ loading: true, loadError: '' });
    try {
      const res = await fetchMpAddresses();
      this.lastRawItems = res.items;
      this.setData({
        items: res.items.map(toCard),
        total: res.total,
        limit: res.limit || 20,
        loading: false,
      });
    } catch (err) {
      const code = (err as { code?: string })?.code;
      if (code === 'ACCOUNT_DISABLED') {
        clearSession();
      }
      this.setData({ loading: false, loadError: orderActionErrorText(err, '地址簿加载失败，请检查网络后重试') });
    }
  },

  onRetry() {
    void this.loadAddresses();
  },

  onBack() {
    const pages = typeof getCurrentPages === 'function' ? getCurrentPages() : [];
    if (pages.length > 1) wx.navigateBack({ delta: 1 });
    else wx.reLaunch({ url: '/pages/mine/index' });
  },

  openEditorForNew() {
    if (this.data.total >= this.data.limit) {
      this.setData({ limitTip: `地址簿最多保存 ${this.data.limit} 条，已达上限（ADDRESS_LIMIT），请先删除不用的地址后再新增` });
      return;
    }
    this.setData({
      editorOpen: true,
      editingId: 0,
      editorTitle: '新增收货地址',
      form: {
        receiver: '',
        phone: '',
        province: '',
        city: '',
        district: '',
        detail: '',
        is_default: this.data.total === 0,
      },
      formError: '',
      formField: '',
      limitTip: '',
    });
  },

  onAdd() {
    this.openEditorForNew();
  },

  onEdit(e: WechatMiniprogram.CustomEvent<{ id: number }>) {
    const id = Number(e.currentTarget.dataset.id);
    const item = (this.lastRawItems || []).find((x) => x.id === id);
    if (!item) return;
    this.setData({
      editorOpen: true,
      editingId: id,
      editorTitle: '编辑收货地址',
      form: {
        receiver: item.receiver,
        phone: item.phone,
        province: item.province,
        city: item.city,
        district: item.district,
        detail: item.detail,
        is_default: item.is_default,
      },
      formError: '',
      formField: '',
    });
  },

  lastRawItems: [] as AddressView[],

  onFieldInput(e: WechatMiniprogram.CustomEvent<{ value: string }>) {
    const field = String(e.currentTarget.dataset.field || '');
    if (!field) return;
    this.setData({ form: { ...this.data.form, [field]: e.detail.value } });
  },

  onToggleDefault() {
    this.setData({ form: { ...this.data.form, is_default: !this.data.form.is_default } });
  },

  onCloseEditor() {
    if (this.data.saving) return;
    this.setData({ editorOpen: false, formError: '' });
  },

  async onSaveAddress() {
    if (this.data.saving) return;
    const form = this.data.form;
    const invalid = validateAddressForm(form);
    if (invalid) {
      this.setData({ formError: invalid.message, formField: invalid.field });
      return;
    }
    this.setData({ saving: true, formError: '', formField: '' });
    try {
      const payload = {
        receiver: form.receiver.trim(),
        phone: form.phone.replace(/[\s-]/g, ''),
        province: form.province.trim(),
        city: form.city.trim(),
        district: form.district.trim(),
        detail: form.detail.trim(),
        is_default: Boolean(form.is_default),
      };
      if (this.data.editingId) {
        await updateMpAddress(this.data.editingId, payload);
      } else {
        await createMpAddress(payload);
      }
      this.setData({ saving: false, editorOpen: false, limitTip: '' });
      wx.showToast({ title: '收货地址已保存', icon: 'none' });
      await this.loadAddresses();
    } catch (err) {
      this.setData({ saving: false, formError: orderActionErrorText(err, '保存地址失败，请稍后重试') });
    }
  },

  async onSetDefault(e: WechatMiniprogram.CustomEvent<{ id: number }>) {
    const id = Number(e.currentTarget.dataset.id);
    if (!id || this.data.actionBusy) return;
    this.setData({ actionBusy: true });
    try {
      await setMpDefaultAddress(id);
      await this.loadAddresses();
      wx.showToast({ title: '已设为默认地址', icon: 'none' });
    } catch (err) {
      wx.showToast({ title: orderActionErrorText(err, '设置默认失败').slice(0, 28), icon: 'none' });
    } finally {
      this.setData({ actionBusy: false });
    }
  },

  onAskDelete(e: WechatMiniprogram.CustomEvent<{ id: number; name: string }>) {
    const id = Number(e.currentTarget.dataset.id);
    this.setData({ deleteTargetId: id, deleteTargetName: String(e.currentTarget.dataset.name || '') });
  },

  onCancelDelete() {
    if (this.data.actionBusy) return;
    this.setData({ deleteTargetId: 0 });
  },

  async onConfirmDelete() {
    if (!this.data.deleteTargetId || this.data.actionBusy) return;
    const id = this.data.deleteTargetId;
    this.setData({ actionBusy: true });
    try {
      await deleteMpAddress(id);
      this.setData({ deleteTargetId: 0 });
      await this.loadAddresses();
      wx.showToast({ title: '地址已删除（默认地址被删后不自动指定）', icon: 'none' });
    } catch (err) {
      this.setData({ deleteTargetId: 0 });
      wx.showToast({ title: orderActionErrorText(err, '删除失败').slice(0, 30), icon: 'none' });
    } finally {
      this.setData({ actionBusy: false });
    }
  },

  onPickAddress(e: WechatMiniprogram.CustomEvent<{ id: number }>) {
    if (!this.data.selectMode) return;
    const id = Number(e.currentTarget.dataset.id);
    const params = this.source === 'cart'
      ? [
          `source=cart`,
          `items=${encodeURIComponent(this.cartItems)}`,
          `address_id=${id}`,
        ].join('&')
      : [
          `id=${encodeURIComponent(this.productId)}`,
          `sku_id=${encodeURIComponent(this.skuId)}`,
          `qty=${this.qty}`,
          `address_id=${id}`,
        ].join('&');
    wx.redirectTo({ url: `/pages/order/confirm?${params}` });
  },
});
