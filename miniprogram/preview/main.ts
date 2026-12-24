import appWxss from '../src/app.wxss?raw';
import catWxss from '../src/pages/category/index.wxss?raw';
import listWxss from '../src/pages/product/list.wxss?raw';
import detailWxss from '../src/pages/product/detail.wxss?raw';
import { parseWxml, renderWxmlToFragment, type WNode } from './wxml';

const ROUTES = {
  category: 'pages/category/index',
  list: 'pages/product/list',
  detail: 'pages/product/detail',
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
let faultMode: 'none' | 'next_fail' | 'page2_fail' | 'detail_fail' | 'offline' = 'none';
let fixtureSoldOut = false;
let lastWrittenHash = '';

const originalFetch = window.fetch.bind(window);

async function resolveDefaultProductId(): Promise<string> {
  const res = await originalFetch('/mp/products?keyword=' + encodeURIComponent('云感圆领针织衫') + '&page=1&page_size=1');
  const data = await res.json();
  if (data.items?.[0]?.id) return String(data.items[0].id);
  const fallback = await originalFetch('/mp/products?sort=comprehensive&page=1&page_size=1');
  const fb = await fallback.json();
  return String(fb.items?.[0]?.id || '');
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
  request(options: {
    url: string;
    method?: string;
    data?: Record<string, string | number | undefined>;
    success?: (res: { statusCode: number; data: unknown }) => void;
    fail?: (err: { errMsg: string }) => void;
  }) {
    const u = new URL(options.url);
    const params = new URLSearchParams(u.search);
    for (const [k, v] of Object.entries(options.data || {})) {
      if (v !== undefined && v !== null && v !== '') params.set(k, String(v));
    }
    const target = `${u.pathname}${params.toString() ? `?${params.toString()}` : ''}`;

    const shouldFail =
      faultMode === 'offline' ||
      (faultMode === 'next_fail' && (faultMode = 'none', true)) ||
      (faultMode === 'page2_fail' && params.get('page') === '2') ||
      (faultMode === 'detail_fail' && u.pathname.startsWith('/mp/products/'));

    if (shouldFail) {
      setTimeout(() => {
        options.fail?.({ errMsg: 'request:fail preview-injected-network-error' });
        updateFaultBadge();
      }, 80);
      return;
    }

    originalFetch(target)
      .then(async (res) => {
        const data = await res.json();
        if (fixtureSoldOut && res.ok && /^\/mp\/products\/\d+$/.test(u.pathname)) {
          applySoldOutFixture(data);
        }
        options.success?.({ statusCode: res.status, data });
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
  const frag = renderWxmlToFragment(getAst(top.route), top.instance.data, { page: top.instance, onRerender: renderCurrent }, 'root');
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
}

function updateFaultBadge() {
  const el = document.getElementById('fault-badge');
  if (!el) return;
  const labels: Record<typeof faultMode, string> = {
    none: '网络正常（直连真实 /mp/*）',
    next_fail: '下次请求将被预览层注入失败',
    page2_fail: '第 2 页分页请求注入失败',
    detail_fail: '商品详情请求注入失败',
    offline: '离线模式：所有 /mp 请求失败',
  };
  el.textContent = labels[faultMode];
  el.className = faultMode === 'none' ? 'badge ok' : 'badge warn';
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
  if (head === 'm1' || head === '/m1') {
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
#mp-screen { position:absolute; inset:0; overflow:hidden; }
#mp-screen > .page-root { height:100%; }
#mp-screen .msheet, #mp-screen .msheet-mask { position:absolute; }
#mp-screen input { border:none; outline:none; background:transparent; font-family:inherit; padding:0; }
#mp-screen img { border-style:none; }
#mp-screen .md-rich img { max-width:100% !important; height:auto !important; border-radius:10px; display:block; margin:8px 0; }
#mp-toast { position:absolute; left:50%; bottom:96px; z-index:99; transform:translate(-50%,8px); background:rgba(29,29,31,.92); color:#fff; padding:9px 14px; border-radius:999px; font-size:12px; max-width:82%; white-space:nowrap; overflow:hidden; text-overflow:ellipsis; opacity:0; pointer-events:none; transition:.2s; }
.mp-cap { margin-top:14px; font-size:12px; color:#6e6e73; width:375px; line-height:1.6; text-align:center; }
`;

async function bootstrap() {
  const style = document.createElement('style');
  style.textContent = `${appWxss}\n${catWxss}\n${listWxss}\n${detailWxss}\n${HOST_CSS}`;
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
          <span style="font-size:12px;color:#6e6e73">异常注入（测四态/重试）：</span>
          <select id="fault-select" class="mp-select">
            <option value="none">无（正常请求真实接口）</option>
            <option value="next_fail">下一次请求失败</option>
            <option value="page2_fail">第 2 页分页失败</option>
            <option value="detail_fail">详情请求失败</option>
            <option value="offline">离线（全部请求失败）</option>
          </select>
          <span id="fault-badge" class="badge ok" style="margin-top:0">网络正常（直连真实 /mp/*）</span>
          <span id="backend-badge" class="badge ok" style="margin-top:0">连接后端中…</span>
        </div>
      </div>
      <div class="preview-phone" id="preview-phone">
        <div id="mp-screen"></div>
        <div id="mp-toast"></div>
      </div>
      <div class="mp-cap">深链：#m1 · #m2 · #m3 · #m4 · #/pages/product/detail?id=1&amp;sheet=1</div>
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
  importingRoute = ROUTES.list;
  await import('../src/pages/product/list');
  importingRoute = ROUTES.detail;
  await import('../src/pages/product/detail');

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
  document.getElementById('fault-select')?.addEventListener('change', (e) => {
    faultMode = (e.target as HTMLSelectElement).value as typeof faultMode;
    updateFaultBadge();
  });

  window.addEventListener('hashchange', () => {
    if (location.hash === lastWrittenHash) return;
    void parseInitialDeepLink();
  });

  await parseInitialDeepLink();
}

void bootstrap();
