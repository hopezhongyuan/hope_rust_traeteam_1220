import appWxss from '../src/app.wxss?raw';
import catWxss from '../src/pages/category/index.wxss?raw';
import listWxss from '../src/pages/product/list.wxss?raw';
import detailWxss from '../src/pages/product/detail.wxss?raw';
import loginWxss from '../src/pages/login/index.wxss?raw';
import setupWxss from '../src/pages/profile/setup.wxss?raw';
import mineWxss from '../src/pages/mine/index.wxss?raw';
import pointsLedgerWxss from '../src/pages/points/ledger.wxss?raw';
import balanceLedgerWxss from '../src/pages/balance/ledger.wxss?raw';
import distCenterWxss from '../src/pages/distribution/center.wxss?raw';
import distTeamWxss from '../src/pages/distribution/team.wxss?raw';
import distCommissionsWxss from '../src/pages/distribution/commissions.wxss?raw';
import distWithdrawApplyWxss from '../src/pages/distribution/withdraw-apply.wxss?raw';
import distWithdrawalsWxss from '../src/pages/distribution/withdrawals.wxss?raw';
import distShareWxss from '../src/pages/distribution/share.wxss?raw';
import homeWxss from '../src/pages/index/index.wxss?raw';
import shopWxss from '../src/pages/shop/index.wxss?raw';
import termsWxss from '../src/pages/terms/index.wxss?raw';
import cartWxss from '../src/pages/cart/index.wxss?raw';
import marketingWxss from '../src/styles/marketing.wxss?raw';
import { parseWxml, renderWxmlToFragment, type WNode } from './wxml';

const ROUTES = {
  home: 'pages/index/index',
  shop: 'pages/shop/index',
  terms: 'pages/terms/index',
  category: 'pages/category/index',
  cart: 'pages/cart/index',
  list: 'pages/product/list',
  detail: 'pages/product/detail',
  login: 'pages/login/index',
  setup: 'pages/profile/setup',
  mine: 'pages/mine/index',
  points: 'pages/points/ledger',
  balance: 'pages/balance/ledger',
  confirmOrder: 'pages/order/confirm',
  payResult: 'pages/order/pay-result',
  orderList: 'pages/order/list',
  orderDetail: 'pages/order/detail',
  orderCancel: 'pages/order/cancel',
  asApply: 'pages/after-sale/apply',
  asProgress: 'pages/after-sale/progress',
  addressList: 'pages/address/list',
  distCenter: 'pages/distribution/center',
  distTeam: 'pages/distribution/team',
  distCommissions: 'pages/distribution/commissions',
  distWithdrawApply: 'pages/distribution/withdraw-apply',
  distWithdrawals: 'pages/distribution/withdrawals',
  distShare: 'pages/distribution/share',
  memberCenter: 'pages/member/center',
  growthLedger: 'pages/member/growth',
  pointsMall: 'pages/points/mall',
  exchangeRecords: 'pages/points/exchanges',
  exchangeResult: 'pages/points/exchange-result',
  couponCenter: 'pages/coupons/center',
  myCoupons: 'pages/coupons/mine',
  communityHome: 'pages/community/index',
  communityDetail: 'pages/community/detail',
  communityEdit: 'pages/community/edit',
} as const;

const rawModules = import.meta.glob('../src/pages/**/*.wxml', { query: '?raw', import: 'default', eager: true }) as Record<string, string>;

function findRawWxml(route: string): string {
  const key = Object.keys(rawModules).find((k) => k.endsWith(`/${route}.wxml`));
  return key ? rawModules[key] : '';
}

const blueprints: Record<string, any> = {};
let importingRoute = '';

(globalThis as any).Page = (opts: any) => {
  blueprints[importingRoute] = opts;
};
(globalThis as any).App = () => {};
(globalThis as any).getApp = () => ({ globalData: {} });
(globalThis as any).getCurrentPages = () =>
  stack.map((entry) => ({ route: entry.route, options: entry.query, data: entry.instance.data }));

// 预览层故障注入（仅作用于预览 wx.request 适配器，不改产品代码）
type FaultMode = 'none' | 'next_fail' | 'page2_fail' | 'detail_fail' | 'offline' | 'me_fail' | 'ledger_p2_fail' | 'orders_fail' | 'order_detail_fail' | 'dist_center_fail' | 'dist_team_fail' | 'dist_commissions_fail' | 'dist_commissions_p2_fail' | 'dist_withdrawals_fail' | 'dist_share_fail' | 'member_center_fail' | 'coupon_center_fail' | 'community_list_fail' | 'exchange_goods_fail' | 'cart_load_fail' | 'cart_qty_fail' | 'cart_remove_fail' | 'cart_merge_fail' | 'cart_add_fail' | 'cart_select_fail' | 'cart_clear_fail';
let faultMode: FaultMode = 'none';
let fixtureSoldOut = false;
let lastWrittenHash = '';

const originalFetch = window.fetch.bind(window);

// 仅预览壳使用的 mock 支付回调上下文与桥触发，不进入 src/ 或 dist/ 生产产物。
let pendingMockPrepay: { order_no: string; amount_cents: number } | null = null;

async function notifyMockPaymentInPreview(prepay: { order_no: string; amount_cents: number }): Promise<void> {
  try {
    await originalFetch('/__local-mock/wechat-notify', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
      body: JSON.stringify({ order_no: prepay.order_no, amount_cents: prepay.amount_cents }),
    });
  } catch {
    // 预览桥不可达时继续由订单终态轮询兜底，模拟真实弱网环境
  }
}

async function resolveDefaultProductId(): Promise<string> {
  const res = await originalFetch('/mp/products?keyword=' + encodeURIComponent('云感圆领针织衫') + '&page=1&page_size=1');
  const data = await res.json();
  if (data.items?.[0]?.id) return String(data.items[0].id);
  const fallback = await originalFetch('/mp/products?sort=comprehensive&page=1&page_size=1');
  const fb = await fallback.json();
  return String(fb.items?.[0]?.id || '');
}

const previewFiles = new Map<string, File>();
let mockNonceCounter = 0;

function nextNonce(): string {
  mockNonceCounter += 1;
  return `${Date.now().toString(36)}${mockNonceCounter}${Math.floor(Math.random() * 1e4)}`;
}

function currentMockOpenid(): string {
  const raw = (document.getElementById('mock-openid') as HTMLInputElement | null)?.value?.trim() || 'preview_openid_default';
  return raw.replace(/[:\s]/g, '_');
}

function getPhoneAuthResultForPreview(): { code?: string; errMsg: string } {
  const mode = (document.getElementById('mock-phone-mode') as HTMLSelectElement | null)?.value || 'ok';
  if (mode === 'cancel') return { errMsg: 'getPhoneNumber:fail user deny' };
  if (mode === 'deny_code') return { code: 'mock-phone-denied', errMsg: 'getPhoneNumber:ok' };
  if (mode === 'decrypt_fail') return { code: 'mock-phone-decrypt-fail', errMsg: 'getPhoneNumber:ok' };
  const phone = (document.getElementById('mock-phone') as HTMLInputElement | null)?.value?.trim() || '';
  if (!phone) return { errMsg: 'getPhoneNumber:fail empty mock phone' };
  return { code: `mock-phone:${Math.floor(Date.now() / 1000)}:${phone}:${nextNonce()}`, errMsg: 'getPhoneNumber:ok' };
}

