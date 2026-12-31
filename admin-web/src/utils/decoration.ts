import type { BlockType, DecoCouponCard, DecorationLink, DecorationWarning, DecoBlock, TermsVersionView } from '../api/decoration';
import { ApiClientError } from '../api/client';
import { formatBeijingDateTime } from './format';
import { formatMoney } from './marketing';

export const MAX_BLOCKS = 20;
export const MAX_PAGES = 20;
export const MAX_BANNER_IMAGES = 10;
export const MAX_GOODS = 30;
export const MAX_CATEGORY_ITEMS = 10;
export const MIN_CATEGORY_ITEMS = 2;
export const MAX_COUPONS = 6;
export const MAX_NAV_ITEMS = 5;
export const MIN_NAV_ITEMS = 2;
export const MAX_NAV_TEXT = 6;

export const BLOCK_TYPE_META: Record<BlockType, { label: string; desc: string; short: string }> = {
  banner: { label: '轮播图', desc: '1–10 张图，可设跳转、高度与间隔', short: '轮播' },
  image: { label: '图片', desc: '单图或双列排版，支持跳转', short: '图片' },
  goods: { label: '商品列表', desc: '手动选品或按分类，2 / 3 列，最多 30 个', short: '商品' },
  category: { label: '分类导航', desc: '2–10 个分类，图标 + 名称', short: '分类' },
  richtext: { label: '富文本', desc: '标题、段落、加粗、列表与图片', short: '富文本' },
  coupon: { label: '优惠券', desc: '引用营销券模板，最多 6 张', short: '优惠券' },
  notice: { label: '公告', desc: '单行滚动或两行静态，可设跳转', short: '公告' },
};

export function blockTypeLabel(type: string): string {
  return BLOCK_TYPE_META[type as BlockType]?.label || type || '未知区块';
}

let blockKeySeq = 0;
export function nextBlockKey(): string {
  blockKeySeq += 1;
  return `blk_${Date.now().toString(36)}_${blockKeySeq}_${Math.random().toString(36).slice(2, 6)}`;
}

export function createDefaultBlock(type: BlockType): DecoBlock {
  const key = nextBlockKey();
  switch (type) {
    case 'banner':
      return { key, type, props: { images: [], interval_seconds: 4, height: 172 } };
    case 'image':
      return { key, type, props: { layout: 'single', images: [] } };
    case 'goods':
      return { key, type, props: { mode: 'manual', columns: 2, product_ids: [] } };
    case 'category':
      return { key, type, props: { items: [] } };
    case 'richtext':
      return { key, type, props: { html: '<p>在这里输入富文本内容</p>' } };
    case 'coupon':
      return { key, type, props: { coupon_template_ids: [] } };
    case 'notice':
      return { key, type, props: { text: '', mode: 'scroll' } };
  }
}

export function cloneBlocks(blocks: DecoBlock[]): DecoBlock[] {
  return JSON.parse(JSON.stringify(Array.isArray(blocks) ? blocks : [])) as DecoBlock[];
}

export function blockSummary(block: DecoBlock): string {
  const p = block?.props || {};
  switch (block?.type) {
    case 'banner':
      return `${blockTypeLabel(block.type)} · ${(p.images || []).length} 张图片`;
    case 'image':
      return `${blockTypeLabel(block.type)} · ${p.layout === 'double' ? '双列' : '单图'} ${(p.images || []).length} 张`;
    case 'goods': {
      const mode = p.mode === 'category' ? `分类 #${p.category_id ?? '—'}` : `手动 ${(p.product_ids || []).length} 个`;
      return `商品列表 · ${mode} · ${p.columns || 2} 列`;
    }
    case 'category':
      return `分类导航 · ${(p.items || []).length} 个分类`;
    case 'richtext':
      return `富文本 · ${plainTextFromHtml(p.html || '').length} 字`;
    case 'coupon':
      return `优惠券 · ${(p.coupon_template_ids || []).length} 张券`;
    case 'notice':
      return `公告 · ${String(p.text || '').slice(0, 14) || '未填写'}${String(p.text || '').length > 14 ? '…' : ''}`;
    default:
      return blockTypeLabel(block?.type || '');
  }
}

/** 上移 / 下移返回新数组；越界返回 null 表示不变。 */
export function moveItemInArray<T>(list: readonly T[], index: number, delta: -1 | 1): T[] | null {
  const target = index + delta;
  if (index < 0 || index >= list.length || target < 0 || target >= list.length) return null;
  const next = [...list];
  const [item] = next.splice(index, 1);
  next.splice(target, 0, item);
  return next;
}

export function removeAtIndex<T>(list: readonly T[], index: number): T[] {
  return list.filter((_, i) => i !== index);
}

export function insertBlockAtEnd(list: readonly DecoBlock[], type: BlockType): { ok: true; blocks: DecoBlock[]; index: number } | { ok: false; code: 'BLOCK_LIMIT'; message: string } {
  if (list.length >= MAX_BLOCKS) {
    return { ok: false, code: 'BLOCK_LIMIT', message: `单页最多 ${MAX_BLOCKS} 个区块（400 BLOCK_LIMIT），请先删除不需要的区块` };
  }
  return { ok: true, blocks: [...list, createDefaultBlock(type)], index: list.length };
}

const SAFE_URL_PREFIXES = ['http://', 'https://', '/', '#'];

