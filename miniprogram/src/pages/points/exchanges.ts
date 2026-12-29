import { fetchPointsExchange, fetchPointsExchanges, type ExchangeOrderItem } from '../../api/marketing';
import { getStatusBarHeight } from '../../utils/userFormat';
import { formatPoints, marketingMpErrorText } from '../../utils/marketing';
import { formatBeijingDateTime } from '../../utils/time';

interface RowView extends ExchangeOrderItem {
  timeText: string;
  pointsText: string;
  statusLabel: string;
  descText: string;
  couponValidText: string;
}

function toRow(i: ExchangeOrderItem): RowView {
  return {
    ...i,
    timeText: formatBeijingDateTime(i.created_at),
    pointsText: formatPoints(i.points),
    statusLabel: i.status === 'completed' ? '已完成' : '失败',
    descText: i.goods_type === 'coupon' ? (i.coupon ? `已发至我的券 · 至 ${formatBeijingDateTime(i.coupon.valid_to)}` : '优惠券兑换单') : '实物兑换 · 生成兑换单',
    couponValidText: i.coupon ? formatBeijingDateTime(i.coupon.valid_to) : '',
  };
}

Page({
  data: {
    statusBarHeight: 20, loading: true, loadError: '', status: '',
    rows: [] as RowView[], page: 1, hasMore: false, loadingMore: false,
    detail: null as RowView | null, detailError: '', detailLoading: false,
  },
  onLoad() { this.setData({ statusBarHeight: getStatusBarHeight() }); void this.loadFirst(); },
  onShow() { if (!this.data.loading && this.data.rows.length) void this.loadFirst(true); },
  onBack() { if (getCurrentPages().length > 1) wx.navigateBack({ delta: 1 }); else wx.reLaunch({ url: '/pages/points/mall' }); },
  onRetry() { void this.loadFirst(); },
  onFilter(e: { currentTarget?: { dataset?: { status?: string } } }) {
    const status = e?.currentTarget?.dataset?.status || '';
    if (status === this.data.status) return;
    this.setData({ status });
    void this.loadFirst();
  },
  async loadFirst(silent = false) {
    if (!silent) this.setData({ loading: true, loadError: '' });
    try {
      const res = await fetchPointsExchanges(1, this.data.status);
      this.setData({ loading: false, rows: res.items.map(toRow), page: 1, hasMore: res.has_more });
    } catch (err) {
      if (silent && this.data.rows.length) wx.showToast({ title: '刷新失败', icon: 'none' });
      else this.setData({ loading: false, loadError: marketingMpErrorText(err, '兑换记录加载失败') });
    }
  },
  async onLoadMore() {
    if (this.data.loading || this.data.loadingMore || !this.data.hasMore) return;
    const next = this.data.page + 1;
    this.setData({ loadingMore: true });
    try {
      const res = await fetchPointsExchanges(next, this.data.status);
      const seen = new Set(this.data.rows.map((r) => r.id));
      this.setData({ rows: [...this.data.rows, ...res.items.map(toRow).filter((r) => !seen.has(r.id))], page: next, hasMore: res.has_more, loadingMore: false });
    } catch { this.setData({ loadingMore: false }); }
  },
  async onDetail(e: { currentTarget?: { dataset?: { no?: string } } }) {
    const no = e?.currentTarget?.dataset?.no || '';
    if (!no || this.data.detailLoading) return;
    this.setData({ detailLoading: true, detailError: '', detail: this.data.rows.find((r) => r.exchange_no === no) || null });
    try {
      const item = await fetchPointsExchange(no);
      this.setData({ detail: toRow(item), detailLoading: false });
    } catch (err) { this.setData({ detailLoading: false, detailError: marketingMpErrorText(err) }); }
  },
  closeDetail() { this.setData({ detail: null, detailError: '' }); },
  noop() {},
  goMyCoupons() { wx.navigateTo({ url: '/pages/coupons/mine' }); },
  goMall() { wx.navigateTo({ url: '/pages/points/mall' }); },
});
