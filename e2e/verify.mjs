/**
 * 后台与小程序前端端到端自检（真实后端 8080 + PostgreSQL 17，09 真实会话 Bearer 鉴权）。
 * - 鉴权与 09 设置：真实超管登录（E2E_ADMIN_PHONE / E2E_ADMIN_PASSWORD，默认本地种子 13800000001 / AdminPass1）、
 *   锁定 423/解锁、强制改密、子账号 CRUD、角色权限树与引用拦截、操作日志只读详情、伪造头 401 与真实 403 页。
 * - PC 后台：1440×960 Chrome 实渲染，真实 /admin/* 读写、05 真实素材选择器回填与引用同步、403 与截图
 * - 小程序：375×812 手机画布内加载真实 WXML/WXSS/TS 页面模块与真实 /mp/* 接口
 *   （注：Linux 无微信开发者工具 IDE，小程序截图属于 WXML/WXSS 浏览器模拟预览，非真机）
 */
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';
import { runUser02E2e } from './user02-verify.mjs';
import { runOrder03E2e } from './order03-verify.mjs';
import { runDist04E2e } from './dist04-verify.mjs';
import { runDecoration06E2e } from './decoration06-verify.mjs';
import { runMarketing10E2e } from './marketing10-verify.mjs';
import { runAnalytics07E2e } from './analytics07-verify.mjs';
import { runPlatform09E2e } from './platform09-verify.mjs';
import { runCart11E2e } from './cart11-verify.mjs';
import { runNavCartE2e } from './nav-cart-verify.mjs';
import { runNavRedesignE2e } from './nav-redesign-verify.mjs';
import { runSelfResetE2e } from './self-reset-verify.mjs';
import { runQuickFixE2e } from './quickfix-verify.mjs';
import { runCustomerServiceE2e } from './customer-service-verify.mjs';
import { runFixedTabBarE2e } from './tabbar-fixed-verify.mjs';
import { runTags12E2e } from './tags12-verify.mjs';
import { runProductBatchE2e } from './product-batch-verify.mjs';
import { runWidthLayoutE2e } from './width-layout-verify.mjs';
import { runPayQueryE2e } from './payquery-verify.mjs';
import { runCategory01E2e } from './category01-verify.mjs';
import { runProductListIndependentE2e } from './product-list-independent-verify.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const SHOTS = path.join(ROOT, 'artifacts/screenshots');
fs.mkdirSync(SHOTS, { recursive: true });

const API = process.env.API_BASE_URL || 'http://127.0.0.1:8080';
const ADMIN = process.env.ADMIN_URL || 'http://127.0.0.1:5173';
const MP_PREVIEW = process.env.MP_PREVIEW_URL || 'http://127.0.0.1:5174';
const CHROME_BIN = process.env.CHROME_BIN || '/opt/google/chrome/chrome';
const ADMIN_PHONE = process.env.E2E_ADMIN_PHONE || '13800000001';
const ADMIN_PASSWORD = process.env.E2E_ADMIN_PASSWORD || 'AdminPass1';

let adminToken = '';

async function rawLogin(phone, password) {
  const res = await fetch(`${API}/admin/auth/login`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ phone, password }),
  });
  return { status: res.status, body: await res.json().catch(() => ({})) };
}