function isSafeAssetUrl(url: string): boolean {
  const t = url.trim().toLowerCase();
  if (!t || t.startsWith('//') || t.startsWith('javascript:') || t.startsWith('vbscript:') || t.startsWith('data:')) return false;
  return SAFE_URL_PREFIXES.some((p) => t.startsWith(p));
}

const RICH_ALLOWED_TAGS = new Set([
  'p', 'br', 'hr', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'strong', 'b', 'em', 'i', 'u', 's',
  'ul', 'ol', 'li', 'blockquote', 'a', 'img', 'span', 'div', 'pre',
]);

function stripTagBlocks(input: string, tag: string): string {
  const re = new RegExp(`<\\s*${tag}(?=[\\s>/])[^>]*>[\\s\\S]*?<\\s*/\\s*${tag}\\s*>`, 'gi');
  let out = input.replace(re, '');
  // 未闭合危险块兜底：移除开标签起剩余内容
  const openRe = new RegExp(`<\\s*${tag}(?=[\\s>])[^>]*>`, 'i');
  const m = openRe.exec(out);
  if (m) out = out.slice(0, m.index);
  return out;
}

/** 富文本客户端清洗（与后端 sanitize_html 同向白名单口径；用于实时预览与本地预检，入库服务端仍再清洗）。 */
export function sanitizeRichHtml(input: string): string {
  let s = String(input || '');
  for (const tag of ['script', 'style', 'iframe', 'object', 'embed', 'svg', 'math']) {
    s = stripTagBlocks(s, tag);
  }
  s = s.replace(/<!--[\s\S]*?-->/g, '');
  return s.replace(/<\/?[^>]+>/g, (rawTag) => {
    const m = /^<(\s*)(\/)?([a-zA-Z0-9]+)([\s\S]*?)(\/?)\s*>$/.exec(rawTag);
    if (!m) return '';
    const tag = m[3].toLowerCase();
    if (!RICH_ALLOWED_TAGS.has(tag)) return '';
    if (m[2]) return `</${tag}>`;
    const attrsRaw = m[4] || '';
    let attrs = '';
    const attrRe = /([a-zA-Z0-9-]+)\s*=\s*(?:"([^"]*)"|'([^']*)')/g;
    let am: RegExpExecArray | null;
    while ((am = attrRe.exec(attrsRaw))) {
      const name = am[1].toLowerCase();
      const val = am[2] ?? am[3] ?? '';
      if (name.startsWith('on')) continue;
      if (tag === 'a' && name === 'href' && (isSafeAssetUrl(val) || val.startsWith('pages/'))) {
        attrs += ` href="${val.replace(/"/g, '&quot;')}"`;
      } else if (tag === 'img' && name === 'src' && isSafeAssetUrl(val)) {
        attrs += ` src="${val.replace(/"/g, '&quot;')}"`;
      } else if (tag === 'img' && name === 'alt') {
        attrs += ` alt="${val.replace(/"/g, '&quot;')}"`;
      }
    }
    const selfClose = tag === 'br' || tag === 'hr' || tag === 'img';
    return `<${tag}${attrs}${selfClose ? '/' : ''}>`;
  });
}

export function plainTextFromHtml(html: string): string {
  return sanitizeRichHtml(html)
    .replace(/<[^>]+>/g, ' ')
    .replace(/&nbsp;/gi, ' ')
    .replace(/&lt;/gi, '<')
    .replace(/&gt;/gi, '>')
    .replace(/&quot;/gi, '"')
    .replace(/&amp;/gi, '&')
    .replace(/\s+/g, ' ')
    .trim();
}

// ---------------- 优惠券区块（TECH §31 券链路） ----------------

/** 客户端券查询缓存项：券卡字段 + missing（404 标记，用于发布前定位阻断）。 */
export interface CouponLookupCard extends DecoCouponCard {
  missing?: boolean;
}

export const COUPON_BLOCK_DESC = '引用营销券模板；停用或未联通时小程序端隐藏';
export const COUPON_BLOCK_CODES = ['COUPON_TEMPLATE_NOT_FOUND', 'COUPON_DISABLED'] as const;

export function isCouponBlockErrorCode(code: string | null | undefined): boolean {
  return Boolean(code) && (COUPON_BLOCK_CODES as readonly string[]).includes(String(code));
}

/** 由券模板接口字段转为预览/小程序同源券卡字段（金额分、时间原样 RFC3339）。 */
export function toCouponCard(item: {
  id?: number;
  template_id?: number;
  name?: string;
  type?: string;
  amount?: number;
  threshold?: number;
  valid_type?: string;
  valid_from?: string | null;
  valid_to?: string | null;
  valid_days?: number | null;
  status?: string;
  state?: string;
}): CouponLookupCard {
  return {
    template_id: Number(item.template_id ?? item.id ?? 0),
    name: String(item.name || ''),
    type: String(item.type || ''),
    amount: Number(item.amount || 0),
    threshold: Number(item.threshold || 0),
    valid_type: String(item.valid_type || ''),
    valid_from: item.valid_from ?? null,
    valid_to: item.valid_to ?? null,
    valid_days: item.valid_days ?? null,
    status: String(item.status || ''),
    state: String(item.state || ''),
  };
}

