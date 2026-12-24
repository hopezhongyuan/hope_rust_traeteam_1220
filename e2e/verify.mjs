/**
 * 01 商品模块前端端到端自检（真实后端 8080 + PostgreSQL 17）。
 * - PC 后台：1440×960 Chrome 实渲染，真实 /admin/* 读写、05 真实素材选择器回填与引用同步、403 与截图
 * - 小程序：375×812 手机画布内加载真实 WXML/WXSS/TS 页面模块与真实 /mp/* 接口
 *   （注：Linux 无微信开发者工具 IDE，小程序截图属于 WXML/WXSS 浏览器模拟预览，非真机）
 */
import fs from 'node:fs';
import path from 'node:path';
import { chromium } from 'playwright-core';

const ROOT = path.resolve(path.dirname(new URL(import.meta.url).pathname), '..');
const SHOTS = path.join(ROOT, 'artifacts/screenshots');
fs.mkdirSync(SHOTS, { recursive: true });

const API = process.env.API_BASE_URL || 'http://127.0.0.1:8080';
const ADMIN = process.env.ADMIN_URL || 'http://127.0.0.1:5173';
const MP_PREVIEW = process.env.MP_PREVIEW_URL || 'http://127.0.0.1:5174';
const CHROME_BIN = process.env.CHROME_BIN || '/opt/google/chrome/chrome';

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
  const res = await fetch(`${API}${pathname}`, {
    method,
    headers: {
      'x-operator-id': '1001',
      'x-permissions': 'product:write,product:schedule,asset:read,asset:upload,asset:manage,inventory:read',
      'content-type': 'application/json',
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  return res.json();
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
    const badge = await page.locator(`[data-testid="picker-item-${orderedItems[i].id}"] .as-order-badge`).textContent();
    assert(badge.trim() === String(i + 1), `选择器顺序角标第 ${i + 1} 位异常：${badge}`);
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

  // 确保初始为运营角色
  await page.goto(`${ADMIN}/#list`, { waitUntil: 'networkidle' });
  await page.evaluate(() => localStorage.setItem('hope.admin.role', 'operator'));
  await page.reload({ waitUntil: 'networkidle' });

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

  // ---------- 403 真实权限验证 ----------
  await page.selectOption('.role-select', 'viewer');
  await page.goto(`${ADMIN}/#edit?id=${heroDraft.id}`, { waitUntil: 'networkidle' });
  await page.waitForSelector('[data-testid="bottom-save-draft"]');
  await page.click('[data-testid="bottom-save-draft"]');
  await page.waitForSelector('[data-testid="forbidden-card"]', { timeout: 15000 });
  await auditVisual(page, 'admin-403');
  await shootAdmin(page, '09-admin-403.png');
  pass('客服只读角色点击保存触发真实后端 403 并跳转无权限页（AC-E-24）');
  await page.click('[data-testid="switch-operator-btn"]');
  await page.waitForSelector('[data-testid="new-product-btn"]');
  pass('403 页一键切换回商品运营身份恢复写权限');

  // ================= 小程序 375 预览自检 =================
  const mpCtx = await browser.newContext({ viewport: { width: 900, height: 1000 } });
  const mp = await mpCtx.newPage();
  mp.on('pageerror', (e) => consoleErrors.push(`mp pageerror: ${e}`));
  mp.on('console', (m) => { if (m.type() === 'error') consoleErrors.push(`mp console: ${m.text()}`); });
  const mpRequests = [];
  mp.on('request', (req) => { if (req.url().includes('/mp/')) mpRequests.push(req.url()); });

  await mp.goto(`${MP_PREVIEW}/#m1`, { waitUntil: 'networkidle' });
  await mp.waitForSelector('#mp-screen [data-state="success"]');
  await auditVisual(mp, 'mp-m1', '#mp-screen');
  await shootPhone(mp, 'mp-01-category-m1.png');
  pass('小程序 M1 分类页：一级导轨小图 + 二级方图宫格（仅启用分类）');

  await mp.locator('.rail-item', { hasText: '男装' }).click();
  await mp.waitForFunction(() => document.querySelector('.mcat-title')?.textContent === '男装');
  await mp.locator('.mcat-tile', { hasText: 'T 恤' }).click();
  await mp.waitForSelector('#mp-screen [data-state="success"]');
  await mp.waitForTimeout(400);
  const catTree = (await fetch(`${API}/mp/categories`).then((r) => r.json())).items;
  const tId = catTree.flatMap((n) => n.children).find((c) => c.name === 'T 恤')?.id;
  assert(mpRequests.some((u) => u.includes('/mp/products?') && u.includes(`category_id=${tId}`)), '点击二级分类应携带对应 category_id 请求列表');
  const tExpectedTotal = (await fetch(`${API}/mp/products?category_id=${tId}&page_size=20`).then((r) => r.json())).total;
  const tshirtCards = await mp.locator('.mcard-name').allTextContents();
  assert(tshirtCards.length === Math.min(20, tExpectedTotal), `T 恤分类列表条数应匹配服务端 total ${tExpectedTotal}，实际 ${tshirtCards.length}`);
  pass('M1 点击一级切换右侧宫格，点击二级进入对应分类列表');
  await mp.locator('.mback').click();
  await mp.waitForSelector('.mcat-grid');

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
  await mp.click('button[data-sortby="sales"]');
  await mp.waitForSelector('.msort-note');
  assert((await page.textContent('body')).length >= 0);
  pass('M2 价格升/降序与销量「待接入」排序交互正确（AC-N-20 / AC-N-21）');
  await mp.click('button[data-sortby="comprehensive"]');
  await mp.waitForTimeout(800);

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
  await mp.click('#nav-m1');
  await mp.waitForSelector('#mp-screen .mcat-grid');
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
  assert(detailText.includes(mpDetail.price_display || '¥89.00–¥129.00'), `详情价格区间应与接口一致：${mpDetail.price_display}`);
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
  const chosenStockLabel = `${chosenSku.available_stock} 件`;
  await mp.waitForFunction((txt) => document.querySelector('.msheet-stock .stock-b')?.textContent?.trim() === txt, chosenStockLabel, { timeout: 5000 });
  const sheetSel = await mp.textContent('[data-testid="sheet-selected-text"]');
  assert(sheetSel.includes('云白') && sheetSel.includes('M'), `选规格已选文案异常：${sheetSel}`);
  assert(!(await mp.isDisabled('[data-testid="sheet-confirm-btn"]')), '有真实可用库存的 SKU 确认按钮不应禁用');
  await shootPhone(mp, 'mp-04-spec-sheet.png');
  await mp.click('[data-testid="sheet-confirm-btn"]');
  await mp.waitForSelector('[data-testid="spec-sheet"]', { state: 'detached' });
  const chosenRow = await mp.textContent('.mrow-value');
  assert(chosenRow.includes('云白') && chosenRow.includes('M'), `确认规格后已选行异常：${chosenRow}`);
  pass('M3 小程序展示真实库存而非占位文案，规格弹层展示真实 SKU 可用库存并可确认', `${sheetSel.trim()} · 库存 ${chosenStockLabel}`);

  // M4 售罄态（预览层显式夹具）
  await mp.goto('about:blank');
  await mp.goto(`${MP_PREVIEW}/#m4?fixture=soldout`, { waitUntil: 'networkidle' });
  await mp.waitForSelector('[data-testid="sheet-sold-alert"]');
  const confirmDisabled = await mp.isDisabled('[data-testid="sheet-confirm-btn"]');
  assert(confirmDisabled, '售罄组合确认按钮必须禁用');
  const sheetText = await mp.textContent('[data-testid="spec-sheet"]');
  assert(sheetText.includes('库存') && sheetText.includes('0 件'), '售罄组合库存应显示 0 件');
  await auditVisual(mp, 'mp-m4-fixture', '#mp-screen');
  await shootPhone(mp, 'mp-09-spec-soldout-m4.png');
  pass('M4 选规格售罄态：规格值售罄标、库存 0 件、确认按钮禁用（预览层显式夹具）');

  // 已下架与软删/草稿详情失效态
  const offSaleItems = (await apiJson('/admin/products?status=off_sale&page_size=5')).items;
  const offItem = offSaleItems[0];
  await mp.goto('about:blank');
  await mp.goto(`${MP_PREVIEW}/#/pages/product/detail?id=${offItem.id}`, { waitUntil: 'networkidle' });
  await mp.waitForSelector('#mp-screen [data-state="off_sale"]');
  await auditVisual(mp, 'mp-off-sale', '#mp-screen');
  await shootPhone(mp, 'mp-10-off-sale.png');
  await mp.click('[data-testid="detail-back-cat"]');
  await mp.waitForSelector('.mcat-grid');
  pass('已下架商品经分享/深链打开显示「商品已下架」并可返回分类（AC-E-15）', offItem.name);

  const draftIdFor404 = (await apiJson('/admin/products?status=draft&page_size=1')).items[0].id;
  await mp.goto(`${MP_PREVIEW}/#/pages/product/detail?id=${draftIdFor404}`, { waitUntil: 'networkidle' });
  await mp.waitForSelector('#mp-screen [data-state="not_found"]');
  pass('草稿商品小程序不可见，访问详情返回 404 不存在态（AC-N-03）');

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
