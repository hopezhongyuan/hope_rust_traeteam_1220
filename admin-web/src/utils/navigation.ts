export interface NavTab {
  key: string;
  label: string;
  path: string;
  permission?: string;
  matchPaths: string[];
  matchPrefix?: boolean;
  testid: string;
  /** 内部验收页签：默认不出现在任何导航，仅超级管理员显式开启「内部验收」后可见。 */
  internal?: boolean;
}

export interface NavModule {
  key: string;
  label: string;
  icon: string;
  tabs: NavTab[];
}

export const OVERVIEW_PERMISSION = 'overview:read';
export const OVERVIEW_PATH = '/admin/overview';

export const NAV_MODULES: NavModule[] = [
  {
    key: 'overview',
    label: '功能导航',
    icon: 'overview',
    tabs: [
      { key: 'overview', label: '功能导航', path: OVERVIEW_PATH, permission: OVERVIEW_PERMISSION, matchPaths: [OVERVIEW_PATH], testid: 'tab-overview' },
    ],
  },
  {
    key: 'product',
    label: '商品',
    icon: 'bag',
    tabs: [
      { key: 'product-list', label: '商品列表', path: '/admin/product', matchPaths: ['/admin/product', '/admin/product/edit'], testid: 'tab-product-list' },
      { key: 'product-category', label: '分类管理', path: '/admin/category', matchPaths: ['/admin/category'], testid: 'tab-product-category' },
      { key: 'asset-center', label: '素材中心', path: '/admin/assets', permission: 'asset:read', matchPaths: ['/admin/assets'], testid: 'tab-asset-center' },
      { key: 'asset-upload', label: '上传队列', path: '/admin/assets/upload', permission: 'asset:upload', matchPaths: ['/admin/assets/upload'], testid: 'tab-asset-upload' },
    ],
  },
  {
    key: 'order',
    label: '订单',
    icon: 'doc',
    tabs: [
      { key: 'order-list', label: '订单列表', path: '/admin/order', permission: 'order:read', matchPaths: ['/admin/order', '/admin/order/detail'], testid: 'tab-order-list' },
      { key: 'after-sale', label: '售后管理', path: '/admin/after-sale', permission: 'order:read', matchPaths: ['/admin/after-sale', '/admin/after-sale/detail'], testid: 'tab-after-sale' },
    ],
  },
  {
    key: 'user',
    label: '用户',
    icon: 'user',
    tabs: [
      { key: 'user-list', label: '用户列表', path: '/admin/user', permission: 'user:read', matchPaths: ['/admin/user', '/admin/user/detail'], testid: 'tab-user-list' },
      { key: 'user-tags', label: '用户标签', path: '/admin/user/tags', permission: 'tag:read', matchPaths: ['/admin/user/tags', '/admin/tags'], testid: 'tab-user-tags' },
    ],
  },
  {
    key: 'inventory',
    label: '库存',
    icon: 'box',
    tabs: [
      { key: 'inventory-balance', label: '库存台账', path: '/admin/inventory', permission: 'inventory:read', matchPaths: ['/admin/inventory'], testid: 'tab-inventory-balance' },
      { key: 'stock-in', label: '入库单', path: '/admin/inventory/in', permission: 'inventory:read', matchPaths: ['/admin/inventory/in', '/admin/inventory/in/new'], testid: 'tab-stock-in' },
      { key: 'stock-out', label: '出库单', path: '/admin/inventory/out', permission: 'inventory:read', matchPaths: ['/admin/inventory/out', '/admin/inventory/out/new'], testid: 'tab-stock-out' },
      { key: 'stocktake', label: '盘点单', path: '/admin/inventory/stocktake', permission: 'inventory:read', matchPaths: ['/admin/inventory/stocktake'], matchPrefix: true, testid: 'tab-stocktake' },
      { key: 'inventory-ledger', label: '库存流水', path: '/admin/inventory/ledger', permission: 'inventory:read', matchPaths: ['/admin/inventory/ledger'], testid: 'tab-inventory-ledger' },
      { key: 'inventory-states', label: '异常与边界态', path: '/admin/inventory/states', permission: 'inventory:read', matchPaths: ['/admin/inventory/states'], testid: 'tab-inventory-states', internal: true },
    ],
  },
  {
    key: 'marketing',
    label: '营销',
    icon: 'tag',
    tabs: [
      { key: 'mkt-levels', label: '会员等级', path: '/admin/marketing/levels', permission: 'marketing:read', matchPaths: ['/admin/marketing/levels'], testid: 'tab-mkt-levels' },
      { key: 'mkt-points', label: '积分规则', path: '/admin/marketing/points', permission: 'marketing:read', matchPaths: ['/admin/marketing/points'], testid: 'tab-mkt-points' },
      { key: 'mkt-exchange-goods', label: '兑换商品', path: '/admin/marketing/exchange-goods', permission: 'marketing:read', matchPaths: ['/admin/marketing/exchange-goods'], testid: 'tab-mkt-exchange-goods' },
      { key: 'mkt-exchanges', label: '兑换记录', path: '/admin/marketing/exchanges', permission: 'marketing:read', matchPaths: ['/admin/marketing/exchanges'], testid: 'tab-mkt-exchanges' },
      { key: 'mkt-coupons', label: '优惠券', path: '/admin/marketing/coupons', permission: 'marketing:read', matchPaths: ['/admin/marketing/coupons'], testid: 'tab-mkt-coupons' },
      { key: 'mkt-coupon-grants', label: '发放与领取', path: '/admin/marketing/coupon-grants', permission: 'marketing:read', matchPaths: ['/admin/marketing/coupon-grants'], testid: 'tab-mkt-coupon-grants' },
      { key: 'mkt-ads', label: '弹窗广告', path: '/admin/marketing/ads', permission: 'marketing:read', matchPaths: ['/admin/marketing/ads'], testid: 'tab-mkt-ads' },
      { key: 'mkt-community', label: '社区审核', path: '/admin/marketing/community', permission: 'marketing:read', matchPaths: ['/admin/marketing/community', '/admin/marketing/community/detail'], testid: 'tab-mkt-community' },
      { key: 'mkt-states', label: '边界说明', path: '/admin/marketing/states', permission: 'marketing:read', matchPaths: ['/admin/marketing/states'], testid: 'tab-mkt-states', internal: true },
    ],
  },
  {
    key: 'distribution',
    label: '分销',
    icon: 'link',
    tabs: [
      { key: 'dist-rules', label: '佣金配置', path: '/admin/distribution/rules', permission: 'distribution:read', matchPaths: ['/admin/distribution/rules'], testid: 'tab-dist-rules' },
      { key: 'dist-distributors', label: '分销员', path: '/admin/distribution', permission: 'distribution:read', matchPaths: ['/admin/distribution', '/admin/distribution/detail'], testid: 'tab-dist-distributors' },
      { key: 'dist-commissions', label: '佣金与结算', path: '/admin/distribution/commissions', permission: 'distribution:read', matchPaths: ['/admin/distribution/commissions'], testid: 'tab-dist-commissions' },
      { key: 'dist-withdrawals', label: '提现审核', path: '/admin/distribution/withdrawals', permission: 'distribution:read', matchPaths: ['/admin/distribution/withdrawals'], testid: 'tab-dist-withdrawals' },
      { key: 'dist-states', label: '异常与冲突处理', path: '/admin/distribution/states', permission: 'distribution:read', matchPaths: ['/admin/distribution/states'], testid: 'tab-dist-states', internal: true },
    ],
  },
  {
    key: 'decoration',
    label: '装修',
    icon: 'home',
    tabs: [
      { key: 'dec-pages', label: '微页面', path: '/admin/decoration', permission: 'decoration:read', matchPaths: ['/admin/decoration', '/admin/decoration/edit', '/admin/decoration/preview'], testid: 'tab-dec-pages' },
      { key: 'dec-nav', label: '底部导航', path: '/admin/decoration/nav', permission: 'decoration:read', matchPaths: ['/admin/decoration/nav'], testid: 'tab-dec-nav' },
      { key: 'dec-theme', label: '主题', path: '/admin/decoration/theme', permission: 'decoration:read', matchPaths: ['/admin/decoration/theme'], testid: 'tab-dec-theme' },
      { key: 'dec-shop', label: '店铺信息', path: '/admin/decoration/shop', permission: 'decoration:read', matchPaths: ['/admin/decoration/shop'], testid: 'tab-dec-shop' },
      { key: 'dec-terms', label: '条款与隐私', path: '/admin/decoration/terms', permission: 'decoration:read', matchPaths: ['/admin/decoration/terms'], testid: 'tab-dec-terms' },
      { key: 'dec-consents', label: '同意记录', path: '/admin/decoration/consents', permission: 'decoration:read', matchPaths: ['/admin/decoration/consents'], testid: 'tab-dec-consents' },
    ],
  },
  {
    key: 'analytics',
    label: '数据',
    icon: 'chart',
    tabs: [
      { key: 'an-overview', label: '经营总览', path: '/admin/analytics/overview', permission: 'analytics:read', matchPaths: ['/admin/analytics', '/admin/analytics/overview'], testid: 'tab-an-overview' },
      { key: 'an-goods', label: '商品与分类', path: '/admin/analytics/goods', permission: 'analytics:read', matchPaths: ['/admin/analytics/goods'], testid: 'tab-an-goods' },
      { key: 'an-dist', label: '分销分析', path: '/admin/analytics/distributors', permission: 'analytics:read', matchPaths: ['/admin/analytics/distributors'], testid: 'tab-an-dist' },
      { key: 'an-users', label: '用户分析', path: '/admin/analytics/users', permission: 'analytics:read', matchPaths: ['/admin/analytics/users'], testid: 'tab-an-users' },
      { key: 'an-exports', label: '导出中心', path: '/admin/analytics/exports', permission: 'analytics:export', matchPaths: ['/admin/analytics/exports'], testid: 'tab-an-exports' },
      { key: 'an-scopes', label: '数据范围', path: '/admin/analytics/scopes', permission: 'analytics:read', matchPaths: ['/admin/analytics/scopes'], testid: 'tab-an-scopes', internal: true },
      { key: 'an-states', label: '批次与对账', path: '/admin/analytics/states', permission: 'analytics:read', matchPaths: ['/admin/analytics/states'], testid: 'tab-an-states', internal: true },
    ],
  },
  {
    key: 'settings',
    label: '设置',
    icon: 'sliders',
    tabs: [
      { key: 'settings-account', label: '子账号', path: '/admin/settings/account', matchPaths: ['/admin/settings/account', '/admin/settings/self-reset'], testid: 'tab-settings-account' },
      { key: 'settings-role', label: '角色与权限', path: '/admin/settings/role', matchPaths: ['/admin/settings/role'], testid: 'tab-settings-role' },
      { key: 'settings-log', label: '操作日志', path: '/admin/settings/log', matchPaths: ['/admin/settings/log'], testid: 'tab-settings-log' },
      { key: 'settings-platform', label: '平台参数', path: '/admin/settings/platform', permission: 'platform:read', matchPaths: ['/admin/settings/platform'], testid: 'tab-settings-platform' },
    ],
  },
];

