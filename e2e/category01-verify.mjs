/**
 * 01 分类页重做 e2e（M1 设计稿，真实 shop-api + 真实 PostgreSQL + 小程序 375 浏览器预览壳）。
 * 覆盖：默认态、切一级、二级滚动与排序、空态、骨架、一级横滑、搜索跳列表带 keyword、底栏分类高亮且固定。
 * 说明：本套件运行在 375×812 浏览器预览壳内（非微信开发者工具、非真机）；
 *       一级横滑/二级滚动所需溢出的临时分类通过真实 /admin/categories 创建，结束后清理。
 */
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

export async function runCategory01E2e(ctx) {
  const { browser, API, ADMIN, MP_PREVIEW, pass, assert, apiJson, auditVisual, shootPhone } = ctx;

  const ts = `${Date.now().toString(36)}${Math.floor(Math.random() * 900 + 100)}`;
  const seedPng = path.join(ROOT, 'admin-web/public/seed/cat-dress.png');
  const seedImage = {
    url: `${ADMIN}/seed/cat-dress.png`,
    width: 800,
    height: 800,
    size_bytes: fs.statSync(seedPng).size,
    mime: 'image/png',
  };

  const createdIds = [];
  async function createCategory(payload) {
    const res = await apiJson('/admin/categories', 'POST', payload);
    assert(res && res.id, `创建分类失败：${JSON.stringify(res)}`);
    createdIds.push(res.id);
    return res;
  }


  async function cleanupFixtures() {
    for (const id of [...createdIds].reverse()) {
      try {
        await apiJson(`/admin/categories/${id}`, 'DELETE');
      } catch (e) {
        console.warn(`[category01] 清理临时分类 ${id} 失败：${e instanceof Error ? e.message : e}`);
      }
    }
    createdIds.length = 0;
  }

  async function createFixtures() {
    // 仅横滑/左栏滚动用例需要溢出：16 个二级 + 额外 4 个一级，全部走真实 /admin/categories
    const rollL1 = await createCategory({
      parent_id: null,
      name: `滚动${ts.slice(-3)}`,
      sort_no: 900,
      status: 1,
      image: seedImage,
    });
    const rollL2Names = [];
    for (let i = 0; i < 16; i += 1) {
      const name = `二级${String(i + 1).padStart(2, '0')}${ts.slice(-1)}`;
      rollL2Names.push(name);
      await createCategory({
        parent_id: rollL1.id,
        name,
        sort_no: i + 1,
        status: 1,
        image: seedImage,
      });
    }
    const slideL1Names = [];
    for (let i = 1; i <= 4; i += 1) {
      const name = `横滑${i}${ts.slice(-2)}`;
      slideL1Names.push(name);
      await createCategory({
        parent_id: null,
        name,
        sort_no: 910 + i,
        status: 1,
        image: seedImage,
      });
    }
    return { rollL1, rollL2Names, slideL1Names };
  }

  const mpCtx = await browser.newContext({ viewport: { width: 900, height: 1050 } });
  const mp = await mpCtx.newPage();
  const pageErrors = [];
  const productsRequests = [];
  mp.on('pageerror', (e) => pageErrors.push(String(e)));
  mp.on('request', (req) => {
    if (req.url().includes('/mp/products?')) productsRequests.push(req.url());
  });

  async function openFresh(hash = '#m1', waitUntil = 'networkidle') {
    await mp.goto('about:blank');
    await mp.goto(`${MP_PREVIEW}/${hash}`, { waitUntil });
  }

  async function waitCategoryReady() {
    await mp.waitForSelector('#mp-screen .mcat2[data-state="success"]', { timeout: 15000 });
    await mp.waitForSelector('[data-testid="cat-cards"], [data-testid="cat-empty"]', { timeout: 15000 });
  }

  async function waitActiveL2(name) {
    await mp.waitForFunction(
      (n) => document.querySelector('.r2.is-active')?.textContent?.trim() === n,
      name,
      { timeout: 10000 },
    );
  }

  async function waitActiveL1(name) {
    await mp.waitForFunction(
      (n) => document.querySelector('.l1-item.is-active .l1-name')?.textContent?.trim() === n,
      name,
      { timeout: 10000 },
    );
  }

  async function cardNames() {
    return mp.locator('.cat-card .cc-name').allInnerTexts().then((arr) => arr.map((t) => t.trim()));
  }

  function priceNumbers(prices) {
    return prices.map((t) => Number(String(t).replace(/[^0-9.]/g, '')));
  }

  async function mpProducts(query) {
    const res = await fetch(`${API}/mp/products?${new URLSearchParams(query).toString()}`);
    assert(res.status === 200, `/mp/products 查询失败：${res.status}`);
    return res.json();
  }

  // 预取真实分类树与商品数据作为断言基准
  const tree = (await fetch(`${API}/mp/categories`).then((r) => r.json())).items || [];
  const findL1 = (name) => tree.find((n) => n.name === name);
  const findL2 = (l1Name, l2Name) => findL1(l1Name)?.children.find((c) => c.name === l2Name);
  const women = findL1('女装');
  const men = findL1('男装');
  const dress = findL2('女装', '连衣裙');
  const knit = findL2('女装', '针织衫');
  const skirt = findL2('女装', '半身裙');
  const tee = findL2('男装', 'T 恤');
  const pants = findL2('男装', '裤装');
  assert(women && men && dress && knit && skirt && tee && pants, 'seed-demo 分类基准缺失');
  const skirtApi = await mpProducts({ category_id: skirt.id, page: 1, page_size: 20 });
  assert(skirtApi.total === 0, `半身裙子分类应为空态基准，实际 total=${skirtApi.total}`);

  try {
    let rollL1;
    let rollL2Names = [];
    let slideL1Names = [];

    // ============ 1. 默认态 ============
    await openFresh('#m1');
    await waitCategoryReady();
    await mp.waitForFunction(() => document.querySelector('.r2.is-active')?.textContent?.trim() === '连衣裙');
    const dressApi = await mpProducts({ category_id: dress.id, sort: 'comprehensive', page: 1, page_size: 20 });
    const defaultInfo = await mp.evaluate(() => ({
      l1Active: document.querySelector('.l1-item.is-active .l1-name')?.textContent?.trim(),
      l2Active: document.querySelector('.r2.is-active')?.textContent?.trim(),
      l2Weight: getComputedStyle(document.querySelector('.r2.is-active')).fontWeight,
      banner: document.querySelector('[data-testid="cat-banner"] .bn-t')?.textContent?.trim(),
      sortActive: document.querySelector('.cat-sort .sort-btn.on')?.textContent?.trim(),
      meta: document.querySelector('.cat-meta')?.textContent?.replace(/\s+/g, ' ').trim(),
      placeholder: document.querySelector('[data-testid="cat-search-input"]')?.getAttribute('placeholder'),
      l2List: [...document.querySelectorAll('.r2')].map((el) => el.textContent.trim()),
      feedState: document.querySelector('[data-testid="cat-feed"]')?.getAttribute('data-state'),
      hash: location.hash,
      feedScrollable: (() => {
        const f = document.querySelector('[data-testid="cat-feed"]');
        return f.scrollHeight > f.clientHeight;
      })(),
    }));
    assert(defaultInfo.l1Active === '女装', `默认一级应为女装，实际 ${defaultInfo.l1Active}`);
    assert(defaultInfo.l2Active === '连衣裙', `默认二级应为连衣裙，实际 ${defaultInfo.l2Active}`);
    assert(Number(defaultInfo.l2Weight) >= 600, `选中二级应加粗高亮，实际 font-weight=${defaultInfo.l2Weight}`);
    assert(defaultInfo.banner === '连衣裙', `右栏横幅标题应为当前二级，实际 ${defaultInfo.banner}`);
    assert(defaultInfo.sortActive?.includes('综合'), `默认排序应为综合，实际 ${defaultInfo.sortActive}`);
    assert(defaultInfo.placeholder === '搜索商品名称', `搜索框占位异常：${defaultInfo.placeholder}`);
    assert(defaultInfo.l2List.join(',') === '连衣裙,针织衫,外套,半身裙,衬衫', `左栏二级列表异常：${defaultInfo.l2List.join(',')}`);
    assert(defaultInfo.feedState === 'success' && defaultInfo.feedScrollable, `右栏应可滚动成功态，实际 ${defaultInfo.feedState}/${defaultInfo.feedScrollable}`);
    assert(defaultInfo.meta.includes(`共 ${dressApi.total} 件在售`), `右栏统计应为共 ${dressApi.total} 件在售，实际 ${defaultInfo.meta}`);
    const defaultNames = await cardNames();
    const expectedDressNames = dressApi.items.slice(0, 20).map((i) => i.name);
    assert(JSON.stringify(defaultNames) === JSON.stringify(expectedDressNames), `默认右栏商品应与接口 category_id=${dress.id} 一致`);
    assert(productsRequests.some((u) => u.includes(`category_id=${dress.id}`) && u.includes('sort=comprehensive')), '默认应携带二级 category_id 与综合排序拉取商品');
    await auditVisual(mp, 'mp-cat-default', '#mp-screen');
    await shootPhone(mp, 'mp-11-category-default.png');

    // 点商品进详情；返回后保留一级/二级与商品流，不重新拉取
    const firstCardId = dressApi.items[0].id;
    productsRequests.length = 0;
    await mp.locator('[data-testid="cat-card-' + firstCardId + '"]').click();
    await mp.waitForSelector('#mp-screen .mprice-lg', { timeout: 15000 });
    assert((await mp.evaluate(() => location.hash)).includes(`/pages/product/detail?id=${firstCardId}`), '点商品卡片应进入对应详情页');
    await mp.locator('#mp-screen .mfloat-nav .mfbtn').first().click();
    await waitCategoryReady();
    await mp.waitForTimeout(300);
    assert((await mp.evaluate(() => document.querySelector('.r2.is-active')?.textContent?.trim())) === '连衣裙', '详情返回后应保留选中二级');
    assert(productsRequests.length === 0, `详情返回不应重载商品流，实际新增请求 ${productsRequests.length} 次`);
    pass('分类页默认态：女装/连衣裙、选中二级加粗、右栏横幅+排序+商品流、点商品进详情并返回保留状态', `连衣裙 ${dressApi.total} 件`);

    // ============ 2. 切一级 ============
    await openFresh('#m1');
    await waitCategoryReady();
    productsRequests.length = 0;
    await mp.locator('.l1-item', { hasText: '男装' }).click();
    await waitActiveL1('男装');
    await waitActiveL2('T 恤');
    await mp.waitForSelector('[data-testid="cat-feed"][data-state="success"]');
    const teeApi = await mpProducts({ category_id: tee.id, sort: 'comprehensive', page: 1, page_size: 20 });
    await mp.waitForFunction(
      (expected) => JSON.stringify([...document.querySelectorAll('.cat-card .cc-name')].map((el) => el.textContent.trim())) === JSON.stringify(expected),
      teeApi.items.slice(0, 20).map((i) => i.name),
      { timeout: 10000 },
    );
    const switchInfo = await mp.evaluate(() => ({
      l1Active: document.querySelector('.l1-item.is-active .l1-name')?.textContent?.trim(),
      l2List: [...document.querySelectorAll('.r2')].map((el) => el.textContent.trim()),
      l2Active: document.querySelector('.r2.is-active')?.textContent?.trim(),
      banner: document.querySelector('[data-testid="cat-banner"] .bn-t')?.textContent?.trim(),
      hash: location.hash,
    }));
    assert(switchInfo.l1Active === '男装' && switchInfo.l2Active === 'T 恤', `切一级后应定位男装/T 恤：${JSON.stringify(switchInfo)}`);
    assert(switchInfo.l2List.join(',') === 'T 恤,裤装', `男装二级列表异常：${switchInfo.l2List.join(',')}`);
    assert(switchInfo.banner === 'T 恤', `切一级后横幅应同步为 T 恤，实际 ${switchInfo.banner}`);
    assert(!switchInfo.hash.includes('/pages/product/list'), `切一级不应跳列表页：${switchInfo.hash}`);
    assert(productsRequests.some((u) => u.includes(`category_id=${tee.id}`)), '切一级后应默认拉取首个二级分类商品');
    await auditVisual(mp, 'mp-cat-l1-switch', '#mp-screen');
    await shootPhone(mp, 'mp-12-category-l1-switch.png');
    pass('切一级分类：一级高亮切换、左栏重载对应二级并默认选中首项、仅右栏刷新商品', `男装 / T 恤 ${teeApi.total} 件`);

    ({ rollL1, rollL2Names, slideL1Names } = await createFixtures());

    // ============ 3. 二级滚动与排序（只作用右栏，不跳列表页） ============
    await openFresh('#m1');
    await waitCategoryReady();
    await mp.locator('.l1-item', { hasText: rollL1.name }).click();
    await waitActiveL1(rollL1.name);
    await mp.waitForFunction((n) => document.querySelectorAll('.r2').length === n, 16, { timeout: 10000 });
    await mp.waitForSelector('[data-testid="cat-feed"][data-state="empty"]', { timeout: 10000 });
    await mp.waitForTimeout(150);
    const railBefore = await mp.evaluate(() => {
      const rail = document.querySelector('[data-testid="cat-l2-rail"]');
      return { sh: rail.scrollHeight, ch: rail.clientHeight, st: rail.scrollTop };
    });
    assert(railBefore.sh > railBefore.ch, `二级列表应可纵向滚动，实际 scrollHeight=${railBefore.sh} clientHeight=${railBefore.ch}`);
    await mp.evaluate(() => {
      const rail = document.querySelector('[data-testid="cat-l2-rail"]');
      rail.scrollTop = rail.scrollHeight;
    });
    await mp.waitForTimeout(120);
    const railScrolled = await mp.evaluate(() => document.querySelector('[data-testid="cat-l2-rail"]').scrollTop);
    assert(railScrolled > 0, `二级列表滚动后 scrollTop 应大于 0，实际 ${railScrolled}`);
    const lastL2Name = rollL2Names[rollL2Names.length - 1];
    await mp.locator('.r2', { hasText: lastL2Name }).click();
    await waitActiveL2(lastL2Name);
    await mp.waitForSelector('[data-testid="cat-feed"][data-state="empty"]');
    const railAfter = await mp.evaluate(() => {
      const rail = document.querySelector('[data-testid="cat-l2-rail"]');
      const active = document.querySelector('.r2.is-active');
      const rr = rail.getBoundingClientRect();
      const ar = active.getBoundingClientRect();
      return {
        visible: ar.top >= rr.top - 1 && ar.bottom <= rr.bottom + 1,
        hash: location.hash,
      };
    });
    assert(railAfter.visible, '选中二级应滚动到左栏可见区域内');
    assert(!railAfter.hash.includes('/pages/product/list'), `点二级分类不应跳列表页：${railAfter.hash}`);

    // 切回女装 -> 针织衫，验证价格排序只改右栏，且排序态、选中二级都保留
    await mp.locator('.l1-item', { hasText: '女装' }).click();
    await waitActiveL1('女装');
    await waitActiveL2('连衣裙');
    await mp.waitForSelector('[data-testid="cat-feed"][data-state="success"]');
    await mp.locator('.r2', { hasText: '针织衫' }).click();
    await waitActiveL2('针织衫');
    await mp.waitForFunction(() => document.querySelector('[data-testid="cat-feed"]')?.getAttribute('data-state') === 'success');
    const knitAsc = await mpProducts({ category_id: knit.id, sort: 'price_asc', page: 1, page_size: 20 });
    const knitDesc = await mpProducts({ category_id: knit.id, sort: 'price_desc', page: 1, page_size: 20 });
    productsRequests.length = 0;
    await mp.locator('[data-testid="cat-sort-price"]').click();
    await mp.waitForFunction(
      (expected) => JSON.stringify([...document.querySelectorAll('.cat-card .cc-name')].map((el) => el.textContent.trim())) === JSON.stringify(expected),
      knitAsc.items.slice(0, 20).map((i) => i.name),
      { timeout: 10000 },
    );
    const ascState = await mp.evaluate(() => ({
      l1: document.querySelector('.l1-item.is-active .l1-name')?.textContent?.trim(),
      l2: document.querySelector('.r2.is-active')?.textContent?.trim(),
      cls: document.querySelector('[data-testid="cat-sort-price"]')?.className,
      meta: document.querySelector('.cat-meta')?.textContent?.replace(/\s+/g, ' ').trim(),
      hash: location.hash,
      prices: [...document.querySelectorAll('.cc-price')].map((el) => el.textContent.trim()),
    }));
    const ascPrices = priceNumbers(ascState.prices);
    assert(ascState.l1 === '女装' && ascState.l2 === '针织衫', `排序不应改变一二级选中：${ascState.l1}/${ascState.l2}`);
    assert(ascState.cls.includes('on') && ascState.cls.includes('asc'), `价格首次点击应为升序高亮：${ascState.cls}`);
    assert(ascPrices.length > 1 && ascPrices.every((v, i) => i === 0 || ascPrices[i - 1] <= v), `价格升序展示异常：${ascPrices.join(',')}`);
    assert(ascState.meta.includes('价格从低到高'), `排序说明应显示价格从低到高：${ascState.meta}`);
    assert(productsRequests.some((u) => u.includes(`category_id=${knit.id}`) && u.includes('sort=price_asc')), '价格升序应携带 category_id + sort=price_asc');
    assert(!ascState.hash.includes('/pages/product/list'), `排序不应跳列表页：${ascState.hash}`);

    await mp.locator('[data-testid="cat-sort-price"]').click();
    await mp.waitForFunction(
      (expected) => JSON.stringify([...document.querySelectorAll('.cat-card .cc-name')].map((el) => el.textContent.trim())) === JSON.stringify(expected),
      knitDesc.items.slice(0, 20).map((i) => i.name),
      { timeout: 10000 },
    );
    const descState = await mp.evaluate(() => ({
      l2: document.querySelector('.r2.is-active')?.textContent?.trim(),
      cls: document.querySelector('[data-testid="cat-sort-price"]')?.className,
      prices: [...document.querySelectorAll('.cc-price')].map((el) => el.textContent.trim()),
    }));
    const descPrices = priceNumbers(descState.prices);
    assert(descState.l2 === '针织衫', '价格降序不应改变选中二级');
    assert(descState.cls.includes('desc'), `价格二次点击应为降序高亮：${descState.cls}`);
    assert(descPrices.length > 1 && descPrices.every((v, i) => i === 0 || descPrices[i - 1] >= v), `价格降序展示异常：${descPrices.join(',')}`);
    assert(productsRequests.some((u) => u.includes(`category_id=${knit.id}`) && u.includes('sort=price_desc')), '价格降序应携带 category_id + sort=price_desc');

    // 销量：真实 sales_desc 排序并展示「近 30 天售出 N 件」，仍停留在右栏且不跳页
    const knitSales = await mpProducts({ category_id: knit.id, sort: 'sales_desc', page: 1, page_size: 20 });
    assert(knitSales.items.length > 1, `销量排序验证分类在售商品应多于 1 个：${knitSales.items.length}`);
    await mp.locator('[data-testid="cat-sort-sales"]').click();
    await mp.waitForFunction(
      (expected) => {
        const cls = document.querySelector('[data-testid="cat-sort-sales"]')?.className || '';
        const names = [...document.querySelectorAll('.cat-card .cc-name')].map((el) => el.textContent.trim());
        return cls.includes('on') && cls.includes('desc') && JSON.stringify(names) === JSON.stringify(expected);
      },
      knitSales.items.slice(0, 20).map((i) => i.name),
      { timeout: 10000 },
    );
    assert((await mp.locator('.cat-sales-note').count()) === 0, 'v2 销量已实排，不得残留 .cat-sales-note 待接入说明');
    assert((await mp.locator('[data-testid^="cat-card-sales-"]').count()) === knitSales.items.slice(0, 20).length, '销量态每张卡片应展示销量文案');
    const salesLabels = await mp.locator('[data-testid^="cat-card-sales-"]').allTextContents();
    assert(salesLabels.every((t) => /^近 30 天售出 [\d,]+ 件$/.test(t.trim())), `销量文案格式异常：${salesLabels.join(',')}`);
    assert(((await mp.locator('.cat-meta').textContent()) || '').includes('销量从高到低'), 'cat-meta 应显示销量从高到低');
    assert((await mp.evaluate(() => location.hash)).includes('/pages/category/index'), '销量排序不应跳离分类页');
    assert(productsRequests.some((u) => u.includes(`category_id=${knit.id}`) && u.includes('sort=sales_desc')), '销量排序应携带 category_id + sort=sales_desc');
    await mp.locator('[data-testid="cat-sort-price"]').click();
    await mp.waitForFunction(
      (expected) => JSON.stringify([...document.querySelectorAll('.cat-card .cc-name')].map((el) => el.textContent.trim())) === JSON.stringify(expected),
      knitAsc.items.slice(0, 20).map((i) => i.name),
      { timeout: 10000 },
    );
    assert((await mp.locator('[data-testid^="cat-card-sales-"]').count()) === 0, '切回价格排序后不应再展示销量文案');
    await auditVisual(mp, 'mp-cat-sort', '#mp-screen');
    await shootPhone(mp, 'mp-13-category-sort.png');
    pass(
      '二级分类滚动与价格/销量排序：左栏可纵向滚动并滚动定位选中项；价格升/降序与销量降序仅刷新右栏且保留一级/二级，销量文案按口径展示',
      `左栏 ${railBefore.sh}px > ${railBefore.ch}px；针织衫 ${knitAsc.total} 件`,
    );

    // 筛选按钮：如实提示接口缺口，不伪造筛选项
    await mp.locator('[data-testid="cat-filter-btn"]').click();
    await mp.waitForSelector('[data-testid="cat-filter-sheet"]');
    const filterSheetText = (await mp.locator('[data-testid="cat-filter-sheet"]').innerText()).trim();
    assert(filterSheetText.includes('接口') && filterSheetText.includes('筛选'), `筛选面板应如实说明接口缺口：${filterSheetText}`);
    await auditVisual(mp, 'mp-cat-filter-sheet', '#mp-screen');
    await mp.locator('[data-testid="cat-filter-close"]').click();
    await mp.waitForSelector('[data-testid="cat-filter-sheet"]', { state: 'detached' });

    // ============ 4. 一级横滑 ============
    await openFresh('#m1');
    await waitCategoryReady();
    const l1Bar = await mp.evaluate(() => {
      const bar = document.querySelector('[data-testid="cat-l1-bar"]');
      const items = [...document.querySelectorAll('.l1-item')];
      return {
        sw: bar.scrollWidth,
        cw: bar.clientWidth,
        count: items.length,
        names: items.map((el) => el.querySelector('.l1-name')?.textContent?.trim()),
      };
    });
    assert(l1Bar.count >= 9, `临时分类创建后一级应至少 9 项，实际 ${l1Bar.count}`);
    assert(l1Bar.sw > l1Bar.cw, `一级图标条应横向溢出可滑动，实际 scrollWidth=${l1Bar.sw} clientWidth=${l1Bar.cw}`);
    assert(l1Bar.names.includes(rollL1.name) && l1Bar.names.includes(slideL1Names[slideL1Names.length - 1]), '一级图标条缺少临时横滑分类');
    await mp.evaluate(() => {
      const bar = document.querySelector('[data-testid="cat-l1-bar"]');
      bar.scrollLeft = bar.scrollWidth;
    });
    await mp.waitForTimeout(120);
    const l1Scrolled = await mp.evaluate(() => document.querySelector('[data-testid="cat-l1-bar"]').scrollLeft);
    assert(l1Scrolled > 0, `一级图标条横向滚动后 scrollLeft 应大于 0，实际 ${l1Scrolled}`);
    const lastSlideName = slideL1Names[slideL1Names.length - 1];
    await mp.locator('.l1-item', { hasText: lastSlideName }).click();
    await waitActiveL1(lastSlideName);
    await mp.waitForSelector('[data-testid="cat-no-l2"]', { timeout: 10000 });
    const swipeInfo = await mp.evaluate(() => {
      const bar = document.querySelector('[data-testid="cat-l1-bar"]');
      const active = document.querySelector('.l1-item.is-active');
      const br = bar.getBoundingClientRect();
      const ar = active.getBoundingClientRect();
      return {
        active: active.querySelector('.l1-name')?.textContent?.trim(),
        l2Empty: document.querySelector('[data-testid="cat-no-l2"]')?.textContent?.trim(),
        banner: document.querySelector('[data-testid="cat-banner"] .bn-t')?.textContent?.trim(),
        feedState: document.querySelector('[data-testid="cat-feed"]')?.getAttribute('data-state'),
        activeVisible: ar.left >= br.left - 1 && ar.right <= br.right + 1,
        hash: location.hash,
      };
    });
    assert(swipeInfo.active === lastSlideName, `横滑点击后一级高亮异常：${swipeInfo.active}`);
    assert(swipeInfo.l2Empty === '暂无二级分类', `无二级一级应展示左栏空提示：${swipeInfo.l2Empty}`);
    assert(swipeInfo.banner === lastSlideName && swipeInfo.feedState === 'empty-l2', `无二级一级右栏应展示对应横幅与提示：${JSON.stringify(swipeInfo)}`);
    assert(swipeInfo.activeVisible, '横滑点击后选中一级应滚动到可见区域');
    assert(!swipeInfo.hash.includes('/pages/product/list'), `横滑切一级不应跳列表页：${swipeInfo.hash}`);
    await auditVisual(mp, 'mp-cat-l1-swipe', '#mp-screen');
    await shootPhone(mp, 'mp-16-category-l1-swipe.png');
    pass('一级图标条横向可滑：9 项溢出可横滑，横滑点击末尾一级后高亮并滚动可见、无二级时展示空提示', `${l1Bar.count} 项 ${l1Bar.sw}px > ${l1Bar.cw}px`);

    await cleanupFixtures();

    // ============ 5. 空态 ============
    await openFresh('#m1');
    await waitCategoryReady();
    await mp.locator('.r2', { hasText: '半身裙' }).click();
    await waitActiveL2('半身裙');
    await mp.waitForSelector('[data-testid="cat-feed"][data-state="empty"]');
    const emptyInfo = await mp.evaluate(() => ({
      title: document.querySelector('[data-testid="cat-empty"] .ce-t')?.textContent?.trim(),
      desc: document.querySelector('[data-testid="cat-empty"] .ce-s')?.textContent?.trim(),
      banner: document.querySelector('[data-testid="cat-banner"] .bn-t')?.textContent?.trim(),
      sortVisible: Boolean(document.querySelector('.cat-sort')),
      meta: document.querySelector('.cat-meta')?.textContent?.replace(/\s+/g, ' ').trim(),
      btn: document.querySelector('[data-testid="cat-empty-all-btn"]')?.textContent?.trim(),
      cards: document.querySelectorAll('.cat-card').length,
      hash: location.hash,
    }));
    assert(emptyInfo.title === '该分类暂无在售商品', `空态标题异常：${emptyInfo.title}`);
    assert(emptyInfo.btn?.includes('看看全部商品'), `空态按钮异常：${emptyInfo.btn}`);
    assert(emptyInfo.banner === '半身裙' && emptyInfo.sortVisible, '空态应保留分类横幅与排序/筛选条');
    assert(emptyInfo.meta.includes('共 0 件在售'), `空态统计应为共 0 件在售：${emptyInfo.meta}`);
    assert(emptyInfo.cards === 0 && !emptyInfo.hash.includes('/pages/product/list'), '空态不应渲染商品卡片或跳离分类页');
    await auditVisual(mp, 'mp-cat-empty', '#mp-screen');
    await shootPhone(mp, 'mp-14-category-empty.png');

    productsRequests.length = 0;
    await mp.locator('[data-testid="cat-empty-all-btn"]').click();
    await mp.waitForFunction(() => location.hash.includes('/pages/product/list'));
    await mp.waitForSelector('.msearch-input', { timeout: 10000 });
    await mp.waitForSelector('.msort', { timeout: 10000 });
    const emptyToList = await mp.evaluate(() => ({
      hash: location.hash,
      input: document.querySelector('.msearch-input')?.value,
    }));
    assert(!emptyToList.hash.includes('keyword='), `空态「看看全部商品」不应带 keyword：${emptyToList.hash}`);
    assert(!emptyToList.input, `空态进入列表页搜索框应为空：${emptyToList.input}`);
    const allApi = await mpProducts({ sort: 'comprehensive', page: 1, page_size: 20 });
    await mp.waitForFunction(
      (total) => document.querySelector('.mcount')?.textContent?.includes(`共 ${total} 件在售`),
      allApi.total,
      { timeout: 10000 },
    );
    pass('分类空态：保留横幅与排序条，展示「该分类暂无在售商品」与全部商品入口，跳转列表不带 keyword', `半身裙 total=0；全部在售 ${allApi.total} 件`);

    // ============ 6. 骨架 ============
    const delayPattern = '**/mp/products?*';
    let delayServed = false;
    const delayHandler = async (route) => {
      if (!delayServed) {
        delayServed = true;
        await new Promise((r) => setTimeout(r, 1500));
      }
      await route.continue().catch(() => {});
    };
    await mp.route(delayPattern, delayHandler);
    await openFresh('#m1', 'domcontentloaded');
    await mp.waitForSelector('#mp-screen .mcat2[data-state="success"]', { timeout: 10000 });
    await mp.waitForSelector('[data-testid="cat-feed"][data-state="loading"]', { timeout: 10000 });
    const skeletonInfo = await mp.evaluate(() => ({
      l1Count: document.querySelectorAll('.l1-item').length,
      l2List: [...document.querySelectorAll('.r2')].map((el) => el.textContent.trim()),
      skBanner: Boolean(document.querySelector('.cat-feed .sk-banner')),
      skPills: document.querySelectorAll('.cat-feed .sk-pill').length,
      skCards: document.querySelectorAll('.cat-feed .sk-card').length,
      realCards: document.querySelectorAll('.cat-feed .cat-card:not(.sk-card)').length,
      realBanner: Boolean(document.querySelector('.cat-banner')),
    }));
    assert(skeletonInfo.l1Count >= 4 && skeletonInfo.l2List.length === 5, `骨架态应保留已加载的一级图标条与二级列表：${JSON.stringify(skeletonInfo)}`);
    assert(skeletonInfo.skBanner, '骨架态应展示右栏横幅占位');
    assert(skeletonInfo.skPills === 4, `骨架态应展示 4 个排序/筛选占位，实际 ${skeletonInfo.skPills}`);
    assert(skeletonInfo.skCards === 3 && skeletonInfo.realCards === 0 && !skeletonInfo.realBanner, `骨架态应展示 3 张卡片占位且无真实内容：${JSON.stringify(skeletonInfo)}`);
    await auditVisual(mp, 'mp-cat-skeleton', '#mp-screen');
    await shootPhone(mp, 'mp-15-category-skeleton.png');
    await mp.waitForSelector('[data-testid="cat-feed"][data-state="success"]', { timeout: 15000 });
    await mp.waitForSelector('[data-testid="cat-cards"]', { timeout: 10000 });
    await mp.unroute(delayPattern, delayHandler);
    pass('分类骨架：真实延迟 /mp/products 下保留一级/二级并展示横幅、排序条与 3 张商品卡片占位，完成后切换真实内容');

    // ============ 7. 搜索跳列表带 keyword（及空关键词不带） ============
    await openFresh('#m1');
    await waitCategoryReady();
    productsRequests.length = 0;
    await mp.locator('[data-testid="cat-search-input"]').fill('针织');
    await mp.locator('[data-testid="cat-search-btn"]').click();
    await mp.waitForFunction(() => location.hash.includes('/pages/product/list'), null, { timeout: 10000 });
    await mp.waitForSelector('.msearch-input', { timeout: 10000 });
    await mp.waitForFunction(() => document.querySelector('.msearch-input')?.value === '针织');
    await mp.waitForFunction(() => document.querySelector('.mcount')?.textContent?.includes('件在售'), null, { timeout: 10000 });
    await mp.waitForTimeout(300);
    const keywordApi = await mpProducts({ keyword: '针织', sort: 'comprehensive', page: 1, page_size: 20 });
    const searchInfo = await mp.evaluate(() => ({
      hash: location.hash,
      decoded: decodeURIComponent(location.hash),
      input: document.querySelector('.msearch-input')?.value,
      names: [...document.querySelectorAll('.mcard-name')].map((el) => el.textContent.trim()),
      total: document.querySelector('.mcount')?.textContent?.replace(/\s+/g, ' ').trim(),
      sortVisible: Boolean(document.querySelector('.msort')),
      chipsVisible: Boolean(document.querySelector('.mchips')),
    }));
    assert(searchInfo.hash.startsWith('#/pages/product/list?keyword='), `搜索跳列表应带 keyword 入参：${searchInfo.hash}`);
    assert(searchInfo.decoded.includes('keyword=针织'), `keyword 解码后应为针织：${searchInfo.decoded}`);
    assert(searchInfo.input === '针织', `列表页搜索框应回填 keyword：${searchInfo.input}`);
    assert(searchInfo.names.length === Math.min(20, keywordApi.total) && searchInfo.names.length > 0, `列表搜索结果条数应匹配接口：${searchInfo.names.length}/${keywordApi.total}`);
    assert(searchInfo.names.every((n) => n.includes('针织')), `列表搜索结果应全部命中针织：${searchInfo.names.join(',')}`);
    assert(searchInfo.total.includes(`共 ${keywordApi.total} 件在售`), `列表统计应匹配接口 total=${keywordApi.total}：${searchInfo.total}`);
    assert(searchInfo.sortVisible && searchInfo.chipsVisible, '列表页原有排序条与分类筛选条应保留');
    assert(productsRequests.some((u) => u.includes('keyword=%E9%92%88%E7%BB%87')), '列表页请求应携带 keyword=针织');
    await auditVisual(mp, 'mp-cat-search-list', '#mp-screen');
    await shootPhone(mp, 'mp-17-category-search-list.png');

    // 空关键词：不带 keyword 跳列表
    await openFresh('#m1');
    await waitCategoryReady();
    productsRequests.length = 0;
    await mp.locator('[data-testid="cat-search-btn"]').click();
    await mp.waitForFunction(() => location.hash.includes('/pages/product/list'), null, { timeout: 10000 });
    await mp.waitForSelector('.msearch-input', { timeout: 10000 });
    await mp.waitForFunction(() => document.querySelector('.mcount')?.textContent?.includes('件在售'), null, { timeout: 10000 });
    await mp.waitForTimeout(300);
    const allListApi = await mpProducts({ sort: 'comprehensive', page: 1, page_size: 20 });
    const emptyKeywordInfo = await mp.evaluate(() => ({
      hash: location.hash,
      input: document.querySelector('.msearch-input')?.value,
      total: document.querySelector('.mcount')?.textContent?.replace(/\s+/g, ' ').trim(),
    }));
    assert(!emptyKeywordInfo.hash.includes('keyword='), `空关键词不应带 keyword：${emptyKeywordInfo.hash}`);
    assert(!emptyKeywordInfo.input, `空关键词列表搜索框应为空：${emptyKeywordInfo.input}`);
    assert(productsRequests.some((u) => u.includes('/mp/products?') && !u.includes('keyword=')), '空关键词列表请求不应携带 keyword');
    assert(emptyKeywordInfo.total.includes(`共 ${allListApi.total} 件在售`), `空关键词应展示全部在售 ${allListApi.total} 件：${emptyKeywordInfo.total}`);
    pass('搜索跳列表：输入关键词跳列表并带 keyword（回填、请求、结果全部命中）；空关键词跳列表不带 keyword 且展示全部在售', `针织 ${keywordApi.total} 件 / 全部 ${allListApi.total} 件`);

    // ============ 8. 底栏分类高亮且固定 ============
    await openFresh('#m1');
    await waitCategoryReady();
    await mp.waitForSelector('[data-testid="shared-tabbar"]');
    const tabbarInfo = await mp.evaluate(() => {
      const screen = document.querySelector('#mp-screen');
      const bar = document.querySelector('.mtab');
      const items = [...document.querySelectorAll('.mtab-item')];
      const active = items.filter((el) => el.classList.contains('is-active'));
      const sr = screen.getBoundingClientRect();
      const br = bar.getBoundingClientRect();
      const cs = getComputedStyle(bar);
      return {
        position: cs.position,
        zIndex: cs.zIndex,
        bottomGap: Math.round(sr.bottom - br.bottom),
        width: Math.round(br.width),
        screenWidth: Math.round(sr.width),
        itemCount: items.length,
        texts: items.map((el) => el.textContent.trim()),
        activeCount: active.length,
        activeText: active[0]?.textContent?.trim(),
        activeType: active[0]?.getAttribute('data-tab'),
        activeData: active[0]?.getAttribute('data-active'),
        rootPaddingBottom: getComputedStyle(document.querySelector('.page-root')).paddingBottom,
      };
    });
    assert(tabbarInfo.position === 'fixed', `底栏应 position:fixed，实际 ${tabbarInfo.position}`);
    assert(Number(tabbarInfo.zIndex) === 40, `底栏层级应保持 40，实际 ${tabbarInfo.zIndex}`);
    assert(tabbarInfo.bottomGap === 0 && tabbarInfo.width === tabbarInfo.screenWidth, `底栏应贴底满宽：gap=${tabbarInfo.bottomGap} width=${tabbarInfo.width}/${tabbarInfo.screenWidth}`);
    // 共享底栏允许 06 已发布 2–5 个自定义项，只约束分类项唯一高亮
    assert(tabbarInfo.itemCount >= 2 && tabbarInfo.itemCount <= 5, `底栏项数应为 2–5 项共享配置，实际 ${tabbarInfo.itemCount}`);
    assert(tabbarInfo.activeCount === 1 && tabbarInfo.activeType === 'category' && tabbarInfo.activeData === 'true', `分类 tab 应唯一高亮：${tabbarInfo.activeType}/${tabbarInfo.activeText}/${tabbarInfo.activeCount}`);
    assert(tabbarInfo.rootPaddingBottom.includes('62px'), `页面应保留 has-mtab 底部留白：${tabbarInfo.rootPaddingBottom}`);

    // 滚动右栏与切换分类后底栏仍固定、分类仍高亮
    await mp.evaluate(() => {
      const feed = document.querySelector('[data-testid="cat-feed"]');
      feed.scrollTop = feed.scrollHeight;
    });
    await mp.waitForTimeout(150);
    const afterScroll = await mp.evaluate(() => {
      const screen = document.querySelector('#mp-screen');
      const bar = document.querySelector('.mtab');
      const feed = document.querySelector('[data-testid="cat-feed"]');
      const sr = screen.getBoundingClientRect();
      const br = bar.getBoundingClientRect();
      const fr = feed.getBoundingClientRect();
      return {
        bottomGap: Math.round(sr.bottom - br.bottom),
        visible: br.top >= sr.top && br.bottom <= sr.bottom + 0.5,
        feedAboveBar: Math.round(br.top - fr.bottom) >= 0,
        activeType: document.querySelector('.mtab-item.is-active')?.getAttribute('data-tab'),
      };
    });
    assert(afterScroll.bottomGap === 0 && afterScroll.visible, `滚动右栏后底栏应仍固定贴底：${JSON.stringify(afterScroll)}`);
    assert(afterScroll.feedAboveBar, '右栏滚动容器底部不应被底栏遮挡');
    assert(afterScroll.activeType === 'category', '滚动后分类 tab 应保持高亮');

    await mp.locator('.l1-item', { hasText: '男装' }).click();
    await waitActiveL2('T 恤');
    const afterSwitch = await mp.evaluate(() => ({
      activeType: document.querySelector('.mtab-item.is-active')?.getAttribute('data-tab'),
      position: getComputedStyle(document.querySelector('.mtab')).position,
      visible: document.querySelector('.mtab').getBoundingClientRect().bottom <= document.querySelector('#mp-screen').getBoundingClientRect().bottom + 0.5,
    }));
    assert(afterSwitch.activeType === 'category' && afterSwitch.position === 'fixed' && afterSwitch.visible, `切换一级后底栏应固定且分类高亮：${JSON.stringify(afterSwitch)}`);
    await auditVisual(mp, 'mp-cat-tabbar', '#mp-screen');
    await shootPhone(mp, 'mp-18-category-tabbar.png');
    pass(
      '底栏常驻：沿用共享底栏组件，唯一高亮「分类」tab，position:fixed 贴底满宽，滚动右栏与切换分类后仍固定不遮挡内容',
      `mode=${tabbarInfo.position} z=${tabbarInfo.zIndex} bottomGap=${tabbarInfo.bottomGap}px`,
    );

    assert(pageErrors.length === 0, `分类页 e2e 存在未捕获页面错误：${pageErrors.join(' | ')}`);
  } finally {
    await cleanupFixtures();
    await mpCtx.close().catch(() => {});
  }
}
