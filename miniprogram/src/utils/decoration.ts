import { formatPriceRange } from './format';
import type { MpDecoBlock, MpNavData, MpThemeData } from '../api/decoration';

export interface DecoImageView {
  key: string;
  assetId: number;
  url: string;
}

export interface DecoLinkView {
  linkType: string;
  linkTarget: string | number | '';
}

export interface BlockViewModel extends DecoLinkView {
  key: string;
  type: string;
  heightPx?: number;
  intervalMs?: number;
  indicatorDots?: boolean;
  autoplay?: boolean;
  circular?: boolean;
  layout?: string;
  images?: DecoImageView[];
  columns?: number;
  gridClass?: string;
  items?: Array<Record<string, any>>;
  html?: string;
  extraImages?: DecoImageView[];
  coupons?: Array<{ id: number; label: string }>;
  text?: string;
  isScroll?: boolean;
  isStatic?: boolean;
}

export interface NavItemView {
  key: string;
  text: string;
  iconUrl: string;
  navType: string;
  navTarget: string | number | '';
  active: boolean;
}

export const DEFAULT_THEME: MpThemeData = {
  primary_color: '#0071E3',
  light_color: '#0D85FF',
  dark_color: '#005DBA',
  contrast_ratio: 4.6,
  contrast_warning: false,
};

export function stripHtmlText(html: string, maxChars = 160): string {
  const txt = String(html || '')
    .replace(/<\s*(script|style|iframe)[\s\S]*?<\s*\/\s*\1\s*>/gi, '')
    .replace(/<[^>]+>/g, ' ')
    .replace(/&nbsp;/gi, ' ')
    .replace(/&lt;/gi, '<')
    .replace(/&gt;/gi, '>')
    .replace(/&amp;/gi, '&')
    .replace(/\s+/g, ' ')
    .trim();
  return maxChars > 0 && txt.length > maxChars ? `${txt.slice(0, maxChars)}…` : txt;
}

/** 小程序端富文本二次清洗：防止渲染脚本、事件属性与 javascript: 链接（DEC-E-17）。 */
export function sanitizeMpHtml(html: string): string {
  let s = String(html || '');
  for (const tag of ['script', 'style', 'iframe', 'object', 'embed']) {
    const re = new RegExp(`<\\s*${tag}(?=[\\s>])[^>]*>[\\s\\S]*?<\\s*\\/\\s*${tag}\\s*>`, 'gi');
    s = s.replace(re, '');
  }
  s = s
    .replace(/\son[a-z]+\s*=\s*"[^"]*"/gi, '')
    .replace(/\son[a-z]+\s*=\s*'[^']*'/gi, '')
    .replace(/\son[a-z]+\s*=\s*[^\s>]+/gi, '')
    .replace(/javascript\s*:/gi, '');
  return s;
}

function linkFields(link: unknown): DecoLinkView {
  if (link && typeof link === 'object') {
    const l = link as Record<string, any>;
    const type = String(l.type || '');
    const target = l.target_id === undefined || l.target_id === null ? (type === 'path' ? String(l.path || '') : '') : l.target_id;
    return { linkType: type, linkTarget: target as string | number | '' };
  }
  return { linkType: '', linkTarget: '' };
}

function toImageViews(raw: unknown): DecoImageView[] {
  if (!Array.isArray(raw)) return [];
  const out: DecoImageView[] = [];
  raw.forEach((item, idx) => {
    if (!item || typeof item !== 'object') return;
    const it = item as Record<string, any>;
    const url = typeof it.url === 'string' ? it.url : '';
    if (!url) return;
    out.push({
      key: `img_${idx}_${it.asset_id || idx}`,
      assetId: Number(it.asset_id || 0),
      url,
    });
  });
  return out;
}

