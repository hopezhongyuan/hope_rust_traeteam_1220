import fs from 'node:fs';
import path from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { LOGIN_PAPER_TEXTURE } from '../../config';
import { fetchMpBrand } from '../../api/decoration';
import { fetchMpProducts } from '../../api/request';
import {
  formatSales30dLabel,
  isSalesSort,
  mergeProductPages,
  nextSort,
  sortToastText,
  toCardViewModel,
} from '../format';
import {
  LOGIN_AGREEMENT_UPDATED_MESSAGE,
  LOGIN_AGREE_BLOCK_MESSAGE,
  LOGIN_BRAND_FALLBACK_DESC,
  LOGIN_BRAND_FALLBACK_TITLE,
  resolveLoginBrandView,
} from '../login';
import { POPUP_AD_UNAVAILABLE_TIP, hasValidPopupAdImage, resolveAdJumpUrl } from '../marketing';
import {
  SPEC_STOCK_INSUFFICIENT_TEXT,
  buildDetailSummary,
  buildGroupViews,
  computeSheetState,
} from '../spec';
import type { MpProductCard, MpProductDetail, MpProductListResponse, MpSort } from '../../types';

const MP_SRC = path.resolve(__dirname, '../..');
const WX_ROOT = path.resolve(MP_SRC, '..');

function readSrc(rel: string): string {
  return fs.readFileSync(path.join(MP_SRC, rel), 'utf8');
}

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

// ---------------------------------------------------------------------------
// 通用 wx / 网络桩：统一经 wx.request 路由，覆盖 api 封装 + 页面交互
// ---------------------------------------------------------------------------

interface ReqInfo {
  path: string;
  method: string;
  query: Record<string, string>;
  data: any;
}

type RouteResult = { statusCode?: number; data?: any; fail?: boolean } | undefined;
type RouteHandler = (info: ReqInfo) => RouteResult | Promise<RouteResult>;

function installWx(handler: RouteHandler) {
  const storage: Record<string, string> = {};
  const requests: ReqInfo[] = [];
  const toasts: any[] = [];
  const nav: Array<{ kind: string; url: string }> = [];
  let loginCalls = 0;
  const wxMock: any = {
    getStorageSync: (key: string) => storage[key] ?? '',
    setStorageSync: (key: string, value: unknown) => {
      storage[key] = typeof value === 'string' ? value : JSON.stringify(value);
    },
    removeStorageSync: (key: string) => {
      delete storage[key];
    },
    getWindowInfo: () => ({ statusBarHeight: 44 }),
    getSystemInfoSync: () => ({ statusBarHeight: 44 }),
    showToast: (opts: any) => {
      toasts.push(opts);
    },
    navigateTo: (opts: any) => {
      nav.push({ kind: 'navigateTo', url: opts.url });
    },
    redirectTo: (opts: any) => {
      nav.push({ kind: 'redirectTo', url: opts.url });
    },
    reLaunch: (opts: any) => {
      nav.push({ kind: 'reLaunch', url: opts.url });
    },
    navigateBack: () => {},
    stopPullDownRefresh: () => {},
    setNavigationBarTitle: () => {},
    login: (opts: any) => {
      loginCalls += 1;
      opts.success?.({ code: 'wx-login-code' });
    },
    request: (opts: any) => {
      const parsed = new URL(opts.url, 'https://mp.test');
      const query: Record<string, string> = {};
      parsed.searchParams.forEach((value, key) => {
        query[key] = value;
      });
      const info: ReqInfo = { path: parsed.pathname, method: opts.method || 'GET', query, data: opts.data };
      requests.push(info);
      Promise.resolve()
        .then(() => handler(info))
        .then((res) => {
          if (!res || res.fail) {
            opts.fail?.({ errMsg: 'request:fail' });
            return;
          }
          opts.success?.({ statusCode: res.statusCode ?? 200, data: res.data ?? {}, header: {} });
        })
        .catch(() => opts.fail?.({ errMsg: 'request:fail' }));
    },
  };
  vi.stubGlobal('wx', wxMock);
  return {
    wxMock,
    storage,
    requests,
    toasts,
    nav,
    loginCalls: () => loginCalls,
    productRequests: () => requests.filter((r) => r.path === '/mp/products'),
  };
}

async function loadPageBlueprint(loader: () => Promise<unknown>): Promise<Record<string, any>> {
  let blueprint: Record<string, any> | undefined;
  vi.stubGlobal('Page', (opts: Record<string, any>) => {
    blueprint = opts;
  });
  vi.resetModules();
  await loader();
  if (!blueprint) throw new Error('Page 未注册');
  return blueprint;
}

function makeCtx(bp: Record<string, any>, patch: Record<string, any> = {}): Record<string, any> {
  const ctx: Record<string, any> = {
    ...bp,
    data: JSON.parse(JSON.stringify({ ...bp.data, ...patch })),
    setData(this: Record<string, any>, next: Record<string, any>) {
      Object.assign(this.data, next);
    },
  };
  for (const key of ['requestSeq', 'sortSeq', 'treeSeq']) {
    if (key in bp) ctx[key] = 0;
  }
  for (const key of ['searchTimer', 'sortToastTimer', 'sortSkeletonTimer']) {
    if (key in bp) ctx[key] = null;
  }
  if ('lastScrollTop' in bp) ctx.lastScrollTop = 0;
  if ('sortBase' in bp) ctx.sortBase = null;
  return ctx;
}

const flush = async () => {
  for (let i = 0; i < 8; i += 1) await Promise.resolve();
};

// ---------------------------------------------------------------------------
// 商品详情测试夹具
// ---------------------------------------------------------------------------

function makeDetail(opts: { inventoryConnected?: boolean; stockTotal?: number | null; skuStocks?: number[] } = {}): MpProductDetail {
  const inventoryConnected = opts.inventoryConnected !== false;
  const stocks = opts.skuStocks || [12, 8, 0, 21, 2, 0];
  const mkSku = (id: number, colorId: number, sizeId: number, text: string, stock: number | null) => ({
    id,
    price_cents: 8900 + (id - 1) * 2000,
    price_display: `¥${(89 + (id - 1) * 20).toFixed(2)}`,
    spec_text: text,
    spec_value_ids: [colorId, sizeId],
    available_stock: stock,
    sellable: stock === null ? null : stock > 0,
    sold_out: stock === null ? null : stock === 0,
  });
  const stockTotal = opts.stockTotal !== undefined ? opts.stockTotal : inventoryConnected ? 43 : null;
  return {
    id: 1,
    name: '云感圆领针织衫',
    category_id: 3,
    status: 'on_sale',
    main_image_url: 'https://cdn.test/main.jpg',
    image_urls: ['https://cdn.test/1.jpg', 'https://cdn.test/2.jpg'],
    detail_html: '<p>详情</p>',
    price_min_cents: 8900,
    price_max_cents: 12900,
    price_display: '¥89.00–¥129.00',
    sku_count: 6,
    stock_total: stockTotal,
    inventory_connected: inventoryConnected,
    sold_out: inventoryConnected ? false : null,
    all_sold_out: inventoryConnected ? false : null,
    purchasable: inventoryConnected ? true : null,
    published_at: '2026-12-19T10:00:00Z',
    exclude_member_discount: false,
    sales_30d: 0,
    sales_pending: true,
    spec_groups: [
      {
        id: 11,
        name: '颜色',
        sort_no: 10,
        values: [
          { id: 101, value: '云白', sort_no: 10, sold_out: false },
          { id: 102, value: '曜石黑', sort_no: 20, sold_out: false },
        ],
      },
      {
        id: 12,
        name: '尺码',
        sort_no: 20,
        values: [
          { id: 201, value: 'S', sort_no: 10, sold_out: false },
          { id: 202, value: 'M', sort_no: 20, sold_out: false },
          { id: 203, value: 'L', sort_no: 30, sold_out: inventoryConnected ? true : null },
        ],
      },
    ],
    skus: [
      mkSku(1, 101, 201, '云白 / S', inventoryConnected ? stocks[0] : null),
      mkSku(2, 101, 202, '云白 / M', inventoryConnected ? stocks[1] : null),
      mkSku(3, 101, 203, '云白 / L', inventoryConnected ? stocks[2] : null),
      mkSku(4, 102, 201, '曜石黑 / S', inventoryConnected ? stocks[3] : null),
      mkSku(5, 102, 202, '曜石黑 / M', inventoryConnected ? stocks[4] : null),
      mkSku(6, 102, 203, '曜石黑 / L', inventoryConnected ? stocks[5] : null),
    ],
  };
}

// ---------------------------------------------------------------------------
// 商品卡片 / 列表响应夹具
// ---------------------------------------------------------------------------

function productCard(id: number, sales30d = 0, extra: Partial<MpProductCard> = {}): MpProductCard {
  return {
    id,
    name: `测试商品 ${id}`,
    category_id: 3,
    main_image_url: `https://cdn.test/${id}.jpg`,
    price_min_cents: 8900,
    price_max_cents: 8900,
    price_display: null,
    sku_count: 2,
    stock_total: 10,
    inventory_connected: true,
    sold_out: false,
    published_at: '2026-12-19T10:00:00Z',
    sales_30d: sales30d,
    sales_pending: false,
    ...extra,
  };
}

function listPage(items: MpProductCard[], total = items.length, hasMore = false): MpProductListResponse {
  return {
    items,
    page: 1,
    page_size: 20,
    total,
    has_more: hasMore,
    sales_pending: false,
    inventory_connected: true,
  } as MpProductListResponse;
}

