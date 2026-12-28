import { fetchMpNav, type MpNavData } from '../api/decoration';
import {
  NAV_DEFAULT_ICONS,
  executeLinkAction,
  resolveLinkAction,
  type NavItemView,
} from './decoration';

export interface SharedTabBarContext {
  /** 当前页短名（category / product-list / cart / mine / community）或页面路由。 */
  page: string;
  categoryId?: string | number | null;
  pageId?: string | number | null;
}

const FALLBACK_ITEMS: Array<Record<string, any>> = [
  { text: '首页', link: { type: 'page', target_id: null } },
  { text: '分类', link: { type: 'category', target_id: null } },
  { text: '购物车', link: { type: 'cart', target_id: null } },
  { text: '我的', link: { type: 'mine', target_id: null } },
];

function pageKind(page: string): string {
  if (page.endsWith('/pages/cart/index') || page === '/pages/cart/index' || page === 'cart') return 'cart';
  if (page.endsWith('/pages/mine/index') || page === '/pages/mine/index' || page === 'mine') return 'mine';
  if (page.endsWith('/pages/community/index') || page === '/pages/community/index' || page === 'community') return 'community';
  if (page.endsWith('/pages/category/index') || page === '/pages/category/index' || page === 'category') return 'category';
  if (page.endsWith('/pages/product/list') || page === '/pages/product/list' || page === 'product-list') return 'product-list';
  if (page.endsWith('/pages/index/index') || page === '/pages/index/index' || page === 'home') return 'home';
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
    return navType === 'category'
      && hasTarget(navTarget)
      && context.categoryId !== undefined
      && context.categoryId !== null
      && String(navTarget) === String(context.categoryId);
  }
  if (kind === 'home') {
    return navType === 'page'
      && (hasTarget(navTarget) && context.pageId !== undefined && context.pageId !== null
        ? Number(navTarget) === Number(context.pageId)
        : false);
  }
  return false;
}

/** 共享底部导航：仅使用已发布自定义项；未发布、服务端 fallback 或请求失败回退四项。 */
export function buildSharedTabBar(nav: MpNavData | null | undefined, context: SharedTabBarContext): NavItemView[] {
  const raw = Array.isArray(nav?.items) && nav.fallback !== true && nav.items.length >= 2 ? nav.items : null;
  const source = raw || FALLBACK_ITEMS;
  return source.map((it: Record<string, any>, idx: number) => {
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
      active: isSharedTabActive(navType, navTarget, context),
    };
  });
}

export async function loadSharedTabBar(context: SharedTabBarContext): Promise<NavItemView[]> {
  try {
    const nav = await fetchMpNav();
    return buildSharedTabBar(nav, context);
  } catch {
    return buildSharedTabBar(null, context);
  }
}

/** 底部导航不是原生 tabBar：所有有效目标统一 reLaunch，禁止 switchTab。 */
export function handleSharedTabBarTap(e: { currentTarget?: { dataset?: Record<string, any> } }): void {
  const ds = e?.currentTarget?.dataset || {};
  const action = resolveLinkAction(String(ds.navType || ds.tab || ''), ds.navTarget as string | number);
  if (action.kind === 'toast') {
    executeLinkAction(action);
    return;
  }
  wx.reLaunch({ url: action.url || '/pages/index/index' });
}
