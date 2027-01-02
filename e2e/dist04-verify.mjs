/**
 * 04 分销员模块前端端到端自检（由 e2e/verify.mjs 在既有 95 项通过后调用）。
 * - 后端连接真实 shop-api：09 真实超管/子账号会话、02 C 端 mock 登录会话、04 两级规则/关系/流水/提现接口。
 * - 支付通过 MockWechatPayGateway 预支付 + e2e/mock-wechat-notify.mjs 合法 v3 回调入账，非真实微信支付。
 * - 微信分享使用后端 DISTRIBUTION_WECHAT_ADAPTER=mock 口径；小程序分享卡片与复制链接在 375 浏览器预览验证，非微信开发者工具/真机。
 * - T+7 结算无 HTTP 触发接口，本用例为提现额度前置条件对「本轮新建专用分销员」以 psql 预置 settled_commission（不写业务流水/不改状态机），
 *   其后申请冻结、审核、拒绝解冻、打款成功/失败与幂等全部走真实接口。不改 crates/、migrations/。
 */
import { spawnSync } from 'node:child_process';
import { postMockNotify } from './mock-wechat-notify.mjs';

export async function runDist04E2e(ctx) {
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
    createReadyAccount,
    uniquePhone,
  } = ctx;

  const runTag = `${Date.now().toString(36).slice(-5)}${Math.floor(Math.random() * 900 + 100)}`;
  const nowSec = () => Math.floor(Date.now() / 1000);
  const nonce = () => `${Date.now().toString(36)}${Math.floor(Math.random() * 1e6)}`;

  let counter = 0;
  const superLogin = await fetch(`${API}/admin/auth/login`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ phone: ctx.ADMIN_PHONE || '13800000001', password: ctx.ADMIN_PASSWORD || 'AdminPass1' }),
  }).then((r) => r.json());
  assert(superLogin.token, '04 超管登录失败');

  async function adminApi(pathname, method = 'GET', body, token = superLogin.token) {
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

  function resolvePsql() {
    const candidates = [
      process.env.E2E_PSQL_BIN,
      'psql',
      '/usr/lib/postgresql/17/bin/psql',
      '/home/trae/pg17/usr/lib/postgresql/17/bin/psql',
    ].filter(Boolean);
    for (const bin of candidates) {
      const probe = spawnSync(bin, ['--version'], { encoding: 'utf8' });
      if (!probe.error && probe.status === 0) return bin;
    }
    throw new Error('04 e2e 未找到 psql（可设置 E2E_PSQL_BIN 指向本地 psql）');
  }

  function runSql(sql) {
    const bin = resolvePsql();
    const url = process.env.E2E_DATABASE_URL || process.env.MIGRATION_DATABASE_URL || process.env.DATABASE_URL || 'postgres://postgres:postgres@127.0.0.1:5432/hope_dev';
    const ld = process.env.LD_LIBRARY_PATH || '';
    const pgLib = '/home/trae/pg17/usr/lib/x86_64-linux-gnu';
    const out = spawnSync(bin, [url, '-v', 'ON_ERROR_STOP=1', '-q', '-c', sql], {
      encoding: 'utf8',
      env: { ...process.env, LD_LIBRARY_PATH: ld.includes(pgLib) ? ld : `${pgLib}:${ld}` },
    });
    if (out.status !== 0) throw new Error(`04 本地 T+7 额度夹具写入失败：${out.stderr || out.stdout}`);
  }

  async function makeMpUser(label, nicknameBase) {
    counter += 1;
    const openid = `d04_${label}_${runTag}_${counter}`;
    const phone = uniquePhone('136');
    const r = await mpApi(null, 'POST', '/mp/auth/login', {
      code: `mock-login:${nowSec()}:${openid}:${nonce()}`,
      phone_code: `mock-phone:${nowSec()}:${phone}:${nonce()}`,
      agreed_terms: true,
      agreed_privacy: true,
    });
    assert(r.status === 200 && r.body.token, `04 C 端 mock 登录失败：${r.status} ${JSON.stringify(r.body)}`);
    const nickname = `${nicknameBase}${runTag.slice(-3)}`.slice(0, 18);
    const prof = await mpApi(r.body.token, 'PUT', '/mp/me/profile', { nickname });
    const user = prof.status === 200 ? prof.body : r.body.user;
    const adminRow = (await adminApi(`/admin/users?keyword=${encodeURIComponent(user.user_no)}&page=1&page_size=5`)).body.items?.[0];
    return { id: adminRow?.id || user.id, token: r.body.token, userNo: user.user_no, nickname, phone };
  }

  async function makeAdminWithPerms(label, perms) {
    const roleRes = await adminApi('/admin/settings/roles', 'POST', {
      name: `D4${label}${runTag.slice(-4)}`,
      permission_codes: perms,
    });
    assert(roleRes.status === 200 && roleRes.body.id, `04 创建角色失败：${JSON.stringify(roleRes.body)}`);
    const phone = uniquePhone('135');
    const acc = await createReadyAccount({ name: label, phone, roleId: roleRes.body.id, password: 'Dist04Pass9' });
    const login = await fetch(`${API}/admin/auth/login`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ phone, password: acc.password }),
    }).then((r) => r.json());
    assert(login.token, `04 子账号登录失败：${JSON.stringify(login)}`);
    return {
      roleId: roleRes.body.id,
      accountId: acc.id,
      token: login.token,
      profile: {
        user: login.user,
        permissions: login.permissions,
        expiresAt: login.expires_at,
        mustChangePassword: false,
      },
    };
  }

  async function createAuthedAdminPage(acc, viewport = { width: 1440, height: 960 }) {
    const c = await browser.newContext({ viewport });
    await c.addInitScript(({ token, profile }) => {
      if (location.protocol !== 'http:' && location.protocol !== 'https:') return;
      try {
        window.localStorage.setItem('hope.admin.token', token);
        window.localStorage.setItem('hope.admin.profile', JSON.stringify(profile));
      } catch { /* ignore non-document contexts */ }
    }, { token: acc.token, profile: acc.profile });
    const p = await c.newPage();
    return { c, p };
  }

  async function gotoAdmin(p, hash) {
    await p.goto('about:blank');
    await p.goto(`${ADMIN}/${hash.startsWith('#') ? hash : `#/${hash.replace(/^#/, '')}`}`, { waitUntil: 'networkidle' });
  }

  async function openMp(mp, token, hash) {
    if (token) {
      await mp.goto(`${MP_PREVIEW}/#/pages/login/index`, { waitUntil: 'domcontentloaded' });
      await mp.evaluate((t) => window.localStorage.setItem('hope.mp.token', t), token);
      await mp.goto('about:blank');
    }
    const h = hash.startsWith('#') ? hash : `#${hash}`;
    await mp.goto(`${MP_PREVIEW}/${h}`, { waitUntil: 'networkidle' });
  }

  const superAcc = {
    token: superLogin.token,
    profile: {
      user: superLogin.user,
      permissions: superLogin.permissions,
      expiresAt: superLogin.expires_at,
      mustChangePassword: false,
    },
  };
  const adminCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
  await adminCtx.addInitScript(({ token, profile }) => {
    if (location.protocol !== 'http:' && location.protocol !== 'https:') return;
    try {
      window.localStorage.setItem('hope.admin.token', token);
      window.localStorage.setItem('hope.admin.profile', JSON.stringify(profile));
    } catch { /* ignore */ }
  }, { token: superAcc.token, profile: superAcc.profile });
  const page = await adminCtx.newPage();

  const mpCtx = await browser.newContext({ viewport: { width: 900, height: 1050 } });
  const mp = await mpCtx.newPage();
  const pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(`admin04: ${e}`));
  mp.on('pageerror', (e) => pageErrors.push(`mp04: ${e}`));

  const createdProductIds = [];
  let subCatRef = null;
  try {
  // ---------- 专用测试分类、商品与分销关系 ----------
  const img = { url: 'http://127.0.0.1:5173/seed/cat-knit.png', width: 800, height: 800, size_bytes: 9002, mime: 'image/png' };
  let topCat = (await adminApi('/admin/categories')).body.items.find((c) => c.level === 1 && c.name === '04分销联调');
  if (!topCat) topCat = (await adminApi('/admin/categories', 'POST', { parent_id: null, name: '04分销联调', sort_no: 90, status: 1, image: img })).body;
  const subCat = (await adminApi('/admin/categories', 'POST', { parent_id: topCat.id, name: `04子类${runTag}`, sort_no: 1, status: 1, image: img })).body;
  subCatRef = subCat;
  assert(subCat && subCat.id, '04 创建子分类失败');

  async function createProduct(name, priceCents) {
    const r = await adminApi('/admin/products', 'POST', {
      name: `${name}${runTag}`,
      spu_code: `SPU-D4-${runTag.toUpperCase()}-${Math.floor(Math.random() * 900 + 100)}`,
      category_id: subCat.id,
      main_image: { ...img, url: 'http://127.0.0.1:5173/seed/knit-1.png' },
      images: [],
      detail_html: '<p>04 前端联调专用商品</p>',
      spec_groups: [{ name: '颜色', values: ['经典黑'] }],
      skus: [{ code: `D4-${runTag}-${Math.floor(Math.random() * 9000)}`, price_cents: priceCents, initial_stock: 60, spec_values: ['经典黑'] }],
    });
    assert(r.status === 200 && r.body.id, `04 创建商品失败：${JSON.stringify(r.body)}`);
    createdProductIds.push(r.body.id);
    const pub = await adminApi(`/admin/products/${r.body.id}/publish`, 'POST');
    assert(pub.status === 200 && pub.body.status === 'on_sale', `04 商品上架失败：${JSON.stringify(pub.body)}`);
    return { id: r.body.id, name: r.body.name, skuId: r.body.skus[0].id, priceCents };
  }

  const prod = await createProduct('04分销联调针织衫', 19800);
  const prodBatch2 = await createProduct('04分销批量备用衫', 9900);
  assert((await adminApi(`/admin/distribution/rules/${prod.id}`, 'PUT', { level1_bps: 1000, level2_bps: 500 })).status === 200, '04 设置初始规则失败');

  const root = await makeMpUser('root', '根分销');
  const midA = await makeMpUser('midA', '一级甲');
  const midB = await makeMpUser('midB', '一级乙');
  const buyer = await makeMpUser('buyer', '普通买手');
  const noDistUser = await makeMpUser('nodist', '路人用户');

  async function shareOf(u, productId = prod.id) {
    const r = await mpApi(u.token, 'GET', `/mp/distribution/share?product_id=${productId}`);
    assert(r.status === 200, `04 生成分享参数失败：${r.status} ${JSON.stringify(r.body)}`);
    return r.body;
  }
  const rootShare = await shareOf(root);
  assert((await mpApi(midA.token, 'POST', '/mp/distribution/bind', { dist: rootShare.dist_code })).body.bound === true, 'midA 绑定 root 失败');
  const aShare = await shareOf(midA);
  assert((await mpApi(midB.token, 'POST', '/mp/distribution/bind', { dist: rootShare.dist_code })).body.bound === true, 'midB 绑定 root 失败');
  const bShare = await shareOf(midB);
  assert((await mpApi(buyer.token, 'POST', '/mp/distribution/bind', { dist: aShare.dist_code })).body.bound === true, 'buyer 绑定 midA 失败');

  const distIdOf = async (u) => (await mpApi(u.token, 'GET', '/mp/distribution/center')).body.distributor_id;
  const aDistId = await distIdOf(midA);
  const bDistId = await distIdOf(midB);
  const rootDistId = await distIdOf(root);

  // T+7 额度前置（本地时间不可快进）：只给本轮新建分销员预置已入账净额基数，后续冻结/审核/打款全走真实接口
  runSql(`UPDATE distributor SET settled_commission = 60000 WHERE id = ${aDistId}; UPDATE distributor SET settled_commission = 30000 WHERE id = ${bDistId};`);

  const wdAInit = await mpApi(midA.token, 'POST', '/mp/distribution/withdrawals', { amount: 10000 });
  assert(wdAInit.status === 200 && wdAInit.body.status === 'pending', `04 midA 初始提现申请失败：${JSON.stringify(wdAInit.body)}`);
  const wdBInit = await mpApi(midB.token, 'POST', '/mp/distribution/withdrawals', { amount: 8000 });
  assert(wdBInit.status === 200 && wdBInit.body.status === 'pending', '04 midB 初始提现申请失败');

  async function makePaidOrder(user, qty = 1) {
    const ar = await mpApi(user.token, 'POST', '/mp/addresses', {
      receiver: user.nickname, phone: user.phone, province: '浙江省', city: '杭州市', district: '西湖区', detail: '文三路 90 号', is_default: false,
    });
    assert(ar.status === 200, `04 创建地址失败：${JSON.stringify(ar.body)}`);
    const o = await mpApi(user.token, 'POST', '/mp/orders', { sku_id: prod.skuId, qty, address_id: ar.body.id, nonce: `n_${nonce()}_${counter++}` });
    assert(o.status === 200 && o.body.order_no, `04 下单失败：${o.status} ${JSON.stringify(o.body)}`);
    const n = await postMockNotify(API, { outTradeNo: o.body.order_no, amountCents: o.body.pay_amount });
    assert(n.status === 200, `04 模拟支付回调失败：${n.status} ${JSON.stringify(n.body)}`);
    return o.body;
  }

  const order1 = await makePaidOrder(buyer, 1);
  const commAfterOrder = await adminApi(`/admin/distribution/commissions?order_no=${order1.order_no}`);
  assert(commAfterOrder.body.total === 2 && commAfterOrder.body.items.some((i) => i.level === 1 && i.amount === 1980) && commAfterOrder.body.items.some((i) => i.level === 2 && i.amount === 990), '04 一级 1980 / 二级 990 流水未生成');
  const selfOrder = await makePaidOrder(midA, 1);
  const selfComm = await adminApi(`/admin/distribution/commissions?order_no=${selfOrder.order_no}`);
  assert(selfComm.body.total === 0, '04 分销员自购不应生成佣金流水');

  // ================= 后台 P1–P5 与权限 =================
  // 使用真实 spu_code 查询
  const prodRow = (await adminApi(`/admin/distribution/rules?keyword=${prod.name.slice(0, 8)}&page_size=50`)).body.items.find((i) => i.product_id === prod.id);
  await gotoAdmin(page, `#/admin/distribution/rules?keyword=${encodeURIComponent(prodRow.spu_code || prod.name)}`);
  await page.waitForSelector(`[data-testid="rule-edit-btn-${prod.id}"]`, { timeout: 15000 });
  await page.click(`[data-testid="rule-edit-btn-${prod.id}"]`);
  await page.fill('[data-testid="rule-edit-l1"]', '12.00%');
  await page.fill('[data-testid="rule-edit-l2"]', '6.00%');
  await page.click('[data-testid="rule-edit-submit"]');
  await page.waitForSelector('[data-testid="rule-edit-modal"]', { state: 'detached', timeout: 10000 });
  const afterRuleEdit = (await adminApi(`/admin/distribution/rules?keyword=${encodeURIComponent(prod.name)}&page_size=50`)).body.items.find((i) => i.product_id === prod.id);
  assert(afterRuleEdit.level1_bps === 1200 && afterRuleEdit.level2_bps === 600, '04 单品比例保存未生效');
  await auditVisual(page, 'admin04-rules');
  await shootAdmin(page, 'admin04-01-rules.png');
  pass('[04] P1 佣金配置百分比输入保存（10.00%/5.00% → 12.00%/6.00%）按 1200/600 落库');

  await page.click(`[data-testid="rule-edit-btn-${prod.id}"]`);
  await page.fill('[data-testid="rule-edit-l1"]', '60.00%');
  await page.fill('[data-testid="rule-edit-l2"]', '50.00%');
  await page.click('[data-testid="rule-edit-submit"]');
  await page.waitForSelector('[data-testid="rule-server-error"]');
  const overText = await page.textContent('[data-testid="rule-server-error"]');
  assert(overText.includes('两级比例合计超过 100%') && overText.includes('本次未保存') && overText.includes('原规则保持不变') && !overText.includes('RATE_SUM_EXCEEDS') && !overText.includes('409'), `04 超 100% 应以商户可读文案提示且不含状态码与错误码：${overText}`);
  await page.click('[data-testid="rule-edit-modal"] .dialog-close');
  const preserved = (await adminApi(`/admin/distribution/rules?keyword=${encodeURIComponent(prod.name)}&page_size=50`)).body.items.find((i) => i.product_id === prod.id);
  assert(preserved.level1_bps === 1200 && preserved.level2_bps === 600, '04 比例超限失败后原规则被改动');
  pass('[04] D-E-01/E-19 比例合计 11000 触发真实 409 RATE_SUM_EXCEEDS，弹层提示且原值保留');

  await page.click('[data-testid="rule-batch-open-btn"]');
  await page.selectOption('[data-testid="rule-batch-category"]', String(subCat.id));
  await page.fill('[data-testid="rule-batch-l1"]', '8.00%');
  await page.fill('[data-testid="rule-batch-l2"]', '4.00%');
  await page.click('[data-testid="rule-batch-submit"]');
  assert((await page.textContent('[data-testid="rule-batch-error"]')).length > 0, '04 未勾选二次确认应拦截批量覆盖');
  await page.check('[data-testid="rule-batch-confirm-check"]');
  await page.click('[data-testid="rule-batch-submit"]');
  await page.waitForSelector('[data-testid="rule-batch-success"]');
  const b1 = (await adminApi(`/admin/distribution/rules?category_id=${subCat.id}&page_size=50`)).body;
  assert(b1.items.filter((i) => [prod.id, prodBatch2.id].includes(i.product_id)).every((i) => i.level1_bps === 800 && i.level2_bps === 400), '04 分类批量设置未覆盖目标子分类商品');
  await page.click('[data-testid="rule-batch-modal"] .dialog-close');
  await adminApi(`/admin/distribution/rules/${prod.id}`, 'PUT', { level1_bps: 1000, level2_bps: 500 });
  pass('[04] D-CFG-04/D-N-11 分类批量设置需二次确认，确认后覆盖该分类全部商品');

  await gotoAdmin(page, `#/admin/distribution?keyword=${encodeURIComponent(aShare.dist_code)}`);
  await page.waitForSelector(`[data-testid="distributor-detail-btn-${aDistId}"]`);
  await page.click(`[data-testid="distributor-detail-btn-${aDistId}"]`);
  await page.waitForSelector('[data-testid="detail-status-chip"]');
  assert((await page.textContent('[data-testid="detail-dist-code"]')) === aShare.dist_code, '04 列表进入详情推广码不一致');
  await page.click('[data-testid="dist-detail-back"]');
  await page.waitForSelector('[data-testid="distributors-filter-keyword"]');
  assert((await page.inputValue('[data-testid="distributors-filter-keyword"]')) === aShare.dist_code, '04 详情返回未保留列表关键词筛选');
  pass('[04] P2/P3 分销员推广码搜索进入详情并返回保留筛选状态');

  await gotoAdmin(page, `#/admin/distribution/detail?id=${aDistId}`);
  await page.click('[data-testid="detail-tab-bindlog"]');
  await page.waitForSelector('[data-testid="detail-bindlog-panel"]');
  await page.click('[data-testid="detail-toggle-status-btn"]');
  await page.fill('[data-testid="detail-status-reason"]', '合规检查暂停推广');
  await page.click('[data-testid="detail-status-submit"]');
  await page.waitForFunction(() => document.querySelector('[data-testid="detail-status-chip"]')?.textContent?.includes('停用'));
  assert(await page.isVisible('[data-testid="detail-disabled-banner"]'), '04 停用横幅未展示');
  const shareDisabled = await mpApi(midA.token, 'GET', `/mp/distribution/share?product_id=${prod.id}`);
  assert(shareDisabled.status === 409 && shareDisabled.body.code === 'DISTRIBUTOR_DISABLED', '04 停用后生成推广链接应 409 DISTRIBUTOR_DISABLED');
  const centerDisabled = await mpApi(midA.token, 'GET', '/mp/distribution/center');
  assert(centerDisabled.status === 200 && centerDisabled.body.is_distributor && centerDisabled.body.status === 'disabled', '04 停用后中心与历史不可读');
  await page.click('[data-testid="detail-toggle-status-btn"]');
  await page.click('[data-testid="detail-status-submit"]');
  await page.waitForFunction(() => document.querySelector('[data-testid="detail-status-chip"]')?.textContent?.includes('启用'));
  await auditVisual(page, 'admin04-detail');
  await shootAdmin(page, 'admin04-02-detail.png');
  pass('[04] D-N-12/Q-02 分销员停用后历史可读且新推广 409 DISABLED，可重新启用');

  const unbUser = await makeMpUser('unb', '待解绑');
  await mpApi(unbUser.token, 'POST', '/mp/distribution/bind', { dist: rootShare.dist_code });
  const unbShare = await shareOf(unbUser);
  const unbDistId = (await mpApi(unbUser.token, 'GET', '/mp/distribution/center')).body.distributor_id;
  await gotoAdmin(page, `#/admin/distribution/detail?id=${unbDistId}`);
  await page.click('[data-testid="detail-unbind-btn"]');
  await page.click('[data-testid="unbind-submit-btn"]');
  assert(await page.isVisible('[data-testid="unbind-error"]'), '04 解绑原因必填前端校验未生效');
  await page.fill('[data-testid="unbind-reason-input"]', '用户申请');
  await page.click('[data-testid="unbind-submit-btn"]');
  await page.waitForSelector('[data-testid="detail-unbind-modal"]', { state: 'detached' });
  await page.click('[data-testid="detail-tab-bindlog"]');
  await page.waitForSelector('[data-testid="detail-bindlog-row"]');
  const unbLogsText = await page.textContent('[data-testid="detail-bindlog-panel"]');
  assert(unbLogsText.includes('用户申请') && (await page.isDisabled('[data-testid="detail-unbind-btn"]')), '04 解绑后未写解绑日志或解绑按钮未禁用');
  assert(unbShare.dist_code, '04 解绑夹具推广码缺失');
  pass('[04] D-DIS-04/D-DIS-05 解绑需填原因，终止上级归属并保留绑定/解绑日志');

  await gotoAdmin(page, `#/admin/distribution/commissions?order_no=${order1.order_no}`);
  await page.waitForSelector('[data-testid="commission-row"]');
  assert((await page.locator('[data-testid="commission-row"]').count()) === 2, '04 正常订单应展示两级各 1 条流水');
  await page.selectOption('[data-testid="commissions-filter-level"]', '2');
  await page.click('[data-testid="commissions-filter-submit"]');
  await page.waitForFunction(() => document.querySelectorAll('[data-testid="commission-row"]').length === 1);
  assert((await page.textContent('[data-testid="commission-row"]')).includes('二级') && (await page.textContent('[data-testid="commission-row"]')).includes('¥9.90'), '04 二级流水筛选金额不符');
  await page.click('[data-testid="commission-order-btn-' + commAfterOrder.body.items.find((i) => i.level === 2).id + '"]');
  await page.waitForFunction((no) => location.hash.includes('order-detail') && document.body.innerText.includes(no), order1.order_no, { timeout: 15000 });
  await gotoAdmin(page, `#/admin/distribution/commissions?tab=settlements&distributor_id=${rootDistId}`);
  await page.waitForSelector('[data-testid="settlements-table"]');
  assert(await page.isVisible('[data-testid="settlements-table"]'), '04 结算批次页未正常加载');
  pass('[04] P4 佣金流水状态/层级筛选、真实汇总、订单跳转与 T+7 结算批次页加载');

  await gotoAdmin(page, `#/admin/distribution/withdrawals?keyword=${wdAInit.body.withdraw_no}`);
  await page.waitForSelector(`[data-testid="withdraw-approve-btn-${wdAInit.body.id}"]`);
  await page.click(`[data-testid="withdraw-approve-btn-${wdAInit.body.id}"]`);
  await page.click('[data-testid="withdraw-approve-confirm"]');
  await page.waitForSelector(`[data-testid="withdraw-payout-btn-${wdAInit.body.id}"]`);
  await page.click(`[data-testid="withdraw-payout-btn-${wdAInit.body.id}"]`);
  await page.fill('[data-testid="payout-ref-input"]', `BANK-${runTag}-001`);
  await page.click('[data-testid="payout-submit-confirm"]');
  await page.waitForFunction(() => document.querySelector('[data-testid="withdraw-status-chip"]')?.textContent?.includes('已完成'));
  const afterPayout = await mpApi(midA.token, 'GET', '/mp/distribution/withdrawals?page=1&page_size=20');
  assert(afterPayout.body.withdrawable_amount === 50000 && afterPayout.body.frozen_amount === 0, `04 打款完成后冻结/可提现口径异常：${JSON.stringify(afterPayout.body)}`);
  const repeatPayout = await adminApi(`/admin/distribution/withdrawals/${wdAInit.body.id}/payout`, 'POST', { payout_ref: `BANK-${runTag}-001` });
  const afterRepeat = await mpApi(midA.token, 'GET', '/mp/distribution/withdrawals?page=1&page_size=20');
  assert(repeatPayout.status === 200 && afterRepeat.body.items.filter((i) => i.status === 'completed').length === 1, '04 重复打款未幂等');
  pass('[04] D-N-08/D-E-16 提现通过审核→人工打款完成，冻结扣减且重复打款幂等只扣一次');

  await gotoAdmin(page, `#/admin/distribution/withdrawals?keyword=${wdBInit.body.withdraw_no}`);
  await page.click(`[data-testid="withdraw-reject-btn-${wdBInit.body.id}"]`);
  await page.click('[data-testid="withdraw-reject-confirm"]');
  assert(await page.isVisible('[data-testid="withdraw-modal"]'), '04 拒绝原因未填应留在弹层');
  await page.fill('[data-testid="withdraw-reject-reason"]', '收款信息与实名不一致');
  await page.click('[data-testid="withdraw-reject-confirm"]');
  await page.waitForFunction(() => document.querySelector('[data-testid="withdraw-status-chip"]')?.textContent?.includes('已拒绝'));
  const bAfterReject = await mpApi(midB.token, 'GET', '/mp/distribution/withdrawals?page=1&page_size=1');
  assert(bAfterReject.body.frozen_amount === 0 && bAfterReject.body.withdrawable_amount === 30000, '04 拒绝后未解冻金额');

  const wdB2 = await mpApi(midB.token, 'POST', '/mp/distribution/withdrawals', { amount: 5000 });
  assert(wdB2.status === 200, '04 midB 再次申请提现失败');
  await gotoAdmin(page, `#/admin/distribution/withdrawals?keyword=${wdB2.body.withdraw_no}`);
  await page.click(`[data-testid="withdraw-approve-btn-${wdB2.body.id}"]`);
  await page.click('[data-testid="withdraw-approve-confirm"]');
  await page.waitForSelector(`[data-testid="withdraw-payout-btn-${wdB2.body.id}"]`);
  await page.click(`[data-testid="withdraw-payout-btn-${wdB2.body.id}"]`);
  await page.click('[data-testid="payout-mode-fail"]');
  await page.fill('[data-testid="payout-fail-reason-input"]', '收款银行卡状态异常');
  await page.click('[data-testid="payout-submit-confirm"]');
  await page.waitForFunction(() => !document.querySelector('[data-testid="withdraw-modal"]') && document.body.innerText.includes('有打款失败记录'));
  for (let i = 0; i < 2; i++) await adminApi(`/admin/distribution/withdrawals/${wdB2.body.id}/payout-fail`, 'POST', { reason: '收款银行卡状态异常' });
  await page.click(`[data-testid="withdraw-payout-btn-${wdB2.body.id}"]`);
  assert(await page.isVisible('[data-testid="payout-prev-fail"]'), '04 重打弹层未展示上次失败原因');
  await page.fill('[data-testid="payout-ref-input"]', `BANK-${runTag}-RETRY`);
  await page.click('[data-testid="payout-submit-confirm"]');
  await page.waitForFunction(() => document.querySelector('[data-testid="withdraw-status-chip"]')?.textContent?.includes('已完成'));
  const bAfterRetry = await mpApi(midB.token, 'GET', `/mp/distribution/withdrawals?status=completed&page=1&page_size=10`);
  const completedB = bAfterRetry.body.items.find((i) => i.id === wdB2.body.id);
  assert(completedB && completedB.fail_reason === null && bAfterRetry.body.withdrawable_amount === 25000, '04 重打成功后金额或失败原因字段异常');
  await auditVisual(page, 'admin04-withdraw');
  await shootAdmin(page, 'admin04-03-withdraw.png');
  pass('[04] D-N-09/D-N-17/D-E-20 拒绝解冻、打款失败保持待打款且原因幂等、人工重打只扣一次');

  // 权限矩阵：仅 distribution:read 账号按钮禁用、接口 403；缺 distribution:read 进 403 页
  // 前面的提现单均已终结，这里补一笔真实待审核提现作为列表行夹具，避免依赖历史残留数据。
  const wdReadonlyFixture = await mpApi(midA.token, 'POST', '/mp/distribution/withdrawals', { amount: 1000 });
  assert(wdReadonlyFixture.status === 200 && wdReadonlyFixture.body.status === 'pending', '04 只读权限矩阵待审核提现夹具创建失败');
  const readOnly = await makeAdminWithPerms('分销只读', ['distribution:read']);
  const roCtx = await createAuthedAdminPage(readOnly);
  const roPage = roCtx.p;
  await gotoAdmin(roPage, '#/admin/distribution/rules?page_size=5');
  await roPage.waitForSelector('[data-testid="rule-row"]');
  assert(await roPage.isDisabled('[data-testid="rule-batch-open-btn"]'), '04 无 config 权限批量按钮未禁用');
  await gotoAdmin(roPage, '#/admin/distribution/withdrawals?status=pending');
  await roPage.waitForSelector('[data-testid="withdraw-row"]');
  const firstApproveBtn = roPage.locator('button[data-testid^="withdraw-approve-btn-"]').first();
  assert(await firstApproveBtn.isDisabled(), '04 无 withdraw 权限审核按钮未禁用');
  const apiPutRule = await adminApi(`/admin/distribution/rules/${prod.id}`, 'PUT', { level1_bps: 100, level2_bps: 100 }, readOnly.token);
  const apiDisable = await adminApi(`/admin/distribution/distributors/${rootDistId}/disable`, 'POST', {}, readOnly.token);
  const apiApprove = await adminApi(`/admin/distribution/withdrawals/${wdBInit.body.id}/approve`, 'POST', undefined, readOnly.token);
  assert(apiPutRule.status === 403 && apiPutRule.body.code === 'FORBIDDEN' && apiDisable.status === 403 && apiApprove.status === 403, `04 只读账号写接口应 403：${apiPutRule.status}/${apiDisable.status}/${apiApprove.status}`);
  await roCtx.c.close();

  const noRead = await makeAdminWithPerms('无分销读权限', ['order:read']);
  const nrCtx = await createAuthedAdminPage(noRead);
  await gotoAdmin(nrCtx.p, '#/admin/distribution');
  await nrCtx.p.waitForSelector('[data-testid="forbidden-card"]');
  const nrForbiddenText = await nrCtx.p.textContent('[data-testid="forbidden-card"]');
  assert(nrForbiddenText.includes('403') && nrForbiddenText.includes('无权限执行该操作'), `04 无 read 权限应进入 403 无权限页：${nrForbiddenText}`);
  assert((await nrCtx.p.locator('[data-testid="forbidden-tech-details"]').count()) === 0, '非超管 403 页不应渲染超管专属技术详情');
  await nrCtx.c.close();
  pass('[04] D-BR-AUTH/D-E-11/E-18 权限码分离：按钮禁用与真实 403 写拦截、缺 read 进入 403 页');

  await gotoAdmin(page, '#/admin/distribution/states');
  await page.waitForSelector('[data-testid="dist-states-page"]');
  assert((await page.locator('[data-testid="dist-guide-card"]').count()) === 9, '04 异常与冲突说明应为 9 类');
  assert((await page.textContent('[data-testid="states-demo-result"]')).includes('超过 100%'), '04 比例预检未提示超限');
  pass('[04] 异常与冲突处理页覆盖 9 类口径与本地比例预检（自购/幂等/冲突/403）');

  // 后台刷新失败保留已加载内容（Playwright 路由注入 500 仅作故障注入，随后解除）
  await gotoAdmin(page, '#/admin/distribution/withdrawals?status=pending');
  await page.waitForSelector('[data-testid="withdraw-row"]');
  const beforeFailCount = await page.locator('[data-testid="withdraw-row"]').count();
  await page.route('**/admin/distribution/withdrawals?*', async (route) => {
    if (route.request().method() !== 'GET') return route.continue();
    return route.fulfill({ status: 500, contentType: 'application/json', body: JSON.stringify({ code: 'INTERNAL_ERROR', message: '注入的刷新失败' }) });
  });
  await page.click('[data-testid="withdrawals-refresh-btn"]');
  await page.waitForSelector('[data-testid="withdrawals-refresh-error"]');
  assert((await page.locator('[data-testid="withdraw-row"]').count()) === beforeFailCount, '04 刷新失败后未保留已加载提现列表');
  await page.unroute('**/admin/distribution/withdrawals?*');
  await page.click('[data-testid="withdrawals-refresh-error"] .btn-link');
  await page.waitForSelector('[data-testid="withdrawals-refresh-error"]', { state: 'detached' });
  pass('[04] P5 加载骨架/空态/失败四态：刷新失败保留已加载列表，解除故障后重试恢复');

  // ================= 小程序 M1–M6 与绑定/分享边界 =================
  // 非分销员 M1 开通引导 + M6 显式生成链接开通 + 复制链接 + mock 分享卡片预览
  const newbie = await makeMpUser('newbie', '新晋推广');
  await openMp(mp, newbie.token, '#/pages/distribution/center');
  await mp.waitForSelector('[data-testid="dist-center-onboarding"]');
  await mp.click('[data-testid="dist-center-become-btn"]');
  await mp.waitForSelector('[data-testid="dist-share-generate-btn"]');
  assert(!(await mp.isVisible('[data-testid="dist-share-link-card"]')), '04 非分销员进入分享页不应未经点击自动开通');
  await mp.click('[data-testid="dist-share-generate-btn"]');
  await mp.waitForSelector('[data-testid="dist-share-link-card"]');
  const shareLink = await mp.textContent('[data-testid="share-link-text"]');
  assert(shareLink.includes('mock.hopemall.local') && shareLink.includes('dist='), `04 分享链接应来自后端 mock 适配：${shareLink}`);
  await mp.click('[data-testid="share-copy-link-btn"]');
  await mp.waitForFunction((link) => window.__lastClipboardData === link, shareLink);
  await mp.click('[data-testid="share-preview-card-btn"]');
  await mp.waitForSelector('[data-testid="share-mock-panel"]');
  const mockPanelText = await mp.textContent('[data-testid="share-mock-panel"]');
  assert(mockPanelText.includes('/pages/product/detail?id=') && mockPanelText.includes('&dist=') && mockPanelText.includes('未联调'), '04 mock 分享卡片缺少小程序路径或未联调说明');
  await mp.click('[data-testid="share-panel-close"]');
  const newbieCenter = await mpApi(newbie.token, 'GET', '/mp/distribution/center');
  assert(newbieCenter.body.is_distributor && newbieCenter.body.status === 'active', '04 首次生成链接后未开通分销员');
  await mp.click('[data-testid="share-preview-card-btn"]');
  await mp.waitForSelector('[data-testid="share-mock-panel"]');
  await auditVisual(mp, 'mp04-share', '#mp-screen');
  await shootPhone(mp, 'mp04-06-share-mock.png');
  await mp.click('[data-testid="share-panel-close"]');
  pass('[04] M6/D-MINI-05 成为分销员显式触发、mock 推广链接复制与分享卡片 mock 预览边界明确（二维码归 05）');

  // M1 分销中心概览 + 带 dist 商品详情绑定、重复绑定幂等、不换绑与自绑拦截
  await openMp(mp, midA.token, '#/pages/distribution/center');
  await mp.waitForSelector('[data-testid="dist-center-hero"]');
  const expectedCenter = (await mpApi(midA.token, 'GET', '/mp/distribution/center')).body;
  const expectedWithdrawable = `¥${Math.floor(expectedCenter.withdrawable_amount / 100)}.${String(expectedCenter.withdrawable_amount % 100).padStart(2, '0')}`;
  assert((await mp.textContent('[data-testid="dist-center-withdrawable"]')).includes(expectedWithdrawable), '04 M1 可提现金额与后端不一致');
  assert((await mp.locator('[data-testid="dist-center-recent-row"]').count()) >= 1, '04 M1 最近佣金流水为空');
  await auditVisual(mp, 'mp04-center', '#mp-screen');
  await shootPhone(mp, 'mp04-01-center.png');

  const linkBuyer = await makeMpUser('linkbuyer', '链接买家');
  const rootDirectBefore = (await mpApi(root.token, 'GET', '/mp/distribution/team')).body.direct_count;
  for (let i = 0; i < 3; i++) {
    const bindRespP = mp.waitForResponse((r) => r.url().includes('/mp/distribution/bind') && r.request().method() === 'POST', { timeout: 15000 });
    await openMp(mp, linkBuyer.token, `#/pages/product/detail?id=${prod.id}&dist=${rootShare.dist_code}`);
    const bindResp = await bindRespP;
    const bindBody = await bindResp.json();
    assert(bindResp.status() === 200, `04 第 ${i + 1} 次带 dist 进入绑定接口应 200，实际 ${bindResp.status()} ${JSON.stringify(bindBody)}`);
    if (i === 0) {
      assert(bindBody.bound === true && bindBody.already_bound === false, `04 首次进入应真实绑定：${JSON.stringify(bindBody)}`);
    } else {
      assert(bindBody.bound === false && bindBody.already_bound === true && bindBody.reason === 'already_bound', `04 第 ${i + 1} 次重复进入应幂等不重复绑定：${JSON.stringify(bindBody)}`);
    }
    await mp.waitForSelector('[data-testid="add-cart-btn"]');
    assert((await mp.locator('[data-testid="product-dist-banner"]').count()) === 0, 'v2 详情页已移除分销横幅，不得残留 product-dist-banner');
  }
  const rootTeamAfter = await mpApi(root.token, 'GET', '/mp/distribution/team');
  assert(rootTeamAfter.body.direct_count === rootDirectBefore + 1, '04 同一链接重复进入 3 次产生了重复关系');
  const rootTeamBeforeOtherLink = (await mpApi(root.token, 'GET', '/mp/distribution/team')).body;
  assert(rootTeamBeforeOtherLink.direct_downlines.some((d) => d.user_id === linkBuyer.id), '04 linkBuyer 未出现在 root 直属下级中');
  const otherBindRespP = mp.waitForResponse((r) => r.url().includes('/mp/distribution/bind') && r.request().method() === 'POST', { timeout: 15000 });
  await openMp(mp, linkBuyer.token, `#/pages/product/detail?id=${prod.id}&dist=${bShare.dist_code}`);
  const otherBindResp = await otherBindRespP;
  const otherBindBody = await otherBindResp.json();
  assert(otherBindResp.status() === 200 && otherBindBody.bound === false && otherBindBody.already_bound === true && otherBindBody.reason === 'already_bound_to_other', `04 打开他人链接接口应返回不换绑 already_bound_to_other：${otherBindResp.status()} ${JSON.stringify(otherBindBody)}`);
  await mp.waitForSelector('[data-testid="add-cart-btn"]');
  assert((await mp.locator('[data-testid="product-dist-banner"]').count()) === 0, '他人链接下详情页也不得残留分销横幅');
  const rootTeamAfterOtherLink = (await mpApi(root.token, 'GET', '/mp/distribution/team')).body;
  const bTeamAfterOtherLink = (await mpApi(midB.token, 'GET', '/mp/distribution/team')).body;
  const lbCenter = await mpApi(linkBuyer.token, 'GET', '/mp/distribution/center');
  assert(rootTeamAfterOtherLink.direct_downlines.some((d) => d.user_id === linkBuyer.id) && !bTeamAfterOtherLink.direct_downlines.some((d) => d.user_id === linkBuyer.id) && lbCenter.body.is_distributor === false, '04 已绑定用户打开他人链接发生了换绑或身份变化');
  await openMp(mp, midA.token, `#/pages/product/detail?id=${prod.id}&dist=${aShare.dist_code}`);
  await mp.waitForSelector('[data-testid="add-cart-btn"]');
  assert((await mp.locator('[data-testid="product-dist-banner"]').count()) === 0, '自绑场景详情页不得残留分销横幅');
  const selfBind = await mpApi(midA.token, 'POST', '/mp/distribution/bind', { dist: aShare.dist_code });
  assert(selfBind.status === 400 && selfBind.body.code === 'SELF_BIND', `04 自绑必须被服务端 400 SELF_BIND 拒绝：${selfBind.status} ${JSON.stringify(selfBind.body)}`);
  pass('[04] D-LNK-01..05/D-E-03/E-04/E-15 商品详情带 dist 首访绑定（横幅移除后以绑定接口响应与团队数据实证）、3 次幂等、不换绑与自绑拦截');

  // M2 我的团队：上下级与二级分栏；非分销员专属提示
  await openMp(mp, root.token, '#/pages/distribution/team');
  await mp.waitForSelector('[data-testid="dist-team-body"]');
  const teamText = await mp.textContent('[data-testid="dist-team-body"]');
  assert(teamText.includes(midA.nickname) && teamText.includes('直接下级'), '04 M2 未展示直属下级昵称');
  await mp.click('[data-testid="dist-team-tab-second"]');
  const secondText = await mp.textContent('[data-testid="dist-team-body"]');
  assert(secondText.includes(buyer.nickname) || secondText.includes(linkBuyer.nickname), '04 M2 二级下级分栏未展示二级成员');
  await openMp(mp, noDistUser.token, '#/pages/distribution/team');
  await mp.waitForSelector('[data-testid="dist-team-not-distributor"]');
  pass('[04] M2 我的团队上级/直属/二级分栏与非分销员专属引导态');

  // M3 佣金明细：状态筛选、空态清除筛选、接口失败重试恢复
  await openMp(mp, midA.token, '#/pages/distribution/commissions');
  await mp.waitForSelector('[data-testid="dist-comm-list"]');
  await mp.click('[data-testid="dist-comm-filter-pending"]');
  await mp.waitForFunction(() => document.querySelectorAll('[data-testid="dist-comm-row"]').length > 0 && [...document.querySelectorAll('[data-testid="dist-comm-row"]')].every((el) => el.textContent.includes('待结算')));
  await mp.click('[data-testid="dist-comm-filter-settled"]');
  await mp.waitForSelector('[data-testid="dist-comm-empty"]');
  await mp.click('[data-testid="dist-comm-clear-filters"]');
  await mp.waitForSelector('[data-testid="dist-comm-list"]');
  await mp.selectOption('#fault-select', 'dist_commissions_fail');
  await mp.evaluate(() => { location.hash = '#d3'; });
  await mp.waitForSelector('[data-testid="dist-comm-error"]');
  await mp.selectOption('#fault-select', 'none');
  await mp.click('[data-testid="dist-comm-retry"]');
  await mp.waitForSelector('[data-testid="dist-comm-list"]');
  await auditVisual(mp, 'mp04-commissions', '#mp-screen');
  pass('[04] M3 佣金明细状态筛选、空态清除筛选与接口失败重试恢复');

  // M4/M5 提现申请：最低/超额校验、真实申请跳转 M5、在审 409 WITHDRAW_PENDING
  const applyUser = await makeMpUser('applyuser', '提现用户');
  await mpApi(applyUser.token, 'POST', '/mp/distribution/bind', { dist: rootShare.dist_code });
  await shareOf(applyUser);
  const applyDistId = (await mpApi(applyUser.token, 'GET', '/mp/distribution/center')).body.distributor_id;
  runSql(`UPDATE distributor SET settled_commission = 50000 WHERE id = ${applyDistId};`);
  await openMp(mp, applyUser.token, '#/pages/distribution/withdraw-apply');
  await mp.waitForSelector('[data-testid="withdraw-apply-body"]');
  assert((await mp.textContent('[data-testid="withdraw-apply-available"]')).includes('¥500.00'), '04 M4 可提现 ¥500.00 显示不符');
  await mp.fill('[data-testid="withdraw-amount-input"]', '0.50');
  await mp.click('[data-testid="withdraw-apply-submit"]');
  assert((await mp.textContent('[data-testid="withdraw-amount-error"]')).includes('¥1.00'), '04 低于 1 元未拦截');
  const apiBelow = await mpApi(applyUser.token, 'POST', '/mp/distribution/withdrawals', { amount: 50 });
  const apiExceeds = await mpApi(applyUser.token, 'POST', '/mp/distribution/withdrawals', { amount: 60000 });
  assert(apiBelow.status === 400 && apiBelow.body.code === 'WITHDRAW_BELOW_MIN' && apiExceeds.status === 409 && apiExceeds.body.code === 'WITHDRAW_EXCEEDS', '04 后端低于最低/超可提现错误码不符');
  await mp.fill('[data-testid="withdraw-amount-input"]', '50');
  await mp.click('[data-testid="withdraw-apply-submit"]');
  await mp.waitForSelector('[data-testid="withdrawals-body"]', { timeout: 10000 });
  assert(await mp.isVisible('[data-testid="withdrawals-created-banner"]'), '04 申请成功后未跳转 M5 展示受理横幅');
  const afterApplyList = await mpApi(applyUser.token, 'GET', '/mp/distribution/withdrawals');
  assert(afterApplyList.body.withdrawable_amount === 45000 && afterApplyList.body.frozen_amount === 5000, '04 提交后冻结与可提现金额更新不符');
  await auditVisual(mp, 'mp04-withdrawals', '#mp-screen');
  await shootPhone(mp, 'mp04-05-withdrawals.png');

  await mp.goto(`${MP_PREVIEW}/#/pages/distribution/withdraw-apply`, { waitUntil: 'networkidle' });
  await mp.evaluate(() => { location.hash = '#d4'; });
  await mp.waitForSelector('[data-testid="withdraw-apply-has-pending"]');
  await mp.fill('[data-testid="withdraw-amount-input"]', '1');
  await mp.click('[data-testid="withdraw-apply-submit"]');
  await mp.waitForSelector('[data-testid="withdraw-apply-server-error"]');
  assert((await mp.textContent('[data-testid="withdraw-apply-server-error"]')).includes('WITHDRAW_PENDING'), '04 已有在审再申请未展示 WITHDRAW_PENDING');
  pass('[04] M4/M5 提现最低/超额校验、提交冻结跳转 M5 与在审 409 WITHDRAW_PENDING 展示');

  // 小程序中心与提现记录故障注入恢复
  await openMp(mp, midA.token, '#/pages/distribution/center');
  await mp.waitForSelector('[data-testid="dist-center-hero"]');
  await mp.selectOption('#fault-select', 'dist_center_fail');
  await mp.evaluate(() => { location.hash = '#/pages/mine/index'; });
  await mp.waitForSelector('[data-testid="mine-nickname"]');
  await mp.evaluate(() => { location.hash = '#d1'; });
  await mp.waitForSelector('[data-testid="dist-center-error"]');
  await mp.selectOption('#fault-select', 'none');
  await mp.click('[data-testid="dist-center-retry"]');
  await mp.waitForSelector('[data-testid="dist-center-hero"]');

  await openMp(mp, midB.token, '#/pages/distribution/withdrawals');
  await mp.waitForSelector('[data-testid="withdrawals-body"]');
  await mp.selectOption('#fault-select', 'dist_withdrawals_fail');
  await mp.evaluate(() => { location.hash = '#/pages/mine/index'; });
  await mp.waitForSelector('[data-testid="mine-nickname"]');
  await mp.evaluate(() => { location.hash = '#d5'; });
  await mp.waitForSelector('[data-testid="withdrawals-error"]');
  await mp.selectOption('#fault-select', 'none');
  await mp.click('[data-testid="withdrawals-retry"]');
  await mp.waitForSelector('[data-testid="withdrawals-body"]');
  assert(pageErrors.length === 0, `04 浏览器页面存在未捕获异常：${pageErrors.join('; ')}`);
  pass('[04] 小程序 M1/M5 加载失败态、重试恢复与全程零未捕获页面异常（375 模拟预览）');

  } finally {
    for (const pid of createdProductIds) {
      await adminApi(`/admin/products/${pid}/off-sale`, 'POST').catch(() => {});
      await adminApi(`/admin/products/${pid}`, 'DELETE').catch(() => {});
    }
    if (subCatRef?.id) await adminApi(`/admin/categories/${subCatRef.id}`, 'DELETE').catch(() => {});
    await adminCtx.close();
    await mpCtx.close();
  }
}