export function tabMatchesPath(tab: NavTab, path: string): boolean {
  if (tab.matchPaths.includes(path)) return true;
  if (tab.matchPrefix) {
    return tab.matchPaths.some((base) => path.startsWith(`${base}/`));
  }
  return false;
}

export interface NavVisibilityOptions {
  /** 是否包含内部验收页签；默认 false，商户导航永不渲染内部验收内容。 */
  includeInternal?: boolean;
}

export function visibleTabsForModule(
  mod: NavModule,
  hasPermission: (code: string) => boolean,
  options: NavVisibilityOptions = {},
): NavTab[] {
  return mod.tabs.filter(
    (tab) => (!tab.internal || options.includeInternal === true) && (!tab.permission || hasPermission(tab.permission)),
  );
}

export function visibleModules(
  hasPermission: (code: string) => boolean,
  options: NavVisibilityOptions = {},
): Array<{ module: NavModule; tabs: NavTab[] }> {
  return NAV_MODULES
    .map((module) => ({ module, tabs: visibleTabsForModule(module, hasPermission, options) }))
    .filter((entry) => entry.tabs.length > 0);
}

export interface InternalNavTab extends NavTab {
  moduleKey: string;
  moduleLabel: string;
}

/** 内部验收页签清单（独立「内部验收」分组使用，仅超级管理员显式开启后可见）。 */
export function internalNavTabs(hasPermission: (code: string) => boolean): InternalNavTab[] {
  const list: InternalNavTab[] = [];
  for (const mod of NAV_MODULES) {
    for (const tab of mod.tabs) {
      if (!tab.internal) continue;
      if (tab.permission && !hasPermission(tab.permission)) continue;
      list.push({ ...tab, moduleKey: mod.key, moduleLabel: mod.label });
    }
  }
  return list;
}

export function isInternalPath(path: string): boolean {
  return NAV_MODULES.some((mod) => mod.tabs.some((tab) => tab.internal && tabMatchesPath(tab, path)));
}

export function defaultLandingPath(hasPermission: (code: string) => boolean): string {
  const first = visibleModules(hasPermission)[0];
  return first ? first.tabs[0].path : '/admin/product';
}

export function moduleForPath(path: string, fromPath?: string): NavModule | null {
  const target = fromPath || path;
  for (const mod of NAV_MODULES) {
    if (mod.tabs.some((tab) => tabMatchesPath(tab, target))) return mod;
  }
  if (target.startsWith('/admin/assets')) return NAV_MODULES.find((m) => m.key === 'product') || null;
  return null;
}
