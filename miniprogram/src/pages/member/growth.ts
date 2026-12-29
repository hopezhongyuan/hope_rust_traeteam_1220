import { fetchGrowthLedger } from '../../api/marketing';
import { getAccessToken } from '../../utils/session';
import { getStatusBarHeight } from '../../utils/userFormat';
import { formatPoints, formatSigned, marketingMpErrorText, sourceLabel } from '../../utils/marketing';
import { formatBeijingDateTime } from '../../utils/time';

function rowView(r: { id: number; change_value: number; balance_after: number; source: string; order_no: string | null; level_before: string | null; level_after: string | null; created_at: string }) {
  return {
    id: r.id,
    title: sourceLabel(r.source),
    changeText: formatSigned(r.change_value),
    isPlus: r.change_value >= 0,
    balanceText: `累计 ${formatPoints(r.balance_after)}`,
    subText: `${formatBeijingDateTime(r.created_at)}${r.order_no ? ` · 订单 ${r.order_no}` : ''}`,
    levelText: r.level_after && r.level_after !== r.level_before ? `${r.level_before || '无'} → ${r.level_after}` : '',
  };
}

Page({
  data: {
    statusBarHeight: 20,
    loading: true,
    loadError: '',
    levelName: '',
    growthText: '0',
    rows: [] as ReturnType<typeof rowView>[],
    page: 1,
    hasMore: false,
    loadingMore: false,
  },
  onLoad() {
    this.setData({ statusBarHeight: getStatusBarHeight() });
    void this.loadFirst();
  },
  onBack() { if (getCurrentPages().length > 1) wx.navigateBack({ delta: 1 }); else wx.reLaunch({ url: '/pages/member/center' }); },
  onRetry() { void this.loadFirst(); },
  async loadFirst() {
    if (!getAccessToken()) { this.setData({ loading: false, loadError: '请先登录后查看成长值流水' }); return; }
    this.setData({ loading: true, loadError: '' });
    try {
      const res = await fetchGrowthLedger(1, 20);
      this.setData({ loading: false, levelName: res.level_name, growthText: formatPoints(res.growth_value), rows: res.items.map(rowView), page: 1, hasMore: res.has_more });
    } catch (err) {
      this.setData({ loading: false, loadError: marketingMpErrorText(err, '成长值流水加载失败') });
    }
  },
  async onLoadMore() {
    if (this.data.loading || this.data.loadingMore || !this.data.hasMore) return;
    const next = this.data.page + 1;
    this.setData({ loadingMore: true });
    try {
      const res = await fetchGrowthLedger(next, 20);
      const seen = new Set(this.data.rows.map((r) => r.id));
      this.setData({ rows: [...this.data.rows, ...res.items.map(rowView).filter((r) => !seen.has(r.id))], page: next, hasMore: res.has_more, loadingMore: false });
    } catch {
      this.setData({ loadingMore: false });
      wx.showToast({ title: '加载更多失败，请重试', icon: 'none' });
    }
  },
});
