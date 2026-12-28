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