export function missingCouponCard(id: number): CouponLookupCard {
  return {
    template_id: id,
    name: '',
    type: '',
    amount: 0,
    threshold: 0,
    valid_type: '',
    valid_from: null,
    valid_to: null,
    valid_days: null,
    status: 'missing',
    state: 'missing',
    missing: true,
  };
}

/** 面额文案：与小程序领券中心一致（整数元省去 .00）。 */
export function couponAmountText(cents: number | null | undefined): string {
  return formatMoney(cents).replace(/\.00$/, '');
}

export function couponConditionText(threshold: number | null | undefined): string {
  const value = Number(threshold || 0);
  return value > 0 ? `满 ${formatMoney(value)} 可用` : '无门槛立减';
}

/** 有效期文案：fixed 取 valid_to（北京时间），relative 取领取后 N 天。 */
export function couponValidityLabel(card: { valid_type?: string; valid_from?: string | null; valid_to?: string | null; valid_days?: number | null }): string {
  if (card.valid_type === 'relative') return `领取后 ${card.valid_days ?? 0} 天内有效`;
  return `有效期至 ${formatBeijingDateTime(card.valid_to)}`;
}

export function couponStateLabel(state: string | null | undefined): string {
  switch (state) {
    case 'active':
      return '进行中';
    case 'upcoming':
      return '未开始';
    case 'ended':
      return '已结束';
    case 'disabled':
      return '已停用';
    case 'missing':
      return '不存在';
    default:
      return '启用';
  }
}

export function couponStateChipClass(state: string | null | undefined): string {
  switch (state) {
    case 'active':
      return 'chip-green';
    case 'upcoming':
    case 'ended':
      return 'chip-amber';
    case 'disabled':
    case 'missing':
      return 'chip-gray';
    default:
      return 'chip-blue';
  }
}

export interface CouponValidationIssue {
  code: string;
  message: string;
  location: string;
  blockIndex: number;
  couponTemplateId: number;
  stage: string;
  field: string;
}

/** 解析后端券校验阻断错误（404 COUPON_TEMPLATE_NOT_FOUND / 400 COUPON_DISABLED）中的区块与券定位。 */
export function extractCouponIssue(err: unknown): CouponValidationIssue | null {
  if (!(err instanceof ApiClientError)) return null;
  if (!isCouponBlockErrorCode(err.code)) return null;
  const details = (err.details || {}) as Record<string, unknown>;
  let blockIndex = Number(details.block_index);
  if (!Number.isInteger(blockIndex) || blockIndex < 0) {
    const m = /^blocks\[(\d+)\]/.exec(String(err.field || ''));
    blockIndex = m ? Number(m[1]) : -1;
  }
  const couponTemplateId = Number(details.coupon_template_id) || 0;
  const fallbackLocation = blockIndex >= 0 && couponTemplateId
    ? `第 ${blockIndex + 1} 个区块 · 优惠券 → #${couponTemplateId}`
    : '';
  const location = String(details.location || fallbackLocation);
  return {
    code: err.code,
    message: err.message || location,
    location,
    blockIndex,
    couponTemplateId,
    stage: String(details.stage || ''),
    field: String(err.field || ''),
  };
}

/** 客户端在发布前预检未开始/已结束券（与后端 warnings 同口径，不阻断）。 */
export function buildCouponWarnings(blocks: DecoBlock[], couponLookup?: Record<number, CouponLookupCard | undefined>): DecorationWarning[] {
  if (!couponLookup) return [];
  const out: DecorationWarning[] = [];
  blocks.forEach((b, idx) => {
    if (!b || b.type !== 'coupon') return;
    const ids: number[] = Array.isArray(b.props?.coupon_template_ids)
      ? b.props.coupon_template_ids.map((v: unknown) => Number(v)).filter((n: number) => Number.isInteger(n) && n > 0)
      : [];
    for (const id of ids) {
      const card = couponLookup[id];
      if (!card || card.missing) continue;
      if (card.status !== 'enabled') continue;
      if (card.state !== 'upcoming' && card.state !== 'ended') continue;
      const location = `第 ${idx + 1} 个区块 · 优惠券 → #${id}`;
      out.push({
        code: card.state === 'upcoming' ? 'COUPON_NOT_STARTED' : 'COUPON_ENDED',
        message: card.state === 'upcoming' ? `${location} 尚未开始（未到生效时间）` : `${location} 已结束（已过失效时间）`,
        block_index: idx,
        block_no: idx + 1,
        block_type: 'coupon',
        ...(b.key ? { block_key: String(b.key) } : {}),
        coupon_template_id: id,
        location,
      });
    }
  });
  return out;
}

export interface PublishCheckItem {
  key: string;
  label: string;
  ok: boolean;
  detail: string;
  /** 券/区块定位信息（用于「定位到区块和券」）。 */
  location?: string;
  blockIndex?: number;
  couponTemplateId?: number;
  code?: string;
}

