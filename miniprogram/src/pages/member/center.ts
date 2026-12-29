import { fetchGrowthLedger, fetchMemberCenter } from '../../api/marketing';
import { getAccessToken } from '../../utils/session';
import { getStatusBarHeight } from '../../utils/userFormat';
import { formatPoints, formatSigned, growthProgress, marketingMpErrorText, sourceLabel } from '../../utils/marketing';
import { formatBeijingDateTime } from '../../utils/time';

Page({
  data: {
    statusBarHeight: 20,
    loading: true,
    loadError: '',
    unauthorized: false,
    levelName: '',
    discountLabel: '',
    growthText: '0',
    pointsText: '0',
    nextText: '',
    progressPercent: 0,
    rows: [] as Array<{ id: number; title: string; changeText: string; isPlus: boolean; balanceText: string; subText: string }>,
  },
  loadedOnce: false,

  onLoad() {
    this.setData({ statusBarHeight: getStatusBarHeight() });
    void this.loadAll(false);
  },
  onShow() {
    if (this.loadedOnce) void this.loadAll(true);
  },
  async loadAll(silent: boolean) {
    if (!getAccessToken()) {
      this.setData({ loading: false, unauthorized: true, loadError: '' });
      return;
    }
    if (!silent) this.setData({ loading: true, loadError: '', unauthorized: false });
    try {
      const [center, ledger] = await Promise.all([fetchMemberCenter(), fetchGrowthLedger(1, 5)]);
      const prog = growthProgress(center.growth_value, center.level.threshold, center.next_level);
      this.loadedOnce = true;
      this.setData({
        loading: false,
        levelName: center.level.name,
        discountLabel: center.level.discount_label || '会员折扣',
        growthText: formatPoints(center.growth_value),
        pointsText: formatPoints(center.points_balance),
        nextText: center.next_level ? `${prog.hint} ${center.next_level.name} · ${center.next_level.discount_label}` : '已达最高会员等级',
        progressPercent: prog.percent,
        rows: ledger.items.map((r) => ({
          id: r.id,
          title: `${sourceLabel(r.source)}${r.level_after && r.level_after !== r.level_before ? ` · ${r.level_after}` : ''}`,
          changeText: formatSigned(r.change_value),
          isPlus: r.change_value >= 0,
          balanceText: `累计 ${formatPoints(r.balance_after)}`,
          subText: `${formatBeijingDateTime(r.created_at)}${r.order_no ? ` · ${r.order_no}` : ''}`,
        })),
      });
    } catch (err) {
      if (silent && this.loadedOnce) wx.showToast({ title: '刷新失败，已保留当前内容', icon: 'none' });
      else this.setData({ loading: false, unauthorized: (err as { statusCode?: number })?.statusCode === 401, loadError: marketingMpErrorText(err, '会员中心加载失败') });
    }
  },
  onRetry() { void this.loadAll(false); },
  onBack() {
    if (getCurrentPages().length > 1) wx.navigateBack({ delta: 1 });
    else wx.reLaunch({ url: '/pages/mine/index' });
  },
  goLogin() { wx.reLaunch({ url: '/pages/login/index' }); },
  goPointsDetail() { wx.navigateTo({ url: '/pages/points/ledger' }); },
  goGrowth() { wx.navigateTo({ url: '/pages/member/growth' }); },
  goMall() { wx.navigateTo({ url: '/pages/points/mall' }); },
  goCouponCenter() { wx.navigateTo({ url: '/pages/coupons/center' }); },
  goMyCoupons() { wx.navigateTo({ url: '/pages/coupons/mine' }); },
  goCommunity() { wx.navigateTo({ url: '/pages/community/index' }); },
});
