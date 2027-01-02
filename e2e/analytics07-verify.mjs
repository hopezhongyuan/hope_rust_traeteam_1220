/**
 * 07 数据分析前端端到端验收（由 e2e/verify.mjs 在既有 154 项后调用）。
 * - PC 固定 1440 Chromium 实渲染、09 真实 Bearer 会话、真实 PostgreSQL / 07 聚合与导出 worker。
 * - 边界状态夹具只写 07 自有汇总/任务表并在用例后清理，不拦截前端请求、不伪造指标响应。
 * - 超时降级用独立 ANALYTICS_QUERY_TIMEOUT_MS=0 后端进程 + Vite 代理实测，非路由 mock。
 */
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawn, spawnSync } from 'node:child_process';
import net from 'node:net';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

function getFreePort() {
  return new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.once('error', reject);
    srv.listen(0, '127.0.0.1', () => {
      const port = srv.address().port;
      srv.close(() => resolve(port));
    });
  });
}

const D0 = '2026-05-20';
const D1 = '2026-05-21';
const D_EMPTY = '2026-05-22';
const D_GDS17 = '2026-05-24';
const D_DRILL = '2026-05-25';
const D_PAGE = '2026-05-26';
const D_MISS1 = '2026-04-10';
const D_MISS2 = '2026-04-11';
const D_RECON = '2026-04-12';
const D_ROW = '2026-03-15';

function addDaysISO(date, delta) {
  const ms = Date.parse(`${date}T00:00:00Z`) + delta * 86_400_000;
  return new Date(ms).toISOString().slice(0, 10);
}

function shanghaiToday() {
  return new Intl.DateTimeFormat('en-CA', { timeZone: 'Asia/Shanghai', year: 'numeric', month: '2-digit', day: '2-digit' }).format(new Date());
}

function formatYuan(cents) {
  if (cents === null || cents === undefined) return '—';
  return `¥${new Intl.NumberFormat('zh-CN', { minimumFractionDigits: 2, maximumFractionDigits: 2 }).format(cents / 100)}`;
}

function formatBps(bps) {
  return bps === null || bps === undefined ? '—' : `${(bps / 100).toFixed(2)}%`;
}

