/**
 * 25 商品批量上下架与批量定时前端 e2e（真实 shop-api + 真实 PostgreSQL + Chrome 1440×960）。
 * 覆盖：列表多选与全选本页、批量操作条与取消选择、批量下架/上架真实状态变化与结果摘要、
 * 部分失败逐条展示（商品名 + 后端 code/message 中文原因）、101 个选择上限前端拦截不发请求、
 * 批量定时时间 5 分钟校验、定时设置/列表定时状态列/取消定时二次确认与逐条失败、
 * 无 product:write 与无 product:schedule 账号按钮隐藏、后端 403 明确提示。
 * 说明：101 上限用例通过跨页保留选择（每页 50 条）构造；测试商品在 finally 中自动清理。
 */
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';

export async function runProductBatchE2e(ctx) {
  const {
    browser,
    ADMIN,
    pass,
    assert,
    apiFetch,
    apiJson,
    rawLogin,
    refreshAdminToken,
    createReadyAccount,
    uniquePhone,
    auditVisual,
    shootAdmin,
    ADMIN_PHONE,
    ADMIN_PASSWORD,
  } = ctx;

  const runTag = `${Date.now().toString(36)}${Math.floor(Math.random() * 900 + 100)}`;
  const nameSuffix = runTag.slice(-5);
  const contexts = [];
  const createdProductIds = [];
  let page = null;
  let skuSeq = 0;

  const superLogin = await rawLogin(ADMIN_PHONE, ADMIN_PASSWORD);
  assert(superLogin.status === 200 && superLogin.body.token, `25 超管登录失败：${superLogin.status}`);
  const superToken = superLogin.body.token;

  async function adminApi(pathname, method = 'GET', body, token = superToken) {
    const res = await apiFetch(pathname, method, body, token);
    return res;
  }

  function beijingLocalInputAfterMinutes(min) {
    return new Date(Date.now() + 8 * 3600_000 + min * 60_000).toISOString().slice(0, 16);
  }

  async function ensureLeafCategory() {
    const cats = (await adminApi('/admin/categories')).body.items || [];
    const existing = cats.find((c) => c.level === 2 && c.status === 1);
    if (existing) return existing;
    const image = { url: 'http://127.0.0.1:5173/seed/knit-1.png', width: 800, height: 800, size_bytes: 9002, mime: 'image/png' };
    let parent = cats.find((c) => c.level === 1 && c.status === 1);
    if (!parent) {
      const createdParent = await adminApi('/admin/categories', 'POST', { name: `批测一级${nameSuffix}`, sort_no: 99, status: 1, image });
      assert(createdParent.status === 200 && createdParent.body.id, `25 创建一级分类失败：${JSON.stringify(createdParent.body)}`);
      parent = createdParent.body;
    }
    const created = await adminApi('/admin/categories', 'POST', {
      parent_id: parent.id,
      name: `批测二级${nameSuffix}`,
      sort_no: 99,
      status: 1,
      image,
    });
    assert(created.status === 200 && created.body.id, `25 创建二级分类失败：${JSON.stringify(created.body)}`);
    return created.body;
  }

  const leafCategory = await ensureLeafCategory();

  async function createProduct({ name, publish = false, minimal = false }) {
    const body = minimal
      ? { name }
      : {
          name,
          spu_code: `SPU-PB-${Date.now().toString().slice(-7)}${skuSeq}`,
          category_id: leafCategory.id,
          main_image: { url: 'http://127.0.0.1:5173/seed/knit-1.png', width: 800, height: 800, size_bytes: 9002, mime: 'image/png' },
          images: [],
          detail_html: '<p>25 批量上下架 e2e 商品</p>',
          spec_groups: [{ name: '颜色', values: ['云白'] }],
          skus: [{
            code: `PBSKU${Date.now().toString().slice(-6)}${skuSeq}${Math.floor(Math.random() * 900 + 100)}`,
            price_cents: 9900,
            initial_stock: 20,
            spec_values: ['云白'],
          }],
        };
    skuSeq += 1;
    const created = await adminApi('/admin/products', 'POST', body);
    assert(created.status === 200 && created.body.id, `25 创建商品失败：${created.status} ${JSON.stringify(created.body)}`);
    const id = created.body.id;
    createdProductIds.push(id);
    if (publish) {
      const pub = await adminApi(`/admin/products/${id}/publish`, 'POST');
      assert(pub.status === 200 && pub.body.status === 'on_sale', `25 上架测试商品失败：${pub.status} ${JSON.stringify(pub.body)}`);
    }
    return { id, name: body.name };
  }

  async function productStatus(id) {
    const detail = await adminApi(`/admin/products/${id}`);
    assert(detail.status === 200, `25 读取商品 ${id} 详情失败：${detail.status}`);
    return detail.body;
  }

  async function uiLogin(pageObj, phone, password, hash = '#list') {
    await pageObj.goto(`${ADMIN}/${hash}`, { waitUntil: 'networkidle' });
    await pageObj.waitForSelector('[data-testid="login-phone"]', { timeout: 15000 });
    await pageObj.fill('[data-testid="login-phone"]', phone);
    await pageObj.fill('[data-testid="login-password"]', password);
    await pageObj.click('[data-testid="login-submit"]');
    await pageObj.waitForSelector('[data-testid="login-page"]', { state: 'detached', timeout: 20000 });
  }

  async function openList(keyword, extraQuery = '', targetPage = page) {
    await targetPage.goto(`${ADMIN}/#list?keyword=${encodeURIComponent(keyword)}${extraQuery}`, { waitUntil: 'networkidle' });
    await targetPage.waitForSelector('[data-testid="product-table"] tbody tr[data-product-id], [data-testid="list-empty"]', { timeout: 15000 });
    await targetPage.waitForTimeout(250);
  }

  async function waitRowStatus(id, label) {
    await page.waitForFunction(({ id, label }) => {
      const cell = document.querySelector(`tr[data-product-id="${id}"] .status-row`);
      return Boolean(cell && cell.textContent && cell.textContent.includes(label));
    }, { id, label }, { timeout: 10000 });
  }

  async function closeResultDialog() {
    await page.waitForSelector('[data-testid="batch-result-dialog"]', { timeout: 10000 });
    await page.click('[data-testid="batch-result-close"]');
    await page.waitForSelector('[data-testid="batch-result-dialog"]', { state: 'detached', timeout: 10000 });
  }

  async function selectPageAll() {
    await page.click('[data-testid="select-all-page"]');
    await page.waitForTimeout(150);
  }

  try {
    await refreshAdminToken();
    const adminCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
    contexts.push(adminCtx);
    page = await adminCtx.newPage();
    const pageErrors = [];
    page.on('pageerror', (e) => pageErrors.push(`pb-admin: ${e}`));
    await uiLogin(page, ADMIN_PHONE, ADMIN_PASSWORD, '#list');

    // ================= 1. 多选、批量操作条、批量下架再批量上架（真实状态变化） =================
    const kw1 = `PBB${nameSuffix}`;
    const prodA = await createProduct({ name: `${kw1}A 针织衫`, publish: true });
    const prodB = await createProduct({ name: `${kw1}B 卫衣`, publish: true });
    await openList(kw1);
    await page.waitForSelector(`tr[data-product-id="${prodA.id}"]`);
    await page.waitForSelector(`tr[data-product-id="${prodB.id}"]`);
    assert((await page.locator('[data-testid="batch-action-bar"]').count()) === 0, '未选择商品时不应出现批量操作条');
    // UX8：表头不再展示「全选本页」可见文字，仅保留 title / aria-label 提示与全选本页行为
    const selectAllLabel = page.locator('th .select-all-label');
    assert((await selectAllLabel.count()) === 1, '表头应保留全选本页控件');
    assert((await selectAllLabel.innerText()).trim() === '', 'UX8 表头不应再展示「全选本页」可见文字');
    const selectAllBox = page.locator('[data-testid="select-all-page"]');
    const selectAllTitle = (await selectAllBox.getAttribute('title')) || '';
    const selectAllAria = (await selectAllBox.getAttribute('aria-label')) || '';
    assert(selectAllTitle.includes('全选本页') || selectAllAria.includes('全选本页'), `表头复选框应保留「全选本页」提示：title=${selectAllTitle} aria=${selectAllAria}`);

    await selectPageAll();
    await page.waitForSelector('[data-testid="batch-action-bar"]');
    const barText = await page.textContent('[data-testid="batch-action-bar"]');
    assert(barText.includes('已选') && barText.includes('2') && barText.includes('取消选择'), `批量操作条应显示已选数量与取消选择：${barText}`);
    for (const tid of ['batch-publish-btn', 'batch-off-sale-btn', 'batch-schedule-btn', 'batch-cancel-schedule-btn']) {
      assert((await page.locator(`[data-testid="${tid}"]`).count()) === 1, `超管应展示批量按钮 ${tid}`);
    }
    await auditVisual(page, 'pb-list-batch-bar');
    if (shootAdmin) await shootAdmin(page, '25-product-batch-bar.png');
    await page.click('[data-testid="batch-clear-selection"]');
    await page.waitForSelector('[data-testid="batch-action-bar"]', { state: 'detached' });
    assert(!(await page.isChecked(`[data-testid="product-select-${prodA.id}"]`)), '取消选择后行复选框应清空');

    await page.click(`[data-testid="product-select-${prodA.id}"]`);
    await page.click(`[data-testid="product-select-${prodB.id}"]`);
    await page.waitForSelector('[data-testid="batch-action-bar"]');
    await page.click('[data-testid="batch-off-sale-btn"]');
    await page.waitForSelector('[data-testid="batch-result-dialog"]');
    const offSummary = await page.textContent('[data-testid="batch-result-summary"]');
    assert(offSummary.includes('批量下架完成') && offSummary.includes('成功 2 个') && offSummary.includes('失败 0 个'), `批量下架结果摘要异常：${offSummary}`);
    assert((await page.locator('[data-testid="batch-result-items"] [data-result-id]').count()) === 2, '批量下架结果应逐条展示 2 项');
    await auditVisual(page, 'pb-result-dialog', '[data-testid="batch-result-dialog"]');
    if (shootAdmin) await shootAdmin(page, '25-product-batch-result.png');
    await closeResultDialog();
    await waitRowStatus(prodA.id, '已下架');
    await waitRowStatus(prodB.id, '已下架');
    assert((await page.locator('[data-testid="batch-action-bar"]').count()) === 0, '批量完成后应清空选择并隐藏批量操作条');
    assert((await productStatus(prodA.id)).status === 'off_sale' && (await productStatus(prodB.id)).status === 'off_sale', '批量下架后服务端状态应为 off_sale');

    await page.click(`[data-testid="product-select-${prodA.id}"]`);
    await page.click(`[data-testid="product-select-${prodB.id}"]`);
    await page.click('[data-testid="batch-publish-btn"]');
    await page.waitForSelector('[data-testid="batch-result-dialog"]');
    const pubSummary = await page.textContent('[data-testid="batch-result-summary"]');
    assert(pubSummary.includes('批量上架完成') && pubSummary.includes('成功 2 个') && pubSummary.includes('失败 0 个'), `批量上架结果摘要异常：${pubSummary}`);
    await closeResultDialog();
    await waitRowStatus(prodA.id, '已上架');
    await waitRowStatus(prodB.id, '已上架');
    assert((await productStatus(prodA.id)).status === 'on_sale' && (await productStatus(prodB.id)).status === 'on_sale', '批量上架后服务端状态应为 on_sale');
    pass('25 商品列表多选/全选本页/批量操作条，批量下架后再批量上架列表状态真实变化，完成后刷新并清空选择');

    // ================= 2. 部分失败逐条展示（商品名 + 后端 code/message 中文原因） =================
    const kw2 = `PBF${nameSuffix}`;
    const prodC = await createProduct({ name: `${kw2}C 可下架`, publish: true });
    const prodD = await createProduct({ name: `${kw2}D 已删除`, minimal: true });
    await openList(kw2);
    await page.waitForSelector(`tr[data-product-id="${prodC.id}"]`);
    await page.waitForSelector(`tr[data-product-id="${prodD.id}"]`);
    const delD = await adminApi(`/admin/products/${prodD.id}`, 'DELETE');
    assert(delD.status === 200, `25 软删测试商品失败：${delD.status} ${JSON.stringify(delD.body)}`);
    await page.click(`[data-testid="product-select-${prodC.id}"]`);
    await page.click(`[data-testid="product-select-${prodD.id}"]`);
    await page.click('[data-testid="batch-off-sale-btn"]');
    await page.waitForSelector('[data-testid="batch-result-dialog"]');
    const partialSummary = await page.textContent('[data-testid="batch-result-summary"]');
    assert(partialSummary.includes('成功 1 个') && partialSummary.includes('失败 1 个') && partialSummary.includes('共 2 个'), `部分失败摘要异常：${partialSummary}`);
    const failRow = page.locator(`[data-testid="batch-result-items"] [data-result-id="${prodD.id}"]`);
    assert((await failRow.getAttribute('data-success')) === 'false', '已删除商品结果行应标记失败');
    const failText = await failRow.innerText();
    assert(failText.includes(prodD.name), `失败项应展示商品名：${failText}`);
    assert(failText.includes('商品不存在') && failText.includes('PRODUCT_NOT_FOUND'), `失败项应展示后端 code/message 中文口径：${failText}`);
    const okRowText = await page.locator(`[data-testid="batch-result-items"] [data-result-id="${prodC.id}"]`).innerText();
    assert(okRowText.includes(prodC.name) && okRowText.includes('成功'), `成功项应展示商品名与成功状态：${okRowText}`);
    await closeResultDialog();
    await waitRowStatus(prodC.id, '已下架');
    assert((await productStatus(prodC.id)).status === 'off_sale', '部分失败批次中合法商品应正常下架');
    pass('25 批量部分失败逐条展示成功/失败数量与失败商品名、原因（PRODUCT_NOT_FOUND 中文口径），合法商品正常生效');

    // ================= 3. 101 个选择上限前端拦截（跨页保留选择，不发请求） =================
    const kw3 = `PBL${nameSuffix}`;
    const bulkIds = [];
    for (let i = 0; i < 101; i++) {
      const item = await createProduct({ name: `${kw3}-${String(i).padStart(3, '0')}`, minimal: true });
      bulkIds.push(item.id);
    }
    await openList(kw3, '&page_size=50');
    await page.waitForSelector('tr[data-product-id]');
    assert((await page.locator('tbody tr[data-product-id]').count()) === 50, '每页 50 条时第 1 页应渲染 50 行');
    await selectPageAll();
    let bar = await page.textContent('[data-testid="batch-action-bar"]');
    assert(bar.includes('50'), `第 1 页全选后应显示已选 50 件：${bar}`);
    await page.locator('.pager-pages .pg.num', { hasText: '2' }).click();
    await page.waitForFunction(() => document.querySelectorAll('tbody tr[data-product-id]').length === 50 && document.querySelector('.pager-pages .pg.is-active')?.textContent?.trim() === '2', null, { timeout: 10000 });
    await page.waitForSelector('[data-testid="batch-action-bar"]');
    bar = await page.textContent('[data-testid="batch-action-bar"]');
    assert(bar.includes('50'), `翻页后应保留已选 50 件：${bar}`);
    await selectPageAll();
    bar = await page.textContent('[data-testid="batch-action-bar"]');
    assert(bar.includes('100'), `前两页全选后应显示已选 100 件：${bar}`);
    await page.locator('.pager-pages .pg.num', { hasText: '3' }).click();
    await page.waitForFunction(() => document.querySelectorAll('tbody tr[data-product-id]').length === 1 && document.querySelector('.pager-pages .pg.is-active')?.textContent?.trim() === '3', null, { timeout: 10000 });
    await page.click('tbody tr[data-product-id] input[type="checkbox"]');
    bar = await page.textContent('[data-testid="batch-action-bar"]');
    assert(bar.includes('101') && bar.includes('超出单批 100 上限'), `跨页选满 101 个后应提示超出上限：${bar}`);
    let batchPublishRequests = 0;
    const trackPublish = (req) => {
      if (req.method() === 'POST' && req.url().includes('/admin/products/batch/publish')) batchPublishRequests += 1;
    };
    page.on('request', trackPublish);
    await page.click('[data-testid="batch-publish-btn"]');
    await page.waitForSelector('[data-testid="batch-error"]');
    const limitError = await page.textContent('[data-testid="batch-error"]');
    assert(limitError.includes('100') && limitError.includes('101'), `上限拦截提示应包含 100 与当前已选 101：${limitError}`);
    assert(batchPublishRequests === 0, `超过 100 上限不得发起批量提交请求，实际 ${batchPublishRequests} 次`);
    assert((await page.locator('[data-testid="batch-result-dialog"]').count()) === 0, '上限拦截不应弹出结果弹窗');
    page.off('request', trackPublish);
    await page.click('[data-testid="batch-clear-selection"]');
    await page.waitForSelector('[data-testid="batch-action-bar"]', { state: 'detached' });
    pass('25 一次最多 100 个前端先拦截：跨页选满 101 个提示并阻止提交（0 次批量请求），取消选择清空');

    // ================= 4. 批量定时：时间校验、设置、列表定时状态、取消二次确认、逐条失败 =================
    const kw4 = `PBS${nameSuffix}`;
    const prodE = await createProduct({ name: `${kw4}E 定时下架款`, publish: true });
    const prodF = await createProduct({ name: `${kw4}F 已上架款`, publish: true });
    await openList(kw4);
    await page.waitForSelector(`tr[data-product-id="${prodE.id}"]`);
    await page.waitForSelector(`tr[data-product-id="${prodF.id}"]`);
    assert((await page.textContent(`[data-testid="schedule-status-cell-${prodE.id}"]`)).includes('未设置'), '初始定时状态列应显示未设置');

    let batchScheduleRequests = 0;
    const trackSchedule = (req) => {
      if (req.url().includes('/admin/products/batch/schedule') && req.method() !== 'GET') batchScheduleRequests += 1;
    };
    page.on('request', trackSchedule);
    await page.click(`[data-testid="product-select-${prodE.id}"]`);
    await page.click('[data-testid="batch-schedule-btn"]');
    await page.waitForSelector('[data-testid="batch-schedule-dialog"]');
    await auditVisual(page, 'pb-schedule-dialog', '[data-testid="batch-schedule-dialog"]');
    await page.fill('[data-testid="batch-schedule-time-input"]', beijingLocalInputAfterMinutes(3));
    await page.click('[data-testid="batch-schedule-submit"]');
    await page.waitForSelector('[data-testid="batch-schedule-error"]');
    const timeErr = await page.textContent('[data-testid="batch-schedule-error"]');
    assert(timeErr.includes('5 分钟'), `批量定时时间 < 5 分钟应被前端拦截：${timeErr}`);
    assert(batchScheduleRequests === 0, `时间校验失败不得发起定时请求，实际 ${batchScheduleRequests} 次`);

    await page.fill('[data-testid="batch-schedule-time-input"]', beijingLocalInputAfterMinutes(60));
    await page.click('[data-batch-sch-action="off_sale"]');
    await page.click('[data-testid="batch-schedule-submit"]');
    await page.waitForSelector('[data-testid="batch-result-dialog"]');
    const schSummary = await page.textContent('[data-testid="batch-result-summary"]');
    assert(schSummary.includes('批量定时下架已设置') && schSummary.includes('成功 1 个') && schSummary.includes('失败 0 个'), `批量定时结果摘要异常：${schSummary}`);
    assert((await page.locator('[data-testid="batch-result-scheduled-at"]').count()) === 1, '定时结果应展示执行时间');
    await closeResultDialog();
    await page.waitForFunction((id) => {
      const cell = document.querySelector(`[data-testid="schedule-status-cell-${id}"]`);
      return Boolean(cell && cell.textContent && cell.textContent.includes('定时下架'));
    }, prodE.id, { timeout: 10000 });
    const detailE = await productStatus(prodE.id);
    assert(detailE.scheduled_action === 'off_sale' && Boolean(detailE.scheduled_at), `定时设置后服务端应挂起定时下架：${JSON.stringify(detailE.scheduled_action)}`);
    assert(batchScheduleRequests === 1, `时间合法后应发起 1 次定时请求，实际 ${batchScheduleRequests} 次`);
    page.off('request', trackSchedule);
    if (shootAdmin) await shootAdmin(page, '25-product-schedule-status.png');

    await page.click(`[data-testid="product-select-${prodE.id}"]`);
    await page.click('[data-testid="batch-cancel-schedule-btn"]');
    await page.waitForSelector('[data-testid="batch-cancel-schedule-dialog"]');
    await page.click('[data-testid="batch-cancel-schedule-confirm"]');
    await page.waitForSelector('[data-testid="batch-result-dialog"]');
    const cancelSummary = await page.textContent('[data-testid="batch-result-summary"]');
    assert(cancelSummary.includes('批量取消定时完成') && cancelSummary.includes('成功 1 个') && cancelSummary.includes('失败 0 个'), `取消定时结果摘要异常：${cancelSummary}`);
    await closeResultDialog();
    await page.waitForFunction((id) => {
      const cell = document.querySelector(`[data-testid="schedule-status-cell-${id}"]`);
      return Boolean(cell && cell.textContent && cell.textContent.includes('未设置'));
    }, prodE.id, { timeout: 10000 });
    const detailE2 = await productStatus(prodE.id);
    assert(detailE2.scheduled_action === null && detailE2.scheduled_at === null, '取消定时后服务端应清空定时任务');
    assert(detailE2.status === 'on_sale', '取消定时后商品状态应保持不变');

    await page.click(`[data-testid="product-select-${prodE.id}"]`);
    await page.click(`[data-testid="product-select-${prodF.id}"]`);
    await page.click('[data-testid="batch-schedule-btn"]');
    await page.waitForSelector('[data-testid="batch-schedule-dialog"]');
    await page.click('[data-batch-sch-action="on_sale"]');
    await page.fill('[data-testid="batch-schedule-time-input"]', beijingLocalInputAfterMinutes(60));
    await page.click('[data-testid="batch-schedule-submit"]');
    await page.waitForSelector('[data-testid="batch-result-dialog"]');
    const failSummary = await page.textContent('[data-testid="batch-result-summary"]');
    assert(failSummary.includes('批量定时上架已设置') && failSummary.includes('成功 0 个') && failSummary.includes('失败 2 个'), `定时非法状态应逐条失败：${failSummary}`);
    const failRows = page.locator('[data-testid="batch-result-items"] [data-success="false"]');
    assert((await failRows.count()) === 2, '已上架商品设置定时上架应逐条返回 2 条失败');
    const failReasonText = await failRows.first().innerText();
    assert(failReasonText.includes('当前已上架，不能设置定时上架') && !failReasonText.includes('SCHEDULE_ACTION_NOT_ALLOWED'), `定时失败项应展示商户可读原因且不含错误码：${failReasonText}`);
    await closeResultDialog();
    pass('25 批量定时：3 分钟时间前端拦截、定时设置后列表定时状态列显示动作与时间、取消定时二次确认后清空、非法状态逐条失败');

    // ================= 5. 权限隐藏与后端 403 明确提示 =================
    const roleNoPerm = await apiJson('/admin/settings/roles', 'POST', {
      name: `批测无权限${nameSuffix}`,
      permission_codes: ['asset:read'],
    });
    assert(roleNoPerm && roleNoPerm.id, `25 创建无权限角色失败：${JSON.stringify(roleNoPerm)}`);
    const roleWriteOnly = await apiJson('/admin/settings/roles', 'POST', {
      name: `批测仅写${nameSuffix}`,
      permission_codes: ['product:menu', 'product:write'],
    });
    assert(roleWriteOnly && roleWriteOnly.id, `25 创建仅写角色失败：${JSON.stringify(roleWriteOnly)}`);
    const noPermAcc = await createReadyAccount({ name: `批测无权限员${nameSuffix}`, phone: uniquePhone('136'), roleId: roleNoPerm.id, password: 'PbNoPerm1A' });
    const writeOnlyAcc = await createReadyAccount({ name: `批测仅写员${nameSuffix}`, phone: uniquePhone('135'), roleId: roleWriteOnly.id, password: 'PbWrite1A' });

    const roCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
    contexts.push(roCtx);
    const roPage = await roCtx.newPage();
    roPage.on('pageerror', (e) => pageErrors.push(`pb-noperm: ${e}`));
    await uiLogin(roPage, noPermAcc.phone, noPermAcc.password, '#list');
    await openList(kw4, '', roPage);
    await roPage.waitForSelector(`tr[data-product-id="${prodE.id}"]`);
    await roPage.click(`[data-testid="product-select-${prodE.id}"]`);
    await roPage.waitForSelector('[data-testid="batch-action-bar"]');
    const noPermBar = await roPage.textContent('[data-testid="batch-action-bar"]');
    assert(noPermBar.includes('已选') && noPermBar.includes('取消选择'), `无权限账号仍应看到已选数量与取消选择：${noPermBar}`);
    for (const tid of ['batch-publish-btn', 'batch-off-sale-btn', 'batch-schedule-btn', 'batch-cancel-schedule-btn']) {
      assert((await roPage.locator(`[data-testid="${tid}"]`).count()) === 0, `无 product:write/product:schedule 不应显示 ${tid}`);
    }
    assert(noPermBar.includes('当前角色无批量操作权限'), '无批量权限时批量操作条应提示当前角色无权限');

    const woCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
    contexts.push(woCtx);
    const woPage = await woCtx.newPage();
    woPage.on('pageerror', (e) => pageErrors.push(`pb-writeonly: ${e}`));
    await uiLogin(woPage, writeOnlyAcc.phone, writeOnlyAcc.password, '#list');
    await openList(kw4, '', woPage);
    await woPage.waitForSelector(`tr[data-product-id="${prodE.id}"]`);
    await woPage.click(`[data-testid="product-select-${prodE.id}"]`);
    await woPage.waitForSelector('[data-testid="batch-action-bar"]');
    assert((await woPage.locator('[data-testid="batch-publish-btn"]').count()) === 1, '有 product:write 应显示批量上架按钮');
    assert((await woPage.locator('[data-testid="batch-off-sale-btn"]').count()) === 1, '有 product:write 应显示批量下架按钮');
    assert((await woPage.locator('[data-testid="batch-schedule-btn"]').count()) === 0, '无 product:schedule 不应显示批量定时按钮');
    assert((await woPage.locator('[data-testid="batch-cancel-schedule-btn"]').count()) === 0, '无 product:schedule 不应显示取消定时按钮');
    const woLogin = await rawLogin(writeOnlyAcc.phone, writeOnlyAcc.password);
    const real403 = await adminApi('/admin/products/batch/schedule', 'POST', {
      product_ids: [prodE.id],
      action: 'on_sale',
      scheduled_at: new Date(Date.now() + 3600_000).toISOString(),
    }, woLogin.body.token);
    assert(real403.status === 403 && real403.body.code === 'FORBIDDEN', `无 product:schedule 调批量定时接口应真实返回 403 FORBIDDEN：${real403.status} ${JSON.stringify(real403.body)}`);

    // 超管页面拦截批量接口返回真实 403 契约，验证页面明确提示 403 与缺失权限码
    await openList(kw4);
    await page.waitForSelector(`tr[data-product-id="${prodE.id}"]`);
    await page.click(`[data-testid="product-select-${prodE.id}"]`);
    const forbidPattern = '**/admin/products/batch/publish';
    const fulfill403 = async (route) => {
      await route.fulfill({ status: 403, contentType: 'application/json', body: JSON.stringify(real403.body) });
    };
    await page.route(forbidPattern, fulfill403);
    await page.click('[data-testid="batch-publish-btn"]');
    await page.waitForSelector('[data-testid="batch-error"]');
    const err403Text = await page.textContent('[data-testid="batch-error"]');
    assert(err403Text.includes('商品编辑/上下架') && err403Text.includes('联系管理员') && !err403Text.includes('403') && !err403Text.includes('FORBIDDEN') && !err403Text.includes('product:write'), `后端 403 应以商户可读文案提示且不含状态码、错误码与权限码：${err403Text}`);
    await page.unroute(forbidPattern, fulfill403);
    await page.click('[data-testid="batch-clear-selection"]');
    await page.waitForSelector('[data-testid="batch-action-bar"]', { state: 'detached' });
    pass('25 权限隐藏：无 product:write 不显示上下架、无 product:schedule 不显示定时与取消定时，后端 403 在页面与接口均明确提示');

    assert(pageErrors.length === 0, `25 批量页面出现未捕获浏览器异常：${JSON.stringify(pageErrors)}`);
  } finally {
    try {
      await page?.unrouteAll({ behavior: 'ignoreErrors' });
    } catch { /* ignore */ }
    // 清理本轮创建的商品（先下架已上架商品，再软删；已删除商品忽略失败）
    for (const id of createdProductIds) {
      try {
        const detail = await adminApi(`/admin/products/${id}`);
        if (detail.status === 200 && detail.body && !detail.body.deleted_at && detail.body.status === 'on_sale') {
          await adminApi(`/admin/products/${id}/off-sale`, 'POST');
        }
        await adminApi(`/admin/products/${id}`, 'DELETE');
      } catch { /* 清理失败不覆盖主断言 */ }
    }
    for (const c of contexts) {
      await c.close().catch(() => {});
    }
  }
}

