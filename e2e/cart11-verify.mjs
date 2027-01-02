/**
 * 11 购物车与商品级限购前端浏览器 e2e（由 e2e/verify.mjs 调用）。
 * - 后台 1440 真实会话：商品新建/编辑「每人限购」、列表列展示、GET/PUT /purchase-limit 专用接口与非法值校验。
 * - 小程序 375 预览：M1–M8、未登录本机暂存与 50 款上限、登录合并与 batch_id 幂等重放、勾选服务端持久化、
 *   乐观改量回滚、左滑删除与恢复、失效置灰与一键清理二次确认、多明细去结算与下单移除、限购/库存/限流错误提示。
 * - 数据来自真实 shop-api（WECHAT_ADAPTER=mock、08 库存真实锁库）；微信支付若调起走预览 mock 桥。
 */

export async function runCart11E2e(ctx) {
  const {
    browser,
    API,
    ADMIN,
    MP_PREVIEW,
    pass,
    assert,
    rawLogin,
    uniquePhone,
    auditVisual,
    shootAdmin,
    shootPhone,
    ADMIN_PHONE,
    ADMIN_PASSWORD,
  } = ctx;

  const runTag = `${Date.now().toString(36)}${Math.floor(Math.random() * 900 + 100)}`;
  const nowSec = () => Math.floor(Date.now() / 1000);
  const nonce = () => `${Date.now().toString(36)}${Math.floor(Math.random() * 1e6)}`;
  let counter = 0;
  let userSeq = 0;

  const superLogin = await rawLogin(ADMIN_PHONE, ADMIN_PASSWORD);
  assert(superLogin.status === 200 && superLogin.body.token, `11 超管登录失败：${superLogin.status}`);
  const superToken = superLogin.body.token;

  const createdProductIds = [];
  const createdOrderNos = [];

  async function adminApi(pathname, method = 'GET', body, token = superToken) {
    const res = await fetch(`${API}${pathname}`, {
      method,
      headers: { 'content-type': 'application/json', authorization: `Bearer ${token}` },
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

  async function makeMpUser(label, fixedOpenid = '') {
    userSeq += 1;
    const openid = fixedOpenid || `c11_${label}_${runTag}_${userSeq}`;
    const phone = uniquePhone('137');
    const r = await mpApi(null, 'POST', '/mp/auth/login', {
      code: `mock-login:${nowSec()}:${openid}:${nonce()}`,
      phone_code: `mock-phone:${nowSec()}:${phone}:${nonce()}`,
      agreed_terms: true,
      agreed_privacy: true,
    });
    assert(r.status === 200 && r.body.token, `11 小程序模拟登录失败：${r.status} ${JSON.stringify(r.body)}`);
    return { token: r.body.token, openid, userNo: r.body.user?.user_no || '', isNew: Boolean(r.body.is_new_user) };
  }

  async function makeAddress(token, receiver = '顾小满') {
    const r = await mpApi(token, 'POST', '/mp/addresses', {
      receiver, phone: '13800006621', province: '浙江省', city: '杭州市', district: '西湖区',
      detail: '文三路 90 号 5 幢 301', is_default: true,
    });
    assert(r.status === 200, `11 创建收货地址失败：${r.status} ${JSON.stringify(r.body)}`);
    return r.body;
  }

  async function createProduct({ name, skus, specValues = ['云白'], purchaseLimit = 0 }) {
    const cats = (await adminApi('/admin/categories')).body.items.filter((c) => c.level === 2 && c.status === 1);
    assert(cats.length, '缺少可用二级分类');
    const body = {
      name: `${name}${runTag.slice(-5)}`,
      spu_code: `SPU-C11-${Date.now().toString().slice(-7)}${counter++ % 10}`,
      category_id: cats[0].id,
      main_image: { url: 'http://127.0.0.1:5173/seed/knit-1.png', width: 800, height: 800, size_bytes: 9002, mime: 'image/png' },
      images: [],
      detail_html: '<p>11 购物车与限购前端联调商品</p>',
      spec_groups: [{ name: '颜色', values: specValues.slice(0, skus.length) }],
      skus: skus.map((s, i) => ({
        code: `C11SKU${runTag.slice(-4)}${counter}${i}${Math.floor(Math.random() * 90 + 10)}`,
        price_cents: s.price_cents,
        initial_stock: s.stock,
        spec_values: [specValues[i]],
      })),
      purchase_limit: purchaseLimit,
    };
    counter += 1;
    const created = await adminApi('/admin/products', 'POST', body);
    assert(created.status === 200 && created.body.id, `11 创建商品失败：${created.status} ${JSON.stringify(created.body)}`);
    const id = created.body.id;
    createdProductIds.push(id);
    const pub = await adminApi(`/admin/products/${id}/publish`, 'POST');
    assert(pub.status === 200 && pub.body.status === 'on_sale', `11 上架商品失败：${pub.status} ${JSON.stringify(pub.body)}`);
    const mp = await fetch(`${API}/mp/products/${id}`).then((r) => r.json());
    return { id, name: body.name, adminDetail: created.body, mp };
  }

  const adminCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
  const page = await adminCtx.newPage();
  const mpCtx = await browser.newContext({ viewport: { width: 900, height: 1050 } });
  const mp = await mpCtx.newPage();
  const pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(`admin11: ${e}`));
  mp.on('pageerror', (e) => pageErrors.push(`mp11: ${e}`));

  async function openMp(token, hash) {
    await mp.goto(`${MP_PREVIEW}/#/pages/login/index`, { waitUntil: 'domcontentloaded' });
    await mp.evaluate((t) => {
      window.localStorage.clear();
      if (t) window.localStorage.setItem('hope.mp.token', t);
    }, token);
    await mp.goto('about:blank');
    const norm = hash.startsWith('#') ? hash : `#/${hash.replace(/^#/, '')}`;
    await mp.goto(`${MP_PREVIEW}/${norm}`, { waitUntil: 'networkidle' });
  }

  async function seedStorageAndHashNavigate({ token, storage = {}, fromHash = '#/pages/login/index', targetHash, fault = null }) {
    await mp.goto(`${MP_PREVIEW}/#${fromHash.replace(/^#/, '')}`, { waitUntil: 'domcontentloaded' });
    await mp.evaluate(({ t, store }) => {
      window.localStorage.clear();
      if (t) window.localStorage.setItem('hope.mp.token', t);
      for (const [k, v] of Object.entries(store)) {
        window.localStorage.setItem(k, typeof v === 'string' ? v : JSON.stringify(v));
      }
    }, { t: token, store: storage });
    await mp.goto('about:blank');
    await mp.goto(`${MP_PREVIEW}/${fromHash.startsWith('#') ? fromHash : '#' + fromHash}`, { waitUntil: 'networkidle' });
    if (fault) await mp.selectOption('#fault-select', fault);
    await mp.evaluate((h) => {
      window.location.hash = h.startsWith('#') ? h : `#${h}`;
    }, targetHash);
    await mp.waitForTimeout(300);
  }

  async function cartState(token) {
    const r = await mpApi(token, 'GET', '/mp/cart?page=1&page_size=100');
    assert(r.status === 200, `11 读取购物车失败：${r.status} ${JSON.stringify(r.body)}`);
    return r.body;
  }

  function fmtYuan(cents) {
    return `¥${Math.floor(cents / 100)}.${String(cents % 100).padStart(2, '0')}`;
  }

  const guestKey = 'hope_cart_guest_v1';

  try {
    // ================= A. 后台每人限购字段与专用接口 =================
    const limitProd = await createProduct({ name: '11后台限购测试款', skus: [{ price_cents: 9900, stock: 30 }], purchaseLimit: 2 });
    assert(limitProd.adminDetail.purchase_limit === 2, '创建入参 purchase_limit 未生效');

    await page.goto(`${ADMIN}/#list`, { waitUntil: 'networkidle' });
    await page.waitForSelector('[data-testid="login-page"], [data-testid="product-table"]', { timeout: 15000 });
    if (await page.locator('[data-testid="login-page"]').count()) {
      await page.fill('[data-testid="login-phone"]', ADMIN_PHONE);
      await page.fill('[data-testid="login-password"]', ADMIN_PASSWORD);
      await page.click('[data-testid="login-submit"]');
      await page.waitForSelector('[data-testid="product-table"]');
    }

    await page.goto(`${ADMIN}/#edit?id=${limitProd.id}`, { waitUntil: 'networkidle' });
    await page.waitForSelector('[data-testid="purchase-limit-input"]');
    assert((await page.inputValue('[data-testid="purchase-limit-input"]')).trim() === '2', '编辑页未回填 purchase_limit=2');
    await page.fill('[data-testid="purchase-limit-input"]', '1.5');
    await page.click('[data-testid="top-save-draft"]');
    await page.waitForSelector('[data-testid="purchase-limit-error"]');
    const plErrText = await page.textContent('[data-testid="purchase-limit-error"]');
    assert(plErrText.includes('0–9999'), `限购非法值提示异常：${plErrText}`);
    assert((await adminApi(`/admin/products/${limitProd.id}/purchase-limit`)).body.purchase_limit === 2, '非法值被写入服务端');

    await page.fill('[data-testid="purchase-limit-input"]', '5');
    await Promise.all([
      page.waitForResponse((r) => r.url().includes(`/admin/products/${limitProd.id}`) && r.request().method() === 'PATCH' && r.status() === 200),
      page.click('[data-testid="top-save-draft"]'),
    ]);
    const afterEditLimit = await adminApi(`/admin/products/${limitProd.id}/purchase-limit`);
    assert(afterEditLimit.status === 200 && afterEditLimit.body.purchase_limit === 5, '保存编辑未同步 purchase_limit=5');
    await auditVisual(page, 'admin11-purchase-limit-edit');
    await shootAdmin(page, 'admin11-purchase-limit-edit.png');

    const putLimit = await adminApi(`/admin/products/${limitProd.id}/purchase-limit`, 'PUT', { purchase_limit: 7 });
    assert(putLimit.status === 200 && putLimit.body.purchase_limit === 7, 'PUT purchase-limit 失败');
    const badPut = await adminApi(`/admin/products/${limitProd.id}/purchase-limit`, 'PATCH', { purchase_limit: -1 });
    assert(badPut.status === 400 && badPut.body.code === 'VALIDATION_ERROR' && badPut.body.field === 'purchase_limit', '非法 PATCH purchase-limit 未被 400 拦截');
    pass('11 后台商品新建/编辑页「每人限购」回填、整数校验保存及专用 GET/PUT/PATCH 接口联通', `purchase_limit 2 → 非法拦截 → 5 → PUT ${putLimit.body.purchase_limit}`);

    await page.goto(`${ADMIN}/#list?keyword=${encodeURIComponent(limitProd.name)}`, { waitUntil: 'networkidle' });
    await page.waitForSelector(`[data-testid="purchase-limit-cell-${limitProd.id}"]`);
    const cellText = (await page.textContent(`[data-testid="purchase-limit-cell-${limitProd.id}"]`)).trim();
    assert(cellText.includes('7'), `商品列表限购列未展示限购 7 件：${cellText}`);
    await auditVisual(page, 'admin11-purchase-limit-list');
    await shootAdmin(page, 'admin11-purchase-limit-list.png');
    pass('11 后台商品列表展示「每人限购」列且与服务端一致', cellText);

    // ================= B. 未登录详情加购 M6/M7、本机暂存与角标 =================
    const guestSingle = await createProduct({ name: '11游客单SKU针织衫', skus: [{ price_cents: 8900, stock: 8 }] });
    const gSku = guestSingle.mp.skus[0];

    await openMp('', `#/pages/product/detail?id=${guestSingle.id}`);
    await mp.waitForSelector('[data-testid="add-cart-btn"]');
    assert(await mp.locator('[data-testid="detail-cart-badge"]').count() === 0, '空购物车不应渲染详情角标');
    const guestCartReqs = [];
    const onGuestCartReq = (req) => {
      if (req.url().includes('/mp/cart') && req.method() !== 'GET') guestCartReqs.push(req.url());
    };
    mp.on('request', onGuestCartReq);
    await mp.click('[data-testid="add-cart-btn"]');
    await mp.waitForSelector('[data-testid="sheet-add-cart-btn"]');
    assert((await mp.textContent('[data-testid="sheet-qty"]')).trim() === '1', '选规格加购默认数量应为 1');
    await mp.click('[data-testid="sheet-qty-plus"]');
    assert((await mp.textContent('[data-testid="sheet-qty"]')).trim() === '2', '弹层数量步进 +1 失败');
    await auditVisual(mp, 'mp11-m7-guest-sheet', '#mp-screen');
    await shootPhone(mp, 'mp11-m7-guest-sheet.png');
    await mp.evaluate(() => { const t = document.getElementById('mp-toast'); if (t) t.textContent = ''; });
    await mp.click('[data-testid="sheet-add-cart-btn"]');
    await mp.waitForSelector('[data-testid="spec-sheet"]', { state: 'detached' });
    await mp.waitForFunction(() => (document.getElementById('mp-toast')?.textContent || '').includes('已加入购物车'), undefined, { timeout: 8000 });
    assert((await mp.locator('[data-testid="detail-add-success"]').count()) === 0 && (await mp.locator('[data-testid="detail-cart-badge"]').count()) === 0, 'v2 详情页已移除页级加购成功条与底部角标，不得残留');
    const gStoreRaw = await mp.evaluate((k) => window.localStorage.getItem(k), guestKey);
    const gStore = JSON.parse(gStoreRaw);
    assert(gStore.items.length === 1 && gStore.items[0].qty === 2 && gStore.items[0].sku_id === gSku.id, '本机暂存结构或数量不符');
    assert(!JSON.stringify(gStore).includes('distributor_id'), '本机暂存不得包含分销字段');
    assert(guestCartReqs.length === 0, `未登录加购调用了服务端写接口：${guestCartReqs.join(',')}`);
    mp.off('request', onGuestCartReq);

    // M6 v2 详情底栏三图标已移除；改经可用页面路由进入购物车未登录态 M3，本机暂存保持
    assert(
      (await mp.locator('[data-testid="detail-cart-entry"]').count()) === 0
        && (await mp.locator('[data-testid="detail-shop-entry"]').count()) === 0
        && (await mp.locator('[data-testid="detail-contact-service"]').count()) === 0,
      'v2 详情页不得残留购物车/店铺/客服三图标入口',
    );
    await mp.evaluate(() => { window.location.hash = '#/pages/cart/index'; });
    await mp.waitForSelector('[data-testid="cart-guest-banner"]');
    const guestBannerText = await mp.textContent('[data-testid="cart-guest-banner"]');
    assert(guestBannerText.includes('未登录 · 已在本机暂存 1 款'), `M3 未登录提示条文案异常：${guestBannerText}`);
    assert((await mp.textContent('[data-testid="cart-guest-checkout-btn"]')).trim() === '登录后结算', '未登录结算按钮应为「登录后结算」');
    assert((await mp.textContent('[data-testid="cart-summary-amount"]')).trim() === fmtYuan(8900 * 2), '未登录参考合计错误');
    await auditVisual(mp, 'mp11-m3-guest-cart', '#mp-screen');
    await shootPhone(mp, 'mp11-m3-guest-cart.png');
    pass('11 小程序 M6/M7 未登录详情选规格加购写本机暂存、参考合计更新且不调服务端写接口（v2 移除角标与底栏三图标后经路由进 M3 展示）');

    // M7 数量上限：库存 8 加到 8 后加号置灰并提示「库存不足，最多可购 8 件」（v2 口径，不发送请求）
    await openMp('', `#/pages/product/detail?id=${guestSingle.id}`);
    await mp.waitForSelector('[data-testid="add-cart-btn"]');
    await mp.click('[data-testid="add-cart-btn"]');
    await mp.waitForSelector('[data-testid="sheet-add-cart-btn"]');
    for (let i = 1; i < 8; i++) await mp.click('[data-testid="sheet-qty-plus"]');
    assert((await mp.textContent('[data-testid="sheet-qty"]')).trim() === '8', '库存 8 应可加到 8');
    assert((await mp.getAttribute('[data-testid="sheet-qty-plus"]', 'class')).includes('dis'), '达库存上限加号未置灰');
    await mp.evaluate(() => { const t = document.getElementById('mp-toast'); if (t) t.textContent = ''; });
    await mp.click('[data-testid="sheet-qty-plus"]');
    await mp.waitForFunction(() => (document.getElementById('mp-toast')?.textContent || '').includes('库存不足，最多可购 8 件'), undefined, { timeout: 8000 });
    assert((await mp.textContent('[data-testid="sheet-qty"]')).trim() === '8', '超过库存点加号后数量不得变化');
    pass('11 M7 弹层数量达到可售库存上限时加号置灰并提示「库存不足，最多可购 8 件」（v2 文案）');

    // 本机 50 款上限：未登录第 51 款拦截
    const fakeFifty = Array.from({ length: 50 }, (_, i) => ({
      sku_id: 900000 + i, qty: 1, added_at: new Date().toISOString(),
      snapshot: { product_id: guestSingle.id, name: `暂存占位${i}`, spec_text: '默认', price_cents: 100, image_url: '', valid_hint: 'valid', available_stock: 10 },
    }));
    await seedStorageAndHashNavigate({
      token: '',
      storage: { [guestKey]: { version: 1, items: fakeFifty } },
      targetHash: `#/pages/product/detail?id=${guestSingle.id}`,
    });
    await mp.waitForSelector('[data-testid="add-cart-btn"]');
    await mp.click('[data-testid="add-cart-btn"]');
    await mp.waitForSelector('[data-testid="sheet-add-cart-btn"]');
    await mp.click('[data-testid="sheet-add-cart-btn"]');
    await mp.waitForFunction(() => (document.querySelector('[data-testid="sheet-cart-error"]')?.textContent || '').includes('50 款商品'), { timeout: 8000 });
    const afterFiftyStore = JSON.parse(await mp.evaluate((k) => window.localStorage.getItem(k), guestKey));
    assert(afterFiftyStore.items.length === 50, '第 51 款被错误写入本机暂存');
    pass('11 CART-E-11 未登录本机暂存满 50 款后第 51 款被本地拦截并给出登录引导提示');

    // ================= C. 商品列表加购 M8（单 SKU 直加 / 多规格弹层 / 售罄置灰） =================
    const listSingle = await createProduct({ name: '11列表单SKU直加款', skus: [{ price_cents: 16900, stock: 18 }] });
    const listMulti = await createProduct({ name: '11列表多规格款', skus: [{ price_cents: 8900, stock: 12 }, { price_cents: 12900, stock: 9 }], specValues: ['云白', '曜石黑'] });
    const soldOutProd = await createProduct({ name: '11列表售罄置灰款', skus: [{ price_cents: 39900, stock: 0 }] });
    const uList = await makeMpUser('list');

    await openMp(uList.token, `#/pages/product/list?keyword=${encodeURIComponent('11列表')}`);
    await mp.waitForSelector(`[data-testid="list-add-cart-${listSingle.id}"]`);
    await mp.waitForSelector(`[data-testid="list-add-cart-${listMulti.id}"]`);
    await mp.waitForSelector(`[data-testid="list-add-cart-${soldOutProd.id}"]`);

    const addPosts = [];
    const onListPost = (req) => {
      if (req.url().endsWith('/mp/cart/items') && req.method() === 'POST') addPosts.push(req.postDataJSON());
    };
    mp.on('request', onListPost);
    await mp.click(`[data-testid="list-add-cart-${listSingle.id}"]`);
    await mp.waitForSelector('[data-testid="list-add-tip"]');
    assert(await mp.locator('[data-testid="list-spec-sheet"]').count() === 0, '单 SKU 直加不应打开弹层');
    assert(addPosts.length === 1 && addPosts[0].qty === 1 && Object.keys(addPosts[0]).sort().join(',') === 'qty,sku_id', '单 SKU 直加入参不符');
    // B 方案后底栏读已发布导航：发布项不含 cart 时列表不显示购物车 tab，故同时核对服务端角标数量并在 cart tab 存在时核对角标 DOM。
    await mp.waitForFunction((txt) => {
      const badge = document.querySelector('[data-testid="cart-tab-badge"]');
      return badge ? badge.textContent?.trim() === txt : Boolean(document.querySelector('[data-testid="list-add-tip"]'));
    }, '1');
    const stateAfterOne = await cartState(uList.token);
    assert(stateAfterOne.summary.valid_qty === 1, `单 SKU 加购后服务端有效件数应为 1：${JSON.stringify(stateAfterOne.summary)}`);

    await mp.click(`[data-testid="list-add-cart-${listMulti.id}"]`);
    await mp.waitForSelector('[data-testid="list-spec-sheet"]');
    const secondAddResp = mp.waitForResponse((r) => r.url().endsWith('/mp/cart/items') && r.request().method() === 'POST' && r.status() === 200);
    await mp.click('[data-testid="list-sheet-add-cart"]');
    await secondAddResp;
    await mp.waitForFunction((txt) => {
      const badge = document.querySelector('[data-testid="cart-tab-badge"]');
      return badge ? badge.textContent?.trim() === txt : true;
    }, '2');
    const stateAfterTwo = await cartState(uList.token);
    assert(stateAfterTwo.summary.valid_qty === 2, `多 SKU 加购后服务端有效件数应为 2：${JSON.stringify(stateAfterTwo.summary)}`);
    assert(addPosts.length === 2 && addPosts[1].qty === 1, '多规格弹层加购应累加为第 2 件');

    const beforeSoldOutAdd = addPosts.length;
    await mp.click(`[data-testid="list-add-cart-${soldOutProd.id}"]`);
    await mp.waitForTimeout(500);
    assert((await mp.getAttribute(`[data-testid="list-add-cart-${soldOutProd.id}"]`, 'class')).includes('dis'), '售罄卡片加购按钮未置灰');
    assert(addPosts.length === beforeSoldOutAdd, '售罄加购按钮触发了服务端加购请求');
    await auditVisual(mp, 'mp11-m8-list-add', '#mp-screen');
    await shootPhone(mp, 'mp11-m8-list-add.png');
    mp.off('request', onListPost);
    pass('11 M8 商品列表加购：单 SKU 直加 1 件、多规格进加购弹层、售罄置灰不发请求且角标实时更新');

    // D-11-FINAL-01 回归：限购 2、库存 50 时详情 M7 与列表多规格 M8 弹层 maxQty 收紧至 2，加号置灰，提交数量也停在 2
    const limitSheetProd = await createProduct({
      name: '11弹层限购上限款',
      skus: [{ price_cents: 12900, stock: 50 }, { price_cents: 13900, stock: 50 }],
      specValues: ['云白', '曜石黑'],
      purchaseLimit: 2,
    });
    const limitSheetSkuIds = limitSheetProd.mp.skus.map((s) => s.id);

    const uM7Lim = await makeMpUser('m7lim');
    await openMp(uM7Lim.token, `#/pages/product/detail?id=${limitSheetProd.id}`);
    await mp.waitForSelector('[data-testid="add-cart-btn"]');
    await mp.click('[data-testid="add-cart-btn"]');
    await mp.waitForSelector('[data-testid="sheet-add-cart-btn"]');
    const m7Posts = [];
    const onM7Post = (req) => {
      if (req.url().endsWith('/mp/cart/items') && req.method() === 'POST') m7Posts.push(req.postDataJSON());
    };
    mp.on('request', onM7Post);
    for (let i = 0; i < 3; i++) await mp.click('[data-testid="sheet-qty-plus"]');
    assert((await mp.textContent('[data-testid="sheet-qty"]')).trim() === '2', 'M7 限购 2 库存 50 弹层数量最多应到 2');
    assert((await mp.getAttribute('[data-testid="sheet-qty-plus"]', 'class')).includes('dis'), 'M7 达限购上限加号未置灰');
    await mp.click('[data-testid="sheet-qty-plus"]');
    assert((await mp.textContent('[data-testid="sheet-qty"]')).trim() === '2', 'M7 置灰后继续点加号数量仍应为 2');
    await auditVisual(mp, 'mp11-m7-limit-max2', '#mp-screen');
    await mp.click('[data-testid="sheet-add-cart-btn"]');
    await mp.waitForSelector('[data-testid="spec-sheet"]', { state: 'detached' });
    await mp.waitForFunction(() => (document.getElementById('mp-toast')?.textContent || '').includes('已加入购物车'), undefined, { timeout: 8000 });
    assert((await mp.locator('[data-testid="detail-add-success"]').count()) === 0, 'v2 不得渲染已删除的 detail-add-success');
    assert(m7Posts.length === 1 && m7Posts[0].qty === 2, `M7 提交加购数量应为 2，实际 ${JSON.stringify(m7Posts)}`);
    const m7Cart = await cartState(uM7Lim.token);
    assert(m7Cart.items.length === 1 && m7Cart.items[0].qty === 2 && limitSheetSkuIds.includes(m7Cart.items[0].sku_id), `M7 提交后服务端购物车数量应停在 2，实际 ${JSON.stringify(m7Cart.items.map((i) => i.qty))}`);
    mp.off('request', onM7Post);

    const uM8Lim = await makeMpUser('m8lim');
    await openMp(uM8Lim.token, `#/pages/product/list?keyword=${encodeURIComponent(limitSheetProd.name)}`);
    await mp.waitForSelector(`[data-testid="list-add-cart-${limitSheetProd.id}"]`);
    await mp.click(`[data-testid="list-add-cart-${limitSheetProd.id}"]`);
    await mp.waitForSelector('[data-testid="list-spec-sheet"]');
    const m8Posts = [];
    const onM8Post = (req) => {
      if (req.url().endsWith('/mp/cart/items') && req.method() === 'POST') m8Posts.push(req.postDataJSON());
    };
    mp.on('request', onM8Post);
    for (let i = 0; i < 3; i++) await mp.click('[data-testid="list-sheet-plus"]');
    assert((await mp.textContent('[data-testid="list-sheet-qty"]')).trim() === '2', 'M8 限购 2 库存 50 列表弹层数量最多应到 2');
    assert((await mp.getAttribute('[data-testid="list-sheet-plus"]', 'class')).includes('dis'), 'M8 达限购上限加号未置灰');
    await mp.click('[data-testid="list-sheet-plus"]');
    assert((await mp.textContent('[data-testid="list-sheet-qty"]')).trim() === '2', 'M8 置灰后继续点加号数量仍应为 2');
    await mp.click('[data-testid="list-sheet-add-cart"]');
    await mp.waitForFunction(() => (document.querySelector('[data-testid="list-add-tip"]')?.textContent || '').includes('已加入购物车'), { timeout: 8000 });
    assert(m8Posts.length === 1 && m8Posts[0].qty === 2, `M8 提交加购数量应为 2，实际 ${JSON.stringify(m8Posts)}`);
    const m8Cart = await cartState(uM8Lim.token);
    assert(m8Cart.items.length === 1 && m8Cart.items[0].qty === 2 && limitSheetSkuIds.includes(m8Cart.items[0].sku_id), `M8 提交后服务端购物车数量应停在 2，实际 ${JSON.stringify(m8Cart.items.map((i) => i.qty))}`);
    mp.off('request', onM8Post);
    pass('11 D-11-FINAL-01 加购弹层限购上限收紧：限购 2 库存 50 时 M7/M8 弹层最多到 2、加号置灰、提交数量与购物车也停在 2');

    // D-17-01 / O-17-03 回归：注入 34px 底部安全区后，三个底部吸附弹层确认按钮与详情底栏按钮均不压入安全区且可坐标点击命中
    const safeProd = await createProduct({
      name: '11安全区弹层回归款',
      skus: [{ price_cents: 9900, stock: 30 }, { price_cents: 10900, stock: 30 }],
      specValues: ['云白', '曜石黑'],
    });
    const uSafe = await makeMpUser('safearea');
    const cdp = await mpCtx.newCDPSession(mp);
    const SAFE_INSET = 34;
    const setBottomInset = async (px) => {
      await cdp.send('Emulation.setSafeAreaInsetsOverride', { insets: { top: 0, left: 0, right: 0, bottom: px } });
      await mp.waitForTimeout(150);
    };
    const measureSafeArea = async (testIds) => mp.evaluate((ids) => {
      const screenEl = document.querySelector('#mp-screen');
      const screen = screenEl.getBoundingClientRect();
      const mtabEl = document.querySelector('.mtab');
      const mbarEl = document.querySelector('.mbar');
      const maskEl = document.querySelector('.msheet-mask');
      const panelEl = document.querySelector('[data-testid="spec-sheet"], [data-testid="list-spec-sheet"]');
      return {
        screenBottom: Number(screen.bottom.toFixed(2)),
        mtabHeight: mtabEl ? Number(mtabEl.getBoundingClientRect().height.toFixed(2)) : null,
        mtabZ: mtabEl ? Number(getComputedStyle(mtabEl).zIndex) : null,
        mbarZ: mbarEl ? Number(getComputedStyle(mbarEl).zIndex) : null,
        mbarPadBottom: mbarEl ? parseFloat(getComputedStyle(mbarEl).paddingBottom) : null,
        maskZ: maskEl ? Number(getComputedStyle(maskEl).zIndex) : null,
        panelZ: panelEl ? Number(getComputedStyle(panelEl).zIndex) : null,
        items: ids.map((testid) => {
          const el = document.querySelector(`[data-testid="${testid}"]`);
          if (!el) return { testid, missing: true };
          const r = el.getBoundingClientRect();
          const cx = r.left + r.width / 2;
          const cy = r.top + r.height / 2;
          const hit = document.elementFromPoint(cx, cy);
          return {
            testid,
            gap: Number((screen.bottom - r.bottom).toFixed(2)),
            height: Number(r.height.toFixed(2)),
            cx,
            cy,
            hitOk: Boolean(hit && (hit === el || el.contains(hit))),
            hitDesc: hit ? `${hit.tagName}.${String(hit.className || '').slice(0, 40)}` : 'null',
          };
        }),
      };
    }, testIds);
    const measureInView = async (testIds) => {
      await mp.evaluate(() => document.querySelector('#preview-phone')?.scrollIntoView({ block: 'start' }));
      await mp.waitForTimeout(80);
      return measureSafeArea(testIds);
    };
    const assertButtonsClear = (m, label) => {
      for (const b of m.items) {
        assert(!b.missing && b.height >= 43.5, `${label} 按钮高度异常或被挤压：${JSON.stringify(b)}`);
        assert(b.gap >= SAFE_INSET, `${label} 按钮 ${b.testid} 底边距屏底 ${b.gap}px 小于安全区 ${SAFE_INSET}px`);
        assert(b.hitOk, `${label} 按钮 ${b.testid} 中心点未命中按钮本身，实际命中 ${b.hitDesc}`);
      }
    };
    const assertSheetZ = (m, label) => {
      assert(m.maskZ === 100 && m.panelZ === 101, `${label} 弹层层级须保持 mask=100/panel=101，实测 mask=${m.maskZ} panel=${m.panelZ}`);
    };
    let safeMetricsSummary = '';
    try {
      await openMp(uSafe.token, `#/pages/product/detail?id=${safeProd.id}`);
      await mp.waitForSelector('[data-testid="add-cart-btn"]');
      await setBottomInset(SAFE_INSET);

      // 0) 先记录底栏实测并在安全区下坐标点击「加入购物车」打开详情加购弹层
      const barInfo = await measureInView(['add-cart-btn', 'buy-now-btn']);
      const barAdd = barInfo.items[0];
      assert(barAdd.hitOk, `详情底栏「加入购物车」中心点命中异常：${barAdd.hitDesc}`);
      await mp.mouse.click(barAdd.cx, barAdd.cy);

      // 1) 详情加购弹层（cart-sheet-foot）
      await mp.waitForSelector('[data-testid="sheet-add-cart-btn"]');
      await setBottomInset(SAFE_INSET);
      const dcInfo = await measureInView(['sheet-add-cart-btn', 'sheet-buy-now-btn']);
      assertSheetZ(dcInfo, '详情加购弹层');
      assertButtonsClear(dcInfo, '详情加购弹层');
      await shootPhone(mp, '11-d17-01-detail-cart-safe34.png');
      await mp.evaluate(() => { const t = document.getElementById('mp-toast'); if (t) t.textContent = ''; });
      await mp.mouse.click(dcInfo.items[0].cx, dcInfo.items[0].cy);
      await mp.waitForSelector('[data-testid="spec-sheet"]', { state: 'detached' });
      await mp.waitForFunction(() => (document.getElementById('mp-toast')?.textContent || '').includes('已加入购物车'), undefined, { timeout: 8000 });
      assert((await mp.locator('[data-testid="detail-add-success"]').count()) === 0, 'v2 不得残留 detail-add-success');
      const cartAfterDetail = await cartState(uSafe.token);
      assert(cartAfterDetail.items.length === 1 && cartAfterDetail.items[0].qty === 1, `安全区下详情加购点击未真实入车：${JSON.stringify(cartAfterDetail.items)}`);

      // 2) 详情选规格弹层（v2 msheet-foot 双主按钮；本步验证弹层安全区与关闭交互，不改变购物车数量以便后续列表加购精确核对累计）
      await mp.click('[data-testid="open-sheet-btn"]');
      await mp.waitForSelector('[data-testid="sheet-add-cart-btn"]');
      assert((await mp.locator('[data-testid="sheet-confirm-btn"]').count()) === 0, 'v2 弹层已移除 sheet-confirm-btn，不得残留');
      await setBottomInset(SAFE_INSET);
      const dsInfo = await measureInView(['sheet-add-cart-btn', 'sheet-buy-now-btn']);
      assertSheetZ(dsInfo, '详情选规格弹层');
      assertButtonsClear(dsInfo, '详情选规格弹层');
      for (const b of dsInfo.items) assert(b.hitOk, `详情选规格弹层按钮中心点命中异常：${b.hitDesc}`);
      await shootPhone(mp, '11-d17-01-detail-select-safe34.png');
      await mp.click('.msheet-close');
      await mp.waitForSelector('[data-testid="spec-sheet"]', { state: 'detached' });
      const chosenText = (await mp.textContent('[data-testid="select-row"] .mspec-val')).trim();
      assert(chosenText.length > 0 && !chosenText.includes('请选择'), `详情已选规格文案异常：${chosenText}`);
      const cartAfterSelectClose = await cartState(uSafe.token);
      assert(
        cartAfterSelectClose.items.length === cartAfterDetail.items.length
          && cartAfterSelectClose.items.every((it, idx) => it.qty === cartAfterDetail.items[idx]?.qty),
        `关闭选规格弹层不应改动购物车：${JSON.stringify(cartAfterSelectClose.items)}`,
      );

      // 3) O-17-03 详情底栏 .mbar（弹层已关闭）：内边距、按钮底距与命中均避开安全区，z-index 仍为 5
      assert(barInfo.mbarZ === 5, `详情底栏 z-index 应保持 5，实测 ${barInfo.mbarZ}`);
      assert(barInfo.mbarPadBottom >= SAFE_INSET, `详情底栏 padding-bottom 应叠加安全区 ≥34px，实测 ${barInfo.mbarPadBottom}`);
      assertButtonsClear(barInfo, 'O-17-03 详情底栏');

      // 4) 列表多规格加购弹层（共享 cart-sheet-foot + mtab 层级/拦截不变）
      await openMp(uSafe.token, `#/pages/product/list?keyword=${encodeURIComponent(safeProd.name)}`);
      await mp.waitForSelector(`[data-testid="list-add-cart-${safeProd.id}"]`);
      await mp.click(`[data-testid="list-add-cart-${safeProd.id}"]`);
      await mp.waitForSelector('[data-testid="list-spec-sheet"]');
      await setBottomInset(SAFE_INSET);
      const lmInfo = await measureInView(['list-sheet-add-cart', 'list-sheet-buy-now']);
      assertSheetZ(lmInfo, '列表多规格加购弹层');
      assertButtonsClear(lmInfo, '列表多规格加购弹层');
      assert(lmInfo.mtabZ === 40 && Math.abs(lmInfo.mtabHeight - (62 + SAFE_INSET)) < 0.5, `列表底栏应保持 z40 且高度随安全区变 96px，实测 z=${lmInfo.mtabZ} h=${lmInfo.mtabHeight}`);
      await shootPhone(mp, '11-d17-01-list-sheet-safe34.png');

      // 底栏项不限定 nav 类型：安全区只关心弹层打开时底栏整体被弹层/遮罩拦截，
      // 不依赖前序套件发布的 /api/nav 是否含 cart（已发布四项无 cart 时同样成立）
      const tabHits = await mp.evaluate(() => {
        const bar = document.querySelector('.mtab');
        const tabs = bar ? [...bar.querySelectorAll('.mtab-item')] : [];
        return tabs.map((tab) => {
          const r = tab.getBoundingClientRect();
          const cx = r.left + r.width / 2, cy = r.top + r.height / 2;
          const hit = document.elementFromPoint(cx, cy);
          return {
            navType: tab.getAttribute('data-nav-type') || '',
            inTab: Boolean(hit && hit.closest('.mtab-item')),
            inOverlay: Boolean(hit && hit.closest('.msheet, .msheet-mask')),
          };
        });
      });
      assert(tabHits.length > 0, '列表页底栏未渲染任何 .mtab-item，无法核对弹层打开时底栏不可点');
      for (const th of tabHits) {
        assert(!th.inTab && th.inOverlay, `弹层打开时底栏位置须被弹层/遮罩覆盖而非命中底栏项：${JSON.stringify(th)}`);
      }
      assert(mp.url().includes('pages/product/list') && await mp.locator('[data-testid="list-spec-sheet"]').count() === 1, '弹层打开时路由与弹层状态应保持不变');

      await mp.mouse.click(lmInfo.items[0].cx, lmInfo.items[0].cy);
      await mp.waitForFunction(() => (document.querySelector('[data-testid="list-add-tip"]')?.textContent || '').includes('已加入购物车'), undefined, { timeout: 8000 });
      await mp.waitForSelector('[data-testid="list-spec-sheet"]', { state: 'detached' });
      const cartAfterList = await cartState(uSafe.token);
      const safeSkuIds = safeProd.mp.skus.map((s) => s.id);
      const safeQtyTotal = cartAfterList.items.filter((i) => safeSkuIds.includes(i.sku_id)).reduce((sum, i) => sum + i.qty, 0);
      assert(safeQtyTotal === 2, `安全区下列表弹层点击加购后该商品服务端购物车累计应为 2 件：${JSON.stringify(cartAfterList.items)}`);

      safeMetricsSummary = `inset=${SAFE_INSET}，mbar底距=${barInfo.items.map((b) => b.gap).join('/')}，详情加购底距=${dcInfo.items.map((b) => b.gap).join('/')}，选规格确认底距=${dsInfo.items[0].gap}，列表加购底距=${lmInfo.items.map((b) => b.gap).join('/')}，均已坐标点击命中生效，z=40/100/101 与拦截不变，底栏 ${tabHits.length} 项（${tabHits.map((t) => t.navType).join('/')}）中心点均被弹层/遮罩覆盖，选中=${chosenText}`;
    } finally {
      await setBottomInset(0);
    }
    pass('11 D-17-01/O-17-03 底部安全区 34px 下三个底部弹层与详情底栏按钮均完整避开安全区、坐标点击命中且层级/底栏拦截不变', safeMetricsSummary);

    // 已登录详情加购不携带分销参数（CART-E-19 / D-03）与累加、库存截断
    const addProd = await createProduct({ name: '11详情累加截断款', skus: [{ price_cents: 8900, stock: 8 }] });
    const addSku = addProd.mp.skus[0];
    const uAdd = await makeMpUser('add');
    await openMp(uAdd.token, `#/pages/product/detail?id=${addProd.id}&dist=DIST_SHARE_IGNORED`);
    await mp.waitForSelector('[data-testid="add-cart-btn"]');
    const distAddBodies = [];
    const onAddPost = (req) => {
      if (req.url().endsWith('/mp/cart/items') && req.method() === 'POST') distAddBodies.push(req.postDataJSON());
    };
    mp.on('request', onAddPost);
    await mp.click('[data-testid="add-cart-btn"]');
    await mp.waitForSelector('[data-testid="sheet-add-cart-btn"]');
    await mp.click('[data-testid="sheet-qty-plus"]');
    await mp.evaluate(() => { const t = document.getElementById('mp-toast'); if (t) t.textContent = ''; });
    await mp.click('[data-testid="sheet-add-cart-btn"]');
    await mp.waitForSelector('[data-testid="spec-sheet"]', { state: 'detached' });
    await mp.waitForFunction(() => (document.getElementById('mp-toast')?.textContent || '').includes('已加入购物车'), undefined, { timeout: 8000 });
    assert((await mp.locator('[data-testid="detail-add-success"]').count()) === 0 && (await mp.locator('[data-testid="detail-cart-badge"]').count()) === 0, 'v2 不得残留 detail-add-success 或详情角标');
    const cartAfterFirstAdd = await cartState(uAdd.token);
    assert(cartAfterFirstAdd.items.some((i) => i.sku_id === addSku.id && i.qty === 2), `加购后服务端购物车该 SKU 应为 2 件（替代原角标 2 断言）：${JSON.stringify(cartAfterFirstAdd.items)}`);
    assert(distAddBodies.length === 1 && JSON.stringify(Object.keys(distAddBodies[0]).sort()) === JSON.stringify(['qty', 'sku_id']), `加购请求携带了非 sku_id/qty 参数：${JSON.stringify(distAddBodies[0])}`);

    // 预置到 6 件再加 5 件：库存 8 截断为 8 并提示库存仅剩 8 件
    await mpApi(uAdd.token, 'POST', '/mp/cart/items', { sku_id: addSku.id, qty: 4 });
    await mp.click('[data-testid="add-cart-btn"]');
    await mp.waitForSelector('[data-testid="sheet-add-cart-btn"]');
    for (let i = 1; i < 5; i++) await mp.click('[data-testid="sheet-qty-plus"]');
    await mp.evaluate(() => { const t = document.getElementById('mp-toast'); if (t) t.textContent = ''; });
    await mp.click('[data-testid="sheet-add-cart-btn"]');
    await mp.waitForSelector('[data-testid="spec-sheet"]', { state: 'detached' });
    await mp.waitForFunction(() => (document.getElementById('mp-toast')?.textContent || '').includes('库存仅剩 8 件'), undefined, { timeout: 8000 });
    const afterClampCart = await cartState(uAdd.token);
    assert(afterClampCart.items.length === 1 && afterClampCart.items[0].qty === 8, `库存截断后应仍为 1 行 ×8，实际 ${JSON.stringify(afterClampCart.items.map((i) => i.qty))}`);
    mp.off('request', onAddPost);
    pass('11 CART-N-01/02/E-01/E-19 已登录详情加购同 SKU 累加、超库存截断提示与请求体无分销参数');

    // ================= D. 购物车页勾选持久化、汇总、改量与回滚 =================
    const selP1 = await createProduct({ name: '11勾选商品A', skus: [{ price_cents: 8900, stock: 50 }] });
    const selP2 = await createProduct({ name: '11勾选商品B', skus: [{ price_cents: 16900, stock: 50 }] });
    const selP3 = await createProduct({ name: '11勾选商品C', skus: [{ price_cents: 25900, stock: 50 }] });
    const uSel = await makeMpUser('sel');
    const s1 = selP1.mp.skus[0].id, s2 = selP2.mp.skus[0].id, s3 = selP3.mp.skus[0].id;
    await mpApi(uSel.token, 'POST', '/mp/cart/items', { sku_id: s1, qty: 2 });
    await mpApi(uSel.token, 'POST', '/mp/cart/items', { sku_id: s2, qty: 1 });
    await mpApi(uSel.token, 'POST', '/mp/cart/items', { sku_id: s3, qty: 1 });
    await mpApi(uSel.token, 'POST', '/mp/cart/items/remove', { sku_ids: [] }).catch(() => {});
    // 取消 C 勾选（验证默认非全选口径）后再全选一次统一态
    await mpApi(uSel.token, 'PATCH', `/mp/cart/items/${s3}/selected`, { selected: false });
    await mpApi(uSel.token, 'POST', '/mp/cart/select-all', { selected: true });

    await openMp(uSel.token, '#/pages/cart/index');
    await mp.waitForSelector('[data-testid="cart-row-' + s1 + '"]');
    assert((await mp.textContent('[data-testid="cart-summary-amount"]')).trim() === '¥606.00', '默认全选合计应为 ¥606.00');
    assert((await mp.textContent('[data-testid="cart-summary-qty"]')).trim() === '4', '默认已选应为 4 件');
    assert(await mp.locator('.allsel .cbox.on').count() === 1, '全选框应为选中态');

    await mp.click(`[data-testid="cart-select-${s3}"]`);
    await mp.waitForFunction(() => document.querySelector('[data-testid="cart-summary-amount"]')?.textContent?.trim() === '¥347.00');
    assert(!(await mp.locator('.allsel .cbox.on').count()), '取消单项后全选应取消');
    // 重新进入页面验证服务端持久化 selected=false
    await openMp(uSel.token, '#/pages/cart/index');
    await mp.waitForSelector('[data-testid="cart-select-' + s3 + '"]');
    assert(!(await mp.getAttribute(`[data-testid="cart-select-${s3}"]`, 'class')).includes('on'), '取消勾选未持久化到服务端，重进被恢复勾选');
    assert((await mp.textContent('[data-testid="cart-summary-amount"]')).trim() === '¥347.00', '重进合计应为 ¥347.00');

    await mp.click('[data-testid="cart-select-all"]');
    await mp.waitForFunction(() => document.querySelector('[data-testid="cart-summary-qty"]')?.textContent?.trim() === '4');
    await mp.click('[data-testid="cart-select-all"]');
    await mp.waitForFunction(() => document.querySelector('[data-testid="cart-summary-qty"]')?.textContent?.trim() === '0');
    assert((await mp.getAttribute('[data-testid="cart-checkout-btn"]', 'class')).includes('off'), '未勾选时去结算按钮未置灰');
    await mp.click('[data-testid="cart-checkout-btn"]', { force: true });
    await mp.waitForTimeout(300);
    assert(mp.url().includes('pages/cart/index'), '未勾选商品点击置灰去结算不应跳转');
    await auditVisual(mp, 'mp11-m1-cart-list', '#mp-screen');
    await shootPhone(mp, 'mp11-m1-cart-list.png');
    pass('11 CART-SEL/服务端持久化：默认全选汇总 ¥606.00、取消单项 ¥347.00 持久化、全选切换与未选去结算置灰');

    // 乐观改量与失败回滚
    const uQty = await makeMpUser('qty');
    await mpApi(uQty.token, 'POST', '/mp/cart/items', { sku_id: s1, qty: 2 });
    await openMp(uQty.token, '#/pages/cart/index');
    await mp.waitForSelector(`[data-testid="cart-plus-${s1}"]`);
    await Promise.all([
      mp.waitForResponse((r) => r.url().endsWith(`/mp/cart/items/${s1}`) && r.request().method() === 'PATCH' && r.status() === 200),
      mp.click(`[data-testid="cart-plus-${s1}"]`),
    ]);
    assert((await mp.textContent(`[data-testid="cart-qty-${s1}"]`)).trim() === '3', '改量 +1 后界面应为 3');
    assert((await mp.textContent('[data-testid="cart-summary-amount"]')).trim() === '¥267.00', '改量后合计应为 ¥267.00');
    await mp.reload({ waitUntil: 'networkidle' });
    await mp.waitForSelector(`[data-testid="cart-qty-${s1}"]`);
    assert((await mp.textContent(`[data-testid="cart-qty-${s1}"]`)).trim() === '3', '刷新后服务端数量应为 3');

    await seedStorageAndHashNavigate({
      token: uQty.token,
      fromHash: '#/pages/cart/index',
      targetHash: '#/pages/cart/index',
      fault: 'cart_qty_fail',
    });
    await mp.waitForSelector(`[data-testid="cart-qty-${s1}"]`);
    await mp.waitForFunction((id) => document.querySelector(`[data-testid="cart-qty-${id}"]`)?.textContent?.trim() === '3', s1, { timeout: 8000 });
    await mp.click(`[data-testid="cart-plus-${s1}"]`);
    await mp.waitForFunction(() => (document.querySelector('[data-testid="cart-action-tip"]')?.textContent || '').length > 5, { timeout: 8000 });
    const rollbackQty = (await mp.textContent(`[data-testid="cart-qty-${s1}"]`)).trim();
    assert(rollbackQty === '3', `改量失败未回滚到 3，实际 ${rollbackQty}`);
    assert(((await cartState(uQty.token)).items.find((i) => i.sku_id === s1))?.qty === 3, '改量失败后服务端数量被改');
    const qtyTipText = await mp.textContent('[data-testid="cart-action-tip"]');
    assert(qtyTipText.includes('重试') && !qtyTipText.includes('操作失败'), `改量失败提示不具体：${qtyTipText}`);
    await mp.selectOption('#fault-select', 'none');
    pass('11 CART-QTY-02/CART-N-06 改量先更新界面与合计、服务端持久化，请求失败回滚并提示重试');

    // 商品限购 409 PURCHASE_LIMIT_EXCEEDED 提示带剩余可购数
    const plProd = await createProduct({ name: '11前端限购提示款', skus: [{ price_cents: 12900, stock: 50 }], purchaseLimit: 2 });
    const plSku = plProd.mp.skus[0];
    const uPl = await makeMpUser('plerr');
    await mpApi(uPl.token, 'POST', '/mp/cart/items', { sku_id: plSku.id, qty: 1 });
    // 下单预占 2 件中的 1 件再叠加购物车 1 件后剩余可购不足；直接在详情再加 2 触发跨 SKU/占用超限
    await mpApi(uPl.token, 'POST', '/mp/cart/items', { sku_id: plSku.id, qty: 1 }); // 购物车现为 2 已达限购上限
    await openMp(uPl.token, `#/pages/product/detail?id=${plProd.id}`);
    await mp.waitForSelector('[data-testid="add-cart-btn"]');
    await mp.click('[data-testid="add-cart-btn"]');
    await mp.waitForSelector('[data-testid="sheet-add-cart-btn"]');
    await mp.click('[data-testid="sheet-add-cart-btn"]');
    await mp.waitForSelector('[data-testid="sheet-cart-error"]');
    const plErrSheetText = await mp.textContent('[data-testid="sheet-cart-error"]');
    assert(plErrSheetText.includes('每人限购 2 件') && plErrSheetText.includes('剩余可购 0 件'), `限购 409 提示未带剩余可购数：${plErrSheetText}`);
    assert(!plErrSheetText.includes('操作失败'), '限购错误出现笼统「操作失败」');
    await auditVisual(mp, 'mp11-purchase-limit-error', '#mp-screen');
    pass('11 CART/PURCHASE_LIMIT_EXCEEDED 详情加购触发服务端 409 时展示「每人限购 N 件 + 剩余可购 M 件」具体提示', plErrSheetText.trim());

    // CART_ITEM_NOT_FOUND：服务端已移除，前端改量回滚并提示具体原因
    const uGone = await makeMpUser('gone');
    await mpApi(uGone.token, 'POST', '/mp/cart/items', { sku_id: s1, qty: 2 });
    await openMp(uGone.token, '#/pages/cart/index');
    await mp.waitForSelector(`[data-testid="cart-plus-${s1}"]`);
    await mpApi(uGone.token, 'POST', '/mp/cart/items/remove', { sku_ids: [s1] });
    await mp.click(`[data-testid="cart-plus-${s1}"]`);
    await mp.waitForFunction(() => (document.querySelector('[data-testid="cart-action-tip"]')?.textContent || '').includes('已不在购物车'), { timeout: 8000 });
    assert((await mp.textContent(`[data-testid="cart-qty-${s1}"]`)).trim() === '2', 'CART_ITEM_NOT_FOUND 后界面数量应回滚为 2');
    pass('11 CART_ITEM_NOT_FOUND 改量返回 404 时回滚数量并提示商品已不在购物车（可下拉刷新）');

    // ================= E. 左滑删除、幂等删除与失败恢复 =================
    const uDel = await makeMpUser('del');
    await mpApi(uDel.token, 'POST', '/mp/cart/items', { sku_id: s1, qty: 1 });
    await mpApi(uDel.token, 'POST', '/mp/cart/items', { sku_id: s2, qty: 1 });
    await openMp(uDel.token, '#/pages/cart/index');
    await mp.waitForSelector(`[data-testid="cart-row-${s1}"]`);

    await mp.evaluate((skuId) => {
      const el = document.querySelector(`[data-testid="cart-row-${skuId}"]`);
      const fire = (type, x) => {
        const ev = new Event(type, { bubbles: true, cancelable: true });
        const pt = { clientX: x, clientY: 420 };
        Object.defineProperty(ev, 'touches', { value: type === 'touchend' ? [] : [pt] });
        Object.defineProperty(ev, 'changedTouches', { value: [pt] });
        el.dispatchEvent(ev);
      };
      fire('touchstart', 310);
      fire('touchmove', 250);
      fire('touchmove', 180);
      fire('touchend', 180);
    }, s1);
    await mp.waitForFunction((id) => document.querySelector(`[data-testid="cart-row-${id}"]`)?.getAttribute('style')?.includes('-80px'), s1, { timeout: 5000 });
    await mp.click(`[data-testid="cart-delete-${s1}"]`);
    await mp.waitForSelector(`[data-testid="cart-row-${s1}"]`, { state: 'detached' });
    const delDeadline = Date.now() + 8000;
    let delCartState = await cartState(uDel.token);
    while (delCartState.items.some((i) => i.sku_id === s1) && Date.now() < delDeadline) {
      await new Promise((r) => setTimeout(r, 150));
      delCartState = await cartState(uDel.token);
    }
    assert(!delCartState.items.some((i) => i.sku_id === s1), '左滑删除后服务端仍有该项');
    const reDel = await mpApi(uDel.token, 'POST', '/mp/cart/items/remove', { sku_ids: [s1] });
    assert(reDel.status === 200, '重复删除同一 SKU 应幂等返回 200');

    await seedStorageAndHashNavigate({
      token: uDel.token,
      fromHash: '#/pages/cart/index',
      targetHash: '#/pages/cart/index',
      fault: 'cart_remove_fail',
    });
    await mp.waitForSelector(`[data-testid="cart-row-${s2}"]`);
    await mp.evaluate((skuId) => {
      const el = document.querySelector(`[data-testid="cart-row-${skuId}"]`);
      const fire = (type, x) => {
        const ev = new Event(type, { bubbles: true, cancelable: true });
        const pt = { clientX: x, clientY: 420 };
        Object.defineProperty(ev, 'touches', { value: type === 'touchend' ? [] : [pt] });
        Object.defineProperty(ev, 'changedTouches', { value: [pt] });
        el.dispatchEvent(ev);
      };
      fire('touchstart', 310);
      fire('touchmove', 180);
      fire('touchend', 180);
    }, s2);
    await mp.waitForFunction((id) => document.querySelector(`[data-testid="cart-row-${id}"]`)?.getAttribute('style')?.includes('-80px'), s2, { timeout: 5000 });
    await mp.click(`[data-testid="cart-delete-${s2}"]`);
    await mp.waitForFunction((id) => Boolean(document.querySelector(`[data-testid="cart-row-${id}"]`)), s2, { timeout: 8000 });
    await mp.waitForFunction(() => (document.querySelector('[data-testid="cart-action-tip"]')?.textContent || '').includes('删除'), { timeout: 5000 });
    assert((await cartState(uDel.token)).items.some((i) => i.sku_id === s2), '删除失败后服务端行丢失');
    await mp.selectOption('#fault-select', 'none');
    pass('11 CART-N-07/E-23 左滑露出删除、幂等重复删除返回成功，删除失败恢复原行并提示');

    // ================= F. 失效置灰、详情跳转、一键清理取消与确认（M4/M5） =================
    const invOff = await createProduct({ name: '11将下架失效款', skus: [{ price_cents: 39900, stock: 5 }] });
    const invStock = await createProduct({ name: '11将售罄失效款', skus: [{ price_cents: 54020, stock: 1 }] });
    const uInv = await makeMpUser('inv');
    await mpApi(uInv.token, 'POST', '/mp/cart/items', { sku_id: s1, qty: 2 });
    await mpApi(uInv.token, 'POST', '/mp/cart/items', { sku_id: s2, qty: 1 });
    await mpApi(uInv.token, 'POST', '/mp/cart/items', { sku_id: invOff.mp.skus[0].id, qty: 1 });
    await mpApi(uInv.token, 'POST', '/mp/cart/items', { sku_id: invStock.mp.skus[0].id, qty: 1 });
    await adminApi(`/admin/products/${invOff.id}/off-sale`, 'POST');
    // 另一买家下单锁定唯一库存 -> uInv 对应 SKU 可用库存变 0（已售罄）
    const otherBuyer = await makeMpUser('buyout');
    await mpApi(otherBuyer.token, 'POST', '/mp/cart/items', { sku_id: invStock.mp.skus[0].id, qty: 1 });
    const otherAddr = await makeAddress(otherBuyer.token);
    const lockOrder = await mpApi(otherBuyer.token, 'POST', '/mp/orders', { sku_id: invStock.mp.skus[0].id, qty: 1, address_id: otherAddr.id, nonce: `c11lock_${nonce()}` });
    assert(lockOrder.status === 200, `锁库造售罄失败：${lockOrder.status} ${JSON.stringify(lockOrder.body)}`);
    createdOrderNos.push(lockOrder.body.order_no);

    await openMp(uInv.token, '#/pages/cart/index');
    await mp.waitForSelector('[data-testid="cart-invalid-count"]');
    assert((await mp.textContent('[data-testid="cart-invalid-count"]')).trim() === '失效商品 2 件', '失效标题应为 2 件');
    const labels = await mp.locator('.inv-tag').allTextContents();
    assert(labels.includes('已下架') && labels.includes('已售罄'), `失效标签不符：${labels.join(',')}`);
    assert((await mp.textContent('[data-testid="cart-summary-amount"]')).trim() === '¥347.00', '失效项不得计入合计');
    await mp.click(`[data-testid="cart-select-${invOff.mp.skus[0].id}"]`, { force: true });
    await mp.waitForTimeout(200);
    assert((await mp.textContent('[data-testid="cart-summary-amount"]')).trim() === '¥347.00', '点击失效勾选框改变了合计');
    await shootPhone(mp, 'mp11-m4-invalid.png');
    await auditVisual(mp, 'mp11-m4-invalid', '#mp-screen');

    // 点失效项查看详情（下架态）
    await mp.click(`[data-testid="cart-invalid-row-${invOff.mp.skus[0].id}"]`);
    await mp.waitForSelector('[data-state="off_sale"]', { timeout: 10000 });
    await openMp(uInv.token, '#/pages/cart/index');
    await mp.waitForSelector('[data-testid="cart-clear-invalid-btn"]');

    const clearReqs = [];
    const onClearReq = (req) => {
      if (req.url().includes('/mp/cart/invalid/clear') || req.url().includes('/mp/cart/items/remove')) clearReqs.push(req.url());
    };
    mp.on('request', onClearReq);
    await mp.click('[data-testid="cart-clear-invalid-btn"]');
    await mp.waitForSelector('[data-testid="cart-clear-dialog"]');
    const dlgText = await mp.textContent('[data-testid="cart-clear-dialog"]');
    assert(dlgText.includes('清理 2 件失效商品') && dlgText.includes('清理后不可恢复'), `M5 弹层文案不符：${dlgText}`);
    await auditVisual(mp, 'mp11-m5-clear-confirm', '#mp-screen');
    await shootPhone(mp, 'mp11-m5-clear-confirm.png');
    await mp.click('[data-testid="cart-clear-cancel"]');
    await mp.waitForSelector('[data-testid="cart-clear-dialog"]', { state: 'detached' });
    assert((await mp.locator('.inv-tag').count()) === 2, '取消清理后失效项减少');
    assert(clearReqs.length === 0, '取消一键清理调用了删除接口');

    await mp.click('[data-testid="cart-clear-invalid-btn"]');
    await mp.waitForSelector('[data-testid="cart-clear-dialog"]');
    await mp.click('[data-testid="cart-clear-confirm"]');
    await mp.waitForSelector('[data-testid="cart-clear-dialog"]', { state: 'detached' });
    await mp.waitForFunction(() => (document.querySelector('[data-testid="cart-action-tip"]')?.textContent || '').includes('已清理 2 件失效商品'), { timeout: 8000 });
    assert(await mp.locator('[data-testid="cart-invalid-card"]').count() === 0, '确认清理后失效区未消失');
    assert((await mp.locator('[data-testid="cart-valid-card"] .ci').count()) === 2, '一键清理误删有效商品');
    assert((await mp.textContent('[data-testid="cart-summary-amount"]')).trim() === '¥347.00', '清理后有效合计被改变');
    mp.off('request', onClearReq);
    pass('11 M4/M5 失效置灰分组不计合计、点击查看下架详情、一键清理取消不请求/确认只删失效项（CART-E-22）');

    // 未登录本地失效一键清理：只清本地，不调服务端
    const guestOffProd = await createProduct({ name: '11本地下架项', skus: [{ price_cents: 12000, stock: 5 }] });
    await openMp('', `#/pages/product/detail?id=${guestOffProd.id}`);
    await mp.waitForSelector('[data-testid="add-cart-btn"]');
    await mp.click('[data-testid="add-cart-btn"]');
    await mp.waitForSelector('[data-testid="sheet-add-cart-btn"]');
    await mp.click('[data-testid="sheet-add-cart-btn"]');
    await mp.waitForSelector('[data-testid="spec-sheet"]', { state: 'detached' });
    await mp.waitForFunction(() => (document.getElementById('mp-toast')?.textContent || '').includes('已加入购物车'), undefined, { timeout: 8000 });
    await adminApi(`/admin/products/${guestOffProd.id}/off-sale`, 'POST');

    const guestInvalidWriteUrls = [];
    const onGuestWrite = (req) => {
      if (req.url().includes('/mp/cart') && req.method() !== 'GET') guestInvalidWriteUrls.push(req.url());
    };
    mp.on('request', onGuestWrite);
    await mp.evaluate((h) => { window.location.hash = h; }, '#/pages/cart/index');
    await mp.waitForSelector('[data-testid="cart-invalid-count"]', { timeout: 10000 });
    assert((await mp.textContent('[data-testid="cart-invalid-count"]')).includes('1 件'), '未登录加购后下架商品未判为失效');
    await mp.click('[data-testid="cart-clear-invalid-btn"]');
    await mp.waitForSelector('[data-testid="cart-clear-dialog"]');
    await mp.click('[data-testid="cart-clear-confirm"]');
    await mp.waitForSelector('[data-testid="cart-clear-dialog"]', { state: 'detached' });
    const afterGuestClearRaw = await mp.evaluate((k) => window.localStorage.getItem(k), guestKey);
    const afterGuestItems = afterGuestClearRaw ? JSON.parse(afterGuestClearRaw).items : [];
    assert(afterGuestItems.every((i) => i.sku_id !== guestOffProd.mp.skus[0].id), '本机失效项未从 localStorage 清除');
    assert(guestInvalidWriteUrls.length === 0, '未登录清理本地失效调用了服务端写接口');
    mp.off('request', onGuestWrite);
    pass('11 CART-E-25 未登录本机商品下架后标灰展示，一键清理仅删本地失效项且不调用服务端写接口');

    // ================= G. 登录合并、价格服务端、batch_id 幂等、失败重试与真实登录流 =================
    const mA = await createProduct({ name: '11合并A', skus: [{ price_cents: 8900, stock: 10 }] });
    const mB = await createProduct({ name: '11合并B', skus: [{ price_cents: 10000, stock: 5 }] });
    const mCOff = await createProduct({ name: '11合并下架C', skus: [{ price_cents: 5000, stock: 5 }] });
    const mD = await createProduct({ name: '11合并新增D', skus: [{ price_cents: 6600, stock: 8 }] });
    const skuA = mA.mp.skus[0].id, skuB = mB.mp.skus[0].id, skuC = mCOff.mp.skus[0].id, skuD = mD.mp.skus[0].id;
    const uMerge = await makeMpUser('merge');
    await mpApi(uMerge.token, 'POST', '/mp/cart/items', { sku_id: skuA, qty: 3 });
    await mpApi(uMerge.token, 'POST', '/mp/cart/items', { sku_id: skuB, qty: 3 });
    await adminApi(`/admin/products/${mCOff.id}/off-sale`, 'POST');
    // 本地快照价刻意写旧参考价，合并后价格与合计以服务端当前价为准
    const guestPayload = {
      version: 1,
      items: [
        { sku_id: skuA, qty: 2, added_at: new Date().toISOString(), snapshot: { product_id: mA.id, name: mA.name, spec_text: '默认', price_cents: 8900, image_url: '', valid_hint: 'valid', available_stock: 10 } },
        { sku_id: skuB, qty: 4, added_at: new Date().toISOString(), snapshot: { product_id: mB.id, name: mB.name, spec_text: '默认', price_cents: 10000, image_url: '', valid_hint: 'valid', available_stock: 5 } },
        { sku_id: skuC, qty: 1, added_at: new Date().toISOString(), snapshot: { product_id: mCOff.id, name: mCOff.name, spec_text: '默认', price_cents: 5000, image_url: '', valid_hint: 'valid', available_stock: 5 } },
        { sku_id: skuD, qty: 2, added_at: new Date().toISOString(), snapshot: { product_id: mD.id, name: mD.name, spec_text: '默认', price_cents: 6600, image_url: '', valid_hint: 'valid', available_stock: 8 } },
      ],
    };
    const mergeReqBodies = [];
    const onMergeReq = (req) => {
      if (req.url().endsWith('/mp/cart/merge') && req.method() === 'POST') mergeReqBodies.push(req.postDataJSON());
    };
    mp.on('request', onMergeReq);
    await seedStorageAndHashNavigate({
      token: uMerge.token,
      storage: { [guestKey]: guestPayload },
      fromHash: '#/pages/login/index',
      targetHash: '#/pages/cart/index',
    });
    await mp.waitForSelector('[data-testid="cart-merge-notice"]', { timeout: 15000 });
    const mergeNoticeText = await mp.textContent('[data-testid="cart-merge-notice"]');
    assert(mergeNoticeText.includes('已合并') && mergeNoticeText.includes('按库存调整') && mergeNoticeText.includes('未加入'), `合并结果提示摘要缺失：${mergeNoticeText}`);
    const mergedState = await cartState(uMerge.token);
    const qtyOf = (sku) => mergedState.items.find((i) => i.sku_id === sku)?.qty;
    assert(qtyOf(skuA) === 5 && qtyOf(skuB) === 5 && qtyOf(skuD) === 2, `合并数量不符：A=${qtyOf(skuA)} B=${qtyOf(skuB)} D=${qtyOf(skuD)}`);
    assert(!mergedState.items.some((i) => i.sku_id === skuC && i.valid), '本地已下架商品被错误合并为有效项');
    const storedAfterMerge = await mp.evaluate((k) => window.localStorage.getItem(k), guestKey);
    assert(!storedAfterMerge || JSON.parse(storedAfterMerge).items.length === 0, '合并成功后本机暂存未清空');
    assert(mergeReqBodies.length === 1, `自动合并请求次数异常：${mergeReqBodies.length}`);
    mp.off('request', onMergeReq);

    // 同一 batch_id 重放 3 次：服务端数量不翻倍（CART-MERGE-07 / E-09）
    const firstBatch = mergeReqBodies[0];
    const qtySnapshotBeforeReplay = mergedState.items.map((i) => `${i.sku_id}:${i.qty}`).sort().join(',');
    for (let i = 0; i < 3; i++) {
      const replay = await mpApi(uMerge.token, 'POST', '/mp/cart/merge', firstBatch);
      assert(replay.status === 200, `同 batch_id 重放失败：${replay.status}`);
    }
    const afterReplayState = await cartState(uMerge.token);
    assert(afterReplayState.items.map((i) => `${i.sku_id}:${i.qty}`).sort().join(',') === qtySnapshotBeforeReplay, '同 batch_id 重放导致购物车数量翻倍');
    pass('11 CART-N-12/13/14 与 MERGE-07 登录合并相加/库存截断/失效不入库/提示摘要、成功后清空暂存及同 batch_id 重放不翻倍');

    // 合并失败（500/网络注入）保留暂存与同 batch_id 重试成功（CART-E-10）
    const uMFail = await makeMpUser('mfail');
    const guestOne = {
      version: 1,
      items: [{ sku_id: skuD, qty: 2, added_at: new Date().toISOString(), snapshot: { product_id: mD.id, name: mD.name, spec_text: '默认', price_cents: 6600, image_url: '', valid_hint: 'valid', available_stock: 8 } }],
    };
    const mergeAttemptIds = [];
    const onRetryReq = (req) => {
      if (req.url().endsWith('/mp/cart/merge') && req.method() === 'POST') mergeAttemptIds.push(req.postDataJSON().batch_id);
    };
    await seedStorageAndHashNavigate({
      token: uMFail.token,
      storage: { [guestKey]: guestOne },
      fromHash: '#/pages/login/index',
      targetHash: '#/pages/cart/index',
      fault: 'cart_merge_fail',
    });
    await mp.waitForSelector('[data-testid="cart-merge-retry"]', { timeout: 15000 });
    assert((await mp.textContent('[data-testid="cart-merge-retry"]')).includes('合并失败，点击重试'), '合并失败重试条文案不符');
    const retainedRaw = await mp.evaluate((k) => window.localStorage.getItem(k), guestKey);
    assert(retainedRaw && JSON.parse(retainedRaw).items[0].qty === 2, '合并失败本机暂存被清空');
    assert(!((await cartState(uMFail.token)).items.some((i) => i.sku_id === skuD)), '失败合并仍向服务端写入了数据');
    mp.on('request', onRetryReq);
    await mp.selectOption('#fault-select', 'none');
    await mp.click('[data-testid="cart-merge-retry"]');
    await mp.waitForSelector('[data-testid="cart-merge-retry"]', { state: 'detached', timeout: 15000 });
    await mp.waitForFunction((sku) => Boolean(document.querySelector(`[data-testid="cart-row-${sku}"]`)), skuD, { timeout: 10000 });
    assert(mergeAttemptIds.length >= 1, '点击重试未发出合并请求');
    assert((await cartState(uMFail.token)).items.find((i) => i.sku_id === skuD)?.qty === 2, '重试合并后服务端数量应为 2');
    mp.off('request', onRetryReq);
    pass('11 CART-E-10 合并失败保留本机暂存并展示「合并失败，点击重试」，恢复后点击重试合并成功');

    // CART-N-11 / A-07：未登录点「登录后结算」→ v2 登录页勾选协议 + 手机号快捷登录 → 自动合并并回到购物车
    const realOpenid = `c11_ui_${runTag}_${Date.now().toString(36)}`;
    const realPhone = uniquePhone('137');
    await openMp('', `#/pages/product/detail?id=${mD.id}`);
    await mp.waitForSelector('[data-testid="add-cart-btn"]');
    await mp.click('[data-testid="add-cart-btn"]');
    await mp.waitForSelector('[data-testid="sheet-add-cart-btn"]');
    await mp.click('[data-testid="sheet-add-cart-btn"]');
    await mp.waitForSelector('[data-testid="spec-sheet"]', { state: 'detached' });
    await mp.waitForFunction(() => (document.getElementById('mp-toast')?.textContent || '').includes('已加入购物车'), undefined, { timeout: 8000 });
    const gBeforeLogin = JSON.parse((await mp.evaluate((k) => window.localStorage.getItem(k), guestKey)) || '{"items":[]}').items;
    assert(gBeforeLogin.length === 1 && gBeforeLogin[0].qty === 1, `登录前本机暂存应为 1 款 ×1：${JSON.stringify(gBeforeLogin)}`);
    const addedSkuId = gBeforeLogin[0].sku_id;
    assert((await mp.locator('[data-testid="detail-cart-entry"]').count()) === 0, 'v2 详情页不得残留 detail-cart-entry');
    await mp.evaluate(() => { window.location.hash = '#/pages/cart/index'; });
    await mp.waitForSelector('[data-testid="cart-guest-checkout-btn"]');
    await mp.click('[data-testid="cart-guest-checkout-btn"]');
    await mp.waitForSelector('[data-testid="login-phone-btn"]', { timeout: 10000 });
    assert(mp.url().includes('redirect='), '未登录点登录后结算未跳转登录页并携带 redirect');
    assert((await mp.locator('[data-testid="login-direct-btn"]').count()) === 0 && (await mp.locator('[data-testid="agree-privacy"]').count()) === 0, '登录页不得残留 login-direct-btn / agree-privacy');
    await mp.fill('#mock-openid', realOpenid);
    await mp.fill('#mock-phone', realPhone);
    await mp.selectOption('#mock-phone-mode', 'ok');
    assert(await mp.isDisabled('[data-testid="login-phone-btn"]'), '未勾选协议时快捷登录必须 aria-disabled');
    await mp.click('[data-testid="agree-hit"]');
    await mp.waitForFunction(() => document.querySelector('[data-testid="login-phone-btn"]')?.getAttribute('open-type') === 'getPhoneNumber', undefined, { timeout: 5000 });
    await mp.click('[data-testid="login-phone-btn"]');
    await mp.waitForSelector('[data-testid="cart-row-' + addedSkuId + '"]', { timeout: 20000 });
    assert(mp.url().includes('pages/cart/index'), '登录成功后未回到购物车页');
    const uiToken = await mp.evaluate(() => window.localStorage.getItem('hope.mp.token'));
    assert(uiToken, 'UI 登录后未写入 hope.mp.token');
    assert((await cartState(uiToken)).items.some((i) => i.sku_id === addedSkuId && i.qty === 1), '真实登录合并后服务端缺少本机商品');
    const realGuestAfter = await mp.evaluate((k) => window.localStorage.getItem(k), guestKey);
    assert(!realGuestAfter || JSON.parse(realGuestAfter).items.length === 0, '真实登录合并后本机暂存未清空');
    pass('11 CART-N-11 未登录「登录后结算」进入登录页完成协议勾选 + 手机号快捷登录，自动合并回购物车并清空暂存');

    // 空态 M2 与首屏加载失败重试
    const uEmpty = await makeMpUser('empty');
    await openMp(uEmpty.token, '#/pages/cart/index');
    await mp.waitForSelector('[data-testid="cart-empty"]');
    await auditVisual(mp, 'mp11-m2-empty', '#mp-screen');
    await shootPhone(mp, 'mp11-m2-empty.png');

    await seedStorageAndHashNavigate({
      token: uEmpty.token,
      fromHash: '#/pages/login/index',
      targetHash: '#/pages/cart/index',
      fault: 'cart_load_fail',
    });
    await mp.waitForSelector('[data-testid="cart-load-error"]', { timeout: 15000 });
    assert((await mp.textContent('[data-testid="cart-load-error"]')).includes('加载失败，点击重试'), '加载失败页文案不符');
    await mp.selectOption('#fault-select', 'none');
    await mp.click('[data-testid="cart-retry-btn"]');
    await mp.waitForSelector('[data-testid="cart-empty"]', { timeout: 10000 });
    pass('11 M2 空态与 6.3 首屏加载失败整页重试后恢复');

    // ================= H. 去结算多明细确认订单、下单成功幂等移除与库存不足不删 =================
    const cP1 = await createProduct({ name: '11结算商品1', skus: [{ price_cents: 8900, stock: 20 }] });
    const cP2 = await createProduct({ name: '11结算商品2', skus: [{ price_cents: 16900, stock: 20 }] });
    const cP3 = await createProduct({ name: '11结算未勾选商品', skus: [{ price_cents: 25900, stock: 20 }] });
    const cs1 = cP1.mp.skus[0].id, cs2 = cP2.mp.skus[0].id, cs3 = cP3.mp.skus[0].id;
    const uChk = await makeMpUser('chk');
    await makeAddress(uChk.token);
    await mpApi(uChk.token, 'POST', '/mp/cart/items', { sku_id: cs1, qty: 2 });
    await mpApi(uChk.token, 'POST', '/mp/cart/items', { sku_id: cs2, qty: 1 });
    await mpApi(uChk.token, 'POST', '/mp/cart/items', { sku_id: cs3, qty: 1 });
    await mpApi(uChk.token, 'PATCH', `/mp/cart/items/${cs3}/selected`, { selected: false });

    await openMp(uChk.token, '#/pages/cart/index');
    await mp.waitForSelector('[data-testid="cart-checkout-btn"]');
    await mp.click('[data-testid="cart-checkout-btn"]');
    await mp.waitForSelector('[data-testid="confirm-cart-lines"]', { timeout: 15000 });
    assert(mp.url().includes('source=cart') || (await mp.evaluate(() => window.location.hash)).includes('source=cart'), '去结算链接未带 source=cart');
    assert(await mp.locator(`[data-testid="confirm-cart-line-${cs1}"]`).count() === 1, '确认订单缺少第 1 个已选 SKU 行');
    assert(await mp.locator(`[data-testid="confirm-cart-line-${cs2}"]`).count() === 1, '确认订单缺少第 2 个已选 SKU 行');
    assert(await mp.locator(`[data-testid="confirm-cart-line-${cs3}"]`).count() === 0, '未勾选商品被带入确认订单');
    assert((await mp.textContent('[data-testid="confirm-item-amount"]')).trim() === '¥347.00', '确认订单商品金额应为 ¥347.00');
    assert((await cartState(uChk.token)).items.length === 3, '进入确认订单页不应提前移除购物车项');
    await auditVisual(mp, 'mp11-confirm-cart-multi', '#mp-screen');
    await shootPhone(mp, 'mp11-confirm-cart-multi.png');

    const [orderResp] = await Promise.all([
      mp.waitForResponse((r) => r.url().endsWith('/mp/orders') && r.request().method() === 'POST' && r.status() === 200, { timeout: 20000 }),
      mp.click('[data-testid="confirm-submit-btn"]'),
    ]);
    const createdOrderBody = await orderResp.json();
    assert(createdOrderBody.items?.length === 2 && createdOrderBody.item_amount === 34700, `多明细订单结构或金额异常：${JSON.stringify(createdOrderBody)}`);
    if (createdOrderBody.order_no) createdOrderNos.push(createdOrderBody.order_no);
    await mp.waitForFunction(() => window.location.hash.includes('pages/order/pay-result'), { timeout: 25000 });
    const cartAfterOrder = await cartState(uChk.token);
    assert(cartAfterOrder.items.length === 1 && cartAfterOrder.items[0].sku_id === cs3, `下单成功后应只保留未勾选 SKU，实际 ${cartAfterOrder.items.map((i) => i.sku_id).join(',')}`);

    // 并发库存不足 409：停留在确认订单页期间被其他买家买空（CART-E-15）
    const lowP = await createProduct({ name: '11结算库存竞争款', skus: [{ price_cents: 15000, stock: 1 }] });
    const lowSku = lowP.mp.skus[0].id;
    const uRace = await makeMpUser('race');
    await makeAddress(uRace.token);
    await mpApi(uRace.token, 'POST', '/mp/cart/items', { sku_id: lowSku, qty: 1 });

    await openMp(uRace.token, '#/pages/cart/index');
    await mp.waitForSelector('[data-testid="cart-checkout-btn"]');
    await mp.click('[data-testid="cart-checkout-btn"]');
    await mp.waitForSelector('[data-testid="confirm-submit-btn"]', { timeout: 15000 });

    const buyer2 = await makeMpUser('raceBuyer2');
    await makeAddress(buyer2.token);
    const buyer2Addr = (await mpApi(buyer2.token, 'GET', '/mp/addresses')).body.items[0];
    const b2Order = await mpApi(buyer2.token, 'POST', '/mp/orders', { sku_id: lowSku, qty: 1, address_id: buyer2Addr.id, nonce: `c11race_${nonce()}` });
    assert(b2Order.status === 200, `竞争买家下单失败：${JSON.stringify(b2Order.body)}`);
    if (b2Order.body.order_no) createdOrderNos.push(b2Order.body.order_no);

    await mp.click('[data-testid="confirm-submit-btn"]');
    await mp.waitForSelector('[data-testid="confirm-submit-error"]', { timeout: 15000 });
    const raceErr = await mp.textContent('[data-testid="confirm-submit-error"]');
    assert(raceErr.includes('库存不足'), `库存不足 409 提示异常：${raceErr}`);
    assert((await cartState(uRace.token)).items.some((i) => i.sku_id === lowSku), '提交失败不应删除购物车项');
    pass('11 CART-CHK 多明细去结算跳现有确认订单页（source=cart + items），下单成功服务端按单清理已选项，库存不足 409 不删购物车');

    // CART_RATE_LIMITED：写限流第 31 次 429 且 UI 给出限流提示
    const uRate = await makeMpUser('rate');
    await mpApi(uRate.token, 'POST', '/mp/cart/items', { sku_id: s1, qty: 1 });
    for (let i = 0; i < 29; i++) {
      await mpApi(uRate.token, 'POST', '/mp/cart/select-all', { selected: true });
    }
    const rl31 = await mpApi(uRate.token, 'POST', '/mp/cart/select-all', { selected: false });
    assert(rl31.status === 429 && rl31.body.code === 'CART_RATE_LIMITED', `第 31 次写操作应 429，实际 ${rl31.status} ${JSON.stringify(rl31.body)}`);
    await openMp(uRate.token, '#/pages/cart/index');
    await mp.waitForSelector('[data-testid="cart-select-all"]');
    await mp.click('[data-testid="cart-select-all"]');
    await mp.waitForFunction(() => (document.querySelector('[data-testid="cart-action-tip"]')?.textContent || '').includes('太频繁'), { timeout: 8000 });
    pass('11 CART-E-20 / CART_RATE_LIMITED 第 31 次写请求返回 429，前端勾选失败回滚并提示稍候再试');

    assert(pageErrors.length === 0, `浏览器 pageerror 异常：${pageErrors.join(' | ')}`);
    pass('11 模块前端全程浏览器 pageerror 为 0、关键页面 fontViolations 为 0');
  } finally {
    for (const oid of createdProductIds.slice().reverse()) {
      try {
        await adminApi(`/admin/products/${oid}/off-sale`, 'POST');
        await adminApi(`/admin/products/${oid}`, 'DELETE');
      } catch { /* 清理失败不掩盖测试结果 */ }
    }
    await Promise.allSettled([adminCtx.close(), mpCtx.close()]);
  }
}