/** 将服务端已发布区块转为轻量 WXML 视图模型：过滤下架商品与空券块、清洗富文本。 */
export function buildBlockViewModels(blocks: MpDecoBlock[], _primaryColor?: string): BlockViewModel[] {
  const out: BlockViewModel[] = [];
  (Array.isArray(blocks) ? blocks : []).forEach((b, idx) => {
    if (!b || typeof b !== 'object') return;
    const type = String(b.type || '');
    const p: Record<string, any> = b.props && typeof b.props === 'object' ? b.props : {};
    const baseKey = String(b.key || `blk_${idx}_${type}`);

    if (type === 'banner') {
      const images = toImageViews(p.images).slice(0, 10);
      if (!images.length) return;
      const interval = Math.min(8, Math.max(2, Number(p.interval_seconds) || 4));
      const h = Number(p.height) || 172;
      out.push({
        ...linkFields(p.link),
        key: baseKey,
        type,
        images,
        heightPx: Math.min(600, Math.max(80, h)),
        intervalMs: interval * 1000,
        indicatorDots: images.length > 1,
        autoplay: images.length > 1,
        circular: images.length > 1,
      });
    } else if (type === 'image') {
      const images = toImageViews(p.images);
      if (!images.length) return;
      out.push({
        ...linkFields(p.link),
        key: baseKey,
        type,
        layout: p.layout === 'double' ? 'double' : 'single',
        images: p.layout === 'double' ? images.slice(0, 2) : images,
      });
    } else if (type === 'goods') {
      const columns = Number(p.columns) === 3 ? 3 : 2;
      const rawItems = Array.isArray(p.items) ? p.items : [];
      const items = rawItems
        .filter((g: Record<string, any>) => g && (!g.status || g.status === 'on_sale'))
        .map((g: Record<string, any>) => ({
          id: g.id,
          name: g.name || '',
          imageUrl: g.main_image_url || '',
          priceText: formatPriceRange(g.price_min_cents, g.price_max_cents),
        }));
      if (!items.length) return;
      out.push({
        ...linkFields(p.link),
        key: baseKey,
        type,
        columns,
        gridClass: columns === 3 ? 'is-three' : 'is-two',
        items,
      });
    } else if (type === 'category') {
      const rawItems = Array.isArray(p.items) ? p.items : [];
      const items = rawItems
        .filter((c: Record<string, any>) => c && Number(c.category_id) > 0)
        .map((c: Record<string, any>) => ({
          categoryId: c.category_id,
          name: c.name || `分类 #${c.category_id}`,
          iconUrl: c.icon_url || '',
        }));
      if (!items.length) return;
      out.push({ ...linkFields(p.link), key: baseKey, type, items });
    } else if (type === 'richtext') {
      const html = sanitizeMpHtml(p.html || '');
      const allImgs = Array.isArray(p.images) ? p.images : [];
      const extraImages = toImageViews(allImgs).filter((im) => !html.includes(im.url));
      if (!html.trim() && !extraImages.length) return;
      out.push({ ...linkFields(p.link), key: baseKey, type, html, extraImages });
    } else if (type === 'coupon') {
      const ids: number[] = Array.isArray(p.coupon_template_ids)
        ? p.coupon_template_ids.map((v) => Number(v)).filter((n) => Number.isInteger(n) && n > 0).slice(0, 6)
        : [];
      // DEC-E-15：无有效券（服务端已过滤停用券，10 未联通时返回空集）→ 整块不展示
      if (!ids.length) return;
      out.push({
        ...linkFields(p.link),
        key: baseKey,
        type,
        coupons: ids.map((id) => ({ id, label: `券模板 #${id}` })),
      });
    } else if (type === 'notice') {
      const text = String(p.text || '').trim();
      if (!text) return;
      const mode = p.mode === 'static' ? 'static' : 'scroll';
      out.push({
        ...linkFields(p.link),
        key: baseKey,
        type,
        text,
        isScroll: mode === 'scroll',
        isStatic: mode === 'static',
      });
    }
  });
  return out;
}

export function isShopUnconfigured(shop: { name?: string; configured?: boolean } | null | undefined): boolean {
  return !shop || shop.configured === false || typeof shop.name !== 'string' || shop.name.trim().length === 0;
}

export function isShopNotConfiguredError(err: unknown): boolean {
  const e = err as { statusCode?: number; code?: string } | null | undefined;
  return e?.statusCode === 404 || ['SHOP_NOT_CONFIGURED', 'SHOP_NOT_FOUND', 'DECORATION_NOT_CONFIGURED'].includes(e?.code || '');
}

export const NAV_DEFAULT_ICONS: Record<string, string> = {
  page: '/assets/icons/home.svg',
  product: '/assets/icons/bag.svg',
  category: '/assets/icons/grid.svg',
  product_list: '/assets/icons/bag.svg',
  cart: '/assets/icons/bag.svg',
  community: '/assets/icons/chat.svg',
  mine: '/assets/icons/user.svg',
};

