/**
 * 商品列表页与商品分类页彻底独立 e2e（沿用真实 shop-api + PostgreSQL + 后台 1440 + 小程序 375 预览壳）。
 * 覆盖：
 * 1) 后台底部导航类型新增「商品列表」，可保存并发布，/api/nav 生效；
 * 2) 小程序该 tab 打开商品列表页并唯一高亮，分类页仍高亮分类 tab；
 * 3) 后台轮播图链接类型新增「商品列表」，发布后小程序点击轮播直达列表页；
 * 4) 列表页与分类页互不跳转：chips 页内筛选、无「去其他分类/返回分类」、无栈返回首页、错误态返回首页；
 * 5) 列表页空态在页内清除筛选，分类页点二级只切右栏。
 */
export async function runProductListIndependentE2e(ctx) {
  const {
    browser,
    API,
    ADMIN,
    MP_PREVIEW,
    pass,
    assert,
    apiJson,
    auditVisual,
    shootAdmin,
    shootPhone,
    rawLogin,
    ADMIN_PHONE,
    ADMIN_PASSWORD,
  } = ctx;

  const login = await rawLogin(ADMIN_PHONE, ADMIN_PASSWORD);
  assert(login.status === 200 && login.body.token, `商品列表独立 e2e 超管登录失败：${JSON.stringify(login.body)}`);
  const profile = {
    user: login.body.user,
    permissions: login.body.permissions,
    expiresAt: login.body.expires_at,
    mustChangePassword: false,
  };

  const adminCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
  await adminCtx.addInitScript(({ t, p }) => {
    if (!location.protocol.startsWith('http')) return;
    try {
      window.sessionStorage.setItem('hope.admin.token', t);
      window.sessionStorage.setItem('hope.admin.profile', JSON.stringify(p));
    } catch { /* ignore */ }
  }, { t: login.body.token, p: profile });
  const page = await adminCtx.newPage();
  const pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(`admin: ${e}`));

  const mpCtx = await browser.newContext({ viewport: { width: 900, height: 1050 } });
  const mp = await mpCtx.newPage();
  mp.on('pageerror', (e) => pageErrors.push(`mp: ${e}`));
  const mpRequests = [];
  mp.on('request', (req) => { if (req.url().includes('/mp/')) mpRequests.push(req.url()); });

  const runTag = `${Date.now().toString(36).slice(-5)}${Math.floor(Math.random() * 900 + 100)}`;
  let testPageId = 0;
  let originalNav = null;

  async function openMp(hash) {
    await mp.goto('about:blank');
    await mp.goto(`${MP_PREVIEW}/${hash}`, { waitUntil: 'networkidle' });
  }

  async function pickFirstAsset(p) {
    await p.waitForSelector('[data-testid="asset-picker-modal"]');
    await p.waitForSelector('[data-testid="asset-picker-modal"] [data-testid^="picker-item-"]', { timeout: 15000 });
    await p.locator('[data-testid="asset-picker-modal"] [data-testid^="picker-item-"]').first().click();
    await p.click('[data-testid="picker-confirm-btn"]');
    await p.waitForSelector('[data-testid="asset-picker-modal"]', { state: 'detached', timeout: 15000 });
  }

  try {
    originalNav = await apiJson('/admin/nav');
    const pagesBody = await apiJson('/admin/pages?page_size=100');
    const homePage = (pagesBody.items || []).find((p) => p.is_home) || (pagesBody.items || []).find((p) => p.status === 'published');
    const categoriesBody = await apiJson('/admin/categories');
    const category = (categoriesBody.items || []).find((c) => c.level === 2 && c.status === 1);
    assert(homePage && category, '缺少已发布首页或启用二级分类，无法配置商品列表独立 e2e 夹具');

    // ---------- 1. 后台导航配置：类型下拉新增「商品列表」并可发布 ----------
    await page.goto(`${ADMIN}/#dec-nav`, { waitUntil: 'networkidle' });
    await page.waitForSelector('[data-testid="nav-page"]');
    await page.waitForTimeout(600);

    let rowCount = await page.locator('[data-testid="nav-item-row"]').count();
    while (rowCount > 4) {
      rowCount -= 1;
      await page.click(`[data-testid="nav-del-${rowCount}"]`);
      await page.waitForFunction((n) => document.querySelectorAll('[data-testid="nav-item-row"]').length === n, rowCount, { timeout: 5000 });
    }
    while (rowCount < 4) {
      await page.click('[data-testid="nav-add-btn"]');
      rowCount += 1;
      await page.waitForFunction((n) => document.querySelectorAll('[data-testid="nav-item-row"]').length === n, rowCount, { timeout: 5000 });
    }

    const typeOptions = await page.locator('[data-testid="nav-type-0"] option').evaluateAll((els) => els.map((el) => ({ value: el.value, text: el.textContent.trim() })));
    assert(typeOptions.some((o) => o.value === 'product_list' && o.text === '商品列表'), `后台导航类型下拉缺少商品列表：${JSON.stringify(typeOptions)}`);
    const catIdx = typeOptions.findIndex((o) => o.value === 'category');
    const listIdx = typeOptions.findIndex((o) => o.value === 'product_list');
    assert(catIdx >= 0 && listIdx === catIdx + 1, `商品列表应与分类并列位于其相邻位置：${JSON.stringify(typeOptions)}`);

    await page.selectOption('[data-testid="nav-type-0"]', 'page');
    await page.selectOption('[data-testid="nav-target-0"]', String(homePage.id));
    await page.fill('[data-testid="nav-text-0"]', '首页');
    await page.selectOption('[data-testid="nav-type-1"]', 'category');
    await page.selectOption('[data-testid="nav-target-1"]', String(category.id));
    await page.fill('[data-testid="nav-text-1"]', '分类');
    await page.selectOption('[data-testid="nav-type-2"]', 'product_list');
    await page.fill('[data-testid="nav-text-2"]', '商品');
    await page.selectOption('[data-testid="nav-type-3"]', 'mine');
    await page.fill('[data-testid="nav-text-3"]', '我的');

    assert(await page.locator('[data-testid="nav-target-2"]').count() === 0, 'product_list 导航项不应要求选择具体目标');
    const listHint = (await page.locator('[data-testid="nav-item-row"]').nth(2).locator('[data-testid="nav-link-hint"]').innerText()).trim();
    assert(listHint.includes('商品列表'), `product_list 提示文案应包含商品列表：${listHint}`);
    assert((await page.textContent('[data-testid="nav-draft-preview-bar"]')).includes('商品'), '草稿预览未出现商品列表 tab');

    for (let i = 0; i < 4; i++) {
      if (!(await page.locator('[data-testid="nav-item-row"]').nth(i).locator('.dec-cat-icon-thumb img').count())) {
        await page.click(`[data-testid="nav-icon-btn-${i}"]`);
        await pickFirstAsset(page);
      }
    }
    await auditVisual(page, 'admin-product-list-nav');
    await shootAdmin(page, 'product-list-nav-admin.png');

    await page.click('[data-testid="nav-publish-btn"]');
    await page.waitForSelector('[data-testid="nav-publish-modal"]');
    assert((await page.getAttribute('[data-testid="nav-publish-precheck"]', 'class'))?.includes('dec-alert-success'), `商品列表导航本地发布预检未通过：${await page.textContent('[data-testid="nav-publish-precheck"]')}`);
    const [pubRes] = await Promise.all([
      page.waitForResponse((r) => r.url().includes('/admin/nav/publish') && r.request().method() === 'POST', { timeout: 15000 }),
      page.click('[data-testid="confirm-publish-nav-btn"]'),
    ]);
    assert(pubRes.status() === 200, `发布含 product_list 导航被后端拒绝（需后端允许 product_list 链接类型）：${pubRes.status()} ${await pubRes.text()}`);
    await page.waitForSelector('[data-testid="nav-publish-modal"]', { state: 'detached', timeout: 15000 });
    await page.waitForFunction(() => document.querySelector('[data-testid="nav-info-banner"]')?.textContent?.includes('已发布'), { timeout: 15000 });
    const onlineNav = await fetch(`${API}/api/nav`).then((r) => r.json());
    assert(onlineNav.fallback === false && onlineNav.items.some((it) => it.link?.type === 'product_list'), `发布后 /api/nav 应包含 product_list：${JSON.stringify(onlineNav.items)}`);
    pass('后台导航类型新增「商品列表」并与分类并列，保存发布后 /api/nav 生效');

    // ---------- 2. 小程序该 tab 打开列表页并正确高亮 ----------
    await openMp('#/pages/index/index');
    await mp.waitForSelector('[data-testid="shared-tabbar"]');
    await mp.waitForSelector('[data-testid="tabbar-item"][data-nav-type="product_list"]');
    assert((await mp.locator('[data-testid="tabbar-item"][data-nav-type="product_list"]').innerText()).includes('商品'), '底栏未渲染商品列表 tab');
    await mp.click('[data-testid="tabbar-item"][data-nav-type="product_list"]');
    await mp.waitForFunction(() => location.hash.includes('/pages/product/list'), null, { timeout: 10000 });
    await mp.waitForSelector('#mp-screen [data-state="success"]', { timeout: 15000 });
    await mp.waitForFunction(() => {
      const active = [...document.querySelectorAll('[data-testid="tabbar-item"].is-active')];
      return active.length === 1 && active[0].getAttribute('data-nav-type') === 'product_list';
    }, null, { timeout: 10000 });
    const listNavState = await mp.evaluate(() => ({
      hash: location.hash,
      activeType: document.querySelector('[data-testid="tabbar-item"].is-active')?.getAttribute('data-nav-type'),
      activeCount: document.querySelectorAll('[data-testid="tabbar-item"].is-active').length,
    }));
    assert(listNavState.hash.startsWith('#/pages/product/list') && listNavState.activeType === 'product_list' && listNavState.activeCount === 1, `商品列表页应唯一高亮商品列表 tab：${JSON.stringify(listNavState)}`);

    await openMp('#/pages/category/index');
    await mp.waitForSelector('#mp-screen .mcat2[data-state="success"]', { timeout: 15000 });
    await mp.waitForFunction(() => document.querySelector('[data-testid="tabbar-item"].is-active')?.getAttribute('data-nav-type') === 'category');
    const catActive = await mp.locator('[data-testid="tabbar-item"].is-active').evaluateAll((els) => els.map((el) => el.getAttribute('data-nav-type')));
    assert(JSON.stringify(catActive) === JSON.stringify(['category']), `分类页高亮应仍为分类 tab：${JSON.stringify(catActive)}`);
    await auditVisual(mp, 'mp-product-list-tabbar', '#mp-screen');
    await shootPhone(mp, 'product-list-tabbar-mp.png');
    pass('发布后小程序点击商品列表 tab 打开列表页并唯一高亮，分类页仍高亮分类 tab');

    // ---------- 3. 后台轮播图链接新增「商品列表」并直达 ----------
    const createdPage = await apiJson('/admin/pages', 'POST', { name: `E2EPL独立列表${runTag.slice(-4)}` });
    assert(createdPage && createdPage.id, `创建轮播图测试微页面失败：${JSON.stringify(createdPage)}`);
    testPageId = createdPage.id;

    await page.goto(`${ADMIN}/#dec-editor?id=${testPageId}`, { waitUntil: 'networkidle' });
    await page.waitForSelector('[data-testid="editor-page"]', { timeout: 15000 });
    await page.click('[data-testid="add-block-btn"]');
    await page.click('[data-testid="block-lib-banner"]');
    await page.click('[data-testid="block-lib-confirm"]');
    await page.click('[data-testid="banner-pick-images"]');
    await pickFirstAsset(page);

    const bannerLinkOptions = await page.locator('[data-testid="banner-link-type"] option').evaluateAll((els) => els.map((el) => ({ value: el.value, text: el.textContent.trim() })));
    assert(bannerLinkOptions.some((o) => o.value === 'product_list' && o.text === '商品列表'), `轮播图链接类型缺少商品列表：${JSON.stringify(bannerLinkOptions)}`);
    await page.selectOption('[data-testid="banner-link-type"]', 'product_list');
    assert(await page.locator('[data-testid="banner-link-target-select"]').count() === 0, '轮播图选商品列表后不应出现具体目标下拉');
    assert((await page.textContent('[data-testid="banner-link"]')).includes('商品列表'), '轮播图链接当前目标未显示商品列表');
    await auditVisual(page, 'admin-banner-product-list');

    await page.click('[data-testid="publish-btn"]');
    await page.waitForSelector('[data-testid="publish-modal"]');
    await page.click('[data-testid="confirm-publish-btn"]');
    await page.waitForSelector('[data-testid="publish-modal"]', { state: 'detached', timeout: 20000 });
    const publishedPage = await fetch(`${API}/api/page/${testPageId}`).then((r) => r.json());
    const bannerLink = publishedPage?.blocks?.[0]?.props?.link;
    assert(publishedPage?.version_no >= 1 && bannerLink?.type === 'product_list', `轮播图发布后 link 应为 product_list：${JSON.stringify(bannerLink)}`);

    await openMp(`#/pages/index/index?id=${testPageId}`);
    await mp.waitForSelector('#mp-screen [data-testid="mp-banner-img"]', { timeout: 15000 });
    await mp.click('#mp-screen [data-testid="mp-banner-img"]');
    await mp.waitForFunction(() => location.hash.includes('/pages/product/list'), null, { timeout: 10000 });
    await mp.waitForSelector('#mp-screen [data-state="success"]', { timeout: 15000 });
    await mp.waitForFunction(() => document.querySelector('[data-testid="tabbar-item"].is-active')?.getAttribute('data-nav-type') === 'product_list');
    pass('后台轮播图链接可选「商品列表」，发布后小程序点击轮播直达列表页并高亮对应 tab');

    // ---------- 4. 列表页独立：chips 页内筛选、无分类跳转、返回按独立页 ----------
    mpRequests.length = 0;
    await openMp('#/pages/product/list');
    await mp.waitForSelector('#mp-screen [data-state="success"]', { timeout: 15000 });
    const listText = await mp.locator('#mp-screen').innerText();
    assert(!listText.includes('去其他分类') && !listText.includes('返回分类'), '列表页不应再出现「去其他分类/返回分类」入口');
    assert(await mp.locator('.mchips .mchip').count() >= 2, '列表页顶部应保留分类 chips 作为页内筛选');

    const chip = mp.locator('.mchips .mchip').nth(1);
    const chipName = (await chip.innerText()).trim();
    mpRequests.length = 0;
    await chip.click();
    await mp.waitForFunction(() => document.querySelectorAll('.mchips .mchip.is-active').length === 1 && !document.querySelector('.mchips .mchip.is-active')?.textContent?.includes('全部'), null, { timeout: 10000 });
    await mp.waitForTimeout(500);
    const chipState = await mp.evaluate(() => ({
      hash: location.hash,
      activeChip: document.querySelector('.mchips .mchip.is-active')?.textContent?.trim(),
      sortVisible: Boolean(document.querySelector('.msort')),
      categoryPageVisible: Boolean(document.querySelector('.mcat2')),
    }));
    assert(chipState.hash.startsWith('#/pages/product/list'), `列表页切换 chip 不应跳转：${chipState.hash}`);
    assert(chipState.activeChip === chipName && chipState.sortVisible && !chipState.categoryPageVisible, `chip 应页内生效且不进入分类页：${JSON.stringify(chipState)}`);
    assert(mpRequests.some((u) => u.includes('/mp/products?') && u.includes('category_id=')), '列表页 chip 筛选应携带 category_id 重新查询');

    // 独立返回：无上一页时回首页，不跳分类页
    await mp.locator('.mback').click();
    await mp.waitForFunction(() => location.hash.includes('/pages/index/index'), null, { timeout: 10000 });
    const backHash = await mp.evaluate(() => location.hash);
    assert(!backHash.includes('/pages/category/index'), `列表页独立返回不应进入分类页：${backHash}`);

    // 错误态：无「返回分类」，提供返回首页
    let failOnce = true;
    const failRoute = async (route) => {
      if (failOnce) {
        failOnce = false;
        await route.fulfill({ status: 500, contentType: 'application/json', body: JSON.stringify({ code: 'MOCK_FAIL', message: '模拟列表首屏失败' }) });
      } else {
        await route.continue().catch(() => {});
      }
    };
    await mp.route('**/mp/products?*', failRoute);
    try {
      await openMp('#/pages/product/list');
      await mp.waitForSelector('#mp-screen [data-state="error"]', { timeout: 15000 });
      const errText = await mp.locator('#mp-screen [data-state="error"]').innerText();
      assert(!errText.includes('返回分类') && errText.includes('返回首页'), `列表错误态不应跳分类页：${errText}`);
      await mp.click('[data-testid="list-error-home-btn"]');
      await mp.waitForFunction(() => location.hash.includes('/pages/index/index'), null, { timeout: 10000 });
    } finally {
      await mp.unroute('**/mp/products?*', failRoute);
    }
    pass('列表页独立：chips 仅页内筛选不跳转，无「去其他分类/返回分类」，无栈返回回首页，错误态返回首页');

    // ---------- 5. 列表页空态页内清除筛选；分类页点二级只切右栏 ----------
    const tree = (await fetch(`${API}/mp/categories`).then((r) => r.json())).items || [];
    const emptyCat = tree.flatMap((n) => n.children || []).find((c) => c.name === '半身裙');
    assert(emptyCat, 'seed-demo 缺少半身裙空分类基准');
    const emptyRes = await fetch(`${API}/mp/products?category_id=${emptyCat.id}&page=1&page_size=20`).then((r) => r.json());
    assert(emptyRes.total === 0, `半身裙应为空分类基准，实际 total=${emptyRes.total}`);

    await openMp(`#/pages/product/list?category_id=${emptyCat.id}`);
    await mp.waitForSelector('#mp-screen [data-state="empty"]', { timeout: 15000 });
    const emptyText = await mp.locator('#mp-screen [data-state="empty"]').innerText();
    assert(!emptyText.includes('去其他分类') && emptyText.includes('查看全部在售商品'), `列表空态不应引导去分类页：${emptyText}`);
    await mp.click('[data-testid="empty-primary-btn"]');
    await mp.waitForSelector('#mp-screen [data-state="success"]', { timeout: 15000 });
    const emptyReset = await mp.evaluate(() => ({
      hash: location.hash,
      activeChip: document.querySelector('.mchips .mchip.is-active')?.textContent?.trim(),
      cardCount: document.querySelectorAll('.mcard').length,
    }));
    assert(emptyReset.hash.startsWith('#/pages/product/list') && emptyReset.activeChip === '全部' && emptyReset.cardCount > 0, `列表空态清除筛选应留在列表页并展示全部商品：${JSON.stringify(emptyReset)}`);

    await openMp('#/pages/category/index');
    await mp.waitForSelector('#mp-screen .mcat2[data-state="success"]', { timeout: 15000 });
    await mp.locator('.r2', { hasText: '针织衫' }).click();
    await mp.waitForFunction(() => document.querySelector('.r2.is-active')?.textContent?.trim() === '针织衫', null, { timeout: 10000 });
    const categoryState = await mp.evaluate(() => ({
      hash: location.hash,
      hasCategoryRoot: Boolean(document.querySelector('.mcat2')),
      activeL2: document.querySelector('.r2.is-active')?.textContent?.trim(),
    }));
    assert(categoryState.hash.includes('/pages/category/index') && categoryState.hasCategoryRoot && categoryState.activeL2 === '针织衫', `分类页点二级应只切右栏不跳列表页：${JSON.stringify(categoryState)}`);
    pass('列表页空态页内清除筛选留在列表页；分类页点二级分类只切右栏不跳列表页');

    assert(pageErrors.length === 0, `商品列表独立 e2e 存在未捕获页面错误：${pageErrors.join(' | ')}`);
  } finally {
    if (testPageId) await apiJson(`/admin/pages/${testPageId}`, 'DELETE').catch(() => {});
    if (originalNav) {
      if (Array.isArray(originalNav.published_items) && originalNav.published_items.length >= 2) {
        await apiJson('/admin/nav/publish', 'POST', { items: originalNav.published_items }).catch(() => {});
      }
      if (Array.isArray(originalNav.items) && originalNav.items.length >= 2) {
        await apiJson('/admin/nav', 'PUT', { items: originalNav.items }).catch(() => {});
      }
    }
    await adminCtx.close().catch(() => {});
    await mpCtx.close().catch(() => {});
  }
}
