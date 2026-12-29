import { fetchMemberCenter, fetchPointsExchange } from '../../api/marketing';
import { getStatusBarHeight } from '../../utils/userFormat';
import { formatPoints, marketingMpErrorText } from '../../utils/marketing';
import { formatBeijingDateTime } from '../../utils/time';

Page({
  data: {
    statusBarHeight: 20, loading: true, loadError: '', exchangeNo: '',
    goodsName: '', goodsType: '', spentText: '0', balanceText: '0', statusLabel: '', validText: '', isCoupon: false,
  },
  onLoad(query: Record<string, string | undefined>) {
    this.setData({ statusBarHeight: getStatusBarHeight(), exchangeNo: String(query?.exchange_no || '') });
    void this.loadData();
  },
  async loadData() {
    if (!this.data.exchangeNo) { this.setData({ loading: false, loadError: '缺少兑换单号参数' }); return; }
    this.setData({ loading: true, loadError: '' });
    try {
      const [order, center] = await Promise.all([fetchPointsExchange(this.data.exchangeNo), fetchMemberCenter()]);
      this.setData({
        loading: false, goodsName: order.goods_name, goodsType: order.goods_type,
        isCoupon: order.goods_type === 'coupon', spentText: formatPoints(order.points), balanceText: formatPoints(center.points_balance),
        statusLabel: order.status === 'completed' ? '已完成' : order.status,
        validText: order.coupon ? formatBeijingDateTime(order.coupon.valid_to) : '',
      });
    } catch (err) { this.setData({ loading: false, loadError: marketingMpErrorText(err, '兑换结果查询失败') }); }
  },
  goMyCoupons() { wx.navigateTo({ url: '/pages/coupons/mine' }); },
  goMall() { wx.redirectTo({ url: '/pages/points/mall' }); },
  goRecords() { wx.redirectTo({ url: '/pages/points/exchanges' }); },
});
