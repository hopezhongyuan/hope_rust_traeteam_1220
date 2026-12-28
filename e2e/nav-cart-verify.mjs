/**
 * B 方案：底部导航 cart 类型与四页共享已发布导航（由 verify.mjs 在最后阶段调用）。
 * 后台走真实 UI 发布；小程序走 375 预览壳与真实 /api/nav。
 */

export async function runNavCartE2e(ctx) {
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
    ADMIN_PHONE,
    ADMIN_PASSWORD,
  } = ctx;

  async function adminApi(pathname, method = 'GET', body) {
    const login = await fetch(`${API}/admin/auth/login`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ phone: ADMIN_PHONE, password: ADMIN_PASSWORD }),
    });
    const auth = await login.json();
    const res = await fetch(`${API}${pathname}`, {
      method,
      headers: { 'content-type': 'application/json', ...(auth.token ? { authorization: `Bearer ${auth.token}` } : {}) },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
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
  const page = await adminCtx.newPage();
  const mpCtx = await browser.newContext({ viewport: { width: 900, height: 1050 } });
  const mp = await mpCtx.newPage();
  const pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(`admin-nav-cart: ${e}`));
  mp.on('pageerror', (e) => pageErrors.push(`mp-nav-cart: ${e}`));

  async function openMp(hash, token) {
    await mp.goto(`${MP_PREVIEW}/#/pages/login/index`, { waitUntil: 'domcontentloaded' });
    await mp.evaluate((t) => {
      window.localStorage.clear();
      if (t) window.localStorage.setItem('hope.mp.token', t);
    }, token || '');
    await mp.goto('about:blank');
    const norm = hash.startsWith('#') ? hash : `#/${hash.replace(/^#/, '')}`;
    await mp.goto(`${MP_PREVIEW}/${norm}`, { waitUntil: 'networkidle' });
  }

  async function readFourBarLayout() {
    return mp.evaluate(() => {
      const screen = document.getElementById('mp-screen')?.getBoundingClientRect();
      const bar = document.querySelector('[data-testid="shared-tabbar"]');
      const item = bar?.querySelector('[data-testid="tabbar-item"]');
      const r = bar?.getBoundingClientRect();
      const cs = bar ? getComputedStyle(bar) : null;
      return {
        screenWidth: screen?.width || 0,
        cssHeight: cs?.height || '',
        paddingTop: cs?.paddingTop || '',
        barHeight: r?.height || 0,
        barBottom: r?.bottom || 0,
        screenBottom: screen?.bottom || 0,
        itemFontSize: item ? getComputedStyle(item).fontSize : '',
        overflowX: bar ? bar.scrollWidth > bar.clientWidth + 1 : true,
        position: cs?.position || '',
      };
    });
  }

  let originalNav = null;
  try {
    originalNav = (await adminApi('/admin/nav')).body;

    await page.goto(`${ADMIN}/#dec-nav`, { waitUntil: 'networkidle' });
    await page.waitForSelector('[data-testid="login-page"], [data-testid="nav-page"]', { timeout: 15000 });
    if (await page.locator('[data-testid="login-page"]').count()) {
      await uiLoginOnCurrentPage(page, ADMIN_PHONE, ADMIN_PASSWORD);
      await page.goto(`${ADMIN}/#dec-nav`, { waitUntil: 'networkidle' });
    }
    await page.waitForSelector('[data-testid="nav-add-btn"]', { timeout: 15000 });

    const rowCount = await page.locator('[data-testid="nav-item-row"]').count();
    for (let i = rowCount - 1; i >= 4; i--) await page.click(`[data-testid="nav-del-${i}"]`);
    for (let i = rowCount; i < 4; i++) await page.click('[data-testid="nav-add-btn"]');
    await page.waitForFunction(() => document.querySelectorAll('[data-testid="nav-item-row"]').length === 4);

    const pagesBody = (await adminApi('/admin/pages?page_size=100')).body;
    const publishedPages = (pagesBody.items || []).filter((p) => p.status === 'published');
    const homePage = publishedPages.find((p) => p.is_home) || publishedPages[0];
    const categoriesBody = (await adminApi('/admin/categories')).body;
    const category = (categoriesBody.items || []).find((c) => c.level === 2 && c.status === 1);
    assert(homePage && category, '缺少已发布首页或启用二级分类，无法配置导航夹具');

    await page.selectOption('[data-testid="nav-type-0"]', 'page');
    await page.selectOption('[data-testid="nav-target-0"]', String(homePage.id));
    await page.fill('[data-testid="nav-text-0"]', '首页');
    await page.selectOption('[data-testid="nav-type-1"]', 'category');
    await page.selectOption('[data-testid="nav-target-1"]', String(category.id));
    await page.fill('[data-testid="nav-text-1"]', '分类');
    await page.selectOption('[data-testid="nav-type-3"]', 'mine');
    await page.fill('[data-testid="nav-text-3"]', '我的');

    for (let i = 0; i < 4; i++) {
      if (!(await page.locator(`[data-testid="nav-item-row"]`).nth(i).locator('.dec-cat-icon-thumb img').count())) {
        await page.click(`[data-testid="nav-icon-btn-${i}"]`);
        await page.waitForSelector('[data-testid="asset-picker-modal"] [data-testid^="picker-item-"]');
        await page.locator('[data-testid="asset-picker-modal"] [data-testid^="picker-item-"]').first().click();
        await page.click('[data-testid="picker-confirm-btn"]');
        await page.waitForSelector('[data-testid="asset-picker-modal"]', { state: 'detached' });
      }
    }

    const typeOptions = await page.locator('[data-testid="nav-type-2"] option').evaluateAll((els) => els.map((el) => ({ value: el.value, text: el.textContent.trim() })));
    assert(typeOptions.some((o) => o.value === 'cart' && o.text === '购物车'), `后台导航下拉缺少购物车：${JSON.stringify(typeOptions)}`);

    await page.selectOption('[data-testid="nav-type-2"]', 'cart');
    await page.fill('[data-testid="nav-text-2"]', '购物车');
    assert(await page.locator('[data-testid="nav-target-2"]').count() === 0, '选中 cart 后仍渲染目标 ID 下拉');
    const cartHint = (await page.locator('[data-testid="nav-item-row"]').nth(2).locator('[data-testid="nav-link-hint"]').innerText()).trim();
    assert(cartHint === '跳转站内购物车', `cart 提示文案不符：${cartHint}`);
    assert((await page.textContent('[data-testid="nav-draft-preview-bar"]')).includes('购物车'), '草稿实时预览未出现购物车');
    await auditVisual(page, 'admin-nav-cart-selected');
    await shootAdmin(page, 'nav-cart-admin-selected.png');

    await page.click('[data-testid="nav-publish-btn"]');
    await page.waitForSelector('[data-testid="nav-publish-modal"]');
    const precheckClass = await page.getAttribute('[data-testid="nav-publish-precheck"]', 'class');
    assert(precheckClass?.includes('dec-alert-success'), `cart 本地发布预检未通过：${await page.textContent('[data-testid="nav-publish-precheck"]')}`);
    const [pubRes] = await Promise.all([
      page.waitForResponse((r) => r.url().includes('/admin/nav/publish') && r.request().method() === 'POST', { timeout: 15000 }),
      page.click('[data-testid="confirm-publish-nav-btn"]'),
    ]);
    assert(pubRes.status() === 200, `发布含 cart 导航被后端拒绝（若是 LINK_INVALID 需先合入 03 cart 后端）：${pubRes.status()} ${await pubRes.text()}`);
    await page.waitForSelector('[data-testid="nav-publish-modal"]', { state: 'detached', timeout: 15000 });
    await page.waitForFunction(() => document.querySelector('[data-testid="nav-info-banner"]')?.textContent?.includes('已发布'), { timeout: 15000 });
    pass('cart 后台下拉可选、无目标 ID 下拉、提示与本地预检/预览通过并 UI 发布成功');

    const online = await mpApi('GET', '/api/nav');
    assert(online.status === 200 && online.body.fallback === false, `发布后 /api/nav 未生效：${JSON.stringify(online.body)}`);
    assert(online.body.items.some((it) => (it.link?.type || it.link_type) === 'cart'), `/api/nav 缺少 cart 项：${JSON.stringify(online.body.items)}`);

    const loginNow = Math.floor(Date.now() / 1000);
    const nonce = String(Date.now()) + String(Math.floor(1000 + Math.random() * 9000));
    const mpLogin = await mpApi('POST', '/mp/auth/login', {
      code: `mock-login:${loginNow}:navcart_${Date.now().toString(36)}:${nonce}`,
      phone_code: `mock-phone:${loginNow}:137${String(Math.floor(10000000 + Math.random() * 89999999))}:${nonce}`,
      agreed_terms: true,
      agreed_privacy: true,
    });
    assert(mpLogin.status === 200 && mpLogin.body.token, `MP 模拟登录失败：${mpLogin.status} ${JSON.stringify(mpLogin.body)}`);
    const token = mpLogin.body.token;
    const categoryNavItem = online.body.items.find((it) => (it.link?.type || it.link_type) === 'category');
    const categoryTarget = categoryNavItem?.link?.target_id ?? categoryNavItem?.target_id ?? '';

    await openMp('#/pages/index/index', token);
    await mp.waitForSelector('[data-testid="shared-tabbar"]');
    await mp.waitForFunction(() => document.querySelectorAll('[data-testid="tabbar-item"]').length >= 2);
    const homeBar = await mp.locator('[data-testid="tabbar-item"]').evaluateAll((els) => els.map((el) => ({
      text: (el.lastElementChild?.textContent || '').trim(),
      type: el.getAttribute('data-nav-type'),
      icon: el.querySelector('img')?.getAttribute('src') || '',
    })));

    const pageChecks = [
      { key: 'category', hash: '#/pages/category/index', expectActive: 'category' },
      { key: 'list', hash: `#/pages/product/list${categoryTarget !== '' ? `?category_id=${categoryTarget}` : ''}`, expectActive: categoryTarget !== '' ? 'category' : '' },
      { key: 'cart', hash: '#/pages/cart/index', expectActive: 'cart' },
      { key: 'mine', hash: '#/pages/mine/index', expectActive: 'mine' },
    ];
    for (const check of pageChecks) {
      await openMp(check.hash, token);
      await mp.waitForSelector('[data-testid="shared-tabbar"]');
      await mp.waitForFunction((n) => document.querySelectorAll('[data-testid="tabbar-item"]').length === n, homeBar.length);
      const bar = await mp.locator('[data-testid="tabbar-item"]').evaluateAll((els) => els.map((el) => ({
        text: (el.lastElementChild?.textContent || '').trim(),
        type: el.getAttribute('data-nav-type'),
        icon: el.querySelector('img')?.getAttribute('src') || '',
      })));
      assert(JSON.stringify(bar) === JSON.stringify(homeBar), `${check.key} 底栏与首页不一致：${JSON.stringify({ homeBar, bar })}`);
      const activeTypes = await mp.locator('[data-testid="tabbar-item"].is-active').evaluateAll((els) => els.map((el) => el.getAttribute('data-nav-type')));
      if (check.expectActive) {
        assert(activeTypes.length === 1 && activeTypes[0] === check.expectActive, `${check.key} 高亮异常：${JSON.stringify(activeTypes)}`);
      } else {
        assert(activeTypes.length === 0, `${check.key} 不应高亮：${JSON.stringify(activeTypes)}`);
      }
      const layout = await readFourBarLayout();
      assert(layout.screenWidth === 375 && layout.cssHeight === '62px' && layout.paddingTop === '7px' && layout.itemFontSize === '9.5px' && layout.position === 'fixed' && !layout.overflowX && layout.barBottom <= layout.screenBottom + 0.5, `${check.key} 375 底栏尺寸异常：${JSON.stringify(layout)}`);
      await auditVisual(mp, `mp-nav-cart-${check.key}`, '#mp-screen');
      if (check.key === 'cart') await shootPhone(mp, 'mp-nav-cart-published.png');
    }
    pass('发布含 cart 后 /api/nav 生效，首页与分类/列表/购物车/我的底栏项一致且高亮、375 尺寸字号正确');

    for (const source of ['home', 'category', 'list', 'mine']) {
      if (source === 'home') {
        await openMp('#/pages/index/index', token);
        await mp.waitForSelector('[data-testid="tabbar-item"][data-nav-type="cart"]');
        await mp.click('[data-testid="tabbar-item"][data-nav-type="cart"]');
      } else {
        const hash = pageChecks.find((p) => p.key === source)?.hash || '#/pages/category/index';
        await openMp(hash, token);
        await mp.waitForSelector('[data-testid="tabbar-item"][data-nav-type="cart"]');
        await mp.click('[data-testid="tabbar-item"][data-nav-type="cart"]');
      }
      await mp.waitForFunction(() => location.hash.includes('/pages/cart/index'), { timeout: 10000 });
      await mp.waitForSelector('[data-testid="shared-tabbar"]', { timeout: 10000 });
      assert(mp.url().includes('/pages/cart/index'), `从 ${source} 点击购物车未进入购物车页：${mp.url()}`);
      const toastText = (await mp.textContent('#mp-toast')) || '';
      assert(!toastText.includes('未配置跳转目标') && !toastText.includes('未开放'), `${source} 点击购物车出现占位 toast：${toastText}`);
    }
    pass('首页与分类/列表/我的点击底栏购物车均进入 /pages/cart/index 且无占位或未配置 toast');

    const productsForBadge = (await mpApi('GET', '/mp/products?sort=comprehensive&page=1&page_size=20')).body.items || [];
    let badgeSkuId = 0;
    for (const p of productsForBadge) {
      const detail = (await mpApi('GET', `/mp/products/${p.id}`)).body;
      const sku = (detail.skus || []).find((s) => Number(s.available_stock ?? s.stock ?? 1) > 0 && !s.sold_out);
      if (sku) { badgeSkuId = sku.id; break; }
    }
    assert(badgeSkuId > 0, '找不到可加购 SKU 以验证购物车角标');
    const addForBadge = await mpApi('POST', '/mp/cart/items', { sku_id: badgeSkuId, qty: 1 }, token);
    assert(addForBadge.status === 200 || addForBadge.status === 201, `为角标验证加购失败：${addForBadge.status} ${JSON.stringify(addForBadge.body)}`);
    await openMp('#/pages/category/index', token);
    await mp.waitForSelector('[data-testid="tabbar-item"][data-nav-type="cart"]');
    await mp.waitForFunction(() => document.querySelector('[data-testid="cart-tab-badge"]')?.textContent?.trim() === '1', null, { timeout: 10000 });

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
      } else {
        await route.continue();
      }
    };
    await mp.route('**/api/nav**', fallbackRoute);
    try {
      for (const check of pageChecks) {
        await openMp(check.hash, token);
        await mp.waitForSelector('[data-testid="shared-tabbar"]');
        const texts = await mp.locator('[data-testid="tabbar-item"]').evaluateAll((els) => els.map((el) => (el.lastElementChild?.textContent || '').trim()));
        assert(JSON.stringify(texts) === JSON.stringify(['首页', '分类', '购物车', '我的']), `${check.key} 无发布配置回退异常：${JSON.stringify(texts)}`);
        const activeTypes = await mp.locator('[data-testid="tabbar-item"].is-active').evaluateAll((els) => els.map((el) => el.getAttribute('data-nav-type')));
        const expectedFallbackActive = check.key === 'category' ? ['category'] : check.key === 'cart' ? ['cart'] : check.key === 'mine' ? ['mine'] : [];
        assert(JSON.stringify(activeTypes) === JSON.stringify(expectedFallbackActive), `${check.key} 回退导航高亮异常：${JSON.stringify(activeTypes)}`);
      }
    } finally {
      await mp.unroute('**/api/nav**', fallbackRoute);
    }

    const failRoute = async (route) => {
      if (route.request().url().includes('/api/nav')) await route.abort('failed');
      else await route.continue();
    };
    await mp.route('**/api/nav**', failRoute);
    try {
      await openMp('#/pages/category/index', token);
      await mp.waitForSelector('[data-testid="shared-tabbar"]');
      const texts = await mp.locator('[data-testid="tabbar-item"]').evaluateAll((els) => els.map((el) => (el.lastElementChild?.textContent || '').trim()));
      assert(JSON.stringify(texts) === JSON.stringify(['首页', '分类', '购物车', '我的']), `/api/nav 失败时未回退四项：${JSON.stringify(texts)}`);
    } finally {
      await mp.unroute('**/api/nav**', failRoute);
    }
    pass('发布 cart 导航下购物车角标同步真实购物车数量；无发布配置（服务端 fallback）及 /api/nav 失败时四页回退默认四项且高亮正确');

    assert(pageErrors.length === 0, `页面异常：${pageErrors.join(' | ')}`);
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
