/**
 * 超管自助重置前端 e2e（真实 shop-api + 隔离 PostgreSQL 17 + Chrome 1440×960）。
 * 覆盖：设置模块入口仅超管可见、改手机号成功并刷新登录态、改密吊销其他会话而保留当前会话、
 * 当前密码错 400、手机号重复 409、非超管直达提交 403、留空不改禁用提交、密码不明文回显。
 */
import { spawnSync } from 'node:child_process';

export async function runSelfResetE2e(ctx) {
  const {
    browser,
    ADMIN,
    pass,
    assert,
    apiFetch,
    rawLogin,
    refreshAdminToken,
    uiLoginOnCurrentPage,
    createReadyAccount,
    uniquePhone,
    auditVisual,
    shootAdmin,
    ADMIN_PHONE,
    ADMIN_PASSWORD,
  } = ctx;

  const contexts = [];
  const pageErrors = [];
  let token1 = '';
  let nonSuperFixture = null;
  const extraAccountIds = [];

  async function newTrackedPage() {
    const context = await browser.newContext({ viewport: { width: 1440, height: 960 } });
    contexts.push(context);
    const page = await context.newPage();
    page.on('pageerror', (err) => pageErrors.push(String(err)));
    return page;
  }

  function pgLibEnv(env = process.env) {
    const pgLib = '/home/trae/pg17/usr/lib/x86_64-linux-gnu';
    const ld = env.LD_LIBRARY_PATH || '';
    return { ...env, LD_LIBRARY_PATH: ld.includes(pgLib) ? ld : `${pgLib}:${ld}` };
  }

  function resolvePsql() {
    const candidates = [
      process.env.E2E_PSQL_BIN,
      '/home/trae/pg17/usr/lib/postgresql/17/bin/psql',
      '/usr/lib/postgresql/17/bin/psql',
      'psql',
    ].filter(Boolean);
    for (const bin of candidates) {
      const probe = spawnSync(bin, ['--version'], { encoding: 'utf8', env: pgLibEnv() });
      if (!probe.error && probe.status === 0) return bin;
    }
    throw new Error('自助重置 e2e 未找到 psql');
  }

  function restoreSuperCredentialsSql() {
    const psqlBin = resolvePsql();
    const py = `
import hashlib, os, subprocess
from argon2.low_level import hash_secret, Type
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
phone = ${JSON.stringify(ADMIN_PHONE)}
password = ${JSON.stringify(ADMIN_PASSWORD)}
pwd_hash = hash_secret(password.encode(), os.urandom(16), time_cost=2, memory_cost=19456, parallelism=1, hash_len=32, type=Type.ID).decode()
import base64, re
raw_key = os.environ.get('PHONE_ENCRYPTION_KEY', '').strip()
if not raw_key:
    key = hashlib.sha256(b'hope-dev-phone-encryption-key-change-me').digest()
elif len(raw_key) == 64 and re.fullmatch(r'[0-9a-fA-F]{64}', raw_key):
    key = bytes.fromhex(raw_key)
else:
    try:
        decoded = base64.b64decode(raw_key, validate=True)
        key = decoded if len(decoded) == 32 else hashlib.sha256(raw_key.encode()).digest()
    except Exception:
        key = hashlib.sha256(raw_key.encode()).digest()
nonce = os.urandom(12)
ct = AESGCM(key).encrypt(nonce, phone.encode(), None)
cipher = f'v1:{nonce.hex()}:{ct.hex()}'
ph = hashlib.sha256(phone.encode()).hexdigest()
masked = f'{phone[:3]}****{phone[-4:]}'
sql = f"UPDATE admin_user SET phone_hash='{ph}', phone_cipher='{cipher}', phone_masked='{masked}', password_hash='{pwd_hash}', password_history='[]'::jsonb, must_change_password=0, status=1, failed_count=0, locked_until=NULL, updated_at=now() WHERE is_super=1"
url = os.environ.get('E2E_DATABASE_URL') or os.environ.get('MIGRATION_DATABASE_URL') or os.environ.get('DATABASE_URL') or 'postgres://postgres:postgres@127.0.0.1:5432/hope_dev'
subprocess.run([${JSON.stringify(psqlBin)}, url, '-v', 'ON_ERROR_STOP=1', '-q', '-c', sql], check=True)
`;
    const out = spawnSync('python3', ['-c', py], { encoding: 'utf8', env: pgLibEnv() });
    if (out.status !== 0) throw new Error(`恢复超管种子凭据失败：${out.stderr}`);
  }

  async function loginViaUi(page, phone, password, hash) {
    await page.goto(`${ADMIN}/${hash}`, { waitUntil: 'networkidle' });
    await page.waitForSelector('[data-testid="login-phone"]', { timeout: 20000 });
    await uiLoginOnCurrentPage(page, phone, password);
    await page.goto(`${ADMIN}/${hash}`, { waitUntil: 'networkidle' });
  }

  async function waitSavedPrompt(page) {
    await page.waitForFunction(() => {
      const banner = document.querySelector('[data-testid="self-reset-success"]')?.textContent || '';
      const toast = document.querySelector('.toast.is-show')?.textContent || '';
      return banner.includes('已保存，其他设备已退出登录') || toast.includes('已保存，其他设备已退出登录');
    }, { timeout: 10000 });
    const bannerText = (await page.locator('[data-testid="self-reset-success"]').textContent()) || '';
    assert(bannerText.includes('已保存，其他设备已退出登录'), '成功提示文案应为「已保存，其他设备已退出登录」');
  }

  const selfResetPost = (page) =>
    page.waitForResponse(
      (res) => res.url().includes('/admin/auth/self-reset') && res.request().method() === 'POST',
      { timeout: 15000 },
    );

  try {
    const roles = (await apiFetch('/admin/settings/roles')).body.items;
    const auditRole = roles.find((r) => r.code === 'audit_readonly');
    assert(auditRole, '缺少 audit_readonly 角色用于非超管用例');

    const occupiedPhone = uniquePhone('139');
    const occupied = await createReadyAccount({
      name: '自助重置占用号',
      phone: occupiedPhone,
      roleId: auditRole.id,
      password: 'InitPass123',
    });
    extraAccountIds.push(occupied.id);

    nonSuperFixture = await createReadyAccount({
      name: '自助重置非超管',
      phone: uniquePhone('158'),
      roleId: auditRole.id,
      password: 'InitPass123',
    });

    const page = await newTrackedPage();
    await loginViaUi(page, ADMIN_PHONE, ADMIN_PASSWORD, '#account');
    await page.waitForSelector('[data-testid="settings-account-page"]', { timeout: 20000 });
    const entry = page.locator('[data-testid="self-reset-entry"]');
    await entry.waitFor({ state: 'visible', timeout: 10000 });
    await auditVisual(page, 'self-reset-entry');

    await entry.click();
    await page.waitForSelector('[data-testid="self-reset-page"]', { timeout: 15000 });
    assert((await page.locator('[data-testid="breadcrumb"]').innerText()).includes('自助重置'), '进入自助重置后设置模块面包屑应为自助重置');
    pass('自助重置：超管在设置模块看到入口并进入自助重置表单（字号合规）');

    let selfResetRequests = 0;
    page.on('request', (req) => {
      if (req.url().includes('/admin/auth/self-reset') && req.method() === 'POST') selfResetRequests += 1;
    });
    const submitBtn = page.locator('[data-testid="self-reset-submit"]');
    assert(await submitBtn.isDisabled(), '初始未填写任何字段时提交按钮应禁用');
    await page.fill('[data-testid="self-reset-current-password"]', ADMIN_PASSWORD);
    assert(await submitBtn.isDisabled(), '新手机号与新密码均留空时提交按钮必须禁用');
    await page.press('[data-testid="self-reset-current-password"]', 'Enter');
    await page.waitForTimeout(250);
    assert(selfResetRequests === 0, '留空不改时不得发送 self-reset 请求');
    pass('自助重置：新内容留空不改时提交按钮禁用，表单回车也不发请求');

    const otherLoginBefore = await rawLogin(ADMIN_PHONE, ADMIN_PASSWORD);
    assert(otherLoginBefore.status === 200, '第二会话登录失败');
    const otherToken = otherLoginBefore.body.token;

    const newSuperPhone = uniquePhone('137');
    await page.fill('[data-testid="self-reset-new-phone"]', newSuperPhone);
    assert(!(await submitBtn.isDisabled()), '填写新手机号后提交按钮应可用');
    const [phoneRes] = await Promise.all([
      selfResetPost(page),
      page.click('[data-testid="self-reset-submit"]'),
    ]);
    assert(phoneRes.status() === 200, `改手机号应 200，实测 ${phoneRes.status()}`);
    const phoneBody = await phoneRes.json();
    assert(JSON.stringify([...phoneBody.changed_fields].sort()) === JSON.stringify(['phone']), `仅改手机号 changed_fields 异常：${JSON.stringify(phoneBody.changed_fields)}`);
    const phoneReqBody = phoneRes.request().postDataJSON();
    assert(!('new_password' in phoneReqBody) && !('confirm_password' in phoneReqBody), '仅改手机号时请求体不得携带密码字段');
    await waitSavedPrompt(page);
    const maskedNewPhone = `${newSuperPhone.slice(0, 3)}****${newSuperPhone.slice(7)}`;
    await page.waitForFunction((mask) => document.querySelector('.side-role')?.textContent?.includes(mask), maskedNewPhone, { timeout: 10000 });
    token1 = await page.evaluate(() => sessionStorage.getItem('hope.admin.token'));
    const meAfterPhone = await apiFetch('/admin/auth/me', 'GET', undefined, token1);
    assert(meAfterPhone.status === 200 && meAfterPhone.body.user.phone_masked === maskedNewPhone, '改手机号后当前会话应有效且登录态已刷新为新脱敏号');
    assert((await apiFetch('/admin/auth/me', 'GET', undefined, otherToken)).status === 200, '仅改手机号不应吊销其他会话');
    assert((await rawLogin(newSuperPhone, ADMIN_PASSWORD)).status === 200, '改手机号后可用新手机号与原密码登录');
    pass('自助重置：超管改手机号成功，提示已保存并刷新当前登录态（手机号留空语义不误改）');

    const nextPassword = 'SelfReset9B';
    await page.fill('[data-testid="self-reset-current-password"]', ADMIN_PASSWORD);
    await page.fill('[data-testid="self-reset-new-password"]', nextPassword);
    await page.fill('[data-testid="self-reset-confirm-password"]', nextPassword);
    const [pwdRes] = await Promise.all([
      selfResetPost(page),
      page.click('[data-testid="self-reset-submit"]'),
    ]);
    assert(pwdRes.status() === 200, `改密应 200，实测 ${pwdRes.status()}`);
    const pwdBody = await pwdRes.json();
    assert(JSON.stringify(pwdBody.changed_fields) === JSON.stringify(['password']), `仅改密 changed_fields 异常：${JSON.stringify(pwdBody.changed_fields)}`);
    const pwdReqBody = pwdRes.request().postDataJSON();
    assert(!('new_phone' in pwdReqBody), '新手机号留空时请求体不得携带 new_phone');
    await waitSavedPrompt(page);

    assert((await apiFetch('/admin/auth/me', 'GET', undefined, otherToken)).status === 401, '改密后其他会话应立即 401 失效');
    assert((await page.evaluate(() => sessionStorage.getItem('hope.admin.token'))) === token1, '改密后当前会话令牌不应被替换');
    assert((await apiFetch('/admin/auth/me', 'GET', undefined, token1)).status === 200, '改密后当前会话应保持可用（/me 200）');
    assert((await page.locator('[data-testid="login-page"]').count()) === 0, '改密后当前页面不得掉回登录页');
    for (const sel of ['[data-testid="self-reset-current-password"]', '[data-testid="self-reset-new-password"]', '[data-testid="self-reset-confirm-password"]']) {
      assert((await page.inputValue(sel)) === '', '保存成功后密码输入框必须清空');
    }
    const pageTextAfterSave = await page.locator('body').innerText();
    assert(!pageTextAfterSave.includes(nextPassword) && !pageTextAfterSave.includes(ADMIN_PASSWORD), '页面不得明文回显新旧密码');
    assert((await rawLogin(newSuperPhone, nextPassword)).status === 200, '新密码应可正常登录');
    await auditVisual(page, 'self-reset-after-save');
    await shootAdmin(page, 'self-reset-saved.png');
    pass('自助重置：改密成功后其他会话 401 失效而当前会话保持可用，提示已保存且不回显密码明文');

    await page.fill('[data-testid="self-reset-current-password"]', nextPassword);
    await page.fill('[data-testid="self-reset-new-password"]', 'SelfReset9C');
    await page.fill('[data-testid="self-reset-confirm-password"]', 'SelfReset9D');
    const beforeLocalInvalid = selfResetRequests;
    await submitBtn.click();
    assert((await page.locator('[data-testid="self-reset-confirm-password-error"]').innerText()).includes('不一致'), '两遍密码不一致应本地拦截');
    await page.fill('[data-testid="self-reset-new-password"]', 'weak');
    await page.fill('[data-testid="self-reset-confirm-password"]', 'weak');
    await submitBtn.click();
    assert((await page.locator('[data-testid="self-reset-new-password-error"]').innerText()).includes('8–20'), '弱密码应本地拦截');
    assert(selfResetRequests === beforeLocalInvalid, '本地格式校验失败不得发送 self-reset 请求');

    await page.fill('[data-testid="self-reset-new-password"]', nextPassword);
    await page.fill('[data-testid="self-reset-confirm-password"]', nextPassword);
    const [reusedRes] = await Promise.all([selfResetPost(page), submitBtn.click()]);
    assert(reusedRes.status() === 400 && (await reusedRes.json()).code === 'PASSWORD_REUSED', '复用当前密码应由后端返回 PASSWORD_REUSED');
    assert((await page.locator('[data-testid="self-reset-new-password-error"]').innerText()).includes('不能与最近密码相同'), 'PASSWORD_REUSED 应映射为不能与最近密码相同的中文提示');
    pass('自助重置：本地校验拦截不一致/弱密码且不发请求，PASSWORD_REUSED 中文映射正确');

    const wrongCurrent = 'WrongPass12345';
    await page.fill('[data-testid="self-reset-current-password"]', wrongCurrent);
    await page.fill('[data-testid="self-reset-new-password"]', '');
    await page.fill('[data-testid="self-reset-confirm-password"]', '');
    await page.fill('[data-testid="self-reset-new-phone"]', uniquePhone('136'));
    const [wrongRes] = await Promise.all([selfResetPost(page), submitBtn.click()]);
    assert(wrongRes.status() === 400 && (await wrongRes.json()).code === 'INVALID_OLD_PASSWORD', '当前密码错误应返回 400 INVALID_OLD_PASSWORD');
    assert((await page.locator('[data-testid="self-reset-current-password-error"]').innerText()).includes('当前密码错误'), '当前密码错误提示应为「当前密码错误」');
    assert(!(await page.locator('body').innerText()).includes(wrongCurrent), '错误当前密码不得明文显示在页面文本中');
    pass('自助重置：当前密码错误触发真实 400 并提示「当前密码错误」');

    await page.fill('[data-testid="self-reset-current-password"]', nextPassword);
    await page.fill('[data-testid="self-reset-new-phone"]', occupiedPhone);
    const [dupRes] = await Promise.all([selfResetPost(page), submitBtn.click()]);
    assert(dupRes.status() === 409 && (await dupRes.json()).code === 'PHONE_EXISTS', '重复手机号应返回 409 PHONE_EXISTS');
    assert((await page.locator('[data-testid="self-reset-new-phone-error"]').innerText()).includes('该手机号已被占用'), '手机号重复提示应为「该手机号已被占用」');
    assert(!(await page.locator('body').innerText()).includes(nextPassword), '当前密码不得明文显示在页面文本中');
    pass('自助重置：新手机号重复触发真实 409 并提示「该手机号已被占用」');

    const nonSuperPage = await newTrackedPage();
    await loginViaUi(nonSuperPage, nonSuperFixture.phone, nonSuperFixture.password, '#account');
    await nonSuperPage.waitForSelector('[data-testid="settings-account-page"]', { timeout: 20000 });
    assert((await nonSuperPage.locator('[data-testid="self-reset-entry"]').count()) === 0, '非超管不得看到设置模块自助重置入口');
    assert(!(await nonSuperPage.locator('[data-testid="page-tabs"]').innerText()).includes('自助重置'), '非超管设置页签不得出现自助重置入口');

    await nonSuperPage.goto(`${ADMIN}/#/admin/settings/self-reset`, { waitUntil: 'networkidle' });
    await nonSuperPage.waitForSelector('[data-testid="self-reset-page"]', { timeout: 15000 });
    await nonSuperPage.fill('[data-testid="self-reset-current-password"]', nonSuperFixture.password);
    await nonSuperPage.fill('[data-testid="self-reset-new-phone"]', uniquePhone('135'));
    const [forbidRes] = await Promise.all([
      selfResetPost(nonSuperPage),
      nonSuperPage.click('[data-testid="self-reset-submit"]'),
    ]);
    assert(forbidRes.status() === 403 && (await forbidRes.json()).code === 'FORBIDDEN', `非超管直达提交应被后端 403 FORBIDDEN 拦截，实测 ${forbidRes.status()}`);
    await nonSuperPage.waitForSelector('[data-testid="self-reset-banner-error"]', { state: 'visible', timeout: 5000 });
    const forbidText = await nonSuperPage.locator('[data-testid="self-reset-banner-error"]').innerText();
    assert(forbidText.includes('仅超级管理员可使用自助重置') && forbidText.includes('当前账号没有该权限') && !forbidText.includes('403') && !forbidText.includes('FORBIDDEN'), `非超管 403 应有明确中文提示且不含状态码与错误码：${forbidText}`);
    assert(!(await nonSuperPage.locator('body').innerText()).includes(nonSuperFixture.password), '非超管页面不得明文回显当前密码');
    await auditVisual(nonSuperPage, 'self-reset-non-super-403');
    await shootAdmin(nonSuperPage, 'self-reset-non-super-403.png');
    pass('自助重置：非超管看不到入口，直达提交被真实 403 FORBIDDEN 拦截并显示明确中文提示');

    assert(pageErrors.length === 0, `自助重置用例浏览器 pageerror 应为 0：${JSON.stringify(pageErrors)}`);
    pass('自助重置：全流程浏览器未捕获异常为 0、关键页面 fontViolations=0');
  } finally {
    try {
      restoreSuperCredentialsSql();
      await refreshAdminToken();
      for (const id of extraAccountIds) {
        await apiFetch(`/admin/settings/accounts/${id}/disable`, 'POST', { reason: '自助重置 e2e 清理' });
      }
    } catch (cleanupErr) {
      console.error('自助重置 e2e 清理警告：', cleanupErr?.message || cleanupErr);
    }
    for (const context of contexts) await context.close().catch(() => {});
  }
}
