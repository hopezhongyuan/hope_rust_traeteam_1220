import { reactive } from 'vue';

const HASH_ALIASES: Record<string, string> = {
  ov: '/admin/overview',
  'admin-overview': '/admin/overview',
  cat: '/admin/category',
  list: '/admin/product',
  edit: '/admin/product/edit',
  schedule: '/admin/product',
  '403': '/admin/403',
  catmodal: '/admin/category',
  inv: '/admin/inventory',
  ledger: '/admin/inventory',
  in: '/admin/inventory/in',
  'in-new': '/admin/inventory/in/new',
  out: '/admin/inventory/out',
  'out-new': '/admin/inventory/out/new',
  cnt: '/admin/inventory/stocktake',
  log: '/admin/inventory/ledger',
  states: '/admin/inventory/states',
  assets: '/admin/assets',
  asset: '/admin/assets',
  'asset-list': '/admin/assets',
  'asset-upload': '/admin/assets/upload',
  upload: '/admin/assets/upload',
  'picker-single': '/admin/assets',
  'picker-multi': '/admin/assets',
  login: '/admin/login',
  settings: '/admin/settings/account',
  account: '/admin/settings/account',
  role: '/admin/settings/role',
  'settings-log': '/admin/settings/log',
  'self-reset': '/admin/settings/self-reset',
  platform: '/admin/settings/platform',
  'platform-params': '/admin/settings/platform',
  user: '/admin/user',
  'user-list': '/admin/user',
  tags: '/admin/user/tags',
  'user-tags': '/admin/user/tags',
  utags: '/admin/user/tags',
  'user-detail': '/admin/user/detail',
  udetail: '/admin/user/detail',
  order: '/admin/order',
  orders: '/admin/order',
  'order-detail': '/admin/order/detail',
  aftersale: '/admin/after-sale',
  'after-sale': '/admin/after-sale',
  'aftersale-detail': '/admin/after-sale/detail',
  drules: '/admin/distribution/rules',
  dists: '/admin/distribution',
  dist: '/admin/distribution',
  ddist: '/admin/distribution',
  ddetail: '/admin/distribution/detail',
  'dist-detail': '/admin/distribution/detail',
  dledger: '/admin/distribution/commissions',
  dwd: '/admin/distribution/withdrawals',
  dstates: '/admin/distribution/states',
  pages: '/admin/decoration',
  editor: '/admin/decoration/edit',
  preview: '/admin/decoration/preview',
  nav: '/admin/decoration/nav',
  theme: '/admin/decoration/theme',
  shop: '/admin/decoration/shop',
  terms: '/admin/decoration/terms',
  consents: '/admin/decoration/consents',
  'dec-pages': '/admin/decoration',
  'dec-editor': '/admin/decoration/edit',
  'dec-preview': '/admin/decoration/preview',
  'dec-nav': '/admin/decoration/nav',
  'dec-theme': '/admin/decoration/theme',
  'dec-shop': '/admin/decoration/shop',
  'dec-terms': '/admin/decoration/terms',
  'dec-consents': '/admin/decoration/consents',
  'dec-states': '/admin/decoration/states',
  levels: '/admin/marketing/levels',
  'level-edit': '/admin/marketing/levels',
  points: '/admin/marketing/points',
  goods: '/admin/marketing/exchange-goods',
  exorders: '/admin/marketing/exchanges',
  coupons: '/admin/marketing/coupons',
  'coupon-new': '/admin/marketing/coupons',
  issue: '/admin/marketing/coupon-grants',
  popup: '/admin/marketing/ads',
  'ad-edit': '/admin/marketing/ads',
  audit: '/admin/marketing/community',
  'audit-detail': '/admin/marketing/community/detail',
  'mkt-states': '/admin/marketing/states',
  'mk-levels': '/admin/marketing/levels',
  'mk-points': '/admin/marketing/points',
  'mk-goods': '/admin/marketing/exchange-goods',
  'mk-exorders': '/admin/marketing/exchanges',
  'mk-coupons': '/admin/marketing/coupons',
  'mk-issue': '/admin/marketing/coupon-grants',
  'mk-popup': '/admin/marketing/ads',
  'mk-audit': '/admin/marketing/community',
  'mk-audit-detail': '/admin/marketing/community/detail',
  overview: '/admin/analytics/overview',
  'an-overview': '/admin/analytics/overview',
  analytics: '/admin/analytics/overview',
  'an-goods': '/admin/analytics/goods',
  'an-dist': '/admin/analytics/distributors',
  users: '/admin/analytics/users',
  'an-users': '/admin/analytics/users',
  exports: '/admin/analytics/exports',
  perms: '/admin/analytics/scopes',
  'an-states': '/admin/analytics/states',
  'export-new': '/admin/analytics/exports',
};

