import { fetchMpWithdrawals } from '../../api/distribution';
import { MpApiError } from '../../api/request';
import { clearSession, getAccessToken } from '../../utils/session';
import {
  distMpErrorMessage,
  formatYuan,
  getStatusBarHeight,
  toWithdrawRowView,
  type WithdrawRowView,
} from '../../utils/distribution';

Page({
  data: {
    statusBarHeight: 20,
    loading: true,
    loadError: '',
    notDistributor: false,
    activeStatus: '',
    rows: [] as WithdrawRowView[],
    total: 0,
    page: 1,
    hasMore: false,
    loadingMore: false,
    loadMoreError: '',
    withdrawableText: '¥0.00',
    frozenText: '¥0.00',
    createdNo: '',
  },

  loadedOnce: false,

  onLoad(query: Record<string, string | undefined>) {
    this.setData({
      statusBarHeight: getStatusBarHeight(),
      createdNo: query?.created || '',
    });
    if (!getAccessToken()) {
      wx.reLaunch({ url: '/pages/login/index' });
      return;
    }
    void this.loadFirst();
  },

  onShow() {
    if (this.loadedOnce) void this.loadFirst(true);
  },

  async loadFirst(silent = false) {
    if (!silent) this.setData({ loading: true, loadError: '', loadMoreError: '', notDistributor: false });
    try {
      const res = await fetchMpWithdrawals({
        status: this.data.activeStatus || undefined,
        page: 1,
        page_size: 20,
      });
      this.loadedOnce = true;
      this.setData({
        loading: false,
        rows: (res.items || []).map(toWithdrawRowView),
        total: res.total,
        page: 1,
        hasMore: Boolean(res.has_more),
        withdrawableText: formatYuan(res.withdrawable_amount),
        frozenText: formatYuan(res.frozen_amount),
      });
    } catch (err) {
      if (err instanceof MpApiError && err.statusCode === 401) {
        clearSession();
        wx.reLaunch({ url: '/pages/login/index' });
        return;
      }
      if (err instanceof MpApiError && err.code === 'NOT_A_DISTRIBUTOR') {
        this.setData({ loading: false, notDistributor: true });
        return;
      }
      if (silent && this.data.rows.length) wx.showToast({ title: '刷新失败，已保留当前记录', icon: 'none' });
      else this.setData({ loading: false, loadError: distMpErrorMessage(err) });
    }
  },

  async onLoadMore() {
    if (this.data.loading || this.data.loadingMore || !this.data.hasMore) return;
    const nextPage = this.data.page + 1;
    this.setData({ loadingMore: true, loadMoreError: '' });
    try {
      const res = await fetchMpWithdrawals({
        status: this.data.activeStatus || undefined,
        page: nextPage,
        page_size: 20,
      });
      const seen = new Set(this.data.rows.map((r) => r.id));
      const merged = [...this.data.rows];
      for (const row of (res.items || []).map(toWithdrawRowView)) {
        if (!seen.has(row.id)) {
          seen.add(row.id);
          merged.push(row);
        }
      }
      this.setData({
        rows: merged,
        page: nextPage,
        hasMore: Boolean(res.has_more),
        loadingMore: false,
        withdrawableText: formatYuan(res.withdrawable_amount),
        frozenText: formatYuan(res.frozen_amount),
      });
    } catch (err) {
      this.setData({ loadingMore: false, loadMoreError: distMpErrorMessage(err) });
    }
  },

  onRetry() {
    void this.loadFirst(false);
  },

  onSelectStatus(e: WechatMiniprogram.CustomEvent) {
    const status = String(e.currentTarget.dataset.status || '');
    if (status === this.data.activeStatus) return;
    this.setData({ activeStatus: status });
    void this.loadFirst();
  },

  goApply() {
    wx.navigateTo({ url: '/pages/distribution/withdraw-apply' });
  },

  onBack() {
    if (getCurrentPages().length > 1) wx.navigateBack({ delta: 1 });
    else wx.reLaunch({ url: '/pages/distribution/center' });
  },
});
