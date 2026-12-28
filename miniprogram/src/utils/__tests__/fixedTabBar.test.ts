import fs from 'node:fs';
import path from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fetchMpNav } from '../../api/decoration';
import { getCartBadgeText } from '../../api/cart';
import { buildSharedTabBar, handleSharedTabBarTap, loadSharedTabBar } from '../tabBar';

vi.mock('../../api/decoration', () => ({
  fetchMpNav: vi.fn(),
  fetchMpShop: vi.fn(),
  fetchMpTheme: vi.fn(),
  fetchMpDecoPage: vi.fn(),
}));
vi.mock('../../api/cart', () => ({
  getCartBadgeText: vi.fn(),
  addProductSkuToCart: vi.fn(),
}));
vi.mock('../../api/user', () => ({
  fetchMpMe: vi.fn(),
  mpLogout: vi.fn(),
  refreshSessionToken: vi.fn(),
}));
vi.mock('../session', () => ({
  clearSession: vi.fn(),
  getAccessToken: vi.fn(() => ''),
  updateCachedUser: vi.fn(),
}));

const MP_SRC = path.resolve(__dirname, '../..');
const MAIN_PAGES = ['index/index', 'category/index', 'product/list', 'cart/index', 'mine/index', 'shop/index'];

const publishedNav = {
  items: [
    { text: '精选首页', icon_url: 'https://oss.example.com/home.png', link: { type: 'page', target_id: 3 } },
    { text: '分类导航', icon_url: 'https://oss.example.com/cat.png', link: { type: 'category', target_id: 11 } },
    { text: '购物车', icon_url: '', link: { type: 'cart', target_id: null } },
    { text: '会员我的', icon_url: 'https://oss.example.com/me.png', link: { type: 'mine', target_id: null } },
  ],
  fallback: false,
  hidden_count: 0,
  published_at: '2026-12-28T02:00:00Z',
};

async function loadPageBlueprint(load: () => Promise<unknown>): Promise<Record<string, any>> {
  let blueprint: Record<string, any> | undefined;
  vi.stubGlobal('Page', (opts: Record<string, any>) => { blueprint = opts; });
  vi.resetModules();
  await load();
  if (!blueprint) throw new Error('Page 未注册');
  return blueprint;
}

function pageContext(blueprint: Record<string, any>) {
  return {
    data: { ...blueprint.data },
    setData(patch: Record<string, unknown>) { Object.assign(this.data, patch); },
  };
}

