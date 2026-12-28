/**
 * 支付结果页主动查单 e2e（真实 shop-api + 真实 PostgreSQL + 小程序 375 预览 + WECHAT_PAY_ADAPTER=mock）。
 * 覆盖六种查单路径：
 * 1) 成功（真实 mock 支付适配器回调入账 + 注入 PAYMENT_QUERY_SUCCESS 查单响应）；
 * 2) 未支付三次后转成功（可注入查单响应前 3 次 WECHAT_PAY_NOT_PAID，第 4 次触发真实 mock 回调后透传真实查单）；
 * 3) 超时（504 PAYMENT_QUERY_TIMEOUT）；
 * 4) 金额不符（400 PAYMENT_AMOUNT_MISMATCH → 人工核对，不显示成功、不提示重付）；
 * 5) 429（Retry-After: 60，倒计时期间重新查询按钮禁用）；
 * 6) 403（提示重新登录，不自动重试）。
 * 另验证：订单详情「我已支付，查询结果」入口、订单列表待支付刷新时单次静默查单（成功更新列表、失败静默）。
 * 说明：查单响应通过 Playwright page.route 注入（仅浏览器预览壳生效），mock 支付适配器不是真实微信支付；
 * 真实微信支付、微信开发者工具与真机均未覆盖。
 */
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';
import { postMockNotify } from './mock-wechat-notify.mjs';

const CORS_HEADERS = {
  'content-type': 'application/json',
  'access-control-allow-origin': '*',
  'access-control-expose-headers': 'Retry-After',
};

const PREFLIGHT_HEADERS = {
  'access-control-allow-origin': '*',
  'access-control-allow-methods': 'POST, OPTIONS',
  'access-control-allow-headers': 'authorization, content-type, accept',
  'access-control-max-age': '600',
};

