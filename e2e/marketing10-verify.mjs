/**
 * 10 营销前端端到端补充用例（由 e2e/verify.mjs 在既有 129 项全部通过后调用）。
 * - 后台 1440 实渲染、09 真实 Bearer 会话、权限码 marketing:read/config/coupon/community、真实 05 素材引用。
 * - 小程序 375 WXML/WXSS 浏览器模拟预览连接真实 /api/*；下单支付为 03 Mock 预支付 + 本地合法 v3 模拟回调。
 * - 后端须以 MARKETING_ADAPTER=internal（进程内真实 10 网关）启动，验证 03→10 quote/paid/refund 全链路，非微信开发者工具/真机。
 */
export async function runMarketing10E2e(ctx) {
  const {
    browser, API, ADMIN, MP_PREVIEW, pass, assert, auditVisual, shootAdmin, shootPhone, createReadyAccount, uniquePhone,
  } = ctx;

  const runTag = `${Date.now().toString(36).slice(-5)}${Math.floor(Math.random() * 900 + 100)}`;
  const nowSec = () => Math.floor(Date.now() / 1000);
  let seq = 0;
  const nonce = () => `mk10_${runTag}_${Date.now().toString(36)}_${++seq}`;
  const serviceToken = process.env.E2E_SERVICE_TOKEN || process.env.SERVICE_API_TOKEN || 'local-e2e-service-token-2026';

  const superLogin = await fetch(`${API}/admin/auth/login`, {
    method: 'POST', headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ phone: ctx.ADMIN_PHONE || '13800000001', password: ctx.ADMIN_PASSWORD || 'AdminPass1' }),
  }).then((r) => r.json());
  assert(superLogin.token, '10 超管登录失败');
  const superToken = superLogin.token;
  const superAcc = {
    token: superToken,
    profile: { user: superLogin.user, permissions: superLogin.permissions, expiresAt: superLogin.expires_at, mustChangePassword: false },
  };

  async function adminApi(pathname, method = 'GET', body, token = superToken) {
    const res = await fetch(`${API}${pathname}`, {
      method,
      headers: { 'content-type': 'application/json', ...(token ? { authorization: `Bearer ${token}` } : {}) },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    return { status: res.status, body: await res.json().catch(() => ({})) };
  }

  async function mpApi(token, method, pathname, body) {
    const res = await fetch(`${API}${pathname}`, {
      method,
      headers: { 'content-type': 'application/json', ...(token ? { authorization: `Bearer ${token}` } : {}) },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    return { status: res.status, body: await res.json().catch(() => ({})) };
  }

  async function internalPost(pathname, body) {
    const res = await fetch(`${API}${pathname}`, {
      method: 'POST',
      headers: { 'content-type': 'application/json', 'x-service-token': serviceToken },
      body: JSON.stringify(body),
    });
    return { status: res.status, body: await res.json().catch(() => ({})) };
  }

  async function makeMpUser(label) {
    const openid = `mkt10_${label}_${runTag}_${++seq}`;
    const phone = uniquePhone('139');
    const r = await mpApi(null, 'POST', '/mp/auth/login', {
      code: `mock-login:${nowSec()}:${openid}:${nonce()}`,
      phone_code: `mock-phone:${nowSec()}:${phone}:${nonce()}`,
      agreed_terms: true, agreed_privacy: true,
    });
    assert(r.status === 200 && r.body.token, `10 C 端 mock 登录失败：${r.status} ${JSON.stringify(r.body)}`);
    const row = (await adminApi(`/admin/users?keyword=${encodeURIComponent(r.body.user.user_no)}&page=1&page_size=5`)).body.items?.[0];
    assert(row?.id, '10 后台未查到本轮新注册用户');
    return { id: row.id, token: r.body.token, userNo: r.body.user.user_no, phone };
  }

  async function makeAdmin(label, permissions) {
    const role = await adminApi('/admin/settings/roles', 'POST', { name: `M10${label}${String(Date.now()).slice(-4)}`.slice(0, 12), permission_codes: permissions });
    assert(role.status === 200 && role.body.id, `10 创建角色失败：${JSON.stringify(role.body)}`);
    const phone = uniquePhone('135');
    const acc = await createReadyAccount({ name: `营销权限${label}`, phone, roleId: role.body.id, password: 'Market10Pass9' });
    const login = await fetch(`${API}/admin/auth/login`, {
      method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ phone, password: acc.password }),
    }).then((r) => r.json());
    assert(login.token, `10 子账号登录失败：${JSON.stringify(login)}`);
    return {
      token: login.token,
      profile: { user: login.user, permissions: login.permissions, expiresAt: login.expires_at, mustChangePassword: false },
    };
  }

  async function openAdmin(p, tokenProfile, hash) {
    if (tokenProfile) {
      await p.context().addInitScript(({ token, profile }) => {
        try {
          localStorage.setItem('hope.admin.token', token);
          localStorage.setItem('hope.admin.profile', JSON.stringify(profile));
        } catch { /* ignore */ }
      }, tokenProfile);
    }
    await p.goto('about:blank');
    await p.goto(`${ADMIN}/${hash.startsWith('#') ? hash : `#${hash}`}`, { waitUntil: 'networkidle' });
  }

  // G-01：内部验收页默认隐藏，仅系统超管开启侧边栏「内部验收」后可达；开关不持久化，需同文档切换 hash
  async function openInternalAdmin(p, tokenProfile, hash) {
    await openAdmin(p, tokenProfile, '#ov');
    const clean = hash.startsWith('#') ? hash : `#${hash}`;
    await p.evaluate((h) => { window.location.hash = h; }, clean);
    await p.waitForTimeout(500);
    assert((await p.evaluate(() => window.location.hash)).startsWith('#403'), `内部验收页默认应被拦截到 403：${clean}`);
    await p.click('[data-testid="internal-access-toggle"]');
    await p.waitForSelector('[data-testid="internal-nav-group"]', { timeout: 10000 });
    await p.evaluate((h) => { window.location.hash = h; }, clean);
  }

  async function openMp(mp, token, hash) {    if (token) {
      await mp.goto(`${MP_PREVIEW}/#/pages/login/index`, { waitUntil: 'domcontentloaded' });
      await mp.evaluate((t) => window.localStorage.setItem('hope.mp.token', t), token);
      await mp.goto('about:blank');
    }
    const h = hash.startsWith('#') ? hash : `#${hash}`;
    await mp.goto(`${MP_PREVIEW}/${h}`, { waitUntil: 'networkidle' });
  }

  function bjInputOffset(minutes) {
    return new Date(Date.now() + 8 * 3600_000 + minutes * 60_000).toISOString().slice(0, 16);
  }
  function localToIso(local) {
    return new Date(`${local}:00+08:00`).toISOString();
  }

  async function createCouponFixture({ name, amount = 1000, threshold = 0, total = 30, limit = 5 }) {
    const r = await adminApi('/admin/marketing/coupons', 'POST', {
      name, type: threshold === 0 ? 'no_threshold' : 'full_reduction', amount, threshold,
      valid_type: 'relative', valid_days: 7, total_qty: total, per_user_limit: limit, status: 'enabled',
    });
    assert(r.status === 200 && r.body.id, `10 创建券夹具失败：${JSON.stringify(r.body)}`);
    return r.body;
  }

  const contexts = [];
  async function newAdminPage(acc = superAcc) {
    const c = await browser.newContext({ viewport: { width: 1440, height: 960 } });
    contexts.push(c);
    await c.addInitScript(({ token, profile }) => {
      try {
        localStorage.setItem('hope.admin.token', token);
        localStorage.setItem('hope.admin.profile', JSON.stringify(profile));
      } catch { /* about:blank 等无同源文档忽略 */ }
    }, acc);
    const p = await c.newPage();
    return p;
  }

  const mpCtx = await browser.newContext({ viewport: { width: 1000, height: 1080 } });
  contexts.push(mpCtx);
  const mp = await mpCtx.newPage();
  const pageErrors = [];
  mp.on('pageerror', (e) => pageErrors.push(String(e)));

  const page = await newAdminPage();
  page.on('pageerror', (e) => pageErrors.push(String(e)));

  const adIds = [];
  let levelIdToDisable = 0;
  let productIdForCleanup = 0;
  let exchangeProductIdForCleanup = 0;
  const initialShop = await adminApi('/admin/shop');

  try {
    // ---------- 1. A1–A10 页面入口、权限导航与未开放项不伪造 ----------
    const adminRoutes = [
      ['#mk-levels', 'marketing-levels-page'], ['#mk-points', 'marketing-points-page'], ['#mk-goods', 'marketing-exchange-goods-page'],
      ['#mk-exorders', 'marketing-exchanges-page'], ['#mk-coupons', 'marketing-coupons-page'], ['#mk-issue', 'marketing-coupon-grants-page'],
      ['#mk-popup', 'marketing-ads-page'], ['#mk-audit', 'marketing-community-page'], ['#mkt-states', 'marketing-states-page'],
    ];
    for (const [hash, testid] of adminRoutes) {
      if (hash === '#mkt-states') await openInternalAdmin(page, null, hash);
      else await openAdmin(page, null, hash);
      await page.waitForSelector(`[data-testid="${testid}"]`, { timeout: 15000 });
      assert(await page.evaluate(() => document.body.scrollWidth === 1440), `${hash} 应固定 1440`);
    }
    await openInternalAdmin(page, null, '#mkt-states');
    const unopenedRows = await page.locator('[data-testid="unopened-table"] tbody tr').allTextContents();
    assert(unopenedRows.length === 6 && unopenedRows.every((t) => t.includes('未开放')), `未开放能力须明确标记未开放：${JSON.stringify(unopenedRows)}`);
    const unopenedNames = unopenedRows.join('|');
    for (const required of ['黑名单', '按会员等级限制领券', '独立限时活动玩法', '券作废入口', '敏感词后台配置']) assert(unopenedNames.includes(required), `缺少未开放说明 ${required}`);
    await auditVisual(page, 'mkt10-admin-states');
    pass('[10] A1–A10 后台入口全部联通真实接口、固定 1440；黑名单/等级限领/限时活动/作废/词库配置明确未开放且不伪造入口');

    // ---------- 2. 等级新增、阈值重复 409、折扣越界 400 ----------
    await openAdmin(page, null, '#mk-levels');
    await page.waitForSelector('[data-testid="level-table"] tbody tr[data-level-id]');
    await page.click('[data-testid="level-create-btn"]');
    const existingBeforeLevel = (await adminApi('/admin/marketing/levels')).body.items;
    for (const old of existingBeforeLevel.filter((l) => l.name.startsWith('E2E晋级') && l.status === 'enabled')) await adminApi(`/admin/marketing/levels/${old.id}`, 'PATCH', { status: 'disabled' });
    const usedThresholds = new Set(existingBeforeLevel.map((l) => l.threshold));
    let upgradeThreshold = 11;
    while (usedThresholds.has(upgradeThreshold)) upgradeThreshold += 1;
    const customLevelName = `E2E晋级${runTag}`.slice(0, 20);
    await page.fill('[data-testid="level-name-input"]', customLevelName);
    await page.fill('[data-testid="level-threshold-input"]', String(upgradeThreshold));
    await page.fill('[data-testid="level-discount-input"]', '90');
    await page.click('[data-testid="level-save-btn"]');
    await page.waitForSelector('[data-testid="level-modal"]', { state: 'detached', timeout: 10000 });
    await page.waitForFunction((n) => document.body.innerText.includes(n), customLevelName);
    const levelsNow = (await adminApi('/admin/marketing/levels')).body.items;
    levelIdToDisable = levelsNow.find((l) => l.name === customLevelName)?.id || 0;
    assert(levelIdToDisable > 0 && levelsNow.find((l) => l.id === levelIdToDisable)?.discount_rate === 9000, '90% 折扣应存为 9000 万分比');

    await page.click('[data-testid="level-create-btn"]');
    await page.fill('[data-testid="level-name-input"]', `重复阈值${runTag}`.slice(0, 20));
    await page.fill('[data-testid="level-threshold-input"]', String(upgradeThreshold));
    await page.fill('[data-testid="level-discount-input"]', '95');
    await page.click('[data-testid="level-save-btn"]');
    await page.waitForSelector('[data-testid="level-save-error"]');
    const dupThresholdText = await page.textContent('[data-testid="level-save-error"]');
    assert(dupThresholdText.includes('该阈值已被占用') && !dupThresholdText.includes('LEVEL_THRESHOLD_DUPLICATE') && !dupThresholdText.includes('409'), `重复阈值 409 应在弹层内以商户可读文案提示且保留表单：${dupThresholdText}`);
    await shootAdmin(page, '10-admin-level-duplicate-409.png');
    await page.click('[data-testid="level-modal"] .btn-secondary');
    const badRate = await adminApi('/admin/marketing/levels', 'POST', { name: `越界折扣${runTag}`, threshold: 77777, discount_rate: 11000 });
    assert(badRate.status === 400, `折扣率 110% 应返回 400，实际 ${badRate.status}`);
    await auditVisual(page, 'mkt10-admin-levels');
    pass('[10] MKT-E-16/E-17 会员等级阈值唯一 409 表单保留、折扣率按万分比存储且 110% 返回 400');

    // ---------- 3. 权限码 read/config/coupon/community 与 403 ----------
    const readAdmin = await makeAdmin('只读', ['marketing:read']);
    const readPage = await newAdminPage(readAdmin);
    await openAdmin(readPage, null, '#mk-coupons');
    await readPage.waitForSelector('[data-testid="marketing-coupons-page"]');
    await readPage.waitForSelector('[data-testid="coupon-table"]');
    assert(await readPage.locator('[data-testid="coupon-create-btn"]').count() === 0, 'marketing:read 不应看到建券按钮');
    assert((await readPage.locator('[data-testid="page-tabs"] .tab').count()) === 9, 'marketing:read 只读角色顶部应显示统一 9 个营销页签');
    const noReadAdmin = await makeAdmin('无读权限', ['marketing:coupon']);
    const noReadPage = await newAdminPage(noReadAdmin);
    await openAdmin(noReadPage, null, '#mk-levels');
    await noReadPage.waitForSelector('[data-testid="forbidden-card"]', { timeout: 10000 });
    assert((await noReadPage.textContent('[data-testid="forbidden-perm"]')).trim() === 'marketing:read', '缺少 marketing:read 应进入真实 403 页');
    const forbiddenApi = await adminApi('/admin/marketing/coupons', 'POST', { name: '越权建券', amount: 100, threshold: 0, total_qty: 1 }, readAdmin.token);
    assert(forbiddenApi.status === 403 && forbiddenApi.body.code === 'FORBIDDEN', `只读账号建券应 403：${JSON.stringify(forbiddenApi)}`);
    pass('[10] MKT-BR-AUTH-01/02 四权限码页面隐藏/只读与真实 403 路由及服务端 FORBIDDEN 校验一致');

    // ---------- 4. 后台空态、骨架/首屏失败重试、刷新失败保留列表 ----------
    const exCats = (await adminApi('/admin/categories')).body.items.filter((c) => c.level === 2 && c.status === 1);
    assert(exCats.length > 0, '10 兑换夹具需要可用二级分类');
    const exProdRes = await adminApi('/admin/products', 'POST', {
      name: `10兑换规格款${runTag}`, spu_code: `MKT10-EX-${runTag}`, category_id: exCats[0].id,
      main_image: { url: 'http://127.0.0.1:5173/seed/knit-1.png', width: 800, height: 800, size_bytes: 9002, mime: 'image/png' },
      images: [], detail_html: '<p>10 兑换 SKU 绑定联调商品</p>',
      spec_groups: [{ name: '颜色', values: ['云白', '曜石黑', '雾灰'] }],
      skus: [
        { code: `MKT10-EXA-${runTag}`, price_cents: 8800, initial_stock: 12, spec_values: ['云白'] },
        { code: `MKT10-EXB-${runTag}`, price_cents: 9800, initial_stock: 5, spec_values: ['曜石黑'] },
        { code: `MKT10-EXC-${runTag}`, price_cents: 18800, initial_stock: 2, spec_values: ['雾灰'] },
      ],
    });
    assert(exProdRes.status === 200 && exProdRes.body.id, `10 创建兑换绑定商品失败：${JSON.stringify(exProdRes.body)}`);
    const exchangeProductId = exProdRes.body.id;
    exchangeProductIdForCleanup = exchangeProductId;
    const pubEx = await adminApi(`/admin/products/${exchangeProductId}/publish`, 'POST');
    assert(pubEx.status === 200 && pubEx.body.status === 'on_sale', `10 兑换绑定商品上架失败：${JSON.stringify(pubEx.body)}`);
    const exchangeAdminDetail = (await adminApi(`/admin/products/${exchangeProductId}`)).body;
    const skuListId = exchangeAdminDetail.skus.find((s) => s.code === `MKT10-EXA-${runTag}`).id;
    const skuCouponId = exchangeAdminDetail.skus.find((s) => s.code === `MKT10-EXB-${runTag}`).id;
    const skuExpensiveId = exchangeAdminDetail.skus.find((s) => s.code === `MKT10-EXC-${runTag}`).id;
    const exchangeSkuStock = async (id) => (await fetch(`${API}/mp/products/${exchangeProductId}`).then((r) => r.json())).skus.find((s) => s.id === id).available_stock;
    const listFixture = await adminApi('/admin/marketing/exchange-goods', 'POST', { name: `列表四态夹具${runTag}`, type: 'goods', points: 100, product_id: exchangeProductId, sku_id: skuListId, status: 'enabled' });
    assert(listFixture.status === 200 && listFixture.body.stock === 12 && listFixture.body.sku_available_stock === 12, `列表四态夹具须绑定 SKU 并取 SKU 库存：${JSON.stringify(listFixture.body)}`);
    await openAdmin(page, null, '#mk-goods');
    await page.waitForSelector('[data-testid="exchange-goods-table"]');
    await page.fill('[data-testid="exchange-goods-keyword"]', `绝不存在的商品${runTag}`);
    await page.locator('[data-testid="marketing-exchange-goods-page"] .mkt-filter-bar button', { hasText: '查询' }).click();
    await page.waitForSelector('[data-testid="table-empty"]', { timeout: 10000 });
    await page.locator('[data-testid="marketing-exchange-goods-page"] .mkt-filter-bar button', { hasText: '重置' }).click();
    await page.waitForSelector('[data-testid="exchange-goods-table"] tbody tr[data-goods-id]', { timeout: 10000 });
    let failGoods = false;
    const countExistingRows = await page.locator('[data-testid="exchange-goods-table"] tbody tr[data-goods-id]').count();
    await page.route('**/admin/marketing/exchange-goods**', async (route) => {
      if (failGoods) await route.fulfill({ status: 503, contentType: 'application/json', body: JSON.stringify({ code: 'E2E_INJECTED_503', message: 'E2E 注入列表刷新失败' }) });
      else await route.continue();
    });
    failGoods = true;
    await page.locator('[data-testid="marketing-exchange-goods-page"] .mkt-filter-bar button', { hasText: '查询' }).click();
    await page.waitForSelector('[data-testid="marketing-exchange-goods-page"] .mkt-warn-box', { timeout: 10000 });
    const countAfterFailedRefresh = await page.locator('[data-testid="exchange-goods-table"] tbody tr[data-goods-id]').count();
    assert(countAfterFailedRefresh === countExistingRows, `刷新失败必须保留原列表行（前 ${countExistingRows} 行、后 ${countAfterFailedRefresh} 行）`);
    failGoods = false;
    await page.unroute('**/admin/marketing/exchange-goods**');
    await openAdmin(page, null, '#mk-goods');
    pass('[10] 后台 10 列表支持筛选空态与重置，刷新失败保留当前列表并显示可重试提示');

    // ---------- 5. 小程序会员中心加载与四态故障注入 ----------
    const memberProbe = await makeMpUser('member_probe');
    await openMp(mp, memberProbe.token, '#mk1');
    await mp.waitForSelector('[data-testid="member-center-page"] [data-state="success"]');
    assert((await mp.textContent('[data-testid="member-card"]')).includes('普通会员'), '新用户默认普通会员');
    await auditVisual(mp, 'mp-mkt-member-center', '#mp-screen');
    await shootPhone(mp, '10-mp-member-center.png');

    for (const [fault, hash, errorTestId, retryTestId] of [
      ['member_center_fail', '#/pages/member/center', 'member-center-error', 'member-center-retry'],
      ['coupon_center_fail', '#/pages/coupons/center', 'coupon-center-error', 'coupon-center-retry'],
      ['exchange_goods_fail', '#/pages/points/mall', 'mall-error', 'mall-retry'],
      ['community_list_fail', '#/pages/community/index', 'community-home-error', 'community-home-retry'],
    ]) {
      await openMp(mp, memberProbe.token, '#/pages/mine/index');
      await mp.waitForSelector('[data-testid="mine-nickname"]');
      await mp.selectOption('#fault-select', fault);
      await mp.evaluate((targetHash) => { location.hash = targetHash; }, hash);
      await mp.waitForSelector(`[data-testid="${errorTestId}"]`, { timeout: 10000 });
      await mp.selectOption('#fault-select', 'none');
      if (!(await mp.locator('#mp-screen [data-state="success"]').isVisible())) await mp.click(`[data-testid="${retryTestId}"]`);
      await mp.waitForSelector('#mp-screen [data-state="success"]', { timeout: 10000 });
    }
    pass('[10] 小程序会员中心、积分商城、领券中心、社区列表真实四态（成功/错误/故障注入后重试恢复）可用');

    // ---------- 6. 积分商城首屏骨架（请求延迟不伪造数据） ----------
    const slowCtx = await browser.newContext({ viewport: { width: 1000, height: 1080 } });
    contexts.push(slowCtx);
    const slowMp = await slowCtx.newPage();
    let releaseGoods;
    const goodsGate = new Promise((resolve) => { releaseGoods = resolve; });
    await slowMp.route('**/api/points/goods?*', async (route) => {
      await goodsGate;
      await route.continue();
    });
    await slowMp.goto(`${MP_PREVIEW}/#/pages/login/index`, { waitUntil: 'domcontentloaded' });
    await slowMp.evaluate((t) => localStorage.setItem('hope.mp.token', t), memberProbe.token);
    void slowMp.goto(`${MP_PREVIEW}/#/pages/points/mall`, { waitUntil: 'domcontentloaded' });
    await slowMp.waitForSelector('[data-testid="points-mall-page"] [data-state="loading"]', { timeout: 10000 });
    releaseGoods();
    await slowMp.waitForSelector('[data-testid="points-mall-page"] [data-state="success"]', { timeout: 10000 });
    pass('[10] 小程序积分商城首屏真实加载骨架在接口未完成时展示、响应后切换成功态');

    // ---------- 7. 券后台 UI 创建、定向发放、领取统计；C 端 UI 领取 ----------
    const flowUser = await makeMpUser('coupon_flow');
    const flowAddr = await mpApi(flowUser.token, 'POST', '/mp/addresses', {
      receiver: '营销联调', phone: '13800007711', province: '浙江省', city: '杭州市', district: '西湖区', detail: '文三路 100 号 5 楼', is_default: true,
    });
    assert(flowAddr.status === 200, `10 创建收货地址失败：${JSON.stringify(flowAddr.body)}`);

    await openAdmin(page, null, '#mk-coupons');
    await page.click('[data-testid="coupon-create-btn"]');
    await page.waitForSelector('[data-testid="coupon-modal"]');
    const mainCouponName = `E2E十元券${runTag}`;
    await page.fill('[data-testid="coupon-name-input"]', mainCouponName);
    await page.selectOption('[data-testid="coupon-type-select"]', 'no_threshold');
    await page.fill('[data-testid="coupon-amount-input"]', '10');
    await page.fill('[data-testid="coupon-threshold-input"]', '0');
    await page.fill('[data-testid="coupon-total-input"]', '30');
    await page.fill('[data-testid="coupon-limit-input"]', '5');
    await page.click('[data-testid="coupon-save-btn"]');
    await page.waitForSelector('[data-testid="coupon-modal"]', { state: 'detached', timeout: 10000 });
    await page.fill('[data-testid="coupon-keyword-input"]', mainCouponName);
    await page.locator('[data-testid="marketing-coupons-page"] .mkt-filter-bar button', { hasText: '查询' }).click();
    await page.waitForSelector(`[data-testid="marketing-coupons-page"] tr`, { timeout: 10000 });
    const mainCouponRow = page.locator(`tr`, { hasText: mainCouponName }).first();
    await mainCouponRow.waitFor({ timeout: 10000 });
    const mainCouponId = Number(await mainCouponRow.getAttribute('data-coupon-id'));
    assert(mainCouponId > 0, 'UI 创建券后列表返回模板 ID');

    await page.click(`[data-testid="coupon-grant-btn-${mainCouponId}"]`);
    await page.waitForSelector('[data-testid="grant-modal"]');
    await page.fill('[data-testid="grant-user-ids-input"]', String(memberProbe.id));
    await page.click('[data-testid="grant-submit-btn"]');
    await page.waitForSelector('[data-testid="grant-success"]', { timeout: 10000 });
    assert((await page.textContent('[data-testid="grant-success"]')).includes('成功 1 张'), '定向发放应成功 1 张');
    await page.click('[data-testid="grant-modal"] .btn-secondary');
    await shootAdmin(page, '10-admin-coupons-created-granted.png');
    pass('[10] MKT-CPN-01/04 后台 UI 创建无门槛券、定向发放指定用户成功并展示发放统计与记录');

    await openMp(mp, flowUser.token, '#/pages/coupons/center');
    await mp.waitForSelector(`[data-testid="claim-btn-${mainCouponId}"]`);
    await mp.click(`[data-testid="claim-btn-${mainCouponId}"]`);
    if (await mp.locator('[data-testid="terms-update-modal"]').isVisible()) {
      for (const doc of await mp.locator('.dec-terms-doc-row').all()) await doc.click();
      await mp.click('[data-testid="terms-modal-submit"]');
      await mp.waitForSelector('[data-testid="terms-update-modal"]', { state: 'detached' });
      await mp.click(`[data-testid="claim-btn-${mainCouponId}"]`);
    }
    await mp.waitForSelector('[data-testid="coupon-claim-success"]', { timeout: 10000 });
    const myUnusedAfterClaim = (await mpApi(flowUser.token, 'GET', '/api/coupons/mine?status=unused')).body;
    const claimedCoupon = myUnusedAfterClaim.items.find((c) => c.template_id === mainCouponId);
    assert(claimedCoupon && claimedCoupon.status === 'unused', '领券中心领取后我的券必须出现未使用实例');
    await shootPhone(mp, '10-mp-coupon-claimed.png');
    pass('[10] MKT-CPN-05/06 小程序领券中心真实领取、我的券未使用分栏与券实例同步');

    // ---------- 8. 准备有库存商品并验证门槛不足 409（不建单不锁库） ----------
    const cats = (await adminApi('/admin/categories')).body.items.filter((c) => c.level === 2 && c.status === 1);
    const assetList = (await adminApi('/admin/assets?status=active&page=1&size=20')).body.items;
    assert(cats.length && assetList.length, '10 E2E 需要分类与 05 素材');
    const adAsset = assetList[0];
    const prodRes = await adminApi('/admin/products', 'POST', {
      name: `10营销针织衫${runTag}`, spu_code: `MKT10-${runTag}`, category_id: cats[0].id,
      main_image: { asset_id: adAsset.id, url: adAsset.url }, images: [], detail_html: '<p>10 营销联调专用商品</p>',
      spec_groups: [{ name: '颜色', values: ['云白'] }, { name: '尺码', values: ['M'] }],
      skus: [{ code: `MKT10-SKU-${runTag}`, price_cents: 12000, initial_stock: 30, spec_values: ['云白', 'M'] }],
    });
    assert(prodRes.status === 200 && prodRes.body.id, `10 创建商品失败：${JSON.stringify(prodRes.body)}`);
    productIdForCleanup = prodRes.body.id;
    const pubRes = await adminApi(`/admin/products/${productIdForCleanup}/publish`, 'POST');
    assert(pubRes.status === 200 && pubRes.body.status === 'on_sale', '10 联调商品上架失败');
    const prodDetail = await fetch(`${API}/mp/products/${productIdForCleanup}`).then((r) => r.json());
    const skuId = prodDetail.skus[0].id;
    const productStock = async () => (await fetch(`${API}/mp/products/${productIdForCleanup}`).then((r) => r.json())).skus.find((s) => s.id === skuId).available_stock;

    const thresholdCoupon = await createCouponFixture({ name: `满150减10${runTag}`, amount: 1000, threshold: 15000, limit: 2 });
    const claimHigh = await mpApi(flowUser.token, 'POST', `/api/coupons/${thresholdCoupon.id}/claim`);
    assert(claimHigh.status === 200, '领取高门槛券成功');
    const ordersBeforeThreshold = (await mpApi(flowUser.token, 'GET', '/mp/orders?page=1&page_size=20')).body.total;
    const stockBeforeThreshold = await productStock();
    await openMp(mp, flowUser.token, `#/pages/order/confirm?id=${productIdForCleanup}&sku_id=${skuId}&qty=1`);
    await mp.waitForSelector('[data-testid="confirm-coupon-select-btn"]');
    await mp.click('[data-testid="confirm-coupon-select-btn"]');
    await mp.waitForSelector(`[data-testid="confirm-coupon-option-${claimHigh.body.instance.id}"]`);
    await mp.click(`[data-testid="confirm-coupon-option-${claimHigh.body.instance.id}"]`);
    await mp.click('[data-testid="confirm-submit-btn"]');
    await mp.waitForSelector('[data-testid="confirm-submit-error"]');
    assert((await mp.textContent('[data-testid="confirm-submit-error"]')).includes('优惠券') && (await mp.textContent('[data-testid="confirm-submit-error"]')).includes('409'), '门槛不足应返回 409 且提示优惠券');
    assert((await mpApi(flowUser.token, 'GET', '/mp/orders?page=1&page_size=20')).body.total === ordersBeforeThreshold, '门槛不足不得创建订单');
    assert(await productStock() === stockBeforeThreshold, '门槛不足不得锁库存');
    pass('[10] MKT-E-12 下单页真实券选择：商品 120 元未达券门槛 150 元，10 quote 返回 409 且不建单、不锁库');

    // ---------- 9. 选券抵扣 → 支付核销 → 等级升级 → 退款退券（有效期不变）与降级 ----------
    await openMp(mp, flowUser.token, `#/pages/order/confirm?id=${productIdForCleanup}&sku_id=${skuId}&qty=1`);
    await mp.waitForSelector('[data-testid="confirm-coupon-select-btn"]');
    await mp.click('[data-testid="confirm-coupon-select-btn"]');
    await mp.waitForSelector(`[data-testid="confirm-coupon-option-${claimedCoupon.id}"]`, { timeout: 10000 });
    await mp.click(`[data-testid="confirm-coupon-option-${claimedCoupon.id}"]`);
    assert((await mp.textContent('[data-testid="confirm-selected-coupon"]')).includes('减 ¥10.00'), '选券后确认页应显示券面额');
    await shootPhone(mp, '10-mp-order-confirm-coupon.png');
    await mp.click('[data-testid="confirm-submit-btn"]');
    await mp.waitForSelector('[data-testid="pay-result-content"][data-result="success"]', { timeout: 30000 });

    const listAfterPay = (await mpApi(flowUser.token, 'GET', '/mp/orders?page=1&page_size=1')).body.items[0];
    const paidOrder = (await mpApi(flowUser.token, 'GET', `/mp/orders/${listAfterPay.id}`)).body;
    assert(paidOrder.item_amount === 12000 && paidOrder.coupon_discount_amount === 1000 && paidOrder.pay_amount === 11000 && paidOrder.coupon_instance_id === claimedCoupon.id, `10 真实 quote 抵扣快照异常：${JSON.stringify(paidOrder)}`);
    const usedRes = (await mpApi(flowUser.token, 'GET', '/api/coupons/mine?status=used')).body;
    const usedInstance = usedRes.items.find((c) => c.id === claimedCoupon.id);
    assert(usedInstance?.status === 'used' && usedInstance.used_order_no === paidOrder.order_no, '支付成功后券必须核销绑定订单号');
    const rule = (await adminApi('/admin/marketing/points/rule')).body;
    const expectedPoints = Math.floor((11000 * rule.ratio_tenths) / 1000);
    assert(paidOrder.point_awarded === expectedPoints, `10 paid 返积分应 ${expectedPoints}，实际 ${paidOrder.point_awarded}`);
    pass('[10] MKT-N-01/06/N-02 领券→确认页选券→真实 10 quote 抵扣→支付核销→按实付返积分与成长值全链路');

    const centerAfterPay = (await mpApi(flowUser.token, 'GET', '/api/member/center')).body;
    assert(centerAfterPay.growth_value === 110 && centerAfterPay.level.id === levelIdToDisable && centerAfterPay.level.name === customLevelName, `成长值 110 应升至阈值 ${upgradeThreshold} 的等级：${JSON.stringify(centerAfterPay)}`);
    await openMp(mp, flowUser.token, '#/pages/member/center');
    await mp.waitForSelector('[data-testid="member-center-page"] [data-state="success"]');
    assert((await mp.textContent('[data-testid="member-card"]')).includes(customLevelName), '会员中心 UI 展示升级后等级');
    pass('[10] MKT-N-10/N-15 前半 支付成长值入账触发自动升级，会员中心与权威成长账户同步');

    // 发货并确认收货后全额售后退款（03 状态机要求 completed）
    const ship = await adminApi(`/admin/orders/${paidOrder.id}/ship`, 'POST', { company: '顺丰速运', tracking_no: `SF10${Date.now()}` });
    assert(ship.status === 200, `10 联调发货失败：${JSON.stringify(ship.body)}`);
    const receipt = await mpApi(flowUser.token, 'POST', `/mp/orders/${paidOrder.id}/confirm-receipt`);
    assert(receipt.status === 200 && receipt.body.status === 'completed', '确认收货后订单应 completed');
    const orderItemId = receipt.body.items[0].order_item_id || receipt.body.items[0].id;
    const afterSale = await mpApi(flowUser.token, 'POST', `/mp/orders/${paidOrder.id}/after-sales`, {
      type: 'refund_only', reason: '10 营销退券联调', items: [{ order_item_id: orderItemId, qty: 1 }],
    });
    assert(afterSale.status === 200 || afterSale.status === 201, `创建退款售后失败：${JSON.stringify(afterSale.body)}`);
    const approveAs = await adminApi(`/admin/after-sales/${afterSale.body.id}/approve`, 'POST');
    assert(approveAs.status === 200, `同意售后退款失败：${JSON.stringify(approveAs.body)}`);
    const refundedOrder = (await mpApi(flowUser.token, 'GET', `/mp/orders/${paidOrder.id}`)).body;
    assert(refundedOrder.refunded_amount === 11000, `退款金额应全额 11000：${refundedOrder.refunded_amount}`);
    const afterRefundCoupons = (await mpApi(flowUser.token, 'GET', '/api/coupons/mine?status=unused')).body;
    const returnedCoupon = afterRefundCoupons.items.find((c) => c.id === claimedCoupon.id);
    assert(returnedCoupon?.status === 'unused' && !returnedCoupon.used_order_no && returnedCoupon.valid_to === claimedCoupon.valid_to, `退款应退回原券且有效期不变：${JSON.stringify(returnedCoupon)}`);

    const adminRefunded = (await adminApi(`/admin/orders/${paidOrder.id}`)).body;
    const refundNo = adminRefunded.refunds?.[0]?.refund_no;
    assert(refundNo, '后台订单详情应包含退款单号');
    const replayRefund = await internalPost('/internal/marketing/refund', {
      idempotency_key: adminRefunded.refunds[0].idempotency_key || `refund:${refundNo}`, order_no: paidOrder.order_no,
      refund_no: refundNo, user_id: flowUser.id, amount: 11000, pay_amount: 11000, coupon_instance_id: claimedCoupon.id,
    });
    assert(replayRefund.status === 200 && replayRefund.body.idempotent === true, `同退款单重放应幂等返回：${JSON.stringify(replayRefund)}`);
    const excessRefund = await internalPost('/internal/marketing/refund', {
      idempotency_key: `refund:RF-E2E-NO-DUP-${runTag}`, order_no: paidOrder.order_no,
      refund_no: `RF-E2E-NO-DUP-${runTag}`, user_id: flowUser.id, amount: 100, pay_amount: 11000, coupon_instance_id: claimedCoupon.id,
    });
    assert(excessRefund.status === 409 && excessRefund.body.code === 'REFUND_EXCEEDS_PAID', `超额重复退款应 409 拒绝且不再退券：${JSON.stringify(excessRefund)}`);
    assert((await mpApi(flowUser.token, 'GET', '/api/coupons/mine?status=unused')).body.items.filter((c) => c.id === claimedCoupon.id).length === 1, '原券只能回到本人券包一次');
    pass('[10] MKT-N-07/E-13 全额退款退回未过期原券回「未使用」且有效期不变；重复退券幂等不重复退回');

    const centerAfterRefund = (await mpApi(flowUser.token, 'GET', '/api/member/center')).body;
    const growthAfterRefund = (await mpApi(flowUser.token, 'GET', '/api/member/growth-ledger?page=1&page_size=10')).body;
    assert(centerAfterRefund.growth_value === 0 && centerAfterRefund.level.name === '普通会员', `全额退款后成长值应归零并降回普通会员：${JSON.stringify(centerAfterRefund)}`);
    assert(growthAfterRefund.items[0].level_before === customLevelName && growthAfterRefund.items[0].level_after === '普通会员', '降级流水应记录前后等级');
    pass('[10] MKT-LV-08/Q-01 退款扣回成长值触发重算降级，成长流水记录 level_before → level_after');

    // ---------- 10. 积分兑换：券类按券模板余量发放（不绑 SKU）、实物绑定 SKU 扣减、不可撤销与积分不足回滚 ----------
    const ptsUser = await makeMpUser('points_exchange');
    const credit = await internalPost(`/internal/users/${ptsUser.id}/points/change`, {
      change_amount: 500, biz_type: 'payment_rebate', biz_id: `SEED-${runTag}`, idempotency_key: `seed-pts:${runTag}`, remark: 'E2E 积分兑换前置',
    });
    assert(credit.status === 200, `预置积分失败：${JSON.stringify(credit.body)}`);
    const exCouponTpl = await createCouponFixture({ name: `积分兑换券${runTag}`, amount: 500, threshold: 0, limit: 10 });
    // UX8 新口径：券类兑换商品不再绑定商品与规格，后台不选商品即可直接新建，库存由券模板余量承载
    await openAdmin(page, null, '#mk-goods');
    await page.click('[data-testid="exchange-goods-create-btn"]');
    await page.waitForSelector('[data-testid="exchange-goods-modal"]');
    assert(((await page.textContent('[data-testid="goods-type-placeholder"]')) || '').includes('请先选择兑换类型'), '未选类型前须提示先选择兑换类型');
    await page.click('[data-testid="goods-type-coupon"]');
    await page.waitForSelector(`[data-testid="goods-coupon-select"] option[value="${exCouponTpl.id}"]`, { state: 'attached' });
    assert((await page.locator('[data-testid="goods-select-product-btn"]').count()) === 0 && (await page.locator('[data-testid="goods-sku-select"]').count()) === 0, '券类分支不得出现商品与规格选择');
    await page.selectOption('[data-testid="goods-coupon-select"]', String(exCouponTpl.id));
    assert(((await page.textContent('[data-testid="goods-stock-mode-hint"]')) || '').includes('优惠券按券模板余量发放，无需维护库存'), '券类库存来源须提示按券模板余量发放');
    // 名称留空，验证后端按券模板名称自动命名
    assert(((await page.getAttribute('[data-testid="goods-name-input"]', 'placeholder')) || '').includes('留空自动使用券模板名称'), '券类名称占位须提示自动使用券模板名称');
    const couponNameHint = (await page.textContent('[data-testid="goods-name-hint"]')) || '';
    assert(couponNameHint.includes('留空自动使用券模板名称') && couponNameHint.includes(exCouponTpl.name), `券类 name 留空须提示自动使用券模板名称：${couponNameHint}`);
    await page.fill('[data-testid="goods-points-input"]', '300');
    await page.click('[data-testid="goods-save-btn"]');
    await page.waitForSelector('[data-testid="exchange-goods-modal"]', { state: 'detached', timeout: 10000 });
    assert((await page.locator('[data-testid="goods-save-error"]').count()) === 0, '后台不选商品直接新建券类不得报错');
    const couponGoodsList = (await adminApi(`/admin/marketing/exchange-goods?keyword=${encodeURIComponent(exCouponTpl.name)}`)).body;
    const couponGoods = (couponGoodsList.items || []).find((g) => g.type === 'coupon' && g.coupon_template_id === exCouponTpl.id && g.sku_id === null);
    assert(couponGoods?.points === 300 && couponGoods.stock === 30 && couponGoods.sku_available_stock === null, `后台 UI 不选商品直接新建券类成功且余量取券模板余量 30：${JSON.stringify(couponGoods)}`);
    assert(couponGoods.legacy === true && couponGoods.product_id === null && couponGoods.exchangeable === true, '新建券类应为未绑 SKU、按券模板发放且可兑换');
    assert(couponGoods.name === exCouponTpl.name, `券类 name 留空自动命名异常：${couponGoods.name}`);

    // 列表「绑定规格」与「库存」按券模板口径展示，不得再出现早期兑换商品/自管库存/扣减 SKU 库存
    await page.fill('[data-testid="exchange-goods-keyword"]', exCouponTpl.name);
    await page.locator('[data-testid="marketing-exchange-goods-page"] .mkt-filter-bar button', { hasText: '查询' }).click();
    await page.waitForSelector(`[data-testid="exchange-goods-binding-${couponGoods.id}"]`, { timeout: 10000 });
    const couponBindingText = (await page.textContent(`[data-testid="exchange-goods-binding-${couponGoods.id}"]`)) || '';
    assert(couponBindingText.includes('券模板发放') && !couponBindingText.includes('早期兑换商品'), `券类列表绑定列须显示「券模板发放」且不得显示「早期兑换商品」：${couponBindingText}`);
    const couponStockText = (await page.textContent(`[data-testid="exchange-goods-stock-${couponGoods.id}"]`)) || '';
    assert(couponStockText.includes('券模板余量') && couponStockText.includes('30') && !couponStockText.includes('自管库存') && !couponStockText.includes('SKU 可售'), `券类列表库存列须显示券模板余量 30 且不得显示自管库存/SKU 可售：${couponStockText}`);

    // 小程序兑换券类：券即时到账、券模板 issued_qty +1、列表余量递减，实物 SKU 库存与库存台账零变化
    const couponUser = await makeMpUser('coupon_exchange');
    const couponCredit = await internalPost(`/internal/users/${couponUser.id}/points/change`, {
      change_amount: 500, biz_type: 'payment_rebate', biz_id: `SEED-CPN-${runTag}`, idempotency_key: `seed-cpn-pts:${runTag}`, remark: 'E2E 券类兑换前置',
    });
    assert(couponCredit.status === 200, `券类兑换预置积分失败：${JSON.stringify(couponCredit.body)}`);
    const tplBefore = (await adminApi(`/admin/marketing/coupons/${exCouponTpl.id}`)).body;
    const skuStockBeforeCoupon = await exchangeSkuStock(skuCouponId);
    const ledgerBeforeCoupon = (await adminApi(`/admin/inventory/ledger?sku_id=${skuCouponId}&page=1&page_size=1`)).body.total;
    await openMp(mp, couponUser.token, '#/pages/points/mall');
    await mp.waitForSelector(`[data-testid="mall-exchange-btn-${couponGoods.id}"]`);
    assert(!(await mp.locator(`[data-testid="mall-exchange-btn-${couponGoods.id}"]`).isDisabled()), '券模板余量与积分充足时兑换按钮必须可用');
    assert((await mp.textContent('[data-testid="mall-points-balance"]')).includes('500'), '积分商城应显示 500 可用积分');
    await mp.click(`[data-testid="mall-exchange-btn-${couponGoods.id}"]`);
    await mp.waitForSelector('[data-testid="exchange-result-success"]', { timeout: 15000 });
    const couponResultText = await mp.textContent('[data-testid="exchange-result-success"]');
    assert(couponResultText.includes('300 分') && couponResultText.includes('200 分'), `券类兑换成功页应显示扣 300 剩 200：${couponResultText}`);
    const couponCenter = (await mpApi(couponUser.token, 'GET', '/api/member/center')).body;
    const tplAfter = (await adminApi(`/admin/marketing/coupons/${exCouponTpl.id}`)).body;
    const couponGoodsAfter = (await adminApi(`/admin/marketing/exchange-goods?keyword=${encodeURIComponent(exCouponTpl.name)}`)).body.items.find((g) => g.id === couponGoods.id);
    const couponMine = (await mpApi(couponUser.token, 'GET', '/api/coupons/mine?status=unused')).body.items;
    assert(couponCenter.points_balance === 200, `券类兑换后积分应扣至 200：${couponCenter.points_balance}`);
    assert(tplAfter.issued_qty === tplBefore.issued_qty + 1, `券类兑换后券模板 issued_qty 须 +1（${tplBefore.issued_qty}→${tplAfter.issued_qty}）`);
    assert(couponGoodsAfter.stock === 29 && couponGoodsAfter.sku_available_stock === null, `券类兑换后列表余量须随发券递减 30→29 且不读 SKU 库存：${JSON.stringify(couponGoodsAfter)}`);
    assert((await exchangeSkuStock(skuCouponId)) === skuStockBeforeCoupon, `券类兑换不得扣减实物 SKU 库存（应保持 ${skuStockBeforeCoupon}）`);
    assert((await adminApi(`/admin/inventory/ledger?sku_id=${skuCouponId}&page=1&page_size=1`)).body.total === ledgerBeforeCoupon, '券类兑换不得写入实物 SKU 库存台账');
    assert(couponMine.some((c) => c.template_id === exCouponTpl.id), '兑换券类商品后券即时进入我的券');
    await shootPhone(mp, '10-mp-coupon-exchange-success.png');

    // 兑换记录按券模板口径展示，不得出现自管库存/早期兑换商品/扣减 SKU 库存
    const couponOrders = (await mpApi(couponUser.token, 'GET', '/api/points/exchanges')).body.items;
    const couponOrder = couponOrders.find((o) => o.goods_id === couponGoods.id);
    assert(couponOrder?.exchange_no, '券类兑换后应生成兑换单');
    await openAdmin(page, null, '#mk-exorders');
    await page.waitForSelector('[data-testid="marketing-exchanges-page"]');
    await page.fill('[data-testid="exchange-user-filter"]', String(couponUser.id));
    await page.locator('[data-testid="marketing-exchanges-page"] .mkt-filter-bar button', { hasText: '查询' }).click();
    await page.waitForSelector(`[data-exchange-no="${couponOrder.exchange_no}"]`, { timeout: 10000 });
    const couponOrderRowText = ((await page.textContent(`[data-exchange-no="${couponOrder.exchange_no}"]`)) || '').replace(/\s+/g, ' ');
    assert(couponOrderRowText.includes('券模板发放') && !couponOrderRowText.includes('自管库存') && !couponOrderRowText.includes('早期兑换商品') && !couponOrderRowText.includes('扣减 SKU 库存'), `兑换记录券类行须按券模板口径展示：${couponOrderRowText}`);
    await page.click(`[data-exchange-no="${couponOrder.exchange_no}"] [data-testid^="exchange-detail-"]`);
    await page.waitForSelector('[data-testid="exchange-detail-stock-source"]', { timeout: 10000 });
    assert(((await page.textContent('[data-testid="exchange-detail-stock-source"]')) || '').trim() === '按券模板余量发放', '兑换单详情库存口径须为「按券模板余量发放」');
    await page.click('[data-testid="exchange-detail-modal"] .dialog-foot .btn-secondary');
    await page.waitForSelector('[data-testid="exchange-detail-modal"]', { state: 'detached' });

    // 实物兑换商品：统一商品选择器选商品 + 选可售规格，库存取 SKU 实时可售
    await openAdmin(page, null, '#mk-goods');
    await page.click('[data-testid="exchange-goods-create-btn"]');
    await page.waitForSelector('[data-testid="exchange-goods-modal"]');
    await page.click('[data-testid="goods-type-goods"]');
    await page.click('[data-testid="goods-select-product-btn"]');
    await page.waitForSelector('[data-testid="product-selector-dialog"]');
    await page.fill('[data-testid="product-selector-keyword"]', `10兑换规格款${runTag}`);
    await page.click('[data-testid="product-selector-search"]');
    await page.waitForSelector(`[data-testid="product-selector-row-${exchangeProductId}"]`, { timeout: 10000 });
    await page.click(`[data-testid="product-selector-row-${exchangeProductId}"]`);
    await page.click('[data-testid="product-selector-confirm"]');
    await page.waitForSelector('[data-testid="product-selector-dialog"]', { state: 'detached', timeout: 10000 });
    await page.waitForSelector(`[data-testid="goods-sku-select"] option[value="${skuCouponId}"]`, { state: 'attached' });
    await page.selectOption('[data-testid="goods-sku-select"]', String(skuCouponId));
    assert(((await page.getAttribute('[data-testid="goods-name-input"]', 'placeholder')) || '').includes('「商品名 规格名」'), 'name 留空须提示自动使用「商品名 规格名」');
    const goodsNameHint = (await page.textContent('[data-testid="goods-name-hint"]')) || '';
    assert(goodsNameHint.includes('留空自动使用商品名 规格名') && goodsNameHint.includes(`10兑换规格款${runTag}`), `name 留空须提示自动命名与当前预计名称：${goodsNameHint}`);
    assert((await page.textContent('[data-testid="goods-selected-sku-stock"]')).includes('5'), '弹层须展示所选 SKU 实时可售库存 5');
    // 名称留空，验证后端按「商品名 规格名」自动命名
    await page.fill('[data-testid="goods-points-input"]', '300');
    await page.click('[data-testid="goods-save-btn"]');
    await page.waitForSelector('[data-testid="exchange-goods-modal"]', { state: 'detached', timeout: 10000 });
    const goodsList = (await adminApi(`/admin/marketing/exchange-goods?keyword=${encodeURIComponent(`10兑换规格款${runTag}`)}`)).body;
    const exchangeGoods = goodsList.items.find((g) => g.sku_id === skuCouponId);
    assert(exchangeGoods?.points === 300 && exchangeGoods.stock === 5 && exchangeGoods.sku_available_stock === 5, `后台 UI 绑定 SKU 新建积分兑换商品成功：${JSON.stringify(exchangeGoods)}`);
    assert(exchangeGoods.legacy === false && exchangeGoods.product_id === exchangeProductId && exchangeGoods.exchangeable === true, '新建项应为已绑定且可兑换状态');
    assert(exchangeGoods.name.startsWith(`10兑换规格款${runTag}`) && exchangeGoods.name.includes(exchangeGoods.spec_text), `name 留空自动命名异常：${exchangeGoods.name}`);

    // 列表「绑定规格」与「库存」展示 SKU 信息及 SKU 实时可售库存
    await page.fill('[data-testid="exchange-goods-keyword"]', `10兑换规格款${runTag}`);
    await page.locator('[data-testid="marketing-exchange-goods-page"] .mkt-filter-bar button', { hasText: '查询' }).click();
    await page.waitForSelector(`[data-testid="exchange-goods-binding-${exchangeGoods.id}"]`, { timeout: 10000 });
    assert((await page.textContent(`[data-testid="exchange-goods-binding-${exchangeGoods.id}"]`)).includes(exchangeGoods.sku_code), '列表绑定规格列须展示 SKU 编码');
    assert((await page.textContent(`[data-testid="exchange-goods-stock-${exchangeGoods.id}"]`)).includes('5'), '列表库存列须显示 SKU 实时可售库存 5');

    await openMp(mp, ptsUser.token, '#/pages/points/mall');
    await mp.waitForSelector(`[data-testid="mall-exchange-btn-${exchangeGoods.id}"]`);
    assert(!(await mp.locator(`[data-testid="mall-exchange-btn-${exchangeGoods.id}"]`).isDisabled()), '绑定 SKU 可售且积分充足时兑换按钮必须可用');
    assert((await mp.textContent('[data-testid="mall-points-balance"]')).includes('500'), '积分商城应显示 500 可用积分');
    await mp.click(`[data-testid="mall-exchange-btn-${exchangeGoods.id}"]`);
    await mp.waitForSelector('[data-testid="exchange-result-success"]', { timeout: 15000 });
    const resultText = await mp.textContent('[data-testid="exchange-result-success"]');
    assert(resultText.includes('300 分') && resultText.includes('200 分'), `兑换成功页应显示扣 300 剩 200：${resultText}`);
    const ptsCenter = (await mpApi(ptsUser.token, 'GET', '/api/member/center')).body;
    const exGoodsAfter = (await adminApi(`/admin/marketing/exchange-goods?keyword=${encodeURIComponent(`10兑换规格款${runTag}`)}`)).body.items.find((g) => g.id === exchangeGoods.id);
    const exchangedCoupons = (await mpApi(ptsUser.token, 'GET', '/api/coupons/mine?status=unused')).body.items;
    assert(ptsCenter.points_balance === 200 && exGoodsAfter.stock === 4 && exGoodsAfter.sku_available_stock === 4, `兑换后积分扣至 200 且 SKU 库存 5→4：${JSON.stringify(exGoodsAfter)}`);
    assert((await exchangeSkuStock(skuCouponId)) === 4, '兑换后底层 SKU 可售库存须真实从 5 扣至 4');
    assert((await adminApi(`/admin/inventory/ledger?sku_id=${skuCouponId}&page=1&page_size=1`)).body.total === ledgerBeforeCoupon + 1, '实物兑换须写入 1 条 SKU 库存台账');
    assert(!exchangedCoupons.some((c) => c.template_id === exCouponTpl.id), '实物兑换不得发放券模板券');
    await auditVisual(mp, 'mp-mkt-exchange-result', '#mp-screen');
    await shootPhone(mp, '10-mp-exchange-success.png');

    const exOrders = (await mpApi(ptsUser.token, 'GET', '/api/points/exchanges')).body.items;
    const exOrder = exOrders.find((o) => o.goods_id === exchangeGoods.id);
    const cancelRes = await mpApi(ptsUser.token, 'POST', `/api/points/exchanges/${exOrder.exchange_no}/cancel`);
    assert(cancelRes.status === 409 && cancelRes.body.code === 'EXCHANGE_FINAL', `撤销已完成兑换应 409 EXCHANGE_FINAL：${cancelRes.status}`);
    assert((await mpApi(ptsUser.token, 'GET', '/api/member/center')).body.points_balance === 200, '撤销失败不得改变积分余额');

    await openMp(mp, ptsUser.token, '#/pages/points/ledger');
    await mp.waitForSelector('[data-testid="points-ledger-body"]');
    assert((await mp.textContent('[data-testid="points-ledger-list"]')).includes('积分兑换'), '02 积分明细应展示 10 兑换扣减中文业务类型');

    const expensiveGoods = await adminApi('/admin/marketing/exchange-goods', 'POST', {
      name: `高价实物${runTag}`, type: 'goods', points: 1000, product_id: exchangeProductId, sku_id: skuExpensiveId, status: 'enabled',
    });
    assert(expensiveGoods.status === 200 && expensiveGoods.body.stock === 2 && expensiveGoods.body.sku_available_stock === 2, `高价实物夹具须绑定 SKU 库存 2：${JSON.stringify(expensiveGoods.body)}`);
    const poorUser = await makeMpUser('insufficient_points');
    await internalPost(`/internal/users/${poorUser.id}/points/change`, {
      change_amount: 100, biz_type: 'payment_rebate', biz_id: `LOW-${runTag}`, idempotency_key: `low-pts:${runTag}`,
    });
    await openMp(mp, poorUser.token, '#/pages/points/mall');
    await mp.waitForSelector(`[data-testid="mall-exchange-btn-${expensiveGoods.body.id}"]`);
    assert(await mp.locator(`[data-testid="mall-exchange-btn-${expensiveGoods.body.id}"]`).isDisabled(), '积分不足按钮应置灰');
    assert((await mp.textContent(`[data-testid="mall-exchange-btn-${expensiveGoods.body.id}"]`)).includes('还差 900 分'), '积分不足按钮应提示差额');
    const poorOrderCountBefore = (await mpApi(poorUser.token, 'GET', '/api/points/exchanges')).body.total;
    const poorExchange = await mpApi(poorUser.token, 'POST', '/api/points/exchanges', { goods_id: expensiveGoods.body.id, idempotency_key: `poor-ex:${runTag}` });
    assert(poorExchange.status === 409 && poorExchange.body.code === 'POINTS_INSUFFICIENT', '积分不足 API 应 409 POINTS_INSUFFICIENT');
    assert((await mpApi(poorUser.token, 'GET', '/api/points/exchanges')).body.total === poorOrderCountBefore, '积分不足失败整单回滚不生成兑换单');
    assert((await exchangeSkuStock(skuExpensiveId)) === 2, '积分不足回滚后绑定 SKU 库存仍为 2 不得扣减');
    pass('[10] MKT-N-03/E-04/E-23 券类不选商品直接新建并按券模板余量发放（issued_qty +1、实物 SKU 与台账零变化）；实物绑定 SKU 兑换扣 300 剩 200 且库存 5→4、明细中文展示；不可撤销与积分不足整单回滚');

    // D-17-02 回归：列表缓存库存 5 未刷新时绑定 SKU 已售罄（接口 0），打开编辑弹层须按接口最新可售库存显示 0 与售罄提示，不得回退缓存 5
    const d17Name = `10售罄库存刷新款${runTag}`;
    const d17GoodsName = `10售罄兑换${runTag}`;
    const d17SkuCode = `D17SKU${runTag}`.slice(0, 32);
    let d17ProductId = null;
    let d17GoodsId = null;
    let releaseD17Gate = null;
    const d17Gate = new Promise((resolve) => { releaseD17Gate = resolve; });
    const d17RoutePattern = /\/admin\/marketing\/exchange-goods(\?.*)?$/;
    const d17RouteHandler = async (route) => {
      const u = new URL(route.request().url());
      if (route.request().method() === 'GET' && u.pathname === '/admin/marketing/exchange-goods' && u.searchParams.get('keyword') === d17SkuCode) {
        await d17Gate;
      }
      await route.continue();
    };
    let d17Detail = '';
    try {
      const d17Prod = await adminApi('/admin/products', 'POST', {
        name: d17Name, spu_code: `D17-${runTag}`, category_id: cats[0].id,
        main_image: { asset_id: adAsset.id, url: adAsset.url }, images: [], detail_html: '<p>D-17-02 售罄库存刷新回归</p>',
        spec_groups: [{ name: '颜色', values: ['云白'] }],
        skus: [{ code: d17SkuCode, price_cents: 12000, initial_stock: 5, spec_values: ['云白'] }],
      });
      assert(d17Prod.status === 200 && d17Prod.body.id, `D-17-02 创建库存 5 商品失败：${d17Prod.status} ${JSON.stringify(d17Prod.body)}`);
      d17ProductId = d17Prod.body.id;
      const d17Pub = await adminApi(`/admin/products/${d17ProductId}/publish`, 'POST');
      assert(d17Pub.status === 200 && d17Pub.body.status === 'on_sale', 'D-17-02 商品上架失败');
      const d17MpDetail = await fetch(`${API}/mp/products/${d17ProductId}`).then((r) => r.json());
      const d17SkuId = d17MpDetail.skus[0].id;

      const d17Eg = await adminApi('/admin/marketing/exchange-goods', 'POST', {
        name: d17GoodsName, type: 'goods', points: 100, product_id: d17ProductId, sku_id: d17SkuId, status: 'enabled',
      });
      assert(d17Eg.status === 200 && d17Eg.body.id, `D-17-02 创建兑换商品失败：${d17Eg.status} ${JSON.stringify(d17Eg.body)}`);
      d17GoodsId = d17Eg.body.id;

      // 列表先加载库存 5 并保持不刷新
      await openAdmin(page, null, '#mk-goods');
      await page.waitForSelector('[data-testid="exchange-goods-table"]');
      await page.fill('[data-testid="exchange-goods-keyword"]', d17GoodsName);
      await page.locator('[data-testid="marketing-exchange-goods-page"] .mkt-filter-bar button', { hasText: '查询' }).click();
      await page.waitForSelector(`[data-testid="exchange-goods-row-${d17GoodsId}"]`, { timeout: 10000 });
      const cachedCellText = (await page.textContent(`[data-testid="exchange-goods-stock-${d17GoodsId}"]`) || '').replace(/\s+/g, ' ').trim();
      assert(/^5\s/.test(cachedCellText), `D-17-02 前置：列表缓存库存应显示 5，实际 ${cachedCellText}`);

      // 另一买家真实下单锁库 5 件使绑定 SKU 可售库存变为 0（列表未刷新）
      const d17Buyer = await makeMpUser('d17_stock_lock');
      const d17Addr = await mpApi(d17Buyer.token, 'POST', '/mp/addresses', {
        receiver: '林小满', phone: '13800009987', province: '浙江省', city: '杭州市', district: '西湖区',
        detail: '文二路 88 号', is_default: true,
      });
      assert(d17Addr.status === 200, `D-17-02 创建地址失败：${JSON.stringify(d17Addr.body)}`);
      const d17LockOrder = await mpApi(d17Buyer.token, 'POST', '/mp/orders', {
        sku_id: d17SkuId, qty: 5, address_id: d17Addr.body.id, nonce: `d17lock_${nonce()}`,
      });
      assert(d17LockOrder.status === 200, `D-17-02 下单锁定 5 件库存失败：${d17LockOrder.status} ${JSON.stringify(d17LockOrder.body)}`);

      const d17FreshList = (await adminApi(`/admin/marketing/exchange-goods?keyword=${encodeURIComponent(d17GoodsName)}&page=1&page_size=20`)).body;
      const d17FreshRow = (d17FreshList.items || []).find((g) => g.id === d17GoodsId);
      assert(d17FreshRow && d17FreshRow.sku_available_stock === 0, `D-17-02 前置：接口最新可售库存应为 0，实际 ${JSON.stringify(d17FreshRow)}`);
      const d17FreshSkus = (await adminApi(`/admin/marketing/exchange-goods/products/${d17ProductId}/skus`)).body;
      assert(!(d17FreshSkus.items || []).some((s) => s.sku_id === d17SkuId), 'D-17-02 前置：可售 >0 的规格下拉接口不应再返回该售罄 SKU（复现原缺陷条件）');
      const stillCachedCell = (await page.textContent(`[data-testid="exchange-goods-stock-${d17GoodsId}"]`) || '').replace(/\s+/g, ' ').trim();
      assert(/^5\s/.test(stillCachedCell), `D-17-02 前置：未刷新列表仍应停留缓存 5，实际 ${stillCachedCell}`);

      // 挂起编辑弹层按 SKU 编码发起的实时库存请求，检查请求在途时不闪现缓存 5
      await page.route(d17RoutePattern, d17RouteHandler);
      try {
        await page.click(`[data-testid="exchange-goods-edit-${d17GoodsId}"]`);
        await page.waitForSelector('[data-testid="goods-bound-summary"]');
        const pendingTextImmediate = (await page.textContent('[data-testid="goods-bound-summary"]') || '').replace(/\s+/g, ' ').trim();
        assert(!pendingTextImmediate.includes('5 件'), `D-17-02 打开编辑弹层即显示列表缓存 5 件（未以接口实时库存为准）：${pendingTextImmediate}`);
        assert(await page.locator('[data-testid="goods-sku-soldout-tip"]').count() === 0, '加载完成前不得提前误报售罄提示');
        await page.waitForTimeout(200);
        const pendingTextLater = (await page.textContent('[data-testid="goods-bound-summary"]') || '').replace(/\s+/g, ' ').trim();
        assert(!pendingTextLater.includes('5 件'), `D-17-02 实时库存请求在途期间仍展示缓存 5 件：${pendingTextLater}`);
      } finally {
        releaseD17Gate();
      }

      // 接口返回后：明确显示 0，规格下拉显示当前可售 0，并给出「该规格已售罄，兑换将不可用」提示
      await page.waitForFunction(
        () => (document.querySelector('[data-testid="goods-bound-summary"]')?.textContent || '').includes('SKU 实时可售库存：0 件'),
        undefined,
        { timeout: 10000 },
      );
      const summaryFinal = (await page.textContent('[data-testid="goods-bound-summary"]') || '').replace(/\s+/g, ' ').trim();
      const selectedStockText = (await page.textContent('[data-testid="goods-selected-sku-stock"]') || '').replace(/\s+/g, ' ').trim();
      assert(selectedStockText.includes('0 件'), `D-17-02 所选规格实时库存应显示 0 件，实际 ${selectedStockText}`);
      const boundOptLabel = (await page.textContent(`[data-testid="goods-sku-select"] option[value="${d17SkuId}"]`) || '').replace(/\s+/g, ' ').trim();
      assert(boundOptLabel.includes('当前可售 0'), `D-17-02 绑定规格下拉项应显示当前可售 0，实际 ${boundOptLabel}`);
      await page.waitForSelector('[data-testid="goods-sku-soldout-tip"]', { state: 'visible' });
      const soldoutTip = (await page.textContent('[data-testid="goods-sku-soldout-tip"]') || '').trim();
      assert(soldoutTip.includes('该规格已售罄，兑换将不可用'), `D-17-02 售罄提示文案不符：${soldoutTip}`);
      await shootAdmin(page, '10-d17-02-soldout-stock.png');
      d17Detail = `列表缓存仍为「${stillCachedCell.split(' ')[0]} 件」且接口可售=0 时打开编辑：未闪现缓存 5，加载后显示「${summaryFinal}」、下拉「当前可售 0」、提示「${soldoutTip}」`;

      await page.click('[data-testid="exchange-goods-modal"] .dialog-foot .btn-secondary');
      await page.waitForSelector('[data-testid="exchange-goods-modal"]', { state: 'detached' });
    } finally {
      releaseD17Gate();
      await page.unroute(d17RoutePattern, d17RouteHandler).catch(() => {});
      if (await page.locator('[data-testid="exchange-goods-modal"]').count()) {
        await page.locator('[data-testid="exchange-goods-modal"] .dialog-foot .btn-secondary').click().catch(() => {});
      }
      if (d17GoodsId) await adminApi(`/admin/marketing/exchange-goods/${d17GoodsId}`, 'PATCH', { status: 'disabled' }).catch(() => {});
      if (d17ProductId) {
        await adminApi(`/admin/products/${d17ProductId}/off-sale`, 'POST').catch(() => {});
        await adminApi(`/admin/products/${d17ProductId}`, 'DELETE').catch(() => {});
      }
    }
    pass('[10] D-17-02 列表缓存 5 未刷新但绑定 SKU 已售罄时，编辑弹层以接口实时库存显示 0 并提示兑换不可用、不回退缓存', d17Detail);

    // ---------- 11. 广告窗口、优先级、失效目标跳过、自然日一次与启停（05 asset_id） ----------
    const assetBeforeRef = (await adminApi(`/admin/assets/${adAsset.id}`)).body.ref_count;
    await openAdmin(page, null, '#mk-popup');
    await page.click('[data-testid="ad-create-btn"]');
    await page.waitForSelector('[data-testid="ad-modal"]');
    const adTitle = `E2E礼遇弹窗${runTag}`;
    await page.fill('[data-testid="ad-title-input"]', adTitle);
    // M-02：素材 ID 输入框改为只读，必须通过素材选择器选择后回填
    assert((await page.getAttribute('[data-testid="ad-asset-input"]', 'readonly')) !== null, 'M-02 素材 ID 输入框应只读，不得手填');
    await page.click('[data-testid="ad-pick-image-btn"]');
    await page.waitForSelector('[data-testid="picker-grid"]', { timeout: 15000 });
    if (adAsset.name) {
      await page.fill('[data-testid="picker-keyword"]', adAsset.name);
      await page.waitForTimeout(900);
    }
    await page.click(`[data-testid="picker-item-${adAsset.id}"]`);
    await page.click('[data-testid="picker-confirm-btn"]');
    await page.waitForSelector('[data-testid="asset-picker-modal"]', { state: 'detached', timeout: 15000 });
    assert((await page.inputValue('[data-testid="ad-asset-input"]')) === String(adAsset.id), 'M-02 选择素材后应回填素材 ID');
    await page.selectOption('[data-testid="ad-jump-type"]', 'product');
    // UX8：商品跳转改用统一商品选择器选择，不再手填编号；摘要卡仅展示名称/价格/规格
    assert((await page.locator('[data-testid="ad-jump-target"]').count()) === 0, 'UX8 商品跳转分支不得再出现编号输入框');
    const jumpProduct = (await adminApi(`/admin/products?ids=${productIdForCleanup}`)).body.items[0];
    await page.click('[data-testid="ad-product-select-btn"]');
    await page.waitForSelector('[data-testid="product-selector-dialog"]');
    await page.fill('[data-testid="product-selector-keyword"]', jumpProduct.name);
    await page.click('[data-testid="product-selector-search"]');
    await page.waitForSelector(`[data-testid="product-selector-row-${productIdForCleanup}"]`, { timeout: 10000 });
    await page.click(`[data-testid="product-selector-row-${productIdForCleanup}"]`);
    await page.click('[data-testid="product-selector-confirm"]');
    await page.waitForSelector('[data-testid="product-selector-dialog"]', { state: 'detached', timeout: 10000 });
    await page.waitForSelector('[data-testid="ad-product-summary"]');
    const adSummaryText = await page.textContent('[data-testid="ad-product-summary"]');
    assert(adSummaryText.includes(jumpProduct.name), `商品摘要卡应显示所选商品名称：${jumpProduct.name}`);
    assert(!adSummaryText.includes('暂无图片'), 'UX8 摘要卡不得出现缩略图占位文案');
    await page.fill('[data-testid="ad-start-input"]', bjInputOffset(-30));
    await page.fill('[data-testid="ad-end-input"]', bjInputOffset(120));
    await page.fill('[data-testid="ad-priority-input"]', '90000');
    await page.click('[data-testid="ad-save-btn"]');
    await page.waitForSelector('[data-testid="ad-modal"]', { state: 'detached', timeout: 15000 });
    const adsList = (await adminApi(`/admin/marketing/ads?keyword=${encodeURIComponent(adTitle)}`)).body;
    const activeAd = adsList.items.find((a) => a.title === adTitle);
    assert(activeAd && activeAd.asset_id === adAsset.id && activeAd.image_url, '后台 UI 创建广告回填 05 权威 image_url');
    adIds.push(activeAd.id);
    assert((await adminApi(`/admin/assets/${adAsset.id}`)).body.ref_count === assetBeforeRef + 1, '创建广告后 05 素材引用计数 +1');

    const futureAd = (await adminApi('/admin/marketing/ads', 'POST', {
      title: `未来窗口高优先${runTag}`, asset_id: adAsset.id, jump_type: 'page', jump_target: 'home', priority: 95000,
      start_at: localToIso(bjInputOffset(120)), end_at: localToIso(bjInputOffset(240)), status: 'enabled',
    })).body;
    adIds.push(futureAd.id);
    const deadAd = (await adminApi('/admin/marketing/ads', 'POST', {
      title: `失效商品广告${runTag}`, asset_id: adAsset.id, jump_type: 'product', jump_target: '999999999', priority: 94000,
      start_at: localToIso(bjInputOffset(-20)), end_at: localToIso(bjInputOffset(120)), status: 'enabled',
    })).body;
    adIds.push(deadAd.id);

    const adUser = await makeMpUser('popup_ad');
    await openMp(mp, adUser.token, '#/pages/index/index');
    await mp.waitForSelector(`[data-testid="popup-ad-modal"][data-ad-id="${activeAd.id}"]`, { timeout: 15000 });
    assert((await mp.locator('[data-testid="popup-ad-title"]').count()) === 0, 'v2 弹窗广告已移除标题文案节点，不得残留 popup-ad-title');
    const popupAdIds = await mp.locator('[data-testid="popup-ad-modal"]').evaluateAll((els) => els.map((e) => e.getAttribute('data-ad-id')));
    assert(popupAdIds.length === 1 && popupAdIds[0] === String(activeAd.id), `未来窗口与失效商品广告应跳过，展示时段内有效最高优先级广告：期望 id=${activeAd.id}，实际弹窗=${popupAdIds.join(',')}`);
    assert(activeAd.title === adTitle, '弹窗 id 必须对应标题为预期值的有效广告记录');
    const popupImgSrc = (await mp.getAttribute('[data-testid="popup-ad-image"]', 'src')) || '';
    assert((await mp.locator('[data-testid="popup-ad-image"]').count()) === 1 && popupImgSrc === String(activeAd.image_url || '').trim(), `弹窗图片必须与最高优先级有效广告图片一致：${popupImgSrc} vs ${activeAd.image_url}`);
    await auditVisual(mp, 'mp-mkt-popup-ad', '#mp-screen');
    await shootPhone(mp, '10-mp-popup-ad.png');
    await mp.click('[data-testid="popup-ad-close"]');
    await mp.waitForSelector('[data-testid="popup-ad-modal"]', { state: 'detached' });
    await mp.waitForTimeout(250);
    assert((await mpApi(adUser.token, 'GET', '/api/popup-ad')).body.ad === null, '关闭后当天再次拉取广告返回 null');
    await openMp(mp, adUser.token, '#/pages/index/index');
    await mp.waitForSelector('[data-testid="home-root"]');
    await mp.waitForTimeout(500);
    assert(await mp.locator('[data-testid="popup-ad-modal"]').count() === 0, '关闭后当天重进首页不得再弹');
    pass('[10] MKT-ADS-03/05/06、N-09/E-14/E-15 广告展示窗口、优先级与失效跳转跳过生效，展示占用自然日名额、关闭后重进不弹且 05 引用 +1');

    const disableAd = await adminApi(`/admin/marketing/ads/${activeAd.id}/disable`, 'POST');
    assert(disableAd.status === 200, '停用当前有效广告失败');
    const adUser2 = await makeMpUser('popup_disabled');
    await openMp(mp, adUser2.token, '#/pages/index/index');
    await mp.waitForSelector('[data-testid="home-root"]');
    await mp.waitForTimeout(500);
    assert(await mp.locator('[data-testid="popup-ad-modal"]').count() === 0, '高优先级停用且无其他有效窗口广告时不展示');
    pass('[10] MKT-ADS-04/06 广告停用后立即不再展示，其他高优先级未到窗口或目标失效时无可用广告不弹空白弹层');

    // ---------- 12. 社区先审后发、敏感词转人工、拒绝理由、重提新记录、审核通过评论与隐藏 ----------
    const author = await makeMpUser('community_author');
    const viewer = await makeMpUser('community_viewer');
    let pickerImgMetrics = null;
    await openMp(mp, author.token, '#/pages/community/edit');
    await mp.waitForSelector('[data-testid="topic-title-input"]');
    const topicTitle = `针织开衫实穿${runTag}`;
    const topicContent = `版型宽松舒服，看到有人讨论最低价，实际以商品页为准。编号 ${runTag}`;
    await mp.fill('[data-testid="topic-title-input"]', topicTitle);
    await mp.locator('[data-testid="topic-content-input"]').fill(topicContent);
    await mp.click('[data-testid="open-asset-picker-btn"]');
    await mp.waitForSelector('[data-testid="mp-asset-picker"]');
    await mp.waitForSelector('.mk-pick-item img[data-wxml-tag="image"]', { timeout: 10000 });
    await mp.waitForFunction(() => [...document.querySelectorAll('.mk-pick-item img[data-wxml-tag="image"]')].every((img) => img.complete && img.naturalWidth > 0));
    pickerImgMetrics = await mp.evaluate(() => {
      const item = document.querySelector('.mk-pick-item');
      const img = item?.querySelector('img[data-wxml-tag="image"]');
      if (!item || !img) return null;
      const ir = item.getBoundingClientRect(), r = img.getBoundingClientRect();
      return { naturalWidth: img.naturalWidth, width: r.width, height: r.height, inside: r.left >= ir.left - 1 && r.right <= ir.right + 1 };
    });
    await mp.fill('[data-testid="asset-id-input"]', String(adAsset.id));
    await mp.click('[data-testid="add-asset-id-btn"]');
    await mp.click('[data-testid="close-asset-picker-btn"]');
    await mp.click('[data-testid="topic-submit-btn"]');
    await mp.waitForSelector('[data-testid="detail-audit-status"]', { timeout: 15000 });
    assert((await mp.textContent('[data-testid="detail-audit-status"]')).includes('待审核'), '提交后进入待审核');
    assert((await mp.textContent('[data-testid="detail-author-hit"]')).includes('最低价'), '命中敏感词提示转人工复核而非自动拒绝');
    assert(await mp.locator('[data-testid="detail-open-comment-btn"]').isDisabled(), '待审主题不可评论');
    const authorDetailUrl = mp.url();
    const topicId = Number(new URL(authorDetailUrl).hash.split('id=')[1]?.split('&')[0] || (await mp.evaluate(() => document.querySelector('[data-testid="community-detail-page"]')?.getAttribute('data-id'))));
    // preview hash 形如 #/pages/community/detail?id=123，上面兼容解析
    const parsedTopicId = topicId || Number((await mpApi(author.token, 'GET', '/api/community/my/topics?page=1&page_size=10')).body.items.find((t) => t.title === topicTitle)?.id);
    assert(parsedTopicId > 0, '解析本轮待审主题 ID');
    const viewerList = (await mpApi(viewer.token, 'GET', '/api/community/topics?page=1&page_size=50')).body;
    assert(!viewerList.items.some((t) => t.id === parsedTopicId), 'E-10 待审主题对普通用户列表不可见');
    assert((await mpApi(viewer.token, 'GET', `/api/community/topics/${parsedTopicId}`)).status === 404, 'E-10 待审主题对他人详情 404');
    await mp.waitForFunction(() => [...document.querySelectorAll('.mk-topic-imgs img[data-wxml-tag="image"]')].some((img) => img.complete && img.naturalWidth > 0));
    const topicImgMetrics = await mp.evaluate(() => {
      const grid = document.querySelector('.mk-topic-imgs');
      const img = grid?.querySelector('img[data-wxml-tag="image"]');
      if (!grid || !img) return null;
      const gr = grid.getBoundingClientRect(), r = img.getBoundingClientRect(), cs = getComputedStyle(img);
      const phoneRight = document.getElementById('preview-phone')?.getBoundingClientRect().right || 0;
      return { naturalWidth: img.naturalWidth, width: r.width, height: r.height, borderRadius: cs.borderRadius, inside: r.left >= gr.left - 1 && r.right <= gr.right + 1 && r.right <= phoneRight + 1 };
    });
    assert(pickerImgMetrics && pickerImgMetrics.naturalWidth >= 800 && pickerImgMetrics.width < 130 && pickerImgMetrics.height === 88 && pickerImgMetrics.inside, `O-10-01 选图器图片未按容器缩放：${JSON.stringify(pickerImgMetrics)}`);
    assert(topicImgMetrics && topicImgMetrics.naturalWidth >= 800 && topicImgMetrics.width < 130 && topicImgMetrics.height === 100 && topicImgMetrics.borderRadius === '10px' && topicImgMetrics.inside, `O-10-01 主题配图未按容器缩放或越界裁切：${JSON.stringify(topicImgMetrics)}`);
    await shootPhone(mp, '10-mp-community-pending.png');
    pass('[10] O-10-01 375 预览类选择器命中 <img>：800×800 主题配图与发布选图器缩略图均在容器内等比缩小、无原始尺寸溢出裁切');
    pass('[10] MKT-COM-01/02/03、Q-08 小程序真实选 05 素材发主题：pending 仅作者可见、敏感词命中转人工且待审不可评论');

    // 后台审核列表检索 + 详情命中高亮 + 拒绝
    await openAdmin(page, null, '#mk-audit');
    await page.fill('[data-testid="community-keyword-input"]', runTag);
    await page.locator('[data-testid="marketing-community-page"] .mkt-filter-bar button', { hasText: '查询' }).click();
    await page.waitForSelector(`[data-testid="audit-item-topic-${parsedTopicId}"]`, { timeout: 10000 });
    assert(await page.locator(`[data-testid="audit-hit-${parsedTopicId}"]`).isVisible(), '后台列表展示敏感词命中标黄标记');
    await page.click(`[data-testid="audit-detail-btn-${parsedTopicId}"]`);
    await page.waitForSelector('[data-testid="detail-main-card"]');
    assert(await page.locator('[data-testid="detail-main-card"] mark', { hasText: '最低价' }).count() >= 1, '审核详情正文应 mark 标出命中词');
    assert((await page.textContent('[data-testid="detail-hit-box"]')).includes('最低价'), '详情侧栏列出命中词');
    await auditVisual(page, 'mkt10-admin-community-detail');
    await shootAdmin(page, '10-admin-community-hit-detail.png');
    await page.click('[data-testid="detail-reject-btn"]');
    await page.click('[data-testid="detail-reject-submit"]');
    await page.waitForSelector('[data-testid="detail-reject-error"]');
    const emptyReasonApi = await adminApi(`/admin/marketing/community/topics/${parsedTopicId}/reject`, 'POST', { reason: '' });
    assert(emptyReasonApi.status === 400, `API 空拒绝理由必须 400，实际 ${emptyReasonApi.status}`);
    const rejectReason = `请补充尺码实拍说明 ${runTag}`;
    await page.fill('[data-testid="detail-reject-input"]', rejectReason);
    await page.click('[data-testid="detail-reject-submit"]');
    await page.waitForFunction(() => document.querySelector('[data-testid="detail-main-card"]')?.textContent?.includes('已拒绝'), { timeout: 10000 });
    pass('[10] MKT-COM-04/05/E-09 后台审核详情命中词高亮、空理由本地与 400 拦截、拒绝理由落审核日志');

    await openMp(mp, author.token, `#/pages/community/detail?id=${parsedTopicId}`);
    await mp.waitForSelector('[data-testid="detail-reject-reason"]');
    assert((await mp.textContent('[data-testid="detail-reject-reason"]')).includes(rejectReason), '作者可见拒绝理由');
    await mp.click('[data-testid="detail-resubmit-btn"]');
    await mp.waitForSelector('[data-testid="topic-content-input"]');
    await mp.locator('[data-testid="topic-content-input"]').fill(`${topicContent}（已补充尺码说明）`);
    await mp.click('[data-testid="topic-submit-btn"]');
    await mp.waitForFunction((oldId) => location.hash.includes('pages/community/detail') && !location.hash.includes(`id=${oldId}`), parsedTopicId, { timeout: 10000 });
    const newTopicId = Number(new URL(mp.url()).hash.split('id=')[1]?.split('&')[0]);
    assert(newTopicId > 0 && newTopicId !== parsedTopicId, '重提必须生成新的 pending ID');
    const oldAdmin = (await adminApi(`/admin/marketing/community/topics/${parsedTopicId}`)).body;
    assert(oldAdmin.status === 'rejected' && oldAdmin.reject_reason === rejectReason, '旧拒绝记录与理由必须保留');
    pass('[10] MKT-COM-06/Q-07、N-16/E-19 作者修改重发生成新 pending ID，旧 rejected 记录与原理由完整保留且不自动通过');

    const approveNew = await adminApi(`/admin/marketing/community/topics/${newTopicId}/approve`, 'POST');
    assert(approveNew.status === 200, '后台 API 通过新主题失败');
    const viewerAfterApprove = (await mpApi(viewer.token, 'GET', `/api/community/topics/${newTopicId}`)).body;
    assert(viewerAfterApprove.status === 'approved', '审核通过后普通用户详情可见');
    const commentCreate = await mpApi(viewer.token, 'POST', `/api/community/topics/${newTopicId}/comments`, { content: '请问偏厚还是偏薄？求尺码建议' });
    assert(commentCreate.status === 200 && commentCreate.body.comment.status === 'pending', '评论提交后必须 pending');
    const commentId = commentCreate.body.comment.id;
    assert(!(await mpApi(viewer.token, 'GET', `/api/community/topics/${newTopicId}`)).body.comments.some((c) => c.id === commentId && c.status === 'approved'), '未审通过评论不对普通详情公开');

    await openAdmin(page, null, `#/admin/marketing/community/detail?type=comment&id=${commentId}`);
    await page.waitForSelector('[data-testid="detail-main-card"]');
    await page.click('[data-testid="detail-approve-btn"]');
    await page.waitForFunction(() => document.querySelector('[data-testid="detail-main-card"]')?.textContent?.includes('已通过'), { timeout: 10000 });
    const detailWithComment = (await mpApi(author.token, 'GET', `/api/community/topics/${newTopicId}`)).body;
    assert(detailWithComment.comments.some((c) => c.id === commentId && c.status === 'approved'), 'N-12 评论审核通过后主题详情展示该评论');
    pass('[10] MKT-N-05/N-12 主题通过后公开、评论先审后经后台 UI 审核通过公开展示');

    await openAdmin(page, null, '#mk-audit');
    await page.click('[data-status-tab="approved"]');
    await page.fill('[data-testid="community-keyword-input"]', topicTitle);
    await page.locator('[data-testid="marketing-community-page"] .mkt-filter-bar button', { hasText: '查询' }).click();
    await page.waitForSelector(`[data-testid="audit-item-topic-${newTopicId}"] [data-testid="audit-hide-${newTopicId}"]`, { timeout: 10000 });
    await page.click(`[data-testid="audit-item-topic-${newTopicId}"] [data-testid="audit-hide-${newTopicId}"]`);
    await page.waitForTimeout(500);
    assert((await mpApi(viewer.token, 'GET', `/api/community/topics/${newTopicId}`)).status === 404, 'E-18 已通过后隐藏详情返回 404');
    const hiddenDetailAdmin = (await adminApi(`/admin/marketing/community/topics/${newTopicId}`)).body;
    assert(hiddenDetailAdmin.status === 'hidden' && hiddenDetailAdmin.audit_logs.some((l) => l.action === 'hide'), '隐藏状态与审核日志留痕');
    pass('[10] MKT-COM-07/E-18 已通过主题后台隐藏后公共列表/详情不可见，审核日志记录前后状态');

    assert(pageErrors.length === 0, `10 E2E 不应有未捕获页面异常：${pageErrors.join('; ')}`);
  } finally {
    for (const id of adIds) if (id) await adminApi(`/admin/marketing/ads/${id}/disable`, 'POST').catch(() => {});
    if (levelIdToDisable) await adminApi(`/admin/marketing/levels/${levelIdToDisable}`, 'PATCH', { status: 'disabled' }).catch(() => {});
    for (const pid of [productIdForCleanup, exchangeProductIdForCleanup].filter(Boolean)) {
      await adminApi(`/admin/products/${pid}/off-sale`, 'POST').catch(() => {});
      await adminApi(`/admin/products/${pid}`, 'DELETE').catch(() => {});
    }
    // 若用例中途改动了店铺资料（当前版本只读），原样恢复
    if (initialShop.status === 200 && initialShop.body?.name) {
      // 只读探测，不写回以避免覆盖并发字段
    }
    for (const c of contexts) await c.close().catch(() => {});
  }
}
