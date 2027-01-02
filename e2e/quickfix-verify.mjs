import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

export async function runQuickFixE2e(ctx) {
  const {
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
  } = ctx;

  const superLogin = await fetch(`${API}/admin/auth/login`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ phone: ctx.ADMIN_PHONE, password: ctx.ADMIN_PASSWORD }),
  }).then((r) => r.json());
  assert(superLogin.token, '快修 E2E 超管登录失败');
  const profile = { user: superLogin.user, permissions: superLogin.permissions };

  const adminCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
  await adminCtx.addInitScript(({ token, pr }) => {
    if (!location.protocol.startsWith('http')) return;
    window.localStorage.setItem('hope.admin.token', token);
    window.localStorage.setItem('hope.admin.profile', JSON.stringify(pr));
  }, { token: superLogin.token, pr: profile });
  const adminPage = await adminCtx.newPage();

  const mpCtx = await browser.newContext({ viewport: { width: 1440, height: 960 } });
  const mp = await mpCtx.newPage();
  const mpErrors = [];
  mp.on('pageerror', (err) => mpErrors.push(String(err)));

  const openMp = async (hash) => {
    const h = hash.startsWith('#') ? hash : `#${hash}`;
    await mp.goto('about:blank');
    await mp.goto(`${MP_PREVIEW}/${h}`, { waitUntil: 'networkidle' });
  };

  try {
    // 1. 一级菜单文案 + 设计稿与索引同步
    await adminPage.goto(`${ADMIN}/#/admin/overview`, { waitUntil: 'networkidle' });
    await adminPage.waitForSelector('[data-testid="primary-nav"] .nav-item');
    const labels = await adminPage.locator('[data-testid="primary-nav"] .nav-item').allTextContents();
    assert(labels.map((s) => s.trim())[8] === '数据' && !labels.some((s) => s.trim() === '数据分析'), `一级菜单未改为「数据」：${labels.join('/')}`);
    await adminPage.locator('[data-testid="primary-nav"] .nav-item', { hasText: '数据' }).click();
    await adminPage.waitForFunction(() => location.hash.includes('/admin/analytics'), null, { timeout: 10000 });
    await adminPage.waitForTimeout(300);
    await auditVisual(adminPage, 'quickfix-nav-data');

    const navHtml = fs.readFileSync(path.join(ROOT, 'docs/design/admin-nav-redesign.html'), 'utf8');
    const navButtons = [...navHtml.matchAll(/<button type="button" class="nav-item"><svg[^>]*><use href="#i-chart"\/><\/svg>([^<]+)<\/button>/g)].map((m) => m[1]);
    assert(navButtons.length === 4 && navButtons.every((t) => t === '数据'), `设计稿侧栏文案未同步：${navButtons.join('/')}`);
    const indexHtml = fs.readFileSync(path.join(ROOT, 'docs/product/design-index.html'), 'utf8');
    assert(indexHtml.includes('一级菜单「数据」'), '设计索引未同步一级菜单「数据」');
    pass('快修 1：一级菜单「数据」生效，设计稿 4 处侧栏与设计索引同步');

    // 准备 3 张可用素材和一个独立测试页面，避免改动首页
    const assets = (await apiJson('/admin/assets?status=active&page=1&page_size=30')).items.filter((a) => a.url).slice(0, 3);
    assert(assets.length === 3, '快修轮播测试缺少 3 张有效素材');
    const pageName = `QF快修轮播${Date.now().toString(36).slice(-5)}`;
    const created = await apiFetch('/admin/pages', 'POST', { name: pageName });
    assert((created.status === 200 || created.status === 201) && created.body.id, `创建测试微页面失败：${created.status}`);
    const testPageId = created.body.id;
    const multiBlocks = [{ type: 'banner', key: 'qf_banner_multi', props: { images: assets.map((a) => ({ asset_id: a.id, url: a.url })), interval_seconds: 4, height: 172 } }];
    const patch = await apiFetch(`/admin/pages/${testPageId}`, 'PATCH', { blocks: multiBlocks, autosave: false });
    assert(patch.status === 200, `保存多图轮播草稿失败：${patch.status}`);

    try {
      // 2. 后台装修预览圆点数量、选中态与单图隐藏
      await adminPage.goto(`${ADMIN}/#/admin/decoration/edit?id=${testPageId}`, { waitUntil: 'networkidle' });
      await adminPage.waitForSelector('[data-testid="preview-banner"]', { timeout: 15000 });
      await adminPage.waitForSelector('[data-testid="preview-banner-dot"]');
      const previewDots = adminPage.locator('[data-testid="preview-banner-dot"]');
      assert(await previewDots.count() === 3, '后台装修预览 3 张轮播应有 3 个圆点');
      const activeBefore = await previewDots.evaluateAll((els) => els.findIndex((e) => e.classList.contains('is-active')));
      assert(activeBefore === 0, `后台轮播初始选中圆点应为第 1 个，实际 ${activeBefore}`);
      await previewDots.nth(1).click();
      assert(await previewDots.evaluateAll((els) => els.findIndex((e) => e.classList.contains('is-active'))) === 1, '点击第 2 个圆点后选中态未更新');
      assert(!/\d+\s*\/\s*\d+/.test(await adminPage.textContent('[data-testid="preview-banner"]')), '后台轮播预览仍显示 1/3 数字提示');
      await auditVisual(adminPage, 'quickfix-admin-banner-dots', '[data-testid="editor-page"]');
      await shootAdmin(adminPage, 'quickfix-admin-banner-dots.png');

      // 先发布 3 图版本供小程序测试，再把草稿改为单图验证单图无圆点
      const pub = await apiFetch(`/admin/pages/${testPageId}/publish`, 'POST', {
        base_version: 0,
        idempotency_key: `qf_dots_${Date.now()}`,
      });
      assert(pub.status === 200, `发布测试轮播页失败：${pub.status} ${JSON.stringify(pub.body)}`);
      const patchSingle = await apiFetch(`/admin/pages/${testPageId}`, 'PATCH', {
        blocks: [{ type: 'banner', key: 'qf_banner_single', props: { images: [{ asset_id: assets[0].id, url: assets[0].url }], height: 172 } }],
        autosave: false,
      });
      assert(patchSingle.status === 200, '保存单图草稿失败');
      await adminPage.goto('about:blank');
      await adminPage.goto(`${ADMIN}/#/admin/decoration/edit?id=${testPageId}`, { waitUntil: 'networkidle' });
      await adminPage.waitForSelector('[data-testid="preview-banner"]', { timeout: 15000 });
      assert(await adminPage.locator('[data-testid="preview-banner-dots"]').count() === 0, '单张轮播不应显示圆点');
      pass('快修 2：后台装修预览多张轮播圆点数量/切换选中态正确，单图不显示圆点');

      // 3. 小程序首页轮播小圆点与选中态切换、单图隐藏
      await openMp(`#/pages/index/index?id=${testPageId}`);
      await mp.waitForSelector('[data-testid="mp-banner-dots"] [data-testid="mp-banner-dot"]', { timeout: 15000 });
      const mpDots = mp.locator('[data-testid="mp-banner-dots"] [data-testid="mp-banner-dot"]');
      assert(await mpDots.count() === 3, `小程序轮播应有 3 个小圆点，实际 ${await mpDots.count()}`);
      const activeMpBefore = await mpDots.evaluateAll((els) => els.findIndex((e) => e.classList.contains('on') && e.getAttribute('data-active') === 'true'));
      assert(activeMpBefore === 0, `小程序首个圆点应为选中态，实际 ${activeMpBefore}`);
      await mp.locator('[data-testid="mp-banner"] [data-wxml-tag="swiper"]').dispatchEvent('click');
      await mp.waitForFunction(() => {
        const dots = [...document.querySelectorAll('[data-testid="mp-banner-dot"]')];
        return dots.findIndex((e) => e.classList.contains('on') && e.getAttribute('data-active') === 'true') === 1;
      }, null, { timeout: 5000 });
      await auditVisual(mp, 'quickfix-mp-banner-dots', '#mp-screen');
      await shootPhone(mp, 'quickfix-mp-banner-dots.png');

      const publishedData = await fetch(`${API}/api/page/${testPageId}`).then((r) => r.json());
      await mp.route('**/api/page/qf-single', (route) => route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({
          ...publishedData,
          page_id: 999999,
          is_home: false,
          blocks: [{ type: 'banner', key: 'single_only', props: { images: [{ asset_id: assets[0].id, url: assets[0].url }], height: 172 } }],
        }),
      }));
      await openMp('#/pages/index/index?id=qf-single');
      await mp.waitForSelector('[data-testid="mp-banner-img"]');
      assert(await mp.locator('[data-testid="mp-banner-dots"]').count() === 0, '小程序单张轮播不应渲染小圆点');
      await mp.unroute('**/api/page/qf-single');
      pass('快修 3：小程序多张轮播圆点数量与滑动选中态同步，单张不显示圆点');

      // 4. 我的页社区行图标存在、非白色描边且与底部导航社区图标同源
      const ts = Math.floor(Date.now() / 1000);
      const phone = `139${String(Date.now()).slice(-8)}`;
      const login = await fetch(`${API}/mp/auth/login`, {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({
          code: `mock-login:${ts}:quickfix${Date.now()}:nonce`,
          phone_code: `mock-phone:${ts}:${phone}:nonce`,
          agreed_terms: true,
          agreed_privacy: true,
        }),
      }).then((r) => r.json());
      assert(login.token, '快修小程序 C 端登录失败');
      await mp.goto(`${MP_PREVIEW}/#/pages/login/index`, { waitUntil: 'networkidle' });
      await mp.evaluate((token) => {
        window.localStorage.setItem('hope.mp.token', token);
        window.localStorage.removeItem('hope.mp.user');
      }, login.token);
      await openMp('#/pages/mine/index');
      await mp.waitForSelector('[data-testid="mine-community-entry"]', { timeout: 15000 });
      const iconInfo = await mp.locator('[data-testid="mine-community-entry"] image, [data-testid="mine-community-entry"] img').first().evaluate((img) => ({
        src: img.getAttribute('src'),
        complete: img.complete,
        naturalWidth: img.naturalWidth,
      }));
      assert(iconInfo.src === '/assets/icons/chat.svg' && iconInfo.complete && iconInfo.naturalWidth > 0, `社区行图标未正常加载：${JSON.stringify(iconInfo)}`);
      const svgText = await (await fetch(`${MP_PREVIEW}/assets/icons/chat.svg`)).text();
      assert(svgText.includes('stroke="#a1a1a6"') && !svgText.includes('#ffffff'), '社区 chat.svg 描边仍为不可见的白色');
      await auditVisual(mp, 'quickfix-mine-community-icon', '#mp-screen');
      pass('快修 4：我的页社区行图标存在、尺寸加载成功且与底部导航社区同为 chat.svg 灰色描边');

      // 5. 商品详情店铺跳转 + 店铺未配置空态
      const products = await fetch(`${API}/mp/products?page=1&page_size=1`).then((r) => r.json());
      const productId = products.items?.[0]?.id;
      assert(productId, '缺少可浏览商品');
      await openMp(`#/pages/product/detail?id=${productId}`);
      await mp.waitForSelector('[data-testid="add-cart-btn"]', { timeout: 15000 });
      assert(
        (await mp.locator('[data-testid="detail-shop-entry"]').count()) === 0
          && (await mp.locator('[data-testid="detail-contact-service"]').count()) === 0
          && (await mp.locator('[data-testid="detail-cart-entry"]').count()) === 0,
        'v2 详情底栏店铺/客服/购物车三图标已移除，不得残留',
      );
      await openMp('#/pages/index/index');
      await mp.waitForSelector('[data-testid="home-shop-header"]', { timeout: 15000 });
      await mp.evaluate(() => document.querySelector('[data-testid="home-shop-header"]').click());
      await mp.waitForFunction(() => location.hash.startsWith('#/pages/shop/index'), null, { timeout: 10000 });
      await mp.waitForSelector('[data-testid="mp-shop-page"]');
      await mp.waitForSelector('[data-testid="shop-content"], [data-testid="shop-empty-state"]', { timeout: 15000 });
      assert(!(await mp.textContent('#mp-toast') || '').includes('店铺装修模块未开发'), '点击店铺仍弹未开发提示');

      await mp.route('**/api/shop', (route) => route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({ configured: false, name: '', logo_asset_id: null, logo_url: null, intro: '', service_phone: '', business_hours: '', updated_at: null }),
      }));
      await openMp(`#/pages/product/detail?id=${productId}`);
      await mp.waitForSelector('[data-testid="add-cart-btn"]', { timeout: 15000 });
      assert((await mp.locator('[data-testid="detail-shop-entry"]').count()) === 0, 'v2 详情页不得残留店铺图标入口');
      await openMp('#/pages/index/index');
      await mp.waitForSelector('[data-testid="home-shop-header"]', { timeout: 15000 });
      await mp.evaluate(() => document.querySelector('[data-testid="home-shop-header"]').click());
      await mp.waitForFunction(() => location.hash.startsWith('#/pages/shop/index'), null, { timeout: 10000 });
      await mp.waitForSelector('[data-testid="shop-empty-state"]', { timeout: 15000 });
      const emptyText = await mp.textContent('[data-testid="shop-empty-state"]');
      assert(emptyText.includes('店铺信息暂未配置') && emptyText.includes('商家还未完善店铺资料'), `空态提示不明确：${emptyText}`);
      assert(await mp.locator('[data-testid="shop-error-state"]').count() === 0 && await mp.locator('[data-testid="shop-content"]').count() === 0, '未配置空态不应同时显示报错或正常内容');
      await auditVisual(mp, 'quickfix-shop-empty', '#mp-screen');
      await shootPhone(mp, 'quickfix-shop-empty.png');
      await mp.unroute('**/api/shop');
      pass('快修 5：v2 详情三图标移除后经首页店铺入口进入店铺页，未配置时显示明确空态且无报错');

      // 6. 购物车页无 onLoad / guestUnchecked 警告
      const cartWarnings = [];
      const onConsole = (m) => {
        if ((m.type() === 'warning' || m.type() === 'warn') && /onLoad|guestUnchecked|pages\/cart\/index|simple value/i.test(m.text())) cartWarnings.push(m.text());
      };
      const onPageError = (err) => {
        if (/onLoad|pages\/cart\/index/i.test(String(err))) cartWarnings.push(String(err));
      };
      mp.on('console', onConsole);
      mp.on('pageerror', onPageError);
      await openMp('#/pages/cart/index');
      await mp.waitForSelector('[data-testid="cart-page"]', { timeout: 15000 });
      await mp.waitForTimeout(800);
      mp.off('console', onConsole);
      mp.off('pageerror', onPageError);
      assert(cartWarnings.length === 0, `购物车 onLoad 相关警告未消除：${cartWarnings.join(' | ')}`);
      await auditVisual(mp, 'quickfix-cart-no-warning', '#mp-screen');
      pass('快修 6：进入购物车页正常加载，未出现 onLoad / guestUnchecked 页面警告');

      // 7. 佣金比例百分比显示、合计百分比、真实保存 bps 与批量弹窗文案
      const rulesRes = await apiJson('/admin/distribution/rules?page=1&page_size=20');
      const ruleItem = (rulesRes.items || [])[0];
      assert(ruleItem, '缺少佣金规则测试商品');
      await adminPage.goto(`${ADMIN}/#/admin/distribution/rules?keyword=${encodeURIComponent(ruleItem.spu_code || '')}`, { waitUntil: 'networkidle' });
      const editBtn = adminPage.locator(`[data-testid="rule-edit-btn-${ruleItem.product_id}"]`);
      await editBtn.waitFor({ timeout: 15000 });
      await editBtn.click();
      await adminPage.waitForSelector('[data-testid="rule-edit-modal"]');
      const initialL1 = await adminPage.inputValue('[data-testid="rule-edit-l1"]');
      const initialL2 = await adminPage.inputValue('[data-testid="rule-edit-l2"]');
      assert(/^\d+\.\d{2}%$/.test(initialL1) && /^\d+\.\d{2}%$/.test(initialL2), `编辑框初始值不是两位小数百分比：${initialL1}/${initialL2}`);
      const modalCleanText = [
        ...await adminPage.locator('[data-testid="rule-edit-modal"] label').allTextContents(),
        await adminPage.textContent('[data-testid="rule-edit-modal"] .d-kv-v'),
      ].join(' ');
      assert(!/BP|10000|万分比|\/\s*10000/i.test(modalCleanText), `编辑弹窗仍含 BP 或万分比术语：${modalCleanText}`);
      try {
        await adminPage.fill('[data-testid="rule-edit-l1"]', '12.34%');
        await adminPage.fill('[data-testid="rule-edit-l2"]', '5.67%');
        const previewMsg = await adminPage.textContent('[data-testid="rule-rate-preview"]');
        assert(previewMsg.includes('合计 18.01%') && !/BP|10000|\/\s*10000/i.test(previewMsg), `合计行未显示百分比：${previewMsg}`);
        await adminPage.fill('[data-testid="rule-edit-l1"]', '12.345%');
        assert(await adminPage.isDisabled('[data-testid="rule-edit-submit"]'), '三位小数佣金输入应被拦截');
        await adminPage.fill('[data-testid="rule-edit-l1"]', '12.34%');
        await adminPage.click('[data-testid="rule-edit-submit"]');
        await adminPage.waitForSelector('[data-testid="rule-edit-modal"]', { state: 'detached', timeout: 10000 });
        const afterSave = (await apiJson(`/admin/distribution/rules?keyword=${encodeURIComponent(ruleItem.name)}&page_size=50`)).items.find((i) => i.product_id === ruleItem.product_id);
        assert(afterSave.level1_bps === 1234 && afterSave.level2_bps === 567, `提交未按百分比折算为万分比：${afterSave.level1_bps}/${afterSave.level2_bps}`);

        await adminPage.click('[data-testid="rule-batch-open-btn"]');
        await adminPage.waitForSelector('[data-testid="rule-batch-modal"]');
        assert(await adminPage.inputValue('[data-testid="rule-batch-l1"]') === '8.00%' && await adminPage.inputValue('[data-testid="rule-batch-l2"]') === '4.00%', '批量弹窗默认比例未用两位小数百分比');
        const batchText = await adminPage.textContent('[data-testid="rule-batch-modal"]');
        assert(!/BP|万分比|\/\s*10000/i.test(batchText) && batchText.includes('合计 12.00%'), `批量弹窗文案仍含旧单位：${batchText}`);
        await adminPage.click('[data-testid="rule-batch-modal"] .dialog-close');
        await auditVisual(adminPage, 'quickfix-dist-percent');
        pass('快修 7：佣金比例编辑与批量弹窗均用两位小数百分比、无 BP/10000 文案、合计百分比且提交 bps 正确');
      } finally {
        await apiFetch(`/admin/distribution/rules/${ruleItem.product_id}`, 'PUT', { level1_bps: ruleItem.level1_bps, level2_bps: ruleItem.level2_bps });
      }

      // 8. 积分规则人话主区、唯一输入、高级默认收起与保存值
      const originalPointRule = await apiJson('/admin/marketing/points/rule');
      await adminPage.goto(`${ADMIN}/#/admin/marketing/points`, { waitUntil: 'networkidle' });
      await adminPage.waitForSelector('[data-testid="point-rule-current"]', { timeout: 15000 });
      try {
        const sentence = (await adminPage.textContent('[data-testid="point-rule-current"]')).replace(/\s+/g, ' ').trim();
        const expectedRatio = String(Number(originalPointRule.ratio));
        assert(sentence === `每消费 1 元返 ${expectedRatio} 积分`, `积分主区一句话异常：${sentence}`);
        assert(await adminPage.locator('[data-testid="marketing-points-page"] input').count() === 1, '积分规则页应只保留 1 个输入框');
        const advanced = adminPage.locator('[data-testid="point-rule-advanced"]');
        assert(await advanced.evaluate((el) => el.open) === false, '高级折叠默认应收起');
        assert(!(await adminPage.locator('.point-rule-advanced-body').isVisible()), '收起时 ratio_tenths 内容不可见');
        await auditVisual(adminPage, 'quickfix-points-collapsed');

        await advanced.locator('summary').click();
        assert(await advanced.evaluate((el) => el.open) === true && await adminPage.locator('.point-rule-advanced-body').isVisible(), '点击高级后应展开技术字段');
        assert((await advanced.textContent()).includes('ratio_tenths'), '高级内应保留 ratio_tenths 供排查');
        await advanced.locator('summary').click();
        assert(await advanced.evaluate((el) => el.open) === false, '再次点击高级应收起');

        const nextRatio = Number(originalPointRule.ratio) === 1 ? 2.5 : 1;
        await adminPage.fill('[data-testid="point-ratio-input"]', String(nextRatio));
        await adminPage.click('[data-testid="point-ratio-save"]');
        await adminPage.waitForFunction((want) => (document.querySelector('[data-testid="point-rule-current"]')?.textContent || '').includes(`返 ${want} 积分`), nextRatio, { timeout: 10000 });
        const savedPointRule = await apiJson('/admin/marketing/points/rule');
        assert(savedPointRule.ratio === nextRatio && savedPointRule.ratio_tenths === Math.round(nextRatio * 10), `积分保存接口值错误：${JSON.stringify(savedPointRule)}`);
        assert((await adminPage.textContent('[data-testid="point-rule-example"]')).includes(nextRatio === 1 ? '实付 80 元得 80 积分' : '示例：实付 80 元得'), '积分示例说明未保留');
        await auditVisual(adminPage, 'quickfix-points-saved');
        pass('快修 8：积分规则一句话直显、唯一输入、高级项默认收起且保存比例与返回展示一致');
      } finally {
        await apiFetch('/admin/marketing/points/rule', 'PUT', { ratio: originalPointRule.ratio });
      }

      assert(mpErrors.length === 0, `快修小程序页面出现未捕获异常：${mpErrors.join(' | ')}`);
      await shootPhone(mp, 'quickfix-mp-final.png');
    } finally {
      await apiFetch(`/admin/pages/${testPageId}`, 'DELETE').catch(() => {});
    }
  } finally {
    await adminCtx.close();
    await mpCtx.close();
  }
}
