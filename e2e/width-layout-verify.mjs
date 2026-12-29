/**
 * PC 后台宽度与留白改造 e2e（真实会话 + Chrome）：
 * - 1440 基线：左栏 200、内容区 1144（与改造前一致）、顶栏/页签/面包屑与内容区左右对齐、无页面级横向溢出；
 * - 大屏三档：<1600 内容 1144；1600–1919 上限 1600（实测 1600→1336、1919→1600）；≥1920 上限 1728（1920→1656、1992→1728）；
 * - 宽表：先加宽列宽再压缩次要列，1440 商品表在表格内横向滚动且冻结左侧首列，页面整体不出现横向滚动条；
 * - 覆盖商品/订单/用户/素材/营销与积分兑换列表：不按屏宽隐藏列，宽表样式与冻结列就位。
 */

async function readLayout(page) {
  return page.evaluate(() => {
    const round = (n) => Math.round(n * 10) / 10;
    const rect = (sel) => {
      const el = document.querySelector(sel);
      if (!el) return null;
      const b = el.getBoundingClientRect();
      return { x: round(b.x), right: round(b.right), w: round(b.width) };
    };
    const pageEl = document.querySelector('.admin-content section.page');
    if (!pageEl) return null;
    const cs = getComputedStyle(pageEl);
    const pb = pageEl.getBoundingClientRect();
    const contentLeft = pb.x + parseFloat(cs.paddingLeft);
    const contentRight = pb.right - parseFloat(cs.paddingRight);
    const navs = [...document.querySelectorAll('[data-testid="primary-nav"] .nav-item')].map((btn) => {
      const span = btn.querySelector('span');
      const br = btn.getBoundingClientRect();
      const sr = span.getBoundingClientRect();
      return {
        label: span.textContent.trim(),
        clipped: btn.scrollWidth > btn.clientWidth + 1 || sr.right > br.right - 2 || sr.left < br.left || sr.height > 24,
        lines: Math.round(sr.height / 20),
      };
    });
    return {
      vw: window.innerWidth,
      sidebarW: round(document.querySelector('.sidebar').getBoundingClientRect().width),
      mainW: round(document.querySelector('.admin-main').getBoundingClientRect().width),
      contentLeft: round(contentLeft),
      contentRight: round(contentRight),
      contentW: round(contentRight - contentLeft),
      crumbX: rect('[data-testid="breadcrumb"]')?.x ?? null,
      tabsX: rect('[data-testid="page-tabs"] .tabs-stage')?.x ?? null,
      actionsRight: rect('#admin-top-actions')?.right ?? rect('.top-actions-wrap')?.right ?? null,
      bodyScrollWidth: document.body.scrollWidth,
      docScrollWidth: document.documentElement.scrollWidth,
      sidebarOverflow: document.querySelector('.sidebar').scrollWidth > document.querySelector('.sidebar').clientWidth,
      navs,
    };
  });
}