function updateTokenBadge() {
  const el = document.getElementById('mp-token-badge');
  if (!el) return;
  const token = safeStorageGet('hope.mp.token');
  el.textContent = token ? `C 端已登录（token ${token.slice(0, 8)}…）` : 'C 端未登录';
  el.className = token ? 'badge ok' : 'badge warn';
  el.style.marginTop = '0';
}

function safeStorageGet(key: string): string {
  try { return window.localStorage.getItem(key) || ''; } catch { return ''; }
}
function safeStorageSet(key: string, value: string): void {
  try { window.localStorage.setItem(key, String(value)); } catch { /* ignore */ }
  if (key === 'hope.mp.token') updateTokenBadge();
}
function safeStorageRemove(key: string): void {
  try { window.localStorage.removeItem(key); } catch { /* ignore */ }
  if (key === 'hope.mp.token') updateTokenBadge();
}

function pickAvatarForPreview(done: (detail: { avatarUrl?: string; errMsg: string; fileName?: string; fileType?: string }) => void): void {
  const autoFile = (window as any).__mpAutoAvatarFile as File | undefined;
  if (autoFile) {
    const url = URL.createObjectURL(autoFile);
    previewFiles.set(url, autoFile);
    done({ avatarUrl: url, errMsg: 'chooseAvatar:ok', fileName: autoFile.name, fileType: autoFile.type });
    return;
  }
  const input = document.createElement('input');
  input.type = 'file';
  input.accept = 'image/jpeg,image/png,image/webp,.jpg,.jpeg,.png,.webp';
  input.style.display = 'none';
  document.body.appendChild(input);
  input.addEventListener('change', () => {
    const file = input.files?.[0];
    if (file) {
      const url = URL.createObjectURL(file);
      previewFiles.set(url, file);
      done({ avatarUrl: url, errMsg: 'chooseAvatar:ok', fileName: file.name, fileType: file.type });
    }
    setTimeout(() => input.remove(), 1000);
  });
  input.click();
}

