import { fetchMpNav, type MpNavData } from '../api/decoration';
import {
  NAV_DEFAULT_ICONS,
  executeLinkAction,
  resolveLinkAction,
  type NavItemView,
} from './decoration';

export interface SharedTabBarContext {
  /** 当前页短名（home / category / product-list / cart / mine / shop）或页面路由。 */
  page: string;
  categoryId?: string | number | null;
  pageId?: string | number | null;
  isHome?: boolean;
}

const FALLBACK_ITEMS: Array<Record<string, any>> = [
  { text: '首页', link: { type: 'page', target_id: null } },
  { text: '分类', link: { type: 'category', target_id: null } },
  { text: '购物车', link: { type: 'cart', target_id: null } },
  { text: '我的', link: { type: 'mine', target_id: null } },
];

function pageKind(page: string): string {
  if (page === 'cart' || page.endsWith('/pages/cart/index')) return 'cart';
  if (page === 'mine' || page.endsWith('/pages/mine/index')) return 'mine';
  if (page === 'community' || page.endsWith('/pages/community/index')) return 'community';
  if (page === 'category' || page.endsWith('/pages/category/index')) return 'category';
  if (page === 'product-list' || page.endsWith('/pages/product/list')) return 'product-list';
  if (page === 'shop' || page.endsWith('/pages/shop/index')) return 'shop';
  if (page === 'home' || page.endsWith('/pages/index/index')) return 'home';
  return page;
}

function hasTarget(target: string | number | ''): boolean {
  return target !== '' && target !== null && target !== undefined && String(target) !== '';
}

function isSharedTabActive(navType: string, navTarget: string | number | '', context: SharedTabBarContext): boolean {
  const kind = pageKind(context.page);
  if (kind === 'cart' || kind === 'mine' || kind === 'community') return navType === kind;
  if (kind === 'category') return navType === 'category';
  if (kind === 'product-list') {
    if (navType === 'product_list') return true;
    // 兼容旧导航配置：分类 tab 带目标分类且列表页按该分类打开时高亮该分类 tab
    return navType === 'category'
      && hasTarget(navTarget)
      && context.categoryId !== undefined
      && context.categoryId !== null
      && String(navTarget) === String(context.categoryId);
  }
  if (kind === 'home') {
    if (navType !== 'page') return false;
    const hasPageId = context.pageId !== undefined && context.pageId !== null && Number(context.pageId) > 0;
    if (hasPageId) {
      return hasTarget(navTarget)
        ? Number(navTarget) === Number(context.pageId)
        : context.isHome !== false;
    }
    return !hasTarget(navTarget);
  }
  if (kind === 'shop') {
    return navType === 'shop' || (navType === 'path' && String(navTarget) === '/pages/shop/index');
  }
  return false;
}

/** 按当前页上下文计算唯一高亮项，供首次构建与页面数据就绪后复用。 */
export function refreshSharedTabBarActive(items: NavItemView[], context: SharedTabBarContext): NavItemView[] {
  const kind = pageKind(context.page);
  // 商品列表页一旦配置了「商品列表」tab，优先高亮该 tab，不再回落到旧分类目标匹配
  const preferProductList = kind === 'product-list' && items.some((item) => item.navType === 'product_list');
  let assigned = false;
  return items.map((item) => {
    const matched = preferProductList
      ? item.navType === 'product_list'
      : isSharedTabActive(item.navType, item.navTarget, context);
    const active = !assigned && matched;
    if (active) assigned = true;
    return item.active === active ? item : { ...item, active };
  });
}

/** 共享底部导航：六主页面统一使用已发布导航；未发布、服务端 fallback 或请求失败回退本地四项。 */
export function buildSharedTabBar(nav: MpNavData | null | undefined, context: SharedTabBarContext): NavItemView[] {
  const raw = Array.isArray(nav?.items) && nav.fallback !== true && nav.items.length >= 2 ? nav.items : null;
  const source = raw || FALLBACK_ITEMS;
  const items = source.map((it: Record<string, any>, idx: number) => {
    const link = it?.link && typeof it.link === 'object' ? it.link : {};
    const navType = String(link.type || it.link_type || '');
    const navTarget = link.target_id === undefined || link.target_id === null ? '' : link.target_id;
    const iconUrl = it.icon_url ? String(it.icon_url) : (NAV_DEFAULT_ICONS[navType] || '/assets/icons/grid.svg');
    return {
      key: `nav_${idx}_${navType}`,
      text: String(it.text || '').slice(0, 6),
      iconUrl,
      navType,
      navTarget,
      active: false,
    };
  });
  return refreshSharedTabBarActive(items, context);
}

export async function loadSharedTabBar(context: SharedTabBarContext): Promise<NavItemView[]> {
  try {
    const nav = await fetchMpNav();
    return buildSharedTabBar(nav, context);
  } catch {
    return buildSharedTabBar(null, context);
  }
}

/** 底部导航不是原生 tabBar：沿用共享底栏跳转方式，所有有效目标统一 reLaunch，禁止 switchTab。 */
export function handleSharedTabBarTap(e: { currentTarget?: { dataset?: Record<string, any> } }): void {
  const ds = e?.currentTarget?.dataset || {};
  const action = resolveLinkAction(String(ds.navType || ds.tab || ''), ds.navTarget as string | number);
  if (action.kind === 'toast') {
    executeLinkAction(action);
    return;
  }
  wx.reLaunch({ url: action.url || '/pages/index/index' });
}