export async function runPayQueryE2e(ctx) {
  const {
    browser,
    API,
    MP_PREVIEW,
    pass,
    assert,
    rawLogin,
    uniquePhone,
    auditVisual,
    shootPhone,
    ADMIN_PHONE,
    ADMIN_PASSWORD,
  } = ctx;

  const runTag = `${Date.now().toString(36)}${Math.floor(Math.random() * 900 + 100)}`;
  const nowSec = () => Math.floor(Date.now() / 1000);
  const nonce = () => `${Date.now().toString(36)}${Math.floor(Math.random() * 1e6)}`;
  let counter = 0;

  const superLogin = await rawLogin(ADMIN_PHONE, ADMIN_PASSWORD);
  assert(superLogin.status === 200 && superLogin.body.token, `支付查单 e2e 超管登录失败：${superLogin.status}`);
  const superToken = superLogin.body.token;

  async function adminApi(pathname, method = 'GET', body) {
    const res = await fetch(`${API}${pathname}`, {
      method,
      headers: { 'content-type': 'application/json', authorization: `Bearer ${superToken}` },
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
    const openid = `pq_${label}_${runTag}_${counter}`;
    const phone = uniquePhone('138');
    const r = await mpApi(null, 'POST', '/mp/auth/login', {
      code: `mock-login:${nowSec()}:${openid}:${nonce()}`,
      phone_code: `mock-phone:${nowSec()}:${phone}:${nonce()}`,
      agreed_terms: true,
      agreed_privacy: true,
    });
    assert(r.status === 200 && r.body.token, `支付查单 e2e 小程序模拟登录失败：${r.status} ${JSON.stringify(r.body)}`);
    return { id: r.body.user?.id, token: r.body.token, phone };
  }

  async function makeAddress(token) {
    const r = await mpApi(token, 'POST', '/mp/addresses', {
      receiver: '林小满', phone: '13800006621', province: '浙江省', city: '杭州市', district: '西湖区',
      detail: '文三路 90 号 3 幢 502', is_default: true,
    });
    assert(r.status === 200, `支付查单 e2e 创建地址失败：${r.status} ${JSON.stringify(r.body)}`);
    return r.body;
  }

  async function ensureLeafCategory() {
    const cats = (await adminApi('/admin/categories')).body.items || [];
    const existing = cats.find((c) => c.level === 2 && c.status === 1);
    if (existing) return existing;
    const image = { url: 'http://127.0.0.1:5173/seed/knit-1.png', width: 800, height: 800, size_bytes: 9002, mime: 'image/png' };
    let parent = cats.find((c) => c.level === 1 && c.status === 1);
    if (!parent) {
      const createdParent = await adminApi('/admin/categories', 'POST', { name: `查单测一级${runTag.slice(-4)}`, sort_no: 99, status: 1, image });
      assert(createdParent.status === 200 && createdParent.body.id, `支付查单 e2e 创建一级分类失败：${JSON.stringify(createdParent.body)}`);
      parent = createdParent.body;
    }
    const created = await adminApi('/admin/categories', 'POST', { parent_id: parent.id, name: `查单测二级${runTag.slice(-4)}`, sort_no: 99, status: 1, image });
    assert(created.status === 200 && created.body.id, `支付查单 e2e 创建二级分类失败：${JSON.stringify(created.body)}`);
    return created.body;
  }

  const category = await ensureLeafCategory();
  const prodRes = await adminApi('/admin/products', 'POST', {
    name: `支付查单联调T恤${runTag.slice(-6)}`,
    spu_code: `SPU-PQ-${Date.now().toString().slice(-8)}`,
    category_id: category.id,
    main_image: { url: 'http://127.0.0.1:5173/seed/knit-1.png', width: 800, height: 800, size_bytes: 9002, mime: 'image/png' },
    images: [],
    detail_html: '<p>支付结果页主动查单 e2e 专用商品</p>',
    spec_groups: [{ name: '颜色', values: ['曜石黑'] }],
    skus: [{ code: `PQA-${runTag.slice(-7)}`, price_cents: 9900, initial_stock: 50, spec_values: ['曜石黑'] }],
  });
  assert(prodRes.status === 200 && prodRes.body.id, `支付查单 e2e 创建专用商品失败：${JSON.stringify(prodRes.body)}`);
  const productId = prodRes.body.id;
  const pub = await adminApi(`/admin/products/${productId}/publish`, 'POST');
  assert(pub.status === 200 && pub.body.status === 'on_sale', `支付查单 e2e 上架专用商品失败：${JSON.stringify(pub.body)}`);
  const mpProd = await fetch(`${API}/mp/products/${productId}`).then((r) => r.json());
  const sku = mpProd.skus?.[0];
  assert(sku && sku.id, '支付查单 e2e 未读取到专用商品 SKU');

  const user = await makeMpUser('main');
  const address = await makeAddress(user.token);

  async function createOrder(label) {
    const r = await mpApi(user.token, 'POST', '/mp/orders', {
      sku_id: sku.id, qty: 1, address_id: address.id, nonce: `pq_${label}_${nonce()}_${counter++}`,
    });
    assert(r.status === 200 && r.body.id, `支付查单 e2e 创建订单失败（${label}）：${r.status} ${JSON.stringify(r.body)}`);
    return r.body;
  }

  const mpCtx = await browser.newContext({ viewport: { width: 900, height: 1050 } });
  const mp = await mpCtx.newPage();
  const pageErrors = [];
  mp.on('pageerror', (e) => pageErrors.push(`mp-payquery: ${e}`));
  const observedQueryUrls = [];
  mp.on('request', (req) => {
    if (req.method() === 'POST' && /\/mp\/orders\/[^/]+\/query-payment$/.test(req.url())) observedQueryUrls.push(req.url());
  });

  async function openMp(token, hash) {
    await mp.goto(`${MP_PREVIEW}/#/pages/login/index`, { waitUntil: 'domcontentloaded' });
    await mp.evaluate((t) => { window.localStorage.setItem('hope.mp.token', t); }, token);
    await mp.goto('about:blank');
    const norm = hash.startsWith('#') ? hash : `#/${hash.replace(/^#/, '')}`;
    await mp.goto(`${MP_PREVIEW}/${norm}`, { waitUntil: 'networkidle' });
  }

  function fulfillJson(route, status, body, extraHeaders = {}) {
    return route.fulfill({ status, headers: { ...CORS_HEADERS, ...extraHeaders }, body: JSON.stringify(body) });
  }

  async function installQueryRoute(handler) {
    const pattern = '**/mp/orders/*/query-payment';
    const routeHandler = async (route) => {
      const req = route.request();
      if (req.method() === 'OPTIONS') {
        return route.fulfill({ status: 204, headers: PREFLIGHT_HEADERS, body: '' });
      }
      return handler(route, req);
    };
    await mp.route(pattern, routeHandler);
    return async () => {
      await mp.unroute(pattern, routeHandler).catch(() => {});
    };
  }

  async function assertNoFalseSuccess(label) {
    const title = (await mp.textContent('[data-testid="pay-result-title"]')).trim();
    const bodyText = await mp.innerText('#mp-screen');
    assert(title !== '支付成功' && !bodyText.includes('支付成功'), `${label} 不得出现「支付成功」误报，实际标题：${title}`);
  }

  try {
    // ============ 1. 成功：mock 支付适配器（真实回调入账）+ 注入 PAYMENT_QUERY_SUCCESS → 支付成功 ============
    const order1 = await createOrder('success');
    let successCalls = 0;
    const dispose1 = await installQueryRoute(async (route) => {
      successCalls += 1;
      return fulfillJson(route, 200, {
        code: 'PAYMENT_QUERY_SUCCESS', result: 'success', message: '查单确认支付成功',
        paid: true, order_id: order1.id, order_no: order1.order_no, order_status: 'paid',
        pay_amount: order1.pay_amount, transaction_id: `4200000${order1.id}`, trade_state: 'SUCCESS',
      });
    });
    await openMp(user.token, `#/pages/order/detail?id=${order1.id}`);
    await mp.waitForSelector('[data-testid="mp-detail-pay-btn"]');
    assert((await mp.locator('[data-testid="mp-detail-query-paid-btn"]').count()) === 1, '待支付订单详情应展示「我已支付，查询结果」入口');
    await mp.selectOption('#mock-pay-mode', 'success');
    observedQueryUrls.length = 0;
    await mp.click('[data-testid="mp-detail-pay-btn"]');
    await mp.waitForSelector('[data-testid="pay-result-content"][data-result="success"]', { timeout: 25000 });
    assert(successCalls === 1, `支付成功后应调用 1 次查单接口，实际 ${successCalls} 次`);
    assert((await mp.textContent('[data-testid="pay-result-title"]')).trim() === '支付成功', '主动查单确认已支付后应展示「支付成功」');
    assert((await mp.textContent('[data-testid="pay-result-order-status"]')).trim() === '待发货', '支付成功后订单状态应为待发货');
    assert(observedQueryUrls.length >= 1, `wx.requestPayment 成功后必须先调用 /query-payment，实际 ${observedQueryUrls.length} 次`);
    const order1After = (await mpApi(user.token, 'GET', `/mp/orders/${order1.id}`)).body;
    assert(order1After.status === 'paid' && order1After.payment, `mock 支付回调后订单应真实转为 paid，实际 ${order1After.status}`);
    await dispose1();
    await auditVisual(mp, 'mp-payquery-success', '#mp-screen');
    await shootPhone(mp, 'payquery-success.png');
    pass('[PAYQ] 1 支付成功：mock 支付适配器真实回调入账，wx.requestPayment 成功后先调用 /query-payment（注入 PAYMENT_QUERY_SUCCESS），确认后才展示支付成功并提供查看订单入口');

    // ============ 2. 未支付三次后转成功（自动重试 2s/3s/5s） ============
    const order2 = await createOrder('notpaid');
    let notPaidCalls = 0;
    let notified = false;
    const dispose2 = await installQueryRoute(async (route) => {
      notPaidCalls += 1;
      if (notPaidCalls <= 3) {
        return fulfillJson(route, 200, {
          code: 'WECHAT_PAY_NOT_PAID', result: 'not_paid', message: '微信支付侧尚未支付成功，未改单',
          paid: false, order_id: order2.id, order_no: order2.order_no, order_status: 'pending_pay',
          pay_amount: order2.pay_amount, transaction_id: null, trade_state: 'NOTPAY',
        });
      }
      if (!notified) {
        notified = true;
        const n = await postMockNotify(API, { outTradeNo: order2.order_no, amountCents: order2.pay_amount });
        assert(n.status === 200, `未支付转成功模拟回调失败：${n.status} ${JSON.stringify(n.body)}`);
      }
      return route.continue();
    });
    await openMp(user.token, `#/pages/order/detail?id=${order2.id}`);
    await mp.waitForSelector('[data-testid="mp-detail-query-paid-btn"]');
    await mp.click('[data-testid="mp-detail-query-paid-btn"]');
    await mp.waitForSelector('[data-testid="pay-result-content"][data-query-state="not_paid"]', { timeout: 10000 });
    assert((await mp.textContent('[data-testid="pay-result-title"]')).trim() === '微信侧尚未确认', '未支付响应应显示「微信侧尚未确认」');
    await assertNoFalseSuccess('未支付重试中');
    assert((await mp.locator('[data-testid="pay-result-pay-again"]').count()) === 0, '未支付确认中不得提示重新支付');
    assert((await mp.locator('[data-testid="pay-result-query-btn"]').count()) === 0, '自动重试期间不应同时展示手动重新查询按钮');
    await mp.waitForSelector('[data-testid="pay-result-content"][data-result="success"]', { timeout: 25000 });
    assert((await mp.textContent('[data-testid="pay-result-title"]')).trim() === '支付成功', '第 4 次查单转成功后应展示支付成功');
    assert(notPaidCalls === 4, `应为初始 1 次 + 自动重试 3 次共 4 次查单，实际 ${notPaidCalls} 次`);
    await dispose2();
    pass('[PAYQ] 2 未支付三次后转成功：详情「我已支付，查询结果」进入结果页，2s/3s/5s 自动重试 3 次，第 4 次确认成功前不出现支付成功误报');

    // ============ 3. 超时 504 ============
    const order3 = await createOrder('timeout');
    let timeoutCalls = 0;
    const dispose3 = await installQueryRoute(async (route) => {
      timeoutCalls += 1;
      return fulfillJson(route, 504, {
        code: 'PAYMENT_QUERY_TIMEOUT', result: 'timeout', message: '查询微信支付结果超时，请稍后重试', paid: false,
      });
    });
    await openMp(user.token, `#/pages/order/detail?id=${order3.id}`);
    await mp.waitForSelector('[data-testid="mp-detail-query-paid-btn"]');
    await mp.click('[data-testid="mp-detail-query-paid-btn"]');
    await mp.waitForSelector('[data-testid="pay-result-content"][data-query-state="timeout"]', { timeout: 10000 });
    await assertNoFalseSuccess('超时');
    assert((await mp.textContent('[data-testid="pay-result-subtitle"]')).includes('网络较慢'), '超时应提示网络较慢可重试');
    const timeoutRetryBtn = mp.locator('[data-testid="pay-result-query-btn"]');
    assert((await timeoutRetryBtn.count()) === 1 && !(await timeoutRetryBtn.isDisabled()), '超时态应提供可点击的重新查询按钮');
    assert((await mp.locator('[data-testid="pay-result-pay-again"]').count()) === 0, '结果未知时不得提示重新支付');
    await mp.waitForTimeout(500);
    assert(timeoutCalls === 1, `超时不应自动重试，实际查单 ${timeoutCalls} 次`);
    await dispose3();
    pass('[PAYQ] 3 超时：504 PAYMENT_QUERY_TIMEOUT 显示网络慢/可重试，不自动重试、不提示重付、不出现支付成功');

    // ============ 4. 金额不符 400 → 人工核对 ============
    const order4 = await createOrder('mismatch');
    let mismatchCalls = 0;
    const dispose4 = await installQueryRoute(async (route) => {
      mismatchCalls += 1;
      return fulfillJson(route, 400, {
        code: 'PAYMENT_AMOUNT_MISMATCH', result: 'amount_mismatch', message: '查单金额与订单金额不一致', paid: false,
      });
    });
    await openMp(user.token, `#/pages/order/pay-result?id=${order4.id}&state=query`);
    await mp.waitForSelector('[data-testid="pay-result-content"][data-query-state="manual_review"]', { timeout: 10000 });
    assert((await mp.textContent('[data-testid="pay-result-title"]')).trim() === '支付结果需人工核对', '金额不符应显示「支付结果需人工核对」');
    await assertNoFalseSuccess('金额不符');
    const mismatchText = await mp.innerText('#mp-screen');
    assert(mismatchText.includes('联系客服') && mismatchText.includes('请勿重复支付'), '金额不符应提示联系客服且不要提示重付');
    assert((await mp.locator('[data-testid="pay-result-service-btn"]').count()) === 1, '人工核对态应展示联系客服按钮');
    assert((await mp.locator('[data-testid="pay-result-pay-again"]').count()) === 0, '人工核对态不得提示重新支付');
    assert((await mp.locator('[data-testid="pay-result-query-btn"]').count()) === 0, '人工核对态不得提供自动重试');
    await mp.waitForTimeout(500);
    assert(mismatchCalls === 1, `金额不符不应自动重试，实际查单 ${mismatchCalls} 次`);
    await dispose4();
    pass('[PAYQ] 4 金额不符：400 PAYMENT_AMOUNT_MISMATCH 显示「支付结果需人工核对」并引导联系客服，不显示成功也不提示重付');

    // ============ 5. 429 + Retry-After 倒计时禁用 ============
    const order5 = await createOrder('ratelimit');
    let rateCalls = 0;
    const dispose5 = await installQueryRoute(async (route) => {
      rateCalls += 1;
      return fulfillJson(route, 429, {
        code: 'PAYMENT_QUERY_RATE_LIMITED', message: '查询支付状态过于频繁，请稍后重试',
      }, { 'Retry-After': '60' });
    });
    await openMp(user.token, `#/pages/order/pay-result?id=${order5.id}&state=query`);
    await mp.waitForSelector('[data-testid="pay-result-content"][data-query-state="rate_limited"]', { timeout: 10000 });
    await assertNoFalseSuccess('429 限流');
    const rateBtn = mp.locator('[data-testid="pay-result-query-btn"]');
    assert((await rateBtn.count()) === 1, '429 态应展示重新查询按钮');
    assert(await rateBtn.isDisabled(), '429 倒计时期间重新查询按钮必须禁用');
    const rateText1 = await mp.textContent('[data-testid="pay-result-subtitle"]');
    const sec1 = Number((rateText1.match(/(\d+)\s*秒/) || [])[1] || 0);
    assert(sec1 >= 55 && sec1 <= 60, `429 倒计时应从 Retry-After=60 开始，实际文案：${rateText1}`);
    assert((await rateText1).includes('暂不可重新查询'), '429 应提示倒计时期间不可重新查询');
    await mp.waitForTimeout(1400);
    const rateText2 = await mp.textContent('[data-testid="pay-result-subtitle"]');
    const sec2 = Number((rateText2.match(/(\d+)\s*秒/) || [])[1] || 0);
    assert(sec2 < sec1, `429 倒计时必须逐秒递减，第一次 ${sec1}，1.4s 后 ${sec2}`);
    assert(await rateBtn.isDisabled(), '429 倒计时未结束前重新查询按钮必须保持禁用');
    assert(rateCalls === 1, `429 倒计时期间不得自动重试，实际查单 ${rateCalls} 次`);
    await auditVisual(mp, 'mp-payquery-429', '#mp-screen');
    await shootPhone(mp, 'payquery-429.png');
    await dispose5();
    pass('[PAYQ] 5 429 限流：显示 Retry-After=60 剩余秒数并逐秒递减，倒计时期间重新查询按钮禁用且不自动重试');

    // ============ 6. 403 → 提示重新登录，不自动重试 ============
    const order6 = await createOrder('forbidden');
    let forbiddenCalls = 0;
    const dispose6 = await installQueryRoute(async (route) => {
      forbiddenCalls += 1;
      return fulfillJson(route, 403, { code: 'FORBIDDEN', message: '无权操作该订单' });
    });
    await openMp(user.token, `#/pages/order/pay-result?id=${order6.id}&state=query`);
    await mp.waitForSelector('[data-testid="pay-result-content"][data-query-state="auth_required"]', { timeout: 10000 });
    assert((await mp.textContent('[data-testid="pay-result-title"]')).trim() === '请重新登录', '403 应提示「请重新登录」');
    await assertNoFalseSuccess('403');
    assert((await mp.locator('[data-testid="pay-result-login-btn"]').count()) === 1, '403 应展示去登录按钮');
    assert((await mp.locator('[data-testid="pay-result-query-btn"]').count()) === 0, '凭证失效态不得提供重新查询');
    assert((await mp.locator('[data-testid="pay-result-pay-again"]').count()) === 0, '凭证失效态不得提示重新支付');
    await mp.waitForTimeout(1500);
    assert(forbiddenCalls === 1, `403 不得自动重试，1.5s 后查单次数仍应为 1，实际 ${forbiddenCalls}`);
    await dispose6();
    pass('[PAYQ] 6 403：提示重新登录并提供去登录入口，不自动重试、不出现支付成功');

    // ============ 7. 订单列表待支付刷新：单次静默查单（成功更新、失败静默） ============
    const order7 = await createOrder('listpaid');
    const order8 = await createOrder('listfail');
    let listCalls7 = 0;
    let listCalls8 = 0;
    let listNotified7 = false;
    const dispose7 = await installQueryRoute(async (route, req) => {
      const url = req.url();
      if (url.includes(`/mp/orders/${order7.id}/query-payment`)) {
        listCalls7 += 1;
        if (!listNotified7) {
          listNotified7 = true;
          const n = await postMockNotify(API, { outTradeNo: order7.order_no, amountCents: order7.pay_amount });
          assert(n.status === 200, `列表查单转已支付模拟回调失败：${n.status}`);
        }
        return route.continue();
      }
      if (url.includes(`/mp/orders/${order8.id}/query-payment`)) {
        listCalls8 += 1;
        return fulfillJson(route, 503, { code: 'PAYMENT_UPSTREAM_ERROR', message: '微信上游异常' });
      }
      return route.continue();
    });
    await openMp(user.token, '#/pages/order/list');
    await mp.waitForSelector(`[data-testid="mp-order-card"][data-order-id="${order7.id}"]`, { timeout: 10000 });
    await mp.waitForFunction((id) => {
      const card = document.querySelector(`[data-testid="mp-order-card"][data-order-id="${id}"]`);
      return card && card.textContent.includes('待发货');
    }, order7.id, { timeout: 15000 });
    assert(listCalls7 === 1, `订单列表刷新应对待支付订单单次主动查单，实际 ${listCalls7} 次`);
    await mp.waitForTimeout(600);
    // order8 仍待支付：首次列表加载查 1 次；order7 确认已支付后列表自动刷新会再查 1 次，但不得循环重试
    const listCalls8Snapshot = listCalls8;
    assert(listCalls8Snapshot >= 1 && listCalls8Snapshot <= 2, `列表查单失败应每次刷新仅单次静默查询，实际 ${listCalls8Snapshot} 次`);
    await mp.waitForTimeout(800);
    assert(listCalls8 === listCalls8Snapshot, `列表查单失败不得循环重试，${listCalls8Snapshot} 次后变为 ${listCalls8} 次`);
    const card8Text = await mp.textContent(`[data-testid="mp-order-card"][data-order-id="${order8.id}"]`);
    assert(card8Text.includes('待支付'), '列表查单失败时应保持原待支付状态');
    assert((await mp.locator('[data-testid="order-list-error"]').count()) === 0, '列表查单失败必须静默，不得弹出整页错误');
    assert((await mp.locator('[data-testid="order-list-refresh-error"]').count()) === 0, '列表查单失败不得影响列表展示');
    await dispose7();
    pass('[PAYQ] 7 订单列表：待支付订单刷新时单次主动查单，确认已支付自动刷新列表状态，失败静默不重试不打断列表');

    assert(pageErrors.length === 0, `支付查单页面出现未捕获 JS 异常：${pageErrors.join(' | ')}`);
  } finally {
    try {
      await mp.unrouteAll({ behavior: 'ignoreErrors' });
    } catch { /* ignore */ }
    await adminApi(`/admin/products/${productId}/off-sale`, 'POST').catch(() => {});
    await adminApi(`/admin/products/${productId}`, 'DELETE').catch(() => {});
    await mpCtx.close().catch(() => {});
  }
}

// ---------- 独立运行入口（node e2e/payquery-verify.mjs） ----------
async function runStandalone() {
  const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
  const SHOTS = path.join(ROOT, 'artifacts/screenshots');
  fs.mkdirSync(SHOTS, { recursive: true });
  const API = process.env.API_BASE_URL || 'http://127.0.0.1:8080';
  const MP_PREVIEW = process.env.MP_PREVIEW_URL || 'http://127.0.0.1:5174';
  const CHROME_BIN = process.env.CHROME_BIN || '/opt/google/chrome/chrome';
  const ADMIN_PHONE = process.env.E2E_ADMIN_PHONE || '13800000001';
  const ADMIN_PASSWORD = process.env.E2E_ADMIN_PASSWORD || 'AdminPass1';
  const results = [];
  const fontViolations = [];

  function pass(name, detail = '') {
    results.push({ name, ok: true, detail });
    console.log(`PASS  ${name}${detail ? ` — ${detail}` : ''}`);
  }

  function assert(cond, msg) {
    if (!cond) throw new Error(`断言失败: ${msg}`);
  }

  async function rawLogin(phone, password) {
    const res = await fetch(`${API}/admin/auth/login`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ phone, password }),
    });
    return { status: res.status, body: await res.json().catch(() => ({})) };
  }

  function uniquePhone(prefix = '139') {
    const n = 10_000_000 + Math.floor(Math.random() * 89_999_999);
    return `${prefix}${n}`;
  }

  async function auditVisual(page, label, rootSelector = 'body') {
    const report = await page.evaluate(({ sel, allowed }) => {
      const allowedSet = new Set(allowed);
      const badFonts = [];
      const root = document.querySelector(sel) || document;
      const els = [...root.querySelectorAll('*')];
      const fontSet = new Set();
      for (const el of els) {
        const tag = el.tagName.toLowerCase();
        if (['svg', 'path', 'script', 'style', 'meta', 'link'].includes(tag)) continue;
        const cs = getComputedStyle(el);
        if (cs.display === 'none' || cs.visibility === 'hidden') continue;
        const rect = el.getBoundingClientRect();
        if (rect.width === 0 || rect.height === 0) continue;
        fontSet.add(cs.fontSize);
        if (!allowedSet.has(cs.fontSize)) {
          const directText = [...el.childNodes].filter((n) => n.nodeType === 3).map((n) => n.textContent.trim()).join('');
          badFonts.push({ tag, cls: String(el.className).slice(0, 50), size: cs.fontSize, text: directText.slice(0, 20) });
        }
      }
      const textContent = (root.innerText || '');
      const emojiRe = /\p{Extended_Pictographic}/u;
      const hasEmoji = emojiRe.test(textContent);
      return { badFonts: badFonts.slice(0, 20), fontSet: [...fontSet].sort(), hasEmoji };
    }, { sel: rootSelector, allowed: ['34px', '28px', '22px', '17px', '15px', '13px', '12px', '11px', '9.5px', '9px'] });
    if (report.badFonts.length || report.hasEmoji) {
      fontViolations.push({ label, ...report });
      throw new Error(`视觉规范违规 [${label}]: ${JSON.stringify(report)}`);
    }
    assert(!report.hasEmoji, `${label} 不得包含 emoji`);
  }

  async function shootPhone(page, file) {
    const loc = page.locator('#preview-phone');
    const box = await loc.boundingBox();
    assert(Math.round(box.width) === 375 && Math.round(box.height) === 812, `手机画布应为 375×812，实测 ${box.width}×${box.height}`);
    await loc.screenshot({ path: path.join(SHOTS, file) });
  }

  const browser = await chromium.launch({ executablePath: CHROME_BIN, headless: true, args: ['--no-sandbox', '--no-proxy-server'] });
  try {
    await runPayQueryE2e({
      browser,
      API,
      MP_PREVIEW,
      pass,
      assert,
      rawLogin,
      uniquePhone,
      auditVisual,
      shootPhone,
      ADMIN_PHONE,
      ADMIN_PASSWORD,
    });
    console.log(`\nPAY QUERY E2E PASSED: ${results.length} checks, fontViolations=${fontViolations.length}`);
  } finally {
    await browser.close().catch(() => {});
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  runStandalone().catch((err) => {
    console.error('PAY QUERY E2E FAILED:', err);
    process.exit(1);
  });
}