export function buildPublishChecks(blocks: DecoBlock[], navCount?: number, couponLookup?: Record<number, CouponLookupCard | undefined>): PublishCheckItem[] {
  const checks: PublishCheckItem[] = [];
  checks.push({
    key: 'count',
    label: `区块数量 ≤ ${MAX_BLOCKS}`,
    ok: blocks.length <= MAX_BLOCKS,
    detail: `当前 ${blocks.length} 个区块`,
  });
  const banners = blocks.filter((b) => b.type === 'banner');
  const bannerOk = banners.every((b) => {
    const imgs = Array.isArray(b.props.images) ? b.props.images : [];
    const interval = Number(b.props.interval_seconds ?? 4);
    return imgs.length >= 1 && imgs.length <= MAX_BANNER_IMAGES && interval >= 2 && interval <= 8;
  });
  checks.push({
    key: 'banner',
    label: '轮播图 ≥1 张且间隔 2–8 秒',
    ok: bannerOk,
    detail: banners.length ? `${banners.map((b) => (b.props.images || []).length).join(' / ')} 张` : '无轮播区块（跳过）',
  });
  const images = blocks.filter((b) => b.type === 'image');
  checks.push({
    key: 'image',
    label: '图片区块至少 1 张图',
    ok: images.every((b) => (b.props.images || []).length >= 1),
    detail: images.length ? `共 ${images.length} 个图片区块` : '无图片区块（跳过）',
  });
  const goods = blocks.filter((b) => b.type === 'goods');
  checks.push({
    key: 'goods',
    label: '商品区块有效商品 ≥1 且 ≤30',
    ok: goods.every((b) =>
      b.props.mode === 'category'
        ? Number(b.props.category_id) > 0
        : (b.props.product_ids || []).length >= 1 && (b.props.product_ids || []).length <= MAX_GOODS,
    ),
    detail: goods.length
      ? goods.map((b) => (b.props.mode === 'category' ? `分类 #${b.props.category_id}` : `${(b.props.product_ids || []).length} 个`)).join(' / ')
      : '无商品区块（跳过）',
  });
  const cats = blocks.filter((b) => b.type === 'category');
  checks.push({
    key: 'category',
    label: `分类导航 ${MIN_CATEGORY_ITEMS}–${MAX_CATEGORY_ITEMS} 个且图标齐全`,
    ok: cats.every((b) => {
      const items = b.props.items || [];
      return items.length >= MIN_CATEGORY_ITEMS && items.length <= MAX_CATEGORY_ITEMS && items.every((it: any) => it.icon_asset_id || it.icon_url);
    }),
    detail: cats.length ? `${cats.map((b) => (b.props.items || []).length).join(' / ')} 个` : '无分类区块（跳过）',
  });
  const notices = blocks.filter((b) => b.type === 'notice');
  checks.push({
    key: 'notice',
    label: '公告内容非空',
    ok: notices.every((b) => String(b.props.text || '').trim().length > 0 && String(b.props.text || '').length <= 200),
    detail: notices.length ? `${notices.length} 条公告` : '无公告区块（跳过）',
  });
  const linkIssues = findInvalidBlockLinks(blocks);
  checks.push({
    key: 'link',
    label: '跳转目标（类型非空时必须选择具体目标）',
    ok: linkIssues.length === 0,
    detail: linkIssues.length ? linkIssues[0].message : '全部跳转目标有效',
    ...(linkIssues.length ? { location: `第 ${linkIssues[0].blockIndex + 1} 个区块`, blockIndex: linkIssues[0].blockIndex, code: 'LINK_INVALID' } : {}),
  });
  const couponBlocks = blocks
    .map((b, idx) => ({ b, idx }))
    .filter((x) => x.b && x.b.type === 'coupon');
  const couponIdsOf = (b: DecoBlock): number[] =>
    Array.isArray(b.props?.coupon_template_ids)
      ? b.props.coupon_template_ids.map((v: unknown) => Number(v)).filter((n: number) => Number.isInteger(n) && n > 0)
      : [];
  if (!couponBlocks.length) {
    checks.push({ key: 'coupon', label: '优惠券引用存在且启用', ok: true, detail: '无优惠券区块（跳过）' });
  } else if (!couponLookup) {
    const totalRefs = couponBlocks.reduce((sum, x) => sum + couponIdsOf(x.b).length, 0);
    checks.push({
      key: 'coupon',
      label: '优惠券引用存在且启用',
      ok: true,
      detail: `共 ${totalRefs} 张券，发布时由服务端校验`,
    });
  } else {
    couponBlocks.forEach(({ b, idx }) => {
      const ids = couponIdsOf(b);
      const blockPrefix = `第 ${idx + 1} 个区块 · 优惠券`;
      if (ids.length > MAX_COUPONS) {
        checks.push({
          key: `coupon-limit-${idx}`,
          label: `${blockPrefix} → 超出 ${MAX_COUPONS} 张上限`,
          ok: false,
          detail: `当前 ${ids.length} 张（400 COUPON_LIMIT）`,
          location: blockPrefix,
          blockIndex: idx,
          code: 'COUPON_LIMIT',
        });
      }
      if (!ids.length) {
        checks.push({ key: `coupon-${idx}`, label: blockPrefix, ok: true, detail: '未选择券', blockIndex: idx, location: blockPrefix });
        return;
      }
      for (const id of ids) {
        const location = `${blockPrefix} → #${id}`;
        const card = couponLookup[id];
        if (!card) {
          checks.push({
            key: `coupon-${idx}-${id}`,
            label: location,
            ok: true,
            detail: '券信息未加载，发布时由服务端校验',
            location,
            blockIndex: idx,
            couponTemplateId: id,
          });
          continue;
        }
        if (card.missing) {
          checks.push({
            key: `coupon-${idx}-${id}`,
            label: location,
            ok: false,
            detail: '不存在或已删除（404 COUPON_TEMPLATE_NOT_FOUND）',
            location,
            blockIndex: idx,
            couponTemplateId: id,
            code: 'COUPON_TEMPLATE_NOT_FOUND',
          });
          continue;
        }
        if (card.status === 'disabled' || card.state === 'disabled') {
          checks.push({
            key: `coupon-${idx}-${id}`,
            label: location,
            ok: false,
            detail: '已停用（400 COUPON_DISABLED）',
            location,
            blockIndex: idx,
            couponTemplateId: id,
            code: 'COUPON_DISABLED',
          });
          continue;
        }
        if (card.state === 'upcoming' || card.state === 'ended') {
          checks.push({
            key: `coupon-${idx}-${id}`,
            label: location,
            ok: true,
            detail: card.state === 'upcoming' ? '未开始（不阻断，发布后提示）' : '已结束（不阻断，发布后提示）',
            location,
            blockIndex: idx,
            couponTemplateId: id,
            code: card.state === 'upcoming' ? 'COUPON_NOT_STARTED' : 'COUPON_ENDED',
          });
          continue;
        }
        checks.push({
          key: `coupon-${idx}-${id}`,
          label: location,
          ok: true,
          detail: '引用有效',
          location,
          blockIndex: idx,
          couponTemplateId: id,
        });
      }
    });
  }
  if (navCount !== undefined) {
    checks.push({
      key: 'nav',
      label: '底部导航 tab 2–5 个',
      ok: navCount >= MIN_NAV_ITEMS && navCount <= MAX_NAV_ITEMS,
      detail: `${navCount} 个 tab`,
    });
  }
  return checks;
}

