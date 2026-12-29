import { fetchMpPointLedger } from '../../api/user';
import { MpApiError } from '../../api/request';
import { getAccessToken } from '../../utils/session';
import { fetchPointViewPage, type PointFilter } from '../../utils/ledgerPage';
import { formatCount, formatSignedPointsText, getStatusBarHeight, mpUserErrorMessage, pointBizLabel } from '../../utils/userFormat';
import type { PointLedgerItem } from '../../types';
import { formatBeijingDateTime } from '../../utils/time';

interface PointRowView {
  id: number;
  title: string;
  subText: string;
  changeText: string;
  isPlus: boolean;
  balanceText: string;
}

function toRowView(item: PointLedgerItem): PointRowView {
  return {
    id: item.id,
    title: pointBizLabel(item.biz_type, item.remark),
    subText: `${formatBeijingDateTime(item.created_at)} · ${item.biz_id}`,
    changeText: formatSignedPointsText(item.change_amount),
    isPlus: item.change_amount >= 0,
    balanceText: `余额 ${formatCount(item.balance_after)}`,
  };
}

Page({
  data: {
    statusBarHeight: 20,
    loading: true,
    loadError: '',
    filter: 'all' as PointFilter,
    rows: [] as PointRowView[],
    balanceText: '0',
    earnedText: '0',
    spentText: '0',
    page: 1,
    hasMore: false,
    loadingMore: false,
    loadMoreError: '',
  },

  onLoad() {
    this.setData({ statusBarHeight: getStatusBarHeight() });
    if (!getAccessToken()) {
      wx.reLaunch({ url: '/pages/login/index' });
      return;
    }
    void this.loadFirst();
  },

  onBack() {
    try {
      if (getCurrentPages().length > 1) {
        wx.navigateBack({ delta: 1 });
        return;
      }
    } catch {
      // ignore
    }
    wx.reLaunch({ url: '/pages/mine/index' });
  },

  onSelectFilter(e: { currentTarget?: { dataset?: { filter?: string } } }) {
    const next = (e?.currentTarget?.dataset?.filter || 'all') as PointFilter;
    if (next === this.data.filter || this.data.loading || this.data.loadingMore) return;
    this.setData({ filter: next });
    void this.loadFirst();
  },

  async loadFirst() {
    this.setData({ loading: true, loadError: '', loadMoreError: '' });
    try {
      const res = await fetchPointViewPage(
        (p) => fetchMpPointLedger({ page: p, page_size: 20 }),
        this.data.filter,
        1,
      );
      this.setData({
        loading: false,
        rows: res.items.map(toRowView),
        balanceText: formatCount(res.account.balance),
        earnedText: formatCount(res.account.total_earned),
        spentText: formatCount(res.account.total_spent),
        page: 1,
        hasMore: res.hasMore,
      });
    } catch (err) {
      if (err instanceof MpApiError && err.statusCode === 401) {
        wx.reLaunch({ url: '/pages/login/index' });
        return;
      }
      this.setData({ loading: false, loadError: mpUserErrorMessage(err) });
    }
  },

  async onLoadMore() {
    if (this.data.loading || this.data.loadingMore || !this.data.hasMore) return;
    const nextPage = this.data.page + 1;
    this.setData({ loadingMore: true, loadMoreError: '' });
    try {
      const res = await fetchPointViewPage(
        (p) => fetchMpPointLedger({ page: p, page_size: 20 }),
        this.data.filter,
        nextPage,
      );
      const seen = new Set(this.data.rows.map((r) => r.id));
      const merged = [...this.data.rows];
      for (const item of res.items.map(toRowView)) {
        if (!seen.has(item.id)) {
          seen.add(item.id);
          merged.push(item);
        }
      }
      this.setData({
        rows: merged,
        page: nextPage,
        hasMore: res.hasMore,
        balanceText: formatCount(res.account.balance),
        earnedText: formatCount(res.account.total_earned),
        spentText: formatCount(res.account.total_spent),
      });
    } catch (err) {
      this.setData({ loadMoreError: mpUserErrorMessage(err) });
    } finally {
      this.setData({ loadingMore: false });
    }
  },

  onRetry() {
    void this.loadFirst();
  },
});
