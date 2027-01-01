import { spawnSync } from 'node:child_process';

const TAB_PAGES = [
  { path: '/admin/overview', label: '功能导航', crumb: '功能导航', tabCount: 1, actionTestid: 'overview-refresh-btn' },
  { path: '/admin/product', label: '商品列表', crumb: '商品', tabCount: 4, actionTestid: 'new-product-btn' },
  { path: '/admin/category', label: '分类管理', crumb: '商品', tabCount: 4, actionTestid: 'create-cat-btn' },
  { path: '/admin/assets', label: '素材中心', crumb: '商品', tabCount: 4, actionTestid: 'open-picker-single' },
  { path: '/admin/assets/upload', label: '上传队列', crumb: '商品', tabCount: 4 },
  { path: '/admin/order', label: '订单列表', crumb: '订单', tabCount: 2, actionTestid: 'order-refresh-btn' },
  { path: '/admin/after-sale', label: '售后管理', crumb: '订单', tabCount: 2, actionTestid: 'as-refresh-btn' },
  { path: '/admin/user', label: '用户列表', crumb: '用户', tabCount: 2, actionTestid: 'user-refresh-btn' },
  { path: '/admin/user/tags', label: '用户标签', crumb: '用户', tabCount: 2, actionTestid: 'tag-refresh-btn' },
  { path: '/admin/inventory', label: '库存台账', crumb: '库存', tabCount: 5 },
  { path: '/admin/inventory/in', label: '入库单', crumb: '库存', tabCount: 5, actionTestid: 'new-stock-in-btn' },
  { path: '/admin/inventory/out', label: '出库单', crumb: '库存', tabCount: 5, actionTestid: 'new-stock-out-btn' },
  { path: '/admin/inventory/stocktake', label: '盘点单', crumb: '库存', tabCount: 5, actionTestid: 'new-stocktake-btn' },
  { path: '/admin/inventory/ledger', label: '库存流水', crumb: '库存', tabCount: 5 },
  { path: '/admin/inventory/states', label: '异常与边界态', crumb: '库存', tabCount: 5, internal: true, expectAction: false },
  { path: '/admin/marketing/levels', label: '会员等级', crumb: '营销', tabCount: 8, actionTestid: 'level-create-btn' },
  { path: '/admin/marketing/points', label: '积分规则', crumb: '营销', tabCount: 8 },
  { path: '/admin/marketing/exchange-goods', label: '兑换商品', crumb: '营销', tabCount: 8, actionTestid: 'exchange-goods-create-btn' },
  { path: '/admin/marketing/exchanges', label: '兑换记录', crumb: '营销', tabCount: 8, actionTestid: 'exchanges-refresh-btn' },
  { path: '/admin/marketing/coupons', label: '优惠券', crumb: '营销', tabCount: 8, actionTestid: 'coupon-create-btn' },
  { path: '/admin/marketing/coupon-grants', label: '发放与领取', crumb: '营销', tabCount: 8, actionTestid: 'grants-open-grant-btn' },
  { path: '/admin/marketing/ads', label: '弹窗广告', crumb: '营销', tabCount: 8, actionTestid: 'ad-create-btn' },
  { path: '/admin/marketing/community', label: '社区审核', crumb: '营销', tabCount: 8 },
  { path: '/admin/marketing/states', label: '边界说明', crumb: '营销', tabCount: 8, internal: true, expectAction: false },
  { path: '/admin/distribution/rules', label: '佣金配置', crumb: '分销', tabCount: 4, actionTestid: 'rule-refresh-btn' },
  { path: '/admin/distribution', label: '分销员', crumb: '分销', tabCount: 4, actionTestid: 'distributors-refresh-btn' },
  { path: '/admin/distribution/commissions', label: '佣金与结算', crumb: '分销', tabCount: 4, actionTestid: 'commissions-refresh-btn' },
  { path: '/admin/distribution/withdrawals', label: '提现审核', crumb: '分销', tabCount: 4, actionTestid: 'withdrawals-refresh-btn' },
  { path: '/admin/distribution/states', label: '异常与冲突处理', crumb: '分销', tabCount: 4, internal: true, expectAction: false },
  { path: '/admin/decoration', label: '微页面', crumb: '装修', tabCount: 6, actionTestid: 'create-page-btn' },
  { path: '/admin/decoration/nav', label: '底部导航', crumb: '装修', tabCount: 6, actionTestid: 'nav-save-btn' },
  { path: '/admin/decoration/theme', label: '主题', crumb: '装修', tabCount: 6, actionTestid: 'theme-save-btn' },
  { path: '/admin/decoration/shop', label: '店铺信息', crumb: '装修', tabCount: 6, actionTestid: 'shop-save-btn' },
  { path: '/admin/decoration/terms', label: '条款与隐私', crumb: '装修', tabCount: 6, actionTestid: 'terms-publish-btn' },
  { path: '/admin/decoration/consents', label: '同意记录', crumb: '装修', tabCount: 6, actionTestid: 'consents-refresh-btn' },
  { path: '/admin/decoration/states', label: '异常与边界态', crumb: '装修', tabCount: 6, internal: true, expectAction: false },
  { path: '/admin/analytics/overview', label: '经营总览', crumb: '数据', tabCount: 5, actionTestid: 'analytics-refresh' },
  { path: '/admin/analytics/goods', label: '商品与分类', crumb: '数据', tabCount: 5, actionTestid: 'goods-refresh' },
  { path: '/admin/analytics/distributors', label: '分销分析', crumb: '数据', tabCount: 5, actionTestid: 'dist-refresh' },
  { path: '/admin/analytics/users', label: '用户分析', crumb: '数据', tabCount: 5, actionTestid: 'users-refresh' },
  { path: '/admin/analytics/exports', label: '导出中心', crumb: '数据', tabCount: 5, actionTestid: 'exports-refresh' },
  { path: '/admin/analytics/scopes', label: '数据范围', crumb: '数据', tabCount: 5, actionTestid: 'scopes-refresh', internal: true },
  { path: '/admin/analytics/states', label: '批次与对账', crumb: '数据', tabCount: 5, actionTestid: 'states-refresh', internal: true },
  { path: '/admin/settings/account', label: '子账号', crumb: '设置', tabCount: 4, actionTestid: 'account-create-btn' },
  { path: '/admin/settings/role', label: '角色与权限', crumb: '设置', tabCount: 4, expectAction: false },
  { path: '/admin/settings/log', label: '操作日志', crumb: '设置', tabCount: 4, actionTestid: 'log-refresh-btn' },
  { path: '/admin/settings/platform', label: '平台参数', crumb: '设置', tabCount: 4, actionTestid: 'platform-audit-btn' },
];