const wxShim = {
  getWindowInfo() {
    return { statusBarHeight: 44, windowWidth: 375, windowHeight: 812, pixelRatio: 2, screenWidth: 375, screenHeight: 812 };
  },
  getSystemInfoSync() {
    return this.getWindowInfo();
  },
  stopPullDownRefresh() {},
  showToast(opts: { title: string; duration?: number }) {
    const toast = document.getElementById('mp-toast');
    if (!toast) return;
    toast.textContent = opts.title || '';
    toast.style.opacity = '1';
    toast.style.transform = 'translate(-50%, 0)';
    setTimeout(() => {
      toast.style.opacity = '0';
    }, opts.duration || 1900);
  },
  navigateTo(opts: { url: string; fail?: () => void }) {
    const parsed = parsePageUrl(opts.url);
    pushPage(parsed.route, parsed.query);
  },
  redirectTo(opts: { url: string; fail?: () => void }) {
    const parsed = parsePageUrl(opts.url);
    if (stack.length) stack.pop();
    pushPage(parsed.route, parsed.query);
  },
  navigateBack(opts?: { delta?: number; fail?: () => void }) {
    const delta = opts?.delta || 1;
    if (stack.length <= delta) {
      if (opts?.fail) opts.fail();
      else openRoute(ROUTES.category, {}, false);
      return;
    }
    const removed = stack.splice(stack.length - delta, delta);
    void removed;
    if (stack.length) {
      renderCurrent();
      syncHashFromStack();
      const top = stack[stack.length - 1].instance;
      if (typeof top.onShow === 'function') top.onShow();
    }
  },
  setClipboardData(options: { data: string; success?: () => void; fail?: () => void }) {
    (window as any).__lastClipboardData = options.data;
    try {
      if (navigator.clipboard?.writeText) navigator.clipboard.writeText(options.data).catch(() => {});
    } catch { /* ignore */ }
    setTimeout(() => options.success?.(), 10);
  },
  getStorageSync(key: string) {
    return safeStorageGet(key);
  },
  setStorageSync(key: string, value: unknown) {
    safeStorageSet(key, typeof value === 'string' ? value : JSON.stringify(value));
  },
  removeStorageSync(key: string) {
    safeStorageRemove(key);
  },
  clearStorageSync() {
    try { window.localStorage.clear(); } catch { /* ignore */ }
    updateTokenBadge();
  },
  login(options: { success?: (res: { code: string; errMsg: string }) => void; fail?: (err: { errMsg: string }) => void }) {
    const override = (window as any).__mpMockLoginCodeOverride as string | undefined;
    if (override) {
      (window as any).__mpMockLoginCodeOverride = undefined;
      setTimeout(() => options.success?.({ code: override, errMsg: 'login:ok' }), 5);
      return;
    }
    const openid = currentMockOpenid();
    const code = `mock-login:${Math.floor(Date.now() / 1000)}:${openid}:${nextNonce()}`;
    setTimeout(() => options.success?.({ code, errMsg: 'login:ok' }), 5);
  },
  reLaunch(opts: { url: string; success?: () => void }) {
    const parsed = parsePageUrl(opts.url);
    openRoute(parsed.route, parsed.query, true);
    opts.success?.();
  },
  switchTab(opts: { url: string }) {
    const parsed = parsePageUrl(opts.url);
    openRoute(parsed.route, {}, true);
  },
  requestPayment(options: {
    timeStamp: string;
    nonceStr: string;
    package: string;
    signType?: string;
    paySign: string;
    success?: (res: { errMsg: string }) => void;
    fail?: (err: { errMsg: string }) => void;
  }) {
    (window as any).__lastRequestPaymentParams = {
      timeStamp: options.timeStamp,
      nonceStr: options.nonceStr,
      package: options.package,
      signType: options.signType || 'RSA',
      paySign: options.paySign,
    };
    const mode = (document.getElementById('mock-pay-mode') as HTMLSelectElement | null)?.value || 'success';
    setTimeout(() => {
      if (mode === 'cancel') {
        options.fail?.({ errMsg: 'requestPayment:fail cancel' });
        return;
      }
      if (mode === 'fail') {
        options.fail?.({ errMsg: 'requestPayment:fail mock payment failed' });
        return;
      }
      const mockPrepay = pendingMockPrepay;
      pendingMockPrepay = null;
      if (!mockPrepay) {
        options.success?.({ errMsg: 'requestPayment:ok' });
        return;
      }
      void notifyMockPaymentInPreview(mockPrepay).finally(() => options.success?.({ errMsg: 'requestPayment:ok' }));
    }, 30);
  },
  makePhoneCall(options: { phoneNumber: string; success?: (res?: unknown) => void; fail?: (err: unknown) => void }) {
    (window as any).__lastPhoneCall = options.phoneNumber;
    setTimeout(() => options.success?.({ errMsg: 'makePhoneCall:ok' }), 5);
  },
  previewImage(options: { current?: string; urls: string[] }) {
    const host = document.getElementById('preview-phone');
    if (!host) return;
    const old = document.getElementById('mp-image-preview');
    if (old) old.remove();
    const overlay = document.createElement('div');
    overlay.id = 'mp-image-preview';
    overlay.style.cssText = 'position:absolute;inset:0;z-index:120;background:rgba(0,0,0,.86);display:flex;align-items:center;justify-content:center;cursor:pointer;';
    const img = document.createElement('img');
    img.src = options.current || options.urls?.[0] || '';
    img.style.cssText = 'max-width:92%;max-height:80%;border-radius:10px;';
    overlay.appendChild(img);
    overlay.addEventListener('click', () => overlay.remove());
    host.appendChild(overlay);
  },
  getFileSystemManager() {
    return {
      getFileInfo(opts: { filePath: string; success?: (res: { size: number }) => void; fail?: (err: { errMsg: string }) => void }) {
        const found = previewFiles.get(opts.filePath);
        if (found) {
          setTimeout(() => opts.success?.({ size: found.size }), 5);
          return;
        }
        originalFetch(opts.filePath)
          .then((r) => r.blob())
          .then((b) => opts.success?.({ size: b.size }))
          .catch(() => opts.fail?.({ errMsg: 'getFileInfo:fail' }));
      },
    };
  },
  uploadFile(options: {
    url: string;
    filePath: string;
    name: string;
    formData?: Record<string, string>;
    success?: (res: { statusCode: number; data: string }) => void;
    fail?: (err: { errMsg: string }) => void;
  }) {
    const send = (blob: Blob, filename: string) => {
      const form = new FormData();
      for (const [k, v] of Object.entries(options.formData || {})) form.append(k, String(v));
      form.append(options.name || 'file', blob, filename);
      originalFetch(options.url, { method: 'POST', body: form })
        .then(async (res) => {
          options.success?.({ statusCode: res.status, data: await res.text() });
        })
        .catch((err) => options.fail?.({ errMsg: String(err) }));
    };
    const found = previewFiles.get(options.filePath);
    if (found) {
      send(found, found.name || 'avatar.png');
      return;
    }
    originalFetch(options.filePath)
      .then(async (r) => {
        const blob = await r.blob();
        const key = String(options.formData?.key || 'avatar.png');
        send(blob, key.split('/').pop() || 'avatar.png');
      })
      .catch((err) => options.fail?.({ errMsg: String(err) }));
  },
  request(options: {
    url: string;
    method?: string;
    data?: Record<string, unknown>;
    header?: Record<string, string>;
    success?: (res: { statusCode: number; data: unknown; header?: Record<string, string> }) => void;
    fail?: (err: { errMsg: string }) => void;
  }) {
    const u = new URL(options.url);
    const method = (options.method || 'GET').toUpperCase();
    const params = new URLSearchParams(u.search);
    if (method === 'GET') {
      for (const [k, v] of Object.entries(options.data || {})) {
        if (v !== undefined && v !== null && v !== '') params.set(k, String(v));
      }
    }
    const qs = params.toString();
    const target = `${u.pathname}${qs ? `?${qs}` : ''}`;
    const finalSearch = params.get('page') || (options.data?.page !== undefined ? String(options.data.page) : '');

    const isLedgerPath = u.pathname.startsWith('/mp/me/points/ledger') || u.pathname.startsWith('/mp/me/balance/ledger');
    const shouldFail =
      faultMode === 'offline' ||
      (faultMode === 'next_fail' && (faultMode = 'none', true)) ||
      (faultMode === 'page2_fail' && (params.get('page') === '2' || finalSearch === '2' || (options.data?.page === 2))) ||
      (faultMode === 'detail_fail' && u.pathname.startsWith('/mp/products/')) ||
      (faultMode === 'me_fail' && u.pathname === '/mp/me') ||
      (faultMode === 'ledger_p2_fail' && isLedgerPath && (params.get('page') === '2' || finalSearch === '2')) ||
      (faultMode === 'orders_fail' && method === 'GET' && u.pathname === '/mp/orders') ||
      (faultMode === 'order_detail_fail' && method === 'GET' && /^\/mp\/orders\/[^/]+$/.test(u.pathname)) ||
      (faultMode === 'dist_center_fail' && u.pathname === '/mp/distribution/center') ||
      (faultMode === 'dist_team_fail' && u.pathname === '/mp/distribution/team') ||
      (faultMode === 'dist_commissions_fail' && u.pathname === '/mp/distribution/commissions' && params.get('page') !== '2') ||
      (faultMode === 'dist_commissions_p2_fail' && u.pathname === '/mp/distribution/commissions' && params.get('page') === '2') ||
      (faultMode === 'dist_withdrawals_fail' && u.pathname === '/mp/distribution/withdrawals' && method === 'GET') ||
      (faultMode === 'dist_share_fail' && u.pathname === '/mp/distribution/share') ||
      (faultMode === 'member_center_fail' && u.pathname === '/api/member/center') ||
      (faultMode === 'coupon_center_fail' && u.pathname === '/api/coupons/center') ||
      (faultMode === 'community_list_fail' && method === 'GET' && u.pathname === '/api/community/topics') ||
      (faultMode === 'exchange_goods_fail' && u.pathname === '/api/points/goods') ||
      (faultMode === 'cart_load_fail' && method === 'GET' && u.pathname === '/mp/cart') ||
      (faultMode === 'cart_qty_fail' && method === 'PATCH' && /^\/mp\/cart\/items\/\d+$/.test(u.pathname)) ||
      (faultMode === 'cart_remove_fail' && method === 'POST' && u.pathname === '/mp/cart/items/remove') ||
      (faultMode === 'cart_merge_fail' && method === 'POST' && u.pathname === '/mp/cart/merge') ||
      (faultMode === 'cart_add_fail' && method === 'POST' && u.pathname === '/mp/cart/items') ||
      (faultMode === 'cart_select_fail' && ((method === 'PATCH' && u.pathname.endsWith('/selected')) || (method === 'POST' && u.pathname === '/mp/cart/select-all'))) ||
      (faultMode === 'cart_clear_fail' && method === 'POST' && u.pathname === '/mp/cart/invalid/clear');

    if (shouldFail) {
      setTimeout(() => {
        options.fail?.({ errMsg: 'request:fail preview-injected-network-error' });
        updateFaultBadge();
      }, 80);
      return;
    }

    const headers: Record<string, string> = { ...(options.header || {}) };
    const hasBody = method !== 'GET' && options.data !== undefined;
    const fetchInit: RequestInit = { method, headers };
    if (hasBody) {
      if (!Object.keys(headers).some((h) => h.toLowerCase() === 'content-type')) headers['Content-Type'] = 'application/json';
      fetchInit.body = JSON.stringify(options.data);
    }

    originalFetch(target, fetchInit)
      .then(async (res) => {
        const text = await res.text();
        let data: any = {};
        try { data = text ? JSON.parse(text) : {}; } catch { data = { message: text }; }
        if (fixtureSoldOut && res.ok && /^\/mp\/products\/\d+$/.test(u.pathname)) {
          applySoldOutFixture(data);
        }
        if (method === 'POST' && res.ok && /\/pay$/.test(u.pathname)) {
          pendingMockPrepay = data?.adapter === 'mock' && data?.order_no && Number.isInteger(data?.pay_amount)
            ? { order_no: String(data.order_no), amount_cents: Number(data.pay_amount) }
            : null;
        }
        const header: Record<string, string> = {};
        res.headers.forEach((value, key) => { header[key] = value; });
        options.success?.({ statusCode: res.status, data, header });
      })
      .catch((err) => options.fail?.({ errMsg: String(err) }));
  },
};