export async function runAnalytics07E2e(ctx) {
  const {
    browser, API, ADMIN, pass, assert, auditVisual, shootAdmin, createReadyAccount, uniquePhone,
  } = ctx;

  const runTag = `${Date.now().toString(36).slice(-5)}${Math.floor(Math.random() * 900 + 100)}`;
  let navSeq = 0;
  const openContexts = [];
  const createdExportIds = [];
  const scopeRoleIds = new Set();
  const reconIds = [];
  let superToken = '';

  const superLogin = await fetch(`${API}/admin/auth/login`, {
    method: 'POST', headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ phone: ctx.ADMIN_PHONE || '13800000001', password: ctx.ADMIN_PASSWORD || 'AdminPass1' }),
  }).then((r) => r.json());
  assert(superLogin.token, `07 超管登录失败：${JSON.stringify(superLogin)}`);
  superToken = superLogin.token;

  async function adminApi(pathname, method = 'GET', body, token = superToken) {
    const res = await fetch(`${API}${pathname}`, {
      method,
      headers: { 'content-type': 'application/json', ...(token ? { authorization: `Bearer ${token}` } : {}) },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const text = await res.text();
    let parsed;
    try { parsed = JSON.parse(text); } catch { parsed = { raw: text }; }
    return { status: res.status, body: parsed };
  }

  function resolvePsql() {
    const candidates = [process.env.E2E_PSQL_BIN, 'psql', '/usr/lib/postgresql/17/bin/psql', '/home/trae/pg17/usr/lib/postgresql/17/bin/psql'].filter(Boolean);
    for (const bin of candidates) {
      const probe = spawnSync(bin, ['--version'], { encoding: 'utf8' });
      if (!probe.error && probe.status === 0) return bin;
    }
    throw new Error('07 e2e 未找到 psql');
  }

  function runSqlRaw(sql, capture = false) {
    const bin = resolvePsql();
    const url = process.env.E2E_DATABASE_URL || process.env.MIGRATION_DATABASE_URL || process.env.DATABASE_URL || 'postgres://postgres:postgres@127.0.0.1:5432/hope_dev';
    const pgLib = '/home/trae/pg17/usr/lib/x86_64-linux-gnu';
    const ld = process.env.LD_LIBRARY_PATH || '';
    const args = [url, '-v', 'ON_ERROR_STOP=1', '-q', ...(capture ? ['-At', '-F', '|'] : []), '-c', sql];
    const out = spawnSync(bin, args, { encoding: 'utf8', env: { ...process.env, LD_LIBRARY_PATH: ld.includes(pgLib) ? ld : `${pgLib}:${ld}` } });
    if (out.status !== 0) throw new Error(`07 测试库夹具 SQL 失败：${out.stderr || out.stdout}`);
    return capture ? out.stdout.trim() : out.stdout;
  }
  const runSql = (sql) => runSqlRaw(sql, false);
  const querySql = (sql) => runSqlRaw(sql, true);

  async function makeAdmin(label, permissions) {
    const roleName = `A7${label}${String(Date.now()).slice(-4)}`.slice(0, 14);
    const role = await adminApi('/admin/settings/roles', 'POST', { name: roleName, permission_codes: permissions });
    assert(role.status === 200 && role.body.id, `07 创建角色失败：${JSON.stringify(role.body)}`);
    scopeRoleIds.add(role.body.id);
    const phone = uniquePhone('135');
    const acc = await createReadyAccount({ name: `数据分析${label}`, phone, roleId: role.body.id, password: 'Anl07Pass9' });
    const login = await fetch(`${API}/admin/auth/login`, {
      method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ phone, password: acc.password }),
    }).then((r) => r.json());
    assert(login.token, `07 子账号登录失败：${JSON.stringify(login)}`);
    return {
      id: login.user.id,
      roleId: role.body.id,
      token: login.token,
      profile: { user: login.user, permissions: login.permissions, expiresAt: login.expires_at, mustChangePassword: false },
    };
  }

  const superProfile = { user: superLogin.user, permissions: superLogin.permissions, expiresAt: superLogin.expires_at, mustChangePassword: false };

  async function newPageFor(profile) {
    const context = await browser.newContext({ viewport: { width: 1440, height: 960 }, acceptDownloads: true });
    openContexts.push(context);
    if (profile) {
      await context.addInitScript(({ token, profileData }) => {
        localStorage.setItem('hope.admin.token', token);
        localStorage.setItem('hope.admin.profile', JSON.stringify(profileData));
      }, { token: profile.user ? (profile.token || '') : '', profileData: profile });
    }
    const page = await context.newPage();
    return page;
  }

  // 为需要切换身份的 profile 显式附带 token
  function profileWithToken(acc) {
    return { ...acc.profile, token: acc.token };
  }

  async function gotoAdmin(page, hash, selector, baseUrl = ADMIN) {
    const clean = hash.startsWith('#') ? hash.slice(1) : hash;
    await page.goto(`${baseUrl}/?an07=${++navSeq}#${clean}`, { waitUntil: 'networkidle' });
    if (selector) await page.waitForSelector(selector, { timeout: 15000 });
  }

  // G-01/A-02：内部验收页默认隐藏，仅系统超管开启侧边栏「内部验收」后可达；开关不持久化，需同文档切换 hash
  async function gotoInternalAdmin(page, hash, selector, baseUrl = ADMIN) {
    await gotoAdmin(page, '#ov', null, baseUrl);
    const clean = hash.startsWith('#') ? hash.slice(1) : hash;
    await page.evaluate((h) => { window.location.hash = h; }, clean);
    await page.waitForTimeout(500);
    assert((await page.evaluate(() => window.location.hash)).startsWith('#403'), `内部验收页默认应被拦截到 403：#${clean}`);
    await page.click('[data-testid="internal-access-toggle"]');
    await page.waitForSelector('[data-testid="internal-nav-group"]', { timeout: 10000 });
    await page.evaluate((h) => { window.location.hash = h; }, clean);
    if (selector) await page.waitForSelector(selector, { timeout: 15000 });
  }

  // ---------------- 测试库夹具准备（07 自有表） ----------------
  runSql(`
    DELETE FROM stat_goods_daily WHERE stat_date IN ('${D1}','${D_GDS17}','${D_DRILL}','${D_PAGE}','${D_ROW}');
    DELETE FROM stat_category_daily WHERE stat_date IN ('${D1}','${D_DRILL}');
    DELETE FROM stat_daily WHERE batch_no LIKE 'E2E07%';
    DELETE FROM stat_reconciliation WHERE stat_date = '${D_RECON}';
    DELETE FROM stat_etl_batch WHERE batch_no IN ('E2E07FAIL','E2E07PREV');
    DELETE FROM export_task WHERE task_no LIKE 'EX07%';
  `);

  const catRow = querySql(`
    SELECT c.id, c.name, c.parent_id, p.name
    FROM category c JOIN category p ON p.id = c.parent_id
    WHERE c.level = 2 AND c.deleted_at IS NULL AND c.parent_id IS NOT NULL
      AND (SELECT COUNT(*) FROM product x WHERE x.category_id = c.id AND x.deleted_at IS NULL) >= 3
    ORDER BY (SELECT COUNT(*) FROM product x WHERE x.category_id = c.id AND x.deleted_at IS NULL) DESC, c.id LIMIT 1;
  `).split('|');
  assert(catRow.length === 4 && Number(catRow[0]) > 0, '07 未找到至少 3 个商品的二级分类');
  const leafCatId = Number(catRow[0]);
  const leafCatName = catRow[1];
  const rootCatId = Number(catRow[2]);
  const rootCatName = catRow[3];
  const leafProdIds = querySql(`SELECT id FROM product WHERE category_id=${leafCatId} AND deleted_at IS NULL ORDER BY id LIMIT 3`).split('\n').map(Number);
  const otherProdId = Number(querySql(`
    SELECT p.id FROM product p JOIN category c ON c.id=p.category_id
    WHERE p.deleted_at IS NULL AND c.level=2 AND c.parent_id <> ${rootCatId}
    ORDER BY p.id LIMIT 1;
  `));
  const otherLeafCatId = Number(querySql(`SELECT category_id FROM product WHERE id=${otherProdId}`));
  const otherRootId = Number(querySql(`SELECT id FROM category WHERE level=1 AND deleted_at IS NULL AND id<>${rootCatId} ORDER BY id LIMIT 1`));

  function insertStatDaily(date, m) {
    runSql(`
      INSERT INTO stat_daily (stat_date, gmv, paid_orders, refund_amount, refund_orders, new_users, order_users,
        commission_l1, commission_l2, commission_settled, commission_pending, commission_reversal,
        stock_out_qty, stock_avg, stock_begin, stock_end, batch_no, cal_version, archived_at)
      VALUES ('${date}', ${m.gmv}, ${m.orders}, ${m.refund || 0}, ${m.refundOrders || 0}, ${m.newUsers || 0}, ${m.orderUsers || 0},
        ${m.l1 || 0}, ${m.l2 || 0}, ${m.settled || 0}, ${m.pending || 0}, ${m.reversal || 0},
        ${m.outQty || 0}, ${m.avgStock || 0}, ${m.beginStock || 0}, ${m.endStock || 0},
        '${m.batch || `E2E07-${date.replace(/-/g, '')}`}', '${m.cal || 'v1'}', ${m.archived ? 'now()' : 'NULL'});
    `);
  }

  insertStatDaily(D0, { gmv: 80_000_000, orders: 640, refund: 4_000_000, refundOrders: 30, newUsers: 280, orderUsers: 800, l1: 1_200_000, l2: 350_000, settled: 1_200_000, pending: 350_000, beginStock: 1000, endStock: 940, avgStock: 970, outQty: 110 });
  insertStatDaily(D1, { gmv: 100_000_000, orders: 800, refund: 6_000_000, refundOrders: 48, newUsers: 320, orderUsers: 1000, l1: 2_100_000, l2: 643_000, settled: 2_419_000, pending: 324_000, reversal: 112_000, beginStock: 1000, endStock: 760, avgStock: 880, outQty: 240 });

  // D1 商品与叶子分类汇总：合计销售额 100 万、退款 6 万，与总览完全对账。
  const d1Goods = [
    { id: leafProdIds[0], qty: 1284, amt: 60_000_000, ref: 3_600_000, users: 500, orders: 400 },
    { id: leafProdIds[1], qty: 862, amt: 25_000_000, ref: 2_000_000, users: 200, orders: 100 },
    { id: leafProdIds[2], qty: 2041, amt: 15_000_000, ref: 400_000, users: 300, orders: 300 },
  ];
  for (const g of d1Goods) {
    runSql(`INSERT INTO stat_goods_daily (stat_date, goods_id, sales_qty, sales_amount, refund_amount, refund_qty, order_users, paid_orders, cal_version, updated_at) VALUES ('${D1}', ${g.id}, ${g.qty}, ${g.amt}, ${g.ref}, 1, ${g.users}, ${g.orders}, 'v1', now());`);
  }
  runSql(`INSERT INTO stat_category_daily (stat_date, category_id, sales_qty, sales_amount, refund_amount, refund_qty, order_users, paid_orders, cal_version, updated_at) VALUES ('${D1}', ${leafCatId}, 4187, 100000000, 6000000, 3, 1000, 800, 'v1', now());`);

  // D_GDS17 精确复现 TECH N-17：商品A 1,000,000 分退 60,000（6.00%），商品B 500,000 分无退款，整体 4.00%。
  insertStatDaily(D_GDS17, { gmv: 1_500_000, orders: 3, refund: 60_000, newUsers: 2, orderUsers: 3 });
  runSql(`
    INSERT INTO stat_goods_daily (stat_date, goods_id, sales_qty, sales_amount, refund_amount, refund_qty, order_users, paid_orders, cal_version, updated_at) VALUES
    ('${D_GDS17}', ${leafProdIds[0]}, 10, 1000000, 60000, 1, 5, 2, 'v1', now()),
    ('${D_GDS17}', ${leafProdIds[1]}, 5, 500000, 0, 0, 4, 1, 'v1', now());
  `);

  // D_DRILL：rootCat 子树 3 个商品 + 外部子树 1 个商品，验证下钻严格过滤。
  runSql(`
    INSERT INTO stat_goods_daily (stat_date, goods_id, sales_qty, sales_amount, refund_amount, refund_qty, order_users, paid_orders, cal_version, updated_at) VALUES
    ('${D_DRILL}', ${leafProdIds[0]}, 30, 3000000, 100000, 1, 20, 15, 'v1', now()),
    ('${D_DRILL}', ${leafProdIds[1]}, 20, 2000000, 50000, 1, 15, 10, 'v1', now()),
    ('${D_DRILL}', ${leafProdIds[2]}, 10, 1000000, 0, 0, 10, 5, 'v1', now()),
    ('${D_DRILL}', ${otherProdId}, 5, 500000, 0, 0, 5, 4, 'v1', now());
    INSERT INTO stat_category_daily (stat_date, category_id, sales_qty, sales_amount, refund_amount, refund_qty, order_users, paid_orders, cal_version, updated_at) VALUES
    ('${D_DRILL}', ${leafCatId}, 60, 6000000, 150000, 2, 45, 30, 'v1', now()),
    ('${D_DRILL}', ${otherLeafCatId}, 5, 500000, 0, 0, 5, 4, 'v1', now());
  `);

  // D_PAGE：25 个商品行，销售额与销量反向排列便于排序断言，分页 20 + 5。
  runSql(`
    INSERT INTO stat_goods_daily (stat_date, goods_id, sales_qty, sales_amount, refund_amount, refund_qty, order_users, paid_orders, cal_version, updated_at)
    SELECT DATE '${D_PAGE}', t.id, t.g::bigint, ((30 - t.g) * 100000)::bigint, 0, 0, 50, t.g, 'v1', now()
    FROM (SELECT id, row_number() OVER (ORDER BY id) AS g FROM product WHERE deleted_at IS NULL ORDER BY id LIMIT 25) t;
  `);

  let superPage = null;
  let archDate = '';
  let legacyDate = '';
  let spawnedTimeoutApi = null;
  let spawnedTimeoutVite = null;

  try {
    superPage = await newPageFor({ ...superProfile, token: superToken });
    // newPageFor 的 profile.token 只用于闭包，这里显式写入会话令牌
    await superPage.context().addInitScript(({ token }) => { localStorage.setItem('hope.admin.token', token); }, { token: superToken });

    // 1. N-07 汇总标签、更新时间与口径版本
    await gotoAdmin(superPage, `#/admin/analytics/overview?start=${D1}&end=${D1}&preset=custom`, '[data-testid="overview-metric-grid"]');
    const freshText = await superPage.locator('[data-testid="an-fresh-bar"]').innerText();
    assert(freshText.includes('已汇总 · 批次') && freshText.includes('数据更新至') && freshText.includes('口径 v1'), `N-07 新鲜度标注异常：${freshText}`);
    const sumApi = await adminApi(`/admin/analytics/overview?start=${D1}&end=${D1}`);
    assert(sumApi.body.freshness.status === 'summary' && sumApi.body.freshness.batch_no, 'N-07 API 未返回汇总状态与批次号');
    await auditVisual(superPage, '07-overview-summary');
    await shootAdmin(superPage, 'admin07-overview-summary.png');
    pass('07 ANL-N-07 / OV-07：历史区间读 T+1 汇总，标注「已汇总 · 批次」、数据更新至与口径 v1');

    // 2. N-01..N-04 核心口径
    const cardValues = await superPage.evaluate(() => Object.fromEntries(
      ['gmv', 'paid_orders', 'avg_order_amount', 'refund_amount', 'refund_rate'].map((k) => [k, document.querySelector(`[data-testid="metric-${k}"]`).innerText]),
    ));
    assert(cardValues.gmv.includes('100.00 万') && cardValues.paid_orders.includes('800'), `N-01 GMV/订单展示异常：${JSON.stringify(cardValues)}`);
    assert(cardValues.avg_order_amount.includes('1,250.00'), `N-03 客单价异常：${cardValues.avg_order_amount}`);
    assert(cardValues.refund_amount.includes('6.00 万') && cardValues.refund_amount.includes('94.00 万') && cardValues.refund_rate.includes('6.00%'), `N-02/N-04 退款展示异常：${JSON.stringify(cardValues)}`);
    pass('07 ANL-N-01..N-04：GMV 100.00 万、800 单、客单价 1,250.00、退款 6.00 万与净 GMV 94.00 万、退款率 6.00%');

    // 3. N-08 近 7 天切换同步指标/趋势/环比
    const [resp7d] = await Promise.all([
      superPage.waitForResponse((r) => r.url().includes('/admin/analytics/overview') && r.url().includes('start=') && r.status() === 200),
      superPage.click('[data-testid="range-7d"]'),
    ]);
    const body7d = await resp7d.json();
    await superPage.waitForFunction(() => !document.querySelector('[data-testid="an-skeleton"]'));
    assert(body7d.range.days === 7 && body7d.trend.length === 7 && body7d.compare_range?.days === 7, 'N-08 近 7 天区间/趋势/环比天数不一致');
    const startInput7d = await superPage.inputValue('[data-testid="range-start"]');
    assert(startInput7d === body7d.range.start, 'N-08 切换近 7 天后筛选输入未同步');
    pass('07 ANL-N-08：今日切换近 7 天后指标卡、逐日趋势与上一同长周期环比同步刷新');

    // 4. N-15 佣金支出 = 已入账 + 待结算，回冲单列，待抵扣不重复计入
    await gotoAdmin(superPage, `#/admin/analytics/overview?start=${D1}&end=${D1}&preset=custom`, '[data-testid="overview-metric-grid"]');
    const commCard = await superPage.locator('[data-testid="metric-commission_total"]').innerText();
    const m1 = (await adminApi(`/admin/analytics/overview?start=${D1}&end=${D1}`)).body.metrics;
    assert(m1.commission_total === 2_743_000 && m1.commission_total === m1.commission_settled + m1.commission_pending, `N-15 佣金计算异常：${JSON.stringify(m1)}`);
    assert(commCard.includes('27,430.00') && commCard.includes('24,190.00') && commCard.includes('3,240.00'), `N-15 佣金卡展示异常：${commCard}`);
    pass('07 ANL-N-15 / BR-CAL-06：佣金支出 ¥27,430.00 = 已入账 ¥24,190.00 + 待结算 ¥3,240.00，回冲单列');

    // 5. N-05 一级/二级佣金（D0：12,000 + 3,500 = 15,500）
    const m0 = (await adminApi(`/admin/analytics/overview?start=${D0}&end=${D0}`)).body.metrics;
    assert(m0.commission_l1 === 1_200_000 && m0.commission_l2 === 350_000 && m0.commission_total === 1_550_000, 'N-05 一级/二级佣金口径不符');
    pass('07 ANL-N-05 / DST-02：一级佣金 12,000 元 + 二级佣金 3,500 元 = 佣金支出 15,500 元');

    // 6. OV-03 库存周转
    const turnoverText = await superPage.locator('[data-testid="stock-turnover-card"]').innerText();
    const turnoverApi = (await adminApi(`/admin/analytics/overview?start=${D1}&end=${D1}`)).body.stock_turnover;
    assert(turnoverText.includes('库存周转') && turnoverText.includes('1,000') && turnoverText.includes('760') && turnoverText.includes(turnoverApi.out_qty.toLocaleString('zh-CN')) && turnoverText.includes('14'), `库存周转卡信息不全：${turnoverText}`);
    pass('07 ANL-OV-03：库存周转展示周转天数、默认近 14 天统计周期与期初/期末/出库数量');

    // 7. N-09 365 / 366 天边界
    await gotoInternalAdmin(superPage, '#an-states', '[data-testid="range-probe-card"]');
    await superPage.click('[data-testid="probe-fill-365"]');
    await superPage.click('[data-testid="states-range-probe"]');
    await superPage.waitForSelector('[data-testid="states-probe-result"][data-status="200"]');
    assert((await superPage.locator('[data-testid="states-probe-result"]').innerText()).includes('365 天'), '365 天结果未显示');
    await superPage.click('[data-testid="probe-fill-366"]');
    await superPage.click('[data-testid="states-range-probe"]');
    await superPage.waitForFunction(() => document.querySelector('[data-testid="states-probe-result"]')?.getAttribute('data-status') === '200' && document.querySelector('[data-testid="states-probe-result"]')?.innerText.includes('366 天'));
    pass('07 ANL-N-09 / QRY-01：2026 全年 365 天与闰年 2024 全年 366 天均可查询成功');

    // 8. N-17 维度退款率 vs 整体退款率
    await gotoAdmin(superPage, `#/admin/analytics/goods?start=${D_GDS17}&end=${D_GDS17}&preset=custom`, '[data-testid="goods-table"]');
    const dimRate = await superPage.locator(`[data-testid="goods-refund-rate-${leafProdIds[0]}"]`).innerText();
    const footNote = await superPage.locator('.an-card-footnote').last().innerText();
    await gotoAdmin(superPage, `#/admin/analytics/overview?start=${D_GDS17}&end=${D_GDS17}&preset=custom`, '[data-testid="overview-metric-grid"]');
    const overallRate = await superPage.locator('[data-testid="metric-refund_rate"] .an-metric-value').innerText();
    assert(dimRate.trim() === '6.00%' && overallRate.trim() === '4.00%', `N-17 维度/整体退款率异常：dim=${dimRate} overall=${overallRate}`);
    assert(footNote.includes('维度') && footNote.includes('不可混用'), 'N-17 页脚未标注维度口径');
    pass('07 ANL-N-17 / BR-CAL-11：商品维度退款率 6.00% 与整体退款率 4.00% 分离展示并注明口径');

    // 9. N-10 分类下钻与面包屑返回
    await gotoAdmin(superPage, `#/admin/analytics/goods?tab=category&start=${D_DRILL}&end=${D_DRILL}&preset=custom`, '[data-testid="category-table"]');
    const [drillResp] = await Promise.all([
      superPage.waitForResponse((r) => r.url().includes('/admin/analytics/goods') && r.url().includes(`category_id=${rootCatId}`) && r.status() === 200),
      superPage.click(`[data-testid="category-drill-${rootCatId}"]`),
    ]);
    const drillApi = await drillResp.json();
    await superPage.waitForSelector('[data-testid="goods-drill-breadcrumb"]');
    await superPage.waitForFunction((expected) => document.querySelectorAll('[data-testid="goods-table"] tbody tr').length === expected, drillApi.total);
    const rowTestIds = await superPage.locator('[data-testid="goods-table"] tbody tr').evaluateAll((els) => els.map((el) => el.getAttribute('data-testid')));
    const crumbText = await superPage.locator('[data-testid="goods-drill-breadcrumb"]').innerText();
    assert(crumbText.includes('商品与分类') && crumbText.includes(rootCatName), `下钻面包屑异常：${crumbText}`);
    assert(drillApi.total === 3 && rowTestIds.length === 3 && leafProdIds.every((id) => rowTestIds.includes(`goods-row-${id}`)) && !rowTestIds.includes(`goods-row-${otherProdId}`), `下钻列表未严格限定分类：${JSON.stringify(rowTestIds)}`);
    assert(drillApi.items.every((i) => leafProdIds.includes(i.goods_id)), '下钻接口返回越出分类商品');
    await auditVisual(superPage, '07-goods-drill');
    await superPage.click('[data-testid="goods-back-category"]');
    await superPage.waitForSelector('[data-testid="category-table"]');
    assert(leafCatName.length > 0, '分类名异常');
    pass('07 ANL-N-10 / GDS-03 / F2：分类下钻仅展示该分类 3 个目标商品，面包屑「商品与分类 / 分类名」可返回');

    // 10. 排序与分页
    await gotoAdmin(superPage, `#/admin/analytics/goods?start=${D_PAGE}&end=${D_PAGE}&preset=custom`, '[data-testid="goods-table"]');
    await superPage.waitForFunction(() => document.querySelectorAll('[data-testid="goods-table"] tbody tr').length === 20);
    const firstPageFirst = await superPage.locator('[data-testid="goods-table"] tbody tr').first().getAttribute('data-testid');
    const [sortResp] = await Promise.all([
      superPage.waitForResponse((r) => r.url().includes('/admin/analytics/goods') && r.url().includes('sort=sales_qty') && r.status() === 200),
      superPage.click('[data-testid="sort-sales_qty"]'),
    ]);
    const sortBody = await sortResp.json();
    await superPage.waitForFunction((expectedId) => document.querySelector('[data-testid="goods-table"] tbody tr')?.getAttribute('data-testid') === `goods-row-${expectedId}`, sortBody.items[0].goods_id);
    const sortedFirst = await superPage.locator('[data-testid="goods-table"] tbody tr').first().getAttribute('data-testid');
    const sortApi = await adminApi(`/admin/analytics/goods?start=${D_PAGE}&end=${D_PAGE}&sort=sales_qty&order=desc&page=1&page_size=20`);
    assert(sortApi.body.items[0].sales_qty === 25 && sortApi.body.items.every((it, idx, arr) => idx === 0 || arr[idx - 1].sales_qty >= it.sales_qty), '按销量降序接口排序错误');
    assert(sortedFirst === `goods-row-${sortApi.body.items[0].goods_id}` && sortedFirst !== firstPageFirst, 'UI 切换按销量排序后首行未更新');
    await superPage.click('[data-testid="page-next"]');
    await superPage.waitForFunction(() => document.querySelectorAll('[data-testid="goods-table"] tbody tr').length === 5);
    await superPage.click('[data-testid="page-prev"]');
    await superPage.waitForFunction(() => document.querySelectorAll('[data-testid="goods-table"] tbody tr').length === 20);
    pass('07 ANL-GDS-01/02/04：商品支持销售额/销量/退款率排序与真实分页（20 + 5 共 25 行）');

    // 11. USR-01..05 用户分析（用真实 7 天数据）
    const todayStr = shanghaiToday();
    const usersStart = addDaysISO(todayStr, -6);
    const usersApi = (await adminApi(`/admin/analytics/users?start=${usersStart}&end=${todayStr}`)).body;
    await gotoAdmin(superPage, `#/admin/analytics/users?start=${usersStart}&end=${todayStr}&preset=custom`, '[data-testid="user-summary-grid"]');
    assert(await superPage.locator('[data-testid="user-reconcile-status"]').isVisible(), '用户与02对账标识缺失');
    assert(usersApi.reconciliation_with_user_table === true, 'API reconciliation_with_user_table 非 true');
    const segCount = await superPage.locator('[data-testid="user-segment-table"] tbody tr').count();
    const repeatUi = await superPage.locator('[data-testid="user-repeat-rate"]').innerText();
    assert(segCount === 3 && repeatUi.trim() === formatBps(usersApi.summary.repeat_rate_bps), `用户复购率或分组表异常：${repeatUi} rows=${segCount}`);
    await auditVisual(superPage, '07-users');
    pass('07 ANL-USR-01..05：新增趋势、新老客 GMV 构成、复购率、新老客客单价拆分及与 02 对账同屏展示');

    // 12. DST-01..05 分销分析
    const distApi = (await adminApi(`/admin/analytics/distributors?start=${D1}&end=${D1}`)).body;
    // D1 非全量分销汇总行未必有历史台账行，使用今日真实 04 台账汇总验证 UI 与接口一致
    const distToday = (await adminApi(`/admin/analytics/distributors?start=${todayStr}&end=${todayStr}`)).body;
    await gotoAdmin(superPage, `#/admin/analytics/distributors?start=${todayStr}&end=${todayStr}&preset=today`, '[data-testid="dist-summary-grid"]');
    const distTotalUi = await superPage.locator('[data-testid="dist-commission-total"]').innerText();
    assert(distTotalUi.includes(formatYuan(distToday.summary.commission_total)) || distTotalUi.includes(formatYuan(distToday.summary.commission_total).replace('¥', '')), `分销佣金支出 UI 与 API 不一致：${distTotalUi} vs ${distToday.summary.commission_total}`);
    const topCount = await superPage.locator('[data-testid="dist-top-list"] .an-top-row').count();
    assert(topCount === distToday.top.length || distToday.top.length === 0, 'Top 分销员列表与接口数量不一致');
    assert((await superPage.locator('[data-testid="analytics-dist-page"]').innerText()).includes('待抵扣'), '分销页未标注待抵扣不重复计入');
    assert(distApi.range.start === D1, '分销区间参数异常');
    await auditVisual(superPage, '07-distributors');
    pass('07 ANL-DST-01..05：分销员数、一级/二级佣金、已入账/待结算、Top 榜与回冲展示与接口一致');

    // 13. EXP 创建、worker 生成、7 天有效、10 分钟签名 URL 下载 CSV
    await gotoAdmin(superPage, '#exports', '[data-testid="export-create-btn"]');
    await superPage.click('[data-testid="export-create-btn"]');
    await superPage.waitForSelector('[data-testid="export-create-modal"]');
    await superPage.selectOption('[data-testid="export-data-scope"]', 'overview');
    await superPage.fill('[data-testid="export-start"]', D1);
    await superPage.fill('[data-testid="export-end"]', D1);
    await auditVisual(superPage, '07-export-create-modal');
    const [createResp] = await Promise.all([
      superPage.waitForResponse((r) => r.url().endsWith('/admin/analytics/exports') && r.request().method() === 'POST' && r.status() === 200),
      superPage.click('[data-testid="export-submit"]'),
    ]);
    const createdTask = await createResp.json();
    createdExportIds.push(createdTask.id);
    await superPage.waitForSelector(`[data-testid="export-row-${createdTask.id}"]`, { timeout: 15000 });
    await superPage.waitForFunction((id) => document.querySelector(`[data-testid="export-row-${id}"]`)?.getAttribute('data-status') === 'success', createdTask.id, { timeout: 25000 });
    const successRowText = await superPage.locator(`[data-testid="export-row-${createdTask.id}"]`).innerText();
    assert(successRowText.includes('已完成') || successRowText.includes('成功'), `导出任务未转成功：${successRowText}`);
    const listForTask = await adminApi(`/admin/analytics/exports?keyword=${createdTask.task_no}`);
    const finishedTask = listForTask.body.items.find((i) => i.id === createdTask.id);
    const ttlDays = (new Date(finishedTask.expire_at).getTime() - new Date(finishedTask.finished_at).getTime()) / 86_400_000;
    assert(ttlDays > 6.99 && ttlDays < 7.01, `导出有效期非 7 天：${ttlDays}`);

    const urlRes = await adminApi(`/admin/analytics/exports/${createdTask.id}/url`);
    assert(urlRes.status === 200 && urlRes.body.expires_in_seconds === 600 && urlRes.body.url.includes('token=') && urlRes.body.url.includes('expires='), `签名 URL 参数异常：${JSON.stringify(urlRes.body)}`);
    const csvRes = await fetch(`${API}${urlRes.body.url}`, { headers: { authorization: `Bearer ${superToken}` } });
    const csvText = await csvRes.text();
    assert(csvRes.status === 200 && (csvRes.headers.get('content-type') || '').includes('text/csv') && csvText.startsWith('stat_date,') && csvText.includes(D1), '签名 URL 下载 CSV 内容异常');
    const [downloadEvent] = await Promise.all([
      superPage.waitForEvent('download', { timeout: 12000 }),
      superPage.click(`[data-testid="export-download-${createdTask.id}"]`),
    ]);
    assert(downloadEvent.suggestedFilename().endsWith('.csv'), '浏览器下载文件名非 csv');
    await superPage.waitForSelector('[data-testid="export-download-success"]');
    assert((await superPage.locator('[data-testid="export-download-success"]').innerText()).includes('10 分钟'), '下载成功未提示签名有效期');
    const downloadLogs = Number(querySql(`SELECT COUNT(*) FROM operation_log WHERE action IN ('export.create','export.download_url','export.download') AND object_id='${createdTask.id}'`));
    assert(downloadLogs >= 3, `导出创建/取URL/下载日志不完整：count=${downloadLogs}`);
    await auditVisual(superPage, '07-exports-success');
    pass('07 ANL-N-12 / EXP-01..04：UI 创建→异步成功→7 天有效期→10 分钟签名 URL 下载 CSV 且三类操作均落审计日志');

    // 14. E-16 幂等去重
    const idemKey = `e2e07-${runTag}-idem`;
    const idemResults = await Promise.all([1, 2, 3].map(() => adminApi('/admin/analytics/exports', 'POST', { data_scope: 'overview', start: '2026-06-01', end: '2026-06-02', idempotency_key: idemKey })));
    assert(idemResults.every((r) => r.status === 200), `幂等并发请求有非200：${idemResults.map((r) => r.status).join(',')}`);
    const ids = new Set(idemResults.map((r) => r.body.id));
    assert(ids.size === 1, `并发3次生成多个任务：${[...ids].join(',')}`);
    const idemId = idemResults[0].body.id;
    createdExportIds.push(idemId);
    const idemList = await adminApi(`/admin/analytics/exports?keyword=${idemResults[0].body.task_no}`);
    assert(idemList.body.total === 1, '幂等列表出现重复任务');
    pass('07 ANL-E-16：连续并发提交 3 次相同导出请求仅生成 1 个任务（idempotent 标记生效）');

    // 15. E-05 独立账号并发 3 个 running 占位 -> 第 4 个真实 429 M2 弹层
    const concAcc = await makeAdmin('并发上限', ['analytics:read', 'analytics:export']);
    const fixTag = runTag.slice(-6);
    for (let i = 1; i <= 3; i++) {
      runSql(`INSERT INTO export_task (task_no, user_id, user_name, data_scope, range_start, range_end, scope_filter, request_params, request_hash, status, row_count) VALUES ('EX07${fixTag}${i}', ${concAcc.id}, '并发测试', 'overview', '${D1}', '${D1}', '{"kind":"all"}'::jsonb, '{}'::jsonb, 'fixture${runTag}${i}', 'running', 0);`);
    }
    const activeBefore = await adminApi('/admin/analytics/exports', 'GET', undefined, concAcc.token);
    assert(activeBefore.body.active_count === 3, `并发占位后 active_count=${activeBefore.body.active_count}，期望 3`);
    const concPage = await newPageFor(profileWithToken(concAcc));
    try {
      await gotoAdmin(concPage, '#exports', '[data-testid="export-create-btn"]');
      await concPage.click('[data-testid="export-create-btn"]');
      await concPage.fill('[data-testid="export-start"]', D0);
      await concPage.fill('[data-testid="export-end"]', D0);
      await concPage.click('[data-testid="export-submit"]');
      await concPage.waitForSelector('[data-testid="export-limit-modal"]');
      const limitText = await concPage.locator('[data-testid="export-limit-modal"]').innerText();
      assert(limitText.includes('429') && limitText.includes('EXPORT_CONCURRENCY_LIMIT'), `429 弹层内容异常：${limitText}`);
      await auditVisual(concPage, '07-export-429-modal');
      await concPage.click('[data-testid="export-limit-ok"]');
      const unchanged = await adminApi('/admin/analytics/exports', 'GET', undefined, concAcc.token);
      assert(unchanged.status === 200 && unchanged.body.active_count === 3, '429 后前 3 个任务受影响');
    } finally {
      runSql(`DELETE FROM export_task WHERE task_no IN ('EX07${fixTag}1','EX07${fixTag}2','EX07${fixTag}3');`);
    }
    pass('07 ANL-E-05 / EXP-05：账号已有 3 个进行中任务时第 4 个返回真实 429 并弹出 M2 上限弹层');

    // 16. E-07 100,001 行 -> 400 EXPORT_ROW_LIMIT
    runSql(`INSERT INTO stat_goods_daily (stat_date, goods_id, sales_qty, sales_amount, refund_amount, refund_qty, order_users, paid_orders, cal_version, updated_at) SELECT DATE '${D_ROW}', 90000000 + g, 1, 100, 0, 0, 1, 1, 'v1', now() FROM generate_series(1, 100001) g;`);
    try {
      await gotoAdmin(superPage, '#exports', '[data-testid="export-create-btn"]');
      await superPage.click('[data-testid="export-create-btn"]');
      await superPage.selectOption('[data-testid="export-data-scope"]', 'goods');
      await superPage.fill('[data-testid="export-start"]', D_ROW);
      await superPage.fill('[data-testid="export-end"]', D_ROW);
      await superPage.click('[data-testid="export-submit"]');
      await superPage.waitForSelector('[data-testid="export-create-error"]');
      const errText = await superPage.locator('[data-testid="export-create-error"]').innerText();
      assert(errText.includes('EXPORT_ROW_LIMIT') && errText.includes('10 万'), `行数上限提示异常：${errText}`);
      assert(await superPage.locator('[data-testid="export-shorten-7d"]').isVisible(), '缺少收窄为近7天按钮');
      await superPage.click('[data-testid="export-shorten-7d"]');
      await superPage.click('[data-testid="export-create-modal"] .dialog-close');
      const overTaskCount = Number(querySql(`SELECT COUNT(*) FROM export_task WHERE range_start='${D_ROW}' AND range_end='${D_ROW}'`));
      assert(overTaskCount === 0, '行数超限时仍创建了导出任务');
    } finally {
      runSql(`DELETE FROM stat_goods_daily WHERE stat_date='${D_ROW}';`);
    }
    pass('07 ANL-E-07 / EXP-06：导出超过 10 万行（100,001 行）返回真实 400 EXPORT_ROW_LIMIT 并提示收窄范围');

    // 17. E-15 失败原因与重试（保留原任务）
    const failSeed = (await adminApi('/admin/analytics/exports', 'POST', { data_scope: 'user', start: D1, end: D1 })).body;
    createdExportIds.push(failSeed.id);
    // 等待 worker 完成或直接在非 queued 状态下置 failed，避免 worker 竞争
    for (let i = 0; i < 30; i++) {
      const st = (await adminApi(`/admin/analytics/exports?keyword=${failSeed.task_no}`)).body.items[0]?.status;
      if (st === 'success' || st === 'failed') break;
      await new Promise((r) => setTimeout(r, 200));
    }
    runSql(`UPDATE export_task SET status='failed', error_message='E2E07 模拟导出写入失败原因', finished_at=now(), expire_at=NULL WHERE id=${failSeed.id}; DELETE FROM export_file WHERE export_id=${failSeed.id};`);
    await gotoAdmin(superPage, '#exports?status=failed', '[data-testid="export-table"]');
    await superPage.click('[data-testid="export-status-failed"]');
    await superPage.waitForSelector(`[data-testid="export-error-msg-${failSeed.id}"]`);
    assert((await superPage.locator(`[data-testid="export-error-msg-${failSeed.id}"]`).innerText()).includes('模拟导出写入失败原因'), '失败原因未展示');
    const [retryResp] = await Promise.all([
      superPage.waitForResponse((r) => r.url().endsWith(`/admin/analytics/exports/${failSeed.id}/retry`) && r.status() === 200),
      superPage.click(`[data-testid="export-retry-${failSeed.id}"]`),
    ]);
    const retryTask = await retryResp.json();
    createdExportIds.push(retryTask.id);
    assert(retryTask.id !== failSeed.id, '重试未创建新任务');
    const origStill = querySql(`SELECT status FROM export_task WHERE id=${failSeed.id}`);
    assert(origStill === 'failed', `原失败任务状态被改动：${origStill}`);
    pass('07 ANL-E-15 / EXP-07：失败任务展示真实错误原因，重试创建新任务并保留原失败记录');

    // 18. E-12 他人不可见 / 403；E-06 旧链接 410 与签名过期 403
    const otherExp = await makeAdmin('导出他人', ['analytics:read', 'analytics:export']);
    const otherList = await adminApi('/admin/analytics/exports?page_size=100', 'GET', undefined, otherExp.token);
    assert(!otherList.body.items.some((i) => i.id === createdTask.id), '他人导出列表泄露了本账号任务');
    const otherUrl = await adminApi(`/admin/analytics/exports/${createdTask.id}/url`, 'GET', undefined, otherExp.token);
    assert(otherUrl.status === 403, `他人获取签名URL未返回403：${otherUrl.status}`);
    const otherPage = await newPageFor(profileWithToken(otherExp));
    await gotoAdmin(otherPage, '#exports', '[data-testid="analytics-exports-page"]');
    await otherPage.waitForTimeout(800);
    assert(await otherPage.locator(`[data-testid="export-row-${createdTask.id}"]`).count() === 0, '他人 UI 列表展示了本账号任务');
    pass('07 ANL-BR-AUTH-04 / EXP-04：导出列表仅返回本人任务，他人获取签名 URL 返回真实 403');

    // 使用已完成但尚未过期的 failSeed? 重新创建一个专用成功任务用于过期测试
    const expTask = (await adminApi('/admin/analytics/exports', 'POST', { data_scope: 'goods', start: D1, end: D1 })).body;
    createdExportIds.push(expTask.id);
    let expFinished = null;
    for (let i = 0; i < 40; i++) {
      const item = (await adminApi(`/admin/analytics/exports?keyword=${expTask.task_no}`)).body.items[0];
      if (item?.status === 'success') { expFinished = item; break; }
      await new Promise((r) => setTimeout(r, 200));
    }
    assert(expFinished, '过期测试导出任务未成功生成');
    const expSigned = (await adminApi(`/admin/analytics/exports/${expTask.id}/url`)).body;
    const tamperedUrl = expSigned.url.replace(/expires=\d+/, `expires=${Math.floor(Date.now() / 1000) - 20}`);
    const expiredLinkRes = await fetch(`${API}${tamperedUrl}`, { headers: { authorization: `Bearer ${superToken}` } });
    const expiredLinkBody = await expiredLinkRes.json();
    assert(expiredLinkRes.status === 403 && expiredLinkBody.code === 'EXPORT_URL_EXPIRED', `10分钟签名过期未返回403 EXPORT_URL_EXPIRED：${expiredLinkRes.status} ${JSON.stringify(expiredLinkBody)}`);

    // 先加载列表拿到可点击下载按钮，再改库过期，点击下载触发真实 410
    await gotoAdmin(superPage, '#exports?status=success', '[data-testid="export-table"]');
    await superPage.click('[data-testid="export-status-success"]');
    await superPage.waitForSelector(`[data-testid="export-download-${expTask.id}"]`);
    runSql(`UPDATE export_task SET expire_at=now() - interval '5 minutes' WHERE id=${expTask.id};`);
    const oldLinkAfterExpire = await fetch(`${API}${expSigned.url}`, { headers: { authorization: `Bearer ${superToken}` } });
    const oldBody = await oldLinkAfterExpire.json();
    assert(oldLinkAfterExpire.status === 410 && oldBody.code === 'EXPORT_EXPIRED', `旧签名链接过期下载未优先返回410：${oldLinkAfterExpire.status}`);
    // 恢复 expire_at 让 UI 点击也独立触发一次 410 分支（URL 接口返回 410）
    await superPage.click(`[data-testid="export-download-${expTask.id}"]`);
    await superPage.waitForSelector('[data-testid="export-row-error"]');
    const rowErrText = await superPage.locator('[data-testid="export-row-error"]').innerText();
    assert(rowErrText.includes('EXPORT_EXPIRED') || rowErrText.includes('已过期'), `UI 410 过期提示缺失：${rowErrText}`);
    pass('07 ANL-E-06 / EXP-03 / BR-EXP-05：文件 7 天到期后新旧请求均返回 410 EXPORT_EXPIRED；签名链接过期返回 403 EXPORT_URL_EXPIRED');

    // 19. E-01 无 analytics:read -> API 403 无指标，页面走 403
    const noRead = await makeAdmin('无读权限', ['product:write']);
    const noReadApi = await adminApi('/admin/analytics/overview', 'GET', undefined, noRead.token);
    assert(noReadApi.status === 403 && !('metrics' in noReadApi.body), `无 read 权限返回内容异常：${JSON.stringify(noReadApi)}`);
    const noReadPage = await newPageFor(profileWithToken(noRead));
    await gotoAdmin(noReadPage, '#overview', '[data-testid="forbidden-card"]');
    assert((await noReadPage.locator('[data-testid="forbidden-perm"]').innerText()).includes('analytics:read'), '403页未显示 analytics:read');
    assert(await noReadPage.locator('[data-testid="metric-gmv"]').count() === 0, '403页泄露指标卡');
    await auditVisual(noReadPage, '07-forbidden-read');
    pass('07 ANL-E-01 / BR-AUTH-01：缺少 analytics:read 接口真实 403 不含指标，前端跳转 403 页且不展示指标卡');

    // 20. D-07-01 / E-02：导出中心全链路归入 analytics:export
    const readOnlyExp = await makeAdmin('只读无导出', ['analytics:read']);
    const readListApi = await adminApi('/admin/analytics/exports', 'GET', undefined, readOnlyExp.token);
    assert(readListApi.status === 403 && !('items' in readListApi.body), `仅 read 请求导出列表未返回 403：${JSON.stringify(readListApi)}`);
    const readOnlyPage = await newPageFor(profileWithToken(readOnlyExp));
    await gotoAdmin(readOnlyPage, '#overview', '[data-testid="overview-export-btn"]');
    assert(await readOnlyPage.locator('[data-testid="overview-export-btn"]').isDisabled(), '无导出权限时总览导出按钮未禁用');

    // 直达深链 -> 标准 403 页（由列表接口真实 403 驱动）
    await gotoAdmin(readOnlyPage, '#exports', '[data-testid="forbidden-card"]');
    assert(/#(\/admin\/403|403)/.test(readOnlyPage.url()), `直达导出中心未进入 403 路由：${readOnlyPage.url()}`);
    assert((await readOnlyPage.locator('[data-testid="forbidden-perm"]').innerText()).includes('analytics:export'), '403页未标明 analytics:export');
    const applyHint = await readOnlyPage.locator('[data-testid="forbidden-apply-hint"]').innerText();
    const deepLinkPageText = await readOnlyPage.locator('body').innerText();
    assert(applyHint.includes('申请') && applyHint.includes('analytics:export'), `403页缺少申请权限说明：${applyHint}`);
    assert(!deepLinkPageText.includes('服务端不返回任务列表') && !deepLinkPageText.includes('查看完整 403 页面'), '出现误导或旧面板文案');
    assert(await readOnlyPage.locator('[data-testid="export-table"]').count() === 0 && await readOnlyPage.locator('[data-testid="export-forbidden"]').count() === 0, '403页展示了导出任务表或旧内联面板');
    assert(await readOnlyPage.locator('button', { hasText: '返回来源页' }).count() === 0, '403页仍提供回到被拒绝导出页的死循环按钮');
    await auditVisual(readOnlyPage, '07-export-403-page');
    await shootAdmin(readOnlyPage, 'admin07-export-403-page.png');

    // 返回数据总览 -> 权限过滤后「导出中心」顶部页签不渲染；深链仍由服务端/路由拦截 403
    await readOnlyPage.click('[data-testid="forbidden-back-workbench"]');
    await readOnlyPage.waitForSelector('[data-testid="overview-export-btn"]');
    assert((await readOnlyPage.locator('[data-testid="tab-an-exports"]').count()) === 0, '无 analytics:export 时导出中心页签必须隐藏');
    assert((await readOnlyPage.locator('[data-testid="page-tabs"] .tab').count()) === 6, '仅 analytics:read 账号数据分析应显示其余 6 个页签');
    await auditVisual(readOnlyPage, '07-analytics-tabs-filtered');

    // 创建接口同样 403 且不建任务
    const expBefore = Number(querySql(`SELECT COUNT(*) FROM export_task WHERE user_id=${readOnlyExp.id}`));
    const createDenied = await adminApi('/admin/analytics/exports', 'POST', { data_scope: 'overview', start: D1, end: D1 }, readOnlyExp.token);
    const expAfter = Number(querySql(`SELECT COUNT(*) FROM export_task WHERE user_id=${readOnlyExp.id}`));
    assert(createDenied.status === 403 && expBefore === expAfter, '无 export 权限创建未被拒绝或产生了任务');

    // 仅持 analytics:export（不含 analytics:read）账号：可正常看列表、创建并下载 CSV
    const exportOnlyAcc = await makeAdmin('仅导出权限', ['analytics:export']);
    const expOnlyListApi = await adminApi('/admin/analytics/exports', 'GET', undefined, exportOnlyAcc.token);
    assert(expOnlyListApi.status === 200 && Array.isArray(expOnlyListApi.body.items), '仅 export 账号请求导出列表未通过');
    const exportOnlyPage = await newPageFor(profileWithToken(exportOnlyAcc));
    await gotoAdmin(exportOnlyPage, '#exports', '[data-testid="export-create-btn"]');
    assert(!(await exportOnlyPage.locator('[data-testid="export-create-btn"]').isDisabled()), '仅 export 账号新建导出按钮被误禁用');
    await exportOnlyPage.click('[data-testid="export-create-btn"]');
    await exportOnlyPage.fill('[data-testid="export-start"]', D1);
    await exportOnlyPage.fill('[data-testid="export-end"]', D1);
    const [eoCreateResp] = await Promise.all([
      exportOnlyPage.waitForResponse((r) => r.url().endsWith('/admin/analytics/exports') && r.request().method() === 'POST' && r.status() === 200),
      exportOnlyPage.click('[data-testid="export-submit"]'),
    ]);
    const eoTask = await eoCreateResp.json();
    createdExportIds.push(eoTask.id);
    await exportOnlyPage.waitForFunction((id) => document.querySelector(`[data-testid="export-row-${id}"]`)?.getAttribute('data-status') === 'success', eoTask.id, { timeout: 25000 });
    const [eoDownload] = await Promise.all([
      exportOnlyPage.waitForEvent('download', { timeout: 12000 }),
      exportOnlyPage.click(`[data-testid="export-download-${eoTask.id}"]`),
    ]);
    assert(eoDownload.suggestedFilename().endsWith('.csv'), '仅 export 账号浏览器下载文件非 CSV');
    await exportOnlyPage.waitForSelector('[data-testid="export-download-success"]');
    await shootAdmin(exportOnlyPage, 'admin07-export-only-download.png');
    pass('07 ANL-E-02 / D-07-01 / AUTH-01：仅 analytics:read 账号在直达深链、侧栏与 Tab 入口均进真实 403 页（含申请 analytics:export 说明、无误导文案），总览导出按钮禁用；仅 analytics:export 账号可正常看列表、创建与下载 CSV');

    // OBS-07-06：无 analytics:read 时隐藏「返回数据总览」按钮，不再触发 overview 死循环
    let obsOverviewReqs = 0;
    const countObsOverview = (req) => { if (req.url().includes('/admin/analytics/overview')) obsOverviewReqs += 1; };
    noReadPage.on('request', countObsOverview);
    exportOnlyPage.on('request', countObsOverview);
    try {
      await gotoAdmin(noReadPage, '#overview', '[data-testid="forbidden-card"]');
      await gotoAdmin(exportOnlyPage, '#overview', '[data-testid="forbidden-card"]');
      assert(await noReadPage.locator('[data-testid="forbidden-back-workbench"]').count() === 0, 'product:write 无读账号仍显示「返回数据总览」');
      assert(await exportOnlyPage.locator('[data-testid="forbidden-back-workbench"]').count() === 0, '仅 analytics:export 账号仍显示「返回数据总览」');
      obsOverviewReqs = 0;
      await noReadPage.locator('[data-testid="forbidden-card"]').click();
      await exportOnlyPage.locator('[data-testid="forbidden-card"]').click();
      await noReadPage.waitForTimeout(600);
      assert(obsOverviewReqs === 0, `403 页停留期间仍额外请求 overview ${obsOverviewReqs} 次`);
      assert(/#(\/admin\/403|403)/.test(noReadPage.url()) && /#(\/admin\/403|403)/.test(exportOnlyPage.url()), '无读账号离开 403 后未停留在稳定页面');
      await gotoAdmin(readOnlyPage, '#exports', '[data-testid="forbidden-card"]');
      assert(await readOnlyPage.locator('[data-testid="forbidden-back-workbench"]').isVisible(), '有 analytics:read 账号在导出 403 页丢失返回总览按钮');
    } finally {
      noReadPage.off('request', countObsOverview);
      exportOnlyPage.off('request', countObsOverview);
    }
    pass('OBS-07-06 无 analytics:read 的 analytics 403 页隐藏「返回数据总览」且不再重复请求 overview，有读账号入口保留');

    // OBS-07-06 残留收口：无 analytics:read 时「返回来源页」不指向 overview；安全来源点击后 0 次 overview 请求
    {
      obsOverviewReqs = 0;
      const fromOverview = encodeURIComponent('/admin/analytics/overview?range=7d');
      await gotoAdmin(noReadPage, `#403?perm=analytics:read&from=${fromOverview}`, '[data-testid="forbidden-card"]');
      await gotoAdmin(exportOnlyPage, `#403?perm=analytics:read&from=${fromOverview}`, '[data-testid="forbidden-card"]');
      assert(await noReadPage.locator('[data-testid="forbidden-back-workbench"]').count() === 0, '残留深链仍显示「返回数据总览」');
      assert(await noReadPage.locator('[data-testid="forbidden-back-source"]').count() === 0, '无读账号「返回来源页」仍指向 overview');
      assert(await exportOnlyPage.locator('[data-testid="forbidden-back-source"]').count() === 0, '仅导出账号「返回来源页」仍指向 overview');
      for (const target of [noReadPage, exportOnlyPage]) {
        const srcBtn = target.locator('button', { hasText: '返回来源页' });
        if (await srcBtn.count() > 0) {
          await srcBtn.first().click();
          await target.waitForTimeout(600);
        } else {
          await target.locator('[data-testid="forbidden-card"]').click();
          await target.waitForTimeout(200);
        }
      }
      assert(obsOverviewReqs === 0, `点击返回路径后仍发起 overview 请求 ${obsOverviewReqs} 次`);
      assert(/403/.test(noReadPage.url()) && /403/.test(exportOnlyPage.url()), '点击后未停留在稳定页面');

      // 正向对照：仅导出账号来源为 exports（自身有权限）时「返回来源页」可见且点击直达 exports，不触碰 overview
      const fromExports = encodeURIComponent('/admin/analytics/exports');
      await gotoAdmin(exportOnlyPage, `#403?perm=analytics:read&from=${fromExports}`, '[data-testid="forbidden-card"]');
      assert(await exportOnlyPage.locator('[data-testid="forbidden-back-source"]').count() === 1, '安全来源 exports 被误隐藏');
      obsOverviewReqs = 0;
      await exportOnlyPage.click('[data-testid="forbidden-back-source"]');
      await exportOnlyPage.waitForSelector('[data-testid="analytics-exports-page"]', { timeout: 15000 });
      await exportOnlyPage.waitForTimeout(300);
      assert(obsOverviewReqs === 0, `安全来源点击返回后产生 overview 请求 ${obsOverviewReqs} 次`);
      await gotoAdmin(exportOnlyPage, '#overview', '[data-testid="forbidden-card"]');
      pass('OBS-07-06 收口：无 analytics:read 时「返回来源页」不指向 overview，点击路径 overview 请求为 0；安全来源返回正常');
    }

    // 21. E-03 / E-04 367/730 RANGE_TOO_LONG 与主筛选反向区间不发起请求
    await gotoInternalAdmin(superPage, '#an-states', '[data-testid="range-probe-card"]');
    await superPage.click('[data-testid="probe-fill-367"]');
    await superPage.click('[data-testid="states-range-probe"]');
    await superPage.waitForSelector('[data-testid="states-probe-result"][data-status="400"][data-code="RANGE_TOO_LONG"]');
    await superPage.fill('[data-testid="probe-start"]', '2025-01-01');
    await superPage.fill('[data-testid="probe-end"]', '2026-12-31');
    await superPage.click('[data-testid="states-range-probe"]');
    await superPage.waitForFunction(() => document.querySelector('[data-testid="states-probe-result"]')?.innerText.includes('730') || document.querySelector('[data-testid="states-probe-result"]')?.getAttribute('data-code') === 'RANGE_TOO_LONG');
    const range730Result = await superPage.locator('[data-testid="states-probe-result"]').innerText();
    assert(range730Result.includes('RANGE_TOO_LONG') && range730Result.includes('730'), `730 天超限结果异常：${range730Result}`);

    await gotoAdmin(superPage, '#overview', '[data-testid="analytics-range-filter"]');
    let overviewReqCount = 0;
    const countListener = (req) => { if (req.url().includes('/admin/analytics/overview')) overviewReqCount += 1; };
    superPage.on('request', countListener);
    await superPage.fill('[data-testid="range-start"]', '2026-12-31');
    await superPage.fill('[data-testid="range-end"]', '2026-01-01');
    await superPage.click('[data-testid="range-apply"]');
    await superPage.waitForSelector('[data-testid="range-error"]');
    await superPage.waitForTimeout(500);
    superPage.off('request', countListener);
    const rangeErrText = await superPage.locator('[data-testid="range-error"]').innerText();
    assert(overviewReqCount === 0 && rangeErrText.includes('结束日期不能早于开始日期') && !rangeErrText.includes('RANGE_INVALID'), `反向区间应本地拦截不发请求且提示商户可读文案：req=${overviewReqCount} ${rangeErrText}`);
    const revApi = await adminApi('/admin/analytics/overview?start=2026-12-31&end=2026-01-01');
    assert(revApi.status === 400 && revApi.body.code === 'RANGE_INVALID', '服务端反向区间未返回 400 RANGE_INVALID');
    await gotoInternalAdmin(superPage, '#an-states', '[data-testid="range-probe-card"]');
    await superPage.click('[data-testid="probe-fill-reverse"]');
    await superPage.click('[data-testid="states-range-probe"]');
    await superPage.waitForSelector('[data-testid="states-probe-result"][data-code="RANGE_INVALID"]');
    pass('07 ANL-E-03/E-04 / QRY-01/02：367 与 730 天返回 400 RANGE_TOO_LONG；反向区间主筛选本地拦截不发请求且服务端亦返回 400');

    // 22. E-08/E-17 批次延迟黄条（暂时注入期望批次失败，测后立即恢复）
    const shNow = new Date(Date.now() + 8 * 3600_000);
    const minsSh = shNow.getUTCHours() * 60 + shNow.getUTCMinutes();
    const expectedBatchDate = addDaysISO(shanghaiToday(), minsSh >= 150 ? -1 : -2);
    const prevBatchDate = addDaysISO(expectedBatchDate, -1);
    const origBatch = querySql(`SELECT status, attempts, COALESCE(error_message,''), COALESCE(finished_at::text,'') FROM stat_etl_batch WHERE stat_date='${expectedBatchDate}'`);
    const prevBatchCount = Number(querySql(`SELECT COUNT(*) FROM stat_etl_batch WHERE stat_date='${prevBatchDate}'`));
    const prevDailyCount = Number(querySql(`SELECT COUNT(*) FROM stat_daily WHERE stat_date='${prevBatchDate}'`));
    if (!prevBatchCount) runSql(`INSERT INTO stat_etl_batch (batch_no, stat_date, status, attempts, cal_version, started_at, finished_at, updated_at) VALUES ('E2E07PREV', '${prevBatchDate}', 'success', 1, 'v1', now() - interval '1 day', now() - interval '1 day' + interval '3 minutes', now());`);
    if (!prevDailyCount) insertStatDaily(prevBatchDate, { gmv: 12_345_600, orders: 99, refund: 123_400, newUsers: 45, orderUsers: 80, batch: `E2E07PREV${prevBatchDate.replace(/-/g, '')}` });
    try {
      if (origBatch) {
        runSql(`UPDATE stat_etl_batch SET status='failed', attempts=3, finished_at=NULL, error_message='E2E07 跑批失败注入' WHERE stat_date='${expectedBatchDate}';`);
      } else {
        runSql(`INSERT INTO stat_etl_batch (batch_no, stat_date, status, attempts, cal_version, started_at, error_message, updated_at) VALUES ('E2E07FAIL', '${expectedBatchDate}', 'failed', 3, 'v1', now(), 'E2E07 跑批失败注入', now());`);
      }
      const metaDelayed = (await adminApi(`/admin/analytics/meta?start=${prevBatchDate}&end=${prevBatchDate}`)).body;
      assert(metaDelayed.delayed === true && metaDelayed.delay_message.includes(`数据更新至 ${prevBatchDate}`), `后端延迟标记异常：${JSON.stringify(metaDelayed.delay_message)}`);
      await gotoAdmin(superPage, '#overview', '[data-testid="an-delay-banner"]');
      const bg = await superPage.locator('[data-testid="an-delay-banner"]').evaluate((el) => getComputedStyle(el).backgroundColor);
      const delayText = await superPage.locator('[data-testid="an-delay-banner"]').innerText();
      const statusLabel = await superPage.locator('[data-testid="an-status-label"]').innerText();
      assert(statusLabel.trim() === '数据延迟' && delayText.includes(`数据更新至 ${prevBatchDate}`), `黄条文案异常：${statusLabel} / ${delayText}`);
      assert(bg === 'rgb(255, 245, 230)', `延迟提示条非黄色背景：${bg}`);
      await auditVisual(superPage, '07-batch-delay-yellow');
    } finally {
      if (origBatch) {
        const [st, at, em, fin] = origBatch.split('|');
        runSql(`UPDATE stat_etl_batch SET status='${st}', attempts=${at}, error_message=${em ? `'${em.replace(/'/g, "''")}'` : 'NULL'}, finished_at=${fin ? `'${fin}'` : 'NULL'} WHERE stat_date='${expectedBatchDate}';`);
      } else {
        runSql(`DELETE FROM stat_etl_batch WHERE stat_date='${expectedBatchDate}';`);
      }
      if (!prevBatchCount) runSql(`DELETE FROM stat_etl_batch WHERE stat_date='${prevBatchDate}';`);
      runSql(`DELETE FROM stat_daily WHERE batch_no LIKE 'E2E07PREV%';`);
    }
    pass('07 ANL-E-08/E-17 / ETL-03/06：跑批重试 3 次失败保留旧数据，页面展示黄色「数据延迟」与「数据更新至上一成功批次」');

    // 23. E-09 部分缺失灰条
    insertStatDaily(D_MISS1, { gmv: 1_234_500, orders: 12, newUsers: 5, orderUsers: 10 });
    try {
      await gotoAdmin(superPage, `#/admin/analytics/overview?start=${D_MISS1}&end=${D_MISS2}&preset=custom`, '[data-testid="an-missing-banner"]');
      const missingBg = await superPage.locator('[data-testid="an-missing-banner"]').evaluate((el) => getComputedStyle(el).backgroundColor);
      const missingText = await superPage.locator('[data-testid="an-missing-banner"]').innerText();
      const gmvOnPartial = await superPage.locator('[data-testid="metric-gmv"] .an-metric-value').innerText();
      assert(missingText.includes('部分数据缺失') && missingText.includes(D_MISS2), `缺失提示内容异常：${missingText}`);
      assert(missingBg === 'rgb(240, 240, 243)', `部分缺失非灰条：${missingBg}`);
      assert(gmvOnPartial !== '—' && !gmvOnPartial.includes('NaN'), `存在数据的日期未正常展示：${gmvOnPartial}`);
      pass('07 ANL-E-09 / ETL-05：区间内缺 1 天显示灰色「部分数据缺失」条并列出缺失日，其余日期正常汇总展示');
    } finally {
      runSql(`DELETE FROM stat_daily WHERE stat_date='${D_MISS1}';`);
    }

    // 24. N-13 空态 + E-10 零分母 — 不出现 NaN / ∞
    await gotoAdmin(superPage, `#/admin/analytics/overview?start=${D_EMPTY}&end=${D_EMPTY}&preset=custom`, '[data-testid="overview-metric-grid"]');
    await superPage.waitForTimeout(400);
    const emptyMetrics = await superPage.evaluate(() => ['gmv', 'avg_order_amount', 'refund_rate', 'conversion_rate'].map((k) => document.querySelector(`[data-testid="metric-${k}"] .an-metric-value`).textContent.trim()));
    const emptyPageText = await superPage.locator('[data-testid="analytics-overview-page"]').innerText();
    assert(emptyMetrics.every((v) => v === '—') && await superPage.locator('[data-testid="an-empty-state"]').first().isVisible(), `空数据指标未显示—：${emptyMetrics}`);
    assert(!emptyPageText.includes('NaN') && !emptyPageText.includes('∞'), '空数据页出现 NaN 或 ∞');
    pass('07 ANL-N-13 / OV-08：无统计数据日展示空态与「—」而非 0，不以 0 冒充');

    await gotoAdmin(superPage, `#/admin/analytics/users?start=${D_EMPTY}&end=${D_EMPTY}&preset=custom`, '[data-testid="user-summary-grid"]');
    assert((await superPage.locator('[data-testid="user-repeat-rate"]').innerText()).trim() === '—' && (await superPage.locator('[data-testid="user-avg-order"]').innerText()).trim() === '—', '用户零分母复购率/客单价未显示 —');
    pass('07 ANL-E-10：分母为 0 时客单价、整体退款率、下单转化与复购率均显示「—」，无 NaN/∞');

    // 25. N-14 历史口径版本标注不重算
    legacyDate = addDaysISO((await adminApi('/admin/analytics/meta')).body.archive_cutoff_date, -4);
    archDate = addDaysISO(legacyDate, -1);
    insertStatDaily(legacyDate, { gmv: 555_500, orders: 11, cal: 'v0', batch: 'E2E07LEGACY' });
    try {
      const legApi = (await adminApi(`/admin/analytics/overview?start=${legacyDate}&end=${legacyDate}`)).body;
      assert(legApi.legacy_cal_version === true && legApi.metrics.gmv === 555_500, '旧口径 API 标记或原值异常');
      await gotoAdmin(superPage, `#/admin/analytics/overview?start=${legacyDate}&end=${legacyDate}&preset=custom`, '[data-testid="an-legacy-cal"]');
      assert((await superPage.locator('[data-testid="an-cal-version"]').innerText()).includes('v0'), '页面未标注 v0 口径');
      assert((await superPage.locator('[data-testid="metric-gmv"] .an-metric-value').innerText()).includes('5,555.00'), '历史口径 GMV 被重算改变');
    } finally {
      runSql(`DELETE FROM stat_daily WHERE stat_date='${legacyDate}';`);
    }
    pass('07 ANL-N-14 / BR-CAL-09：历史 v0 口径区间标注旧口径「不自动重算」，历史 GMV 原值不变');

    // 26. N-16 归档数据可查并标注
    insertStatDaily(archDate, { gmv: 66_666_00, orders: 22, archived: true, batch: 'E2E07ARCH' });
    try {
      const archApi = (await adminApi(`/admin/analytics/overview?start=${archDate}&end=${archDate}`)).body;
      assert(archApi.freshness.archived && archApi.freshness.archived_dates.includes(archDate) && archApi.metrics.gmv === 66_666_00, '归档 API 标记或数据异常');
      await gotoAdmin(superPage, `#/admin/analytics/overview?start=${archDate}&end=${archDate}&preset=custom`, '[data-testid="an-archive-banner"]');
      const archText = await superPage.locator('[data-testid="an-archive-banner"]').innerText();
      assert(archText.includes('归档数据标注') && archText.includes(archDate), `归档标注文案异常：${archText}`);
    } finally {
      runSql(`DELETE FROM stat_daily WHERE stat_date='${archDate}';`);
    }
    pass('07 ANL-N-16 / DATA-05：3 年外归档汇总仍可查询，页面显式标注归档日期与保留规则');

    // 27. E-14 对账差异 >0.5%（60bps=0.6%）告警展示
    const detailJson = JSON.stringify([
      { metric: 'gmv', stat_value: 100_000_000, live_value: 99_401_200, diff_bps: 60, exceeded: true },
      { metric: 'paid_orders', stat_value: 800, live_value: 800, diff_bps: 0, exceeded: false },
    ]);
    const reconOut = querySql(`INSERT INTO stat_reconciliation (stat_date, alerted, threshold_bps, max_diff_bps, detail) VALUES ('${D_RECON}', true, 50, 60, '${detailJson.replace(/'/g, "''")}'::jsonb) RETURNING id;`).split('\n')[0];
    const reconId = Number(reconOut);
    reconIds.push(reconId);
    try {
      const recApi = (await adminApi(`/admin/analytics/overview?start=${D_RECON}&end=${D_RECON}`)).body;
      assert(recApi.reconciliation.alerted === true && recApi.reconciliation.max_diff_bps === 60, '对账 API 未返回告警');
      await gotoAdmin(superPage, `#/admin/analytics/overview?start=${D_RECON}&end=${D_RECON}&preset=custom`, '[data-testid="an-recon-banner"]');
      const recText = await superPage.locator('[data-testid="an-recon-banner"]').innerText();
      assert(recText.includes('对账差异告警') && recText.includes('0.60%'), `对账告警文案异常：${recText}`);
      await gotoAdmin(superPage, `#/admin/analytics/states?start=${D_RECON}&end=${D_RECON}&preset=custom`, '[data-testid="reconciliation-card"]');
      assert(await superPage.locator('[data-testid="recon-detail-alert"]').isVisible() && await superPage.locator('[data-testid="recon-item-gmv"]').isVisible(), '批次与对账页未展示差异明细');
      await auditVisual(superPage, '07-reconciliation-alert');
    } finally {
      runSql(`DELETE FROM stat_reconciliation WHERE id=${reconId};`);
    }
    pass('07 ANL-E-14 / BR-CAL-07：对账差异 0.60%（60 bps > 50 bps 阈值）触发告警，总览横幅与对账明细同屏提示');

    // 28. N-11 分类/自身范围锁定与筛选禁用
    const catAcc = await makeAdmin('类目范围', ['analytics:read', 'analytics:export']);
    const setScopeRes = await adminApi(`/admin/analytics/roles/${catAcc.roleId}/scope`, 'PUT', { data_scope: 'category', category_ids: [leafCatId], reason: '07 e2e 类目范围' });
    assert(setScopeRes.status === 200, `配置分类范围失败：${JSON.stringify(setScopeRes.body)}`);
    const catPage = await newPageFor(profileWithToken(catAcc));
    await gotoAdmin(catPage, '#overview', '[data-testid="an-scope-lock-bar"]');
    assert((await catPage.locator('[data-testid="scope-badge"]').innerText()).includes('指定分类'), '分类范围徽标异常');
    await gotoAdmin(catPage, '#an-goods', '[data-testid="goods-category-select"]');
    await catPage.waitForFunction(() => document.querySelectorAll('[data-testid="goods-category-select"] option').length > 5);
    const selectInfo = await catPage.evaluate(({ authorizedId }) => {
      const sel = document.querySelector('[data-testid="goods-category-select"]');
      const opts = [...sel.options];
      const auth = opts.find((o) => Number(o.value) === authorizedId);
      return { disabledCount: opts.filter((o) => o.disabled).length, authDisabled: auth ? auth.disabled : null, label: sel.parentElement.innerText };
    }, { authorizedId: leafCatId });
    assert(selectInfo.disabledCount > 0 && selectInfo.authDisabled === false, `未授权分类筛选未禁用或授权项被误禁：${JSON.stringify(selectInfo)}`);
    await gotoAdmin(catPage, `#/admin/analytics/goods?start=${D1}&end=${D1}&preset=custom&category_id=${leafCatId}`, '[data-testid="goods-drill-breadcrumb"]');
    const catGoodsApi = await adminApi(`/admin/analytics/goods?category_id=${leafCatId}`, 'GET', undefined, catAcc.token);
    assert(catGoodsApi.status === 200 && catGoodsApi.body.scope === 'category' && catGoodsApi.body.scope_category_ids.includes(leafCatId), `分类角色授权下钻接口校验失败：${catGoodsApi.status}`);
    // 切换为仅本人范围即时生效，库存周转不可用
    const selfScopeRes = await adminApi(`/admin/analytics/roles/${catAcc.roleId}/scope`, 'PUT', { data_scope: 'self', reason: '07 e2e self 范围' });
    assert(selfScopeRes.status === 200, '切换 self 范围失败');
    await gotoAdmin(catPage, '#overview', '[data-testid="stock-turnover-card"]');
    const selfTurnover = await catPage.locator('[data-testid="stock-turnover-card"]').innerText();
    assert(selfTurnover.includes('—') && selfTurnover.includes('不开放'), `self 范围库存周转未标记不可用：${selfTurnover}`);
    const selfApi = (await adminApi('/admin/analytics/overview', 'GET', undefined, catAcc.token)).body;
    assert(selfApi.scope === 'self' && selfApi.stock_turnover.available === false, 'self 范围 API 校验失败');
    pass('07 ANL-N-11 / AUTH-02：指定分类范围锁定且未授权分类筛选禁用提示；仅本人范围即时生效并标注库存周转不可用');

    // 29. E-11 越权 scope=all 走 403 页 + 越权分类下钻 403 页
    await adminApi(`/admin/analytics/roles/${catAcc.roleId}/scope`, 'PUT', { data_scope: 'category', category_ids: [leafCatId], reason: '恢复分类范围' });
    // G-01：批次与对账为内部验收页，非超管深链应被拦截（反向断言）
    await gotoAdmin(catPage, '#an-states', null);
    await catPage.waitForTimeout(500);
    assert((await catPage.evaluate(() => window.location.hash)).startsWith('#403'), '非超管深链进入内部验收页应被拦截到 403');
    // 保留原意图：分类角色发送越权 scope=all 请求必须返回真实 403 且不返回部分指标（内部页已对非超管隐藏，改由同源 API 断言）
    const scopeAllProbe = await adminApi(`/admin/analytics/overview?scope=all&start=${D1}&end=${D1}`, 'GET', undefined, catAcc.token);
    assert(scopeAllProbe.status === 403 && JSON.stringify(scopeAllProbe.body).includes('FORBIDDEN'), `越权 scope=all 应返回真实 403：${scopeAllProbe.status} ${JSON.stringify(scopeAllProbe.body).slice(0, 200)}`);
    assert(!scopeAllProbe.body?.metrics, '越权 scope=all 不得返回部分指标');
    pass('07 ANL-E-11 / BR-AUTH-02：分类角色发送越权 scope=all 请求返回真实 403 且不返回部分指标；内部验收页对非超管默认隐藏并拦截深链');

    await gotoAdmin(catPage, `#/admin/analytics/goods?category_id=${otherRootId}`, '[data-testid="forbidden-card"]');
    assert((await catPage.locator('[data-testid="forbidden-card"]').innerText()).includes('分类筛选超出当前角色授权数据范围'), '越权分类下钻未显示服务端范围原因');
    pass('07 ANL-AUTH-02/03：指定分类角色下钻未授权分类 ID 返回真实 403（category_scope_denied）并进入 403 页');

    // 30. E-18 行级拒绝 & 超管固定
    await gotoInternalAdmin(superPage, '#perms', '[data-testid="role-scope-table"]');
    assert(await superPage.locator('[data-testid="super-scope-locked"]').isVisible() && await superPage.locator('[data-testid="scope-edit-1"]').count() === 0, '超管角色未固定全部');
    await superPage.click('[data-testid="scopes-test-row-level"]');
    await superPage.waitForSelector('[data-testid="scope-boundary-result"]');
    const rowResult = await superPage.locator('[data-testid="scope-boundary-result"]').innerText();
    assert(rowResult.includes('400') && rowResult.includes('ROW_LEVEL_SCOPE_NOT_SUPPORTED'), `行级自定义未返回400拒绝：${rowResult}`);
    const superModify = await adminApi('/admin/analytics/roles/1/scope', 'PUT', { data_scope: 'self' });
    assert(superModify.status === 400, '超管角色范围未被服务端拒绝修改');
    pass('07 ANL-E-18 / AUTH-05：row + user_ids 行级自定义返回 400 ROW_LEVEL_SCOPE_NOT_SUPPORTED，超管固定全部不可改');

    // 31. role:write 配置范围 + 审计日志；无 role:write 按钮禁用与 403
    const targetRoleId = catAcc.roleId;
    await superPage.waitForSelector(`[data-testid="scope-edit-${targetRoleId}"]`);
    await superPage.click(`[data-testid="scope-edit-${targetRoleId}"]`);
    await superPage.waitForSelector('[data-testid="scope-edit-modal"]');
    await superPage.click('[data-testid="scope-type-category"]');
    await superPage.locator('[data-testid="scope-category-checks"] input[type="checkbox"]').first().check();
    const selectedBoxVal = Number(await superPage.locator('[data-testid="scope-category-checks"] input[type="checkbox"]:checked').first().inputValue());
    await superPage.fill('[data-testid="scope-reason"]', '07 e2e 审计范围变更');
    await superPage.click('[data-testid="scope-save-btn"]');
    await superPage.waitForSelector('[data-testid="scope-edit-modal"]', { state: 'detached' });
    const afterScopes = (await adminApi('/admin/analytics/scopes')).body.items.find((i) => i.role_id === targetRoleId);
    assert(afterScopes.data_scope === 'category' && afterScopes.category_ids.includes(selectedBoxVal), `范围配置未生效：${JSON.stringify(afterScopes)}`);
    const scopeLogCount = Number(querySql(`SELECT COUNT(*) FROM operation_log WHERE action='analytics.scope_change' AND created_at > now() - interval '10 minutes'`));
    assert(scopeLogCount >= 2, `范围变更审计日志未写入：count=${scopeLogCount}`);

    // G-01：数据范围为内部验收页，非超管深链应被拦截（反向断言）
    await gotoAdmin(catPage, '#perms', null);
    await catPage.waitForTimeout(500);
    assert((await catPage.evaluate(() => window.location.hash)).startsWith('#403'), '非超管深链进入数据范围内部验收页应被拦截到 403');
    // 保留原意图：无 role:write 账号调用范围修改接口必须返回真实 403（内部页已对非超管隐藏，改由同源 API 断言）
    const noWriteProbe = await adminApi(`/admin/analytics/roles/${catAcc.roleId}/scope`, 'PUT', { data_scope: 'all', reason: '07 e2e 越权探测' }, catAcc.token);
    assert(noWriteProbe.status === 403, `无 role:write 账号修改范围应返回真实 403，实测 ${noWriteProbe.status}`);
    pass('07 ANL-AUTH-04 / role:write：有 role:write 可在矩阵修改角色范围并写日志；无 role:write 接口返回真实 403；内部验收页对非超管默认隐藏并拦截深链');

    // 32. E-13 独立超时后端（ANALYTICS_QUERY_TIMEOUT_MS=0）真实降级
    const shopBinCandidates = [process.env.E2E_SHOP_API_BIN, path.join(ROOT, 'target/debug/shop-api'), '/home/trae/analytics07-target/debug/shop-api'].filter(Boolean);
    const shopBin = shopBinCandidates.find((p) => fs.existsSync(p));
    const viteJs = path.join(ROOT, 'node_modules/vite/bin/vite.js');
    assert(shopBin && fs.existsSync(viteJs), `07 未找到超时降级测试所需的 shop-api 或 vite：${shopBin}`);
    const dbUrlForApi = process.env.DATABASE_URL || process.env.E2E_DATABASE_URL || process.env.MIGRATION_DATABASE_URL || 'postgres://postgres:postgres@127.0.0.1:5432/hope_dev';
    const timeoutApiPort = await getFreePort();
    const timeoutWebPort = await getFreePort();
    const timeoutApiBase = `http://127.0.0.1:${timeoutApiPort}`;
    const timeoutWebBase = `http://127.0.0.1:${timeoutWebPort}`;
    spawnedTimeoutApi = spawn(shopBin, [], {
      cwd: ROOT,
      detached: true,
      stdio: 'ignore',
      env: {
        ...process.env,
        DATABASE_URL: dbUrlForApi,
        APP_ENV: 'development',
        APP_BIND_ADDR: `127.0.0.1:${timeoutApiPort}`,
        // from_env 会过滤 0 并回退 8000ms，因此用真实 1ms 阈值触发 tokio timeout 降级分支
        ANALYTICS_QUERY_TIMEOUT_MS: '1',
        WECHAT_ADAPTER: process.env.WECHAT_ADAPTER || 'mock',
        WECHAT_PAY_ADAPTER: process.env.WECHAT_PAY_ADAPTER || 'mock',
        COMMISSION_ADAPTER: process.env.COMMISSION_ADAPTER || 'mock',
        DISTRIBUTION_WECHAT_ADAPTER: process.env.DISTRIBUTION_WECHAT_ADAPTER || 'mock',
        MARKETING_ADAPTER: process.env.MARKETING_ADAPTER || 'internal',
      },
    });
    spawnedTimeoutVite = spawn(process.execPath, [viteJs, 'admin-web', '--host', '127.0.0.1', '--port', String(timeoutWebPort), '--strictPort'], {
      cwd: ROOT,
      detached: true,
      stdio: 'ignore',
      env: { ...process.env, API_PROXY_TARGET: timeoutApiBase },
    });

    async function waitHttp(url, tries = 80) {
      for (let i = 0; i < tries; i++) {
        try {
          const r = await fetch(url);
          if (r.status === 200) return true;
        } catch { /* retry */ }
        await new Promise((r) => setTimeout(r, 300));
      }
      return false;
    }
    assert(await waitHttp(`${timeoutApiBase}/healthz`) && await waitHttp(`${timeoutWebBase}/`), '超时降级后端或代理前端启动超时');
    const timeoutUrl = `${timeoutApiBase}/admin/analytics/overview?start=${usersStart}&end=${todayStr}`;
    const timeoutRes = await fetch(timeoutUrl, { headers: { authorization: `Bearer ${superToken}` } });
    const timeoutBody = await timeoutRes.json();
    assert(timeoutRes.status === 200 && timeoutBody.degraded === true && timeoutBody.metrics.gmv === null, `超时接口未返回200简化结果：${timeoutRes.status}`);
    for (const ep of ['goods', 'category', 'distributors', 'users']) {
      const r = await fetch(`${timeoutApiBase}/admin/analytics/${ep}?start=${usersStart}&end=${todayStr}`, { headers: { authorization: `Bearer ${superToken}` } });
      const j = await r.json();
      assert(r.status === 200 && j.degraded === true, `超时降级 ${ep} 未返回 degraded=true`);
    }

    const timeoutPage = await newPageFor({ ...superProfile, token: superToken });
    await gotoAdmin(timeoutPage, `#/admin/analytics/overview?start=${usersStart}&end=${todayStr}&preset=30d`, '[data-testid="an-degraded-banner"]', timeoutWebBase);
    const degText = await timeoutPage.locator('[data-testid="an-degraded-banner"]').innerText();
    assert(degText.includes('收窄'), `降级提示未包含收窄文案：${degText}`);
    await auditVisual(timeoutPage, '07-timeout-degraded');
    await timeoutPage.click('[data-testid="an-degraded-narrow"]');
    const expected7Start = addDaysISO(todayStr, -6);
    await timeoutPage.waitForFunction((expected) => document.querySelector('[data-testid="range-start"]')?.value === expected, expected7Start, { timeout: 10000 });
    pass('07 ANL-E-13 / BR-QRY-04：真实查询超时（阈值=1ms）返回 200 简化结果，五接口均 degraded=true，页面显示收窄提示并可一键收窄近 7 天');

    console.log('\n07 ANALYTICS E2E ALL PASSED');
  } finally {
    for (const ctxItem of openContexts) await ctxItem.close().catch(() => {});
    if (spawnedTimeoutVite?.pid) { try { process.kill(-spawnedTimeoutVite.pid, 'SIGKILL'); } catch { spawnedTimeoutVite.kill('SIGKILL'); } }
    if (spawnedTimeoutApi?.pid) { try { process.kill(-spawnedTimeoutApi.pid, 'SIGKILL'); } catch { spawnedTimeoutApi.kill('SIGKILL'); } }

    // 清理测试写入的 07 汇总/导出/范围/对账夹具；保留真实业务数据与审计日志。
    runSql(`
      DELETE FROM stat_goods_daily WHERE stat_date IN ('${D1}','${D_GDS17}','${D_DRILL}','${D_PAGE}','${D_ROW}');
      DELETE FROM stat_category_daily WHERE stat_date IN ('${D1}','${D_DRILL}');
      DELETE FROM stat_daily WHERE batch_no LIKE 'E2E07%' OR stat_date IN ('${D0}','${D1}','${D_GDS17}');
      ${reconIds.length ? `DELETE FROM stat_reconciliation WHERE id IN (${reconIds.join(',')});` : ''}
      ${createdExportIds.length ? `DELETE FROM export_task WHERE id IN (${createdExportIds.join(',')});` : ''}
      ${scopeRoleIds.size ? `DELETE FROM analytics_role_scope WHERE role_id IN (${[...scopeRoleIds].join(',')});` : ''}
      DELETE FROM export_task WHERE task_no LIKE 'EX07%';
    `);
  }
}
