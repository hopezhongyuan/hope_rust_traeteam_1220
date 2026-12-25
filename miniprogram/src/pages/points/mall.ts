import { createPointsExchange, fetchMemberCenter, fetchPointsGoods, type ExchangeGoodsItem } from '../../api/marketing';
import { getAccessToken } from '../../utils/session';
import { getStatusBarHeight } from '../../utils/userFormat';
import { formatPoints, makeMarketingKey, marketingMpErrorText } from '../../utils/marketing';

interface GoodsView extends ExchangeGoodsItem {
  pointsText: string;
  stockText: string;
  actionLabel: string;
  actionDisabled: boolean;
  typeLabel: string;
}

function toGoodsView(item: ExchangeGoodsItem, balance: number): GoodsView {
  const canPoints = balance >= item.points;
  const actionDisabled = !item.exchangeable || !canPoints;
  const short = Math.max(0, item.points - balance);
  return {
    ...item,
    pointsText: formatPoints(item.points),
    stockText: item.stock > 0 ? `库存 ${formatPoints(item.stock)}` : '已兑完',
    typeLabel: item.type === 'coupon' ? '优惠券 · 即时发券' : '实物兑换',
    actionLabel: !canPoints ? `还差 ${formatPoints(short)} 分` : item.stock <= 0 ? '库存不足' : !item.exchangeable ? '已下架' : '立即兑换',
    actionDisabled,
  };
}

Page({
  data: {
    statusBarHeight: 20,
    loading: true,
    loadError: '',
    pointsBalance: 0,
    balanceText: '0',
    keyword: '',
    activeType: '',
    goods: [] as GoodsView[],
    page: 1,
    hasMore: false,
    loadingMore: false,
    submittingId: 0,
    submitError: '',
  },
  onLoad() {
    this.setData({ statusBarHeight: getStatusBarHeight() });
    void this.loadAll(false);
  },
  onShow() {
    if (this.data.pointsBalance > 0) void this.loadAll(true);
  },
  async loadAll(silent: boolean) {
    if (!getAccessToken()) { this.setData({ loading: false, loadError: '请先登录后进入积分商城' }); return; }
    if (!silent) this.setData({ loading: true, loadError: '' });
    try {
      const [center, list] = await Promise.all([fetchMemberCenter(), fetchPointsGoods({ keyword: this.data.keyword, type: this.data.activeType, page: 1, page_size: 20 })]);
      this.setData({
        loading: false, pointsBalance: center.points_balance, balanceText: formatPoints(center.points_balance),
        goods: list.items.map((i) => toGoodsView(i, center.points_balance)), page: 1, hasMore: list.has_more,
      });
    } catch (err) {
      if (silent && this.data.goods.length) wx.showToast({ title: '刷新失败，已保留当前列表', icon: 'none' });
      else this.setData({ loading: false, loadError: marketingMpErrorText(err, '积分商城加载失败') });
    }
  },
  onRetry() { void this.loadAll(false); },
  onBack() { if (getCurrentPages().length > 1) wx.navigateBack({ delta: 1 }); else wx.reLaunch({ url: '/pages/member/center' }); },
  onKeywordInput(e: WechatMiniprogram.CustomEvent<{ value: string }>) { this.setData({ keyword: e.detail.value }); },
  onSearch() { void this.loadAll(false); },
  onTypeTap(e: { currentTarget?: { dataset?: { type?: string } } }) {
    const type = e?.currentTarget?.dataset?.type || '';
    if (type === this.data.activeType) return;
    this.setData({ activeType: type });
    void this.loadAll(false);
  },
  goRecords() { wx.navigateTo({ url: '/pages/points/exchanges' }); },
  async onLoadMore() {
    if (this.data.loading || this.data.loadingMore || !this.data.hasMore) return;
    const next = this.data.page + 1;
    this.setData({ loadingMore: true });
    try {
      const list = await fetchPointsGoods({ keyword: this.data.keyword, type: this.data.activeType, page: next, page_size: 20 });
      const seen = new Set(this.data.goods.map((g) => g.id));
      const incoming = list.items.map((i) => toGoodsView(i, this.data.pointsBalance)).filter((i) => !seen.has(i.id));
      this.setData({ goods: [...this.data.goods, ...incoming], page: next, hasMore: list.has_more, loadingMore: false });
    } catch { this.setData({ loadingMore: false }); }
  },
  async onExchange(e: { currentTarget?: { dataset?: { id?: number } } }) {
    const id = Number(e?.currentTarget?.dataset?.id || 0);
    const item = this.data.goods.find((g) => g.id === id);
    if (!item || item.actionDisabled || this.data.submittingId) return;
    this.setData({ submittingId: id, submitError: '' });
    try {
      const res = await createPointsExchange(id, makeMarketingKey('exchange'));
      this.setData({ pointsBalance: res.points_balance, balanceText: formatPoints(res.points_balance) });
      wx.redirectTo({ url: `/pages/points/exchange-result?exchange_no=${encodeURIComponent(res.order.exchange_no)}` });
    } catch (err) {
      this.setData({ submitError: marketingMpErrorText(err, '积分兑换失败'), submittingId: 0 });
      void this.loadAll(true);
    }
  },
});
