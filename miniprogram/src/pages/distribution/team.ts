import { fetchMpDistTeam, type MpDownlineItem } from '../../api/distribution';
import { MpApiError } from '../../api/request';
import { clearSession, getAccessToken } from '../../utils/session';
import { distMpErrorMessage, formatYuan, getStatusBarHeight } from '../../utils/distribution';
import { formatBeijingDateTime } from '../../utils/time';

interface DownlineView {
  userId: number;
  name: string;
  initial: string;
  timeText: string;
  commissionText: string;
  isDistributor: boolean;
}

function toView(d: MpDownlineItem): DownlineView {
  return {
    userId: d.user_id,
    name: d.nickname || '微信用户',
    initial: (d.nickname || '微').slice(0, 1),
    timeText: `${formatBeijingDateTime(d.bound_at)} 绑定`,
    commissionText: formatYuan(d.total_commission),
    isDistributor: Boolean(d.distributor_id),
  };
}

Page({
  data: {
    statusBarHeight: 20,
    loading: true,
    loadError: '',
    notDistributor: false,
    parentName: '',
    parentInitial: '上',
    parentCode: '',
    parentBoundAt: '',
    hasParent: false,
    directCount: 0,
    secondCount: 0,
    activeTab: 'direct',
    directList: [] as DownlineView[],
    secondList: [] as DownlineView[],
  },

  onLoad() {
    this.setData({ statusBarHeight: getStatusBarHeight() });
    if (!getAccessToken()) {
      wx.reLaunch({ url: '/pages/login/index' });
      return;
    }
    void this.loadTeam();
  },

  async loadTeam() {
    this.setData({ loading: true, loadError: '', notDistributor: false });
    try {
      const res = await fetchMpDistTeam();
      this.setData({
        loading: false,
        parentName: res.parent?.nickname || '',
        parentInitial: (res.parent?.nickname || '上').slice(0, 1),
        parentCode: res.parent?.dist_code || '',
        parentBoundAt: res.parent ? formatBeijingDateTime(res.parent.bound_at) : '',
        hasParent: Boolean(res.parent),
        directCount: res.direct_count,
        secondCount: res.second_level_count,
        directList: (res.direct_downlines || []).map(toView),
        secondList: (res.second_level_downlines || []).map(toView),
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

  onSwitchTab(e: WechatMiniprogram.CustomEvent) {
    const tab = String(e.currentTarget.dataset.tab || 'direct');
    this.setData({ activeTab: tab === 'second' ? 'second' : 'direct' });
  },

  onRetry() {
    void this.loadTeam();
  },

  goCenter() {
    wx.reLaunch({ url: '/pages/distribution/center' });
  },

  onBack() {
    if (getCurrentPages().length > 1) wx.navigateBack({ delta: 1 });
    else wx.reLaunch({ url: '/pages/distribution/center' });
  },
});