export async function runWidthLayoutE2e(ctx) {
  const {
    browser,
    ADMIN,
    pass,
    assert,
    auditVisual,
    shootAdmin,
    uiLoginOnCurrentPage,
    ADMIN_PHONE,
    ADMIN_PASSWORD,
  } = ctx;

  const contexts = [];
  const pageErrors = [];

  async function newPage(width, height) {
    const context = await browser.newContext({ viewport: { width, height } });
    contexts.push(context);
    const page = await context.newPage();
    page.on('pageerror', (err) => pageErrors.push(String(err)));
    return page;
  }

  async function loginPage(page, hash = '#list') {
    await page.goto(`${ADMIN}/${hash}`, { waitUntil: 'networkidle' });
    if (await page.locator('[data-testid="login-page"]').count()) {
      await uiLoginOnCurrentPage(page, ADMIN_PHONE, ADMIN_PASSWORD);
    }
    await page.waitForSelector('.admin-content section.page', { timeout: 15000 });
  }

  async function gotoHash(page, hash, testid) {
    await page.evaluate((h) => { window.location.hash = h; }, hash);
    await page.waitForSelector(`[data-testid="${testid}"]`, { timeout: 20000 });
    await page.waitForTimeout(350);
  }

  function assertAligned(m, label) {
    assert(m.crumbX !== null && Math.abs(m.crumbX - m.contentLeft) <= 0.6, `${label} 面包屑未与内容区左缘对齐：crumb=${m.crumbX} contentLeft=${m.contentLeft}`);
    assert(m.tabsX !== null && Math.abs(m.tabsX - m.contentLeft) <= 0.6, `${label} 页签行未与内容区左缘对齐：tabs=${m.tabsX} contentLeft=${m.contentLeft}`);
    if (m.actionsRight !== null) {
      assert(Math.abs(m.actionsRight - m.contentRight) <= 0.6, `${label} 顶栏操作未与内容区右缘对齐：actions=${m.actionsRight} contentRight=${m.contentRight}`);
    }
    assert(m.bodyScrollWidth <= m.vw + 1 && m.docScrollWidth <= m.vw + 1, `${label} 出现页面级横向溢出：body=${m.bodyScrollWidth} doc=${m.docScrollWidth} vw=${m.vw}`);
    assert(!m.sidebarOverflow, `${label} 侧栏出现横向溢出`);
    const clipped = m.navs.filter((n) => n.clipped);
    assert(clipped.length === 0, `${label} 一级菜单文字截断或换行：${JSON.stringify(clipped)}`);
  }

  try {
    // ---------- 1. 1440 基线：左栏 200 + 内容 1144，像素栅格不变 ----------
    const page = await newPage(1440, 960);
    await loginPage(page);
    await page.waitForSelector('[data-testid="product-table"] tbody tr[data-product-id]', { timeout: 20000 });
    await page.waitForTimeout(300);
    const m1440 = await readLayout(page);
    assert(m1440.sidebarW === 200, `1440 左栏应为 200px，实测 ${m1440.sidebarW}`);
    assert(Math.abs(m1440.contentW - 1144) <= 0.5, `1440 内容区应保持 1144px，实测 ${m1440.contentW}`);
    assert(Math.abs(m1440.mainW - 1240) <= 0.5, `1440 主区应随左栏收窄变为 1240px，实测 ${m1440.mainW}`);
    assertAligned(m1440, '1440');
    await auditVisual(page, 'width-1440-product');
    await shootAdmin(page, 'width-1440-product.png');
    pass('宽度 1440：左栏 200 / 内容区 1144 / 主区 1240，顶栏页签与内容区对齐且无页面级横向溢出', JSON.stringify({
      sidebar: m1440.sidebarW, main: m1440.mainW, content: m1440.contentW, contentLeft: m1440.contentLeft,
    }));

    // ---------- 2. 宽表：1440 商品表在表内横滚并冻结左侧关键列 ----------
    const productFreeze = await page.evaluate(() => {
      const table = document.querySelector('[data-testid="product-table"]');
      const wrap = table.closest('.tbl-wrap');
      const stickyTh = table.querySelector('thead th.sticky-col-2');
      const stickyTd = table.querySelector('tbody tr[data-product-id] td.sticky-col-2');
      const lastTh = table.querySelector('thead th:last-child');
      if (!wrap || !stickyTh || !stickyTd || !lastTh) return null;
      const before = {
        stickyThX: stickyTh.getBoundingClientRect().x,
        stickyTdX: stickyTd.getBoundingClientRect().x,
        lastThX: lastTh.getBoundingClientRect().x,
      };
      const max = wrap.scrollWidth - wrap.clientWidth;
      wrap.scrollLeft = max;
      const after = {
        stickyThX: stickyTh.getBoundingClientRect().x,
        stickyTdX: stickyTd.getBoundingClientRect().x,
        lastThX: lastTh.getBoundingClientRect().x,
      };
      return {
        max,
        scrollLeft: wrap.scrollLeft,
        overflowX: getComputedStyle(wrap).overflowX,
        stickyPos: getComputedStyle(stickyTd).position,
        stickyThPos: getComputedStyle(stickyTh).position,
        before,
        after,
        bodyScrollWidth: document.body.scrollWidth,
        docScrollWidth: document.documentElement.scrollWidth,
        vw: window.innerWidth,
      };
    });
    assert(productFreeze, '1440 商品表缺少冻结列单元格或表内滚动容器');
    assert(productFreeze.max > 0 && productFreeze.scrollLeft > 0, `1440 商品表应在表格内横向滚动，实测 max=${productFreeze.max} scrollLeft=${productFreeze.scrollLeft}`);
    assert(productFreeze.overflowX === 'auto' || productFreeze.overflowX === 'scroll', `表格横向滚动应限制在 .tbl-wrap 内，实测 overflow-x=${productFreeze.overflowX}`);
    assert(productFreeze.stickyPos === 'sticky' && productFreeze.stickyThPos === 'sticky', `商品列应冻结（position: sticky），实测 td=${productFreeze.stickyPos} th=${productFreeze.stickyThPos}`);
    assert(Math.abs(productFreeze.after.stickyTdX - productFreeze.before.stickyTdX) <= 1, `商品列冻结后横向位置应不变：before=${productFreeze.before.stickyTdX} after=${productFreeze.after.stickyTdX}`);
    assert(Math.abs(productFreeze.after.stickyThX - productFreeze.before.stickyThX) <= 1, `商品表头冻结后横向位置应不变：before=${productFreeze.before.stickyThX} after=${productFreeze.after.stickyThX}`);
    assert(productFreeze.after.lastThX < productFreeze.before.lastThX - 5, `横滚后非冻结列应向左移动：before=${productFreeze.before.lastThX} after=${productFreeze.after.lastThX}`);
    assert(productFreeze.bodyScrollWidth <= 1440 && productFreeze.docScrollWidth <= 1440, `商品表横滚不得导致页面级横向溢出：body=${productFreeze.bodyScrollWidth} doc=${productFreeze.docScrollWidth}`);
    await shootAdmin(page, 'width-1440-table-scrolled.png');
    pass('宽表 1440：商品表表内横向滚动并冻结左侧「全选 + 商品」列，页面无横向滚动条', JSON.stringify({
      tableScroll: productFreeze.max, stickyPos: productFreeze.stickyPos,
    }));

    // ---------- 3. 其余必覆盖宽表：不隐藏列 + 宽表/冻结列样式就位 + 页面无横向溢出 ----------
    const tableSpecs = [
      ['#list', 'product-table', 10, '商品列表'],
      ['#order', 'order-table', 7, '订单列表'],
      ['#user', 'user-table', 10, '用户列表'],
      ['#asset-list', 'asset-table', 9, '素材列表'],
      ['#mk-exorders', 'exchanges-table', 8, '积分兑换记录'],
      ['#mk-goods', 'exchange-goods-table', 9, '兑换商品列表'],
      ['#mk-coupons', 'coupon-table', 8, '优惠券列表'],
      ['#mk-issue', 'coupon-grants-table', 8, '发放与领取列表'],
      ['#mk-levels', 'level-table', 8, '会员等级列表'],
      ['#mk-popup', 'ad-table', 7, '弹窗广告列表'],
    ];
    for (const [hash, testid, cols, label] of tableSpecs) {
      await gotoHash(page, hash, testid);
      await page.waitForSelector(`[data-testid="${testid}"] tbody .sticky-col, [data-testid="${testid}"] tbody .sticky-col-2`, { timeout: 15000 });
      const info = await page.evaluate((tid) => {
        const table = document.querySelector(`[data-testid="${tid}"]`);
        const wrap = table?.closest('.tbl-wrap');
        const sticky = table?.querySelector('thead .sticky-col, thead .sticky-col-2');
        const stickyCell = table?.querySelector('tbody .sticky-col, tbody .sticky-col-2');
        const ths = table ? [...table.querySelectorAll('thead th')].filter((th) => getComputedStyle(th).display !== 'none') : [];
        return {
          exists: Boolean(table),
          isWide: table?.classList.contains('tbl-wide') ?? false,
          cols: ths.length,
          stickyHeader: Boolean(sticky),
          stickyPos: sticky ? getComputedStyle(sticky).position : '',
          stickyBodyPos: stickyCell ? getComputedStyle(stickyCell).position : '',
          overflowX: wrap ? getComputedStyle(wrap).overflowX : '',
          bodyScrollWidth: document.body.scrollWidth,
          docScrollWidth: document.documentElement.scrollWidth,
          vw: window.innerWidth,
        };
      }, testid);
      assert(info.exists && info.isWide, `${label} 应启用宽表样式（tbl-wide）`);
      assert(info.cols >= cols, `${label} 不得按屏宽隐藏列：期望 ≥${cols} 列，实测 ${info.cols}`);
      assert(info.stickyHeader && info.stickyPos === 'sticky' && info.stickyBodyPos === 'sticky', `${label} 冻结首列样式未生效：header=${info.stickyPos} body=${info.stickyBodyPos}`);
      assert(info.overflowX === 'auto' || info.overflowX === 'scroll', `${label} 横向滚动容器异常：${info.overflowX}`);
      assert(info.bodyScrollWidth <= info.vw + 1 && info.docScrollWidth <= info.vw + 1, `${label} 在 1440 出现页面级横向溢出：body=${info.bodyScrollWidth} doc=${info.docScrollWidth}`);
    }
    pass(`宽表覆盖 ${tableSpecs.length} 个列表：全部保留完整列（无按屏宽隐藏列），首列冻结与表内横滚容器就位，1440 无页面级横向溢出`);

    // ---------- 4. 1920 大屏：左栏 200 + 内容上限 1728（1920 实测可用 1656），并复测断点公式 ----------
    const widePage = await newPage(1920, 1080);
    await loginPage(widePage);
    await widePage.waitForSelector('[data-testid="product-table"] tbody tr[data-product-id]', { timeout: 20000 });
    await widePage.waitForTimeout(300);
    const m1920 = await readLayout(widePage);
    assert(m1920.sidebarW === 200, `1920 左栏应为 200px，实测 ${m1920.sidebarW}`);
    assert(Math.abs(m1920.mainW - 1720) <= 0.5, `1920 主区应为 1720px，实测 ${m1920.mainW}`);
    assert(Math.abs(m1920.contentW - 1656) <= 0.5, `1920 内容区应为 1656px（上限 1728，视口 1920 扣左栏 200 与两侧 32 留白），实测 ${m1920.contentW}`);
    assertAligned(m1920, '1920');
    await auditVisual(widePage, 'width-1920-product');
    await shootAdmin(widePage, 'width-1920-product.png');
    pass('宽度 1920：左栏 200 / 内容区 1656（上限 1728）/ 主区 1720，对齐且无页面级横向溢出', JSON.stringify({
      sidebar: m1920.sidebarW, main: m1920.mainW, content: m1920.contentW,
    }));

    const wideTable = await widePage.evaluate(() => {
      const table = document.querySelector('[data-testid="product-table"]');
      const wrap = table.closest('.tbl-wrap');
      return { wrapW: wrap.clientWidth, tableW: table.scrollWidth, scrollable: wrap.scrollWidth > wrap.clientWidth + 1 };
    });
    assert(!wideTable.scrollable, `1920 商品表可用宽已放宽，不应再需要表内横滚：wrap=${wideTable.wrapW} table=${wideTable.tableW}`);

    const breakpoints = [];
    for (const [vw, expectedContent] of [[1599, 1144], [1600, 1336], [1864, 1600], [1919, 1600], [1920, 1656], [1992, 1728], [2048, 1728]]) {
      await widePage.setViewportSize({ width: vw, height: 1080 });
      await widePage.waitForTimeout(180);
      const m = await readLayout(widePage);
      assert(Math.abs(m.contentW - expectedContent) <= 0.5, `${vw} 内容区宽度异常：期望 ${expectedContent}，实测 ${m.contentW}`);
      assert(m.sidebarW === 200, `${vw} 左栏应保持 200px，实测 ${m.sidebarW}`);
      assertAligned(m, `${vw}`);
      breakpoints.push({ vw, content: m.contentW, main: m.mainW });
    }
    pass('宽度三档断点复测：<1600=1144；1600–1919 上限 1600；≥1920 上限 1728（1992 起满载）', JSON.stringify(breakpoints));

    await widePage.setViewportSize({ width: 1600, height: 960 });
    await widePage.waitForTimeout(200);
    await shootAdmin(widePage, 'width-1600-product.png');

    assert(pageErrors.length === 0, `宽度改造用例浏览器 pageerror 应为 0：${JSON.stringify(pageErrors)}`);
    pass('宽度与留白改造：全流程浏览器未捕获异常为 0、关键页面 fontViolations=0');
  } finally {
    for (const context of contexts) await context.close().catch(() => {});
  }
}
