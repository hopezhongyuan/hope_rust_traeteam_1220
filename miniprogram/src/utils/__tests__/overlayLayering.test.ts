import fs from 'node:fs';
import path from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';

afterEach(() => {
  vi.unstubAllGlobals();
});

vi.mock('../../api/decoration', () => ({
  fetchMpNav: vi.fn(),
  fetchMpShop: vi.fn(),
  fetchMpTheme: vi.fn(),
  fetchMpDecoPage: vi.fn(),
}));
vi.mock('../../api/cart', () => ({
  getCartBadgeText: vi.fn(),
  addProductSkuToCart: vi.fn(),
  clearInvalidCartItems: vi.fn(),
}));
vi.mock('../../api/user', () => ({
  fetchMpMe: vi.fn(),
  mpLogout: vi.fn(),
  refreshSessionToken: vi.fn(),
}));
vi.mock('../session', () => ({
  clearSession: vi.fn(),
  getAccessToken: vi.fn(() => ''),
  updateCachedUser: vi.fn(),
}));

const MP_SRC = path.resolve(__dirname, '../..');

function zIndexOf(css: string, selector: string): number {
  const escaped = selector.replace('.', '\\.');
  const re = new RegExp(`${escaped}\\s*\\{[^}]*?z-index:\\s*(\\d+)`, 's');
  const m = css.match(re);
  if (!m) throw new Error(`未找到 ${selector} 的 z-index`);
  return Number(m[1]);
}

function ruleBody(css: string, selector: string): string {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const m = css.match(new RegExp(`(?:^|\\})\\s*${escaped}\\s*\\{([^}]*)\\}`, 'm'));
  if (!m) throw new Error(`未找到规则 ${selector}`);
  return m[1];
}

function cssTokens(value: string): string[] {
  const out: string[] = [];
  let depth = 0;
  let cur = '';
  for (const ch of value.trim()) {
    if (ch === '(') depth += 1;
    if (ch === ')') depth -= 1;
    if (/\s/.test(ch) && depth === 0) {
      if (cur) { out.push(cur); cur = ''; }
    } else {
      cur += ch;
    }
  }
  if (cur) out.push(cur);
  return out;
}

function bottomPaddingOf(css: string, selector: string): string {
  const body = ruleBody(css, selector);
  const explicit = body.match(/(?:^|;)\s*padding-bottom:\s*([^;]+)/);
  if (explicit) return explicit[1].trim();
  const shorthand = body.match(/(?:^|;)\s*padding:\s*([^;]+)/);
  if (!shorthand) throw new Error(`${selector} 未声明 padding`);
  const parts = cssTokens(shorthand[1]);
  return parts[parts.length - 1];
}

async function loadPageBlueprint(load: () => Promise<unknown>): Promise<Record<string, any>> {
  let blueprint: Record<string, any> | undefined;
  vi.stubGlobal('Page', (opts: Record<string, any>) => { blueprint = opts; });
  vi.resetModules();
  await load();
  if (!blueprint) throw new Error('Page 未注册');
  return blueprint;
}

function pageContext(blueprint: Record<string, any>) {
  return {
    data: { ...blueprint.data },
    setData(patch: Record<string, unknown>) { Object.assign(this.data, patch); },
  };
}