export const NAV_TARGET_LABELS: Record<string, string> = {
  page: '微页面',
  product: '商品',
  category: '分类',
  product_list: '商品列表',
  coupon: '优惠券',
  community: '社区',
  mine: '我的',
  cart: '购物车',
};

/** 跳转类型集合按能力配置：基础类型 + 各入口按能力开启（底导不开启 coupon）。 */
export const BASE_LINK_TYPES = ['page', 'product', 'category', 'product_list'] as const;

/** 底部导航后端运行时白名单支持的跳转类型（不含 coupon）。 */
export const NAV_LINK_TYPES = ['page', 'product', 'category', 'product_list', 'community', 'mine', 'cart'] as const;

export interface LinkPickerCapabilities {
  coupon?: boolean;
  community?: boolean;
  mine?: boolean;
  cart?: boolean;
}

export function linkTypesForCapabilities(capabilities: LinkPickerCapabilities = {}): string[] {
  const types: string[] = [...BASE_LINK_TYPES];
  if (capabilities.coupon) types.push('coupon');
  if (capabilities.community) types.push('community');
  if (capabilities.mine) types.push('mine');
  if (capabilities.cart) types.push('cart');
  return types;
}

/** 需要具体目标 ID 的跳转类型；其余类型为站内固定入口（target_id 为 null）。 */
export const LINK_TYPES_REQUIRING_TARGET = ['page', 'product', 'category', 'coupon'] as const;

export function linkRequiresTarget(type: string): boolean {
  return (LINK_TYPES_REQUIRING_TARGET as readonly string[]).includes(String(type || ''));
}

export function normalizeBlockLink(type: string, targetId?: number | null): DecorationLink | null {
  if (!type) return null;
  if (!linkRequiresTarget(type)) return { type: type as DecorationLink['type'], target_id: null };
  const id = Number(targetId);
  if (!Number.isFinite(id) || id <= 0) return null;
  return { type: type as DecorationLink['type'], target_id: id };
}

export function describeLink(link: unknown): string {
  if (!link || typeof link !== 'object') return '不跳转';
  const l = link as Record<string, any>;
  if (l.type === 'path') return `路径 ${l.path || ''}`;
  const label = NAV_TARGET_LABELS[String(l.type)] || String(l.type || '未知');
  const id = Number(l.target_id);
  return Number.isFinite(id) && id > 0 ? `${label} #${id}` : label;
}

export interface BlockLinkIssue {
  blockIndex: number;
  blockType: string;
  type: string;
  message: string;
}

/** 校验区块跳转：类型非空时必须选择有效目标（page / product / category / coupon）。 */
export function findInvalidBlockLinks(blocks: DecoBlock[]): BlockLinkIssue[] {
  const issues: BlockLinkIssue[] = [];
  (blocks || []).forEach((b, idx) => {
    const link = b?.props?.link;
    if (!link || typeof link !== 'object') return;
    const type = String((link as Record<string, any>).type || '').trim();
    if (!type) return;
    const blockLabel = blockTypeLabel(b?.type || '');
    const typeLabel = NAV_TARGET_LABELS[type];
    if (!typeLabel) {
      issues.push({
        blockIndex: idx,
        blockType: String(b?.type || ''),
        type,
        message: `第 ${idx + 1} 个区块 · ${blockLabel} 跳转类型无效（400 LINK_INVALID）`,
      });
      return;
    }
    if (linkRequiresTarget(type)) {
      const id = Number((link as Record<string, any>).target_id);
      if (!Number.isFinite(id) || id <= 0) {
        issues.push({
          blockIndex: idx,
          blockType: String(b?.type || ''),
          type,
          message: `第 ${idx + 1} 个区块 · ${blockLabel} 跳转类型为「${typeLabel}」但未选择跳转目标（400 LINK_INVALID）`,
        });
      }
    }
  });
  return issues;
}

