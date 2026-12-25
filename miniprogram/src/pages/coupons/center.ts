import { claimCoupon, fetchCouponCenter, type CouponCenterItem } from '../../api/marketing';
import { getAccessToken } from '../../utils/session';
import { getStatusBarHeight } from '../../utils/userFormat';
import { couponConditionText, couponValidityText, marketingMpErrorText, money } from '../../utils/marketing';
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

interface CouponView extends CouponCenterItem {
  amountText: string;
  conditionText: string;
  validityText: string;
  limitText: string;
  buttonText: string;
}

function toView(c: CouponCenterItem): CouponView {
  return {
    ...c,
    amountText: money(c.amount).replace('.00', ''),
    conditionText: couponConditionText(c.threshold),
    validityText: couponValidityText(c),
    limitText: `每人限领 ${c.per_user_limit} 张 · 已领 ${c.claimed_count} 张 · 剩余 ${c.remaining_qty} 张`,
    buttonText: c.sold_out ? '已抢完' : c.limit_reached ? '已达限领' : c.claimable ? '立即领取' : '不可领取',
  };
}

Page({
  data: {
    statusBarHeight: 20, loading: true, loadError: '', items: [] as CouponView[], claimingId: 0, actionNotice: '', actionError: '',
    ...initialTermsModalData(),
  },
  onLoad() { this.setData({ statusBarHeight: getStatusBarHeight() }); void this.loadList(); },
  onShow() { if (this.loadedOnce) void this.loadList(true); },
  loadedOnce: false,

  async loadList(silent = false) {
    if (!getAccessToken()) { this.setData({ loading: false, loadError: '请先登录后领取和使用优惠券', unauthorized: true }); return; }
    if (!silent) this.setData({ loading: true, loadError: '', unauthorized: false });
    try {
      const res = await fetchCouponCenter();
      this.loadedOnce = true;
      this.setData({ loading: false, items: res.items.map(toView) });
    } catch (err) {
      this.loadedOnce = true;
      if (silent && this.data.items.length) wx.showToast({ title: '刷新失败，已保留当前列表', icon: 'none' });
      else this.setData({ loading: false, loadError: marketingMpErrorText(err, '领券中心加载失败'), unauthorized: (err as { statusCode?: number })?.statusCode === 401 });
    }
  },
  onRetry() { void this.loadList(false); },
  onBack() { if (getCurrentPages().length > 1) wx.navigateBack({ delta: 1 }); else wx.reLaunch({ url: '/pages/member/center' }); },
  goLogin() { wx.reLaunch({ url: '/pages/login/index' }); },
  goMine() { wx.navigateTo({ url: '/pages/coupons/mine' }); },

  async onClaim(e: { currentTarget?: { dataset?: { id?: number } } }) {
    const id = Number(e?.currentTarget?.dataset?.id || 0);
    const item = this.data.items.find((c) => c.template_id === id);
    if (!item || !item.claimable || this.data.claimingId) return;
    if (!getAccessToken()) { this.setData({ actionError: '请先登录后再领取优惠券' }); return; }
    this.setData({ claimingId: id, actionError: '', actionNotice: '' });
    try {
      const allowed = await ensureTermsBeforeCoreAction(this);
      if (!allowed) { this.setData({ claimingId: 0, actionError: '请先同意最新《用户协议》和《隐私政策》后再领券' }); return; }
      const res = await claimCoupon(id);
      this.setData({ claimingId: 0, actionNotice: `「${item.name}」领取成功，已放入我的券` });
      await this.loadList(true);
      wx.showToast({ title: '领取成功', icon: 'success' });
      void res;
    } catch (err) {
      this.setData({ claimingId: 0, actionError: marketingMpErrorText(err, '领取失败') });
      if (isTermsNotAcceptedError(err)) await syncTermsGateModal(this, 'gate', true).catch(() => {});
      await this.loadList(true);
    }
  },

  onTermsToggleDoc(e: { currentTarget?: { dataset?: Record<string, unknown> } }) { onTermsModalToggleDoc(this, e); },
  onTermsCloseModal() { onTermsModalClose(this); },
  onTermsModalViewDoc(e: { currentTarget?: { dataset?: Record<string, unknown> } }) { onTermsModalViewDoc(e); },
  async onTermsSubmit() {
    const source = this.data.termsModalMode === 'gate' ? 'order_gate' : 'version_update';
    await submitTermsModalConsents(this, source);
  },
});
