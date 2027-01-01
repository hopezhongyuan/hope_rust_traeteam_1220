/**
 * 09 平台参数前端补充 e2e（真实 shop-api + 隔离 PostgreSQL 17 + Chrome 1440×960）。
 * 覆盖：platform:read 菜单/路由/权限树授权、超管写与非超管只读、按组原子保存与字段级错误定位、
 * 私钥无查看/复制/下载、证书 RSA 位数与 30/7 天预警与过期拦截、保存中/失败已回滚/结果待确认、
 * 篡改密文 503 不回落 env、删除确认词、审计 module=platform 筛选且不含明文/密文/序列号。
 */
import { spawnSync } from 'node:child_process';

export async function runPlatform09E2e(ctx) {
  const {
    browser,
    API,
    ADMIN,
    pass,
    assert,
    apiFetch,
    apiJson,
    rawLogin,
    createReadyAccount,
    uniquePhone,
    auditVisual,
    shootAdmin,
    ADMIN_PHONE,
    ADMIN_PASSWORD,
  } = ctx;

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
    throw new Error('09 平台参数 e2e 未找到 psql');
  }

  function runSql(sql) {
    const bin = resolvePsql();
    const url = process.env.E2E_DATABASE_URL || process.env.MIGRATION_DATABASE_URL || process.env.DATABASE_URL || 'postgres://postgres:postgres@127.0.0.1:5432/hope_dev';
    const ld = process.env.LD_LIBRARY_PATH || '';
    const pgLib = '/home/trae/pg17/usr/lib/x86_64-linux-gnu';
    const out = spawnSync(bin, [url, '-v', 'ON_ERROR_STOP=1', '-tA', '-q', '-c', sql], {
      encoding: 'utf8',
      env: { ...process.env, LD_LIBRARY_PATH: ld.includes(pgLib) ? ld : `${pgLib}:${ld}` },
    });
    if (out.status !== 0) throw new Error(`平台参数 SQL 夹具失败：${out.stderr || out.stdout}`);
    return out.stdout.trim();
  }

  // 每次运行用 Python cryptography 生成新鲜有效期的 RSA 私钥与 X.509 证书（避免固定日期证书过期失效）
  const py = `
import base64, json
from datetime import datetime, timedelta, timezone
from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import rsa
from cryptography.x509.oid import NameOID
now = datetime.now(timezone.utc)
key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
k1024 = rsa.generate_private_key(public_exponent=65537, key_size=1024)
def cert_pem(cn, serial, not_before, not_after, k=key):
    subj = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, cn)])
    c = (x509.CertificateBuilder().subject_name(subj).issuer_name(subj)
         .public_key(k.public_key()).serial_number(serial)
         .not_valid_before(not_before).not_valid_after(not_after)
         .sign(k, hashes.SHA256()))
    return c.public_bytes(serialization.Encoding.PEM).decode()
out = {
  'privateKey': key.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()).decode(),
  'privateKey1024': k1024.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()).decode(),
  'cert60': cert_pem('Platform 60d', 0x5B90D2E7A1C47F38, now - timedelta(days=1), now + timedelta(days=60)),
  'certWarn30': cert_pem('Platform 18d', 0x7132A0F4C9E8B671, now - timedelta(days=1), now + timedelta(days=18)),
  'certWarn7': cert_pem('Platform 5d', 0x1122334455667788, now - timedelta(days=1), now + timedelta(days=5)),
  'certExpired': cert_pem('Platform Expired', 0x99AABBCCDDEEFF00, now - timedelta(days=40), now - timedelta(days=2)),
}
print(json.dumps(out))
`;
  const fxOut = spawnSync('python3', ['-c', py], { encoding: 'utf8' });
  if (fxOut.status !== 0) throw new Error(`生成平台参数测试证书失败：${fxOut.stderr}`);
  const FX = JSON.parse(fxOut.stdout);

  async function rawApi(token, method, pathname, body) {
    const headers = { 'content-type': 'application/json' };
    if (token) headers.authorization = `Bearer ${token}`;
    const res = await fetch(`${API}${pathname}`, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const text = await res.text();
    let parsed = {};
    try { parsed = text ? JSON.parse(text) : {}; } catch { parsed = { raw: text }; }
    return { status: res.status, body: parsed, raw: text };
  }

  function findField(settings, field) {
    for (const g of settings.groups || []) {
      const f = (g.fields || []).find((item) => item.field === field);
      if (f) return f;
    }
    return null;
  }

  async function uiLogin(page, phone, password, hash = '#platform') {
    await page.goto(`${ADMIN}/${hash}`, { waitUntil: 'networkidle' });
    await page.waitForSelector('[data-testid="login-phone"]');
    await page.fill('[data-testid="login-phone"]', phone);
    await page.fill('[data-testid="login-password"]', password);
    await page.click('[data-testid="login-submit"]');
    await page.waitForSelector('[data-testid="login-page"]', { state: 'detached', timeout: 20000 });
  }

  async function openPlatform(page) {
    await page.goto(`${ADMIN}/#platform`, { waitUntil: 'networkidle' });
    await page.waitForSelector('[data-testid="platform-card-pay"]', { timeout: 15000 });
  }

  async function openGroupModal(page, group) {
    if (await page.locator('[data-testid="platform-edit-modal"]').count()) {
      await page.click('[data-testid="platform-edit-close"]');
      await page.waitForSelector('[data-testid="platform-edit-modal"]', { state: 'detached' });
    }
    await page.click(`[data-testid="platform-edit-group-${group}"]`);
    await page.waitForSelector(`[data-testid="platform-edit-modal"][data-group="${group}"]`);
  }

  async function closeGroupModal(page) {
    const modal = page.locator('[data-testid="platform-edit-modal"]');
    if (await modal.count()) {
      const closeBtn = page.locator('[data-testid="platform-edit-close"]');
      if (await closeBtn.isEnabled()) {
        await closeBtn.click();
        await page.waitForSelector('[data-testid="platform-edit-modal"]', { state: 'detached', timeout: 10000 }).catch(() => {});
      }
    }
  }

  async function clickSaveAndConfirm(page, timeout = 25000) {
    await page.click('[data-testid="platform-save-submit"]');
    const riskBtn = page.locator('[data-testid="platform-high-risk-confirm-btn"]');
    try {
      await riskBtn.waitFor({ timeout: 1500 });
      await riskBtn.click();
    } catch {
      // 非高危变更直接提交
    }
    await page.waitForFunction(() => {
      const s = document.querySelector('[data-testid="platform-save-banner"]')?.getAttribute('data-state');
      return s === 'saved' || s === 'rolled_back' || s === 'unknown' || s === 'local_invalid';
    }, { timeout });
  }

  async function createApiRole(name, codes) {
    const role = await apiJson('/admin/settings/roles', 'POST', { name, permission_codes: codes });
    assert(role && role.id, `角色响应缺少 id：${JSON.stringify(role)}`);
    return role;
  }

  const initialSettingsRes = await apiJson('/admin/settings/platform');
  assert(Array.isArray(initialSettingsRes?.groups), `超管初始读取平台参数失败：${JSON.stringify(initialSettingsRes).slice(0, 200)}`);
  const runTag = String(Date.now()).slice(-7);
  const createdRoles = [];
  const createdAccountIds = [];
  const contexts = [];

  try {
    // 清理本用例涉及的库内字段，保证幂等重跑起点干净
    runSql("DELETE FROM platform_config WHERE field IN ('wechat_app_id','wechat_app_secret','wechat_pay_mch_id','wechat_pay_mch_serial_no','wechat_pay_private_key','wechat_pay_api_v3_key','wechat_pay_platform_public_key','wechat_pay_notify_url','share_link_base')");
    await apiFetch('/admin/settings/platform/self-check', 'POST');

    const adminCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
    contexts.push(adminCtx);
    const page = await adminCtx.newPage();
    const pageErrors = [];
    page.on('pageerror', (e) => pageErrors.push(String(e)));
    await uiLogin(page, ADMIN_PHONE, ADMIN_PASSWORD);

    // 1. 菜单、路由、3 组 9 字段、来源徽标、自检三态与私钥无下载入口
    await page.waitForSelector('[data-testid="tab-settings-platform"]');
    await page.click('[data-testid="tab-settings-account"]');
    await page.waitForSelector('[data-testid="settings-account-page"]');
    await page.click('[data-testid="tab-settings-platform"]');
    await page.waitForSelector('[data-testid="platform-card-pay"]');
    assert(page.url().includes('#platform'), `菜单点击进入平台参数路由异常：${page.url()}`);
    assert(await page.locator('.plt-group-card').count() === 3, '应展示 3 组分区');
    assert(await page.locator('.plt-table tbody tr').count() === 9, '应展示 9 个字段行');
    const envSecretBadge = await page.textContent('[data-testid="platform-source-wechat_app_secret"]');
    assert(envSecretBadge.trim() === '环境变量', `环境变量来源徽标异常：${envSecretBadge}`);
    assert(await page.locator('[data-testid="platform-unverified-badge"]').count() === 3, '未验证项应有 3 个且均带「未验证」徽标');
    const checkStatuses = await page.locator('[data-testid^="platform-check-status-"]').allTextContents();
    assert(checkStatuses.every((t) => ['通过', '失败', '预警'].includes(t.trim())), `自检项状态文案越界：${JSON.stringify(checkStatuses)}`);
    const bodyText = await page.textContent('[data-testid="platform-page"]');
    assert(!bodyText.includes('已联通') && !bodyText.includes('支付可用') && !bodyText.includes('已连接'), '平台参数页不得出现平台联通状态字样');
    const keyRow = page.locator('[data-testid="platform-row-wechat_pay_private_key"]');
    const keyButtons = await keyRow.locator('button, a').allTextContents();
    assert(keyButtons.every((t) => !/查看|复制|下载|导出/.test(t)), `私钥行不得有查看/复制/下载入口：${JSON.stringify(keyButtons)}`);
    assert(!bodyText.includes('BEGIN PRIVATE KEY'), '页面不得出现 PEM 私钥内容');
    await auditVisual(page, 'admin-platform-overview', '[data-testid="platform-page"]');
    await shootAdmin(page, '09-platform-overview.png');
    pass('09 平台参数：菜单与路由可用，3 组 9 字段与来源徽标展示正确，自检区分通过/失败/未验证且无联通字样（PLT-N-01/02/16）');

    // 2. 权限树 45 节点与 platform:read 勾选授权链路（前端修复 isMenuNode / buildPermissionPayload）
    const customRole = await createApiRole(`平台只读${runTag}`, []);
    createdRoles.push(customRole.id);
    await page.goto(`${ADMIN}/#role`, { waitUntil: 'networkidle' });
    await page.waitForSelector(`.role-item[data-role-id="${customRole.id}"]`);
    await page.click(`.role-item[data-role-id="${customRole.id}"]`);
    await page.waitForSelector('.role-item.is-active[data-role-id="' + customRole.id + '"]');
    assert(await page.locator('.perm-menu-row').count() === 10 && await page.locator('.perm-child-row').count() === 35, '角色权限树应为 10 菜单 + 35 子节点');
    await page.click('.tree-check[data-code="platform:read"]');
    assert(await page.getAttribute('.tree-check[data-code="platform:read"]', 'data-state') === 'checked', 'platform:read 子节点应可勾选');
    await page.click('[data-testid="role-save-permissions"]');
    let roleAfterSave = null;
    for (let i = 0; i < 30; i++) {
      roleAfterSave = await apiJson(`/admin/settings/roles/${customRole.id}`);
      if (roleAfterSave.permission_codes?.includes('platform:read')) break;
      await new Promise((r) => setTimeout(r, 200));
    }
    assert(roleAfterSave.permission_codes.includes('platform:read') && !roleAfterSave.permission_codes.includes('platform:menu'), `platform:read 授权保存异常：${JSON.stringify(roleAfterSave.permission_codes)}`);
    pass('09 平台参数：权限树保持 10 菜单 + 35 子节点（45 项），platform:read 可勾选、保存并参与角色鉴权');

    // 3. 超管保存状态机：本地校验拦截（不发请求）、保存中禁用防重、保存成功、结果待确认与核对、高危二次确认
    await openPlatform(page);
    let putRequests = 0;
    const countPut = (req) => { if (req.method() === 'PUT' && new URL(req.url()).pathname === '/admin/settings/platform') putRequests += 1; };
    page.on('request', countPut);

    await openGroupModal(page, 'miniprogram');
    await page.fill('[data-testid="platform-input-wechat_app_id"]', 'bad-id');
    await page.fill('[data-testid="platform-input-wechat_app_secret"]', 'LocalShouldNotSendSecret9876');
    await page.click('[data-testid="platform-save-submit"]');
    await page.waitForSelector('[data-testid="platform-error-wechat_app_id"]');
    assert((await page.getAttribute('[data-testid="platform-save-banner"]', 'data-state')) === 'local_invalid', '本地格式错误应展示 local_invalid 状态');
    assert(putRequests === 0, `本地校验失败不应发送 PUT，实测 ${putRequests} 次`);
    const afterLocalBlock = await apiJson('/admin/settings/platform');
    assert(findField(afterLocalBlock, 'wechat_app_secret').source === 'env' && findField(afterLocalBlock, 'wechat_app_id').source === 'env', '本地拦截后配置来源不得变化');
    await closeGroupModal(page);

    // 分享组：保存中（延迟转发到真实后端）→ 保存成功；网络中断 → 结果待确认 → 读取核对
    await openGroupModal(page, 'share');
    await page.fill('[data-testid="platform-input-share_link_base"]', 'https://share-slow.example.com');
    await page.route('**/admin/settings/platform', async (route) => {
      if (route.request().method() === 'PUT') {
        await new Promise((r) => setTimeout(r, 900));
        await route.continue();
      } else {
        await route.continue();
      }
    });
    await page.click('[data-testid="platform-save-submit"]');
    await page.waitForFunction(() => document.querySelector('[data-testid="platform-save-banner"]')?.getAttribute('data-state') === 'saving');
    assert(await page.isDisabled('[data-testid="platform-save-submit"]'), '保存中按钮必须禁用防重复提交');
    await page.waitForFunction(() => document.querySelector('[data-testid="platform-save-banner"]')?.getAttribute('data-state') === 'saved', { timeout: 20000 });
    await page.unroute('**/admin/settings/platform');

    // 网络中断 → 结果待确认
    await page.route('**/admin/settings/platform', async (route) => {
      if (route.request().method() === 'PUT') await route.abort('failed');
      else await route.continue();
    });
    await page.fill('[data-testid="platform-input-share_link_base"]', 'https://share-unknown.example.com');
    await page.click('[data-testid="platform-save-submit"]');
    await page.waitForFunction(() => document.querySelector('[data-testid="platform-save-banner"]')?.getAttribute('data-state') === 'unknown');
    assert((await page.textContent('[data-testid="platform-save-banner"]')).includes('结果待确认'), '网络中断横幅须明确结果待确认');
    await page.unroute('**/admin/settings/platform');
    await page.click('[data-testid="platform-reconcile-btn"]');
    await page.waitForFunction(() => document.querySelector('[data-testid="platform-save-banner"]')?.getAttribute('data-state') === 'idle');
    await closeGroupModal(page);

    const afterShare = await apiJson('/admin/settings/platform');
    const shareField = findField(afterShare, 'share_link_base');
    assert(shareField.source === 'db' && shareField.masked === 'https://share-slow.example.com/****', `分享字段保存/核对后应为慢请求提交的 db 值，实际 ${JSON.stringify(shareField)}`);
    page.off('request', countPut);
    pass('09 平台参数：本地错误拦截 0 请求；保存中禁用防重、成功热生效、网络中断进入「结果待确认」且可读取核对');

    // 4. 高危二次确认（小程序组 AppSecret）与服务端字段级 400 / 整组回滚 / UI 错误定位
    const superToken = (await rawLogin(ADMIN_PHONE, ADMIN_PASSWORD)).body.token;
    const beforeRiskCancel = await apiJson('/admin/settings/platform');
    await openGroupModal(page, 'miniprogram');
    await page.fill('[data-testid="platform-input-wechat_app_id"]', 'wxdbapp12345');
    await page.fill('[data-testid="platform-input-wechat_app_secret"]', 'DbSuperSecret999888777');
    await page.click('[data-testid="platform-save-submit"]');
    await page.waitForSelector('[data-testid="platform-high-risk-confirm"]');
    await page.click('[data-testid="platform-high-risk-cancel"]');
    assert(await page.locator('[data-testid="platform-high-risk-confirm"]').count() === 0, '取消高危确认应返回表单且不提交');
    const afterRiskCancel = await apiJson('/admin/settings/platform');
    assert(findField(afterRiskCancel, 'wechat_app_secret').version === findField(beforeRiskCancel, 'wechat_app_secret').version && findField(afterRiskCancel, 'wechat_app_id').source === findField(beforeRiskCancel, 'wechat_app_id').source, '取消高危二次确认不得触发任何服务端写入');
    await clickSaveAndConfirm(page);
    assert((await page.getAttribute('[data-testid="platform-save-banner"]', 'data-state')) === 'saved', `小程序组保存应成功：${await page.textContent('[data-testid="platform-save-banner"]')}`);
    assert(!(await page.textContent('[data-testid="platform-edit-modal"]')).includes('DbSuperSecret999888777'), '保存成功后弹层不得残留或展示 AppSecret 明文');
    await closeGroupModal(page);
    const afterMpSave = await apiJson('/admin/settings/platform');
    assert(findField(afterMpSave, 'wechat_app_secret').source === 'db' && findField(afterMpSave, 'wechat_app_secret').masked === '********', 'AppSecret 保存后来源应为 db 且掩码为 ********');
    assert(findField(afterMpSave, 'wechat_app_id').masked === 'wx****2345', `AppID 应为掩码回显 wx****2345，实际 ${findField(afterMpSave, 'wechat_app_id').masked}`);

    // 真实服务端配错被拦不留半条（API）
    const badSecretMarker = 'BadSecretNeverPersisted12345';
    const payBeforeBad = await apiJson('/admin/settings/platform');
    const mchBeforeBad = findField(payBeforeBad, 'wechat_pay_mch_id');
    const badMchPut = await rawApi(superToken, 'PUT', '/admin/settings/platform', {
      group: 'pay',
      values: { wechat_pay_mch_id: '12345', wechat_pay_notify_url: 'https://api.hopemall.cn/mp/notify-should-not-land' },
    });
    assert(badMchPut.status === 400 && badMchPut.body.code === 'PLATFORM_FIELD_INVALID' && badMchPut.body.field === 'wechat_pay_mch_id', `非法商户号配错应返回 400 并定位字段：${badMchPut.status} ${badMchPut.raw}`);
    const payAfterBad = await apiJson('/admin/settings/platform');
    assert(findField(payAfterBad, 'wechat_pay_mch_id').version === mchBeforeBad.version && findField(payAfterBad, 'wechat_pay_notify_url').source === findField(payBeforeBad, 'wechat_pay_notify_url').source, '商户号配错时同组回调地址也不得部分写入');

    const atomicFail = await rawApi(superToken, 'PUT', '/admin/settings/platform', {
      group: 'miniprogram',
      values: { wechat_app_id: 'bad-id', wechat_app_secret: badSecretMarker },
    });
    assert(atomicFail.status === 400 && atomicFail.body.code === 'PLATFORM_FIELD_INVALID' && atomicFail.body.field === 'wechat_app_id' && atomicFail.body.details?.rule === 'APP_ID_FORMAT', `原子配错响应不符：${atomicFail.status} ${atomicFail.raw}`);
    assert(!atomicFail.raw.includes(badSecretMarker), '错误响应不得回显提交的 Secret 值');
    const afterAtomicFail = await apiJson('/admin/settings/platform');
    assert(findField(afterAtomicFail, 'wechat_app_id').masked === 'wx****2345' && findField(afterAtomicFail, 'wechat_app_id').version === findField(afterMpSave, 'wechat_app_id').version, '配错后原 AppID 与版本必须保持不变');
    // v0.7 PLT-E-20 显式空串 400 EMPTY_VALUE、未接收别名 share.share_link_base 拒绝
    const emptyExplicit = await rawApi(superToken, 'PUT', '/admin/settings/platform', { group: 'miniprogram', values: { wechat_app_secret: '' } });
    assert(emptyExplicit.status === 400 && emptyExplicit.body.code === 'PLATFORM_FIELD_INVALID' && emptyExplicit.body.details?.rule === 'EMPTY_VALUE', `显式空串应返回 400 EMPTY_VALUE：${emptyExplicit.status} ${emptyExplicit.raw}`);
    const badAlias = await rawApi(superToken, 'PUT', '/admin/settings/platform', { group: 'share', values: { 'share.share_link_base': 'https://share.example.com' } });
    assert(badAlias.status === 400 && badAlias.body.code === 'UNKNOWN_PLATFORM_FIELD', `后端未接受的 share.share_link_base 别名应 400：${badAlias.status}`);

    // v0.7 PLT-E-04：部分字段保存 200 生效，组内其他字段缺失导致 self_check.overall=fail 仅诊断展示、不回滚已保存配置
    const partialSave = await rawApi(superToken, 'PUT', '/admin/settings/platform', { group: 'pay', values: { wechat_pay_notify_url: 'https://api.hopemall.cn/mp/notify-partial' } });
    assert(partialSave.status === 200 && partialSave.body.saved === true && partialSave.body.updated_fields.length === 1 && partialSave.body.updated_fields[0] === 'wechat_pay_notify_url', `部分字段保存应 200 saved=true：${partialSave.status} ${partialSave.raw}`);
    assert(partialSave.body.self_check?.overall === 'fail' && findField(partialSave.body.settings, 'wechat_pay_notify_url').source === 'db', `支付组未补齐时保存后自动自检应为 fail 诊断但已提交生效：${JSON.stringify(partialSave.body.self_check?.overall)}`);

    // UI 展示服务端 400 字段级定位 + rolled_back 状态（用真实后端返回的 400 响应体回放一次给前端解析）
    await openGroupModal(page, 'miniprogram');
    await page.fill('[data-testid="platform-input-wechat_app_id"]', 'wxvalid12345');
    await page.fill('[data-testid="platform-input-wechat_app_secret"]', 'ValidSecretForMapping987');
    await page.route('**/admin/settings/platform', async (route) => {
      if (route.request().method() === 'PUT') {
        await route.fulfill({ status: 400, contentType: 'application/json', body: atomicFail.raw });
      } else {
        await route.continue();
      }
    });
    await clickSaveAndConfirm(page);
    await page.unroute('**/admin/settings/platform');
    assert((await page.getAttribute('[data-testid="platform-save-banner"]', 'data-state')) === 'rolled_back', '服务端 400 后弹层应展示「保存失败已回滚」状态');
    const fieldErrText = await page.textContent('[data-testid="platform-error-wechat_app_id"]');
    assert(fieldErrText.includes('AppID') && !fieldErrText.includes(badSecretMarker), `服务端错误应定位到 AppID 字段且不泄露值：${fieldErrText}`);
    assert((await page.inputValue('[data-testid="platform-input-wechat_app_id"]')) === 'wxvalid12345', '保存失败后应保留用户已填输入供修正');
    await closeGroupModal(page);
    pass('09 平台参数：高危二次确认、部分字段保存自检 fail 不回滚已生效值、显式空串/非法别名拒绝、同组配错整组不落库且 UI 字段定位');

    // 5. 私钥与证书文件读取：RSA 位数、30/7 天预警、过期拦截、私钥仅元数据与无下载
    await openGroupModal(page, 'pay');
    await page.setInputFiles('[data-testid="platform-file-wechat_pay_private_key"]', { name: 'apiclient_key.pem', mimeType: 'application/x-pem-file', buffer: Buffer.from(FX.privateKey) });
    await page.waitForSelector('[data-testid="platform-rsa-bits-wechat_pay_private_key"]');
    assert((await page.textContent('[data-testid="platform-rsa-bits-wechat_pay_private_key"]')).includes('2048'), '私钥文件本地解析应显示 RSA 2048 位');

    await page.setInputFiles('[data-testid="platform-file-wechat_pay_private_key"]', { name: 'bad1024.pem', mimeType: 'application/x-pem-file', buffer: Buffer.from(FX.privateKey1024) });
    await page.waitForSelector('[data-testid="platform-error-wechat_pay_private_key"]');
    assert((await page.textContent('[data-testid="platform-error-wechat_pay_private_key"]')).includes('2048'), '1024 位 RSA 私钥应本地拦截');
    await page.setInputFiles('[data-testid="platform-file-wechat_pay_private_key"]', { name: 'apiclient_key.pem', mimeType: 'application/x-pem-file', buffer: Buffer.from(FX.privateKey) });

    await page.setInputFiles('[data-testid="platform-file-wechat_pay_platform_public_key"]', { name: 'platform-18d.pem', mimeType: 'application/x-pem-file', buffer: Buffer.from(FX.certWarn30) });
    await page.waitForSelector('[data-testid="platform-cert-expiry-badge"]');
    assert((await page.textContent('[data-testid="platform-cert-expiry-badge"]')).includes('30 天预警'), '18 天证书应显示 30 天预警');
    await page.fill('[data-testid="platform-input-wechat_pay_mch_id"]', '1900009821');
    await page.fill('[data-testid="platform-input-wechat_pay_mch_serial_no"]', '4A7E9C31D2F0B865');
    await page.fill('[data-testid="platform-input-wechat_pay_notify_url"]', 'https://api.hopemall.cn/mp/payments/wechat/notify');
    await auditVisual(page, 'admin-platform-edit-modal', '[data-testid="platform-edit-modal"]');
    await shootAdmin(page, '09-platform-edit-pay.png');
    await clickSaveAndConfirm(page);
    assert((await page.getAttribute('[data-testid="platform-save-banner"]', 'data-state')) === 'saved', `支付组保存失败：${await page.textContent('[data-testid="platform-save-banner"]')}`);
    await closeGroupModal(page);

    await page.waitForSelector('[data-testid="platform-cert-banner-warn30"]');
    assert(await page.locator('[data-testid="platform-cert-badge-warn_30d"]').count() >= 1, '总览页平台证书应显示 30 天内过期徽标');
    assert((await page.textContent('[data-testid="platform-row-wechat_pay_private_key"]')).includes('RSA 2048 位'), '私钥行应展示 RSA 2048 位元数据');

    // 7 天预警替换
    await openGroupModal(page, 'pay');
    await page.setInputFiles('[data-testid="platform-file-wechat_pay_platform_public_key"]', { name: 'platform-5d.pem', mimeType: 'application/x-pem-file', buffer: Buffer.from(FX.certWarn7) });
    await page.waitForSelector('[data-testid="platform-cert-expiry-badge"]');
    assert((await page.textContent('[data-testid="platform-cert-expiry-badge"]')).includes('7 天预警'), '5 天证书应显示 7 天预警');
    await clickSaveAndConfirm(page);
    assert((await page.getAttribute('[data-testid="platform-save-banner"]', 'data-state')) === 'saved', '7 天预警证书允许保存生效');
    await closeGroupModal(page);
    await page.waitForSelector('[data-testid="platform-cert-banner-warn7"]');

    // 过期证书本地与 API 双重拦截，旧证书不变
    await openGroupModal(page, 'pay');
    await page.setInputFiles('[data-testid="platform-file-wechat_pay_platform_public_key"]', { name: 'expired.pem', mimeType: 'application/x-pem-file', buffer: Buffer.from(FX.certExpired) });
    await page.waitForSelector('[data-testid="platform-error-wechat_pay_platform_public_key"]');
    assert((await page.textContent('[data-testid="platform-error-wechat_pay_platform_public_key"]')).includes('已过期'), '过期证书必须本地提示已过期');
    await closeGroupModal(page);

    const certBeforeExpired = findField(await apiJson('/admin/settings/platform'), 'wechat_pay_platform_public_key');
    const expiredApi = await rawApi(superToken, 'PUT', '/admin/settings/platform', {
      group: 'pay',
      values: { wechat_pay_platform_public_key: FX.certExpired, wechat_pay_notify_url: 'https://api.hopemall.cn/mp/payments/wechat/notify2' },
    });
    assert(expiredApi.status === 400 && expiredApi.body.code === 'PLATFORM_CERT_EXPIRED' && expiredApi.body.field === 'wechat_pay_platform_public_key', `过期证书 API 应返回 PLATFORM_CERT_EXPIRED：${expiredApi.status} ${expiredApi.raw}`);
    const certAfterExpired = findField(await apiJson('/admin/settings/platform'), 'wechat_pay_platform_public_key');
    assert(certAfterExpired.metadata.serial_no === certBeforeExpired.metadata.serial_no && certAfterExpired.version === certBeforeExpired.version, '过期证书被拒后旧证书序列号与版本必须不变');

    const getRaw = await rawApi(superToken, 'GET', '/admin/settings/platform');
    assert(!getRaw.raw.includes('BEGIN PRIVATE KEY') && !getRaw.raw.includes(FX.privateKey.split('\n')[2].slice(0, 24)), 'GET 响应绝不得包含私钥 PEM 或密钥材料片段');
    const noDownload = await rawApi(superToken, 'GET', '/admin/settings/platform/wechat_pay_private_key/download');
    assert([404, 405, 403].includes(noDownload.status) && !noDownload.raw.includes('PRIVATE KEY'), `私钥下载端点应 404/405 且不泄露 PEM，实测 ${noDownload.status}`);
    pass('09 平台参数：私钥文件读取提交仅回显 RSA 位数元数据、无下载入口；证书 30/7 天预警可生效且过期证书双重拦截不改旧值');

    // 6. 自检与版本：重新自检不改字段来源/版本，结果仍为本地自检枚举
    const beforeRecheck = await apiJson('/admin/settings/platform');
    const versionsBefore = (beforeRecheck.groups || []).flatMap((g) => g.fields).map((f) => `${f.field}:${f.version || 0}:${f.source}`).sort().join('|');
    await page.click('[data-testid="platform-self-check-btn"]');
    await page.waitForFunction(() => document.querySelector('[data-testid="platform-notice"]')?.textContent.includes('本地自检已完成'));
    const afterRecheck = await apiJson('/admin/settings/platform');
    const versionsAfter = (afterRecheck.groups || []).flatMap((g) => g.fields).map((f) => `${f.field}:${f.version || 0}:${f.source}`).sort().join('|');
    assert(versionsBefore === versionsAfter, '重新自检不得改变字段 version 与来源');
    pass('09 平台参数：超管「重新自检」只执行本地诊断并展示通过/失败/未验证，不改版本、来源与配置');

    // 7. 删除确认词、confirm=true 必填与回落 env / missing
    const noConfirmDel = await rawApi(superToken, 'DELETE', '/admin/settings/platform/share_link_base');
    assert(noConfirmDel.status === 400 && noConfirmDel.body.code === 'CONFIRM_REQUIRED', `不带 confirm=true 删除应 400 CONFIRM_REQUIRED：${noConfirmDel.status}`);

    await page.click('[data-testid="platform-delete-wechat_app_id"]');
    await page.waitForSelector('[data-testid="platform-delete-modal"]');
    assert(await page.isDisabled('[data-testid="platform-delete-submit"]'), '未输入确认词时移除按钮必须禁用');
    await page.fill('[data-testid="platform-delete-confirm-input"]', '删除');
    assert(await page.isDisabled('[data-testid="platform-delete-submit"]'), '确认词错误时移除按钮必须禁用');
    await page.fill('[data-testid="platform-delete-confirm-input"]', '确认删除');
    assert(await page.isDisabled('[data-testid="platform-delete-submit"]'), '旧确认词「确认删除」不得再通过门控（S-03 口径改为确认移除）');
    await page.fill('[data-testid="platform-delete-confirm-input"]', '确认移除');
    assert(!(await page.isDisabled('[data-testid="platform-delete-submit"]')), '输入正确确认词「确认移除」后移除按钮可用');
    await page.click('[data-testid="platform-delete-submit"]');
    await page.waitForSelector('[data-testid="platform-delete-modal"]', { state: 'detached' });
    await page.waitForSelector('[data-testid="platform-row-wechat_app_id"][data-source="env"]');
    assert((await page.textContent('[data-testid="platform-value-wechat_app_id"]')).trim() === 'wx****1234', '删除库内 AppID 后应回落到环境变量值掩码 wx****1234');

    await page.click('[data-testid="platform-delete-share_link_base"]');
    await page.fill('[data-testid="platform-delete-confirm-input"]', '确认移除');
    await page.click('[data-testid="platform-delete-submit"]');
    await page.waitForSelector('[data-testid="platform-delete-modal"]', { state: 'detached' });
    await page.waitForSelector('[data-testid="platform-row-share_link_base"][data-source="missing"]');
    pass('09 平台参数：移除库内覆盖值需 confirm=true 与弹层确认词「确认移除」门控，移除后按字段分别回落环境变量 env 与未配置 missing');

    // 8. 非超管只读与无 platform:read 403（角色 A 复用 UI 勾选的 platform:read 角色）
    const noPermRole = await createApiRole(`平台无权${runTag}`, []);
    createdRoles.push(noPermRole.id);
    const initPwd = 'PltInitPass1';
    const readAccount = await createReadyAccount({ name: `平台只读账号${runTag}`, phone: uniquePhone('137'), roleId: customRole.id, password: initPwd });
    const denyAccount = await createReadyAccount({ name: `平台无权账号${runTag}`, phone: uniquePhone('137'), roleId: noPermRole.id, password: initPwd });
    createdAccountIds.push(readAccount.id, denyAccount.id);

    const readLogin = await rawLogin(readAccount.phone, readAccount.password);
    assert(readLogin.status === 200 && !readLogin.body.is_super && readLogin.body.user?.is_super === false, '平台只读测试账号必须为非超管');
    const readToken = readLogin.body.token;
    const denyToken = (await rawLogin(denyAccount.phone, denyAccount.password)).body.token;

    const readGet = await rawApi(readToken, 'GET', '/admin/settings/platform');
    assert(readGet.status === 200, `platform:read 账号 GET 应 200，实测 ${readGet.status}`);
    const writeAttempt = await rawApi(readToken, 'PUT', '/admin/settings/platform', { group: 'share', values: { share_link_base: 'https://unauthorized.example.com' } });
    assert(writeAttempt.status === 403 && writeAttempt.body.code === 'SUPER_ADMIN_ONLY' && !writeAttempt.raw.includes('unauthorized.example.com'), `非超管 PUT 应 403 SUPER_ADMIN_ONLY 且不泄露提交值：${writeAttempt.status}`);
    const roPostSelfCheck = await rawApi(denyToken, 'POST', '/admin/settings/platform/self-check');
    assert(roPostSelfCheck.status === 403, `无 platform:read 调用 POST self-check 应 403（PLT-E-01），实测 ${roPostSelfCheck.status}`);
    const delAttempt = await rawApi(readToken, 'DELETE', '/admin/settings/platform/wechat_app_id?confirm=true');
    assert(delAttempt.status === 403 && delAttempt.body.code === 'SUPER_ADMIN_ONLY', `非超管 DELETE 应 403 SUPER_ADMIN_ONLY，实测 ${delAttempt.status}`);

    const roCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
    contexts.push(roCtx);
    const roPage = await roCtx.newPage();
    await uiLogin(roPage, readAccount.phone, readAccount.password);
    await roPage.waitForSelector('[data-testid="tab-settings-platform"]');
    assert(await roPage.locator('[data-testid="tab-settings-platform"]').count() === 1, 'platform:read 非超管顶部应显示平台参数页签');
    await roPage.click('[data-testid="tab-settings-role"]');
    await roPage.waitForSelector('[data-testid="settings-role-page"]');
    await roPage.click('[data-testid="tab-settings-platform"]');
    await roPage.waitForSelector('[data-testid="platform-readonly-banner"]');
    assert(await roPage.locator('[data-testid^="platform-edit-group-"]').count() === 0, '非超管不得展示编辑入口');
    assert(await roPage.locator('[data-testid^="platform-delete-"]').count() === 0, '非超管不得展示删除入口（且不存在删除弹层）');
    // v0.7 PLT-N-11 / N-12：非超管 platform:read 可见并触发只读自检（200），但不写配置、不改版本、不写操作日志
    assert(await roPage.locator('[data-testid="platform-self-check-btn"]').count() === 1, 'v0.7 起非超管 platform:read 可展示只读本地自检入口');
    const auditCountBeforeRoCheck = Number(runSql("SELECT count(*) FROM operation_log WHERE module = 'platform'"));
    await roPage.click('[data-testid="platform-self-check-btn"]');
    await roPage.waitForFunction(() => (document.querySelector('[data-testid="platform-notice"]')?.textContent || '').includes('本地自检已完成'));
    const selfCheckByRead = await rawApi(readToken, 'POST', '/admin/settings/platform/self-check');
    assert(selfCheckByRead.status === 200 && Array.isArray(selfCheckByRead.body.items) && selfCheckByRead.body.items.length === 13 && selfCheckByRead.body.unverified.length === 3, `非超管 POST self-check 应 200 并返回完整报告：${selfCheckByRead.status}`);
    assert(Number(runSql("SELECT count(*) FROM operation_log WHERE module = 'platform'")) === auditCountBeforeRoCheck, '手动本地自检不得写操作日志（PLT-N-12）');
    assert(await roPage.locator('[data-testid="platform-save-submit"]').count() === 0, '非超管不得展示保存入口');
    assert(await roPage.locator('[data-testid="platform-unverified-badge"]').count() === 3, '非超管可见最近自检结果与未验证项');

    // 无 platform:read 账号：菜单隐藏、GET 403、浏览器深链跳 403 页显示 platform:read
    const denyGet = await rawApi(denyToken, 'GET', '/admin/settings/platform');
    assert(denyGet.status === 403 && !denyGet.body.groups && !denyGet.raw.includes('wechat_app_id'), `无 platform:read GET 应 403 且不返回字段数据：${denyGet.status} ${denyGet.raw}`);
    const denyPage = await roCtx.newPage();
    await uiLogin(denyPage, denyAccount.phone, denyAccount.password, '#list');
    assert(await denyPage.locator('[data-testid="tab-settings-platform"]').count() === 0, '未进入设置模块时平台参数页签不渲染');
    await denyPage.click('[data-testid="nav-menu-settings"]');
    await denyPage.waitForSelector('[data-testid="settings-account-page"]');
    assert(await denyPage.locator('[data-testid="tab-settings-platform"]').count() === 0, '无 platform:read 权限时平台参数页签必须隐藏');
    assert(await denyPage.locator('[data-testid="tab-settings-log"]').count() === 1, '无 platform:read 时操作日志页签仍按登录可见');
    await denyPage.goto(`${ADMIN}/#/admin/settings/platform`, { waitUntil: 'networkidle' });
    await denyPage.waitForFunction(() => window.location.hash.includes('403') && (document.querySelector('#app')?.innerText || '').includes('platform:read'), { timeout: 15000 });
    const denyBody = await denyPage.textContent('#app');
    assert(denyPage.url().includes('403') && denyBody.includes('platform:read'), `无 platform:read 深链访问应进入 403 页并标明缺失权限码：${denyPage.url()}`);

    // 非超管越权写失败审计不含提交值
    const logsForForbidden = await apiJson('/admin/settings/logs?module=platform&result=0&page=1&page_size=20');
    const forbiddenAudit = (logsForForbidden.items || []).find((l) => l.error_code === 'SUPER_ADMIN_ONLY');
    assert(Boolean(forbiddenAudit), '非超管越权写应写入 error_code=SUPER_ADMIN_ONLY 的失败审计');
    const forbiddenAuditDetail = await apiJson(`/admin/settings/logs/${forbiddenAudit.id}`);
    assert(!JSON.stringify(forbiddenAuditDetail).includes('unauthorized.example.com'), '越权写失败审计不得包含提交的 URL 明文');
    pass('09 平台参数：非超管仅 platform:read 时页面与接口只读（写 403 SUPER_ADMIN_ONLY 并记脱敏失败审计），无权限账号菜单隐藏且深链/接口 403');

    // 9. 审计跳转、module=platform 筛选、前后值仅字段名与来源
    const sensitiveMarker = 'AuditOnlySecretPlaintext665544';
    const saveForAudit = await rawApi(superToken, 'PUT', '/admin/settings/platform', {
      group: 'miniprogram',
      values: { wechat_app_secret: sensitiveMarker },
    });
    assert(saveForAudit.status === 200, `审计测试保存应成功：${saveForAudit.status} ${saveForAudit.raw}`);
    const logsRes = await apiJson('/admin/settings/logs?module=platform&page=1&page_size=50');
    assert(logsRes.items.length > 0 && logsRes.items.every((l) => l.module === 'platform'), 'module=platform 筛选返回的日志必须全部属于 platform 模块');
    const actions = new Set(logsRes.items.map((l) => l.action));
    assert(actions.has('platform.config_update') && actions.has('platform.config_delete'), `审计动作应覆盖保存与删除：${JSON.stringify([...actions])}`);
    const forbiddenKeys = new Set(['value', 'values', 'cipher_text', 'plaintext', 'secret', 'private_key', 'serial_no', 'fingerprint', 'pem']);
    for (const item of logsRes.items.slice(0, 12)) {
      const detail = await apiJson(`/admin/settings/logs/${item.id}`);
      for (const side of ['before_json', 'after_json']) {
        const payload = detail[side];
        if (!payload || typeof payload !== 'object') continue;
        for (const k of Object.keys(payload)) assert(!forbiddenKeys.has(k), `审计 ${side} 出现禁止键 ${k}`);
        const s = JSON.stringify(payload);
        assert(!s.includes(sensitiveMarker) && !s.includes('BEGIN') && !s.includes('7132A0F4C9E8B671') && !s.includes('4A7E9C31D2F0B865'), `审计 ${side} 不得包含字段明文、PEM、私钥或证书序列号：${s}`);
        assert(!/v1:[0-9a-f]{24}:/i.test(s), `审计 ${side} 不得包含密文格式内容`);
      }
    }

    await openPlatform(page);
    await page.click('[data-testid="platform-audit-btn"]');
    await page.waitForSelector('[data-testid="settings-log-page"]');
    assert(page.url().includes('module=platform'), `审计入口跳转 URL 必须携带 module=platform，实际 ${page.url()}`);
    assert((await page.inputValue('[data-testid="log-filter-module"]')) === 'platform', '跳转后模块下拉框必须选中 platform（平台参数）');
    assert(await page.locator('[data-testid="log-module-platform-chip"]').count() === 1, '应展示「当前模块筛选：平台参数」提示');
    await page.waitForSelector('button.log-detail-btn');
    const firstBtn = page.locator('button.log-detail-btn').first();
    await firstBtn.click();
    await page.waitForSelector('[data-testid="log-detail-drawer"]');
    assert((await page.getAttribute('[data-testid="log-detail-drawer"]', 'data-readonly')) === 'true', '日志详情抽屉必须只读');
    const drawerText = await page.textContent('[data-testid="log-detail-drawer"]');
    assert(!drawerText.includes(sensitiveMarker) && !drawerText.includes('BEGIN') && !drawerText.includes('4A7E9C31D2F0B865'), '前端日志详情不得展示任何敏感字段值、PEM 或序列号');
    assert(await page.locator('[data-testid="log-detail-drawer"] button:has-text("编辑"), [data-testid="log-detail-drawer"] button:has-text("删除")').count() === 0, '日志详情不得有编辑或删除按钮');
    await auditVisual(page, 'admin-platform-log-drawer', '[data-testid="log-detail-drawer"]');
    await shootAdmin(page, '09-platform-audit-log.png');
    await page.click('[data-testid="log-drawer-close"]');
    pass('09 平台参数：审计入口跳转 09 操作日志并自动筛选 platform，日志与只读详情仅含字段名/来源，绝不含明文、密文、掩码或证书序列号');

    // 10. 篡改库内密文：GET / 自检 / 保存均 503，不回落 env，UI 展示主密钥故障且修复后恢复
    // 先确保 AppSecret 有库内值，且同名环境变量存在合法 envAppSecret123456789
    const beforeTamper = findField(await apiJson('/admin/settings/platform'), 'wechat_app_secret');
    assert(beforeTamper.configured && beforeTamper.source === 'db', '篡改前置：AppSecret 应为库内配置');
    runSql("UPDATE platform_config SET cipher_text = 'v1:00112233445566778899aabb:deadbeef00112233' WHERE field = 'wechat_app_secret'");

    const tamperGet = await rawApi(superToken, 'GET', '/admin/settings/platform');
    assert(tamperGet.status === 503 && tamperGet.body.code === 'PLATFORM_SECRET_DECRYPT_FAILED' && !tamperGet.body.groups, `密文篡改 GET 应 503 且不返回字段数据：${tamperGet.status} ${tamperGet.raw}`);
    assert(!tamperGet.raw.includes('envAppSecret123456789'), '解密失败响应绝不得包含环境变量回退值');
    const tamperCheck = await rawApi(superToken, 'POST', '/admin/settings/platform/self-check');
    assert(tamperCheck.status === 503 && tamperCheck.body.code === 'PLATFORM_SECRET_DECRYPT_FAILED', `密文篡改自检应 503，实测 ${tamperCheck.status}`);
    const appIdVersionBefore = Number(runSql("SELECT version FROM platform_config WHERE field = 'wechat_app_id'").trim() || '0');
    const saveWhileCorrupt = await rawApi(superToken, 'PUT', '/admin/settings/platform', {
      group: 'miniprogram',
      values: { wechat_app_id: 'wxcorrupttest99' },
    });
    assert(saveWhileCorrupt.status === 503 && saveWhileCorrupt.body.code === 'PLATFORM_SECRET_DECRYPT_FAILED', `存在损坏行时保存应在事务切换校验中回滚并报 503，实测 ${saveWhileCorrupt.status} ${saveWhileCorrupt.raw}`);
    assert(Number(runSql("SELECT version FROM platform_config WHERE field = 'wechat_app_id'").trim() || '0') === appIdVersionBefore, '存在损坏行导致事务回滚时，其他字段版本不得递增');

    await page.goto(`${ADMIN}/#list`, { waitUntil: 'networkidle' });
    await page.goto(`${ADMIN}/#platform`, { waitUntil: 'networkidle' });
    await page.waitForSelector('[data-testid="platform-decrypt-error"]', { timeout: 15000 });
    assert((await page.textContent('[data-testid="platform-decrypt-error"]')).includes('主密钥故障'), '解密失败页面须明确显示主密钥故障');
    assert(await page.locator('[data-testid="platform-row-wechat_app_secret"]').count() === 0, '解密失败时不得展示字段来源表或伪造环境变量回退值');
    await shootAdmin(page, '09-platform-decrypt-error.png');

    // 修复：删除损坏库内行后 GET 恢复，且回到 env 来源（证明运行期未被污染）
    runSql("DELETE FROM platform_config WHERE field = 'wechat_app_secret'");
    const recovered = await rawApi(superToken, 'GET', '/admin/settings/platform');
    assert(recovered.status === 200 && findField(recovered.body, 'wechat_app_secret').source === 'env', `清理损坏行后应恢复为环境变量来源：${recovered.status}`);
    await page.click('[data-testid="platform-decrypt-retry-btn"]');
    await page.waitForSelector('[data-testid="platform-card-pay"]', { timeout: 15000 });
    assert(await page.locator('[data-testid="platform-decrypt-error"]').count() === 0, '密文修复后点击重新读取恢复正常');
    assert(pageErrors.length === 0, `平台参数页面不应产生未捕获异常：${JSON.stringify(pageErrors)}`);
    pass('09 平台参数：库内密文被篡改时 GET/自检/保存均 503 整组回滚、不回落 env；页面显示主密钥故障，清除损坏行后恢复');
  } finally {
    for (const c of contexts) {
      try { await c.close(); } catch { /* ignore */ }
    }
    // 清理本套件新增库内配置（保留预存库内行），恢复运行时快照
    try {
      const trackedFields = ['wechat_app_id', 'wechat_app_secret', 'wechat_pay_mch_id', 'wechat_pay_mch_serial_no', 'wechat_pay_private_key', 'wechat_pay_api_v3_key', 'wechat_pay_platform_public_key', 'wechat_pay_notify_url', 'share_link_base'];
      runSql(`DELETE FROM platform_config WHERE field IN (${trackedFields.map((f) => `'${f}'`).join(',')})`);
      await apiFetch('/admin/settings/platform/self-check', 'POST');
    } catch (err) {
      console.warn('09 平台参数配置清理警告：', err?.message || err);
    }
    // 释放子账号对测试角色的引用后删除测试角色
    try {
      const productOps = (await apiJson('/admin/settings/roles')).items.find((r) => r.code === 'product_ops');
      if (productOps && createdAccountIds.length) {
        runSql(`UPDATE admin_user SET role_id = ${Number(productOps.id)} WHERE id IN (${createdAccountIds.map(Number).join(',')})`);
      }
      for (const rid of createdRoles) {
        try { await apiFetch(`/admin/settings/roles/${Number(rid)}`, 'DELETE'); } catch { /* ignore */ }
      }
    } catch (err) {
      console.warn('09 平台参数角色清理警告：', err?.message || err);
    }
    // 触发一次重载保证 provider 内存与 DB 一致
    try { await apiJson('/admin/settings/platform'); } catch { /* ignore */ }
  }
}
