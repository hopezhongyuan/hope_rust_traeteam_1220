import {
  bindDistribution,
  fetchMpDistCenter,
  type MpCenterResponse,
} from '../../api/distribution';
import { MpApiError } from '../../api/request';
import { clearSession, getAccessToken } from '../../utils/session';
import {
  bindNoticeFromResponse,
  commissionStatusChipClass,
  commissionStatusLabel,
  distMpErrorMessage,
  extractDistFromQuery,
  formatRatePercent,
  formatYuan,
  getStatusBarHeight,
} from '../../utils/distribution';
import { formatMinuteBj } from '../../utils/userFormat';

interface RecentView {
  id: number;
  title: string;
  meta: string;
  amountText: string;
  statusLabel: string;
  tagClass: string;
  amountClass: string;
}

function toRecent(item: MpCenterResponse['recent_commissions'][number]): RecentView {
  return {
    id: item.id,
    title: `订单 ${item.order_no}`,
    meta: `${formatMinuteBj(item.created_at)} · ${item.level === 1 ? '一级' : '二级'} · ${formatRatePercent(item.rate_bps)}`,
    amountText: item.status === 'reversed' ? `−${formatYuan(item.amount)}` : `+${formatYuan(item.amount)}`,
    statusLabel: commissionStatusLabel(item.status),
    tagClass: commissionStatusChipClass(item.status),
    amountClass: item.status === 'reversed' ? 'is-minus' : 'is-plus',
  };
}

Page({
  data: {
    statusBarHeight: 20,
    loading: true,
    loadError: '',
    showFullError: false,
    isDistributor: false,
    status: '',
    isDisabled: false,
    distCode: '',
    withdrawableText: '¥0.00',
    pendingText: '¥0.00',
    totalText: '¥0.00',
    settledText: '¥0.00',
    frozenText: '¥0.00',
    withdrawnText: '¥0.00',
    directCount: 0,
    secondCount: 0,
    teamCount: 0,
    parentName: '',
    parentCode: '',
    recent: [] as RecentView[],
    bindNotice: '',
    bindNoticeKind: 'info',
  },

  initialDist: '',
  loadedOnce: false,
  bindingPromise: null as Promise<void> | null,

  onLoad(query: Record<string, string | undefined>) {
    this.initialDist = extractDistFromQuery(query || {});
    if (!this.initialDist) {
      try { this.initialDist = String(wx.getStorageSync('hope.mp.pending_dist') || ''); } catch { /* ignore */ }
    }
    this.setData({ statusBarHeight: getStatusBarHeight() });
    if (!getAccessToken()) {
      if (this.initialDist) {
        try { wx.setStorageSync('hope.mp.pending_dist', this.initialDist); } catch { /* ignore */ }
      }
      wx.reLaunch({ url: '/pages/login/index' });
      return;
    }
    void this.init();
  },

  onShow() {
    if (this.loadedOnce) void this.loadCenter(true);
  },

  onPullDownRefresh() {
    void this.loadCenter(true).finally(() => {
      try { wx.stopPullDownRefresh(); } catch { /* ignore */ }
    });
  },

  async init() {
    await this.tryBind(this.initialDist);
    await this.loadCenter(false);
  },

  async tryBind(code: string): Promise<void> {
    const clean = (code || '').trim().toUpperCase();
    if (!clean) return;
    if (this.bindingPromise) return this.bindingPromise;
    this.bindingPromise = (async () => {
      try {
        const res = await bindDistribution(clean);
        const notice = bindNoticeFromResponse(res);
        this.setData({ bindNotice: notice.text, bindNoticeKind: notice.kind });
        try { wx.removeStorageSync('hope.mp.pending_dist'); } catch { /* ignore */ }
      } catch (err) {
        this.setData({ bindNotice: distMpErrorMessage(err), bindNoticeKind: 'error' });
      } finally {
        this.bindingPromise = null;
      }
    })();
    return this.bindingPromise;
  },

  async loadCenter(silent: boolean) {
    if (!silent) this.setData({ loading: true, loadError: '', showFullError: false });
    try {
      const res = await fetchMpDistCenter();
      this.loadedOnce = true;
      this.setData({
        loading: false,
        loadError: '',
        showFullError: false,
        isDistributor: res.is_distributor,
        status: res.status || '',
        isDisabled: res.status === 'disabled',
        distCode: res.dist_code || '',
        withdrawableText: formatYuan(res.withdrawable_amount),
        pendingText: formatYuan(res.pending_commission),
        totalText: formatYuan(res.total_commission),
        settledText: formatYuan(res.settled_commission),
        frozenText: formatYuan(res.frozen_amount),
        withdrawnText: formatYuan(res.withdrawn_amount),
        directCount: res.direct_count,
        secondCount: res.second_level_count,
        teamCount: res.team_count,
        parentName: res.parent?.nickname || '',
        parentCode: res.parent?.dist_code || '',
        recent: (res.recent_commissions || []).map(toRecent),
      });
    } catch (err) {
      if (err instanceof MpApiError && err.statusCode === 401) {
        clearSession();
        wx.reLaunch({ url: '/pages/login/index' });
        return;
      }
      this.loadedOnce = true;
      if (silent && !this.data.loadError) {
        wx.showToast({ title: '刷新失败，已保留当前数据', icon: 'none' });
      } else {
        const hasContent = this.data.isDistributor || Boolean(this.data.parentName) || Boolean(this.data.distCode);
        this.setData({ loading: false, loadError: distMpErrorMessage(err), showFullError: !hasContent });
      }
    }
  },

  onRetry() {
    void this.init();
  },

  onDismissNotice() {
    this.setData({ bindNotice: '' });
  },

  onTeamCardTap() {
    if (this.data.isDistributor) this.goTeam();
    else this.goShare();
  },

  goTeam() {
    wx.navigateTo({ url: '/pages/distribution/team' });
  },

  goCommissions() {
    wx.navigateTo({ url: '/pages/distribution/commissions' });
  },

  goWithdrawApply() {
    if (!this.data.isDistributor) {
      wx.showToast({ title: '开通分销员后可申请提现', icon: 'none' });
      return;
    }
    wx.navigateTo({ url: '/pages/distribution/withdraw-apply' });
  },

  goWithdrawals() {
    wx.navigateTo({ url: '/pages/distribution/withdrawals' });
  },

  goShare() {
    wx.navigateTo({ url: `/pages/distribution/share?become=1` });
  },

  goBack() {
    if (getCurrentPages().length > 1) wx.navigateBack({ delta: 1 });
    else wx.reLaunch({ url: '/pages/mine/index' });
  },
});