describe('六主页面统一固定底部导航', () => {
  beforeEach(() => {
    vi.mocked(fetchMpNav).mockReset();
    vi.mocked(getCartBadgeText).mockReset();
    vi.mocked(getCartBadgeText).mockResolvedValue('7');
    vi.stubGlobal('wx', {
      reLaunch: vi.fn(),
      navigateTo: vi.fn(),
      switchTab: vi.fn(),
      showToast: vi.fn(),
      getWindowInfo: vi.fn(() => ({ statusBarHeight: 20 })),
      stopPullDownRefresh: vi.fn(),
    });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it('六页 WXML 的底栏 DOM 片段完全一致，均带角标容器与 has-mtab 留白标记', () => {
    const fragments = MAIN_PAGES.map((p) => {
      const wxml = fs.readFileSync(path.join(MP_SRC, 'pages', `${p}.wxml`), 'utf8');
      const m = wxml.match(/ {2}<view class="mtab" data-testid="shared-tabbar">[\s\S]*?\n {2}<\/view>/);
      expect(m, `${p} 缺少统一底栏`).toBeTruthy();
      expect(wxml).toContain('page-root');
      expect(wxml).toContain('has-mtab');
      expect(m![0]).toContain('cart-tab-badge');
      return m![0];
    });
    for (const f of fragments) expect(f).toBe(fragments[0]);
  });

  it('商品详情保留加购操作条且无导航，登录/下单确认/订单列表无共享底栏', () => {
    const read = (p: string) => fs.readFileSync(path.join(MP_SRC, 'pages', `${p}.wxml`), 'utf8');
    const detail = read('product/detail');
    expect(detail).not.toContain('shared-tabbar');
    expect(detail).not.toContain('class="mtab');
    expect(detail).toContain('data-testid="add-cart-btn"');
    expect(detail).toContain('class="mbar mbar-m6"');

    for (const p of ['login/index', 'order/confirm', 'order/list']) {
      const wxml = read(p);
      expect(wxml).not.toContain('shared-tabbar');
      expect(wxml).not.toContain('class="mtab');
    }
  });

  it('首页回退项与已发布项均正确高亮，所有上下文最多仅一项高亮', () => {
    const homeFallback = buildSharedTabBar(null, { page: 'home' });
    expect(homeFallback.map((i) => i.text)).toEqual(['首页', '分类', '购物车', '我的']);
    expect(homeFallback.map((i) => i.active)).toEqual([true, false, false, false]);

    const homePublished = buildSharedTabBar(publishedNav, { page: 'home', pageId: 3, isHome: true });
    expect(homePublished.map((i) => i.active)).toEqual([true, false, false, false]);
    const customPage = buildSharedTabBar(publishedNav, { page: 'home', pageId: 99, isHome: false });
    expect(customPage.map((i) => i.active)).toEqual([false, false, false, false]);

    const shopPath = {
      ...publishedNav,
      items: [...publishedNav.items, { text: '店铺', link: { type: 'path', target_id: '/pages/shop/index' } }],
    };
    expect(buildSharedTabBar(shopPath, { page: 'shop' }).map((i) => i.active)).toEqual([false, false, false, false, true]);
    expect(buildSharedTabBar(shopPath, { page: 'shop' }).filter((i) => i.active)).toHaveLength(1);
  });

  it('后台装修预览页与编辑器画布复用 MpTabBarPreview 与固定 .mtab 样式', () => {
    const adminSrc = path.resolve(__dirname, '../../../../admin-web/src');
    const previewView = fs.readFileSync(path.join(adminSrc, 'views/DecorationPreviewView.vue'), 'utf8');
    const editorView = fs.readFileSync(path.join(adminSrc, 'views/DecorationEditorView.vue'), 'utf8');
    for (const src of [previewView, editorView]) {
      expect(src).toContain('<MpTabBarPreview');
      expect(src).toContain('has-preview-mtab');
      expect(src).toContain('getOnlineNav()');
    }
    const comp = fs.readFileSync(path.join(adminSrc, 'components/decoration/MpTabBarPreview.vue'), 'utf8');
    expect(comp).toContain('class="mtab"');
    expect(comp).toContain("n.navType === 'cart'");
    const css = fs.readFileSync(path.join(adminSrc, 'styles/decoration.css'), 'utf8');
    expect(css).toContain('.dec-canvas-phone .mtab { position: fixed;');
    expect(css).toContain('font-size: 9.5px');
    expect(css).toContain('env(safe-area-inset-bottom');
  });

  it('首页与店铺页 loadTabBar 使用同一已发布导航，失败或服务端 fallback 回退默认四项', async () => {
    const home = await loadPageBlueprint(() => import('../../pages/index/index'));
    const shop = await loadPageBlueprint(() => import('../../pages/shop/index'));
    const category = await loadPageBlueprint(() => import('../../pages/category/index'));

    vi.mocked(fetchMpNav).mockResolvedValue(publishedNav);
    for (const [bp, query] of [[home, { pageId: 3, isHome: true }], [shop, {}], [category, {}]] as const) {
      const ctx = pageContext(bp);
      Object.assign(ctx.data, query);
      await bp.loadTabBar.call(ctx);
      expect(ctx.data.navItems.map((n: { text: string }) => n.text)).toEqual(['精选首页', '分类导航', '购物车', '会员我的']);
      expect(ctx.data.navItems[2].iconUrl).toBe('/assets/icons/bag.svg');
    }

    vi.mocked(fetchMpNav).mockRejectedValueOnce(new Error('network down'));
    const failed = pageContext(home);
    await home.loadTabBar.call(failed);
    expect(failed.data.navItems.map((n: { text: string }) => n.text)).toEqual(['首页', '分类', '购物车', '我的']);
    expect(failed.data.navItems.map((n: { active: boolean }) => n.active)).toEqual([true, false, false, false]);

    vi.mocked(fetchMpNav).mockResolvedValueOnce({ ...publishedNav, fallback: true });
    const fb = pageContext(shop);
    await shop.loadTabBar.call(fb);
    expect(fb.data.navItems.map((n: { text: string }) => n.text)).toEqual(['首页', '分类', '购物车', '我的']);

    const genericFallback = await loadSharedTabBar({ page: 'cart' });
    expect(genericFallback.length).toBeGreaterThanOrEqual(4);
  });

  it('六页 onTabTap 均走共享跳转且不调用原生 switchTab', async () => {
    const loaders = [
      () => import('../../pages/index/index'),
      () => import('../../pages/category/index'),
      () => import('../../pages/product/list'),
      () => import('../../pages/cart/index'),
      () => import('../../pages/mine/index'),
      () => import('../../pages/shop/index'),
    ];
    const blueprints = [];
    for (const load of loaders) blueprints.push(await loadPageBlueprint(load));
    for (const bp of blueprints) {
      bp.onTabTap({ currentTarget: { dataset: { navType: 'cart', navTarget: '' } } });
      expect(wx.reLaunch).toHaveBeenLastCalledWith({ url: '/pages/cart/index' });
    }
    expect(wx.switchTab).not.toHaveBeenCalled();
    handleSharedTabBarTap({ currentTarget: { dataset: { navType: 'mine', navTarget: '' } } });
    expect(wx.reLaunch).toHaveBeenLastCalledWith({ url: '/pages/mine/index' });
  });
});
