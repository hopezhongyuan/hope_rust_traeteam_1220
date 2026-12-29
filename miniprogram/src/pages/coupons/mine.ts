import { fetchMyCoupons, type CouponInstanceItem } from '../../api/marketing';
import { getStatusBarHeight } from '../../utils/userFormat';
import { couponConditionText, marketingMpErrorText, money } from '../../utils/marketing';
import { formatBeijingDateTime } from '../../utils/time';

interface MyCouponView extends CouponInstanceItem {
  amountText: string;
  conditionText: string;
  validText: string;
  statusLabel: string;
  statusClass: string;
  footerText: string;
}

function toView(c: CouponInstanceItem): MyCouponView {
  const unused = c.status === 'unused';
  return {
    ...c,
    amountText: money(c.amount).replace('.00', ''),
    conditionText: couponConditionText(c.threshold),
    validText: unused ? `有效期至 ${formatBeijingDateTime(c.valid_to)}` : c.status === 'expired' ? `已于 ${formatBeijingDateTime(c.valid_to)} 过期` : `至 ${formatBeijingDateTime(c.valid_to)}`,
    statusLabel: unused ? '未使用' : c.status === 'used' ? '已使用' : '已过期',
    statusClass: unused ? 'mk-badge-blue' : 'mk-badge-gray',
    footerText: c.status === 'used' ? `已绑定订单 ${c.used_order_no || '—'}` : c.status === 'expired' ? '已过期不可使用 · 退款亦不退已过期券' : '可与会员折扣叠加 · 一单仅用一张',
  };
}

Page({
  data: {
    statusBarHeight: 20, loading: true, loadError: '', tab: 'unused',
    items: [] as MyCouponView[], counts: { unused: 0, used: 0, expired: 0, total: 0 },
  },
  onLoad(query: Record<string, string | undefined>) {
    const tab = ['unused', 'used', 'expired'].includes(query?.tab || '') ? String(query?.tab) : 'unused';
    this.setData({ statusBarHeight: getStatusBarHeight(), tab });
    void this.loadList();
  },
  onShow() { if (this.loadedOnce) void this.loadList(true); },
  loadedOnce: false,
  async loadList(silent = false) {
    if (!silent) this.setData({ loading: true, loadError: '' });
    try {
      const res = await fetchMyCoupons(this.data.tab);
      this.loadedOnce = true;
      this.setData({ loading: false, items: res.items.filter((i) => i.status !== 'voided').map(toView), counts: res.counts });
    } catch (err) {
      if (silent && this.data.items.length) wx.showToast({ title: '刷新失败', icon: 'none' });
      else this.setData({ loading: false, loadError: marketingMpErrorText(err, '我的券加载失败') });
    }
  },
  onTab(e: { currentTarget?: { dataset?: { tab?: string } } }) {
    const tab = e?.currentTarget?.dataset?.tab || 'unused';
    if (tab === this.data.tab) return;
    this.setData({ tab });
    void this.loadList();
  },
  onRetry() { void this.loadList(); },
  onBack() { if (getCurrentPages().length > 1) wx.navigateBack({ delta: 1 }); else wx.reLaunch({ url: '/pages/member/center' }); },
  goCenter() { wx.navigateTo({ url: '/pages/coupons/center' }); },
  goUse() { wx.navigateTo({ url: '/pages/product/list' }); },
});
