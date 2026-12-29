import { fetchMpBalanceLedger } from '../../api/user';
import { MpApiError } from '../../api/request';
import { getAccessToken } from '../../utils/session';
import { balanceBizLabel, formatCount, formatSignedYuanText, formatYuanText, getStatusBarHeight, mpUserErrorMessage } from '../../utils/userFormat';
import type { BalanceLedgerItem } from '../../types';
import { formatBeijingDateTime } from '../../utils/time';

interface BalanceRowView {
  id: number;
  title: string;
  subText: string;
  changeText: string;
  isPlus: boolean;
  balanceText: string;
}

function toRowView(item: BalanceLedgerItem): BalanceRowView {
  return {
    id: item.id,
    title: balanceBizLabel(item.biz_type),
    subText: `${formatBeijingDateTime(item.created_at)} · ${item.biz_id}`,
    changeText: formatSignedYuanText(item.change_cents),
    isPlus: item.change_cents >= 0,
    balanceText: `余额 ${formatYuanText(item.balance_after_cents)}`,
  };
}

Page({
  data: {
    statusBarHeight: 20,
    loading: true,
    loadError: '',
    rows: [] as BalanceRowView[],
    balanceYuanText: '¥0.00',
    balanceCentsText: '0 分',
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

  async loadFirst() {
    this.setData({ loading: true, loadError: '', loadMoreError: '' });
    try {
      const res = await fetchMpBalanceLedger({ page: 1, page_size: 20 });
      this.setData({
        loading: false,
        rows: res.items.map(toRowView),
        balanceYuanText: `¥${res.account.balance_yuan}`,
        balanceCentsText: `${formatCount(res.account.balance_cents)} 分`,
        page: 1,
        hasMore: Boolean(res.has_more),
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
      const res = await fetchMpBalanceLedger({ page: nextPage, page_size: 20 });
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
        hasMore: Boolean(res.has_more),
        balanceYuanText: `¥${res.account.balance_yuan}`,
        balanceCentsText: `${formatCount(res.account.balance_cents)} 分`,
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
