import fs from 'node:fs';
import path from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fetchMpNav } from '../../api/decoration';
import { resolveLinkAction } from '../decoration';
import {
  buildSharedTabBar,
  handleSharedTabBarTap,
  loadSharedTabBar,
} from '../tabBar';

vi.mock('../../api/decoration', () => ({
  fetchMpNav: vi.fn(),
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

const publishedNav = {
  items: [
    { text: '商城首页', icon_url: 'https://oss.example.com/home.png', link: { type: 'page', target_id: 9 } },
    { text: '全部分类', icon_url: 'https://oss.example.com/cat.png', link: { type: 'category', target_id: null } },
    { text: '购物车', icon_url: '', link: { type: 'cart', target_id: null } },
    { text: '我的', icon_url: 'https://oss.example.com/mine.png', link: { type: 'mine', target_id: null } },
  ],
  fallback: false,
  hidden_count: 0,
  published_at: '2026-12-28T02:00:00Z',
};

describe('共享底部导航与购物车跳转', () => {
  beforeEach(() => {
    vi.mocked(fetchMpNav).mockReset();
    vi.stubGlobal('wx', {
      reLaunch: vi.fn(),
      navigateTo: vi.fn(),
      switchTab: vi.fn(),
      showToast: vi.fn(),
    });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('cart 链接解析为 /pages/cart/index 的 reLaunch，图标为 bag.svg 且不用 switchTab', () => {
    expect(resolveLinkAction('cart', null)).toEqual({ kind: 'reLaunch', url: '/pages/cart/index' });
    const items = buildSharedTabBar(publishedNav, { page: 'cart' });
    expect(items[2].iconUrl).toBe('/assets/icons/bag.svg');
    handleSharedTabBarTap({ currentTarget: { dataset: { navType: 'cart', navTarget: '' } } });
    expect(wx.reLaunch).toHaveBeenCalledWith({ url: '/pages/cart/index' });
    expect(wx.switchTab).not.toHaveBeenCalled();
    expect(wx.showToast).not.toHaveBeenCalledWith(expect.objectContaining({ title: '未配置跳转目标' }));
  });

  it('有已发布导航时按发布项与图标渲染，并按当前页类型/分类目标高亮', () => {
    const cartItems = buildSharedTabBar(publishedNav, { page: 'cart' });
    expect(cartItems.map((i) => i.text)).toEqual(['商城首页', '全部分类', '购物车', '我的']);
    expect(cartItems.map((i) => i.active)).toEqual([false, false, true, false]);
    expect(cartItems[0].iconUrl).toBe('https://oss.example.com/home.png');

    expect(buildSharedTabBar(publishedNav, { page: 'mine' }).map((i) => i.active)).toEqual([false, false, false, true]);
    expect(buildSharedTabBar(publishedNav, { page: 'community' }).map((i) => i.active)).toEqual([false, false, false, false]);
    expect(buildSharedTabBar(publishedNav, { page: 'category' }).map((i) => i.active)).toEqual([false, true, false, false]);
    expect(buildSharedTabBar(publishedNav, { page: 'product-list', categoryId: 18 }).map((i) => i.active)).toEqual([false, false, false, false]);
    const specificCatNav = {
      ...publishedNav,
      items: publishedNav.items.map((it, idx) => (idx === 1 ? { ...it, link: { type: 'category', target_id: 18 } } : it)),
    };
    expect(buildSharedTabBar(specificCatNav, { page: 'product-list', categoryId: 18 }).map((i) => i.active)).toEqual([false, true, false, false]);
    expect(buildSharedTabBar(specificCatNav, { page: 'product-list', categoryId: 19 }).map((i) => i.active)).toEqual([false, false, false, false]);
  });

  it('无发布配置、服务端 fallback 或接口失败时回退首页/分类/购物车/我的', async () => {
    const expectedTexts = ['首页', '分类', '购物车', '我的'];
    for (const nav of [null, { items: [], fallback: true, hidden_count: 0, published_at: null }, { ...publishedNav, fallback: true }]) {
      const items = buildSharedTabBar(nav, { page: 'cart' });
      expect(items.map((i) => i.text)).toEqual(expectedTexts);
      expect(items.map((i) => i.iconUrl)).toEqual([
        '/assets/icons/home.svg',
        '/assets/icons/grid.svg',
        '/assets/icons/bag.svg',
        '/assets/icons/user.svg',
      ]);
      expect(items.map((i) => i.active)).toEqual([false, false, true, false]);
    }

    vi.mocked(fetchMpNav).mockResolvedValueOnce(publishedNav);
    expect((await loadSharedTabBar({ page: 'mine' })).map((i) => i.text)).toEqual(['商城首页', '全部分类', '购物车', '我的']);
    vi.mocked(fetchMpNav).mockRejectedValueOnce(new Error('network down'));
    expect((await loadSharedTabBar({ page: 'mine' })).map((i) => i.text)).toEqual(expectedTexts);
  });

  it('底部栏点击统一使用 reLaunch，分类链接不 navigateTo', () => {
    handleSharedTabBarTap({ currentTarget: { dataset: { navType: 'category', navTarget: 18 } } });
    expect(wx.reLaunch).toHaveBeenCalledWith({ url: '/pages/product/list?category_id=18' });
    expect(wx.navigateTo).not.toHaveBeenCalled();
    handleSharedTabBarTap({ currentTarget: { dataset: { navType: 'mine', navTarget: '' } } });
    expect(wx.reLaunch).toHaveBeenCalledWith({ url: '/pages/mine/index' });
  });

  it('商品列表 tab 在列表页高亮并 reLaunch 到独立列表页，分类页仍只高亮分类 tab', () => {
    const productListNav = {
      ...publishedNav,
      items: [
        publishedNav.items[0],
        publishedNav.items[1],
        { text: '商品列表', icon_url: '', link: { type: 'product_list', target_id: null } },
        publishedNav.items[2],
      ],
    };
    expect(buildSharedTabBar(productListNav, { page: 'product-list', categoryId: 18 }).map((i) => i.active)).toEqual([false, false, true, false]);
    expect(buildSharedTabBar(productListNav, { page: 'product-list' }).map((i) => i.active)).toEqual([false, false, true, false]);
    expect(buildSharedTabBar(productListNav, { page: 'category' }).map((i) => i.active)).toEqual([false, true, false, false]);
    // 同时存在分类目标与商品列表 tab 时，列表页优先高亮商品列表 tab
    const both = {
      ...publishedNav,
      items: [
        publishedNav.items[0],
        { text: '分类', icon_url: '', link: { type: 'category', target_id: 18 } },
        { text: '商品列表', icon_url: '', link: { type: 'product_list', target_id: null } },
        publishedNav.items[3],
      ],
    };
    expect(buildSharedTabBar(both, { page: 'product-list', categoryId: 18 }).map((i) => i.active)).toEqual([false, false, true, false]);
    handleSharedTabBarTap({ currentTarget: { dataset: { navType: 'product_list', navTarget: '' } } });
    expect(wx.reLaunch).toHaveBeenCalledWith({ url: '/pages/product/list' });
  });

  it('我的页 onTabCart 从占位 toast 改为 reLaunch 真跳转', async () => {
    let definition: Record<string, any> | null = null;
    vi.stubGlobal('Page', (opts: Record<string, any>) => { definition = opts; });
    await import('../../pages/mine/index');
    expect(definition).toBeTruthy();
    (definition as any).onTabCart();
    expect(wx.reLaunch).toHaveBeenCalledWith({ url: '/pages/cart/index' });
    expect(wx.showToast).not.toHaveBeenCalled();
  });

  it('六主页面 WXML 共用 navItems 渲染，app.wxss 底栏固定贴底带安全区且不添加原生 tabBar', () => {
    const pages = ['index/index', 'category/index', 'product/list', 'cart/index', 'mine/index', 'shop/index'];
    const pagesDir = path.resolve(__dirname, '../../pages');
    for (const page of pages) {
      const wxml = fs.readFileSync(path.join(pagesDir, `${page}.wxml`), 'utf8');
      expect(wxml).toContain('wx:for="{{navItems}}"');
      expect(wxml).toContain('data-testid="tabbar-item"');
      expect(wxml).toContain('has-mtab');
      expect(wxml).not.toContain('data-tab="home"');
      expect(wxml).not.toContain('dec-mp-tabbar');
    }
    const appWxss = fs.readFileSync(path.resolve(__dirname, '../../app.wxss'), 'utf8');
    expect(appWxss).toContain('.mtab { position: fixed;');
    expect(appWxss).toContain('env(safe-area-inset-bottom');
    expect(appWxss).toContain('.page-root.has-mtab');
    expect(appWxss).toContain('font-size: 9.5px');
    const appJson = JSON.parse(fs.readFileSync(path.resolve(__dirname, '../../app.json'), 'utf8'));
    expect(appJson.tabBar).toBeUndefined();
  });

  it('首页与店铺短路由及路由路径上下文均正确识别', () => {
    expect(buildSharedTabBar(publishedNav, { page: '/pages/index/index', pageId: 9, isHome: true })[0].active).toBe(true);
    expect(buildSharedTabBar(publishedNav, { page: 'shop' }).map((i) => i.active)).toEqual([false, false, false, false]);
  });
});
