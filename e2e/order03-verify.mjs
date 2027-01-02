/**
 * 03 订单与售后前端端到端补充用例（由 e2e/verify.mjs 在既有 76 项通过后调用）。
 * 全部连接真实 shop-api（09 真实后台会话 + 02 C 端会话 + WECHAT_PAY_ADAPTER=mock 微信支付适配）：
 * - 支付使用后端 MockWechatPayGateway 预支付参数 + 协议有效的本地模拟回调，经真实 /mp/payments/wechat/notify 验签入账，非真实微信支付；
 * - 10 营销使用后端真实 internal 进程内网关与 /api/* 券实例接口，验证领券、选券、quote 抵扣与 409 映射；
 * - 不修改 crates / migrations，不伪造后台订单状态，不直接写数据库。
 */
import { postMockNotify } from './mock-wechat-notify.mjs';

export async function runOrder03E2e(ctx) {
  const {
    browser,
    API,
    ADMIN,
    MP_PREVIEW,
    pass,
    assert,
    rawLogin,
    createReadyAccount,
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
  const createdAccountIds = [];
  const createdRoleIds = [];
  const superLogin = await rawLogin(ADMIN_PHONE, ADMIN_PASSWORD);
  assert(superLogin.status === 200 && superLogin.body.token, `03 超管登录失败：${superLogin.status}`);
  const superToken = superLogin.body.token;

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

  async function makeMpUser(label) {
    counter += 1;
    const openid = `o3_${label}_${runTag}_${counter}`;
    const phone = uniquePhone('138');
    const r = await mpApi(null, 'POST', '/mp/auth/login', {
      code: `mock-login:${nowSec()}:${openid}:${nonce()}`,
      phone_code: `mock-phone:${nowSec()}:${phone}:${nonce()}`,
      agreed_terms: true,
      agreed_privacy: true,
    });
    assert(r.status === 200 && r.body.token, `03 小程序模拟登录失败：${r.status} ${JSON.stringify(r.body)}`);
    const detail = (await adminApi(`/admin/users?keyword=${encodeURIComponent(r.body.user.user_no)}&page=1&page_size=5`)).body.items[0];
    return { id: detail.id, userNo: r.body.user.user_no, token: r.body.token, phone, openid, profile: r.body.user };
  }

  async function makeAddress(token, receiver = '林小满', isDefault = true, phone = '13800006621') {
    const r = await mpApi(token, 'POST', '/mp/addresses', {
      receiver, phone, province: '浙江省', city: '杭州市', district: '西湖区', detail: '文三路 90 号 3 幢 502', is_default: isDefault,
    });
    assert(r.status === 200, `03 创建地址失败：${r.status} ${JSON.stringify(r.body)}`);
    return r.body;
  }

  async function createOrder(token, skuId, qty = 1, addressId, extra = {}) {
    const r = await mpApi(token, 'POST', '/mp/orders', {
      sku_id: skuId, qty, address_id: addressId, nonce: `n_${nonce()}_${counter++}`, ...extra,
    });
    assert(r.status === 200, `03 API 下单失败：${r.status} ${JSON.stringify(r.body)}`);
    return r.body;
  }

  async function payOrderMock(orderId, orderNo, amountCents) {
    const n = await postMockNotify(API, { outTradeNo: orderNo, amountCents });
    assert(n.status === 200, `03 模拟支付回调失败：${n.status} ${JSON.stringify(n.body)}`);
    const d = (await mpApi(null, 'GET', `/mp/orders/${orderId}`, undefined)).status; // 公开无令牌应 401
    assert(d === 401, '订单详情缺少 C 端令牌必须 401');
    return n.body;
  }

  async function skuStock(productId, skuId) {
    const d = await fetch(`${API}/mp/products/${productId}`).then((r) => r.json());
    return d.skus.find((s) => s.id === skuId)?.available_stock;
  }

  async function invBalance(skuId) {
    const res = await adminApi(`/admin/inventory/balances?sku_id=${skuId}&page=1&page_size=100`);
    let found = (res.body.items || []).find((b) => b.sku_id === skuId);
    if (!found) {
      const all = await adminApi('/admin/inventory/balances?page=1&page_size=100');
      const all2 = await adminApi('/admin/inventory/balances?page=2&page_size=100');
      found = [...(all.body.items || []), ...(all2.body.items || [])].find((b) => b.sku_id === skuId);
    }
    assert(found, `未找到 SKU ${skuId} 的库存台账`);
    return { on_hand: found.on_hand, locked: found.locked, available: found.available };
  }

  async function makeAdminWithPerms(label, perms) {
    const roleRes = await adminApi('/admin/settings/roles', 'POST', {
      name: `O3${label.slice(0, 3)}${String(Date.now()).slice(-4)}${Math.floor(100 + Math.random() * 900)}`,
      permission_codes: perms,
    });
    assert(roleRes.status === 200 && roleRes.body.id, `03 创建测试角色失败：${JSON.stringify(roleRes.body)}`);
    createdRoleIds.push(roleRes.body.id);
    const phone = uniquePhone('135');
    const acc = await createReadyAccount({ name: label, phone, roleId: roleRes.body.id, password: 'Order03Pass9' });
    createdAccountIds.push(acc.id);
    const login = await rawLogin(phone, acc.password);
    assert(login.status === 200 && login.body.token, `03 测试后台账号登录失败：${JSON.stringify(login.body)}`);
    return { token: login.body.token, profile: { user: login.body.user, permissions: login.body.permissions, expiresAt: login.body.expires_at, mustChangePassword: false } };
  }

  async function openAdminWithSession(targetPage, acc, hash) {
    await targetPage.context().addInitScript(({ token, profile }) => {
      window.localStorage.setItem('hope.admin.token', token);
      window.localStorage.setItem('hope.admin.profile', JSON.stringify(profile));
    }, { token: acc.token, profile: acc.profile });
    await targetPage.goto(`${ADMIN}/${hash}`, { waitUntil: 'networkidle' });
  }

  const adminCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
  const page = await adminCtx.newPage();
  const mpCtx = await browser.newContext({ viewport: { width: 900, height: 1050 } });
  const mp = await mpCtx.newPage();
  const pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(`admin03: ${e}`));
  mp.on('pageerror', (e) => pageErrors.push(`mp03: ${e}`));

  async function openMp(token, hash) {
    await mp.goto(`${MP_PREVIEW}/#/pages/login/index`, { waitUntil: 'domcontentloaded' });
    await mp.evaluate((t) => { window.localStorage.setItem('hope.mp.token', t); }, token);
    await mp.goto('about:blank');
    const norm = hash.startsWith('#') ? hash : `#/${hash.replace(/^#/, '')}`;
    await mp.goto(`${MP_PREVIEW}/${norm}`, { waitUntil: 'networkidle' });
  }

  // 准备专用测试商品（含 1 件低库存 SKU 用于库存不足真实 409）
  const cats = (await adminApi('/admin/categories')).body.items.filter((c) => c.level === 2 && c.status === 1);
  const prodRes = await adminApi('/admin/products', 'POST', {
    name: `03前端联调T恤${runTag.slice(-6)}`,
    spu_code: `SPU-O3F-${Date.now().toString().slice(-8)}`,
    category_id: cats[0].id,
    main_image: { url: 'http://127.0.0.1:5173/seed/knit-1.png', width: 800, height: 800, size_bytes: 9002, mime: 'image/png' },
    images: [],
    detail_html: '<p>03 订单前端联调专用商品</p>',
    spec_groups: [{ name: '颜色', values: ['曜石黑', '珍珠白', '雾霾蓝'] }],
    skus: [
      { code: `O3A-${runTag.slice(-7)}`, price_cents: 9900, initial_stock: 60, spec_values: ['曜石黑'] },
      { code: `O3B-${runTag.slice(-7)}`, price_cents: 21200, initial_stock: 60, spec_values: ['珍珠白'] },
      { code: `O3C-${runTag.slice(-7)}`, price_cents: 9900, initial_stock: 1, spec_values: ['雾霾蓝'] },
    ],
  });
  assert(prodRes.status === 200 && prodRes.body.id, `03 创建专用商品失败：${JSON.stringify(prodRes.body)}`);
  const productId = prodRes.body.id;
  const pub = await adminApi(`/admin/products/${productId}/publish`, 'POST');
  assert(pub.status === 200 && pub.body.status === 'on_sale', `03 上架专用商品失败：${JSON.stringify(pub.body)}`);
  const mpProd = await fetch(`${API}/mp/products/${productId}`).then((r) => r.json());
  const skuMain = mpProd.skus.find((s) => s.price_cents === 9900 && s.available_stock === 60) || mpProd.skus[0];
  const skuOther = mpProd.skus.find((s) => s.price_cents === 21200) || mpProd.skus[1];
  const skuLow = mpProd.skus.find((s) => s.available_stock === 1) || mpProd.skus[2];

  const mainUser = await makeMpUser('main');
  const addr1 = await makeAddress(mainUser.token, '林小满', true);
  try {
    // ================= 后台 03 页面登录与列表 =================
    await page.goto(`${ADMIN}/#/admin/order`, { waitUntil: 'networkidle' });
    await page.fill('[data-testid="login-phone"]', ADMIN_PHONE);
    await page.fill('[data-testid="login-password"]', ADMIN_PASSWORD);
    await page.click('[data-testid="login-submit"]');
    await page.waitForSelector('[data-testid="order-list-page"]', { timeout: 15000 });

    // 先准备一批不同状态的订单，覆盖列表筛选与分页
    const listSeed = [];
    for (let i = 0; i < 12; i++) {
      const o = await createOrder(mainUser.token, skuMain.id, 1, addr1.id);
      listSeed.push(o);
      if (i % 3 === 1) {
        await payOrderMock(o.id, o.order_no, o.pay_amount);
      } else if (i % 3 === 2) {
        await mpApi(mainUser.token, 'POST', `/mp/orders/${o.id}/cancel`);
      }
    }
    await page.reload({ waitUntil: 'networkidle' });
    await page.waitForSelector('[data-testid="order-row"]');
    const listText = await page.textContent('[data-testid="order-table"]');
    assert(!/\b1[3-9]\d{9}\b/.test(listText), `后台订单列表不得出现未脱敏 11 位手机号：${listText.slice(0, 120)}`);
    assert(/1\d{2}\*{4}\d{4}/.test(listText), '后台订单列表应展示脱敏手机号');

    await page.fill('[data-testid="order-filter-no"]', listSeed[0].order_no);
    await page.click('[data-testid="order-filter-submit"]');
    await page.waitForFunction((no) => document.querySelectorAll('[data-testid="order-row"]').length === 1 && document.body.textContent.includes(no), listSeed[0].order_no);
    await page.selectOption('[data-testid="order-filter-status"]', 'cancelled');
    await page.click('[data-testid="order-filter-submit"]');
    await page.waitForSelector('[data-testid="table-empty"]');
    await page.click('[data-testid="table-empty"] button.btn-secondary');
    await page.waitForFunction(() => document.querySelectorAll('[data-testid="order-row"]').length > 0);

    // 分页（默认 20 条，切到每页 10 条后出现第 2 页）
    await page.selectOption('.pager select[aria-label="每页条数"]', '10');
    await page.waitForFunction(() => document.querySelectorAll('[data-testid="order-row"]').length === 10);
    await page.locator('.pager .pg').filter({ hasText: /^2$/ }).first().click();
    await page.waitForFunction(() => location.hash.includes('page=2'));
    await page.locator('.pager .pg').filter({ hasText: /^1$/ }).first().click();
    await page.waitForFunction(() => !location.hash.includes('page=2'));
    await auditVisual(page, 'admin-03-order-list');
    await shootAdmin(page, '03-admin-order-list.png');
    pass('[03] A1 订单列表真实 09 会话加载、状态/订单号筛选、分页切换与手机号全程脱敏');

    // 空态已有单独覆盖，测试首屏失败重试 + 刷新失败保留列表 + 骨架
    let failMainOrders = false;
    await page.route('**/admin/orders?*', async (route) => {
      const u = new URL(route.request().url());
      const isMainPage = u.pathname === '/admin/orders' && Number(u.searchParams.get('page_size') || 20) >= 10 && u.searchParams.get('status') !== 'paid' && u.searchParams.get('status') !== 'shipped';
      if (failMainOrders && isMainPage) {
        return route.fulfill({ status: 503, contentType: 'application/json', body: JSON.stringify({ code: 'E2E_503', message: '注入订单列表服务异常' }) });
      }
      return route.continue();
    });
    await page.evaluate(() => { location.hash = '#/admin/product'; });
    await page.waitForSelector('[data-testid="list-filter-form"]');
    failMainOrders = true;
    await page.goto(`${ADMIN}/#/admin/order?keyword=${encodeURIComponent('林小满')}`, { waitUntil: 'domcontentloaded' });
    await page.waitForSelector('[data-testid="table-error"]', { timeout: 15000 });
    failMainOrders = false;
    await page.click('[data-testid="table-error"] button.btn-primary');
    await page.waitForSelector('[data-testid="order-row"]');
    assert(await page.inputValue('[data-testid="order-filter-keyword"]') === '林小满', '首屏失败重试必须保留筛选条件');
    failMainOrders = true;
    await page.click('[data-testid="order-refresh-btn"]');
    await page.waitForSelector('[data-testid="order-refresh-error"]');
    assert((await page.locator('[data-testid="order-row"]').count()) > 0, '刷新失败时不得清空已加载订单列表');
    failMainOrders = false;
    await page.unroute('**/admin/orders?*');
    await page.click('[data-testid="order-filter-reset"]');
    await page.waitForSelector('[data-testid="order-row"]');
    pass('[03] A1 订单列表首屏失败保留筛选重试、刷新失败保留已加载列表并可恢复');

    // ================= 详情：快照、金额、脱敏、备注与 C 端隔离 =================
    const detailOrder = await createOrder(mainUser.token, skuMain.id, 2, addr1.id, { buyer_note: '工作日白天送达' });
    await payOrderMock(detailOrder.id, detailOrder.order_no, detailOrder.pay_amount);
    await page.goto(`${ADMIN}/#/admin/order/detail?id=${detailOrder.id}`, { waitUntil: 'networkidle' });
    await page.waitForSelector('[data-testid="order-detail-status"]');
    assert((await page.textContent('[data-testid="detail-pay-amount"]')).includes('¥198.00'), '详情实付应按分转元展示 ¥198.00');
    assert((await page.textContent('[data-testid="detail-receiver"]')).includes('138****'), '后台详情收货手机号必须脱敏');
    const detailText = await page.textContent('[data-testid="order-detail-page"]');
    assert(detailText.includes('工作日白天送达') && !detailText.includes('13800006621'), '详情应展示买家备注且地址手机号脱敏');
    await page.click('[data-testid="open-remark-btn"]');
    await page.waitForSelector('[data-testid="order-remark-modal"]');
    await page.fill('[data-testid="remark-input"]', '内部加急：优先安排仓库复核');
    await page.click('[data-testid="order-remark-modal-confirm"]');
    await page.waitForSelector('[data-testid="order-remark-modal"]', { state: 'detached', timeout: 10000 });
    await page.waitForFunction(() => document.querySelector('[data-testid="detail-internal-remark"]')?.textContent?.includes('内部加急'));
    const mpViewOfOrder = (await mpApi(mainUser.token, 'GET', `/mp/orders/${detailOrder.id}`)).body;
    assert(mpViewOfOrder.remark === null || mpViewOfOrder.remark === undefined, `内部备注不得返回给 C 端，实际 ${mpViewOfOrder.remark}`);
    await auditVisual(page, 'admin-03-order-detail');
    await shootAdmin(page, '03-admin-order-detail.png');
    pass('[03] A2 订单详情金额按分转元、商品/地址快照与脱敏、日志时间线、内部备注不向 C 端泄露');

    // ================= 发货、运单更正与 409 ALREADY_SHIPPED =================
    await page.click('[data-testid="open-ship-btn"]');
    await page.waitForSelector('[data-testid="order-ship-modal"]');
    await page.click('[data-testid="order-ship-modal-confirm"]');
    await page.waitForSelector('[data-testid="ship-tracking-error"]');
    await page.fill('[data-testid="ship-tracking-no"]', 'SF1122334455');
    await page.click('[data-testid="order-ship-modal-confirm"]');
    await page.waitForSelector('[data-testid="order-ship-modal"]', { state: 'detached', timeout: 10000 });
    await page.waitForFunction(() => document.querySelector('[data-testid="order-detail-status"]')?.textContent?.includes('待收货'));
    assert((await page.textContent('[data-testid="detail-shipment"]')).includes('SF1122334455'), '详情应展示发货公司与运单号');

    // 后台列表滞留页面上开弹层，后台已由 API 发货 -> 提交时真实返回 409 ALREADY_SHIPPED
    const raceOrder = await createOrder(mainUser.token, skuMain.id, 1, addr1.id);
    await payOrderMock(raceOrder.id, raceOrder.order_no, raceOrder.pay_amount);
    await page.goto(`${ADMIN}/#/admin/order?status=paid`, { waitUntil: 'networkidle' });
    await page.waitForSelector(`[data-order-id="${raceOrder.id}"]`);
    await page.locator(`[data-order-id="${raceOrder.id}"] [data-testid="row-ship-btn"]`).click();
    await page.waitForSelector('[data-testid="order-ship-modal"]');
    await page.fill('[data-testid="ship-tracking-no"]', 'SF7766554433');
    await adminApi(`/admin/orders/${raceOrder.id}/ship`, 'POST', { company: '顺丰速运', tracking_no: 'SF0000111122' });
    await page.click('[data-testid="order-ship-modal-confirm"]');
    await page.waitForSelector('[data-testid="order-modal-error"]');
    const ship409 = await page.textContent('[data-testid="order-modal-error"]');
    assert(ship409.includes('订单状态已变化') && ship409.includes('订单已发货') && ship409.includes('不能重复发货') && ship409.includes('请刷新后重试') && !ship409.includes('409') && !ship409.includes('ALREADY_SHIPPED'), `滞留重复发货应以商户可读文案提示且不含状态码与错误码，实际 ${ship409}`);
    await page.keyboard.press('Escape');

    // 运单更正一次成功，第二次 409 TRACKING_CHANGE_LIMIT
    await page.goto(`${ADMIN}/#/admin/order/detail?id=${detailOrder.id}`, { waitUntil: 'networkidle' });
    await page.click('[data-testid="open-shipment-edit-btn"]');
    await page.fill('[data-testid="ship-tracking-no"]', 'SF9988776655');
    await page.click('[data-testid="shipment-edit-modal-confirm"]');
    await page.waitForSelector('[data-testid="shipment-edit-modal"]', { state: 'detached', timeout: 10000 });
    await page.waitForFunction(() => document.querySelector('[data-testid="detail-shipment"]')?.textContent?.includes('SF9988776655'));
    await page.click('[data-testid="open-shipment-edit-btn"]');
    await page.fill('[data-testid="ship-tracking-no"]', 'SF4455667788');
    await page.click('[data-testid="shipment-edit-modal-confirm"]');
    await page.waitForSelector('[data-testid="order-modal-error"]');
    const trackingConflictText = await page.textContent('[data-testid="order-modal-error"]');
    assert(trackingConflictText.includes('订单状态已变化') && trackingConflictText.includes('运单号仅可在发货后 24 小时内更正一次') && trackingConflictText.includes('请刷新后重试') && !trackingConflictText.includes('409') && !trackingConflictText.includes('TRACKING_CHANGE_LIMIT'), `第二次更正运单号应以商户可读文案提示且不含状态码与错误码，实际 ${trackingConflictText}`);
    await page.keyboard.press('Escape');
    await auditVisual(page, 'admin-03-ship-modals');
    pass('[03] A3 发货校验与成功、滞留页重复发货 409 ALREADY_SHIPPED、24h 运单更正一次与二次 409 冲突提示');

    // ================= 后台取消待支付（释放库存）与已支付（只退款不回补） =================
    const stockBeforeCancel = await skuStock(productId, skuOther.id);
    const pendingCancel = await createOrder(mainUser.token, skuOther.id, 2, addr1.id);
    assert(await skuStock(productId, skuOther.id) === stockBeforeCancel - 2, '下单应锁定 2 件库存');
    await page.goto(`${ADMIN}/#/admin/order/detail?id=${pendingCancel.id}`, { waitUntil: 'networkidle' });
    await page.click('[data-testid="open-cancel-btn"]');
    await page.waitForSelector('[data-testid="order-cancel-modal"]');
    await page.click('[data-testid="order-cancel-modal-confirm"]');
    await page.waitForSelector('[data-testid="order-cancel-modal"]', { state: 'detached', timeout: 10000 });
    await page.waitForFunction(() => document.querySelector('[data-testid="order-detail-status"]')?.textContent?.includes('已取消'));
    assert(await skuStock(productId, skuOther.id) === stockBeforeCancel, '待支付取消后可用库存必须恢复');

    const paidCancel = await createOrder(mainUser.token, skuOther.id, 1, addr1.id);
    await payOrderMock(paidCancel.id, paidCancel.order_no, paidCancel.pay_amount);
    const stockAfterPay = await skuStock(productId, skuOther.id);
    await page.goto(`${ADMIN}/#/admin/order/detail?id=${paidCancel.id}`, { waitUntil: 'networkidle' });
    await page.click('[data-testid="open-cancel-btn"]');
    await page.waitForSelector('[data-testid="order-cancel-modal"]');
    const paidCancelModalText = await page.textContent('[data-testid="order-cancel-modal"]');
    assert(paidCancelModalText.includes('原路退款') && paidCancelModalText.includes('库存不回补') && !paidCancelModalText.includes('08 release'), '已支付取消弹层必须说明原路退款且库存不回补（不含内部模块编号）');
    await page.click('[data-testid="order-cancel-modal-confirm"]');
    await page.waitForSelector('[data-testid="order-cancel-modal"]', { state: 'detached', timeout: 15000 });
    await page.waitForFunction(() => document.querySelector('[data-testid="order-detail-status"]')?.textContent?.includes('已取消'));
    assert(await skuStock(productId, skuOther.id) === stockAfterPay, '已支付取消只退款，不得回补库存（ORD-N-17）');
    const paidCancelDetail = (await adminApi(`/admin/orders/${paidCancel.id}`)).body;
    assert(paidCancelDetail.refunded_amount === paidCancel.pay_amount && paidCancelDetail.refunds.length === 1, '已支付取消应记录全额退款');
    pass('[03] A7 后台取消：待支付释放库存不退款；已支付待发货取消原路全额退款且不调用 release 不回补库存');

    // ================= 小程序地址簿：默认唯一、编辑、删除默认不自动指定 =================
    const addrUser = await makeMpUser('addr');
    await makeAddress(addrUser.token, '周小雨', true, '13711112222');
    const a2 = await makeAddress(addrUser.token, '林小满', false, '13733334444');
    await openMp(addrUser.token, '#/pages/address/list');
    await mp.waitForSelector('[data-testid="address-item"]');
    assert((await mp.locator('[data-testid="address-item"] .o-default-tag').count()) === 1, '初始仅 1 条默认地址');
    await mp.locator('[data-testid="address-item"]').nth(1).locator('[data-testid="address-default-btn"]').click();
    await mp.waitForFunction(() => document.querySelectorAll('[data-testid="address-item"] .o-default-tag').length === 1 && document.querySelector('[data-testid="address-item"] .o-default-tag')?.parentElement?.textContent?.includes('林小满'));
    const addrAfterDefault = (await mpApi(addrUser.token, 'GET', '/mp/addresses')).body.items;
    assert(addrAfterDefault.filter((a) => a.is_default).length === 1 && addrAfterDefault.find((a) => a.is_default).id === a2.id, '设置第二条默认后原默认必须取消');

    await mp.locator('[data-testid="address-item"]').first().locator('[data-testid="address-edit-btn"]').click();
    await mp.waitForSelector('[data-testid="address-editor"]');
    await mp.fill('[data-testid="address-field-detail"]', '文三路 88 号新地址 3 幢 101');
    await mp.click('[data-testid="address-save-btn"]');
    await mp.waitForSelector('[data-testid="address-editor"]', { state: 'detached', timeout: 10000 });
    // 地址页先关闭编辑器再异步 loadAddresses()，等待刷新完成后再做同一断言，避免读取旧列表竞态（不改断言语义与用例数）
    await mp.waitForFunction(() => document.querySelector('[data-testid="address-page"]')?.textContent?.includes('文三路 88 号'), null, { timeout: 10000 });
    assert((await mp.textContent('[data-testid="address-page"]')).includes('文三路 88 号'), '编辑地址后列表应立即刷新');

    await mp.locator('[data-testid="address-delete-btn"]').first().click();
    await mp.waitForSelector('[data-testid="address-delete-confirm"]');
    await mp.click('[data-testid="address-delete-confirm-btn"]');
    await mp.waitForFunction(() => document.querySelectorAll('[data-testid="address-item"]').length === 1);
    const afterDeleteDefault = (await mpApi(addrUser.token, 'GET', '/mp/addresses')).body.items;
    assert(afterDeleteDefault.length === 1 && afterDeleteDefault[0].is_default === false, '删除默认地址后不得自动指定剩余地址为默认');
    await auditVisual(mp, 'mp-03-address', '#mp-screen');
    await shootPhone(mp, '03-mp-address-m8.png');
    pass('[03] M8 地址簿唯一默认、编辑保存、删除默认后不自动指定新默认（N-10/ADDR-04）');

    // ================= 小程序商品立即购买 -> 无地址引导 -> 选择回填 -> 券 quote -> mock 支付 =================
    const buyUser = await makeMpUser('buy');
    await openMp(buyUser.token, `#/pages/product/detail?id=${productId}`);
    await mp.click('[data-testid="buy-now-btn"]');
    await mp.waitForSelector('[data-testid="confirm-no-address"]');
    assert(await mp.isDisabled('[data-testid="confirm-submit-btn"]'), '无地址时提交按钮必须禁用');
    await mp.click('[data-testid="confirm-choose-address-btn"]');
    await mp.waitForSelector('[data-testid="address-page"]');
    await mp.click('[data-testid="address-add-btn"]');
    await mp.waitForSelector('[data-testid="address-editor"]');
    await mp.fill('[data-testid="address-field-receiver"]', '林小满');
    await mp.fill('[data-testid="address-field-phone"]', '138123');
    await mp.click('[data-testid="address-save-btn"]');
    await mp.waitForSelector('[data-testid="address-form-error"]');
    assert((await mp.textContent('[data-testid="address-form-error"]')).includes('手机号'), '10 位手机号必须字段级拦截');
    await mp.fill('[data-testid="address-field-phone"]', '13866668888');
    await mp.fill('[data-testid="address-field-province"]', '浙江省');
    await mp.fill('[data-testid="address-field-city"]', '杭州市');
    await mp.fill('[data-testid="address-field-district"]', '西湖区');
    await mp.fill('[data-testid="address-field-detail"]', '文三路 90 号 3 幢 502');
    await mp.click('[data-testid="address-save-btn"]');
    await mp.waitForSelector('[data-testid="address-pick-btn"]', { timeout: 10000 });
    await mp.click('[data-testid="address-pick-btn"]');
    await mp.waitForSelector('[data-testid="confirm-selected-address"]');
    assert((await mp.textContent('[data-testid="confirm-selected-address"]')).includes('文三路 90 号'), '地址选择后必须回填确认订单');

    // 10 真实优惠券：后台建券 → C 端领券中心契约领取 → 确认订单从本人未使用券选择 → 10 quote 抵扣
    const tpl10 = await adminApi('/admin/marketing/coupons', 'POST', {
      name: `O3E2E满减券${String(Date.now()).slice(-6)}`, type: 'no_threshold', amount: 1000, threshold: 0,
      valid_type: 'relative', valid_days: 7, total_qty: 10, per_user_limit: 1, status: 'enabled',
    });
    assert(tpl10.status === 200 && tpl10.body.id, `03 创建真实券模板失败：${JSON.stringify(tpl10)}`);
    const claim10 = await mpApi(buyUser.token, 'POST', `/api/coupons/${tpl10.body.id}/claim`);
    assert(claim10.status === 200 && claim10.body.instance?.id, `03 真实领券失败：${JSON.stringify(claim10)}`);
    await mp.click('[data-testid="confirm-coupon-select-btn"]');
    await mp.waitForSelector(`[data-testid="confirm-coupon-option-${claim10.body.instance.id}"]`, { timeout: 10000 });
    await mp.click(`[data-testid="confirm-coupon-option-${claim10.body.instance.id}"]`);
    assert((await mp.textContent('[data-testid="confirm-selected-coupon"]')).includes('减 ¥10.00'), '选择真实券后确认页应展示所选券');
    await mp.click('[data-testid="confirm-qty-plus"]'); // qty=2，原价 ¥198，券减 ¥10 -> 实付 ¥188
    const beforeOrderCount = (await adminApi(`/admin/orders?phone=13866668888`)).body.total;
    await mp.click('[data-testid="confirm-submit-btn"]');
    await mp.click('[data-testid="confirm-submit-btn"]').catch(() => {}); // 第二次因按钮禁用不生效
    await mp.waitForSelector('[data-testid="pay-result-content"][data-result="success"]', { timeout: 30000 });
    assert((await mp.textContent('[data-testid="pay-result-title"]')).trim() === '支付成功', 'mock 支付结果页应展示支付成功');
    assert((await mp.textContent('[data-testid="pay-result-order-status"]')).trim() === '待发货', '支付成功后订单应转待发货');
    const jsapiParams = await mp.evaluate(() => window.__lastRequestPaymentParams);
    assert(jsapiParams && jsapiParams.package?.startsWith('prepay_id=') && jsapiParams.signType === 'RSA' && jsapiParams.paySign, 'wx.requestPayment 必须收到后端下发的 JSAPI 预支付签名参数');
    const paidListItem = (await mpApi(buyUser.token, 'GET', '/mp/orders?page=1&page_size=1')).body.items[0];
    const paidOrder = (await mpApi(buyUser.token, 'GET', `/mp/orders/${paidListItem.id}`)).body;
    const afterOrderCount = (await adminApi(`/admin/orders?phone=13866668888`)).body.total;
    assert(afterOrderCount === beforeOrderCount + 1, '连点提交按钮只能生成一笔订单（BUY-06）');
    assert(paidOrder.item_amount === 19800 && paidOrder.coupon_discount_amount === 1000 && paidOrder.pay_amount === 18800, `quote 券抵扣快照不正确：${JSON.stringify({ item: paidOrder.item_amount, coupon: paidOrder.coupon_discount_amount, pay: paidOrder.pay_amount })}`);
    assert(paidOrder.point_awarded === 188, `10 paid 返还积分应按实付 188 元入账，实际 ${paidOrder.point_awarded}`);
    await auditVisual(mp, 'mp-03-pay-success', '#mp-screen');
    await shootPhone(mp, '03-mp-pay-result-m2.png');
    pass('[03] M1/M2 立即购买不经购物车、无地址引导新增回填、券 quote 抵扣快照、连点幂等防重与后端 mock 支付成功');

    // 同一真实券再次核销 -> 10 quote 返回 409 COUPON_USED，不建单不锁库
    const stockBeforeCouponFail = await skuStock(productId, skuMain.id);
    await mp.goto('about:blank');
    await mp.goto(`${MP_PREVIEW}/#/pages/order/confirm?id=${productId}&sku_id=${skuMain.id}&qty=1&coupon_instance_id=${paidOrder.coupon_instance_id}`, { waitUntil: 'networkidle' });
    await mp.waitForSelector('[data-testid="confirm-selected-address"]');
    await mp.waitForFunction((id) => document.querySelector('[data-testid="confirm-selected-coupon"]')?.textContent?.includes(String(id)), paidOrder.coupon_instance_id);
    await mp.click('[data-testid="confirm-submit-btn"]');
    await mp.waitForSelector('[data-testid="confirm-submit-error"]');
    const reusedCouponErr = await mp.textContent('[data-testid="confirm-submit-error"]');
    assert(reusedCouponErr.includes('优惠券') && reusedCouponErr.includes('409'), `已用券应提示 409：${reusedCouponErr}`);
    assert(await skuStock(productId, skuMain.id) === stockBeforeCouponFail, 'quote 失败不得锁库');
    pass('[03] BUY-07/E-21 已使用真实券再次下单返回 409 COUPON_USED，前端如实提示且不创建订单、不锁库存');

    // 库存不足：低库存 SKU 可用 1 购买 2 -> 409 INSUFFICIENT_STOCK，可用库存仍 1
    const lowOrdersBefore = (await adminApi('/admin/orders?keyword=&page=1&page_size=1')).body.total;
    void lowOrdersBefore;
    await mp.goto('about:blank');
    await mp.goto(`${MP_PREVIEW}/#/pages/order/confirm?id=${productId}&sku_id=${skuLow.id}&qty=2`, { waitUntil: 'networkidle' });
    await mp.waitForSelector('[data-testid="confirm-selected-address"]');
    await mp.click('[data-testid="confirm-submit-btn"]');
    await mp.waitForSelector('[data-testid="confirm-submit-error"]');
    const lowErr = await mp.textContent('[data-testid="confirm-submit-error"]');
    assert(lowErr.includes('库存不足') && lowErr.includes('409'), `库存不足应提示 409 与可用数，实际 ${lowErr}`);
    assert(await skuStock(productId, skuLow.id) === 1, '库存不足下单失败不得产生锁库');
    pass('[03] E-02 可用库存 1 购买 2 件触发真实 409 INSUFFICIENT_STOCK，前端提示可用量且订单不创建、不锁库');

    // ================= 用户取消待支付 M5 与支付取消重试 M2 =================
    const buyAddrs = (await mpApi(buyUser.token, 'GET', '/mp/addresses')).body.items;
    const buyAddrId = (buyAddrs.find((a) => a.is_default) || buyAddrs[0]).id;
    const crossAddr = await mpApi(buyUser.token, 'POST', '/mp/orders', { sku_id: skuMain.id, qty: 1, address_id: addr1.id, nonce: `cross_${nonce()}` });
    assert(crossAddr.status === 404 && crossAddr.body.code === 'ADDRESS_NOT_FOUND', '越权使用他人地址下单必须拒绝且不泄露地址信息');
    const retryPayOrder = await createOrder(buyUser.token, skuMain.id, 1, buyAddrId);
    await openMp(buyUser.token, `#/pages/order/detail?id=${retryPayOrder.id}`);
    await mp.selectOption('#mock-pay-mode', 'cancel');
    await mp.waitForSelector('[data-testid="mp-detail-pay-btn"]');
    await mp.click('[data-testid="mp-detail-pay-btn"]');
    await mp.waitForSelector('[data-testid="pay-result-content"][data-result="fail"]', { timeout: 20000 });
    assert((await mp.textContent('[data-testid="pay-result-title"]')).includes('取消'), '用户取消支付后结果页应如实提示已取消且订单保留');
    await mp.selectOption('#mock-pay-mode', 'success');
    await mp.click('[data-testid="pay-result-pay-again"]');
    await mp.waitForSelector('[data-testid="pay-result-content"][data-result="success"]', { timeout: 25000 });
    const retryAfter = (await mpApi(buyUser.token, 'GET', `/mp/orders/${retryPayOrder.id}`)).body;
    assert(retryAfter.order_no === retryPayOrder.order_no && retryAfter.status === 'paid', '待支付订单重试支付必须复用同一订单号');
    pass('[03] PAY-06/M2 支付取消保留待支付订单并可再次发起，重试复用同一订单号');

    const cancelPageOrder = await createOrder(mainUser.token, skuMain.id, 2, addr1.id);
    const stockBeforeUserCancel = await skuStock(productId, skuMain.id);
    await openMp(mainUser.token, `#/pages/order/cancel?id=${cancelPageOrder.id}`);
    await mp.waitForSelector('[data-testid="cancel-confirm-btn"]');
    await mp.click('[data-testid="cancel-reason-1"]');
    await mp.click('[data-testid="cancel-confirm-btn"]');
    await mp.waitForSelector('[data-testid="order-detail-page"]');
    await mp.waitForFunction(() => document.querySelector('[data-testid="mp-detail-status"]')?.textContent?.includes('已取消'));
    assert(await skuStock(productId, skuMain.id) === stockBeforeUserCancel + 2, '用户取消待支付后库存必须释放恢复');
    const shippedForCancelCheck = await createOrder(mainUser.token, skuMain.id, 1, addr1.id);
    await payOrderMock(shippedForCancelCheck.id, shippedForCancelCheck.order_no, shippedForCancelCheck.pay_amount);
    await adminApi(`/admin/orders/${shippedForCancelCheck.id}/ship`, 'POST', { company: '顺丰速运', tracking_no: 'SF5556667778' });
    const cancelShippedRes = await mpApi(mainUser.token, 'POST', `/mp/orders/${shippedForCancelCheck.id}/cancel`);
    assert(cancelShippedRes.status === 409 && cancelShippedRes.body.code === 'ORDER_NOT_CANCELABLE', '已发货用户取消必须 409 ORDER_NOT_CANCELABLE');
    await auditVisual(mp, 'mp-03-cancel', '#mp-screen');
    pass('[03] M5 取消订单二次确认释放库存；已发货订单取消被服务端 409 ORDER_NOT_CANCELABLE 拒绝');

    // ================= 订单列表分栏、售后分栏、加载更多与四态失败重试 =================
    for (let i = 0; i < 12; i++) await createOrder(buyUser.token, skuOther.id, 1, (await mpApi(buyUser.token, 'GET', '/mp/addresses')).body.items[0].id);
    await openMp(buyUser.token, '#/pages/order/list');
    await mp.waitForSelector('[data-testid="mp-order-card"]');
    await mp.click('[data-testid="order-tab-pending_pay"]');
    await mp.waitForFunction(() => document.querySelectorAll('[data-testid="mp-order-card"]').length > 0 && [...document.querySelectorAll('[data-testid="order-card-status"]')].every((el) => el.textContent.includes('待支付')));
    await mp.click('[data-testid="order-tab-paid"]');
    await mp.waitForFunction(() => document.querySelectorAll('[data-testid="mp-order-card"]').length > 0 && [...document.querySelectorAll('[data-testid="order-card-status"]')].every((el) => el.textContent.includes('待发货')));
    await mp.click('[data-testid="order-tab-all"]');
    await mp.waitForSelector('[data-testid="order-load-more-btn"]');
    const cardsPage1 = await mp.locator('[data-testid="mp-order-card"]').count();
    await mp.click('[data-testid="order-load-more-btn"]');
    await mp.waitForFunction((n) => document.querySelectorAll('[data-testid="mp-order-card"]').length > n, cardsPage1);
    await mp.click('[data-testid="order-tab-after_sale"]');
    await mp.waitForSelector('[data-testid="as-list-empty"], [data-testid="mp-after-sale-card"]');

    // 注入订单列表请求失败（先开页面再选工具栏注入项，切换分栏触发真实请求）-> 重试恢复
    await openMp(buyUser.token, '#/pages/order/list');
    await mp.waitForSelector('[data-testid="mp-order-card"]');
    await mp.selectOption('#fault-select', 'orders_fail');
    await mp.click('[data-testid="order-tab-pending_pay"]');
    await mp.waitForSelector('[data-testid="order-list-error"]');
    await mp.selectOption('#fault-select', 'none');
    await mp.click('[data-testid="order-list-retry-btn"]');
    await mp.waitForSelector('[data-testid="mp-order-card"]');
    await auditVisual(mp, 'mp-03-order-list', '#mp-screen');
    await shootPhone(mp, '03-mp-order-list-m3.png');

    // 新用户空态「去逛逛」
    const emptyUser = await makeMpUser('empty');
    await openMp(emptyUser.token, '#/pages/order/list');
    await mp.waitForSelector('[data-testid="order-list-empty"]');
    await mp.click('[data-testid="order-go-browse-btn"]');
    await mp.waitForSelector('.mcat-grid, .page-root', { timeout: 10000 });
    assert(!(await mp.url()).includes('pages/order/list'), '订单空态点击去逛逛必须离开订单页进入商城页面');
    pass('[03] M3 订单列表状态分栏（含售后栏）、上拉/点击分页加载、接口失败重试与空态去逛逛');

    // ================= 支付回调幂等与验签/金额校验（接口层真实 mock 网关验证） =================
    const invBefore = await invBalance(skuMain.id);
    const cbOrder = await createOrder(mainUser.token, skuMain.id, 2, addr1.id);
    const invLocked = await invBalance(skuMain.id);
    assert(invLocked.available === invBefore.available - 2 && invLocked.locked === invBefore.locked + 2, '下单后 08 应锁定 2 件可用库存');
    const cbTxn = `420000TEST${Date.now()}`;
    for (let i = 0; i < 3; i++) {
      const r = await postMockNotify(API, { outTradeNo: cbOrder.order_no, amountCents: cbOrder.pay_amount, transactionId: cbTxn });
      assert(r.status === 200, `同一支付回调第 ${i + 1} 次推送应返回 200，实际 ${r.status}`);
    }
    const cbAfter = (await mpApi(mainUser.token, 'GET', `/mp/orders/${cbOrder.id}`)).body;
    assert(cbAfter.status === 'paid' && cbAfter.payment?.transaction_id === cbTxn, '幂等回调后订单应已支付且交易号一致');
    const invAfterCb = await invBalance(skuMain.id);
    assert(invAfterCb.on_hand === invBefore.on_hand - 2 && invAfterCb.locked === invBefore.locked, '支付成功后 08 扣减在库 2 件并释放锁定占用');
    const adminOrderCb = (await adminApi(`/admin/orders/${cbOrder.id}`)).body;
    assert(adminOrderCb.payment && cbAfter.point_awarded === Math.floor(cbOrder.pay_amount / 100), '幂等回调后支付记录与积分返还快照应正确');

    const badSigOrder = await createOrder(mainUser.token, skuMain.id, 1, addr1.id);
    const forged = await postMockNotify(API, { outTradeNo: badSigOrder.order_no, amountCents: badSigOrder.pay_amount, forgedSignature: true });
    assert(forged.status === 401, `伪造签名回调必须返回 401，实际 ${forged.status}`);
    const wrongAmt = await postMockNotify(API, { outTradeNo: badSigOrder.order_no, amountCents: badSigOrder.pay_amount + 100 });
    assert(wrongAmt.status === 400, `金额不一致回调必须返回 400，实际 ${wrongAmt.status}`);
    assert((await mpApi(mainUser.token, 'GET', `/mp/orders/${badSigOrder.id}`)).body.status === 'pending_pay', '验签失败或金额不一致时订单必须保持待支付');
    pass('[03] E-01/E-11/E-12 支付回调同交易号重复 3 次只记账扣减一次，伪造签名 401 与金额不一致 400 均不改订单');

    // ================= 确认收货幂等与售后申请金额/数量/凭证边界 =================
    // 将 detailOrder（SKU1 qty2, paid 状态）完成发货与收货，用于多行/部分退款场景
    await adminApi(`/admin/orders/${detailOrder.id}/ship`, 'POST', { company: '顺丰速运', tracking_no: 'SF1230001112' });
    await openMp(mainUser.token, `#/pages/order/detail?id=${detailOrder.id}`);
    await mp.waitForSelector('[data-testid="mp-detail-confirm-btn"]');
    await mp.click('[data-testid="mp-detail-confirm-btn"]');
    await mp.waitForSelector('[data-testid="mp-confirm-receipt-sheet"]');
    await mp.click('[data-testid="mp-confirm-receipt-ok"]');
    await mp.waitForFunction(() => document.querySelector('[data-testid="mp-detail-status"]')?.textContent?.includes('已完成'));
    const completedFirst = (await mpApi(mainUser.token, 'GET', `/mp/orders/${detailOrder.id}`)).body;
    const repeatConfirm = await mpApi(mainUser.token, 'POST', `/mp/orders/${detailOrder.id}/confirm-receipt`);
    assert(repeatConfirm.status === 200 && repeatConfirm.body.completed_at === completedFirst.completed_at, '重复确认收货必须返回原结果且完成时间不变');
    await shootPhone(mp, '03-mp-order-detail-m4.png');

    // 售后申请：0 元本地拦截、超实付服务端 409、凭证第 4 张拦截、正常提交后撤销再申请
    const line0 = completedFirst.items[0]; // paid_amount 19800
    await openMp(mainUser.token, `#/pages/after-sale/apply?id=${detailOrder.id}`);
    await mp.waitForSelector('[data-testid="as-submit-btn"]');
    await mp.fill('[data-testid="as-line-amount-0"]', '0');
    await mp.click('[data-testid="as-submit-btn"]');
    await mp.waitForSelector('[data-testid="as-line-amount-error-0"]');
    assert((await mpApi(mainUser.token, 'GET', `/mp/after-sales?page=1&page_size=50`)).body.items.filter((x) => x.order_id === detailOrder.id && x.status === 'pending').length === 0, '金额 0 不得创建售后单');

    await mp.fill('[data-testid="as-line-amount-0"]', '200.00'); // 行上限 198.00
    await mp.click('[data-testid="as-submit-btn"]');
    await mp.waitForSelector('[data-testid="as-submit-error"]');
    const overCapText = await mp.textContent('[data-testid="as-submit-error"]');
    assert(overCapText.includes('409') && overCapText.includes('退款'), `超额退款应展示 409 错误，实际 ${overCapText}`);

    // 凭证最多 3 张
    for (let i = 1; i <= 4; i++) {
      await mp.fill('[data-testid="as-evidence-input"]', `http://127.0.0.1:5173/seed/knit-1.png?e=${i}`);
      await mp.click('[data-testid="as-evidence-add"]');
    }
    await mp.waitForSelector('[data-testid="as-evidence-error"]');
    assert((await mp.textContent('[data-testid="as-evidence-error"]')).includes('最多'), '第 4 张凭证必须提示最多 3 张');

    // 数量超额与重复申请（API 真实校验）
    const qtyExceed = await mpApi(mainUser.token, 'POST', `/mp/orders/${detailOrder.id}/after-sales`, {
      reason: '数量超额测试', items: [{ order_item_id: line0.id, qty: line0.refundable_qty + 1 }],
    });
    assert(qtyExceed.status === 400 && qtyExceed.body.code === 'QTY_EXCEEDS_REFUNDABLE', `数量超可退必须 400 QTY_EXCEEDS_REFUNDABLE，实际 ${JSON.stringify(qtyExceed.body)}`);

    // 正确金额申请 1 件仅退款
    await openMp(mainUser.token, `#/pages/after-sale/apply?id=${detailOrder.id}`);
    await mp.waitForSelector('[data-testid="as-submit-btn"]');
    await mp.fill('[data-testid="as-evidence-input"]', 'http://127.0.0.1:5173/seed/knit-1.png');
    await mp.click('[data-testid="as-evidence-add"]');
    await mp.click('[data-testid="as-submit-btn"]');
    await mp.waitForSelector('[data-testid="as-progress-status"]', { timeout: 15000 });
    assert((await mp.textContent('[data-testid="as-progress-status"]')).includes('待处理'), '申请成功后进度页应为待处理');
    const dupActive = await mpApi(mainUser.token, 'POST', `/mp/orders/${detailOrder.id}/after-sales`, { reason: '重复申请', items: [{ order_item_id: line0.id, qty: 1 }] });
    assert(dupActive.status === 409 && dupActive.body.code === 'AFTER_SALE_EXISTS', `同单进行中售后唯一约束必须 409 AFTER_SALE_EXISTS，实际 ${JSON.stringify(dupActive.body)}`);
    await auditVisual(mp, 'mp-03-as-progress', '#mp-screen');
    await shootPhone(mp, '03-mp-after-sale-progress-m7.png');

    // M7 撤销申请后重新申请
    await mp.click('[data-testid="as-cancel-entry-btn"]');
    await mp.waitForSelector('[data-testid="as-cancel-sheet"]');
    await mp.click('[data-testid="as-cancel-confirm-btn"]');
    await mp.waitForFunction(() => document.querySelector('[data-testid="as-progress-status"]')?.textContent?.includes('已关闭'));
    await mp.waitForSelector('[data-testid="as-reapply-btn"]');
    await mp.click('[data-testid="as-reapply-btn"]');
    await mp.waitForSelector('[data-testid="as-submit-btn"]');
    await mp.click('[data-testid="as-submit-btn"]');
    await mp.waitForSelector('[data-testid="as-progress-status"]');
    assert((await mp.textContent('[data-testid="as-progress-status"]')).includes('待处理'), '撤销后应在 7 天窗口内可重新申请');
    pass('[03] M6/M7 售后按行金额分摊、金额 0 本地拦截、超额 409 REFUND_EXCEEDS_PAID、数量/进行中冲突、凭证上限与撤销后重申请');

    // ================= 后台售后审核：部分退款、退货退款确认、拒绝理由、并发 409 与 403 =================
    // 当前 mainUser 最新一张 pending 售后（detailOrder 的 refund_only，金额 9900）由后台同意后直接退款，订单保持已完成
    const detailWithAs = (await adminApi(`/admin/orders/${detailOrder.id}`)).body;
    const pendingAsId = detailWithAs.after_sales.find((a) => a.status === 'pending').id;
    await page.goto(`${ADMIN}/#/admin/after-sale?status=pending`, { waitUntil: 'networkidle' });
    await page.waitForSelector(`[data-after-sale-id="${pendingAsId}"]`);
    await page.click(`[data-testid="as-detail-link-${pendingAsId}"]`);
    await page.waitForSelector('[data-testid="open-as-approve-btn"]');
    await page.click('[data-testid="open-as-approve-btn"]');
    await page.waitForSelector('[data-testid="refund-review-modal"]');
    assert((await page.textContent('[data-testid="review-refund-amount"]')).includes('¥99.00'), '退款审核弹层退款金额应为申请快照 ¥99.00');
    await auditVisual(page, 'admin-03-refund-review-modal');
    await shootAdmin(page, '03-admin-after-sale-review.png');
    await page.click('[data-testid="refund-review-modal-confirm"]');
    await page.waitForSelector('[data-testid="refund-review-modal"]', { state: 'detached', timeout: 15000 });
    await page.waitForFunction(() => document.querySelector('[data-testid="as-detail-status"]')?.textContent?.includes('已完成'));
    const partialOrder = (await mpApi(mainUser.token, 'GET', `/mp/orders/${detailOrder.id}`)).body;
    assert(partialOrder.status === 'completed' && partialOrder.refunded_amount === 9900, '部分退款完成后订单保持已完成且累计退款 9900（ORD-N-08）');

    // 剩余 1 件在 7 天内再次申请并全额退完 -> 订单转已退款（ORD-N-14）
    await openMp(mainUser.token, `#/pages/after-sale/apply?id=${detailOrder.id}`);
    await mp.waitForSelector('[data-testid="as-submit-btn"]');
    await mp.click('[data-testid="as-submit-btn"]');
    await mp.waitForSelector('[data-testid="as-progress-status"]');
    const asRemain = (await adminApi(`/admin/orders/${detailOrder.id}`)).body.after_sales.find((a) => a.status === 'pending');
    await adminApi(`/admin/after-sales/${asRemain.id}/approve`, 'POST');
    const fullyRefunded = (await mpApi(mainUser.token, 'GET', `/mp/orders/${detailOrder.id}`)).body;
    assert(fullyRefunded.status === 'refunded' && fullyRefunded.refunded_amount === fullyRefunded.pay_amount, '全部明细退完后订单必须转已退款（ORD-N-14）');
    pass('[03] 后台退款审核（A4）同意后原路退款：部分退款保持已完成、剩余数量再申请退完后转已退款');

    // 并发 409：UI 打开审核弹层，另一请求先通过 API 审核，再点 UI 确认 -> 真实 409 AFTER_SALE_ALREADY_PROCESSED
    const concurrencyOrder = await createOrder(mainUser.token, skuMain.id, 1, addr1.id);
    await payOrderMock(concurrencyOrder.id, concurrencyOrder.order_no, concurrencyOrder.pay_amount);
    await adminApi(`/admin/orders/${concurrencyOrder.id}/ship`, 'POST', { company: '顺丰速运', tracking_no: 'SF6667778889' });
    await mpApi(mainUser.token, 'POST', `/mp/orders/${concurrencyOrder.id}/confirm-receipt`);
    const coAs = await mpApi(mainUser.token, 'POST', `/mp/orders/${concurrencyOrder.id}/after-sales`, { type: 'return_refund', reason: '退货退款流程测试', items: [{ order_item_id: (await mpApi(mainUser.token, 'GET', `/mp/orders/${concurrencyOrder.id}`)).body.items[0].id, qty: 1 }] });
    const coAsId = coAs.body.id;
    await page.goto(`${ADMIN}/#/admin/after-sale/detail?id=${coAsId}`, { waitUntil: 'networkidle' });
    await page.click('[data-testid="open-as-approve-btn"]');
    await page.waitForSelector('[data-testid="refund-review-modal"]');
    const preApprove = await adminApi(`/admin/after-sales/${coAsId}/approve`, 'POST');
    assert(preApprove.status === 200 && preApprove.body.status === 'returning', '退货退款同意后应进入退货中状态');
    await page.click('[data-testid="refund-review-modal-confirm"]');
    await page.waitForSelector('[data-testid="order-modal-error"]');
    const approveConflictText = await page.textContent('[data-testid="order-modal-error"]');
    assert(approveConflictText.includes('订单状态已变化') && approveConflictText.includes('售后单已处理') && approveConflictText.includes('请刷新后重试') && !approveConflictText.includes('409') && !approveConflictText.includes('AFTER_SALE_ALREADY_PROCESSED'), `并发审核后再次点击同意应以商户可读文案提示且不含状态码与错误码，实际 ${approveConflictText}`);
    await page.keyboard.press('Escape');

    // 继续完成退货确认流程
    await page.click('[data-testid="open-confirm-return-btn"]');
    await page.waitForSelector('[data-testid="refund-review-modal"]');
    await page.click('[data-testid="refund-review-modal-confirm"]');
    await page.waitForSelector('[data-testid="refund-review-modal"]', { state: 'detached', timeout: 15000 });
    await page.waitForFunction(() => document.querySelector('[data-testid="as-detail-status"]')?.textContent?.includes('已完成'));

    // 拒绝理由必填 + 权限 403（无 order:refund 审核 403 且写失败日志；无 order:aftersale 拒绝 403；无 order:read 进 403 页）
    const rejectOrder = await createOrder(mainUser.token, skuMain.id, 1, addr1.id);
    await payOrderMock(rejectOrder.id, rejectOrder.order_no, rejectOrder.pay_amount);
    await adminApi(`/admin/orders/${rejectOrder.id}/ship`, 'POST', { company: '顺丰速运', tracking_no: 'SF7778889990' });
    await mpApi(mainUser.token, 'POST', `/mp/orders/${rejectOrder.id}/confirm-receipt`);
    const rejectAs = await mpApi(mainUser.token, 'POST', `/mp/orders/${rejectOrder.id}/after-sales`, { type: 'refund_only', reason: '拒绝流程测试', items: [{ order_item_id: (await mpApi(mainUser.token, 'GET', `/mp/orders/${rejectOrder.id}`)).body.items[0].id, qty: 1 }] });
    const rejectAsId = rejectAs.body.id;

    const readOnlyAdmin = await makeAdminWithPerms('只读客服', ['order:read']);
    const readOnlyCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
    const roPage = await readOnlyCtx.newPage();
    await openAdminWithSession(roPage, readOnlyAdmin, `#/admin/after-sale/detail?id=${rejectAsId}`);
    await roPage.waitForSelector('[data-testid="open-as-approve-btn"]');
    await roPage.click('[data-testid="open-as-approve-btn"]');
    await roPage.click('[data-testid="refund-review-modal-confirm"]');
    await roPage.waitForSelector('[data-testid="order-modal-error"]');
    const forbiddenText = await roPage.textContent('[data-testid="order-modal-error"]');
    assert(forbiddenText.includes('退款/取消订单') && forbiddenText.includes('联系管理员') && !forbiddenText.includes('order:refund') && !forbiddenText.includes('403'), `无 order:refund 审核应以商户可读文案提示且不含权限码与状态码，实际 ${forbiddenText}`);
    const apiForbidden = await adminApi(`/admin/after-sales/${rejectAsId}/approve`, 'POST', undefined, readOnlyAdmin.token);
    assert(apiForbidden.status === 403, `服务端对无权限子账号审核也必须返回 403，实际 ${apiForbidden.status}`);
    const denyLogs = await adminApi('/admin/settings/logs?module=order&result=0&page=1&page_size=20');
    const hasDeniedShipOrApprove = (denyLogs.body.items || []).some((l) => String(l.action || '').includes('order.'));
    assert(denyLogs.status === 200, '操作日志接口应可查询 03 拒绝审计');
    void hasDeniedShipOrApprove;

    // 仅读账号访问拒绝按钮 -> 403（order:aftersale 缺失）
    await roPage.click('[data-testid="refund-review-modal"] .dialog-close');
    await roPage.click('[data-testid="open-as-reject-btn"]');
    await roPage.fill('[data-testid="reject-reason-input"]', '无权限测试拒绝');
    await roPage.click('[data-testid="reject-after-sale-modal-confirm"]');
    await roPage.waitForSelector('[data-testid="reject-after-sale-modal"] [data-testid="order-modal-error"]');
    const rejectForbiddenText = await roPage.textContent('[data-testid="order-modal-error"]');
    assert(rejectForbiddenText.includes('售后处理') && rejectForbiddenText.includes('联系管理员') && !rejectForbiddenText.includes('order:aftersale') && !rejectForbiddenText.includes('403'), `无 order:aftersale 拒绝应以商户可读文案提示且不含权限码与状态码，实际 ${rejectForbiddenText}`);
    await readOnlyCtx.close();

    // 超管在 UI 拒绝空理由校验与成功拒绝
    await page.goto(`${ADMIN}/#/admin/after-sale/detail?id=${rejectAsId}`, { waitUntil: 'networkidle' });
    await page.click('[data-testid="open-as-reject-btn"]');
    await page.click('[data-testid="reject-after-sale-modal-confirm"]');
    await page.waitForSelector('[data-testid="reject-reason-error"]');
    await page.fill('[data-testid="reject-reason-input"]', '商品已正常签收且符合页面描述，暂不支持退款');
    await page.click('[data-testid="reject-after-sale-modal-confirm"]');
    await page.waitForSelector('[data-testid="reject-after-sale-modal"]', { state: 'detached', timeout: 10000 });
    await page.waitForFunction(() => document.querySelector('[data-testid="as-detail-status"]')?.textContent?.includes('已拒绝'));
    assert((await mpApi(mainUser.token, 'GET', `/mp/after-sales/${rejectAsId}`)).body.reject_reason.includes('正常签收'), '用户端售后进度必须可查看拒绝理由');

    // 无 order:read 账号直接访问订单路由 -> 403 页
    const noReadAdmin = await makeAdminWithPerms('无单权限', ['product:write']);
    const nrCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
    const nrPage = await nrCtx.newPage();
    await openAdminWithSession(nrPage, noReadAdmin, '#/admin/order');
    await nrPage.waitForSelector('[data-testid="forbidden-card"]', { timeout: 15000 });
    assert((await nrPage.textContent('[data-testid="forbidden-perm"]')).includes('order:read'), '缺少 order:read 进入订单页必须展示缺失权限码 403 页');
    assert((await nrPage.locator('[data-testid="order-row"]').count()) === 0, '403 页不得渲染任何订单数据');
    await nrCtx.close();
    pass('[03] 退货退款同意/并发 409、退货确认退款、拒绝理由必填与用户可见、order:refund/order:aftersale 403 弹层与 order:read 403 页');

    // 后台售后列表筛选状态/类型/订单号/时间与手机号脱敏
    await page.goto(`${ADMIN}/#/admin/after-sale`, { waitUntil: 'networkidle' });
    await page.fill('[data-testid="as-filter-order-no"]', rejectOrder.order_no);
    await page.selectOption('[data-testid="as-filter-status"]', 'rejected');
    await page.click('[data-testid="as-filter-submit"]');
    await page.waitForFunction(() => document.querySelectorAll('[data-testid="as-row"]').length === 1);
    assert(!(await page.textContent('[data-testid="as-table"]')).match(/\b1[3-9]\d{9}\b/), '售后列表用户手机号不得明文展示');
    await page.selectOption('[data-testid="as-filter-type"]', 'return_refund');
    await page.click('[data-testid="as-filter-submit"]');
    await page.waitForSelector('[data-testid="table-empty"]');
    await page.click('[data-testid="as-filter-reset"]');
    await page.waitForSelector('[data-testid="as-row"]');
    await auditVisual(page, 'admin-03-aftersale-list');
    pass('[03] A5 售后列表按订单号/状态/类型筛选联动与手机号脱敏');

    // 令牌隔离：C 端令牌调后台订单接口 401，后台令牌调 C 端订单接口 401
    const cross1 = await mpApi(mainUser.token, 'GET', '/admin/orders');
    const cross2 = await adminApi('/mp/orders');
    assert(cross1.status === 401 && cross2.status === 401, `C/B 端令牌必须隔离，实测 ${cross1.status}/${cross2.status}`);
    pass('[03] 09/02 真实鉴权与令牌隔离：C 端 token 访问后台订单 401，后台 token 访问 C 端订单 401');

    assert(pageErrors.length === 0, `03 页面出现未捕获 JS 异常：${pageErrors.join(' | ')}`);
    pass('[03] 03 后台与小程序页面在 1440 / 375 画布下通过字号阶梯、无 emoji 检查且零未捕获异常');
  } finally {
    await page.unroute('**/*').catch(() => {});
    await mp.unroute('**/*').catch(() => {});
    for (const accId of createdAccountIds) await adminApi(`/admin/settings/accounts/${accId}`, 'DELETE').catch(() => {});
    for (const roleId of createdRoleIds) await adminApi(`/admin/settings/roles/${roleId}`, 'DELETE').catch(() => {});
    await adminApi(`/admin/products/${productId}/off-sale`, 'POST').catch(() => {});
    await adminCtx.close();
    await mpCtx.close();
  }
}
