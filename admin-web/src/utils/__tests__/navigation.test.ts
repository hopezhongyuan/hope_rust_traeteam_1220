import { describe, expect, it } from 'vitest';
import {
  NAV_MODULES,
  OVERVIEW_PERMISSION,
  defaultLandingPath,
  moduleForPath,
  tabMatchesPath,
  visibleModules,
  visibleTabsForModule,
} from '../navigation';

function checker(granted: string[]) {
  const set = new Set(granted);
  return (code: string) => set.has(code);
}

describe('PC 后台一级导航与页签配置', () => {
  it('一级菜单固定 10 项且顺序正确，素材并入商品且无旧编号', () => {
    expect(NAV_MODULES.map((m) => m.label)).toEqual([
      '功能导航', '商品', '订单', '用户', '库存', '营销', '分销', '装修', '数据', '设置',
    ]);
    expect(NAV_MODULES.find((m) => m.key === 'analytics')?.label).toBe('数据');
    expect(NAV_MODULES.map((m) => m.label).join('')).not.toMatch(/0[1-9]|10/);
    expect(NAV_MODULES.map((m) => m.label)).not.toContain('概览');
    expect(NAV_MODULES.find((m) => m.key === 'overview')?.tabs.map((t) => t.label)).toEqual(['功能导航']);
    const product = NAV_MODULES.find((m) => m.key === 'product')!;
    expect(product.tabs.map((t) => t.label)).toEqual(['商品列表', '分类管理', '素材中心', '上传队列']);
    expect(NAV_MODULES.some((m) => m.label === '素材')).toBe(false);
  });

  it('营销 9 个页签、装修 6 个页签（不含 QA 探测页），分销默认佣金配置', () => {
    expect(NAV_MODULES.find((m) => m.key === 'marketing')!.tabs).toHaveLength(9);
    const dec = NAV_MODULES.find((m) => m.key === 'decoration')!;
    expect(dec.tabs).toHaveLength(6);
    expect(dec.tabs.some((t) => t.key === 'dec-states' || t.path === '/admin/decoration/states')).toBe(false);
    expect(dec.tabs.some((t) => t.label.includes('异常与边界态'))).toBe(false);
    expect(NAV_MODULES.find((m) => m.key === 'distribution')!.tabs[0].label).toBe('佣金配置');
  });

  it('按权限逐页签过滤：上传队列、平台参数、导出中心专项控制', () => {
    const assetRead = checker(['asset:read']);
    const productMod = NAV_MODULES.find((m) => m.key === 'product')!;
    expect(visibleTabsForModule(productMod, assetRead).map((t) => t.label)).toEqual([
      '商品列表', '分类管理', '素材中心',
    ]);

    const platOnly = checker(['platform:read']);
    const settingsMod = NAV_MODULES.find((m) => m.key === 'settings')!;
    expect(visibleTabsForModule(settingsMod, platOnly).map((t) => t.label)).toEqual([
      '子账号', '角色与权限', '操作日志', '平台参数',
    ]);
    const noPlat = checker([]);
    expect(visibleTabsForModule(settingsMod, noPlat).map((t) => t.label)).not.toContain('平台参数');

    const exportOnly = checker(['analytics:export']);
    const analyticsMod = NAV_MODULES.find((m) => m.key === 'analytics')!;
    expect(visibleTabsForModule(analyticsMod, exportOnly).map((t) => t.label)).toEqual(['导出中心']);
    expect(visibleModules(exportOnly).find((e) => e.module.key === 'analytics')?.tabs[0].path).toBe('/admin/analytics/exports');
    expect(visibleModules(checker(['marketing:read'])).some((e) => e.module.key === 'analytics')).toBe(false);
  });

  it('功能导航权限控制与默认落点、无功能导航权限回退首个可访问菜单', () => {
    const withOverview = checker([OVERVIEW_PERMISSION, 'marketing:read']);
    expect(defaultLandingPath(withOverview)).toBe('/admin/overview');
    expect(visibleModules(withOverview)[0].module.label).toBe('功能导航');
    expect(visibleModules(withOverview)[0].module.label).not.toBe('概览');

    const withoutOverview = checker(['user:read', 'marketing:read']);
    const mods = visibleModules(withoutOverview);
    expect(mods[0].module.key).toBe('product');
    expect(defaultLandingPath(withoutOverview)).toBe('/admin/product');
    expect(mods.some((e) => e.module.key === 'overview')).toBe(false);

    const onlyOrder = defaultLandingPath(checker(['order:read']));
    expect(onlyOrder).toBe('/admin/product');
  });

  it('用户模块按 tag:read 过滤单页签仍保留 1 个页签；子路由归属对应页签与模块', () => {
    const userMod = NAV_MODULES.find((m) => m.key === 'user')!;
    expect(userMod.tabs.map((t) => t.label)).toEqual(['用户列表', '用户标签']);
    expect(visibleTabsForModule(userMod, checker(['user:read'])).map((t) => t.label)).toEqual(['用户列表']);
    expect(visibleTabsForModule(userMod, checker(['user:read', 'tag:read'])).map((t) => t.label)).toEqual(['用户列表', '用户标签']);
    expect(tabMatchesPath(userMod.tabs[0], '/admin/user/detail')).toBe(true);
    expect(tabMatchesPath(userMod.tabs[1], '/admin/user/tags')).toBe(true);
    expect(moduleForPath('/admin/user/tags')?.key).toBe('user');
    expect(moduleForPath('/admin/marketing/community/detail')?.key).toBe('marketing');
    expect(moduleForPath('/admin/decoration/edit')?.key).toBe('decoration');
    expect(moduleForPath('/admin/assets/upload')?.key).toBe('product');
    expect(moduleForPath('/admin/inventory/stocktake/42')?.key).toBe('inventory');
    expect(moduleForPath('/admin/analytics')?.key).toBe('analytics');
  });
});