describe('共享底栏之上的浮层层级规范', () => {
  const appWxss = fs.readFileSync(path.join(MP_SRC, 'app.wxss'), 'utf8');
  const cartWxss = fs.readFileSync(path.join(MP_SRC, 'pages/cart/index.wxss'), 'utf8');
  const tabZ = zIndexOf(appWxss, '.mtab');

  it('规格弹层、列表加购弹层、清理确认弹层的遮罩与面板层级均高于共享底栏', () => {
    const sheetMaskZ = zIndexOf(appWxss, '.msheet-mask');
    const sheetZ = zIndexOf(appWxss, '.msheet');
    const cartMaskZ = zIndexOf(cartWxss, '.cart-alert-mask');
    const cartAlertZ = zIndexOf(cartWxss, '.cart-alert');

    expect(sheetMaskZ).toBeGreaterThan(tabZ);
    expect(sheetZ).toBeGreaterThan(sheetMaskZ);
    expect(cartMaskZ).toBeGreaterThan(tabZ);
    expect(cartAlertZ).toBeGreaterThan(cartMaskZ);
  });

  it('列表加购弹层与购物车清理弹层打开时拦截底栏跳转，关闭后恢复', async () => {
    const relaunch = vi.fn();
    vi.stubGlobal('wx', { reLaunch: relaunch, showToast: vi.fn(), navigateTo: vi.fn() });
    const tabEvent = { currentTarget: { dataset: { navType: 'mine', navTarget: '' } } };

    const listBp = await loadPageBlueprint(() => import('../../pages/product/list'));
    const listCtx = pageContext(listBp);
    listCtx.data.addSheetVisible = true;
    listBp.onTabTap.call(listCtx, tabEvent);
    expect(relaunch).not.toHaveBeenCalled();
    listCtx.data.addSheetVisible = false;
    listBp.onTabTap.call(listCtx, tabEvent);
    expect(relaunch).toHaveBeenCalledTimes(1);

    const cartBp = await loadPageBlueprint(() => import('../../pages/cart/index'));
    const cartCtx = pageContext(cartBp);
    cartCtx.data.clearConfirmVisible = true;
    cartBp.onTabTap.call(cartCtx, tabEvent);
    expect(relaunch).toHaveBeenCalledTimes(1);
    cartCtx.data.clearConfirmVisible = false;
    cartBp.onTabTap.call(cartCtx, tabEvent);
    expect(relaunch).toHaveBeenCalledTimes(2);
  });
});

describe('D-17-01 底部吸附操作区安全区适配', () => {
  const appWxss = fs.readFileSync(path.join(MP_SRC, 'app.wxss'), 'utf8');
  const detailWxss = fs.readFileSync(path.join(MP_SRC, 'pages/product/detail.wxss'), 'utf8');
  const safeBottom = (css: string, selector: string) => bottomPaddingOf(css, selector);

  it('列表与详情加购弹层共用 .cart-sheet-foot 底部内边距叠加 safe-area-inset-bottom', () => {
    expect(safeBottom(appWxss, '.cart-sheet-foot')).toContain('calc(');
    expect(safeBottom(appWxss, '.cart-sheet-foot')).toContain('env(safe-area-inset-bottom');
  });

  it('详情选规格弹层 .msheet-foot 底部内边距叠加 safe-area-inset-bottom', () => {
    expect(safeBottom(detailWxss, '.msheet-foot')).toContain('calc(');
    expect(safeBottom(detailWxss, '.msheet-foot')).toContain('env(safe-area-inset-bottom');
  });

  it('详情底部操作条 .mbar 底部内边距与高度同步叠加安全区，避免挤压 44px 按钮', () => {
    expect(safeBottom(detailWxss, '.mbar')).toContain('env(safe-area-inset-bottom');
    const barBody = ruleBody(detailWxss, '.mbar');
    expect(barBody).toMatch(/flex(?:-basis)?:\s*[^;]*env\(safe-area-inset-bottom/);
    expect(ruleBody(detailWxss, '.mbar-m6')).toMatch(/flex-basis:\s*calc\([^;]*env\(safe-area-inset-bottom/);
  });

  it('保持既有弹层与底栏层级数值不变（mtab 40 / mbar 5 / mask 100 / sheet 101）', () => {
    expect(zIndexOf(appWxss, '.mtab')).toBe(40);
    expect(zIndexOf(appWxss, '.msheet-mask')).toBe(100);
    expect(zIndexOf(appWxss, '.msheet')).toBe(101);
    expect(zIndexOf(detailWxss, '.mbar')).toBe(5);
  });
});