export function validateBlockLinks(blocks: DecoBlock[]): { ok: true } | { ok: false; blockIndex: number; message: string } {
  const issues = findInvalidBlockLinks(blocks);
  if (!issues.length) return { ok: true };
  return { ok: false, blockIndex: issues[0].blockIndex, message: issues[0].message };
}

/** 预览页新标签页地址（hash 路由，保留当前站点前缀）。 */
export function buildPreviewUrl(pageId: number): string {
  const base = typeof window !== 'undefined' ? `${window.location.pathname}${window.location.search}` : '/';
  return `${base}#dec-preview?id=${pageId}`;
}

export function navItemLink(item: Record<string, any>): { type: string; target_id?: number | null } {
  const link = item?.link && typeof item.link === 'object' ? item.link : {};
  const type = link.type || item.link_type || item.target_type || '';
  const rawId = link.target_id ?? item.target_id;
  const target_id = rawId === undefined || rawId === null || rawId === '' ? null : Number(rawId);
  return { type, target_id };
}

export function validateNavClient(items: Record<string, any>[], stage: 'draft' | 'publish'): { ok: boolean; code?: string; message?: string } {
  if (!Array.isArray(items) || items.length < MIN_NAV_ITEMS || items.length > MAX_NAV_ITEMS) {
    return {
      ok: false,
      code: 'NAV_COUNT_INVALID',
      message: `底部导航需为 ${MIN_NAV_ITEMS}–${MAX_NAV_ITEMS} 个 tab（当前 ${items?.length ?? 0} 个）`,
    };
  }
  for (let i = 0; i < items.length; i++) {
    const it = items[i] || {};
    if (!String(it.text || '').trim()) return { ok: false, code: 'VALIDATION_ERROR', message: `第 ${i + 1} 个导航文字必填` };
    if (stage === 'publish' && !it.icon_asset_id && !it.icon_url) {
      return { ok: false, code: 'ICON_REQUIRED', message: `第 ${i + 1} 个导航「${it.text}」未选择图标（发布必填）` };
    }
    const link = navItemLink(it);
    if (!(NAV_LINK_TYPES as readonly string[]).includes(link.type)) {
      return { ok: false, code: 'LINK_INVALID', message: `第 ${i + 1} 个导航跳转类型无效` };
    }
    if (linkRequiresTarget(link.type) && !(Number(link.target_id) > 0)) {
      return { ok: false, code: 'LINK_INVALID', message: `第 ${i + 1} 个导航「${it.text}」请选择具体跳转目标` };
    }
  }
  return { ok: true };
}

export function isValidHex6(raw: string): boolean {
  return /^#[0-9a-fA-F]{6}$/.test(String(raw || '').trim());
}

function hexToRgb(hex: string): [number, number, number] {
  const h = hex.replace('#', '');
  return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16)];
}

function rgbToHex(r: number, g: number, b: number): string {
  const clamp = (v: number) => Math.max(0, Math.min(255, Math.round(v)));
  return `#${[clamp(r), clamp(g), clamp(b)].map((v) => v.toString(16).toUpperCase().padStart(2, '0')).join('')}`;
}

export function deriveThemeColors(primary: string): { light: string; dark: string } {
  if (!isValidHex6(primary)) return { light: '#0D85FF', dark: '#005DBA' };
  const [r, g, b] = hexToRgb(primary).map((v) => v / 255);
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const l = (max + min) / 2;
  let h = 0;
  let s = 0;
  if (Math.abs(max - min) > 1e-9) {
    const d = max - min;
    s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
    if (max === r) h = (g - b) / d + (g < b ? 6 : 0);
    else if (max === g) h = (b - r) / d + 2;
    else h = (r - g) / d + 4;
    h /= 6;
  }
  const toRgb = (lightness: number): string => {
    if (s < 1e-9) return rgbToHex(lightness * 255, lightness * 255, lightness * 255);
    const q = l < 0.5 ? l * (1 + s) : l + s - l * s;
    // use clamped lightness for q as backend does lightness clamp before computing p/q
    const lAdj = Math.max(0, Math.min(1, lightness));
    const qAdj = lAdj < 0.5 ? lAdj * (1 + s) : lAdj + s - lAdj * s;
    const p = 2 * lAdj - qAdj;
    void q;
    const hue = (t: number) => {
      if (t < 0) t += 1;
      if (t > 1) t -= 1;
      if (t < 1 / 6) return p + (qAdj - p) * 6 * t;
      if (t < 1 / 2) return qAdj;
      if (t < 2 / 3) return p + (qAdj - p) * (2 / 3 - t) * 6;
      return p;
    };
    return rgbToHex(hue(h + 1 / 3) * 255, hue(h) * 255, hue(h - 1 / 3) * 255);
  };
  return { light: toRgb(Math.min(1, l + 0.08)), dark: toRgb(Math.max(0, l - 0.08)) };
}

function linearChannel(c: number): number {
  const v = c / 255;
  return v <= 0.04045 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4);
}

export function contrastRatioWithWhite(hex: string): number {
  if (!isValidHex6(hex)) return 1;
  const [r, g, b] = hexToRgb(hex);
  const lum = 0.2126 * linearChannel(r) + 0.7152 * linearChannel(g) + 0.0722 * linearChannel(b);
  return 1.05 / (lum + 0.05);
}

