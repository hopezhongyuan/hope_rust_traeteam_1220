import fs from 'node:fs';
import path from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { NAV_DEFAULT_ICONS, isShopNotConfiguredError, isShopUnconfigured } from '../decoration';

const MP_SRC = path.resolve(__dirname, '../..');

async function loadPageBlueprint(load: () => Promise<unknown>): Promise<Record<string, any>> {
  let blueprint: Record<string, any> | undefined;
  vi.stubGlobal('Page', (opts: Record<string, any>) => { blueprint = opts; });
  vi.resetModules();
  await load();
  if (!blueprint) throw new Error('Page 未注册');
  return blueprint;
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('六项快修：小程序轮播圆点、社区图标、店铺跳转、空态与购物车生命周期', () => {
  it('首页与商品详情多图轮播提供小圆点结构，首页按 blockKey 同步选中索引', async () => {
    const homeWxml = fs.readFileSync(path.join(MP_SRC, 'pages/index/index.wxml'), 'utf8');
    const detailWxml = fs.readFileSync(path.join(MP_SRC, 'pages/product/detail.wxml'), 'utf8');
    expect(homeWxml).toContain('wx:if="{{b.images.length > 1}}" class="dec-mp-dots"');
    expect(homeWxml).toContain('data-testid="mp-banner-dot"');
    expect(homeWxml).toContain('bindchange="onBannerSwiperChange"');
    expect(detailWxml).toContain('data-testid="detail-banner-dot"');
    expect(detailWxml).toContain("index === swiperIndex ? 'on' : ''");

    const home = await loadPageBlueprint(() => import('../../pages/index/index'));
    const ctx: Record<string, any> = {
      data: { bannerSwiperIndex: {} },
      setData(patch: Record<string, unknown>) { Object.assign(this.data, patch); },
    };
    home.onBannerSwiperChange.call(ctx, { currentTarget: { dataset: { blockKey: 'b1' } }, detail: { current: 2 } });
    expect(ctx.data.bannerSwiperIndex.b1).toBe(2);
    home.onBannerSwiperChange.call(ctx, { currentTarget: { dataset: { blockKey: 'b2' } }, detail: { current: 1 } });
    expect(ctx.data.bannerSwiperIndex).toEqual({ b1: 2, b2: 1 });
  });

  it('我的页社区行图标与底部导航社区默认图标同源且为可见灰色描边', () => {
    const mineWxml = fs.readFileSync(path.join(MP_SRC, 'pages/mine/index.wxml'), 'utf8');
    const row = mineWxml.match(/<view[^>]*data-testid="mine-community-entry"[\s\S]*?<\/view>\s*<\/view>/)?.[0] || '';
    expect(row).toContain('<text>社区</text>');
    expect(NAV_DEFAULT_ICONS.community).toBe('/assets/icons/chat.svg');
    expect(row).toContain(`src="${NAV_DEFAULT_ICONS.community}"`);
    const svg = fs.readFileSync(path.join(MP_SRC, 'assets/icons/chat.svg'), 'utf8');
    expect(svg).toContain('stroke="#a1a1a6"');
    expect(svg).not.toContain('#ffffff');
  });

  it('详情页按 v2 精简：移除底栏三图标入口且不再有装修未开发提示', async () => {
    const detail = await loadPageBlueprint(() => import('../../pages/product/detail'));
    const wxml = fs.readFileSync(path.join(MP_SRC, 'pages/product/detail.wxml'), 'utf8');
    const ts = fs.readFileSync(path.join(MP_SRC, 'pages/product/detail.ts'), 'utf8');
    expect(typeof detail.onLoad).toBe('function');
    for (const removed of ['detail-shop-entry', 'detail-cart-entry', 'detail-contact-service', 'onGoShop', 'onGoCart']) {
      expect(wxml).not.toContain(removed);
    }
    expect(ts).not.toContain('店铺装修模块未开发');
    expect(ts).not.toContain('onGoShop');
    expect(wxml).not.toContain('bindtap="onGoShop"');
  });

  it('店铺未配置或接口明确未配置时走空态判定，普通网络异常仍走加载失败', () => {
    expect(isShopUnconfigured(null)).toBe(true);
    expect(isShopUnconfigured({ name: '   ' })).toBe(true);
    expect(isShopUnconfigured({ name: 'HOPE', configured: false })).toBe(true);
    expect(isShopUnconfigured({ name: 'HOPE 严选' })).toBe(false);
    expect(isShopNotConfiguredError({ statusCode: 404, code: 'NOT_FOUND' })).toBe(true);
    expect(isShopNotConfiguredError({ statusCode: 200, code: 'SHOP_NOT_CONFIGURED' })).toBe(true);
    expect(isShopNotConfiguredError({ statusCode: 0, code: 'NETWORK_ERROR' })).toBe(false);
  });

  it('购物车声明 onLoad 且把 Set 实例放入 onLoad 初始化，避免非简单值实例化告警', async () => {
    const cart = await loadPageBlueprint(() => import('../../pages/cart/index'));
    expect(typeof cart.onLoad).toBe('function');
    expect(cart.data.guestUnchecked).toBeUndefined();
    const makeInstance = () => ({
      ...cart,
      data: { ...cart.data },
      loadCart: vi.fn(),
      setData(patch: Record<string, unknown>) { Object.assign(this.data, patch); },
    });
    const a = makeInstance();
    const b = makeInstance();
    cart.onLoad.call(a);
    cart.onLoad.call(b);
    expect(a.guestUnchecked).toBeInstanceOf(Set);
    expect(b.guestUnchecked).toBeInstanceOf(Set);
    expect(a.guestUnchecked).not.toBe(b.guestUnchecked);
    expect(a.loadCart).toHaveBeenCalledWith('initial');
  });
});