async function resolveFixtureSoldOutValueIds(id: string): Promise<string> {
  const res = await originalFetch(`/mp/products/${id}`);
  const data = await res.json();
  // FIXTURE_STOCKS 中首个库存为 0 的 SKU 索引为 2
  const sku = data.skus?.[2] || data.skus?.[0];
  return sku ? (sku.spec_value_ids || []).join(',') : '';
}

/**
 * 显式测试夹具：仅在预览适配层勾选「演示售罄夹具」时执行。
 * 用于在 08 未联通（库存恒为 null）的真实后端环境下，验证并截图 BR-MP-04 / M4 售罄 UI 逻辑。
 */
const FIXTURE_STOCKS = [12, 8, 0, 21, 2, 0];

function applySoldOutFixture(data: any) {
  const skus = data.skus || [];
  skus.forEach((sku: any, idx: number) => {
    const stock = FIXTURE_STOCKS[idx % FIXTURE_STOCKS.length];
    sku.available_stock = stock;
    sku.sold_out = stock === 0;
    sku.sellable = stock > 0;
  });
  data.inventory_connected = true;
  const total = skus.reduce((sum: number, s: any) => sum + (s.available_stock || 0), 0);
  data.stock_total = total;
  data.all_sold_out = total === 0;
  data.sold_out = data.all_sold_out;
  data.purchasable = skus.some((s: any) => s.sellable === true);
  for (const g of data.spec_groups || []) {
    for (const val of g.values || []) {
      const related = skus.filter((s: any) => s.spec_value_ids.indexOf(val.id) >= 0);
      val.sold_out = related.length ? related.every((s: any) => s.sold_out === true) : false;
    }
  }
}

(globalThis as any).wx = wxShim;

interface StackEntry {
  route: string;
  query: Record<string, string>;
  instance: Record<string, any>;
}

const stack: StackEntry[] = [];
const astCache = new Map<string, WNode[]>();

function getAst(route: string): WNode[] {
  if (!astCache.has(route)) astCache.set(route, parseWxml(findRawWxml(route)));
  return astCache.get(route)!;
}