export function buildNavViewItems(nav: MpNavData | null | undefined, currentPageId?: number, isHome = true): NavItemView[] {
  const raw = Array.isArray(nav?.items) ? nav!.items : [];
  const usedFallback = raw.length < 2;
  const source = usedFallback
    ? [
        { text: '首页', link: { type: 'page', target_id: currentPageId || null } },
        { text: '分类', link: { type: 'category', target_id: null } },
        { text: '社区', link: { type: 'community', target_id: null } },
        { text: '我的', link: { type: 'mine', target_id: null } },
      ]
    : raw;

  const items = source.map((it: Record<string, any>, idx: number) => {
    const link = it?.link && typeof it.link === 'object' ? it.link : {};
    const navType = String(link.type || it.link_type || 'mine');
    const navTarget = link.target_id === undefined || link.target_id === null ? '' : link.target_id;
    const iconUrl = it.icon_url ? String(it.icon_url) : (NAV_DEFAULT_ICONS[navType] || '/assets/icons/grid.svg');
    const active = navType === 'page'
      ? (isHome ? idx === 0 || (navTarget !== '' && Number(navTarget) === Number(currentPageId)) : navTarget !== '' && Number(navTarget) === Number(currentPageId))
      : false;
    return {
      key: `nav_${idx}_${String(it.text || '')}`,
      text: String(it.text || '').slice(0, 6),
      iconUrl,
      navType,
      navTarget,
      active: isHome && idx === 0 ? true : active,
    };
  });
  return items;
}

export interface LinkAction {
  kind: 'reLaunch' | 'navigateTo' | 'toast';
  url?: string;
  message?: string;
}

/** 解析装修/导航跳转：只跳站内已发布对象；社区/优惠券仅作入口提示不渲染内容（X-32）。 */
export function resolveLinkAction(linkType: string, linkTarget: string | number | '' | null | undefined): LinkAction {
  const t = String(linkType || '');
  const id = linkTarget === '' || linkTarget === null || linkTarget === undefined ? '' : linkTarget;
  switch (t) {
    case 'page':
      if (!id) return { kind: 'reLaunch', url: '/pages/index/index' };
      return { kind: 'reLaunch', url: `/pages/index/index?id=${encodeURIComponent(String(id))}` };
    case 'product':
      return id ? { kind: 'navigateTo', url: `/pages/product/detail?id=${encodeURIComponent(String(id))}` } : { kind: 'toast', message: '跳转目标缺失' };
    case 'category':
      return id
        ? { kind: 'navigateTo', url: `/pages/product/list?category_id=${encodeURIComponent(String(id))}` }
        : { kind: 'navigateTo', url: '/pages/category/index' };
    case 'product_list':
      return { kind: 'navigateTo', url: '/pages/product/list' };
    case 'mine':
      return { kind: 'reLaunch', url: '/pages/mine/index' };
    case 'cart':
      return { kind: 'reLaunch', url: '/pages/cart/index' };
    case 'community':
      return { kind: 'navigateTo', url: '/pages/community/index' };
    case 'coupon':
      return { kind: 'navigateTo', url: '/pages/coupons/center' };
    case 'path': {
      const p = String(id || '');
      if (p.startsWith('/pages/')) return { kind: 'navigateTo', url: p };
      if (p.startsWith('pages/')) return { kind: 'navigateTo', url: `/${p}` };
      return { kind: 'toast', message: '仅支持站内页面跳转' };
    }
    default:
      return { kind: 'toast', message: '未配置跳转目标' };
  }
}

export function executeLinkAction(action: LinkAction): void {
  if (action.kind === 'toast') {
    wx.showToast({ title: action.message || '提示', icon: 'none' } as Parameters<typeof wx.showToast>[0]);
    return;
  }
  if (action.kind === 'reLaunch') {
    wx.reLaunch({ url: action.url || '/pages/index/index' });
    return;
  }
  wx.navigateTo({ url: action.url || '/pages/index/index' });
}

export function docTypeLabel(docType: string): string {
  return docType === 'privacy' ? '隐私政策' : '用户协议';
}
