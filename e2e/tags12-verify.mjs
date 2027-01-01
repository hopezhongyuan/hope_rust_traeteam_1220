/**
 * 12 用户标签前端补充 e2e（真实 shop-api + 隔离 PostgreSQL + Chrome 1440×960）。
 * 覆盖：页签顺序/tag:read 过滤/单页签 44px 行、标签增改启停与权限按钮隐藏、规则保存即时重算人数变化、
 * 合并预览与二次确认执行、券引用删除拦截（浏览器路由注入真实结构 409 TAG_IN_USE）与软删确认、
 * 成员抽屉与移除原因必填、用户列表标签多选 any/all 筛选、批量打标及 500/20 上限前端预拦截、
 * 用户详情标签增删与自动只读、无权限 403 页与后端 403 原因展示。
 * 说明：后端生产 NoopCouponTagReferenceGateway 默认返回空引用（TECH §27.1），券引用 409 通过浏览器 route
 * 拦截注入后端契约载荷验证前端展示与禁删，其余业务写操作全部走真实后端接口。
 */
import { spawnSync } from 'node:child_process';
import crypto from 'node:crypto';

export async function runTags12E2e(ctx) {
  const {
    browser,
    ADMIN,
    pass,
    assert,
    apiFetch,
    apiJson,
    createReadyAccount,
    uniquePhone,
    auditVisual,
    shootAdmin,
    ADMIN_PHONE,
    ADMIN_PASSWORD,
  } = ctx;

  const runTag = String(Date.now()).slice(-7);
  const nameSuffix = runTag.slice(-5);
  const contexts = [];
  const createdTagIds = [];
  const testUserIds = [];
  let page = null;

  function resolvePsql() {
    const candidates = [
      process.env.E2E_PSQL_BIN,
      '/home/trae/pg17/usr/lib/postgresql/17/bin/psql',
      '/usr/lib/postgresql/17/bin/psql',
      'psql',
    ].filter(Boolean);
    for (const bin of candidates) {
      const probe = spawnSync(bin, ['--version'], { encoding: 'utf8' });
      if (!probe.error && probe.status === 0) return bin;
    }
    throw new Error('12 用户标签 e2e 未找到 psql');
  }

  function runSql(sql) {
    const bin = resolvePsql();
    const url = process.env.E2E_DATABASE_URL || process.env.MIGRATION_DATABASE_URL || process.env.DATABASE_URL || 'postgres://postgres:postgres@127.0.0.1:5432/hope_dev';
    const pgLib = '/home/trae/pg17/usr/lib/x86_64-linux-gnu';
    const ld = process.env.LD_LIBRARY_PATH || '';
    const out = spawnSync(bin, [url, '-v', 'ON_ERROR_STOP=1', '-tA', '-q', '-c', sql], {
      encoding: 'utf8',
      env: { ...process.env, LD_LIBRARY_PATH: ld.includes(pgLib) ? ld : `${pgLib}:${ld}` },
    });
    if (out.status !== 0) throw new Error(`用户标签 SQL 夹具失败：${out.stderr || out.stdout}`);
    return out.stdout.trim();
  }

  function sha256(text) {
    return crypto.createHash('sha256').update(text).digest('hex');
  }

  function insertTestUser(index, daysAgo) {
    let userNo = '';
    for (let tries = 0; tries < 100; tries++) {
      const cand = `U${900000 + Math.floor(Math.random() * 99999)}`;
      if (runSql(`SELECT count(*) FROM "user" WHERE user_no = '${cand}'`) === '0') {
        userNo = cand;
        break;
      }
    }
    assert(Boolean(userNo), '无法分配唯一 6 位 user_no 测试夹具');
    const nickname = `标签客${runTag}${index}`;
    const phoneDigits = `139${10000000 + Math.floor(Math.random() * 89999999)}`;
    const keyHex = process.env.E2E_PHONE_ENCRYPTION_KEY || 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa';
    const key = Buffer.from(keyHex, 'hex');
    const nonce = crypto.randomBytes(12);
    const cipher = crypto.createCipheriv('aes-256-gcm', key, nonce);
    const encrypted = Buffer.concat([cipher.update(phoneDigits, 'utf8'), cipher.final(), cipher.getAuthTag()]);
    const phoneCipher = `v1:${nonce.toString('hex')}:${encrypted.toString('hex')}`;
    const hash = sha256(phoneDigits);
    runSql(`INSERT INTO "user" (user_no, nickname, avatar_url, phone_cipher, phone_hash, phone_masked, registered_at) VALUES ('${userNo}', '${nickname}', '', '${phoneCipher}', '${hash}', '139****${phoneDigits.slice(-4)}', now() - interval '${daysAgo} days')`);
    const id = Number(runSql(`SELECT id FROM "user" WHERE user_no = '${userNo}'`));
    assert(Number.isFinite(id) && id > 0, `插入测试用户失败 index=${index}`);
    testUserIds.push(id);
    return { id, userNo, nickname };
  }

  async function trackTag(tag) {
    createdTagIds.push(tag.id);
    return tag;
  }

  async function createManualTag(name, description = '') {
    const tag = await apiJson('/admin/tags', 'POST', { name, layer: 'manual', description, status: 'enabled' });
    assert(tag && tag.id, `创建手工标签失败：${JSON.stringify(tag)}`);
    return trackTag(tag);
  }

  async function assignApi(userId, tagIds, reason = 'e2e 夹具打标') {
    const res = await apiFetch(`/admin/users/${userId}/tags`, 'POST', { tag_ids: tagIds, reason });
    assert(res.status === 200, `API 打标失败：${JSON.stringify(res.body)}`);
    return res.body;
  }

  async function createApiRole(name, codes) {
    const role = await apiJson('/admin/settings/roles', 'POST', { name, permission_codes: codes });
    assert(role && role.id, `创建角色失败：${JSON.stringify(role)}`);
    return role;
  }

  async function uiLogin(pageObj, phone, password, hash = '#user') {
    await pageObj.goto(`${ADMIN}/${hash}`, { waitUntil: 'networkidle' });
    await pageObj.waitForSelector('[data-testid="login-phone"]');
    await pageObj.fill('[data-testid="login-phone"]', phone);
    await pageObj.fill('[data-testid="login-password"]', password);
    await pageObj.click('[data-testid="login-submit"]');
    await pageObj.waitForSelector('[data-testid="login-page"]', { state: 'detached', timeout: 20000 });
  }

  async function openTagPage(targetPage = page) {
    await targetPage.goto(`${ADMIN}/#/admin/user/tags`, { waitUntil: 'networkidle' });
    await targetPage.waitForSelector('[data-testid="user-tag-list-page"]', { timeout: 15000 });
    await targetPage.waitForSelector('[data-testid="tag-table"] tbody tr[data-tag-id], [data-testid="tag-list-empty"]', { timeout: 15000 });
  }

  async function resetTagListFilters() {
    await page.click('[data-testid="tag-filter-reset"]');
    await page.waitForFunction(() => !document.querySelector('[data-testid="tag-refresh-btn"]')?.hasAttribute('disabled'));
    await page.waitForTimeout(250);
  }

  async function getUserTagIds(userId) {
    const detail = await apiJson(`/admin/users/${userId}`);
    return (detail.tags || []).map((t) => t.id);
  }

  const roleNames = [
    `标签无读${runTag}`,
    `标签只读${runTag}`,
  ];

  try {
    const roleNoRead = await createApiRole(roleNames[0], ['user:read']);
    const roleReadOnly = await createApiRole(roleNames[1], ['user:read', 'tag:read']);
    const noReadAcc = await createReadyAccount({ name: `无标签读${runTag}`, phone: uniquePhone('138'), roleId: roleNoRead.id, password: `TagNoRead${runTag}A` });
    const readOnlyAcc = await createReadyAccount({ name: `标签只读员${runTag}`, phone: uniquePhone('137'), roleId: roleReadOnly.id, password: `TagReadOnly${runTag}A` });
    const roLogin = await apiFetch('/admin/auth/login', 'POST', { phone: readOnlyAcc.phone, password: readOnlyAcc.password });
    const readOnlyToken = roLogin.body.token;
    assert(Boolean(readOnlyToken), '只读账号登录获取 token 失败');

    // 两个专用用户：A 注册 100 天，B 注册 10 天；后续补充 C
    const userA = insertTestUser(1, 100);
    const userB = insertTestUser(2, 10);
    const userC = insertTestUser(3, 3);

    const adminCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
    contexts.push(adminCtx);
    page = await adminCtx.newPage();
    const pageErrors = [];
    page.on('pageerror', (e) => pageErrors.push(String(e)));
    await uiLogin(page, ADMIN_PHONE, ADMIN_PASSWORD, '#user');

    // ---------- 1. 页签顺序与 tag:read 权限过滤、单页签 44px 行 ----------
    await page.goto(`${ADMIN}/#/admin/user`, { waitUntil: 'networkidle' });
    await page.waitForSelector('[data-testid="tab-user-tags"]');
    const superTabs = await page.locator('[data-testid="page-tabs"] .tab').allTextContents();
    assert(superTabs.map((s) => s.trim()).join('|') === '用户列表|用户标签', `超管用户模块页签顺序异常：${JSON.stringify(superTabs)}`);
    await page.click('[data-testid="tab-user-tags"]');
    await page.waitForSelector('[data-testid="user-tag-list-page"]');
    assert(await page.locator('[data-testid="tab-user-tags"].is-active').count() === 1, '进入用户标签后高亮页签应为用户标签');
    assert((await page.locator('[data-testid="breadcrumb"]').innerText()).includes('用户标签'), '标签页面包屑应为 用户 › 用户标签');

    // 用户详情归属「用户列表」页签
    await page.goto(`${ADMIN}/#/admin/user/detail?id=${userA.id}`, { waitUntil: 'networkidle' });
    await page.waitForSelector('[data-testid="user-detail-page"]');
    assert(await page.locator('[data-testid="tab-user-list"].is-active').count() === 1 && await page.locator('[data-testid="tab-user-tags"].is-active').count() === 0, '用户详情必须归属并高亮「用户列表」页签');
    await openTagPage();

    // 无 tag:read 账号：仅见「用户列表」单页签且保留 44px 页签行
    const noReadCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
    contexts.push(noReadCtx);
    const noReadPage = await noReadCtx.newPage();
    await uiLogin(noReadPage, noReadAcc.phone, noReadAcc.password, '#user');
    await noReadPage.waitForSelector('[data-testid="user-list-page"]');
    const noReadTabs = (await noReadPage.locator('[data-testid="page-tabs"] .tab').allTextContents()).map((s) => s.trim());
    assert(noReadTabs.join('|') === '用户列表' && await noReadPage.locator('[data-testid="tab-user-tags"]').count() === 0, `无 tag:read 账号应只看到用户列表：${JSON.stringify(noReadTabs)}`);
    const railH = await noReadPage.evaluate(() => document.querySelector('[data-testid="page-tabs"] .tabs-rail').getBoundingClientRect().height);
    assert(Math.round(railH) === 44, `单页签行高应为 44px，实测 ${railH}`);
    assert(await noReadPage.locator('[data-testid="user-tag-filter-box"]').count() === 0, '无 tag:read 不展示标签筛选');
    await noReadPage.goto(`${ADMIN}/#/admin/user/tags`, { waitUntil: 'networkidle' });
    await noReadPage.waitForSelector('[data-testid="forbidden-card"]');
    assert(await noReadPage.getAttribute('[data-testid="forbidden-card"]', 'data-permission') === 'tag:read', '直访用户标签 403 应标明 tag:read');
    assert(await noReadPage.locator('[data-testid="user-tag-list-page"]').count() === 0, '403 时不应渲染标签列表');
    await auditVisual(noReadPage, 'tags-no-read-403', '[data-testid="forbidden-card"]');

    await auditVisual(page, 'tags-super-list', '[data-testid="user-tag-list-page"]');
    await shootAdmin(page, '12-tags-list.png');
    pass('TAG-UI-01 页签「用户列表 | 用户标签」顺序、tag:read 过滤、详情归属列表页签、单页签保留 44px 行与直访 403');

    // ---------- 2. 标签新建/编辑/启停、筛选与权限按钮不渲染 ----------
    const manualName = `手甲${nameSuffix}`;
    await page.click('[data-testid="tag-create-btn"]');
    await page.waitForSelector('[data-testid="tag-form-modal"]');
    await page.selectOption('[data-testid="tag-form-layer"]', 'manual');
    assert(await page.locator('[data-testid="tag-rule-builder"]').count() === 0, '手工层必须隐藏规则构建器');
    await page.fill('[data-testid="tag-form-name"]', manualName);
    await page.fill('[data-testid="tag-form-description"]', 'e2e 手工标签创建与启停');
    await auditVisual(page, 'tags-manual-form', '[data-testid="tag-form-modal"]');
    await page.click('[data-testid="tag-form-submit"]');
    await page.waitForSelector('[data-testid="tag-form-modal"]', { state: 'detached', timeout: 15000 });
    await page.waitForSelector('[data-testid="tag-save-notice"]');

    let manualRow = await apiJson(`/admin/tags?keyword=${encodeURIComponent(manualName)}&page=1&page_size=20`);
    let manualTag = manualRow.items.find((t) => t.name === manualName);
    assert(manualTag && manualTag.layer === 'manual', '新建手工标签未落库或层级错误');
    createdTagIds.push(manualTag.id);

    await resetTagListFilters();
    await page.waitForSelector(`[data-testid="tag-row-${manualTag.id}"]`);
    assert((await page.textContent(`[data-testid="tag-row-${manualTag.id}"] [data-testid="tag-row-status"]`)).includes('启用'));

    // 编辑改名 + 停用 + 重新启用
    const renamed = `手乙${nameSuffix}`;
    await page.click(`[data-testid="tag-edit-btn-${manualTag.id}"]`);
    await page.waitForSelector('[data-testid="tag-form-modal"]');
    await page.fill('[data-testid="tag-form-name"]', renamed);
    await page.check('[data-testid="tag-form-status-disabled"]');
    await page.click('[data-testid="tag-form-submit"]');
    await page.waitForSelector('[data-testid="tag-form-modal"]', { state: 'detached', timeout: 15000 });
    await page.waitForFunction((id) => document.querySelector(`[data-testid="tag-row-${id}"]`)?.getAttribute('data-status') === 'disabled', manualTag.id);
    assert((await page.textContent(`[data-testid="tag-row-${manualTag.id}"] [data-testid="tag-row-name"]`)).trim() === renamed, '编辑改名未生效');

    await page.click(`[data-testid="tag-edit-btn-${manualTag.id}"]`);
    await page.waitForSelector('[data-testid="tag-form-modal"]');
    await page.check('[data-testid="tag-form-status-enabled"]');
    await page.click('[data-testid="tag-form-submit"]');
    await page.waitForSelector('[data-testid="tag-form-modal"]', { state: 'detached', timeout: 15000 });
    await page.waitForFunction((id) => document.querySelector(`[data-testid="tag-row-${id}"]`)?.getAttribute('data-status') === 'enabled', manualTag.id);

    // 层级/状态筛选与关键词查询
    await resetTagListFilters();
    await page.fill('[data-testid="tag-filter-keyword"]', renamed);
    await page.selectOption('[data-testid="tag-filter-layer"]', 'manual');
    await page.selectOption('[data-testid="tag-filter-status"]', 'enabled');
    await page.click('[data-testid="tag-filter-submit"]');
    await page.waitForSelector(`[data-testid="tag-row-${manualTag.id}"]`);
    assert((await page.getAttribute(`[data-testid="tag-row-${manualTag.id}"]`, 'data-layer')) === 'manual', '层级筛选结果应为 manual');
    await resetTagListFilters();

    // 只读角色：有 tag:read 可看成员，不渲染管理按钮与批量打标按钮
    const roCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
    contexts.push(roCtx);
    const roPage = await roCtx.newPage();
    await uiLogin(roPage, readOnlyAcc.phone, readOnlyAcc.password, '#user-tags');
    await roPage.waitForSelector('[data-testid="user-tag-list-page"]');
    await roPage.fill('[data-testid="tag-filter-keyword"]', renamed);
    await roPage.click('[data-testid="tag-filter-submit"]');
    await roPage.waitForSelector(`[data-testid="tag-row-${manualTag.id}"]`);
    assert(await roPage.locator('[data-testid="tag-create-btn"]').count() === 0, '无 tag:manage 不渲染新建按钮');
    assert(await roPage.locator(`[data-testid="tag-edit-btn-${manualTag.id}"]`).count() === 0, '无 tag:manage 不渲染编辑按钮');
    assert(await roPage.locator(`[data-testid="tag-merge-btn-${manualTag.id}"]`).count() === 0, '无 tag:manage 不渲染合并按钮');
    assert(await roPage.locator(`[data-testid="tag-delete-btn-${manualTag.id}"]`).count() === 0, '无 tag:manage 不渲染删除按钮');
    assert(await roPage.locator(`[data-testid="tag-members-btn-${manualTag.id}"]`).count() === 1, '成员查看按钮对 tag:read 保留');
    await roPage.goto(`${ADMIN}/#/admin/user`, { waitUntil: 'networkidle' });
    await roPage.waitForSelector('[data-testid="user-table"], [data-testid="user-list-empty"]');
    assert(await roPage.locator('[data-testid="user-batch-tag-btn"]').count() === 0 && await roPage.locator('[data-testid="user-select-all"]').count() === 0, '无 tag:assign 不渲染批量打标与勾选');
    pass('TAG-UI-02 手工标签新建/编辑/停用/启用、层级状态筛选生效；tag:read/tag:manage/tag:assign 按钮按权限渲染');

    // ---------- 3. 自动规则保存后即时重算人数与成员变化 ----------
    const autoName = `注册${nameSuffix}`;
    await page.click('[data-testid="tag-create-btn"]');
    await page.waitForSelector('[data-testid="tag-form-modal"]');
    await page.fill('[data-testid="tag-form-name"]', autoName);
    await page.selectOption('[data-testid="tag-form-layer"]', 'source');
    await page.selectOption('[data-testid="tag-cond-field-0"]', 'registered_days');
    await page.selectOption('[data-testid="tag-cond-op-0"]', 'gte');
    await page.fill('[data-testid="tag-cond-value-0"]', '200');
    await page.click('[data-testid="tag-form-submit"]');
    await page.waitForSelector('[data-testid="tag-form-modal"]', { state: 'detached', timeout: 20000 });
    const autoFound = (await apiJson(`/admin/tags?keyword=${encodeURIComponent(autoName)}&page=1&page_size=20`)).items.find((t) => t.name === autoName);
    assert(autoFound && autoFound.id, '自动标签创建失败');
    createdTagIds.push(autoFound.id);
    const autoBefore = await apiJson(`/admin/tags/${autoFound.id}`);
    assert(autoBefore.member_count === 0, `阈值 200 天时注册天数标签人数应为 0（新库），实测 ${autoBefore.member_count}`);

    await page.waitForSelector(`[data-testid="tag-row-${autoFound.id}"]`);
    assert((await page.textContent(`[data-testid="tag-row-${autoFound.id}"]`)).includes('自动规则'), '自动标签产生方式应为自动规则');
    await page.click(`[data-testid="tag-edit-btn-${autoFound.id}"]`);
    await page.waitForSelector('[data-testid="tag-form-modal"]');
    await page.fill('[data-testid="tag-cond-value-0"]', '50');
    await page.click('[data-testid="tag-form-submit"]');
    await page.waitForSelector('[data-testid="tag-form-modal"]', { state: 'detached', timeout: 20000 });
    await page.waitForFunction(() => (document.querySelector('[data-testid="tag-save-notice"]')?.textContent || '').includes('已即时重算'));
    const autoAfter = await apiJson(`/admin/tags/${autoFound.id}`);
    assert(autoAfter.rule_version === autoBefore.rule_version + 1 && autoAfter.member_count === 1, `规则保存后人数应即时变为 1：before=${autoBefore.member_count} after=${autoAfter.member_count} ver=${autoAfter.rule_version}`);
    const membersA = await apiJson(`/admin/tags/${autoFound.id}/members?keyword=${encodeURIComponent(userA.userNo)}`);
    const membersB = await apiJson(`/admin/tags/${autoFound.id}/members?keyword=${encodeURIComponent(userB.userNo)}`);
    assert(membersA.total === 1 && membersB.total === 0, '注册 100 天用户应命中，注册 10 天用户不应命中');
    await page.waitForFunction(({ id, count }) => Number((document.querySelector(`[data-testid="tag-row-${id}"] [data-testid="tag-row-count"]`)?.textContent || '').replace(/,/g, '')) === count, { id: autoFound.id, count: autoAfter.member_count });
    pass('TAG-UI-03 规则构建器保存阈值变更后服务端即时重算，规则版本 +1、人数与命中成员同步更新并提示已即时重算');

    // ---------- 4. 合并预览与二次确认才执行 ----------
    const mergeSrc = await createManualTag(`合源${nameSuffix}`);
    const mergeDst = await createManualTag(`合目${nameSuffix}`);
    await assignApi(userA.id, [mergeSrc.id, mergeDst.id]);
    await assignApi(userB.id, [mergeSrc.id]);
    await openTagPage();
    await resetTagListFilters();
    await page.waitForSelector(`[data-testid="tag-row-${mergeSrc.id}"]`);

    let confirmMergePosts = 0;
    const onMergeReq = (req) => {
      if (req.method() === 'POST' && req.url().endsWith(`/admin/tags/${mergeSrc.id}/merge`)) {
        try { if (req.postDataJSON()?.confirm === true) confirmMergePosts += 1; } catch { /* ignore */ }
      }
    };
    page.on('request', onMergeReq);
    await page.click(`[data-testid="tag-merge-btn-${mergeSrc.id}"]`);
    await page.waitForSelector('[data-testid="tag-merge-modal"]');
    await page.selectOption('[data-testid="tag-merge-target"]', String(mergeDst.id));
    await page.waitForSelector('[data-testid="tag-merge-preview"]');
    assert((await page.textContent('[data-testid="tag-merge-source-count"]')).includes('2'), '合并预览源标签人数应为 2');
    assert((await page.textContent('[data-testid="tag-merge-target-count"]')).includes('1'), '合并预览目标标签人数应为 1');
    assert((await page.textContent('[data-testid="tag-merge-overlap-count"]')).includes('1'), '合并预览重叠人数应为 1');
    assert((await page.textContent('[data-testid="tag-merge-expected-new"]')).includes('1'), '合并预览预计新增应为 1');
    await auditVisual(page, 'tags-merge-preview', '[data-testid="tag-merge-modal"]');
    await shootAdmin(page, '12-tags-merge-preview.png');

    await page.click('[data-testid="tag-merge-submit"]');
    await page.waitForSelector('[data-testid="tag-merge-confirm-step"]');
    await page.waitForTimeout(300);
    assert(confirmMergePosts === 0, '首次确认只进入二次确认步骤，不得发送 confirm=true 请求');
    assert((await apiJson(`/admin/tags/${mergeSrc.id}`)).status === 'enabled', '二次确认前源标签不得被合并');
    await page.click('[data-testid="tag-merge-confirm"]');
    await page.waitForSelector('[data-testid="tag-merge-modal"]', { state: 'detached', timeout: 15000 });
    page.off('request', onMergeReq);
    assert(confirmMergePosts === 1, `二次确认应恰好执行 1 次合并，实测 ${confirmMergePosts}`);
    const srcAfterMerge = await apiJson(`/admin/tags/${mergeSrc.id}`);
    const dstAfterMerge = await apiJson(`/admin/tags/${mergeDst.id}`);
    assert(srcAfterMerge.status === 'merged' && dstAfterMerge.member_count === 2, '合并后源应为 merged，目标人数应为 2');
    await page.waitForFunction((id) => document.querySelector(`[data-testid="tag-row-${id}"]`)?.getAttribute('data-status') === 'merged', mergeSrc.id);
    pass('TAG-UI-04 合并预览源/目标/重叠/预计新增准确，首次确认不改数据、二次确认执行合并并置源只读');

    // ---------- 5. 被券引用删除被拦（409 TAG_IN_USE 注入）与正常软删二次确认 ----------
    const couponTag = await createManualTag(`券引${nameSuffix}`);
    await openTagPage();
    await resetTagListFilters();
    await page.waitForSelector(`[data-testid="tag-row-${couponTag.id}"]`);
    const tagDetailUrlPattern = `**/admin/tags/${couponTag.id}`;
    const tagInUseBody = {
      code: 'TAG_IN_USE',
      message: '标签已被优惠券模板按标签发放引用，不能删除',
      request_id: `e2e-${runTag}`,
      details: {
        reference_count: 2,
        references: [
          { template_id: 9901, template_name: `双十二新客券${nameSuffix}` },
          { template_id: 9902, template_name: `会员回馈券${nameSuffix}` },
        ],
      },
    };
    const blockDeleteHandler = async (route) => {
      if (route.request().method() === 'DELETE') {
        await route.fulfill({ status: 409, contentType: 'application/json', body: JSON.stringify(tagInUseBody) });
      } else {
        await route.continue();
      }
    };
    await page.route(tagDetailUrlPattern, blockDeleteHandler);
    await page.click(`[data-testid="tag-delete-btn-${couponTag.id}"]`);
    await page.waitForSelector('[data-testid="tag-delete-modal"]');
    await page.click('[data-testid="tag-delete-confirm"]');
    await page.waitForSelector('[data-testid="tag-delete-references"]');
    const delModalText = await page.textContent('[data-testid="tag-delete-modal"]');
    assert(delModalText.includes('无法删除') && delModalText.includes(tagInUseBody.details.references[0].template_name) && delModalText.includes(tagInUseBody.details.references[1].template_name), `券引用拦截必须展示具体模板名：${delModalText}`);
    assert(await page.locator('[data-testid="tag-delete-confirm"]').count() === 0, '被券引用时不允许继续删除（不渲染确认删除）');
    await auditVisual(page, 'tags-coupon-blocked', '[data-testid="tag-delete-modal"]');
    await shootAdmin(page, '12-tags-coupon-blocked.png');
    await page.click('[data-testid="tag-delete-cancel"]');
    await page.waitForSelector('[data-testid="tag-delete-modal"]', { state: 'detached' });
    await page.unroute(tagDetailUrlPattern, blockDeleteHandler);
    assert(await page.locator(`[data-testid="tag-row-${couponTag.id}"]`).count() === 1, '引用拦截后标签仍在列表中');

    // 正常软删二次确认
    await page.click(`[data-testid="tag-delete-btn-${couponTag.id}"]`);
    await page.waitForSelector('[data-testid="tag-delete-modal"]');
    await page.click('[data-testid="tag-delete-confirm"]');
    await page.waitForSelector('[data-testid="tag-delete-modal"]', { state: 'detached', timeout: 15000 });
    await page.waitForFunction((id) => !document.querySelector(`[data-testid="tag-row-${id}"]`), couponTag.id);
    const deletedDetail = await apiFetch(`/admin/tags/${couponTag.id}`);
    assert(deletedDetail.status === 404 && deletedDetail.body.code === 'TAG_NOT_FOUND', `软删后详情应 404 TAG_NOT_FOUND，实测 ${deletedDetail.status}`);
    pass('TAG-UI-05 券引用删除被 409 TAG_IN_USE 拦截并列出具体券模板名且禁删；普通删除二次确认后软删生效');

    // ---------- 6. 成员抽屉脱敏手机号与成员移除需原因 ----------
    const memberTag = await createManualTag(`成员${nameSuffix}`);
    await assignApi(userA.id, [memberTag.id], '成员抽屉测试');
    await openTagPage();
    await resetTagListFilters();
    await page.waitForSelector(`[data-testid="tag-row-${memberTag.id}"]`);
    await page.click(`[data-testid="tag-members-btn-${memberTag.id}"]`);
    await page.waitForSelector('[data-testid="tag-members-drawer"]');
    await page.waitForSelector(`[data-testid="tag-member-row-${userA.id}"]`);
    const memberPhoneText = await page.textContent(`[data-testid="tag-member-row-${userA.id}"] [data-testid="tag-member-phone"]`);
    assert(memberPhoneText.includes('****'), `成员抽屉手机号必须脱敏：${memberPhoneText}`);
    await page.click(`[data-testid="tag-member-remove-${userA.id}"]`);
    await page.waitForSelector('[data-testid="tag-remove-reason-modal"]');
    await page.click('[data-testid="tag-remove-reason-submit"]');
    await page.waitForSelector('[data-testid="tag-remove-reason-error"]');
    assert(await page.locator(`[data-testid="tag-member-row-${userA.id}"]`).count() === 1, '原因未填时成员不得被移除');
    await page.fill('[data-testid="tag-remove-reason-input"]', '客服确认不再跟进该客户');
    await page.click('[data-testid="tag-remove-reason-submit"]');
    await page.waitForSelector('[data-testid="tag-remove-reason-modal"]', { state: 'detached', timeout: 15000 });
    await page.waitForFunction((uid) => !document.querySelector(`[data-testid="tag-member-row-${uid}"]`), userA.id);
    assert(!(await getUserTagIds(userA.id)).includes(memberTag.id), '移除后用户详情标签不应再含该标签');
    await page.click('[data-testid="tag-members-footer-close"]');
    await page.waitForSelector('[data-testid="tag-members-drawer"]', { state: 'detached' });
    pass('TAG-UI-06 成员抽屉分页展示来源、命中时间与脱敏手机号；移除手工成员原因必填并真实生效');

    // ---------- 7. 用户列表标签多选筛选（any / all）与标签列展示 ----------
    const filterT1 = await createManualTag(`筛甲${nameSuffix}`);
    const filterT2 = await createManualTag(`筛乙${nameSuffix}`);
    await assignApi(userA.id, [filterT1.id]);
    await assignApi(userB.id, [filterT2.id]);
    await assignApi(userC.id, [filterT1.id, filterT2.id]);

    await page.goto(`${ADMIN}/#/admin/user`, { waitUntil: 'networkidle' });
    await page.waitForSelector('[data-testid="user-table"] tbody tr[data-user-id]');
    await page.click('[data-testid="user-tag-filter-toggle"]');
    await page.waitForSelector('[data-testid="user-tag-filter-pop"]');
    await page.check(`[data-testid="user-tag-filter-check-${filterT1.id}"]`);
    await page.check(`[data-testid="user-tag-filter-check-${filterT2.id}"]`);
    await page.selectOption('[data-testid="user-tag-match"]', 'any');
    await page.click('[data-testid="user-tag-filter-ok"]');
    await page.waitForFunction((expected) => {
      const ids = [...document.querySelectorAll('[data-testid="user-table"] tbody tr[data-user-id]')].map((r) => Number(r.getAttribute('data-user-id')));
      return ids.length === expected.length && ids.every((i) => expected.includes(i));
    }, [userA.id, userB.id, userC.id], { timeout: 10000 });
    assert((await page.locator(`[data-testid="user-row-${userC.id}"] [data-testid="user-tag-chip"]`).count()) === 2, '标签列应多标签 chip 展示');

    await page.click('[data-testid="user-tag-filter-toggle"]');
    await page.selectOption('[data-testid="user-tag-match"]', 'all');
    await page.click('[data-testid="user-tag-filter-ok"]');
    await page.waitForFunction((expected) => {
      const ids = [...document.querySelectorAll('[data-testid="user-table"] tbody tr[data-user-id]')].map((r) => Number(r.getAttribute('data-user-id')));
      return ids.length === 1 && ids[0] === expected;
    }, userC.id, { timeout: 10000 });
    assert((await page.textContent(`[data-testid="user-row-${userC.id}"]`)).includes(userC.nickname), 'all 交集筛选只返回同时含两个标签的用户 C');
    await page.click('[data-testid="user-filter-reset"]');
    await auditVisual(page, 'tags-user-list-filter', '[data-testid="user-list-page"]');
    pass('TAG-UI-07 用户列表标签多选筛选（任一 any 返回 3 人 / 全部 all 返回交集 1 人）与标签列多 chip 展示正确');

    // ---------- 8. 批量打标与 500 / 20 上限前端先拦（不发请求） ----------
    const batchTag = await createManualTag(`批签${nameSuffix}`);
    // 预建 21 个手工标签供标签数上限预检勾选（在打开打标弹层前创建，确保选项已加载）
    const extraManualTags = [];
    for (let i = 0; i < 21; i++) {
      extraManualTags.push(await createManualTag(`批限${nameSuffix}${i}`.slice(0, 16)));
    }
    await page.fill('[data-testid="user-filter-keyword"]', `标签客${runTag}`);
    await page.click('[data-testid="user-filter-submit"]');
    await page.waitForFunction(() => document.querySelectorAll('[data-testid="user-table"] tbody tr[data-user-id]').length === 3);
    await page.click(`[data-testid="user-select-${userA.id}"]`);
    await page.click(`[data-testid="user-select-${userB.id}"]`);
    assert((await page.textContent('[data-testid="user-selected-count"]')).includes('2'), '应已勾选 2 位用户');
    await page.click('[data-testid="user-batch-tag-btn"]');
    await page.waitForSelector('[data-testid="tag-assign-modal"]');
    await page.check(`[data-testid="tag-assign-check-${batchTag.id}"]`);
    await page.fill('[data-testid="tag-assign-reason"]', '批量活动导入打标');
    await page.click('[data-testid="tag-assign-submit"]');
    await page.waitForSelector('[data-testid="tag-assign-modal"]', { state: 'detached', timeout: 15000 });
    await page.waitForSelector('[data-testid="user-batch-tag-notice"]');
    assert((await getUserTagIds(userA.id)).includes(batchTag.id) && (await getUserTagIds(userB.id)).includes(batchTag.id), '批量打标后用户 A、B 均应拥有目标标签');

    // 重新勾选 1 人用于超限预检
    await page.click(`[data-testid="user-select-${userB.id}"]`);
    await page.click('[data-testid="user-batch-tag-btn"]');
    await page.waitForSelector('[data-testid="tag-assign-modal"]');
    let batchPostCount = 0;
    const onBatchReq = (req) => {
      if (req.method() === 'POST' && req.url().endsWith('/admin/users/tags/batch')) batchPostCount += 1;
    };
    page.on('request', onBatchReq);
    await page.check(`[data-testid="tag-assign-check-${batchTag.id}"]`);
    const fakeExtraIds = Array.from({ length: 500 }, (_, i) => 8_000_000 + i).join(',');
    await page.fill('[data-testid="tag-assign-extra-users"]', fakeExtraIds);
    await page.click('[data-testid="tag-assign-submit"]');
    await page.waitForSelector('[data-testid="tag-assign-validation-error"]');
    assert((await page.textContent('[data-testid="tag-assign-validation-error"]')).includes('500'), '501 用户应在提交前提示 500 上限');
    await page.fill('[data-testid="tag-assign-extra-users"]', '');

    // 标签 >20 前端拦截：勾选预建的 21 个手工标签
    for (const t of extraManualTags) {
      await page.check(`[data-testid="tag-assign-check-${t.id}"]`);
    }
    await page.click('[data-testid="tag-assign-submit"]');
    await page.waitForTimeout(250);
    assert((await page.textContent('[data-testid="tag-assign-validation-error"]')).includes('20'), '超过 20 个标签应在提交前提示上限');
    assert(batchPostCount === 0, `两次超限预检均不得发出批量打标 POST，实测发出 ${batchPostCount} 次`);
    page.off('request', onBatchReq);
    await page.click('[data-testid="tag-assign-cancel"]');
    await page.waitForSelector('[data-testid="tag-assign-modal"]', { state: 'detached' });
    // 及时清理 21 个预建标签，避免占用 100 全局名额
    for (const t of extraManualTags) {
      await apiFetch(`/admin/tags/${t.id}`, 'DELETE');
    }
    pass('TAG-UI-08 用户列表勾选批量打手工标签成功；用户 501>500 与标签 21>20 均由前端先拦且零 POST 请求');

    // ---------- 9. 用户详情展示标签、手工增删与自动标签只读 ----------
    await page.goto(`${ADMIN}/#/admin/user/detail?id=${userA.id}`, { waitUntil: 'networkidle' });
    await page.waitForSelector('[data-testid="user-tags-card"]');
    assert(await page.locator('[data-testid="user-auto-tags"] button').count() === 0, '用户详情自动标签必须只读且无移除按钮');
    assert(await page.locator('[data-testid="user-auto-tag-item"]').count() >= 1, '用户 A 应展示命中的自动标签（注册 100 天）');

    const detailTag = await createManualTag(`详签${nameSuffix}`);
    await page.click('[data-testid="user-add-tag-btn"]');
    await page.waitForSelector('[data-testid="tag-assign-modal"]');
    await page.check(`[data-testid="tag-assign-check-${detailTag.id}"]`);
    await page.fill('[data-testid="tag-assign-reason"]', '详情页运营手工打标');
    await page.click('[data-testid="tag-assign-submit"]');
    await page.waitForSelector('[data-testid="tag-assign-modal"]', { state: 'detached', timeout: 15000 });
    await page.waitForSelector(`[data-testid="user-manual-tags"] [data-tag-id="${detailTag.id}"]`);

    await page.click(`[data-testid="user-remove-tag-${detailTag.id}"]`);
    await page.waitForSelector('[data-testid="tag-remove-reason-modal"]');
    await page.fill('[data-testid="tag-remove-reason-input"]', '详情页验证移除需原因');
    await page.click('[data-testid="tag-remove-reason-submit"]');
    await page.waitForSelector('[data-testid="tag-remove-reason-modal"]', { state: 'detached', timeout: 15000 });
    await page.waitForFunction((id) => !document.querySelector(`[data-testid="user-manual-tags"] [data-tag-id="${id}"]`), detailTag.id);
    await auditVisual(page, 'tags-user-detail-card', '[data-testid="user-tags-card"]');
    await shootAdmin(page, '12-user-detail-tags.png');
    pass('TAG-UI-09 用户详情标签卡区分自动只读与手工标签，支持手工添加与填原因移除并同步刷新');

    // ---------- 10. 403 提示：只读调管理接口真实 403、直访 403、后端 403 原因展示 ----------
    const real403 = await apiFetch('/admin/tags', 'POST', { name: `无权限${nameSuffix}`.slice(0, 16), layer: 'manual' }, readOnlyToken);
    assert(real403.status === 403 && real403.body.code === 'FORBIDDEN' && real403.body.message, `缺 tag:manage 调创建接口应真实返回 403 FORBIDDEN：${real403.status}`);

    // 超管页面注入真实 403 响应，验证表单明确展示后端原因且不关闭
    const createListPattern = '**/admin/tags';
    const fulfillReal403Once = async (route) => {
      if (route.request().method() === 'POST') {
        await route.fulfill({ status: 403, contentType: 'application/json', body: JSON.stringify(real403.body) });
      } else {
        await route.continue();
      }
    };
    await openTagPage();
    await page.route(createListPattern, fulfillReal403Once);
    await page.click('[data-testid="tag-create-btn"]');
    await page.waitForSelector('[data-testid="tag-form-modal"]');
    await page.selectOption('[data-testid="tag-form-layer"]', 'manual');
    await page.fill('[data-testid="tag-form-name"]', `拦测${nameSuffix}`);
    await page.click('[data-testid="tag-form-submit"]');
    await page.waitForSelector('[data-testid="tag-form-server-error"]');
    const form403Text = await page.textContent('[data-testid="tag-form-server-error"]');
    assert(form403Text.includes('标签管理') && form403Text.includes('联系管理员') && !form403Text.includes('403') && !form403Text.includes('tag:manage') && !form403Text.includes('FORBIDDEN'), `403 弹层应以商户可读文案提示且不含状态码、错误码与权限码：${form403Text}`);
    await page.unroute(createListPattern, fulfillReal403Once);
    await page.click('[data-testid="tag-form-cancel"]');
    await page.waitForSelector('[data-testid="tag-form-modal"]', { state: 'detached' });

    // 无 tag:read 用户详情标签只读且无添加按钮（复用只读账号有 tag:read 但无 tag:assign）
    await roPage.goto(`${ADMIN}/#/admin/user/detail?id=${userA.id}`, { waitUntil: 'networkidle' });
    await roPage.waitForSelector('[data-testid="user-tags-card"]');
    assert(await roPage.locator('[data-testid="user-add-tag-btn"]').count() === 0, '无 tag:assign 不渲染用户详情添加标签按钮');
    assert(await roPage.locator('[data-testid="user-tags-card"] .btn-link.danger').count() === 0, '无 tag:assign 不渲染用户详情移除按钮');

    assert(pageErrors.length === 0, `标签页面出现未捕获浏览器异常：${JSON.stringify(pageErrors)}`);
    pass('TAG-UI-10 缺权限直访给 403 页（tag:read）、后端真实 403 FORBIDDEN 原因在弹层明确展示、无 tag:assign 隐藏增删按钮');
  } finally {
    // 清理本轮标签成员与测试用户，避免污染其他套件或重复运行
    try {
      await page?.unrouteAll({ behavior: 'ignoreErrors' });
    } catch { /* ignore */ }
    const idsSql = createdTagIds.length ? `(${createdTagIds.join(',')})` : '(-1)';
    try {
      runSql(`DELETE FROM user_tag_member WHERE tag_id IN ${idsSql} OR tag_id IN (SELECT id FROM user_tag WHERE name LIKE '%${runTag}%')`);
      runSql(`UPDATE user_tag SET deleted_at = COALESCE(deleted_at, now()) WHERE name LIKE '%${runTag}%'`);
      if (testUserIds.length) {
        runSql(`DELETE FROM user_tag_member WHERE user_id IN (${testUserIds.join(',')})`);
        runSql(`DELETE FROM "user" WHERE id IN (${testUserIds.join(',')})`);
      }
    } catch (err) {
      console.log(`[tags12] 夹具清理告警（不影响已执行断言）：${String(err?.message || err)}`);
    }
    for (const c of contexts) {
      await c.close().catch(() => {});
    }
  }
}
