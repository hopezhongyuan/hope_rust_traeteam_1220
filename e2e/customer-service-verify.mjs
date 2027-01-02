/**
 * 小程序客服电话直拨端到端自检（由 e2e/verify.mjs 调用）。
 * 覆盖：后台说明文案、有电话原样拨号（保留连字符）、无电话提示、接口失败降级、多入口行为一致。
 */
export async function runCustomerServiceE2e(ctx) {
  const { browser, API, ADMIN, MP_PREVIEW, pass, assert, apiFetch, apiJson, auditVisual, shootAdmin, shootPhone } = ctx;

  const superLogin = await fetch(`${API}/admin/auth/login`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ phone: ctx.ADMIN_PHONE || '13800000001', password: ctx.ADMIN_PASSWORD || 'AdminPass1' }),
  }).then((r) => r.json());
  assert(superLogin.token, '客服直拨 E2E 超管登录失败');
  const superProfile = { user: superLogin.user, permissions: superLogin.permissions, expiresAt: superLogin.expires_at, mustChangePassword: false };

  const adminCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
  await adminCtx.addInitScript(({ t, pr }) => {
    if (!location.protocol.startsWith('http')) return;
    window.localStorage.setItem('hope.admin.token', t);
    window.localStorage.setItem('hope.admin.profile', JSON.stringify(pr));
  }, { t: superLogin.token, pr: superProfile });
  const adminPage = await adminCtx.newPage();

  const mpCtx = await browser.newContext({ viewport: { width: 1280, height: 1180 } });
  const mp = await mpCtx.newPage();
  const mpErrors = [];
  mp.on('pageerror', (e) => mpErrors.push(String(e.message || e)));

  const openMp = async (hash) => {
    const h = hash.startsWith('#') ? hash : `#${hash}`;
    await mp.goto('about:blank');
    await mp.goto(`${MP_PREVIEW}/${h}`, { waitUntil: 'networkidle' });
  };

  const resetProbe = async () => {
    await mp.evaluate(() => {
      window.__lastPhoneCall = null;
      const toast = document.getElementById('mp-toast');
      if (toast) { toast.textContent = ''; toast.style.opacity = '0'; }
    });
  };

  const readToast = async () => {
    await mp.waitForFunction(() => {
      const el = document.getElementById('mp-toast');
      return el && Number(el.style.opacity) > 0.5 && (el.textContent || '').length > 0;
    }, null, { timeout: 3000 });
    return mp.textContent('#mp-toast');
  };

  const expectDial = async (testId, phone) => {
    await resetProbe();
    await mp.click(`[data-testid="${testId}"]`);
    await mp.waitForFunction((expected) => window.__lastPhoneCall === expected, phone, { timeout: 3000 });
    assert(await mp.evaluate(() => window.__lastPhoneCall) === phone, `${testId} 拨号号码应为 ${phone}`);
  };

  const expectNoDialPrompt = async (testId) => {
    await resetProbe();
    await mp.click(`[data-testid="${testId}"]`);
    const text = await readToast();
    assert(text.includes('装修 → 店铺信息') && text.includes('客服电话'), `${testId} 提示应引导后台补电话：${text}`);
    assert(!text.includes('未开发'), `${testId} 不得再提示未开发：${text}`);
    await mp.waitForTimeout(120);
    assert(await mp.evaluate(() => window.__lastPhoneCall) === null, `${testId} 无可用号码时不应调用拨号`);
    return text;
  };

  const shopOriginal = await apiJson('/admin/shop');
  assert(shopOriginal && typeof shopOriginal.service_phone === 'string', '读取后台原店铺信息失败');

  try {
    // 1. 后台店铺信息页客服电话说明补句
    await adminPage.goto(`${ADMIN}/#/admin/decoration/shop`, { waitUntil: 'networkidle' });
    await adminPage.waitForSelector('[data-testid="shop-phone-input"]');
    const hintText = await adminPage.textContent('[data-testid="shop-phone-hint"]');
    assert(hintText && hintText.includes('展示在小程序商品详情与店铺页，点击直接拨号'), `后台客服电话说明缺失：${hintText}`);
    await auditVisual(adminPage, 'cs-phone-hint', '[data-testid="shop-preview-card"]');
    await shootAdmin(adminPage, 'cs-shop-phone-hint.png');
    pass('客服 1：后台「装修 → 店铺信息」客服电话说明补充展示位置与直接拨号提示');

    // 2. 有电话：商品详情底栏「客服」直接调起拨号，号码原样保留连字符
    const setPhone = async (phone) => {
      const res = await apiFetch('/admin/shop', 'PATCH', { service_phone: phone });
      assert(res.status === 200, `后台保存客服电话失败：${res.status} ${JSON.stringify(res.body)}`);
    };
    const products = await fetch(`${API}/mp/products?page=1&page_size=1`).then((r) => r.json());
    const productId = products.items?.[0]?.id;
    assert(productId, '缺少可浏览商品用于详情页客服测试');

    await setPhone('400-820-1188');
    await openMp(`#/pages/product/detail?id=${productId}`);
    await mp.waitForSelector('[data-testid="add-cart-btn"]', { timeout: 15000 });
    assert((await mp.locator('[data-testid="detail-contact-service"]').count()) === 0, 'v2 详情底栏客服入口已移除，不得残留 detail-contact-service');
    await openMp('#/pages/shop/index');
    await mp.waitForSelector('[data-testid="shop-content"]', { timeout: 15000 });
    await expectDial('shop-call-btn', '400-820-1188');
    await auditVisual(mp, 'cs-mp-shop-dial-hot', '#mp-screen');
    await shootPhone(mp, 'cs-mp-shop-service.png');

    // 修改后台电话后小程序无需改代码即时读取新号码（保留连字符）
    await setPhone('0571-8800-1234');
    await expectDial('shop-call-btn', '0571-8800-1234');
    pass('客服 2：v2 详情已移除客服入口；有电话时店铺页「拨号」调起 wx.makePhoneCall、保留连字符且后台改号即时生效');

    // 3. 店铺页「联系客服」与「拨号」行为一致
    await openMp('#/pages/shop/index');
    await mp.waitForSelector('[data-testid="shop-content"]', { timeout: 15000 });
    await expectDial('shop-contact-btn', '0571-8800-1234');
    await expectDial('shop-call-btn', '0571-8800-1234');
    await auditVisual(mp, 'cs-mp-shop-dial', '#mp-screen');
    pass('客服 3：店铺页「联系客服」与「拨号」入口统一调起拨号且号码一致');

    // 4. 个人中心与登录页禁用态「联系客服」同样统一复用拨号逻辑
    await mp.route('**/mp/me', (route) => route.fulfill({
      status: 403,
      contentType: 'application/json',
      body: JSON.stringify({ code: 'ACCOUNT_DISABLED', message: '账号已被禁用' }),
    }));
    await mp.evaluate(() => window.localStorage.setItem('hope.mp.token', 'e2e-cs-disabled-probe-token'));
    await openMp('#/pages/mine/index');
    await mp.waitForSelector('[data-testid="mine-contact-service"]', { timeout: 15000 });
    await expectDial('mine-contact-service', '0571-8800-1234');
    await mp.unroute('**/mp/me');

    await mp.route('**/mp/auth/login', (route) => route.fulfill({
      status: 403,
      contentType: 'application/json',
      body: JSON.stringify({ code: 'ACCOUNT_DISABLED', message: '账号已被禁用' }),
    }));
    await openMp('#/pages/login/index');
    await mp.waitForSelector('[data-testid="login-phone-btn"]', { timeout: 15000 });
    assert((await mp.locator('[data-testid="login-direct-btn"]').count()) === 0 && (await mp.locator('[data-testid="agree-privacy"]').count()) === 0, '登录页不得残留旧直登按钮或双协议框');
    await mp.fill('#mock-openid', `cs_probe_${Date.now().toString(36)}`);
    await mp.fill('#mock-phone', '13900001234');
    await mp.selectOption('#mock-phone-mode', 'ok');
    await mp.click('[data-testid="agree-hit"]');
    await mp.waitForFunction(() => document.querySelector('[data-testid="login-phone-btn"]')?.getAttribute('open-type') === 'getPhoneNumber', undefined, { timeout: 5000 });
    await mp.click('[data-testid="login-phone-btn"]');
    await mp.waitForSelector('[data-testid="login-disabled-panel"]', { timeout: 15000 });
    await mp.waitForSelector('[data-testid="login-contact-service"]', { timeout: 15000 });
    await expectDial('login-contact-service', '0571-8800-1234');
    await mp.unroute('**/mp/auth/login');
    pass('客服 4：个人中心与登录页禁用态「联系客服」与店铺页拨号行为一致');

    // 5. 无配置电话：各存活入口提示去后台「装修 → 店铺信息」补电话，不弹未开发、不拨号
    const emptyShop = { ...shopOriginal, service_phone: '' };
    await openMp('#/pages/shop/index');
    await mp.waitForSelector('[data-testid="shop-content"]', { timeout: 15000 });
    await mp.route('**/api/shop', (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(emptyShop) }));
    const emptyTips = [];
    emptyTips.push(await expectNoDialPrompt('shop-contact-btn'));
    emptyTips.push(await expectNoDialPrompt('shop-call-btn'));

    await mp.route('**/mp/me', (route) => route.fulfill({
      status: 403,
      contentType: 'application/json',
      body: JSON.stringify({ code: 'ACCOUNT_DISABLED', message: '账号已被禁用' }),
    }));
    await mp.evaluate(() => window.localStorage.setItem('hope.mp.token', 'e2e-cs-disabled-probe-token'));
    await openMp('#/pages/mine/index');
    await mp.waitForSelector('[data-testid="mine-contact-service"]', { timeout: 15000 });
    await mp.unroute('**/mp/me');
    emptyTips.push(await expectNoDialPrompt('mine-contact-service'));

    await openMp(`#/pages/product/detail?id=${productId}`);
    await mp.waitForSelector('[data-testid="add-cart-btn"]', { timeout: 15000 });
    assert((await mp.locator('[data-testid="detail-contact-service"]').count()) === 0, 'v2 详情页不得残留客服按钮');
    await mp.unroute('**/api/shop');
    assert(new Set(emptyTips).size === 1, `无电话时多个入口提示文案应一致：${JSON.stringify(emptyTips)}`);
    pass('客服 5：未配置客服电话时不拨号，存活入口一致提示去后台「装修 → 店铺信息」补电话且无「未开发」，详情已移除客服入口');

    // 6. 接口失败 / 不可用降级：先加载页面再注入 /api/shop 失败，点击客服按钮时接口不可用
    await openMp('#/pages/shop/index');
    await mp.waitForSelector('[data-testid="shop-content"]', { timeout: 15000 });
    const shopResponses = { count: 0 };
    await mp.route('**/api/shop', (route) => {
      shopResponses.count += 1;
      return route.fulfill({ status: 503, contentType: 'application/json', body: JSON.stringify({ code: 'SHOP_UNAVAILABLE', message: 'shop service unavailable' }) });
    });
    const failTips = [await expectNoDialPrompt('shop-contact-btn')];
    failTips.push(await expectNoDialPrompt('shop-call-btn'));

    await mp.route('**/mp/me', (route) => route.fulfill({
      status: 403,
      contentType: 'application/json',
      body: JSON.stringify({ code: 'ACCOUNT_DISABLED', message: '账号已被禁用' }),
    }));
    await mp.evaluate(() => window.localStorage.setItem('hope.mp.token', 'e2e-cs-disabled-probe-token'));
    await openMp('#/pages/mine/index');
    await mp.waitForSelector('[data-testid="mine-contact-service"]', { timeout: 15000 });
    await mp.unroute('**/mp/me');
    await mp.evaluate(() => window.localStorage.setItem('hope.mp.token', 'e2e-cs-disabled-probe-token'));
    failTips.push(await expectNoDialPrompt('mine-contact-service'));
    assert(shopResponses.count >= 3, '点击客服按钮应真实发起 /api/shop 请求并触发 503 降级');
    await mp.unroute('**/api/shop');
    assert(failTips.length === 3 && new Set(failTips).size === 1, `接口失败降级提示一致且明确：${JSON.stringify(failTips)}`);

    // 网络层不可达（连接中断）降级同样生效
    await openMp('#/pages/shop/index');
    await mp.waitForSelector('[data-testid="shop-content"]', { timeout: 15000 });
    await mp.route('**/api/shop', (route) => route.abort('internetdisconnected'));
    await expectNoDialPrompt('shop-contact-btn');
    await mp.unroute('**/api/shop');

    await mp.route('**/mp/me', (route) => route.fulfill({
      status: 403,
      contentType: 'application/json',
      body: JSON.stringify({ code: 'ACCOUNT_DISABLED', message: '账号已被禁用' }),
    }));
    await mp.evaluate(() => window.localStorage.setItem('hope.mp.token', 'e2e-cs-disabled-probe-token'));
    await openMp('#/pages/mine/index');
    await mp.waitForSelector('[data-testid="mine-contact-service"]', { timeout: 15000 });
    await mp.unroute('**/mp/me');
    await mp.route('**/api/shop', (route) => route.abort('internetdisconnected'));
    await expectNoDialPrompt('mine-contact-service');
    await mp.unroute('**/api/shop');

    await openMp(`#/pages/product/detail?id=${productId}`);
    await mp.waitForSelector('[data-testid="add-cart-btn"]', { timeout: 15000 });
    assert((await mp.locator('[data-testid="detail-contact-service"]').count()) === 0, 'v2 详情页不得残留客服按钮');
    pass('客服 6：存活入口在接口 503 或网络不可用时降级提示后台补电话、不拨号且不弹「未开发」，详情无客服入口');

    assert(mpErrors.length === 0, `客服直拨 E2E 页面未捕获异常：${mpErrors.join(' | ')}`);
  } finally {
    await mp.unrouteAll().catch(() => {});
    await apiFetch('/admin/shop', 'PATCH', {
      name: shopOriginal.name,
      service_phone: shopOriginal.service_phone,
      intro: shopOriginal.intro,
      business_hours: shopOriginal.business_hours,
    }).catch(() => {});
    await adminCtx.close().catch(() => {});
    await mpCtx.close().catch(() => {});
  }
}
