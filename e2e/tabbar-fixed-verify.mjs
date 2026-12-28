/**
 * 六主页面统一常驻固定底栏：同源 /api/nav、默认四项回落、fixed 贴底与安全区留白、
 * 高亮与购物车角标、详情/流程页无导航，以及后台 1440 装修预览与小程序一致。
 */

export async function runFixedTabBarE2e(ctx) {
  const {
    browser,
    API,
    ADMIN,
    MP_PREVIEW,
    pass,
    assert,
    auditVisual,
    shootAdmin,
    shootPhone,
    uiLoginOnCurrentPage,
    createStockedPublishedProduct,
    ADMIN_PHONE,
    ADMIN_PASSWORD,
  } = ctx;

  let adminToken = '';
  async function adminLogin() {
    const res = await fetch(`${API}/admin/auth/login`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ phone: ADMIN_PHONE, password: ADMIN_PASSWORD }),
    });
    const body = await res.json().catch(() => ({}));
    assert(res.status === 200 && body.token, `底栏 e2e 超管登录失败：${res.status}`);
    adminToken = body.token;
  }

  async function adminApi(pathname, method = 'GET', body) {
    if (!adminToken) await adminLogin();
    const send = () => fetch(`${API}${pathname}`, {
      method,
      headers: { 'content-type': 'application/json', authorization: `Bearer ${adminToken}` },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    let res = await send();
    if (res.status === 401) { adminToken = ''; await adminLogin(); res = await send(); }
    return { status: res.status, body: await res.json().catch(() => ({})) };
  }

  async function mpApi(method, pathname, body, token = '') {
    const res = await fetch(`${API}${pathname}`, {
      method,
      headers: { 'content-type': 'application/json', ...(token ? { authorization: `Bearer ${token}` } : {}) },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    return { status: res.status, body: await res.json().catch(() => ({})) };
  }

  const adminCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
  const adminPage = await adminCtx.newPage();
  const mpCtx = await browser.newContext({ viewport: { width: 900, height: 1050 } });
  const mp = await mpCtx.newPage();
  const pageErrors = [];
  adminPage.on('pageerror', (e) => pageErrors.push(`admin-fixed-mtab: ${e}`));
  mp.on('pageerror', (e) => pageErrors.push(`mp-fixed-mtab: ${e}`));

  async function openMp(hash, token = '') {
    await mp.goto(`${MP_PREVIEW}/#/pages/login/index`, { waitUntil: 'domcontentloaded' });
    await mp.evaluate((t) => {
      window.localStorage.clear();
      if (t) window.localStorage.setItem('hope.mp.token', t);
    }, token || '');
    await mp.goto('about:blank');
    const norm = hash.startsWith('#') ? hash : `#/${hash.replace(/^#/, '')}`;
    await mp.goto(`${MP_PREVIEW}/${norm}`, { waitUntil: 'networkidle' });
  }

  async function waitBarTexts(texts) {
    await mp.waitForSelector('[data-testid="shared-tabbar"]', { timeout: 15000 });
    await mp.waitForFunction(
      (want) => {
        const items = [...document.querySelectorAll('[data-testid="tabbar-item"]')];
        const got = items.map((el) => (el.lastElementChild?.textContent || '').trim());
        return got.length === want.length && got.every((t, i) => t === want[i]);
      },
      texts,
      { timeout: 12000 },
    );
  }

  async function assertBarFixedAndUnobscured(label, expectedActive) {
    const info = await mp.evaluate(() => {
      const screenEl = document.getElementById('mp-screen');
      document.querySelector('.preview-phone')?.scrollIntoView({ block: 'end' });
      const screen = screenEl.getBoundingClientRect();
      const bar = document.querySelector('[data-testid="shared-tabbar"]');
      if (!bar) return { missing: true };
      const cs = getComputedStyle(bar);
      const b = bar.getBoundingClientRect();
      const item = bar.querySelector('[data-testid="tabbar-item"]');
      const icon = bar.querySelector('.mtab-icon');
      const root = document.querySelector('#mp-screen .page-root.has-mtab');
      const rootCs = root ? getComputedStyle(root) : null;

      const scrollables = [...screenEl.querySelectorAll('*')].filter((el) => {
        const s = getComputedStyle(el);
        return el.scrollHeight > el.clientHeight + 4 && (s.overflowY === 'auto' || s.overflowY === 'scroll');
      });
      let maxScrollTopDelta = 0;
      for (const el of scrollables) {
        el.scrollTop = el.scrollHeight;
        maxScrollTopDelta = Math.max(maxScrollTopDelta, el.scrollTop);
      }
      window.scrollTo(0, document.documentElement.scrollHeight);

      const containers = [...screenEl.querySelectorAll('.page-body, .mcat, .cart-body, .m-cartbar')]
        .filter((el) => getComputedStyle(el).display !== 'none')
        .map((el) => el.getBoundingClientRect().bottom);
      const lastChildBottoms = scrollables
        .map((el) => el.lastElementChild?.getBoundingClientRect().bottom || 0)
        .filter((v) => v > 0);

      return {
        position: cs.position,
        height: cs.height,
        paddingTop: cs.paddingTop,
        paddingBottomRule: rootCs?.paddingBottom || '',
        fontSize: item ? getComputedStyle(item).fontSize : '',
        iconW: icon ? icon.getBoundingClientRect().width : 0,
        iconH: icon ? icon.getBoundingClientRect().height : 0,
        barTop: b.top,
        barBottom: b.bottom,
        barLeft: b.left,
        barRight: b.right,
        screenTop: screen.top,
        screenBottom: screen.bottom,
        screenLeft: screen.left,
        screenRight: screen.right,
        viewportH: window.innerHeight,
        overflowX: screenEl.scrollWidth > screenEl.clientWidth + 1 || bar.scrollWidth > bar.clientWidth + 1,
        maxScrollTopDelta,
        maxContainerBottom: containers.length ? Math.max(...containers) : 0,
        maxLastChildBottom: lastChildBottoms.length ? Math.max(...lastChildBottoms) : 0,
        hasSafeAreaRule: [...document.querySelectorAll('style')].some((st) => st.textContent?.includes('env(safe-area-inset-bottom')),
      };
    });

    assert(!info.missing && info.position === 'fixed', `${label} 底栏不是 position: fixed：${JSON.stringify(info)}`);
    assert(Math.abs(info.barBottom - info.screenBottom) <= 1, `${label} 底栏未贴手机画布底部：${JSON.stringify(info)}`);
    assert(info.barLeft >= info.screenLeft - 0.5 && info.barRight <= info.screenRight + 0.5, `${label} 底栏横向越界：${JSON.stringify(info)}`);
    assert(info.barTop >= info.screenTop - 0.5 && info.barBottom <= info.viewportH + 0.5, `${label} 滚动后底栏不在可见屏幕内：${JSON.stringify(info)}`);
    assert(info.height === '62px' && info.paddingTop === '7px' && info.fontSize === '9.5px' && Math.round(info.iconW) === 21 && Math.round(info.iconH) === 21, `${label} 底栏尺寸/字号阶梯异常：${JSON.stringify(info)}`);
    assert(!info.overflowX && info.hasSafeAreaRule, `${label} 出现横向溢出或缺安全区规则：${JSON.stringify(info)}`);
    assert(parseFloat(info.paddingBottomRule) >= 62, `${label} 内容区未预留与底栏等高底部留白：${JSON.stringify(info)}`);
    assert(info.maxContainerBottom === 0 || info.maxContainerBottom <= info.barTop + 1.5, `${label} 内容容器被固定底栏遮挡：${JSON.stringify(info)}`);
    assert(info.maxLastChildBottom === 0 || info.maxLastChildBottom <= info.barTop + 2, `${label} 滚动到底最后一行内容被底栏遮挡：${JSON.stringify(info)}`);

    if (expectedActive) {
      await mp.waitForFunction(
        (want) => {
          const act = [...document.querySelectorAll('[data-testid="tabbar-item"].is-active')].map((el) => el.getAttribute('data-nav-type'));
          return JSON.stringify(act) === JSON.stringify(want);
        },
        expectedActive,
        { timeout: 8000 },
      );
    }
    await auditVisual(mp, `fixed-mtab-${label}`, '#mp-screen');
    return info;
  }

  let originalNav = null;
  try {
    originalNav = (await adminApi('/admin/nav')).body;
    const pagesBody = (await adminApi('/admin/pages?page_size=100')).body;
    const homePage = (pagesBody.items || []).find((p) => p.is_home && p.status === 'published') || (pagesBody.items || []).find((p) => p.status === 'published');
    const cats = (await adminApi('/admin/categories')).body.items || [];
    const category = cats.find((c) => c.level === 2 && c.status === 1);
    const assets = (await adminApi('/admin/assets?status=active&page=1&size=10')).body.items || [];
    assert(homePage && category && assets.length > 0, '缺少已发布首页/二级分类/素材以构建底栏夹具');

    const items = [
      { text: '精选首页', link: { type: 'page', target_id: homePage.id }, icon_url: assets[0].url, icon_asset_id: assets[0].id },
      { text: '分类导航', link: { type: 'category', target_id: category.id }, icon_url: assets[1]?.url || assets[0].url, icon_asset_id: assets[1]?.id || assets[0].id },
      { text: '购物车', link: { type: 'cart', target_id: null }, icon_url: assets[2]?.url || assets[0].url, icon_asset_id: assets[2]?.id || assets[0].id },
      { text: '我的', link: { type: 'mine', target_id: null }, icon_url: assets[3]?.url || assets[0].url, icon_asset_id: assets[3]?.id || assets[0].id },
    ];
    await adminApi('/admin/nav', 'PUT', { items });
    const pubRes = await adminApi('/admin/nav/publish', 'POST', { items });
    assert(pubRes.status === 200, `发布底栏夹具失败：${JSON.stringify(pubRes.body)}`);
    const online = await mpApi('GET', '/api/nav');
    assert(online.status === 200 && online.body.fallback === false && online.body.items.length === 4, `/api/nav 未返回已发布四项：${JSON.stringify(online.body)}`);
    const expectedTexts = items.map((i) => i.text);

    const loginNow = Math.floor(Date.now() / 1000);
    const nonce = `${Date.now()}${Math.floor(1000 + Math.random() * 9000)}`;
    const mpLogin = await mpApi('POST', '/mp/auth/login', {
      code: `mock-login:${loginNow}:fixedmtab_${Date.now().toString(36)}:${nonce}`,
      phone_code: `mock-phone:${loginNow}:136${String(Math.floor(10000000 + Math.random() * 89999999))}:${nonce}`,
      agreed_terms: true,
      agreed_privacy: true,
    });
    assert(mpLogin.status === 200 && mpLogin.body.token, `MP 模拟登录失败：${mpLogin.status} ${JSON.stringify(mpLogin.body)}`);
    const token = mpLogin.body.token;

    // 制造非空购物车角标（使用新建库存商品加购 2 件）
    const stocked = typeof createStockedPublishedProduct === 'function' ? await createStockedPublishedProduct() : null;
    let skuId = (stocked?.mpDetail?.skus || []).find((s) => Number(s.available_stock ?? s.stock ?? 0) >= 2 && !s.sold_out)?.id || 0;
    if (!skuId) {
      const products = (await mpApi('GET', '/mp/products?sort=comprehensive&page=1&page_size=100')).body.items || [];
      for (const p of products) {
        const detail = (await mpApi('GET', `/mp/products/${p.id}`)).body;
        const sku = (detail.skus || []).find((s) => Number(s.available_stock ?? s.stock ?? 0) >= 2 && !s.sold_out);
        if (sku) { skuId = sku.id; break; }
      }
    }
    assert(skuId > 0, '找不到可加购 SKU 以验证六页购物车角标');
    const added = await mpApi('POST', '/mp/cart/items', { sku_id: skuId, qty: 2 }, token);
    assert(added.status === 200 || added.status === 201, `加购夹具失败：${added.status} ${JSON.stringify(added.body)}`);

    const sixPages = [
      { key: 'home', hash: '#/pages/index/index', active: ['page'], fbActive: ['page'] },
      { key: 'category', hash: '#/pages/category/index', active: ['category'], fbActive: ['category'] },
      { key: 'list', hash: `#/pages/product/list?category_id=${category.id}`, active: ['category'], fbActive: [] },
      { key: 'cart', hash: '#/pages/cart/index', active: ['cart'], fbActive: ['cart'] },
      { key: 'mine', hash: '#/pages/mine/index', active: ['mine'], fbActive: ['mine'] },
      { key: 'shop', hash: '#/pages/shop/index', active: [], fbActive: [] },
    ];

    const homeTexts = [];
    for (const p of sixPages) {
      await openMp(p.hash, token);
      await waitBarTexts(expectedTexts);
      await mp.waitForFunction(() => document.querySelector('[data-testid="cart-tab-badge"]')?.textContent?.trim() === '2', null, { timeout: 12000 });
      const info = await assertBarFixedAndUnobscured(p.key, p.active);
      const badgeCheck = await mp.evaluate(() => {
        const badge = document.querySelector('[data-testid="cart-tab-badge"]');
        const wrap = badge?.parentElement?.getBoundingClientRect();
        const b = badge?.getBoundingClientRect();
        const cartItem = badge?.closest('[data-testid="tabbar-item"]');
        return {
          onCart: cartItem?.getAttribute('data-nav-type') === 'cart',
          inWrap: !!(wrap && b && b.right >= wrap.left && b.left <= wrap.right && b.top >= wrap.top - 10 && b.bottom <= wrap.bottom + 2),
          iconSrcs: [...document.querySelectorAll('[data-testid="tabbar-item"] img')].map((el) => el.getAttribute('src')),
        };
      });
      assert(badgeCheck.onCart && badgeCheck.inWrap, `${p.key} 角标未挂在购物车项上：${JSON.stringify(badgeCheck)}`);
      assert(JSON.stringify(badgeCheck.iconSrcs) === JSON.stringify(online.body.items.map((it) => it.icon_url || '')), `${p.key} 图标与 /api/nav 不一致：${JSON.stringify(badgeCheck.iconSrcs)}`);
      homeTexts.push({ key: p.key, texts: expectedTexts, active: p.active });
      if (p.key === 'home' || p.key === 'shop') await shootPhone(mp, `fixed-mtab-${p.key}.png`);
      void info;
    }
    pass('六主页面（首页/分类/列表/购物车/我的/店铺）统一渲染 /api/nav 已发布导航，position: fixed 贴底带安全区且滚动到底可见、高亮与角标正确、无遮挡', `6/6 pages fixed; badge=2`);

    // 未发布/服务端 fallback：六页统一回落本地默认四项
    const defaultFour = ['首页', '分类', '购物车', '我的'];
    const fallbackRoute = async (route) => {
      if (route.request().url().includes('/api/nav')) {
        await route.fulfill({
          status: 200,
          contentType: 'application/json',
          body: JSON.stringify({
            items: [
              { text: '首页', link: { type: 'page', target_id: null } },
              { text: '分类', link: { type: 'category', target_id: null } },
              { text: '社区', link: { type: 'community', target_id: null } },
              { text: '我的', link: { type: 'mine', target_id: null } },
            ],
            fallback: true,
            hidden_count: 0,
            published_at: null,
          }),
        });
      } else await route.continue();
    };
    await mp.route('**/api/nav**', fallbackRoute);
    try {
      for (const p of sixPages) {
        await openMp(p.hash, token);
        await waitBarTexts(defaultFour);
        await assertBarFixedAndUnobscured(`fallback-${p.key}`, p.fbActive);
      }
    } finally {
      await mp.unroute('**/api/nav**', fallbackRoute);
    }
    pass('未发布/服务端 fallback=true 时六主页面一致回落默认四项（首页/分类/购物车/我的）且各自高亮正确、仍固定无遮挡');

    const failRoute = async (route) => {
      if (route.request().url().includes('/api/nav')) await route.abort('failed');
      else await route.continue();
    };
    await mp.route('**/api/nav**', failRoute);
    try {
      for (const p of sixPages) {
        await openMp(p.hash, token);
        await waitBarTexts(defaultFour);
        await assertBarFixedAndUnobscured(`fail-${p.key}`, p.fbActive);
      }
    } finally {
      await mp.unroute('**/api/nav**', failRoute);
    }
    pass('/api/nav 请求失败时六主页面一致回落默认四项且不白屏、底栏固定、字号与留白达标');

    // 详情保留加购操作条且无导航；登录、下单确认与订单列表均无共享底栏
    const productId = stocked?.id || skuId;
    await openMp(`#/pages/product/detail?id=${productId}`, token);
    await mp.waitForSelector('[data-testid="add-cart-btn"]', { timeout: 15000 });
    let counts = await mp.evaluate(() => ({
      shared: document.querySelectorAll('[data-testid="shared-tabbar"]').length,
      mtab: document.querySelectorAll('.mtab').length,
      actionBar: document.querySelectorAll('.mbar').length,
      buyNow: document.querySelectorAll('[data-testid="buy-now-btn"]').length,
    }));
    assert(counts.shared === 0 && counts.mtab === 0 && counts.actionBar === 1 && counts.buyNow === 1, `商品详情叠加了底部导航或缺少加购操作条：${JSON.stringify(counts)}`);
    for (const routeHash of ['#/pages/login/index', '#/pages/order/confirm', '#/pages/order/list']) {
      await openMp(routeHash, token);
      await mp.waitForTimeout(600);
      counts = await mp.evaluate(() => ({
        shared: document.querySelectorAll('[data-testid="shared-tabbar"]').length,
        mtab: document.querySelectorAll('.mtab').length,
      }));
      assert(counts.shared === 0 && counts.mtab === 0, `${routeHash} 流程页不应显示共享底栏：${JSON.stringify(counts)}`);
    }
    pass('商品详情仅保留原加购/立即购买操作条、不叠加导航；登录、下单确认、订单列表不显示共享底栏');

    // 后台 1440 装修预览：与小程序同源 /api/nav、同 .mtab 尺寸与固定贴底表现
    await adminPage.goto(`${ADMIN}/#/admin/decoration/preview?id=${homePage.id}`, { waitUntil: 'networkidle' });
    await adminPage.waitForSelector('[data-testid="login-page"], [data-testid="preview-page"]', { timeout: 15000 });
    if (await adminPage.locator('[data-testid="login-page"]').count()) {
      await uiLoginOnCurrentPage(adminPage, ADMIN_PHONE, ADMIN_PASSWORD);
      await adminPage.goto(`${ADMIN}/#/admin/decoration/preview?id=${homePage.id}`, { waitUntil: 'networkidle' });
    }
    await adminPage.waitForSelector('[data-testid="preview-tabbar"]', { timeout: 15000 });
    await adminPage.waitForFunction((want) => {
      const got = [...document.querySelectorAll('[data-testid="preview-tab-item"]')].map((el) => (el.lastElementChild?.textContent || '').trim());
      return JSON.stringify(got) === JSON.stringify(want);
    }, expectedTexts, { timeout: 10000 });

    const readAdminBar = () => adminPage.evaluate(() => {
      const bar = document.querySelector('[data-testid="preview-tabbar"]');
      const phone = document.querySelector('.dec-canvas-phone');
      const cs = getComputedStyle(bar);
      const b = bar.getBoundingClientRect();
      const p = phone.getBoundingClientRect();
      const item = bar.querySelector('[data-testid="preview-tab-item"]');
      const active = [...bar.querySelectorAll('[data-testid="preview-tab-item"].is-active')].map((el) => el.getAttribute('data-nav-type'));
      return {
        position: cs.position,
        height: cs.height,
        fontSize: getComputedStyle(item).fontSize,
        barBottom: b.bottom,
        phoneBottom: p.bottom,
        texts: [...bar.querySelectorAll('[data-testid="preview-tab-item"]')].map((el) => (el.lastElementChild?.textContent || '').trim()),
        active,
        overflowX: document.documentElement.scrollWidth > window.innerWidth + 1,
      };
    });
    let adminBar = await readAdminBar();
    assert(adminBar.position === 'fixed' && adminBar.height === '62px' && adminBar.fontSize === '9.5px', `后台预览底栏尺寸/fixed 与小程序不一致：${JSON.stringify(adminBar)}`);
    assert(JSON.stringify(adminBar.texts) === JSON.stringify(expectedTexts) && JSON.stringify(adminBar.active) === JSON.stringify(['page']), `后台预览底栏条目/高亮与小程序不一致：${JSON.stringify(adminBar)}`);
    assert(Math.abs(adminBar.barBottom - (adminBar.phoneBottom - 8)) <= 2 && !adminBar.overflowX, `后台预览底栏未贴合预览机底部或 1440 横向溢出：${JSON.stringify(adminBar)}`);

    // 编辑器 375 草稿画布底栏也使用同源已发布导航与同一组件
    await adminPage.goto(`${ADMIN}/#/admin/decoration/edit?id=${homePage.id}`, { waitUntil: 'networkidle' });
    await adminPage.waitForSelector('.has-preview-mtab [data-testid="preview-tabbar"]', { timeout: 15000 });
    await adminPage.waitForFunction((want) => {
      const got = [...document.querySelectorAll('.has-preview-mtab [data-testid="preview-tab-item"]')].map((el) => (el.lastElementChild?.textContent || '').trim());
      return JSON.stringify(got) === JSON.stringify(want);
    }, expectedTexts, { timeout: 10000 });
    const editorFixed = await adminPage.locator('.has-preview-mtab [data-testid="preview-tabbar"]').evaluate((el) => getComputedStyle(el).position);
    assert(editorFixed === 'fixed', `编辑器画布底栏未固定：${editorFixed}`);

    // 回到预览页验证后台预览在服务端 fallback 时也回落本地默认四项
    await adminPage.route('**/api/nav**', fallbackRoute);
    try {
      await adminPage.goto(`${ADMIN}/#/admin/decoration/preview?id=${homePage.id}`, { waitUntil: 'networkidle' });
      await adminPage.waitForSelector('[data-testid="preview-tabbar"]');
      await adminPage.waitForFunction(() => document.querySelectorAll('[data-testid="preview-tab-item"]').length === 4);
      const fallbackAdmin = await readAdminBar();
      assert(JSON.stringify(fallbackAdmin.texts) === JSON.stringify(defaultFour), `后台预览回退项与小程序不一致：${JSON.stringify(fallbackAdmin.texts)}`);
      await adminPage.goto(`${ADMIN}/#/admin/decoration/preview?id=${homePage.id}`, { waitUntil: 'networkidle' });
    } finally {
      await adminPage.unroute('**/api/nav**', fallbackRoute);
    }

    await adminPage.goto(`${ADMIN}/#/admin/decoration/preview?id=${homePage.id}`, { waitUntil: 'networkidle' });
    await adminPage.waitForSelector('[data-testid="preview-tabbar"]');
    await auditVisual(adminPage, 'admin-preview-fixed-tabbar', '.dec-canvas-wrap');
    await shootAdmin(adminPage, 'admin-preview-fixed-tabbar.png');
    pass('后台装修预览页与编辑器画布（1440 视口）底栏与小程序同源同高亮同 9.5px/62px/fixed 贴底，fallback 同默认四项且 1440 无横向溢出');

    assert(pageErrors.length === 0, `页面异常：${pageErrors.join(' | ')}`);
    void homeTexts;
  } finally {
    if (originalNav) {
      if (Array.isArray(originalNav.published_items) && originalNav.published_items.length >= 2) {
        await adminApi('/admin/nav/publish', 'POST', { items: originalNav.published_items }).catch(() => {});
      }
      if (Array.isArray(originalNav.items) && originalNav.items.length >= 2) {
        await adminApi('/admin/nav', 'PUT', { items: originalNav.items }).catch(() => {});
      }
    }
    await adminCtx.close().catch(() => {});
    await mpCtx.close().catch(() => {});
  }
}
