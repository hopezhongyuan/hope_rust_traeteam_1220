import {
  fetchMpDistCenter,
  fetchMpDistShare,
  fetchShareProductCandidates,
  type MpShareResponse,
} from '../../api/distribution';
import { fetchMpProductDetail, MpApiError } from '../../api/request';
import { clearSession, getAccessToken } from '../../utils/session';
import {
  buildMiniSharePagePath,
  distMpErrorMessage,
  formatRatePercent,
  formatYuan,
  getStatusBarHeight,
  shareAdapterNote,
} from '../../utils/distribution';

interface ProductOptionView {
  id: number;
  name: string;
  priceText: string;
}

Page({
  data: {
    statusBarHeight: 20,
    loading: true,
    loadError: '',
    productId: 0,
    keyword: '',
    products: [] as ProductOptionView[],
    productName: '',
    productPriceText: '',
    productImage: '',
    isDistributor: false,
    generating: false,
    shareError: '',
    hasShare: false,
    link: '',
    distCode: '',
    title: '',
    miniPath: '',
    shortPath: '',
    l1RateText: '0%',
    l2RateText: '0%',
    adapter: '',
    adapterNote: '',
    appIdText: '',
    sharePanelVisible: false,
  },

  shareData: null as MpShareResponse | null,
  defaultProductId: 0,
  mustBecome: false,

  onLoad(query: Record<string, string | undefined>) {
    this.defaultProductId = Number(query?.product_id || query?.id || 0);
    this.mustBecome = query?.become === '1';
    this.setData({ statusBarHeight: getStatusBarHeight() });
    if (!getAccessToken()) {
      wx.reLaunch({ url: '/pages/login/index' });
      return;
    }
    void this.init();
  },

  onRetryInit() {
    void this.init();
  },

  async init() {
    this.setData({ loading: true, loadError: '', shareError: '' });
    try {
      const [listRes, center] = await Promise.all([
        fetchShareProductCandidates(),
        fetchMpDistCenter().catch((err) => {
          if (err instanceof MpApiError && err.statusCode === 401) throw err;
          return null;
        }),
      ]);
      const products = (listRes.items || []).map((p) => ({
        id: p.id,
        name: p.name,
        priceText: p.price_display || formatYuan(p.price_min_cents || 0),
      }));
      const targetId = this.defaultProductId || products[0]?.id || 0;
      if (!targetId) {
        this.setData({ loading: false, products, loadError: '暂无可用商品用于生成推广链接' });
        return;
      }
      this.setData({
        loading: false,
        products,
        productId: targetId,
        isDistributor: Boolean(center?.is_distributor),
      });
      await this.loadProductSummary(targetId);
      // 已是分销员时直接加载参数；非分销员需显式点击「成为分销员并生成链接」，避免浏览即自动开通
      if (center?.is_distributor) await this.generateShare();
    } catch (err) {
      if (err instanceof MpApiError && err.statusCode === 401) {
        clearSession();
        wx.reLaunch({ url: '/pages/login/index' });
        return;
      }
      this.setData({ loading: false, loadError: distMpErrorMessage(err) });
    }
  },

  async loadProductSummary(productId: number) {
    try {
      const p = await fetchMpProductDetail(productId);
      this.setData({
        productName: p.name,
        productPriceText: p.price_display || formatYuan(p.price_min_cents || 0),
        productImage: p.main_image_url || '',
      });
    } catch {
      const found = this.data.products.find((x) => x.id === productId);
      this.setData({
        productName: found?.name || `商品 ${productId}`,
        productPriceText: found?.priceText || '',
        productImage: '',
      });
    }
  },

  onKeywordInput(e: WechatMiniprogram.CustomEvent<{ value: string }>) {
    this.setData({ keyword: e.detail.value });
  },

  async onSearchProducts() {
    try {
      const res = await fetchShareProductCandidates(this.data.keyword);
      const products = (res.items || []).map((p) => ({
        id: p.id,
        name: p.name,
        priceText: p.price_display || formatYuan(p.price_min_cents || 0),
      }));
      this.setData({ products });
      if (products.length && !products.some((p) => p.id === this.data.productId)) {
        await this.selectProductById(products[0].id);
      }
    } catch (err) {
      wx.showToast({ title: distMpErrorMessage(err), icon: 'none' });
    }
  },

  async onSelectProduct(e: WechatMiniprogram.CustomEvent) {
    const id = Number(e.currentTarget.dataset.id || 0);
    if (!id || id === this.data.productId) return;
    await this.selectProductById(id);
  },

  async selectProductById(id: number) {
    this.shareData = null;
    this.setData({ productId: id, hasShare: false, shareError: '', link: '' });
    await this.loadProductSummary(id);
    if (this.data.isDistributor) await this.generateShare();
  },

  async generateShare() {
    if (this.data.generating || !this.data.productId) return null;
    this.setData({ generating: true, shareError: '' });
    try {
      const res = await fetchMpDistShare(this.data.productId);
      this.shareData = res;
      const miniPath = buildMiniSharePagePath(res.product_id, res.dist_code);
      this.setData({
        isDistributor: true,
        hasShare: true,
        generating: false,
        link: res.link,
        distCode: res.dist_code,
        title: res.title,
        miniPath,
        shortPath: `${res.path}?${res.query}`,
        l1RateText: formatRatePercent(res.l1_bps),
        l2RateText: formatRatePercent(res.l2_bps),
        adapter: res.adapter,
        adapterNote: shareAdapterNote(res),
        appIdText: res.app_id || '未配置（可选字段）',
      });
      return res;
    } catch (err) {
      this.setData({ generating: false, shareError: distMpErrorMessage(err), hasShare: false });
      return null;
    }
  },

  onCopyLink() {
    if (!this.data.link) return;
    wx.setClipboardData({
      data: this.data.link,
      success: () => wx.showToast({ title: '专属推广链接已复制', icon: 'none' }),
      fail: () => wx.showToast({ title: '复制失败，请长按链接手动复制', icon: 'none' }),
    });
  },

  onCopyMiniPath() {
    if (!this.data.miniPath) return;
    wx.setClipboardData({
      data: this.data.miniPath,
      success: () => wx.showToast({ title: '小程序页面路径已复制', icon: 'none' }),
      fail: () => wx.showToast({ title: '复制失败，请稍后重试', icon: 'none' }),
    });
  },

  onPreviewShareCard() {
    if (!this.data.hasShare) return;
    this.setData({ sharePanelVisible: true });
  },

  onCloseSharePanel() {
    this.setData({ sharePanelVisible: false });
  },

  /** 微信原生右上角菜单/原生分享按钮回调；浏览器预览中通过「分享卡片预览（mock）」展示参数。 */
  onShareAppMessage() {
    return {
      title: this.data.title || `${this.data.productName} · 好物推荐`,
      path: this.data.miniPath || `/pages/product/detail?id=${this.data.productId}`,
    };
  },

  goCenter() {
    wx.reLaunch({ url: '/pages/distribution/center' });
  },

  onBack() {
    if (getCurrentPages().length > 1) wx.navigateBack({ delta: 1 });
    else wx.reLaunch({ url: '/pages/distribution/center' });
  },
});
