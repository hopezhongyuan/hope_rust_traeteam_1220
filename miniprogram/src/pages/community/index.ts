import { fetchCommunityTopics, fetchMyCommunityTopics, type CommunityTopicItem } from '../../api/marketing';
import { getAccessToken } from '../../utils/session';
import { getStatusBarHeight } from '../../utils/userFormat';
import { communityStatusText, communityStatusTone, marketingMpErrorText } from '../../utils/marketing';
import { formatBeijingDateTime } from '../../utils/time';

interface TopicView extends CommunityTopicItem {
  statusLabel: string;
  statusClass: string;
  timeText: string;
  summary: string;
  showStatus: boolean;
}

function toView(t: CommunityTopicItem): TopicView {
  return {
    ...t,
    statusLabel: communityStatusText(t.status),
    statusClass: communityStatusTone(t.status),
    timeText: formatBeijingDateTime(t.created_at),
    summary: t.content.length > 110 ? `${t.content.slice(0, 110)}…` : t.content,
    showStatus: t.status !== 'approved' || t.is_own,
  };
}

Page({
  data: {
    statusBarHeight: 20, loading: true, loadError: '', tab: 'all', keyword: '',
    rows: [] as TopicView[], page: 1, hasMore: false, loadingMore: false, unauthorized: false,
  },
  onLoad(query: Record<string, string | undefined>) {
    const tab = query?.tab === 'mine' ? 'mine' : 'all';
    this.setData({ statusBarHeight: getStatusBarHeight(), tab });
    void this.loadFirst();
  },
  onShow() { if (this.loadedOnce) void this.loadFirst(true); },
  loadedOnce: false,

  async loadFirst(silent = false) {
    if (!getAccessToken()) { this.setData({ loading: false, unauthorized: true, loadError: '' }); return; }
    if (!silent) this.setData({ loading: true, loadError: '', unauthorized: false });
    try {
      const res = this.data.tab === 'mine' ? await fetchMyCommunityTopics(1) : await fetchCommunityTopics(1, this.data.keyword);
      this.loadedOnce = true;
      this.setData({ loading: false, rows: res.items.map(toView), page: 1, hasMore: res.has_more });
    } catch (err) {
      if (silent && this.data.rows.length) wx.showToast({ title: '刷新失败，已保留列表', icon: 'none' });
      else this.setData({ loading: false, loadError: marketingMpErrorText(err, '社区内容加载失败'), unauthorized: (err as { statusCode?: number })?.statusCode === 401 });
    }
  },
  onRetry() { void this.loadFirst(); },
  onBack() { if (getCurrentPages().length > 1) wx.navigateBack({ delta: 1 }); else wx.reLaunch({ url: '/pages/index/index' }); },
  goLogin() { wx.reLaunch({ url: '/pages/login/index' }); },
  onTab(e: { currentTarget?: { dataset?: { tab?: string } } }) {
    const tab = e?.currentTarget?.dataset?.tab || 'all';
    if (tab === this.data.tab) return;
    this.setData({ tab });
    void this.loadFirst();
  },
  onKeywordInput(e: WechatMiniprogram.CustomEvent<{ value: string }>) { this.setData({ keyword: e.detail.value }); },
  onSearch() { void this.loadFirst(); },
  onTopicTap(e: { currentTarget?: { dataset?: { id?: number } } }) {
    const id = Number(e?.currentTarget?.dataset?.id || 0);
    if (id) wx.navigateTo({ url: `/pages/community/detail?id=${id}` });
  },
  onPublish() { wx.navigateTo({ url: '/pages/community/edit' }); },
  onResubmit(e: { currentTarget?: { dataset?: { id?: number } } }) {
    const id = Number(e?.currentTarget?.dataset?.id || 0);
    if (id) wx.navigateTo({ url: `/pages/community/edit?resubmitId=${id}` });
  },
  async onLoadMore() {
    if (this.data.loading || this.data.loadingMore || !this.data.hasMore) return;
    const next = this.data.page + 1;
    this.setData({ loadingMore: true });
    try {
      const res = this.data.tab === 'mine' ? await fetchMyCommunityTopics(next) : await fetchCommunityTopics(next, this.data.keyword);
      const seen = new Set(this.data.rows.map((r) => r.id));
      this.setData({ rows: [...this.data.rows, ...res.items.map(toView).filter((r) => !seen.has(r.id))], page: next, hasMore: res.has_more, loadingMore: false });
    } catch { this.setData({ loadingMore: false }); }
  },
});