function parsePageUrl(url: string): { route: string; query: Record<string, string> } {
  const clean = url.replace(/^\//, '');
  const [pathPart, qs = ''] = clean.split('?');
  const query: Record<string, string> = {};
  new URLSearchParams(qs).forEach((v, k) => {
    query[k] = v;
  });
  return { route: pathPart, query };
}

let renderQueued = false;
function scheduleRender() {
  if (renderQueued) return;
  renderQueued = true;
  queueMicrotask(() => {
    renderQueued = false;
    renderCurrent();
  });
}

function createPageInstance(route: string, query: Record<string, string>) {
  const bp = blueprints[route];
  const data = structuredClone(bp.data || {});
  const instance: Record<string, any> = { ...bp, data, options: query };
  instance.setData = (patch: Record<string, unknown>) => {
    Object.assign(instance.data, patch || {});
    scheduleRender();
  };
  return instance;
}

async function pushPage(route: string, query: Record<string, string>, replaceTop = false) {
  if (!blueprints[route]) return;
  if (replaceTop && stack.length) stack.pop();
  const instance = createPageInstance(route, query);
  stack.push({ route, query, instance });
  syncHashFromStack();
  if (typeof instance.onLoad === 'function') await instance.onLoad(query);
  renderCurrent();
  if (typeof instance.onShow === 'function') instance.onShow();
}

function openRoute(route: string, query: Record<string, string>, resetStack = true) {
  if (resetStack) {
    // 清理旧页面定时器
    for (const entry of stack) {
      if (typeof entry.instance.onUnload === 'function') {
        try { entry.instance.onUnload(); } catch { /* ignore */ }
      }
    }
    stack.length = 0;
  }
  void pushPage(route, query);
}

function renderCurrent() {
  const container = document.getElementById('mp-screen');
  if (!container || !stack.length) return;
  const top = stack[stack.length - 1];

  const active = document.activeElement as HTMLInputElement | null;
  let focusKey = '';
  let selStart: number | null = null;
  let selEnd: number | null = null;
  if (active && container.contains(active) && active.getAttribute('data-wx-key')) {
    focusKey = active.getAttribute('data-wx-key')!;
    selStart = active.selectionStart;
    selEnd = active.selectionEnd;
  }

  container.innerHTML = '';
  const frag = renderWxmlToFragment(getAst(top.route), top.instance.data, {
    page: top.instance,
    onRerender: renderCurrent,
    platform: { getPhoneAuthResult: getPhoneAuthResultForPreview, pickAvatar: pickAvatarForPreview },
  }, 'root');
  container.appendChild(frag);

  if (focusKey) {
    const next = container.querySelector(`[data-wx-key="${CSS.escape(focusKey)}"]`) as HTMLInputElement | null;
    if (next) {
      next.focus();
      if (selStart !== null && selEnd !== null) {
        try { next.setSelectionRange(selStart, selEnd); } catch { /* ignore */ }
      }
    }
  }
}

function syncHashFromStack() {
  const top = stack[stack.length - 1];
  if (!top) return;
  const qs = new URLSearchParams(top.query).toString();
  lastWrittenHash = `#/${top.route}${qs ? `?${qs}` : ''}`;
  history.replaceState(null, '', `${location.pathname}${location.search}${lastWrittenHash}`);
  updateActiveNavButton();
}

function updateActiveNavButton() {
  const top = stack[stack.length - 1];
  document.querySelectorAll('[data-preview-nav]').forEach((btn) => {
    const key = (btn as HTMLElement).dataset.previewNav;
    btn.classList.toggle('active', Boolean(top && key && top.route.includes(key)));
  });
  const userRouteToBtn: Record<string, string> = {
    'pages/login/index': 'nav-u-login',
    'pages/profile/setup': 'nav-u-setup',
    'pages/mine/index': 'nav-u-mine',
    'pages/points/ledger': 'nav-u-points',
    'pages/balance/ledger': 'nav-u-balance',
  };
  for (const [routeKey, btnId] of Object.entries(userRouteToBtn)) {
    document.getElementById(btnId)?.classList.toggle('active', top?.route === routeKey);
  }
}

function updateFaultBadge() {
  const el = document.getElementById('fault-badge');
  if (!el) return;
  const labels: Record<FaultMode, string> = {
    none: '网络正常（直连真实 /mp/*）',
    next_fail: '下次请求将被预览层注入失败',
    page2_fail: '第 2 页分页请求注入失败',
    detail_fail: '商品详情请求注入失败',
    offline: '离线模式：所有 /mp 请求失败',
    me_fail: '/mp/me 请求注入失败',
    ledger_p2_fail: '流水第 2 页加载失败',
    orders_fail: '订单列表 /mp/orders 请求注入失败',
    order_detail_fail: '订单详情 /mp/orders/{id} 请求注入失败',
    dist_center_fail: '/mp/distribution/center 请求注入失败',
    dist_team_fail: '/mp/distribution/team 请求注入失败',
    dist_commissions_fail: '/mp/distribution/commissions 首页请求注入失败',
    dist_commissions_p2_fail: '/mp/distribution/commissions 第 2 页注入失败',
    dist_withdrawals_fail: '/mp/distribution/withdrawals GET 请求注入失败',
    dist_share_fail: '/mp/distribution/share 请求注入失败',
    member_center_fail: '/api/member/center 会员中心加载注入失败',
    coupon_center_fail: '/api/coupons/center 领券中心加载注入失败',
    community_list_fail: '/api/community/topics 社区列表加载注入失败',
    exchange_goods_fail: '/api/points/goods 积分商城加载注入失败',
    cart_load_fail: '购物车 /mp/cart GET 请求注入失败',
    cart_qty_fail: '购物车改量 PATCH 请求注入失败（测试回滚）',
    cart_remove_fail: '购物车删除 POST remove 请求注入失败（测试恢复）',
    cart_merge_fail: '购物车合并 /mp/cart/merge 注入失败（测试保留暂存）',
    cart_add_fail: '购物车加购 POST items 注入失败',
    cart_select_fail: '购物车勾选接口注入失败',
    cart_clear_fail: '购物车一键清理注入失败',
  };
  el.textContent = labels[faultMode];
  el.className = faultMode === 'none' ? 'badge ok' : 'badge warn';
}

async function resolveDefaultSkuPair(): Promise<{ id: string; skuId: string }> {
  const listRes = await originalFetch('/mp/products?sort=comprehensive&page=1&page_size=50');
  const listData = await listRes.json().catch(() => ({ items: [] }));
  const candidates = (listData.items || []).filter((p: any) => p.inventory_connected && (p.stock_total ?? 0) > 0);
  for (const item of candidates.slice(0, 12)) {
    const res = await originalFetch(`/mp/products/${item.id}`);
    const data = await res.json().catch(() => ({}));
    const sku = (data.skus || []).find((s: any) => s.available_stock > 0);
    if (sku) return { id: String(item.id), skuId: String(sku.id) };
  }
  const id = await resolveDefaultProductId();
  const res = await originalFetch(`/mp/products/${id}`);
  const data = await res.json();
  const sku = (data.skus || []).find((s: any) => s.available_stock !== 0) || data.skus?.[0];
  return { id: String(id), skuId: String(sku?.id || '') };
}

async function resolveLatestOrderId(): Promise<string> {
  const token = safeStorageGet('hope.mp.token');
  if (!token) return '';
  const res = await originalFetch('/mp/orders?page=1&page_size=1', { headers: { Authorization: `Bearer ${token}` } });
  const data = await res.json().catch(() => ({}));
  return String(data.items?.[0]?.id || '');
}

async function resolveLatestExchangeNo(): Promise<string> {
  const token = safeStorageGet('hope.mp.token');
  if (!token) return '';
  const res = await originalFetch('/api/points/exchanges?page=1&page_size=1', { headers: { Authorization: `Bearer ${token}` } });
  const data = await res.json().catch(() => ({}));
  return String(data.items?.[0]?.exchange_no || '');
}

async function resolveApprovedTopicId(): Promise<string> {
  const token = safeStorageGet('hope.mp.token');
  const res = await originalFetch('/api/community/topics?page=1&page_size=1', { headers: token ? { Authorization: `Bearer ${token}` } : {} });
  const data = await res.json().catch(() => ({}));
  return String(data.items?.[0]?.id || '');
}

async function parseInitialDeepLink() {
  const raw = (location.hash || '').replace(/^#/, '');
  if (!raw) {
    openRoute(ROUTES.category, {});
    return;
  }
  const [head, qs = ''] = raw.split('?');
  const query: Record<string, string> = {};
  new URLSearchParams(qs).forEach((v, k) => {
    query[k] = v;
  });
  const uRoutes: Record<string, string> = { u1: ROUTES.login, u2: ROUTES.setup, u3: ROUTES.mine, u4: ROUTES.points, u5: ROUTES.balance };
  const cartRoutes: Record<string, string> = { cart: ROUTES.cart, c1: ROUTES.cart, cart1: ROUTES.cart, cart2: ROUTES.cart };
  const decRoutes: Record<string, string> = {
    dec1: ROUTES.home,
    dec2: ROUTES.shop,
    dec3: ROUTES.terms,
    dec4: ROUTES.login,
    dec5: ROUTES.home,
    dec6: ROUTES.home,
    dec_home: ROUTES.home,
    home: ROUTES.home,
    dec_shop: ROUTES.shop,
    shop: ROUTES.shop,
    dec_terms: ROUTES.terms,
    terms: ROUTES.terms,
  };
  const shortKey = head.replace(/^\//, '').toLowerCase();
  if (cartRoutes[shortKey]) {
    openRoute(cartRoutes[shortKey], query);
  } else if (decRoutes[shortKey]) {
    openRoute(decRoutes[shortKey], query);
  } else if (uRoutes[shortKey]) {
    openRoute(uRoutes[shortKey], query);
  } else if (head === 'm1' || head === '/m1') {
    openRoute(ROUTES.category, query);
  } else if (head === 'm2' || head === '/m2') {
    openRoute(ROUTES.list, query);
  } else if (head === 'm3' || head === 'm4' || head === '/m3' || head === '/m4') {
    if (query.fixture === 'soldout') fixtureSoldOut = true;
    const id = query.id || (await resolveDefaultProductId());
    if (head.toLowerCase().includes('m4')) {
      query.sheet = '1';
      if (fixtureSoldOut && !query.valueIds) {
        query.valueIds = await resolveFixtureSoldOutValueIds(id);
      }
    }
    delete query.fixture;
    openRoute(ROUTES.detail, { ...query, id });
  } else if (['d1', 'd2', 'd3', 'd4', 'd5', 'd6', 'dist1', 'dist2', 'dist3', 'dist4', 'dist5', 'dist6'].includes(shortKey)) {
    const dMap: Record<string, string> = {
      '1': ROUTES.distCenter,
      '2': ROUTES.distTeam,
      '3': ROUTES.distCommissions,
      '4': ROUTES.distWithdrawApply,
      '5': ROUTES.distWithdrawals,
      '6': ROUTES.distShare,
    };
    const num = shortKey.replace(/^dist/, '').replace(/^d/, '');
    openRoute(dMap[num] || ROUTES.distCenter, query);
  } else if (['o1', 'o2', 'o3', 'o4', 'o5', 'o6', 'o7', 'o8'].includes(shortKey)) {
    const oMap: Record<string, string> = {
      o1: ROUTES.confirmOrder,
      o2: ROUTES.payResult,
      o3: ROUTES.orderList,
      o4: ROUTES.orderDetail,
      o5: ROUTES.orderCancel,
      o6: ROUTES.asApply,
      o7: ROUTES.asProgress,
      o8: ROUTES.addressList,
    };
    const target = oMap[shortKey];
    if ((target === ROUTES.confirmOrder) && !query.sku_id) {
      const pair = await resolveDefaultSkuPair();
      query.id = query.id || pair.id;
      query.sku_id = pair.skuId;
    } else if (([ROUTES.payResult, ROUTES.orderDetail, ROUTES.orderCancel, ROUTES.asApply] as string[]).includes(target) && !query.id) {
      const latest = await resolveLatestOrderId();
      if (latest) query.id = latest;
    }
    openRoute(target, query);
  } else if (['mk1', 'mk2', 'mk3', 'mk4', 'mk5', 'mk6', 'mk7', 'mk8', 'mk9', 'mk10', 'mk11'].includes(shortKey)) {
    const mkMap: Record<string, string> = {
      mk1: ROUTES.memberCenter, mk2: ROUTES.pointsMall, mk3: ROUTES.exchangeRecords, mk4: ROUTES.exchangeResult,
      mk5: ROUTES.couponCenter, mk6: ROUTES.myCoupons, mk7: ROUTES.home, mk8: ROUTES.communityHome,
      mk9: ROUTES.communityDetail, mk10: ROUTES.communityEdit, mk11: ROUTES.communityDetail,
    };
    const target = mkMap[shortKey];
    if (target === ROUTES.exchangeResult && !query.exchange_no) query.exchange_no = await resolveLatestExchangeNo();
    if ((target === ROUTES.communityDetail) && !query.id) query.id = await resolveApprovedTopicId();
    if (shortKey === 'mk11') query.comment = query.comment || '1';
    openRoute(target, query);
  } else {
    const routePath = head.replace(/^\//, '');
    openRoute(blueprints[routePath] ? routePath : ROUTES.category, query);
  }
}

const HOST_CSS = `
body { margin:0; background:#ececef; color:#1d1d1f; font-family:-apple-system,BlinkMacSystemFont,'PingFang SC',sans-serif; }
.mp-preview-wrap { display:flex; flex-direction:column; align-items:center; padding:20px 0 60px; }
.mp-toolbar { width:720px; background:#fff; border-radius:16px; padding:16px 20px; margin-bottom:24px; box-shadow:0 8px 30px rgba(0,0,0,.06); }
.mp-toolbar h1 { margin:0 0 6px; font-size:17px; }
.mp-toolbar p { margin:4px 0; font-size:12px; color:#6e6e73; line-height:1.6; }
.mp-btn-row { display:flex; flex-wrap:wrap; gap:8px; margin-top:12px; align-items:center; }
.mp-btn { height:32px; padding:0 12px; border-radius:99px; border:1px solid #d6d6dc; background:#fff; font-size:12px; cursor:pointer; }
.mp-btn.active, .mp-btn:hover { background:#0071e3; color:#fff; border-color:#0071e3; }
.mp-select { height:32px; border-radius:8px; border:1px solid #d6d6dc; font-size:12px; padding:0 8px; }
.badge { display:inline-block; padding:4px 10px; border-radius:99px; font-size:12px; margin-top:8px; }
.badge.ok { background:#e8f7ee; color:#1a7f45; }
.badge.warn { background:#fff5e6; color:#a05a00; }
.preview-phone { width:375px; height:812px; position:relative; overflow:hidden; background:#fff; border-radius:44px; box-shadow:0 0 0 10px #1c1c1e, 0 0 0 11px #3d3d40, 0 30px 60px -20px rgba(0,0,0,.4); }
#mp-screen { position:absolute; inset:0; overflow:hidden; transform:translateZ(0); }
#mp-screen > .page-root { height:100%; }
#mp-screen .msheet, #mp-screen .msheet-mask, #mp-screen .dec-terms-mask, #mp-screen .cart-alert-mask, #mp-screen .cart-alert { position:absolute; }
#mp-screen input { border:none; outline:none; background:transparent; font-family:inherit; padding:0; }
#mp-screen img { border-style:none; }
#mp-screen .md-rich img { max-width:100% !important; height:auto !important; border-radius:10px; display:block; margin:8px 0; }
#mp-toast { position:absolute; left:50%; bottom:96px; z-index:99; transform:translate(-50%,8px); background:rgba(29,29,31,.92); color:#fff; padding:9px 14px; border-radius:999px; font-size:12px; max-width:82%; white-space:nowrap; overflow:hidden; text-overflow:ellipsis; opacity:0; pointer-events:none; transition:.2s; }
.mp-cap { margin-top:14px; font-size:12px; color:#6e6e73; width:375px; line-height:1.6; text-align:center; }
`;

async function bootstrap() {
  const style = document.createElement('style');
  style.textContent = `${appWxss}\n${catWxss}\n${listWxss}\n${detailWxss}\n${loginWxss}\n${setupWxss}\n${mineWxss}\n${pointsLedgerWxss}\n${balanceLedgerWxss}\n${distCenterWxss}\n${distTeamWxss}\n${distCommissionsWxss}\n${distWithdrawApplyWxss}\n${distWithdrawalsWxss}\n${distShareWxss}\n${homeWxss}\n${shopWxss}\n${termsWxss}\n${cartWxss}\n${marketingWxss}\n${HOST_CSS}`;
  document.head.appendChild(style);

  document.getElementById('app')!.innerHTML = `
    <div class="mp-preview-wrap">
      <div class="mp-toolbar">
        <h1>微信小程序 · 375 WXML / WXSS 模拟预览</h1>
        <p>页面模板、样式与 TS 页面逻辑均直接加载 <b>miniprogram/src</b> 编译模块，数据来自 8080 端口真实 <b>/mp/*</b> 接口。</p>
        <p>说明：本预览用于浏览器渲染与交互自检，<b>不等同于微信开发者工具或真机验收</b>；05/08 未联通状态如实展示。</p>
        <div class="mp-btn-row">
          <button class="mp-btn" data-preview-nav="category" id="nav-m1">M1 分类页</button>
          <button class="mp-btn" data-preview-nav="list" id="nav-m2">M2 商品列表</button>
          <button class="mp-btn" id="nav-m3">M3 商品详情</button>
          <button class="mp-btn" id="nav-m4">M4 选规格弹层</button>
          <label style="font-size:12px;display:inline-flex;align-items:center;gap:4px"><input type="checkbox" id="fixture-soldout" /> 演示售罄夹具（仅预览层注入 08 库存数值）</label>
        </div>
        <div class="mp-btn-row">
          <span style="font-size:12px;font-weight:600;color:#1d1d1f">02 用户模块：</span>
          <button class="mp-btn" id="nav-u-login">U1 登录</button>
          <button class="mp-btn" id="nav-u-setup">U2 完善资料</button>
          <button class="mp-btn" id="nav-u-mine">U3 个人中心</button>
          <button class="mp-btn" id="nav-u-points">U4 积分明细</button>
          <button class="mp-btn" id="nav-u-balance">U5 余额明细</button>
          <button class="mp-btn" id="clear-mp-session-btn" style="color:#c8102e">清除 C 端登录态</button>
          <span id="mp-token-badge" class="badge warn" style="margin-top:0">C 端未登录</span>
        </div>
        <div class="mp-btn-row">
          <span style="font-size:12px;color:#6e6e73">模拟微信参数（WECHAT_ADAPTER=mock）：</span>
          <label style="font-size:12px;display:inline-flex;align-items:center;gap:4px">openid <input id="mock-openid" class="mp-select" style="width:150px" value="preview_openid_default" /></label>
          <label style="font-size:12px;display:inline-flex;align-items:center;gap:4px">手机号 <input id="mock-phone" class="mp-select" style="width:125px" value="13800006621" /></label>
          <select id="mock-phone-mode" class="mp-select">
            <option value="ok">手机号授权正常返回 code</option>
            <option value="cancel">用户取消/拒绝手机号弹窗</option>
            <option value="deny_code">手机号 code 被拒（PHONE_AUTH_FAILED）</option>
            <option value="decrypt_fail">手机号解密失败（PHONE_AUTH_FAILED）</option>
          </select>
        </div>
        <div class="mp-btn-row">
          <span style="font-size:12px;color:#6e6e73">异常注入（测四态/重试）：</span>
          <select id="fault-select" class="mp-select">
            <option value="none">无（正常请求真实接口）</option>
            <option value="next_fail">下一次请求失败</option>
            <option value="page2_fail">第 2 页分页失败</option>
            <option value="detail_fail">详情请求失败</option>
            <option value="offline">离线（全部请求失败）</option>
            <option value="me_fail">个人中心 /mp/me 请求失败</option>
            <option value="ledger_p2_fail">流水第 2 页加载失败</option>
            <option value="orders_fail">订单列表 /mp/orders 请求失败</option>
            <option value="order_detail_fail">订单详情 /mp/orders/{id} 请求失败</option>
            <option value="dist_center_fail">04 分销中心加载失败</option>
            <option value="dist_team_fail">04 团队页加载失败</option>
            <option value="dist_commissions_fail">04 佣金明细首页加载失败</option>
            <option value="dist_commissions_p2_fail">04 佣金明细第 2 页加载失败</option>
            <option value="dist_withdrawals_fail">04 提现记录加载失败</option>
            <option value="dist_share_fail">04 推广分享参数加载失败</option>
            <option value="member_center_fail">10 会员中心 /api/member/center 加载失败</option>
            <option value="coupon_center_fail">10 领券中心 /api/coupons/center 加载失败</option>
            <option value="community_list_fail">10 社区列表 /api/community/topics 加载失败</option>
            <option value="exchange_goods_fail">10 积分商城 /api/points/goods 加载失败</option>
            <option value="cart_load_fail">11 购物车列表 GET 失败</option>
            <option value="cart_qty_fail">11 购物车改量失败（测回滚）</option>
            <option value="cart_remove_fail">11 购物车删除失败（测恢复）</option>
            <option value="cart_merge_fail">11 购物车合并失败（测重试保留）</option>
            <option value="cart_add_fail">11 商品加购失败</option>
            <option value="cart_select_fail">11 购物车勾选失败</option>
            <option value="cart_clear_fail">11 购物车一键清理失败</option>
          </select>
          <span id="fault-badge" class="badge ok" style="margin-top:0">网络正常（直连真实 /mp/*）</span>
          <span id="backend-badge" class="badge ok" style="margin-top:0">连接后端中…</span>
        </div>
        <div class="mp-btn-row">
          <span style="font-size:12px;font-weight:600;color:#1d1d1f">06 店铺装修（真实接口 · 已发布快照）：</span>
          <button class="mp-btn" id="nav-dec-home" data-preview-nav="pages/index/index">首页微页面（#dec1）</button>
          <button class="mp-btn" id="nav-dec-shop" data-preview-nav="pages/shop/index">店铺信息（#dec2）</button>
          <button class="mp-btn" id="nav-dec-terms" data-preview-nav="pages/terms/index">条款与隐私（#dec3）</button>
          <button class="mp-btn" id="nav-dec-terms-privacy">隐私政策帧</button>
        </div>
        <div class="mp-btn-row">
          <span style="font-size:12px;font-weight:600;color:#1d1d1f">04 分销（真实接口 · 分享 mock 适配）：</span>
          <button class="mp-btn" id="nav-d1">D1 分销中心</button>
          <button class="mp-btn" id="nav-d2">D2 我的团队</button>
          <button class="mp-btn" id="nav-d3">D3 佣金明细</button>
          <button class="mp-btn" id="nav-d4">D4 提现申请</button>
          <button class="mp-btn" id="nav-d5">D5 提现记录</button>
          <button class="mp-btn" id="nav-d6">D6 分享商品</button>
        </div>
        <div class="mp-btn-row">
          <span style="font-size:12px;font-weight:600;color:#1d1d1f">03 订单 / 11 购物车（mock 支付）：</span>
          <button class="mp-btn" id="nav-cart" data-preview-nav="pages/cart/index">11 购物车（#cart）</button>
          <button class="mp-btn" id="nav-o1">O1 确认订单</button>
          <button class="mp-btn" id="nav-o3">O3 订单列表</button>
          <button class="mp-btn" id="nav-o8">O8 地址簿</button>
          <label style="font-size:12px;display:inline-flex;align-items:center;gap:4px">模拟支付弹窗结果
            <select id="mock-pay-mode" class="mp-select">
              <option value="success">用户确认支付（触发签名 mock 回调）</option>
              <option value="cancel">用户取消支付</option>
              <option value="fail">支付调起失败</option>
            </select>
          </label>
        </div>
        <div class="mp-btn-row">
          <span style="font-size:12px;font-weight:600;color:#1d1d1f">10 营销（真实 /api/*）：</span>
          <button class="mp-btn" data-mk-link="mk1">MK1 会员中心</button>
          <button class="mp-btn" data-mk-link="mk2">MK2 积分商城</button>
          <button class="mp-btn" data-mk-link="mk3">MK3 兑换记录</button>
          <button class="mp-btn" data-mk-link="mk4">MK4 兑换成功</button>
          <button class="mp-btn" data-mk-link="mk5">MK5 领券中心</button>
          <button class="mp-btn" data-mk-link="mk6">MK6 我的券</button>
          <button class="mp-btn" data-mk-link="mk7">MK7 首页弹窗</button>
          <button class="mp-btn" data-mk-link="mk8">MK8 社区首页</button>
          <button class="mp-btn" data-mk-link="mk9">MK9 主题详情</button>
          <button class="mp-btn" data-mk-link="mk10">MK10 发主题</button>
          <button class="mp-btn" data-mk-link="mk11">MK11 评论输入</button>
        </div>
      </div>
      <div class="preview-phone" id="preview-phone">
        <div id="mp-screen"></div>
        <div id="mp-toast"></div>
      </div>
      <div class="mp-cap">深链：#dec1–#dec6（06 首页装修 / 店铺信息 / 条款页 / 首次登录 / 版本更新弹窗态 / 导航主题态，避免与 01 #m1–#m4 冲突） · #m1–#m4（01 商品） · #u1–#u5（02 用户） · #o1–#o8（03 订单） · #d1–#d6（04 分销） · #/pages/... 完整路由</div>
    </div>
  `;

  originalFetch('/healthz')
    .then((r) => r.json())
    .then(() => {
      const el = document.getElementById('backend-badge');
      if (el) { el.textContent = '后端 /healthz 正常（8080）'; el.className = 'badge ok'; }
    })
    .catch(() => {
      const el = document.getElementById('backend-badge');
      if (el) { el.textContent = '后端未启动（8080 连接失败）'; el.className = 'badge warn'; }
    });

  importingRoute = ROUTES.category;
  await import('../src/pages/category/index');
  importingRoute = ROUTES.cart;
  await import('../src/pages/cart/index');
  importingRoute = ROUTES.list;
  await import('../src/pages/product/list');
  importingRoute = ROUTES.detail;
  await import('../src/pages/product/detail');
  importingRoute = ROUTES.login;
  await import('../src/pages/login/index');
  importingRoute = ROUTES.mine;
  await import('../src/pages/mine/index');
  importingRoute = ROUTES.setup;
  await import('../src/pages/profile/setup');
  importingRoute = ROUTES.points;
  await import('../src/pages/points/ledger');
  importingRoute = ROUTES.balance;
  await import('../src/pages/balance/ledger');
  importingRoute = ROUTES.confirmOrder;
  await import('../src/pages/order/confirm');
  importingRoute = ROUTES.payResult;
  await import('../src/pages/order/pay-result');
  importingRoute = ROUTES.orderList;
  await import('../src/pages/order/list');
  importingRoute = ROUTES.orderDetail;
  await import('../src/pages/order/detail');
  importingRoute = ROUTES.orderCancel;
  await import('../src/pages/order/cancel');
  importingRoute = ROUTES.asApply;
  await import('../src/pages/after-sale/apply');
  importingRoute = ROUTES.asProgress;
  await import('../src/pages/after-sale/progress');
  importingRoute = ROUTES.addressList;
  await import('../src/pages/address/list');
  importingRoute = ROUTES.distCenter;
  await import('../src/pages/distribution/center');
  importingRoute = ROUTES.distTeam;
  await import('../src/pages/distribution/team');
  importingRoute = ROUTES.distCommissions;
  await import('../src/pages/distribution/commissions');
  importingRoute = ROUTES.distWithdrawApply;
  await import('../src/pages/distribution/withdraw-apply');
  importingRoute = ROUTES.distWithdrawals;
  await import('../src/pages/distribution/withdrawals');
  importingRoute = ROUTES.distShare;
  await import('../src/pages/distribution/share');
  importingRoute = ROUTES.home;
  await import('../src/pages/index/index');
  importingRoute = ROUTES.shop;
  await import('../src/pages/shop/index');
  importingRoute = ROUTES.terms;
  await import('../src/pages/terms/index');
  importingRoute = ROUTES.memberCenter;
  await import('../src/pages/member/center');
  importingRoute = ROUTES.growthLedger;
  await import('../src/pages/member/growth');
  importingRoute = ROUTES.pointsMall;
  await import('../src/pages/points/mall');
  importingRoute = ROUTES.exchangeRecords;
  await import('../src/pages/points/exchanges');
  importingRoute = ROUTES.exchangeResult;
  await import('../src/pages/points/exchange-result');
  importingRoute = ROUTES.couponCenter;
  await import('../src/pages/coupons/center');
  importingRoute = ROUTES.myCoupons;
  await import('../src/pages/coupons/mine');
  importingRoute = ROUTES.communityHome;
  await import('../src/pages/community/index');
  importingRoute = ROUTES.communityDetail;
  await import('../src/pages/community/detail');
  importingRoute = ROUTES.communityEdit;
  await import('../src/pages/community/edit');

  document.getElementById('nav-m1')?.addEventListener('click', () => {
    fixtureSoldOut = false;
    (document.getElementById('fixture-soldout') as HTMLInputElement).checked = false;
    openRoute(ROUTES.category, {});
  });
  document.getElementById('nav-m2')?.addEventListener('click', () => {
    openRoute(ROUTES.list, {});
  });
  document.getElementById('nav-m3')?.addEventListener('click', async () => {
    const id = await resolveDefaultProductId();
    openRoute(ROUTES.detail, { id });
  });
  document.getElementById('nav-m4')?.addEventListener('click', async () => {
    const id = await resolveDefaultProductId();
    openRoute(ROUTES.detail, { id, sheet: '1' });
  });
  document.getElementById('fixture-soldout')?.addEventListener('change', async (e) => {
    fixtureSoldOut = (e.target as HTMLInputElement).checked;
    const top = stack[stack.length - 1];
    const id = top?.query.id || (await resolveDefaultProductId());
    if (fixtureSoldOut) {
      const valueIds = await resolveFixtureSoldOutValueIds(id);
      openRoute(ROUTES.detail, { id, sheet: '1', valueIds });
    } else if (top) {
      openRoute(top.route, { id: top.query.id || id });
    }
  });
  document.getElementById('nav-u-login')?.addEventListener('click', () => openRoute(ROUTES.login, {}));
  document.getElementById('nav-u-setup')?.addEventListener('click', () => openRoute(ROUTES.setup, {}));
  document.getElementById('nav-u-mine')?.addEventListener('click', () => openRoute(ROUTES.mine, {}));
  document.getElementById('nav-u-points')?.addEventListener('click', () => openRoute(ROUTES.points, {}));
  document.getElementById('nav-u-balance')?.addEventListener('click', () => openRoute(ROUTES.balance, {}));
  document.getElementById('nav-cart')?.addEventListener('click', () => openRoute(ROUTES.cart, {}));
  document.getElementById('nav-o1')?.addEventListener('click', async () => {
    const pair = await resolveDefaultSkuPair();
    openRoute(ROUTES.confirmOrder, { id: pair.id, sku_id: pair.skuId });
  });
  document.getElementById('nav-o3')?.addEventListener('click', () => openRoute(ROUTES.orderList, {}));
  document.getElementById('nav-o8')?.addEventListener('click', () => openRoute(ROUTES.addressList, {}));
  document.getElementById('nav-d1')?.addEventListener('click', () => openRoute(ROUTES.distCenter, {}));
  document.getElementById('nav-d2')?.addEventListener('click', () => openRoute(ROUTES.distTeam, {}));
  document.getElementById('nav-d3')?.addEventListener('click', () => openRoute(ROUTES.distCommissions, {}));
  document.getElementById('nav-d4')?.addEventListener('click', () => openRoute(ROUTES.distWithdrawApply, {}));
  document.getElementById('nav-d5')?.addEventListener('click', () => openRoute(ROUTES.distWithdrawals, {}));
  document.getElementById('nav-d6')?.addEventListener('click', () => openRoute(ROUTES.distShare, {}));
  document.getElementById('nav-dec-home')?.addEventListener('click', () => openRoute(ROUTES.home, {}));
  document.getElementById('nav-dec-shop')?.addEventListener('click', () => openRoute(ROUTES.shop, {}));
  document.getElementById('nav-dec-terms')?.addEventListener('click', () => openRoute(ROUTES.terms, {}));
  document.getElementById('nav-dec-terms-privacy')?.addEventListener('click', () => openRoute(ROUTES.terms, { doc_type: 'privacy' }));
  document.getElementById('clear-mp-session-btn')?.addEventListener('click', () => {
    try {
      window.localStorage.removeItem('hope.mp.token');
      window.localStorage.removeItem('hope.mp.expires_at');
      window.localStorage.removeItem('hope.mp.user');
    } catch { /* ignore */ }
    updateTokenBadge();
  });
  updateTokenBadge();

  document.querySelectorAll('[data-mk-link]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const key = (btn as HTMLElement).dataset.mkLink || 'mk1';
      if (location.hash.replace(/^#/, '') === key) void parseInitialDeepLink();
      else location.hash = key;
    });
  });

  document.getElementById('fault-select')?.addEventListener('change', (e) => {
    faultMode = (e.target as HTMLSelectElement).value as typeof faultMode;
    updateFaultBadge();
  });

  window.addEventListener('hashchange', () => {
    if (location.hash === lastWrittenHash) return;
    void parseInitialDeepLink();
  });

  // 模拟小程序从后台回到前台：页面可见性恢复时触发栈顶页面 onShow（仅预览壳行为）。
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState !== 'visible') return;
    const top = stack[stack.length - 1]?.instance;
    if (top && typeof top.onShow === 'function') top.onShow();
  });

  await parseInitialDeepLink();
}

void bootstrap();