const PATH_TO_SHORT: Record<string, string> = {
  '/admin/category': 'cat',
  '/admin/product': 'list',
  '/admin/product/edit': 'edit',
  '/admin/403': '403',
  '/admin/inventory': 'inv',
  '/admin/inventory/in': 'in',
  '/admin/inventory/out': 'out',
  '/admin/inventory/stocktake': 'cnt',
  '/admin/inventory/ledger': 'log',
  '/admin/assets': 'assets',
  '/admin/assets/upload': 'asset-upload',
  '/admin/login': 'login',
  '/admin/settings/account': 'account',
  '/admin/settings/role': 'role',
  '/admin/settings/log': 'settings-log',
  '/admin/settings/self-reset': 'self-reset',
  '/admin/settings/platform': 'platform',
  '/admin/user': 'user',
  '/admin/user/detail': 'user-detail',
  '/admin/user/tags': 'user-tags',
  '/admin/order': 'order',
  '/admin/order/detail': 'order-detail',
  '/admin/after-sale': 'aftersale',
  '/admin/after-sale/detail': 'aftersale-detail',
  '/admin/distribution/rules': 'drules',
  '/admin/distribution': 'dists',
  '/admin/distribution/detail': 'ddetail',
  '/admin/distribution/commissions': 'dledger',
  '/admin/distribution/withdrawals': 'dwd',
  '/admin/distribution/states': 'dstates',
  '/admin/decoration': 'dec-pages',
  '/admin/decoration/edit': 'dec-editor',
  '/admin/decoration/preview': 'dec-preview',
  '/admin/decoration/nav': 'dec-nav',
  '/admin/decoration/theme': 'dec-theme',
  '/admin/decoration/shop': 'dec-shop',
  '/admin/decoration/terms': 'dec-terms',
  '/admin/decoration/consents': 'dec-consents',
  '/admin/decoration/states': 'dec-states',
  '/admin/marketing/levels': 'mk-levels',
  '/admin/marketing/points': 'mk-points',
  '/admin/marketing/exchange-goods': 'mk-goods',
  '/admin/marketing/exchanges': 'mk-exorders',
  '/admin/marketing/coupons': 'mk-coupons',
  '/admin/marketing/coupon-grants': 'mk-issue',
  '/admin/marketing/ads': 'mk-popup',
  '/admin/marketing/community': 'mk-audit',
  '/admin/marketing/community/detail': 'mk-audit-detail',
  '/admin/marketing/states': 'mkt-states',
  '/admin/analytics/overview': 'overview',
  '/admin/analytics/goods': 'an-goods',
  '/admin/analytics/distributors': 'an-dist',
  '/admin/analytics/users': 'users',
  '/admin/analytics/exports': 'exports',
  '/admin/analytics/scopes': 'perms',
  '/admin/analytics/states': 'an-states',
};

export interface RouteState {
  path: string;
  query: Record<string, string>;
  fullKey: string;
}

function parseLocation(hash: string): { path: string; query: Record<string, string>; raw: string } {
  const raw = hash.replace(/^#/, '') || 'ov';
  const [head, queryStr = ''] = raw.split('?');
  const query: Record<string, string> = {};
  new URLSearchParams(queryStr).forEach((value, key) => {
    query[key] = value;
  });
  const cleanHead = head.startsWith('/') ? head : `/${head}`;
  const mapped = cleanHead.startsWith('/admin/') ? cleanHead : HASH_ALIASES[head] || '/admin/product';
  if (head === 'schedule' || cleanHead === '/schedule') query.openSchedule = query.openSchedule || '1';
  if (head === 'catmodal') query.openModal = 'create';
  if (head === 'level-edit' || head === 'ad-edit') query.editId = query.editId || query.id || '';
  if (head === 'coupon-new') query.open = query.open || 'create';
  if (head === 'asset-list') query.view = query.view || 'list';
  if (head === 'export-new') query.open = 'create';
  if (head === 'picker-single') query.picker = query.picker || 'single';
  if (head === 'picker-multi') {
    query.picker = query.picker || 'multiple';
    query.limit = query.limit || '5';
  }
  return { path: mapped, query, raw };
}

export const route = reactive<RouteState>({
  path: '/admin/product',
  query: {},
  fullKey: 'list',
});

export function syncRoute(): void {
  const parsed = parseLocation(window.location.hash);
  route.path = parsed.path;
  route.query = parsed.query;
  const qs = new URLSearchParams(parsed.query).toString();
  route.fullKey = qs ? `${parsed.path}?${qs}` : parsed.path;
}

export function navigate(
  pathOrShort: string,
  query: Record<string, string | number | boolean | undefined> = {},
  options: { replace?: boolean } = {},
): void {
  const isShort = Boolean(HASH_ALIASES[pathOrShort]);
  const path = isShort ? HASH_ALIASES[pathOrShort] : pathOrShort;
  const params = new URLSearchParams();
  for (const [k, v] of Object.entries(query)) {
    if (v !== undefined && v !== '') params.set(k, String(v));
  }
  if (pathOrShort === 'schedule' && !params.has('openSchedule')) params.set('openSchedule', '1');
  if (pathOrShort === 'asset-list' && !params.has('view')) params.set('view', 'list');
  if (pathOrShort === 'picker-single' && !params.has('picker')) params.set('picker', 'single');
  if (pathOrShort === 'picker-multi' && !params.has('picker')) {
    params.set('picker', 'multiple');
    if (!params.has('limit')) params.set('limit', '5');
  }
  const qs = params.toString();
  const short = PATH_TO_SHORT[path] || (pathOrShort === 'schedule' ? 'schedule' : pathOrShort);
  const hash = `#${short}${qs ? `?${qs}` : ''}`;
  if (options.replace) {
    history.replaceState(null, '', `${location.pathname}${location.search}${hash}`);
    syncRoute();
  } else {
    history.pushState(null, '', `${location.pathname}${location.search}${hash}`);
    syncRoute();
  }
  window.scrollTo({ top: 0 });
}

/** 跳转带查询串的完整内部路径（如 401 后恢复原路由与筛选参数）。 */
export function navigateFull(fullPath: string, options: { replace?: boolean } = {}): void {
  const raw = fullPath.startsWith('/') ? fullPath.slice(1) : fullPath;
  const [head, queryStr = ''] = raw.split('?');
  const query: Record<string, string> = {};
  new URLSearchParams(queryStr).forEach((value, key) => {
    query[key] = value;
  });
  const path = head.startsWith('admin/') ? `/${head}` : HASH_ALIASES[head] || `/${head}`;
  navigate(path, query, options);
}

window.addEventListener('popstate', syncRoute);
window.addEventListener('hashchange', syncRoute);
syncRoute();