export const THEME_PRESETS = [
  { name: '经典蓝', color: '#0071E3' },
  { name: '中国红', color: '#C8102E' },
  { name: '森林绿', color: '#1A7F45' },
  { name: '星云紫', color: '#6E3FF3' },
  { name: '曜石黑', color: '#1D1D1F' },
  { name: '暖橙', color: '#D96B00' },
  { name: '青碧', color: '#0F8B8D' },
  { name: '玫瑰粉', color: '#D6336C' },
];

export function validateShopClient(form: { name: string; intro: string; service_phone: string; business_hours: string }): { field: string; message: string } | null {
  const name = form.name.trim();
  if (!name) return { field: 'name', message: '店铺名称必填' };
  if (Array.from(name).length > 20) return { field: 'name', message: '店铺名称不能超过 20 字' };
  if (Array.from(form.intro.trim()).length > 100) return { field: 'intro', message: '店铺简介不能超过 100 字' };
  const phone = form.service_phone.trim();
  const digits = phone.replace(/\D/g, '').length;
  if (!phone || Array.from(phone).length > 20 || !/^[0-9+\-() ]+$/.test(phone) || digits < 5 || digits > 20) {
    return { field: 'service_phone', message: '客服电话需为 5–20 位数字，可带区号与连字符' };
  }
  const normalized = form.business_hours.trim().replace(/[–—~－]/g, '-');
  const parts = normalized.split('-').map((s) => s.trim()).filter(Boolean);
  if (parts.length !== 2) return { field: 'business_hours', message: '营业时间格式应为 24 小时制起止时间，如 09:00-22:00' };
  const parse = (s: string) => /^([01]\d|2[0-3]):[0-5]\d$/.test(s) ? Number(s.slice(0, 2)) * 60 + Number(s.slice(3, 5)) : null;
  const start = parse(parts[0]);
  const end = parse(parts[1]);
  if (start === null || end === null) return { field: 'business_hours', message: '营业时间格式应为 HH:MM（如 09:00-22:00）' };
  if (end <= start) return { field: 'business_hours', message: '营业时间结束时间需晚于开始时间' };
  return null;
}

export function nextTermsVersionLabel(versions: TermsVersionView[], docType: string): string {
  let max = 0;
  for (const v of versions) {
    if (v.doc_type !== docType) continue;
    const n = Number(String(v.version_no || '').replace(/^[vV]/, ''));
    if (Number.isFinite(n) && n > max) max = n;
  }
  return `v${max + 1}`;
}

export function makeIdempotencyKey(prefix = 'dec06'): string {
  try {
    if (typeof crypto !== 'undefined' && crypto.randomUUID) return `${prefix}_${crypto.randomUUID().replace(/-/g, '').slice(0, 28)}`;
  } catch { /* fallback */ }
  return `${prefix}_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 14)}`.slice(0, 60);
}

export const DECO_ERROR_EXPLAIN: Record<string, string> = {
  FORBIDDEN: '无权限执行该操作，请检查角色权限点',
  PAGE_LIMIT: '微页面总数已达上限 20 个（含内置首页），不能继续新建',
  BLOCK_LIMIT: '单页区块数已达上限 20 个，不能继续添加',
  BLOCK_TYPE_INVALID: '区块类型不受支持',
  BANNER_LIMIT: '轮播图片数量不能超过 10 张',
  BANNER_IMAGES_REQUIRED: '轮播区块发布时至少需要 1 张图片',
  IMAGE_LIMIT: '图片区块最多 10 张图',
  IMAGE_REQUIRED: '图片区块发布时至少需要 1 张图片',
  GOODS_LIMIT: '商品区块最多选择 30 个商品',
  GOODS_EMPTY: '商品区块发布时至少需要 1 个上架商品',
  CATEGORY_LIMIT: '分类导航需为 2–10 个分类',
  COUPON_LIMIT: '优惠券区块最多选择 6 张券',
  COUPON_TEMPLATE_NOT_FOUND: '引用的优惠券模板不存在或已删除（404 COUPON_TEMPLATE_NOT_FOUND）',
  COUPON_DISABLED: '引用的优惠券模板已停用（400 COUPON_DISABLED）',
  NOTICE_EMPTY: '公告区块发布时内容不能为空',
  LINK_INVALID: '跳转链接仅支持站内已发布对象，外链或未发布目标不可用',
  NAV_COUNT_INVALID: '底部导航需为 2–5 个 tab，少于 2 个或多于 5 个均不可保存',
  ICON_REQUIRED: '每个导航项必须选择图标后才能发布',
  COLOR_INVALID: '主色必须为 6 位 hex（如 #0071E3），原主色未变更',
  TERMS_EMPTY: '条款内容不能为空，不生成新版本',
  TERMS_VERSION_INVALID: '条款版本号格式无效或不是当前最新版本，请刷新后重新同意',
  TERMS_VERSION_EXISTS: '该条款版本号已存在，请使用下一递增版本号',
  TERMS_NOT_PUBLISHED: '该文档尚未发布当前版本',
  TERMS_NOT_ACCEPTED: '请先阅读并同意当前版本的用户协议与隐私政策',
  HOME_PAGE_PROTECTED: '首页为系统内置唯一页面，不可删除或下线',
  VERSION_IS_CURRENT: '目标版本已是当前线上版本，无需重复回滚',
  VERSION_NOT_FOUND: '目标版本不存在或已超过 5 个版本保留期被清理，线上内容未变',
  PUBLISH_CONFLICT: '发布并发冲突：其他操作已先完成发布或修改了版本状态，请刷新最新草稿后重试',
  PAGE_NOT_FOUND: '微页面不存在或已删除',
  PAGE_NOT_PUBLISHED: '页面尚未发布或已下线，小程序不可访问',
  ASSET_NOT_FOUND: '引用的 05 素材不存在或已移除，请重新选图',
  ASSET_DELETED: '引用的 05 素材已被删除（409 ASSET_DELETED），请重新选图后再保存',
  ASSET_IN_USE: '素材正被装修页面 / 导航 / 店铺 Logo 引用，禁止删除；请先替换或解除引用',
  PRODUCT_NOT_FOUND: '引用的商品不存在或已删除',
  CATEGORY_NOT_FOUND: '引用的分类不存在或已删除',
  VALIDATION_ERROR: '字段内容未通过格式校验，请检查标红字段',
};