// ---------- 独立运行入口（node e2e/product-batch-verify.mjs） ----------
async function runStandalone() {
  const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
  const SHOTS = path.join(ROOT, 'artifacts/screenshots');
  fs.mkdirSync(SHOTS, { recursive: true });
  const API = process.env.API_BASE_URL || 'http://127.0.0.1:8080';
  const ADMIN = process.env.ADMIN_URL || 'http://127.0.0.1:5173';
  const CHROME_BIN = process.env.CHROME_BIN || '/opt/google/chrome/chrome';
  const ADMIN_PHONE = process.env.E2E_ADMIN_PHONE || '13800000001';
  const ADMIN_PASSWORD = process.env.E2E_ADMIN_PASSWORD || 'AdminPass1';
  const results = [];
  const fontViolations = [];
  let adminToken = '';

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

  async function apiFetch(pathname, method = 'GET', body = undefined, token = adminToken) {
    const headers = { 'content-type': 'application/json' };
    if (token) headers.authorization = `Bearer ${token}`;
    const res = await fetch(`${API}${pathname}`, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    return { status: res.status, body: await res.json().catch(() => ({})) };
  }

  async function refreshAdminToken() {
    const { status, body } = await rawLogin(ADMIN_PHONE, ADMIN_PASSWORD);
    assert(status === 200 && body.token && !body.must_change_password, `超管登录失败：${status} ${JSON.stringify(body)}`);
    adminToken = body.token;
  }

  async function apiJson(pathname, method = 'GET', body = undefined) {
    let out = await apiFetch(pathname, method, body);
    if (out.status === 401) {
      await refreshAdminToken();
      out = await apiFetch(pathname, method, body);
    }
    return out.body;
  }

  function uniquePhone(prefix = '139') {
    const n = 10_000_000 + Math.floor(Math.random() * 89_999_999);
    return `${prefix}${n}`;
  }

  async function createReadyAccount({ name, phone, roleId, password }) {
    const created = await apiFetch('/admin/settings/accounts', 'POST', { name, phone, role_id: roleId, password });
    assert(created.status === 200 && created.body.account?.id, `创建测试账号失败：${JSON.stringify(created.body)}`);
    const login1 = await rawLogin(phone, password);
    assert(login1.status === 200 && login1.body.token, `测试账号首次登录失败：${JSON.stringify(login1.body)}`);
    const finalPassword = `${password.slice(0, -2)}X9`;
    const changed = await apiFetch('/admin/auth/change-password', 'POST', { old_password: password, new_password: finalPassword }, login1.body.token);
    assert(changed.status === 200 && changed.body.changed, `测试账号预改密失败：${JSON.stringify(changed.body)}`);
    return { id: created.body.account.id, phone, name, password: finalPassword };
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

  async function shootAdmin(page, file) {
    await page.screenshot({ path: path.join(SHOTS, file), fullPage: false });
  }

  const browser = await chromium.launch({ executablePath: CHROME_BIN, headless: true, args: ['--no-sandbox', '--no-proxy-server'] });
  try {
    await runProductBatchE2e({
      browser,
      API,
      ADMIN,
      pass,
      assert,
      apiFetch,
      apiJson,
      rawLogin,
      refreshAdminToken,
      createReadyAccount,
      uniquePhone,
      auditVisual,
      shootAdmin,
      ADMIN_PHONE,
      ADMIN_PASSWORD,
    });
    console.log(`\nPRODUCT BATCH E2E PASSED: ${results.length} checks, fontViolations=${fontViolations.length}`);
  } finally {
    await browser.close().catch(() => {});
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  runStandalone().catch((err) => {
    console.error('PRODUCT BATCH E2E FAILED:', err);
    process.exit(1);
  });
}