export async function runNavRedesignE2e(ctx) {
  const {
    browser,
    API,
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

  const contexts = [];
  const pageErrors = [];

  function runSqlRaw(sql, capture = false) {
    const candidates = [process.env.E2E_PSQL_BIN, 'psql', '/usr/lib/postgresql/17/bin/psql', '/home/trae/pg17/usr/lib/postgresql/17/bin/psql'].filter(Boolean);
    let bin = 'psql';
    for (const candidate of candidates) {
      const probe = spawnSync(candidate, ['--version'], { encoding: 'utf8' });
      if (!probe.error && probe.status === 0) {
        bin = candidate;
        break;
      }
    }
    const url = process.env.E2E_DATABASE_URL || process.env.MIGRATION_DATABASE_URL || process.env.DATABASE_URL || 'postgres://postgres:postgres@127.0.0.1:5432/hope_dev';
    const pgLib = '/home/trae/pg17/usr/lib/x86_64-linux-gnu';
    const ld = process.env.LD_LIBRARY_PATH || '';
    const args = [url, '-v', 'ON_ERROR_STOP=1', '-q', ...(capture ? ['-At', '-F', '|'] : []), '-c', sql];
    const out = spawnSync(bin, args, { encoding: 'utf8', env: { ...process.env, LD_LIBRARY_PATH: ld.includes(pgLib) ? ld : `${pgLib}:${ld}` } });
    if (out.status !== 0) throw new Error(`导航改版 e2e SQL 失败：${out.stderr || out.stdout}`);
    return capture ? out.stdout.trim() : out.stdout;
  }

  async function newPage() {
    const context = await browser.newContext({ viewport: { width: 1440, height: 960 } });
    contexts.push(context);
    const page = await context.newPage();
    page.on('pageerror', (err) => pageErrors.push(String(err)));
    return page;
  }

  async function loginViaUi(page, phone, password, hash = '#login') {
    await page.goto(`${ADMIN}/${hash}`, { waitUntil: 'networkidle' });
    await page.waitForSelector('[data-testid="login-phone"]');
    await page.fill('[data-testid="login-phone"]', phone);
    await page.fill('[data-testid="login-password"]', password);
    await page.click('[data-testid="login-submit"]');
    await page.waitForFunction(
      () => !document.querySelector('[data-testid="login-page"]') || Boolean(document.querySelector('[data-testid="change-password-modal"]')),
      { timeout: 20000 },
    );
  }

  async function makeAdminWithPerms(label, permissions) {
    const roleName = `NR${label}${String(Date.now()).slice(-5)}`.slice(0, 14);
    const role = await apiFetch('/admin/settings/roles', 'POST', { name: roleName, permission_codes: permissions });
    assert(role.status === 200 && role.body.id, `导航改版创建角色失败：${JSON.stringify(role.body)}`);
    const phone = uniquePhone('137');
    const acc = await createReadyAccount({ name: `导航${label}`, phone, roleId: role.body.id, password: 'Nav04Pass1' });
    return { ...acc, roleId: role.body.id };
  }

  async function assertTabVisibleAfterTransition(page, visible) {
    await page.waitForFunction(
      (wantVisible) => {
        const pop = document.querySelector('[data-testid="rule-pop"]');
        if (!pop) return false;
        const hidden = getComputedStyle(pop).visibility === 'hidden';
        return wantVisible ? !hidden : hidden;
      },
      visible,
      { timeout: 4000 },
    );
  }

  try {
    // ---------- 1. 功能导航固定首位、登录默认落点、单页签行、品牌与标题同步 ----------
    const page = await newPage();
    const brand0 = await apiJson('/admin/brand');
    const shop0 = { name: (brand0.name || '').trim() || '管理后台', rawName: (brand0.name || '').trim(), logo_url: brand0.logo_url || null };
    await loginViaUi(page, ADMIN_PHONE, ADMIN_PASSWORD, '#login');
    await page.waitForSelector('[data-testid="overview-page"]', { timeout: 15000 });
    await page.waitForFunction((name) => document.title === (name ? `功能导航 · ${name} · 管理后台` : '功能导航 · 管理后台'), shop0.rawName, { timeout: 10000 });

    const navState = await page.evaluate(() => {
      const btns = [...document.querySelectorAll('[data-testid="primary-nav"] .nav-item')];
      const rail = document.querySelector('[data-testid="page-tabs"] .tabs-rail');
      const logo = document.querySelector('[data-testid="brand-logo"]');
      return {
        labels: btns.map((b) => b.textContent.trim()),
        activeFirst: btns[0]?.classList.contains('is-active') && btns[0]?.getAttribute('aria-current') === 'page',
        hasNumber: btns.some((b) => /\d/.test(b.textContent)),
        overviewTabs: document.querySelectorAll('[data-testid="page-tabs"] .tab').length,
        activeTabText: document.querySelector('[data-testid="page-tabs"] .tab.is-active')?.textContent.trim(),
        railH: rail?.getBoundingClientRect().height,
        hasOldTopRight: Boolean(document.querySelector('.admin-top .top-chip, .admin-top .top-right, .admin-top .avatar')),
        logoFallbackSvg: Boolean(logo?.querySelector('svg')) && logo.querySelectorAll('img').length === 0,
      };
    });
    assert(JSON.stringify(navState.labels) === JSON.stringify(['功能导航', '商品', '订单', '用户', '库存', '营销', '分销', '装修', '数据', '设置']), `一级菜单顺序异常：${JSON.stringify(navState.labels)}`);
    assert(!navState.labels.includes('概览'), '一级菜单不得再显示旧名「概览」（G-09 更名功能导航）');
    assert(navState.activeFirst && !navState.hasNumber, '功能导航必须固定首位激活且不显示编号');
    assert(navState.overviewTabs === 1 && navState.activeTabText === '功能导航' && Math.round(navState.railH) === 44, '功能导航单页签行必须保留且高 44px');
    assert(!navState.hasOldTopRight, '顶栏不得再出现业务口径胶囊、时钟或重复头像');
    if (!shop0.logo_url) assert(navState.logoFallbackSvg, '店铺 Logo 缺省时应显示灰底店铺 SVG 占位');
    await auditVisual(page, 'nav-redesign-overview');
    await shootAdmin(page, 'nav-redesign-overview.png');
    pass('功能导航固定首位、登录默认落点、单页签 44px 行保留、顶栏瘦身与品牌/标题同步', await page.title());

    // ---------- 2. 全量顶部页签路由：无大标题、面包屑同行动作、页签数与「?」口径 ----------
    for (const item of TAB_PAGES) {
      if (item.internal) {
        // G-01/A-02：内部验收页默认隐藏，先回到默认隐藏态并断言深链被拦截，再开启「内部验收」进入
        if (await page.locator('[data-testid="internal-nav-group"]').count()) {
          await page.click('[data-testid="internal-access-toggle"]');
          await page.waitForTimeout(300);
        }
        await page.evaluate((p) => { window.location.hash = '#' + p; }, item.path);
        await page.waitForFunction(() => window.location.hash.startsWith('#403'), null, { timeout: 15000 });
        await page.click('[data-testid="internal-access-toggle"]');
        await page.waitForSelector('[data-testid="internal-nav-group"]');
      }
      await page.evaluate((p) => { window.location.hash = '#' + p; }, item.path);
      await page.waitForFunction(
        ({ crumbLabel, activeLabel }) => {
          const crumb = document.querySelector('[data-testid="breadcrumb"] .crumb-current')?.textContent?.trim();
          const active = document.querySelector('[data-testid="page-tabs"] .tab.is-active')?.textContent?.trim();
          const activeOk = activeLabel ? active === activeLabel : true;
          return crumb === crumbLabel && activeOk && Boolean(document.querySelector('.admin-content section.page'));
        },
        { crumbLabel: item.crumb, activeLabel: item.internal ? '' : item.label },
        { timeout: 20000 },
      );
      await page.waitForTimeout(320);
      // 反向断言：多页签模块面包屑不再重复当前页签名（面包屑去重），内部验收页签不出现在模块页签行
      const crumbNow = (await page.locator('[data-testid="breadcrumb"] .crumb-current').innerText()).trim();
      if (item.crumb !== item.label) assert(crumbNow !== item.label, `${item.path} 面包屑不应再重复页签名「${item.label}」`);
      if (item.internal) {
        assert((await page.locator('[data-testid="page-tabs"] .tab', { hasText: item.label }).count()) === 0, `内部验收页签「${item.label}」不得出现在模块页签行`);
        assert((await page.locator(`[data-testid="internal-nav-group"] .nav-item`, { hasText: item.label }).count()) === 1, `内部验收页签「${item.label}」应出现在侧边栏内部验收分组`);
      }
      const info = await page.evaluate((actionTestid) => {
        const top = document.querySelector('[data-testid="admin-topbar"]');
        const topRect = top.getBoundingClientRect();
        const crumbRect = document.querySelector('[data-testid="breadcrumb"]').getBoundingClientRect();
        const specific = actionTestid ? top.querySelector(`[data-testid="${actionTestid}"]`) : null;
        const specRect = specific ? specific.getBoundingClientRect() : null;
        return {
          badHeaders: document.querySelectorAll('.admin-layout .page-head, .admin-layout .page-title, .admin-layout h1').length,
          oldSubnavs: document.querySelectorAll('.mkt-subnav, .an-subnav, .dec-subnav').length,
          tabCount: document.querySelectorAll('[data-testid="page-tabs"] .tab').length,
          activeTabs: document.querySelectorAll('[data-testid="page-tabs"] .tab.is-active').length,
          topButtons: [...top.querySelectorAll('.top-actions button, .top-actions a')].filter((el) => el.getBoundingClientRect().width > 0).length,
          topText: top.innerText,
          hasOldChrome: Boolean(top.querySelector('.top-chip, .top-right, .avatar')),
          crumbCenterY: crumbRect.top + crumbRect.height / 2,
          specRect: specRect ? { x: specRect.x, y: specRect.y, w: specRect.width, h: specRect.height } : null,
          barTop: topRect.top,
          barBottom: topRect.bottom,
          topH: topRect.height,
        };
      }, item.actionTestid || '');

      assert(info.badHeaders === 0, `${item.path} 仍存在页头大标题或 h1：${info.badHeaders}`);
      assert(info.oldSubnavs === 0, `${item.path} 仍存在重复旧子导航`);
      assert(info.tabCount === item.tabCount && info.activeTabs === 1, `${item.path} 页签数/激活数异常：${info.tabCount}/${info.activeTabs}`);
      assert(!info.hasOldChrome && !info.topText.includes('8 小时会话') && !/\d{2}:\d{2}:\d{2}/.test(info.topText), `${item.path} 顶栏仍残留口径胶囊、会话时钟或头像`);
      assert(Math.round(info.topH) === 64, `${item.path} 顶栏高度应为 64px，实测 ${info.topH}`);
      if (item.expectAction !== false) {
        assert(info.topButtons >= 1, `${item.path} 面包屑所在行缺少操作按钮`);
        if (item.actionTestid) {
          assert(info.specRect && info.specRect.w > 0, `${item.path} 操作按钮 ${item.actionTestid} 未并入顶栏`);
          const btnCenterY = info.specRect.y + info.specRect.h / 2;
          assert(Math.abs(btnCenterY - info.crumbCenterY) < 16, `${item.path} 操作按钮与面包屑不在同一行：Δy=${Math.abs(btnCenterY - info.crumbCenterY)}`);
          assert(info.specRect.y >= info.barTop - 1 && info.specRect.y + info.specRect.h <= info.barBottom + 1, `${item.path} 操作按钮超出 64px 顶栏范围`);
        }
      }
      await auditVisual(page, `nav-redesign-tab-${item.path.slice(1).replace(/\//g, '-')}`);
    }
    pass(`全量 ${TAB_PAGES.length} 个页签页面：无页头大标题/旧子导航、面包屑行含操作按钮、页签数正确且字号合规`);

    // 编辑与详情二级子路由同样去掉大标题并把动作放进面包屑行
    const prodList = await apiJson('/admin/products?page=1&page_size=1');
    const editProdId = prodList.items?.[0]?.id;
    assert(editProdId, '缺少商品详情路由验证样本');
    await page.evaluate((p) => { window.location.hash = '#' + p; }, `/admin/product/edit?id=${editProdId}`);
    await page.waitForSelector('[data-testid="top-save-draft"]', { timeout: 20000 });
    const editCheck = await page.evaluate(() => ({
      bad: document.querySelectorAll('.page-head, .page-title').length,
      crumb: document.querySelector('.crumb-current')?.textContent.trim(),
      activeTab: document.querySelector('.page-tabs .tab.is-active')?.textContent.trim(),
    }));
    assert(editCheck.bad === 0 && editCheck.crumb === '商品编辑' && editCheck.activeTab === '商品列表', `商品编辑页头/页签归属异常：${JSON.stringify(editCheck)}`);
    await auditVisual(page, 'nav-redesign-product-edit');

    // 页签默认进入过滤后第一项：点击一级菜单进入其首个页签
    await page.click('[data-testid="nav-menu-distribution"]');
    await page.waitForSelector('[data-testid="dist-rules-page"]');
    assert(await page.locator('.crumb-current').innerText() === '分销', '分销一级入口默认应进入首个页签「佣金配置」，面包屑按去重口径显示模块名');
    assert(await page.locator('[data-testid="page-tabs"] .tab.is-active').innerText() === '佣金配置', '分销一级入口默认页签应为「佣金配置」');
    assert(await page.locator('.crumb-current').innerText() !== '佣金配置', '多页签模块面包屑不得再重复当前页签名');
    pass('编辑子路由无大标题且顶保存入顶栏；一级菜单点击进入首个页签');

    // ---------- 3. 「?」悬浮/焦点/点击/外部点击/Esc 交互与原业务口径完整迁入 ----------
    await page.evaluate(() => { window.location.hash = '#/admin/user'; });
    await page.waitForSelector('[data-testid="user-list-page"]');
    await page.click('[data-testid="rule-btn"]');
    await assertTabVisibleAfterTransition(page, true);
    const userRuleText = await page.textContent('[data-testid="rule-pop"]');
    assert(userRuleText.includes('一个手机号只对应一个主账号') && userRuleText.includes('禁用立即失效登录态') && userRuleText.includes('手机号默认脱敏'), '用户说明段业务口径未完整迁入「?」');
    assert(!userRuleText.includes('HOPE 商城'), '兜底文案不得硬编码 HOPE 商城');
    await page.mouse.move(700, 300);
    await page.waitForTimeout(250);
    await assertTabVisibleAfterTransition(page, true);
    await page.keyboard.press('Escape');
    await assertTabVisibleAfterTransition(page, false);

    await page.hover('[data-testid="rule-btn"]');
    await assertTabVisibleAfterTransition(page, true);
    await page.mouse.move(700, 300);
    await assertTabVisibleAfterTransition(page, false);

    await page.click('[data-testid="rule-btn"]');
    await assertTabVisibleAfterTransition(page, true);
    await page.mouse.click(760, 40);
    await assertTabVisibleAfterTransition(page, false);
    pass('「?」支持点击固定、悬停展开、Esc 与点击外部关闭，原说明段业务口径完整可读');

    // ---------- 4. 页签权限过滤、过滤后单页签行、无概览权限回退首个可访问菜单 ----------
    const mktOnly = await makeAdminWithPerms('营销只读', ['marketing:read']);
    const mktPage = await newPage();
    await loginViaUi(mktPage, mktOnly.phone, mktOnly.password, '#login');
    await mktPage.waitForSelector('[data-page="list"]', { timeout: 20000 });
    await mktPage.waitForTimeout(300);
    const mktNavLabels = await mktPage.locator('[data-testid="primary-nav"] .nav-item').allTextContents();
    assert(JSON.stringify(mktNavLabels) === JSON.stringify(['商品', '营销', '设置']), `营销只读账号可见一级菜单异常：${JSON.stringify(mktNavLabels)}`);
    assert((await mktPage.locator('[data-testid="nav-menu-overview"]').count()) === 0, '无概览权限时一级菜单不应显示概览');
    const prodTabs = await mktPage.locator('[data-testid="page-tabs"] .tab').allTextContents();
    assert(JSON.stringify(prodTabs) === JSON.stringify(['商品列表', '分类管理']), `无素材权限账号商品页签过滤异常：${JSON.stringify(prodTabs)}`);
    await auditVisual(mktPage, 'nav-redesign-readonly-product-tabs');

    await mktPage.goto(`${ADMIN}/#/admin/overview`, { waitUntil: 'networkidle' });
    await mktPage.waitForFunction(() => !window.location.hash.includes('/admin/overview') && document.querySelector('[data-page="list"]'), { timeout: 15000 });
    assert((await mktPage.locator('[data-testid="overview-page"]').count()) === 0, '无概览权限直达概览路由必须回退首个可访问菜单而非渲染概览');
    assert(!mktPage.url().includes('403'), '无概览权限回退不应进入 403 页');

    await mktPage.click('[data-testid="nav-menu-marketing"]');
    await mktPage.waitForSelector('[data-testid="marketing-levels-page"]');
    const mktTabLabels = await mktPage.locator('[data-testid="page-tabs"] .tab').allTextContents();
    assert(mktTabLabels.length === 8 && mktTabLabels[0] === '会员等级' && !mktTabLabels.includes('边界说明'), `marketing:read 应保留 8 个只读页签且不含内部验收页签：${JSON.stringify(mktTabLabels)}`);
    assert((await mktPage.locator('[data-testid="level-create-btn"]').count()) === 0, 'marketing:read 只读角色不应出现新增等级操作按钮');
    await auditVisual(mktPage, 'nav-redesign-readonly-marketing-tabs');
    pass('页签按权限过滤（只读账号商品少页签、营销只读 8 签且写按钮隐藏、内部验收页签不入行），无功能导航权限登录与深链均回退首个可访问菜单');

    const expOnly = await makeAdminWithPerms('仅导出', ['analytics:export']);
    const expPage = await newPage();
    await loginViaUi(expPage, expOnly.phone, expOnly.password, '#login');
    await expPage.click('[data-testid="nav-menu-analytics"]');
    await expPage.waitForSelector('[data-testid="analytics-exports-page"]', { timeout: 15000 });
    const expTabs = await expPage.locator('[data-testid="page-tabs"] .tab').allTextContents();
    assert(JSON.stringify(expTabs) === JSON.stringify(['导出中心']), `仅 analytics:export 账号数据分析应只剩导出中心页签：${JSON.stringify(expTabs)}`);
    assert(!(await expPage.isDisabled('[data-testid="export-create-btn"]')), '仅 analytics:export 账号导出创建按钮不应禁用');
    await auditVisual(expPage, 'nav-redesign-filtered-single-tab');
    pass('过滤后仅剩 1 个页签时保留页签行并默认进入过滤后第一项（仅导出权限直达导出中心）');

    // ---------- 5. 营销 9 项与装修 7 项页签溢出：步进箭头、更多菜单、Esc/外点关闭、恢复 ----------
    async function verifyOverflow(modulePath, tabLabels, narrowWidth, pickPath, pickLabel) {
      await page.evaluate((p) => { window.location.hash = '#' + p; }, modulePath);
      await page.waitForFunction((labels) => {
        const tabs = [...document.querySelectorAll('[data-testid="page-tabs"] .tab')].map((t) => t.textContent.trim());
        return JSON.stringify(tabs) === JSON.stringify(labels);
      }, tabLabels, { timeout: 15000 });
      assert((await page.locator('[data-testid="tabs-more"]').count()) === 0 && (await page.locator('[data-testid="tabs-prev"]').count()) === 0, '1440 常态下不应出现溢出箭头或「更多」');
      const naturalWidth = await page.evaluate(() => {
        const vp = document.querySelector('[data-testid="tabs-viewport"]');
        return vp.scrollWidth <= vp.clientWidth + 2;
      });
      assert(naturalWidth, '1440 常态页签总宽不应超出可用宽度');

      await page.evaluate((w) => {
        const root = document.querySelector('[data-testid="page-tabs"]');
        root.style.width = `${w}px`;
        root.style.maxWidth = `${w}px`;
      }, narrowWidth);
      await page.waitForSelector('[data-testid="tabs-more"]', { timeout: 5000 });
      assert(await page.isDisabled('[data-testid="tabs-prev"]'), '初始 scrollLeft=0 时向左箭头应禁用');
      assert(!(await page.isDisabled('[data-testid="tabs-next"]')), '存在右侧隐藏页签时向右箭头应可用');
      const wrapMode = await page.evaluate(() => getComputedStyle(document.querySelector('.tabs-track')).flexWrap);
      assert(wrapMode === 'nowrap', '页签轨道必须单行不折行');

      const vp = page.locator('[data-testid="tabs-viewport"]');
      const before = await vp.evaluate((el) => el.scrollLeft);
      await page.click('[data-testid="tabs-next"]');
      await page.waitForFunction((prev) => document.querySelector('[data-testid="tabs-viewport"]').scrollLeft > prev + 80, before, { timeout: 5000 });
      const afterNext = await vp.evaluate((el) => el.scrollLeft);

      await page.click('[data-testid="tabs-more"]');
      await page.waitForSelector('[data-testid="tabs-more-menu"]');
      const menuLabels = await page.locator('[data-testid="tabs-more-menu"] .more-item').allTextContents();
      const cleanLabels = menuLabels.map((t) => t.trim());
      assert(cleanLabels.length === tabLabels.length && JSON.stringify(cleanLabels) === JSON.stringify(tabLabels), `「更多」列表应含全部可见页签且无多余项：${JSON.stringify(cleanLabels)}`);
      assert((await page.getAttribute('[data-testid="tabs-more"]', 'aria-expanded')) === 'true', '打开更多菜单后 aria-expanded 应为 true');

      await page.click(`[data-testid="tabs-more-menu"] .more-item[data-tab-path="${pickPath}"]`);
      await page.waitForFunction((label) => document.querySelector('[data-testid="page-tabs"] .tab.is-active')?.textContent.trim() === label, pickLabel, { timeout: 15000 });
      assert((await page.locator('[data-testid="tabs-more-menu"]').count()) === 0, '从「更多」选择页签后菜单应关闭');
      await page.waitForTimeout(450);
      const centeredVisible = await page.evaluate(() => {
        const vpEl = document.querySelector('[data-testid="tabs-viewport"]').getBoundingClientRect();
        const tabEl = document.querySelector('[data-testid="page-tabs"] .tab.is-active').getBoundingClientRect();
        return tabEl.left >= vpEl.left - 2 && tabEl.right <= vpEl.right + 2;
      });
      assert(centeredVisible, '「更多」选中页签后激活项应滚入可视区');
      assert(!(await page.isDisabled('[data-testid="tabs-prev"]')), '向右定位后向左箭头应恢复可用');
      const beforePrev = await vp.evaluate((el) => el.scrollLeft);
      assert(beforePrev >= afterNext && beforePrev > 0, '居中定位后滚动位置应大于初始向右步进位置');
      await page.click('[data-testid="tabs-prev"]');
      await page.waitForFunction((prev) => document.querySelector('[data-testid="tabs-viewport"]').scrollLeft < prev - 40, beforePrev, { timeout: 5000 });

      await page.click('[data-testid="tabs-more"]');
      await page.waitForSelector('[data-testid="tabs-more-menu"]');
      await page.keyboard.press('Escape');
      await page.waitForSelector('[data-testid="tabs-more-menu"]', { state: 'detached' });
      await page.click('[data-testid="tabs-more"]');
      await page.waitForSelector('[data-testid="tabs-more-menu"]');
      await page.click('[data-testid="breadcrumb"]');
      await page.waitForSelector('[data-testid="tabs-more-menu"]', { state: 'detached' });

      await page.evaluate(() => {
        const root = document.querySelector('[data-testid="page-tabs"]');
        root.style.width = '';
        root.style.maxWidth = '';
      });
      await page.waitForSelector('[data-testid="tabs-more"]', { state: 'detached', timeout: 5000 });
      await auditVisual(page, `nav-redesign-overflow-${tabLabels.length}`);
    }

    await verifyOverflow(
      '/admin/marketing/levels',
      ['会员等级', '积分规则', '兑换商品', '兑换记录', '优惠券', '发放与领取', '弹窗广告', '社区审核'],
      520,
      '/admin/marketing/community',
      '社区审核',
    );
    pass('营销 8 个页签（内部验收页签不入行）：常态不溢出；收窄后步进箭头、更多菜单定位、Esc/外点关闭与恢复常态全部生效');

    await verifyOverflow(
      '/admin/decoration',
      ['微页面', '底部导航', '主题', '店铺信息', '条款与隐私', '同意记录'],
      400,
      '/admin/decoration/shop',
      '店铺信息',
    );
    pass('装修 6 个页签：常态不溢出；收窄后箭头步进与 6 项更多菜单切换页签生效');

    // ---------- 6. 用户列表头像：已同步原图、默认 URL 占位、空 URL/加载失败兜底 ----------
    const baseUserNo = 910000 + (Date.now() % 60000);
    let userNos = [];
    for (let tries = 0; tries < 50; tries++) {
      const cand = [0, 1, 2].map((i) => `U${String(baseUserNo + tries * 3 + i).slice(-6)}`);
      const existing = runSqlRaw(`SELECT count(*) FROM "user" WHERE user_no IN ('${cand.join("','")}')`, true);
      if (Number(existing) === 0) {
        userNos = cand;
        break;
      }
    }
    assert(userNos.length === 3, '无法分配头像测试唯一 user_no');
    const stamp = Date.now();
    const customAvatarUrl = `${ADMIN}/seed/cat-bag.png`;
    runSqlRaw(`
      INSERT INTO "user" (user_no, nickname, avatar_url, phone_cipher, phone_hash, phone_masked, registered_at)
      VALUES
        ('${userNos[0]}', '头像夹具同步${stamp}', '${customAvatarUrl}', 'nav04-e2e', '${String(stamp).slice(-10)}01', '138****9101', now() + interval '1 second'),
        ('${userNos[1]}', '头像夹具默认${stamp}', '/assets/default-avatar.png', 'nav04-e2e', '${String(stamp).slice(-10)}02', '138****9102', now() + interval '1 second'),
        ('${userNos[2]}', '头像夹具坏链${stamp}', 'http://127.0.0.1:9/avatar-missing.png', 'nav04-e2e', '${String(stamp).slice(-10)}03', '138****9103', now() + interval '1 second');
    `);
    const fixtureUsers = runSqlRaw(`SELECT id, avatar_url FROM "user" WHERE user_no IN ('${userNos.join("','")}') ORDER BY user_no`, true)
      .split('\n').map((line) => line.split('|'));
    const ids = fixtureUsers.map((r) => Number(r[0]));
    assert(ids.length === 3 && ids.every(Number.isFinite), '读取头像测试用户 ID 失败');

    const adminList = await apiJson(`/admin/users?keyword=${encodeURIComponent(`头像夹具`)}&page=1&page_size=20`);
    const flagged = adminList.items.filter((u) => ids.includes(u.id));
    assert(flagged.length === 3, '用户列表接口未返回 3 个头像测试用户');
    const byId = Object.fromEntries(flagged.map((u) => [u.id, u]));
    assert(byId[ids[0]].avatar_is_default === false && byId[ids[1]].avatar_is_default === true && byId[ids[2]].avatar_is_default === false, '后端 avatar_is_default 标记与夹具不符');

    await page.goto(`${ADMIN}/#/admin/user?keyword=${encodeURIComponent('头像夹具')}`, { waitUntil: 'networkidle' });
    await page.waitForSelector(`[data-testid="user-row-${ids[0]}"]`);
    await page.waitForFunction((id) => {
      const img = document.querySelector(`[data-testid="user-row-${id}"] [data-testid="user-avatar-img"]`);
      return Boolean(img && img.complete && img.naturalWidth > 0);
    }, ids[0], { timeout: 10000 });
    await page.waitForFunction((id) => {
      const cell = document.querySelector(`[data-testid="user-row-${id}"] [data-testid="user-avatar"]`);
      return cell && cell.getAttribute('data-avatar-state') === 'default' && cell.querySelectorAll('img').length === 0 && cell.querySelectorAll('svg').length === 1;
    }, ids[2], { timeout: 10000 });

    const avatarAudit = await page.evaluate(({ a, b, c }) => {
      const cell = (id) => document.querySelector(`[data-testid="user-row-${id}"] [data-testid="user-avatar"]`);
      const ca = cell(a), cb = cell(b), cc = cell(c);
      const ra = ca.getBoundingClientRect(), rb = cb.getBoundingClientRect();
      const imgA = ca.querySelector('img');
      return {
        aState: ca.getAttribute('data-avatar-state'), aImgs: ca.querySelectorAll('img').length,
        aSrc: imgA?.getAttribute('src'), aAlt: imgA?.getAttribute('alt'), aText: ca.textContent.trim(),
        aW: ra.width, aH: ra.height, aFit: imgA ? getComputedStyle(imgA).objectFit : '', aRadius: getComputedStyle(ca).borderRadius,
        bState: cb.getAttribute('data-avatar-state'), bImgs: cb.querySelectorAll('img').length, bSvgs: cb.querySelectorAll('svg').length, bText: cb.textContent.trim(), bW: rb.width, bH: rb.height, bBg: getComputedStyle(cb).backgroundImage + getComputedStyle(cb).backgroundColor,
        cState: cc.getAttribute('data-avatar-state'), cImgs: cc.querySelectorAll('img').length, cSvgs: cc.querySelectorAll('svg').length, cText: cc.textContent.trim(),
      };
    }, { a: ids[0], b: ids[1], c: ids[2] });
    assert(avatarAudit.aState === 'custom' && avatarAudit.aImgs === 1 && avatarAudit.aSrc === customAvatarUrl && avatarAudit.aAlt === '' && avatarAudit.aText === '', '已同步头像应渲染装饰性原图且不带昵称首字');
    assert(Math.round(avatarAudit.aW) === 36 && Math.round(avatarAudit.aH) === 36 && avatarAudit.aFit === 'cover', '列表头像应为 36×36 cover 居中裁切');
    assert(avatarAudit.bState === 'default' && avatarAudit.bImgs === 0 && avatarAudit.bSvgs === 1 && avatarAudit.bText === '' && Math.round(avatarAudit.bW) === 36, '默认头像 URL（avatar_is_default=true）必须显示灰底 SVG 人像而非图片或首字');
    assert(avatarAudit.bBg.length > 3 && !avatarAudit.bBg.includes('rgba(0, 0, 0, 0)'), '默认头像必须为灰底');
    assert(avatarAudit.cState === 'default' && avatarAudit.cImgs === 0 && avatarAudit.cSvgs === 1 && avatarAudit.cText === '', '头像加载失败必须回落同一灰底 SVG 人像占位');
    assert(await page.locator('[data-testid="page-tabs"] .tab').count() === 2, '超管用户模块应展示「用户列表 | 用户标签」双页签且保留页签行');
    await auditVisual(page, 'nav-redesign-user-avatars');
    await shootAdmin(page, 'nav-redesign-user-avatars.png');
    pass('用户列表头像：已同步 36×36 cover 原图、默认头像/空 URL/坏链统一灰底人像 SVG 占位且不显示首字');
    runSqlRaw(`DELETE FROM "user" WHERE id IN (${ids.join(',')});`);

    // ---------- 7. 店铺品牌读取契约、保存联动、标题格式与接口失败兜底 ----------
    await page.goto(`${ADMIN}/#/admin/decoration/shop`, { waitUntil: 'networkidle' });
    await page.waitForSelector('[data-testid="shop-save-btn"]');
    await page.waitForFunction((name) => document.querySelector('[data-testid="brand-name"]')?.textContent === name, shop0.name, { timeout: 10000 });
    assert(await page.title() === `店铺信息 · ${shop0.name} · 管理后台`, `店铺页标题异常：${await page.title()}`);

    const newShopName = `严选品牌测试${String(Date.now()).slice(-5)}`;
    await page.fill('[data-testid="shop-name-input"]', newShopName);
    await page.waitForTimeout(200);
    assert((await page.textContent('[data-testid="brand-name"]')) === shop0.name, '未保存的店铺名称输入不应改变侧栏品牌');
    await page.click('[data-testid="top-actions"] [data-testid="shop-save-btn"]');
    await page.waitForSelector('[data-testid="shop-save-success"]', { timeout: 15000 });
    await page.waitForFunction((name) => document.querySelector('[data-testid="brand-name"]')?.textContent === name && document.title === `店铺信息 · ${name} · 管理后台`, newShopName, { timeout: 10000 });
    const publicAfterSave = await fetch(`${API}/api/shop`).then((r) => r.json());
    assert(publicAfterSave.name === newShopName, '保存后公开只读接口未立即返回新店铺名称');
    pass('店铺信息保存后实时同步侧栏品牌与浏览器标题（未保存输入不影响品牌）');

    // 恢复原始店铺资料
    const restore = await apiFetch('/admin/shop', 'PATCH', {
      name: shop0.name,
      logo_asset_id: shop0.logo_asset_id,
      logo_url: shop0.logo_url || undefined,
      intro: shop0.intro,
      service_phone: shop0.service_phone,
      business_hours: shop0.business_hours,
    });
    assert(restore.status === 200, `恢复原始店铺资料失败：${restore.status}`);

    // 契约读取 Logo 正常渲染与接口异常统一兜底（不回落「HOPE 商城」）
    const contractLogoUrl = `${ADMIN}/seed/cat-coat.png`;
    await page.goto(`${ADMIN}/#/admin/overview`, { waitUntil: 'networkidle' });
    await page.waitForSelector('[data-testid="overview-refresh-btn"]');
    await page.route('**/admin/brand', async (route) => {
      await route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ configured: true, name: '契约品牌店', logo_url: contractLogoUrl }) });
    });
    await page.click('[data-testid="overview-refresh-btn"]');
    await page.waitForFunction(() => document.querySelector('[data-testid="brand-name"]')?.textContent === '契约品牌店' && Boolean(document.querySelector('[data-testid="brand-logo-img"]')), { timeout: 8000 });
    await page.waitForFunction(() => {
      const img = document.querySelector('[data-testid="brand-logo-img"]');
      return img && img.complete && img.naturalWidth > 0;
    }, { timeout: 8000 });
    assert(await page.title() === '功能导航 · 契约品牌店 · 管理后台', '契约品牌读取后浏览器标题未同步');
    await page.unroute('**/admin/brand');

    await page.route('**/admin/brand', async (route) => {
      await route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ configured: false, name: null, logo_url: null }) });
    });
    await page.click('[data-testid="overview-refresh-btn"]');
    await page.waitForFunction(() => document.querySelector('[data-testid="brand-name"]')?.textContent === '管理后台' && document.title === '功能导航 · 管理后台', { timeout: 8000 });
    const fallbackLogo = await page.evaluate(() => {
      const el = document.querySelector('[data-testid="brand-logo"]');
      return { imgs: el.querySelectorAll('img').length, svgs: el.querySelectorAll('svg').length, cls: el.className };
    });
    assert(fallbackLogo.imgs === 0 && fallbackLogo.svgs === 1 && fallbackLogo.cls.includes('fallback'), '接口未配置兜底必须为灰底店铺 SVG 占位');
    await page.unroute('**/admin/brand');
    await page.route('**/admin/brand', async (route) => {
      await route.fulfill({ status: 503, contentType: 'application/json', body: JSON.stringify({ code: 'UNAVAILABLE' }) });
    });
    await page.click('[data-testid="overview-refresh-btn"]');
    await page.waitForFunction(() => document.querySelector('[data-testid="brand-name"]')?.textContent === '管理后台' && document.title === '功能导航 · 管理后台', { timeout: 8000 });
    await page.unroute('**/admin/brand');
    await page.click('[data-testid="overview-refresh-btn"]');
    await page.waitForFunction((name) => document.querySelector('[data-testid="brand-name"]')?.textContent === name, shop0.name, { timeout: 8000 });
    pass('品牌只读接口契约字段读取、Logo 原图渲染与接口失败统一兜底（标题回落「当前页 · 管理后台」）');

    assert(pageErrors.length === 0, `导航改版 e2e 出现未捕获页面异常：${pageErrors.join(' | ')}`);
    pass('导航改版全程浏览器未捕获异常为 0、字体规范 fontViolations=0');
  } finally {
    for (const c of contexts) await c.close().catch(() => {});
  }
}