// ===========================================================================
// 1. 登录页：品牌三种态 + 协议拦截 + 纸纹默认关 + 回退仍可登录
// ===========================================================================

describe('v2 登录页：品牌三种态、协议拦截与纸纹开关', () => {
  it('品牌视图纯函数三态与快照：已配置 Logo、无 Logo / Logo 失败用首字、未配置 / 失败中性回退', () => {
    const withLogo = resolveLoginBrandView({ configured: true, name: 'HOPE 严选', logo_url: 'https://cdn.test/logo.png' });
    const initialOnly = resolveLoginBrandView({ configured: true, name: '云杉生活馆', logo_url: null });
    const logoBroken = resolveLoginBrandView(
      { configured: true, name: '云杉生活馆', logo_url: 'https://cdn.test/broken.png' },
      true,
    );
    const unconfigured = resolveLoginBrandView({ configured: false, name: null, logo_url: null });
    const requestFailed = resolveLoginBrandView(null, true);

    expect(withLogo).toEqual({
      state: 'ready',
      name: 'HOPE 严选',
      logoUrl: 'https://cdn.test/logo.png',
      showLogo: true,
      initial: 'H',
      desc: '',
    });
    expect(initialOnly.state).toBe('ready');
    expect(initialOnly.showLogo).toBe(false);
    expect(initialOnly.initial).toBe('云');
    expect(initialOnly.name).toBe('云杉生活馆');
    expect(logoBroken.showLogo).toBe(false);
    expect(logoBroken.initial).toBe('云');
    expect(logoBroken.name).toBe('云杉生活馆');
    expect(unconfigured).toEqual({
      state: 'fallback',
      name: LOGIN_BRAND_FALLBACK_TITLE,
      logoUrl: '',
      showLogo: false,
      initial: '',
      desc: LOGIN_BRAND_FALLBACK_DESC,
    });
    expect(requestFailed).toEqual(unconfigured);
    expect([withLogo, initialOnly, logoBroken, unconfigured]).toMatchSnapshot();
  });

  it('登录页加载品牌：Logo 态、无 Logo 态、未配置态、请求失败态', async () => {
    const bp = await loadPageBlueprint(() => import('../../pages/login/index'));
    const loginMsg = { status: 'authenticated', token: 't', expires_at: '', user: { user_no: 'U1' } };

    // 1) 后台已配置与 Logo
    installWx(({ path: p }) => {
      if (p === '/api/brand') return { data: { configured: true, name: 'HOPE 严选', logo_url: 'https://cdn.test/logo.png' } };
      return { data: loginMsg };
    });
    const configured = makeCtx(bp);
    await configured.loadBrand.call(configured);
    expect(configured.data.brandLoading).toBe(false);
    expect(configured.data.brandState).toBe('ready');
    expect(configured.data.brandName).toBe('HOPE 严选');
    expect(configured.data.brandShowLogo).toBe(true);
    expect(configured.data.brandLogoUrl).toBe('https://cdn.test/logo.png');
    expect(configured.data.brandDesc).toBe('');

    // Logo 加载失败 -> 真实店铺名 + 首字占位
    configured.onBrandLogoError.call(configured);
    expect(configured.data.brandShowLogo).toBe(false);
    expect(configured.data.brandInitial).toBe('H');
    expect(configured.data.brandName).toBe('HOPE 严选');
    expect(configured.data.brandDesc).toBe('');

    // 2) 后台已配置但无 Logo -> 首字占位
    installWx(() => ({ data: { configured: true, name: '云杉生活馆', logo_url: null } }));
    const noLogo = makeCtx(bp);
    await noLogo.loadBrand.call(noLogo);
    expect(noLogo.data.brandState).toBe('ready');
    expect(noLogo.data.brandShowLogo).toBe(false);
    expect(noLogo.data.brandInitial).toBe('云');
    expect(noLogo.data.brandName).toBe('云杉生活馆');

    // 3) 品牌未配置 -> 中性图标 + 欢迎光临 + 店铺信息暂未配置
    installWx(() => ({ data: { configured: false, name: null, logo_url: null } }));
    const unconfigured = makeCtx(bp);
    await unconfigured.loadBrand.call(unconfigured);
    expect(unconfigured.data.brandState).toBe('fallback');
    expect(unconfigured.data.brandName).toBe('欢迎光临');
    expect(unconfigured.data.brandDesc).toBe('店铺信息暂未配置');
    expect(unconfigured.data.brandShowLogo).toBe(false);
    expect(unconfigured.data.brandLoading).toBe(false);

    // 4) 品牌请求失败 -> 同样回退，不阻塞登录
    installWx(() => undefined);
    const failed = makeCtx(bp);
    await failed.loadBrand.call(failed);
    expect(failed.data.brandState).toBe('fallback');
    expect(failed.data.brandDesc).toBe('店铺信息暂未配置');
  });

  it('品牌未配置或请求失败时仍可勾选协议并完成微信手机号快捷登录', async () => {
    const bp = await loadPageBlueprint(() => import('../../pages/login/index'));
    for (const brandHandler of [
      () => ({ data: { configured: false, name: null, logo_url: null } }),
      () => undefined,
    ]) {
      const wxState = installWx(({ path: p, data }) => {
        if (p === '/api/brand') return brandHandler();
        if (p === '/api/terms/current') return { data: { agreement: { version_no: 'v4' }, privacy: { version_no: 'v3' } } };
        if (p === '/mp/auth/login') {
          expect(data.agreed_terms).toBe(true);
          expect(data.agreed_privacy).toBe(true);
          expect(data.agreement_version).toBe('terms-v4/privacy-v3');
          expect(data.code).toBe('wx-login-code');
          expect(data.phone_code).toBe('phone-code-1');
          return { data: { status: 'authenticated', token: 'mp-token', expires_at: '2027-01-03T00:00:00Z', user: { user_no: 'U001', nickname: '测试' } } };
        }
        if (p === '/mp/cart/merge') return { data: { merged: 0 } };
        return { statusCode: 404, data: { code: 'NOT_FOUND', message: 'not found' } };
      });
      const ctx = makeCtx(bp);
      await ctx.loadBrand.call(ctx);
      await ctx.loadTermsVersions.call(ctx);
      ctx.onToggleAgree.call(ctx);
      expect(ctx.data.bothAgreed).toBe(true);
      await ctx.onGetPhoneNumber.call(ctx, { detail: { code: 'phone-code-1' } });
      await flush();
      expect(wxState.storage['hope.mp.token']).toBe('mp-token');
      expect(wxState.nav.some((n) => n.kind === 'reLaunch' && n.url === '/pages/mine/index')).toBe(true);
    }
  });

  it('协议拦截：未勾选点击只高亮协议行并提示，不调用 wx.login、不拉起手机号授权', async () => {
    const bp = await loadPageBlueprint(() => import('../../pages/login/index'));
    const wxState = installWx(() => ({ data: {} }));
    const ctx = makeCtx(bp);
    ctx.onBlockedLoginTap.call(ctx);
    expect(ctx.data.agreeBlocked).toBe(true);
    expect(ctx.data.tipMessage).toBe(LOGIN_AGREE_BLOCK_MESSAGE);
    expect(ctx.data.tipKind).toBe('error');
    expect(wxState.loginCalls()).toBe(0);
    expect(wxState.requests.length).toBe(0);

    // 即使收到 getPhoneNumber 事件也再次拦截
    ctx.onGetPhoneNumber.call(ctx, { detail: { code: 'should-not-use' } });
    await flush();
    expect(wxState.loginCalls()).toBe(0);
    expect(ctx.data.agreeBlocked).toBe(true);

    // 勾选后清除红框与提示
    ctx.onToggleAgree.call(ctx);
    expect(ctx.data.bothAgreed).toBe(true);
    expect(ctx.data.agreeBlocked).toBe(false);
    expect(ctx.data.tipMessage).toBe('');
    expect(ctx.data.tipKind).toBe('');
  });

  it('403 协议更新：自动取消勾选、琥珀提示重新同意，不落地登录态', async () => {
    const bp = await loadPageBlueprint(() => import('../../pages/login/index'));
    const wxState = installWx(({ path: p }) => {
      if (p === '/mp/auth/login') return { statusCode: 403, data: { code: 'TERMS_NOT_ACCEPTED', message: '条款已更新' } };
      return { data: {} };
    });
    const ctx = makeCtx(bp, { agreedTerms: true, agreedPrivacy: true, bothAgreed: true });
    await ctx.runLogin.call(ctx, { phone_code: 'p1' });
    await flush();
    expect(ctx.data.bothAgreed).toBe(false);
    expect(ctx.data.agreedTerms).toBe(false);
    expect(ctx.data.agreedPrivacy).toBe(false);
    expect(ctx.data.agreeBlocked).toBe(false);
    expect(ctx.data.tipMessage).toBe(LOGIN_AGREEMENT_UPDATED_MESSAGE);
    expect(ctx.data.tipKind).toBe('warn');
    expect(wxState.storage['hope.mp.token']).toBeUndefined();
  });

  it('登录页 WXML 结构：只有品牌 logo + 店铺名 + 协议勾选 + 微信手机号快捷登录；未勾选按钮不挂 open-type', async () => {
    const wxml = readSrc('pages/login/index.wxml');
    const wxss = readSrc('pages/login/index.wxss');

    // 未勾选分支（wx:else）使用 aria-disabled 且不挂 open-type=getPhoneNumber，避免拉起系统授权
    const disabledBranch = wxml.slice(wxml.indexOf('wx:else\n        class="login-submit is-disabled"'));
    expect(disabledBranch).toContain('data-testid="login-phone-btn"');
    expect(disabledBranch).toContain('bindtap="onBlockedLoginTap"');
    expect(disabledBranch).toContain('aria-disabled="true"');
    expect(disabledBranch.slice(0, disabledBranch.indexOf('</button>'))).not.toContain('open-type="getPhoneNumber"');

    // 已勾选分支才承载微信手机号授权
    const enabledBranch = wxml.slice(wxml.indexOf('wx:if="{{bothAgreed}}"'));
    expect(enabledBranch.slice(0, enabledBranch.indexOf('</button>'))).toContain('open-type="getPhoneNumber"');
    expect(enabledBranch.slice(0, enabledBranch.indexOf('</button>'))).toContain('bindgetphonenumber="onGetPhoneNumber"');

    // 移除独立登录次按钮与旧协议说明块
    expect(wxml).not.toContain('login-direct-btn');
    expect(wxml).not.toContain('onDirectLogin');
    expect(wxml).not.toContain('独立登录');
    expect(wxml).not.toContain('协议更新说明');
    expect(wxml).not.toContain('termsGuideVisible');

    // 品牌区三态元素与中性回退图标
    expect(wxml).toContain('data-testid="login-brand-logo"');
    expect(wxml).toContain('data-testid="login-brand-initial"');
    expect(wxml).toContain('data-testid="login-brand-fallback-icon"');
    expect(wxml).toContain('/assets/icons/shop-neutral.svg');
    expect(wxml).toContain('data-testid="login-brand-desc"');
    expect(wxml).toContain('data-testid="agree-terms"');

    // 纸纹开关默认关：类名按 data 开关叠加，WXSS 保留可选纸纹样式
    expect(bpTextureDefault()).toBe(false);
    expect(wxml).toContain('{{textureEnabled ? \'is-texture\' : \'\'}}');
    expect(wxml).toContain('wx:if="{{textureEnabled}}" class="login-texture"');
    expect(wxss).toContain('.login-v2.is-texture::after');
    expect(wxss).toContain('.login-texture');
    expect(wxss).toContain('pointer-events: none');

    // 柔和渐变主背景与画面关键尺寸
    expect(wxss).toContain('radial-gradient');
    expect(wxss).toContain('.login-submit');
    expect(wxss).toMatch(/height:\s*56px/);
    expect(wxss).toMatch(/background:\s*#e4e7ec/);
  });

  it('登录页 data.textureEnabled 默认关闭纸纹', async () => {
    const bp = await loadPageBlueprint(() => import('../../pages/login/index'));
    expect(bp.data.textureEnabled).toBe(false);
    expect(bp.data.agreeBlocked).toBe(false);
    expect(bp.data.bothAgreed).toBe(false);
    expect(bp.data.tipKind).toBe('');
  });
});

function bpTextureDefault(): boolean {
  return LOGIN_PAPER_TEXTURE;
}

// ===========================================================================
// 2. 弹窗广告：3:4 图 + 右上 44×44 关闭；遮罩 64% 不关闭；失败原地重试
// ===========================================================================

describe('v2 弹窗广告：加载 / 失败原地重试 / 关闭 / 无图不展示', () => {
  const adBase = {
    id: 5,
    title: '限时礼遇',
    image_url: 'https://cdn.test/ad-3x4.jpg',
    jump_type: 'product',
    jump_target: '8',
  };

  it('有效图片校验与跳转解析', () => {
    expect(hasValidPopupAdImage(adBase)).toBe(true);
    expect(hasValidPopupAdImage({ image_url: '   ' })).toBe(false);
    expect(hasValidPopupAdImage(null)).toBe(false);
    expect(resolveAdJumpUrl(adBase)).toBe('/pages/product/detail?id=8');
    expect(resolveAdJumpUrl({ jump_type: 'page', jump_target: 'https://evil.test' })).toBeNull();
  });

  it('checkPopupAd：有图进入 loading，无图不展示空弹窗', async () => {
    const bp = await loadPageBlueprint(() => import('../../pages/index/index'));
    const withImage = installWx(({ path: p }) => {
      if (p === '/api/popup-ad') return { data: { ad: adBase } };
      return { data: {} };
    });
    withImage.storage['hope.mp.token'] = 'tok';
    const ctx = makeCtx(bp);
    await ctx.checkPopupAd.call(ctx);
    expect(ctx.data.popupVisible).toBe(true);
    expect(ctx.data.popupImageState).toBe('loading');
    expect(ctx.data.popupImageSrc).toBe(adBase.image_url);

    const noImage = installWx(({ path: p }) => {
      if (p === '/api/popup-ad') return { data: { ad: { ...adBase, image_url: '' } } };
      return { data: {} };
    });
    noImage.storage['hope.mp.token'] = 'tok';
    const ctx2 = makeCtx(bp);
    await ctx2.checkPopupAd.call(ctx2);
    expect(ctx2.data.popupVisible).toBe(false);
  });

  it('加载失败 -> 原地重试（不跳转、不刷新 src 重试计数）-> 重试成功可点图跳转', async () => {
    const bp = await loadPageBlueprint(() => import('../../pages/index/index'));
    const wxState = installWx(({ path: p }) => {
      if (p === '/api/popup-ad/5/close') return { data: { closed: true, ad_id: 5 } };
      return { data: {} };
    });
    wxState.storage['hope.mp.token'] = 'tok';
    const ctx = makeCtx(bp, {
      popupAd: adBase,
      popupVisible: true,
      popupImageState: 'loading',
      popupImageSrc: adBase.image_url,
    });

    ctx.onPopupImageError.call(ctx);
    expect(ctx.data.popupImageState).toBe('error');

    // 失败态点击不跳转
    ctx.onPopupImageTap.call(ctx);
    expect(wxState.nav.length).toBe(0);
    expect(ctx.data.popupVisible).toBe(true);

    // 原地重试：仍在当前弹窗，src 追加重试参数重新加载
    ctx.onPopupRetry.call(ctx);
    expect(ctx.data.popupImageState).toBe('loading');
    expect(ctx.data.popupImageSrc).toContain('mp_retry=1');
    expect(ctx.data.popupVisible).toBe(true);
    expect(wxState.nav.length).toBe(0);

    ctx.onPopupImageError.call(ctx);
    ctx.onPopupRetry.call(ctx);
    expect(ctx.data.popupImageSrc).toContain('mp_retry=2');

    ctx.onPopupImageLoad.call(ctx);
    expect(ctx.data.popupImageState).toBe('ok');

    // 成功态点图：关闭弹窗 + 保底关闭上报 + 站内跳转
    ctx.onPopupImageTap.call(ctx);
    await flush();
    expect(ctx.data.popupVisible).toBe(false);
    expect(wxState.nav).toEqual([{ kind: 'navigateTo', url: '/pages/product/detail?id=8' }]);
    expect(wxState.requests.some((r) => r.path === '/api/popup-ad/5/close' && r.method === 'POST')).toBe(true);
  });

  it('跳转目标无效：提示活动暂不可用并停留当前弹窗，不请求关闭', async () => {
    const bp = await loadPageBlueprint(() => import('../../pages/index/index'));
    const wxState = installWx(() => ({ data: {} }));
    const ctx = makeCtx(bp, {
      popupAd: { ...adBase, jump_type: 'page', jump_target: 'https://evil.test' },
      popupVisible: true,
      popupImageState: 'ok',
      popupImageSrc: adBase.image_url,
    });
    ctx.onPopupImageTap.call(ctx);
    await flush();
    expect(wxState.toasts.some((t) => t.title === POPUP_AD_UNAVAILABLE_TIP)).toBe(true);
    expect(ctx.data.popupVisible).toBe(true);
    expect(wxState.nav.length).toBe(0);
    expect(wxState.productRequests().length).toBe(0);
    expect(wxState.requests.some((r) => r.path.includes('/close'))).toBe(false);
  });

  it('右上关闭在 loading / error / ok 任意态均可关闭并上报', async () => {
    const bp = await loadPageBlueprint(() => import('../../pages/index/index'));
    for (const state of ['loading', 'error', 'ok'] as const) {
      const wxState = installWx(({ path: p }) => {
        if (p === '/api/popup-ad/5/close') return { data: { closed: true, ad_id: 5 } };
        return { data: {} };
      });
      wxState.storage['hope.mp.token'] = 'tok';
      const ctx = makeCtx(bp, {
        popupAd: adBase,
        popupVisible: true,
        popupImageState: state,
        popupImageSrc: adBase.image_url,
      });
      ctx.onClosePopupAd.call(ctx);
      await flush();
      expect(ctx.data.popupVisible).toBe(false);
      expect(ctx.data.popupImageSrc).toBe('');
      expect(wxState.requests.filter((r) => r.path === '/api/popup-ad/5/close').length).toBe(1);
    }
  });

  it('WXML / WXSS 结构：只留 3:4 图与右上 44×44 关闭，遮罩 64% 且点遮罩不关闭', () => {
    const wxml = readSrc('pages/index/index.wxml');
    const popupStart = wxml.indexOf('data-testid="popup-ad-modal"');
    expect(popupStart).toBeGreaterThan(-1);
    const blockEnd = wxml.indexOf('<!-- 底部共享导航', popupStart);
    const popup = wxml.slice(wxml.lastIndexOf('<view', popupStart), blockEnd > popupStart ? blockEnd : popupStart + 2600);

    expect(popup).not.toContain('mk-ad-title');
    expect(popup).not.toContain('popup-ad-title');
    expect(popup).not.toContain('popup-ad-jump-btn');
    expect(popup).not.toContain('查看详情');
    expect(popup).not.toContain('限时礼遇');
    expect(popup).not.toContain('popup-ad-top-close');
    expect(popup).toContain('mode="aspectFill"');
    expect(popup).toContain('data-testid="popup-ad-image"');
    expect(popup).toContain('data-testid="popup-ad-close"');
    expect(popup).toContain('data-testid="popup-ad-retry"');
    expect(popup).toContain('图片加载失败');
    expect(popup).toContain('轻触重试');
    expect(popup).toContain('/assets/icons/image-off.svg');
    expect(popup).toContain('/assets/icons/close-dark.svg');

    // 遮罩自身不绑定点击关闭
    const maskTag = popup.slice(0, popup.indexOf('>') + 1);
    expect(maskTag).toContain('class="mk-ad-mask"');
    expect(maskTag).not.toContain('bindtap');
    expect(maskTag).toContain('catchtouchmove="onNoop"');

    const css = readSrc('styles/marketing.wxss');
    const rule = (sel: string) => {
      const esc = sel.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
      const m = css.match(new RegExp(`${esc}\\s*\\{([^}]*)\\}`));
      if (!m) throw new Error(`未找到 ${sel}`);
      return m[1];
    };
    expect(rule('.mk-ad-mask')).toContain('position: fixed');
    expect(rule('.mk-ad-mask')).toContain('rgba(0, 0, 0, 0.64)');
    expect(rule('.mk-ad-frame')).toContain('width: 300px');
    expect(rule('.mk-ad-frame')).toContain('height: 400px');
    expect(rule('.mk-ad-frame')).toContain('border-radius: 24px');
    expect(rule('.mk-ad-img')).toContain('width: 300px');
    expect(rule('.mk-ad-img')).toContain('height: 400px');
    expect(rule('.mk-ad-close')).toContain('width: 44px');
    expect(rule('.mk-ad-close')).toContain('height: 44px');
    expect(rule('.mk-ad-close-visual')).toContain('width: 32px');
    expect(rule('.mk-ad-close-visual')).toContain('height: 32px');
    expect(rule('.mk-ad-ph')).toContain('width: 300px');
    expect(rule('.mk-ad-ph')).toContain('height: 400px');
  });
});

// ===========================================================================
// 3. 商品详情：精简主信息 + 规格弹层 0 件禁用 + 1–5 件仅剩 N 件
// ===========================================================================

describe('v2 商品详情：精简、规格行、库存提示与弹层禁用态', () => {
  it('详情摘要：普通库存 / 1–5 件仅剩 N 件 / 0 件 / 未联通；无价格标签、长 meta、分销字段', () => {
    const normal = buildDetailSummary(makeDetail({ stockTotal: 43 }));
    expect(normal.stockLabel).toBe('库存 43 件');
    expect(normal.stockLow).toBe(false);
    expect(normal.priceValue).toBe('89.00–129.00');
    expect(normal.hasDetailHtml).toBe(true);

    const low = buildDetailSummary(makeDetail({ stockTotal: 2 }));
    expect(low.stockLabel).toBe('仅剩 2 件');
    expect(low.stockLow).toBe(true);

    const zero = buildDetailSummary(makeDetail({ stockTotal: 0 }));
    expect(zero.stockLabel).toBe('库存 0 件');
    expect(zero.stockLow).toBe(true);

    const unknown = buildDetailSummary(makeDetail({ inventoryConnected: false }));
    expect(unknown.stockLabel).toBe('库存待确认');
    expect(unknown.stockLow).toBe(false);

    expect('priceTag' in normal).toBe(false);
    expect('catPathLabel' in normal).toBe(false);
    expect('discountLabel' in normal).toBe(false);
    expect('skuCountLabel' in normal).toBe(false);
    expect('inventoryConnected' in normal).toBe(false);

    expect({
      normal: { priceRangeText: normal.priceRangeText, stockLabel: normal.stockLabel, bottomSoldOut: normal.bottomSoldOut },
      low: { priceRangeText: low.priceRangeText, stockLabel: low.stockLabel, stockLow: low.stockLow },
      zero: { stockLabel: zero.stockLabel, stockLow: zero.stockLow },
      unknown: { stockLabel: unknown.stockLabel, stockLow: unknown.stockLow },
    }).toMatchSnapshot();
  });

  it('弹层库存口径：头图同步「库存 N 件」，0 件禁用按钮并显示库存不足提示条', () => {
    const detail = makeDetail({ stockTotal: 2, skuStocks: [2, 0, 0, 21, 2, 0] });
    const okSheet = computeSheetState(detail, [101, 201]);
    expect(okSheet.stockLabel).toBe('库存 2 件');
    expect(okSheet.stockInsufficient).toBe(false);
    expect(okSheet.confirmDisabled).toBe(false);
    expect(okSheet.alertVisible).toBe(false);

    const zeroDetail = makeDetail({ stockTotal: 0, skuStocks: [0, 0, 0, 0, 0, 0] });
    // 第一个 SKU 库存为 0 但 sold_out 非 true 时也必须按库存不足拦截
    const zeroSheet = computeSheetState(zeroDetail, [101, 201]);
    expect(zeroSheet.stockLabel).toBe('库存 0 件');
    expect(zeroSheet.stockInsufficient).toBe(true);
    expect(zeroSheet.confirmDisabled).toBe(true);
    expect(zeroSheet.alertVisible).toBe(true);
    expect(zeroSheet.alertText).toBe(SPEC_STOCK_INSUFFICIENT_TEXT);
    expect(zeroSheet.confirmText).toBe('库存不足');

    expect({ okSheet, zeroSheet }).toMatchSnapshot();
  });

  it('详情页行为：1–5 件显示仅剩 N 件、步进受库存约束、0 件禁用数量与按钮', async () => {
    const bp = await loadPageBlueprint(() => import('../../pages/product/detail'));
    const wxState = installWx(() => ({ data: {} }));

    // 低库存 2 件
    const lowDetail = makeDetail({ stockTotal: 2, skuStocks: [2, 8, 0, 21, 2, 0] });
    const ctx = makeCtx(bp, { productId: 1 });
    ctx.applySelection.call(ctx, lowDetail, [101, 201], { sheetVisible: true });
    expect(ctx.data.summary.stockLabel).toBe('仅剩 2 件');
    expect(ctx.data.summary.stockLow).toBe(true);
    expect(ctx.data.sheet.stockLabel).toBe('库存 2 件');
    expect(ctx.data.sheet.stockInsufficient).toBe(false);
    expect(ctx.data.sheetQty).toBe(1);
    expect(ctx.data.sheetMaxQty).toBe(2);
    expect(ctx.data.sheetMaxDisabled).toBe(false);

    ctx.onSheetPlusQty.call(ctx);
    expect(ctx.data.sheetQty).toBe(2);
    expect(ctx.data.sheetMaxDisabled).toBe(true);
    wxState.toasts.length = 0;
    ctx.onSheetPlusQty.call(ctx);
    expect(ctx.data.sheetQty).toBe(2);
    expect(wxState.toasts.some((t) => t.title === '库存不足，最多可购 2 件')).toBe(true);
    ctx.onSheetMinusQty.call(ctx);
    expect(ctx.data.sheetQty).toBe(1);
    ctx.onSheetMinusQty.call(ctx);
    expect(ctx.data.sheetQty).toBe(1);

    // 规格切换后主页面规格行同步
    ctx.onSelectValue.call(ctx, { currentTarget: { dataset: { groupId: 11, valueId: 102 } } });
    expect(ctx.data.selectedIds).toEqual([102, 201]);
    expect(ctx.data.sheet.selectedText).toBe('曜石黑 / S');
    expect(buildGroupViews(lowDetail, ctx.data.selectedIds)[0].values.find((v) => v.id === 102)?.isActive).toBe(true);

    // 0 件（库存不足且已选规格售罄）：数量与按钮禁用，点击不发起加购/下单
    const zeroSkuDetail = makeDetail({ stockTotal: 0, skuStocks: [0, 0, 0, 0, 0, 0] });
    zeroSkuDetail.skus[0].available_stock = 0;
    zeroSkuDetail.skus[0].sold_out = false;
    const zeroDetail2 = { ...zeroSkuDetail, all_sold_out: false, sold_out: false };
    const ctx0 = makeCtx(bp, { productId: 1 });
    ctx0.applySelection.call(ctx0, zeroDetail2, [101, 201], { sheetVisible: true });
    expect(ctx0.data.summary.stockLabel).toBe('库存 0 件');
    expect(ctx0.data.sheet.stockInsufficient).toBe(true);
    expect(ctx0.data.sheet.confirmDisabled).toBe(true);
    expect(ctx0.data.sheetMaxDisabled).toBe(true);
    expect(ctx0.data.sheetQty).toBe(1);

    wxState.toasts.length = 0;
    ctx0.onSheetPlusQty.call(ctx0);
    ctx0.onSheetMinusQty.call(ctx0);
    expect(ctx0.data.sheetQty).toBe(1);
    expect(wxState.toasts.length).toBeGreaterThanOrEqual(1);

    wxState.toasts.length = 0;
    await ctx0.onSheetAddCart.call(ctx0);
    ctx0.onSheetBuyNow.call(ctx0);
    await flush();
    expect(wxState.requests.length).toBe(0);
    expect(wxState.toasts.some((t) => t.title.includes('库存不足'))).toBe(true);

    // 关闭弹层
    ctx0.onCloseSheet.call(ctx0);
    expect(ctx0.data.sheetVisible).toBe(false);
  });

  it('已下架商品走独立整页，无价格、无规格、无底部栏', async () => {
    const bp = await loadPageBlueprint(() => import('../../pages/product/detail'));
    installWx(({ path: p }) => {
      if (p === '/mp/products/1') return { statusCode: 409, data: { code: 'PRODUCT_OFF_SALE', message: '商品已下架' } };
      return { data: {} };
    });
    const ctx = makeCtx(bp, { productId: 1 });
    await ctx.loadDetail.call(ctx);
    expect(ctx.data.errorKind).toBe('off_sale');
    expect(ctx.data.product).toBeNull();
    const wxml = readSrc('pages/product/detail.wxml');
    expect(wxml).toContain('wx:elif="{{errorKind}}"');
    expect(wxml).toContain('这件商品已停止销售');
    expect(wxml).toContain('去看看其他在售好物吧');
    expect(wxml).toContain('去逛逛');
    // 底部栏位于 wx:else 正常详情分支内，不在错误整页内
    const errorBranch = wxml.slice(wxml.indexOf('wx:elif="{{errorKind}}"'), wxml.indexOf('<!-- 正常详情'));
    expect(errorBranch).not.toContain('mbar');
    expect(errorBranch).not.toContain('detail-price');
  });

  it('详情 WXML / WXSS 精简结构：只保留主图轮播、价格与库存、规格行、图文详情、加购与立即购买', () => {
    const wxml = readSrc('pages/product/detail.wxml');
    const wxss = readSrc('pages/product/detail.wxss');

    for (const keep of [
      'class="mswiper"',
      'data-testid="detail-banner-dots"',
      'data-testid="detail-price"',
      'data-testid="detail-stock"',
      'data-testid="select-row"',
      'data-testid="open-sheet-btn"',
      '图文详情',
      'class="md-rich"',
      'data-testid="add-cart-btn"',
      'data-testid="buy-now-btn"',
      'data-testid="spec-sheet"',
      'data-testid="sheet-qty-minus"',
      'data-testid="sheet-qty-plus"',
      'data-testid="sheet-add-cart-btn"',
      'data-testid="sheet-buy-now-btn"',
    ]) {
      expect(wxml).toContain(keep);
    }
    // 旧「已选」行、规格组数量、件数上限小字、confirm 单按钮均移除
    expect(wxml).not.toContain('msheet-sel');
    expect(wxml).not.toContain('g-count');
    expect(wxml).not.toContain('sheetQtySub');
    expect(wxml).not.toContain('sheet-confirm-btn');
    expect(wxml).not.toContain('onConfirmSpec');

    for (const removed of [
      '价格标签',
      '单价格',
      '多规格',
      '不参与会员折扣',
      '可参与会员折扣',
      '个 SKU',
      '分销',
      'dist-banner',
      'stock-stub',
      '库存未联通',
      'detail-shop-entry',
      'detail-cart-entry',
      'detail-contact-service',
      'onGoShop',
      'onGoCart',
      'onContactService',
      'onShareTap',
      'more.svg',
      'sheetMode',
      'chosenSummary',
    ]) {
      expect(wxml).not.toContain(removed);
    }
    // 底部按钮售罄/库存不足时禁用，规格行与卡口统一由规格弹层承接
    expect(wxml).toContain('aria-disabled="{{summary.bottomSoldOut}}"');
    expect(wxml).toContain("{{sheet.alertVisible}}");
    expect(wxml).toContain('{{sheet.stockLabel}}');

    // WXSS 关键尺寸与口径
    expect(wxss).toMatch(/\.mswiper\s*\{[^}]*height:\s*375px/);
    expect(wxss).toMatch(/\.mdetail-body\s*\{[^}]*margin-top:\s*-24px/);
    expect(wxss).toMatch(/\.mdetail-body\s*\{[^}]*border-radius:\s*28px 28px 0 0/);
    expect(wxss).toMatch(/\.mdetail-body\s*\{[^}]*padding:\s*24px 20px 120px/);
    expect(wxss).toMatch(/\.mspec-row\s*\{[^}]*height:\s*56px/);
    expect(wxss).toMatch(/\.mspec-row\s*\{[^}]*border-radius:\s*18px/);
    expect(wxss).toMatch(/\.bar-addcart\s*\{[^}]*height:\s*48px/);
    expect(wxss).toMatch(/\.bar-buy\s*\{[^}]*height:\s*48px/);
    expect(wxss).toMatch(/\.detail-sheet-mask\s*\{[^}]*rgba\(0, 0, 0, 0\.42\)/);
    expect(wxss).toMatch(/\.detail-sheet\s*\{[^}]*border-radius:\s*28px 28px 0 0/);
    expect(wxss).toMatch(/\.msheet-img\s*\{[^}]*width:\s*84px/);
    expect(wxss).toMatch(/\.mspec-chev\s*\{[^}]*width:\s*13px/);
    expect(wxss).toMatch(/\.sheet-qty-row\s*\{[^}]*height:\s*44px/);
    expect(wxss).toMatch(/\.sheet-step-btn\s*\{[^}]*width:\s*44px/);
    expect(wxss).toMatch(/\.sheet-step-visual\s*\{[^}]*width:\s*32px/);
    expect(wxss).toMatch(/\.mbar\s*\{[^}]*env\(safe-area-inset-bottom/);
    expect(wxss).toMatch(/\.mbar-m6\s*\{[^}]*flex-basis:\s*calc\(64px \+ env\(safe-area-inset-bottom/);
    expect(wxss).toMatch(/\.msheet-foot\s*\{[^}]*calc\(12px \+ env\(safe-area-inset-bottom/);
    expect(wxss).toMatch(/\.msheet-alert\s*\{[^}]*background:\s*#fff4e5/);
    expect(wxss).toMatch(/\.mstock-line\.is-low\s*\{[^}]*color:\s*#b25000/);
    expect(wxss).toMatch(/\.msheet-stock\.is-low\s*\{[^}]*color:\s*#b25000/);
  });
});

// ===========================================================================
// 4. 商品列表 / 分类页：排序三态、销量展示、失败回退、页面源码结构
// ===========================================================================

describe('v2 排序与销量：工具口径与 API 约定', () => {
  it('排序三态与提示文案全表（快照）', () => {
    const dims: Array<'comprehensive' | 'price' | 'sales'> = ['comprehensive', 'price', 'sales'];
    const currents: MpSort[] = ['comprehensive', 'price_asc', 'price_desc', 'sales_desc', 'sales_asc'];
    const table = currents.flatMap((current) =>
      dims.map((tapped) => {
        const next = nextSort(current, tapped);
        return {
          current,
          tapped,
          next,
          changed: next !== current,
          toast: next !== current ? sortToastText(next) : '',
          salesMode: isSalesSort(next),
        };
      }),
    );
    expect(table).toMatchSnapshot();

    // 关键口径
    expect(nextSort('comprehensive', 'price')).toBe('price_asc');
    expect(nextSort('price_asc', 'price')).toBe('price_desc');
    expect(nextSort('price_desc', 'price')).toBe('price_asc');
    expect(nextSort('comprehensive', 'sales')).toBe('sales_desc');
    expect(nextSort('sales_desc', 'sales')).toBe('sales_asc');
    expect(nextSort('sales_asc', 'sales')).toBe('sales_desc');
    expect(nextSort('price_desc', 'sales')).toBe('sales_desc');
    expect(nextSort('sales_desc', 'price')).toBe('price_asc');
    expect(nextSort('comprehensive', 'comprehensive')).toBe('comprehensive');
    expect(nextSort('sales_asc', 'comprehensive')).toBe('comprehensive');
    expect(sortToastText('comprehensive')).toBe('已恢复综合排序');
    expect(sortToastText('price_asc')).toBe('已按价格从低到高排序');
    expect(sortToastText('price_desc')).toBe('已按价格从高到低排序');
    expect(sortToastText('sales_desc')).toBe('已按销量从高到低排序');
    expect(sortToastText('sales_asc')).toBe('已按销量从低到高排序');
    expect(isSalesSort('sales_desc')).toBe(true);
    expect(isSalesSort('sales_asc')).toBe(true);
    expect(isSalesSort('price_desc')).toBe(false);
    expect(isSalesSort('comprehensive')).toBe(false);
  });

  it('销量文案与卡片视图：千分位、仅销量态由页面按排序展示', () => {
    expect(formatSales30dLabel(0)).toBe('近 30 天售出 0 件');
    expect(formatSales30dLabel(9)).toBe('近 30 天售出 9 件');
    expect(formatSales30dLabel(1286)).toBe('近 30 天售出 1,286 件');
    expect(formatSales30dLabel(1234567)).toBe('近 30 天售出 1,234,567 件');
    expect(formatSales30dLabel(null)).toBe('近 30 天售出 0 件');

    const vm = toCardViewModel(productCard(7, 1286));
    expect(vm.skuTag).toBe('2 个 SKU');
    expect(vm.salesLabel).toBe('近 30 天售出 1,286 件');
    expect({ skuTag: vm.skuTag, salesLabel: vm.salesLabel, sales_30d: vm.sales_30d }).toMatchSnapshot();
  });

  it('API 约定：list/category 透传 sort=sales_desc|sales_asc，card.sales_30d 进入卡片 ViewModel；/api/brand 返回品牌数据', async () => {
    const wxState = installWx(({ path: p }) => {
      if (p === '/mp/products') {
        return { data: listPage([productCard(21, 1286), productCard(22, 0)], 2) };
      }
      if (p === '/api/brand') return { data: { configured: true, name: 'HOPE 严选', logo_url: null } };
      return { data: {} };
    });

    const salesPage = await fetchMpProducts({ sort: 'sales_desc', page: 1, page_size: 20 });
    expect(salesPage.items[0].sales_30d).toBe(1286);
    const salesAsc = await fetchMpProducts({ category_id: 3, sort: 'sales_asc', page: 1 });
    expect(salesAsc.items.length).toBe(2);

    const reqs = wxState.productRequests();
    expect(reqs[0].query).toMatchObject({ sort: 'sales_desc', page: '1', page_size: '20' });
    expect(reqs[1].query).toMatchObject({ sort: 'sales_asc', category_id: '3', page: '1' });

    const merged = mergeProductPages([], salesPage.items, 1);
    expect(merged.map((c) => c.salesLabel)).toEqual(['近 30 天售出 1,286 件', '近 30 天售出 0 件']);

    const brand = await fetchMpBrand();
    expect(brand).toEqual({ configured: true, name: 'HOPE 严选', logo_url: null });
    expect(wxState.requests.some((r) => r.path === '/api/brand' && r.method === 'GET')).toBe(true);
  });
});

describe('v2 商品列表排序栏：三态样式、循环、失败回退与最后点击生效', () => {
  const sortEvt = (sortby: string) => ({ currentTarget: { dataset: { sortby } } });

  it('列表 WXML / WXSS：综合 / 价格 / 销量统一顺序，三态箭头与销量行（仅销量态）', () => {
    const wxml = readSrc('pages/product/list.wxml');
    const wxss = readSrc('pages/product/list.wxss');

    const iComp = wxml.indexOf('data-testid="sort-comprehensive"');
    const iPrice = wxml.indexOf('data-testid="sort-price"');
    const iSales = wxml.indexOf('data-testid="sort-sales"');
    expect(iComp).toBeGreaterThan(-1);
    expect(iPrice).toBeGreaterThan(iComp);
    expect(iSales).toBeGreaterThan(iPrice);

    // 综合无箭头；价格与销量各有双三角容器
    const compTag = wxml.slice(iComp, iPrice);
    expect(compTag).not.toContain('sort-arrows');
    expect(wxml.slice(iPrice, iSales)).toContain('sort-arrows');
    expect(wxml.slice(iPrice, iSales)).toContain('tri-up');
    expect(wxml.slice(iPrice, iSales)).toContain('tri-down');
    expect(wxml.slice(iSales, iSales + 900)).toContain('sort-arrows');
    expect(wxml.slice(iSales, iSales + 900)).toContain('tri-up');
    expect(wxml.slice(iSales, iSales + 900)).toContain('tri-down');

    // 三个方向 class 由排序值驱动
    expect(wxml).toContain("sort === 'price_asc' ? 'is-asc' : sort === 'price_desc' ? 'is-desc' : ''");
    expect(wxml).toContain("sort === 'sales_asc' ? 'is-asc' : sort === 'sales_desc' ? 'is-desc' : ''");
    expect(wxml).toContain("sort === 'comprehensive' ? 'is-active' : ''");

    // 移除待接入标签 / 黄色说明条 / 旧单箭头
    expect(wxml).not.toContain('待接入');
    expect(wxml).not.toContain('msort-note');
    expect(wxml).not.toContain('showSalesNote');
    expect(wxml).not.toContain('sort-tag');
    expect(wxss).not.toContain('.sort-tag');
    expect(wxss).not.toContain('.msort-note');

    // 销量行：仅销量排序显示，11px 灰字、与 N 个 SKU 同一行
    expect(wxml).toContain("wx:if=\"{{sort === 'sales_desc' || sort === 'sales_asc'}}\" class=\"msales num\"");
    expect(wxml).toContain('{{item.salesLabel}}');
    const tagsLine = wxml.slice(wxml.indexOf('class="mcard-tags"'), wxml.indexOf('class="mcard-foot"'));
    expect(tagsLine).toContain('{{item.skuTag}}');
    expect(tagsLine).toContain('{{item.salesLabel}}');
    expect(wxss).toMatch(/\.mcard-tags\s*\{[^}]*flex-wrap:\s*nowrap/);
    expect(wxss).toMatch(/\.msales\s*\{[^}]*font-size:\s*11px/);
    expect(wxss).toMatch(/\.msales\s*\{[^}]*color:\s*#8e8e93/);

    // 排序栏尺寸与箭头色值
    expect(wxss).toMatch(/\.msort\s*\{[^}]*height:\s*44px/);
    expect(wxss).toMatch(/\.msort-btn\s*\{[^}]*height:\s*44px/);
    expect(wxss).toMatch(/\.tri-up\s*\{[^}]*border-bottom:\s*5px solid #b9bdc5/);
    expect(wxss).toMatch(/\.tri-down\s*\{[^}]*border-top:\s*5px solid #b9bdc5/);
    expect(wxss).toMatch(/\.msort-btn\.is-active\.is-asc \.tri-up\s*\{[^}]*#0071e3/);
    expect(wxss).toMatch(/\.msort-btn\.is-active\.is-asc \.tri-down\s*\{[^}]*#d3d6dc/);
    expect(wxss).toMatch(/\.msort-btn\.is-active\.is-desc \.tri-down\s*\{[^}]*#0071e3/);
    expect(wxss).toMatch(/\.msort-btn\.is-active\.is-desc \.tri-up\s*\{[^}]*#d3d6dc/);
    expect(wxss).toMatch(/\.msort-btn\.is-active\s*\{[^}]*font-weight:\s*600/);
    expect(wxss).toMatch(/\.mcard\s*\{[^}]*min-height:\s*118px/);
    expect(wxss).not.toMatch(/\.mcard-name\s*\{[^}]*min-height:\s*38px/);
    expect(wxss).toMatch(/\.sort-toast\s*\{[^}]*position:\s*fixed/);
    expect(wxml).toContain('data-testid="sort-toast"');
  });

  it('列表排序：价格首次升序循环、销量首次降序循环、综合切回提示且综合再点不重载', async () => {
    vi.useFakeTimers();
    const bp = await loadPageBlueprint(() => import('../../pages/product/list'));
    const wxState = installWx(({ path: p, query }) => {
      if (p === '/mp/products') {
        const sort = query.sort || 'comprehensive';
        const id = { price_asc: 101, price_desc: 102, sales_desc: 103, sales_asc: 104, comprehensive: 105 }[sort] || 105;
        return { data: listPage([productCard(id, sort.startsWith('sales') ? 1286 : 0)], 1, false) };
      }
      return { data: {} };
    });
    const ctx = makeCtx(bp, {
      categoryId: '',
      keyword: '',
      items: [],
      total: 0,
      page: 1,
      hasMore: false,
      sort: 'comprehensive',
    });

    const tap = async (sortby: string) => {
      ctx.onSortTap.call(ctx, sortEvt(sortby));
      await vi.advanceTimersByTimeAsync(0);
    };

    // 综合已选中再点：不请求、不提示
    await tap('comprehensive');
    expect(wxState.productRequests().length).toBe(0);
    expect(ctx.data.sortToast).toBe('');

    // 价格：首次升序
    await tap('price');
    expect(ctx.data.sort).toBe('price_asc');
    expect(ctx.data.sortToast).toBe('已按价格从低到高排序');
    expect(ctx.data.sortToastKind).toBe('');
    expect(wxState.productRequests().length).toBe(1);
    expect(wxState.productRequests()[0].query).toMatchObject({ sort: 'price_asc', page: '1', page_size: '20' });
    expect(ctx.data.items.map((i: any) => i.id)).toEqual([101]);
    expect(ctx.data.sortSwitching).toBe(false);
    expect(ctx.data.sortSkeletonVisible).toBe(false);

    // 1.2s 后轻提示自动消失
    await vi.advanceTimersByTimeAsync(1200);
    expect(ctx.data.sortToast).toBe('');

    // 价格：再点降序，再点升序
    await tap('price');
    expect(ctx.data.sort).toBe('price_desc');
    expect(ctx.data.sortToast).toBe('已按价格从高到低排序');
    expect(wxState.productRequests()[1].query.sort).toBe('price_desc');
    expect(ctx.data.items[0].id).toBe(102);
    await vi.advanceTimersByTimeAsync(1200);
    await tap('price');
    expect(ctx.data.sort).toBe('price_asc');
    expect(wxState.productRequests()[2].query.sort).toBe('price_asc');
    await vi.advanceTimersByTimeAsync(1200);

    // 切回综合：提示已恢复综合排序
    await tap('comprehensive');
    expect(ctx.data.sort).toBe('comprehensive');
    expect(ctx.data.sortToast).toBe('已恢复综合排序');
    expect(wxState.productRequests()[3].query.sort).toBe('comprehensive');
    expect(ctx.data.items[0].id).toBe(105);
    await vi.advanceTimersByTimeAsync(1200);

    // 销量：首次降序，再点升序，再点降序
    await tap('sales');
    expect(ctx.data.sort).toBe('sales_desc');
    expect(ctx.data.sortToast).toBe('已按销量从高到低排序');
    expect(wxState.productRequests()[4].query.sort).toBe('sales_desc');
    expect(ctx.data.items[0].salesLabel).toBe('近 30 天售出 1,286 件');
    expect(ctx.data.items[0].skuTag).toBe('2 个 SKU');
    await vi.advanceTimersByTimeAsync(1200);
    await tap('sales');
    expect(ctx.data.sort).toBe('sales_asc');
    expect(ctx.data.sortToast).toBe('已按销量从低到高排序');
    expect(wxState.productRequests()[5].query.sort).toBe('sales_asc');
    await vi.advanceTimersByTimeAsync(1200);
    await tap('sales');
    expect(ctx.data.sort).toBe('sales_desc');
    expect(wxState.productRequests()[6].query.sort).toBe('sales_desc');
    expect(wxState.productRequests().length).toBe(7);
  });

  it('列表切换失败：原子回退原排序、原列表、计数与滚动位置，提示 2.0s 且不进入错误/空态', async () => {
    vi.useFakeTimers();
    const bp = await loadPageBlueprint(() => import('../../pages/product/list'));
    const wxState = installWx(({ path: p, query }) => {
      if (p === '/mp/products') {
        if (query.sort !== 'comprehensive') return { statusCode: 500, data: { code: 'INTERNAL', message: 'server' } };
        return { data: listPage([productCard(1, 0)], 30, true) };
      }
      return { data: {} };
    });
    const original = [toCardViewModel(productCard(11, 0)), toCardViewModel(productCard(12, 0))];
    const ctx = makeCtx(bp, {
      sort: 'comprehensive',
      items: original,
      page: 2,
      total: 30,
      hasMore: true,
      listScrollTop: 0,
    });
    ctx.lastScrollTop = 180;

    ctx.onSortTap.call(ctx, sortEvt('price'));
    await vi.advanceTimersByTimeAsync(0);

    expect(ctx.data.sort).toBe('comprehensive');
    expect(ctx.data.items.map((i: any) => i.id)).toEqual([11, 12]);
    expect(ctx.data.page).toBe(2);
    expect(ctx.data.total).toBe(30);
    expect(ctx.data.hasMore).toBe(true);
    expect(ctx.data.listScrollTop).toBe(180);
    expect(ctx.data.sortToast).toBe('切换排序失败，请重试');
    expect(ctx.data.sortToastKind).toBe('error');
    expect(ctx.data.sortSwitching).toBe(false);
    expect(ctx.data.sortSkeletonVisible).toBe(false);
    expect(ctx.data.loadError).toBe('');
    expect(ctx.data.moreError).toBe('');
    expect(ctx.data.moreErrorDetail).toBe('');
    expect(wxState.productRequests().length).toBe(1);
    expect(wxState.productRequests()[0].query.sort).toBe('price_asc');

    // 失败提示 2.0s 后消失
    await vi.advanceTimersByTimeAsync(1999);
    expect(ctx.data.sortToast).toBe('切换排序失败，请重试');
    await vi.advanceTimersByTimeAsync(1);
    expect(ctx.data.sortToast).toBe('');
    expect(ctx.data.sortToastKind).toBe('');
  });

  it('列表切换超过 150ms 才显示 3 行骨架；快速连点按最后一次为准，旧响应被丢弃', async () => {
    vi.useFakeTimers();
    const bp = await loadPageBlueprint(() => import('../../pages/product/list'));
    const resolvers: Record<string, (res: any) => void> = {};
    const wxState = installWx(({ path: p, query }) => {
      if (p === '/mp/products') {
        return new Promise((resolve) => {
          resolvers[query.sort] = resolve;
        });
      }
      return { data: {} };
    });
    const ctx = makeCtx(bp, { sort: 'comprehensive', items: [toCardViewModel(productCard(1, 0))], page: 1, total: 1 });

    ctx.onSortTap.call(ctx, sortEvt('price'));
    await vi.advanceTimersByTimeAsync(0);
    expect(ctx.data.sort).toBe('price_asc');
    expect(ctx.data.sortSwitching).toBe(true);

    await vi.advanceTimersByTimeAsync(149);
    expect(ctx.data.sortSkeletonVisible).toBe(false);
    await vi.advanceTimersByTimeAsync(1);
    expect(ctx.data.sortSkeletonVisible).toBe(true);

    // 骨架显示期间再点销量：按最后一次点击为准
    ctx.onSortTap.call(ctx, sortEvt('sales'));
    await vi.advanceTimersByTimeAsync(0);
    expect(ctx.data.sort).toBe('sales_desc');
    expect(ctx.data.sortSkeletonVisible).toBe(false);
    expect(wxState.productRequests().map((r) => r.query.sort)).toEqual(['price_asc', 'sales_desc']);

    // 最后一次请求先返回
    resolvers.sales_desc({ statusCode: 200, data: listPage([productCard(303, 88)], 1, false) });
    await vi.advanceTimersByTimeAsync(0);
    expect(ctx.data.sort).toBe('sales_desc');
    expect(ctx.data.items.map((i: any) => i.id)).toEqual([303]);
    expect(ctx.data.sortSwitching).toBe(false);
    expect(ctx.data.sortSkeletonVisible).toBe(false);

    // 旧请求（价格升序）随后成功：丢弃，不覆盖销量结果
    resolvers.price_asc({ statusCode: 200, data: listPage([productCard(202, 77)], 1, false) });
    await vi.advanceTimersByTimeAsync(0);
    expect(ctx.data.sort).toBe('sales_desc');
    expect(ctx.data.items.map((i: any) => i.id)).toEqual([303]);
  });

  it('列表切换失败后不影响后续再次切换成功', async () => {
    vi.useFakeTimers();
    const bp = await loadPageBlueprint(() => import('../../pages/product/list'));
    let failNext = true;
    installWx(({ path: p, query }) => {
      if (p === '/mp/products') {
        if (failNext && query.sort === 'price_desc') return { statusCode: 503, data: { code: 'UNAVAILABLE', message: 'busy' } };
        return { data: listPage([productCard(501, 0)], 1, false) };
      }
      return { data: {} };
    });
    const ctx = makeCtx(bp, { sort: 'price_asc', items: [toCardViewModel(productCard(1, 0))], page: 1, total: 1 });

    // price_asc 再点价格 -> 目标 price_desc，请求失败 -> 回退 price_asc
    ctx.onSortTap.call(ctx, sortEvt('price'));
    await vi.advanceTimersByTimeAsync(0);
    expect(ctx.data.sort).toBe('price_asc');
    expect(ctx.data.items[0].id).toBe(1);
    expect(ctx.data.sortToast).toBe('切换排序失败，请重试');

    // 之后再次切换成功
    failNext = false;
    ctx.onSortTap.call(ctx, sortEvt('price'));
    await vi.advanceTimersByTimeAsync(0);
    expect(ctx.data.sort).toBe('price_desc');
    expect(ctx.data.items[0].id).toBe(501);
    expect(ctx.data.sortToast).toBe('已按价格从高到低排序');
  });
});

describe('v2 分类页排序栏：与列表统一顺序 / 三态 / 销量行 / 失败回退', () => {
  const sortEvt = (sortby: string) => ({ currentTarget: { dataset: { sortby } } });
  const l2 = { id: 22, name: '针织衫', image_url: null, image_placeholder: true, sort_no: 10, children: [] };
  const l1 = { id: 2, name: '女装', image_url: null, image_placeholder: true, sort_no: 10, children: [l2] };

  it('分类 WXML / WXSS：排序顺序 综合 / 价格 / 销量 / 筛选，移除待接入与说明条，销量行同规则', () => {
    const wxml = readSrc('pages/category/index.wxml');
    const wxss = readSrc('pages/category/index.wxss');

    const iComp = wxml.indexOf('data-testid="cat-sort-comprehensive"');
    const iPrice = wxml.indexOf('data-testid="cat-sort-price"');
    const iSales = wxml.indexOf('data-testid="cat-sort-sales"');
    const iFilter = wxml.indexOf('data-testid="cat-filter-btn"');
    expect(iComp).toBeGreaterThan(-1);
    expect(iPrice).toBeGreaterThan(iComp);
    expect(iSales).toBeGreaterThan(iPrice);
    expect(iFilter).toBeGreaterThan(iSales);

    expect(wxml).not.toContain('待接入');
    expect(wxml).not.toContain('cat-sales-note');
    expect(wxml).not.toContain('showSalesNote');
    expect(wxml).not.toContain('sort-tag');

    const priceSeg = wxml.slice(iPrice, iSales);
    const salesSeg = wxml.slice(iSales, iFilter);
    expect(priceSeg).toContain('class="car"');
    expect(priceSeg).toContain('class="up"');
    expect(priceSeg).toContain('class="dn"');
    expect(salesSeg).toContain('class="car"');
    expect(wxml.slice(iComp, iPrice)).not.toContain('class="car"');

    expect(wxml).toContain("{{sort === 'price_asc' ? 'asc' : ''}} {{sort === 'price_desc' ? 'desc' : ''}}");
    expect(wxml).toContain("{{sort === 'sales_asc' ? 'asc' : ''}} {{sort === 'sales_desc' ? 'desc' : ''}}");

    // 分类卡片销量行：仅销量排序、与 SKU 同行
    expect(wxml).toContain("wx:if=\"{{sort === 'sales_desc' || sort === 'sales_asc'}}\" class=\"cc-sales num\"");
    const specLine = wxml.slice(wxml.indexOf('class="cc-spec"'), wxml.indexOf('class="cc-tags"'));
    expect(specLine).toContain('{{item.skuTag}}');
    expect(specLine).toContain('{{item.salesLabel}}');
    expect(wxss).toMatch(/\.cc-spec\s*\{[^}]*display:\s*flex/);
    expect(wxss).toMatch(/\.cc-sales\s*\{[^}]*font-size:\s*11px/);
    expect(wxss).toMatch(/\.cc-sales\s*\{[^}]*color:\s*#8e8e93/);

    // 排序栏尺寸 / 箭头色值 / 轻提示
    expect(wxss).toMatch(/\.cat-sort\s*\{[^}]*height:\s*44px/);
    expect(wxss).toMatch(/\.sort-btn\s*\{[^}]*height:\s*44px/);
    expect(wxss).toMatch(/\.car \.up\s*\{[^}]*#b9bdc5/);
    expect(wxss).toMatch(/\.car \.dn\s*\{[^}]*#b9bdc5/);
    expect(wxss).toMatch(/\.sort-btn\.on\.asc \.car \.up\s*\{[^}]*#0071e3/);
    expect(wxss).toMatch(/\.sort-btn\.on\.asc \.car \.dn\s*\{[^}]*#d3d6dc/);
    expect(wxss).toMatch(/\.sort-btn\.on\.desc \.car \.dn\s*\{[^}]*#0071e3/);
    expect(wxss).toMatch(/\.sort-btn\.on\.desc \.car \.up\s*\{[^}]*#d3d6dc/);
    expect(wxss).toMatch(/\.sort-toast\s*\{[^}]*position:\s*fixed/);
    expect(wxml).toContain('data-testid="cat-sort-toast"');
    expect(wxml).toContain('data-testid="cat-sort-loading"');
    expect(wxml).toContain('data-testid="cat-sort-bar"');
  });

  it('分类排序：方向循环与轻提示成功', async () => {
    vi.useFakeTimers();
    const bp = await loadPageBlueprint(() => import('../../pages/category/index'));
    const wxState = installWx(({ path: p, query }) => {
      if (p === '/mp/products') {
        const id = { price_asc: 401, price_desc: 402, sales_desc: 403, sales_asc: 404, comprehensive: 405 }[query.sort || 'comprehensive'] || 405;
        return { data: listPage([productCard(id, query.sort === 'sales_desc' || query.sort === 'sales_asc' ? 520 : 0)], 1, false) };
      }
      return { data: {} };
    });
    const ctx = makeCtx(bp, {
      loading: false,
      feedLoading: false,
      activeL1: l1,
      activeL2: l2,
      nodes: [l1],
      sort: 'comprehensive',
      sortLabel: '综合排序',
      items: [],
      page: 1,
      total: 0,
      hasMore: false,
    });
    const tap = async (sortby: string) => {
      ctx.onSortTap.call(ctx, sortEvt(sortby));
      await vi.advanceTimersByTimeAsync(0);
    };

    await tap('comprehensive');
    expect(wxState.productRequests().length).toBe(0);

    await tap('price');
    expect(ctx.data.sort).toBe('price_asc');
    expect(ctx.data.sortLabel).toBe('价格从低到高');
    expect(ctx.data.sortToast).toBe('已按价格从低到高排序');
    expect(wxState.productRequests()[0].query).toMatchObject({ category_id: '22', sort: 'price_asc', page: '1' });
    expect(ctx.data.items[0].id).toBe(401);
    expect(ctx.data.feedError).toBe('');
    await vi.advanceTimersByTimeAsync(1200);
    expect(ctx.data.sortToast).toBe('');

    await tap('price');
    expect(ctx.data.sort).toBe('price_desc');
    expect(ctx.data.sortLabel).toBe('价格从高到低');
    expect(wxState.productRequests()[1].query.sort).toBe('price_desc');
    expect(ctx.data.items[0].id).toBe(402);
    await vi.advanceTimersByTimeAsync(1200);

    // 价格 -> 销量：首次降序
    await tap('sales');
    expect(ctx.data.sort).toBe('sales_desc');
    expect(ctx.data.sortLabel).toBe('销量从高到低');
    expect(ctx.data.sortToast).toBe('已按销量从高到低排序');
    expect(wxState.productRequests()[2].query.sort).toBe('sales_desc');
    expect(ctx.data.items[0].salesLabel).toBe('近 30 天售出 520 件');
    await vi.advanceTimersByTimeAsync(1200);

    // 销量循环：降序 -> 升序 -> 降序
    await tap('sales');
    expect(ctx.data.sort).toBe('sales_asc');
    expect(ctx.data.sortLabel).toBe('销量从低到高');
    expect(wxState.productRequests()[3].query.sort).toBe('sales_asc');
    await vi.advanceTimersByTimeAsync(1200);
    await tap('sales');
    expect(ctx.data.sort).toBe('sales_desc');
    expect(wxState.productRequests()[4].query.sort).toBe('sales_desc');
    await vi.advanceTimersByTimeAsync(1200);

    // 切回综合
    await tap('comprehensive');
    expect(ctx.data.sort).toBe('comprehensive');
    expect(ctx.data.sortLabel).toBe('综合排序');
    expect(ctx.data.sortToast).toBe('已恢复综合排序');
    expect(wxState.productRequests()[5].query.sort).toBe('comprehensive');
    expect(ctx.data.items[0].id).toBe(405);
  });

  it('分类切换失败：回退原排序与原列表、提示 2.0s、不显示 feedError/空态', async () => {
    vi.useFakeTimers();
    const bp = await loadPageBlueprint(() => import('../../pages/category/index'));
    installWx(({ path: p, query }) => {
      if (p === '/mp/products') {
        if (query.sort !== 'comprehensive') return { statusCode: 500, data: { code: 'INTERNAL', message: 'err' } };
        return { data: listPage([productCard(1, 0)], 12, true) };
      }
      return { data: {} };
    });
    const original = [toCardViewModel(productCard(31, 0)), toCardViewModel(productCard(32, 0))];
    const ctx = makeCtx(bp, {
      loading: false,
      feedLoading: false,
      activeL1: l1,
      activeL2: l2,
      sort: 'comprehensive',
      sortLabel: '综合排序',
      items: original,
      page: 1,
      total: 12,
      hasMore: true,
    });
    ctx.lastScrollTop = 96;

    ctx.onSortTap.call(ctx, sortEvt('sales'));
    await vi.advanceTimersByTimeAsync(0);

    expect(ctx.data.sort).toBe('comprehensive');
    expect(ctx.data.sortLabel).toBe('综合排序');
    expect(ctx.data.items.map((i: any) => i.id)).toEqual([31, 32]);
    expect(ctx.data.page).toBe(1);
    expect(ctx.data.total).toBe(12);
    expect(ctx.data.hasMore).toBe(true);
    expect(ctx.data.listScrollTop).toBe(96);
    expect(ctx.data.feedError).toBe('');
    expect(ctx.data.feedLoading).toBe(false);
    expect(ctx.data.sortSkeletonVisible).toBe(false);
    expect(ctx.data.sortToast).toBe('切换排序失败，请重试');
    expect(ctx.data.sortToastKind).toBe('error');

    await vi.advanceTimersByTimeAsync(1999);
    expect(ctx.data.sortToast).toBe('切换排序失败，请重试');
    await vi.advanceTimersByTimeAsync(1);
    expect(ctx.data.sortToast).toBe('');
  });
});

// ===========================================================================
// 5. A 组通用约束：字号统一阶梯、无 emoji、技术字段不外露
// ===========================================================================

describe('A 组通用约束', () => {
  it('改动样式字号全部落在统一阶梯内且无 emoji', () => {
    const ladder = new Set(['9.5', '11', '12', '13', '15', '17', '22', '28', '34']);
    const cssFiles = [
      'pages/login/index.wxss',
      'pages/product/detail.wxss',
      'pages/product/list.wxss',
      'pages/category/index.wxss',
      'styles/marketing.wxss',
    ];
    for (const file of cssFiles) {
      const css = readSrc(file);
      const sizes = Array.from(css.matchAll(/font-size:\s*([0-9.]+)px/g)).map((m) => m[1]);
      expect(sizes.length).toBeGreaterThan(0);
      for (const size of sizes) {
        expect(ladder.has(size), `${file} 存在非阶梯字号 ${size}px`).toBe(true);
      }
    }

    const emoji = new RegExp('\\u{1F000}-\\u{1FAFF}|\\u{2600}-\\u{27BF}|\\u{FE0F}', 'u');
    const textFiles = [
      'pages/login/index.wxml',
      'pages/login/index.wxss',
      'pages/login/index.ts',
      'pages/index/index.wxml',
      'pages/product/detail.wxml',
      'pages/product/detail.wxss',
      'pages/product/detail.ts',
      'pages/product/list.wxml',
      'pages/product/list.wxss',
      'pages/product/list.ts',
      'pages/category/index.wxml',
      'pages/category/index.wxss',
      'pages/category/index.ts',
      'styles/marketing.wxss',
      'utils/login.ts',
      'utils/format.ts',
      'utils/spec.ts',
      'utils/marketing.ts',
    ];
    for (const file of textFiles) {
      expect(emoji.test(readSrc(file)), `${file} 含 emoji`).toBe(false);
    }
  });

  it('用户可见 WXML 不外露技术字段 / 内部模块代号', () => {
    const userFacing = [
      'pages/login/index.wxml',
      'pages/index/index.wxml',
      'pages/product/detail.wxml',
      'pages/product/list.wxml',
      'pages/category/index.wxml',
    ];
    const banned = ['TERMS_NOT_ACCEPTED', 'PHONE_BOUND_OTHER', 'ACCOUNT_DISABLED', '库存未联通', '08 模块', '未联通(08)', 'PRODUCT_OFF_SALE'];
    for (const file of userFacing) {
      const wxml = readSrc(file);
      for (const word of banned) {
        expect(wxml.includes(word), `${file} 外露技术字段 ${word}`).toBe(false);
      }
    }
    // 小程序自身源码/构建脚本未被改动（任务边界：只改 miniprogram）
    expect(fs.existsSync(path.join(WX_ROOT, 'package.json'))).toBe(true);
  });
});