export interface DecoErrorView {
  status: number;
  code: string;
  message: string;
  banner: string;
  isForbidden: boolean;
  isConflict: boolean;
  isNotFound: boolean;
  isNetwork: boolean;
}

export function describeDecorationError(err: unknown, fallback = '操作失败，请稍后重试'): DecoErrorView {
  if (err instanceof ApiClientError) {
    const couponBlock = isCouponBlockErrorCode(err.code);
    // 券阻断错误 message 已含「第 N 个区块 · 优惠券 → #ID」定位，优先保留
    const explain = couponBlock
      ? (err.message || DECO_ERROR_EXPLAIN[err.code] || fallback)
      : (DECO_ERROR_EXPLAIN[err.code] || err.message || fallback);
    const fieldSuffix = !couponBlock && err.field && !explain.includes(err.field) ? `（字段 ${err.field}）` : '';
    const baseMsg = `${explain || err.message || fallback}${fieldSuffix}`;
    const head = err.status > 0 ? `${err.status} ${err.code}` : `网络异常 ${err.code}`;
    const banner = `${head}：${baseMsg}`;
    return {
      status: err.status,
      code: err.code,
      message: baseMsg,
      banner,
      isForbidden: err.status === 403 || err.code === 'FORBIDDEN',
      isConflict: err.status === 409,
      isNotFound: err.status === 404,
      isNetwork: err.status === 0 || err.code === 'NETWORK_ERROR',
    };
  }
  const msg = err instanceof Error ? err.message : fallback;
  return {
    status: 0,
    code: 'UNKNOWN_ERROR',
    message: msg,
    banner: `网络异常或未知错误：${msg}`,
    isForbidden: false,
    isConflict: false,
    isNotFound: false,
    isNetwork: true,
  };
}

export function pageStatusLabel(status: string): string {
  return status === 'published' ? '已发布' : status === 'offline' ? '已下线' : '草稿';
}

export function pageStatusChipClass(status: string): string {
  return status === 'published' ? 'chip-green' : status === 'offline' ? 'chip-gray' : 'chip-amber';
}

export interface PreviewTabItemView {
  key: string;
  text: string;
  iconUrl: string;
  iconName: string;
  navType: string;
  navTarget: string | number | '';
  active: boolean;
}

const PREVIEW_DEFAULT_TABS: Array<Record<string, any>> = [
  { text: '首页', link: { type: 'page', target_id: null } },
  { text: '分类', link: { type: 'category', target_id: null } },
  { text: '购物车', link: { type: 'cart', target_id: null } },
  { text: '我的', link: { type: 'mine', target_id: null } },
];

const PREVIEW_ICON_NAMES: Record<string, string> = {
  page: 'home',
  category: 'grid',
  cart: 'bag',
  mine: 'user',
  product: 'bag',
  product_list: 'bag',
  community: 'tag',
};

/** 后台 375 画布底栏视图模型：与小程序 buildSharedTabBar 同一数据源口径与默认四项回退。 */
export function buildPreviewTabItems(
  nav: { items?: Record<string, any>[]; fallback?: boolean } | null | undefined,
  pageId?: number | null,
  isHome = true,
): PreviewTabItemView[] {
  const published = Array.isArray(nav?.items) && nav.fallback !== true && nav.items.length >= 2 ? nav.items : null;
  const source = published || PREVIEW_DEFAULT_TABS;
  let assigned = false;
  return source.map((it, idx) => {
    const link = it?.link && typeof it.link === 'object' ? it.link : {};
    const navType = String(link.type || it.link_type || '');
    const navTarget = link.target_id === undefined || link.target_id === null ? '' : link.target_id;
    const hasTarget = navTarget !== '' && navTarget !== null && navTarget !== undefined;
    const hasPageId = pageId !== undefined && pageId !== null && Number(pageId) > 0;
    const isActive = navType === 'page' && (hasPageId
      ? (hasTarget ? Number(navTarget) === Number(pageId) : isHome)
      : !hasTarget);
    const active = !assigned && isActive;
    if (active) assigned = true;
    return {
      key: `nav_${idx}_${navType}`,
      text: String(it.text || '').slice(0, 6),
      iconUrl: it.icon_url ? String(it.icon_url) : '',
      iconName: PREVIEW_ICON_NAMES[navType] || 'grid',
      navType,
      navTarget,
      active,
    };
  });
}
