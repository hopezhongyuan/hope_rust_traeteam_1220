import { fetchMpDistCommissions } from '../../api/distribution';
import { MpApiError } from '../../api/request';
import { clearSession, getAccessToken } from '../../utils/session';
import { distMpErrorMessage, getStatusBarHeight, toCommissionRowView, type CommissionRowView } from '../../utils/distribution';

Page({
  data: {
    statusBarHeight: 20,
    loading: true,
    loadError: '',
    notDistributor: false,
    activeStatus: '',
    level: 0,
    rows: [] as CommissionRowView[],
    total: 0,
    page: 1,
    hasMore: false,
    loadingMore: false,
    loadMoreError: '',
  },

  onLoad(query: Record<string, string | undefined>) {
    this.setData({ statusBarHeight: getStatusBarHeight(), activeStatus: query?.status || '' });
    if (!getAccessToken()) {
      wx.reLaunch({ url: '/pages/login/index' });
      return;
    }
    void this.loadFirst();
  },

  async loadFirst() {
    this.setData({ loading: true, loadError: '', loadMoreError: '', notDistributor: false });
    try {
      const res = await fetchMpDistCommissions({
        status: this.data.activeStatus || undefined,
        level: this.data.level || undefined,
        page: 1,
        page_size: 20,
      });
      this.setData({
        loading: false,
        rows: (res.items || []).map(toCommissionRowView),
        total: res.total,
        page: 1,
        hasMore: Boolean(res.has_more),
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
      this.setData({ loading: false, loadError: distMpErrorMessage(err) });
    }
  },

  async onLoadMore() {
    if (this.data.loading || this.data.loadingMore || !this.data.hasMore) return;
    const nextPage = this.data.page + 1;
    this.setData({ loadingMore: true, loadMoreError: '' });
    try {
      const res = await fetchMpDistCommissions({
        status: this.data.activeStatus || undefined,
        level: this.data.level || undefined,
        page: nextPage,
        page_size: 20,
      });
      const seen = new Set(this.data.rows.map((r) => r.id));
      const merged = [...this.data.rows];
      for (const row of (res.items || []).map(toCommissionRowView)) {
        if (!seen.has(row.id)) {
          seen.add(row.id);
          merged.push(row);
        }
      }
      this.setData({ rows: merged, page: nextPage, hasMore: Boolean(res.has_more), loadingMore: false });
    } catch (err) {
      this.setData({ loadingMore: false, loadMoreError: distMpErrorMessage(err) });
    }
  },

  onSelectStatus(e: WechatMiniprogram.CustomEvent) {
    const status = String(e.currentTarget.dataset.status || '');
    if (status === this.data.activeStatus) return;
    this.setData({ activeStatus: status });
    void this.loadFirst();
  },

  onSelectLevel(e: WechatMiniprogram.CustomEvent) {
    const lv = Number(e.currentTarget.dataset.level || 0);
    if (lv === this.data.level) return;
    this.setData({ level: lv });
    void this.loadFirst();
  },

  onRetry() {
    void this.loadFirst();
  },

  resetFilters() {
    this.setData({ activeStatus: '', level: 0 });
    void this.loadFirst();
  },

  goCenter() {
    wx.reLaunch({ url: '/pages/distribution/center' });
  },

  onBack() {
    if (getCurrentPages().length > 1) wx.navigateBack({ delta: 1 });
    else wx.reLaunch({ url: '/pages/distribution/center' });
  },
});