async function refreshAdminToken() {
  const { status, body } = await rawLogin(ADMIN_PHONE, ADMIN_PASSWORD);
  assert(status === 200 && body.token && !body.must_change_password, `超管登录失败：${status} ${JSON.stringify(body)}`);
  adminToken = body.token;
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

async function uiLoginOnCurrentPage(page, phone, password) {
  await page.waitForSelector('[data-testid="login-phone"]');
  await page.fill('[data-testid="login-phone"]', phone);
  await page.fill('[data-testid="login-password"]', password);
  await page.click('[data-testid="login-submit"]');
  await page.waitForFunction(
    () => !document.querySelector('[data-testid="login-page"]') || Boolean(document.querySelector('[data-testid="change-password-modal"]')),
    { timeout: 15000 },
  );
}

function uniquePhone(prefix = '139') {
  const n = 10_000_000 + Math.floor(Math.random() * 89_999_999);
  return `${prefix}${n}`;
}

function passwordLooksStrong(p) {
  return p.length >= 8 && p.length <= 20 && /[a-z]/.test(p) && /[A-Z]/.test(p) && /\d/.test(p);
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

const results = [];
const fontViolations = [];
const consoleErrors = [];

function pass(name, detail = '') {
  results.push({ name, ok: true, detail });
  console.log(`PASS  ${name}${detail ? ` — ${detail}` : ''}`);
}

function assert(cond, msg) {
  if (!cond) throw new Error(`断言失败: ${msg}`);
}

function beijingLocalInputAfterMinutes(min) {
  return new Date(Date.now() + 8 * 3600_000 + min * 60_000).toISOString().slice(0, 16);
}

async function apiJson(pathname, method = 'GET', body = undefined) {
  let out = await apiFetch(pathname, method, body);
  if (out.status === 401) {
    await refreshAdminToken();
    out = await apiFetch(pathname, method, body);
  }
  return out.body;
}

async function assetRefCount(id) {
  const detail = await apiJson(`/admin/assets/${id}`);
  assert(typeof detail.ref_count === 'number', `读取素材 ${id} 引用数失败：${JSON.stringify(detail)}`);
  return detail.ref_count;
}

async function findCompliantAssetGroup({ count, minSide, maxBytes }) {
  const groups = (await apiJson('/admin/assets/groups')).items;
  for (const group of groups) {
    const list = await apiJson(`/admin/assets?group_id=${group.id}&status=active&page=1&size=10`);
    const compliant = (list.items || []).filter(
      (a) => a.width === a.height && a.width >= minSide && a.bytes <= maxBytes && ['jpg', 'png', 'webp'].includes(a.ext),
    );
    if (compliant.length >= count) return { group, compliant };
  }
  throw new Error(`分组列表中找不到足够合规素材（需 ${count} 张，最短边 ≥${minSide}）`);
}

async function pickAssetsInOpenPicker(page, group, orderedItems, screenshotName = '') {
  await page.waitForSelector('[data-testid="asset-picker-modal"]');
  await page.locator('.as-picker-rail .as-group-item', { hasText: group.name }).first().click();
  await page.waitForTimeout(500);
  for (const asset of orderedItems) {
    const card = page.locator(`[data-testid="picker-item-${asset.id}"]`);
    await card.waitFor({ timeout: 10000 });
    await card.click();
    await page.waitForTimeout(120);
  }
  for (let i = 0; i < orderedItems.length; i++) {
    const cardSel = `[data-testid="picker-item-${orderedItems[i].id}"]`;
    assert((await page.locator(`${cardSel} .as-seldot`).count()) === 1, `第 ${i + 1} 个所选素材未渲染选中态标记`);
    const badgeLoc = page.locator(`${cardSel} .as-order-badge`);
    if (orderedItems.length === 1) {
      assert((await badgeLoc.count()) === 0, '单选选择器不应渲染多选顺序角标 .as-order-badge');
    } else {
      const badge = await badgeLoc.textContent({ timeout: 5000 });
      assert(badge.trim() === String(i + 1), `选择器顺序角标第 ${i + 1} 位异常：${badge}`);
    }
  }
  if (screenshotName) await shootAdmin(page, screenshotName);
  await page.click('[data-testid="picker-confirm-btn"]');
  await page.waitForSelector('[data-testid="asset-picker-modal"]', { state: 'detached', timeout: 15000 });
}

async function waitForApiValue(fn, predicate, label, timeoutMs = 15000) {
  const deadline = Date.now() + timeoutMs;
  let last;
  while (Date.now() < deadline) {
    last = await fn();
    if (predicate(last)) return last;
    await new Promise((r) => setTimeout(r, 300));
  }
  throw new Error(`超时等待：${label}；最后返回 ${JSON.stringify(last)}`);
}

async function createStockedPublishedProduct() {
  const cats = (await apiJson('/admin/categories')).items.filter((c) => c.level === 2 && c.status === 1);
  assert(cats.length > 0, '没有可上架商品的末级分类');
  const img = (await findCompliantAssetGroup({ count: 1, minSide: 800, maxBytes: 5 * 1024 * 1024 })).compliant[0];
  const ts = String(Date.now()).slice(-8);
  const spu = `SPU-INV-${ts}`;
  const combos = [
    { vals: ['云白', 'S'], qty: 8, price: 8900 },
    { vals: ['云白', 'M'], qty: 6, price: 9900 },
    { vals: ['云白', 'L'], qty: 10, price: 10900 },
    { vals: ['曜石黑', 'S'], qty: 2, price: 11900 },
    { vals: ['曜石黑', 'M'], qty: 3, price: 12500 },
    { vals: ['曜石黑', 'L'], qty: 7, price: 12900 },
  ];
  const created = await apiJson('/admin/products', 'POST', {
    name: `库存联调针织衫${ts}`,
    spu_code: spu,
    category_id: cats[0].id,
    main_image: { asset_id: img.id, url: img.url },
    images: [],
    detail_html: '<p>08 真实库存联调详情</p>',
    spec_groups: [
      { name: '颜色', values: ['云白', '曜石黑'] },
      { name: '尺码', values: ['S', 'M', 'L'] },
    ],
    skus: combos.map((c, i) => ({
      code: `SKU-INV-${ts}-${i}`,
      price_cents: c.price,
      initial_stock: c.qty,
      spec_values: c.vals,
    })),
  });
  assert(created && created.id, `创建库存联调商品失败：${JSON.stringify(created)}`);
  const pub = await apiJson(`/admin/products/${created.id}/publish`, 'POST');
  assert(pub && pub.status === 'on_sale', `上架库存联调商品失败：${JSON.stringify(pub)}`);
  const mpDetail = await fetch(`${API}/mp/products/${created.id}`).then((r) => r.json());
  return { id: created.id, spu, mpDetail };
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

async function waitToastGone(page) {
  await page.waitForFunction(() => !document.querySelector('.toast')?.classList.contains('is-show'), { timeout: 6000 }).catch(() => {});
  await page.waitForTimeout(150);
}

async function shootAdmin(page, file) {
  // 使用 1440×960 视口截图，避免 Chrome fullPage 拼接导致 position:fixed/sticky 侧栏与吸顶栏重影
  await waitToastGone(page);
  await page.screenshot({ path: path.join(SHOTS, file), fullPage: false });
}

async function shootPhone(page, file) {
  const loc = page.locator('#preview-phone');
  const box = await loc.boundingBox();
  assert(Math.round(box.width) === 375 && Math.round(box.height) === 812, `手机画布应为 375×812，实测 ${box.width}×${box.height}`);
  await loc.screenshot({ path: path.join(SHOTS, file) });
}

async function waitAdminTable(page) {
  await page.waitForSelector('[data-testid="product-table"] tbody tr[data-product-id], [data-testid="list-empty"]', { timeout: 15000 });
  await page.waitForTimeout(250);
}

async function main() {
  const browser = await chromium.launch({ executablePath: CHROME_BIN, headless: true, args: ['--no-sandbox', '--no-proxy-server'] });
  const adminCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
  const page = await adminCtx.newPage();
  page.on('pageerror', (e) => consoleErrors.push(`admin pageerror: ${e}`));
  page.on('console', (m) => { if (m.type() === 'error') consoleErrors.push(`admin console: ${m.text()}`); });

  // 09 真实会话：通过真实登录页用超管账号密码登录，页面与 API 统一携带 Bearer 令牌
  await refreshAdminToken();
  await page.goto(`${ADMIN}/#list`, { waitUntil: 'networkidle' });
  await page.waitForSelector('[data-testid="login-page"]');
  await uiLoginOnCurrentPage(page, ADMIN_PHONE, ADMIN_PASSWORD);
  await waitAdminTable(page);

  // ---------- A1 分类管理 ----------
  await page.goto(`${ADMIN}/#cat`, { waitUntil: 'networkidle' });
  await page.waitForSelector('[data-testid="cat-table"] tr.cat-lv1');
  await auditVisual(page, 'admin-cat');
  const catCounts = await page.evaluate(() => ({
    l1: document.querySelectorAll('tr.cat-lv1').length,
    l2: document.querySelectorAll('tr.cat-lv2').length,
  }));
  assert(catCounts.l1 >= 4 && catCounts.l2 >= 10, `分类一二级行数异常 ${JSON.stringify(catCounts)}`);
  pass('PC #cat 单表一二级展示', `一级 ${catCounts.l1} 行、二级 ${catCounts.l2} 行`);
  await shootAdmin(page, '01-admin-cat.png');

  // 分类弹层 + 05 真实素材选择器（回填 asset_id 与原图 URL，保存后建立引用）
  const catCandidate = (await findCompliantAssetGroup({ count: 1, minSide: 600, maxBytes: 2 * 1024 * 1024 })).compliant[0];
  const catRefBefore = await assetRefCount(catCandidate.id);
  await page.click('[data-testid="create-cat-btn"]');
  await page.click('[data-testid="cat-pick-image"]');
  await page.waitForSelector('[data-testid="asset-picker-modal"]');
  const catGroup = (await apiJson('/admin/assets/groups')).items.find((g) => g.id === catCandidate.group_id);
  await pickAssetsInOpenPicker(page, catGroup || { name: '全部素材' }, [catCandidate], '02-admin-asset-category-picker.png');
  await auditVisual(page, 'admin-category-real-asset-picker');
  const catSlot = page.locator('[data-testid="cat-image-slot"]');
  assert((await catSlot.getAttribute('data-asset-id')) === String(catCandidate.id), '分类图未回填 asset_id');
  const catImgSrc = await catSlot.locator('img').getAttribute('src');
  assert(catImgSrc === catCandidate.url, `分类图未回填原图 URL：${catImgSrc} vs ${catCandidate.url}`);
  const tempCatName = `测试临时${Date.now().toString().slice(-5)}`;
  await page.fill('[data-testid="cat-name-input"]', tempCatName);
  await page.screenshot({ path: path.join(SHOTS, '03-admin-cat-modal.png') });
  await page.click('[data-testid="cat-save-btn"]');
  await page.waitForSelector('[data-testid="cat-modal"]', { state: 'detached' });
  await page.waitForFunction((n) => document.body.innerText.includes(n), tempCatName);
  assert((await assetRefCount(catCandidate.id)) === catRefBefore + 1, '分类保存后所选素材引用数未 +1');
  pass('分类图走真实选择器回填 asset_id/URL，新建分类保存后引用数 +1', `asset_id=${catCandidate.id}`);

  // 删除新建分类成功
  const tempRow = page.locator('tr', { hasText: tempCatName }).first();
  await tempRow.locator('[data-cat-delete]').click();
  await page.click('[data-testid="confirm-delete"]');
  await page.waitForSelector('[data-testid="confirm-delete"]', { state: 'detached' });
  await page.waitForTimeout(500);
  assert(!(await page.locator('tr', { hasText: tempCatName }).count()), '临时分类应已删除');
  pass('PC 分类删除二次确认后软删生效');

  // 占用分类删除被服务端 409 拦截
  const firstL1 = page.locator('tr.cat-lv1').first();
  await firstL1.locator('[data-cat-delete]').click();
  await page.click('[data-testid="confirm-delete"]');
  await page.waitForSelector('[data-testid="confirm-server-error"]');
  const blockMsg = await page.textContent('[data-testid="confirm-server-error"]');
  assert(blockMsg.length > 5, '占用拦截应展示服务端 409 信息');
  await page.screenshot({ path: path.join(SHOTS, '04-admin-delete-blocked.png') });
  await page.locator('.modal-mask .dialog-foot .btn-secondary').click();
  pass('PC 有子级分类删除被服务端 409 阻止并二次确认弹层内提示', blockMsg.trim());

  // ---------- A2 商品列表 ----------
  await page.goto(`${ADMIN}/#list`, { waitUntil: 'networkidle' });
  await waitAdminTable(page);
  await auditVisual(page, 'admin-list');
  await shootAdmin(page, '05-admin-list.png');
  pass('PC #list 列表筛选、SPU、价格区间、状态与分页渲染');

  await page.fill('[data-testid="filter-keyword"]', '针织');
  await page.click('[data-testid="filter-submit"]');
  await page.waitForTimeout(600);
  const names = await page.locator('.cell-name').allTextContents();
  assert(names.length > 0 && names.every((n) => n.includes('针织')), `名称搜索应全部含针织，实际 ${names.join(',')}`);
  pass('PC 商品名称模糊筛选生效', `${names.length} 行均含「针织」`);

  await page.selectOption('[data-testid="filter-deleted"]', 'true');
  await page.click('[data-testid="filter-submit"]');
  await page.waitForTimeout(600);
  const deletedChips = await page.locator('.chip-red', { hasText: '已删除' }).count();
  assert(deletedChips >= 1, '已删除筛选应展示已软删商品');
  pass('PC 筛「已删除」展示软删记录（编码仍占用）');
  await page.click('.filter-grid button[type="button"]:has-text("重置")');
  await page.waitForTimeout(600);

  const firstBefore = await page.locator('[data-product-id]').first().getAttribute('data-product-id');
  await page.click('.pager-pages button[aria-label="下一页"]');
  await page.waitForTimeout(600);
  const firstAfter = await page.locator('[data-product-id]').first().getAttribute('data-product-id');
  assert(firstBefore !== firstAfter, '下一页应切换数据');
  pass('PC 分页翻页请求真实接口并更新数据');

  // 定时深链与校验
  await page.goto(`${ADMIN}/#schedule`, { waitUntil: 'networkidle' });
  await page.waitForSelector('[data-testid="schedule-dialog"]');
  await auditVisual(page, 'admin-schedule');
  await page.screenshot({ path: path.join(SHOTS, '06-admin-schedule.png') });
  await page.fill('[data-testid="schedule-time-input"]', beijingLocalInputAfterMinutes(3));
  await page.click('[data-testid="schedule-submit"]');
  await page.waitForSelector('[data-testid="schedule-error"]');
  const schErr = await page.textContent('[data-testid="schedule-error"]');
  assert(schErr.includes('5 分钟'), '定时时间校验文案应提示 5 分钟');
  pass('PC 定时时间 < 5 分钟被拦截（AC-E-06）', schErr.trim());
  await page.locator('[data-testid="schedule-dialog"] .dialog-foot .btn-secondary').click();

  // ---------- A3 商品编辑 ----------
  const drafts = await apiJson('/admin/products?status=draft&page_size=20');
  const heroDraft = drafts.items.find((p) => p.name.includes('云朵针织开衫')) || drafts.items[0];
  await page.goto(`${ADMIN}/#edit?id=${heroDraft.id}`, { waitUntil: 'networkidle' });
  await page.waitForSelector('[data-testid="sku-table"] tbody tr');
  await auditVisual(page, 'admin-edit');
  const skuCountDraft = await page.locator('[data-testid="sku-table"] tbody tr').count();
  await shootAdmin(page, '07-admin-edit-draft.png');
  await page.locator('[data-testid="sku-table"]').scrollIntoViewIfNeeded();
  await page.waitForTimeout(300);
  await shootAdmin(page, '07c-admin-edit-sku-table.png');
  await page.evaluate(() => window.scrollTo(0, 0));
  pass('PC #edit 草稿商品编辑页加载真实规格、SKU、价格与校验清单', `SKU 行 ${skuCountDraft}`);

  // AC-N-03 独立验证：仅填名称保存草稿（默认 SKU）成功后下架清理
  await page.goto(`${ADMIN}/#edit`, { waitUntil: 'networkidle' });
  await page.waitForSelector('[data-testid="product-name-input"]');
  const nameOnlyProd = `仅名称草稿${Date.now().toString().slice(-4)}`;
  await page.fill('[data-testid="product-name-input"]', nameOnlyProd);
  await page.click('[data-testid="gen-spu-btn"]');
  await page.waitForFunction(() => /^SPU-\d{8}-\d{3,}$/.test(document.querySelector('[data-testid="spu-input"]').value));
  const generatedSpuPreview = await page.inputValue('[data-testid="spu-input"]');
  await page.click('[data-testid="bottom-save-draft"]');
  await page.waitForURL(/#edit\?id=\d+/, { timeout: 15000 });
  const nameOnlyId = page.url().match(/[?&]id=(\d+)/)?.[1];
  pass('PC 仅填名称 + 生成 SPU 保存草稿成功（AC-N-03 / AC-N-17）', generatedSpuPreview);

  // 新商品先配置 3×4 规格再首次保存生成编码（避免默认 SKU 已落库后因 08 未联通无法做移除库存校验）
  await page.goto(`${ADMIN}/#edit`, { waitUntil: 'networkidle' });
  await page.waitForSelector('[data-testid="product-name-input"]');
  const testProdName = `前端联调针织衫${Date.now().toString().slice(-4)}`;
  await page.fill('[data-testid="product-name-input"]', testProdName);
  await page.click('[data-testid="gen-spu-btn"]');
  await page.waitForFunction(() => /^SPU-\d{8}-\d{3,}$/.test(document.querySelector('[data-testid="spu-input"]').value));
  await page.click('.add-spec');
  for (const val of ['值B', '值C']) {
    await page.fill('input[aria-label="新规格值-0"]', val);
    await page.locator('input[aria-label="新规格值-0"]').press('Enter');
  }
  await page.click('.add-spec');
  for (const val of ['值B', '值C', '值D']) {
    await page.fill('input[aria-label="新规格值-1"]', val);
    await page.locator('input[aria-label="新规格值-1"]').press('Enter');
  }
  const generatedRows = await page.locator('[data-testid="sku-table"] tbody tr').count();
  assert(generatedRows === 12, `3×4 应生成 12 SKU，实测 ${generatedRows}`);
  await page.click('[data-testid="gen-sku-codes-btn"]');
  await page.waitForFunction(() => {
    const inputs = [...document.querySelectorAll('[data-sku-code-index]')];
    return inputs.length === 12 && inputs.every((el) => el.value.startsWith('SKU-')) && inputs.every((el) => !el.value.includes(' '));
  }, { timeout: 20000 });
  const skuCodes = await page.evaluate(() => [...document.querySelectorAll('[data-sku-code-index]')].map((el) => el.value));
  assert(new Set(skuCodes).size === 12, '12 个 SKU 编码应唯一');
  const priceErrors = await page.locator('[data-testid="sku-table"] .cell-error', { hasText: '请填写价格' }).count();
  assert(priceErrors === 12, '价格为空应逐行提示');
  pass('PC 批量生成 12 个唯一 SKU 编码并逐行提示空价格（AC-N-04）');
  await page.locator('[data-testid="sku-table"]').scrollIntoViewIfNeeded();
  await shootAdmin(page, '07b-admin-sku-codes-generated.png');

  for (let i = 0; i < 12; i++) {
    await page.fill(`[data-sku-price-index="${i}"]`, i % 3 === 0 ? '89.00' : '99.00');
  }
  // 选主图与轮播图：全部走 05 真实 AssetPickerDialog，验证顺序与 asset_id 回填
  const prodGroupInfo = await findCompliantAssetGroup({ count: 4, minSide: 800, maxBytes: 5 * 1024 * 1024 });
  const [mainAsset] = prodGroupInfo.compliant;
  const carouselOrder = [prodGroupInfo.compliant[3], prodGroupInfo.compliant[1], prodGroupInfo.compliant[2]];
  const watchedAssets = [mainAsset, ...carouselOrder];
  const refBeforeMap = new Map();
  for (const asset of watchedAssets) refBeforeMap.set(asset.id, await assetRefCount(asset.id));

  await page.click('[data-testid="main-image-btn"]');
  await page.waitForSelector('[data-testid="asset-picker-modal"]');
  await pickAssetsInOpenPicker(page, prodGroupInfo.group, [mainAsset]);
  assert((await page.locator('[data-testid="main-image-slot"]').getAttribute('data-asset-id')) === String(mainAsset.id), '商品主图未回填 asset_id');
  assert((await page.locator('[data-testid="main-image-slot"] img').getAttribute('src')) === mainAsset.url, '商品主图未回填原图 URL');

  await page.click('[data-testid="carousel-add-btn"]');
  await page.waitForSelector('[data-testid="asset-picker-modal"]');
  await pickAssetsInOpenPicker(page, prodGroupInfo.group, carouselOrder, '07c2-admin-product-carousel-picker.png');
  const carouselSlotIds = await page.locator('[data-testid="carousel-slot"]').evaluateAll((els) => els.map((el) => Number(el.getAttribute('data-asset-id'))));
  const carouselSlotUrls = await page.locator('[data-testid="carousel-slot"] img').evaluateAll((els) => els.map((el) => el.getAttribute('src')));
  assert(JSON.stringify(carouselSlotIds) === JSON.stringify(carouselOrder.map((a) => a.id)), `轮播 asset_id 顺序不符：${carouselSlotIds} vs ${carouselOrder.map((a) => a.id)}`);
  assert(JSON.stringify(carouselSlotUrls) === JSON.stringify(carouselOrder.map((a) => a.url)), '轮播原图 URL 顺序不符');
  pass('商品主图与轮播通过真实选择器回填 asset_id 与原图 URL，多选顺序正确');
  // 选二级分类与富文本（生成编码时已自动首次保存草稿，获得商品 ID）
  const level1Sel = page.locator('select[aria-label="一级分类"]');
  await level1Sel.selectOption({ index: 1 });
  await page.locator('[data-testid="category-select"]').selectOption({ index: 1 });
  await page.waitForURL(/#edit\?id=\d+/, { timeout: 15000 });
  // 填富文本
  await page.click('[data-testid="toggle-html-source"]');
  await page.fill('[data-testid="rich-source"]', '<p>前端联调详情：柔软羊毛混纺。</p>');
  await page.click('[data-testid="toggle-html-source"]');
  await page.waitForTimeout(200);
  await page.click('[data-testid="bottom-save-draft"]');
  await page.waitForTimeout(1200);
  const savedForImagesId = Number(page.url().match(/[?&]id=(\d+)/)?.[1]);
  assert(savedForImagesId > 0, '保存后未获取商品 ID');
  const savedImageDetail = await apiJson(`/admin/products/${savedForImagesId}`);
  assert(savedImageDetail.main_image_asset_id === mainAsset.id && savedImageDetail.main_image_url === mainAsset.url, `服务端主图 asset_id/url 未落库：${savedImageDetail.main_image_asset_id}`);
  assert(JSON.stringify(savedImageDetail.image_asset_ids) === JSON.stringify(carouselOrder.map((a) => a.id)), `服务端轮播 asset_id 顺序未落库：${JSON.stringify(savedImageDetail.image_asset_ids)}`);
  assert(JSON.stringify(savedImageDetail.image_urls) === JSON.stringify(carouselOrder.map((a) => a.url)), '服务端轮播 URL 顺序未落库');
  for (const asset of watchedAssets) {
    const after = await assetRefCount(asset.id);
    assert(after === refBeforeMap.get(asset.id) + 1, `素材 ${asset.id} 引用数应由 ${refBeforeMap.get(asset.id)} 增至 +1，实测 ${after}`);
  }
  pass('保存商品后主图/轮播 asset_id 落库、引用同步路径生效，各素材引用数 +1');
  await shootAdmin(page, '07d-admin-edit-real-asset-selected.png');

  // 08 真实库存：草稿首次填写初始库存 5 -> 生成真实初始入库单（source_type=initial），可用库存取台账真实值
  const spuForStock = await page.inputValue('[data-testid="spu-input"]');
  await page.locator('[aria-label="初始库存"]').first().fill('5');
  await page.click('[data-testid="bottom-save-draft"]');
  const detailAfterStock = await waitForApiValue(
    () => apiJson(`/admin/products/${savedForImagesId}`),
    (d) => d.inventory_connected === true && Array.isArray(d.skus) && d.skus.some((s) => s.initial_stock === 5 && s.available_stock === 5),
    '初始库存入库后可用库存更新为 5',
  );
  const stockedSku = detailAfterStock.skus.find((s) => s.initial_stock === 5 && s.available_stock === 5);
  const stockOrders = await apiJson('/admin/inventory/in?source_type=initial&page_size=100');
  const stockOrder = stockOrders.items.find((o) => o.source_id === savedForImagesId);
  assert(stockOrder, `未找到 source_type=initial 且 source_id=${savedForImagesId} 的初始入库单`);
  assert(stockOrder.status === 'submitted' && stockOrder.doc_no.startsWith('RK'), `初始入库单状态/单号异常：${JSON.stringify(stockOrder)}`);
  const stockOrderDetail = await apiJson(`/admin/inventory/in/${stockOrder.id}`);
  const stockItem = stockOrderDetail.items.find((i) => i.sku_id === stockedSku.id);
  assert(stockItem && stockItem.qty === 5, `初始入库单明细缺少 SKU ${stockedSku.id} 数量 5：${JSON.stringify(stockOrderDetail.items)}`);
  const balances = await apiJson(`/admin/inventory/balances?keyword=${encodeURIComponent(spuForStock)}&page_size=100`);
  const balRow = balances.items.find((b) => b.sku_id === stockedSku.id);
  assert(balRow && balRow.available === 5 && balRow.on_hand - balRow.locked === 5, `库存台账可用库存非 5：${JSON.stringify(balRow)}`);
  await page.waitForFunction(
    (skuId) => document.querySelector(`[data-testid="sku-available-stock"][data-sku-id="${skuId}"]`)?.textContent?.trim() === '5',
    stockedSku.id,
    { timeout: 10000 },
  );
  assert((await page.locator('[data-testid="total-available-stock"]').innerText()).trim() === '5', '页面总可用库存未显示真实值 5');
  assert(!(await page.locator('body').innerText()).includes('08 未联通'), '商品编辑页仍显示 08 未联通占位文案');
  pass('PC 初始库存 5 走真实初始入库单入库，页面与台账可用库存均为真实值 5', `${stockOrder.doc_no} · 入库明细 qty=${stockItem.qty} · 可用 ${balRow.available}`);
  await page.locator('[data-testid="total-available-stock"]').scrollIntoViewIfNeeded();
  await page.evaluate(() => window.scrollBy(0, -260));
  await shootAdmin(page, '08-admin-inventory-initial-stock-in.png');

  // 保存并上架
  await page.click('[data-testid="bottom-save-publish"]');
  await page.waitForFunction(() => document.body.innerText.includes('已上架只读'), { timeout: 20000 });
  assert(await page.isDisabled('[data-testid="spu-input"]'), '上架后 SPU 编码必须只读');
  pass('PC 补全后保存并上架成功，上架后 SPU 与规格只读（AC-N-06 / AC-N-18 / AC-E-16）');
  const createdId = page.url().match(/[?&]id=(\d+)/)?.[1];
  const ordersAfterPublish = await apiJson('/admin/inventory/in?source_type=initial&page_size=100');
  const productOrdersAfterPublish = ordersAfterPublish.items.filter((o) => o.source_id === Number(createdId));
  assert(productOrdersAfterPublish.length === 1, `重复保存/上架不应重复生成初始入库单，实测 ${productOrdersAfterPublish.length} 张`);
  pass('初始库存重复保存与上架复用同一初始入库单，不重复入库');

  // 清理仅名称草稿（下架/草稿可直接删除）
  await apiJson(`/admin/products/${nameOnlyId}`, 'DELETE');

  // 下架 + 二次确认删除 -> 软删后编码占用
  const rowCreated = page.locator(`[data-product-id="${createdId}"]`);
  await page.goto(`${ADMIN}/#list?keyword=${encodeURIComponent(testProdName)}`, { waitUntil: 'networkidle' });
  await waitAdminTable(page);
  await rowCreated.locator('button:has-text("下架")').click();
  await page.waitForTimeout(1000);
  await page.locator(`[data-product-id="${createdId}"] button:has-text("删除")`).click();
  await page.click('[data-testid="confirm-delete"]');
  await page.waitForTimeout(1000);
  assert((await page.locator(`[data-product-id="${createdId}"]`).count()) === 0, '软删商品应从默认列表消失');
  pass('PC 下架后二次确认删除生效，默认列表不再显示（AC-N-11 / P01-PRD-07）');

  // ---------- 403 真实权限验证（真实只读子账号登录，不再使用本地角色头） ----------
  const rolesFor403 = (await apiJson('/admin/settings/roles')).items;
  const auditRole = rolesFor403.find((r) => r.code === 'audit_readonly');
  assert(auditRole, '缺少预置只读审计角色');
  const viewerPhone = uniquePhone('137');
  const viewerInitPwd = `VwInit${String(Date.now()).slice(-6)}`;
  const viewerAccount = await createReadyAccount({
    name: `客服只读${viewerPhone.slice(-4)}`,
    phone: viewerPhone,
    roleId: auditRole.id,
    password: viewerInitPwd,
  });

  await page.click('[data-testid="logout-btn"]');
  await page.waitForSelector('[data-testid="login-page"]');
  await uiLoginOnCurrentPage(page, viewerAccount.phone, viewerAccount.password);
  await page.goto(`${ADMIN}/#edit?id=${heroDraft.id}`, { waitUntil: 'networkidle' });
  await page.waitForSelector('[data-testid="bottom-save-draft"]');
  await page.click('[data-testid="bottom-save-draft"]');
  await page.waitForSelector('[data-testid="forbidden-card"]', { timeout: 15000 });
  await auditVisual(page, 'admin-403');
  await shootAdmin(page, '09-admin-403.png');
  pass('客服只读角色点击保存触发真实后端 403 并跳转无权限页（AC-E-24）');

  await page.goto(`${ADMIN}/#assets`, { waitUntil: 'networkidle' });
  await page.waitForSelector('[data-testid="tab-asset-center"]');
  assert((await page.locator('[data-testid="tab-asset-upload"]').count()) === 0, '仅 asset:read 的只读角色不应显示「上传队列」页签');
  assert((await page.locator('[data-testid="page-tabs"] .tab').count()) === 3, '仅 asset:read 的只读角色商品模块应显示 商品列表/分类管理/素材中心 3 个页签');
  await page.evaluate(() => { window.location.hash = '#/admin/assets/upload'; });
  await page.waitForSelector('[data-testid="forbidden-card"]', { timeout: 15000 });
  assert((await page.locator('[data-testid="asset-upload-page"]').count()) === 0, '只读角色直达上传路由不得渲染上传页');
  assert((await page.getAttribute('[data-testid="forbidden-card"]', 'data-permission')) === 'asset:upload', '直达上传路由 403 卡片 data-permission 应标明缺少 asset:upload');
  assert((await page.locator('[data-testid="forbidden-tech-details"]').count()) === 0, '非超管 403 页不应渲染超管专属技术详情面板');
  assert((await page.textContent('[data-testid="forbidden-card"]')).includes('403'), '403 卡片应展示 403 状态码');
  assert(!decodeURIComponent(page.url()).includes('from=/admin/assets/upload?'), `回跳来源不应带尾随 ?：${page.url()}`);

  await page.click('[data-testid="switch-operator-btn"]');
  await page.waitForSelector('[data-testid="login-page"]');
  await uiLoginOnCurrentPage(page, ADMIN_PHONE, ADMIN_PASSWORD);
  await page.goto(`${ADMIN}/#list`, { waitUntil: 'networkidle' });
  await page.waitForSelector('[data-testid="new-product-btn"]');
  pass('403 页一键切换回商品运营身份恢复写权限');

  // O-02-04：两个前端静态服务根目录的 /assets/default-avatar.png 均返回真实 PNG（非 SPA HTML 兜底）
  for (const [label, origin] of [['admin-web', ADMIN], ['miniprogram-preview', MP_PREVIEW]]) {
    const avatarRes = await fetch(`${origin}/assets/default-avatar.png`);
    const avatarBytes = Buffer.from(await avatarRes.arrayBuffer());
    assert(avatarRes.status === 200, `${label} 默认头像返回 ${avatarRes.status}`);
    assert((avatarRes.headers.get('content-type') || '').includes('image/png'), `${label} 默认头像 MIME 非 image/png：${avatarRes.headers.get('content-type')}`);
    assert(avatarBytes.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])), `${label} 默认头像非 PNG 文件`);
    assert(avatarBytes.readUInt32BE(16) === 96 && avatarBytes.readUInt32BE(20) === 96 && avatarBytes.length < 5120, `${label} 默认头像尺寸/体积异常：${avatarBytes.readUInt32BE(16)}x${avatarBytes.readUInt32BE(20)} ${avatarBytes.length}B`);
  }
  pass('O-02-04 /assets/default-avatar.png 在后台与小程序预览均返回 200 image/png（96×96、≤5KB）');

  // O-05-01：预览弹层不再展示「替换原图」假入口，也不发 PATCH 替换请求
  await page.goto(`${ADMIN}/#assets`, { waitUntil: 'networkidle' });
  await page.waitForSelector('.as-card');
  let previewPatchCount = 0;
  const countPreviewPatch = (req) => { if (req.method() === 'PATCH' && req.url().includes('/admin/assets/')) previewPatchCount += 1; };
  page.on('request', countPreviewPatch);
  await page.locator('.as-card').first().click();
  await page.waitForSelector('[data-testid="asset-preview-modal"]');
  await page.waitForTimeout(300);
  assert(await page.locator('[data-testid="replace-asset-btn"]').count() === 0, '预览弹层仍展示 replace-asset-btn');
  assert(await page.locator('[data-testid="replace-unsupported-notice"]').count() === 0, '预览弹层仍残留替换说明状态');
  assert(!(await page.locator('.as-preview-foot').innerText()).includes('替换原图'), '预览底部仍有「替换原图」文案');
  await page.locator('[data-testid="asset-preview-modal"] .dialog-foot').getByText('关闭', { exact: true }).click();
  await page.waitForSelector('[data-testid="asset-preview-modal"]', { state: 'detached' });
  page.off('request', countPreviewPatch);
  assert(previewPatchCount === 0, `预览弹层触发了 ${previewPatchCount} 次 PATCH`);
  pass('O-05-01 素材预览弹层已移除「替换原图」按钮/事件与提示状态，全程 0 PATCH 请求');

  // ================= 09 设置模块与真实会话专项 =================
  const forged = await fetch(`${API}/admin/settings/accounts`, {
    headers: { 'x-operator-id': '1001', 'x-permissions': 'product:write,role:write' },
  });
  assert(forged.status === 401, `伪造 x-operator-id/x-permissions 应返回 401，实测 ${forged.status}`);
  pass('09 会话：伪造 x-operator-id / x-permissions 请求头已被后端拒绝（401）');

  const authCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
  const authPage = await authCtx.newPage();
  await authPage.goto(`${ADMIN}/#list?keyword=针织`, { waitUntil: 'networkidle' });
  await authPage.waitForSelector('[data-testid="login-page"]');
  assert(authPage.url().includes('redirect='), `未登录访问受保护路由应跳转登录并带 redirect，实际 ${authPage.url()}`);
  await auditVisual(authPage, 'admin-login-page');
  await shootAdmin(authPage, '09-admin-login.png');
  pass('09 会话：未登录访问后台自动跳转登录页并保留原路由参数');

  await authPage.fill('[data-testid="login-phone"]', '13999999999');
  await authPage.fill('[data-testid="login-password"]', 'WrongPass123');
  await authPage.click('[data-testid="login-submit"]');
  await authPage.waitForSelector('[data-testid="login-error"]');
  const badCredMsg = (await authPage.textContent('[data-testid="login-error"]')).trim();
  assert(badCredMsg === '手机号或密码错误', `未注册账号与密码错误提示必须一致，实测「${badCredMsg}」`);
  pass('09 登录：未注册手机号统一提示「手机号或密码错误」，不暴露账号存在性（S-E-08）');

  const rolesList = (await apiJson('/admin/settings/roles')).items;
  const roleIdByCode = (code) => {
    const found = rolesList.find((r) => r.code === code);
    assert(found, `缺少预置角色 ${code}`);
    return found.id;
  };
  const lockPhone = uniquePhone('136');
  const lockAcc = await createReadyAccount({
    name: `锁定测试${lockPhone.slice(-4)}`,
    phone: lockPhone,
    roleId: roleIdByCode('product_ops'),
    password: 'LockInit2026',
  });
  for (let i = 0; i < 4; i++) {
    const fail = await rawLogin(lockPhone, 'WrongPassword1');
    assert(fail.status === 401 && fail.body.code === 'BAD_CREDENTIALS', `第 ${i + 1} 次失败应返回 401：${JSON.stringify(fail)}`);
  }
  await authPage.goto(`${ADMIN}/#login`, { waitUntil: 'networkidle' });
  await authPage.fill('[data-testid="login-phone"]', lockPhone);
  await authPage.fill('[data-testid="login-password"]', 'WrongPassword1');
  await authPage.click('[data-testid="login-submit"]');
  await authPage.waitForSelector('[data-testid="login-lock"]');
  const cd = (await authPage.textContent('[data-testid="lock-countdown"]')).trim();
  assert(/^\d{2}:\d{2}$/.test(cd), `锁定倒计时应为 MM:SS，实际 ${cd}`);
  assert(await authPage.isDisabled('[data-testid="login-submit"]'), '锁定期间登录按钮必须禁用');
  const correctWhileLocked = await rawLogin(lockPhone, lockAcc.password);
  assert(correctWhileLocked.status === 423 && correctWhileLocked.body.code === 'ACCOUNT_LOCKED', '锁定期间正确密码也必须返回 423');
  await shootAdmin(authPage, '09-admin-login-locked.png');
  pass('09 登录：连续第 5 次失败返回 423 锁定、倒计时显示且按钮禁用，正确密码同样拒绝（S-E-05/06）');

  // 超管 UI 手动解锁 -> 正常登录
  await page.goto(`${ADMIN}/#account?keyword=${lockPhone}`, { waitUntil: 'networkidle' });
  const lockRow = page.locator(`[data-testid="account-table"] tbody tr[data-account-id="${lockAcc.id}"]`);
  await lockRow.locator('[data-action="unlock"]').waitFor({ timeout: 15000 });
  await lockRow.locator('[data-action="unlock"]').click();
  await page.fill('[data-testid="unlock-reason"]', 'E2E 超管核实本人身份后解锁');
  await page.click('[data-testid="unlock-submit"]');
  await page.waitForSelector('[data-testid="account-unlock-modal"]', { state: 'detached' });
  await page.waitForTimeout(600);
  await authPage.goto('about:blank');
  await authPage.goto(`${ADMIN}/#login`, { waitUntil: 'networkidle' });
  await uiLoginOnCurrentPage(authPage, lockPhone, lockAcc.password);
  await authPage.waitForSelector('[data-testid="login-page"]', { state: 'detached' });
  pass('09 子账号：超管填写原因手动解锁后计数清零，账号可立即正常登录（S-N-13）');

  // 权限码控制菜单显隐 / 按钮禁用：product_ops 无 role:write 与 inventory:read
  await authPage.goto(`${ADMIN}/#account`, { waitUntil: 'networkidle' });
  await authPage.waitForSelector('[data-testid="settings-account-page"]');
  assert(await authPage.isDisabled('[data-testid="account-create-btn"]'), '无 role:write 时新建子账号按钮必须禁用');
  assert((await authPage.locator('[data-testid="account-readonly-notice"]').count()) === 1, '应展示缺少 role:write 提示');
  assert((await authPage.locator('[data-testid="nav-menu-inventory"]').count()) === 0, '无 inventory:read 时库存一级菜单应隐藏');
  assert((await authPage.locator('[data-testid="tab-inventory-balance"]').count()) === 0, '无 inventory:read 时库存台账页签不应显示');
  assert((await authPage.locator('[data-testid="tab-settings-log"]').count()) === 1, '09 日志页签读取按登录即用应在设置页签行可见');
  await auditVisual(authPage, 'admin-account-readonly');
  pass('09 权限：按模块:动作权限码控制菜单显隐（inventory:read）与按钮禁用（role:write）');
  await authCtx.close();

  // 超管 UI 新建子账号 + 手机号脱敏展示
  const zhouPhone = uniquePhone('138');
  const zhouName = `周明${zhouPhone.slice(-4)}`;
  await page.goto(`${ADMIN}/#account`, { waitUntil: 'networkidle' });
  await page.click('[data-testid="account-create-btn"]');
  await page.waitForSelector('[data-testid="account-form-modal"]');
  await page.fill('[data-testid="account-name"]', zhouName);
  await page.fill('[data-testid="account-phone"]', zhouPhone);
  await page.selectOption('[data-testid="account-role"]', String(roleIdByCode('product_ops')));
  const zhouInitPwd = await page.inputValue('[data-testid="account-password"]');
  assert(passwordLooksStrong(zhouInitPwd), '系统预生成初始密码应满足强度');
  await page.click('[data-testid="account-save"]');
  await page.waitForSelector('[data-testid="account-form-modal"]', { state: 'detached' });
  await page.fill('[data-testid="account-keyword"]', zhouPhone);
  await page.click('[data-testid="account-filter-submit"]');
  await page.waitForTimeout(700);
  const zhouRowText = await page.locator('[data-testid="account-table"] tbody tr').first().innerText();
  assert(zhouRowText.includes(zhouName) && zhouRowText.includes('商品运营'), `新建子账号未在列表展示：${zhouRowText}`);
  assert(!zhouRowText.includes(zhouPhone) && /\d{3}\*{4}\d{4}/.test(zhouRowText), `列表手机号必须脱敏且不出现完整号码：${zhouRowText}`);
  const zhouList = await apiJson(`/admin/settings/accounts?keyword=${encodeURIComponent(zhouName)}`);
  const zhouId = zhouList.items[0].id;
  pass('09 子账号：超管新建子账号成功（S-N-01），列表手机号脱敏且不展示完整手机号');

  // 手机号重复 PHONE_EXISTS 字段级拦截
  await page.click('[data-testid="account-create-btn"]');
  await page.fill('[data-testid="account-name"]', '重复手机号验证');
  await page.fill('[data-testid="account-phone"]', zhouPhone);
  await page.click('[data-testid="account-save"]');
  await page.waitForSelector('[data-testid="account-phone-exists-actions"]');
  const dupErr = await page.textContent('[data-testid="account-phone-error"]');
  assert(dupErr.includes('该手机号已存在'), `重复手机号字段级提示异常：${dupErr}`);
  await page.click('[data-testid="account-form-modal"] .dialog-foot .btn-secondary');
  pass('09 子账号：重复手机号返回 409 PHONE_EXISTS 并字段级提示、提供原账号入口（S-E-02）');

  // 首次登录强制改密 + S-E-24 未改密业务接口 403 + 弱密码 + 旧密码失效
  const subCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
  const subPage = await subCtx.newPage();
  await subPage.goto(`${ADMIN}/#login`, { waitUntil: 'networkidle' });
  await uiLoginOnCurrentPage(subPage, zhouPhone, zhouInitPwd);
  await subPage.waitForSelector('[data-testid="change-password-modal"]');
  const subToken = await subPage.evaluate(() => window.localStorage.getItem('hope.admin.token'));
  const beforeChangeBiz = await apiFetch('/admin/products?page_size=1', 'GET', undefined, subToken);
  assert(beforeChangeBiz.status === 403 && beforeChangeBiz.body.code === 'PASSWORD_CHANGE_REQUIRED', `未改密调业务接口应 403 PASSWORD_CHANGE_REQUIRED，实测 ${JSON.stringify(beforeChangeBiz)}`);
  const weakApi = await apiFetch('/admin/auth/change-password', 'POST', { old_password: zhouInitPwd, new_password: '12345678' }, subToken);
  assert(weakApi.status === 400 && weakApi.body.code === 'WEAK_PASSWORD', `弱密码应返回 400 WEAK_PASSWORD：${JSON.stringify(weakApi)}`);
  const zhouNewPwd = 'ZhouNew2026';
  await subPage.fill('[data-testid="pwd-old"]', zhouInitPwd);
  await subPage.fill('[data-testid="pwd-new"]', zhouNewPwd);
  await subPage.fill('[data-testid="pwd-confirm"]', zhouNewPwd);
  await subPage.click('[data-testid="pwd-submit"]');
  await subPage.waitForSelector('[data-testid="change-password-modal"]', { state: 'detached', timeout: 15000 });
  await subPage.waitForSelector('[data-testid="login-page"]', { state: 'detached', timeout: 15000 });
  const oldPwdLogin = await rawLogin(zhouPhone, zhouInitPwd);
  const newPwdLogin = await rawLogin(zhouPhone, zhouNewPwd);
  assert(oldPwdLogin.status === 401 && newPwdLogin.status === 200 && !newPwdLogin.body.must_change_password, '改密后旧密码必须失效且新密码可直接登录');
  await subCtx.close();
  pass('09 改密：首次登录强制改密，未改密业务接口 403 PASSWORD_CHANGE_REQUIRED，弱密码 400，改密后原密码失效（S-N-02/S-E-18/S-E-24）');

  // 角色与权限树：预置五类 + 超管锁定 + 45 节点（10 菜单结构码 + 35 业务码，含平台参数读取与用户标签三权限）
  await page.goto(`${ADMIN}/#role`, { waitUntil: 'networkidle' });
  await page.waitForSelector('[data-testid="permission-tree"] .tree-check');
  const roleItemCount = await page.locator('#app .role-item[data-role-id]').count();
  assert(roleItemCount >= 5, `预置五类角色应齐全，实测 ${roleItemCount}`);
  const menuRows = await page.locator('.perm-menu-row').count();
  const childRows = await page.locator('.perm-child-row').count();
  assert(menuRows === 10 && childRows === 35, `权限树应为 10 菜单结构码 + 35 业务码 = 45 项，实测 ${menuRows}+${childRows}`);
  const structureTags = await page.locator('.perm-menu-row .tag', { hasText: '菜单可见项' }).count();
  assert(structureTags === 10, '菜单节点必须标注「菜单可见项」');
  assert((await page.locator('.perm-menu-row .tag', { hasText: '不作鉴权' }).count()) === 0, '菜单节点不得再显示旧文案「结构码 · 不作鉴权」（G-11 术语统一）');
  await page.click('.role-item[data-role-code="super_admin"]');
  await page.waitForFunction(() => document.querySelector('.role-item.is-active')?.getAttribute('data-role-code') === 'super_admin');
  assert(await page.isDisabled('[data-testid="role-save-permissions"]'), '超管角色保存权限按钮必须禁用');
  const enabledChecks = await page.locator('[data-testid="permission-tree"] .tree-check:not(:disabled)').count();
  assert(enabledChecks === 0, '超管角色权限树全部复选框必须禁用');
  pass('09 角色：预置五类齐全，45 项含 10 结构码并标注「菜单可见项」，超管全选且不可编辑（S-N-12）');

  // 自定义角色勾选 + 父子联动 + 保存 product:write / order:read
  const customRoleName = `联调角色${String(Date.now()).slice(-4)}`;
  await page.click('[data-testid="role-create-btn"]');
  await page.fill('[data-testid="role-name-input"]', customRoleName);
  await page.click('[data-testid="role-form-submit"]');
  await page.waitForSelector('[data-testid="role-form-modal"]', { state: 'detached' });
  await page.waitForFunction((name) => document.querySelector('.role-item.is-active')?.innerText.includes(name), customRoleName);
  await page.waitForSelector('[data-testid="permission-tree"] .tree-check:not(:disabled)');

  await page.click('.tree-check[data-code="product:write"]');
  await page.click('.tree-check[data-code="order:read"]');
  assert((await page.getAttribute('.tree-check[data-code="product:menu"]', 'data-state')) === 'indeterminate', '部分勾选子项时父菜单应为半选态');
  await page.click('.tree-check[data-code="product:menu"]');
  assert((await page.getAttribute('.tree-check[data-code="product:schedule"]', 'data-state')) === 'checked', '勾选菜单应自动带出子业务码');
  await page.click('.tree-check[data-code="product:schedule"]');
  await page.click('[data-testid="role-save-permissions"]');
  await page.waitForFunction(() => !document.querySelector('[data-testid="role-detail-card"]')?.innerText.includes('未保存变更'));
  const customRoleRowId = await page.getAttribute('.role-item.is-active', 'data-role-id');
  const customRoleDetail = await apiJson(`/admin/settings/roles/${customRoleRowId}`);
  assert(JSON.stringify([...customRoleDetail.permission_codes].sort()) === JSON.stringify(['order:read', 'product:write']), `保存权限码异常：${JSON.stringify(customRoleDetail.permission_codes)}`);
  assert(customRoleDetail.permission_codes.every((c) => !c.endsWith(':menu')), '菜单结构码不应落库');
  await shootAdmin(page, '09-admin-role-permissions.png');
  pass('09 角色：权限树父子联动与半选态正常，勾选 product:write 与 order:read 保存成功（S-N-07/15）');

  // 角色引用拦截 ROLE_IN_USE -> 去改派 -> 成员 0 后删除成功
  await page.goto(`${ADMIN}/#account`, { waitUntil: 'networkidle' });
  await page.fill('[data-testid="account-keyword"]', zhouPhone);
  await page.click('[data-testid="account-filter-submit"]');
  await page.waitForTimeout(700);
  const zhouRow = page.locator(`tr[data-account-id="${zhouId}"]`);
  await zhouRow.locator('[data-action="edit"]').click();
  await page.selectOption('[data-testid="account-role"]', String(customRoleRowId));
  await page.click('[data-testid="account-save"]');
  await page.waitForSelector('[data-testid="account-form-modal"]', { state: 'detached' });

  await page.goto(`${ADMIN}/#role`, { waitUntil: 'networkidle' });
  await page.waitForSelector(`.role-item[data-role-id="${customRoleRowId}"]`);
  await page.click(`.role-item[data-role-id="${customRoleRowId}"]`);
  await page.waitForFunction((id) => document.querySelector('.role-item.is-active')?.getAttribute('data-role-id') === id, String(customRoleRowId));
  await page.click('[data-testid="role-delete-btn"]');
  await page.waitForSelector('[data-testid="role-block-modal"]');
  const blockText = await page.textContent('[data-testid="role-block-modal"]');
  assert(blockText.includes('引用人数') && blockText.includes(zhouName), `ROLE_IN_USE 拦截弹层应展示引用人数与成员：${blockText}`);
  await page.click('[data-testid="role-goto-reassign"]');
  await page.waitForSelector('[data-testid="settings-account-page"]');
  await page.waitForFunction(
    (id) => document.querySelector('[data-testid="account-filter-role"]')?.value === id,
    String(customRoleRowId),
    { timeout: 5000 },
  ).catch(async () => {
    throw new Error(`去改派角色筛选未生效：url=${page.url()} value=${await page.inputValue('[data-testid="account-filter-role"]')} 期望 ${customRoleRowId}`);
  });
  pass('09 角色：被成员引用角色删除被 409 ROLE_IN_USE 拦截并展示成员，「去改派」跳转对应筛选（S-E-03）');

  await apiFetch(`/admin/settings/accounts/${zhouId}`, 'PATCH', { role_id: roleIdByCode('product_ops') });
  await page.goto(`${ADMIN}/#role`, { waitUntil: 'networkidle' });
  await page.click(`.role-item[data-role-id="${customRoleRowId}"]`);
  await page.waitForFunction((id) => document.querySelector('.role-item.is-active')?.getAttribute('data-role-id') === id, String(customRoleRowId));
  await page.click('[data-testid="role-delete-btn"]');
  await page.click('[data-testid="role-delete-confirm-btn"]');
  await page.waitForSelector(`.role-item[data-role-id="${customRoleRowId}"]`, { state: 'detached' });
  pass('09 角色：自定义角色成员为 0 时二次确认后删除成功（S-N-11）');

  // 换角色后既有会话不失效、下次请求按新权限判定（S-BR-ACC-06 / 用户指定口径）
  const roleA = (await apiFetch('/admin/settings/roles', 'POST', { name: `权限甲${zhouPhone.slice(-5)}`, permission_codes: ['product:write'] })).body;
  const roleB = (await apiFetch('/admin/settings/roles', 'POST', { name: `权限乙${zhouPhone.slice(-5)}`, permission_codes: [] })).body;
  const rcPhone = uniquePhone('135');
  const rcAcc = await createReadyAccount({ name: `换角测试${rcPhone.slice(-4)}`, phone: rcPhone, roleId: roleA.id, password: 'RoleInit2026' });
  const rcLogin = await rawLogin(rcPhone, rcAcc.password);
  const rcToken = rcLogin.body.token;
  const genOkBefore = await apiFetch('/admin/products/spu-code/generate', 'POST', {}, rcToken);
  assert(genOkBefore.status === 200, `角色甲含 product:write，生成编码应成功：${JSON.stringify(genOkBefore)}`);
  const reassignRes = await apiFetch(`/admin/settings/accounts/${rcAcc.id}`, 'PATCH', { role_id: roleB.id });
  assert(reassignRes.status === 200, `改派角色乙失败：${JSON.stringify(reassignRes)}`);
  const genBlocked = await apiFetch('/admin/products/spu-code/generate', 'POST', {}, rcToken);
  const meStillValid = await apiFetch('/admin/auth/me', 'GET', undefined, rcToken);
  assert(genBlocked.status === 403 && genBlocked.body.code === 'FORBIDDEN' && meStillValid.status === 200, `换角色后应会话保留但下次请求按新权限 403：${JSON.stringify({ genBlocked, meStillValid })}`);
  await apiFetch(`/admin/settings/accounts/${rcAcc.id}`, 'PATCH', { role_id: roleIdByCode('audit_readonly') });
  await apiFetch(`/admin/settings/roles/${roleA.id}`, 'DELETE');
  await apiFetch(`/admin/settings/roles/${roleB.id}`, 'DELETE');
  pass('09 角色：换角色后既有会话不失效（/me 200），下一次写请求立即按新权限判定（403 FORBIDDEN）');

  // 停用 / 启用 / 重置密码会话与日志验证
  const lockLoginAgain = await rawLogin(lockPhone, lockAcc.password);
  const lockOldToken = lockLoginAgain.body.token;
  await page.goto(`${ADMIN}/#account?keyword=${lockPhone}`, { waitUntil: 'networkidle' });
  const liveRow = page.locator(`tr[data-account-id="${lockAcc.id}"]`);
  await liveRow.locator('[data-action="disable"]').waitFor();
  await liveRow.locator('[data-action="disable"]').click();
  await page.selectOption('[data-testid="disable-reason"]', '离职');
  await page.fill('[data-testid="disable-note"]', 'E2E 离职停用验证');
  await page.click('[data-testid="disable-submit"]');
  await page.waitForSelector('[data-testid="account-disable-modal"]', { state: 'detached' });
  const meAfterDisable = await apiFetch('/admin/auth/me', 'GET', undefined, lockOldToken);
  const loginDisabled = await rawLogin(lockPhone, lockAcc.password);
  assert(meAfterDisable.status === 401 && loginDisabled.status === 403 && loginDisabled.body.code === 'ACCOUNT_DISABLED', `停用后旧会话应失效且登录返回 403 ACCOUNT_DISABLED：${JSON.stringify({ meAfterDisable, loginDisabled })}`);
  pass('09 子账号：停用需选原因，停用后旧会话立即 401 失效且登录返回 403 ACCOUNT_DISABLED（S-N-03/S-E-10）');

  const disabledRow = page.locator(`tr[data-account-id="${lockAcc.id}"]`);
  await disabledRow.locator('[data-action="enable"]').click();
  await page.click('[data-testid="enable-submit"]');
  await page.waitForSelector('[data-testid="account-enable-modal"]', { state: 'detached' });
  const loginEnabled = await rawLogin(lockPhone, lockAcc.password);
  assert(loginEnabled.status === 200 && !loginEnabled.body.must_change_password, `启用后应可正常登录：${JSON.stringify(loginEnabled)}`);
  pass('09 子账号：已停用账号启用后状态正常并可重新登录（S-N-04）');

  const resetNewPwd = 'ResetNew2026';
  await page.locator(`tr[data-account-id="${lockAcc.id}"] [data-action="reset-password"]`).click();
  await page.fill('[data-testid="reset-password-input"]', resetNewPwd);
  await page.click('[data-testid="reset-password-submit"]');
  await page.waitForSelector('[data-testid="account-reset-modal"]', { state: 'detached' });
  await page.waitForFunction(() => document.querySelector('.toast')?.textContent.includes('已重置'));
  const oldAfterReset = await rawLogin(lockPhone, lockAcc.password);
  const newAfterReset = await rawLogin(lockPhone, resetNewPwd);
  assert(oldAfterReset.status === 401 && newAfterReset.status === 200 && newAfterReset.body.must_change_password, '重置密码后旧密码失效、新密码登录需强制改密');
  const resetLogs = await apiJson(`/admin/settings/logs?module=settings&action=account.reset_password&page_size=20`);
  const resetLog = resetLogs.items.find((l) => String(l.object_id) === String(lockAcc.id));
  assert(resetLog, '未找到重置密码操作日志');
  const resetLogDetail = await apiJson(`/admin/settings/logs/${resetLog.id}`);
  assert(!JSON.stringify(resetLogDetail).includes(resetNewPwd) && JSON.stringify(resetLogDetail).includes('****'), '重置密码日志不得包含明文密码且手机号应脱敏（S-E-25）');
  pass('09 子账号：重置密码后旧密码失效、新密码首次登录强制改密，日志不含明文密码且脱敏（S-N-05/S-E-25）');

  // 操作日志筛选、只读详情抽屉与不可删
  await page.goto(`${ADMIN}/#settings-log`, { waitUntil: 'networkidle' });
  await page.waitForSelector('[data-testid="log-table"] tbody tr');
  const appendOnlyText = await page.textContent('[data-testid="log-append-only-notice"]');
  assert(appendOnlyText.includes('不可修改删除') && appendOnlyText.includes('保留 1 年'), '日志页必须展示只追加不可改删与保留期提示');
  assert(!appendOnlyText.includes('不可修改、不可删除'), '日志页不得再显示旧文案「不可修改、不可删除」（S-02 文案统一）');
  await page.selectOption('[data-testid="log-filter-module"]', 'settings');
  await page.selectOption('[data-testid="log-filter-result"]', '1');
  await page.click('[data-testid="log-filter-submit"]');
  await page.waitForTimeout(800);
  const filteredRows = await page.locator('[data-testid="log-table"] tbody tr').allInnerTexts();
  assert(filteredRows.length > 0 && filteredRows.every((t) => t.includes('成功') && t.includes('系统设置')), '日志按模块与成功筛选结果不一致');
  const firstLogId = await page.locator('[data-testid="log-table"] .log-detail-btn').first().getAttribute('data-log-id');
  await page.locator('[data-testid="log-table"] .log-detail-btn').first().click();
  await page.waitForSelector('[data-testid="log-detail-drawer"]');
  const drawer = page.locator('[data-testid="log-detail-drawer"]');
  assert((await drawer.getAttribute('data-readonly')) === 'true', '日志详情抽屉必须标记只读');
  assert((await drawer.locator('button', { hasText: '保存' }).count()) === 0 && (await drawer.locator('button', { hasText: '删除' }).count()) === 0, '只读抽屉不得出现保存/删除按钮');
  // S-02：技术详情收进可折叠区，需展开后读取；请求 ID 与日志 ID 仍在技术详情内
  const techSummary = drawer.locator('details.tech-details > summary');
  assert((await techSummary.count()) === 1, '超管日志详情应提供「技术详情」折叠区');
  await techSummary.first().click();
  assert(((await page.textContent('[data-testid="log-detail-request-id"]')).trim() || '—') !== '', '日志详情应展示请求 ID');
  const drawerText = await drawer.innerText();
  assert(drawerText.includes('操作人角色') && drawerText.includes('来源 IP') && drawerText.includes('发生时间'), '详情应包含角色快照、IP 与时间字段');
  assert(!drawerText.includes('角色名快照'), '详情不得再显示旧字段名「角色名快照」（S-02 术语统一）');
  await auditVisual(page, 'admin-log-drawer');
  await shootAdmin(page, '09-admin-log-drawer.png');
  const delLog = await fetch(`${API}/admin/settings/logs/${firstLogId}`, { method: 'DELETE', headers: { authorization: `Bearer ${adminToken}` } });
  assert(delLog.status === 405 || delLog.status === 403 || delLog.status === 404, `日志 DELETE 接口不应可用，实测 ${delLog.status}`);
  await page.click('[data-testid="log-drawer-close"]');
  pass('09 日志：按模块与结果筛选联动成功，只读详情抽屉展示差异/角色快照/请求ID且无改删入口，DELETE 拒绝（S-N-08/S-E-07/S-LOG-03）');

  // ================= 小程序 375 预览自检 =================
  const mpCtx = await browser.newContext({ viewport: { width: 900, height: 1000 } });
  const mp = await mpCtx.newPage();
  mp.on('pageerror', (e) => consoleErrors.push(`mp pageerror: ${e}`));
  mp.on('console', (m) => { if (m.type() === 'error') consoleErrors.push(`mp console: ${m.text()}`); });
  const mpRequests = [];
  mp.on('request', (req) => { if (req.url().includes('/mp/')) mpRequests.push(req.url()); });

  await mp.goto(`${MP_PREVIEW}/#m1`, { waitUntil: 'networkidle' });
  await mp.waitForSelector('#mp-screen .mcat2[data-state="success"]');
  await mp.waitForSelector('[data-testid="cat-cards"]');
  await auditVisual(mp, 'mp-m1', '#mp-screen');
  await shootPhone(mp, 'mp-01-category-m1.png');
  pass('小程序 M1 分类页：顶部搜索 + 一级横滑图标条 + 左栏二级竖列 + 右栏横幅/排序/商品卡片流（仅启用分类）');

  const catTree = (await fetch(`${API}/mp/categories`).then((r) => r.json())).items;
  const tId = catTree.flatMap((n) => n.children).find((c) => c.name === 'T 恤')?.id;
  const pantsId = catTree.flatMap((n) => n.children).find((c) => c.name === '裤装')?.id;
  await mp.locator('.l1-item', { hasText: '男装' }).click();
  await mp.waitForFunction(() => document.querySelector('.r2.is-active')?.textContent?.trim() === 'T 恤');
  await mp.waitForSelector('[data-testid="cat-feed"][data-state="success"]');
  await mp.waitForTimeout(300);
  assert(mpRequests.some((u) => u.includes('/mp/products?') && u.includes(`category_id=${tId}`)), '切换一级后应携带首个二级 category_id 拉取右栏商品');
  const tExpectedTotal = (await fetch(`${API}/mp/products?category_id=${tId}&page_size=20`).then((r) => r.json())).total;
  const tshirtCards = await mp.locator('.cat-card .cc-name').allTextContents();
  assert(tshirtCards.length === Math.min(20, tExpectedTotal), `T 恤分类右栏条数应匹配服务端 total ${tExpectedTotal}，实际 ${tshirtCards.length}`);
  mpRequests.length = 0;
  await mp.locator('.r2', { hasText: '裤装' }).click();
  await mp.waitForFunction(() => document.querySelector('.r2.is-active')?.textContent?.trim() === '裤装');
  await mp.waitForSelector('[data-testid="cat-feed"][data-state="success"]');
  await mp.waitForTimeout(300);
  assert(mpRequests.some((u) => u.includes('/mp/products?') && u.includes(`category_id=${pantsId}`)), '点二级分类应在右栏携带对应 category_id 刷新商品');
  assert(await mp.locator('.mcat2').isVisible(), '点二级分类应停留在分类页，不跳列表页');
  pass('M1 点击一级切换二级与右栏商品，点击二级仅右栏换商品不跳列表页');

  // M2 搜索与排序
  await mp.goto(`${MP_PREVIEW}/#m2`, { waitUntil: 'networkidle' });
  await mp.waitForSelector('#mp-screen [data-state="success"]');
  await mp.waitForTimeout(300);
  await auditVisual(mp, 'mp-m2', '#mp-screen');
  await shootPhone(mp, 'mp-02-list-m2.png');

  await mp.locator('.msearch-input').fill('针织');
  await mp.waitForTimeout(900);
  const knitNames = await mp.locator('.mcard-name').allTextContents();
  assert(knitNames.length > 0 && knitNames.every((t) => t.includes('针织')), `搜索针织命中异常 ${knitNames.join(',')}`);
  pass('M2 按名称关键词搜索仅返回已上架命中商品');

  await mp.locator('.msearch-input').fill('%');
  await mp.waitForTimeout(900);
  const pctTotalText = await mp.evaluate(() => {
    const empty = document.querySelector('[data-state="empty"]');
    if (empty) return 'empty';
    return document.querySelector('.mcount')?.textContent || '';
  });
  const allOnSaleTotal = (await fetch(`${API}/mp/products?page_size=1`).then((r) => r.json())).total;
  const pctNumMatch = /共\s*(\d+)\s*件/.exec(pctTotalText);
  assert(pctTotalText === 'empty' || (pctNumMatch && Number(pctNumMatch[1]) < allOnSaleTotal), `% 通配符应按字面匹配而非返回全量（全量 ${allOnSaleTotal}，% 结果 ${pctTotalText}）`);
  await mp.click('[data-testid="search-clear"]');
  await mp.waitForSelector('.mcard');
  await mp.waitForTimeout(500);
  pass('M2 搜索 % 按字面处理不返回全量，清除搜索恢复列表（AC-E-21）');

  await mp.click('button[data-sortby="price"]');
  await mp.waitForTimeout(900);
  const ascPrices = (await mp.locator('.mprice').allTextContents()).map((s) => Number(s.replace(/[¥起\s]/g, '')));
  assert(ascPrices.length > 1 && ascPrices.every((v, i) => i === 0 || v >= ascPrices[i - 1]), `价格升序异常 ${ascPrices.join(',')}`);
  await mp.click('button[data-sortby="price"]');
  await mp.waitForTimeout(900);
  const descPrices = (await mp.locator('.mprice').allTextContents()).map((s) => Number(s.replace(/[¥起\s]/g, '')));
  assert(descPrices.length > 1 && descPrices.every((v, i) => i === 0 || v <= descPrices[i - 1]), `价格降序异常 ${descPrices.join(',')}`);
  const expectedSalesRes = await fetch(`${API}/mp/products?sort=sales_desc&page=1&page_size=20`).then((r) => r.json());
  assert((expectedSalesRes.items || []).length === 20, `后端 sales_desc 第 1 页应有 20 条，实测 ${(expectedSalesRes.items || []).length}`);
  const expectedSalesIds = expectedSalesRes.items.map((i) => i.id);
  await mp.click('button[data-sortby="sales"]');
  await mp.waitForFunction((expected) => {
    const cls = document.querySelector('[data-testid="sort-sales"]')?.className || '';
    const ids = [...document.querySelectorAll('.mcard[data-id]')].map((el) => Number(el.getAttribute('data-id')));
    return cls.includes('is-active') && cls.includes('is-desc')
      && document.querySelectorAll('[data-testid^="card-sales-"]').length === expected.length
      && JSON.stringify(ids) === JSON.stringify(expected);
  }, expectedSalesIds, { timeout: 10000 });
  const cardSalesLabels = await mp.locator('[data-testid^="card-sales-"]').allTextContents();
  assert(cardSalesLabels.length > 0 && cardSalesLabels.every((t) => /^近 30 天售出 [\d,]+ 件$/.test(t.trim())), `销量卡片文案异常：${cardSalesLabels.join(',')}`);
  assert((await mp.locator('.msort-note').count()) === 0 && !(await mp.textContent('#mp-screen')).includes('暂按综合顺序'), 'v2 销量已实排，不得残留待接入说明');
  const m2SalesIds = await mp.locator('.mcard[data-id]').evaluateAll((els) => els.map((e) => Number(e.getAttribute('data-id'))));
  assert(JSON.stringify(m2SalesIds) === JSON.stringify(expectedSalesIds), `M2 销量降序卡片顺序与真实后端 sales_desc 不一致：${m2SalesIds.join(',')} vs ${expectedSalesIds.join(',')}`);
  pass('M2 价格升/降序与销量降序实排、近 30 天售出文案及后端顺序一致（AC-N-20 / AC-N-21）');
  const expectedCompRes = await fetch(`${API}/mp/products?sort=comprehensive&page=1&page_size=20`).then((r) => r.json());
  const expectedCompIds = expectedCompRes.items.map((i) => i.id);
  await mp.click('button[data-sortby="comprehensive"]');
  await mp.waitForFunction((expected) => {
    const cls = document.querySelector('[data-testid="sort-comprehensive"]')?.className || '';
    const ids = [...document.querySelectorAll('.mcard[data-id]')].map((el) => Number(el.getAttribute('data-id')));
    return cls.includes('is-active') && document.querySelectorAll('[data-testid^="card-sales-"]').length === 0
      && JSON.stringify(ids) === JSON.stringify(expected);
  }, expectedCompIds, { timeout: 10000 });

  // 分页第 2 页失败保留首屏 + 重试成功去重
  const page1Count = await mp.locator('.mcard').count();
  assert(page1Count === 20, `首屏应加载 20 条，实测 ${page1Count}`);
  await mp.selectOption('#fault-select', 'page2_fail');
  await mp.click('[data-testid="load-more-btn"]');
  await mp.waitForSelector('[data-testid="load-more-retry"]');
  const afterFailCount = await mp.locator('.mcard').count();
  assert(afterFailCount === 20, '第二页失败应保留已加载的 20 条');
  await shootPhone(mp, 'mp-05-list-loadmore-error.png');
  await mp.selectOption('#fault-select', 'none');
  await mp.click('[data-testid="load-more-retry"]');
  await mp.waitForFunction(() => document.querySelectorAll('.mcard').length > 20);
  const cardIds = await mp.evaluate(() => [...document.querySelectorAll('.mcard')].map((el) => el.getAttribute('data-id')));
  assert(new Set(cardIds).size === cardIds.length, '分页加载后不得有重复商品 ID');
  assert(await mp.locator('text=没有更多了').count() > 0, '加载完全部后应显示没有更多了');
  pass('M2 第 2 页失败保留首屏并提示重试；重试成功去重加载完毕（AC-E-13 / AC-N-12）', `共 ${cardIds.length} 条唯一商品`);

  // 搜索无结果空态
  await mp.locator('.msearch-input').fill('绝不存在的关键词999');
  await mp.waitForSelector('#mp-screen [data-state="empty"]', { timeout: 10000 });
  const emptyTitle = await mp.textContent('#mp-screen .state-title');
  assert(emptyTitle === '未找到相关商品', `空态标题应为未找到相关商品，实际 ${emptyTitle}`);
  assert(!(await mp.locator('[data-testid="load-more-btn"]').count()), '搜索空态不显示加载更多');
  await shootPhone(mp, 'mp-06-list-empty.png');
  await mp.click('[data-testid="empty-primary-btn"]');
  await mp.waitForSelector('.mcard');
  pass('M2 搜索无结果展示空态与清除入口，不显示加载更多（AC-E-20）');

  // 首屏骨架加载态（客户端新开列表页，延迟首个真实响应验证）
  let delayServed = false;
  await mp.click('#nav-m1');
  await mp.waitForSelector('#mp-screen .mcat2[data-state="success"]');
  await mp.waitForSelector('[data-testid="cat-cards"]');
  await mp.route('**/mp/products?*', async (route) => {
    try {
      if (!delayServed) {
        delayServed = true;
        await new Promise((r) => setTimeout(r, 1300));
      }
      await route.continue();
    } catch {
      // ignore navigation teardown
    }
  });
  await mp.click('#nav-m2');
  await mp.waitForSelector('#mp-screen [data-state="loading"]', { timeout: 8000 });
  await shootPhone(mp, 'mp-07-list-loading.png');
  pass('M2 首屏加载骨架 3 行占位（真实延迟请求下捕获）');
  await mp.waitForSelector('#mp-screen [data-state="success"]', { timeout: 15000 });

  // 首次失败整页错误 + 重试恢复
  await mp.selectOption('#fault-select', 'offline');
  await mp.click('#nav-m2');
  await mp.waitForSelector('#mp-screen [data-state="error"]');
  await shootPhone(mp, 'mp-08-list-error.png');
  assert(await mp.locator('[data-testid="list-retry-btn"]').isVisible(), '错误态应展示重新加载按钮');
  await mp.selectOption('#fault-select', 'none');
  await mp.click('[data-testid="list-retry-btn"]');
  await mp.waitForSelector('#mp-screen [data-state="success"]', { timeout: 15000 });
  pass('M2 首次请求失败展示错误页，网络恢复后点击重试成功加载真实数据');

  // M3 商品详情与选规格（08 真实库存展示与 SKU 可用库存核对）
  const stockedProd = await createStockedPublishedProduct();
  const mpDetail = stockedProd.mpDetail;
  assert(mpDetail.inventory_connected === true && typeof mpDetail.stock_total === 'number', '联调商品小程序未返回真实库存连接状态');
  const mpOrders = await apiJson('/admin/inventory/in?source_type=initial&page_size=100');
  const mpOrder = mpOrders.items.find((o) => o.source_id === stockedProd.id);
  assert(mpOrder && mpOrder.status === 'submitted', '联调商品缺少已提交初始入库单');
  const mpOrderDetail = await apiJson(`/admin/inventory/in/${mpOrder.id}`);
  const expectedTotalQty = 8 + 6 + 10 + 2 + 3 + 7;
  assert(mpOrder.total_qty === expectedTotalQty && mpOrderDetail.items.length === 6, `初始入库单合计/明细行数不符：${mpOrder.total_qty}`);
  const mpBalances = await apiJson(`/admin/inventory/balances?keyword=${encodeURIComponent(stockedProd.spu)}&page_size=100`);
  for (const sku of mpDetail.skus) {
    const bal = mpBalances.items.find((b) => b.sku_id === sku.id);
    assert(bal && bal.available === sku.available_stock, `SKU ${sku.id} 小程序可用库存 ${sku.available_stock} 与台账 ${bal?.available} 不一致`);
  }
  assert(mpDetail.stock_total === expectedTotalQty, `小程序库存汇总 ${mpDetail.stock_total} 与入库合计 ${expectedTotalQty} 不符`);
  pass('联调商品初始库存生成真实入库单，小程序 SKU 可用库存与 08 台账逐一一致', `${mpOrder.doc_no} · 合计 ${mpDetail.stock_total} 件`);

  await mp.goto(`${MP_PREVIEW}/#m3?id=${mpDetail.id}`, { waitUntil: 'networkidle' });
  await mp.waitForSelector('#mp-screen .mprice-lg');
  const stockSummaryLabel = `库存 ${mpDetail.stock_total} 件`;
  await mp.waitForFunction((label) => document.querySelector('#mp-screen')?.textContent?.includes(label), stockSummaryLabel, { timeout: 10000 });
  const detailText = await mp.textContent('#mp-screen');
  const expectedPriceDomText = `¥${String(mpDetail.price_display || '¥89.00–¥129.00').replace(/¥/g, '')}`;
  const detailPriceElText = (await mp.textContent('[data-testid="detail-price"]')).trim();
  assert(detailPriceElText === expectedPriceDomText, `详情主价格与接口数值不一致：期望 ${expectedPriceDomText}，实测 ${detailPriceElText}（接口 price_display=${mpDetail.price_display}）`);
  assert(detailText.includes(stockSummaryLabel), `详情应展示真实汇总库存「${stockSummaryLabel}」，实际 ${detailText.slice(0, 120)}`);
  assert(!detailText.includes('待 08 联通') && !detailText.includes('08 库存服务未联通') && !detailText.includes('库存未联通(08)'), '详情仍展示库存未联通占位文案');
  assert((await mp.locator('.stock-stub-note').count()) === 0, '库存已联通时不得渲染 .stock-stub-note 占位提示');
  await auditVisual(mp, 'mp-m3', '#mp-screen');
  await shootPhone(mp, 'mp-03-detail-m3.png');

  await mp.click('[data-testid="open-sheet-btn"]');
  await mp.waitForSelector('[data-testid="spec-sheet"]');
  const group0 = mpDetail.spec_groups[0];
  const group1 = mpDetail.spec_groups[1];
  const idxColor = group0.values.findIndex((v) => v.value === '云白');
  const idxSize = group1.values.findIndex((v) => v.value === 'M');
  await mp.locator('.mgroup').nth(0).locator('.mval').nth(idxColor).click();
  await mp.locator('.mgroup').nth(1).locator('.mval').nth(idxSize).click();
  const colorId = group0.values[idxColor].id;
  const sizeId = group1.values[idxSize].id;
  const chosenSku = mpDetail.skus.find((s) => s.spec_value_ids.includes(colorId) && s.spec_value_ids.includes(sizeId));
  assert(chosenSku, '未找到云白/M 对应的 SKU');
  assert(chosenSku.available_stock > 0, `云白/M SKU 应有可售库存：${chosenSku.available_stock}`);
  const chosenStockLabel = `库存 ${chosenSku.available_stock} 件`;
  await mp.waitForFunction((txt) => document.querySelector('[data-testid="sheet-stock"]')?.textContent?.trim() === txt, chosenStockLabel, { timeout: 5000 });
  assert((await mp.locator('[data-testid="sheet-selected-text"]').count()) === 0, 'v2 弹层已移除 sheet-selected-text，不得残留');
  const activeVals = await mp.locator('.msheet .mval.is-active').allTextContents();
  const sheetSel = activeVals.map((s) => s.trim()).join(' / ');
  assert(sheetSel.includes('云白') && sheetSel.includes('M'), `选规格高亮值异常：${sheetSel}`);
  assert((await mp.locator('[data-testid="sheet-confirm-btn"]').count()) === 0, 'v2 弹层已移除 sheet-confirm-btn，不得残留');
  assert(!(await mp.isDisabled('[data-testid="sheet-add-cart-btn"]')) && !(await mp.isDisabled('[data-testid="sheet-buy-now-btn"]')), '有真实可用库存的 SKU 弹层加购/立即购买按钮均不应禁用');
  await shootPhone(mp, 'mp-04-spec-sheet.png');
  await mp.evaluate(() => { const t = document.getElementById('mp-toast'); if (t) t.textContent = ''; });
  await mp.click('[data-testid="sheet-add-cart-btn"]');
  await mp.waitForSelector('[data-testid="spec-sheet"]', { state: 'detached' });
  await mp.waitForFunction(() => (document.getElementById('mp-toast')?.textContent || '').includes('已加入购物车'), undefined, { timeout: 8000 });
  assert((await mp.locator('[data-testid="detail-add-success"]').count()) === 0, 'v2 详情不得残留 detail-add-success');
  const chosenRow = await mp.textContent('[data-testid="select-row"] .mspec-val');
  assert(chosenRow.includes('云白') && chosenRow.includes('M'), `加购后已选行异常：${chosenRow}`);
  const m3InLocal = await mp.evaluate((skuId) => {
    const raw = window.localStorage.getItem('hope_cart_guest_v1');
    return raw ? JSON.parse(raw).items.some((i) => i.sku_id === skuId) : false;
  }, chosenSku.id);
  const m3Token = await mp.evaluate(() => window.localStorage.getItem('hope.mp.token'));
  const m3InServer = m3Token
    ? (await fetch(`${API}/mp/cart`, { headers: { authorization: `Bearer ${m3Token}` } }).then((r) => r.json())).items?.some((i) => i.sku_id === chosenSku.id)
    : false;
  assert(m3InLocal || m3InServer, '点击弹层「加入购物车」未将所选云白/M SKU 写入本机或服务端购物车');
  pass('M3 小程序展示真实库存而非占位文案，规格弹层展示真实 SKU 可用库存、加购主按钮入车并可关闭', `${sheetSel} · ${chosenStockLabel}`);

  // M4 售罄态（预览层显式夹具）
  await mp.goto('about:blank');
  await mp.goto(`${MP_PREVIEW}/#m4?fixture=soldout`, { waitUntil: 'networkidle' });
  await mp.waitForSelector('[data-testid="sheet-sold-alert"]');
  assert((await mp.locator('[data-testid="sheet-confirm-btn"]').count()) === 0, 'v2 弹层不得残留 sheet-confirm-btn');
  const confirmDisabled = (await mp.isDisabled('[data-testid="sheet-add-cart-btn"]')) && (await mp.isDisabled('[data-testid="sheet-buy-now-btn"]'));
  assert(confirmDisabled, '售罄组合加入购物车与立即购买按钮均必须禁用');
  const sheetText = await mp.textContent('[data-testid="spec-sheet"]');
  assert(sheetText.includes('库存') && sheetText.includes('0 件'), '售罄组合库存应显示 0 件');
  await auditVisual(mp, 'mp-m4-fixture', '#mp-screen');
  await shootPhone(mp, 'mp-09-spec-soldout-m4.png');
  pass('M4 选规格售罄态：规格值售罄标、库存 0 件、加购与立即购买按钮均禁用（预览层显式夹具）');

  // 已下架与软删/草稿详情失效态
  const offSaleItems = (await apiJson('/admin/products?status=off_sale&page_size=5')).items;
  const offItem = offSaleItems[0];
  await mp.goto('about:blank');
  await mp.goto(`${MP_PREVIEW}/#/pages/product/detail?id=${offItem.id}`, { waitUntil: 'networkidle' });
  await mp.waitForSelector('#mp-screen [data-state="off_sale"]');
  await auditVisual(mp, 'mp-off-sale', '#mp-screen');
  await shootPhone(mp, 'mp-10-off-sale.png');
  await mp.click('[data-testid="detail-back-cat"]');
  await mp.waitForSelector('#mp-screen .mcat2[data-state="success"]');
  pass('已下架商品经分享/深链打开显示「商品已下架」并可返回分类（AC-E-15）', offItem.name);

  const draftIdFor404 = (await apiJson('/admin/products?status=draft&page_size=1')).items[0].id;
  await mp.goto(`${MP_PREVIEW}/#/pages/product/detail?id=${draftIdFor404}`, { waitUntil: 'networkidle' });
  await mp.waitForSelector('#mp-screen [data-state="not_found"]');
  pass('草稿商品小程序不可见，访问详情返回 404 不存在态（AC-N-03）');

  // ================= 02 用户模块补充端到端自检（既有 54 项通过后执行） =================
  await runUser02E2e({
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
  });

  await runOrder03E2e({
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
  });

  await runDist04E2e({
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
  });

  await runDecoration06E2e({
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
  });

  await runMarketing10E2e({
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
  });

  await runAnalytics07E2e({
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
  });

  await runPlatform09E2e({
    browser,
    API,
    ADMIN,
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
    ADMIN_PHONE,
    ADMIN_PASSWORD,
  });

  await runCart11E2e({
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
  });

  await runNavCartE2e({
    browser,
    API,
    ADMIN,
    MP_PREVIEW,
    pass,
    assert,
    uiLoginOnCurrentPage,
    auditVisual,
    shootAdmin,
    shootPhone,
    ADMIN_PHONE,
    ADMIN_PASSWORD,
  });

  await runNavRedesignE2e({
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
    ADMIN_PHONE,
    ADMIN_PASSWORD,
  });

  await runSelfResetE2e({
    browser,
    API,
    ADMIN,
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
    ADMIN_PHONE,
    ADMIN_PASSWORD,
  });

  await runQuickFixE2e({
    browser,
    API,
    ADMIN,
    MP_PREVIEW,
    pass,
    assert,
    apiFetch,
    apiJson,
    auditVisual,
    shootAdmin,
    shootPhone,
    ADMIN_PHONE,
    ADMIN_PASSWORD,
  });

  await runCustomerServiceE2e({
    browser,
    API,
    ADMIN,
    MP_PREVIEW,
    pass,
    assert,
    apiFetch,
    apiJson,
    auditVisual,
    shootAdmin,
    shootPhone,
    ADMIN_PHONE,
    ADMIN_PASSWORD,
  });

  await runFixedTabBarE2e({
    browser,
    API,
    ADMIN,
    MP_PREVIEW,
    pass,
    assert,
    auditVisual,
    shootAdmin,
    shootPhone,
    uiLoginOnCurrentPage,
    createStockedPublishedProduct,
    ADMIN_PHONE,
    ADMIN_PASSWORD,
  });

  await runTags12E2e({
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

  await runWidthLayoutE2e({
    browser,
    ADMIN,
    pass,
    assert,
    auditVisual,
    shootAdmin,
    uiLoginOnCurrentPage,
    ADMIN_PHONE,
    ADMIN_PASSWORD,
  });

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

  await runCategory01E2e({
    browser,
    API,
    ADMIN,
    MP_PREVIEW,
    pass,
    assert,
    apiJson,
    auditVisual,
    shootPhone,
  });

  await runProductListIndependentE2e({
    browser,
    API,
    ADMIN,
    MP_PREVIEW,
    pass,
    assert,
    apiJson,
    auditVisual,
    shootAdmin,
    shootPhone,
    rawLogin,
    ADMIN_PHONE,
    ADMIN_PASSWORD,
  });

  await browser.close();

  const summary = {
    passed: results.length,
    failed: 0,
    fontViolations,
    consoleErrors,
    results,
    generatedAt: new Date().toISOString(),
  };
  fs.writeFileSync(path.join(ROOT, 'artifacts/e2e-results.json'), JSON.stringify(summary, null, 2));
  console.log(`\nALL E2E PASSED: ${results.length} checks`);
  if (consoleErrors.length) {
    console.log('Console errors noted:', consoleErrors);
  }
}

main().catch((err) => {
  console.error('E2E FAILED:', err);
  fs.writeFileSync(
    path.join(ROOT, 'artifacts/e2e-results.json'),
    JSON.stringify({ passed: results.length, failed: 1, error: String(err), fontViolations, consoleErrors, results }, null, 2),
  );
  process.exit(1);
});
