/**
 * 06 店铺装修模块前端端到端自检（由 e2e/verify.mjs 在既有 113 项全部通过后调用）。
 * - 后台 1440：微页面列表/编辑器/预览/发布/版本回滚/导航/主题/店铺/条款/同意记录/异常态，09 真实会话与权限码。
 * - 小程序 375 浏览器 WXML/WXSS 预览：按已发布快照渲染各区块与降级、草稿/下线 404、店铺与条款页、登录勾选与版本更新重同意、403 引导。
 * - 模拟边界：微信登录与手机号使用后端 WECHAT_ADAPTER=mock；10 券未联通时优惠券区块按真实服务端过滤隐藏；非真实微信开发者工具或真机验收。
 */
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

export async function runDecoration06E2e(ctx) {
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

  const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
  const runTag = `${Date.now().toString(36).slice(-5)}${Math.floor(Math.random() * 900 + 100)}`;
  const nowSec = () => Math.floor(Date.now() / 1000);
  let nonceSeq = 0;
  const nonce = () => `${Date.now().toString(36)}_${runTag}_${++nonceSeq}`;

  const superLogin = await fetch(`${API}/admin/auth/login`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ phone: ctx.ADMIN_PHONE || '13800000001', password: ctx.ADMIN_PASSWORD || 'AdminPass1' }),
  }).then((r) => r.json());
  assert(superLogin.token, '06 超管登录失败');
  const superToken = superLogin.token;
  const superProfile = {
    user: superLogin.user,
    permissions: superLogin.permissions,
    expiresAt: superLogin.expires_at,
    mustChangePassword: false,
  };

  async function adminApi(pathname, method = 'GET', body, token = superToken) {
    const res = await fetch(`${API}${pathname}`, {
      method,
      headers: { 'content-type': 'application/json', ...(token ? { authorization: `Bearer ${token}` } : {}) },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    return { status: res.status, body: await res.json().catch(() => ({})) };
  }

  async function mpApi(method, pathname, body, token) {
    const res = await fetch(`${API}${pathname}`, {
      method,
      headers: { 'content-type': 'application/json', ...(token ? { authorization: `Bearer ${token}` } : {}) },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    return { status: res.status, body: await res.json().catch(() => ({})) };
  }

  async function makeMpUser(label) {
    const openid = `e2e06_${label}_${runTag}_${++nonceSeq}`;
    const phone = uniquePhone('137');
    const r = await mpApi('POST', '/mp/auth/login', {
      code: `mock-login:${nowSec()}:${openid}:${nonce()}`,
      phone_code: `mock-phone:${nowSec()}:${phone}:${nonce()}`,
      agreed_terms: true,
      agreed_privacy: true,
    });
    assert(r.status === 200 && r.body.token, `06 C 端用户登录失败：${r.status} ${JSON.stringify(r.body)}`);
    return { token: r.body.token, openid, phone, userNo: r.body.user?.user_no, id: r.body.user?.id };
  }

  async function makeAdminWithPerms(label, perms) {
    const roleRes = await adminApi('/admin/settings/roles', 'POST', {
      name: `D6${label}${runTag.slice(-3)}`.slice(0, 12),
      permission_codes: perms,
    });
    assert(roleRes.status === 200 && roleRes.body.id, `06 创建角色失败：${JSON.stringify(roleRes.body)}`);
    const phone = uniquePhone('135');
    const acc = await createReadyAccount({ name: label, phone, roleId: roleRes.body.id, password: 'Deco06Pass9' });
    const login = await fetch(`${API}/admin/auth/login`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ phone, password: acc.password }),
    }).then((r) => r.json());
    assert(login.token, `06 子账号登录失败：${JSON.stringify(login)}`);
    return {
      token: login.token,
      permissions: login.permissions || perms,
      profile: { user: login.user, permissions: login.permissions, expiresAt: login.expires_at, mustChangePassword: false },
    };
  }

  async function openAdminPage(browserOrCtx, hash) {
    let context;
    let ownContext = false;
    if (browserOrCtx instanceof Object && 'newPage' in browserOrCtx && 'addInitScript' in browserOrCtx) {
      context = browserOrCtx;
    } else {
      context = await browserOrCtx.newContext({ viewport: { width: 1440, height: 960 } });
      ownContext = true;
    }
    await context.addInitScript(({ t, p }) => {
      if (!location.protocol.startsWith('http')) return;
      try {
        window.localStorage.setItem('hope.admin.token', t);
        window.localStorage.setItem('hope.admin.profile', JSON.stringify(p));
      } catch { /* ignore */ }
    }, { t: superToken, p: superProfile });
    const page = await context.newPage();
    page.on('pageerror', (e) => { throw e; });
    await page.goto('about:blank');
    const h = hash.startsWith('#') ? hash : `#${hash}`;
    await page.goto(`${ADMIN}/${h}`, { waitUntil: 'networkidle' });
    return { page, context, ownContext };
  }

  async function makeAuthedAdminPage(acc, hash) {
    const context = await browser.newContext({ viewport: { width: 1440, height: 960 } });
    await context.addInitScript(({ t, p }) => {
      if (!location.protocol.startsWith('http')) return;
      try {
        window.localStorage.setItem('hope.admin.token', t);
        window.localStorage.setItem('hope.admin.profile', JSON.stringify(p));
      } catch { /* ignore */ }
    }, { t: acc.token, p: acc.profile });
    const page = await context.newPage();
    const h = hash.startsWith('#') ? hash : `#${hash}`;
    await page.goto(`${ADMIN}/${h}`, { waitUntil: 'networkidle' });
    return { page, context };
  }

  async function openMp(p, hash, token = null) {
    await p.goto('about:blank');
    await p.goto(`${MP_PREVIEW}/#/pages/index/index`, { waitUntil: 'networkidle' });
    await p.evaluate(({ t }) => {
      window.localStorage.removeItem('hope.mp.token');
      window.localStorage.removeItem('hope.mp.expires_at');
      window.localStorage.removeItem('hope.mp.user');
      if (t) window.localStorage.setItem('hope.mp.token', t);
    }, { t: token || '' });
    await p.goto('about:blank');
    const h = hash.startsWith('#') ? hash : `#${hash}`;
    await p.goto(`${MP_PREVIEW}/${h}`, { waitUntil: 'networkidle' });
  }

  // 共享主后台页面（超管真实登录态）
  const adminCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
  await adminCtx.addInitScript(({ t, pr }) => {
    if (!location.protocol.startsWith('http')) return;
    window.localStorage.setItem('hope.admin.token', t);
    window.localStorage.setItem('hope.admin.profile', JSON.stringify(pr));
  }, { t: superToken, pr: superProfile });
  const adminPage = await adminCtx.newPage();

  // MP 页面上下文（1440 宽用于承载 720 工具栏与 375 手机画布）
  const mpCtx = await browser.newContext({ viewport: { width: 1280, height: 1180 } });
  const mp = await mpCtx.newPage();
  const mpErrors = [];
  mp.on('pageerror', (e) => mpErrors.push(String(e.message || e)));

  const createdPageIds = new Set();
  const tempAssetIds = new Set();

  const pagesRes = await adminApi('/admin/pages?page_size=50');
  const homeSummary = pagesRes.body.items.find((it) => it.is_home);
  assert(homeSummary?.id, '06 内置首页种子不存在');
  const homeId = homeSummary.id;
  const shopOriginal = (await adminApi('/admin/shop')).body;

  const activeAssets = ((await adminApi('/admin/assets?status=active&page=1&page_size=20')).body.items || []);
  const onSaleProducts = ((await adminApi('/admin/products?status=on_sale&page=1&page_size=20')).body.items || []).filter((p) => p.main_image_url || p.price_min_cents);
  const enabledCats = ((await adminApi('/admin/categories')).body.items || []).filter((c) => c.status === 1);
  assert(activeAssets.length >= 4 && onSaleProducts.length >= 6 && enabledCats.length >= 4, `06 e2e 前置数据不足：assets=${activeAssets.length} prods=${onSaleProducts.length} cats=${enabledCats.length}（请先运行 seed-demo 与素材种子）`);

  // 清理上一轮遗留的同名临时草稿页（软删不占用 20 页名额）
  for (const row of pagesRes.body.items || []) {
    if (!row.is_home && row.name.startsWith('E2E06')) await adminApi(`/admin/pages/${row.id}`, 'DELETE');
  }

  async function createPageApi(name) {
    const r = await adminApi('/admin/pages', 'POST', { name });
    assert(r.status === 200 || r.status === 201, `06 新建测试页面失败：${r.status} ${JSON.stringify(r.body)}`);
    createdPageIds.add(r.body.id);
    return r.body;
  }

  async function saveAndPublish(id, blocks, extra = {}) {
    const patch = await adminApi(`/admin/pages/${id}`, 'PATCH', { blocks, autosave: false });
    assert(patch.status === 200, `06 保存草稿失败：${patch.status} ${JSON.stringify(patch.body)}`);
    const cur = (await adminApi(`/admin/pages/${id}`)).body;
    const pub = await adminApi(`/admin/pages/${id}/publish`, 'POST', {
      base_version: cur.published_version_no ?? 0,
      idempotency_key: `e2e06_${nonce()}`.slice(0, 60),
      ...extra,
    });
    assert(pub.status === 200, `06 发布失败：${pub.status} ${JSON.stringify(pub.body)}`);
    return pub.body;
  }

  function basicBlocks(marker, assetOffset = 0) {
    const imgs = [0, 1, 2].map((i) => activeAssets[(assetOffset + i) % activeAssets.length]);
    return [
      { type: 'banner', props: { images: imgs.map((a) => ({ asset_id: a.id, url: a.url })), interval_seconds: 4, height: 172 } },
      { type: 'notice', props: { text: marker, mode: 'scroll' } },
      { type: 'goods', props: { mode: 'manual', columns: 2, product_ids: onSaleProducts.slice(0, 6).map((p) => p.id) } },
    ];
  }

  async function pickInAssetPicker(p, count, single = false) {
    await p.waitForSelector('[data-testid="asset-picker-modal"]');
    await p.waitForSelector('[data-testid="asset-picker-modal"] [data-testid^="picker-item-"]', { timeout: 15000 });
    const cards = p.locator('[data-testid="asset-picker-modal"] [data-testid^="picker-item-"]');
    const ids = await cards.evaluateAll((els, n) => els.slice(0, n).map((e) => Number(e.getAttribute('data-testid').split('-').pop())), single ? 1 : count);
    for (const id of ids) {
      await p.click(`[data-testid="picker-item-${id}"]`);
      await p.waitForTimeout(100);
    }
    await p.click('[data-testid="picker-confirm-btn"]');
    await p.waitForSelector('[data-testid="asset-picker-modal"]', { state: 'detached', timeout: 15000 });
    return ids;
  }

  async function publishTermsAndGet(docType, content, title) {
    const r = await adminApi('/admin/terms', 'POST', { doc_type: docType, content, ...(title ? { title } : {}) });
    assert(r.status === 200, `06 发布条款失败：${docType} ${r.status} ${JSON.stringify(r.body)}`);
    return r.body.version;
  }

  try {
    // 准备两份当前条款（首次运行库内无条款种子时通过真实发布接口创建 v1）
    let termsCur = (await adminApi('/admin/terms')).body;
    if (!termsCur.current.agreement) await publishTermsAndGet('agreement', '<h3>一、账号与登录</h3><p>欢迎使用 HOPE 严选，积分仅用于兑换不抵现。</p>', '用户协议');
    if (!termsCur.current.privacy) await publishTermsAndGet('privacy', '<h3>一、信息使用</h3><p>手机号仅用于账号识别与订单通知，不向第三方提供。</p>', '隐私政策');
    termsCur = (await adminApi('/admin/terms')).body;
    const baseAgreementVer = termsCur.current.agreement.version_no;
    const basePrivacyVer = termsCur.current.privacy.version_no;

    // ================= 1. 列表 / 首页保护 / 新建草稿 404 =================
    {
      const p = adminPage;
      await p.goto(`${ADMIN}/#dec-pages`, { waitUntil: 'networkidle' });
      await p.waitForSelector('[data-testid="pages-table"]');
      const homeRow = p.locator(`[data-testid="page-row"][data-page-id="${homeId}"]`);
      assert((await homeRow.locator('[data-testid="builtin-chip"]').innerText()).includes('内置'), '首页应有「内置」标记');
      // 下线/删除已收进行内「更多」菜单，需先展开菜单再断言禁用态
      await homeRow.locator(`[data-testid="page-more-btn-${homeId}"]`).click();
      await p.waitForSelector(`[data-testid="page-more-menu-${homeId}"]`);
      assert(await homeRow.locator('[data-testid="page-offline-btn"]').isDisabled(), '首页下线按钮必须禁用');
      assert(await homeRow.locator('[data-testid="page-delete-btn"]').isDisabled(), '首页删除按钮必须禁用');
      await p.keyboard.press('Escape');
      await p.waitForSelector(`[data-testid="page-more-menu-${homeId}"]`, { state: 'detached' });
      await auditVisual(p, 'admin-06-pages', '[data-testid="pages-page"]');
      await shootAdmin(p, '06-admin-pages.png');

      const offApi = await adminApi(`/admin/pages/${homeId}/offline`, 'POST', {});
      const delApi = await adminApi(`/admin/pages/${homeId}`, 'DELETE');
      assert(offApi.status === 400 && offApi.body.code === 'HOME_PAGE_PROTECTED', `首页下线接口应 400 HOME_PAGE_PROTECTED，实际 ${offApi.status} ${offApi.body.code}`);
      assert(delApi.status === 400 && delApi.body.code === 'HOME_PAGE_PROTECTED', `首页删除接口应 400 HOME_PAGE_PROTECTED，实际 ${delApi.status} ${delApi.body.code}`);

      await p.click('[data-testid="create-page-btn"]');
      await p.waitForSelector('[data-testid="create-page-modal"]');
      await p.fill('[data-testid="new-page-name"]', `E2E06双十二活动页${runTag.slice(-4)}`);
      await p.click('[data-testid="confirm-create-page"]');
      await p.waitForSelector('[data-testid="editor-page"]', { timeout: 15000 });
      const m = p.url().match(/id=(\d+)/);
      const id = Number(m[1]);
      createdPageIds.add(id);
      const pubCheck = await mpApi('GET', `/api/page/${id}`);
      assert(pubCheck.status === 404 && pubCheck.body.code === 'PAGE_NOT_PUBLISHED', `草稿页小程序应 404 PAGE_NOT_PUBLISHED，实际 ${pubCheck.status} ${pubCheck.body.code}`);
      pass(`[06] DEC-N-01/N-16/E-20 新建页面默认草稿且小程序 404 不可访问；首页内置标记且删除/下线禁用、接口 400 HOME_PAGE_PROTECTED`);
    }

    // ================= 2. 编辑器七类区块 / 05与01选择 / 排序删除 / 自动保存 =================
    const mainPageId = Number(adminPage.url().match(/id=(\d+)/)[1]);
    {
      const p = adminPage;
      // 添加轮播 + 05 素材选择 3 图
      await p.click('[data-testid="add-block-btn"]');
      await p.click('[data-testid="block-lib-banner"]');
      await p.click('[data-testid="block-lib-confirm"]');
      await p.click('[data-testid="banner-pick-images"]');
      const pickedBannerIds = await pickInAssetPicker(p, 3);
      assert(pickedBannerIds.length === 3, '05 选择器应选中 3 张轮播图');
      await p.fill('[data-testid="banner-interval"]', '5');

      // 商品区块 + 01 商品选择 6 个
      await p.click('[data-testid="add-block-btn"]');
      await p.click('[data-testid="block-lib-goods"]');
      await p.click('[data-testid="block-lib-confirm"]');
      await p.click('[data-testid="goods-open-picker"]');
      // UX8：商品区块改用统一商品选择器（多选，上限 30），旧 ProductPickerDialog 已删除
      await p.waitForSelector('[data-testid="product-selector-dialog"]');
      await p.waitForSelector('[data-testid="product-selector-list"] [data-testid^="product-selector-row-"]');
      for (let i = 0; i < 6; i++) await p.locator('[data-testid="product-selector-list"] [data-testid^="product-selector-row-"]').nth(i).click();
      assert((await p.locator('[data-testid="product-selector-selected"] [data-testid^="product-selector-selected-"]').count()) === 6, '统一选择器已选区应按顺序保留 6 个商品');
      await p.click('[data-testid="product-selector-confirm"]');
      await p.waitForSelector('[data-testid="product-selector-dialog"]', { state: 'detached' });
      assert(await p.locator('[data-testid="goods-selected-list"] .dec-chip-row').count() === 6, '手动商品区块应选 6 个商品');

      // 分类导航 + 01 分类选择 2 个 + 05 图标
      await p.click('[data-testid="add-block-btn"]');
      await p.click('[data-testid="block-lib-category"]');
      await p.click('[data-testid="block-lib-confirm"]');
      await p.click('[data-testid="category-open-picker"]');
      await p.waitForSelector('[data-testid="category-picker-list"] .dec-picker-row');
      await p.locator('[data-testid="category-picker-list"] .dec-picker-row').nth(0).click();
      await p.locator('[data-testid="category-picker-list"] .dec-picker-row').nth(1).click();
      await p.click('[data-testid="category-picker-confirm"]');
      for (const idx of [0, 1]) {
        await p.click(`[data-testid="category-icon-btn-${idx}"]`);
        await pickInAssetPicker(p, 1, true);
      }

      // 公告 + 富文本（粘贴 script 客户端预览过滤）
      await p.click('[data-testid="add-block-btn"]');
      await p.click('[data-testid="block-lib-notice"]');
      await p.click('[data-testid="block-lib-confirm"]');
      await p.fill('[data-testid="notice-text"]', '初始公告文案');

      await p.click('[data-testid="add-block-btn"]');
      await p.click('[data-testid="block-lib-richtext"]');
      await p.click('[data-testid="block-lib-confirm"]');
      await p.fill('[data-testid="richtext-html"]', '<p>品牌故事正文</p><script>window.__xssAdmin=1</script>');
      const previewHtml = await p.locator('[data-testid="prop-panel"] .dec-rich').innerHTML();
      assert(!previewHtml.includes('<script') && previewHtml.includes('品牌故事正文'), '富文本预览必须过滤 script 并保留正文');

      assert(await p.locator('[data-testid="structure-item"]').count() === 5, '编辑器应有 5 个区块');
      // 下移第 1 个区块：banner 0 移到 index 1（上移/下移已收进左栏「更多」菜单，需先展开）
      await p.click('[data-testid="block-more-0"]');
      await p.waitForSelector('[data-testid="block-more-menu-0"]');
      await p.click('[data-testid="block-down-0"]');
      await p.waitForTimeout(150);
      const structTypes = await p.locator('[data-testid="structure-item"]').evaluateAll((els) => els.map((e) => e.getAttribute('data-block-type')));
      assert(JSON.stringify(structTypes) === JSON.stringify(['goods', 'banner', 'category', 'notice', 'richtext']), `下移后结构顺序错误：${structTypes.join(',')}`);
      const canvasTypes = await p.locator('[data-testid="canvas-block"]').evaluateAll((els) => els.map((e) => e.getAttribute('data-block-type')));
      assert(JSON.stringify(canvasTypes) === JSON.stringify(structTypes), `画布渲染顺序与结构不一致：${canvasTypes.join(',')}`);

      // 删除第 3 个区块（index 2，category），二次确认后剩 4 个（删除已收进左栏「更多」菜单，需先展开）
      await p.click('[data-testid="block-more-2"]');
      await p.waitForSelector('[data-testid="block-more-menu-2"]');
      await p.click('[data-testid="block-remove-2"]');
      await p.waitForSelector('[data-testid="delete-block-modal"]');
      assert((await p.textContent('[data-testid="delete-block-modal"]')).includes('仅从当前草稿移除'), '删除区块弹层需提示仅影响当前草稿');
      await p.click('[data-testid="confirm-delete-block"]');
      const afterDelTypes = await p.locator('[data-testid="structure-item"]').evaluateAll((els) => els.map((e) => e.getAttribute('data-block-type')));
      assert(JSON.stringify(afterDelTypes) === JSON.stringify(['goods', 'banner', 'notice', 'richtext']), `删除后剩余区块错误：${afterDelTypes.join(',')}`);
      await auditVisual(p, 'admin-06-editor', '[data-testid="editor-page"]');
      await shootAdmin(p, '06-admin-editor.png');

      // 等待自动保存落库，线上仍无发布版本（DEC-PAGE-04）
      await p.waitForFunction(() => document.querySelector('[data-testid="autosave-status"]')?.textContent?.includes('草稿已自动保存'), null, { timeout: 10000 });
      let detail = (await adminApi(`/admin/pages/${mainPageId}`)).body;
      assert(detail.blocks.length === 4 && detail.published_version_no === null, `草稿保存不应发布上线：blocks=${detail.blocks.length} ver=${detail.published_version_no}`);

      // DEC-N-15 自动保存后未手动保存重新进入仍保留
      await p.locator('[data-testid="structure-item"]').nth(2).click(); // 选中 notice
      await p.fill('[data-testid="notice-text"]', '两秒自动保存公告文案');
      await p.waitForTimeout(2500);
      await p.goto('about:blank');
      await p.goto(`${ADMIN}/#dec-editor?id=${mainPageId}`, { waitUntil: 'networkidle' });
      await p.waitForSelector('[data-testid="editor-page"]');
      await p.locator('[data-testid="structure-item"]').nth(2).click();
      assert((await p.inputValue('[data-testid="notice-text"]')) === '两秒自动保存公告文案', '2 秒自动保存草稿重新进入后应保留');
      detail = (await adminApi(`/admin/pages/${mainPageId}`)).body;
      assert(detail.published_version_no === null, '自动保存后线上仍未发布');
      pass(`[06] DEC-BLK-01/03/08/10 N-10/N-11/N-12/N-15 编辑器七类区块增删排序、05选图与01选品分类、2秒自动保存且线上不变`);
    }

    // ================= 3. 直接发布以最新草稿为准 + 草稿不影响线上 + v1/v2 =================
    {
      const p = adminPage;
      await p.fill('[data-testid="notice-text"]', '直接发布的新公告V1');
      // 不手动保存直接发布（DEC-N-14）
      await p.click('[data-testid="publish-btn"]');
      await p.waitForSelector('[data-testid="publish-modal"]');
      assert((await p.textContent('[data-testid="publish-check-summary"]')).includes('通过'), '发布确认弹层应展示发布校验结果');
      await p.click('[data-testid="confirm-publish-btn"]');
      await p.waitForSelector('[data-testid="publish-modal"]', { state: 'detached', timeout: 20000 });
      await p.waitForTimeout(400);
      const d1 = (await adminApi(`/admin/pages/${mainPageId}`)).body;
      assert(d1.status === 'published' && d1.published_version_no === 1 && d1.has_unpublished === false, `直接发布应生成 v1 且清零未发布修改：${JSON.stringify(d1)}`);
      const mp1 = await mpApi('GET', `/api/page/${mainPageId}`);
      assert(mp1.status === 200 && mp1.body.version_no === 1, `小程序应读到 v1：${mp1.status}`);

      // 修改草稿保存不改线上（DEC-PAGE-04 / BR-PAGE-02），再发布 v2（DEC-N-03）
      await p.locator('[data-testid="structure-item"]').nth(2).click();
      await p.fill('[data-testid="notice-text"]', 'v2 草稿修改公告');
      await p.click('[data-testid="save-draft-btn"]');
      await p.waitForFunction(() => document.querySelector('[data-testid="autosave-status"]')?.textContent?.includes('草稿已自动保存'), null, { timeout: 10000 });
      const dDraft = (await adminApi(`/admin/pages/${mainPageId}`)).body;
      assert(dDraft.published_version_no === 1 && dDraft.has_unpublished === true, '保存草稿后应标记 has_unpublished 且线上版本仍为 v1');
      const mpOnlineV1 = await mpApi('GET', `/api/page/${mainPageId}`);
      assert(JSON.stringify(mpOnlineV1.body.blocks).includes('直接发布的新公告V1') && !JSON.stringify(mpOnlineV1.body.blocks).includes('v2 草稿修改公告'), '保存草稿不得改变小程序线上内容');

      // A3 预览标注未发布 + 线上快照对比（预览入口为 target="_blank"，需在新标签页上断言）
      const [previewTab] = await Promise.all([
        adminCtx.waitForEvent('page'),
        p.click('[data-testid="editor-preview-btn"]'),
      ]);
      await previewTab.waitForSelector('[data-testid="preview-page"]');
      assert((await previewTab.textContent('[data-testid="preview-badge"]')).includes('未发布'), '草稿预览必须标注未发布');
      assert((await previewTab.textContent('[data-testid="preview-canvas"]')).includes('v2 草稿修改公告'), '草稿预览应显示最新草稿文本');
      await previewTab.click('[data-testid="preview-mode-online"]');
      await previewTab.waitForTimeout(700);
      assert((await previewTab.textContent('[data-testid="preview-canvas"]')).includes('直接发布的新公告V1'), '线上快照预览应显示 v1 内容');
      await auditVisual(previewTab, 'admin-06-preview', '[data-testid="preview-page"]');
      await previewTab.close();

      await p.goto(`${ADMIN}/#dec-editor?id=${mainPageId}`, { waitUntil: 'networkidle' });
      await p.waitForSelector('[data-testid="publish-btn"]');
      await p.click('[data-testid="publish-btn"]');
      await p.waitForSelector('[data-testid="publish-modal"]');
      await p.click('[data-testid="confirm-publish-btn"]');
      await p.waitForSelector('[data-testid="publish-modal"]', { state: 'detached', timeout: 20000 });
      const mp2 = await mpApi('GET', `/api/page/${mainPageId}`);
      assert(mp2.body.version_no === 2 && JSON.stringify(mp2.body.blocks).includes('v2 草稿修改公告'), '再次发布后线上应为 v2 新内容');
      const vers = (await adminApi(`/admin/pages/${mainPageId}/versions`)).body.versions;
      assert(vers.map((v) => v.version_no).sort((a, b) => a - b).join(',') === '1,2', '版本列表应保留 v1 与 v2');
      pass(`[06] DEC-PAGE-04/05/07/11 N-02/N-03/N-14 保存草稿不改线上，直接发布以最新草稿生成 v1/v2，预览标注未发布`);
    }

    // ================= 4. 版本保留 5 个与 UI 回滚生效 =================
    {
      for (let i = 0; i < 4; i++) {
        const cur = (await adminApi(`/admin/pages/${mainPageId}`)).body;
        const blocks = cur.blocks.map((b) => b.type === 'notice' ? { ...b, props: { ...b.props, text: `连续发布第 ${i + 3} 版公告` } } : b);
        await saveAndPublish(mainPageId, blocks);
      }
      const verList = (await adminApi(`/admin/pages/${mainPageId}/versions`)).body.versions;
      assert(verList.length === 5 && Math.min(...verList.map((v) => v.version_no)) === 2, `仅保留最近 5 版且 v1 被清理：${verList.map((v) => v.version_no).join(',')}`);

      // 目标选最老保留版本（v2，notice 为 v2 草稿修改公告）
      const oldest = verList[verList.length - 1];
      const expectedNotice = (oldest.snapshot.blocks || []).find((b) => b.type === 'notice')?.props?.text;
      const p = adminPage;
      await p.goto(`${ADMIN}/#dec-editor?id=${mainPageId}`, { waitUntil: 'networkidle' });
      await p.click('[data-testid="open-versions-btn"]');
      await p.waitForSelector('[data-testid="versions-modal"]');
      await p.waitForFunction(() => document.querySelectorAll('[data-testid="version-item"]').length === 5, null, { timeout: 10000 });
      assert(await p.locator('[data-testid="version-item"]').count() === 5, '版本历史弹层应只展示 5 个版本');
      await p.click(`[data-testid="rollback-version-btn"][data-version-no="${oldest.version_no}"]`);
      assert((await p.textContent('[data-testid="versions-modal"]')).includes(`${oldest.block_count} 个区块`), '回滚确认弹层应展示目标版本区块数（DEC-VER-04）');
      await p.click('[data-testid="confirm-rollback-btn"]');
      await p.waitForSelector('[data-testid="versions-modal"]', { state: 'detached', timeout: 20000 });
      const afterRb = (await mpApi('GET', `/api/page/${mainPageId}`)).body;
      assert(afterRb.version_no > 6 && JSON.stringify(afterRb.blocks).includes(expectedNotice), `回滚应立即生效并生成新版本：v${afterRb.version_no}`);

      const curNow = (await adminApi(`/admin/pages/${mainPageId}`)).body;
      const rbCurrent = await adminApi(`/admin/pages/${mainPageId}/rollback`, 'POST', { version_no: curNow.published_version_no });
      assert(rbCurrent.status === 400 && rbCurrent.body.code === 'VERSION_IS_CURRENT', `回滚当前线上版本应 400 VERSION_IS_CURRENT，实际 ${rbCurrent.status}`);
      const rbMissing = await adminApi(`/admin/pages/${mainPageId}/rollback`, 'POST', { version_no: 99999 });
      assert(rbMissing.status === 404 && rbMissing.body.code === 'VERSION_NOT_FOUND', `回滚不存在版本应 404 VERSION_NOT_FOUND，实际 ${rbMissing.status}`);
      pass(`[06] DEC-VER-01/02/03/04 N-04/N-05 E-03/E-04 每页保留最近 5 版、UI 回滚立即生效生成新版本，当前版本/不存在版本回滚被拒`);
    }

    // ================= 5. 区块 20 上限与页面 20 页上限 =================
    {
      const twentyBlocks = Array.from({ length: 20 }, (_, i) => ({ type: 'notice', props: { text: `公告 ${i}`, mode: 'scroll' } }));
      const p21 = await adminApi(`/admin/pages/${mainPageId}`, 'PATCH', { blocks: [...twentyBlocks, { type: 'notice', props: { text: '第21' } }] });
      assert(p21.status === 400 && p21.body.code === 'BLOCK_LIMIT', `第 21 个区块保存应 400 BLOCK_LIMIT，实际 ${p21.status} ${p21.body.code}`);

      // UI 20 个区块上限提示与禁用
      const limitPage = await createPageApi(`E2E06上限页${runTag.slice(-3)}`);
      await adminApi(`/admin/pages/${limitPage.id}`, 'PATCH', { blocks: twentyBlocks });
      const { page: lp, context: lc } = await openAdminPage(browser, `/admin/decoration/edit?id=${limitPage.id}`);
      await lp.waitForSelector('[data-testid="editor-page"]');
      assert(await lp.locator('[data-testid="add-block-btn"]').isDisabled(), '满 20 个区块时添加按钮应禁用');
      assert((await lp.textContent('[data-testid="add-block-btn"]')).includes('20 / 20'), '添加按钮应提示已达 20 上限');
      await lc.close();

      // 补足页面到 20 后验证 UI 与 API 的 PAGE_LIMIT，最后清理补齐页
      const listNow = (await adminApi('/admin/pages?page_size=50')).body;
      const fillerIds = [];
      const need = 20 - listNow.total;
      for (let i = 0; i < need; i++) {
        const r = await createPageApi(`E2E06Limit${i}`);
        fillerIds.push(r.id);
      }
      try {
        await adminPage.goto(`${ADMIN}/#dec-pages`, { waitUntil: 'networkidle' });
        await adminPage.waitForSelector('[data-testid="create-page-btn"]');
        await adminPage.click('[data-testid="create-page-btn"]');
        await adminPage.fill('[data-testid="new-page-name"]', `E2E06超额${runTag.slice(-3)}`);
        await adminPage.click('[data-testid="confirm-create-page"]');
        await adminPage.waitForSelector('[data-testid="new-page-error"]');
        assert((await adminPage.textContent('[data-testid="new-page-error"]')).includes('PAGE_LIMIT'), '满 20 页新建 UI 必须展示 PAGE_LIMIT 错误');
        await adminPage.click('[data-testid="create-page-modal"] .dialog-close');
        await adminPage.waitForSelector('[data-testid="create-page-modal"]', { state: 'detached' });
      } finally {
        for (const fid of fillerIds) await adminApi(`/admin/pages/${fid}`, 'DELETE').catch(() => {});
      }
      const totalAfterClean = (await adminApi('/admin/pages?page_size=1')).body.total;
      assert(totalAfterClean < 20, '清理 PAGE_LIMIT 补齐页后应恢复页面名额');
      pass(`[06] DEC-BLK-09 / E-13 / E-19 单页 20 区块（400 BLOCK_LIMIT）与 20 页总数（UI+接口 400 PAGE_LIMIT）上限生效且不插入`);
    }

    // ================= 6. 自动保存网络中断「草稿未保存」与恢复重试（E-21） =================
    {
      const p = adminPage;
      await p.goto(`${ADMIN}/#dec-editor?id=${mainPageId}`, { waitUntil: 'networkidle' });
      await p.waitForSelector('[data-testid="editor-page"]');
      const pubBefore = (await mpApi('GET', `/api/page/${mainPageId}`)).body.version_no;
      await p.route(`**/admin/pages/${mainPageId}`, async (route) => {
        if (route.request().method() === 'PATCH') await route.abort('failed');
        else await route.continue();
      });
      await p.locator('[data-testid="structure-item"]').nth(2).click();
      await p.fill('[data-testid="notice-text"]', '断网期间保留的草稿修改');
      await p.waitForSelector('[data-testid="autosave-error-banner"]', { timeout: 12000 });
      assert((await p.textContent('[data-testid="autosave-error-banner"]')).includes('草稿未保存'), '断网时顶部应提示「草稿未保存」');
      const onlineWhileOffline = (await mpApi('GET', `/api/page/${mainPageId}`)).body.version_no;
      assert(onlineWhileOffline === pubBefore, '断网保存失败时线上版本不得变化');

      await p.unroute(`**/admin/pages/${mainPageId}`);
      await p.click('[data-testid="autosave-retry-btn"]');
      await p.waitForFunction(() => document.querySelector('[data-testid="autosave-status"]')?.textContent?.includes('草稿已自动保存'), null, { timeout: 10000 });
      const serverDraft = (await adminApi(`/admin/pages/${mainPageId}`)).body;
      assert(serverDraft.blocks.some((b) => b.props?.text === '断网期间保留的草稿修改'), '网络恢复重试后草稿应保存到服务端');
      assert(serverDraft.published_version_no === pubBefore, '重试保存草稿后线上版本仍不变');
      pass(`[06] DEC-E-21 / BR-PAGE-09 自动保存断网提示「草稿未保存」保留本地修改，恢复后重试成功且线上不变`);
    }

    // ================= 7. 权限码 403（read / publish / shop:manage）与失败日志 =================
    {
      // 无 decoration:read 直接进入后台路由 → 403 页
      const noRead = await makeAdminWithPerms('无装修读权限', ['asset:read']);
      const { page: p403, context: c403 } = await makeAuthedAdminPage(noRead, '#dec-pages');
      await p403.waitForSelector('[data-testid="forbidden-card"]', { timeout: 15000 });
      assert(!(await p403.locator('[data-testid="nav-menu-decoration"]').count()) && !(await p403.locator('[data-testid="tab-dec-pages"]').count()), '无 decoration:read 角色一级菜单与页签均不展示装修入口');
      await c403.close();

      // 有 read/edit 无 publish 与 shop:manage
      const editOnly = await makeAdminWithPerms('仅草稿编辑', ['decoration:read', 'decoration:edit']);
      const draft = await createPageApi(`E2E06权限草稿${runTag.slice(-3)}`);
      await adminApi(`/admin/pages/${draft.id}`, 'PATCH', { blocks: basicBlocks('权限草稿内容') });
      const { page: pe, context: ce } = await makeAuthedAdminPage(editOnly, `/admin/decoration/edit?id=${draft.id}`);
      await pe.waitForSelector('[data-testid="editor-page"]');
      assert(await pe.locator('[data-testid="publish-btn"]').isDisabled(), '无 decoration:publish 账号发布按钮必须禁用');
      assert((await pe.locator('[data-testid="publish-perm-hint"]').count()) === 1, '应展示发布权限说明标签');

      const shopBefore = (await adminApi('/admin/shop')).body;
      const subToken = editOnly.token;
      const pub403 = await adminApi(`/admin/pages/${draft.id}/publish`, 'POST', {}, subToken);
      assert(pub403.status === 403 && pub403.body.code === 'FORBIDDEN', `无 publish 权限发布接口应 403 FORBIDDEN，实际 ${pub403.status}`);
      const shop403 = await adminApi('/admin/shop', 'PATCH', { name: '越权修改店名' }, subToken);
      assert(shop403.status === 403 && shop403.body.code === 'FORBIDDEN', `无 shop:manage 修改店铺应 403，实际 ${shop403.status}`);
      const terms403 = await adminApi('/admin/terms', 'POST', { doc_type: 'agreement', content: '越权条款' }, subToken);
      assert(terms403.status === 403, `无 shop:manage 发布条款应 403，实际 ${terms403.status}`);
      assert((await adminApi(`/admin/pages/${draft.id}`)).body.status === 'draft', '403 后页面仍为草稿');
      assert((await adminApi('/admin/shop')).body.name === shopBefore.name, '403 后店铺信息保持不变');

      // 店铺页按钮禁用 + 权限提示
      await pe.goto(`${ADMIN}/#dec-shop`, { waitUntil: 'networkidle' });
      await pe.waitForSelector('[data-testid="shop-page"]');
      assert(await pe.locator('[data-testid="shop-save-btn"]').isDisabled(), '无 shop:manage 店铺保存按钮禁用');
      const shopPermBanner = await pe.locator('[data-testid="shop-perm-banner"]').innerText();
      assert(shopPermBanner.includes('只有查看权限') && shopPermBanner.includes('无法修改店铺信息') && !shopPermBanner.includes('shop:manage'), `店铺页应以商户可读文案提示权限不足且不含权限码，实际 ${shopPermBanner}`);
      await ce.close();

      const failLogs = await adminApi('/admin/settings/logs?module=decoration&result=0&page_size=20');
      assert(failLogs.status === 200 && failLogs.body.items.some((l) => l.result === 0), '403 拒绝必须写入 decoration 失败操作日志');
      pass(`[06] DEC-BR-AUTH / E-11 / E-12 权限码分离：缺 decoration:read 进 403 页，缺 publish/shop:manage 按钮禁用与真实 403、数据不变且写失败日志`);
    }

    // ================= 8. 发布幂等键与 409 PUBLISH_CONFLICT UI 冲突恢复 =================
    {
      const detail0 = (await adminApi(`/admin/pages/${mainPageId}`)).body;
      const baseV = detail0.published_version_no;
      const idem = `e2e06_idem_${runTag}`;
      const p1 = await adminApi(`/admin/pages/${mainPageId}/publish`, 'POST', { base_version: baseV, idempotency_key: idem });
      assert(p1.status === 200 && p1.body.version_no === baseV + 1, `首次发布应生成 v${baseV + 1}：${JSON.stringify(p1.body)}`);
      const p2 = await adminApi(`/admin/pages/${mainPageId}/publish`, 'POST', { base_version: baseV, idempotency_key: idem });
      assert(p2.status === 200 && p2.body.version_no === p1.body.version_no, `相同 idempotency_key 重复发布应返回同一版本：${p2.body.version_no} vs ${p1.body.version_no}`);

      // UI 打开编辑器后线上被另一处推进 → 本地直接发布触发 409 弹层提示并同步重试成功
      const p = adminPage;
      await p.goto(`${ADMIN}/#dec-editor?id=${mainPageId}`, { waitUntil: 'networkidle' });
      await p.waitForSelector('[data-testid="editor-page"]');
      await p.waitForTimeout(300);
      // 外部先推进线上版本（不走本编辑器 base_version）
      await saveAndPublish(mainPageId, (await adminApi(`/admin/pages/${mainPageId}`)).body.blocks.map((b) => b.type === 'notice' ? { ...b, props: { ...b.props, text: '外部并发先发布版本' } } : b));

      // 本地修改产生脏草稿并点击直接发布（flushDraft 仅写草稿不改 base_version）
      await p.locator('[data-testid="structure-item"]').nth(2).click();
      await p.fill('[data-testid="notice-text"]', '本地并发冲突草稿内容');
      await p.click('[data-testid="publish-btn"]');
      await p.waitForSelector('[data-testid="publish-modal"]');
      await p.click('[data-testid="confirm-publish-btn"]');
      await p.waitForSelector('[data-testid="publish-error"]', { timeout: 15000 });
      assert((await p.textContent('[data-testid="publish-error"]')).includes('PUBLISH_CONFLICT'), `冲突提示应含 PUBLISH_CONFLICT：${await p.textContent('[data-testid="publish-error"]')}`);
      await p.click('[data-testid="publish-conflict-refresh"]');
      await p.waitForSelector('[data-testid="publish-info"]');
      await p.click('[data-testid="confirm-publish-btn"]');
      await p.waitForSelector('[data-testid="publish-modal"]', { state: 'detached', timeout: 15000 });
      const finalMp = (await mpApi('GET', `/api/page/${mainPageId}`)).body;
      assert(JSON.stringify(finalMp.blocks).includes('本地并发冲突草稿内容'), '同步最新基准并重试后应发布本地最新草稿内容');
      const allVersions = (await adminApi(`/admin/pages/${mainPageId}/versions`)).body.versions.map((v) => v.version_no);
      assert(new Set(allVersions).size === allVersions.length, '并发与重试后版本号不得重复');
      pass(`[06] DEC-E-16 / BR-VER-05 发布幂等键幂等与乐观锁 409 PUBLISH_CONFLICT 弹层提示、同步最新状态后重试成功`);
    }

    // ================= 9. 05 素材引用 +1、草稿∪线上引用保护与删除 409 UI 提示与跳转 =================
    {
      const seedPng = fs.readdirSync(path.join(ROOT, 'admin-web/public/seed')).find((f) => f.endsWith('.png'));
      const buffer = fs.readFileSync(path.join(ROOT, 'admin-web/public/seed', seedPng));
      const assetName = `E2E06装饰素材${runTag}.png`;
      const ticket = (await adminApi('/admin/assets/upload-ticket', 'POST', { filename: assetName, size_bytes: buffer.length, mime: 'image/png', idempotency_key: `up06_${runTag}` })).body;
      assert(ticket.upload_url, `05 上传票据失败：${JSON.stringify(ticket)}`);
      const form = new FormData();
      for (const [k, v] of Object.entries(ticket.headers || {})) form.append(k, String(v));
      form.append('file', new Blob([buffer], { type: 'image/png' }), assetName);
      const up = await fetch(ticket.upload_url, { method: ticket.method || 'POST', body: form });
      assert(up.ok, `本地 OSS 上传失败：${up.status}`);
      const completed = await adminApi('/admin/assets', 'POST', { object_key: ticket.object_key, name: assetName, width: 800, height: 800, idempotency_key: ticket.idempotency_key || `up06_${runTag}` });
      assert(completed.status === 200 && completed.body.id, `05 完成入库失败：${JSON.stringify(completed.body)}`);
      const assetId = completed.body.id;
      tempAssetIds.add(assetId);

      let refPageId = null;
      try {
        const refPage = await createPageApi(`E2E06素材引用页${runTag.slice(-3)}`);
        refPageId = refPage.id;
        const bannerBlocks = [
          { type: 'banner', props: { images: [{ asset_id: assetId, url: completed.body.url }], interval_seconds: 4, height: 172 } },
          { type: 'notice', props: { text: '素材引用测试公告', mode: 'scroll' } },
        ];
        await adminApi(`/admin/pages/${refPageId}`, 'PATCH', { blocks: bannerBlocks });
        const afterDraftRef = (await adminApi(`/admin/assets/${assetId}`)).body.ref_count;
        assert(afterDraftRef >= 1, `DEC-N-12 选图保存后素材引用数应 +1，实际 ${afterDraftRef}`);

        // 发布后再从草稿移除图片：线上快照仍引用 → 05 删除仍 409
        await saveAndPublish(refPageId, bannerBlocks);
        await adminApi(`/admin/pages/${refPageId}`, 'PATCH', { blocks: [bannerBlocks[1]] });
        const unionRef = (await adminApi(`/admin/assets/${assetId}`)).body.ref_count;
        assert(unionRef >= 1, '草稿移除但线上仍引用时素材引用不得清零');

        const p = adminPage;
        await p.goto(`${ADMIN}/#/admin/assets`, { waitUntil: 'networkidle' });
        await p.waitForSelector('[data-testid="asset-keyword"]');
        await p.fill('[data-testid="asset-keyword"]', assetName);
        await p.waitForSelector(`[data-testid="asset-card-${assetId}"]`, { timeout: 15000 });
        await p.click(`[data-testid="asset-delete-${assetId}"]`);
        await p.waitForSelector('[data-testid="asset-delete-confirm-dialog"], [data-testid="asset-in-use-dialog"]', { timeout: 15000 });
        if (await p.locator('[data-testid="asset-delete-confirm-dialog"]').isVisible().catch(() => false)) {
          await p.click('[data-testid="asset-delete-confirm-btn"]');
          await p.waitForSelector('[data-testid="asset-in-use-dialog"]', { timeout: 15000 });
        }
        const dialogText = await p.textContent('[data-testid="asset-in-use-dialog"]');
        assert(dialogText.includes('素材已被引用') && dialogText.includes('无法删除') && dialogText.includes('请先替换或解除以下引用') && !dialogText.includes('ASSET_IN_USE') && !dialogText.includes('409'), `素材删除弹层应以商户可读文案提示且不含状态码与错误码：${dialogText.slice(0, 120)}`);
        await shootAdmin(p, '06-asset-409.png');

        // 点击引用来源跳转到 06 编辑器
        await p.locator('[data-testid="asset-in-use-dialog"] button[data-testid^="ref-jump-"]').first().click();
        await p.waitForSelector(`[data-testid="editor-page"]`, { timeout: 15000 });
        assert(p.url().includes(`id=${refPageId}`) || p.url().includes(`id%3D${refPageId}`) || p.url().includes(`id=${refPageId}`), `引用跳转应定位到装修页面编辑器，实际 ${p.url()}`);
        pass(`[06] DEC-N-12 / 05 禁删 素材引用 +1 与草稿∪线上引用保护，05 删除被装修引用素材返回 409 弹层并可跳回装修编辑器`);
      } finally {
        if (refPageId) await adminApi(`/admin/pages/${refPageId}`, 'DELETE').catch(() => {});
        const delAsset = await adminApi(`/admin/assets/${assetId}`, 'DELETE').catch(() => ({ status: 0 }));
        if (delAsset.status === 200) tempAssetIds.delete(assetId);
      }
    }

    // ================= 10. 导航草稿/发布分离、越界、缺图标与生效 =================
    {
      const p = adminPage;
      await p.goto(`${ADMIN}/#dec-nav`, { waitUntil: 'networkidle' });
      await p.waitForSelector('[data-testid="nav-page"]');
      await p.waitForFunction(() => !document.querySelector('[data-testid="nav-page"] .skeleton') || document.querySelectorAll('[data-testid="nav-item-row"]').length >= 0, null, { timeout: 8000 });
      await p.waitForTimeout(500);
      // 清空本地行直到 0 再构造 1 行测 1-tab 保存拒绝
      while (await p.locator('[data-testid="nav-item-row"]').count() > 0) {
        const lastIdx = (await p.locator('[data-testid="nav-item-row"]').count()) - 1;
        await p.click(`[data-testid="nav-del-${lastIdx}"]`);
        await p.waitForTimeout(40);
      }
      await p.click('[data-testid="nav-add-btn"]');
      await p.click('[data-testid="nav-save-btn"]');
      await p.waitForSelector('[data-testid="nav-error-banner"]');
      assert((await p.textContent('[data-testid="nav-error-banner"]')).includes('NAV_COUNT_INVALID'), '仅 1 个 tab 保存应返回 NAV_COUNT_INVALID');

      // 补至 5 个再添加第 6 个弹 M6 不插入
      while (await p.locator('[data-testid="nav-item-row"]').count() < 5) await p.click('[data-testid="nav-add-btn"]');
      await p.click('[data-testid="nav-add-btn"]');
      await p.waitForSelector('[data-testid="nav-limit-modal"]');
      assert((await p.textContent('[data-testid="nav-limit-message"]')).includes('NAV_COUNT_INVALID'), '第 6 个 tab 拦截弹层应含 NAV_COUNT_INVALID');
      await p.click('[data-testid="nav-limit-ok"]');
      assert(await p.locator('[data-testid="nav-item-row"]').count() === 5, '第 6 个 tab 不得插入列表');

      // 删到 4 个，测试缺图标发布 400 ICON_REQUIRED
      while (await p.locator('[data-testid="nav-item-row"]').count() > 4) {
        const lastIdx = (await p.locator('[data-testid="nav-item-row"]').count()) - 1;
        await p.click(`[data-testid="nav-del-${lastIdx}"]`);
        await p.waitForTimeout(40);
      }
      await p.click('[data-testid="nav-publish-btn"]');
      await p.click('[data-testid="confirm-publish-nav-btn"]');
      await p.waitForSelector('[data-testid="nav-error-banner"]');
      assert((await p.textContent('[data-testid="nav-error-banner"]')).includes('ICON_REQUIRED'), '缺图标发布导航应返回 ICON_REQUIRED');

      // 配置 4 个合法 tab（第 3 个文字超 6 字验证截断 warnings）
      const targetCfg = [
        { text: '首页', type: 'page', id: homeId },
        { text: '分类', type: 'category', id: enabledCats[0].id },
        { text: '社区与活动精选', type: 'community', id: null },
        { text: '我的', type: 'mine', id: null },
      ];
      for (let i = 0; i < 4; i++) {
        await p.fill(`[data-testid="nav-text-${i}"]`, targetCfg[i].text);
        await p.selectOption(`[data-testid="nav-type-${i}"]`, targetCfg[i].type);
        await p.waitForTimeout(60);
        if (targetCfg[i].id) await p.selectOption(`[data-testid="nav-target-${i}"]`, String(targetCfg[i].id));
        await p.click(`[data-testid="nav-icon-btn-${i}"]`);
        await pickInAssetPicker(p, 1, true);
      }
      await p.fill('[data-testid="nav-text-3"]', '我的草稿标');
      await p.click('[data-testid="nav-save-btn"]');
      await p.waitForSelector('[data-testid="nav-warnings"]');
      assert((await p.textContent('[data-testid="nav-warnings"]')).includes('截断'), '文字超 6 字保存应返回截断 warning');
      const navDraftSaved = (await adminApi('/admin/nav')).body;
      assert(navDraftSaved.items[2].text === '社区与活动精', `超 6 字服务端应截断为 6 字，实际 ${navDraftSaved.items[2].text}`);

      // 保存草稿未发布：小程序 /api/nav 仍是发布前配置
      const mpNavBeforePub = await mpApi('GET', '/api/nav');
      assert(!mpNavBeforePub.body.items.some((it) => it.text === '我的草稿标'), '导航草稿保存后小程序不得提前读取草稿 tab 文案（DEC-NAV-04）');

      await p.fill('[data-testid="nav-text-3"]', '我的');
      await p.click('[data-testid="nav-publish-btn"]');
      await p.waitForSelector('[data-testid="nav-publish-modal"]');
      await p.click('[data-testid="confirm-publish-nav-btn"]');
      await p.waitForSelector('[data-testid="nav-publish-modal"]', { state: 'detached', timeout: 15000 });
      const onlineNav = await mpApi('GET', '/api/nav');
      assert(onlineNav.status === 200 && onlineNav.body.fallback === false && onlineNav.body.items.length === 4, `发布导航后 /api/nav 应为 4 个生效 tab：${JSON.stringify(onlineNav.body.items.map((i) => i.text))}`);
      assert(onlineNav.body.items[2].text === '社区与活动精' && onlineNav.body.items[3].text === '我的', '小程序应读取截断后的 tab 文案与最新 tab3');

      // MP 底部导航渲染 4 个 tab
      await openMp(mp, '#dec1');
      await mp.waitForSelector('[data-testid="shared-tabbar"]');
      const tabTexts = await mp.locator('[data-testid="tabbar-item"]').allTextContents();
      assert(tabTexts.length === 4 && tabTexts[2].includes('社区与活动精') && tabTexts[3].includes('我的'), `小程序底部应展示 4 个 tab 文案：${tabTexts.join('/')}`);
      pass(`[06] DEC-NAV-01..05 N-06 E-05/E-06/E-07 底部导航草稿不提前生效、发布后小程序 4 tab 生效、越界与缺图标与超字截断提示`);
    }

    // ================= 11. 首页全区块渲染 / E-14 下架跳过 / E-15 券隐藏 / 草稿与下线 404 =================
    {
      // 找一个商品临时下架用于 E-14（结束后立即恢复上架）
      const offTarget = onSaleProducts[5];
      await adminApi(`/admin/products/${offTarget.id}/off-sale`, 'POST', {});
      const fiveOnSale = onSaleProducts.slice(0, 5).map((p) => p.id);
      const homeBlocks = [
        { type: 'banner', props: { images: activeAssets.slice(0, 3).map((a) => ({ asset_id: a.id, url: a.url })), interval_seconds: 4, height: 172 } },
        { type: 'notice', props: { text: 'E2E06 首页公告满99包邮', mode: 'scroll' } },
        { type: 'category', props: { items: enabledCats.slice(0, 4).map((c, i) => ({ category_id: c.id, name: c.name, icon_asset_id: activeAssets[i % activeAssets.length].id, icon_url: activeAssets[i % activeAssets.length].url })) } },
        { type: 'goods', props: { mode: 'manual', columns: 2, product_ids: [offTarget.id, ...fiveOnSale] } },
        { type: 'richtext', props: { html: '<p>HOPE 严选品质生活</p><script>window.__xssMp=1</script>' } },
        { type: 'coupon', props: { coupon_template_ids: [9901, 9902] } },
      ];
      try {
        const pr = await saveAndPublish(homeId, homeBlocks);
        assert(pr.status === 'published' || pr.block_count >= 5, '首页发布成功');
        await openMp(mp, '#dec1');
        await mp.waitForSelector('[data-testid="mp-goods-block"]');
        const renderedTypes = await mp.locator('[data-testid="home-scroll"] [data-block-type]').evaluateAll((els) => els.map((e) => e.getAttribute('data-block-type')));
        assert(JSON.stringify(renderedTypes) === JSON.stringify(['banner', 'notice', 'category', 'goods', 'richtext']), `MP 区块顺序或降级错误（券停用应整块隐藏）：${renderedTypes.join(',')}`);
        assert(await mp.locator('[data-testid="mp-banner"] [data-wxml-tag="swiper-item"]').count() === 3, '轮播应渲染 3 张');
        assert(await mp.locator('[data-testid="mp-goods-item"]').count() === 5, `含 1 个下架商品时小程序应跳过只展示 5 个，实际 ${await mp.locator('[data-testid="mp-goods-item"]').count()}`);
        const goodsIds = await mp.locator('[data-testid="mp-goods-item"]').evaluateAll((els) => els.map((e) => Number(e.getAttribute('data-goods-id'))));
        assert(!goodsIds.includes(offTarget.id) && JSON.stringify(goodsIds) === JSON.stringify(fiveOnSale), `MP 商品顺序应与上架商品一致：${goodsIds.join(',')}`);
        assert((await mp.textContent('[data-testid="mp-notice-text"]')).includes('E2E06 首页公告'), '公告文案应与发布一致');
        assert((await mp.locator('#mp-screen').innerText()).includes('HOPE 严选品质生活'), '富文本正文应渲染');
        const xssExecuted = await mp.evaluate(() => Boolean(window.__xssMp));
        assert(!xssExecuted && !(await mp.locator('#mp-screen script').count()), '富文本脚本不得执行（DEC-E-17）');
        await auditVisual(mp, 'mp-06-home', '#mp-screen');
        await shootPhone(mp, '06-mp-home-published.png');
        pass(`[06] DEC-N-02 / E-14 / E-15 / E-17 小程序按已发布顺序渲染轮播/公告/分类/商品/富文本，跳过下架商品、停用券整块隐藏、过滤脚本`);
      } finally {
        await adminApi(`/admin/products/${offTarget.id}/publish`, 'POST', {}).catch(() => {});
      }

      // 草稿与已下线页面在 MP 显示 404 不可访问状态且不渲染任何草稿内容（DEC-E-01 / E-02）
      const secretDraft = await createPageApi(`E2E06不可见草稿${runTag.slice(-3)}`);
      await adminApi(`/admin/pages/${secretDraft.id}`, 'PATCH', { blocks: [{ type: 'notice', props: { text: `SECRET_DRAFT_${runTag}`, mode: 'scroll' } }] });
      await openMp(mp, `#/pages/index/index?id=${secretDraft.id}`);
      await mp.waitForSelector('[data-testid="page-unpublished-state"]');
      assert((await mp.textContent('[data-testid="unpublished-code"]')).includes('PAGE_NOT_PUBLISHED'), '草稿页 MP 应显示 404 PAGE_NOT_PUBLISHED');
      assert(!(await mp.locator('#mp-screen').innerText()).includes(`SECRET_DRAFT_${runTag}`) && await mp.locator('[data-testid="mp-notice-block"]').count() === 0, '草稿内容不得在小程序出现（DEC-E-01）');

      // 已发布页面经 UI 下线后 MP 不可访问
      const pubPage = await createPageApi(`E2E06待下线${runTag.slice(-3)}`);
      await saveAndPublish(pubPage.id, [{ type: 'notice', props: { text: `ONLINE_WAS_${runTag}`, mode: 'scroll' } }]);
      assert((await mpApi('GET', `/api/page/${pubPage.id}`)).status === 200, '发布后可访问');
      await adminPage.goto(`${ADMIN}/#dec-pages`, { waitUntil: 'networkidle' });
      await adminPage.waitForSelector(`[data-testid="page-row"][data-page-id="${pubPage.id}"]`);
      // 下线已收进行内「更多」菜单，需先展开菜单再点击
      await adminPage.locator(`[data-testid="page-more-btn-${pubPage.id}"]`).click();
      await adminPage.waitForSelector(`[data-testid="page-more-menu-${pubPage.id}"]`);
      await adminPage.locator(`[data-testid="page-more-menu-${pubPage.id}"] [data-testid="page-offline-btn"]`).click();
      await adminPage.waitForSelector('[data-testid="offline-modal"]');
      await adminPage.click('[data-testid="confirm-offline-btn"]');
      await adminPage.waitForSelector('[data-testid="offline-modal"]', { state: 'detached' });
      await openMp(mp, `#/pages/index/index?id=${pubPage.id}`);
      await mp.waitForSelector('[data-testid="page-unpublished-state"]');
      assert(!(await mp.locator('#mp-screen').innerText()).includes(`ONLINE_WAS_${runTag}`), '已下线页面旧内容不得在小程序出现（DEC-E-02）');
      pass(`[06] DEC-PAGE-06 / E-01 / E-02 未发布草稿与已下线页面在小程序 404 降级不可见，绝不泄露草稿或未上线内容`);
    }

    // ================= 12. 主题全站即时生效（按钮/价格/选中态）与店铺信息即时更新 =================
    {
      const p = adminPage;
      await p.goto(`${ADMIN}/#dec-theme`, { waitUntil: 'networkidle' });
      await p.waitForSelector('[data-testid="theme-hex-input"]');
      await p.fill('[data-testid="theme-hex-input"]', '#FFF59D');
      assert(await p.locator('[data-testid="contrast-warning"]').count() === 1, '浅色主色对比度 <3:1 应提示可读性风险警告');
      await p.fill('[data-testid="theme-hex-input"]', '#GGGGGG');
      await p.click('[data-testid="theme-save-btn"]');
      await p.waitForSelector('[data-testid="theme-save-error"]');
      assert((await p.textContent('[data-testid="theme-save-error"]')).includes('COLOR_INVALID'), '非法 hex 应返回 COLOR_INVALID');

      await p.fill('[data-testid="theme-hex-input"]', '#C8102E');
      await p.click('[data-testid="theme-save-btn"]');
      await p.waitForSelector('[data-testid="theme-save-success"]');
      const th = (await adminApi('/admin/theme')).body;
      assert(th.primary_color === '#C8102E' && (await adminPage.textContent('[data-testid="derived-light"]')) === th.light_color, `主题保存后服务端派生色应与预览一致：${th.primary_color} / ${th.light_color}`);

      await openMp(mp, '#dec1');
      await mp.waitForSelector('[data-testid="mp-goods-price"]');
      const priceColor = await mp.locator('[data-testid="mp-goods-price"]').first().evaluate((e) => getComputedStyle(e).color);
      const activeTabColor = await mp.locator('[data-testid="tabbar-item"][data-active="true"]').last().evaluate((e) => getComputedStyle(e).color);
      const activeTabCount = await mp.locator('[data-testid="tabbar-item"].is-active').count();
      assert(priceColor === 'rgb(200, 16, 46)' && activeTabColor === 'rgb(29, 29, 31)' && activeTabCount === 1, `小程序价格应随主题换色且六页统一底栏选中态深色唯一高亮：price=${priceColor} tab=${activeTabColor} active=${activeTabCount}`);
      await shootPhone(mp, '06-mp-theme-red.png');

      // 恢复原主题并确认小程序同步恢复（无需重新发布页面）
      await adminApi('/admin/theme', 'POST', { primary_color: '#0071E3' });
      await openMp(mp, '#dec1');
      await mp.waitForSelector('[data-testid="mp-goods-price"]');
      const restoredColor = await mp.locator('[data-testid="mp-goods-price"]').first().evaluate((e) => getComputedStyle(e).color);
      assert(restoredColor !== 'rgb(200, 16, 46)', '主题恢复后小程序无需重新发布即同步恢复原色');

      // 店铺信息修改即时更新到 MP 店铺页
      const newIntro = `E2E06 店铺简介即时生效 ${runTag}`;
      await p.goto(`${ADMIN}/#dec-shop`, { waitUntil: 'networkidle' });
      await p.waitForSelector('[data-testid="shop-name-input"]');
      await p.fill('[data-testid="shop-intro-input"]', newIntro);
      await p.fill('[data-testid="shop-hours-input"]', '22:00-09:00');
      await p.click('[data-testid="shop-save-btn"]');
      assert(await p.locator('[data-testid="shop-error"]').count() === 1, '结束早于开始的营业时间前端预检应提示错误且不保存');
      assert((await adminApi('/admin/shop')).body.intro !== newIntro, '营业时间非法时店铺信息不变');

      await p.fill('[data-testid="shop-hours-input"]', '09:00-22:00');
      await p.fill('[data-testid="shop-phone-input"]', '400-820-1999');
      await p.click('[data-testid="shop-save-btn"]');
      await p.waitForSelector('[data-testid="shop-save-success"]');
      await openMp(mp, '#dec2');
      await mp.waitForSelector('[data-testid="shop-content"]');
      assert((await mp.textContent('[data-testid="shop-intro"]')) === newIntro, `MP 店铺简介应即时更新，实际 ${await mp.textContent('[data-testid="shop-intro"]')}`);
      assert((await mp.textContent('[data-testid="shop-phone"]')) === '400-820-1999', 'MP 客服电话应即时更新');
      await mp.click('[data-testid="shop-call-btn"]');
      await mp.waitForFunction(() => window.__lastPhoneCall === '400-820-1999', null, { timeout: 5000 });
      assert(await mp.evaluate(() => window.__lastPhoneCall) === '400-820-1999', '点击拨号应调用 wx.makePhoneCall 传入最新电话');
      await shootPhone(mp, '06-mp-shop-info.png');

      // MP 条款页双文档切换
      await openMp(mp, '#dec3');
      await mp.waitForSelector('[data-testid="mp-terms-content"]');
      await mp.click('[data-testid="terms-tab-privacy"]');
      await mp.waitForTimeout(200);
      assert((await mp.textContent('[data-testid="mp-terms-title"]')).includes('隐私'), '条款页切换到隐私政策应展示隐私标题');
      await auditVisual(mp, 'mp-06-shop-terms', '#mp-screen');

      // 恢复店铺原简介与电话
      await adminApi('/admin/shop', 'PATCH', { intro: shopOriginal.intro, service_phone: shopOriginal.service_phone, business_hours: shopOriginal.business_hours });
      pass(`[06] DEC-THM-01..04 / DEC-SHOP-01..04 N-07/N-08 E-08 主题非法 hex 保留原值、对比度警告、保存后小程序换色无需重发布；店铺信息保存即时更新`);
    }

    // ================= 13. 条款：登录勾选 403 引导、首次同意 login、分别同意与版本更新重同意、E-18 幂等、记录筛选 =================
    {
      // E-09 未勾选不可登录（按钮禁用）+ 网络层篡改 agreed_terms=false 触发真实服务端 403 后 UI 引导
      await openMp(mp, '#dec4', null);
      await mp.evaluate(() => window.localStorage.clear());
      await mp.goto('about:blank');
      await mp.goto(`${MP_PREVIEW}/#dec4`, { waitUntil: 'networkidle' });
      assert(await mp.isDisabled('[data-testid="login-phone-btn"]'), '默认未勾选条款时登录按钮禁用');
      await mp.fill('#mock-openid', `e2e06_403guide_${runTag}`);
      await mp.fill('#mock-phone', uniquePhone('138'));
      await mp.selectOption('#mock-phone-mode', 'ok');

      // 仅篡改发出请求体为未勾选（响应完全来自真实服务端），验证服务端 403 与前端引导面板
      await mp.route('**/mp/auth/login', async (route) => {
        const post = route.request().postDataJSON() || {};
        await route.continue({ postData: JSON.stringify({ ...post, agreed_terms: false, agreed_privacy: false }) });
      });
      await mp.click('[data-testid="agree-hit"]');
      assert((await mp.getAttribute('[data-testid="agree-terms"]', 'aria-checked')) === 'true', '勾选后协议应为已同意');
      assert((await mp.locator('[data-testid="agree-privacy"]').count()) === 0 && (await mp.locator('[data-testid="login-direct-btn"]').count()) === 0, 'v2 不得残留旧协议勾选框或直登按钮');
      await mp.click('[data-testid="login-phone-btn"]');
      await mp.waitForFunction(() => (document.querySelector('[data-testid="login-error"]')?.textContent || '').includes('协议已更新'), null, { timeout: 12000 });
      const guideText = await mp.textContent('[data-testid="login-error"]');
      assert(guideText.includes('协议已更新，请重新阅读并同意'), `403 TERMS_NOT_ACCEPTED 应展示协议更新重读提示：${guideText}`);
      assert((await mp.getAttribute('[data-testid="agree-terms"]', 'aria-checked')) !== 'true', '403 未同意条款后前端必须取消已勾选状态');
      assert(await mp.isDisabled('[data-testid="login-phone-btn"]') && (await mp.getAttribute('[data-testid="login-phone-btn"]', 'open-type')) === null, '403 取消勾选后登录按钮恢复 aria-disabled 禁用且无 open-type');
      assert((await mp.locator('[data-testid="login-terms-guide"]').count()) === 0, 'v2 旧 login-terms-guide 面板已移除不得残留');
      assert(!(await mp.locator('[data-testid="login-disabled-panel"]').count()), 'TERMS_NOT_ACCEPTED 不得误判为账号已被禁用');
      const tokenAfter403 = await mp.evaluate(() => window.localStorage.getItem('hope.mp.token') || '');
      assert(!tokenAfter403, '403 未同意条款后不得建立本地登录态');
      await mp.unroute('**/mp/auth/login');

      // 恢复未篡改请求重新勾选 → 首次登录成功且写入 source=login 同意记录
      await mp.click('[data-testid="agree-hit"]');
      assert((await mp.getAttribute('[data-testid="agree-terms"]', 'aria-checked')) === 'true', '重新勾选协议后应为已勾选');
      await mp.click('[data-testid="login-phone-btn"]');
      await mp.waitForFunction(() => Boolean(window.localStorage.getItem('hope.mp.token')), null, { timeout: 15000 });
      const firstToken = await mp.evaluate(() => window.localStorage.getItem('hope.mp.token'));
      const me1 = (await mpApi('GET', '/mp/me', undefined, firstToken)).body;
      const curTermsForUser = await mpApi('GET', '/api/terms/current', undefined, firstToken);
      assert(curTermsForUser.body.terms_required === false, '首次登录勾选后不应有未同意文档（自动按当前版本写 login 记录）');
      const loginConsents = (await adminApi(`/admin/terms/consents?doc_type=agreement&user=${encodeURIComponent(me1.user_no)}&page_size=20`)).body.items || [];
      assert(loginConsents.some((c) => c.source === 'login' && c.version_no === baseAgreementVer && c.ip), `首次登录同意记录应含 version=${baseAgreementVer}、IP 与 source=login，实际 ${JSON.stringify(loginConsents.slice(0, 2))}`);

      // E-18 重复上报同意幂等（直接对当前已同意版本连续上报 3 次仅 1 条）
      const agreeCur = (await adminApi('/admin/terms')).body.current.agreement;
      const beforeCount = (await adminApi(`/admin/terms/consents?version_id=${agreeCur.id}&user=${encodeURIComponent(me1.user_no)}`)).body.total;
      const repResults = await Promise.all([0, 1, 2].map(() => mpApi('POST', '/api/terms/consent', { doc_type: 'agreement', version_no: agreeCur.version_no, source: 'repeat_click' }, firstToken)));
      assert(repResults.every((r) => r.status === 200 && r.body.ok), '重复上报同意接口应全部成功（幂等返回原记录）');
      assert(new Set(repResults.map((r) => r.body.id)).size === 1, '重复上报返回的同意记录 ID 必须相同');
      const afterCount = (await adminApi(`/admin/terms/consents?version_id=${agreeCur.id}&user=${encodeURIComponent(me1.user_no)}`)).body.total;
      assert(afterCount === beforeCount, `同一用户同一版本重复上报不得新增记录（before=${beforeCount} after=${afterCount}）`);

      // 版本更新：协议与隐私均发布新版本 → 只同意协议时隐私仍待同意（N-17 / BR-TRM-08）
      // 管理后台 A7 富文本条款编辑与 M10 发布：空内容发布 400 TERMS_EMPTY 后再正常发布新版本
      await adminPage.goto(`${ADMIN}/#dec-terms`, { waitUntil: 'networkidle' });
      await adminPage.waitForSelector('[data-testid="terms-content-input"]');
      await adminPage.click('[data-testid="terms-publish-btn"]');
      await adminPage.waitForSelector('[data-testid="terms-publish-modal"]');
      await adminPage.fill('[data-testid="terms-content-input"]', '');
      await adminPage.click('[data-testid="confirm-publish-terms-btn"]');
      await adminPage.waitForSelector('[data-testid="terms-publish-error"]');
      assert((await adminPage.textContent('[data-testid="terms-publish-error"]')).includes('TERMS_EMPTY'), '空条款发布 UI 应展示 400 TERMS_EMPTY（E-10）');
      await adminPage.fill('[data-testid="terms-content-input"]', `<h3>重要变更</h3><p>协议更新规则：会员积分有效期与订单记录留存说明已调整（${runTag}）。</p>`);
      await adminPage.click('[data-testid="confirm-publish-terms-btn"]');
      await adminPage.waitForSelector('[data-testid="terms-publish-modal"]', { state: 'detached', timeout: 15000 });
      await adminPage.waitForSelector('[data-testid="terms-publish-success"]');
      assert((await adminPage.textContent('[data-testid="terms-publish-success"]')).includes('需重新同意'), 'M10 条款发布成功后应提示重新同意范围');
      await publishTermsAndGet('privacy', `<h3>隐私更新</h3><p>隐私政策新增收货地址保存期限与注销删除说明（${runTag}）。</p>`);
      await adminPage.goto(`${ADMIN}/#dec-terms`, { waitUntil: 'networkidle' });
      await adminPage.waitForSelector('[data-testid="terms-page"]');
      const curNowTerms = (await adminApi('/admin/terms')).body;
      assert(curNowTerms.current.agreement.version_no !== baseAgreementVer && curNowTerms.current.privacy.version_no !== basePrivacyVer, '条款新版本发布后两份文档各自 current 版本号均更新');

      // 部分同意：仅协议新版本
      const onlyA = await mpApi('POST', '/api/terms/consent', { doc_type: 'agreement', version_no: curNowTerms.current.agreement.version_no, source: 'version_update' }, firstToken);
      assert(onlyA.status === 200, '单独同意协议上报应成功');
      const afterPartial = await mpApi('GET', '/api/terms/current', undefined, firstToken);
      assert(afterPartial.body.terms_required === true && afterPartial.body.pending.includes('privacy') && !afterPartial.body.pending.includes('agreement'), `只同意协议后隐私仍为待同意（DEC-N-17）：${JSON.stringify(afterPartial.body.pending)}`);

      // 管理后台 M10 再发一版验证「需重新同意用户数」提示 → 然后 MP 弹窗显式重同意流程
      // 直接用 MP 首页弹窗完成隐私同意（DEC-N-09 弹窗再次同意）
      await openMp(mp, '#dec1', firstToken);
      await mp.waitForSelector('[data-testid="terms-update-modal"]');
      assert((await mp.locator('[data-testid="terms-modal-doc-privacy"] .dec-terms-checkbox.is-on').count()) === 0, '隐私未同意时弹窗勾选框应为未勾选');
      assert(await mp.isDisabled('[data-testid="terms-modal-submit"]'), '隐私未勾选时同意按钮禁用');
      await mp.click('[data-testid="terms-modal-doc-privacy"]');
      assert(!(await mp.isDisabled('[data-testid="terms-modal-submit"]')), '勾选隐私后同意按钮启用');
      await shootPhone(mp, '06-mp-terms-reconsent.png');
      await mp.click('[data-testid="terms-modal-submit"]');
      await mp.waitForSelector('[data-testid="terms-update-modal"]', { state: 'detached', timeout: 15000 });
      const afterFullConsent = await mpApi('GET', '/api/terms/current', undefined, firstToken);
      assert(afterFullConsent.body.terms_required === false, '两份当前版本均同意后 terms_required 应清除');
      const privConsents = (await adminApi(`/admin/terms/consents?doc_type=privacy&user=${encodeURIComponent(me1.user_no)}&page_size=20`)).body.items || [];
      assert(privConsents.some((c) => c.version_no === curNowTerms.current.privacy.version_no && c.source === 'version_update'), '弹窗同意记录应写入最新隐私版本与 source=version_update');

      // 管理后台 A8 同意记录页筛选（按文档/版本筛选与空态）
      await adminPage.goto(`${ADMIN}/#dec-consents`, { waitUntil: 'networkidle' });
      await adminPage.waitForSelector('[data-testid="consents-table"]');
      await adminPage.selectOption('[data-testid="consent-doc-filter"]', 'privacy');
      await adminPage.waitForTimeout(500);
      const docCells = await adminPage.locator('[data-testid="consents-table"] tbody tr td:nth-child(2)').allTextContents();
      assert(docCells.length > 0 && docCells.every((t) => t.includes('隐私政策')), '按隐私政策筛选后列表应只展示隐私记录');
      await adminPage.selectOption('[data-testid="consent-version-filter"]', String(curNowTerms.current.privacy.id));
      await adminPage.waitForTimeout(500);
      const verCells = await adminPage.locator('[data-testid="consent-version-cell"]').allTextContents();
      assert(verCells.some((t) => t.trim() === curNowTerms.current.privacy.version_no), '按版本筛选后应展示目标版本记录');
      await adminPage.fill('[data-testid="consent-user-input"]', `no_such_user_${runTag}`);
      await adminPage.click('[data-testid="consent-search-btn"]');
      await adminPage.waitForSelector('[data-testid="consents-empty"]');
      await adminPage.click('[data-testid="consent-reset-btn"]');
      await adminPage.waitForSelector('[data-testid="consents-table"]');
      await auditVisual(adminPage, 'admin-06-consents', '[data-testid="consents-page"]');
      pass(`[06] DEC-TRM-03/04/05/07 N-09/N-13/N-17/E-09/E-18 首次勾选 login 同意、403 引导不建会话、分别同意、版本更新弹窗重同意、重复上报幂等与记录筛选`);
    }

    // ================= 14. 未同意新版本限制下单 403 与引导弹窗（Q-05 / 下单门禁） =================
    {
      const gateUser = await makeMpUser('gate_order');
      await mpApi('POST', '/mp/addresses', { receiver: '测试收货', phone: gateUser.phone, province: '浙江省', city: '杭州市', district: '西湖区', detail: '文三路 90 号', is_default: true }, gateUser.token);
      // 确保该用户在旧版本已同意，然后发布新版本使其进入 pending
      await publishTermsAndGet('agreement', `<p>下单门禁测试版本：下单前须同意最新协议条款（${runTag}）。</p>`);
      const pendBefore = await mpApi('GET', '/api/terms/current', undefined, gateUser.token);
      assert(pendBefore.body.terms_required === true && pendBefore.body.pending.includes('agreement'), '发布新协议后用户应存在待同意文档');

      // 选一个有库存商品的 SKU
      const prodList = (await mpApi('GET', '/mp/products?status=on_sale&page=1&page_size=30')).body.items || [];
      let chosenPair = null;
      for (const p of prodList) {
        const d = (await mpApi('GET', `/mp/products/${p.id}`)).body;
        const sku = (d.skus || []).find((s) => s.available_stock !== 0);
        if (sku) { chosenPair = { id: p.id, skuId: sku.id }; break; }
      }
      assert(chosenPair, '未找到可下单 SKU');
      const addrList = (await mpApi('GET', '/mp/addresses', undefined, gateUser.token)).body.items || [];
      assert(addrList.length >= 1, '门禁测试用户地址应已创建');

      // 服务端直接下单被真实 403 TERMS_NOT_ACCEPTED 拒绝（不生成订单）
      const directOrder403 = await mpApi('POST', '/mp/orders', { sku_id: chosenPair.skuId, qty: 1, address_id: addrList[0].id, nonce: `gate_${nonce()}` }, gateUser.token);
      assert(directOrder403.status === 403 && directOrder403.body.code === 'TERMS_NOT_ACCEPTED', `未同意当前条款下单应返回真实 403 TERMS_NOT_ACCEPTED，实际 ${directOrder403.status} ${JSON.stringify(directOrder403.body).slice(0, 120)}`);

      // 小程序确认订单页点击提交弹出同意引导，同意后解除门禁
      await openMp(mp, `#/pages/order/confirm?id=${chosenPair.id}&sku_id=${chosenPair.skuId}`, gateUser.token);
      await mp.waitForSelector('[data-testid="confirm-submit-btn"]', { timeout: 15000 });
      await mp.waitForFunction(() => !document.querySelector('[data-testid="confirm-submit-btn"]')?.disabled, null, { timeout: 15000 });
      await mp.click('[data-testid="confirm-submit-btn"]');
      await mp.waitForSelector('[data-testid="terms-update-modal"]', { timeout: 12000 });
      assert((await mp.locator('[data-testid="terms-update-modal"]').getAttribute('data-order-gate')) === '1', '确认订单页应弹出条款门禁同意弹窗');

      // 未勾选按钮禁用；勾选协议后提交 → 弹窗关闭 → 再次提交不再触发 TERMS_NOT_ACCEPTED
      await mp.click('[data-testid="terms-modal-doc-agreement"]');
      await mp.click('[data-testid="terms-modal-submit"]');
      await mp.waitForSelector('[data-testid="terms-update-modal"]', { state: 'detached', timeout: 15000 });
      const afterAgreeTerms = await mpApi('GET', '/api/terms/current', undefined, gateUser.token);
      assert(afterAgreeTerms.body.terms_required === false, '确认页弹窗同意后待同意状态应清除');

      await mp.click('[data-testid="confirm-submit-btn"]');
      await mp.waitForTimeout(3500);
      const submitErr = (await mp.locator('[data-testid="confirm-submit-error"]').count()) ? await mp.textContent('[data-testid="confirm-submit-error"]') : '';
      assert(!submitErr.includes('TERMS_NOT_ACCEPTED'), `同意后再次提交不得再返回条款 403：${submitErr}`);
      assert((await mpApi('GET', '/api/terms/current', undefined, gateUser.token)).body.terms_required === false, '门禁已解除');
      pass(`[06] DEC-TRM-04 / Q-05 条款版本更新未同意前下单被真实 403 TERMS_NOT_ACCEPTED 拒绝，小程序弹窗引导同意后下单门禁解除`);
    }

    // ================= 15. A9 异常与边界态页与真实非破坏探测 =================
    {
      const p = adminPage;
      await p.goto(`${ADMIN}/#dec-states`, { waitUntil: 'networkidle' });
      await p.waitForSelector('[data-testid="states-page"]');
      const expectations = [
        ['probe-color-invalid', 'COLOR_INVALID'],
        ['probe-terms-empty', 'TERMS_EMPTY'],
        ['probe-home-protected', 'HOME_PAGE_PROTECTED'],
        ['probe-version-not-found', 'VERSION_NOT_FOUND'],
      ];
      for (const [testid, code] of expectations) {
        await p.click(`[data-testid="${testid}"]`);
        await p.waitForFunction((c) => document.querySelector('[data-testid="probe-result"]')?.textContent?.includes(c), code, { timeout: 10000 });
      }
      await auditVisual(p, 'admin-06-states', '[data-testid="states-page"]');
      await shootAdmin(p, '06-admin-states.png');
      assert(mpErrors.length === 0, `06 小程序预览不得出现未捕获异常：${mpErrors.join(' | ')}`);
      pass(`[06] A9 异常与边界态速查页与 4 类真实接口非破坏探测（COLOR_INVALID / TERMS_EMPTY / HOME_PAGE_PROTECTED / VERSION_NOT_FOUND）通过`);
    }

    // 收尾恢复一套干净的已发布首页装修供本地预览展示（不恢复空白避免演示空页）
    try {
      const showcaseBlocks = [
        { type: 'banner', props: { images: activeAssets.slice(0, 3).map((a) => ({ asset_id: a.id, url: a.url })), interval_seconds: 4, height: 172 } },
        { type: 'notice', props: { text: '全场满 99 包邮，会员日积分加倍', mode: 'scroll' } },
        { type: 'category', props: { items: enabledCats.slice(0, 4).map((c, i) => ({ category_id: c.id, name: c.name, icon_asset_id: activeAssets[i].id, icon_url: activeAssets[i].url })) } },
        { type: 'goods', props: { mode: 'manual', columns: 2, product_ids: onSaleProducts.slice(0, 6).map((p) => p.id) } },
      ];
      await saveAndPublish(homeId, showcaseBlocks).catch(() => {});
    } catch { /* ignore */ }
  } finally {
    for (const id of createdPageIds) await adminApi(`/admin/pages/${id}`, 'DELETE').catch(() => {});
    for (const aid of tempAssetIds) await adminApi(`/admin/assets/${aid}`, 'DELETE').catch(() => {});
    await adminApi('/admin/theme', 'POST', { primary_color: '#0071E3' }).catch(() => {});
    await adminApi('/admin/shop', 'PATCH', {
      name: shopOriginal.name,
      intro: shopOriginal.intro,
      service_phone: shopOriginal.service_phone,
      business_hours: shopOriginal.business_hours,
    }).catch(() => {});
    await adminPage.context().close().catch(() => {});
    await mpCtx.close().catch(() => {});
  }
}
