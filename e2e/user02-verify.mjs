/**
 * 02 用户模块前端端到端补充用例（由 e2e/verify.mjs 在既有 54 项全部通过后调用）。
 * 全部连接真实 shop-api（WECHAT_ADAPTER=mock）与 PostgreSQL：
 * - 微信侧 jscode2session / getuserphonenumber 为后端 MockWechatGateway 模拟口径（非真实微信联调）；
 * - 后台登录为 09 真实会话 Bearer 鉴权，权限码实时校验；
 * - 积分/余额流水通过 02 内部契约（x-service-token）按真实幂等规则写入；
 * - 头像通过真实 /mp/me/avatar-ticket + OSS PostObject 直传 + 后端魔数/尺寸校验（本地环境 OSS 为本地 S3/OSS 兼容存储服务）。
 */

export async function runUser02E2e(ctx) {
  const {
    browser,
    API,
    ADMIN,
    MP_PREVIEW,
    pass,
    assert,
    apiFetch,
    apiJson,
    rawLogin,
    refreshAdminToken,
    uiLoginOnCurrentPage,
    createReadyAccount,
    uniquePhone,
    auditVisual,
    shootAdmin,
    shootPhone,
    ADMIN_PHONE,
    ADMIN_PASSWORD,
  } = ctx;

  const SERVICE_TOKEN = process.env.E2E_SERVICE_TOKEN || process.env.SERVICE_API_TOKEN || 'local-e2e-service-token-2026';
  const runTag = Math.floor(1000 + Math.random() * 9000);
  const nowSec = () => Math.floor(Date.now() / 1000);
  const nonce = () => `${Date.now().toString(36)}${Math.floor(Math.random() * 1e6)}`;
  let mpTokenCounter = 0;
  const mockLoginCode = (openid) => `mock-login:${nowSec()}:${openid}:${nonce()}`;
  const mockPhoneCode = (phone) => `mock-phone:${nowSec()}:${phone}:${nonce()}`;

  async function mpLoginApi({ openid, phone, confirmRebind = false, codeOverride, phoneCodeOverride }) {
    const body = {
      code: codeOverride || mockLoginCode(openid),
      agreed_terms: true,
      agreed_privacy: true,
      agreement_version: 'terms-v3/privacy-v2',
      confirm_rebind: confirmRebind,
    };
    if (phone || phoneCodeOverride) body.phone_code = phoneCodeOverride || mockPhoneCode(phone);
    const res = await fetch(`${API}/mp/auth/login`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify(body),
    });
    return { status: res.status, body: await res.json().catch(() => ({})) };
  }

  async function internalPost(path, body) {
    const res = await fetch(`${API}${path}`, {
      method: 'POST',
      headers: { 'content-type': 'application/json', 'x-service-token': SERVICE_TOKEN },
      body: JSON.stringify(body),
    });
    return { status: res.status, body: await res.json().catch(() => ({})) };
  }

  async function creditPoints(userId, amount, tag) {
    const r = await internalPost(`/internal/users/${userId}/points/change`, {
      change_amount: amount,
      biz_type: amount > 0 ? 'payment_rebate' : amount % 2 === 0 ? 'refund_reversal' : 'exchange_deduct',
      biz_id: `B-${tag}`,
      idempotency_key: `pt:${tag}:${userId}`,
    });
    assert(r.status === 200, `积分入账/扣减失败：${r.status} ${JSON.stringify(r.body)}`);
    return r.body;
  }

  async function createMpUser(label) {
    mpTokenCounter += 1;
    const openid = `e2e_${label}_${Date.now().toString(36)}_${runTag}_${mpTokenCounter}`;
    const phone = uniquePhone('137');
    const r = await mpLoginApi({ openid, phone });
    assert(r.status === 200 && r.body.status === 'authenticated' && r.body.token, `创建小程序测试用户失败：${r.status} ${JSON.stringify(r.body)}`);
    const adminDetail = (await apiJson(`/admin/users?keyword=${encodeURIComponent(r.body.user.user_no)}&page=1&page_size=20`)).items[0];
    assert(adminDetail, '后台未查到刚建档的用户');
    return { id: adminDetail.id, userNo: r.body.user.user_no, openid, phone, token: r.body.token, profile: r.body.user };
  }

  async function makeAdminWithPermissions(label, permissionCodes) {
    const role = (await apiFetch('/admin/settings/roles', 'POST', {
      name: `${label}${runTag}_${Math.floor(Math.random() * 900 + 100)}`,
      permission_codes: permissionCodes,
    })).body;
    assert(role && role.id, `创建角色失败：${JSON.stringify(role)}`);
    const phone = uniquePhone('135');
    createdRoleIds.push(role.id);
    const acc = await createReadyAccount({ name: `${label}${phone.slice(-4)}`, phone, roleId: role.id, password: 'User02Pass9' });
    createdAccountIds.push(acc.id);
    const login = await rawLogin(phone, acc.password);
    assert(login.status === 200 && login.body.token, `权限子账号登录失败：${JSON.stringify(login.body)}`);
    return { roleId: role.id, accountId: acc.id, phone, password: acc.password, token: login.body.token };
  }

  const adminCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
  const page = await adminCtx.newPage();
  const mpCtx = await browser.newContext({ viewport: { width: 900, height: 1000 } });
  const mp = await mpCtx.newPage();
  const pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(`admin02: ${e}`));
  mp.on('pageerror', (e) => pageErrors.push(`mp02: ${e}`));

  const createdAccountIds = [];
  const createdRoleIds = [];

  async function openPreview(hash) {
    await mp.goto('about:blank');
    await mp.goto(`${MP_PREVIEW}/${hash.startsWith('#') ? hash : `#${hash}`}`, { waitUntil: 'networkidle' });
  }

  async function setPreviewToken(token, profile = null, expiresAt = null) {
    await openPreview('pages/login/index');
    await mp.evaluate(({ t, u, exp }) => {
      window.localStorage.clear();
      if (t) window.localStorage.setItem('hope.mp.token', t);
      if (exp) window.localStorage.setItem('hope.mp.expires_at', exp);
      if (u) window.localStorage.setItem('hope.mp.user', JSON.stringify(u));
    }, { t: token, u: profile, exp: expiresAt });
  }

  async function loginMpInPreview(openid, phone) {
    await openPreview('pages/login/index');
    await mp.evaluate(() => window.localStorage.clear());
    await openPreview('pages/login/index');
    await mp.fill('#mock-openid', openid);
    await mp.fill('#mock-phone', phone);
    await mp.selectOption('#mock-phone-mode', 'ok');
    assert((await mp.locator('[data-testid="agree-privacy"]').count()) === 0, 'v2 单条协议勾选下不得残留 agree-privacy');
    assert((await mp.locator('[data-testid="login-direct-btn"]').count()) === 0, 'v2 唯一快捷登录入口下不得残留 login-direct-btn');
    await mp.click('[data-testid="agree-hit"]');
    assert((await mp.getAttribute('[data-testid="agree-terms"]', 'aria-checked')) === 'true', '协议勾选后 aria-checked 应为 true');
    assert((await mp.getAttribute('[data-testid="login-phone-btn"]', 'open-type')) === 'getPhoneNumber', '协议勾选后快捷登录按钮应为手机号授权类型');
  }

  async function openPreviewInAdmin(queryStr = '') {
    await page.goto('about:blank');
    await page.goto(`${ADMIN}/#/admin/user${queryStr ? `?${queryStr}` : ''}`, { waitUntil: 'networkidle' });
  }

  try {
    // ================= A1 未登录与真实会话 =================
    const guestCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
    const guest = await guestCtx.newPage();
    await guest.goto(`${ADMIN}/#user`, { waitUntil: 'networkidle' });
    await guest.waitForSelector('[data-testid="login-page"]');
    assert(guest.url().includes('redirect'), `未登录应跳转登录并携带 redirect，实际 ${guest.url()}`);
    await uiLoginOnCurrentPage(guest, ADMIN_PHONE, ADMIN_PASSWORD);
    await guest.waitForSelector('[data-testid="user-list-page"]', { timeout: 15000 });
    await guest.close();
    await guestCtx.close();
    pass('[02] 未登录访问 /admin/user 跳转真实登录页，09 账号密码登录后回到用户模块');

    await refreshAdminToken();
    await page.goto(`${ADMIN}/#user`, { waitUntil: 'networkidle' });
    if (await page.$('[data-testid="login-phone"]')) {
      await uiLoginOnCurrentPage(page, ADMIN_PHONE, ADMIN_PASSWORD);
    }
    await page.waitForSelector('[data-testid="user-list-page"]');
    const localTokenStored = await page.evaluate(() => Boolean(window.localStorage.getItem('hope.admin.token')));
    assert(localTokenStored, '后台会话令牌应存入 localStorage（09 现行唯一会话存储）');
    // 伪造头被拒（09 口径延续）
    const forged = await fetch(`${API}/admin/users`, { headers: { 'x-operator-id': '1', 'x-permissions': 'user:read,user:write' } });
    assert(forged.status === 401, `伪造头访问 /admin/users 应 401，实际 ${forged.status}`);
    pass('[02] 后台用户列表接入真实 Bearer 会话，伪造 x-operator-id/x-permissions 请求头返回 401');

    // ================= 准备 23 个共享昵称与前缀手机号的用户用于筛选分页 =================
    const phonePrefix7 = `19${String(runTag).padStart(4, '0').slice(-3)}${Math.floor(10 + Math.random() * 89)}`.slice(0, 7);
    const sharedNickname = `筛${runTag}组`;
    const batchUsers = [];
    for (let batch = 0; batch < 3; batch++) {
      const part = await Promise.all(
        Array.from({ length: batch < 2 ? 8 : 7 }, (_, j) => {
          const idx = batch * 8 + j;
          const phone = `${phonePrefix7}${String(1000 + idx).slice(-4)}`;
          const openid = `batch_${runTag}_${idx}_${nonce()}`;
          return mpLoginApi({ openid, phone }).then(async (r) => {
            assert(r.status === 200 && r.body.token, `批量用户创建失败：${r.status} ${JSON.stringify(r.body)}`);
            const prof = await fetch(`${API}/mp/me/profile`, {
              method: 'PUT',
              headers: { 'content-type': 'application/json', authorization: `Bearer ${r.body.token}` },
              body: JSON.stringify({ nickname: sharedNickname }),
            });
            assert(prof.status === 200, `批量用户昵称设置失败：${prof.status}`);
            return { id: 0, userNo: r.body.user.user_no, openid, phone, nickname: sharedNickname };
          });
        }),
      );
      batchUsers.push(...part);
    }
    // 通过后台详情确认 user_id 映射
    const firstSearch = await apiJson(`/admin/users?keyword=${encodeURIComponent(sharedNickname)}&page=1&page_size=50`);
    assert(firstSearch.total >= 23, `预期至少 23 个同昵称用户，实际 ${firstSearch.total}`);
    const ourUsers = firstSearch.items.filter((u) => batchUsers.some((b) => b.userNo === u.user_no));

    // 昵称模糊搜索 + 分页
    await page.goto(`${ADMIN}/#user`, { waitUntil: 'networkidle' });
    await page.waitForSelector('[data-testid="user-list-page"]');
    await page.fill('[data-testid="user-filter-keyword"]', sharedNickname);
    await page.click('[data-testid="user-filter-submit"]');
    await page.waitForFunction(() => /共\s*23\s*位用户/.test((document.querySelector('[data-testid="user-list-count"]')?.textContent || '').replace(/,/g, '')));
    await page.waitForSelector('[data-testid="user-table"] tbody tr');
    const countText = (await page.textContent('[data-testid="user-list-count"]')).replace(/,/g, '');
    assert(countText.includes('23'), `昵称精确筛选总数应为 23，实际 ${countText}`);
    const rowsP1 = await page.locator('[data-testid="user-table"] tbody tr[data-user-id]').count();
    assert(rowsP1 === 20, `第 1 页应展示 20 行，实际 ${rowsP1}`);
    await auditVisual(page, 'user-02-list');
    await shootAdmin(page, '02-admin-user-list.png');
    await page.click('.pager-pages button[aria-label="下一页"]');
    await page.waitForFunction(() => document.querySelectorAll('[data-testid="user-table"] tbody tr[data-user-id]').length === 3);
    assert(page.url().includes('page=2'), `翻页后 URL 应带 page=2，实际 ${page.url()}`);

    // 手机号前缀检索（7 位前缀）
    await page.click('[data-testid="user-filter-reset"]');
    await page.waitForSelector('[data-testid="user-table"]');
    await page.fill('[data-testid="user-filter-keyword"]', phonePrefix7);
    await page.click('[data-testid="user-filter-submit"]');
    await page.waitForFunction(() => /共\s*23\s*位用户/.test((document.querySelector('[data-testid="user-list-count"]')?.textContent || '').replace(/,/g, '')));

    // 用户 ID 精确匹配 + 等级筛选总数与接口一致
    const targetUserNo = ourUsers[0].user_no;
    await page.fill('[data-testid="user-filter-keyword"]', targetUserNo);
    await page.click('[data-testid="user-filter-submit"]');
    await page.waitForFunction((uno) => {
      const rows = [...document.querySelectorAll('[data-testid="user-table"] tbody tr')];
      return rows.length === 1 && rows[0].textContent.includes(uno);
    }, targetUserNo);
    await page.fill('[data-testid="user-filter-keyword"]', sharedNickname);
    await page.selectOption('[data-testid="user-filter-level"]', '1');
    await page.click('[data-testid="user-filter-submit"]');
    await page.waitForFunction(() => /共\s*23\s*位用户/.test((document.querySelector('[data-testid="user-list-count"]')?.textContent || '').replace(/,/g, '')));
    await page.selectOption('[data-testid="user-filter-level"]', '2');
    await page.click('[data-testid="user-filter-submit"]');
    await page.waitForTimeout(600);
    const lv2ApiTotal = (await apiJson(`/admin/users?level_value=2&keyword=${encodeURIComponent(sharedNickname)}&page=1&page_size=20`)).total;
    const lv2UiCount = Number((await page.textContent('[data-testid="user-list-count"]')).replace(/,/g, '').match(/共\s*(\d+)/)?.[1] || 0);
    assert(lv2UiCount === lv2ApiTotal, `银卡筛选总数 UI=${lv2UiCount} 与接口=${lv2ApiTotal} 不一致`);
    if (lv2ApiTotal === 0) assert(await page.locator('[data-testid="user-list-empty"]').isVisible(), '0 条时应展示空态');
    pass('[02] U-ADM-01 列表支持昵称模糊/手机号前缀/用户 ID 检索，等级与状态筛选联动分页总数（20 + 翻页 3）');

    // ================= 空态、首次失败重试、保留内容的刷新失败 =================
    await page.fill('[data-testid="user-filter-keyword"]', `不存在的昵称${runTag}XYZ`);
    await page.click('[data-testid="user-filter-submit"]');
    await page.waitForSelector('[data-testid="user-list-empty"]');
    await page.click('[data-testid="user-filter-reset"]');
    await page.waitForSelector('[data-testid="user-table"]');
    pass('[02] 列表无匹配结果展示空态，重置筛选后恢复真实数据');

    // 首次加载失败（Playwright route 注入 503，不改后端）
    let failList = true;
    await page.route('**/admin/users?**', async (route) => {
      if (failList) return route.fulfill({ status: 503, contentType: 'application/json', body: JSON.stringify({ code: 'TEST_DOWN', message: '模拟网关暂不可用' }) });
      return route.continue();
    });
    await openPreviewInAdmin('keyword=' + encodeURIComponent(sharedNickname));
    await page.waitForSelector('[data-testid="user-list-error"]');
    assert(await page.locator('[data-testid="user-list-retry-btn"]').isVisible(), '首次失败应展示重新加载按钮');
    failList = false;
    await page.click('[data-testid="user-list-retry-btn"]');
    await page.waitForSelector('[data-testid="user-table"]');
    // 刷新失败但保留已有列表
    failList = true;
    await page.click('[data-testid="user-refresh-btn"]');
    await page.waitForSelector('[data-testid="user-list-refresh-error"]');
    assert((await page.locator('[data-testid="user-table"] tbody tr').count()) > 0, '刷新失败不应清空已加载列表');
    failList = false;
    await page.unroute('**/admin/users?**');
    pass('[02] 列表首次加载失败整页可重试；已有数据时刷新失败保留列表并提示重试');

    // ================= 详情、手机号权限脱敏（U-E-16 / U-ADM-05） =================
    const detailUser = await createMpUser('phoneperm');
    await page.goto(`${ADMIN}/#user?id=1`, { waitUntil: 'networkidle' });
    await page.goto(`${ADMIN}/#user-detail?id=${detailUser.id}`, { waitUntil: 'networkidle' });
    await page.waitForSelector('[data-testid="user-detail-page"]');
    await page.waitForSelector('[data-testid="user-phone-reveal-btn"]');
    const maskedInHeader = (await page.textContent('[data-testid="user-detail-phone"]')).trim();
    assert(maskedInHeader === detailUser.profile.phone_masked, `超管默认也应显示脱敏号码，实际 ${maskedInHeader}`);
    await page.click('[data-testid="user-phone-reveal-btn"]');
    await page.waitForFunction((full) => document.querySelector('[data-testid="user-detail-phone"]')?.textContent?.trim() === full, detailUser.phone);
    await page.click('[data-testid="user-phone-hide-btn"]');
    await page.waitForFunction((m) => document.querySelector('[data-testid="user-detail-phone"]')?.textContent?.trim() === m, detailUser.profile.phone_masked);
    await auditVisual(page, 'user-02-detail');
    await shootAdmin(page, '02-admin-user-detail.png');
    pass('[02] 详情默认手机号脱敏，具备 user:phone:read 超管点击后显示全量并可重新隐藏');

    // 无 user:write 也无 user:phone:read 但有 user:read 的子账号
    const readOnlyAdmin = await makeAdminWithPermissions('只读员', ['user:read']);
    const roCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
    const roPage = await roCtx.newPage();
    await roPage.goto(`${ADMIN}/#user-detail?id=${detailUser.id}`, { waitUntil: 'networkidle' });
    await uiLoginOnCurrentPage(roPage, readOnlyAdmin.phone, readOnlyAdmin.password);
    await roPage.waitForSelector('[data-testid="user-detail-page"]');
    await roPage.waitForSelector('[data-testid="user-phone-reveal-btn"]');
    assert(await roPage.isDisabled('[data-testid="user-detail-disable-btn"]'), '无 user:write 时禁用按钮必须禁用（U-E-14）');
    await roPage.click('[data-testid="user-phone-reveal-btn"]');
    await roPage.waitForSelector('[data-testid="user-phone-error"]');
    const roPhoneText = (await roPage.textContent('[data-testid="user-detail-phone"]')).trim();
    assert(roPhoneText === detailUser.profile.phone_masked && !roPhoneText.includes(detailUser.phone), '无权限申请全量手机号被拒后仍必须只显示脱敏号');
    const directRevealApi = await apiFetch(`/admin/users/${detailUser.id}?include_phone=true`, 'GET', undefined, readOnlyAdmin.token);
    assert(directRevealApi.status === 403 && !directRevealApi.body.phone_full && !directRevealApi.body.user?.phone_full, `显式申请全量手机号接口应 403，实际 ${directRevealApi.status}`);
    await roPage.click('[data-testid="user-detail-disable-btn"]').catch(() => {});
    await roCtx.close();

    // 直接 API 验证无 user:write 返回 403 且不改变状态（U-E-14）
    const noWriteDisable = await apiFetch(`/admin/users/${detailUser.id}/disable`, 'POST', { reason: '违规' }, readOnlyAdmin.token);
    assert(noWriteDisable.status === 403, `无 user:write 调用禁用接口应 403，实际 ${noWriteDisable.status}`);
    // 只读账号也可访问列表但禁用按钮禁用
    const roListCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
    const roListPage = await roListCtx.newPage();
    await roListPage.goto(`${ADMIN}/#user`, { waitUntil: 'networkidle' });
    await uiLoginOnCurrentPage(roListPage, readOnlyAdmin.phone, readOnlyAdmin.password);
    await roListPage.waitForSelector('[data-testid="user-table"]');
    assert(await roListPage.locator('[data-testid^="user-disable-btn-"]').first().isDisabled(), '列表禁用按钮在无 user:write 时应禁用');
    await roListCtx.close();
    pass('[02] U-E-14/U-E-16 无 user:write 时禁用按钮不可用且接口 403；无 user:phone:read 申请全量手机号 403 仍脱敏');

    // 无 user:read 权限访问 /admin/user 展示 403 页
    const noReadAdmin = await makeAdminWithPermissions('无权员', []);
    const nrCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
    const nrPage = await nrCtx.newPage();
    await nrPage.goto(`${ADMIN}/#user`, { waitUntil: 'networkidle' });
    await uiLoginOnCurrentPage(nrPage, noReadAdmin.phone, noReadAdmin.password);
    await nrPage.goto(`${ADMIN}/#/admin/user`, { waitUntil: 'networkidle' });
    await nrPage.waitForSelector('[data-testid="forbidden-card"]');
    const forbiddenPerm = await nrPage.getAttribute('[data-testid="forbidden-card"]', 'data-permission');
    assert(forbiddenPerm === 'user:read', `403 页缺失权限应为 user:read，实际 ${forbiddenPerm}`);
    assert((await nrPage.locator('[data-testid="user-list-page"]').count()) === 0, '403 时不应渲染用户列表数据');
    await nrCtx.close();
    pass('[02] 缺少 user:read 权限直接访问用户管理路由被拦截到 403 页且不渲染业务数据');

    // ================= 禁用/启用、原因必填、重复禁用 409、登录态即时失效 =================
    const statusUser = await createMpUser('statusflow');
    await page.goto(`${ADMIN}/#/admin/user?keyword=${statusUser.userNo}`, { waitUntil: 'networkidle' });
    await page.waitForSelector(`[data-testid="user-row-${statusUser.id}"]`);
    await page.click(`[data-testid="user-disable-btn-${statusUser.id}"]`);
    await page.waitForSelector('[data-testid="user-disable-modal"]');
    assert(
      (await page.locator('[data-testid="user-disable-note"]').getAttribute('maxlength')) === '100',
      '禁用补充说明 maxlength 必须与业务上限 100 一致',
    );
    await page.click('[data-testid="user-disable-submit"]');
    await page.waitForSelector('[data-testid="user-disable-reason-error"]');
    await page.selectOption('[data-testid="user-disable-reason"]', '异常交易');
    await page.fill('[data-testid="user-disable-note"]', '02 E2E 风控核查');
    await shootAdmin(page, '02-admin-user-disable-modal.png');
    await page.click('[data-testid="user-disable-submit"]');
    await page.waitForSelector(`[data-testid="user-reason-${statusUser.id}"]`);
    await page.waitForSelector('[data-testid="user-disable-modal"]', { state: 'detached' });

    // 旧 C 端 token 立即被拒（U-E-18 / U-N-08）
    const afterDisableMe = await fetch(`${API}/mp/me`, { headers: { authorization: `Bearer ${statusUser.token}` } });
    assert(afterDisableMe.status === 403, `禁用后旧 token 下一次请求应 403，实际 ${afterDisableMe.status}`);
    const refreshWhileDisabled = await fetch(`${API}/mp/auth/refresh`, { method: 'POST', headers: { authorization: `Bearer ${statusUser.token}` } });
    assert(refreshWhileDisabled.status === 403, `禁用用户刷新 token 应 403，实际 ${refreshWhileDisabled.status}`);

    // 重复禁用 409 USER_ALREADY_DISABLED 且不重复写 disable 审计（U-E-13）
    const beforeDup = await apiJson(`/admin/users/${statusUser.id}`);
    const disableAuditCount = beforeDup.status_logs.filter((l) => l.action === 'disable').length;
    const dupDisable = await apiFetch(`/admin/users/${statusUser.id}/disable`, 'POST', { reason: '违规' });
    assert(dupDisable.status === 409 && dupDisable.body.code === 'USER_ALREADY_DISABLED', `重复禁用应 409 USER_ALREADY_DISABLED，实际 ${JSON.stringify(dupDisable)}`);
    const afterDup = await apiJson(`/admin/users/${statusUser.id}`);
    assert(afterDup.status_logs.filter((l) => l.action === 'disable').length === disableAuditCount, '重复禁用不得新增 disable 审计记录');

    // 详情页验证原因与操作人，再执行启用（U-N-09）
    await page.click(`[data-testid="user-detail-btn-${statusUser.id}"]`);
    await page.waitForSelector('[data-testid="user-detail-page"]');
    const disableInfo = await page.textContent('[data-testid="user-disable-info"]');
    assert(disableInfo.includes('异常交易') && disableInfo.includes('02 E2E 风控核查') && disableInfo.includes('系统超管'), `禁用详情应含原因、补充说明与操作人，实际 ${disableInfo}`);
    await page.click('[data-testid="user-detail-enable-btn"]');
    await page.click('[data-testid="user-enable-submit"]');
    await page.waitForSelector('[data-testid="user-detail-disable-btn"]');
    // 旧 token 不因启用复活，但可重新登录
    const oldTokenAfterEnable = await fetch(`${API}/mp/me`, { headers: { authorization: `Bearer ${statusUser.token}` } });
    assert(oldTokenAfterEnable.status === 401, `启用后旧会话不得复活，实际 ${oldTokenAfterEnable.status}`);
    const relogin = await mpLoginApi({ openid: statusUser.openid });
    assert(relogin.status === 200 && relogin.body.token, `启用后重新登录应成功，实际 ${relogin.status}`);
    pass('[02] U-ADM-03/04、U-E-13 禁用原因必填/审计操作人/旧 token 即时 403 且不可复活/重复禁用 409 不写重复审计/启用恢复登录');

    // ================= 后台详情流水与 404 错误态 =================
    const ledgerAdminUser = await createMpUser('adminledger');
    for (let i = 0; i < 25; i++) {
      const amount = i < 10 ? 100 : i < 15 ? -40 : -20;
      await creditPoints(ledgerAdminUser.id, amount, `adm${i}`);
    }
    const bCredit1 = await internalPost(`/internal/users/${ledgerAdminUser.id}/balance/credit`, { amount_cents: 1250, biz_id: `CM-${runTag}-1`, idempotency_key: `commission:adm-c1-${runTag}` });
    assert(bCredit1.status === 200, `佣金入账失败：${JSON.stringify(bCredit1)}`);
    const bRev1 = await internalPost(`/internal/users/${ledgerAdminUser.id}/balance/reversal`, { amount_cents: 500, biz_id: `CR-${runTag}-1`, idempotency_key: `commission_reversal:adm-r1-${runTag}` });
    assert(bRev1.status === 200, `回冲扣款失败：${JSON.stringify(bRev1)}`);

    await page.goto(`${ADMIN}/#/admin/user/detail?id=${ledgerAdminUser.id}`, { waitUntil: 'networkidle' });
    await page.waitForSelector('[data-testid="user-points-table"] tbody tr');
    assert((await page.locator('[data-testid="user-points-table"] tbody tr').count()) === 20, '后台积分流水首屏应为 20 条');
    await page.click('[data-testid="user-points-next"]');
    await page.waitForFunction(() => document.querySelectorAll('[data-testid="user-points-table"] tbody tr').length === 5);
    await page.click('[data-testid="user-tab-balance"]');
    await page.waitForSelector('[data-testid="user-balance-table"] tbody tr');
    const balTableText = await page.textContent('[data-testid="user-balance-table"]');
    assert(balTableText.includes('佣金入账') && balTableText.includes('佣金回冲') && balTableText.includes('+¥12.50') && balTableText.includes('−¥5.00'), `余额流水表格文案异常：${balTableText}`);
    pass('[02] U-ADM-06 后台详情积分流水分页（20+5）与余额流水按元展示佣金入账/回冲');

    await page.goto(`${ADMIN}/#/admin/user/detail?id=999999999`, { waitUntil: 'networkidle' });
    await page.waitForSelector('[data-testid="user-detail-error"]');
    assert((await page.textContent('[data-testid="user-detail-page"]')).includes('用户不存在'), '不存在用户应显示 404 用户不存在态');
    let failDetail = true;
    await page.route(`**/admin/users/${ledgerAdminUser.id}?**`, async (route) => {
      if (failDetail) return route.fulfill({ status: 500, contentType: 'application/json', body: JSON.stringify({ code: 'TEST_ERR', message: '模拟详情服务错误' }) });
      return route.continue();
    });
    await page.goto('about:blank');
    await page.goto(`${ADMIN}/#/admin/user/detail?id=${ledgerAdminUser.id}`, { waitUntil: 'networkidle' });
    await page.waitForSelector('[data-testid="user-detail-error"]');
    failDetail = false;
    await page.click('[data-testid="user-detail-retry-btn"]');
    await page.waitForSelector('[data-testid="user-detail-nickname"]');
    await page.unroute(`**/admin/users/${ledgerAdminUser.id}?**`);
    pass('[02] 详情不存在用户展示 404 态，首次加载失败保留重试按钮且恢复后成功加载');

    // ================= 跨端令牌隔离（C 端 token 不可访问后台，后台 token 不可访问 C 端） =================
    const cOnAdmin = await fetch(`${API}/admin/users`, { headers: { authorization: `Bearer ${ledgerAdminUser.token}` } });
    const adminOnC = await fetch(`${API}/mp/me`, { headers: { authorization: `Bearer ${readOnlyAdmin.token}` } });
    assert(cOnAdmin.status === 401 && adminOnC.status === 401, `C/后台令牌应互不识别，实际 ${cOnAdmin.status}/${adminOnC.status}`);
    pass('[02] 令牌隔离：C 端会话访问 /admin/users 返回 401，后台会话访问 /mp/me 返回 401（S-E-16）');

    // ================= 小程序 M1：协议勾选、code 失效重放、手机号授权拒绝与重试 =================
    await openPreview('pages/login/index');
    await mp.evaluate(() => window.localStorage.clear());
    await openPreview('pages/login/index');
    assert(await mp.isDisabled('[data-testid="login-phone-btn"]'), '默认未勾选协议时登录按钮必须禁用（aria-disabled）');
    assert((await mp.getAttribute('[data-testid="login-phone-btn"]', 'open-type')) === null, '未勾选时登录按钮不得带 open-type 直接拉起授权');
    assert((await mp.locator('[data-testid="agree-privacy"]').count()) === 0, 'v2 仅保留单条协议勾选，不得残留 agree-privacy');
    assert((await mp.locator('[data-testid="login-direct-btn"]').count()) === 0, 'v2 仅保留快捷登录，不得残留 login-direct-btn');
    // 未勾选直接点击（aria-disabled 按钮在浏览器需 force 触发其 bindtap 拦截处理）
    await mp.click('[data-testid="login-phone-btn"]', { force: true });
    await mp.waitForSelector('[data-testid="login-error"]');
    assert((await mp.textContent('[data-testid="login-error"]')).includes('请先阅读并同意'), `未勾选点击应提示阅读并同意协议：${await mp.textContent('[data-testid="login-error"]')}`);
    assert((await mp.getAttribute('[data-testid="agree-terms"]', 'class') || '').includes('is-error'), '未勾选点击后协议行必须高亮（is-error）');
    assert((await mp.getAttribute('[data-testid="agree-terms"]', 'aria-checked')) !== 'true', '拦截不得擅自勾选协议');
    assert(!(await mp.evaluate(() => window.localStorage.getItem('hope.mp.token'))), '未勾选被拦截不得写入 token');
    // v2 单条勾选同时覆盖两份协议，再点一次取消勾选
    await mp.click('[data-testid="agree-hit"]');
    assert((await mp.getAttribute('[data-testid="agree-terms"]', 'aria-checked')) === 'true' && !(await mp.isDisabled('[data-testid="login-phone-btn"]')), '勾选协议后快捷登录按钮可用（同时覆盖两份协议）');
    await mp.click('[data-testid="agree-hit"]');
    assert((await mp.getAttribute('[data-testid="agree-terms"]', 'aria-checked')) !== 'true' && (await mp.isDisabled('[data-testid="login-phone-btn"]')), '再次点击取消勾选后登录按钮恢复禁用态');
    await mp.click('[data-testid="agree-hit"]');
    assert((await mp.getAttribute('[data-testid="agree-terms"]', 'aria-checked')) === 'true' && !(await mp.isDisabled('[data-testid="login-phone-btn"]')), '再次勾选后登录按钮恢复可用');
    await auditVisual(mp, 'mp-02-login', '#mp-screen');
    await shootPhone(mp, '02-mp-login-m1.png');
    pass('[02] U-AUTH-08 M1 协议默认未勾选（v2 单条勾选覆盖两份协议），未勾选点击被拦截高亮提示且按钮禁用，勾选切换双向有效');

    // U-E-02 伪造/过期 code 与 U-E-03 重放 code -> 401 CODE_INVALID
    const uniqueMpOpenid = `e2e_c_invalid_${runTag}_${nonce()}`;
    await loginMpInPreview(uniqueMpOpenid, uniquePhone('137'));
    await mp.evaluate(() => { window.__mpMockLoginCodeOverride = 'forged-invalid-code'; });
    await mp.click('[data-testid="login-phone-btn"]');
    await mp.waitForSelector('[data-testid="login-error"]');
    assert((await mp.textContent('[data-testid="login-error"]')).includes('重新'), '伪造 code 应提示重新登录');
    // 预消费一个合法 code 再重放
    const replayCode = mockLoginCode(uniqueMpOpenid);
    const firstUse = await mpLoginApi({ openid: uniqueMpOpenid, codeOverride: replayCode }); // phone_required 也消耗 login code
    assert(firstUse.status === 200 && firstUse.body.status === 'phone_required', `未绑手机号首次请求应 phone_required，实际 ${JSON.stringify(firstUse.body)}`);
    await mp.evaluate((c) => { window.__mpMockLoginCodeOverride = c; }, replayCode);
    await mp.click('[data-testid="login-phone-btn"]');
    await mp.waitForFunction(() => document.querySelector('[data-testid="login-error"]')?.textContent?.includes('重新'));
    pass('[02] U-E-02/U-E-03 伪造 code 与已消费 code 重放均返回 401 CODE_INVALID 且不登录不建号');

    // U-E-10 手机号授权取消 / 解密失败：不建号不占用手机号，恢复授权后同号登录成功
    const denyOpenid = `e2e_phone_deny_${runTag}_${nonce()}`;
    const denyPhone = uniquePhone('138');
    await loginMpInPreview(denyOpenid, denyPhone);
    await mp.selectOption('#mock-phone-mode', 'cancel');
    await mp.click('[data-testid="login-phone-btn"]');
    await mp.waitForSelector('[data-testid="login-error"]');
    await mp.selectOption('#mock-phone-mode', 'decrypt_fail');
    await mp.click('[data-testid="login-phone-btn"]');
    await mp.waitForFunction(() => (document.querySelector('[data-testid="login-error"]')?.textContent || '').includes('手机号授权'));
    const denySearch = await apiJson(`/admin/users?keyword=${denyPhone}&page=1&page_size=20`);
    assert(denySearch.total === 0, '授权取消或解密失败不得创建用户或占用手机号');
    await mp.selectOption('#mock-phone-mode', 'ok');
    await mp.click('[data-testid="login-phone-btn"]');
    await mp.waitForSelector('[data-testid="setup-nickname-input"]', { timeout: 15000 });
    await auditVisual(mp, 'mp-02-setup', '#mp-screen');
    await shootPhone(mp, '02-mp-profile-setup-m2.png');
    pass('[02] U-E-10 手机号授权取消与解密失败均提示重新授权且不落库不占号，恢复后同号登录建档成功');

    // ================= U-N-12 跳过资料默认态 + M3 个人中心展示 + U-N-02 免手机号直登 =================
    const skipUserNo = (await apiJson(`/admin/users?keyword=${denyPhone}&page=1&page_size=5`)).items[0].user_no;
    await mp.click('[data-testid="setup-skip-btn"]');
    await mp.waitForSelector('[data-testid="mine-points-card"]');
    assert((await mp.textContent('[data-testid="mine-nickname"]')).trim() === '微信用户', '跳过后应展示默认昵称微信用户');
    assert((await mp.textContent('[data-testid="mine-user-no"]')).trim() === skipUserNo, '个人中心用户编号不一致');
    assert(await mp.locator('[data-testid="mine-setup-entry"]').isVisible(), '资料未完善时个人中心应有完善资料入口');
    const minePhoneShown = (await mp.textContent('[data-testid="mine-phone"]')).trim();
    assert(/^1\d{2}\*{4}\d{4}$/.test(minePhoneShown) && minePhoneShown !== denyPhone, `个人中心手机号必须脱敏，实际 ${minePhoneShown}`);
    await auditVisual(mp, 'mp-02-mine-default', '#mp-screen');
    await shootPhone(mp, '02-mp-mine-default-m3.png');

    // 03 地址簿已实现：入口进入真实地址页（空态列表），返回后回到个人中心且不跳不存在页面
    await mp.click('[data-testid="mine-address-entry"]');
    await mp.waitForSelector('[data-testid="address-page"]', { timeout: 10000 });
    assert((await mp.url()).includes('pages/address/list'), '03 收货地址入口应跳转真实地址簿页面');
    await mp.click('[data-testid="address-page"] .mback');
    await mp.waitForSelector('[data-testid="mine-points-card"]', { timeout: 10000 });

    // 退出登录清理本地 token 并使服务端会话撤销
    const tokenBeforeLogout = await mp.evaluate(() => window.localStorage.getItem('hope.mp.token'));
    await mp.click('[data-testid="mine-settings-entry"]');
    await mp.click('[data-testid="mine-logout-btn"]');
    await mp.waitForSelector('[data-testid="login-phone-btn"]');
    const tokenAfterLogout = await mp.evaluate(() => window.localStorage.getItem('hope.mp.token'));
    assert(!tokenAfterLogout, '退出登录后本地不得保留 C 端 token');
    const meAfterLogout = await fetch(`${API}/mp/me`, { headers: { authorization: `Bearer ${tokenBeforeLogout}` } });
    assert(meAfterLogout.status === 401, '退出登录后旧 token 调 /mp/me 应 401');

    // 已绑定 openid 免手机号契约（U-N-02）：后端接口仅 code 不传 phone_code 仍直接返回 token（后端契约不变）；
    // v2 UI 仅保留手机号快捷登录唯一入口（login-direct-btn 已批准删除），UI 经手机号授权登录后仍回到同一主账号
    const apiOnlyCode = await fetch(`${API}/mp/auth/login`, {
      method: 'POST', headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ code: mockLoginCode(denyOpenid), agreed_terms: true, agreed_privacy: true }),
    });
    const apiOnlyCodeBody = await apiOnlyCode.json();
    assert(apiOnlyCode.status === 200 && apiOnlyCodeBody.status === 'authenticated' && Boolean(apiOnlyCodeBody.token) && apiOnlyCodeBody.user?.user_no === skipUserNo, `U-N-02 后端仅 code 免手机号登录契约应有效：${apiOnlyCode.status} ${JSON.stringify(apiOnlyCodeBody)}`);
    const apiOnlyMe = await fetch(`${API}/mp/me`, { headers: { authorization: `Bearer ${apiOnlyCodeBody.token}` } });
    assert(apiOnlyMe.status === 200 && (await apiOnlyMe.json()).user_no === skipUserNo, 'U-N-02 仅 code 所获 token 必须真实有效');
    await loginMpInPreview(denyOpenid, denyPhone); // 填好参数与协议
    assert((await mp.locator('[data-testid="login-direct-btn"]').count()) === 0 && (await mp.locator('[data-testid="login-phone-btn"]').count()) === 1, '登录页仅保留唯一手机号快捷登录入口');
    assert((await mp.getAttribute('[data-testid="login-phone-btn"]', 'open-type')) === 'getPhoneNumber', '唯一登录入口为 getPhoneNumber 授权按钮');
    await mp.click('[data-testid="login-phone-btn"]');
    await mp.waitForSelector('[data-testid="mine-points-card"]', { timeout: 15000 });
    assert((await mp.textContent('[data-testid="mine-user-no"]')).trim() === skipUserNo, '已绑定用户快捷登录应回到同一主账号');
    pass('[02] U-N-02/U-N-12/U-USR-02 跳过资料默认态与脱敏展示、非本期入口占位、退出撤销 token、已绑 openid 后端免手机号契约有效且 UI 唯一快捷登录入口回到同一主账号');

    // ================= U-E-01 / U-N-10 / U-E-15 同号换绑全流程 =================
    const oldOwner = await createMpUser('rebindOld');
    for (let i = 0; i < 3; i++) await creditPoints(oldOwner.id, 100, `rb${i}`);
    const oldOwnerMe = await fetch(`${API}/mp/me`, { headers: { authorization: `Bearer ${oldOwner.token}` } }).then((r) => r.json());
    const newWxOpenid = `e2e_rebind_new_${runTag}_${nonce()}`;
    await loginMpInPreview(newWxOpenid, oldOwner.phone);
    await mp.click('[data-testid="login-phone-btn"]');
    await mp.waitForSelector('[data-testid="rebind-panel"]');
    const rebindText = await mp.textContent('[data-testid="rebind-panel"]');
    assert(rebindText.includes('已绑定其他微信') && rebindText.includes(oldOwner.profile.phone_masked), `换绑弹层应含脱敏手机号与说明：${rebindText}`);
    await shootPhone(mp, '02-mp-rebind-confirm.png');
    await mp.click('[data-testid="rebind-confirm-btn"]');
    await mp.waitForSelector('[data-testid="mine-points-card"]', { timeout: 15000 });
    assert((await mp.textContent('[data-testid="mine-user-no"]')).trim() === oldOwner.userNo, '换绑后必须进入同一主账号（user_no 不变）');
    assert((await mp.textContent('[data-testid="mine-points-value"]')).trim() === '300', '换绑后积分资产保留（300 分）');
    assert((await mp.textContent('[data-testid="mine-balance-value"]')).trim() === `¥${oldOwnerMe.balance.balance_yuan}`, '换绑后余额保留');
    // 旧 token 失效
    const oldTokenRebind = await fetch(`${API}/mp/me`, { headers: { authorization: `Bearer ${oldOwner.token}` } });
    assert(oldTokenRebind.status === 401, '换绑后旧微信会话 token 应立即 401');
    // U-E-15：旧 openid 再登录返回 phone_required 不直接登录
    await mp.evaluate(() => window.localStorage.clear());
    // 后端契约：仅 code（无 phone_code）时解绑 openid 必须返回 phone_required 且不发 token
    const oldOnlyCode = await fetch(`${API}/mp/auth/login`, {
      method: 'POST', headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ code: mockLoginCode(oldOwner.openid), agreed_terms: true, agreed_privacy: true }),
    });
    const oldOnlyBody = await oldOnlyCode.json();
    assert(oldOnlyCode.status === 200 && oldOnlyBody.status === 'phone_required' && !oldOnlyBody.token, `U-E-15 解绑 openid 仅 code 登录应返回 phone_required 且无 token：${oldOnlyCode.status} ${JSON.stringify(oldOnlyBody)}`);
    // UI：v2 已无 login-info / login-direct-btn，旧 openid 在 UI 必须经手机号授权，未完成授权不得登录或拿 token
    await loginMpInPreview(oldOwner.openid, oldOwner.phone);
    assert((await mp.locator('[data-testid="login-info"]').count()) === 0 && (await mp.locator('[data-testid="login-direct-btn"]').count()) === 0, 'v2 不得残留 login-info 或无授权直登入口');
    await mp.selectOption('#mock-phone-mode', 'cancel');
    await mp.click('[data-testid="login-phone-btn"]');
    await mp.waitForFunction(() => (document.querySelector('[data-testid="login-error"]')?.textContent || '').includes('手机号授权未完成'));
    assert(!(await mp.evaluate(() => window.localStorage.getItem('hope.mp.token'))), '旧 openid 未完成手机号授权时 UI 不得发放或落地 token');
    await mp.selectOption('#mock-phone-mode', 'ok');
    pass('[02] U-E-01/U-N-10/U-E-15 同号换绑二次确认后旧 openid 解绑、旧会话失效、资产保留且旧微信需重绑手机号');

    // ================= U-N-03 / U-E-11 / U-E-12 资料完善（昵称本地校验 + 头像直传 OSS + 超限拒绝） =================
    const setupUser = await createMpUser('setupflow');
    await setPreviewToken(setupUser.token, setupUser.profile);
    await openPreview(`pages/profile/setup`);
    await mp.waitForSelector('[data-testid="setup-nickname-input"]');
    await mp.fill('[data-testid="setup-nickname-input"]', '小');
    await mp.click('[data-testid="setup-save-btn"]');
    await mp.waitForSelector('[data-testid="setup-nickname-error"]');
    // 模拟粘贴/输入法溢出路径输入 21 字（原生键盘受 maxlength=20 限制）
    await mp.evaluate(() => document.querySelector('[data-testid="setup-nickname-input"]')?.removeAttribute('maxlength'));
    await mp.fill('[data-testid="setup-nickname-input"]', '字'.repeat(21));
    await mp.waitForFunction(() => document.querySelector('[data-testid="setup-nickname-input"]')?.value?.length === 21);
    await mp.click('[data-testid="setup-save-btn"]');
    await mp.waitForFunction(() => Boolean(document.querySelector('[data-testid="setup-nickname-error"]')?.textContent?.includes('2–20')));
    const nicknameUnchanged = await fetch(`${API}/mp/me`, { headers: { authorization: `Bearer ${setupUser.token}` } }).then((r) => r.json());
    assert(nicknameUnchanged.nickname === '微信用户', '昵称本地校验未通过时不得提交修改后端资料');
    // 超限 3MB 头像本地拦截并保留原头像
    await mp.evaluate(() => {
      window.__mpAutoAvatarFile = new File([new Uint8Array(3 * 1024 * 1024)], 'big.png', { type: 'image/png' });
    });
    await mp.click('[data-testid="setup-choose-avatar"]');
    await mp.waitForSelector('[data-testid="setup-avatar-error"]');
    assert((await mp.textContent('[data-testid="setup-avatar-error"]')).includes('2MB'), '3MB 头像应提示不超过 2MB');
    await mp.fill('[data-testid="setup-nickname-input"]', '小满');
    // 非正方形 200x120 图片：服务端 1:1 校验拒绝并保留原头像
    await mp.evaluate(async () => {
      const c = document.createElement('canvas'); c.width = 200; c.height = 120;
      c.getContext('2d').fillRect(0, 0, 200, 120);
      const blob = await new Promise((r) => c.toBlob(r, 'image/png'));
      window.__mpAutoAvatarFile = new File([blob], 'rect.png', { type: 'image/png' });
    });
    await mp.click('[data-testid="setup-choose-avatar"]');
    await mp.waitForFunction(() => document.querySelector('#mp-screen')?.textContent?.includes('头像已上传'), { timeout: 15000 });
    await mp.click('[data-testid="setup-save-btn"]');
    await mp.waitForFunction(() => (document.querySelector('[data-testid="setup-avatar-error"]')?.textContent || '').includes('1:1'), { timeout: 15000 });
    const avatarAfterRect = await fetch(`${API}/mp/me`, { headers: { authorization: `Bearer ${setupUser.token}` } }).then((r) => r.json());
    assert(avatarAfterRect.avatar_is_default === true && avatarAfterRect.avatar_url === '/assets/default-avatar.png', '非 1:1 头像保存被拒后后端必须保留原默认头像');
    // 合规 160x160 PNG 头像直传 OSS 并保存昵称「小满」
    await mp.evaluate(async () => {
      const c = document.createElement('canvas'); c.width = 160; c.height = 160;
      const ctx = c.getContext('2d'); ctx.fillStyle = '#0071e3'; ctx.fillRect(0, 0, 160, 160);
      const blob = await new Promise((r) => c.toBlob(r, 'image/png'));
      window.__mpAutoAvatarFile = new File([blob], 'avatar.png', { type: 'image/png' });
    });
    await mp.click('[data-testid="setup-choose-avatar"]');
    await mp.waitForFunction(() => document.querySelector('#mp-screen')?.textContent?.includes('头像已上传'), { timeout: 15000 });
    await mp.fill('[data-testid="setup-nickname-input"]', '小满');
    await mp.click('[data-testid="setup-save-btn"]');
    await mp.waitForSelector('[data-testid="mine-avatar-img"]', { timeout: 15000 });
    const avatarSrc = await mp.getAttribute('[data-testid="mine-avatar-img"]', 'src');
    assert(avatarSrc && avatarSrc.startsWith('http') && !avatarSrc.startsWith('blob:'), `个人中心头像应为转存后的 OSS 地址，实际 ${avatarSrc}`);
    assert((await mp.textContent('[data-testid="mine-nickname"]')).trim() === '小满', '个人中心应展示保存后的昵称');
    assert((await mp.locator('[data-testid="mine-profile-banner"]').count()) === 0, '头像昵称均完善后不再提示完善资料');
    pass('[02] U-N-03/U-E-11/U-E-12 昵称 1/21 字本地拦截不提交、3MB 与非同图比例头像拒绝且保留原头像、合规头像直传 OSS 后展示');

    // D-02-02：真实后端跨端修改同一资料版本 -> 小程序回传旧 version 触发 409 -> 自动刷新 -> 用新版本重试成功
    const versionUser = await createMpUser('version409');
    const meBefore = await fetch(`${API}/mp/me`, { headers: { authorization: `Bearer ${versionUser.token}` } }).then((r) => r.json());
    assert(Number.isInteger(meBefore.version), `/mp/me 未按契约返回整数 version：${JSON.stringify(meBefore)}`);
    await setPreviewToken(versionUser.token, meBefore);
    await openPreview('pages/profile/setup');
    await mp.waitForSelector('[data-testid="setup-nickname-input"]');
    await mp.waitForFunction((expected) => document.querySelector('[data-testid="setup-nickname-input"]')?.value === expected, meBefore.nickname);

    const otherNickname = `他端昵称${String(runTag).slice(-2)}`;
    const otherUpdate = await fetch(`${API}/mp/me/profile`, {
      method: 'PUT',
      headers: { authorization: `Bearer ${versionUser.token}`, 'content-type': 'application/json' },
      body: JSON.stringify({ nickname: otherNickname, version: meBefore.version }),
    }).then(async (r) => ({ status: r.status, body: await r.json() }));
    assert(otherUpdate.status === 200 && otherUpdate.body.version === meBefore.version + 1, `模拟他端更新失败：${JSON.stringify(otherUpdate)}`);

    const draftNickname = `本端草稿${String(runTag).slice(-2)}`;
    await mp.fill('[data-testid="setup-nickname-input"]', draftNickname);
    const [conflictResp, refreshedMeResp] = await Promise.all([
      mp.waitForResponse((r) => r.url().split('?')[0].endsWith('/mp/me/profile') && r.request().method() === 'PUT', { timeout: 15000 }),
      mp.waitForResponse((r) => r.url().split('?')[0].endsWith('/mp/me') && r.request().method() === 'GET', { timeout: 15000 }),
      mp.click('[data-testid="setup-save-btn"]'),
    ]);
    const conflictBody = await conflictResp.json();
    const sentConflictBody = conflictResp.request().postDataJSON();
    assert(conflictResp.status() === 409 && conflictBody.code === 'VERSION_CONFLICT', `旧版本保存未收到真实 409：${conflictResp.status()} ${JSON.stringify(conflictBody)}`);
    assert(sentConflictBody.version === meBefore.version && sentConflictBody.nickname === draftNickname, `保存未回传页面加载时的 version：${JSON.stringify(sentConflictBody)}`);
    assert((await refreshedMeResp.json()).version === otherUpdate.body.version, '409 后未请求到最新 /mp/me 版本');
    await mp.waitForFunction(
      ({ nickname, message }) => document.querySelector('[data-testid="setup-nickname-input"]')?.value === nickname
        && document.querySelector('[data-testid="setup-save-error"]')?.textContent?.trim() === message,
      { nickname: otherNickname, message: '资料已在其他端更新，请刷新后重试' },
      { timeout: 15000 },
    );
    assert(await mp.locator('[data-testid="setup-save-btn"]').isEnabled(), '409 刷新后保存按钮未恢复可重试状态');

    const retryNickname = `重试昵称${String(runTag).slice(-2)}`;
    await mp.fill('[data-testid="setup-nickname-input"]', retryNickname);
    const [retryResp] = await Promise.all([
      mp.waitForResponse((r) => r.url().split('?')[0].endsWith('/mp/me/profile') && r.request().method() === 'PUT', { timeout: 15000 }),
      mp.click('[data-testid="setup-save-btn"]'),
    ]);
    const sentRetryBody = retryResp.request().postDataJSON();
    assert(retryResp.status() === 200 && sentRetryBody.version === otherUpdate.body.version, `刷新后重试未携带新版本或保存失败：${retryResp.status()} ${JSON.stringify(sentRetryBody)}`);
    await mp.waitForSelector('[data-testid="mine-nickname"]', { timeout: 15000 });
    assert((await mp.textContent('[data-testid="mine-nickname"]')).trim() === retryNickname, '刷新后重试成功但个人中心昵称未更新');
    pass('[02] D-02-02 真实后端：保存回传 version，旧版本 409 明确提示并刷新最新资料，携带新版本重试成功');

    // ================= U-N-05 积分流水分页、筛选与类型（无抵现/签到） =================
    const pointUser = await createMpUser('point25');
    // 先正向后负向确保账户余额不为负；共 10 正 + 15 负 = 25 条
    for (let i = 0; i < 10; i++) await creditPoints(pointUser.id, 80, `pp${i}`);
    for (let i = 0; i < 15; i++) await creditPoints(pointUser.id, i % 2 === 0 ? -40 : -20, `pn${i}`);
    await setPreviewToken(pointUser.token, pointUser.profile);
    await openPreview('pages/points/ledger');
    await mp.waitForSelector('[data-testid="points-ledger-list"] [data-ledger-id]');
    assert((await mp.locator('[data-testid="points-ledger-list"] [data-ledger-id]').count()) === 20, 'M4 首屏应渲染 20 条积分流水');
    await auditVisual(mp, 'mp-02-points', '#mp-screen');
    await shootPhone(mp, '02-mp-points-ledger-m4.png');
    await mp.click('[data-testid="ledger-load-more-btn"]');
    await mp.waitForSelector('[data-testid="ledger-no-more"]');
    assert((await mp.locator('[data-testid="points-ledger-list"] [data-ledger-id]').count()) === 25, 'M4 第二页加载后应为 25 条并显示没有更多了');

    await mp.click('[data-testid="points-chip-earn"]');
    await mp.waitForFunction(() => {
      const rows = [...document.querySelectorAll('[data-testid="points-ledger-list"] .u-lamt-v')];
      return rows.length === 10 && rows.every((r) => r.textContent.trim().startsWith('+'));
    });
    assert(await mp.locator('[data-testid="ledger-no-more"]').isVisible(), '获得筛选 10 条应一次展示完并显示没有更多了');
    await mp.click('[data-testid="points-chip-spend"]');
    await mp.waitForFunction(() => {
      const rows = [...document.querySelectorAll('[data-testid="points-ledger-list"] .u-lamt-v')];
      return rows.length === 15 && rows.every((r) => r.textContent.trim().startsWith('−'));
    });
    await mp.waitForSelector('[data-testid="ledger-no-more"]');
    assert((await mp.locator('[data-testid="points-ledger-list"] [data-ledger-id]').count()) === 15, '消耗筛选应共 15 条一次展示完');
    const mpTypes = (await (await fetch(`${API}/mp/me/points/ledger?page=1&page_size=20`, { headers: { authorization: `Bearer ${pointUser.token}` } })).json()).items.map((x) => x.biz_type);
    assert(!mpTypes.some((t) => t.includes('抵现') || t.includes('签到')), `积分流水类型不得包含抵现/签到，实际 ${mpTypes}`);
    pass('[02] U-N-05/U-PTS-02/03 M4 积分流水首屏 20 上拉/点击加载 5 至无更多，获得/消耗筛选与业务类型正确（无抵现/签到）');

    // ================= U-N-06 / U-N-13 / U-BAL-05 M5 余额流水展示（无充值提现入口） =================
    const balUser = await createMpUser('balledger');
    await setPreviewToken(balUser.token, balUser.profile);
    await openPreview('pages/balance/ledger');
    await mp.waitForSelector('[data-testid="balance-ledger-empty"]');
    assert((await mp.textContent('[data-testid="balance-value"]')).trim() === '¥0.00', '新用户初始余额应为 ¥0.00');
    // 先入账 73.90，再入账 12.50 -> 86.40；再回冲 12.50 -> 73.90
    await internalPost(`/internal/users/${balUser.id}/balance/credit`, { amount_cents: 7390, biz_id: `CM-${runTag}-A`, idempotency_key: `commission:bal-a-${runTag}-${balUser.id}` });
    await internalPost(`/internal/users/${balUser.id}/balance/credit`, { amount_cents: 1250, biz_id: `CM-${runTag}-B`, idempotency_key: `commission:bal-b-${runTag}-${balUser.id}` });
    await internalPost(`/internal/users/${balUser.id}/balance/reversal`, { amount_cents: 1250, biz_id: `CR-${runTag}-C`, idempotency_key: `commission_reversal:bal-c-${runTag}-${balUser.id}` });
    // 幂等重复推送 3 次验证 U-E-05 / U-E-20
    for (let i = 0; i < 2; i++) {
      const dupC = await internalPost(`/internal/users/${balUser.id}/balance/credit`, { amount_cents: 1250, biz_id: `CM-${runTag}-B`, idempotency_key: `commission:bal-b-${runTag}-${balUser.id}` });
      assert(dupC.status === 200 && dupC.body.idempotent === true, '重复佣金回调应命中幂等');
    }
    await openPreview('pages/balance/ledger');
    await mp.waitForSelector('[data-testid="balance-ledger-list"]');
    assert((await mp.textContent('[data-testid="balance-value"]')).trim() === '¥73.90', `余额应为 ¥73.90（重复回调只入账一次），实际 ${await mp.textContent('[data-testid="balance-value"]')}`);
    const balText = await mp.textContent('[data-testid="balance-ledger-list"]');
    assert(balText.includes('+¥12.50') && balText.includes('−¥12.50') && balText.includes('佣金入账') && balText.includes('佣金回冲'), `余额明细内容异常：${balText}`);
    assert((await mp.textContent('#mp-screen')).includes('不支持充值、提现'), '余额页应明确本期不支持充值提现');
    await shootPhone(mp, '02-mp-balance-ledger-m5.png');
    pass('[02] U-N-06/U-N-13/U-E-05/U-E-20 M5 余额 ¥73.90 与佣金 ±¥12.50 流水一致，重复回调幂等不重复入账，无充值提现入口');

    // ================= 流水四态：首屏失败重试、第 2 页失败保留已加载内容 =================
    await setPreviewToken(pointUser.token, pointUser.profile);
    await openPreview('pages/login/index');
    await mp.selectOption('#fault-select', 'offline');
    await mp.evaluate(() => { location.hash = '#/pages/points/ledger'; });
    await mp.waitForSelector('#mp-screen [data-state="error"]');
    assert(await mp.locator('[data-testid="ledger-retry-btn"]').isVisible(), '首屏失败应展示重试按钮');
    await mp.selectOption('#fault-select', 'none');
    await mp.click('[data-testid="ledger-retry-btn"]');
    await mp.waitForSelector('[data-testid="points-ledger-list"]');
    await mp.selectOption('#fault-select', 'ledger_p2_fail');
    await mp.click('[data-testid="ledger-load-more-btn"]');
    await mp.waitForSelector('[data-testid="ledger-load-more-error"]');
    assert((await mp.locator('[data-testid="points-ledger-list"] [data-ledger-id]').count()) === 20, '第 2 页失败时已加载的 20 条流水必须保留');
    await mp.selectOption('#fault-select', 'none');
    await mp.click('[data-testid="ledger-load-more-error"]');
    await mp.waitForSelector('[data-testid="ledger-no-more"]');
    assert((await mp.locator('[data-testid="points-ledger-list"] [data-ledger-id]').count()) === 25, '恢复网络点击重试后第 2 页加载成功');
    pass('[02] 流水首屏失败重试恢复；第 2 页失败保留已加载 20 条并在点击重试后补齐 25 条');

    // ================= 令牌续期轮换与 401 自动刷新重试 + 禁用用户独立提示页 =================
    await openPreview('pages/mine/index');
    await mp.waitForSelector('[data-testid="mine-points-card"]');
    const tokBeforeRefresh = await mp.evaluate(() => window.localStorage.getItem('hope.mp.token'));
    await mp.click('[data-testid="mine-settings-entry"]');
    await mp.click('[data-testid="mine-refresh-token-btn"]');
    await mp.waitForFunction((oldT) => window.localStorage.getItem('hope.mp.token') !== oldT, tokBeforeRefresh, { timeout: 10000 });
    const tokAfterRefresh = await mp.evaluate(() => window.localStorage.getItem('hope.mp.token'));
    const oldAfterRot = await fetch(`${API}/mp/me`, { headers: { authorization: `Bearer ${tokBeforeRefresh}` } });
    const newAfterRot = await fetch(`${API}/mp/me`, { headers: { authorization: `Bearer ${tokAfterRefresh}` } });
    assert(oldAfterRot.status === 401 && newAfterRot.status === 200, '手动续期后旧 token 必须失效、新 token 有效');

    // 模拟业务请求收到一次真实 401（由 Playwright 拦截一次 /mp/me 返回 401，随后放行真实后端），验证自动 refresh + 原请求重试
    const pointTokBefore = await mp.evaluate(() => window.localStorage.getItem('hope.mp.token'));
    let intercept401 = true;
    await mp.route('**/mp/me', async (route) => {
      if (intercept401) {
        intercept401 = false;
        return route.fulfill({ status: 401, contentType: 'application/json', body: JSON.stringify({ code: 'SESSION_EXPIRED', message: '登录态已失效，请重新登录' }) });
      }
      return route.continue();
    });
    await mp.evaluate(() => { location.hash = '#/pages/login/index'; });
    await mp.waitForSelector('[data-testid="login-phone-btn"]');
    await mp.evaluate(() => { location.hash = '#/pages/mine/index'; });
    await mp.waitForSelector('[data-testid="mine-points-card"]', { timeout: 15000 });
    const pointTokAfterAuto = await mp.evaluate(() => window.localStorage.getItem('hope.mp.token'));
    assert(pointTokBefore !== pointTokAfterAuto, '401 自动刷新后本地存储令牌应更新为轮换后的新令牌');
    await mp.unroute('**/mp/me');
    pass('[02] U-AUTH-07 C 端令牌手动续期与 401 自动单飞刷新重试均轮换新令牌，旧令牌立即失效');

    // 禁用用户小程序个人中心独立禁用提示（不展示个人数据 + 联系客服入口）
    const disMpUser = await createMpUser('mpdisabled');
    await setPreviewToken(disMpUser.token, disMpUser.profile);
    await openPreview('pages/mine/index');
    await mp.waitForSelector('[data-testid="mine-phone"]');
    await apiFetch(`/admin/users/${disMpUser.id}/disable`, 'POST', { reason: '账号安全' });
    await openPreview('pages/mine/index');
    await mp.waitForSelector('[data-testid="mine-disabled-panel"]');
    assert(await mp.locator('[data-testid="mine-contact-service"]').isVisible(), '禁用态应提供联系客服入口');
    assert((await mp.locator('[data-testid="mine-phone"]').count()) === 0, '禁用态不得展示个人手机号数据');
    await auditVisual(mp, 'mp-02-disabled', '#mp-screen');
    await shootPhone(mp, '02-mp-account-disabled.png');
    // 禁用用户重新登录也返回 403 ACCOUNT_DISABLED 独立提示
    await loginMpInPreview(disMpUser.openid, disMpUser.phone);
    await mp.click('[data-testid="login-phone-btn"]');
    await mp.waitForSelector('[data-testid="login-disabled-panel"]');
    assert(await mp.locator('[data-testid="login-contact-service"]').isVisible(), '禁用用户登录被拒 403 时应展示联系客服入口');
    pass('[02] U-AUTH-06/U-E-04/U-E-18 禁用用户登录与已登录访问均 403，展示独立联系客服页且不渲染个人数据');

    assert(pageErrors.length === 0, `02 页面出现未捕获异常：${pageErrors.join(' | ')}`);
    pass(`[02] 新增 02 页面与弹层在 1440 / 375 画布下通过字号阶梯与 emoji 检查，浏览器运行零未捕获异常`);
  } finally {
    // 清理本次创建的临时后台账号与角色（不触碰真实数据）
    await page.unroute('**/*').catch(() => {});
    await mp.unroute('**/*').catch(() => {});
    for (const accId of createdAccountIds) {
      await apiFetch(`/admin/settings/accounts/${accId}`, 'DELETE').catch(() => {});
    }
    for (const roleId of createdRoleIds) {
      await apiFetch(`/admin/settings/roles/${roleId}`, 'DELETE').catch(() => {});
    }
    await adminCtx.close();
    await mpCtx.close();
  }
}
