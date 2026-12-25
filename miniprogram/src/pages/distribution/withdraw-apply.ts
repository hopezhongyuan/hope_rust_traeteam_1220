import { applyMpWithdrawal, fetchMpWithdrawals } from '../../api/distribution';
import { MpApiError } from '../../api/request';
import { clearSession, getAccessToken } from '../../utils/session';
import { distMpErrorMessage, formatYuan, getStatusBarHeight, validateWithdrawInput } from '../../utils/distribution';

Page({
  data: {
    statusBarHeight: 20,
    loading: true,
    loadError: '',
    notDistributor: false,
    withdrawableCents: 0,
    withdrawableText: '¥0.00',
    frozenText: '¥0.00',
    hasPending: false,
    amount: '',
    amountError: '',
    submitting: false,
    serverError: '',
    serverCode: '',
  },

  onLoad() {
    this.setData({ statusBarHeight: getStatusBarHeight() });
    if (!getAccessToken()) {
      wx.reLaunch({ url: '/pages/login/index' });
      return;
    }
    void this.loadSummary();
  },

  async loadSummary() {
    this.setData({ loading: true, loadError: '', notDistributor: false });
    try {
      const [all, pending] = await Promise.all([
        fetchMpWithdrawals({ page: 1, page_size: 1 }),
        fetchMpWithdrawals({ status: 'pending', page: 1, page_size: 1 }),
      ]);
      this.setData({
        loading: false,
        withdrawableCents: all.withdrawable_amount,
        withdrawableText: formatYuan(all.withdrawable_amount),
        frozenText: formatYuan(all.frozen_amount),
        hasPending: pending.total > 0,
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

  onAmountInput(e: WechatMiniprogram.CustomEvent<{ value: string }>) {
    const value = e.detail.value;
    const v = validateWithdrawInput(value, this.data.withdrawableCents);
    this.setData({ amount: value, amountError: value.trim() && !v.ok ? v.message : '', serverError: '' });
  },

  onQuickAmount(e: WechatMiniprogram.CustomEvent) {
    const kind = String(e.currentTarget.dataset.kind || '');
    let raw = '';
    if (kind === 'all') raw = (this.data.withdrawableCents / 100).toFixed(2);
    else raw = kind;
    const v = validateWithdrawInput(raw, this.data.withdrawableCents);
    this.setData({ amount: raw, amountError: v.ok ? '' : v.message, serverError: '' });
  },

  async onSubmit() {
    if (this.data.submitting) return;
    const v = validateWithdrawInput(this.data.amount, this.data.withdrawableCents);
    if (!v.ok || !v.cents) {
      this.setData({ amountError: v.message });
      wx.showToast({ title: v.message.slice(0, 18), icon: 'none' });
      return;
    }
    this.setData({ submitting: true, serverError: '', serverCode: '' });
    try {
      const created = await applyMpWithdrawal(v.cents);
      this.setData({ submitting: false });
      wx.showToast({ title: '提现申请已提交，金额已冻结', icon: 'none' });
      setTimeout(() => {
        wx.redirectTo({ url: `/pages/distribution/withdrawals?created=${encodeURIComponent(created.withdraw_no)}` });
      }, 220);
    } catch (err) {
      if (err instanceof MpApiError && err.code === 'NOT_A_DISTRIBUTOR') {
        this.setData({ submitting: false, notDistributor: true });
        return;
      }
      // 弱网结果未确认：先查在审终态，避免用户盲目重复提交
      if (err instanceof MpApiError && err.statusCode === 0) {
        try {
          const pending = await fetchMpWithdrawals({ status: 'pending', page: 1, page_size: 1 });
          if (pending.total > 0) {
            this.setData({ submitting: false });
            wx.showToast({ title: '网络恢复核对：申请已受理', icon: 'none' });
            wx.redirectTo({ url: '/pages/distribution/withdrawals' });
            return;
          }
        } catch {
          // 查询也失败时保留提示，允许稍后重试
        }
      }
      await this.loadSummary();
      this.setData({
        submitting: false,
        serverError: distMpErrorMessage(err),
        serverCode: err instanceof MpApiError ? err.code : '',
      });
    }
  },

  goRecords() {
    wx.navigateTo({ url: '/pages/distribution/withdrawals' });
  },

  goCenter() {
    wx.reLaunch({ url: '/pages/distribution/center' });
  },

  onBack() {
    if (getCurrentPages().length > 1) wx.navigateBack({ delta: 1 });
    else wx.reLaunch({ url: '/pages/distribution/center' });
  },
});
